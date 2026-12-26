//! SNMP v2c and v3, read-only (GET and GETBULK).

use super::{Adapter, Client, LldpNeighbor, MacPort, Port, Snapshot};
use crate::error::{AppError, ErrorKind, Result};
use async_trait::async_trait;
use bakunet_netcore::{dns, oui};
use serde_json::Value as Json;
use snmp2::{AsyncSession, Oid, Value, v3};
use std::{collections::BTreeMap, net::SocketAddr, time::Duration};
use zeroize::Zeroizing;

const TIMEOUT: Duration = Duration::from_secs(4);
/// Rows read from one table. Protects against agents that never end a walk.
const MAX_ROWS: usize = 4096;

const SYSTEM: &[u64] = &[1, 3, 6, 1, 2, 1, 1];
const IF_ENTRY: &[u64] = &[1, 3, 6, 1, 2, 1, 2, 2, 1];
const IFX_ENTRY: &[u64] = &[1, 3, 6, 1, 2, 1, 31, 1, 1, 1];
const ARP_MAC: &[u64] = &[1, 3, 6, 1, 2, 1, 4, 22, 1, 2];
const LLDP_REMOTE: &[u64] = &[1, 0, 8802, 1, 1, 2, 1, 4, 1, 1];
const LLDP_LOCAL_PORT: &[u64] = &[1, 0, 8802, 1, 1, 2, 1, 3, 7, 1, 3];
const FDB_PORT: &[u64] = &[1, 3, 6, 1, 2, 1, 17, 4, 3, 1, 2];
const BRIDGE_PORT_IF: &[u64] = &[1, 3, 6, 1, 2, 1, 17, 1, 4, 1, 2];

pub enum Auth {
    V2c { community: Zeroizing<String> },
    V3 { user: String, level: Level, auth: v3::AuthProtocol, auth_pw: Zeroizing<String>, cipher: v3::Cipher, priv_pw: Zeroizing<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    NoAuth,
    Auth,
    AuthPriv,
}

pub struct Snmp {
    host: String,
    port: u16,
    auth: Auth,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    Int(i64),
    Bytes(Vec<u8>),
}

impl Val {
    fn text(&self) -> Option<String> {
        match self {
            Self::Bytes(b) => {
                let t: String = String::from_utf8_lossy(b).chars().filter(|c| !c.is_control()).take(200).collect();
                let t = t.trim().to_string();
                (!t.is_empty()).then_some(t)
            }
            Self::Int(_) => None,
        }
    }
    fn mac(&self) -> Option<String> {
        match self {
            Self::Bytes(b) if b.len() == 6 => oui::normalize_mac(&b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(":")),
            _ => None,
        }
    }
    fn num(&self) -> Option<u64> {
        match self {
            Self::Int(i) => u64::try_from(*i).ok(),
            Self::Bytes(_) => None,
        }
    }
}

/// OID suffix after the table's own prefix → value
pub type Table = BTreeMap<Vec<u64>, Val>;

fn field(v: &Json, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

impl Snmp {
    pub fn new(host: &str, port: u16, config: &Json, secret: &Json) -> Result<Self> {
        let missing = |what: &str| AppError::validation(format!("Enter the {what}"));
        let auth = match config["version"].as_str() {
            Some("2c") => {
                let community = Zeroizing::new(field(secret, "community"));
                if community.is_empty() {
                    return Err(missing("community string"));
                }
                Auth::V2c { community }
            }
            Some("3") => {
                let level = match config["level"].as_str() {
                    Some("noAuthNoPriv") => Level::NoAuth,
                    Some("authNoPriv") => Level::Auth,
                    _ => Level::AuthPriv,
                };
                let (user, auth_pw, priv_pw) = (
                    field(config, "username"),
                    Zeroizing::new(field(secret, "authPassword")),
                    Zeroizing::new(field(secret, "privPassword")),
                );
                if user.is_empty() {
                    return Err(missing("user name"));
                }
                // RFC 3414 requires at least eight characters.
                if level != Level::NoAuth && auth_pw.len() < 8 {
                    return Err(AppError::validation("The authentication password needs at least 8 characters"));
                }
                if level == Level::AuthPriv && priv_pw.len() < 8 {
                    return Err(AppError::validation("The privacy password needs at least 8 characters"));
                }
                let auth = match config["authProtocol"].as_str() {
                    Some("MD5") => v3::AuthProtocol::Md5,
                    Some("SHA1") => v3::AuthProtocol::Sha1,
                    Some("SHA512") => v3::AuthProtocol::Sha512,
                    _ => v3::AuthProtocol::Sha256,
                };
                let cipher = match config["privProtocol"].as_str() {
                    Some("DES") => v3::Cipher::Des,
                    Some("AES256") => v3::Cipher::Aes256,
                    _ => v3::Cipher::Aes128,
                };
                Auth::V3 { user, level, auth, auth_pw, cipher, priv_pw }
            }
            _ => return Err(AppError::validation("Choose SNMP version 2c or 3")),
        };
        Ok(Self { host: host.into(), port, auth })
    }

    async fn connect(&self) -> Result<AsyncSession> {
        let ip = dns::resolve_host(&self.host, TIMEOUT).await?[0];
        let addr = SocketAddr::from((ip, self.port));
        match &self.auth {
            Auth::V2c { community } => AsyncSession::new_v2c(addr, community.as_bytes(), 0).await.map_err(AppError::from),
            Auth::V3 { user, level, auth, auth_pw, cipher, priv_pw } => {
                let sec = v3::Security::new(user.as_bytes(), auth_pw.as_bytes()).with_auth_protocol(*auth).with_auth(match level {
                    Level::NoAuth => v3::Auth::NoAuthNoPriv,
                    Level::Auth => v3::Auth::AuthNoPriv,
                    Level::AuthPriv => v3::Auth::AuthPriv { cipher: *cipher, privacy_password: priv_pw.as_bytes().to_vec() },
                });
                let mut s = AsyncSession::new_v3(addr, 0, sec).await?;
                // Learns the agent's engine id and clock.
                timed(s.init()).await?;
                Ok(s)
            }
        }
    }
}

impl From<snmp2::Error> for AppError {
    fn from(e: snmp2::Error) -> Self {
        match e {
            snmp2::Error::AuthFailure(k) => Self::new(ErrorKind::Auth, format!("SNMP authentication failed: {k}")),
            snmp2::Error::CommunityMismatch => Self::new(ErrorKind::Auth, "The SNMP community string was not accepted"),
            snmp2::Error::Receive | snmp2::Error::Send => Self::network("The SNMP agent did not answer"),
            other => Self::network(format!("SNMP error: {other}")),
        }
    }
}

async fn timed<T>(f: impl Future<Output = std::result::Result<T, snmp2::Error>>) -> Result<T> {
    tokio::time::timeout(TIMEOUT, f)
        .await
        .map_err(|_| {
            AppError::new(
                ErrorKind::Timeout,
                "The SNMP agent did not answer. Check the address, that SNMP is enabled, and the credentials.",
            )
        })?
        .map_err(Into::into)
}

fn own(v: &Value) -> Option<Val> {
    Some(match v {
        Value::Integer(i) => Val::Int(*i),
        Value::Counter32(n) | Value::Unsigned32(n) | Value::Timeticks(n) => Val::Int((*n).into()),
        Value::Counter64(n) => Val::Int(i64::try_from(*n).unwrap_or(i64::MAX)),
        Value::OctetString(b) => Val::Bytes(b.to_vec()),
        Value::IpAddress(b) => Val::Bytes(b.to_vec()),
        _ => return None,
    })
}

async fn walk(s: &mut AsyncSession, root: &[u64]) -> Result<Table> {
    let mut out = Table::new();
    let mut at = root.to_vec();
    let mut resyncs = 0;
    'pages: while out.len() < MAX_ROWS {
        let oid = Oid::from(&at).map_err(|_| AppError::internal("Invalid OID"))?;
        let rows: Vec<(Vec<u64>, Option<Val>)> = match tokio::time::timeout(TIMEOUT, s.getbulk(&[&oid], 0, 24)).await {
            Ok(Ok(pdu)) => pdu.varbinds.filter_map(|(o, v)| Some((o.iter()?.collect(), own(&v)))).collect(),
            // The agent's clock moved. The session has adjusted, so ask again.
            Ok(Err(snmp2::Error::AuthUpdated)) if resyncs < 3 => {
                resyncs += 1;
                continue;
            }
            Ok(Err(e)) => return Err(e.into()),
            Err(_) => return Err(AppError::new(ErrorKind::Timeout, "The SNMP agent stopped answering")),
        };
        if rows.is_empty() {
            break;
        }
        for (oid, val) in rows {
            // Outside the table, or an agent that is not moving forward.
            if !oid.starts_with(root) || oid <= at {
                break 'pages;
            }
            if let Some(v) = val {
                out.insert(oid[root.len()..].to_vec(), v);
            }
            at = oid;
        }
    }
    Ok(out)
}

fn cell<'a>(t: &'a Table, column: u64, row: &[u64]) -> Option<&'a Val> {
    let mut key = vec![column];
    key.extend(row);
    t.get(&key)
}

pub fn ports(ift: &Table, ifx: &Table) -> Vec<Port> {
    ift.range(vec![2]..vec![3])
        .filter_map(|(k, descr)| {
            let row = &k[1..];
            let index = u32::try_from(*row.first()?).ok()?;
            let num = |t, c| cell(t, c, row).and_then(Val::num);
            // 64-bit counters when offered. The 32-bit ones wrap within minutes on fast links.
            let speed = num(ifx, 15).filter(|m| *m > 0).map(|m| m * 1_000_000).or(num(ift, 5));
            Some(Port {
                index,
                name: cell(ifx, 1, row).and_then(Val::text).or(descr.text()).unwrap_or_else(|| format!("if{index}")),
                alias: cell(ifx, 18, row).and_then(Val::text),
                up: num(ift, 8) == Some(1),
                speed_bps: speed.filter(|s| *s > 0),
                rx_bytes: num(ifx, 6).or(num(ift, 10)),
                tx_bytes: num(ifx, 10).or(num(ift, 16)),
                rx_bps: None,
                tx_bps: None,
            })
        })
        .collect()
}

/// Rows are indexed by interface and IPv4 address.
pub fn arp(t: &Table) -> Vec<Client> {
    t.iter()
        .filter_map(|(k, v)| {
            let [_, a, b, c, d] = k[..] else { return None };
            Some(Client { ip: format!("{a}.{b}.{c}.{d}"), mac: v.mac()?, hostname: None })
        })
        .collect()
}

/// Rows are indexed by time mark, local port and remote index.
pub fn lldp(remote: &Table, local: &Table) -> Vec<LldpNeighbor> {
    remote
        .range(vec![5]..vec![6])
        .filter_map(|(k, chassis)| {
            let row = &k[1..];
            let port = *row.get(1)?;
            let text = |c| cell(remote, c, row).and_then(Val::text);
            Some(LldpNeighbor {
                local_port: local.get(&vec![port]).and_then(Val::text).unwrap_or_else(|| port.to_string()),
                remote_name: text(9),
                remote_port: text(8).or_else(|| text(7)),
                remote_mac: chassis.mac(),
            })
        })
        .collect()
}

pub fn mac_ports(fdb: &Table, bridge: &Table, ports: &[Port]) -> Vec<MacPort> {
    fdb.iter()
        .filter_map(|(k, v)| {
            let mac = oui::normalize_mac(&k.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(":"))?;
            let bp = v.num().filter(|p| *p > 0)?;
            let ifindex = bridge.get(&vec![bp]).and_then(Val::num);
            let name = ifindex.and_then(|i| ports.iter().find(|p| u64::from(p.index) == i)).map(|p| p.name.clone());
            Some(MacPort { mac, port: name.unwrap_or_else(|| format!("port {bp}")) })
        })
        .collect()
}

#[async_trait]
impl Adapter for Snmp {
    async fn fetch(&self) -> Result<Snapshot> {
        let mut s = self.connect().await?;
        let sys = walk(&mut s, SYSTEM).await?;
        if sys.is_empty() {
            return Err(AppError::new(
                ErrorKind::Permission,
                "The SNMP agent answered but shared no system information. Check its access rules.",
            ));
        }
        let mut out = Snapshot {
            name: sys.get(&vec![5, 0]).and_then(Val::text),
            description: sys.get(&vec![1, 0]).and_then(Val::text),
            uptime_secs: sys.get(&vec![3, 0]).and_then(Val::num).map(|t| t / 100),
            ..Default::default()
        };
        let ift = walk(&mut s, IF_ENTRY).await?;
        let ifx = walk(&mut s, IFX_ENTRY).await.unwrap_or_default();
        out.interfaces = ports(&ift, &ifx);
        out.clients = arp(&walk(&mut s, ARP_MAC).await.unwrap_or_default());
        let remote = walk(&mut s, LLDP_REMOTE).await.unwrap_or_default();
        let local = if remote.is_empty() { Table::new() } else { walk(&mut s, LLDP_LOCAL_PORT).await.unwrap_or_default() };
        out.neighbors = lldp(&remote, &local);
        let fdb = walk(&mut s, FDB_PORT).await.unwrap_or_default();
        let bridge = if fdb.is_empty() { Table::new() } else { walk(&mut s, BRIDGE_PORT_IF).await.unwrap_or_default() };
        out.mac_ports = mac_ports(&fdb, &bridge, &out.interfaces);
        for (empty, what) in [
            (out.interfaces.is_empty(), "Interface counters"),
            (out.clients.is_empty(), "Client list (ARP table)"),
            (out.neighbors.is_empty(), "LLDP neighbours"),
            (out.mac_ports.is_empty(), "Switch port table"),
        ] {
            if empty {
                out.unavailable.push(what.into());
            }
        }
        out.unavailable.push("DHCP leases (not part of standard SNMP)".into());
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn b(s: &str) -> Val {
        Val::Bytes(s.as_bytes().to_vec())
    }

    #[test]
    fn decodes_tables() {
        let ift: Table = [
            (vec![2, 7], b("GigabitEthernet7")),
            (vec![5, 7], Val::Int(1_000_000_000)),
            (vec![8, 7], Val::Int(1)),
            (vec![10, 7], Val::Int(5)),
            (vec![16, 7], Val::Int(6)),
            (vec![2, 8], b("Gi8")),
            (vec![8, 8], Val::Int(2)),
        ]
        .into();
        let ifx: Table = [
            (vec![1, 7], b("gi7")),
            (vec![6, 7], Val::Int(50_000_000_000)),
            (vec![10, 7], Val::Int(60)),
            (vec![15, 7], Val::Int(10_000)),
            (vec![18, 7], b("uplink")),
        ]
        .into();
        let p = ports(&ift, &ifx);
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].name.as_str(), p[0].alias.as_deref(), p[0].up, p[0].speed_bps, p[0].rx_bytes),
            ("gi7", Some("uplink"), true, Some(10_000_000_000), Some(50_000_000_000))
        );
        assert_eq!((p[1].name.as_str(), p[1].up, p[1].rx_bytes), ("Gi8", false, None));

        let mac = Val::Bytes(vec![0, 0x1b, 0x63, 1, 2, 3]);
        assert_eq!(arp(&[(vec![7, 10, 0, 0, 5], mac.clone()), (vec![7, 1], mac.clone())].into())[0].ip, "10.0.0.5");
        let remote: Table = [(vec![5, 0, 7, 1], mac.clone()), (vec![7, 0, 7, 1], b("eth0")), (vec![9, 0, 7, 1], b("ap-hall"))].into();
        let n = lldp(&remote, &[(vec![7], b("gi7"))].into());
        assert_eq!(
            (n[0].local_port.as_str(), n[0].remote_name.as_deref(), n[0].remote_mac.as_deref()),
            ("gi7", Some("ap-hall"), Some("00:1b:63:01:02:03"))
        );
        let m = mac_ports(&[(vec![0, 27, 99, 1, 2, 3], Val::Int(3))].into(), &[(vec![3], Val::Int(7))].into(), &p);
        assert_eq!((m[0].mac.as_str(), m[0].port.as_str()), ("00:1b:63:01:02:03", "gi7"));
    }

    #[test]
    fn rejects_incomplete_credentials() {
        let new = |c, s| Snmp::new("h", 161, &c, &s).is_ok();
        assert!(!new(json!({"version":"1"}), json!({"community":"x"})));
        assert!(!new(json!({"version":"2c"}), json!({})));
        assert!(new(json!({"version":"2c"}), json!({"community":"x"})));
        assert!(!new(json!({"version":"3","username":"u","level":"authPriv"}), json!({"authPassword":"longenough"})));
        assert!(new(json!({"version":"3","username":"u","level":"authNoPriv"}), json!({"authPassword":"longenough"})));
        assert!(!new(json!({"version":"3","level":"noAuthNoPriv"}), json!({})));
    }

    #[tokio::test(start_paused = true)]
    async fn silent_agent_times_out() {
        // Bound but never answered.
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let a = Snmp::new("127.0.0.1", s.local_addr().unwrap().port(), &json!({"version":"2c"}), &json!({"community":"x"})).unwrap();
        assert_eq!(a.fetch().await.unwrap_err().kind, ErrorKind::Timeout);
    }

    /// Against a real agent. `scripts/test-snmp.sh` starts a disposable one.
    #[tokio::test]
    #[ignore = "needs a local snmpd"]
    async fn live_agent() {
        let (host, port) = crate::connectivity::parse_endpoint(&std::env::var("BAKUNET_TEST_SNMP").unwrap()).unwrap();
        let ok = |s: &Snapshot| s.description.is_some() && s.uptime_secs.is_some() && s.interfaces.iter().any(|p| p.rx_bytes.is_some());
        let get = |c: Json, s: Json| {
            let a = Snmp::new(&host, port, &c, &s).unwrap();
            async move { a.fetch().await }
        };
        assert!(ok(&get(json!({"version":"2c"}), json!({"community":"bakutest"})).await.unwrap()));
        let v3 = |auth: &str, cipher: &str, user: &str| json!({"version":"3","username":user,"level":"authPriv","authProtocol":auth,"privProtocol":cipher});
        let pw = json!({"authPassword":"auth-pass-1","privPassword":"priv-pass-1"});
        assert!(ok(&get(v3("SHA1", "AES128", "bakusha"), pw.clone()).await.unwrap()));
        let bad =
            get(v3("SHA1", "AES128", "bakusha"), json!({"authPassword":"wrong-pass-1","privPassword":"priv-pass-1"})).await.unwrap_err();
        assert_eq!(bad.kind, ErrorKind::Auth, "{bad}");
        // A wrong community is not tested: Apple's snmpd answers any community on loopback.
    }
}
