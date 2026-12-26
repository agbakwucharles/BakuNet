//! ICMP echo without elevated privileges: datagram ICMP sockets on Unix, the IP Helper API on
//! Windows.

mod packet;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use crate::error::Result;
use serde::Serialize;
use std::{net::IpAddr, time::Duration};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Reply {
        from: IpAddr,
        ms: f64,
        ttl: Option<u8>,
    },
    /// A router on the path discarded the packet because its TTL ran out.
    TtlExpired {
        from: IpAddr,
        ms: f64,
    },
    Unreachable {
        from: Option<IpAddr>,
        reason: String,
    },
    Timeout,
}

impl Outcome {
    pub fn latency(&self) -> Option<f64> {
        match self {
            Self::Reply { ms, .. } => Some(*ms),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Probe {
    pub target: IpAddr,
    /// Interface index, needed for IPv6 link-local targets.
    pub scope_id: u32,
    pub timeout: Duration,
    pub ttl: Option<u8>,
    pub payload: usize,
}

impl Probe {
    pub fn new(target: IpAddr, timeout: Duration) -> Self {
        Self { target, scope_id: 0, timeout, ttl: None, payload: 32 }
    }
}

/// Send one echo request and wait for its answer.
pub async fn ping(probe: Probe) -> Result<Outcome> {
    #[cfg(unix)]
    return unix::ping(probe).await;
    #[cfg(windows)]
    return windows::ping(probe).await;
    #[cfg(not(any(unix, windows)))]
    Err(crate::NetError::Unsupported("ICMP is not supported on this platform".into()))
}

/// Ping the all-nodes group on one link and return every IPv6 address that answers.
pub async fn ping_all_nodes_v6(scope_id: u32, wait: Duration) -> Result<Vec<IpAddr>> {
    #[cfg(unix)]
    return unix::ping_all_nodes_v6(scope_id, wait).await;
    #[cfg(not(unix))]
    {
        let _ = (scope_id, wait);
        Err(crate::NetError::Unsupported(
            "IPv6 multicast discovery is not available on this platform; the neighbour table is used instead".into(),
        ))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub sent: u32,
    pub received: u32,
    pub loss_pct: f64,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    /// Mean difference between consecutive replies.
    pub jitter_ms: Option<f64>,
}

pub fn stats(samples: &[Option<f64>]) -> Stats {
    let ok: Vec<f64> = samples.iter().flatten().copied().collect();
    let n = ok.len();
    let avg = |v: f64, n: usize| (n > 0).then_some(v / n as f64);
    Stats {
        sent: samples.len() as u32,
        received: n as u32,
        loss_pct: if samples.is_empty() { 0.0 } else { (samples.len() - n) as f64 / samples.len() as f64 * 100.0 },
        min_ms: ok.iter().copied().reduce(f64::min),
        avg_ms: avg(ok.iter().sum(), n),
        max_ms: ok.iter().copied().reduce(f64::max),
        jitter_ms: avg(ok.windows(2).map(|w| (w[1] - w[0]).abs()).sum(), n.saturating_sub(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statistics() {
        let s = stats(&[Some(10.0), None, Some(20.0), Some(12.0)]);
        assert_eq!((s.sent, s.received, s.loss_pct), (4, 3, 25.0));
        assert_eq!((s.min_ms, s.avg_ms, s.max_ms), (Some(10.0), Some(14.0), Some(20.0)));
        assert_eq!(s.jitter_ms, Some(9.0));
        let none = stats(&[None, None]);
        assert_eq!((none.loss_pct, none.avg_ms, none.jitter_ms), (100.0, None, None));
        assert_eq!(stats(&[]).loss_pct, 0.0);
    }

    #[tokio::test]
    async fn pings_loopback() {
        match ping(Probe::new("127.0.0.1".parse().unwrap(), Duration::from_secs(2))).await {
            Ok(o) => assert!(o.latency().is_some_and(|ms| ms < 1000.0), "{o:?}"),
            // Containers may forbid unprivileged ICMP. That must surface as a permission error.
            Err(crate::NetError::Permission(_)) => {}
            Err(e) => panic!("{e}"),
        }
    }
}
