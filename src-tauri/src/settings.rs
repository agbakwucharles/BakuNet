use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Every event kind, whether it notifies by default, and its default severity.
pub const EVENT_KINDS: &[(&str, bool, &str)] = &[
    ("device_new", true, "info"),
    ("device_offline", false, "warning"),
    ("device_online", false, "info"),
    ("ip_changed", false, "info"),
    ("mac_changed", false, "warning"),
    ("service_failed", true, "error"),
    ("service_recovered", true, "info"),
    ("exposure_changed", true, "warning"),
    ("gateway_down", true, "error"),
    ("gateway_up", true, "info"),
    ("dns_failed", true, "error"),
    ("dns_recovered", false, "info"),
    ("internet_down", true, "error"),
    ("internet_up", true, "info"),
    ("high_utilization", true, "warning"),
    ("cert_expiring", true, "warning"),
    ("network_changed", false, "info"),
    ("integration_failed", false, "warning"),
];

pub const WIDGETS: &[&str] =
    &["overview", "health", "bandwidth", "availability", "map", "monitors", "discoveries", "events", "interface", "tasks"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Widget {
    pub id: String,
    pub visible: bool,
    /// 1 to 3 grid columns.
    pub span: u8,
}

/// All user preferences. Unknown fields are ignored and missing ones take defaults, so older and
/// newer exports stay readable. Credentials never appear here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub onboarded: bool,
    pub theme: String,
    pub preferred_interface: String,
    pub auto_discovery: bool,
    pub discovery_interval_mins: u32,
    pub full_sweep_every: u32,
    pub discovery_concurrency: u32,
    pub discovery_timeout_ms: u32,
    pub offline_after_misses: u32,
    pub use_mdns: bool,
    pub use_ssdp: bool,
    pub use_tcp_fallback: bool,
    pub monitor_interval_secs: u32,
    pub monitor_timeout_ms: u32,
    pub monitor_fail_threshold: u8,
    pub monitor_retries: u8,
    pub monitor_concurrency: u32,
    pub bandwidth_interval_secs: u32,
    pub bandwidth_unit: String,
    pub utilization_alert_pct: u8,
    pub internet_check: bool,
    pub internet_interval_secs: u32,
    pub internet_endpoints: Vec<String>,
    pub dns_check_name: String,
    pub public_ip_consent: bool,
    pub public_ip_url: String,
    pub notifications: bool,
    pub notify_kinds: BTreeMap<String, bool>,
    pub notify_cooldown_mins: u32,
    pub quiet_hours: bool,
    pub quiet_start: String,
    pub quiet_end: String,
    pub cert_warn_days: u32,
    pub raw_retention_days: u32,
    pub history_retention_days: u32,
    pub event_retention_days: u32,
    pub ping_count: u32,
    pub ping_interval_ms: u32,
    pub diag_timeout_ms: u32,
    pub trace_max_hops: u8,
    pub port_concurrency: u8,
    pub port_rate: u32,
    pub ssh_username: String,
    pub log_level: String,
    pub dashboard: Vec<Widget>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            theme: "dark".into(),
            preferred_interface: String::new(),
            auto_discovery: false,
            discovery_interval_mins: 10,
            full_sweep_every: 6,
            discovery_concurrency: 32,
            discovery_timeout_ms: 800,
            offline_after_misses: 3,
            use_mdns: true,
            use_ssdp: true,
            use_tcp_fallback: true,
            monitor_interval_secs: 60,
            monitor_timeout_ms: 3000,
            monitor_fail_threshold: 3,
            monitor_retries: 1,
            monitor_concurrency: 16,
            bandwidth_interval_secs: 2,
            bandwidth_unit: "bits".into(),
            utilization_alert_pct: 90,
            internet_check: false,
            internet_interval_secs: 30,
            internet_endpoints: vec!["1.1.1.1:443".into(), "9.9.9.9:443".into()],
            dns_check_name: "example.com".into(),
            public_ip_consent: false,
            public_ip_url: "https://api.ipify.org".into(),
            notifications: true,
            notify_kinds: EVENT_KINDS.iter().map(|(k, on, _)| ((*k).to_string(), *on)).collect(),
            notify_cooldown_mins: 15,
            quiet_hours: false,
            quiet_start: "22:00".into(),
            quiet_end: "07:00".into(),
            cert_warn_days: 14,
            raw_retention_days: 14,
            history_retention_days: 365,
            event_retention_days: 90,
            ping_count: 10,
            ping_interval_ms: 1000,
            diag_timeout_ms: 2000,
            trace_max_hops: 30,
            port_concurrency: 16,
            port_rate: 50,
            ssh_username: String::new(),
            log_level: "info".into(),
            dashboard: default_dashboard(),
        }
    }
}

fn default_dashboard() -> Vec<Widget> {
    WIDGETS
        .iter()
        .map(|id| Widget { id: (*id).into(), visible: true, span: if matches!(*id, "overview" | "bandwidth") { 2 } else { 1 } })
        .collect()
}

pub fn parse_hhmm(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

impl Settings {
    /// Force every value into a range the engines can honour.
    pub fn sanitized(mut self) -> Self {
        fn one_of(v: &mut String, allowed: &[&str]) {
            if !allowed.contains(&v.as_str()) {
                *v = allowed[0].to_string();
            }
        }
        let d = Self::default();
        one_of(&mut self.theme, &["dark", "light", "system"]);
        one_of(&mut self.log_level, &["info", "error", "warn", "debug"]);
        one_of(&mut self.bandwidth_unit, &["bits", "bytes"]);
        self.discovery_interval_mins = self.discovery_interval_mins.clamp(1, 1440);
        self.full_sweep_every = self.full_sweep_every.clamp(1, 100);
        self.discovery_concurrency = self.discovery_concurrency.clamp(1, 128);
        self.discovery_timeout_ms = self.discovery_timeout_ms.clamp(200, 5000);
        self.offline_after_misses = self.offline_after_misses.clamp(2, 20);
        self.monitor_interval_secs = self.monitor_interval_secs.clamp(10, 86_400);
        self.monitor_timeout_ms = self.monitor_timeout_ms.clamp(200, 30_000);
        self.monitor_fail_threshold = self.monitor_fail_threshold.clamp(1, 20);
        self.monitor_retries = self.monitor_retries.min(5);
        self.monitor_concurrency = self.monitor_concurrency.clamp(1, 64);
        self.bandwidth_interval_secs = self.bandwidth_interval_secs.clamp(1, 60);
        self.utilization_alert_pct = self.utilization_alert_pct.clamp(10, 100);
        self.internet_interval_secs = self.internet_interval_secs.clamp(10, 3600);
        self.internet_endpoints.retain(|e| crate::connectivity::parse_endpoint(e).is_ok());
        self.internet_endpoints.truncate(5);
        if self.internet_endpoints.is_empty() {
            self.internet_endpoints = d.internet_endpoints;
        }
        if bakunet_netcore::dns::validate_hostname(&self.dns_check_name).is_err() {
            self.dns_check_name = d.dns_check_name;
        }
        if !self.public_ip_url.starts_with("https://") {
            self.public_ip_url = d.public_ip_url;
        }
        self.notify_kinds.retain(|k, _| EVENT_KINDS.iter().any(|e| e.0 == k));
        for (k, v) in d.notify_kinds {
            self.notify_kinds.entry(k).or_insert(v);
        }
        self.notify_cooldown_mins = self.notify_cooldown_mins.min(1440);
        if parse_hhmm(&self.quiet_start).is_none() || parse_hhmm(&self.quiet_end).is_none() {
            (self.quiet_start, self.quiet_end) = (d.quiet_start, d.quiet_end);
        }
        self.cert_warn_days = self.cert_warn_days.clamp(1, 90);
        self.raw_retention_days = self.raw_retention_days.clamp(1, 90);
        self.history_retention_days = self.history_retention_days.clamp(7, 1825).max(self.raw_retention_days);
        self.event_retention_days = self.event_retention_days.clamp(7, 1825);
        self.ping_count = self.ping_count.clamp(1, 1000);
        self.ping_interval_ms = self.ping_interval_ms.clamp(200, 10_000);
        self.diag_timeout_ms = self.diag_timeout_ms.clamp(200, 10_000);
        self.trace_max_hops = self.trace_max_hops.clamp(1, 64);
        self.port_concurrency = self.port_concurrency.clamp(1, 32);
        self.port_rate = self.port_rate.clamp(1, 200);
        if !self.ssh_username.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_')) {
            self.ssh_username.clear();
        }
        let mut seen = std::collections::HashSet::new();
        self.dashboard.retain(|w| WIDGETS.contains(&w.id.as_str()) && seen.insert(w.id.clone()));
        for w in &mut self.dashboard {
            w.span = w.span.clamp(1, 3);
        }
        self.dashboard.extend(d.dashboard.into_iter().filter(|w| !seen.contains(&w.id)));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_takes_defaults_and_is_clamped() {
        let s: Settings = serde_json::from_str(
            r#"{"theme":"neon","discoveryConcurrency":9999,"offlineAfterMisses":0,"publicIpUrl":"http://evil","sshUsername":"-oProxyCommand=x",
                "internetEndpoints":["bad"],"quietStart":"25:00","notifyKinds":{"device_new":false,"bogus":true},"dashboard":[{"id":"events","visible":false,"span":9}],"x":1}"#,
        )
        .unwrap();
        let s = s.sanitized();
        assert_eq!((s.theme.as_str(), s.discovery_concurrency, s.offline_after_misses), ("dark", 128, 2));
        assert_eq!(s.public_ip_url, "https://api.ipify.org");
        assert_eq!(s.ssh_username, "");
        assert_eq!(s.internet_endpoints.len(), 2);
        assert_eq!(s.quiet_start, "22:00");
        assert!(!s.notify_kinds["device_new"] && !s.notify_kinds.contains_key("bogus"));
        assert_eq!(s.notify_kinds.len(), EVENT_KINDS.len());
        assert_eq!(s.dashboard.len(), WIDGETS.len());
        assert_eq!((s.dashboard[0].id.as_str(), s.dashboard[0].visible, s.dashboard[0].span), ("events", false, 3));
    }

    #[test]
    fn nothing_leaves_the_computer_until_the_user_agrees() {
        let s = Settings::default();
        assert!(!s.internet_check && !s.public_ip_consent && !s.auto_discovery);
    }
}
