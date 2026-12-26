//! Traffic of this computer's own interfaces, from operating system counters.

use crate::{
    core::Core,
    db::history::{self, MinuteUsage},
    events::Draft,
    models::*,
};
use bakunet_netcore::{
    iface::{CounterSource, IfaceKind},
    rate::{self, Counters},
};
use serde::Serialize;
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

const LIVE_POINTS: usize = 300;
/// Seconds of sustained load before a utilization event.
const SUSTAINED_SECS: f64 = 30.0;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub ts: i64,
    pub rx_bps: f64,
    pub tx_bps: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IfaceLive {
    pub name: String,
    pub rx_total: u64,
    pub tx_total: u64,
    pub session_rx: u64,
    pub session_tx: u64,
    pub peak_rx_bps: f64,
    pub peak_tx_bps: f64,
    pub utilization_pct: Option<f64>,
    pub samples: VecDeque<Sample>,
}

#[derive(Debug, Default)]
pub struct Live {
    pub ifaces: HashMap<String, IfaceLive>,
}

#[derive(Default)]
struct Tracker {
    prev: Option<Counters>,
    busy_secs: f64,
    alerted: bool,
    minute: MinuteUsage,
}

pub async fn run(core: Arc<Core>) {
    let clock = Instant::now();
    let mut source = CounterSource::default();
    let mut trackers: HashMap<String, Tracker> = HashMap::new();
    loop {
        let s = core.settings();
        let interval = Duration::from_secs(s.bandwidth_interval_secs.into());
        let (src, read) = match tokio::task::spawn_blocking(move || {
            let r = source.read();
            (source, r)
        })
        .await
        {
            Ok(v) => v,
            Err(e) => {
                log::error!("Bandwidth sampling stopped: {e}");
                return;
            }
        };
        source = src;
        let at = clock.elapsed().as_secs_f64();
        let ts = now();
        let ifaces = core.net().ifaces;
        let mut finished = Vec::new();
        let mut update = Vec::new();
        let mut events = Vec::new();
        for i in ifaces.iter().filter(|i| i.kind != IfaceKind::Loopback) {
            // Windows counters are keyed by the friendly name.
            let Some((rx, tx)) = read.get(&i.name).or_else(|| read.get(&i.label)).copied() else { continue };
            let t = trackers.entry(i.name.clone()).or_default();
            let cur = Counters { rx, tx, at };
            let r = t.prev.replace(cur).and_then(|p| rate::rate(p, cur, interval.as_secs_f64() * 3.0 + 5.0));
            let mut live = core.bandwidth.lock().unwrap();
            let l = live.ifaces.entry(i.name.clone()).or_insert_with(|| IfaceLive { name: i.name.clone(), ..Default::default() });
            (l.rx_total, l.tx_total) = (rx, tx);
            let Some(r) = r else { continue };
            l.session_rx += r.rx_bytes;
            l.session_tx += r.tx_bytes;
            l.peak_rx_bps = l.peak_rx_bps.max(r.rx_bps);
            l.peak_tx_bps = l.peak_tx_bps.max(r.tx_bps);
            l.utilization_pct = rate::utilization(&r, i.speed_bps);
            l.samples.push_back(Sample { ts, rx_bps: r.rx_bps, tx_bps: r.tx_bps });
            while l.samples.len() > LIVE_POINTS {
                l.samples.pop_front();
            }
            update.push(json!({
                "name": i.name, "ts": ts, "rxBps": r.rx_bps, "txBps": r.tx_bps, "rxTotal": rx, "txTotal": tx, "sessionRx": l.session_rx, "sessionTx": l.session_tx,
                "peakRxBps": l.peak_rx_bps, "peakTxBps": l.peak_tx_bps, "utilizationPct": l.utilization_pct
            }));
            let busy = l.utilization_pct.is_some_and(|p| p >= f64::from(s.utilization_alert_pct));
            let pct = l.utilization_pct.unwrap_or_default();
            drop(live);
            t.busy_secs = if busy { t.busy_secs + interval.as_secs_f64() } else { 0.0 };
            if t.busy_secs >= SUSTAINED_SECS && !t.alerted {
                t.alerted = true;
                events.push(Draft::new(
                    "high_utilization",
                    format!("{} is close to capacity", i.label),
                    format!("{pct:.0}% of link speed for {:.0} seconds", t.busy_secs),
                ));
            } else if !busy {
                t.alerted = false;
            }
            let minute = ts / 60_000 * 60_000;
            if t.minute.ts != minute {
                let done = std::mem::replace(&mut t.minute, MinuteUsage { iface: i.name.clone(), ts: minute, ..Default::default() });
                if done.rx + done.tx > 0 {
                    finished.push(done);
                }
            }
            t.minute.rx += r.rx_bytes;
            t.minute.tx += r.tx_bytes;
            t.minute.rx_peak = t.minute.rx_peak.max(r.rx_bps);
            t.minute.tx_peak = t.minute.tx_peak.max(r.tx_bps);
        }
        if !update.is_empty() {
            core.sink.emit("bandwidth", json!(update));
        }
        save(&core, finished).await;
        core.record(events).await;
        if !core.pause(interval).await {
            // Keep the minute that was still being measured.
            save(&core, trackers.into_values().map(|t| t.minute).filter(|m| m.rx + m.tx > 0).collect()).await;
            return;
        }
    }
}

async fn save(core: &Core, rows: Vec<MinuteUsage>) {
    if rows.is_empty() {
        return;
    }
    if let Err(e) = core.db.run(move |c| rows.iter().try_for_each(|m| history::add_usage(c, m))).await {
        log::error!("Could not save bandwidth history: {e}");
    }
}
