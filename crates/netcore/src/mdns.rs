//! Multicast DNS service discovery.

use crate::error::{NetError, Result};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    net::IpAddr,
    time::Duration,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct MdnsService {
    /// `_ssh._tcp`
    pub kind: String,
    pub instance: String,
    pub port: u16,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct MdnsDevice {
    pub hostname: Option<String>,
    pub addrs: BTreeSet<IpAddr>,
    pub services: BTreeSet<MdnsService>,
    /// Descriptive TXT values such as `model` or `fn`, lowercased keys.
    pub txt: BTreeMap<String, String>,
}

const META: &str = "_services._dns-sd._udp.local.";
/// Asked for directly, because some devices do not answer the enumeration query.
const COMMON: &[&str] = &[
    "_device-info._tcp.local.",
    "_http._tcp.local.",
    "_https._tcp.local.",
    "_ssh._tcp.local.",
    "_smb._tcp.local.",
    "_workstation._tcp.local.",
    "_airplay._tcp.local.",
    "_raop._tcp.local.",
    "_googlecast._tcp.local.",
    "_ipp._tcp.local.",
    "_ipps._tcp.local.",
    "_printer._tcp.local.",
    "_pdl-datastream._tcp.local.",
    "_hap._tcp.local.",
    "_companion-link._tcp.local.",
    "_spotify-connect._tcp.local.",
    "_sonos._tcp.local.",
    "_homekit._tcp.local.",
    "_home-assistant._tcp.local.",
    "_esphomelib._tcp.local.",
    "_matter._tcp.local.",
    "_rdlink._tcp.local.",
    "_amzn-wplay._tcp.local.",
];
const TXT_KEYS: &[&str] = &["model", "md", "fn", "am", "ty", "manufacturer", "osxvers", "product", "usb_mfg", "usb_mdl", "srcvers"];
const MAX_TYPES: usize = 96;

/// `Living Room._airplay._tcp.local.` → (`Living Room`, `_airplay._tcp`)
pub fn split_fullname(full: &str, ty: &str) -> (String, String) {
    let kind = ty.trim_end_matches('.').trim_end_matches(".local").to_string();
    let instance = full.trim_end_matches('.').strip_suffix(ty.trim_end_matches('.')).unwrap_or(full).trim_end_matches('.');
    (instance.replace("\\.", ".").replace("\\\\", "\\"), kind)
}

/// Browse one interface for `wait`, keyed by advertised host name.
pub async fn discover(iface: &str, wait: Duration) -> Result<Vec<MdnsDevice>> {
    let err = |e: mdns_sd::Error| NetError::Unsupported(format!("mDNS is unavailable: {e}"));
    let daemon = ServiceDaemon::new().map_err(err)?;
    let result = browse(&daemon, iface, wait).await.map_err(err);
    let _ = daemon.shutdown();
    result
}

async fn browse(daemon: &ServiceDaemon, iface: &str, wait: Duration) -> mdns_sd::Result<Vec<MdnsDevice>> {
    use futures::stream::{SelectAll, StreamExt};
    daemon.disable_interface(IfKind::All)?;
    daemon.enable_interface(IfKind::Name(iface.to_string()))?;
    let mut streams = SelectAll::new();
    let mut types: BTreeSet<String> = COMMON.iter().map(|s| (*s).to_string()).collect();
    streams.push(daemon.browse(META)?.into_stream());
    for t in &types {
        streams.push(daemon.browse(t)?.into_stream());
    }
    let mut hosts: HashMap<String, MdnsDevice> = HashMap::new();
    let deadline = tokio::time::sleep(wait);
    tokio::pin!(deadline);
    loop {
        let event = tokio::select! {
            () = &mut deadline => break,
            e = streams.next() => match e { Some(e) => e, None => break },
        };
        match event {
            // The enumeration query answers with service types in place of instances.
            ServiceEvent::ServiceFound(ty, full) if ty == META => {
                if types.len() < MAX_TYPES
                    && full.ends_with(".local.")
                    && types.insert(full.clone())
                    && let Ok(rx) = daemon.browse(&full)
                {
                    streams.push(rx.into_stream());
                }
            }
            ServiceEvent::ServiceResolved(s) => {
                let host = s.get_hostname().trim_end_matches('.').to_string();
                if hosts.len() >= 1024 && !hosts.contains_key(&host) {
                    continue;
                }
                let d = hosts.entry(host.clone()).or_default();
                d.hostname = Some(host);
                d.addrs.extend(s.get_addresses().iter().map(|a| a.to_ip_addr()));
                let (instance, kind) = split_fullname(s.get_fullname(), &s.ty_domain);
                d.services.insert(MdnsService { kind, instance, port: s.get_port() });
                for p in s.get_properties().iter() {
                    let key = p.key().to_ascii_lowercase();
                    let val: String = p.val_str().chars().filter(|c| !c.is_control()).take(120).collect();
                    if TXT_KEYS.contains(&key.as_str()) && !val.is_empty() {
                        d.txt.entry(key).or_insert(val);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(hosts.into_values().filter(|d| !d.addrs.is_empty()).collect())
}

#[cfg(test)]
mod tests {
    use super::split_fullname;

    #[test]
    fn splits_names() {
        assert_eq!(
            split_fullname("Living Room._airplay._tcp.local.", "_airplay._tcp.local."),
            ("Living Room".into(), "_airplay._tcp".into())
        );
        assert_eq!(split_fullname("a\\.b._http._tcp.local.", "_http._tcp.local.").0, "a.b");
    }
}
