//! The event log and the rules that decide which events become desktop notifications.

use crate::{
    core::Core,
    error::Result,
    models::*,
    settings::{EVENT_KINDS, Settings, parse_hhmm},
};
use chrono::Timelike;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::json;
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub kind: &'static str,
    pub severity: Option<&'static str>,
    pub device_id: Option<String>,
    pub monitor_id: Option<String>,
    pub title: String,
    pub detail: String,
}

impl Draft {
    pub fn new(kind: &'static str, title: impl Into<String>, detail: impl Into<String>) -> Self {
        Self { kind, severity: None, device_id: None, monitor_id: None, title: title.into(), detail: detail.into() }
    }
    pub fn device(mut self, id: &str) -> Self {
        self.device_id = Some(id.into());
        self
    }
    pub fn monitor(mut self, id: &str, device: Option<&str>) -> Self {
        self.monitor_id = Some(id.into());
        self.device_id = device.map(Into::into);
        self
    }
}

pub struct Rule<'a> {
    pub enabled: bool,
    pub kind_enabled: bool,
    pub device_pref: &'a str,
    pub quiet: bool,
    pub last_sent: Option<i64>,
    pub cooldown_ms: i64,
    pub now: i64,
}

/// `Ok` to notify, `Err(reason)` to record why the user was not interrupted.
pub fn decide(r: &Rule) -> Result<(), &'static str> {
    if !r.enabled {
        return Err("Notifications are off");
    }
    match r.device_pref {
        "muted" => return Err("Muted for this device"),
        "always" => {}
        _ if !r.kind_enabled => return Err("Off for this kind of event"),
        _ => {}
    }
    if r.quiet {
        return Err("Quiet hours");
    }
    if r.last_sent.is_some_and(|t| r.now - t < r.cooldown_ms) {
        return Err("Repeated within the cooldown");
    }
    Ok(())
}

/// Whether `minute` of the day falls in the window, which may cross midnight.
pub fn in_quiet_hours(s: &Settings, minute: u32) -> bool {
    let (Some(a), Some(b)) = (parse_hhmm(&s.quiet_start), parse_hhmm(&s.quiet_end)) else { return false };
    s.quiet_hours && if a <= b { (a..b).contains(&minute) } else { minute >= a || minute < b }
}

/// Title and body of a notification to show.
type Banner = (String, String);

fn store(c: &Connection, s: &Settings, drafts: &[Draft], quiet: bool) -> Result<(Vec<NetEvent>, Vec<Banner>)> {
    let ts = now();
    let mut events = Vec::new();
    let mut pending: Vec<(&Draft, String)> = Vec::new();
    for d in drafts {
        let severity = d.severity.unwrap_or_else(|| EVENT_KINDS.iter().find(|k| k.0 == d.kind).map_or("info", |k| k.2));
        c.execute(
            "INSERT INTO events(ts,kind,severity,device_id,monitor_id,title,detail) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![ts, d.kind, severity, d.device_id, d.monitor_id, d.title, d.detail],
        )?;
        events.push(NetEvent {
            id: c.last_insert_rowid(),
            ts,
            kind: d.kind.into(),
            severity: severity.into(),
            device_id: d.device_id.clone(),
            monitor_id: d.monitor_id.clone(),
            title: d.title.clone(),
            detail: d.detail.clone(),
        });
        let pref: String = match &d.device_id {
            Some(id) => c.query_row("SELECT notify FROM devices WHERE id=?1", [id], |r| r.get(0)).optional()?.unwrap_or_default(),
            None => String::new(),
        };
        let subject = d.monitor_id.as_deref().or(d.device_id.as_deref()).unwrap_or("");
        let dedupe = format!("{}:{subject}", d.kind);
        let rule = Rule {
            enabled: s.notifications,
            kind_enabled: s.notify_kinds.get(d.kind).copied().unwrap_or(false),
            device_pref: &pref,
            quiet,
            last_sent: c.query_row("SELECT max(ts) FROM notifications WHERE dedupe=?1 AND outcome='sent'", [&dedupe], |r| r.get(0))?,
            cooldown_ms: i64::from(s.notify_cooldown_mins) * 60_000,
            now: ts,
        };
        match decide(&rule) {
            Ok(()) => pending.push((d, dedupe)),
            // Kinds the user turned off would drown the history.
            Err("Off for this kind of event" | "Notifications are off") => {}
            Err(reason) => log_notification(c, ts, d.kind, &dedupe, &d.title, &d.detail, reason)?,
        }
    }
    // A first scan can find dozens of devices. One summary beats dozens of banners.
    let mut by_kind: HashMap<&str, usize> = HashMap::new();
    for (d, _) in &pending {
        *by_kind.entry(d.kind).or_default() += 1;
    }
    let mut show = Vec::new();
    for (d, dedupe) in &pending {
        if by_kind[d.kind] <= 3 {
            log_notification(c, ts, d.kind, dedupe, &d.title, &d.detail, "sent")?;
            show.push((d.title.clone(), d.detail.clone()));
        } else {
            log_notification(c, ts, d.kind, dedupe, &d.title, &d.detail, "Included in a summary")?;
        }
    }
    for (kind, n) in by_kind.into_iter().filter(|(_, n)| *n > 3) {
        let title = format!("{n} {}", summary_label(kind));
        log_notification(c, ts, kind, &format!("{kind}:summary"), &title, "", "sent")?;
        show.push((title, "Open BakuNet for details".into()));
    }
    Ok((events, show))
}

fn summary_label(kind: &str) -> &'static str {
    match kind {
        "device_new" => "new devices discovered",
        "device_offline" => "devices went offline",
        "device_online" => "devices came back",
        "service_failed" => "monitored services are failing",
        "service_recovered" => "monitored services recovered",
        _ => "network events",
    }
}

fn log_notification(c: &Connection, ts: i64, kind: &str, dedupe: &str, title: &str, body: &str, outcome: &str) -> Result<()> {
    c.execute(
        "INSERT INTO notifications(ts,kind,dedupe,title,body,outcome) VALUES(?1,?2,?3,?4,?5,?6)",
        params![ts, kind, dedupe, title, body, outcome],
    )?;
    Ok(())
}

impl Core {
    /// Store events, tell the UI and raise notifications. Failures are logged: an event that cannot
    /// be saved must not stop the engine that produced it.
    pub async fn record(&self, drafts: Vec<Draft>) {
        if drafts.is_empty() {
            return;
        }
        let settings = self.settings();
        let t = chrono::Local::now();
        let quiet = in_quiet_hours(&settings, t.hour() * 60 + t.minute());
        match self.db.run(move |c| store(c, &settings, &drafts, quiet)).await {
            Ok((events, show)) => {
                self.sink.emit("events", json!(events));
                for (title, body) in show {
                    if !self.sink.notify(&title, &body) {
                        log::warn!("The system did not accept a notification");
                    }
                }
            }
            Err(e) => log::error!("Could not record events: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;

    #[test]
    fn rules() {
        let base = || Rule {
            enabled: true,
            kind_enabled: true,
            device_pref: "default",
            quiet: false,
            last_sent: None,
            cooldown_ms: 1000,
            now: 10_000,
        };
        assert!(decide(&base()).is_ok());
        assert!(decide(&Rule { enabled: false, device_pref: "always", ..base() }).is_err());
        assert!(decide(&Rule { kind_enabled: false, ..base() }).is_err());
        assert!(decide(&Rule { kind_enabled: false, device_pref: "always", ..base() }).is_ok());
        assert!(decide(&Rule { device_pref: "muted", ..base() }).is_err());
        assert!(decide(&Rule { quiet: true, device_pref: "always", ..base() }).is_err());
        assert!(decide(&Rule { last_sent: Some(9_500), ..base() }).is_err());
        assert!(decide(&Rule { last_sent: Some(9_000), ..base() }).is_ok());
    }

    #[test]
    fn quiet_hours_cross_midnight() {
        let s = Settings { quiet_hours: true, ..Default::default() };
        assert!(in_quiet_hours(&s, 23 * 60) && in_quiet_hours(&s, 60) && !in_quiet_hours(&s, 12 * 60));
        let day = Settings { quiet_start: "09:00".into(), quiet_end: "17:00".into(), ..s.clone() };
        assert!(in_quiet_hours(&day, 12 * 60) && !in_quiet_hours(&day, 17 * 60));
        assert!(!in_quiet_hours(&Settings { quiet_hours: false, ..s }, 60));
    }

    #[tokio::test]
    async fn cooldown_and_summaries() {
        let (core, sink) = testing::core();
        let fail = || vec![Draft::new("internet_down", "Internet is unreachable", "")];
        core.record(fail()).await;
        core.record(fail()).await;
        assert_eq!(sink.notes.lock().unwrap().len(), 1);
        core.record((0..10).map(|i| Draft::new("exposure_changed", format!("d{i}"), "")).collect()).await;
        assert_eq!(sink.notes.lock().unwrap().last().unwrap(), "10 network events");
        core.record(vec![Draft::new("network_changed", "quiet kind", "")]).await;
        assert_eq!(sink.notes.lock().unwrap().len(), 2);
        let (events, notes) = core
            .db
            .with(|c| Ok((crate::db::history::events(c, None, None, None, "", None, 100)?, crate::db::history::notifications(c, 100)?)))
            .unwrap();
        assert_eq!(events.len(), 13);
        assert!(notes.iter().any(|n| n.outcome == "Repeated within the cooldown"));
        assert_eq!(events.iter().find(|e| e.kind == "internet_down").unwrap().severity, "error");
    }
}
