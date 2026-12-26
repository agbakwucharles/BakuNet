//! Network interface inventory and traffic counters.

use crate::{oui, scope};
use ipnet::IpNet;
use serde::Serialize;
use std::{collections::HashMap, net::IpAddr};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IfaceKind {
    Ethernet,
    Wifi,
    Vpn,
    Cellular,
    Bridge,
    Virtual,
    Loopback,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct IfAddr {
    pub ip: IpAddr,
    pub prefix: u8,
    pub netmask: IpAddr,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Iface {
    pub index: u32,
    pub name: String,
    pub label: String,
    pub kind: IfaceKind,
    pub mac: Option<String>,
    /// The OS returned its privacy placeholder instead of the real address.
    pub mac_hidden: bool,
    pub ipv4: Vec<IfAddr>,
    pub ipv6: Vec<IfAddr>,
    pub up: bool,
    pub is_default: bool,
    pub gateway: Option<IpAddr>,
    pub gateway_v6: Option<IpAddr>,
    pub gateway_mac: Option<String>,
    pub dns: Vec<IpAddr>,
    pub speed_bps: Option<u64>,
    pub mtu: Option<u32>,
    /// Offered for discovery by default. Virtual, VPN and loopback interfaces are not.
    pub discoverable: bool,
}

impl Iface {
    pub fn subnets(&self) -> Vec<IpNet> {
        self.ipv4.iter().chain(&self.ipv6).filter_map(|a| IpNet::new(a.ip, a.prefix).ok()).map(|n| n.trunc()).collect()
    }
    /// The IPv4 subnet to suggest for discovery.
    pub fn primary_subnet(&self) -> Option<IpNet> {
        self.ipv4
            .iter()
            .find(|a| scope::is_local(a.ip))
            .or(self.ipv4.first())
            .and_then(|a| IpNet::new(a.ip, a.prefix).ok())
            .map(|n| n.trunc())
    }
}

fn starts_with_unit(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix).is_some_and(|r| r.is_empty() || r.starts_with(|c: char| c.is_ascii_digit()))
}

/// Combine the OS type with naming conventions, because VPN and container interfaces usually
/// report themselves as plain Ethernet or "unknown".
pub fn classify(name: &str, label: &str, os_type: netdev::interface::types::InterfaceType, loopback: bool) -> IfaceKind {
    use netdev::interface::types::InterfaceType as T;
    let n = name.to_ascii_lowercase();
    let l = label.to_ascii_lowercase();
    if loopback || os_type == T::Loopback || starts_with_unit(&n, "lo") {
        return IfaceKind::Loopback;
    }
    let unit = |ps: &[&str]| ps.iter().any(|p| starts_with_unit(&n, p));
    if unit(&["utun", "tun", "tap", "wg", "ppp", "ipsec", "tailscale", "zt", "nordlynx", "proton"])
        || ["vpn", "wireguard", "tailscale", "wintun", "tap-windows"].iter().any(|p| l.contains(p))
        || n.starts_with("zt")
        || matches!(os_type, T::Tunnel | T::Ppp)
    {
        return IfaceKind::Vpn;
    }
    if unit(&[
        "awdl", "llw", "anpi", "gif", "stf", "ap", "nan", "vmnet", "vboxnet", "virbr", "docker", "podman", "cni", "dummy", "ifb", "vnic",
        "lxcbr", "lxdbr",
    ]) || ["veth", "br-", "vnet", "cali", "flannel", "vxlan"].iter().any(|p| n.starts_with(p))
        || ["hyper-v", "virtualbox", "vmware", "virtual"].iter().any(|p| l.contains(p))
        || matches!(os_type, T::ProprietaryVirtual | T::PeerToPeerWireless)
    {
        return IfaceKind::Virtual;
    }
    if os_type == T::Wireless80211 || n.starts_with("wl") || l.contains("wi-fi") || l.contains("wireless") {
        return IfaceKind::Wifi;
    }
    if matches!(os_type, T::Wwan | T::Wwanpp | T::Wwanpp2 | T::Wman) || n.starts_with("wwan") {
        return IfaceKind::Cellular;
    }
    if os_type == T::Bridge || starts_with_unit(&n, "bridge") || starts_with_unit(&n, "br") {
        return IfaceKind::Bridge;
    }
    if matches!(os_type, T::Ethernet | T::GigabitEthernet | T::FastEthernetT | T::FastEthernetFx | T::Ethernet3Megabit) {
        return IfaceKind::Ethernet;
    }
    IfaceKind::Other
}

/// Blocking: reads OS tables. Call from a blocking task.
pub fn list() -> Vec<Iface> {
    let mut out: Vec<Iface> = netdev::get_interfaces().into_iter().map(convert).collect();
    // A default route through a VPN and a physical interface can both claim the flag. Keep the OS's first.
    let mut seen = false;
    for i in &mut out {
        i.is_default &= !seen;
        seen |= i.is_default;
    }
    out.sort_by_key(|i| (!i.is_default, !i.up, i.ipv4.is_empty(), !i.discoverable, i.index));
    out
}

fn convert(i: netdev::Interface) -> Iface {
    let label = i.friendly_name.clone().or(i.description.clone()).unwrap_or_else(|| i.name.clone());
    let kind = classify(&i.name, &format!("{label} {}", i.description.as_deref().unwrap_or("")), i.if_type, i.is_loopback());
    let gateway = i.gateway.as_ref();
    Iface {
        index: i.index,
        mac_hidden: i.mac_addr.is_some_and(|m| m.to_string().eq_ignore_ascii_case("02:00:00:00:00:00")),
        mac: i.mac_addr.and_then(|m| oui::normalize_mac(&m.to_string())),
        ipv4: i.ipv4.iter().map(|n| IfAddr { ip: n.addr().into(), prefix: n.prefix_len(), netmask: n.netmask().into() }).collect(),
        ipv6: i.ipv6.iter().map(|n| IfAddr { ip: n.addr().into(), prefix: n.prefix_len(), netmask: n.netmask().into() }).collect(),
        up: i.is_up() && i.is_running(),
        is_default: i.default,
        gateway: gateway.and_then(|g| g.ipv4.first()).map(|g| IpAddr::V4(*g)),
        gateway_v6: gateway.and_then(|g| g.ipv6.first()).map(|g| IpAddr::V6(*g)),
        gateway_mac: gateway.and_then(|g| oui::normalize_mac(&g.mac_addr.to_string())),
        dns: i.dns_servers.clone(),
        speed_bps: i.transmit_speed.into_iter().chain(i.receive_speed).max().filter(|s| *s > 0),
        mtu: i.mtu,
        discoverable: matches!(kind, IfaceKind::Ethernet | IfaceKind::Wifi | IfaceKind::Bridge) && !i.ipv4.is_empty(),
        name: i.name,
        label,
        kind,
    }
}

/// 64-bit cumulative traffic counters. The 32-bit counters in `getifaddrs` wrap every 4 GiB on
/// macOS, so these come from a separate source.
#[derive(Default)]
pub struct CounterSource(Option<sysinfo::Networks>);

impl CounterSource {
    /// Total (received, transmitted) bytes since boot, keyed by interface name.
    pub fn read(&mut self) -> HashMap<String, (u64, u64)> {
        if let Some(n) = &mut self.0 {
            n.refresh(true);
        } else {
            self.0 =
                sysinfo::Networks::new_with_refreshed_list().inspect_err(|e| log::warn!("Interface counters are unavailable: {e}")).ok();
        }
        self.0
            .iter()
            .flat_map(|n| n.iter())
            .map(|(n, d)| (n.to_string_lossy().into_owned(), (d.total_received(), d.total_transmitted())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use netdev::interface::types::InterfaceType as T;

    #[test]
    fn classifies_by_name_and_type() {
        let k = |n: &str, l: &str, t| classify(n, l, t, false);
        assert_eq!(k("en0", "Wi-Fi", T::Ethernet), IfaceKind::Wifi);
        assert_eq!(k("en5", "USB LAN", T::Ethernet), IfaceKind::Ethernet);
        assert_eq!(k("enp3s0", "enp3s0", T::Ethernet), IfaceKind::Ethernet);
        assert_eq!(k("wlp2s0", "wlp2s0", T::Ethernet), IfaceKind::Wifi);
        assert_eq!(k("utun3", "utun3", T::Unknown), IfaceKind::Vpn);
        assert_eq!(k("wg0", "wg0", T::Unknown), IfaceKind::Vpn);
        assert_eq!(k("docker0", "docker0", T::Ethernet), IfaceKind::Virtual);
        assert_eq!(k("veth12ab", "veth12ab", T::Ethernet), IfaceKind::Virtual);
        assert_eq!(k("br-9f3c", "br-9f3c", T::Ethernet), IfaceKind::Virtual);
        assert_eq!(k("br0", "br0", T::Ethernet), IfaceKind::Bridge);
        assert_eq!(k("awdl0", "awdl0", T::Ethernet), IfaceKind::Virtual);
        assert_eq!(k("{GUID}", "vEthernet Hyper-V Virtual Ethernet Adapter", T::Ethernet), IfaceKind::Virtual);
        assert_eq!(k("lo0", "lo0", T::Unknown), IfaceKind::Loopback);
        assert_eq!(classify("x", "x", T::Ethernet, true), IfaceKind::Loopback);
    }

    #[test]
    fn real_machine_has_a_loopback_that_is_not_discoverable() {
        let all = list();
        let lo = all.iter().find(|i| i.kind == IfaceKind::Loopback).expect("loopback");
        assert!(!lo.discoverable);
        assert!(all.iter().filter(|i| i.is_default).count() <= 1);
        assert!(!CounterSource::default().read().is_empty());
    }
}
