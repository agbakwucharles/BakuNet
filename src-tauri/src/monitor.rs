//! Scheduled reachability and service checks. One engine serves devices and services alike.

use crate::{
    connectivity::parse_endpoint,
    core::Core,
    db::{devices, monitors as store, monitors::Check},
    error::{AppError, Result},
    events::Draft,
    models::*,
};
use bakunet_netcore::{
    dns,
    icmp::{self, Probe},
    tcp::{self, Connect},
};
use rusqlite::OptionalExtension;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{Arc, Mutex, atomic::Ordering},
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, mpsc};

pub struct HttpClients {
    strict: reqwest::Client,
    lenient: reqwest::Client,
}

impl HttpClients {
    pub fn new() -> Result<Self> {
        // ring builds without CMake or NASM on every supported platform. The deprecation is about
        // post-quantum key exchange, which these reachability checks do not depend on.
        #[allow(deprecated)]
        // Fails only when a provider is already installed, which is just as good.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let build = |lenient: bool| {
            reqwest::Client::builder()
                .user_agent(concat!("BakuNet/", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .tls_info(true)
                .tls_danger_accept_invalid_certs(lenient)
                .pool_max_idle_per_host(0)
                .build()
                .map_err(|e| AppError::internal(format!("HTTP client: {e}")))
        };
        Ok(Self { strict: build(false)?, lenient: build(true)? })
    }
    pub fn get(&self, allow_invalid_cert: bool) -> &reqwest::Client {
        if allow_invalid_cert { &self.lenient } else { &self.strict }
    }
}

/// `200-299,401` → ranges
pub fn parse_statuses(s: &str) -> Result<Vec<(u16, u16)>> {
    let bad = || AppError::validation("Expected status codes look like 200-299,401");
    let out: Vec<(u16, u16)> = s
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (a, b) = p.split_once('-').unwrap_or((p, p));
            let (a, b): (u16, u16) = (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?);
            if (100..=599).contains(&a) && (a..=599).contains(&b) { Ok((a, b)) } else { Err(bad()) }
        })
        .collect::<Result<_>>()?;
    if out.is_empty() { Err(bad()) } else { Ok(out) }
}

pub fn validate(m: &mut MonitorInput) -> Result<()> {
    m.name = m.name.trim().chars().take(120).collect();
    m.target = m.target.trim().to_string();
    if m.name.is_empty() {
        return Err(AppError::validation("Enter a name for the monitor"));
    }
    m.interval_secs = m.interval_secs.clamp(10, 86_400);
    m.timeout_ms = m.timeout_ms.clamp(200, 30_000).min(m.interval_secs * 1000);
    m.retries = m.retries.min(5);
    m.fail_threshold = m.fail_threshold.clamp(1, 20);
    m.options.ping_count = m.options.ping_count.clamp(1, 10);
    if m.target.is_empty() && m.device_id.is_none() {
        return Err(AppError::validation("Enter an address or choose a device"));
    }
    let host_ok = |t: &str| t.is_empty() || t.parse::<IpAddr>().is_ok() || dns::validate_hostname(t).is_ok();
    match m.kind {
        MonitorKind::Http => {
            crate::launch::validate_web_url(&m.target)?;
            parse_statuses(&m.options.expected_status)?;
            if !["GET", "HEAD"].contains(&m.options.method.as_str()) {
                return Err(AppError::validation("Only GET and HEAD requests are supported"));
            }
        }
        MonitorKind::Tcp if m.port.is_none_or(|p| p == 0) => return Err(AppError::validation("Enter a port")),
        MonitorKind::Dns => {
            dns::validate_hostname(&m.options.dns_name)?;
            dns_kind(&m.options.dns_type)?;
            if !m.target.is_empty() && m.target.parse::<IpAddr>().is_err() {
                return Err(AppError::validation("Enter the DNS server's IP address"));
            }
        }
        _ if !host_ok(&m.target) => return Err(AppError::validation("That is not a valid host name or IP address")),
        _ => {}
    }
    Ok(())
}

pub fn dns_kind(s: &str) -> Result<dns::Kind> {
    serde_json::from_value(Value::String(s.to_uppercase())).map_err(|_| AppError::validation("Unknown DNS record type"))
}

struct Probed {
    ok: bool,
    ms: Option<f64>,
    loss: Option<f64>,
    detail: String,
    cert_expires: Option<i64>,
}

fn probed(ok: bool, ms: Option<f64>, detail: impl Into<String>) -> Probed {
    Probed { ok, ms, loss: None, detail: detail.into(), cert_expires: None }
}

/// Run one check. `device_ip` stands in when the monitor follows a device.
async fn probe(http: &HttpClients, m: &Monitor, device_ip: Option<IpAddr>) -> Probed {
    let timeout = Duration::from_millis(m.timeout_ms.into());
    if m.kind == MonitorKind::Http {
        return http_check(http, m, timeout).await;
    }
    let ip = if m.target.is_empty() {
        match device_ip {
            Some(ip) => ip,
            None => return probed(false, None, "The device has no known address"),
        }
    } else {
        match dns::resolve_host(&m.target, timeout).await {
            Ok(ips) => ips[0],
            Err(e) => return probed(false, None, e.to_string()),
        }
    };
    match m.kind {
        MonitorKind::Icmp => {
            let mut samples = Vec::new();
            let mut why = String::from("No reply");
            for i in 0..m.options.ping_count {
                if i > 0 {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                }
                match icmp::ping(Probe::new(ip, timeout)).await {
                    Ok(o) => {
                        if let icmp::Outcome::Unreachable { reason, .. } = &o {
                            why.clone_from(reason);
                        }
                        samples.push(o.latency());
                    }
                    Err(e) => return probed(false, None, e.to_string()),
                }
            }
            let s = icmp::stats(&samples);
            let detail = if s.received == 0 {
                why
            } else if s.loss_pct > 0.0 {
                format!("{:.0}% packet loss", s.loss_pct)
            } else {
                String::new()
            };
            Probed { loss: Some(s.loss_pct), ..probed(s.received > 0, s.avg_ms, detail) }
        }
        MonitorKind::Tcp => {
            let r = tcp::connect((ip, m.port.unwrap_or(0)).into(), timeout).await;
            match (r, m.options.expect_closed) {
                (Connect::Open { ms }, false) => probed(true, Some(ms), ""),
                (Connect::Open { ms }, true) => probed(false, Some(ms), "The port is open but is expected to be closed"),
                (Connect::Closed { ms }, true) => probed(true, Some(ms), "Closed, as expected"),
                (Connect::Closed { .. }, false) => probed(false, None, "Connection refused"),
                (Connect::Indeterminate { .. }, true) => probed(true, None, "Not reachable, as expected"),
                (Connect::Indeterminate { reason }, false) => probed(false, None, reason),
            }
        }
        MonitorKind::Dns => {
            let kind = dns_kind(&m.options.dns_type).unwrap_or(dns::Kind::A);
            let lookup = async { dns::Resolver::server(ip, m.port.unwrap_or(53), timeout)?.lookup(&m.options.dns_name, kind).await };
            match lookup.await {
                Ok(l) if l.answers.is_empty() => probed(false, Some(l.ms), l.empty_reason.unwrap_or_default()),
                Ok(l) => probed(true, Some(l.ms), format!("{} answers", l.answers.len())),
                Err(e) => probed(false, None, e.to_string()),
            }
        }
        MonitorKind::Http => unreachable!("handled above"),
    }
}

async fn http_check(http: &HttpClients, m: &Monitor, timeout: Duration) -> Probed {
    let o = &m.options;
    let method = if o.method == "HEAD" { reqwest::Method::HEAD } else { reqwest::Method::GET };
    let started = Instant::now();
    let mut resp = match http.get(o.allow_invalid_cert).request(method, &m.target).timeout(timeout).send().await {
        Ok(r) => r,
        Err(e) => return probed(false, None, http_error(&e)),
    };
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    let cert_expires = resp.extensions().get::<reqwest::tls::TlsInfo>().and_then(|t| t.peer_certificate()).and_then(cert_expiry);
    let code = resp.status().as_u16();
    let expected = parse_statuses(&o.expected_status).unwrap_or_else(|_| vec![(200, 399)]);
    let mut out = if expected.iter().any(|(a, b)| (*a..=*b).contains(&code)) {
        probed(true, Some(ms), format!("HTTP {code}"))
    } else {
        probed(false, Some(ms), format!("HTTP {code}, expected {}", o.expected_status))
    };
    if out.ok && !o.body_contains.is_empty() {
        // Read a bounded amount, whatever the server sends.
        let mut body = Vec::new();
        while let Ok(Some(chunk)) = resp.chunk().await {
            body.extend_from_slice(&chunk);
            if body.len() > 1_000_000 {
                break;
            }
        }
        if !String::from_utf8_lossy(&body).contains(&o.body_contains) {
            out.ok = false;
            out.detail = format!("HTTP {code}, but the expected text is missing");
        }
    }
    out.cert_expires = cert_expires;
    out
}

fn http_error(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        return "Timed out".into();
    }
    // The useful part (refused, bad certificate) is at the end of the chain.
    let mut cause: &dyn std::error::Error = e;
    while let Some(next) = cause.source() {
        cause = next;
    }
    let text = cause.to_string();
    if text.to_lowercase().contains("certificate") { format!("The TLS certificate is not trusted: {text}") } else { text }
}

pub fn cert_expiry(der: &[u8]) -> Option<i64> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).ok()?;
    Some(cert.validity().not_after.timestamp() * 1000)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Transition {
    None,
    Failed,
    Recovered,
}

/// Several consecutive failures are needed before a target counts as down.
pub fn transition(status: &str, failures: u32, ok: bool, threshold: u8) -> (&'static str, u32, Transition) {
    if ok {
        return ("up", 0, if status == "down" { Transition::Recovered } else { Transition::None });
    }
    let failures = failures.saturating_add(1);
    if status == "down" {
        ("down", failures, Transition::None)
    } else if failures >= u32::from(threshold) {
        ("down", failures, Transition::Failed)
    } else {
        ("degraded", failures, Transition::None)
    }
}

struct Finished {
    id: String,
    check: Check,
}

/// Run the check, retrying quickly before calling it a failure.
async fn execute(core: &Core, m: &Monitor) -> Result<Check> {
    let device_ip = match &m.device_id {
        Some(id) if m.target.is_empty() => {
            let id = id.clone();
            core.db.run(move |c| devices::get(c, &id)).await?.primary_ip().and_then(|i| i.parse().ok())
        }
        _ => None,
    };
    let mut p = probe(&core.http, m, device_ip).await;
    for _ in 0..m.retries {
        if p.ok {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        p = probe(&core.http, m, device_ip).await;
    }
    Ok(Check { ts: now(), ok: p.ok, ms: p.ms, loss: p.loss, detail: p.detail, cert_expires: p.cert_expires })
}

fn save(c: &rusqlite::Connection, done: &[Finished], warn_days: u32) -> Result<Vec<Draft>> {
    let mut drafts = Vec::new();
    for f in done {
        // Deleted or paused while the check was running.
        let Ok(m) = store::get(c, &f.id) else { continue };
        if !m.enabled {
            continue;
        }
        let k = &f.check;
        let (status, failures, change) = transition(&m.status, m.failures, k.ok, m.fail_threshold);
        store::record(c, &m.id, k)?;
        let since = (status != m.status).then_some(k.ts);
        store::set_state(c, &m.id, status, since, failures, k)?;
        let exposure = m.options.expect_closed;
        match change {
            Transition::Failed => {
                store::open_outage(c, "monitor", Some(&m.id), k.ts, &k.detail)?;
                let (kind, title) = if exposure {
                    ("exposure_changed", format!("{}: port {} is now open", m.name, m.port.unwrap_or(0)))
                } else {
                    ("service_failed", format!("{} is down", m.name))
                };
                drafts.push(
                    Draft::new(kind, title, format!("{} (after {failures} failed checks)", k.detail))
                        .monitor(&m.id, m.device_id.as_deref()),
                );
            }
            Transition::Recovered => {
                let lasted = store::close_outage(c, "monitor", Some(&m.id), k.ts)?;
                let kind = if exposure { "exposure_changed" } else { "service_recovered" };
                let title = if exposure { format!("{}: the port is closed again", m.name) } else { format!("{} has recovered", m.name) };
                drafts.push(
                    Draft::new(kind, title, lasted.map(|ms| format!("Down for {}", human_duration(ms))).unwrap_or_default())
                        .monitor(&m.id, m.device_id.as_deref()),
                );
            }
            Transition::None => {}
        }
        if let Some(exp) = k.cert_expires.filter(|e| *e - k.ts < i64::from(warn_days) * 86_400_000) {
            // Once per day, not once per check.
            let recent: Option<i64> = c
                .query_row(
                    "SELECT id FROM events WHERE kind='cert_expiring' AND monitor_id=?1 AND ts>?2 LIMIT 1",
                    rusqlite::params![m.id, k.ts - 86_400_000],
                    |r| r.get(0),
                )
                .optional()?;
            if recent.is_none() {
                let days = (exp - k.ts) / 86_400_000;
                let title = if exp <= k.ts {
                    format!("The certificate for {} has expired", m.name)
                } else {
                    format!("The certificate for {} expires in {days} days", m.name)
                };
                drafts.push(Draft::new("cert_expiring", title, m.target.clone()).monitor(&m.id, m.device_id.as_deref()));
            }
        }
        if m.kind == MonitorKind::Icmp
            && k.ok
            && let Some(d) = &m.device_id
        {
            c.execute(
                "UPDATE devices SET status='online',misses=0,last_seen=?2,last_latency=?3 WHERE id=?1",
                rusqlite::params![d, k.ts, k.ms],
            )?;
        }
    }
    Ok(drafts)
}

pub fn human_duration(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {}s", s / 60, s % 60),
        3600..86_400 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        _ => format!("{}d {}h", s / 86_400, s % 86_400 / 3600),
    }
}

pub async fn run(core: Arc<Core>) {
    let (tx, rx) = mpsc::channel::<Finished>(256);
    let writer = tokio::spawn(write_results(core.clone(), rx));
    let limit = Arc::new(Semaphore::new(core.settings().monitor_concurrency as usize));
    let running: Arc<Mutex<HashSet<String>>> = Arc::default();
    let mut due: HashMap<String, Instant> = HashMap::new();
    let mut monitors: Vec<Monitor> = Vec::new();
    let mut stale = true;
    loop {
        if stale {
            match core.db.run(store::list_plain).await {
                Ok(m) => {
                    monitors = m.into_iter().filter(|m| m.enabled).collect();
                    due.retain(|id, _| monitors.iter().any(|m| &m.id == id));
                }
                Err(e) => log::error!("Could not load monitors: {e}"),
            }
        }
        let net = core.net();
        if core.settings().onboarded && !core.is_settling() && net.active.is_some() {
            let here = net.network.map(|n| n.id);
            for (i, m) in monitors.iter().enumerate() {
                // A monitor for a device at home must not report an outage from the office.
                if m.network_id.is_some() && m.network_id != here {
                    continue;
                }
                let at = Instant::now();
                // Spread first checks out so launch does not produce a burst.
                let next = *due.entry(m.id.clone()).or_insert_with(|| at + Duration::from_millis(250 * (i as u64 % 40)));
                if at < next || !running.lock().unwrap().insert(m.id.clone()) {
                    continue;
                }
                due.insert(m.id.clone(), at + Duration::from_secs(m.interval_secs.into()));
                let (core, m, tx, limit, running) = (core.clone(), m.clone(), tx.clone(), limit.clone(), running.clone());
                tokio::spawn(async move {
                    let permit = limit.acquire().await;
                    core.active_checks.fetch_add(1, Ordering::Relaxed);
                    let r = tokio::select! {
                        () = core.shutdown.cancelled() => None,
                        r = execute(&core, &m) => Some(r),
                    };
                    core.active_checks.fetch_sub(1, Ordering::Relaxed);
                    drop(permit);
                    running.lock().unwrap().remove(&m.id);
                    match r {
                        // Results from a network that vanished mid-check say nothing about the target.
                        Some(Ok(_)) if core.is_settling() => {}
                        Some(Ok(check)) => drop(tx.send(Finished { id: m.id, check }).await),
                        Some(Err(e)) => log::warn!("Monitor {}: {e}", m.name),
                        None => {}
                    }
                });
            }
        }
        stale = tokio::select! {
            () = core.shutdown.cancelled() => break,
            () = core.monitors_changed.notified() => true,
            () = tokio::time::sleep(Duration::from_secs(1)) => false,
        };
    }
    drop(tx);
    let _ = writer.await;
}

/// Collects finished checks and writes them in batches.
async fn write_results(core: Arc<Core>, mut rx: mpsc::Receiver<Finished>) {
    let mut batch = Vec::new();
    while rx.recv_many(&mut batch, 128).await > 0 {
        let warn_days = core.settings().cert_warn_days;
        let done = std::mem::take(&mut batch);
        match core.db.run(move |c| save(c, &done, warn_days)).await {
            Ok(drafts) => {
                core.sink.emit("monitors", Value::Null);
                core.record(drafts).await;
            }
            Err(e) => log::error!("Could not save checks: {e}"),
        }
        // Lets quick successive results share a transaction. Skipped at shutdown.
        if !core.shutdown.is_cancelled() {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}

/// Run a monitor once on request, without recording it.
pub async fn test(core: &Core, mut input: MonitorInput) -> Result<Value> {
    validate(&mut input)?;
    let m = Monitor {
        id: String::new(),
        name: input.name,
        kind: input.kind,
        target: input.target,
        port: input.port,
        device_id: input.device_id,
        network_id: None,
        enabled: true,
        interval_secs: input.interval_secs,
        timeout_ms: input.timeout_ms,
        retries: 0,
        fail_threshold: 1,
        options: input.options,
        status: String::new(),
        status_since: None,
        failures: 0,
        last_check: None,
        last_ok: None,
        last_ms: None,
        last_detail: String::new(),
        cert_expires: None,
        uptime_24h: None,
        uptime_30d: None,
    };
    let c = execute(core, &m).await?;
    Ok(json!({ "ok": c.ok, "ms": c.ms, "loss": c.loss, "detail": c.detail, "certExpires": c.cert_expires }))
}

/// Which network a monitor belongs to: local targets only make sense where they were created.
pub fn home_network(m: &MonitorInput, network: Option<&Network>) -> Option<String> {
    let host = if m.kind == MonitorKind::Http {
        reqwest::Url::parse(&m.target).ok().and_then(|u| u.host_str().map(|h| h.trim_matches(['[', ']']).to_string())).unwrap_or_default()
    } else {
        parse_endpoint(&m.target).map(|e| e.0).unwrap_or_else(|_| m.target.clone())
    };
    let local = m.device_id.is_some()
        || host.ends_with(".local")
        || host.parse::<IpAddr>().is_ok_and(|ip| bakunet_netcore::scope::is_local(ip) && !ip.is_loopback());
    network.filter(|_| local).map(|n| n.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn input(kind: MonitorKind, target: &str, port: Option<u16>) -> MonitorInput {
        MonitorInput {
            id: None,
            name: "t".into(),
            kind,
            target: target.into(),
            port,
            device_id: None,
            enabled: true,
            interval_secs: 60,
            timeout_ms: 2000,
            retries: 0,
            fail_threshold: 2,
            options: Default::default(),
        }
    }

    #[test]
    fn states() {
        assert_eq!(transition("up", 0, false, 3), ("degraded", 1, Transition::None));
        assert_eq!(transition("degraded", 2, false, 3), ("down", 3, Transition::Failed));
        assert_eq!(transition("down", 3, false, 3), ("down", 4, Transition::None));
        assert_eq!(transition("down", 9, true, 3), ("up", 0, Transition::Recovered));
        assert_eq!(transition("degraded", 1, true, 3), ("up", 0, Transition::None));
        assert_eq!(transition("pending", 0, false, 1), ("down", 1, Transition::Failed));
    }

    #[test]
    fn validation() {
        let ok = |m: MonitorInput| validate(&mut { m }).is_ok();
        assert!(ok(input(MonitorKind::Tcp, "10.0.0.1", Some(22))));
        assert!(!ok(input(MonitorKind::Tcp, "10.0.0.1", None)));
        assert!(!ok(input(MonitorKind::Icmp, "a; rm -rf /", None)));
        assert!(!ok(input(MonitorKind::Icmp, "", None)));
        assert!(ok(input(MonitorKind::Http, "https://example.com/health", None)));
        assert!(!ok(input(MonitorKind::Http, "example.com", None)));
        assert!(!ok(input(MonitorKind::Dns, "dns.example", None)));
        assert_eq!(parse_statuses("200-299, 401").unwrap(), vec![(200, 299), (401, 401)]);
        for bad in ["", "abc", "99", "300-200", "200-900"] {
            assert!(parse_statuses(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn local_targets_belong_to_their_network() {
        let n = Network { id: "n1".into(), name: String::new(), gateway_ip: None, gateway_mac: None, cidr: String::new(), last_seen: 0 };
        let home = |k, t: &str| home_network(&input(k, t, None), Some(&n));
        assert!(
            home(MonitorKind::Icmp, "10.0.0.9").is_some()
                && home(MonitorKind::Http, "http://nas.local/").is_some()
                && home(MonitorKind::Http, "http://[fd00::1]:80/").is_some()
        );
        assert!(home(MonitorKind::Http, "https://example.com/").is_none() && home(MonitorKind::Tcp, "127.0.0.1").is_none());
    }

    /// Disposable HTTP server that answers every request the same way.
    async fn server(response: &'static str) -> u16 {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0; 1024];
                let _ = s.read(&mut b).await;
                let _ = s.write_all(response.as_bytes()).await;
            }
        });
        port
    }

    #[tokio::test]
    async fn http_checks_status_and_body() {
        let (core, _) = testing::core();
        let port = server("HTTP/1.1 503 Busy\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello").await;
        let mut m = input(MonitorKind::Http, &format!("http://127.0.0.1:{port}/"), None);
        let r = test(&core, m.clone()).await.unwrap();
        assert_eq!(r["ok"], false);
        assert!(r["detail"].as_str().unwrap().contains("503"));
        m.options.expected_status = "503".into();
        assert_eq!(test(&core, m.clone()).await.unwrap()["ok"], true);
        m.options.body_contains = "hello".into();
        assert_eq!(test(&core, m.clone()).await.unwrap()["ok"], true);
        m.options.body_contains = "absent".into();
        assert_eq!(test(&core, m).await.unwrap()["ok"], false);
    }

    #[tokio::test]
    async fn engine_reports_failure_then_recovery() {
        let (core, sink) = testing::core();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let m = core.db.with(|c| store::save(c, &input(MonitorKind::Tcp, "127.0.0.1", Some(addr.port())), None)).unwrap();
        let step = || async {
            let check = execute(&core, &m).await.unwrap();
            let drafts = core.db.with(|c| save(c, &[Finished { id: m.id.clone(), check }], 14)).unwrap();
            core.record(drafts).await;
            tokio::time::sleep(Duration::from_millis(3)).await;
            core.db.with(|c| store::get(c, &m.id)).unwrap().status
        };
        assert_eq!(step().await, "up");
        drop(l);
        assert_eq!(step().await, "degraded");
        assert_eq!(step().await, "down");
        let _l = tokio::net::TcpListener::bind(addr).await.unwrap();
        assert_eq!(step().await, "up");
        assert_eq!(*sink.notes.lock().unwrap(), ["t is down", "t has recovered"]);
        let o = core.db.with(|c| store::outages(c, Some(&m.id), 0, 10)).unwrap();
        assert_eq!(o.len(), 1);
        assert!(o[0].ended_at.is_some());
        assert_eq!(core.db.with(|c| store::uptime(c, &m.id, 0)).unwrap(), Some(50.0));
    }

    #[tokio::test]
    async fn exposure_watch_alerts_when_a_port_opens() {
        let (core, _) = testing::core();
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut m = input(MonitorKind::Tcp, "127.0.0.1", Some(l.local_addr().unwrap().port()));
        m.options.expect_closed = true;
        assert_eq!(test(&core, m.clone()).await.unwrap()["ok"], false);
        drop(l);
        assert_eq!(test(&core, m).await.unwrap()["ok"], true);
    }

    #[test]
    fn certificate_warning_is_daily() {
        let db = crate::db::Db::memory().unwrap();
        db.with(|c| {
            let m = store::save(c, &input(MonitorKind::Http, "https://x.test/", None), None)?;
            let go = |days: i64| {
                let check = Check {
                    ts: now(),
                    ok: true,
                    ms: Some(1.0),
                    loss: None,
                    detail: String::new(),
                    cert_expires: Some(now() + days * 86_400_000 + 60_000),
                };
                save(c, &[Finished { id: m.id.clone(), check }], 14).unwrap()
            };
            assert!(go(30).is_empty());
            let d = go(5);
            assert_eq!(d[0].title, "The certificate for t expires in 5 days");
            c.execute(
                "INSERT INTO events(ts,kind,severity,monitor_id,title) VALUES(?1,'cert_expiring','warning',?2,'')",
                rusqlite::params![now(), m.id],
            )?;
            assert!(go(5).is_empty());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn durations() {
        assert_eq!([500, 61_000, 3_720_000, 90_000_000].map(human_duration), ["0s", "1m 1s", "1h 2m", "1d 1h"]);
    }
}
