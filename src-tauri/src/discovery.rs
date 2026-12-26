//! Device discovery on authorized ranges, using ordinary traffic and standard user privileges.

use crate::{
    core::Core,
    error::{AppError, ErrorKind, Result},
    identify::Hints,
    models::*,
    reconcile::{self, Sighting},
};
use bakunet_netcore::{
    NetError, dns,
    icmp::{self, Outcome as Ping, Probe},
    iface::Iface,
    mdns,
    neighbors::{self, NeighborState},
    scope::is_local,
    ssdp, tcp,
};
use futures::{StreamExt, stream};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::IpAddr,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Every address in the authorized ranges.
    Full,
    /// Known devices plus whatever announces itself.
    Quick,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub scanned: usize,
    pub responded: usize,
    pub new_devices: usize,
    pub warnings: Vec<String>,
}

pub const JOB: &str = "discovery";
/// Ports tried once each on hosts that ignore ICMP. Any answer, even a refusal, proves presence.
static FALLBACK_PORTS: &[u16] = &[443, 80, 22, 445];

struct Running<'a>(&'a Core);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.discovering.store(false, Ordering::SeqCst);
        self.0.sink.emit("discovery", json!({ "phase": "idle" }));
    }
}

pub async fn run(core: &Core, mode: Mode) -> Result<Summary> {
    if core.discovering.swap(true, Ordering::SeqCst) {
        return Err(AppError::new(ErrorKind::Conflict, "Discovery is already running"));
    }
    let _running = Running(core);
    let job = core.start_job(JOB)?;
    let network = core.network()?;
    let started = now();
    let result = tokio::select! {
        () = job.token.cancelled() => Err(AppError::cancelled()),
        r = scan(core, &network, mode) => r,
    };
    let (outcome, sum) = match &result {
        Ok(s) => ("completed".to_string(), s.clone()),
        Err(e) => (e.message.clone(), Summary { scanned: 0, responded: 0, new_devices: 0, warnings: vec![] }),
    };
    let label = if mode == Mode::Full { "full" } else { "quick" };
    let write = core.db.run(move |c| {
        c.execute(
            "INSERT INTO discovery_runs(network_id,started_at,finished_at,mode,scanned,responded,new_devices,outcome) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![network.id, started, now(), label, sum.scanned as i64, sum.responded as i64, sum.new_devices as i64, outcome],
        )?;
        Ok(())
    });
    if let Err(e) = write.await {
        log::error!("Could not save the discovery run: {e}");
    }
    core.sink.emit("devices", Value::Null);
    result
}

async fn scan(core: &Core, network: &Network, mode: Mode) -> Result<Summary> {
    let s = core.settings();
    let scope = core.authorized_scope().await?;
    if scope.is_empty() {
        return Err(AppError::validation("Authorize a network range before running discovery"));
    }
    let iface = core.net().active.ok_or_else(|| AppError::network("This computer is not connected to a network"))?;
    let own: HashSet<IpAddr> = iface.ipv4.iter().chain(&iface.ipv6).map(|a| a.ip).collect();
    let mut warnings = Vec::new();

    let nid = network.id.clone();
    let known: HashSet<IpAddr> = core
        .db
        .run(move |c| crate::db::devices::list(c, &nid))
        .await?
        .iter()
        .filter(|d| !d.archived)
        .flat_map(|d| d.addresses.iter().filter(|a| a.current).filter_map(|a| a.ip.parse().ok()))
        .filter(|ip: &IpAddr| ip.is_ipv4() && scope.contains(*ip))
        .collect();
    let cached: HashSet<IpAddr> =
        neighbors::table().await.unwrap_or_default().iter().map(|n| n.ip).filter(|ip| ip.is_ipv4() && scope.contains(*ip)).collect();
    let mut targets: Vec<IpAddr> = match mode {
        Mode::Full => {
            scope.sweep_targets().into_iter().map(IpAddr::V4).chain(known.iter().copied()).collect::<BTreeSet<_>>().into_iter().collect()
        }
        Mode::Quick => known.union(&cached).copied().collect(),
    };
    targets.retain(|t| !own.contains(t));

    let listen = Duration::from_secs(5);
    let v4 = iface.ipv4.iter().find_map(|a| if let IpAddr::V4(v) = a.ip { Some(v) } else { None });
    let (swept, mdns_found, ssdp_found, _) = tokio::join!(
        sweep(core, &targets, s.discovery_concurrency as usize, Duration::from_millis(s.discovery_timeout_ms.into())),
        async { if s.use_mdns { Some(mdns::discover(&iface.name, listen).await) } else { None } },
        async {
            match v4 {
                Some(ip) if s.use_ssdp => Some(ssdp::discover(ip, listen).await),
                _ => None,
            }
        },
        // Makes IPv6 hosts appear in the neighbour table. The answers themselves are not needed.
        async { icmp::ping_all_nodes_v6(iface.index, Duration::from_secs(2)).await.ok() },
    );
    let (mut alive, icmp_error) = swept?;
    if let Some(e) = &icmp_error {
        warnings.push(e.clone());
    }
    *core.icmp_error.lock().unwrap() = icmp_error.clone();

    let table = neighbors::table().await.unwrap_or_default();
    if s.use_tcp_fallback {
        let silent: HashSet<IpAddr> = targets.iter().copied().filter(|t| !alive.contains_key(t)).collect();
        // Hosts with a hint of life get a few ports. Without a neighbour table there are no hints,
        // so a full sweep asks each remaining address once, on one port.
        let hinted: HashSet<IpAddr> = table.iter().map(|n| n.ip).chain(known.iter().copied()).filter(|ip| silent.contains(ip)).collect();
        let blind = table.is_empty() && mode == Mode::Full;
        let probes: Vec<(IpAddr, usize)> = silent
            .iter()
            .filter_map(|ip| {
                if hinted.contains(ip) {
                    Some((*ip, FALLBACK_PORTS.len()))
                } else if blind {
                    Some((*ip, 1))
                } else {
                    None
                }
            })
            .collect();
        progress(core, "reachability", 0, probes.len(), alive.len());
        let timeout = Duration::from_millis(s.discovery_timeout_ms.into());
        let found: Vec<Option<IpAddr>> = stream::iter(probes)
            .map(|(ip, ports)| answers_tcp(ip, ports, timeout))
            .buffer_unordered(s.discovery_concurrency as usize)
            .collect()
            .await;
        for ip in found.into_iter().flatten() {
            alive.insert(ip, None);
        }
    }

    let mut sightings = assemble(&iface, &alive, &table);
    match mdns_found {
        Some(Ok(list)) => sightings.extend(list.into_iter().map(from_mdns)),
        Some(Err(e)) => warnings.push(e.to_string()),
        None => {}
    }
    match ssdp_found {
        Some(Ok(map)) => sightings.extend(map.into_iter().map(|(ip, d)| from_ssdp(ip, d))),
        Some(Err(e)) => warnings.push(e.to_string()),
        None => {}
    }
    if table.is_empty() && alive.len() > 1 {
        warnings.push(hidden_addresses_note().into());
    }
    if alive.is_empty() && !targets.is_empty() && cfg!(target_os = "macos") {
        warnings.push("Nothing answered, not even the router. Check that BakuNet is allowed under System Settings > Privacy & Security > Local Network.".into());
    }
    progress(core, "names", 0, 0, alive.len());
    sightings.extend(
        reverse_names(
            &iface,
            sightings.iter().flat_map(|s| s.ips.iter().copied()).filter(|ip| ip.is_ipv4() && scope.contains(*ip)).collect(),
        )
        .await,
    );

    let (nid, ifname) = (network.id.clone(), iface.name.clone());
    let offline_after = s.offline_after_misses;
    let outcome = core
        .db
        .run(move |c| {
            let ctx =
                reconcile::Context { network_id: &nid, iface: &ifname, scope: &scope, ts: now(), offline_after, counts_as_scan: true };
            reconcile::reconcile(c, &ctx, sightings)
        })
        .await?;
    for w in &warnings {
        log::warn!("Discovery: {w}");
    }
    let sum = Summary { scanned: targets.len(), responded: outcome.responded, new_devices: outcome.new_devices, warnings };
    core.record(outcome.events).await;
    Ok(sum)
}

/// Try the first `ports` fallback ports in turn.
async fn answers_tcp(ip: IpAddr, ports: usize, timeout: Duration) -> Option<IpAddr> {
    for p in &FALLBACK_PORTS[..ports] {
        if tcp::connect((ip, *p).into(), timeout).await.host_answered() {
            return Some(ip);
        }
    }
    None
}

pub fn hidden_addresses_note() -> &'static str {
    if cfg!(target_os = "macos") {
        "macOS is hiding hardware (MAC) addresses from this app, so devices are identified by name and IP address and manufacturers are not shown."
    } else {
        "The operating system's neighbour table is empty, so hardware (MAC) addresses are not available."
    }
}

fn progress(core: &Core, phase: &str, done: usize, total: usize, found: usize) {
    core.sink.emit("discovery", json!({ "phase": phase, "done": done, "total": total, "found": found }));
}

type Alive = HashMap<IpAddr, Option<f64>>;

/// Ping every target once. A permission problem is reported once and ends the ICMP attempt.
async fn sweep(core: &Core, targets: &[IpAddr], concurrency: usize, timeout: Duration) -> Result<(Alive, Option<String>)> {
    let mut alive = Alive::new();
    let mut denied = None;
    let mut results = stream::iter(targets.iter().copied())
        .map(|ip| async move { (ip, icmp::ping(Probe::new(ip, timeout)).await) })
        .buffer_unordered(concurrency);
    let mut last = Instant::now();
    let mut done = 0;
    progress(core, "sweep", 0, targets.len(), 0);
    while let Some((ip, r)) = results.next().await {
        done += 1;
        match r {
            Ok(Ping::Reply { ms, .. }) => {
                alive.insert(ip, Some(ms));
            }
            Ok(_) => {}
            Err(NetError::Permission(e)) => {
                denied = Some(e);
                break;
            }
            Err(e) => log::debug!("Ping {ip}: {e}"),
        }
        if last.elapsed() > Duration::from_millis(150) || done == targets.len() {
            last = Instant::now();
            progress(core, "sweep", done, targets.len(), alive.len());
        }
    }
    Ok((alive, denied))
}

fn assemble(iface: &Iface, alive: &Alive, table: &[neighbors::Neighbor]) -> Vec<Sighting> {
    let mut out = vec![Sighting {
        ips: iface.ipv4.iter().chain(&iface.ipv6).map(|a| a.ip).collect(),
        mac: iface.mac.clone(),
        hostname: hostname(),
        responded: true,
        sources: ["local"].into(),
        hints: Hints { is_self: true, ..Default::default() },
        ..Default::default()
    }];
    let gateway = |ip: &IpAddr| Some(*ip) == iface.gateway;
    out.extend(alive.iter().map(|(ip, ms)| Sighting {
        ips: [*ip].into(),
        latency: *ms,
        responded: true,
        sources: [if ms.is_some() { "icmp" } else { "tcp" }].into(),
        hints: Hints { is_gateway: gateway(ip), ..Default::default() },
        ..Default::default()
    }));
    let here = |n: &&neighbors::Neighbor| n.iface == iface.name || n.iface == iface.index.to_string();
    out.extend(table.iter().filter(here).map(|n| Sighting {
        ips: [n.ip].into(),
        mac: Some(n.mac.clone()),
        responded: n.state == NeighborState::Reachable,
        sources: [if n.ip.is_ipv4() { "arp" } else { "ndp" }].into(),
        hints: Hints { is_gateway: gateway(&n.ip), ..Default::default() },
        ..Default::default()
    }));
    out
}

fn hostname() -> Option<String> {
    let out = std::process::Command::new(if cfg!(target_os = "macos") { "/bin/hostname" } else { "hostname" }).output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    dns::validate_hostname(&name).is_ok().then_some(name)
}

fn from_mdns(d: mdns::MdnsDevice) -> Sighting {
    let kinds: BTreeSet<String> = d.services.iter().map(|s| s.kind.clone()).collect();
    // Randomly generated host names say nothing to a person. The advertised name does.
    let readable = d.txt.get("fn").cloned();
    let host = d.hostname.clone().map(|h| h.trim_end_matches(".local").to_string());
    Sighting {
        ips: d.addrs,
        hostname: match host {
            Some(h) if uuid::Uuid::parse_str(&h).is_ok() => readable.or(Some(h)),
            h => h,
        },
        hostname_is_own: true,
        responded: true,
        sources: ["mdns"].into(),
        hints: Hints {
            model: d.txt.get("model").or(d.txt.get("am")).or(d.txt.get("md")).cloned(),
            mdns: kinds.into_iter().collect(),
            ..Default::default()
        },
        services: d
            .services
            .into_iter()
            .map(|s| DeviceService { name: s.kind, port: s.port, source: "mdns".into(), detail: s.instance, last_seen: 0 })
            .collect(),
        ..Default::default()
    }
}

fn from_ssdp(ip: IpAddr, d: ssdp::SsdpDevice) -> Sighting {
    let detail =
        [d.friendly_name.as_deref(), d.manufacturer.as_deref(), d.model.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(", ");
    Sighting {
        ips: [ip].into(),
        hostname: d.friendly_name,
        responded: true,
        sources: ["ssdp"].into(),
        hints: Hints { model: d.model, upnp_type: d.device_type, upnp_server: d.server, ..Default::default() },
        services: vec![DeviceService { name: "UPnP".into(), port: 1900, source: "upnp".into(), detail, last_seen: 0 }],
        ..Default::default()
    }
}

/// Ask only resolvers on the local network. Sending internal addresses to an internet provider's
/// resolver would leak the inventory and could not return a useful answer.
async fn reverse_names(iface: &Iface, ips: BTreeSet<IpAddr>) -> Vec<Sighting> {
    let servers: BTreeSet<IpAddr> =
        iface.dns.iter().copied().chain(iface.gateway).filter(|ip| is_local(*ip) && !ip.is_loopback() && ip.is_ipv4()).collect();
    let timeout = Duration::from_millis(1000);
    for server in servers.into_iter().take(2) {
        let Ok(r) = dns::Resolver::server(server, 53, timeout) else { continue };
        // A server that cannot answer one query will not answer hundreds.
        let Some(first) = ips.iter().next() else { break };
        if r.lookup(&dns::reverse_name(*first), dns::Kind::Ptr).await.is_err() {
            continue;
        }
        let r = &r;
        return stream::iter(ips.iter().copied())
            .map(|ip| async move { r.reverse(ip).await.map(|n| (ip, n)) })
            .buffer_unordered(8)
            .filter_map(|x| async { x })
            .map(|(ip, name)| Sighting { ips: [ip].into(), hostname: Some(name), sources: ["dns"].into(), ..Default::default() })
            .collect()
            .await;
    }
    vec![]
}

/// Automatic discovery: quick scans on the configured interval, with periodic full sweeps.
pub async fn schedule(core: Arc<Core>) {
    let mut last: Option<Instant> = None;
    let mut count: u32 = 0;
    loop {
        tokio::select! {
            () = core.shutdown.cancelled() => return,
            () = core.discover_soon.notified() => last = None,
            () = tokio::time::sleep(Duration::from_secs(15)) => {}
        }
        let s = core.settings();
        let due = last.is_none_or(|t| t.elapsed() >= Duration::from_secs(u64::from(s.discovery_interval_mins) * 60));
        if !s.auto_discovery || !s.onboarded || !due || core.is_settling() || core.net().network.is_none() {
            continue;
        }
        if core.authorized_scope().await.map_or(true, |s| s.is_empty()) {
            continue;
        }
        let mode = if count.is_multiple_of(s.full_sweep_every) { Mode::Full } else { Mode::Quick };
        match run(&core, mode).await {
            Ok(r) => log::info!("Automatic {mode:?} discovery: {} responded, {} new", r.responded, r.new_devices),
            Err(e) if matches!(e.kind, ErrorKind::Conflict | ErrorKind::Cancelled) => {}
            Err(e) => log::warn!("Automatic discovery failed: {e}"),
        }
        count = count.wrapping_add(1);
        last = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;

    #[tokio::test]
    async fn refuses_to_scan_without_authorization() {
        let (core, _) = testing::core();
        assert!(run(&core, Mode::Full).await.is_err(), "no network");
        core.fake_network("10.0.0.0/24");
        let e = run(&core, Mode::Full).await.unwrap_err();
        assert!(e.message.contains("Authorize"), "{e}");
        assert!(!core.discovering.load(Ordering::SeqCst) && core.running_jobs().is_empty());
    }

    #[test]
    fn mdns_names() {
        let mk = |h: &str| mdns::MdnsDevice {
            hostname: Some(h.into()),
            txt: [("fn".to_string(), "Living Room TV".to_string())].into(),
            ..Default::default()
        };
        assert_eq!(from_mdns(mk("88609a9e-d8ef-fb2e-0ac6-9d08f0fe50c5.local")).hostname.as_deref(), Some("Living Room TV"));
        assert_eq!(from_mdns(mk("nas.local")).hostname.as_deref(), Some("nas"));
    }
}
