//! DNS queries against the system resolver or a chosen server.

use crate::error::{NetError, Result};
use hickory_resolver::{
    TokioResolver,
    config::{NameServerConfig, ResolverConfig, ResolverOpts},
    net::runtime::TokioRuntimeProvider,
    proto::rr::{RData, Record, RecordType},
};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, Ipv4Addr},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Kind {
    A,
    Aaaa,
    Cname,
    Mx,
    Txt,
    Ns,
    Ptr,
}

impl Kind {
    fn rr(self) -> RecordType {
        match self {
            Self::A => RecordType::A,
            Self::Aaaa => RecordType::AAAA,
            Self::Cname => RecordType::CNAME,
            Self::Mx => RecordType::MX,
            Self::Txt => RecordType::TXT,
            Self::Ns => RecordType::NS,
            Self::Ptr => RecordType::PTR,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Answer {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub ttl: u32,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Lookup {
    pub server: String,
    pub query: String,
    pub ms: f64,
    pub answers: Vec<Answer>,
    /// Set when the server answered but holds no matching records.
    pub empty_reason: Option<String>,
}

pub fn format_record(r: &Record) -> Answer {
    let value = match &r.data {
        RData::MX(m) => format!("{} {}", m.preference, m.exchange),
        RData::TXT(t) => t.txt_data.iter().map(|b| String::from_utf8_lossy(b)).collect(),
        other => other.to_string(),
    };
    Answer { name: r.name.to_string(), kind: r.record_type().to_string(), ttl: r.ttl, value }
}

/// `10.0.0.1` → `1.0.0.10.in-addr.arpa.`
pub fn reverse_name(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, d] = v4.octets();
            format!("{d}.{c}.{b}.{a}.in-addr.arpa.")
        }
        IpAddr::V6(v6) => {
            let mut out = String::with_capacity(73);
            for b in v6.octets().iter().rev() {
                out.push_str(&format!("{:x}.{:x}.", b & 0xf, b >> 4));
            }
            out + "ip6.arpa."
        }
    }
}

pub struct Resolver {
    inner: TokioResolver,
    pub label: String,
}

/// No caching, so repeated checks measure the server and not our memory.
fn options(timeout: Duration) -> ResolverOpts {
    let mut o = ResolverOpts::default();
    o.timeout = timeout;
    o.attempts = 1;
    o.cache_size = 0;
    o.use_hosts_file = hickory_resolver::config::ResolveHosts::Never;
    o
}

impl Resolver {
    pub fn system(timeout: Duration) -> Result<Self> {
        let mut b =
            TokioResolver::builder_tokio().map_err(|e| NetError::Dns(format!("The system DNS configuration could not be read: {e}")))?;
        *b.options_mut() = options(timeout);
        Ok(Self { inner: b.build().map_err(|e| NetError::Dns(e.to_string()))?, label: "System resolver".into() })
    }
    pub fn server(ip: IpAddr, port: u16, timeout: Duration) -> Result<Self> {
        let mut ns = NameServerConfig::udp_and_tcp(ip);
        for c in &mut ns.connections {
            c.port = port;
        }
        let config = ResolverConfig::from_parts(None, vec![], vec![ns]);
        let inner = TokioResolver::builder_with_config(config, TokioRuntimeProvider::default())
            .with_options(options(timeout))
            .build()
            .map_err(|e| NetError::Dns(e.to_string()))?;
        Ok(Self { inner, label: if port == 53 { ip.to_string() } else { std::net::SocketAddr::from((ip, port)).to_string() } })
    }

    pub async fn lookup(&self, name: &str, kind: Kind) -> Result<Lookup> {
        let mut query = name.trim().to_string();
        if query.is_empty() || query.len() > 253 {
            return Err(NetError::Invalid("Enter a domain name".into()));
        }
        if kind == Kind::Ptr
            && let Ok(ip) = query.parse::<IpAddr>()
        {
            query = reverse_name(ip);
        }
        if !query.ends_with('.') {
            query.push('.');
        }
        let started = Instant::now();
        let result = self.inner.lookup(query.as_str(), kind.rr()).await;
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut out = Lookup { server: self.label.clone(), query, ms, answers: vec![], empty_reason: None };
        match result {
            Ok(l) => {
                out.answers = l.answers().iter().map(format_record).collect();
                if out.answers.is_empty() {
                    out.empty_reason = Some("No records of this type".into());
                }
                Ok(out)
            }
            Err(e) if e.is_nx_domain() => {
                out.empty_reason = Some("The name does not exist (NXDOMAIN)".into());
                Ok(out)
            }
            Err(e) if e.is_no_records_found() => {
                out.empty_reason = Some("The name exists but has no records of this type".into());
                Ok(out)
            }
            Err(e) => Err(NetError::Dns(format!("DNS query failed: {e}"))),
        }
    }

    pub async fn reverse(&self, ip: IpAddr) -> Option<String> {
        let l = self.lookup(&reverse_name(ip), Kind::Ptr).await.ok()?;
        let name = l.answers.iter().find(|a| a.kind == "PTR")?.value.trim_end_matches('.').to_string();
        (!name.is_empty()).then_some(name)
    }
}

/// Resolve a host name or literal address through the operating system, which also honours the
/// hosts file and mDNS names.
pub async fn resolve_host(host: &str, timeout: Duration) -> Result<Vec<IpAddr>> {
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![ip]);
    }
    validate_hostname(host)?;
    let addrs = tokio::time::timeout(timeout, tokio::net::lookup_host((host, 0)))
        .await
        .map_err(|_| NetError::Dns(format!("Resolving {host} timed out")))?
        .map_err(|_| NetError::Dns(format!("Could not resolve {host}")))?;
    let mut out: Vec<IpAddr> = addrs.map(|a| a.ip()).collect();
    out.sort_by_key(|ip| (ip.is_ipv6(), *ip != IpAddr::V4(Ipv4Addr::LOCALHOST)));
    out.dedup();
    if out.is_empty() { Err(NetError::Dns(format!("{host} has no addresses"))) } else { Ok(out) }
}

pub fn validate_hostname(host: &str) -> Result<()> {
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.trim_end_matches('.').split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if ok { Ok(()) } else { Err(NetError::Invalid(format!("\"{host}\" is not a valid host name or IP address"))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_resolver::proto::rr::{Name, rdata};

    #[test]
    fn reverse_names() {
        assert_eq!(reverse_name("10.0.0.1".parse().unwrap()), "1.0.0.10.in-addr.arpa.");
        assert!(reverse_name("2001:db8::1".parse().unwrap()).starts_with("1.0.0.0."));
        assert!(reverse_name("2001:db8::1".parse().unwrap()).ends_with("8.b.d.0.1.0.0.2.ip6.arpa."));
    }

    #[test]
    fn formats_records() {
        let n = Name::from_ascii("example.com.").unwrap();
        let mx = format_record(&Record::from_rdata(
            n.clone(),
            60,
            RData::MX(rdata::MX::new(10, Name::from_ascii("mail.example.com.").unwrap())),
        ));
        assert_eq!((mx.kind.as_str(), mx.ttl, mx.value.as_str()), ("MX", 60, "10 mail.example.com."));
        let txt = format_record(&Record::from_rdata(
            n,
            5,
            RData::TXT(rdata::TXT::try_new(["v=spf1 ", "-all"].iter().map(|s| s.as_bytes())).unwrap()),
        ));
        assert_eq!(txt.value, "v=spf1 -all");
    }

    #[test]
    fn hostnames() {
        for ok in ["example.com", "nas.local", "my_host", "a.b."] {
            assert!(validate_hostname(ok).is_ok(), "{ok}");
        }
        for bad in ["", "a b", "-x", "a..b", "$(id)", "a;b", "--help", "a/b"] {
            assert!(validate_hostname(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn literal_addresses_skip_dns() {
        assert_eq!(resolve_host("[::1]", Duration::from_secs(1)).await.unwrap(), vec!["::1".parse::<IpAddr>().unwrap()]);
    }
}
