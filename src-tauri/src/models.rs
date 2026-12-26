//! Types shared by the database, the engines and the UI.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// Unix time in milliseconds.
pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// How much weight a classification carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    #[default]
    Unknown,
    /// A guess from indirect signs such as the vendor or host name.
    Inferred,
    /// The device or a router said so.
    Reported,
    /// Set by the user, or established from this computer's own configuration.
    Confirmed,
}

impl Certainty {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Inferred => "inferred",
            Self::Reported => "reported",
            Self::Confirmed => "confirmed",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "inferred" => Self::Inferred,
            "reported" => Self::Reported,
            "confirmed" => Self::Confirmed,
            _ => Self::Unknown,
        }
    }
}

pub const CATEGORIES: &[&str] =
    &["router", "switch", "access_point", "computer", "server", "mobile", "tv", "iot", "vm", "printer", "unknown"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub id: String,
    pub name: String,
    pub gateway_ip: Option<String>,
    pub gateway_mac: Option<String>,
    pub cidr: String,
    pub last_seen: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Range {
    pub id: String,
    pub network_id: String,
    pub cidr: String,
    pub label: String,
    pub enabled: bool,
    pub authorized_at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    pub ip: String,
    pub current: bool,
    pub first_seen: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceService {
    pub name: String,
    pub port: u16,
    /// mdns | upnp | port_check | router
    pub source: String,
    pub detail: String,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub network_id: String,
    pub name: String,
    pub hostname: Option<String>,
    pub mac: Option<String>,
    pub mac_randomized: bool,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub category: String,
    pub category_certainty: Certainty,
    pub category_evidence: String,
    pub os: Option<String>,
    pub os_certainty: Certainty,
    pub icon: Option<String>,
    pub group_id: Option<String>,
    pub recognized: bool,
    pub favorite: bool,
    pub archived: bool,
    pub manual: bool,
    pub is_self: bool,
    pub is_gateway: bool,
    pub notes: String,
    /// default | muted | always
    pub notify: String,
    pub web_url: Option<String>,
    pub ssh_port: Option<u16>,
    /// online | uncertain | offline | unknown
    pub status: String,
    pub first_seen: i64,
    pub last_seen: Option<i64>,
    pub iface: Option<String>,
    pub sources: Vec<String>,
    pub tags: Vec<String>,
    pub addresses: Vec<Address>,
    pub services: Vec<DeviceService>,
    pub avg_latency_ms: Option<f64>,
    pub last_latency_ms: Option<f64>,
}

impl Device {
    pub fn display_name(&self) -> String {
        [Some(&self.name), self.hostname.as_ref()]
            .into_iter()
            .flatten()
            .find(|s| !s.is_empty())
            .cloned()
            .or_else(|| self.primary_ip().map(str::to_string))
            .or_else(|| self.mac.clone())
            .unwrap_or_else(|| "Unnamed device".into())
    }
    /// IPv4 first: link-local IPv6 needs an interface scope to be usable.
    pub fn primary_ip(&self) -> Option<&str> {
        let pick = |v4: bool, current: bool| self.addresses.iter().find(|a| (a.current || !current) && a.ip.contains('.') == v4);
        pick(true, true).or_else(|| pick(false, true)).or_else(|| pick(true, false)).map(|a| a.ip.as_str())
    }
}

/// Fields a user can change. Absent fields stay as they are; `null` clears optional ones.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct DevicePatch {
    pub name: Option<String>,
    pub category: Option<String>,
    pub notes: Option<String>,
    pub recognized: Option<bool>,
    pub favorite: Option<bool>,
    pub archived: Option<bool>,
    pub notify: Option<String>,
    #[serde(deserialize_with = "present")]
    pub icon: Option<Option<String>>,
    #[serde(deserialize_with = "present")]
    pub group_id: Option<Option<String>>,
    #[serde(deserialize_with = "present")]
    pub web_url: Option<Option<String>>,
    #[serde(deserialize_with = "present")]
    pub ssh_port: Option<Option<u16>>,
    pub tags: Option<Vec<String>>,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualDevice {
    pub name: String,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub mac: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorKind {
    Icmp,
    Tcp,
    Http,
    Dns,
}

impl MonitorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Icmp => "icmp",
            Self::Tcp => "tcp",
            Self::Http => "http",
            Self::Dns => "dns",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "tcp" => Self::Tcp,
            "http" => Self::Http,
            "dns" => Self::Dns,
            _ => Self::Icmp,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MonitorOptions {
    /// Accepted HTTP status codes, such as `200-299,401`.
    pub expected_status: String,
    pub method: String,
    pub body_contains: String,
    /// For LAN devices with self-signed certificates. Off by default.
    pub allow_invalid_cert: bool,
    pub dns_name: String,
    pub dns_type: String,
    /// TCP only: succeed while the port is closed, to be told when a service becomes exposed.
    pub expect_closed: bool,
    pub ping_count: u8,
    /// UI preset, such as `ssh` or `postgresql`.
    pub preset: String,
}

impl Default for MonitorOptions {
    fn default() -> Self {
        Self {
            expected_status: "200-399".into(),
            method: "GET".into(),
            body_contains: String::new(),
            allow_invalid_cert: false,
            dns_name: "example.com".into(),
            dns_type: "A".into(),
            expect_closed: false,
            ping_count: 3,
            preset: String::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInput {
    pub id: Option<String>,
    pub name: String,
    pub kind: MonitorKind,
    /// Host for ICMP, TCP and DNS; URL for HTTP. Empty follows the linked device's address.
    #[serde(default)]
    pub target: String,
    pub port: Option<u16>,
    pub device_id: Option<String>,
    pub enabled: bool,
    pub interval_secs: u32,
    pub timeout_ms: u32,
    pub retries: u8,
    pub fail_threshold: u8,
    #[serde(default)]
    pub options: MonitorOptions,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Monitor {
    pub id: String,
    pub name: String,
    pub kind: MonitorKind,
    pub target: String,
    pub port: Option<u16>,
    pub device_id: Option<String>,
    /// Set for monitors that only make sense on one network.
    pub network_id: Option<String>,
    pub enabled: bool,
    pub interval_secs: u32,
    pub timeout_ms: u32,
    pub retries: u8,
    pub fail_threshold: u8,
    pub options: MonitorOptions,
    /// pending | up | degraded | down
    pub status: String,
    pub status_since: Option<i64>,
    pub failures: u32,
    pub last_check: Option<i64>,
    pub last_ok: Option<i64>,
    pub last_ms: Option<f64>,
    pub last_detail: String,
    pub cert_expires: Option<i64>,
    pub uptime_24h: Option<f64>,
    pub uptime_30d: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outage {
    pub id: String,
    pub subject: String,
    pub monitor_id: Option<String>,
    pub label: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetEvent {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub severity: String,
    pub device_id: Option<String>,
    pub monitor_id: Option<String>,
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationRecord {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub outcome: String,
}

/// One bucket of a time series. Missing buckets are omitted, never filled with zeros.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bucket {
    pub ts: i64,
    pub total: i64,
    pub ok: i64,
    pub avg_ms: Option<f64>,
    pub min_ms: Option<f64>,
    pub max_ms: Option<f64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BandwidthPoint {
    pub ts: i64,
    pub rx_bytes: i64,
    pub tx_bytes: i64,
    pub rx_peak_bps: f64,
    pub tx_peak_bps: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageRow {
    pub period: String,
    pub rx_bytes: i64,
    pub tx_bytes: i64,
    pub rx_peak_bps: f64,
    pub tx_peak_bps: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopoLink {
    pub id: String,
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub label: String,
    /// ethernet | fiber | wifi | virtual | other
    #[serde(default)]
    pub medium: String,
    /// manual | lldp
    #[serde(default)]
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Integration {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub host: String,
    pub port: u16,
    /// Non-secret options only.
    pub config: Value,
    pub enabled: bool,
    pub interval_secs: u32,
    pub last_sync: Option<i64>,
    pub last_error: Option<String>,
    pub has_secret: bool,
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveryRun {
    pub id: i64,
    pub started_at: i64,
    pub finished_at: i64,
    pub mode: String,
    pub scanned: i64,
    pub responded: i64,
    pub new_devices: i64,
    pub outcome: String,
}
