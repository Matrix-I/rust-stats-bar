//! Bluetooth from BlueZ on the system bus. BlueZ publishes its adapters, devices and batteries
//! through `org.freedesktop.DBus.ObjectManager` at `/`, so one `GetManagedObjects` call reads
//! them all. Signals only say that something changed: an object added or removed, a property of
//! an adapter, device or battery, or BlueZ starting or stopping. Each burst of them is answered
//! with one fresh read, so no state is ever patched from a signal body.
//!
//! The streams live on the daemon's system connection, whose executor the main loop ticks. Each
//! stream is drained on that executor into a 1-slot coalescing channel so an unpolled watch never
//! fills a stream queue and stalls zbus's shared socket reader; dropping the watch cancels the
//! drainers and removes its match rules from the bus.

use std::collections::HashMap;
use std::io;
use std::time::Duration;

use async_io::Timer;
use futures_lite::{StreamExt, future};
use statsbar_core::bluetooth::{Adapter, BluetoothState, Device};
use zbus::fdo::{ManagedObjects, ObjectManagerProxy};
use zbus::message::Type;
use zbus::names::OwnedInterfaceName;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedValue};
use zbus::{MatchRule, Message, MessageStream};

pub const DESTINATION: &str = "org.bluez";
const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
const DEVICE_IFACE: &str = "org.bluez.Device1";
const BATTERY_IFACE: &str = "org.bluez.Battery1";
const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
const BUS_NAME: &str = "org.freedesktop.DBus";
/// A BlueZ that does not answer within this reads as unavailable, as NetworkManager's reads do.
pub const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// Signals queued per rule before the executor's drainer task pulls them into the 1-slot
/// coalescing channel.
const MAX_QUEUED: usize = 64;
/// BlueZ discovery broadcasts these on `org.bluez.Device1` for every nearby beacon. None of them
/// affects the connected device list or battery levels.
const ADVERTISING_KEYS: &[&str] = &[
    "RSSI",
    "TxPower",
    "ManufacturerData",
    "ServiceData",
    "AdvertisingFlags",
    "AdvertisingData",
];

type Properties = HashMap<String, OwnedValue>;

/// Whether a signal from the BlueZ watch should trigger a fresh read. Drops a `Device1`
/// `PropertiesChanged` whose changed keys are all in `ADVERTISING_KEYS` and that has no
/// invalidated keys; every other signal (including one whose body cannot be parsed) counts as
/// relevant.
pub fn is_relevant(message: &Message) -> bool {
    let header = message.header();
    if header.interface().map(|iface| iface.as_str()) != Some(PROPERTIES_IFACE)
        || header.member().map(|member| member.as_str()) != Some("PropertiesChanged")
    {
        return true;
    }
    let Ok((iface, changed, invalidated)) = message
        .body()
        .deserialize::<(String, Properties, Vec<String>)>()
    else {
        return true;
    };
    if iface != DEVICE_IFACE || !invalidated.is_empty() {
        return true;
    }
    changed
        .keys()
        .any(|key| !ADVERTISING_KEYS.contains(&key.as_str()))
}

/// The six subscriptions. `arg0` keeps out the GATT characteristics' `PropertiesChanged`, which a
/// device can send far more often than anything shown here changes.
pub fn rules(destination: &'static str) -> zbus::Result<Vec<MatchRule<'static>>> {
    let mut rules = Vec::with_capacity(6);
    for member in ["InterfacesAdded", "InterfacesRemoved"] {
        rules.push(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(destination)?
                .interface(OBJECT_MANAGER_IFACE)?
                .member(member)?
                .build(),
        );
    }
    for interface in [ADAPTER_IFACE, DEVICE_IFACE, BATTERY_IFACE] {
        rules.push(
            MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(destination)?
                .interface(PROPERTIES_IFACE)?
                .member("PropertiesChanged")?
                .arg(0, interface)?
                .build(),
        );
    }
    rules.push(
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BUS_NAME)?
            .interface(BUS_NAME)?
            .member("NameOwnerChanged")?
            .arg(0, destination)?
            .build(),
    );
    Ok(rules)
}

fn interface<'a>(
    interfaces: &'a HashMap<OwnedInterfaceName, Properties>,
    name: &str,
) -> Option<&'a Properties> {
    interfaces
        .iter()
        .find(|(interface, _)| interface.as_str() == name)
        .map(|(_, properties)| properties)
}

fn flag(properties: &Properties, key: &str) -> bool {
    properties
        .get(key)
        .and_then(|value| bool::try_from(value).ok())
        .unwrap_or(false)
}

fn text(properties: &Properties, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(|value| <&str>::try_from(value).ok())
        .map(str::to_owned)
}

fn object_path(properties: &Properties, key: &str) -> Option<String> {
    properties
        .get(key)
        .and_then(|value| <&ObjectPath<'_>>::try_from(value).ok())
        .map(|path| path.as_str().to_owned())
}

/// The adapters and devices among BlueZ's objects, by path and by address. A property of the
/// wrong type reads as absent; a device without an address or an adapter is skipped, since it
/// can be neither named nor placed.
pub fn parse_objects(objects: &ManagedObjects) -> (Vec<Adapter>, Vec<Device>) {
    let mut adapters = Vec::new();
    let mut devices = Vec::new();
    for (path, interfaces) in objects {
        if let Some(properties) = interface(interfaces, ADAPTER_IFACE) {
            adapters.push(Adapter {
                path: path.as_str().to_owned(),
                powered: flag(properties, "Powered"),
            });
        }
        let Some(properties) = interface(interfaces, DEVICE_IFACE) else {
            continue;
        };
        let (Some(address), Some(adapter)) = (
            text(properties, "Address"),
            object_path(properties, "Adapter"),
        ) else {
            continue;
        };
        devices.push(Device {
            adapter,
            address,
            alias: text(properties, "Alias"),
            name: text(properties, "Name"),
            icon: text(properties, "Icon"),
            connected: flag(properties, "Connected"),
            battery_percent: interface(interfaces, BATTERY_IFACE)
                .and_then(|battery| battery.get("Percentage"))
                .and_then(|value| u8::try_from(value).ok()),
        });
    }
    adapters.sort_by(|a, b| a.path.cmp(&b.path));
    devices.sort_by(|a, b| a.address.cmp(&b.address));
    (adapters, devices)
}

/// A subscription to BlueZ's changes. Dropping it cancels its drainers and removes its match rules
/// from the bus.
pub struct BluetoothWatch {
    destination: &'static str,
    changes: async_channel::Receiver<()>,
    _drainers: Vec<zbus::Task<()>>,
}

impl BluetoothWatch {
    pub async fn start(connection: &zbus::Connection) -> zbus::Result<BluetoothWatch> {
        BluetoothWatch::start_at(connection, DESTINATION).await
    }

    /// Subscribes before any read, so a change between the two is not lost. Succeeds while
    /// BlueZ is absent: `read` then fails, and BlueZ appearing later is a change.
    pub async fn start_at(
        connection: &zbus::Connection,
        destination: &'static str,
    ) -> zbus::Result<BluetoothWatch> {
        let (tx, rx) = async_channel::bounded::<()>(1);
        let rules = rules(destination)?;
        let mut drainers = Vec::with_capacity(rules.len());
        for rule in rules {
            let mut stream =
                MessageStream::for_match_rule(rule, connection, Some(MAX_QUEUED)).await?;
            let tx = tx.clone();
            drainers.push(connection.executor().spawn(
                async move {
                    while let Some(item) = stream.next().await {
                        let relevant = match item {
                            Ok(message) => is_relevant(&message),
                            Err(_) => true,
                        };
                        if relevant
                            && matches!(
                                tx.try_send(()),
                                Err(async_channel::TrySendError::Closed(()))
                            )
                        {
                            break;
                        }
                    }
                },
                "statsbar-bluez-drain",
            ));
        }
        Ok(BluetoothWatch {
            destination,
            changes: rx,
            _drainers: drainers,
        })
    }

    /// Waits for a relevant change (advertising-only `Device1` `PropertiesChanged` signals are
    /// filtered out by the drainers, and bursts coalesce into a single wakeup). `None` once the
    /// subscription has ended, which only happens when the connection does.
    pub async fn next_change(&mut self) -> Option<()> {
        self.changes.recv().await.ok()
    }

    pub async fn read(&self, connection: &zbus::Connection) -> zbus::Result<BluetoothState> {
        self.read_with_timeout(connection, READ_TIMEOUT).await
    }

    pub async fn read_with_timeout(
        &self,
        connection: &zbus::Connection,
        timeout: Duration,
    ) -> zbus::Result<BluetoothState> {
        let call = async {
            let proxy = ObjectManagerProxy::builder(connection)
                .destination(self.destination)?
                .path("/")?
                .cache_properties(CacheProperties::No)
                .build()
                .await?;
            Ok(proxy.get_managed_objects().await?)
        };
        let objects = future::or(call, async {
            Timer::after(timeout).await;
            Err(zbus::Error::from(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("BlueZ did not answer within {timeout:?}"),
            )))
        })
        .await?;
        let (adapters, devices) = parse_objects(&objects);
        Ok(BluetoothState::from_objects(&adapters, &devices))
    }
}
