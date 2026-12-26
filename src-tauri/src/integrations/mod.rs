//! Read-only integrations with routers and switches.
//!
//! To support another product, implement [`Adapter`] in a new module and add it to [`build`].
//! Adapters only read. They never change device configuration, and they receive credentials for the
//! duration of one sync.

pub mod openwrt;
pub mod snmp;

use crate::{
    core::Core,
    db::{devices, topology},
    error::{AppError, Result},
    events::Draft,
    identify::Hints,
    models::*,
    reconcile::{self, Sighting},
    secrets::Secret,
};
use async_trait::async_trait;
use bakunet_netcore::oui;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::HashMap, net::IpAddr, sync::Arc, time::Duration};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Snapshot {
    pub ts: i64,
    pub name: Option<String>,
    pub description: Option<String>,
    pub uptime_secs: Option<u64>,
    pub interfaces: Vec<Port>,
    pub clients: Vec<Client>,
    pub leases: Vec<Lease>,
    pub neighbors: Vec<LldpNeighbor>,
    /// Which switch port a MAC address was learned on.
    pub mac_ports: Vec<MacPort>,
    /// Features the device does not offer, in words for the user.
    pub unavailable: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Port {
    pub index: u32,
    pub name: String,
    pub alias: Option<String>,
    pub up: bool,
    pub speed_bps: Option<u64>,
    pub rx_bytes: Option<u64>,
    pub tx_bytes: Option<u64>,
    pub rx_bps: Option<f64>,
    pub tx_bps: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Client {
    pub ip: String,
    pub mac: String,
    pub hostname: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lease {
    pub ip: String,
    pub mac: String,
    pub hostname: Option<String>,
    pub expires_secs: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LldpNeighbor {
    pub local_port: String,
    pub remote_name: Option<String>,
    pub remote_port: Option<String>,
    pub remote_mac: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MacPort {
    pub mac: String,
    pub port: String,
}

#[async_trait]
pub trait Adapter: Send + Sync {
    /// Read the current state. Optional features that fail belong in `Snapshot::unavailable`.
    async fn fetch(&self) -> Result<Snapshot>;
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationInput {
    pub id: Option<String>,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub config: Value,
    pub enabled: bool,
    pub interval_secs: u32,
    /// `None` keeps the stored credentials.
    #[serde(default)]
    pub secret: Option<Value>,
}

fn build(kind: &str, host: &str, port: u16, config: &Value, secret: Option<Secret>, core: &Core) -> Result<Box<dyn Adapter>> {
    let secret: Value = secret.map(|s| serde_json::from_str(&s)).transpose()?.unwrap_or(Value::Null);
    match kind {
        "snmp" => Ok(Box::new(snmp::Snmp::new(host, port, config, &secret)?)),
        "openwrt" => Ok(Box::new(openwrt::OpenWrt::new(host, port, config, &secret, core)?)),
        _ => Err(AppError::new(crate::error::ErrorKind::Unsupported, "This version of BakuNet does not support that integration")),
    }
}

pub fn list(c: &Connection) -> Result<Vec<Integration>> {
    devices::collect(
        c,
        "SELECT id,name,kind,host,port,config,enabled,interval_secs,last_sync,last_error,has_secret,data FROM integrations ORDER BY name COLLATE NOCASE",
        [],
        |r| {
            let json = |t: Option<String>| t.and_then(|t| serde_json::from_str(&t).ok());
            Ok(Integration {
                id: r.get(0)?,
                name: r.get(1)?,
                kind: r.get(2)?,
                host: r.get(3)?,
                port: r.get(4)?,
                config: json(r.get(5)?).unwrap_or(Value::Null),
                enabled: r.get(6)?,
                interval_secs: r.get(7)?,
                last_sync: r.get(8)?,
                last_error: r.get(9)?,
                has_secret: r.get(10)?,
                data: json(r.get(11)?),
            })
        },
    )
}

/// Keys that belong in the credential manager and must not end up in the database.
const SECRET_KEYS: &[&str] = &["community", "password", "authPassword", "privPassword"];

async fn load_secret(core: &Core, id: &str) -> Result<Option<Secret>> {
    let (store, key) = (core.secrets.clone(), format!("integration:{id}"));
    tokio::task::spawn_blocking(move || store.get(&key)).await.map_err(|e| AppError::internal(e.to_string()))?
}

pub async fn save(core: &Core, i: IntegrationInput) -> Result<String> {
    if i.name.trim().is_empty() {
        return Err(AppError::validation("Enter a name"));
    }
    if i.port == 0 || (i.host.parse::<IpAddr>().is_err() && bakunet_netcore::dns::validate_hostname(&i.host).is_err()) {
        return Err(AppError::validation("Enter a valid address and port"));
    }
    if i.config.as_object().is_some_and(|o| o.keys().any(|k| SECRET_KEYS.contains(&k.as_str()))) {
        return Err(AppError::validation("Credentials do not belong in the configuration"));
    }
    let id = i.id.clone().unwrap_or_else(new_id);
    let secret = match &i.secret {
        Some(v) => Some(Secret::new(v.to_string())),
        None => load_secret(core, &id).await?,
    };
    // Catches missing or malformed credentials before anything is stored.
    build(&i.kind, &i.host, i.port, &i.config, secret.clone(), core)?;
    if let (Some(_), Some(s)) = (&i.secret, secret.clone()) {
        let (store, key) = (core.secrets.clone(), format!("integration:{id}"));
        tokio::task::spawn_blocking(move || store.set(&key, &s)).await.map_err(|e| AppError::internal(e.to_string()))??;
    }
    let (rid, has_secret) = (id.clone(), secret.is_some());
    core.db
        .run(move |c| {
            c.execute(
                "INSERT INTO integrations(id,name,kind,host,port,config,enabled,interval_secs,has_secret) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                 ON CONFLICT(id) DO UPDATE SET name=?2,kind=?3,host=?4,port=?5,config=?6,enabled=?7,interval_secs=?8,has_secret=?9,last_error=NULL",
                params![rid, i.name.trim(), i.kind, i.host, i.port, i.config.to_string(), i.enabled, i.interval_secs.clamp(30, 86_400), has_secret],
            )?;
            Ok(())
        })
        .await?;
    core.sink.emit("integrations", Value::Null);
    Ok(id)
}

pub async fn delete(core: &Core, id: String) -> Result<()> {
    let (store, key) = (core.secrets.clone(), format!("integration:{id}"));
    tokio::task::spawn_blocking(move || store.delete(&key)).await.map_err(|e| AppError::internal(e.to_string()))??;
    core.db.run(move |c| Ok(c.execute("DELETE FROM integrations WHERE id=?1", [id])?)).await?;
    core.sink.emit("integrations", Value::Null);
    core.sink.emit("topology", Value::Null);
    Ok(())
}

/// Fill in per-port rates from the previous snapshot's counters.
pub fn apply_rates(new: &mut Snapshot, old: Option<&Snapshot>) {
    use bakunet_netcore::rate::{Counters, rate};
    let Some(old) = old else { return };
    for p in &mut new.interfaces {
        let Some(q) = old.interfaces.iter().find(|q| q.index == p.index && q.name == p.name) else { continue };
        let c = |p: &Port, ts: i64| Some(Counters { rx: p.rx_bytes?, tx: p.tx_bytes?, at: ts as f64 / 1000.0 });
        if let (Some(a), Some(b)) = (c(q, old.ts), c(p, new.ts))
            && let Some(r) = rate(a, b, 7200.0)
        {
            (p.rx_bps, p.tx_bps) = (Some(r.rx_bps), Some(r.tx_bps));
        }
    }
}

pub async fn sync(core: &Core, id: &str) -> Result<()> {
    let wanted = id.to_string();
    let i = core
        .db
        .run(list)
        .await?
        .into_iter()
        .find(|i| i.id == wanted)
        .ok_or_else(|| AppError::not_found("That integration no longer exists"))?;
    let secret = load_secret(core, id).await?;
    let result = async {
        let adapter = build(&i.kind, &i.host, i.port, &i.config, secret, core)?;
        tokio::time::timeout(Duration::from_secs(45), adapter.fetch())
            .await
            .map_err(|_| AppError::new(crate::error::ErrorKind::Timeout, format!("{} took too long to answer", i.host)))?
    }
    .await;
    let failed_before = i.last_error.is_some();
    match result {
        Ok(mut snap) => {
            snap.ts = now();
            let old: Option<Snapshot> = i.data.and_then(|d| serde_json::from_value(d).ok());
            apply_rates(&mut snap, old.as_ref());
            let scope = core.authorized_scope().await.unwrap_or_default();
            let network = core.net().network;
            let offline_after = core.settings().offline_after_misses;
            let (iid, host) = (i.id.clone(), i.host.clone());
            let events = core
                .db
                .run(move |c| {
                    c.execute(
                        "UPDATE integrations SET last_sync=?2,last_error=NULL,data=?3 WHERE id=?1",
                        params![iid, snap.ts, serde_json::to_string(&snap)?],
                    )?;
                    for p in &snap.interfaces {
                        if let (Some(rx), Some(tx)) = (p.rx_bps, p.tx_bps) {
                            c.execute(
                                "INSERT OR REPLACE INTO integration_traffic VALUES(?1,?2,?3,?4,?5)",
                                params![iid, p.index, snap.ts, rx, tx],
                            )?;
                        }
                    }
                    // Only import into the inventory of the network the router itself is on.
                    let Some(n) = network.filter(|_| host.parse().is_ok_and(|ip| scope.contains(ip))) else { return Ok(vec![]) };
                    let ctx = reconcile::Context {
                        network_id: &n.id,
                        iface: "",
                        scope: &scope,
                        ts: snap.ts,
                        offline_after,
                        counts_as_scan: false,
                    };
                    let out = reconcile::reconcile(c, &ctx, sightings(&snap))?;
                    let links = lldp_links(&devices::list(c, &n.id)?, &host, &snap);
                    topology::replace_lldp(c, &n.id, &iid, &links)?;
                    Ok(out.events)
                })
                .await?;
            core.record(events).await;
            for e in ["integrations", "devices", "topology"] {
                core.sink.emit(e, Value::Null);
            }
            Ok(())
        }
        Err(e) => {
            let (iid, msg) = (i.id.clone(), e.message.clone());
            core.db
                .run(move |c| Ok(c.execute("UPDATE integrations SET last_error=?2,last_sync=?3 WHERE id=?1", params![iid, msg, now()])?))
                .await?;
            core.sink.emit("integrations", Value::Null);
            if !failed_before {
                core.record(vec![Draft::new("integration_failed", format!("{} could not be read", i.name), e.message.clone())]).await;
            }
            Err(e)
        }
    }
}

fn sightings(s: &Snapshot) -> Vec<Sighting> {
    let clients = s.clients.iter().map(|c| (&c.ip, &c.mac, &c.hostname));
    let leases = s.leases.iter().map(|c| (&c.ip, &c.mac, &c.hostname));
    clients
        .chain(leases)
        .filter_map(|(ip, mac, name)| {
            let ip: IpAddr = ip.parse().ok()?;
            Some(Sighting {
                ips: [ip].into(),
                mac: Some(oui::normalize_mac(mac)?),
                hostname: name.clone().filter(|n| !n.is_empty() && n != "*"),
                sources: ["router"].into(),
                hints: Hints::default(),
                ..Default::default()
            })
        })
        .collect()
}

/// LLDP says exactly which neighbour is on which port, so these are the only links BakuNet draws as
/// verified. Neighbours that are not in the inventory are left out, not invented.
fn lldp_links(all: &[Device], host: &str, s: &Snapshot) -> Vec<(String, String, String)> {
    let Some(me) = all.iter().find(|d| d.addresses.iter().any(|a| a.current && a.ip == host)) else { return vec![] };
    s.neighbors
        .iter()
        .filter_map(|n| {
            let by_mac = n.remote_mac.as_ref().and_then(|m| all.iter().find(|d| d.mac.as_ref() == Some(m)));
            let by_name =
                || n.remote_name.as_ref().and_then(|r| all.iter().find(|d| d.hostname.as_ref().is_some_and(|h| h.eq_ignore_ascii_case(r))));
            let d = by_mac.or_else(by_name)?;
            let label = [Some(n.local_port.as_str()), n.remote_port.as_deref()]
                .into_iter()
                .flatten()
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join(" ↔ ");
            Some((me.id.clone(), d.id.clone(), label))
        })
        .collect()
}

pub fn traffic(c: &Connection, id: &str, if_index: u32, since: i64) -> Result<Vec<Value>> {
    devices::collect(
        c,
        "SELECT ts,rx_bps,tx_bps FROM integration_traffic WHERE integration_id=?1 AND if_index=?2 AND ts>=?3 ORDER BY ts LIMIT 5000",
        params![id, if_index, since],
        |r| Ok(json!({ "ts": r.get::<_, i64>(0)?, "rxBps": r.get::<_, f64>(1)?, "txBps": r.get::<_, f64>(2)? })),
    )
}

pub async fn run(core: Arc<Core>) {
    let mut tried: HashMap<String, i64> = HashMap::new();
    while core.pause(Duration::from_secs(5)).await {
        if core.is_settling() || core.net().active.is_none() {
            continue;
        }
        let Ok(all) = core.db.run(list).await else { continue };
        for i in all.into_iter().filter(|i| i.enabled) {
            let last = i.last_sync.unwrap_or(0).max(tried.get(&i.id).copied().unwrap_or(0));
            if now() - last < i64::from(i.interval_secs) * 1000 {
                continue;
            }
            tried.insert(i.id.clone(), now());
            tokio::select! {
                () = core.shutdown.cancelled() => return,
                r = sync(&core, &i.id) => if let Err(e) = r { log::warn!("Integration {}: {e}", i.name) },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;

    #[test]
    fn rates_need_two_snapshots() {
        let port = |rx, tx| Port { index: 1, name: "eth0".into(), rx_bytes: Some(rx), tx_bytes: Some(tx), ..Default::default() };
        let a = Snapshot { ts: 0, interfaces: vec![port(0, 1000)], ..Default::default() };
        let mut b = Snapshot { ts: 10_000, interfaces: vec![port(1000, 3000)], ..Default::default() };
        apply_rates(&mut b, None);
        assert_eq!(b.interfaces[0].rx_bps, None);
        apply_rates(&mut b, Some(&a));
        assert_eq!((b.interfaces[0].rx_bps, b.interfaces[0].tx_bps), (Some(800.0), Some(1600.0)));
        // The router restarted and its counters began again.
        let mut c = Snapshot { ts: 20_000, interfaces: vec![port(5, 5)], ..Default::default() };
        apply_rates(&mut c, Some(&b));
        assert_eq!(c.interfaces[0].rx_bps, None);
    }

    #[test]
    fn lldp_links_only_connect_known_devices() {
        let dev = |id: &str, ip: &str, mac: &str| Device {
            id: id.into(),
            mac: Some(mac.into()),
            addresses: vec![Address { ip: ip.into(), current: true, first_seen: 0, last_seen: 0 }],
            ..Default::default()
        };
        let all = [dev("sw", "10.0.0.2", "00:00:00:00:00:02"), dev("ap", "10.0.0.3", "00:00:00:00:00:03")];
        let n = |mac: &str| LldpNeighbor {
            local_port: "gi1".into(),
            remote_port: Some("eth0".into()),
            remote_mac: Some(mac.into()),
            remote_name: None,
        };
        let s = Snapshot { neighbors: vec![n("00:00:00:00:00:03"), n("00:00:00:00:00:99")], ..Default::default() };
        assert_eq!(lldp_links(&all, "10.0.0.2", &s), [("sw".into(), "ap".into(), "gi1 ↔ eth0".into())]);
        assert!(lldp_links(&all, "10.0.0.77", &s).is_empty());
    }

    #[tokio::test]
    async fn credentials_never_reach_the_database() {
        let (core, _) = testing::core();
        let mk = |config: Value, secret: Option<Value>| IntegrationInput {
            id: None,
            name: "sw".into(),
            kind: "snmp".into(),
            host: "127.0.0.1".into(),
            port: 1,
            config,
            enabled: false,
            interval_secs: 60,
            secret,
        };
        let id = save(&core, mk(json!({"version":"2c"}), Some(json!({"community":"s3cret-c0mm"})))).await.unwrap();
        let row = core.db.with(|c| Ok(serde_json::to_string(&list(c)?)?)).unwrap();
        assert!(row.contains("127.0.0.1") && !row.contains("s3cret-c0mm"));
        assert!(core.secrets.get(&format!("integration:{id}")).unwrap().unwrap().contains("s3cret-c0mm"));
        assert!(save(&core, mk(json!({"version":"2c","community":"x"}), None)).await.is_err());
        assert!(save(&core, mk(json!({"version":"2c"}), None)).await.is_err(), "missing community");
        // Renaming keeps the stored credentials.
        let edit = IntegrationInput { id: Some(id.clone()), name: "renamed".into(), ..mk(json!({"version":"2c"}), None) };
        save(&core, edit).await.unwrap();
        delete(&core, id.clone()).await.unwrap();
        assert!(core.secrets.get(&format!("integration:{id}")).unwrap().is_none());
    }
}
