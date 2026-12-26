//! Limits on what may be probed. Every active discovery path goes through [`Scope`].

use crate::error::{NetError, Result};
use ipnet::{IpNet, Ipv4Net};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Largest IPv4 range one sweep may cover (a /20).
pub const MAX_SWEEP_HOSTS: u32 = 4096;

pub fn is_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            // 100.64/10 is carrier-grade NAT space, also used by overlay VPNs.
            v4.is_private() || v4.is_link_local() || v4.is_loopback() || (o[0] == 100 && (64..128).contains(&o[1]))
        }
        IpAddr::V6(v6) => v6.is_loopback() || is_v6_link_local(v6) || (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

pub fn is_v6_link_local(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xffc0) == 0xfe80
}

/// Parse and normalise a user supplied range. `attached` lists the subnets of this computer's own
/// interfaces: a public range is only acceptable when the computer is directly connected to it.
pub fn parse_range(input: &str, attached: &[IpNet]) -> Result<IpNet> {
    let text = input.trim();
    let net: IpNet = if text.contains('/') {
        text.parse().map_err(|_| NetError::Invalid(format!("\"{text}\" is not a valid subnet. Use a form like 192.168.1.0/24.")))?
    } else {
        text.parse::<IpAddr>().map(IpNet::from).map_err(|_| NetError::Invalid(format!("\"{text}\" is not a valid address or subnet")))?
    };
    let net = net.trunc();
    if net.addr().is_unspecified() || net.addr().is_multicast() {
        return Err(NetError::Invalid("That range does not contain device addresses".into()));
    }
    if let IpNet::V4(v4) = net
        && u64::from(host_count(&v4)) > u64::from(MAX_SWEEP_HOSTS)
    {
        return Err(NetError::Invalid(format!(
            "{net} is too large to discover. The largest supported IPv4 range is a /20 ({MAX_SWEEP_HOSTS} addresses)."
        )));
    }
    let whole_range_local = is_local(net.network()) && is_local(net.broadcast());
    if !whole_range_local && !attached.iter().any(|a| a.contains(&net)) {
        return Err(NetError::Invalid(format!(
            "{net} is a public range that this computer is not connected to, so BakuNet will not discover it"
        )));
    }
    Ok(net)
}

fn host_count(net: &Ipv4Net) -> u32 {
    1u32.checked_shl(32 - u32::from(net.prefix_len())).unwrap_or(u32::MAX)
}

/// A set of ranges the user confirmed they may administer.
#[derive(Debug, Clone, Default)]
pub struct Scope(Vec<IpNet>);

impl Scope {
    pub fn new(ranges: Vec<IpNet>) -> Self {
        Self(ranges)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn ranges(&self) -> &[IpNet] {
        &self.0
    }
    pub fn contains(&self, ip: IpAddr) -> bool {
        self.0.iter().any(|n| n.contains(&ip))
    }
    pub fn check(&self, ip: IpAddr) -> Result<()> {
        if self.contains(ip) { Ok(()) } else { Err(NetError::Invalid(format!("{ip} is outside the authorized discovery ranges"))) }
    }
    /// Every IPv4 host address in scope, without network and broadcast addresses or duplicates.
    pub fn sweep_targets(&self) -> Vec<Ipv4Addr> {
        let mut out: Vec<Ipv4Addr> = self
            .0
            .iter()
            .filter_map(|n| match n {
                IpNet::V4(v4) if host_count(v4) <= MAX_SWEEP_HOSTS => Some(v4.hosts()),
                _ => None,
            })
            .flatten()
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_and_accepts_private_ranges() {
        assert_eq!(parse_range(" 192.168.1.77/24 ", &[]).unwrap().to_string(), "192.168.1.0/24");
        assert_eq!(parse_range("10.0.0.5", &[]).unwrap().to_string(), "10.0.0.5/32");
        assert!(parse_range("fd00::/64", &[]).is_ok());
    }

    #[test]
    fn rejects_bad_large_and_public_ranges() {
        for bad in ["", "10.0.0.0/33", "300.1.1.1/24", "hello", "0.0.0.0/24", "224.0.0.0/24", "10.0.0.0/8", "0.0.0.0/0"] {
            assert!(parse_range(bad, &[]).is_err(), "{bad} should be rejected");
        }
        assert!(parse_range("8.8.8.0/24", &[]).is_err());
        // Straddles the end of private space.
        assert!(parse_range("172.32.0.0/24", &[]).is_err());
        // Allowed only when directly attached.
        let attached = ["8.8.8.0/24".parse().unwrap()];
        assert!(parse_range("8.8.8.0/25", &attached).is_ok());
        assert!(parse_range("8.8.0.0/20", &attached).is_err());
    }

    #[test]
    fn sweep_skips_network_and_broadcast_and_dedups() {
        let s = Scope::new(vec!["10.0.0.0/30".parse().unwrap(), "10.0.0.0/29".parse().unwrap()]);
        let t = s.sweep_targets();
        assert_eq!(t.first().unwrap().to_string(), "10.0.0.1");
        assert_eq!(t.len(), 6);
        assert!(s.check("10.0.0.3".parse().unwrap()).is_ok());
        assert!(s.check("10.0.0.9".parse().unwrap()).is_err());
        let single = Scope::new(vec!["10.0.0.5/32".parse().unwrap()]);
        assert_eq!(single.sweep_targets().len(), 1);
    }
}
