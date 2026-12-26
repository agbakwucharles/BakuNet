//! Commands the UI may call. Each validates its input: the UI is not a trust boundary.

use crate::{
    connectivity,
    core::Core,
    db::{devices, history, monitors, topology},
    discovery,
    error::{AppError, ErrorKind, Result},
    integrations, launch,
    models::*,
    monitor, reports,
    settings::Settings,
};
use bakunet_netcore::{
    dns,
    icmp::{self, Probe},
    ports, scope, tcp, trace,
};
use ipnet::IpNet;
use rusqlite::params;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::Duration,
};
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type Cx<'a> = State<'a, Arc<Core>>;

fn since(hours: u32) -> i64 {
    now() - i64::from(hours.clamp(1, 24 * 1825)) * 3_600_000
}

// ---- Application -------------------------------------------------------------------------------

#[tauri::command]
pub fn app_info(core: Cx) -> Value {
    let net = core.net();
    let hidden = net.active.as_ref().is_some_and(|i| i.mac_hidden);
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "os": std::env::consts::OS,
        "icmpError": *core.icmp_error.lock().unwrap(),
        "macHidden": hidden,
        "macNote": hidden.then(discovery::hidden_addresses_note),
    })
}

#[tauri::command]
pub fn settings_get(core: Cx) -> Settings {
    core.settings()
}

#[tauri::command]
pub async fn settings_set(core: Cx<'_>, settings: Settings) -> Result<Settings> {
    core.update_settings(settings).await
}

// The file is chosen in a dialog opened by the backend, so the UI never supplies a path.
async fn pick_save<R: Runtime>(app: &AppHandle<R>, name: &str, ext: &'static str) -> Result<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut d = app.dialog().file().set_file_name(name).add_filter(ext.to_uppercase(), &[ext]);
    if let Some(w) = app.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    d.save_file(move |p| drop(tx.send(p)));
    rx.await.ok().flatten().and_then(|p| p.into_path().ok()).ok_or_else(AppError::cancelled)
}

async fn pick_open<R: Runtime>(app: &AppHandle<R>, label: &str, ext: &'static [&'static str]) -> Result<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut d = app.dialog().file().add_filter(label, ext);
    if let Some(w) = app.get_webview_window("main") {
        d = d.set_parent(&w);
    }
    d.pick_file(move |p| drop(tx.send(p)));
    rx.await.ok().flatten().and_then(|p| p.into_path().ok()).ok_or_else(AppError::cancelled)
}

async fn write_file(path: PathBuf, data: Vec<u8>) -> Result<String> {
    let shown = path.display().to_string();
    tokio::task::spawn_blocking(move || std::fs::write(path, data)).await.map_err(|e| AppError::internal(e.to_string()))??;
    Ok(shown)
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn build_config(settings: &Settings, all: &[Monitor]) -> Value {
    let list: Vec<Value> = all
        .iter()
        .filter(|m| m.device_id.is_none())
        .map(|m| json!({ "name": m.name, "kind": m.kind, "target": m.target, "port": m.port, "enabled": m.enabled, "intervalSecs": m.interval_secs, "timeoutMs": m.timeout_ms, "retries": m.retries, "failThreshold": m.fail_threshold, "options": m.options }))
        .collect();
    json!({ "format": "bakunet-config", "version": 1, "settings": settings, "monitors": list })
}

#[tauri::command]
pub async fn config_export<R: Runtime>(app: AppHandle<R>, core: Cx<'_>) -> Result<String> {
    let all = core.db.run(monitors::list_plain).await?;
    let text = serde_json::to_string_pretty(&build_config(&core.settings(), &all))?;
    write_file(pick_save(&app, &format!("bakunet-config-{}.json", stamp()), "json").await?, text.into_bytes()).await
}

#[derive(Deserialize)]
struct ConfigFile {
    format: String,
    version: u32,
    settings: Settings,
    #[serde(default)]
    monitors: Vec<MonitorInput>,
}

/// Returns how many monitors were added.
pub async fn apply_config(core: &Core, text: &str) -> Result<usize> {
    let f: ConfigFile = serde_json::from_str(text).map_err(|_| AppError::validation("That is not a BakuNet configuration file"))?;
    if f.format != "bakunet-config" || f.version != 1 {
        return Err(AppError::validation("That configuration file is not supported"));
    }
    let current = core.settings();
    // Setup and consent are decisions made on this computer. A file cannot make them.
    let merged = Settings {
        onboarded: current.onboarded,
        public_ip_consent: current.public_ip_consent,
        internet_check: current.internet_check,
        auto_discovery: current.auto_discovery,
        ..f.settings
    };
    let mut list = f.monitors;
    for m in &mut list {
        (m.id, m.device_id) = (None, None);
        monitor::validate(m)?;
    }
    let network = core.net().network;
    let added = core
        .db
        .run(move |c| {
            let existing = monitors::list_plain(c)?;
            let mut n = 0;
            for m in list.iter().filter(|m| !existing.iter().any(|e| e.name == m.name && e.target == m.target && e.port == m.port)) {
                monitors::save(c, m, monitor::home_network(m, network.as_ref()).as_deref())?;
                n += 1;
            }
            Ok(n)
        })
        .await?;
    core.update_settings(merged).await?;
    core.monitors_changed.notify_one();
    core.sink.emit("monitors", Value::Null);
    Ok(added)
}

#[tauri::command]
pub async fn config_import<R: Runtime>(app: AppHandle<R>, core: Cx<'_>) -> Result<usize> {
    let path = pick_open(&app, "BakuNet configuration", &["json"]).await?;
    if std::fs::metadata(&path)?.len() > 5_000_000 {
        return Err(AppError::validation("That file is too large to be a configuration"));
    }
    apply_config(&core, &std::fs::read_to_string(path)?).await
}

// ---- Network and authorized ranges -------------------------------------------------------------

#[tauri::command]
pub async fn network_state(core: Cx<'_>) -> Result<Value> {
    let net = core.net();
    let id = net.network.as_ref().map(|n| n.id.clone());
    let ranges = match id {
        Some(id) => core.db.run(move |c| devices::list_ranges(c, Some(&id))).await?,
        None => vec![],
    };
    let suggested = net.active.as_ref().and_then(|i| i.primary_subnet()).map(|n| n.to_string());
    Ok(
        json!({ "interfaces": net.ifaces, "active": net.active, "network": net.network, "ranges": ranges, "suggested": suggested, "discovering": core.discovering.load(Ordering::SeqCst) }),
    )
}

#[tauri::command]
pub async fn networks_list(core: Cx<'_>) -> Result<Vec<Network>> {
    core.db.run(devices::list_networks).await
}

#[tauri::command]
pub async fn network_rename(core: Cx<'_>, id: String, name: String) -> Result<()> {
    let name: String = name.trim().chars().take(80).collect();
    if name.is_empty() {
        return Err(AppError::validation("Enter a name"));
    }
    core.db.run(move |c| Ok(c.execute("UPDATE networks SET name=?2 WHERE id=?1", [id, name])?)).await?;
    core.refresh_network().await?;
    core.sink.emit("network", Value::Null);
    Ok(())
}

fn attached(core: &Core) -> Vec<IpNet> {
    core.net().ifaces.iter().flat_map(|i| i.subnets()).collect()
}

/// Validate a range and say how many addresses it covers, before the user agrees to it.
#[tauri::command]
pub fn range_check(core: Cx, cidr: String) -> Result<Value> {
    let net = scope::parse_range(&cidr, &attached(&core))?;
    Ok(json!({ "cidr": net.to_string(), "hosts": scope::Scope::new(vec![net]).sweep_targets().len() }))
}

async fn authorize(core: &Core, cidr: &str, confirmed: bool) -> Result<()> {
    if !confirmed {
        return Err(AppError::validation("Confirm that you are authorized to administer this range"));
    }
    let net = scope::parse_range(cidr, &attached(core))?.to_string();
    let id = core.network()?.id;
    log::info!("The user authorized discovery on {net}");
    core.db.run(move |c| devices::add_range(c, &id, &net, "")).await?;
    core.sink.emit("network", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn range_add(core: Cx<'_>, cidr: String, confirmed: bool) -> Result<()> {
    authorize(&core, &cidr, confirmed).await
}

#[tauri::command]
pub async fn range_toggle(core: Cx<'_>, id: String, enabled: bool) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("UPDATE ranges SET enabled=?2 WHERE id=?1", params![id, enabled])?)).await?;
    core.sink.emit("network", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn range_delete(core: Cx<'_>, id: String) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("DELETE FROM ranges WHERE id=?1", [id])?)).await?;
    core.sink.emit("network", Value::Null);
    Ok(())
}

/// Finish first-run setup with the choices the user made.
#[tauri::command]
pub async fn onboard(core: Cx<'_>, cidr: Option<String>, confirmed: bool, auto_discovery: bool, internet_check: bool) -> Result<()> {
    if let Some(c) = &cidr {
        authorize(&core, c, confirmed).await?;
    }
    core.update_settings(Settings { onboarded: true, auto_discovery: auto_discovery && cidr.is_some(), internet_check, ..core.settings() })
        .await?;
    Ok(())
}

// ---- Discovery and tasks -----------------------------------------------------------------------

#[tauri::command]
pub async fn discovery_start(core: Cx<'_>, mode: discovery::Mode) -> Result<discovery::Summary> {
    discovery::run(&core, mode).await
}

#[tauri::command]
pub async fn discovery_history(core: Cx<'_>) -> Result<Vec<DiscoveryRun>> {
    let id = core.network()?.id;
    core.db
        .run(move |c| {
            devices::collect(c, "SELECT id,started_at,finished_at,mode,scanned,responded,new_devices,outcome FROM discovery_runs WHERE network_id=?1 ORDER BY id DESC LIMIT 50", [id], |r| {
                Ok(DiscoveryRun { id: r.get(0)?, started_at: r.get(1)?, finished_at: r.get(2)?, mode: r.get(3)?, scanned: r.get(4)?, responded: r.get(5)?, new_devices: r.get(6)?, outcome: r.get(7)? })
            })
        })
        .await
}

#[tauri::command]
pub fn job_cancel(core: Cx, id: String) -> bool {
    core.cancel_job(&id)
}

#[tauri::command]
pub async fn tasks_list(core: Cx<'_>) -> Result<Value> {
    let s = core.settings();
    let (active, total): (i64, i64) = core
        .db
        .run(|c| Ok(c.query_row("SELECT count(*) FILTER (WHERE enabled), count(*) FROM monitors", [], |r| Ok((r.get(0)?, r.get(1)?)))?))
        .await?;
    Ok(json!({
        "jobs": core.running_jobs(), "activeChecks": core.active_checks.load(Ordering::Relaxed), "monitorsEnabled": active, "monitorsTotal": total,
        "autoDiscovery": s.auto_discovery, "discoveryIntervalMins": s.discovery_interval_mins, "internetCheck": s.internet_check, "paused": core.is_settling()
    }))
}

// ---- Devices -----------------------------------------------------------------------------------

#[tauri::command]
pub async fn devices_list(core: Cx<'_>) -> Result<Vec<Device>> {
    match core.net().network {
        Some(n) => core.db.run(move |c| devices::list(c, &n.id)).await,
        None => Ok(vec![]),
    }
}

#[tauri::command]
pub async fn device_get(core: Cx<'_>, id: String) -> Result<Device> {
    core.db.run(move |c| devices::get(c, &id)).await
}

#[tauri::command]
pub async fn device_add(core: Cx<'_>, device: ManualDevice) -> Result<Device> {
    let n = core.network()?;
    let d = core.db.run(move |c| devices::create_manual(c, &n.id, &device)).await?;
    core.sink.emit("devices", Value::Null);
    Ok(d)
}

#[tauri::command]
pub async fn device_update(core: Cx<'_>, id: String, patch: DevicePatch) -> Result<Device> {
    let d = core.db.run(move |c| devices::patch(c, &id, &patch)).await?;
    core.sink.emit("devices", Value::Null);
    Ok(d)
}

#[tauri::command]
pub async fn device_delete(core: Cx<'_>, id: String) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("DELETE FROM devices WHERE id=?1", [id])?)).await?;
    core.sink.emit("devices", Value::Null);
    core.monitors_changed.notify_one();
    Ok(())
}

#[tauri::command]
pub async fn device_merge(core: Cx<'_>, into: String, from: String) -> Result<Device> {
    let d = core.db.run(move |c| devices::merge(c, &into, &from)).await?;
    core.sink.emit("devices", Value::Null);
    core.monitors_changed.notify_one();
    Ok(d)
}

#[tauri::command]
pub async fn devices_recognize_all(core: Cx<'_>) -> Result<usize> {
    let id = core.network()?.id;
    let n = core.db.run(move |c| Ok(c.execute("UPDATE devices SET recognized=1 WHERE network_id=?1 AND recognized=0", [id])?)).await?;
    core.sink.emit("devices", Value::Null);
    Ok(n)
}

#[tauri::command]
pub async fn device_reach(core: Cx<'_>, id: String, hours: u32) -> Result<Vec<Value>> {
    let rows = core.db.run(move |c| history::reach_series(c, &id, since(hours))).await?;
    Ok(rows.into_iter().map(|(ts, status, ms)| json!({ "ts": ts, "status": status, "ms": ms })).collect())
}

#[tauri::command]
pub async fn device_open_ssh(core: Cx<'_>, id: String) -> Result<()> {
    let d = core.db.run(move |c| devices::get(c, &id)).await?;
    let ip: IpAddr = d.primary_ip().and_then(|i| i.parse().ok()).ok_or_else(|| AppError::validation("This device has no known address"))?;
    let advertised = d.services.iter().find(|s| s.name == "SSH" || s.name == "_ssh._tcp").map(|s| s.port);
    launch::ssh(&core.settings().ssh_username, ip, d.ssh_port.or(advertised).unwrap_or(22))
}

#[tauri::command]
pub async fn device_open_web<R: Runtime>(app: AppHandle<R>, core: Cx<'_>, id: String) -> Result<()> {
    let d = core.db.run(move |c| devices::get(c, &id)).await?;
    let url = d.web_url.ok_or_else(|| AppError::validation("Set a web address for this device first"))?;
    let url = launch::validate_web_url(&url)?;
    app.opener().open_url(url.as_str(), None::<&str>).map_err(|e| AppError::internal(format!("The browser could not be opened: {e}")))
}

#[tauri::command]
pub async fn groups_list(core: Cx<'_>) -> Result<Vec<Group>> {
    core.db.run(devices::list_groups).await
}

#[tauri::command]
pub async fn group_save(core: Cx<'_>, id: Option<String>, name: String, collapsed: bool) -> Result<String> {
    let name: String = name.trim().chars().take(60).collect();
    if name.is_empty() {
        return Err(AppError::validation("Enter a group name"));
    }
    let id = id.unwrap_or_else(new_id);
    let out = id.clone();
    core.db
        .run(move |c| {
            Ok(c.execute(
                "INSERT INTO groups(id,name,collapsed) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET name=?2,collapsed=?3",
                params![id, name, collapsed],
            )?)
        })
        .await
        .map_err(|e| if e.kind == ErrorKind::Conflict { AppError::new(e.kind, "A group with that name already exists") } else { e })?;
    core.sink.emit("devices", Value::Null);
    Ok(out)
}

#[tauri::command]
pub async fn group_delete(core: Cx<'_>, id: String) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("DELETE FROM groups WHERE id=?1", [id])?)).await?;
    core.sink.emit("devices", Value::Null);
    Ok(())
}

// ---- Topology ----------------------------------------------------------------------------------

#[tauri::command]
pub async fn topology_get(core: Cx<'_>) -> Result<Value> {
    let Some(n) = core.net().network else { return Ok(json!({ "positions": [], "links": [] })) };
    core.db.run(move |c| Ok(json!({ "positions": topology::positions(c, &n.id)?, "links": topology::links(c, &n.id)? }))).await
}

#[tauri::command]
pub async fn topology_save_positions(core: Cx<'_>, positions: Vec<Position>) -> Result<()> {
    let n = core.network()?;
    core.db.run(move |c| topology::save_positions(c, &n.id, &positions)).await
}

#[tauri::command]
pub async fn topology_reset(core: Cx<'_>) -> Result<()> {
    let n = core.network()?;
    core.db.run(move |c| topology::clear_positions(c, &n.id)).await?;
    core.sink.emit("topology", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn topology_link_add(core: Cx<'_>, link: TopoLink) -> Result<()> {
    let n = core.network()?;
    core.db.run(move |c| topology::add_link(c, &n.id, &link)).await?;
    core.sink.emit("topology", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn topology_link_delete(core: Cx<'_>, id: String) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("DELETE FROM topo_links WHERE id=?1 AND provenance='manual'", [id])?)).await?;
    core.sink.emit("topology", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn topology_export<R: Runtime>(app: AppHandle<R>, request: tauri::ipc::Request<'_>) -> Result<String> {
    let tauri::ipc::InvokeBody::Raw(png) = request.body() else { return Err(AppError::validation("Expected image data")) };
    if !png.starts_with(b"\x89PNG\r\n\x1a\n") || png.len() > 50_000_000 {
        return Err(AppError::validation("That is not a PNG image"));
    }
    let data = png.clone();
    write_file(pick_save(&app, &format!("bakunet-topology-{}.png", stamp()), "png").await?, data).await
}

// ---- Monitors ----------------------------------------------------------------------------------

#[tauri::command]
pub async fn monitors_list(core: Cx<'_>) -> Result<Vec<Monitor>> {
    core.db.run(monitors::list).await
}

#[tauri::command]
pub async fn monitor_save(core: Cx<'_>, mut monitor: MonitorInput) -> Result<Monitor> {
    monitor::validate(&mut monitor)?;
    let home = monitor::home_network(&monitor, core.net().network.as_ref());
    let m = core.db.run(move |c| monitors::save(c, &monitor, home.as_deref())).await?;
    core.monitors_changed.notify_one();
    core.sink.emit("monitors", Value::Null);
    Ok(m)
}

#[tauri::command]
pub async fn monitor_delete(core: Cx<'_>, id: String) -> Result<()> {
    core.db.run(move |c| Ok(c.execute("DELETE FROM monitors WHERE id=?1", [id])?)).await?;
    core.monitors_changed.notify_one();
    core.sink.emit("monitors", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn monitor_toggle(core: Cx<'_>, id: String, enabled: bool) -> Result<()> {
    core.db
        .run(move |c| {
            c.execute("UPDATE outages SET ended_at=COALESCE((SELECT last_check FROM monitors WHERE id=?1),started_at) WHERE monitor_id=?1 AND ended_at IS NULL", [&id])?;
            c.execute("UPDATE monitors SET enabled=?2,status='pending',failures=0,status_since=NULL WHERE id=?1", params![id, enabled])?;
            Ok(())
        })
        .await?;
    core.monitors_changed.notify_one();
    core.sink.emit("monitors", Value::Null);
    Ok(())
}

#[tauri::command]
pub async fn monitor_test(core: Cx<'_>, monitor: MonitorInput) -> Result<Value> {
    monitor::test(&core, monitor).await
}

#[tauri::command]
pub async fn monitor_series(core: Cx<'_>, id: String, hours: u32) -> Result<Vec<Bucket>> {
    core.db.run(move |c| monitors::series(c, &id, since(hours), 160)).await
}

#[tauri::command]
pub async fn outages_list(core: Cx<'_>, monitor_id: Option<String>, hours: u32) -> Result<Vec<Outage>> {
    core.db.run(move |c| monitors::outages(c, monitor_id.as_deref(), since(hours), 200)).await
}

// ---- Bandwidth and connectivity ----------------------------------------------------------------

#[tauri::command]
pub fn bandwidth_live(core: Cx) -> Value {
    json!(core.bandwidth.lock().unwrap().ifaces)
}

#[tauri::command]
pub async fn bandwidth_history(core: Cx<'_>, iface: String, hours: u32) -> Result<Vec<BandwidthPoint>> {
    core.db.run(move |c| history::bandwidth(c, &iface, since(hours), 160)).await
}

#[tauri::command]
pub async fn bandwidth_usage(core: Cx<'_>, iface: String, monthly: bool) -> Result<Vec<UsageRow>> {
    core.db.run(move |c| history::usage(c, &iface, monthly)).await
}

#[tauri::command]
pub fn connectivity_get(core: Cx) -> connectivity::Status {
    core.connectivity.lock().unwrap().clone()
}

#[tauri::command]
pub async fn connectivity_check(core: Cx<'_>) -> Result<connectivity::Status> {
    Ok(connectivity::check(&core).await)
}

#[tauri::command]
pub async fn connectivity_history(core: Cx<'_>, hours: u32) -> Result<Vec<Value>> {
    let from = since(hours);
    let width = ((now() - from) / 160).max(1000);
    core.db
        .run(move |c| {
            devices::collect(
                c,
                "SELECT ts/?2*?2 b,avg(gateway_ms),avg(dns_ms),avg(internet_ms),sum(internet_ok=0),sum(gateway_ok=0),sum(dns_ok=0),count(*) FROM connectivity WHERE ts>=?1 GROUP BY b ORDER BY b",
                [from, width],
                |r| {
                    Ok(json!({ "ts": r.get::<_, i64>(0)?, "gatewayMs": r.get::<_, Option<f64>>(1)?, "dnsMs": r.get::<_, Option<f64>>(2)?, "internetMs": r.get::<_, Option<f64>>(3)?,
                        "internetFailed": r.get::<_, Option<i64>>(4)?, "gatewayFailed": r.get::<_, Option<i64>>(5)?, "dnsFailed": r.get::<_, Option<i64>>(6)?, "total": r.get::<_, i64>(7)? }))
                },
            )
        })
        .await
}

/// Contacts an external service, so it needs consent every time it runs.
#[tauri::command]
pub async fn public_ip(core: Cx<'_>) -> Result<Value> {
    let s = core.settings();
    if !s.public_ip_consent {
        return Err(AppError::new(ErrorKind::Permission, "Allow public address lookups in Settings first"));
    }
    let fail = |_| AppError::network("The public address service could not be reached");
    let resp = core.http.get(false).get(&s.public_ip_url).timeout(Duration::from_secs(8)).send().await.map_err(fail)?;
    let text = resp.text().await.map_err(fail)?;
    let ip: IpAddr = text.trim().parse().map_err(|_| AppError::network("The public address service gave an unexpected answer"))?;
    Ok(json!({ "ip": ip, "ts": now() }))
}

// ---- Diagnostics -------------------------------------------------------------------------------

/// Resolve what the user typed. `ip` pins a specific result when the host has several.
async fn target(host: &str) -> Result<IpAddr> {
    Ok(dns::resolve_host(host, Duration::from_secs(5)).await?[0])
}

fn scope_id(core: &Core, ip: IpAddr) -> u32 {
    match ip {
        IpAddr::V6(v) if scope::is_v6_link_local(v) => core.net().active.map_or(0, |i| i.index),
        _ => 0,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PingArgs {
    job: String,
    host: String,
    /// `None` runs until cancelled.
    count: Option<u32>,
    interval_ms: u32,
    timeout_ms: u32,
}

#[tauri::command]
pub async fn diag_ping(core: Cx<'_>, args: PingArgs) -> Result<icmp::Stats> {
    let job = core.start_job(&args.job)?;
    let ip = target(&args.host).await?;
    core.sink.emit("diag", json!({ "job": args.job, "type": "resolved", "ip": ip }));
    let mut probe = Probe::new(ip, Duration::from_millis(args.timeout_ms.clamp(200, 10_000).into()));
    probe.scope_id = scope_id(&core, ip);
    let mut tick = tokio::time::interval(Duration::from_millis(args.interval_ms.clamp(200, 60_000).into()));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut samples: Vec<Option<f64>> = Vec::new();
    // A day of continuous pinging at the default interval.
    let limit = args.count.unwrap_or(86_400).clamp(1, 86_400);
    while samples.len() < limit as usize {
        tokio::select! {
            () = job.token.cancelled() => break,
            _ = tick.tick() => {}
        }
        let r = tokio::select! {
            () = job.token.cancelled() => break,
            r = icmp::ping(probe) => r?,
        };
        samples.push(r.latency());
        core.sink.emit(
            "diag",
            json!({ "job": args.job, "type": "ping", "seq": samples.len(), "ts": now(), "result": r, "stats": icmp::stats(&samples) }),
        );
    }
    Ok(icmp::stats(&samples))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TraceArgs {
    job: String,
    host: String,
    max_hops: u8,
    timeout_ms: u32,
    /// 4, 6, or absent for whatever the host prefers.
    family: Option<u8>,
    resolve_names: bool,
}

#[tauri::command]
pub async fn diag_trace(core: Cx<'_>, args: TraceArgs) -> Result<Value> {
    let job = core.start_job(&args.job)?;
    let all = dns::resolve_host(&args.host, Duration::from_secs(5)).await?;
    let ip = match args.family {
        None => all[0],
        Some(f) => *all
            .iter()
            .find(|ip| ip.is_ipv6() == (f == 6))
            .ok_or_else(|| AppError::validation(format!("{} has no IPv{f} address", args.host)))?,
    };
    core.sink.emit("diag", json!({ "job": args.job, "type": "resolved", "ip": ip }));
    let opts = trace::Options {
        max_hops: args.max_hops,
        probes: 3,
        timeout: Duration::from_millis(args.timeout_ms.clamp(200, 5000).into()),
        scope_id: scope_id(&core, ip),
    };
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<trace::Hop>();
    let resolver = if args.resolve_names { dns::Resolver::system(Duration::from_secs(2)).ok() } else { None };
    let name_hops = async {
        while let Some(h) = rx.recv().await {
            core.sink.emit("diag", json!({ "job": args.job, "type": "hop", "hop": h }));
            if let (Some(r), Some(a)) = (&resolver, h.addrs.first())
                && let Some(name) = r.reverse(*a).await
            {
                core.sink.emit("diag", json!({ "job": args.job, "type": "hopName", "ttl": h.ttl, "name": name }));
            }
        }
    };
    let run = async {
        let r = trace::run(ip, opts, &job.token, |h| drop(tx.send(h))).await;
        drop(tx);
        r
    };
    let (r, ()) = tokio::join!(run, name_hops);
    Ok(json!({ "ip": ip, "reached": r? }))
}

#[tauri::command]
pub async fn diag_dns(core: Cx<'_>, name: String, kind: String, server: Option<String>) -> Result<dns::Lookup> {
    let timeout = Duration::from_millis(core.settings().diag_timeout_ms.max(2000).into());
    let resolver = match server.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let (ip, port) = match s.parse::<IpAddr>() {
                Ok(ip) => (ip, 53),
                Err(_) => s
                    .parse::<std::net::SocketAddr>()
                    .map(|a| (a.ip(), a.port()))
                    .map_err(|_| AppError::validation("Enter the DNS server's IP address"))?,
            };
            dns::Resolver::server(ip, port, timeout)?
        }
        None => dns::Resolver::system(timeout)?,
    };
    let kind = monitor::dns_kind(&kind)?;
    if !(kind == dns::Kind::Ptr && name.trim().parse::<IpAddr>().is_ok()) {
        dns::validate_hostname(name.trim())?;
    }
    Ok(resolver.lookup(&name, kind).await?)
}

#[tauri::command]
pub async fn diag_tcp(host: String, port: u16, timeout_ms: u32) -> Result<Value> {
    if port == 0 {
        return Err(AppError::validation("Enter a port between 1 and 65535"));
    }
    let ip = target(&host).await?;
    let r = tcp::connect((ip, port).into(), Duration::from_millis(timeout_ms.clamp(200, 30_000).into())).await;
    Ok(json!({ "ip": ip, "port": port, "service": ports::service_name(port), "result": r }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortArgs {
    job: String,
    host: String,
    ports: String,
    /// The host again, sent only once the user confirmed being authorized to administer it.
    authorized_host: String,
}

#[tauri::command]
pub async fn diag_ports(core: Cx<'_>, args: PortArgs) -> Result<Value> {
    let host = args.host.trim();
    if host.is_empty() || args.authorized_host.trim() != host {
        return Err(AppError::validation("Confirm that you are authorized to check this host"));
    }
    let list = ports::parse_ports(&args.ports)?;
    let job = core.start_job(&args.job)?;
    let ip = target(host).await?;
    let s = core.settings();
    log::info!("Port discovery on {ip}: {} ports, confirmed by the user", list.len());
    core.sink.emit("diag", json!({ "job": args.job, "type": "resolved", "ip": ip }));
    let opts = ports::Options {
        concurrency: s.port_concurrency.into(),
        per_second: s.port_rate,
        timeout: Duration::from_millis(s.diag_timeout_ms.into()),
    };
    let (total, mut done) = (list.len(), 0);
    let results = ports::scan(ip, list.clone(), opts, &job.token, |r| {
        done += 1;
        core.sink.emit("diag", json!({ "job": args.job, "type": "port", "result": r, "done": done, "total": total }));
    })
    .await?;
    // Remember the result on the device, and point out what changed since last time.
    let device = match core.net().network {
        Some(n) => core
            .db
            .run(move |c| devices::list(c, &n.id))
            .await?
            .into_iter()
            .find(|d| d.addresses.iter().any(|a| a.current && a.ip == ip.to_string())),
        None => None,
    };
    if let Some(d) = &device {
        let open: Vec<(u16, String)> = results
            .iter()
            .filter(|r| matches!(r.result, tcp::Connect::Open { .. }))
            .map(|r| (r.port, r.service.map_or_else(|| format!("Port {}", r.port), Into::into)))
            .collect();
        let id = d.id.clone();
        if let Some((opened, closed)) = core.db.run(move |c| devices::save_port_check(c, &id, &list, &open)).await?
            && !(opened.is_empty() && closed.is_empty())
        {
            let show = |label: &str, v: &[u16]| {
                (!v.is_empty()).then(|| format!("{label}: {}", v.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")))
            };
            let detail = [show("Now open", &opened), show("Now closed", &closed)].into_iter().flatten().collect::<Vec<_>>().join(". ");
            core.record(vec![
                crate::events::Draft::new("exposure_changed", format!("Open ports changed on {}", d.display_name()), detail).device(&d.id),
            ])
            .await;
        }
        core.sink.emit("devices", Value::Null);
    }
    Ok(json!({ "ip": ip, "results": results, "deviceId": device.map(|d| d.id) }))
}

// ---- Events and notifications ------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct EventQuery {
    device_id: Option<String>,
    kind: Option<String>,
    severity: Option<String>,
    search: String,
    before: Option<i64>,
    limit: Option<u32>,
}

#[tauri::command]
pub async fn events_list(core: Cx<'_>, query: EventQuery) -> Result<Vec<NetEvent>> {
    core.db
        .run(move |c| {
            history::events(
                c,
                query.device_id.as_deref(),
                query.kind.as_deref(),
                query.severity.as_deref(),
                &query.search,
                query.before,
                query.limit.unwrap_or(200),
            )
        })
        .await
}

#[tauri::command]
pub async fn events_clear(core: Cx<'_>) -> Result<usize> {
    let n = core.db.run(|c| Ok(c.execute("DELETE FROM events", [])? + c.execute("DELETE FROM notifications", [])?)).await?;
    core.sink.emit("events", json!([]));
    Ok(n)
}

#[tauri::command]
pub async fn notifications_list(core: Cx<'_>) -> Result<Vec<NotificationRecord>> {
    core.db.run(|c| history::notifications(c, 200)).await
}

#[tauri::command]
pub fn notification_test(core: Cx) -> Result<()> {
    if core.sink.notify("BakuNet notifications work", "This is a test.") {
        Ok(())
    } else {
        Err(AppError::new(
            ErrorKind::Permission,
            "The system did not accept the notification. Allow BakuNet in the system's notification settings.",
        ))
    }
}

// ---- Integrations ------------------------------------------------------------------------------

#[tauri::command]
pub async fn integrations_list(core: Cx<'_>) -> Result<Vec<Integration>> {
    core.db.run(integrations::list).await
}

#[tauri::command]
pub async fn integration_save(core: Cx<'_>, integration: integrations::IntegrationInput) -> Result<String> {
    integrations::save(&core, integration).await
}

#[tauri::command]
pub async fn integration_delete(core: Cx<'_>, id: String) -> Result<()> {
    integrations::delete(&core, id).await
}

#[tauri::command]
pub async fn integration_sync(core: Cx<'_>, id: String) -> Result<()> {
    integrations::sync(&core, &id).await
}

#[tauri::command]
pub async fn integration_traffic(core: Cx<'_>, id: String, if_index: u32, hours: u32) -> Result<Vec<Value>> {
    core.db.run(move |c| integrations::traffic(c, &id, if_index, since(hours))).await
}

// ---- Reports and database ----------------------------------------------------------------------

#[tauri::command]
pub async fn report_export<R: Runtime>(
    app: AppHandle<R>,
    core: Cx<'_>,
    sections: Vec<String>,
    format: String,
    days: u32,
    iface: Option<String>,
) -> Result<String> {
    if sections.is_empty() || sections.iter().any(|s| !reports::KINDS.contains(&s.as_str())) {
        return Err(AppError::validation("Choose what to export"));
    }
    let net = core.net();
    let iface = iface.or(net.active.map(|i| i.name));
    let (network, chosen) = (net.network.clone(), sections.clone());
    let tables = core.db.run(move |c| reports::tables(c, &chosen, network.as_ref(), iface.as_deref(), days)).await?;
    let (text, ext) = match format.as_str() {
        "csv" if tables.len() == 1 => (reports::csv(&tables[0]), "csv"),
        "csv" => return Err(AppError::validation("CSV holds one section. Choose one, or use HTML or JSON.")),
        "json" => (serde_json::to_string_pretty(&reports::to_json(&tables))?, "json"),
        "html" => (reports::html(net.network.as_ref(), &tables), "html"),
        _ => return Err(AppError::validation("Unknown export format")),
    };
    let name = if sections.len() == 1 { sections[0].replace('_', "-") } else { "report".into() };
    write_file(pick_save(&app, &format!("bakunet-{name}-{}.{ext}", stamp()), ext).await?, text.into_bytes()).await
}

#[tauri::command]
pub async fn db_info(core: Cx<'_>) -> Result<Value> {
    let size = core.db.size_bytes();
    core.db
        .run(move |c| {
            let count = |t: &str| c.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0));
            Ok(json!({ "sizeBytes": size, "devices": count("devices")?, "checks": count("checks")?, "events": count("events")?, "bandwidth": count("bw_minute")? + count("bw_hour")?, "reach": count("reach")? }))
        })
        .await
}

#[tauri::command]
pub async fn db_backup<R: Runtime>(app: AppHandle<R>, core: Cx<'_>) -> Result<String> {
    let path = pick_save(&app, &format!("bakunet-backup-{}.sqlite", stamp()), "sqlite").await?;
    let db = core.db.clone();
    let shown = path.display().to_string();
    tokio::task::spawn_blocking(move || db.backup_to(&path)).await.map_err(|e| AppError::internal(e.to_string()))??;
    Ok(shown)
}

#[tauri::command]
pub async fn db_restore<R: Runtime>(app: AppHandle<R>, core: Cx<'_>) -> Result<()> {
    let path = pick_open(&app, "BakuNet backup", &["sqlite", "db"]).await?;
    let db = core.db.clone();
    tokio::task::spawn_blocking(move || db.restore_from(&path)).await.map_err(|e| AppError::internal(e.to_string()))??;
    core.reload().await
}

#[tauri::command]
pub async fn db_cleanup(core: Cx<'_>) -> Result<usize> {
    let s = core.settings();
    let n = core.db.run(move |c| history::cleanup(c, &s, now())).await?;
    let db = core.db.clone();
    tokio::task::spawn_blocking(move || db.lock().execute_batch("VACUUM")).await.map_err(|e| AppError::internal(e.to_string()))??;
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;

    #[tokio::test]
    async fn config_round_trip_keeps_consent_local() {
        let (core, _) = testing::core();
        let mut s = core.settings();
        s.theme = "light".into();
        (s.public_ip_consent, s.internet_check, s.onboarded, s.auto_discovery) = (true, true, true, true);
        let text = build_config(&s, &[]).to_string();
        let mut file: Value = serde_json::from_str(&text).unwrap();
        file["monitors"] = json!([{ "name": "site", "kind": "http", "target": "https://example.com/", "port": null, "enabled": true, "intervalSecs": 60, "timeoutMs": 1000, "retries": 0, "failThreshold": 1, "deviceId": "x", "id": "y" }]);
        assert_eq!(apply_config(&core, &file.to_string()).await.unwrap(), 1);
        assert_eq!(apply_config(&core, &file.to_string()).await.unwrap(), 0, "importing twice adds nothing");
        let got = core.settings();
        assert_eq!(got.theme, "light");
        assert!(!got.public_ip_consent && !got.internet_check && !got.onboarded && !got.auto_discovery);
        assert!(apply_config(&core, "{}").await.is_err());
        file["monitors"][0]["target"] = json!("file:///etc/passwd");
        file["monitors"][0]["name"] = json!("bad");
        assert!(apply_config(&core, &file.to_string()).await.is_err());
    }

    #[tokio::test]
    async fn ranges_need_explicit_confirmation() {
        let (core, _) = testing::core();
        core.fake_network("10.0.0.0/24");
        assert!(authorize(&core, "10.0.0.0/24", false).await.is_err());
        assert!(authorize(&core, "1.2.3.0/24", true).await.is_err());
        assert!(core.authorized_scope().await.unwrap().is_empty());
        authorize(&core, "10.0.0.9/24", true).await.unwrap();
        assert!(core.authorized_scope().await.unwrap().contains("10.0.0.200".parse().unwrap()));
    }

    #[test]
    fn every_command_is_permitted_and_registered() {
        let list: &[&str] = include!("command_list.rs");
        let cap: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        let allowed: Vec<&str> = cap["permissions"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let source = include_str!("lib.rs");
        for c in list {
            assert!(allowed.contains(&format!("allow-{}", c.replace('_', "-")).as_str()), "{c} is not in the capability");
            assert!(source.contains(&format!("commands::{c},")), "{c} is not registered");
        }
    }
}
