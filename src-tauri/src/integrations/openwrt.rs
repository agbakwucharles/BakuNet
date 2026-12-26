//! OpenWrt through ubus over HTTP (the API behind LuCI). Read-only calls.

use super::{Adapter, Client, Lease, Port, Snapshot};
use crate::{
    core::Core,
    error::{AppError, ErrorKind, Result},
};
use async_trait::async_trait;
use serde_json::{Value, json};
use std::time::Duration;
use zeroize::Zeroizing;

const NO_SESSION: &str = "00000000000000000000000000000000";

pub struct OpenWrt {
    url: String,
    username: String,
    password: Zeroizing<String>,
    http: reqwest::Client,
}

impl OpenWrt {
    pub fn new(host: &str, port: u16, config: &Value, secret: &Value, core: &Core) -> Result<Self> {
        let username = config["username"].as_str().unwrap_or("root").to_string();
        let password = Zeroizing::new(secret["password"].as_str().unwrap_or_default().to_string());
        if password.is_empty() {
            return Err(AppError::validation("Enter the password"));
        }
        let scheme = if config["tls"].as_bool().unwrap_or(true) { "https" } else { "http" };
        let host = if host.contains(':') { format!("[{host}]") } else { host.to_string() };
        Ok(Self {
            url: format!("{scheme}://{host}:{port}/ubus"),
            username,
            password,
            http: core.http.get(config["allowInvalidCert"].as_bool().unwrap_or(false)).clone(),
        })
    }

    async fn call(&self, session: &str, object: &str, method: &str, args: Value) -> Result<Value> {
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "call", "params": [session, object, method, args] });
        let resp = self.http.post(&self.url).json(&body).timeout(Duration::from_secs(8)).send().await;
        // Errors name the address but never the request body, which holds the password.
        let resp = resp.map_err(|e| {
            AppError::network(format!("Could not reach the router: {}", if e.is_timeout() { "timed out".into() } else { root_cause(&e) }))
        })?;
        if !resp.status().is_success() {
            return Err(AppError::new(
                ErrorKind::Unsupported,
                format!(
                    "The router answered HTTP {} at /ubus. Install uhttpd-mod-ubus and rpcd to enable this integration.",
                    resp.status().as_u16()
                ),
            ));
        }
        let v: Value = resp.json().await.map_err(|_| AppError::new(ErrorKind::Unsupported, "The router did not answer like OpenWrt"))?;
        match v["result"][0].as_i64() {
            Some(0) => Ok(v["result"][1].clone()),
            Some(6) => Err(AppError::new(ErrorKind::Permission, "Access denied")),
            Some(code) => Err(AppError::new(ErrorKind::Unsupported, format!("ubus error {code}"))),
            None => Err(AppError::new(ErrorKind::Permission, v["error"]["message"].as_str().unwrap_or("Access denied").to_string())),
        }
    }
}

fn root_cause(e: &dyn std::error::Error) -> String {
    e.source().map_or_else(|| e.to_string(), root_cause)
}

pub fn parse_devices(v: &Value) -> Vec<Port> {
    let mut out: Vec<Port> = v
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(n, _)| *n != "lo")
        .map(|(name, d)| Port {
            name: name.clone(),
            up: d["up"].as_bool().unwrap_or(false) && d["carrier"].as_bool().unwrap_or(true),
            // "1000F" is 1000 Mbit/s full duplex.
            speed_bps: d["speed"].as_str().and_then(|s| s.trim_end_matches(['F', 'H']).parse::<u64>().ok()).map(|m| m * 1_000_000),
            rx_bytes: d["statistics"]["rx_bytes"].as_u64(),
            tx_bytes: d["statistics"]["tx_bytes"].as_u64(),
            ..Default::default()
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    for (i, p) in out.iter_mut().enumerate() {
        p.index = i as u32;
    }
    out
}

pub fn parse_leases(v: &Value) -> Vec<Lease> {
    v["dhcp_leases"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| {
            Some(Lease {
                ip: l["ipaddr"].as_str()?.into(),
                mac: bakunet_netcore::oui::normalize_mac(l["macaddr"].as_str()?)?,
                hostname: l["hostname"].as_str().filter(|h| !h.is_empty()).map(Into::into),
                expires_secs: l["expires"].as_i64(),
            })
        })
        .collect()
}

pub fn parse_hints(v: &Value) -> Vec<Client> {
    v.as_object()
        .into_iter()
        .flatten()
        .filter_map(|(mac, h)| {
            let ip = h["ipaddrs"][0].as_str().or(h["ipv4"].as_str())?;
            Some(Client {
                ip: ip.into(),
                mac: bakunet_netcore::oui::normalize_mac(mac)?,
                hostname: h["name"].as_str().map(|n| n.trim_end_matches(".lan").to_string()),
            })
        })
        .collect()
}

#[async_trait]
impl Adapter for OpenWrt {
    async fn fetch(&self) -> Result<Snapshot> {
        let login = self
            .call(NO_SESSION, "session", "login", json!({ "username": self.username, "password": *self.password, "timeout": 60 }))
            .await
            .map_err(|e| match e.kind {
                ErrorKind::Permission => AppError::new(ErrorKind::Auth, "The router rejected the user name or password"),
                _ => e,
            })?;
        let session = Zeroizing::new(
            login["ubus_rpc_session"]
                .as_str()
                .ok_or_else(|| AppError::new(ErrorKind::Auth, "The router did not start a session"))?
                .to_string(),
        );
        let get = |object: &'static str, method: &'static str| self.call(&session, object, method, json!({}));
        let (board, info, devs, leases, hints) = tokio::join!(
            get("system", "board"),
            get("system", "info"),
            get("network.device", "status"),
            get("luci-rpc", "getDHCPLeases"),
            get("luci-rpc", "getHostHints")
        );
        let mut out = Snapshot::default();
        let mut take = |r: Result<Value>, what: &str| match r {
            Ok(v) => v,
            Err(e) => {
                out.unavailable.push(format!("{what} ({})", e.message));
                Value::Null
            }
        };
        let board = take(board, "Router model");
        let info = take(info, "Uptime");
        let devs = take(devs, "Interface counters");
        let leases = take(leases, "DHCP leases");
        let hints = take(hints, "Client list");
        let _ = self.call(&session, "session", "destroy", json!({})).await;
        out.name = board["hostname"].as_str().map(Into::into);
        out.description = match (board["model"].as_str(), board["release"]["description"].as_str()) {
            (Some(m), Some(r)) => Some(format!("{m}, {r}")),
            (a, b) => a.or(b).map(Into::into),
        };
        out.uptime_secs = info["uptime"].as_u64();
        out.interfaces = parse_devices(&devs);
        out.leases = parse_leases(&leases);
        out.clients = parse_hints(&hints);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::testing;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A disposable ubus endpoint that knows one password and lacks the DHCP call.
    async fn router() -> u16 {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let req: Value = loop {
                        let mut b = [0; 2048];
                        let n = s.read(&mut b).await.unwrap_or(0);
                        buf.extend(&b[..n]);
                        let t = String::from_utf8_lossy(&buf);
                        if let Some(v) = t.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()) {
                            break v;
                        }
                        if n == 0 {
                            return;
                        }
                    };
                    let p = &req["params"];
                    let result = match (p[1].as_str().unwrap(), p[2].as_str().unwrap()) {
                        ("session", "login") if p[3]["password"] == "right" => json!([0, {"ubus_rpc_session": "abc"}]),
                        ("session", "login") => json!([6]),
                        _ if p[0] != "abc" => json!([6]),
                        ("system", "board") => {
                            json!([0, {"hostname":"gw","model":"Test Router","release":{"description":"OpenWrt 24.10"}}])
                        }
                        ("system", "info") => json!([0, {"uptime": 77}]),
                        ("network.device", "status") => {
                            json!([0, {"lo":{}, "eth0":{"up":true,"carrier":true,"speed":"1000F","statistics":{"rx_bytes":9,"tx_bytes":8}}}])
                        }
                        ("luci-rpc", "getHostHints") => json!([0, {"00:1B:63:00:00:01":{"ipaddrs":["10.0.0.5"],"name":"nas.lan"}}]),
                        _ => json!([3]),
                    };
                    let body = json!({"jsonrpc":"2.0","id":1,"result":result}).to_string();
                    let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn reads_a_router_and_tolerates_missing_features() {
        let (core, _) = testing::core();
        let port = router().await;
        let new =
            |pw: &str| OpenWrt::new("127.0.0.1", port, &json!({"tls":false,"username":"root"}), &json!({ "password": pw }), &core).unwrap();
        let s = new("right").fetch().await.unwrap();
        assert_eq!((s.name.as_deref(), s.uptime_secs), (Some("gw"), Some(77)));
        assert_eq!((s.interfaces.len(), s.interfaces[0].speed_bps), (1, Some(1_000_000_000)));
        assert_eq!((s.clients[0].hostname.as_deref(), s.clients[0].mac.as_str()), (Some("nas"), "00:1b:63:00:00:01"));
        assert_eq!(s.unavailable, ["DHCP leases (ubus error 3)"]);
        let e = new("wrong-pw").fetch().await.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Auth);
        assert!(!e.message.contains("wrong-pw"));
        assert!(OpenWrt::new("h", 80, &json!({}), &json!({}), &core).is_err());
    }

    #[test]
    fn parses_leases() {
        let v = json!({"dhcp_leases":[{"ipaddr":"10.0.0.9","macaddr":"AA:BB:CC:DD:EE:0F","hostname":"cam","expires":3600},{"ipaddr":"10.0.0.8"}]});
        let l = parse_leases(&v);
        assert_eq!((l.len(), l[0].mac.as_str(), l[0].expires_secs), (1, "aa:bb:cc:dd:ee:0f", Some(3600)));
    }
}
