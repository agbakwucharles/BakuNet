//! Traceroute with TTL-limited ICMP echo requests.

use crate::{
    CancellationToken,
    error::{NetError, Result},
    icmp::{self, Outcome, Probe},
};
use serde::Serialize;
use std::{net::IpAddr, time::Duration};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hop {
    pub ttl: u8,
    /// Every address that answered at this distance. Load balancing can produce more than one.
    pub addrs: Vec<IpAddr>,
    /// Round trip per probe. `null` means no answer.
    pub rtts: Vec<Option<f64>>,
    pub reached: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub max_hops: u8,
    pub probes: u8,
    pub timeout: Duration,
    pub scope_id: u32,
}

/// Fold the probe outcomes for one distance into a hop.
pub fn summarize(ttl: u8, outcomes: &[Outcome]) -> Hop {
    let mut hop = Hop { ttl, addrs: vec![], rtts: vec![], reached: false, note: None };
    for o in outcomes {
        let (from, ms) = match o {
            Outcome::Reply { from, ms, .. } => {
                hop.reached = true;
                (Some(*from), Some(*ms))
            }
            Outcome::TtlExpired { from, ms } => (Some(*from), Some(*ms)),
            Outcome::Unreachable { from, reason } => {
                hop.note = Some(reason.clone());
                (*from, None)
            }
            Outcome::Timeout => (None, None),
        };
        hop.rtts.push(ms);
        if let Some(f) = from.filter(|f| !hop.addrs.contains(f)) {
            hop.addrs.push(f);
        }
    }
    hop
}

/// Returns whether the target was reached.
pub async fn run(target: IpAddr, opts: Options, cancel: &CancellationToken, mut on_hop: impl FnMut(Hop)) -> Result<bool> {
    for ttl in 1..=opts.max_hops.clamp(1, 64) {
        let probes = (0..opts.probes.clamp(1, 5))
            .map(|_| icmp::ping(Probe { target, scope_id: opts.scope_id, timeout: opts.timeout, ttl: Some(ttl), payload: 32 }));
        let outcomes = tokio::select! {
            () = cancel.cancelled() => return Err(NetError::Cancelled),
            r = futures::future::try_join_all(probes) => r?,
        };
        let hop = summarize(ttl, &outcomes);
        let (reached, blocked) = (hop.reached, hop.note.is_some());
        on_hop(hop);
        if reached || blocked {
            return Ok(reached);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarises_mixed_hops() {
        let a: IpAddr = "10.0.0.1".parse().unwrap();
        let b: IpAddr = "10.0.0.2".parse().unwrap();
        let hop = summarize(
            3,
            &[
                Outcome::TtlExpired { from: a, ms: 1.0 },
                Outcome::Timeout,
                Outcome::TtlExpired { from: b, ms: 2.0 },
                Outcome::TtlExpired { from: a, ms: 3.0 },
            ],
        );
        assert_eq!(hop.addrs, vec![a, b]);
        assert_eq!(hop.rtts, vec![Some(1.0), None, Some(2.0), Some(3.0)]);
        assert!(!hop.reached);
        let silent = summarize(4, &[const { Outcome::Timeout }; 3]);
        assert!(silent.addrs.is_empty() && silent.rtts.iter().all(Option::is_none));
    }

    #[tokio::test]
    async fn loopback_is_one_hop() {
        let mut hops = vec![];
        let opts = Options { max_hops: 3, probes: 2, timeout: Duration::from_secs(2), scope_id: 0 };
        match run("127.0.0.1".parse().unwrap(), opts, &CancellationToken::new(), |h| hops.push(h)).await {
            Ok(reached) => {
                assert!(reached);
                assert_eq!(hops.len(), 1);
            }
            Err(NetError::Permission(_)) => {}
            Err(e) => panic!("{e}"),
        }
    }
}
