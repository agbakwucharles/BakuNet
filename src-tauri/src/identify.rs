//! Device classification. Every result carries its certainty and the evidence behind it, so the UI
//! never shows a guess as a fact.

use crate::models::Certainty::{self, Confirmed, Inferred, Reported};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hints {
    pub is_self: bool,
    pub is_gateway: bool,
    pub hostname: Option<String>,
    pub vendor: Option<String>,
    /// Model identifier the device publishes over mDNS or UPnP.
    pub model: Option<String>,
    /// `_ssh._tcp` style service types.
    pub mdns: Vec<String>,
    pub upnp_type: Option<String>,
    pub upnp_server: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub value: &'static str,
    pub certainty: Certainty,
    pub evidence: String,
}

fn v(value: &'static str, certainty: Certainty, evidence: impl Into<String>) -> Option<Verdict> {
    Some(Verdict { value, certainty, evidence: evidence.into() })
}

pub fn category(h: &Hints) -> Option<Verdict> {
    if h.is_self {
        return v("computer", Confirmed, "This computer");
    }
    if h.is_gateway {
        return v("router", Confirmed, "This computer's default route points here");
    }
    let has = |t: &str| h.mdns.iter().any(|m| m == t);
    if let Some(m) = &h.model {
        let said = format!("The device reports its model as {m}");
        let l = m.to_ascii_lowercase();
        let any = |p: &[&str]| p.iter().any(|p| l.starts_with(p));
        if any(&["macbook", "imac", "macmini", "macpro", "macstudio"])
            || (l.starts_with("mac") && l[3..].starts_with(|c: char| c.is_ascii_digit()))
        {
            return v("computer", Reported, said);
        }
        if any(&["iphone", "ipad", "ipod"]) {
            return v("mobile", Reported, said);
        }
        if any(&["appletv"]) {
            return v("tv", Reported, said);
        }
        if any(&["audioaccessory", "homepod"]) {
            return v("iot", Reported, said);
        }
    }
    if has("_ipp._tcp") || has("_ipps._tcp") || has("_printer._tcp") || has("_pdl-datastream._tcp") {
        return v("printer", Reported, "The device advertises a printing service");
    }
    if let Some(t) = &h.upnp_type {
        let said = format!("The device describes itself as {t}");
        for (needle, cat) in [("InternetGatewayDevice", "router"), ("WLANAccessPointDevice", "access_point"), (":Printer:", "printer")] {
            if t.contains(needle) {
                return v(cat, Reported, said);
            }
        }
        if t.contains("MediaRenderer") || t.contains(":tvdevice:") || t.contains("dial-multiscreen") {
            return v("tv", Inferred, format!("{said}, which is typical of TVs and media players"));
        }
    }
    if has("_hap._tcp") || has("_matter._tcp") || has("_esphomelib._tcp") {
        return v("iot", Reported, "The device advertises a smart home service");
    }
    if has("_viziocast._tcp") || has("_googlecast._tcp") || has("_amzn-wplay._tcp") {
        return v("tv", Inferred, "Advertises a casting service, which is typical of TVs and media players");
    }
    if has("_sonos._tcp") || has("_spotify-connect._tcp") {
        return v("iot", Inferred, "Advertises an audio streaming service");
    }
    if let Some(name) = &h.hostname {
        let l = name.to_ascii_lowercase();
        let any = |p: &[&str]| p.iter().any(|p| l.contains(p));
        let why = format!("Judging by the host name {name}");
        if any(&["iphone", "ipad", "android", "galaxy", "pixel-", "oneplus"]) {
            return v("mobile", Inferred, why);
        }
        if any(&["macbook", "imac", "mac-mini", "laptop", "desktop-", "thinkpad"]) {
            return v("computer", Inferred, why);
        }
        if any(&["printer"]) {
            return v("printer", Inferred, why);
        }
        if any(&["appletv", "apple-tv", "chromecast", "roku", "firetv", "bravia"]) {
            return v("tv", Inferred, why);
        }
    }
    if let Some(vendor) = &h.vendor {
        let l = vendor.to_ascii_lowercase();
        let any = |p: &[&str]| p.iter().any(|p| l.contains(p));
        let why = format!("Judging by the manufacturer {vendor}");
        if any(&["vmware", "qemu", "xensource", "parallels", "pcs systemtechnik", "proxmox"]) {
            return v("vm", Inferred, why);
        }
        if any(&["espressif", "tuya", "sonos", "philips lighting", "signify", "ring llc", "nest labs", "shelly", "ecobee", "wyze", "itead"])
        {
            return v("iot", Inferred, why);
        }
        if any(&["roku", "vizio"]) {
            return v("tv", Inferred, why);
        }
    }
    if has("_workstation._tcp") || has("_smb._tcp") || has("_rdlink._tcp") {
        return v("computer", Inferred, "Advertises file sharing or workstation services");
    }
    None
}

pub fn os(h: &Hints, self_os: &'static str) -> Option<Verdict> {
    if h.is_self {
        return v(self_os, Confirmed, "This computer");
    }
    if let Some(m) = &h.model {
        let l = m.to_ascii_lowercase();
        let why = format!("Follows from the reported model {m}");
        let mac = l.starts_with("mac") && !l.starts_with("machine");
        for (hit, os) in [
            (mac || l.starts_with("imac"), "macOS"),
            (l.starts_with("iphone"), "iOS"),
            (l.starts_with("ipad"), "iPadOS"),
            (l.starts_with("appletv"), "tvOS"),
        ] {
            if hit {
                return v(os, Inferred, why);
            }
        }
    }
    if let Some(s) = &h.upnp_server {
        let l = s.to_ascii_lowercase();
        if l.contains("linux") {
            return v("Linux", Reported, format!("UPnP server string: {s}"));
        }
        if l.contains("windows") {
            return v("Windows", Reported, format!("UPnP server string: {s}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn certainty_matches_the_evidence() {
        let cat = |h: Hints| category(&h).map(|v| (v.value, v.certainty));
        let d = Hints::default;
        assert_eq!(cat(Hints { is_gateway: true, vendor: Some("Espressif".into()), ..d() }), Some(("router", Confirmed)));
        assert_eq!(cat(Hints { model: Some("Mac14,2".into()), ..d() }), Some(("computer", Reported)));
        assert_eq!(cat(Hints { model: Some("iPad13,1".into()), ..d() }), Some(("mobile", Reported)));
        assert_eq!(cat(Hints { mdns: vec!["_ipp._tcp".into()], ..d() }), Some(("printer", Reported)));
        assert_eq!(cat(Hints { mdns: vec!["_googlecast._tcp".into()], ..d() }), Some(("tv", Inferred)));
        assert_eq!(cat(Hints { hostname: Some("Janes-iPhone".into()), ..d() }), Some(("mobile", Inferred)));
        assert_eq!(cat(Hints { vendor: Some("VMware, Inc.".into()), ..d() }), Some(("vm", Inferred)));
        // A network equipment vendor makes routers, switches and access points: no guess.
        assert_eq!(cat(Hints { vendor: Some("Ubiquiti Inc".into()), ..d() }), None);
        assert_eq!(cat(d()), None);
        assert_eq!(cat(Hints { model: Some("Mac".into()), ..d() }), None);
    }

    #[test]
    fn os_is_only_claimed_with_evidence() {
        let get = |h: Hints| os(&h, "Linux").map(|v| (v.value, v.certainty));
        assert_eq!(get(Hints { model: Some("Mac14,2".into()), ..Default::default() }), Some(("macOS", Inferred)));
        assert_eq!(get(Hints { upnp_server: Some("Linux/5.15 UPnP/1.0".into()), ..Default::default() }), Some(("Linux", Reported)));
        assert_eq!(get(Hints { vendor: Some("Apple, Inc.".into()), ..Default::default() }), None);
        assert_eq!(get(Hints { is_self: true, ..Default::default() }), Some(("Linux", Confirmed)));
    }
}
