//! Bluetooth as BlueZ describes it, reduced to what the tray and the panel show: whether the
//! radio is on, and the devices connected through a powered adapter with their battery level.
//! The daemon turns BlueZ's D-Bus property maps into `Adapter` and `Device`; this is pure.

use serde::{Deserialize, Serialize};

/// At or below this, a device's battery is drawn as low, as upstream's Bluetooth rows do.
pub const LOW_BATTERY_PERCENT: u8 = 20;

/// A themed icon for a device whose BlueZ `Icon` names nothing more specific.
const GENERIC_ICON: &str = "bluetooth-symbolic";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Power {
    /// BlueZ is not running, or it has no adapter.
    Unavailable,
    /// Every adapter is switched off.
    Off,
    On,
}

/// One `org.bluez.Adapter1` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub path: String,
    pub powered: bool,
}

/// One `org.bluez.Device1` object, with `org.bluez.Battery1`'s `Percentage` when it has one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    /// The object path of its adapter (`Device1.Adapter`).
    pub adapter: String,
    pub address: String,
    pub alias: Option<String>,
    pub name: Option<String>,
    /// BlueZ's freedesktop icon name, such as `input-mouse`.
    pub icon: Option<String>,
    pub connected: bool,
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectedDevice {
    /// Stable across reads, so it breaks ties between equal names.
    pub address: String,
    pub name: String,
    /// A themed symbolic icon name, from `device_icon`.
    pub icon: String,
    /// 0–100, `None` when BlueZ reports no battery for the device.
    pub battery_percent: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BluetoothState {
    pub power: Power,
    /// Connected through a powered adapter, by name (case-insensitive), then address.
    pub devices: Vec<ConnectedDevice>,
}

impl BluetoothState {
    pub fn unavailable() -> BluetoothState {
        BluetoothState {
            power: Power::Unavailable,
            devices: Vec::new(),
        }
    }

    /// A device counts only while connected through an adapter that is listed and powered: an
    /// adapter switched off can leave `Connected` set for a moment, and a device of an adapter
    /// that is gone is stale.
    pub fn from_objects(adapters: &[Adapter], devices: &[Device]) -> BluetoothState {
        let power = if adapters.is_empty() {
            Power::Unavailable
        } else if adapters.iter().any(|adapter| adapter.powered) {
            Power::On
        } else {
            Power::Off
        };
        let mut connected: Vec<ConnectedDevice> = devices
            .iter()
            .filter(|device| {
                device.connected
                    && adapters
                        .iter()
                        .any(|adapter| adapter.powered && adapter.path == device.adapter)
            })
            .map(|device| ConnectedDevice {
                address: device.address.clone(),
                name: display_name(device),
                icon: device_icon(device.icon.as_deref()).to_owned(),
                battery_percent: device.battery_percent.map(|percent| percent.min(100)),
            })
            .collect();
        connected.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.address.cmp(&b.address))
        });
        BluetoothState {
            power,
            devices: connected,
        }
    }
}

/// The alias the user gave it, else the name it announced, else its address.
fn display_name(device: &Device) -> String {
    [device.alias.as_deref(), device.name.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|name| !name.is_empty())
        .map_or_else(|| device.address.clone(), str::to_owned)
}

/// A themed symbolic icon for BlueZ's `Icon`. Every name was found in Yaru on 2026-12-07.
pub fn device_icon(bluez_icon: Option<&str>) -> &'static str {
    match bluez_icon {
        Some("input-mouse") => "input-mouse-symbolic",
        Some("input-keyboard") => "input-keyboard-symbolic",
        Some("input-gaming") => "input-gaming-symbolic",
        Some("audio-headset") => "audio-headset-symbolic",
        Some("audio-headphones") => "audio-headphones-symbolic",
        // BlueZ names speakers after the sound card class.
        Some("audio-card") => "audio-speakers-symbolic",
        Some("phone") => "phone-symbolic",
        _ => GENERIC_ICON,
    }
}
