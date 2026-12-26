//! Throughput from cumulative interface counters.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counters {
    pub rx: u64,
    pub tx: u64,
    /// Monotonic seconds.
    pub at: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rate {
    pub rx_bps: f64,
    pub tx_bps: f64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

/// `None` when no honest rate exists: the counter went backwards (reset, driver reload), or the gap
/// is longer than `max_gap` seconds (sleep), where an average would hide what really happened.
pub fn rate(prev: Counters, now: Counters, max_gap: f64) -> Option<Rate> {
    let dt = now.at - prev.at;
    if dt <= 0.0 || dt > max_gap {
        return None;
    }
    let rx = now.rx.checked_sub(prev.rx)?;
    let tx = now.tx.checked_sub(prev.tx)?;
    Some(Rate { rx_bps: rx as f64 * 8.0 / dt, tx_bps: tx as f64 * 8.0 / dt, rx_bytes: rx, tx_bytes: tx })
}

/// Percent of link speed in the busier direction.
pub fn utilization(rate: &Rate, link_bps: Option<u64>) -> Option<f64> {
    let link = link_bps.filter(|b| *b > 0)? as f64;
    Some((rate.rx_bps.max(rate.tx_bps) / link * 100.0).min(100.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(rx: u64, tx: u64, at: f64) -> Counters {
        Counters { rx, tx, at }
    }

    #[test]
    fn computes_bits_per_second() {
        let r = rate(c(1000, 0, 10.0), c(3000, 500, 12.0), 60.0).unwrap();
        assert_eq!((r.rx_bps, r.tx_bps), (8000.0, 2000.0));
        assert_eq!((r.rx_bytes, r.tx_bytes), (2000, 500));
        assert_eq!(utilization(&r, Some(16_000)), Some(50.0));
        assert_eq!(utilization(&r, None), None);
        assert_eq!(utilization(&r, Some(0)), None);
    }

    #[test]
    fn refuses_resets_and_gaps() {
        assert!(rate(c(5000, 0, 0.0), c(10, 0, 1.0), 60.0).is_none());
        assert!(rate(c(0, 5000, 0.0), c(10, 0, 1.0), 60.0).is_none());
        assert!(rate(c(0, 0, 0.0), c(10, 0, 0.0), 60.0).is_none());
        assert!(rate(c(0, 0, 0.0), c(10, 0, 3600.0), 60.0).is_none());
    }
}
