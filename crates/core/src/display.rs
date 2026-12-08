//! Pure display state reduction and EDID diagonal parsing.
//!
//! Mutter's `org.gnome.Mutter.DisplayConfig.GetCurrentState` supplies physical monitors (names
//! and modes) and active logical monitors (placement, scale, primary flag). Physical diagonals
//! come from the 128-byte EDID base block: first Detailed Timing Descriptor with non-zero mm
//! dimensions, falling back to Basic Display Parameters bytes 21–22 (cm).

use std::collections::{HashMap, HashSet};

/// Size of an EDID 1.3/1.4 base block in bytes.
pub const EDID_BASE_LEN: usize = 128;

const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
const MM_PER_INCH: f64 = 25.4;
const CM_PER_INCH: f64 = 2.54;

/// A monitor's active pixel mode from Mutter's `DisplayConfig`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
}

/// One physical monitor entry from `GetCurrentState`.
#[derive(Debug, Clone, PartialEq)]
pub struct RawMonitor {
    pub connector: String,
    /// Mutter's `display-name` property, if present.
    pub display_name: Option<String>,
    /// The mode marked `is-current = true`, if any.
    pub current_mode: Option<DisplayMode>,
}

/// One active logical monitor entry from `GetCurrentState`.
#[derive(Debug, Clone, PartialEq)]
pub struct LogicalMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub primary: bool,
    pub connectors: Vec<String>,
}

/// One active display ready to format in the Hub menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub connector: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
    pub scale: f64,
    pub diagonal_inches: Option<f64>,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
}

/// Computes the physical screen diagonal in inches from an EDID blob.
///
/// Validates the 8-byte EDID magic header and 128-byte base-block checksum. Prefers the first
/// Detailed Timing Descriptor (bytes 54..126) with non-zero width and height in millimetres,
/// then falls back to bytes 21–22 (centimetres) when both are non-zero. Returns `None` for
/// truncated, malformed, or aspect-ratio-only EDIDs.
pub fn edid_diagonal_inches(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < EDID_BASE_LEN || bytes[..8] != EDID_HEADER {
        return None;
    }
    let checksum = bytes[..EDID_BASE_LEN]
        .iter()
        .copied()
        .fold(0u8, u8::wrapping_add);
    if checksum != 0 {
        return None;
    }

    for slot in 0..4 {
        let off = 54 + slot * 18;
        let pixel_clock = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
        if pixel_clock == 0 {
            continue;
        }
        let width_mm = u16::from(bytes[off + 12]) | (u16::from(bytes[off + 14] >> 4) << 8);
        let height_mm = u16::from(bytes[off + 13]) | (u16::from(bytes[off + 14] & 0x0F) << 8);
        if width_mm > 0 && height_mm > 0 {
            return Some(f64::from(width_mm).hypot(f64::from(height_mm)) / MM_PER_INCH);
        }
    }

    let width_cm = bytes[21];
    let height_cm = bytes[22];
    if width_cm > 0 && height_cm > 0 {
        return Some(f64::from(width_cm).hypot(f64::from(height_cm)) / CM_PER_INCH);
    }
    None
}

/// Reduces Mutter's physical and logical monitors to active displays, ordered primary first,
/// then logical `(x, y)`, then connector name.
///
/// `diagonal` is called only for active monitors with a valid mode and scale, so callers avoid
/// reading EDID for disabled or disconnected outputs.
pub fn active_displays<F>(
    monitors: &[RawMonitor],
    logical: &[LogicalMonitor],
    mut diagonal: F,
) -> Vec<Display>
where
    F: FnMut(&str) -> Option<f64>,
{
    let mut by_connector: HashMap<&str, &RawMonitor> = HashMap::with_capacity(monitors.len());
    for monitor in monitors {
        by_connector
            .entry(monitor.connector.as_str())
            .or_insert(monitor);
    }
    let mut displays = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();

    for group in logical {
        if !group.scale.is_finite() || group.scale <= 0.0 {
            continue;
        }
        for connector in &group.connectors {
            if seen.contains(connector.as_str()) {
                continue;
            }
            let Some(&monitor) = by_connector.get(connector.as_str()) else {
                continue;
            };
            let Some(mode) = monitor.current_mode else {
                continue;
            };
            if mode.width == 0
                || mode.height == 0
                || !mode.refresh_hz.is_finite()
                || mode.refresh_hz <= 0.0
            {
                continue;
            }
            seen.insert(connector.as_str());
            let name = monitor
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .unwrap_or(&monitor.connector)
                .to_owned();
            let diagonal_inches =
                diagonal(&monitor.connector).filter(|inches| inches.is_finite() && *inches > 0.0);
            displays.push(Display {
                connector: monitor.connector.clone(),
                name,
                width: mode.width,
                height: mode.height,
                refresh_hz: mode.refresh_hz,
                scale: group.scale,
                diagonal_inches,
                primary: group.primary,
                x: group.x,
                y: group.y,
            });
        }
    }

    displays.sort_by(|a, b| {
        b.primary
            .cmp(&a.primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.connector.cmp(&b.connector))
    });
    displays
}
