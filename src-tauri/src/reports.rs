//! Exports and network reports. Nothing here reads credentials, and integration settings are left
//! out entirely.

use crate::{
    db::{devices, history, monitors},
    error::{AppError, Result},
    models::*,
};
use rusqlite::Connection;
use serde_json::{Value, json};

/// Columns and rows shared by every output format.
pub struct Table {
    pub title: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}

fn time(ts: impl Into<Option<i64>>) -> String {
    ts.into()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}

fn num(v: Option<f64>, digits: usize) -> String {
    v.map(|v| format!("{v:.digits$}")).unwrap_or_default()
}

fn yes(b: bool) -> String {
    if b { "yes" } else { "no" }.into()
}

pub fn inventory(c: &Connection, network_id: &str) -> Result<Table> {
    let rows = devices::list(c, network_id)?
        .into_iter()
        .map(|d| {
            let ips = d.addresses.iter().filter(|a| a.current).map(|a| a.ip.as_str()).collect::<Vec<_>>().join(" ");
            vec![
                d.display_name(),
                ips,
                d.mac.clone().unwrap_or_default(),
                d.hostname.clone().unwrap_or_default(),
                d.vendor.clone().unwrap_or_default(),
                d.category.clone(),
                d.category_certainty.as_str().into(),
                d.os.clone().unwrap_or_default(),
                d.status.clone(),
                num(d.avg_latency_ms, 1),
                time(d.first_seen),
                time(d.last_seen),
                yes(d.recognized),
                d.tags.join(" "),
                d.notes.clone(),
            ]
        })
        .collect();
    Ok(Table {
        title: "Device inventory",
        columns: vec![
            "Name",
            "Addresses",
            "MAC",
            "Host name",
            "Manufacturer",
            "Category",
            "Category basis",
            "Operating system",
            "Status",
            "Avg latency (ms)",
            "First seen",
            "Last seen",
            "Recognized",
            "Tags",
            "Notes",
        ],
        rows,
    })
}

pub fn services(c: &Connection) -> Result<Table> {
    let rows = monitors::list(c)?
        .into_iter()
        .map(|m| {
            let target = if m.target.is_empty() { "(device address)".into() } else { m.target.clone() };
            vec![
                m.name,
                m.kind.as_str().to_uppercase(),
                m.port.map_or(target.clone(), |p| format!("{target}:{p}")),
                if m.enabled { m.status } else { "paused".into() },
                num(m.last_ms, 1),
                num(m.uptime_24h, 2),
                num(m.uptime_30d, 2),
                time(m.last_ok),
                time(m.cert_expires),
                m.last_detail,
            ]
        })
        .collect();
    Ok(Table {
        title: "Monitored services",
        columns: vec![
            "Name",
            "Type",
            "Target",
            "Status",
            "Response (ms)",
            "Uptime 24h (%)",
            "Uptime 30d (%)",
            "Last success",
            "Certificate expires",
            "Detail",
        ],
        rows,
    })
}

pub fn outages(c: &Connection, since: i64) -> Result<Table> {
    let rows = monitors::outages(c, None, since, 5000)?
        .into_iter()
        .map(|o| {
            vec![
                o.label,
                time(o.started_at),
                o.ended_at.map_or("ongoing".into(), time),
                o.ended_at.map(|e| crate::monitor::human_duration(e - o.started_at)).unwrap_or_default(),
                o.reason,
            ]
        })
        .collect();
    Ok(Table { title: "Outages", columns: vec!["Subject", "Started", "Ended", "Duration", "Reason"], rows })
}

pub fn events(c: &Connection, since: i64) -> Result<Table> {
    let rows = history::events(c, None, None, None, "", None, 1000)?
        .into_iter()
        .filter(|e| e.ts >= since)
        .map(|e| vec![time(e.ts), e.severity, e.kind, e.title, e.detail])
        .collect();
    Ok(Table { title: "Network events", columns: vec!["Time", "Severity", "Kind", "Event", "Detail"], rows })
}

pub fn bandwidth(c: &Connection, iface: &str, monthly: bool) -> Result<Table> {
    let rows = history::usage(c, iface, monthly)?
        .into_iter()
        .map(|u| {
            vec![
                u.period,
                iface.into(),
                u.rx_bytes.to_string(),
                u.tx_bytes.to_string(),
                format!("{:.0}", u.rx_peak_bps),
                format!("{:.0}", u.tx_peak_bps),
            ]
        })
        .collect();
    Ok(Table {
        title: "Bandwidth of this computer",
        columns: vec!["Period", "Interface", "Received (bytes)", "Sent (bytes)", "Peak down (bit/s)", "Peak up (bit/s)"],
        rows,
    })
}

pub fn csv(t: &Table) -> String {
    let cell = |s: &str| {
        // Host names come from other devices. A leading formula character would run in a spreadsheet.
        let s = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) && s.parse::<f64>().is_err() { format!("'{s}") } else { s.to_string() };
        if s.contains([',', '"', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
    };
    let mut out = t.columns.join(",") + "\r\n";
    for r in &t.rows {
        out += &(r.iter().map(|v| cell(v)).collect::<Vec<_>>().join(",") + "\r\n");
    }
    out
}

pub fn to_json(tables: &[Table]) -> Value {
    let table = |t: &Table| {
        Value::Array(
            t.rows
                .iter()
                .map(|r| t.columns.iter().zip(r).map(|(c, v)| ((*c).to_string(), json!(v))).collect::<serde_json::Map<_, _>>().into())
                .collect(),
        )
    };
    json!({ "generator": concat!("BakuNet ", env!("CARGO_PKG_VERSION")), "generatedAt": time(now()), "sections": tables.iter().map(|t| (t.title.to_string(), table(t))).collect::<serde_json::Map<_, _>>() })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

pub fn html(network: Option<&Network>, tables: &[Table]) -> String {
    let mut body = String::new();
    for t in tables {
        body += &format!("<h2>{} <small>{}</small></h2>", esc(t.title), t.rows.len());
        if t.rows.is_empty() {
            body += "<p>No data recorded.</p>";
            continue;
        }
        let head: String = t.columns.iter().map(|c| format!("<th>{}</th>", esc(c))).collect();
        let rows: String =
            t.rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().map(|v| format!("<td>{}</td>", esc(v))).collect::<String>())).collect();
        body += &format!("<div><table><thead><tr>{head}</tr></thead><tbody>{rows}</tbody></table></div>");
    }
    let sub = network.map(|n| format!("{} ({})", esc(&n.name), esc(&n.cidr))).unwrap_or_else(|| "No active network".into());
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>BakuNet report</title><style>\
        body{{font:14px/1.5 system-ui,sans-serif;margin:2rem;color:#1c1c1f}}h1{{font-size:1.4rem;margin:0;border-left:4px solid #dc2626;padding-left:.6rem}}h2{{font-size:1rem;margin:2rem 0 .5rem}}small{{color:#6b6b73;font-weight:400}}\
        div{{overflow-x:auto}}table{{border-collapse:collapse;width:100%;font-size:12px}}th,td{{text-align:left;padding:.35rem .5rem;border-bottom:1px solid #ddd;vertical-align:top}}th{{background:#f4f4f5;white-space:nowrap}}@media print{{body{{margin:0}}}}\
        </style></head><body><h1>BakuNet network report</h1><p>{sub}<br><small>Generated {}. Categories marked inferred are estimates. Bandwidth covers this computer only.</small></p>{body}</body></html>",
        time(now())
    )
}

pub const KINDS: &[&str] = &["inventory", "services", "outages", "events", "bandwidth_daily", "bandwidth_monthly"];

pub fn tables(c: &Connection, kinds: &[String], network: Option<&Network>, iface: Option<&str>, days: u32) -> Result<Vec<Table>> {
    let since = now() - i64::from(days.clamp(1, 1825)) * 86_400_000;
    kinds
        .iter()
        .map(|k| match (k.as_str(), network, iface) {
            ("inventory", Some(n), _) => inventory(c, &n.id),
            ("services", ..) => services(c),
            ("outages", ..) => outages(c, since),
            ("events", ..) => events(c, since),
            ("bandwidth_daily" | "bandwidth_monthly", _, Some(i)) => bandwidth(c, i, k == "bandwidth_monthly"),
            ("inventory" | "bandwidth_daily" | "bandwidth_monthly", ..) => Err(AppError::network("Connect to a network to export this")),
            _ => Err(AppError::validation("Unknown report section")),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn hostile_names_are_neutralised() {
        let db = Db::memory().unwrap();
        let (n, t) = db
            .with(|c| {
                let n = devices::upsert_network(c, None, None, "10.0.0.0/24", "LAN")?;
                devices::create_manual(
                    c,
                    &n.id,
                    &ManualDevice {
                        name: "=HYPERLINK(\"http://x\"),<script>".into(),
                        ip: None,
                        mac: None,
                        category: None,
                        notes: "a\nb".into(),
                    },
                )?;
                let t = tables(c, &["inventory".into(), "services".into()], Some(&n), None, 30)?;
                Ok((n, t))
            })
            .unwrap();
        let text = csv(&t[0]);
        assert!(text.contains("\"'=HYPERLINK(\"\"http://x\"\"),<script>\""), "{text}");
        assert!(text.contains("\"a\nb\""));
        let page = html(Some(&n), &t);
        assert!(!page.contains("<script>") && page.contains("&lt;script&gt;") && page.contains("No data recorded."));
        assert_eq!(to_json(&t)["sections"]["Device inventory"][0]["Category"], "unknown");
    }

    #[test]
    fn negative_numbers_stay_numbers() {
        assert_eq!(csv(&Table { title: "", columns: vec!["a"], rows: vec![vec!["-5".into()], vec!["-x".into()]] }), "a\r\n-5\r\n'-x\r\n");
    }
}
