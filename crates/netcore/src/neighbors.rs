//! The operating system's ARP (IPv4) and neighbour discovery (IPv6) tables.
//!
//! Sending any packet to an on-link address makes the OS resolve its MAC address, so reading these
//! tables after a sweep finds devices that drop ICMP, without raw sockets or elevated privileges.

use crate::{error::Result, oui};
use serde::Serialize;
use std::net::IpAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NeighborState {
    /// The OS exchanged traffic with this address moments ago.
    Reachable,
    /// Resolved earlier. The device may have left since.
    Cached,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Neighbor {
    pub ip: IpAddr,
    pub mac: String,
    pub iface: String,
    pub state: NeighborState,
}

fn neighbor(ip: &str, mac: &str, iface: &str, state: NeighborState) -> Option<Neighbor> {
    let ip: IpAddr = ip.split('%').next()?.parse().ok()?;
    let mac = oui::normalize_mac(mac)?;
    // Group addresses (multicast, broadcast) are not devices.
    let group = u8::from_str_radix(&mac[..2], 16).ok()? & 1 == 1;
    (!ip.is_multicast() && !ip.is_unspecified() && !group).then(|| Neighbor { ip, mac, iface: iface.into(), state })
}

/// macOS `arp -anl`: Neighbor, Linklayer Address, Expire(O), Expire(I), Netif, Refs, Prbs.
pub fn parse_macos_arp(text: &str) -> Vec<Neighbor> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            neighbor(f.first()?, f.get(1)?, f.get(4)?, NeighborState::Cached)
        })
        .collect()
}

/// macOS `ndp -an`: Neighbor, Linklayer Address, Netif, Expire, State, Flags.
pub fn parse_macos_ndp(text: &str) -> Vec<Neighbor> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            // "permanent" entries are this computer's own addresses.
            if f.get(3) == Some(&"permanent") {
                return None;
            }
            let state = if f.get(4) == Some(&"R") { NeighborState::Reachable } else { NeighborState::Cached };
            neighbor(f.first()?, f.get(1)?, f.get(2)?, state)
        })
        .collect()
}

/// Linux `ip neigh show`: `192.168.1.1 dev eth0 lladdr aa:… REACHABLE`.
pub fn parse_ip_neigh(text: &str) -> Vec<Neighbor> {
    text.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let after = |key: &str| f.iter().position(|x| *x == key).and_then(|i| f.get(i + 1)).copied();
            let state = match *f.last()? {
                "REACHABLE" | "DELAY" | "PROBE" => NeighborState::Reachable,
                "FAILED" | "INCOMPLETE" | "NOARP" => return None,
                _ => NeighborState::Cached,
            };
            neighbor(f.first()?, after("lladdr")?, after("dev")?, state)
        })
        .collect()
}

/// Linux `/proc/net/arp`, used when iproute2 is missing.
pub fn parse_proc_arp(text: &str) -> Vec<Neighbor> {
    text.lines()
        .skip(1)
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let flags = u32::from_str_radix(f.get(2)?.trim_start_matches("0x"), 16).ok()?;
            if flags & 0x2 == 0 {
                return None;
            }
            neighbor(f.first()?, f.get(3)?, f.get(5)?, NeighborState::Cached)
        })
        .collect()
}

/// Fixed program paths and arguments only, never a shell and never user input.
#[cfg(unix)]
#[allow(dead_code)]
async fn run(paths: &[&str], args: &[&str]) -> Option<String> {
    let path = paths.iter().find(|p| std::path::Path::new(p).exists())?;
    let run =
        tokio::process::Command::new(path).args(args).env("LC_ALL", "C").stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(5), run).await.ok()?.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "macos")]
pub async fn table() -> Result<Vec<Neighbor>> {
    let (arp, ndp) = tokio::join!(run(&["/usr/sbin/arp"], &["-anl"]), run(&["/usr/sbin/ndp"], &["-an"]));
    let mut out = parse_macos_arp(&arp.unwrap_or_default());
    out.extend(parse_macos_ndp(&ndp.unwrap_or_default()));
    Ok(out)
}

#[cfg(target_os = "linux")]
pub async fn table() -> Result<Vec<Neighbor>> {
    if let Some(text) = run(&["/usr/sbin/ip", "/sbin/ip", "/usr/bin/ip", "/bin/ip"], &["neigh", "show"]).await {
        return Ok(parse_ip_neigh(&text));
    }
    Ok(parse_proc_arp(&std::fs::read_to_string("/proc/net/arp")?))
}

#[cfg(windows)]
pub async fn table() -> Result<Vec<Neighbor>> {
    tokio::task::spawn_blocking(windows_table).await.map_err(|e| std::io::Error::other(e.to_string()))?
}

#[cfg(windows)]
fn windows_table() -> Result<Vec<Neighbor>> {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{FreeMibTable, GetIpNetTable2, MIB_IPNET_TABLE2},
        Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, NlnsDelay, NlnsPermanent, NlnsProbe, NlnsReachable, NlnsStale},
    };
    let mut table: *mut MIB_IPNET_TABLE2 = std::ptr::null_mut();
    // SAFETY: the out-pointer is valid, and on success the OS returns NumEntries initialised rows
    // that stay alive until FreeMibTable.
    unsafe {
        let code = GetIpNetTable2(AF_UNSPEC, &mut table);
        if code != 0 {
            return Err(std::io::Error::from_raw_os_error(code as i32).into());
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        let mut out = Vec::new();
        for r in rows {
            #[allow(non_upper_case_globals)]
            let state = match r.State {
                NlnsReachable | NlnsDelay | NlnsProbe => NeighborState::Reachable,
                NlnsStale | NlnsPermanent => NeighborState::Cached,
                _ => continue,
            };
            let ip = match r.Address.si_family {
                AF_INET => IpAddr::from(Ipv4Addr::from(u32::from_be(r.Address.Ipv4.sin_addr.S_un.S_addr))),
                AF_INET6 => IpAddr::from(Ipv6Addr::from(r.Address.Ipv6.sin6_addr.u.Byte)),
                _ => continue,
            };
            if r.PhysicalAddressLength != 6 {
                continue;
            }
            let mac = r.PhysicalAddress[..6].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":");
            out.extend(neighbor(&ip.to_string(), &mac, &r.InterfaceIndex.to_string(), state));
        }
        FreeMibTable(table.cast());
        Ok(out)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub async fn table() -> Result<Vec<Neighbor>> {
    Err(crate::NetError::Unsupported("The neighbour table is not supported on this platform".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_arp() {
        let n = parse_macos_arp(
            "Neighbor                Linklayer Address Expire(O) Expire(I)          Netif Refs Prbs\n\
             10.0.0.1                98:9d:5d:5e:43:c  2m59s     2m59s          en0    1\n\
             10.0.0.85               (incomplete)      (none)    (none)         en0\n\
             10.0.0.255              ff:ff:ff:ff:ff:ff (none)    (none)         en0\n\
             224.0.0.251             1:0:5e:0:0:fb     (none)    (none)         en0\n",
        );
        assert_eq!(n.len(), 1);
        assert_eq!((n[0].mac.as_str(), n[0].iface.as_str()), ("98:9d:5d:5e:43:0c", "en0"));
    }

    #[test]
    fn macos_ndp() {
        let n = parse_macos_ndp(
            "Neighbor                                Linklayer Address  Netif Expire    St Flgs Prbs\n\
             2601:281::7bf5                          68:ca:c4:8f:89:22    en0 permanent R\n\
             fe80::1%en0                             96:75:70:80:b9:f1    en0 23h59m32s S  R\n\
             fe80::2%en0                             96:75:70:80:b9:f2    en0 3s        R\n\
             fe80::3%en0                             (incomplete)         en0 1s        I\n",
        );
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].ip.to_string(), "fe80::1");
        assert_eq!(n[0].state, NeighborState::Cached);
        assert_eq!(n[1].state, NeighborState::Reachable);
    }

    #[test]
    fn linux_formats() {
        let n = parse_ip_neigh(
            "192.168.1.1 dev eth0 lladdr aa:bb:cc:dd:ee:01 REACHABLE\n\
             192.168.1.9 dev eth0 FAILED\n\
             192.168.1.8 dev eth0 INCOMPLETE\n\
             fe80::1 dev eth0 lladdr aa:bb:cc:dd:ee:01 router STALE\n",
        );
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].state, NeighborState::Reachable);
        assert_eq!(n[1].state, NeighborState::Cached);
        let p = parse_proc_arp(
            "IP address       HW type     Flags       HW address            Mask     Device\n\
             192.168.1.1      0x1         0x2         aa:bb:cc:dd:ee:01     *        eth0\n\
             192.168.1.7      0x1         0x0         00:00:00:00:00:00     *        eth0\n",
        );
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].iface, "eth0");
    }
}
