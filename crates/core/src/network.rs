//! The interface the default route leaves by: `/proc/net/route` text in, an interface name out.

use core::net::IpAddr;
use std::fmt;

use serde::{Deserialize, Serialize};

/// IFNAMSIZ is 16, including the terminating NUL.
const MAX_INTERFACE_NAME: usize = 15;
/// `RTF_UP` in `<linux/route.h>`.
const RTF_UP: u32 = 0x1;

/// A line of `/proc/net/route` that does not parse, 1-based, counting the header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouteError {
    pub line: usize,
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "proc/net/route line {} is malformed", self.line)
    }
}

impl std::error::Error for RouteError {}

/// Whether `name` can be an interface name and is safe to join onto `/sys/class/net/`. This is
/// the kernel's `dev_valid_name`, narrowed to ASCII.
pub fn is_interface_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_INTERFACE_NAME
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'/' && byte != b':')
}

/// The interface of the up IPv4 default route with the lowest metric, and the first such line
/// on a tie. `Ok(None)` when there is none. The first line is the header and is skipped.
///
/// A line that does not parse, or names an impossible interface, is an error rather than
/// skipped: skipping it could hide the real default route behind a worse one. IPv6 default
/// routes live in `/proc/net/ipv6_route`, so a machine with only those reads as having none.
pub fn default_route_interface(route: &str) -> Result<Option<String>, RouteError> {
    let mut best: Option<(&str, u32)> = None;
    for (index, line) in route.lines().enumerate().skip(1) {
        let error = RouteError { line: index + 1 };
        let fields: Vec<&str> = line.split_ascii_whitespace().collect();
        let [interface, destination, _, flags, _, _, metric, mask, ..] = fields.as_slice() else {
            return Err(error);
        };
        let hex = |field: &str| u32::from_str_radix(field, 16).map_err(|_| error);
        let (destination, flags, mask) = (hex(destination)?, hex(flags)?, hex(mask)?);
        let metric: u32 = metric.parse().map_err(|_| error)?;
        if !is_interface_name(interface) {
            return Err(error);
        }
        let is_default = destination == 0 && mask == 0 && flags & RTF_UP != 0;
        if is_default && best.is_none_or(|(_, lowest)| metric < lowest) {
            best = Some((*interface, metric));
        }
    }
    Ok(best.map(|(interface, _)| interface.to_owned()))
}

const MAX_PUBLIC_IP_BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Ethernet,
    Wifi,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiBand {
    Ghz24,
    Ghz5,
    Ghz6,
}

/// Maps a Wi-Fi center frequency in MHz to its band and IEEE 802.11 channel number.
pub fn wifi_band_and_channel(freq_mhz: u32) -> Option<(WifiBand, u16)> {
    if freq_mhz == 2484 {
        return Some((WifiBand::Ghz24, 14));
    }
    if (2412..=2472).contains(&freq_mhz) && (freq_mhz - 2407) % 5 == 0 {
        return Some((WifiBand::Ghz24, u16::try_from((freq_mhz - 2407) / 5).ok()?));
    }
    if (5180..=5885).contains(&freq_mhz) && (freq_mhz - 5000) % 5 == 0 {
        return Some((WifiBand::Ghz5, u16::try_from((freq_mhz - 5000) / 5).ok()?));
    }
    if (5955..=7115).contains(&freq_mhz) && (freq_mhz - 5950) % 5 == 0 {
        return Some((WifiBand::Ghz6, u16::try_from((freq_mhz - 5950) / 5).ok()?));
    }
    None
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WifiInfo {
    pub ssid: String,
    pub signal_percent: Option<u8>,
    pub signal_dbm: Option<i32>,
    pub frequency_mhz: Option<u32>,
    pub band: Option<WifiBand>,
    pub channel: Option<u16>,
    pub bitrate_mbps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub interface: String,
    pub kind: ConnectionKind,
    pub mac: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    pub wifi: Option<WifiInfo>,
}

/// Raw Wi-Fi fields extracted from NetworkManager D-Bus properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmWifiRaw {
    pub ssid: Vec<u8>,
    pub frequency_mhz: Option<u32>,
    pub strength_percent: Option<u8>,
    pub bitrate_kbps: Option<u32>,
}

/// Raw active-connection fields extracted from NetworkManager D-Bus properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmRaw {
    pub interface: String,
    /// `org.freedesktop.NetworkManager.Device.DeviceType` (1 = Ethernet, 2 = Wi-Fi).
    pub device_type: u32,
    pub hw_address: Option<String>,
    pub ipv4_addresses: Vec<String>,
    pub ipv4_gateway: Option<String>,
    pub ipv4_dns: Vec<String>,
    pub ipv6_addresses: Vec<String>,
    pub ipv6_gateway: Option<String>,
    pub ipv6_dns: Vec<String>,
    pub wifi: Option<NmWifiRaw>,
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl NetworkInfo {
    pub fn from_nm(raw: &NmRaw) -> Option<NetworkInfo> {
        if !is_interface_name(&raw.interface) {
            return None;
        }
        let kind = match raw.device_type {
            1 => ConnectionKind::Ethernet,
            2 => ConnectionKind::Wifi,
            _ => ConnectionKind::Other,
        };
        let mac = non_empty(raw.hw_address.as_deref());
        let ipv4 = raw
            .ipv4_addresses
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .map(str::to_owned);
        // Prefer a global or ULA IPv6 address over link-local (`fe80:`).
        let ipv6 = raw
            .ipv6_addresses
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty() && !s.to_ascii_lowercase().starts_with("fe80:"))
            .or_else(|| {
                raw.ipv6_addresses
                    .iter()
                    .map(|s| s.trim())
                    .find(|s| !s.is_empty())
            })
            .map(str::to_owned);
        let gateway = non_empty(raw.ipv4_gateway.as_deref())
            .or_else(|| non_empty(raw.ipv6_gateway.as_deref()));
        let mut dns = Vec::new();
        for addr in raw.ipv4_dns.iter().chain(&raw.ipv6_dns) {
            let trimmed = addr.trim();
            if !trimmed.is_empty() && !dns.iter().any(|existing| existing == trimmed) {
                dns.push(trimmed.to_owned());
            }
        }
        let wifi = raw.wifi.as_ref().map(|w| {
            let (band, channel) = w
                .frequency_mhz
                .and_then(wifi_band_and_channel)
                .map_or((None, None), |(b, c)| (Some(b), Some(c)));
            let bitrate_mbps = w.bitrate_kbps.filter(|&k| k > 0).map(|k| k as f64 / 1000.0);
            WifiInfo {
                ssid: String::from_utf8_lossy(&w.ssid).into_owned(),
                signal_percent: w.strength_percent,
                signal_dbm: None,
                frequency_mhz: w.frequency_mhz.filter(|&f| f > 0),
                band,
                channel,
                bitrate_mbps,
            }
        });
        Some(NetworkInfo {
            interface: raw.interface.clone(),
            kind,
            mac,
            ipv4,
            ipv6,
            gateway,
            dns,
            wifi,
        })
    }
}

/// Extracts the signal level in dBm for `interface` from `/proc/net/wireless`.
pub fn parse_proc_net_wireless(text: &str, interface: &str) -> Option<i32> {
    for line in text.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        if iface.trim() != interface {
            continue;
        }
        // Columns after `:`: status, link, level, noise...
        let level = rest.split_whitespace().nth(2)?;
        return level.trim_end_matches('.').parse::<i32>().ok();
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PingStats {
    pub mean_ms: f64,
    pub jitter_ms: f64,
}

/// Computes mean latency and mean absolute consecutive difference (jitter) in milliseconds.
/// Returns `None` on empty input or any non-finite/negative sample.
pub fn ping_stats(samples_ms: &[f64]) -> Option<PingStats> {
    if samples_ms.is_empty() || samples_ms.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return None;
    }
    let mean_ms = samples_ms.iter().sum::<f64>() / samples_ms.len() as f64;
    let jitter_ms = if samples_ms.len() < 2 {
        0.0
    } else {
        let diffs: f64 = samples_ms.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
        diffs / (samples_ms.len() - 1) as f64
    };
    Some(PingStats { mean_ms, jitter_ms })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicIp {
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub country_code: Option<String>,
}

/// Validates a plain-text public IP reply (trimmed, `<= 64` bytes, parses as `IpAddr`).
pub fn parse_public_ip_reply(text: &str) -> Option<String> {
    if text.len() > MAX_PUBLIC_IP_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let addr: IpAddr = trimmed.parse().ok()?;
    Some(addr.to_string())
}

/// Validates a 2-letter ISO 3166-1 alpha-2 country code reply (e.g., from `ipinfo.io/country`).
pub fn parse_country_code(text: &str) -> Option<String> {
    if text.len() > MAX_PUBLIC_IP_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}
