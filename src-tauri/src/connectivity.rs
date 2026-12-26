//! Is the gateway, DNS and the internet reachable from this computer?

use crate::{
    core::Core,
    db::monitors,
    error::{AppError, Result},
    events::Draft,
    models::*,
};
use bakunet_netcore::{
    dns,
    icmp::{self, Probe},
    tcp::{self, Connect},
};
use rusqlite::params;
use serde::Serialize;
use serde_json::json;
use std::{net::IpAddr, sync::Arc, time::Duration};

/// `ok: None` means not measured.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Leg {
    pub ok: Option<bool>,
    pub ms: Option<f64>,
    pub detail: String,
    #[serde(skip)]
    failures: u32,
    pub down: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub ts: Option<i64>,
    pub gateway: Leg,
    pub dns: Leg,
    pub internet: Leg,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    None,
    WentDown,
    CameBack,
}

/// Two consecutive failures make an outage. One success ends it.
const THRESHOLD: u32 = 2;

impl Leg {
    fn apply(&mut self, ok: Option<bool>, ms: Option<f64>, detail: String) -> Change {
        (self.ok, self.ms, self.detail) = (ok, ms, detail);
        match ok {
            Some(true) => {
                self.failures = 0;
                if std::mem::take(&mut self.down) { Change::CameBack } else { Change::None }
            }
            Some(false) => {
                self.failures += 1;
                if self.failures >= THRESHOLD && !std::mem::replace(&mut self.down, self.failures >= THRESHOLD) {
                    Change::WentDown
                } else {
                    Change::None
                }
            }
            None => Change::None,
        }
    }
}

/// `host:port`, `1.1.1.1:443` or `[2606::1]:443`.
pub fn parse_endpoint(s: &str) -> Result<(String, u16)> {
    let bad = || AppError::validation(format!("\"{s}\" is not a host and port, such as 1.1.1.1:443"));
    let (host, port) = s.trim().rsplit_once(':').ok_or_else(bad)?;
    let port: u16 = port.parse().map_err(|_| bad())?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if port == 0 || (host.parse::<IpAddr>().is_err() && dns::validate_hostname(host).is_err()) {
        return Err(bad());
    }
    Ok((host.into(), port))
}

type Probed = (Option<bool>, Option<f64>, String);

async fn gateway(ip: Option<IpAddr>, scope_id: u32) -> Probed {
    let Some(ip) = ip else { return (None, None, "No default gateway".into()) };
    let mut p = Probe::new(ip, Duration::from_secs(2));
    p.scope_id = scope_id;
    if let Ok(o) = icmp::ping(p).await
        && let Some(ms) = o.latency()
    {
        return (Some(true), Some(ms), ip.to_string());
    }
    // Some routers ignore ping. A TCP answer of any kind settles it.
    for port in [80, 443, 53] {
        if let Connect::Open { ms } | Connect::Closed { ms } = tcp::connect((ip, port).into(), Duration::from_secs(1)).await {
            return (Some(true), Some(ms), format!("{ip} (TCP)"));
        }
    }
    (Some(false), None, format!("{ip} did not answer"))
}

async fn resolve(name: &str) -> Probed {
    let r = match dns::Resolver::system(Duration::from_secs(3)) {
        Ok(r) => r,
        Err(e) => return (Some(false), None, e.to_string()),
    };
    match r.lookup(name, dns::Kind::A).await {
        // Any answer, including "no such name", proves the resolver works.
        Ok(l) => (Some(true), Some(l.ms), format!("Resolved {name}")),
        Err(e) => (Some(false), None, e.to_string()),
    }
}

async fn internet(endpoints: &[String]) -> Probed {
    let mut last = String::new();
    for e in endpoints {
        let Ok((host, port)) = parse_endpoint(e) else { continue };
        let Ok(ips) = dns::resolve_host(&host, Duration::from_secs(3)).await else {
            last = format!("Could not resolve {host}");
            continue;
        };
        match tcp::connect((ips[0], port).into(), Duration::from_secs(4)).await {
            Connect::Open { ms } => return (Some(true), Some(ms), e.clone()),
            Connect::Closed { .. } => last = format!("{e} refused the connection"),
            Connect::Indeterminate { reason } => last = format!("{e}: {reason}"),
        }
    }
    (Some(false), None, last)
}

pub async fn check(core: &Core) -> Status {
    let s = core.settings();
    let active = core.net().active;
    let off = |m: &str| (None, None, m.to_string());
    let (g, d, i) = match &active {
        None => (off("Not connected"), off("Not connected"), off("Not connected")),
        Some(a) => {
            let external = s.internet_check;
            tokio::join!(
                gateway(a.gateway.or(a.gateway_v6), a.index),
                async { if external { resolve(&s.dns_check_name).await } else { (None, None, "Internet checks are off".into()) } },
                async { if external { internet(&s.internet_endpoints).await } else { (None, None, "Internet checks are off".into()) } },
            )
        }
    };
    let ts = now();
    let mut drafts = Vec::new();
    let mut writes: Vec<(&'static str, bool, String)> = Vec::new();
    let status = {
        let mut st = core.connectivity.lock().unwrap();
        st.ts = Some(ts);
        let legs = [
            ("gateway", g, "gateway_down", "The gateway is not responding", "gateway_up", "The gateway is responding again"),
            ("dns", d, "dns_failed", "DNS lookups are failing", "dns_recovered", "DNS lookups work again"),
            ("internet", i, "internet_down", "The internet is unreachable", "internet_up", "The internet is reachable again"),
        ];
        for (subject, (ok, ms, detail), down, down_title, up, up_title) in legs {
            let leg = match subject {
                "gateway" => &mut st.gateway,
                "dns" => &mut st.dns,
                _ => &mut st.internet,
            };
            match leg.apply(ok, ms, detail.clone()) {
                Change::WentDown => {
                    writes.push((subject, true, detail.clone()));
                    drafts.push(Draft::new(down, down_title, detail));
                }
                Change::CameBack => {
                    writes.push((subject, false, String::new()));
                    drafts.push(Draft::new(up, up_title, String::new()));
                }
                Change::None => {}
            }
        }
        st.clone()
    };
    let st = status.clone();
    let saved = core
        .db
        .run(move |c| {
            if [st.gateway.ok, st.dns.ok, st.internet.ok].iter().any(Option::is_some) {
                c.execute(
                    "INSERT OR REPLACE INTO connectivity(ts,gateway_ok,gateway_ms,dns_ok,dns_ms,internet_ok,internet_ms) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![ts, st.gateway.ok, st.gateway.ms, st.dns.ok, st.dns.ms, st.internet.ok, st.internet.ms],
                )?;
            }
            for (subject, opened, reason) in writes {
                if opened {
                    monitors::open_outage(c, subject, None, ts, &reason)?;
                } else {
                    monitors::close_outage(c, subject, None, ts)?;
                }
            }
            Ok(())
        })
        .await;
    if let Err(e) = saved {
        log::error!("Could not save connectivity: {e}");
    }
    core.sink.emit("connectivity", json!(status));
    core.record(drafts).await;
    status
}

pub async fn run(core: Arc<Core>) {
    // An outage left open by the previous run has no measured end.
    let _ = core.db.run(|c| Ok(c.execute("UPDATE outages SET ended_at=COALESCE((SELECT max(ts) FROM connectivity),started_at) WHERE monitor_id IS NULL AND ended_at IS NULL", [])?)).await;
    if !core.pause(Duration::from_secs(2)).await {
        return;
    }
    loop {
        let s = core.settings();
        // Nothing is sent before the user finishes setup.
        if s.onboarded && !core.is_settling() {
            check(&core).await;
        }
        let wait = if s.onboarded { s.internet_interval_secs.into() } else { 3 };
        if !core.pause(Duration::from_secs(wait)).await {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints() {
        assert_eq!(parse_endpoint("1.1.1.1:443").unwrap(), ("1.1.1.1".into(), 443));
        assert_eq!(parse_endpoint("[2606:4700::1111]:443").unwrap().0, "2606:4700::1111");
        for bad in ["", "1.1.1.1", "x:0", "a b:80", "-x:80", "host:99999"] {
            assert!(parse_endpoint(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn one_lost_probe_is_not_an_outage() {
        let mut l = Leg::default();
        let mut go = |ok| l.apply(ok, None, String::new());
        assert_eq!(go(Some(true)), Change::None);
        assert_eq!(go(Some(false)), Change::None);
        assert_eq!(go(Some(true)), Change::None);
        assert_eq!(go(Some(false)), Change::None);
        assert_eq!(go(Some(false)), Change::WentDown);
        assert_eq!(go(Some(false)), Change::None);
        assert_eq!(go(None), Change::None);
        assert_eq!(go(Some(true)), Change::CameBack);
    }
}
