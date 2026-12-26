use crate::{
    error::{AppError, Result},
    models::*,
};
use bakunet_netcore::oui;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashMap;

/// Find the stored network for the current connection, or remember a new one.
///
/// The gateway's MAC is the strongest identity. Where the OS hides it, the gateway address and
/// subnet have to do, so two sites that share both look like one network.
pub fn upsert_network(c: &Connection, gateway_ip: Option<&str>, gateway_mac: Option<&str>, cidr: &str, label: &str) -> Result<Network> {
    let ts = now();
    let by_mac = gateway_mac
        .map(|m| {
            c.query_row("SELECT id FROM networks WHERE gateway_mac=?1 AND cidr=?2", params![m, cidr], |r| r.get::<_, String>(0)).optional()
        })
        .transpose()?
        .flatten();
    let found = match by_mac {
        Some(id) => Some(id),
        None => c
            .query_row(
                "SELECT id FROM networks WHERE gateway_ip IS ?1 AND cidr=?2 AND (?3 IS NULL OR gateway_mac IS NULL) ORDER BY last_seen DESC LIMIT 1",
                params![gateway_ip, cidr, gateway_mac],
                |r| r.get::<_, String>(0),
            )
            .optional()?,
    };
    let id = match found {
        Some(id) => {
            c.execute(
                "UPDATE networks SET last_seen=?2, gateway_ip=?3, gateway_mac=COALESCE(?4,gateway_mac) WHERE id=?1",
                params![id, ts, gateway_ip, gateway_mac],
            )?;
            id
        }
        None => {
            let id = new_id();
            c.execute(
                "INSERT INTO networks(id,name,gateway_ip,gateway_mac,cidr,first_seen,last_seen) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                params![id, format!("{label} {cidr}"), gateway_ip, gateway_mac, cidr, ts],
            )?;
            id
        }
    };
    get_network(c, &id)
}

fn network_row(r: &Row) -> rusqlite::Result<Network> {
    Ok(Network { id: r.get(0)?, name: r.get(1)?, gateway_ip: r.get(2)?, gateway_mac: r.get(3)?, cidr: r.get(4)?, last_seen: r.get(5)? })
}
const NET_COLS: &str = "id,name,gateway_ip,gateway_mac,cidr,last_seen";

pub fn get_network(c: &Connection, id: &str) -> Result<Network> {
    Ok(c.query_row(&format!("SELECT {NET_COLS} FROM networks WHERE id=?1"), [id], network_row)?)
}

pub fn list_networks(c: &Connection) -> Result<Vec<Network>> {
    collect(c, &format!("SELECT {NET_COLS} FROM networks ORDER BY last_seen DESC"), [], network_row)
}

pub(crate) fn collect<T, P: rusqlite::Params>(
    c: &Connection,
    sql: &str,
    p: P,
    f: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = c.prepare_cached(sql)?;
    let rows = stmt.query_map(p, f)?.collect::<rusqlite::Result<Vec<T>>>()?;
    Ok(rows)
}

pub fn list_ranges(c: &Connection, network_id: Option<&str>) -> Result<Vec<Range>> {
    collect(
        c,
        "SELECT id,network_id,cidr,label,enabled,authorized_at FROM ranges WHERE ?1 IS NULL OR network_id=?1 ORDER BY authorized_at",
        [network_id],
        |r| {
            Ok(Range {
                id: r.get(0)?,
                network_id: r.get(1)?,
                cidr: r.get(2)?,
                label: r.get(3)?,
                enabled: r.get(4)?,
                authorized_at: r.get(5)?,
            })
        },
    )
}

pub fn add_range(c: &Connection, network_id: &str, cidr: &str, label: &str) -> Result<()> {
    c.execute(
        "INSERT INTO ranges(id,network_id,cidr,label,enabled,authorized_at) VALUES(?1,?2,?3,?4,1,?5) ON CONFLICT(network_id,cidr) DO UPDATE SET enabled=1",
        params![new_id(), network_id, cidr, label, now()],
    )?;
    Ok(())
}

const COLS: &str = "id,network_id,name,hostname,mac,vendor,model,category,category_certainty,category_evidence,os,os_certainty,icon,group_id,recognized,favorite,archived,manual,is_self,is_gateway,notes,notify,web_url,ssh_port,status,first_seen,last_seen,iface,sources,last_latency";

fn device_row(r: &Row) -> rusqlite::Result<Device> {
    let mac: Option<String> = r.get(4)?;
    Ok(Device {
        id: r.get(0)?,
        network_id: r.get(1)?,
        name: r.get(2)?,
        hostname: r.get(3)?,
        mac_randomized: mac.as_deref().is_some_and(oui::is_randomized),
        mac,
        vendor: r.get(5)?,
        model: r.get(6)?,
        category: r.get(7)?,
        category_certainty: Certainty::parse(&r.get::<_, String>(8)?),
        category_evidence: r.get(9)?,
        os: r.get(10)?,
        os_certainty: Certainty::parse(&r.get::<_, String>(11)?),
        icon: r.get(12)?,
        group_id: r.get(13)?,
        recognized: r.get(14)?,
        favorite: r.get(15)?,
        archived: r.get(16)?,
        manual: r.get(17)?,
        is_self: r.get(18)?,
        is_gateway: r.get(19)?,
        notes: r.get(20)?,
        notify: r.get(21)?,
        web_url: r.get(22)?,
        ssh_port: r.get(23)?,
        status: r.get(24)?,
        first_seen: r.get(25)?,
        last_seen: r.get(26)?,
        iface: r.get(27)?,
        sources: serde_json::from_str(&r.get::<_, String>(28)?).unwrap_or_default(),
        last_latency_ms: r.get(29)?,
        ..Default::default()
    })
}

/// Attach addresses, tags, services and latency with one query each, not one per device.
fn hydrate(c: &Connection, mut devices: Vec<Device>, only: Option<&str>) -> Result<Vec<Device>> {
    let index: HashMap<String, usize> = devices.iter().enumerate().map(|(i, d)| (d.id.clone(), i)).collect();
    let filter = "WHERE (?1 IS NULL OR device_id=?1)";
    for (id, a) in collect(
        c,
        &format!(
            "SELECT device_id,ip,current,first_seen,last_seen FROM device_addrs {filter} ORDER BY current DESC,last_seen DESC,length(ip),ip"
        ),
        [only],
        |r| Ok((r.get::<_, String>(0)?, Address { ip: r.get(1)?, current: r.get(2)?, first_seen: r.get(3)?, last_seen: r.get(4)? })),
    )? {
        if let Some(i) = index.get(&id) {
            devices[*i].addresses.push(a);
        }
    }
    for (id, tag) in collect(c, &format!("SELECT device_id,tag FROM device_tags {filter} ORDER BY tag"), [only], |r| {
        Ok((r.get::<_, String>(0)?, r.get(1)?))
    })? {
        if let Some(i) = index.get(&id) {
            devices[*i].tags.push(tag);
        }
    }
    for (id, s) in collect(
        c,
        &format!("SELECT device_id,name,port,source,detail,last_seen FROM device_services {filter} ORDER BY port,name"),
        [only],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                DeviceService { name: r.get(1)?, port: r.get(2)?, source: r.get(3)?, detail: r.get(4)?, last_seen: r.get(5)? },
            ))
        },
    )? {
        if let Some(i) = index.get(&id) {
            devices[*i].services.push(s);
        }
    }
    let day_ago = now() - 86_400_000;
    for (id, avg) in collect(
        c,
        &format!("SELECT device_id,avg(latency) FROM reach {filter} AND ts>?2 AND latency IS NOT NULL GROUP BY device_id"),
        params![only, day_ago],
        |r| Ok((r.get::<_, String>(0)?, r.get(1)?)),
    )? {
        if let Some(i) = index.get(&id) {
            devices[*i].avg_latency_ms = avg;
        }
    }
    Ok(devices)
}

pub fn list(c: &Connection, network_id: &str) -> Result<Vec<Device>> {
    let rows = collect(
        c,
        &format!("SELECT {COLS} FROM devices WHERE network_id=?1 ORDER BY is_gateway DESC,first_seen"),
        [network_id],
        device_row,
    )?;
    hydrate(c, rows, None)
}

pub fn get(c: &Connection, id: &str) -> Result<Device> {
    let d = c
        .query_row(&format!("SELECT {COLS} FROM devices WHERE id=?1"), [id], device_row)
        .optional()?
        .ok_or_else(|| AppError::not_found("That device no longer exists"))?;
    Ok(hydrate(c, vec![d], Some(id))?.remove(0))
}

pub fn create_manual(c: &Connection, network_id: &str, d: &ManualDevice) -> Result<Device> {
    let name = d.name.trim();
    if name.is_empty() {
        return Err(AppError::validation("Enter a name for the device"));
    }
    let mac = match d.mac.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        Some(m) => Some(oui::normalize_mac(m).ok_or_else(|| AppError::validation("That is not a valid MAC address"))?),
        None => None,
    };
    let ip = match d.ip.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        Some(i) => Some(i.parse::<std::net::IpAddr>().map_err(|_| AppError::validation("That is not a valid IP address"))?.to_string()),
        None => None,
    };
    let taken: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM device_addrs a JOIN devices d ON d.id=a.device_id WHERE d.network_id=?1 AND a.current=1 AND a.ip=?2)",
        params![network_id, ip],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::new(crate::error::ErrorKind::Conflict, "Another device already uses that IP address"));
    }
    let category = d.category.as_deref().unwrap_or("unknown");
    check_category(category)?;
    let (id, ts) = (new_id(), now());
    c.execute(
        "INSERT INTO devices(id,network_id,name,mac,vendor,category,category_certainty,category_evidence,recognized,manual,notes,first_seen) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,1,1,?9,?10)",
        params![id, network_id, name, mac, mac.as_deref().and_then(oui::vendor), category, if category == "unknown" { "unknown" } else { "confirmed" }, if category == "unknown" { "" } else { "Set by you" }, d.notes, ts],
    )?;
    if let Some(ip) = ip {
        touch_addr(c, &id, &ip, ts)?;
    }
    get(c, &id)
}

fn check_category(cat: &str) -> Result<()> {
    if CATEGORIES.contains(&cat) { Ok(()) } else { Err(AppError::validation("Unknown device category")) }
}

pub fn touch_addr(c: &Connection, device_id: &str, ip: &str, ts: i64) -> Result<()> {
    c.execute(
        "INSERT INTO device_addrs(device_id,ip,current,first_seen,last_seen) VALUES(?1,?2,1,?3,?3) ON CONFLICT(device_id,ip) DO UPDATE SET current=1,last_seen=?3",
        params![device_id, ip, ts],
    )?;
    Ok(())
}

pub fn patch(c: &Connection, id: &str, p: &DevicePatch) -> Result<Device> {
    get(c, id)?;
    let set = |col: &str, v: &dyn rusqlite::ToSql| c.execute(&format!("UPDATE devices SET {col}=?2 WHERE id=?1"), params![id, v]);
    if let Some(v) = &p.name {
        set("name", &v.trim().chars().take(120).collect::<String>())?;
    }
    if let Some(v) = &p.category {
        check_category(v)?;
        // "unknown" hands classification back to discovery.
        let (certainty, evidence) = if v == "unknown" { ("unknown", "") } else { ("confirmed", "Set by you") };
        set("category", v)?;
        set("category_certainty", &certainty)?;
        set("category_evidence", &evidence)?;
    }
    if let Some(v) = &p.notes {
        set("notes", v)?;
    }
    if let Some(v) = p.recognized {
        set("recognized", &v)?;
    }
    if let Some(v) = p.favorite {
        set("favorite", &v)?;
    }
    if let Some(v) = p.archived {
        set("archived", &v)?;
    }
    if let Some(v) = &p.notify {
        if !["default", "muted", "always"].contains(&v.as_str()) {
            return Err(AppError::validation("Unknown notification preference"));
        }
        set("notify", v)?;
    }
    if let Some(v) = &p.icon {
        set("icon", v)?;
    }
    if let Some(v) = &p.group_id {
        set("group_id", v)?;
    }
    if let Some(v) = &p.web_url {
        if let Some(u) = v {
            crate::launch::validate_web_url(u)?;
        }
        set("web_url", v)?;
    }
    if let Some(v) = &p.ssh_port {
        set("ssh_port", v)?;
    }
    if let Some(tags) = &p.tags {
        c.execute("DELETE FROM device_tags WHERE device_id=?1", [id])?;
        for t in tags.iter().map(|t| t.trim()).filter(|t| !t.is_empty() && t.len() <= 40).take(20) {
            c.execute("INSERT OR IGNORE INTO device_tags(device_id,tag) VALUES(?1,?2)", [id, t])?;
        }
    }
    get(c, id)
}

/// Fold `from` into `into`, for a device that came back with a new randomized address.
pub fn merge(c: &Connection, into: &str, from: &str) -> Result<Device> {
    if into == from {
        return Err(AppError::validation("Choose two different devices"));
    }
    let (a, b) = (get(c, into)?, get(c, from)?);
    if a.network_id != b.network_id {
        return Err(AppError::validation("Devices on different networks cannot be merged"));
    }
    for table in ["device_addrs", "device_tags", "device_services", "reach"] {
        c.execute(&format!("UPDATE OR IGNORE {table} SET device_id=?1 WHERE device_id=?2"), [into, from])?;
    }
    for sql in [
        "UPDATE monitors SET device_id=?1 WHERE device_id=?2",
        "UPDATE events SET device_id=?1 WHERE device_id=?2",
        "DELETE FROM topo_links WHERE (source=?1 AND target=?2) OR (source=?2 AND target=?1)",
        "UPDATE topo_links SET source=?1 WHERE source=?2",
        "UPDATE topo_links SET target=?1 WHERE target=?2",
    ] {
        c.execute(sql, [into, from])?;
    }
    c.execute("DELETE FROM devices WHERE id=?1", [from])?;
    // The most recently seen side carries the address that is in use now.
    let newer = if b.last_seen > a.last_seen { &b } else { &a };
    c.execute(
        "UPDATE devices SET mac=?2,vendor=?3,hostname=COALESCE(?4,hostname),status=?5,last_seen=?6,first_seen=?7,is_gateway=?8,is_self=?9 WHERE id=?1",
        params![into, newer.mac, newer.vendor, newer.hostname, newer.status, newer.last_seen, a.first_seen.min(b.first_seen), a.is_gateway || b.is_gateway, a.is_self || b.is_self],
    )?;
    get(c, into)
}

/// Replace a device's port check results. Returns ports that opened and closed since the last
/// check, or `None` when there was no earlier check to compare with.
pub fn save_port_check(c: &Connection, id: &str, checked: &[u16], open: &[(u16, String)]) -> Result<Option<(Vec<u16>, Vec<u16>)>> {
    let baseline_key = format!("port_baseline:{id}");
    let earlier: Option<Vec<u16>> = super::get_value(c, &baseline_key)?.and_then(|t| serde_json::from_str(&t).ok());
    let was: Vec<u16> = collect(c, "SELECT port FROM device_services WHERE device_id=?1 AND source='port_check'", [id], |r| r.get(0))?;
    let ts = now();
    for p in checked {
        c.execute("DELETE FROM device_services WHERE device_id=?1 AND source='port_check' AND port=?2", params![id, p])?;
    }
    for (p, name) in open {
        c.execute(
            "INSERT INTO device_services(device_id,source,name,port,last_seen) VALUES(?1,'port_check',?2,?3,?4)",
            params![id, name, p, ts],
        )?;
    }
    let mut all: Vec<u16> = earlier.iter().flatten().copied().chain(checked.iter().copied()).collect();
    all.sort_unstable();
    all.dedup();
    super::set_value(c, &baseline_key, &serde_json::to_string(&all)?)?;
    Ok(earlier.map(|before| {
        // Only ports checked both times can have changed.
        let opened = open.iter().map(|o| o.0).filter(|p| before.contains(p) && !was.contains(p)).collect();
        let closed = was.iter().copied().filter(|p| checked.contains(p) && !open.iter().any(|o| o.0 == *p)).collect();
        (opened, closed)
    }))
}

pub fn list_groups(c: &Connection) -> Result<Vec<Group>> {
    collect(c, "SELECT id,name,collapsed FROM groups ORDER BY name COLLATE NOCASE", [], |r| {
        Ok(Group { id: r.get(0)?, name: r.get(1)?, collapsed: r.get(2)? })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    fn setup() -> (Db, String) {
        let db = Db::memory().unwrap();
        let n = db.with(|c| upsert_network(c, Some("10.0.0.1"), None, "10.0.0.0/24", "Wi-Fi")).unwrap();
        (db, n.id)
    }
    fn manual(name: &str, ip: &str) -> ManualDevice {
        ManualDevice { name: name.into(), ip: Some(ip.into()), mac: None, category: Some("server".into()), notes: String::new() }
    }

    #[test]
    fn network_identity_prefers_gateway_mac() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let up = |mac| upsert_network(c, Some("192.168.1.1"), mac, "192.168.1.0/24", "Wi-Fi").unwrap().id;
            let hidden = up(None);
            // The MAC becomes visible: same network, now with a stronger identity.
            assert_eq!(up(Some("aa:aa:aa:aa:aa:aa")), hidden);
            // Another site with the same numbering but a different router.
            assert_ne!(up(Some("bb:bb:bb:bb:bb:bb")), hidden);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn manual_devices_and_patches() {
        let (db, net) = setup();
        db.with(|c| {
            let d = create_manual(c, &net, &manual("NAS", "10.0.0.9"))?;
            assert_eq!((d.category_certainty, d.primary_ip()), (Certainty::Confirmed, Some("10.0.0.9")));
            assert!(create_manual(c, &net, &manual("Copy", "10.0.0.9")).is_err());
            assert!(create_manual(c, &net, &manual("Bad", "10.0.0")).is_err());
            let p: DevicePatch =
                serde_json::from_str(r#"{"name":"Box","tags":["a"," a ","b"],"webUrl":"http://10.0.0.9:5000","sshPort":22}"#).unwrap();
            let d = patch(c, &d.id, &p)?;
            assert_eq!((d.name.as_str(), d.tags.len(), d.ssh_port), ("Box", 2, Some(22)));
            let clear: DevicePatch = serde_json::from_str(r#"{"webUrl":null}"#).unwrap();
            let d = patch(c, &d.id, &clear)?;
            assert_eq!((d.web_url, d.ssh_port), (None, Some(22)));
            let evil: DevicePatch = serde_json::from_str(r#"{"webUrl":"javascript:alert(1)"}"#).unwrap();
            assert!(patch(c, &d.id, &evil).is_err());
            assert!(serde_json::from_str::<DevicePatch>(r#"{"isSelf":true}"#).is_err());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn merge_moves_history() {
        let (db, net) = setup();
        db.with(|c| {
            let a = create_manual(c, &net, &manual("Phone", "10.0.0.5"))?;
            let b = create_manual(c, &net, &manual("Phone again", "10.0.0.6"))?;
            c.execute("INSERT INTO reach VALUES(?1,5,'online',1.0)", [&b.id])?;
            let m = merge(c, &a.id, &b.id)?;
            assert_eq!(m.addresses.len(), 2);
            assert_eq!(m.name, "Phone");
            assert!(get(c, &b.id).is_err());
            assert_eq!(c.query_row("SELECT count(*) FROM reach WHERE device_id=?1", [&a.id], |r| r.get::<_, i64>(0))?, 1);
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn port_exposure_changes_need_a_baseline() {
        let (db, net) = setup();
        db.with(|c| {
            let d = create_manual(c, &net, &manual("NAS", "10.0.0.9"))?;
            let open = |p: &[u16]| p.iter().map(|p| (*p, "x".to_string())).collect::<Vec<_>>();
            assert_eq!(save_port_check(c, &d.id, &[22, 80], &open(&[22]))?, None);
            assert_eq!(save_port_check(c, &d.id, &[22, 80], &open(&[80]))?, Some((vec![80], vec![22])));
            // 443 was never checked before, so finding it open is not a change.
            assert_eq!(save_port_check(c, &d.id, &[443], &open(&[443]))?, Some((vec![], vec![])));
            assert_eq!(get(c, &d.id)?.services.len(), 2);
            Ok(())
        })
        .unwrap();
    }
}
