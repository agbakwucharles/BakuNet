//! Echo request encoding and reply matching. Pure functions over bytes.
#![cfg_attr(windows, allow(dead_code))]

use std::net::{IpAddr, Ipv4Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub id: u16,
    pub seq: u16,
    pub token: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    Echo { ttl: Option<u8> },
    TtlExpired,
    Unreachable(String),
}

pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = data.chunks(2).map(|c| u32::from(u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)]))).sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

pub fn echo_request(v6: bool, key: Key, payload: usize) -> Vec<u8> {
    let mut p = vec![if v6 { 128 } else { 8 }, 0, 0, 0];
    p.extend(key.id.to_be_bytes());
    p.extend(key.seq.to_be_bytes());
    p.extend(key.token.to_be_bytes());
    p.resize(8 + payload.clamp(8, 1400), 0x42);
    if !v6 {
        // The kernel fills in the ICMPv6 checksum, which covers a pseudo header.
        let sum = checksum(&p).to_be_bytes();
        p[2..4].copy_from_slice(&sum);
    }
    p
}

/// Echo replies are matched on the random token, because Linux rewrites the identifier. Errors are
/// matched on the identifier and sequence quoted from the original packet.
pub fn parse(v6: bool, buf: &[u8], key: Key) -> Option<Parsed> {
    if v6 { parse_v6(buf, key) } else { parse_v4(buf, key) }
}

fn parse_v4(buf: &[u8], key: Key) -> Option<Parsed> {
    // macOS includes the IP header, Linux does not. No ICMP type has a high nibble of 4 here.
    let (ttl, icmp) = match buf.first()? {
        b if b >> 4 == 4 => (buf.get(8).copied(), buf.get(usize::from(b & 0xf) * 4..)?),
        _ => (None, buf),
    };
    match icmp.first()? {
        0 => (icmp.get(8..16)? == key.token.to_be_bytes()).then_some(Parsed::Echo { ttl }),
        kind @ (3 | 11) => {
            let inner = icmp.get(8..)?;
            let quoted = inner.get(usize::from(inner.first()? & 0xf) * 4..)?;
            quoted_matches(quoted, 8, key)
                .then(|| if *kind == 11 { Parsed::TtlExpired } else { Parsed::Unreachable(v4_unreachable(icmp[1]).into()) })
        }
        _ => None,
    }
}

fn parse_v6(icmp: &[u8], key: Key) -> Option<Parsed> {
    match icmp.first()? {
        129 => (icmp.get(8..16)? == key.token.to_be_bytes()).then_some(Parsed::Echo { ttl: None }),
        kind @ (1 | 3) => quoted_matches(icmp.get(48..)?, 128, key)
            .then(|| if *kind == 3 { Parsed::TtlExpired } else { Parsed::Unreachable(v6_unreachable(icmp[1]).into()) }),
        _ => None,
    }
}

fn quoted_matches(q: &[u8], kind: u8, key: Key) -> bool {
    q.first() == Some(&kind) && q.get(4..6) == Some(&key.id.to_be_bytes()[..]) && q.get(6..8) == Some(&key.seq.to_be_bytes()[..])
}

pub fn v4_unreachable(code: u8) -> &'static str {
    match code {
        0 => "Network unreachable",
        1 => "Host unreachable",
        2 | 3 => "Protocol or port unreachable",
        4 => "Fragmentation needed",
        9 | 10 | 13 => "Blocked by a firewall",
        _ => "Destination unreachable",
    }
}

pub fn v6_unreachable(code: u8) -> &'static str {
    match code {
        0 => "No route to destination",
        1 | 5 | 6 => "Blocked by a firewall",
        3 => "Address unreachable",
        4 => "Port unreachable",
        _ => "Destination unreachable",
    }
}

#[allow(dead_code)]
pub fn any_addr(v6: bool) -> IpAddr {
    if v6 { std::net::Ipv6Addr::UNSPECIFIED.into() } else { Ipv4Addr::UNSPECIFIED.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const KEY: Key = Key { id: 0x1234, seq: 7, token: 0xdead_beef_0102_0304 };

    fn reply() -> Vec<u8> {
        let mut p = echo_request(false, KEY, 32);
        p[0] = 0;
        p
    }

    #[test]
    fn checksum_validates() {
        let p = echo_request(false, KEY, 33);
        assert_eq!(checksum(&p), 0);
    }

    #[test]
    fn matches_echo_with_and_without_ip_header() {
        assert_eq!(parse(false, &reply(), KEY), Some(Parsed::Echo { ttl: None }));
        let mut with_header = vec![0x45, 0, 0, 0, 0, 0, 0, 0, 57, 1, 0, 0, 10, 0, 0, 1, 10, 0, 0, 2];
        with_header.extend(reply());
        assert_eq!(parse(false, &with_header, KEY), Some(Parsed::Echo { ttl: Some(57) }));
        assert_eq!(parse(false, &reply(), Key { token: 1, ..KEY }), None);
    }

    #[test]
    fn matches_quoted_errors_only_for_our_probe() {
        let mut err = vec![11, 0, 0, 0, 0, 0, 0, 0, 0x45];
        err.extend([0; 19]);
        err.extend(&echo_request(false, KEY, 8)[..8]);
        assert_eq!(parse(false, &err, KEY), Some(Parsed::TtlExpired));
        assert_eq!(parse(false, &err, Key { seq: 8, ..KEY }), None);
        err[0] = 3;
        err[1] = 13;
        assert_eq!(parse(false, &err, KEY), Some(Parsed::Unreachable("Blocked by a firewall".into())));
    }

    #[test]
    fn v6_and_garbage() {
        let mut p = echo_request(true, KEY, 16);
        p[0] = 129;
        assert_eq!(parse(true, &p, KEY), Some(Parsed::Echo { ttl: None }));
        let mut err = vec![3, 0, 0, 0, 0, 0, 0, 0];
        err.extend([0; 40]);
        err.extend(&echo_request(true, KEY, 8)[..8]);
        assert_eq!(parse(true, &err, KEY), Some(Parsed::TtlExpired));
        for junk in [&[][..], &[0], &[0x4f, 1, 2], &[11, 0, 0, 0, 0, 0, 0, 0, 0x4f], &[3; 9]] {
            assert_eq!(parse(false, junk, KEY), None);
            assert_eq!(parse(true, junk, KEY), None);
        }
    }
}
