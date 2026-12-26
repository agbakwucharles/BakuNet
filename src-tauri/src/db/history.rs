//! Events, notifications, bandwidth, connectivity and retention.

use super::devices::collect;
use crate::{error::Result, models::*, settings::Settings};
use rusqlite::{Connection, params};

const DAY: i64 = 86_400_000;

pub fn events(
    c: &Connection,
    device_id: Option<&str>,
    kind: Option<&str>,
    severity: Option<&str>,
    search: &str,
    before: Option<i64>,
    limit: u32,
) -> Result<Vec<NetEvent>> {
    let like = format!("%{}%", search.trim().replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
    collect(
        c,
        "SELECT id,ts,kind,severity,device_id,monitor_id,title,detail FROM events
         WHERE (?1 IS NULL OR device_id=?1) AND (?2 IS NULL OR kind=?2) AND (?3 IS NULL OR severity=?3)
           AND (title LIKE ?4 ESCAPE '\\' OR detail LIKE ?4 ESCAPE '\\') AND (?5 IS NULL OR id<?5) ORDER BY id DESC LIMIT ?6",
        params![device_id, kind, severity, like, before, limit.min(1000)],
        |r| {
            Ok(NetEvent {
                id: r.get(0)?,
                ts: r.get(1)?,
                kind: r.get(2)?,
                severity: r.get(3)?,
                device_id: r.get(4)?,
                monitor_id: r.get(5)?,
                title: r.get(6)?,
                detail: r.get(7)?,
            })
        },
    )
}

pub fn notifications(c: &Connection, limit: u32) -> Result<Vec<NotificationRecord>> {
    collect(c, "SELECT id,ts,kind,title,body,outcome FROM notifications ORDER BY id DESC LIMIT ?1", [limit.min(500)], |r| {
        Ok(NotificationRecord { id: r.get(0)?, ts: r.get(1)?, kind: r.get(2)?, title: r.get(3)?, body: r.get(4)?, outcome: r.get(5)? })
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MinuteUsage {
    pub iface: String,
    pub ts: i64,
    pub rx: u64,
    pub tx: u64,
    pub rx_peak: f64,
    pub tx_peak: f64,
}

pub fn add_usage(c: &Connection, m: &MinuteUsage) -> Result<()> {
    for (table, width) in [("bw_minute", 60_000), ("bw_hour", super::monitors::HOUR)] {
        c.prepare_cached(&format!(
            "INSERT INTO {table}(iface,ts,rx,tx,rx_peak,tx_peak) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(iface,ts) DO UPDATE SET rx=rx+?3,tx=tx+?4,rx_peak=max(rx_peak,?5),tx_peak=max(tx_peak,?6)"
        ))?
        .execute(params![m.iface, m.ts / width * width, m.rx as i64, m.tx as i64, m.rx_peak, m.tx_peak])?;
    }
    Ok(())
}

pub fn bandwidth(c: &Connection, iface: &str, since: i64, buckets: i64) -> Result<Vec<BandwidthPoint>> {
    let span = (now() - since).max(1);
    let (table, unit) = if span > 2 * DAY { ("bw_hour", super::monitors::HOUR) } else { ("bw_minute", 60_000) };
    let width = (span / buckets.clamp(10, 500) / unit).max(1) * unit;
    collect(
        c,
        &format!(
            "SELECT ts/?3*?3 b,sum(rx),sum(tx),max(rx_peak),max(tx_peak) FROM {table} WHERE iface=?1 AND ts>=?2 GROUP BY b ORDER BY b"
        ),
        params![iface, since, width],
        |r| Ok(BandwidthPoint { ts: r.get(0)?, rx_bytes: r.get(1)?, tx_bytes: r.get(2)?, rx_peak_bps: r.get(3)?, tx_peak_bps: r.get(4)? }),
    )
}

/// Usage per local calendar day or month.
pub fn usage(c: &Connection, iface: &str, monthly: bool) -> Result<Vec<UsageRow>> {
    let fmt = if monthly { "%Y-%m" } else { "%Y-%m-%d" };
    collect(
        c,
        "SELECT strftime(?2,ts/1000,'unixepoch','localtime') p,sum(rx),sum(tx),max(rx_peak),max(tx_peak) FROM bw_hour WHERE iface=?1 GROUP BY p ORDER BY p DESC LIMIT 400",
        [iface, fmt],
        |r| Ok(UsageRow { period: r.get(0)?, rx_bytes: r.get(1)?, tx_bytes: r.get(2)?, rx_peak_bps: r.get(3)?, tx_peak_bps: r.get(4)? }),
    )
}

pub fn reach_series(c: &Connection, device_id: &str, since: i64) -> Result<Vec<(i64, String, Option<f64>)>> {
    collect(
        c,
        "SELECT ts,status,latency FROM reach WHERE device_id=?1 AND ts>=?2 ORDER BY ts DESC LIMIT 2000",
        params![device_id, since],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .map(|mut v| {
        v.reverse();
        v
    })
}

/// Delete data past its retention period. Returns rows removed.
pub fn cleanup(c: &Connection, s: &Settings, at: i64) -> Result<usize> {
    let raw = at - i64::from(s.raw_retention_days) * DAY;
    let long = at - i64::from(s.history_retention_days) * DAY;
    let events = at - i64::from(s.event_retention_days) * DAY;
    let mut n = 0;
    for (sql, cutoff) in [
        ("DELETE FROM checks WHERE ts<?1", raw),
        ("DELETE FROM reach WHERE ts<?1", raw),
        ("DELETE FROM connectivity WHERE ts<?1", raw),
        ("DELETE FROM bw_minute WHERE ts<?1", raw),
        ("DELETE FROM integration_traffic WHERE ts<?1", raw),
        ("DELETE FROM checks_hourly WHERE hour<?1", long),
        ("DELETE FROM bw_hour WHERE ts<?1", long),
        ("DELETE FROM outages WHERE ended_at<?1", long),
        ("DELETE FROM discovery_runs WHERE started_at<?1", events),
        ("DELETE FROM events WHERE ts<?1", events),
        ("DELETE FROM notifications WHERE ts<?1", events),
    ] {
        n += c.execute(sql, [cutoff])?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn usage_rolls_up_and_retention_keeps_hours_longer() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let t = now() / DAY * DAY - 20 * DAY;
            let m = |ts, rx, peak| MinuteUsage { iface: "en0".into(), ts, rx, tx: 1, rx_peak: peak, tx_peak: 0.0 };
            add_usage(c, &m(t, 100, 5.0))?;
            add_usage(c, &m(t + 30_000, 50, 9.0))?;
            add_usage(c, &m(now(), 7, 1.0))?;
            let days = usage(c, "en0", false)?;
            assert_eq!(days.len(), 2);
            assert_eq!((days[1].rx_bytes, days[1].tx_bytes, days[1].rx_peak_bps), (150, 2, 9.0));
            cleanup(c, &Settings::default(), now())?;
            assert_eq!(c.query_row("SELECT count(*) FROM bw_minute", [], |r| r.get::<_, i64>(0))?, 1);
            assert_eq!(usage(c, "en0", false)?.len(), 2);
            cleanup(c, &Settings { history_retention_days: 14, ..Default::default() }, now())?;
            assert_eq!(usage(c, "en0", false)?.len(), 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn event_search_treats_wildcards_literally() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            for t in ["100% used", "plain"] {
                c.execute("INSERT INTO events(ts,kind,severity,title) VALUES(1,'device_new','info',?1)", [t])?;
            }
            assert_eq!(events(c, None, None, None, "%", None, 10)?.len(), 1);
            assert_eq!(events(c, None, None, None, "", None, 10)?.len(), 2);
            assert_eq!(events(c, None, Some("ip_changed"), None, "", None, 10)?.len(), 0);
            Ok(())
        })
        .unwrap();
    }
}
