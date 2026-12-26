//! Turning raw sightings into a stable device inventory.

use crate::{
    db::devices,
    error::Result,
    events::Draft,
    identify::{self, Hints},
    models::*,
};
use bakunet_netcore::{oui, scope::Scope};
use rusqlite::{Connection, params};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    net::IpAddr,
};

/// Everything one scan learned about one device.
#[derive(Debug, Clone, Default)]
pub struct Sighting {
    pub ips: BTreeSet<IpAddr>,
    pub mac: Option<String>,
    pub hostname: Option<String>,
    /// The name came from the device itself (mDNS), which makes it usable as an identity.
    pub hostname_is_own: bool,
    pub latency: Option<f64>,
    /// The device answered during this scan.
    pub responded: bool,
    pub sources: BTreeSet<&'static str>,
    pub services: Vec<DeviceService>,
    pub hints: Hints,
}

impl Sighting {
    fn absorb(&mut self, o: Sighting) {
        self.ips.extend(o.ips);
        self.mac = self.mac.take().or(o.mac);
        if self.hostname.is_none() || (o.hostname_is_own && !self.hostname_is_own) {
            self.hostname = o.hostname.or(self.hostname.take());
            self.hostname_is_own |= o.hostname_is_own;
        }
        self.latency = match (self.latency, o.latency) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.responded |= o.responded;
        self.sources.extend(o.sources);
        self.services.extend(o.services);
        let (h, n) = (&mut self.hints, o.hints);
        h.is_self |= n.is_self;
        h.is_gateway |= n.is_gateway;
        h.model = h.model.take().or(n.model);
        h.upnp_type = h.upnp_type.take().or(n.upnp_type);
        h.upnp_server = h.upnp_server.take().or(n.upnp_server);
        h.mdns.extend(n.mdns);
    }
}

/// Combine sightings that share a MAC, an address or a self-announced name.
pub fn combine(input: Vec<Sighting>) -> Vec<Sighting> {
    let mut out: Vec<Option<Sighting>> = Vec::new();
    // MAC-bearing sightings first, so an address joins the hardware it belongs to.
    let (with_mac, without): (Vec<_>, Vec<_>) = input.into_iter().partition(|s| s.mac.is_some());
    for s in with_mac.into_iter().chain(without) {
        let related: Vec<usize> = out
            .iter()
            .enumerate()
            .filter(|(_, o)| {
                o.as_ref().is_some_and(|o| match (&o.mac, &s.mac) {
                    (Some(a), Some(b)) => a == b,
                    _ => {
                        !o.ips.is_disjoint(&s.ips)
                            || (o.hostname_is_own && s.hostname_is_own && o.hostname == s.hostname && o.hostname.is_some())
                    }
                })
            })
            .map(|(i, _)| i)
            .collect();
        let Some((&first, rest)) = related.split_first() else {
            out.push(Some(s));
            continue;
        };
        let mut base = out[first].take().expect("index came from a live entry");
        base.absorb(s);
        for i in rest {
            // Two different MACs never merge, even when one address points at both.
            if out[*i].as_ref().is_some_and(|o| o.mac.is_none() || base.mac.is_none() || o.mac == base.mac)
                && let Some(o) = out[*i].take()
            {
                base.absorb(o);
            }
        }
        out[first] = Some(base);
    }
    out.into_iter().flatten().collect()
}

pub struct Context<'a> {
    pub network_id: &'a str,
    pub iface: &'a str,
    pub scope: &'a Scope,
    pub ts: i64,
    pub offline_after: u32,
    /// `false` for router imports: absence from a router's list says nothing about reachability.
    pub counts_as_scan: bool,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub events: Vec<Draft>,
    pub new_devices: usize,
    pub responded: usize,
}

struct Known {
    d: Device,
    misses: u32,
}

pub fn reconcile(c: &Connection, ctx: &Context, sightings: Vec<Sighting>) -> Result<Outcome> {
    let mut out = Outcome::default();
    let misses: HashMap<String, u32> =
        devices::collect(c, "SELECT id,misses FROM devices WHERE network_id=?1", [ctx.network_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .into_iter()
            .collect();
    let mut known: Vec<Known> =
        devices::list(c, ctx.network_id)?.into_iter().map(|d| Known { misses: misses.get(&d.id).copied().unwrap_or(0), d }).collect();
    let mut seen: HashSet<String> = HashSet::new();

    for s in combine(sightings) {
        // Something must place it on an authorized range. IPv6 comes along with its IPv4 sibling.
        if !s.hints.is_self && !s.ips.iter().any(|ip| ctx.scope.contains(*ip)) {
            continue;
        }
        let matched = find(&known, &s, &seen);
        if let Some(old) = matched.displaced {
            let k = &known[old];
            let ip = s.ips.iter().find(|i| i.is_ipv4()).map(ToString::to_string).unwrap_or_default();
            out.events.push(
                Draft::new(
                    "mac_changed",
                    format!("Different hardware is using {ip}"),
                    format!(
                        "{} previously had this address with MAC {}. It is now used by {}. This is normal when an address is reassigned.",
                        k.d.display_name(),
                        k.d.mac.as_deref().unwrap_or("unknown"),
                        s.mac.as_deref().unwrap_or("unknown")
                    ),
                )
                .device(&k.d.id),
            );
        }
        let id = match matched.index {
            Some(i) => {
                let k = &known[i];
                update(c, ctx, k, &s, &mut out)?;
                k.d.id.clone()
            }
            None => {
                let id = insert(c, ctx, &s)?;
                out.new_devices += 1;
                let d = devices::get(c, &id)?;
                if !s.hints.is_self && !s.hints.is_gateway {
                    let what =
                        [d.primary_ip(), d.vendor.as_deref(), d.mac.as_deref().filter(|_| d.mac_randomized).map(|_| "private MAC address")]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(", ");
                    out.events.push(Draft::new("device_new", format!("New device: {}", d.display_name()), what).device(&id));
                }
                known.push(Known { d, misses: 0 });
                id
            }
        };
        if s.responded {
            out.responded += 1;
        }
        write_details(c, ctx, &id, &s)?;
        seen.insert(id);
    }

    if ctx.counts_as_scan {
        for k in known.iter().filter(|k| !seen.contains(&k.d.id) && !k.d.archived) {
            miss(c, ctx, k, &mut out)?;
        }
    }
    Ok(out)
}

struct Match {
    index: Option<usize>,
    /// A device that used to own this address with different hardware.
    displaced: Option<usize>,
}

fn find(known: &[Known], s: &Sighting, seen: &HashSet<String>) -> Match {
    let hit = |index| Match { index: Some(index), displaced: None };
    if let Some(mac) = &s.mac
        && let Some(i) = known.iter().position(|k| k.d.mac.as_ref() == Some(mac))
    {
        return hit(i);
    }
    if s.hints.is_self
        && let Some(i) = known.iter().position(|k| k.d.is_self)
    {
        return hit(i);
    }
    let by_ip = known.iter().position(|k| {
        !seen.contains(&k.d.id) && k.d.addresses.iter().any(|a| a.current && a.ip.parse().is_ok_and(|ip| s.ips.contains(&ip)))
    });
    if s.mac.is_none() && s.hostname_is_own {
        // Without a MAC, the name a device gives itself follows it across address changes.
        let same: Vec<usize> = known
            .iter()
            .enumerate()
            .filter(|(_, k)| k.d.hostname.is_some() && k.d.hostname == s.hostname && !seen.contains(&k.d.id))
            .map(|(i, _)| i)
            .collect();
        if let [only] = same[..] {
            return hit(only);
        }
    }
    match by_ip {
        Some(i) => match (&known[i].d.mac, &s.mac) {
            (Some(a), Some(b)) if a != b => Match { index: None, displaced: Some(i) },
            _ => hit(i),
        },
        None => Match { index: None, displaced: None },
    }
}

fn insert(c: &Connection, ctx: &Context, s: &Sighting) -> Result<String> {
    let id = new_id();
    c.execute(
        "INSERT INTO devices(id,network_id,mac,first_seen,recognized,is_self,is_gateway,status) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            id,
            ctx.network_id,
            s.mac,
            ctx.ts,
            s.hints.is_self || s.hints.is_gateway,
            s.hints.is_self,
            s.hints.is_gateway,
            if s.responded { "online" } else { "unknown" }
        ],
    )?;
    Ok(id)
}

fn update(c: &Connection, ctx: &Context, k: &Known, s: &Sighting, out: &mut Outcome) -> Result<()> {
    let d = &k.d;
    let current: HashSet<IpAddr> =
        d.addresses.iter().filter(|a| a.current).filter_map(|a| a.ip.parse().ok()).filter(IpAddr::is_ipv4).collect();
    let fresh: Vec<IpAddr> = s.ips.iter().copied().filter(|i| i.is_ipv4() && !current.contains(i)).collect();
    if !fresh.is_empty() && !current.is_empty() && !current.iter().any(|ip| s.ips.contains(ip)) {
        let show = |v: Vec<IpAddr>| v.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ");
        out.events.push(
            Draft::new(
                "ip_changed",
                format!("{} changed address", d.display_name()),
                format!("{} → {}", show(current.iter().copied().collect()), show(fresh)),
            )
            .device(&d.id),
        );
        for ip in &current {
            c.execute("UPDATE device_addrs SET current=0 WHERE device_id=?1 AND ip=?2", params![d.id, ip.to_string()])?;
        }
    }
    if let (None, Some(mac)) = (&d.mac, &s.mac) {
        c.execute("UPDATE devices SET mac=?2 WHERE id=?1", params![d.id, mac])?;
    }
    // Flags can move, for example when the gateway is replaced.
    if ctx.counts_as_scan {
        c.execute("UPDATE devices SET is_gateway=?2,is_self=?3 WHERE id=?1", params![d.id, s.hints.is_gateway, s.hints.is_self])?;
    }
    if s.responded && d.status == "offline" && d.recognized {
        out.events.push(
            Draft::new("device_online", format!("{} is reachable again", d.display_name()), d.primary_ip().unwrap_or_default())
                .device(&d.id),
        );
    }
    Ok(())
}

fn write_details(c: &Connection, ctx: &Context, id: &str, s: &Sighting) -> Result<()> {
    for ip in &s.ips {
        let ip = ip.to_string();
        // An address belongs to one device at a time.
        c.execute(
            "UPDATE device_addrs SET current=0 WHERE ip=?1 AND device_id<>?2 AND device_id IN (SELECT id FROM devices WHERE network_id=?3)",
            params![ip, id, ctx.network_id],
        )?;
        devices::touch_addr(c, id, &ip, ctx.ts)?;
    }
    c.execute("UPDATE device_addrs SET current=0 WHERE device_id=?1 AND ip LIKE '%:%' AND last_seen<?2", params![id, ctx.ts - 86_400_000])?;
    let vendor = s.mac.as_deref().and_then(oui::vendor);
    c.execute(
        "UPDATE devices SET hostname=COALESCE(?2,hostname),vendor=COALESCE(?3,vendor),model=COALESCE(?4,model),iface=CASE WHEN ?5='' THEN iface ELSE ?5 END WHERE id=?1",
        params![id, s.hostname, vendor, s.hints.model, ctx.iface],
    )?;
    let sources: BTreeSet<String> = devices::get(c, id)?.sources.into_iter().chain(s.sources.iter().map(|s| (*s).to_string())).collect();
    c.execute("UPDATE devices SET sources=?2 WHERE id=?1", params![id, serde_json::to_string(&sources)?])?;
    for v in &s.services {
        c.execute(
            "INSERT INTO device_services(device_id,source,name,port,detail,last_seen) VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(device_id,source,name,port) DO UPDATE SET detail=?5,last_seen=?6",
            params![id, v.source, v.name, v.port, v.detail, ctx.ts],
        )?;
    }
    classify(c, id, s)?;
    if ctx.counts_as_scan {
        // Seen without answering means a cached neighbour entry: it may have left.
        let status = if s.responded { "online" } else { "uncertain" };
        c.execute(
            "UPDATE devices SET status=CASE WHEN ?2='uncertain' AND status='offline' THEN 'offline' ELSE ?2 END, misses=CASE WHEN ?2='online' THEN 0 ELSE misses END,
             last_seen=CASE WHEN ?2='online' THEN ?3 ELSE last_seen END, last_latency=?4 WHERE id=?1",
            params![id, status, ctx.ts, s.latency],
        )?;
        c.execute("INSERT OR REPLACE INTO reach(device_id,ts,status,latency) VALUES(?1,?2,?3,?4)", params![id, ctx.ts, status, s.latency])?;
    }
    Ok(())
}

/// Stronger evidence replaces weaker evidence, never the reverse. Partial sightings (a scan where
/// mDNS stayed silent) therefore cannot downgrade what is already known.
fn classify(c: &Connection, id: &str, s: &Sighting) -> Result<()> {
    let d = devices::get(c, id)?;
    let mut h = s.hints.clone();
    h.hostname = s.hostname.clone().or(d.hostname.clone());
    h.vendor = d.vendor.clone();
    h.model = h.model.or(d.model.clone());
    h.mdns.extend(d.services.iter().filter(|x| x.source == "mdns").map(|x| x.name.clone()));
    if let Some(v) = identify::category(&h).filter(|v| v.certainty >= d.category_certainty && d.category_evidence != "Set by you") {
        c.execute(
            "UPDATE devices SET category=?2,category_certainty=?3,category_evidence=?4 WHERE id=?1",
            params![id, v.value, v.certainty.as_str(), v.evidence],
        )?;
    }
    let own = match std::env::consts::OS {
        "macos" => "macOS",
        "windows" => "Windows",
        _ => "Linux",
    };
    if let Some(v) = identify::os(&h, own).filter(|v| v.certainty >= d.os_certainty) {
        c.execute("UPDATE devices SET os=?2,os_certainty=?3 WHERE id=?1", params![id, v.value, v.certainty.as_str()])?;
    }
    Ok(())
}

fn miss(c: &Connection, ctx: &Context, k: &Known, out: &mut Outcome) -> Result<()> {
    let d = &k.d;
    // Without an address in scope the scan never looked for it.
    if !d.addresses.iter().any(|a| a.current && a.ip.parse().is_ok_and(|ip| ctx.scope.contains(ip))) {
        return Ok(());
    }
    let misses = k.misses.saturating_add(1);
    let status = if misses >= ctx.offline_after || d.status == "offline" { "offline" } else { "uncertain" };
    c.execute("UPDATE devices SET misses=?2,status=?3 WHERE id=?1", params![d.id, misses, status])?;
    c.execute("INSERT OR REPLACE INTO reach(device_id,ts,status) VALUES(?1,?2,?3)", params![d.id, ctx.ts, status])?;
    if status == "offline" && d.status != "offline" && d.recognized {
        out.events.push(
            Draft::new(
                "device_offline",
                format!("{} is not responding", d.display_name()),
                format!("No answer in {misses} consecutive scans. It may be off, asleep or ignoring probes."),
            )
            .device(&d.id),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    struct T {
        db: Db,
        net: String,
        scope: Scope,
        ts: i64,
    }
    impl T {
        fn new() -> Self {
            let db = Db::memory().unwrap();
            let net = db.with(|c| devices::upsert_network(c, Some("10.0.0.1"), None, "10.0.0.0/24", "LAN")).unwrap().id;
            Self { db, net, scope: Scope::new(vec!["10.0.0.0/24".parse().unwrap()]), ts: 1_000 }
        }
        fn run(&mut self, scan: bool, s: Vec<Sighting>) -> Outcome {
            self.ts += 60_000;
            let ctx =
                Context { network_id: &self.net, iface: "en0", scope: &self.scope, ts: self.ts, offline_after: 3, counts_as_scan: scan };
            self.db.with(|c| reconcile(c, &ctx, s)).unwrap()
        }
        fn scan(&mut self, s: Vec<Sighting>) -> Outcome {
            self.run(true, s)
        }
        fn all(&self) -> Vec<Device> {
            self.db.with(|c| devices::list(c, &self.net)).unwrap()
        }
        fn recognize(&self) {
            self.db.with(|c| Ok(c.execute("UPDATE devices SET recognized=1", [])?)).unwrap();
        }
    }
    fn at(ip: &str, mac: Option<&str>) -> Sighting {
        Sighting { ips: [ip.parse().unwrap()].into(), mac: mac.map(Into::into), responded: true, latency: Some(2.0), ..Default::default() }
    }
    fn named(ip: &str, host: &str) -> Sighting {
        Sighting { hostname: Some(host.into()), hostname_is_own: true, ..at(ip, None) }
    }
    const A: &str = "00:1b:63:00:00:01";
    const B: &str = "b8:27:eb:00:00:02";
    fn kinds(o: &Outcome) -> Vec<&str> {
        o.events.iter().map(|e| e.kind).collect()
    }

    #[test]
    fn combines_by_mac_ip_and_own_name() {
        let v6 = Sighting { ips: ["fe80::1".parse().unwrap()].into(), mac: Some(A.into()), ..Default::default() };
        let name = Sighting {
            ips: ["10.0.0.5".parse().unwrap(), "fe80::9".parse().unwrap()].into(),
            hostname: Some("mac.local".into()),
            hostname_is_own: true,
            ..Default::default()
        };
        let r = combine(vec![name, at("10.0.0.5", None), at("10.0.0.5", Some(A)), v6, at("10.0.0.6", Some(B))]);
        assert_eq!(r.len(), 2);
        let a = r.iter().find(|s| s.mac.as_deref() == Some(A)).unwrap();
        assert_eq!((a.ips.len(), a.hostname.as_deref()), (3, Some("mac.local")));
        // Different hardware on one address stays apart.
        assert_eq!(combine(vec![at("10.0.0.5", Some(A)), at("10.0.0.5", Some(B))]).len(), 2);
    }

    #[test]
    fn repeat_scans_do_not_duplicate() {
        let mut t = T::new();
        assert_eq!(kinds(&t.scan(vec![at("10.0.0.5", Some(A))])), ["device_new"]);
        let o = t.scan(vec![at("10.0.0.5", Some(A)), at("10.0.0.5", None)]);
        assert!(o.events.is_empty());
        let d = &t.all()[0];
        assert_eq!((t.all().len(), d.vendor.as_deref(), d.status.as_str()), (1, Some("Apple, Inc."), "online"));
    }

    #[test]
    fn follows_a_device_to_a_new_address() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", Some(A)), named("10.0.0.8", "ipad.local")]);
        let o = t.scan(vec![at("10.0.0.6", Some(A)), named("10.0.0.9", "ipad.local")]);
        assert_eq!(kinds(&o), ["ip_changed", "ip_changed"]);
        let all = t.all();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].primary_ip(), Some("10.0.0.6"));
        assert_eq!(all[0].addresses.len(), 2);
    }

    #[test]
    fn different_hardware_on_an_address_is_a_different_device() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", Some(A))]);
        let o = t.scan(vec![at("10.0.0.5", Some(B))]);
        assert_eq!(kinds(&o), ["mac_changed", "device_new"]);
        assert!(o.events[0].detail.contains("normal"));
        assert_eq!(t.all().iter().filter(|d| d.primary_ip() == Some("10.0.0.5") && d.addresses[0].current).count(), 1);
    }

    #[test]
    fn adopts_a_mac_that_becomes_visible() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", None)]);
        assert!(t.scan(vec![at("10.0.0.5", Some(A))]).events.is_empty());
        assert_eq!(t.all()[0].mac.as_deref(), Some(A));
    }

    #[test]
    fn offline_needs_consecutive_misses_and_only_recognised_devices_alert() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", Some(A)), at("10.0.0.6", Some(B))]);
        t.db.with(|c| Ok(c.execute("UPDATE devices SET recognized=1 WHERE mac=?1", [A])?)).unwrap();
        assert!(t.scan(vec![]).events.is_empty());
        assert_eq!(t.all()[0].status, "uncertain");
        t.scan(vec![]);
        assert_eq!(kinds(&t.scan(vec![])), ["device_offline"]);
        assert!(t.scan(vec![]).events.is_empty());
        assert!(t.all().iter().all(|d| d.status == "offline"));
        assert_eq!(kinds(&t.scan(vec![at("10.0.0.5", Some(A)), at("10.0.0.6", Some(B))])), ["device_online"]);
        // One answer resets the count.
        t.scan(vec![]);
        assert_eq!(t.all()[0].status, "uncertain");
    }

    #[test]
    fn a_cached_neighbour_is_uncertain_not_online() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", Some(A))]);
        let seen = t.all()[0].last_seen;
        t.scan(vec![Sighting { responded: false, latency: None, ..at("10.0.0.5", Some(A)) }]);
        let d = &t.all()[0];
        assert_eq!((d.status.as_str(), d.last_seen), ("uncertain", seen));
    }

    #[test]
    fn out_of_scope_sightings_are_ignored() {
        let mut t = T::new();
        let o = t.scan(vec![at("192.168.9.5", Some(A)), at("8.8.8.8", None)]);
        assert_eq!((o.new_devices, t.all().len()), (0, 0));
    }

    #[test]
    fn router_imports_add_but_never_judge_reachability() {
        let mut t = T::new();
        t.scan(vec![at("10.0.0.5", Some(A))]);
        t.recognize();
        for _ in 0..5 {
            t.run(
                false,
                vec![Sighting { responded: false, hostname: Some("cam".into()), sources: ["router"].into(), ..at("10.0.0.7", Some(B)) }],
            );
        }
        let all = t.all();
        assert_eq!(all.iter().map(|d| d.status.as_str()).collect::<Vec<_>>(), ["online", "unknown"]);
    }

    #[test]
    fn user_choices_survive_scans() {
        let mut t = T::new();
        t.scan(vec![named("10.0.0.8", "ipad.local")]);
        let id = t.all()[0].id.clone();
        assert_eq!((t.all()[0].category.as_str(), t.all()[0].category_certainty), ("mobile", Certainty::Inferred));
        t.db.with(|c| devices::patch(c, &id, &serde_json::from_str(r#"{"category":"tv","name":"Kitchen"}"#).unwrap())).unwrap();
        let mut s = named("10.0.0.8", "ipad.local");
        s.hints.is_gateway = true;
        t.scan(vec![s]);
        let d = &t.all()[0];
        assert_eq!((d.category.as_str(), d.display_name().as_str()), ("tv", "Kitchen"));
    }
}
