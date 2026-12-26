//! UPnP discovery (SSDP) and the short description document devices publish about themselves.

use crate::error::{NetError, Result};
use serde::Serialize;
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpStream, UdpSocket},
};

const GROUP: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(239, 255, 255, 250)), 1900);
const MAX_DESCRIPTION: u64 = 256 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SsdpDevice {
    pub server: Option<String>,
    pub location: Option<String>,
    pub types: Vec<String>,
    pub friendly_name: Option<String>,
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub device_type: Option<String>,
}

pub fn parse_response(text: &str) -> Option<HashMap<String, String>> {
    let mut lines = text.lines();
    if !lines.next()?.trim().starts_with("HTTP/1.1 200") {
        return None;
    }
    Some(lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).collect())
}

fn xml_text(xml: &str, tag: &str) -> Option<String> {
    let start = xml.find(&format!("<{tag}>"))? + tag.len() + 2;
    let end = start + xml[start..].find("</")?;
    let text =
        xml[start..end].replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
    let text: String = text.trim().chars().filter(|c| !c.is_control()).take(120).collect();
    (!text.is_empty()).then_some(text)
}

pub fn apply_description(d: &mut SsdpDevice, xml: &str) {
    d.friendly_name = xml_text(xml, "friendlyName");
    d.manufacturer = xml_text(xml, "manufacturer");
    d.model = xml_text(xml, "modelName");
    d.device_type = xml_text(xml, "deviceType");
}

/// The location must point back at the device that sent it, so a hostile response cannot steer
/// BakuNet at another host.
fn location_target(location: &str, from: IpAddr) -> Option<(SocketAddr, String)> {
    let rest = location.strip_prefix("http://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let addr: SocketAddr = host.parse().ok().or_else(|| host.parse::<IpAddr>().ok().map(|ip| (ip, 80).into()))?;
    let clean = path.len() < 512 && path.bytes().all(|b| b.is_ascii_graphic());
    (addr.ip() == from && clean).then(|| (addr, format!("/{path}")))
}

async fn fetch_description(location: &str, from: IpAddr) -> Option<String> {
    let (addr, path) = location_target(location, from)?;
    let work = async {
        let mut s = TcpStream::connect(addr).await.ok()?;
        s.write_all(format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n").as_bytes()).await.ok()?;
        let mut body = Vec::new();
        s.take(MAX_DESCRIPTION).read_to_end(&mut body).await.ok()?;
        Some(String::from_utf8_lossy(&body).into_owned())
    };
    tokio::time::timeout(Duration::from_secs(3), work).await.ok()?
}

/// Search from one interface address and collect answers for `wait`.
pub async fn discover(local: Ipv4Addr, wait: Duration) -> Result<HashMap<IpAddr, SsdpDevice>> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_nonblocking(true)?;
    socket.bind(&SocketAddr::from((local, 0)).into())?;
    socket.set_multicast_if_v4(&local)?;
    socket.set_multicast_ttl_v4(2)?;
    let socket = UdpSocket::from_std(socket.into())?;
    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";
    for _ in 0..2 {
        socket.send_to(search.as_bytes(), GROUP).await.map_err(|e| NetError::Unreachable(format!("UPnP search failed: {e}")))?;
    }
    let mut found: HashMap<IpAddr, SsdpDevice> = HashMap::new();
    let mut buf = [0u8; 4096];
    let _ = tokio::time::timeout(wait, async {
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            let Some(h) = parse_response(&String::from_utf8_lossy(&buf[..n])) else { continue };
            if found.len() >= 1024 && !found.contains_key(&from.ip()) {
                continue;
            }
            let d = found.entry(from.ip()).or_default();
            d.server = d.server.take().or_else(|| h.get("server").cloned());
            // Prefer the root device's description over embedded services.
            if d.location.is_none() || h.get("st").is_some_and(|s| s == "upnp:rootdevice") {
                d.location = h.get("location").cloned().or(d.location.take());
            }
            if let Some(st) = h.get("st").filter(|s| !d.types.contains(s) && d.types.len() < 64) {
                d.types.push(st.clone());
            }
        }
    })
    .await;
    let locations: Vec<(IpAddr, String)> = found.iter().filter_map(|(ip, d)| d.location.clone().map(|l| (*ip, l))).collect();
    use futures::StreamExt;
    let docs: Vec<_> = futures::stream::iter(locations)
        .map(|(ip, l)| async move { (ip, fetch_description(&l, ip).await) })
        .buffer_unordered(8)
        .collect()
        .await;
    for (ip, xml) in docs {
        if let (Some(xml), Some(d)) = (xml, found.get_mut(&ip)) {
            apply_description(d, &xml);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_headers_and_description() {
        let h = parse_response(
            "HTTP/1.1 200 OK\r\nSERVER: Linux UPnP/1.0\r\nLocation: http://10.0.0.2:1400/d.xml\r\nST: upnp:rootdevice\r\n\r\n",
        )
        .unwrap();
        assert_eq!(h["location"], "http://10.0.0.2:1400/d.xml");
        assert!(parse_response("NOTIFY * HTTP/1.1\r\n\r\n").is_none());
        let mut d = SsdpDevice::default();
        apply_description(
            &mut d,
            "<root><device><friendlyName>Tom &amp; Co</friendlyName><manufacturer>ACME</manufacturer><modelName></modelName></device></root>",
        );
        assert_eq!(d.friendly_name.as_deref(), Some("Tom & Co"));
        assert_eq!(d.manufacturer.as_deref(), Some("ACME"));
        assert_eq!(d.model, None);
    }

    #[test]
    fn location_must_match_sender() {
        let from: IpAddr = "10.0.0.2".parse().unwrap();
        assert!(location_target("http://10.0.0.2:1400/d.xml", from).is_some());
        assert_eq!(location_target("http://10.0.0.2", from).unwrap().0.port(), 80);
        for bad in
            ["http://10.0.0.3/d.xml", "https://10.0.0.2/", "http://evil.example/", "http://10.0.0.2/a b\r\nX: y", "file:///etc/passwd"]
        {
            assert!(location_target(bad, from).is_none(), "{bad}");
        }
    }
}
