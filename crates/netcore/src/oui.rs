//! MAC address parsing and vendor lookup against the bundled IEEE registry extract.

use std::sync::LazyLock;

static TABLE: &str = include_str!("../data/oui.tsv");
static INDEX: LazyLock<Vec<(&str, &str)>> = LazyLock::new(|| TABLE.lines().filter_map(|l| l.split_once('\t')).collect());

/// Normalise to `aa:bb:cc:dd:ee:ff`. Accepts `:`, `-` and `.` separators and macOS's dropped zeros.
pub fn normalize_mac(input: &str) -> Option<String> {
    let s = input.trim();
    let hex: String = if s.contains([':', '-']) {
        let parts: Vec<&str> = s.split([':', '-']).collect();
        if parts.len() != 6 || parts.iter().any(|p| p.is_empty() || p.len() > 2) {
            return None;
        }
        parts.iter().map(|p| format!("{p:0>2}")).collect()
    } else {
        s.replace('.', "")
    };
    if hex.len() != 12 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = hex.to_ascii_lowercase();
    // macOS 27 and later hands apps 02:00:00:00:00:00 in place of real hardware addresses.
    if ["000000000000", "ffffffffffff", "020000000000"].contains(&hex.as_str()) {
        return None;
    }
    Some((0..6).map(|i| &hex[i * 2..i * 2 + 2]).collect::<Vec<_>>().join(":"))
}

/// Locally administered addresses are not assigned by a manufacturer. Phones and laptops use them
/// for privacy, so they may change between networks or over time.
pub fn is_randomized(mac: &str) -> bool {
    u8::from_str_radix(mac.get(..2).unwrap_or(""), 16).is_ok_and(|b| b & 0b10 != 0 && b & 1 == 0)
}

/// Vendor for a normalised MAC, preferring the longest registered prefix (36, 28, then 24 bits).
pub fn vendor(mac: &str) -> Option<&'static str> {
    if is_randomized(mac) {
        return None;
    }
    let hex: String = mac.chars().filter(|c| *c != ':').collect::<String>().to_ascii_uppercase();
    [9, 7, 6].iter().find_map(|n| {
        let prefix = hex.get(..*n)?;
        INDEX.binary_search_by(|(k, _)| (*k).cmp(prefix)).ok().map(|i| INDEX[i].1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_common_formats() {
        for s in ["0:1b:63:84:45:e6", "00-1B-63-84-45-E6", "001b.6384.45e6", "001B638445E6"] {
            assert_eq!(normalize_mac(s).as_deref(), Some("00:1b:63:84:45:e6"), "{s}");
        }
        for s in ["", "00:1b:63", "zz:1b:63:84:45:e6", "ff:ff:ff:ff:ff:ff", "00:00:00:00:00:00", "2:0:0:0:0:0", "001:b:63:84:45:e6"] {
            assert!(normalize_mac(s).is_none(), "{s}");
        }
    }

    #[test]
    fn table_is_sorted_and_finds_vendors() {
        assert!(INDEX.len() > 30_000);
        assert!(INDEX.windows(2).all(|w| w[0].0 < w[1].0));
        assert_eq!(vendor("00:1b:63:84:45:e6"), Some("Apple, Inc."));
        assert!(vendor("b8:27:eb:00:00:01").unwrap().contains("Raspberry Pi"));
    }

    #[test]
    fn randomised_addresses_have_no_vendor() {
        assert!(is_randomized("96:75:70:80:b9:f1"));
        assert!(!is_randomized("00:1b:63:84:45:e6"));
        assert_eq!(vendor("96:75:70:80:b9:f1"), None);
    }
}
