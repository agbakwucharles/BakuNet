use super::devices::collect;
use crate::{
    error::{AppError, Result},
    models::*,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

pub const HOUR: i64 = 3_600_000;
const COLS: &str = "id,name,kind,target,port,device_id,network_id,enabled,interval_secs,timeout_ms,retries,fail_threshold,options,status,status_since,failures,last_check,last_ok,last_ms,last_detail,cert_expires";

fn row(r: &Row) -> rusqlite::Result<Monitor> {
    Ok(Monitor {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: MonitorKind::parse(&r.get::<_, String>(2)?),
        target: r.get(3)?,
        port: r.get(4)?,
        device_id: r.get(5)?,
        network_id: r.get(6)?,
        enabled: r.get(7)?,
        interval_secs: r.get(8)?,
        timeout_ms: r.get(9)?,
        retries: r.get(10)?,
        fail_threshold: r.get(11)?,
        options: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
        status: r.get(13)?,
        status_since: r.get(14)?,
        failures: r.get(15)?,
        last_check: r.get(16)?,
        last_ok: r.get(17)?,
        last_ms: r.get(18)?,
        last_detail: r.get(19)?,
        cert_expires: r.get(20)?,
        uptime_24h: None,
        uptime_30d: None,
    })
}

pub fn list(c: &Connection) -> Result<Vec<Monitor>> {
    let mut out = collect(c, &format!("SELECT {COLS} FROM monitors ORDER BY name COLLATE NOCASE"), [], row)?;
    for m in &mut out {
        m.uptime_24h = uptime(c, &m.id, now() - 24 * HOUR)?;
        m.uptime_30d = uptime(c, &m.id, now() - 30 * 24 * HOUR)?;
    }
    Ok(out)
}

/// The engine's view: no uptime calculation.
pub fn list_plain(c: &Connection) -> Result<Vec<Monitor>> {
    collect(c, &format!("SELECT {COLS} FROM monitors"), [], row)
}

pub fn get(c: &Connection, id: &str) -> Result<Monitor> {
    c.query_row(&format!("SELECT {COLS} FROM monitors WHERE id=?1"), [id], row)
        .optional()?
        .ok_or_else(|| AppError::not_found("That monitor no longer exists"))
}

/// Percentage of successful checks. `None` without data: no data is not 100%.
pub fn uptime(c: &Connection, id: &str, since: i64) -> Result<Option<f64>> {
    Ok(c.query_row(
        "SELECT sum(ok)*100.0/sum(total) FROM checks_hourly WHERE monitor_id=?1 AND hour>=?2",
        params![id, since / HOUR * HOUR],
        |r| r.get(0),
    )?)
}

pub fn save(c: &Connection, m: &MonitorInput, network_id: Option<&str>) -> Result<Monitor> {
    let id = m.id.clone().unwrap_or_else(new_id);
    let options = serde_json::to_string(&m.options)?;
    let old = c.query_row(&format!("SELECT {COLS} FROM monitors WHERE id=?1"), [&id], row).optional()?;
    if m.id.is_some() && old.is_none() {
        return Err(AppError::not_found("That monitor no longer exists"));
    }
    c.execute(
        "INSERT INTO monitors(id,name,kind,target,port,device_id,network_id,enabled,interval_secs,timeout_ms,retries,fail_threshold,options,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)
         ON CONFLICT(id) DO UPDATE SET name=?2,kind=?3,target=?4,port=?5,device_id=?6,network_id=?7,enabled=?8,interval_secs=?9,timeout_ms=?10,retries=?11,fail_threshold=?12,options=?13",
        params![id, m.name.trim(), m.kind.as_str(), m.target.trim(), m.port, m.device_id, network_id, m.enabled, m.interval_secs, m.timeout_ms, m.retries, m.fail_threshold, options, now()],
    )?;
    let new = get(c, &id)?;
    if let Some(o) = old {
        let retargeted =
            (o.kind, &o.target, o.port, &o.device_id, &o.options) != (new.kind, &new.target, new.port, &new.device_id, &new.options);
        if retargeted || !new.enabled {
            // An outage of the old target, or one nobody is measuring any more, has no known end.
            c.execute("UPDATE outages SET ended_at=COALESCE((SELECT last_check FROM monitors WHERE id=?1),started_at) WHERE monitor_id=?1 AND ended_at IS NULL", [&id])?;
            c.execute("UPDATE monitors SET status='pending',status_since=NULL,failures=0,cert_expires=NULL WHERE id=?1", [&id])?;
        }
    }
    get(c, &id)
}

pub struct Check {
    pub ts: i64,
    pub ok: bool,
    pub ms: Option<f64>,
    pub loss: Option<f64>,
    pub detail: String,
    pub cert_expires: Option<i64>,
}

pub fn record(c: &Connection, id: &str, k: &Check) -> Result<()> {
    c.prepare_cached("INSERT OR REPLACE INTO checks(monitor_id,ts,ok,ms,loss,detail) VALUES(?1,?2,?3,?4,?5,?6)")?
        .execute(params![id, k.ts, k.ok, k.ms, k.loss, k.detail])?;
    c.prepare_cached(
        "INSERT INTO checks_hourly(monitor_id,hour,total,ok,sum_ms,n_ms,min_ms,max_ms) VALUES(?1,?2,1,?3,COALESCE(?4,0),?4 IS NOT NULL,?4,?4)
         ON CONFLICT(monitor_id,hour) DO UPDATE SET total=total+1, ok=ok+?3, sum_ms=sum_ms+COALESCE(?4,0), n_ms=n_ms+(?4 IS NOT NULL),
           min_ms=min(COALESCE(min_ms,?4),COALESCE(?4,min_ms)), max_ms=max(COALESCE(max_ms,?4),COALESCE(?4,max_ms))",
    )?
    .execute(params![id, k.ts / HOUR * HOUR, k.ok, k.ms])?;
    Ok(())
}

pub fn set_state(c: &Connection, id: &str, status: &str, since: Option<i64>, failures: u32, k: &Check) -> Result<()> {
    c.prepare_cached(
        "UPDATE monitors SET status=?2,status_since=COALESCE(?3,status_since),failures=?4,last_check=?5,last_ok=CASE WHEN ?6 THEN ?5 ELSE last_ok END,last_ms=?7,last_detail=?8,cert_expires=COALESCE(?9,cert_expires) WHERE id=?1",
    )?
    .execute(params![id, status, since, failures, k.ts, k.ok, k.ms, k.detail, k.cert_expires])?;
    Ok(())
}

/// Response history. Short spans use raw checks and long spans use hourly aggregates, so a year of
/// data stays a small result.
pub fn series(c: &Connection, id: &str, since: i64, buckets: i64) -> Result<Vec<Bucket>> {
    let span = (now() - since).max(1);
    let width = (span / buckets.clamp(10, 500)).max(1000);
    let map =
        |r: &Row| Ok(Bucket { ts: r.get(0)?, total: r.get(1)?, ok: r.get(2)?, avg_ms: r.get(3)?, min_ms: r.get(4)?, max_ms: r.get(5)? });
    if span > 48 * HOUR {
        let width = (width / HOUR).max(1) * HOUR;
        return collect(
            c,
            "SELECT hour/?3*?3 b, sum(total), sum(ok), CASE WHEN sum(n_ms)>0 THEN sum(sum_ms)/sum(n_ms) END, min(min_ms), max(max_ms) FROM checks_hourly WHERE monitor_id=?1 AND hour>=?2 GROUP BY b ORDER BY b",
            params![id, since, width],
            map,
        );
    }
    collect(
        c,
        "SELECT ts/?3*?3 b, count(*), sum(ok), avg(ms), min(ms), max(ms) FROM checks WHERE monitor_id=?1 AND ts>=?2 GROUP BY b ORDER BY b",
        params![id, since, width],
        map,
    )
}

pub fn open_outage(c: &Connection, subject: &str, monitor_id: Option<&str>, started_at: i64, reason: &str) -> Result<()> {
    c.execute(
        "INSERT INTO outages(id,subject,monitor_id,started_at,reason) SELECT ?1,?2,?3,?4,?5 WHERE NOT EXISTS(SELECT 1 FROM outages WHERE subject=?2 AND monitor_id IS ?3 AND ended_at IS NULL)",
        params![new_id(), subject, monitor_id, started_at, reason],
    )?;
    Ok(())
}

/// Returns how long the outage lasted.
pub fn close_outage(c: &Connection, subject: &str, monitor_id: Option<&str>, ended_at: i64) -> Result<Option<i64>> {
    let started: Option<i64> = c
        .query_row(
            "SELECT started_at FROM outages WHERE subject=?1 AND monitor_id IS ?2 AND ended_at IS NULL",
            params![subject, monitor_id],
            |r| r.get(0),
        )
        .optional()?;
    c.execute(
        "UPDATE outages SET ended_at=?3 WHERE subject=?1 AND monitor_id IS ?2 AND ended_at IS NULL",
        params![subject, monitor_id, ended_at],
    )?;
    Ok(started.map(|s| ended_at - s))
}

pub fn outages(c: &Connection, monitor_id: Option<&str>, since: i64, limit: u32) -> Result<Vec<Outage>> {
    collect(
        c,
        "SELECT o.id,o.subject,o.monitor_id,COALESCE(m.name,o.subject),o.started_at,o.ended_at,o.reason FROM outages o LEFT JOIN monitors m ON m.id=o.monitor_id
         WHERE (?1 IS NULL OR o.monitor_id=?1) AND COALESCE(o.ended_at,?2)>=?2 ORDER BY o.started_at DESC LIMIT ?3",
        params![monitor_id, since, limit],
        |r| Ok(Outage { id: r.get(0)?, subject: r.get(1)?, monitor_id: r.get(2)?, label: r.get(3)?, started_at: r.get(4)?, ended_at: r.get(5)?, reason: r.get(6)? }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn input(name: &str) -> MonitorInput {
        MonitorInput {
            id: None,
            name: name.into(),
            kind: MonitorKind::Tcp,
            target: "10.0.0.1".into(),
            port: Some(22),
            device_id: None,
            enabled: true,
            interval_secs: 60,
            timeout_ms: 1000,
            retries: 0,
            fail_threshold: 2,
            options: Default::default(),
        }
    }
    fn check(ts: i64, ok: bool, ms: Option<f64>) -> Check {
        Check { ts, ok, ms, loss: None, detail: String::new(), cert_expires: None }
    }

    #[test]
    fn uptime_and_aggregates() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let m = save(c, &input("ssh"), None)?;
            assert_eq!(uptime(c, &m.id, 0)?, None);
            let base = now() / HOUR * HOUR - 2 * HOUR;
            for (i, (ok, ms)) in [(true, Some(10.0)), (true, Some(30.0)), (false, None), (true, Some(20.0))].into_iter().enumerate() {
                record(c, &m.id, &check(base + i as i64 * 1000, ok, ms))?;
            }
            assert_eq!(uptime(c, &m.id, 0)?, Some(75.0));
            let long = series(c, &m.id, now() - 72 * HOUR, 100)?;
            assert_eq!(long.len(), 1);
            assert_eq!(
                (long[0].total, long[0].ok, long[0].avg_ms, long[0].min_ms, long[0].max_ms),
                (4, 3, Some(20.0), Some(10.0), Some(30.0))
            );
            let short: i64 = series(c, &m.id, now() - 24 * HOUR, 100)?.iter().map(|b| b.total).sum();
            assert_eq!(short, 4);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn outages_open_once_and_close_with_duration() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let m = save(c, &input("ssh"), None)?;
            for _ in 0..2 {
                open_outage(c, "monitor", Some(&m.id), 1000, "refused")?;
            }
            open_outage(c, "internet", None, 500, "")?;
            assert_eq!(outages(c, None, 0, 10)?.len(), 2);
            assert_eq!(close_outage(c, "monitor", Some(&m.id), 4000)?, Some(3000));
            assert_eq!(close_outage(c, "monitor", Some(&m.id), 5000)?, None);
            assert_eq!(outages(c, Some(&m.id), 0, 10)?[0].ended_at, Some(4000));
            assert_eq!(close_outage(c, "internet", None, 600)?, Some(100));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn retargeting_resets_state() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let m = save(c, &input("ssh"), None)?;
            set_state(c, &m.id, "down", Some(1), 5, &check(9, false, None))?;
            open_outage(c, "monitor", Some(&m.id), 1, "")?;
            let renamed = save(c, &MonitorInput { id: Some(m.id.clone()), ..input("renamed") }, None)?;
            assert_eq!(renamed.status, "down");
            let moved = save(c, &MonitorInput { id: Some(m.id.clone()), port: Some(23), ..input("x") }, None)?;
            assert_eq!((moved.status.as_str(), moved.failures), ("pending", 0));
            assert!(outages(c, Some(&m.id), 0, 1)?[0].ended_at.is_some());
            Ok(())
        })
        .unwrap();
    }
}
