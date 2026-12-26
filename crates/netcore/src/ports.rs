//! Port discovery on a single, explicitly confirmed host using ordinary TCP connections.

use crate::{
    CancellationToken,
    error::{NetError, Result},
    tcp::{self, Connect},
};
use futures::{StreamExt, stream};
use serde::Serialize;
use std::{collections::BTreeSet, net::IpAddr, time::Duration};

pub const MAX_PORTS: usize = 1024;
pub const MAX_CONCURRENCY: usize = 32;
pub const MAX_RATE: u32 = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PortResult {
    pub port: u16,
    pub service: Option<&'static str>,
    #[serde(flatten)]
    pub result: Connect,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub concurrency: usize,
    pub per_second: u32,
    pub timeout: Duration,
}

/// Parse `22, 80, 8000-8010`.
pub fn parse_ports(input: &str) -> Result<Vec<u16>> {
    let bad = |p: &str| NetError::Invalid(format!("\"{p}\" is not a valid port or range"));
    let mut out = BTreeSet::new();
    for part in input.split([',', ' ', '\n']).map(str::trim).filter(|p| !p.is_empty()) {
        let (a, b) = part.split_once('-').unwrap_or((part, part));
        let a: u16 = a.trim().parse().map_err(|_| bad(part))?;
        let b: u16 = b.trim().parse().map_err(|_| bad(part))?;
        if a == 0 || b < a {
            return Err(bad(part));
        }
        out.extend(a..=b);
        if out.len() > MAX_PORTS {
            return Err(NetError::Invalid(format!("Choose at most {MAX_PORTS} ports per run")));
        }
    }
    if out.is_empty() {
        return Err(NetError::Invalid("Enter at least one port".into()));
    }
    Ok(out.into_iter().collect())
}

/// Conventional service names. A name here says what usually uses the port, not what was detected.
pub fn service_name(port: u16) -> Option<&'static str> {
    Some(match port {
        21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 => "SMTP",
        53 => "DNS",
        80 => "HTTP",
        110 => "POP3",
        139 => "NetBIOS",
        143 => "IMAP",
        389 => "LDAP",
        443 => "HTTPS",
        445 => "SMB",
        465 | 587 => "SMTP submission",
        515 => "LPD printing",
        548 => "AFP",
        554 => "RTSP",
        631 => "IPP printing",
        636 => "LDAPS",
        993 => "IMAPS",
        995 => "POP3S",
        1433 => "SQL Server",
        1521 => "Oracle",
        1883 => "MQTT",
        2049 => "NFS",
        3000 => "HTTP (development)",
        3306 => "MySQL",
        3389 => "RDP",
        5000 => "HTTP (alternate)",
        5432 => "PostgreSQL",
        5900 => "VNC",
        6379 => "Redis",
        8006 => "Proxmox VE",
        8080 => "HTTP (alternate)",
        8123 => "Home Assistant",
        8443 => "HTTPS (alternate)",
        8883 => "MQTT over TLS",
        9000 => "HTTP (alternate)",
        9090 => "HTTP (management)",
        9100 => "Raw printing",
        27017 => "MongoDB",
        32400 => "Plex",
        _ => return None,
    })
}

pub async fn scan(
    ip: IpAddr,
    ports: Vec<u16>,
    opts: Options,
    cancel: &CancellationToken,
    mut on_result: impl FnMut(PortResult),
) -> Result<Vec<PortResult>> {
    let mut tick = tokio::time::interval(Duration::from_secs_f64(1.0 / f64::from(opts.per_second.clamp(1, MAX_RATE))));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The ticker paces how fast connections start, buffer_unordered bounds how many are open.
    let paced = stream::unfold((tick, ports.into_iter()), |(mut tick, mut ports)| async move {
        let port = ports.next()?;
        tick.tick().await;
        Some((port, (tick, ports)))
    });
    let results =
        paced
            .map(|port| async move {
                PortResult { port, service: service_name(port), result: tcp::connect((ip, port).into(), opts.timeout).await }
            })
            .buffer_unordered(opts.concurrency.clamp(1, MAX_CONCURRENCY));
    tokio::pin!(results);
    let mut out = Vec::new();
    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(NetError::Cancelled),
            next = results.next() => match next {
                Some(r) => { on_result(r.clone()); out.push(r); }
                None => break,
            }
        }
    }
    out.sort_by_key(|r| r.port);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ports() {
        assert_eq!(parse_ports("443, 22 80-82,81").unwrap(), vec![22, 80, 81, 82, 443]);
        for bad in ["", "0", "70000", "90-80", "abc", "1-", "1-2000"] {
            assert!(parse_ports(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn scans_a_disposable_listener_and_honours_cancel() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = l.local_addr().unwrap().port();
        let closed = {
            let t = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            t.local_addr().unwrap().port()
        };
        let opts = Options { concurrency: 4, per_second: 200, timeout: Duration::from_secs(3) };
        let mut seen = 0;
        let r = scan("127.0.0.1".parse().unwrap(), vec![open, closed], opts, &CancellationToken::new(), |_| seen += 1).await.unwrap();
        assert_eq!(seen, 2);
        let state = |p| &r.iter().find(|x| x.port == p).unwrap().result;
        assert!(matches!(state(open), Connect::Open { .. }));
        assert!(matches!(state(closed), Connect::Closed { .. }));

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(scan("127.0.0.1".parse().unwrap(), vec![open], opts, &cancelled, |_| ()).await, Err(NetError::Cancelled)));
    }

    #[tokio::test]
    async fn rate_limit_paces_connections() {
        let opts = Options { concurrency: 32, per_second: 20, timeout: Duration::from_secs(1) };
        let t = std::time::Instant::now();
        scan("127.0.0.1".parse().unwrap(), vec![1, 2, 3, 4, 5, 6], opts, &CancellationToken::new(), |_| ()).await.unwrap();
        assert!(t.elapsed() >= Duration::from_millis(240), "{:?}", t.elapsed());
    }
}
