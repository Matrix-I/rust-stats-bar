//! Intel `i915` DRM fdinfo parsing, PCI device name lookup, and engine utilisation math.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One DRM client parsed from `/proc/<pid>/fdinfo/<fd>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FdInfoClient {
    pub client_id: u64,
    pub render_ns: u64,
    pub video_ns: u64,
    pub copy_ns: u64,
    /// `drm-total-system0` in bytes.
    pub memory_bytes: u64,
}

/// GPU engine utilisation over one sampling interval, each clamped to `0.0..=100.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineUsage {
    pub render_percent: f64,
    pub video_percent: f64,
    pub copy_percent: f64,
}

impl EngineUsage {
    /// Engine utilisation across all clients present in both `previous` and `current`.
    ///
    /// Duplicate entries sharing a `client_id` are counted once (keeping the first seen).
    /// Exited clients and newly appeared clients contribute 0 for the interval, and a counter
    /// that went backwards saturates at 0. Returns `None` when `elapsed_nanos == 0`.
    pub fn between(
        previous: &[FdInfoClient],
        current: &[FdInfoClient],
        elapsed_nanos: u64,
    ) -> Option<EngineUsage> {
        if elapsed_nanos == 0 {
            return None;
        }
        let prev = dedup(previous);
        let curr = dedup(current);
        let mut render_delta = 0u64;
        let mut video_delta = 0u64;
        let mut copy_delta = 0u64;

        for (id, cur) in &curr {
            let Some(old) = prev.get(id) else {
                continue;
            };
            render_delta = render_delta.saturating_add(cur.render_ns.saturating_sub(old.render_ns));
            video_delta = video_delta.saturating_add(cur.video_ns.saturating_sub(old.video_ns));
            copy_delta = copy_delta.saturating_add(cur.copy_ns.saturating_sub(old.copy_ns));
        }

        let elapsed = elapsed_nanos as f64;
        Some(EngineUsage {
            render_percent: (render_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
            video_percent: (video_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
            copy_percent: (copy_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
        })
    }

    /// Peak utilisation across the three tracked engines.
    pub fn max_percent(&self) -> f64 {
        self.render_percent
            .max(self.video_percent)
            .max(self.copy_percent)
    }
}

/// Sum of `drm-total-system0` across unique `drm-client-id`s.
pub fn total_memory_bytes(clients: &[FdInfoClient]) -> u64 {
    dedup(clients)
        .values()
        .fold(0u64, |acc, client| acc.saturating_add(client.memory_bytes))
}

fn dedup(clients: &[FdInfoClient]) -> HashMap<u64, FdInfoClient> {
    let mut map = HashMap::with_capacity(clients.len());
    for &client in clients {
        map.entry(client.client_id).or_insert(client);
    }
    map
}

/// Parses one `/proc/<pid>/fdinfo/<fd>` file. Returns `None` if it is not a DRM descriptor.
pub fn parse_fdinfo(text: &str) -> Option<FdInfoClient> {
    let mut has_driver = false;
    let mut client_id = None;
    let mut render_ns = 0u64;
    let mut video_ns = 0u64;
    let mut copy_ns = 0u64;
    let mut memory_bytes = 0u64;

    for line in text.lines() {
        let Some((key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let value = raw_value.trim();
        match key.trim() {
            "drm-driver" => has_driver = !value.is_empty(),
            "drm-client-id" => client_id = value.parse::<u64>().ok(),
            "drm-engine-render" => {
                if let Some(ns) = parse_nanos(value) {
                    render_ns = ns;
                }
            }
            "drm-engine-video" => {
                if let Some(ns) = parse_nanos(value) {
                    video_ns = ns;
                }
            }
            "drm-engine-copy" => {
                if let Some(ns) = parse_nanos(value) {
                    copy_ns = ns;
                }
            }
            "drm-total-system0" => {
                if let Some(bytes) = parse_memory_bytes(value) {
                    memory_bytes = bytes;
                }
            }
            _ => {}
        }
    }

    if !has_driver {
        return None;
    }
    Some(FdInfoClient {
        client_id: client_id?,
        render_ns,
        video_ns,
        copy_ns,
        memory_bytes,
    })
}

fn parse_nanos(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number = parts.next()?.parse::<u64>().ok()?;
    match parts.next() {
        Some("ns") | None => Some(number),
        Some(_) => None,
    }
}

fn parse_memory_bytes(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number = parts.next()?.parse::<u64>().ok()?;
    let scale = match parts.next() {
        None | Some("B") => 1u64,
        Some("KiB") => 1024,
        Some("MiB") => 1024 * 1024,
        Some("GiB") => 1024 * 1024 * 1024,
        Some(_) => return None,
    };
    Some(number.saturating_mul(scale))
}

/// Parses a hex PCI vendor or device ID from sysfs (e.g. `0x8086`).
pub fn parse_pci_id_hex(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u16::from_str_radix(hex, 16).ok()
}

/// Result of feeding one line of `pci.ids` into [`PciIdsLookup`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PciLookupStep {
    /// Keep feeding lines.
    Continue,
    /// Matching device name found.
    Found(String),
    /// Search terminated without a match (passed the vendor block or reached `C ` classes).
    Done,
}

/// Incremental line-by-line state machine for looking up a device name in `pci.ids`.
#[derive(Debug, Clone)]
pub struct PciIdsLookup {
    vendor_id: u16,
    device_id: u16,
    in_vendor: bool,
}

impl PciIdsLookup {
    pub fn new(vendor_id: u16, device_id: u16) -> Self {
        Self {
            vendor_id,
            device_id,
            in_vendor: false,
        }
    }

    pub fn step(&mut self, line: &str) -> PciLookupStep {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with('#') {
            return PciLookupStep::Continue;
        }
        if !line.starts_with('\t') {
            if line.starts_with("C ") {
                return PciLookupStep::Done;
            }
            let Some(id_str) = line.split_whitespace().next() else {
                return PciLookupStep::Continue;
            };
            if id_str.len() == 4 {
                if let Ok(vendor) = u16::from_str_radix(id_str, 16) {
                    if self.in_vendor {
                        return PciLookupStep::Done;
                    }
                    self.in_vendor = vendor == self.vendor_id;
                }
            }
            return PciLookupStep::Continue;
        }
        if self.in_vendor && !line.starts_with("\t\t") {
            let rest = &line[1..];
            let Some((id_str, name)) = rest.split_once(' ') else {
                return PciLookupStep::Continue;
            };
            if id_str.len() == 4 {
                if let Ok(device) = u16::from_str_radix(id_str, 16) {
                    if device == self.device_id {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() {
                            return PciLookupStep::Found(trimmed.to_owned());
                        }
                    }
                }
            }
        }
        PciLookupStep::Continue
    }
}

/// Looks up a PCI device name in the text of `/usr/share/misc/pci.ids`.
pub fn lookup_pci_device(pci_ids: &str, vendor_id: u16, device_id: u16) -> Option<String> {
    let mut lookup = PciIdsLookup::new(vendor_id, device_id);
    for line in pci_ids.lines() {
        match lookup.step(line) {
            PciLookupStep::Continue => {}
            PciLookupStep::Found(name) => return Some(name),
            PciLookupStep::Done => return None,
        }
    }
    None
}

/// Fallback model label when `/usr/share/misc/pci.ids` is missing or lacks the device.
pub fn format_pci_fallback(vendor_id: u16, device_id: u16) -> String {
    format!("{vendor_id:04x}:{device_id:04x}")
}
