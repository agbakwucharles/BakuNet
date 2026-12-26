//! Shared state and background task supervision. The core knows nothing about windows: the desktop
//! shell supplies an [`EventSink`], and tests supply a recording one.

use crate::{
    db::{self, Db},
    error::{AppError, Result},
    events::Draft,
    models::*,
    secrets::SecretStore,
    settings::Settings,
};
use bakunet_netcore::{CancellationToken, iface::Iface, scope::Scope};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::Notify;

pub trait EventSink: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
    /// Show a native notification. Returns whether the OS accepted it.
    fn notify(&self, title: &str, body: &str) -> bool;
}

#[derive(Debug, Clone, Default)]
pub struct NetState {
    pub ifaces: Vec<Iface>,
    pub active: Option<Iface>,
    pub network: Option<Network>,
}

pub struct Core {
    pub db: Db,
    pub secrets: Arc<dyn SecretStore>,
    pub sink: Arc<dyn EventSink>,
    pub http: crate::monitor::HttpClients,
    pub shutdown: CancellationToken,
    settings: RwLock<Settings>,
    net: RwLock<NetState>,
    jobs: Mutex<HashMap<String, CancellationToken>>,
    /// Checks are pointless and misleading right after waking up or changing networks.
    quiet_until: AtomicI64,
    pub monitors_changed: Notify,
    pub discover_soon: Notify,
    pub discovering: AtomicBool,
    pub bandwidth: Mutex<crate::bandwidth::Live>,
    pub connectivity: Mutex<crate::connectivity::Status>,
    pub icmp_error: Mutex<Option<String>>,
    pub active_checks: std::sync::atomic::AtomicUsize,
}

/// Removes the job when it ends, however it ends.
pub struct JobGuard<'a> {
    core: &'a Core,
    id: String,
    pub token: CancellationToken,
}
impl Drop for JobGuard<'_> {
    fn drop(&mut self) {
        self.core.jobs.lock().unwrap().remove(&self.id);
    }
}

const MAX_JOBS: usize = 8;
const SETTLE_MS: i64 = 12_000;

impl Core {
    pub fn new(db: Db, secrets: Arc<dyn SecretStore>, sink: Arc<dyn EventSink>) -> Result<Arc<Self>> {
        let settings = db.with(db::load_settings)?;
        Ok(Arc::new(Self {
            db,
            secrets,
            sink,
            http: crate::monitor::HttpClients::new()?,
            shutdown: CancellationToken::new(),
            settings: RwLock::new(settings),
            net: RwLock::default(),
            jobs: Mutex::default(),
            quiet_until: AtomicI64::new(0),
            monitors_changed: Notify::new(),
            discover_soon: Notify::new(),
            discovering: AtomicBool::new(false),
            bandwidth: Mutex::default(),
            connectivity: Mutex::default(),
            icmp_error: Mutex::default(),
            active_checks: Default::default(),
        }))
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub async fn update_settings(&self, new: Settings) -> Result<Settings> {
        let new = new.sanitized();
        let copy = new.clone();
        self.db.run(move |c| db::save_settings(c, &copy)).await?;
        crate::logging::set_level(&new.log_level);
        let iface_changed =
            std::mem::replace(&mut *self.settings.write().unwrap(), new.clone()).preferred_interface != new.preferred_interface;
        self.sink.emit("settings", json!(new));
        if iface_changed {
            self.refresh_network().await?;
        }
        Ok(new)
    }

    /// After a restore the stored settings replace the ones in memory.
    pub async fn reload(&self) -> Result<()> {
        let s = self.db.run(db::load_settings).await?;
        *self.settings.write().unwrap() = s.clone();
        self.sink.emit("settings", json!(s));
        *self.net.write().unwrap() = NetState::default();
        self.refresh_network().await?;
        self.monitors_changed.notify_one();
        for e in ["devices", "monitors", "topology", "integrations", "events"] {
            self.sink.emit(e, Value::Null);
        }
        Ok(())
    }

    pub fn net(&self) -> NetState {
        self.net.read().unwrap().clone()
    }

    pub fn network(&self) -> Result<Network> {
        self.net().network.ok_or_else(|| AppError::network("This computer is not connected to a network"))
    }

    pub fn is_settling(&self) -> bool {
        now() < self.quiet_until.load(Ordering::Relaxed)
    }

    pub fn start_job(&self, id: &str) -> Result<JobGuard<'_>> {
        let mut jobs = self.jobs.lock().unwrap();
        if id.is_empty() || id.len() > 64 {
            return Err(AppError::validation("Invalid job id"));
        }
        if jobs.contains_key(id) {
            return Err(AppError::new(crate::error::ErrorKind::Conflict, "That is already running"));
        }
        if jobs.len() >= MAX_JOBS {
            return Err(AppError::new(crate::error::ErrorKind::Conflict, "Too many diagnostics are running. Stop one first."));
        }
        let token = self.shutdown.child_token();
        jobs.insert(id.into(), token.clone());
        Ok(JobGuard { core: self, id: id.into(), token })
    }

    pub fn cancel_job(&self, id: &str) -> bool {
        self.jobs.lock().unwrap().get(id).map(|t| t.cancel()).is_some()
    }

    pub fn running_jobs(&self) -> Vec<String> {
        self.jobs.lock().unwrap().keys().cloned().collect()
    }

    pub async fn authorized_scope(&self) -> Result<Scope> {
        let id = self.network()?.id;
        let ranges = self.db.run(move |c| db::devices::list_ranges(c, Some(&id))).await?;
        Ok(Scope::new(ranges.iter().filter(|r| r.enabled).filter_map(|r| r.cidr.parse().ok()).collect()))
    }

    /// Re-read interfaces and work out which network this is.
    pub async fn refresh_network(&self) -> Result<NetState> {
        let ifaces = tokio::task::spawn_blocking(bakunet_netcore::iface::list).await.map_err(|e| AppError::internal(e.to_string()))?;
        let preferred = self.settings().preferred_interface;
        let usable = |i: &&Iface| i.up && !i.ipv4.is_empty();
        let active = ifaces
            .iter()
            .filter(usable)
            .find(|i| !preferred.is_empty() && i.name == preferred)
            .or_else(|| ifaces.iter().filter(usable).find(|i| i.is_default && i.discoverable))
            .or_else(|| ifaces.iter().filter(usable).find(|i| i.discoverable))
            .cloned();
        let network = match active.as_ref().and_then(|i| i.primary_subnet().map(|n| (i.clone(), n))) {
            Some((i, net)) => {
                let gw = i.gateway.map(|g| g.to_string());
                Some(
                    self.db
                        .run(move |c| db::devices::upsert_network(c, gw.as_deref(), i.gateway_mac.as_deref(), &net.to_string(), &i.label))
                        .await?,
                )
            }
            None => None,
        };
        let new = NetState { ifaces, active, network };
        let old = std::mem::replace(&mut *self.net.write().unwrap(), new.clone());
        let id = |s: &NetState| s.network.as_ref().map(|n| n.id.clone());
        let first = old.ifaces.is_empty();
        if id(&old) != id(&new) && !first {
            self.quiet_until.store(now() + SETTLE_MS, Ordering::Relaxed);
            let (title, detail) = match (&new.network, &new.active) {
                (Some(n), Some(i)) => (format!("Connected to {}", n.name), format!("{} on {}", n.cidr, i.label)),
                _ => ("Disconnected from the network".into(), String::new()),
            };
            self.record(vec![Draft::new("network_changed", title, detail)]).await;
            self.sink.emit("devices", Value::Null);
            self.discover_soon.notify_one();
        }
        // Address lists reorder and lifetimes tick, so only real differences reach the UI.
        if old.ifaces != new.ifaces || id(&old) != id(&new) {
            self.sink.emit("network", Value::Null);
        }
        Ok(new)
    }

    /// Start every background task. Each ends when `shutdown` is cancelled.
    pub fn start(self: &Arc<Self>) -> Vec<tokio::task::JoinHandle<()>> {
        let c = self;
        vec![
            tokio::spawn(watch_network(c.clone())),
            tokio::spawn(crate::bandwidth::run(c.clone())),
            tokio::spawn(crate::connectivity::run(c.clone())),
            tokio::spawn(crate::monitor::run(c.clone())),
            tokio::spawn(crate::discovery::schedule(c.clone())),
            tokio::spawn(crate::integrations::run(c.clone())),
            tokio::spawn(housekeeping(c.clone())),
        ]
    }

    /// Sleep that ends early on shutdown. Returns `false` when it is time to stop.
    pub async fn pause(&self, d: Duration) -> bool {
        tokio::select! {
            () = self.shutdown.cancelled() => false,
            () = tokio::time::sleep(d) => true,
        }
    }
}

/// Whether the computer slept between two ticks: wall time moved much further than the tick length.
pub fn slept(wall_ms: i64, expected: Duration) -> bool {
    wall_ms > expected.as_millis() as i64 * 3 + 10_000
}

async fn watch_network(core: Arc<Core>) {
    const TICK: Duration = Duration::from_secs(5);
    let mut wall = now();
    loop {
        if let Err(e) = core.refresh_network().await {
            log::error!("Network refresh failed: {e}");
        }
        if !core.pause(TICK).await {
            return;
        }
        let t = now();
        if slept(t - wall, TICK) {
            log::info!("Resumed after {}s; checks pause while the network settles", (t - wall) / 1000);
            core.quiet_until.store(t + SETTLE_MS, Ordering::Relaxed);
            core.discover_soon.notify_one();
        }
        wall = t;
    }
}

async fn housekeeping(core: Arc<Core>) {
    if !core.pause(Duration::from_secs(20)).await {
        return;
    }
    loop {
        let s = core.settings();
        let started = Instant::now();
        match core.db.run(move |c| db::history::cleanup(c, &s, now())).await {
            Ok(n) if n > 0 => log::info!("Retention removed {n} rows in {:?}", started.elapsed()),
            Ok(_) => {}
            Err(e) => log::error!("Retention cleanup failed: {e}"),
        }
        let _ = core.db.lock().execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);");
        if !core.pause(Duration::from_secs(3600)).await {
            return;
        }
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;
    use crate::secrets::MemoryStore;

    #[derive(Default)]
    pub struct RecordingSink {
        pub events: Mutex<Vec<(String, Value)>>,
        pub notes: Mutex<Vec<String>>,
    }
    impl EventSink for RecordingSink {
        fn emit(&self, event: &str, payload: Value) {
            self.events.lock().unwrap().push((event.into(), payload));
        }
        fn notify(&self, title: &str, _: &str) -> bool {
            self.notes.lock().unwrap().push(title.into());
            true
        }
    }

    pub fn core() -> (Arc<Core>, Arc<RecordingSink>) {
        let sink = Arc::new(RecordingSink::default());
        (Core::new(Db::memory().unwrap(), Arc::new(MemoryStore::default()), sink.clone()).unwrap(), sink)
    }

    impl Core {
        /// Pretend to be on a network without touching real interfaces.
        pub fn fake_network(&self, cidr: &str) -> Network {
            let n = self.db.with(|c| db::devices::upsert_network(c, Some("10.0.0.1"), None, cidr, "Test")).unwrap();
            self.net.write().unwrap().network = Some(n.clone());
            n
        }
    }

    #[tokio::test]
    async fn jobs_are_exclusive_cancellable_and_cleaned_up() {
        let (core, _) = core();
        {
            let j = core.start_job("ping-1").unwrap();
            assert!(core.start_job("ping-1").is_err());
            assert!(core.cancel_job("ping-1"));
            assert!(j.token.is_cancelled());
        }
        assert!(!core.cancel_job("ping-1"));
        assert!(core.start_job("").is_err());
        let held: Vec<_> = (0..MAX_JOBS).map(|i| core.start_job(&i.to_string()).unwrap()).collect();
        assert!(core.start_job("one-too-many").is_err());
        drop(held);
        assert!(core.running_jobs().is_empty());
    }

    #[test]
    fn sleep_detection() {
        assert!(!slept(5_100, Duration::from_secs(5)));
        assert!(!slept(20_000, Duration::from_secs(5)));
        assert!(slept(60_000, Duration::from_secs(5)));
    }
}
