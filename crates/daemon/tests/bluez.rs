//! `statsbard::bluez`: the property maps BlueZ returns, the match rules, and the watch against a
//! stand-in BlueZ on a private bus.

mod mock_bluez;

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_lite::future;
use mock_bluez::{HEADSET, MOUSE, MockAdapter, MockBattery, MockDevice};
use statsbar_core::bluetooth::{Adapter, BluetoothState, ConnectedDevice, Device, Power};
use statsbard::bluez::{BluetoothWatch, is_relevant, parse_objects, rules};
use zbus::fdo::ManagedObjects;
use zbus::interface;
use zbus::names::OwnedInterfaceName;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Str, Value};

const TEST_DEST: &str = "io.github.MatrixI.TestBluez";
/// Only tells "slow" from "hung"; every awaited signal arrives within milliseconds.
const LIMIT: Duration = Duration::from_secs(10);

struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn private_bus() -> (Reaped, String) {
    let mut child = Command::new("dbus-daemon")
        .args(["--session", "--print-address", "--nofork"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn dbus-daemon");
    let mut line = String::new();
    BufReader::new(child.stdout.take().expect("piped"))
        .read_line(&mut line)
        .expect("the bus address");
    (Reaped(child), line.trim().to_owned())
}

fn text(value: &str) -> OwnedValue {
    OwnedValue::from(Str::from(value.to_owned()))
}

fn path(value: &'static str) -> OwnedValue {
    OwnedValue::from(ObjectPath::try_from(value).expect("a valid path"))
}

type InterfaceProperties<'a> = (&'a str, Vec<(&'a str, OwnedValue)>);

fn objects(list: Vec<(&str, Vec<InterfaceProperties<'_>>)>) -> ManagedObjects {
    list.into_iter()
        .map(|(object, interfaces)| {
            (
                OwnedObjectPath::try_from(object).expect("a valid path"),
                interfaces
                    .into_iter()
                    .map(|(name, properties)| {
                        (
                            OwnedInterfaceName::try_from(name).expect("a valid name"),
                            properties
                                .into_iter()
                                .map(|(key, value)| (key.to_owned(), value))
                                .collect::<HashMap<String, OwnedValue>>(),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn property_maps_become_adapters_and_devices() {
    let managed = objects(vec![
        (
            "/org/bluez/hci0",
            vec![(
                "org.bluez.Adapter1",
                vec![("Powered", OwnedValue::from(true))],
            )],
        ),
        // No `Powered`: read as off.
        ("/org/bluez/hci1", vec![("org.bluez.Adapter1", vec![])]),
        (
            MOUSE,
            vec![
                (
                    "org.bluez.Device1",
                    vec![
                        ("Address", text("02:00:00:00:00:01")),
                        ("Alias", text("MX Anywhere 3")),
                        ("Name", text("MX Anywhere 3 Mac")),
                        ("Icon", text("input-mouse")),
                        ("Connected", OwnedValue::from(true)),
                        ("Adapter", path("/org/bluez/hci0")),
                    ],
                ),
                (
                    "org.bluez.Battery1",
                    vec![("Percentage", OwnedValue::from(60u8))],
                ),
            ],
        ),
        (
            HEADSET,
            vec![
                (
                    "org.bluez.Device1",
                    vec![
                        ("Address", text("02:00:00:00:00:02")),
                        ("Connected", OwnedValue::from(true)),
                        ("Adapter", path("/org/bluez/hci0")),
                    ],
                ),
                // The wrong type reads as no battery.
                (
                    "org.bluez.Battery1",
                    vec![("Percentage", OwnedValue::from(60u32))],
                ),
            ],
        ),
        // No address: skipped.
        (
            "/org/bluez/hci0/dev_bad",
            vec![(
                "org.bluez.Device1",
                vec![("Adapter", path("/org/bluez/hci0"))],
            )],
        ),
        // No adapter: skipped.
        (
            "/org/bluez/hci0/dev_02_00_00_00_00_07",
            vec![(
                "org.bluez.Device1",
                vec![("Address", text("02:00:00:00:00:07"))],
            )],
        ),
        // A GATT object is neither.
        (
            "/org/bluez/hci0/dev_02_00_00_00_00_01/service000a/char000b",
            vec![(
                "org.bluez.GattCharacteristic1",
                vec![("UUID", text("2a19"))],
            )],
        ),
    ]);
    let (adapters, devices) = parse_objects(&managed);
    assert_eq!(
        adapters,
        [
            Adapter {
                path: "/org/bluez/hci0".to_owned(),
                powered: true,
            },
            Adapter {
                path: "/org/bluez/hci1".to_owned(),
                powered: false,
            },
        ]
    );
    assert_eq!(
        devices,
        [
            Device {
                adapter: "/org/bluez/hci0".to_owned(),
                address: "02:00:00:00:00:01".to_owned(),
                alias: Some("MX Anywhere 3".to_owned()),
                name: Some("MX Anywhere 3 Mac".to_owned()),
                icon: Some("input-mouse".to_owned()),
                connected: true,
                battery_percent: Some(60),
            },
            Device {
                adapter: "/org/bluez/hci0".to_owned(),
                address: "02:00:00:00:00:02".to_owned(),
                connected: true,
                ..Device::default()
            },
        ]
    );
}

#[test]
fn the_rules_follow_bluez_objects_and_properties_but_not_gatt() {
    let rules: Vec<String> = rules("org.bluez")
        .expect("valid rules")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        rules,
        [
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesAdded'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.ObjectManager',member='InterfacesRemoved'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Adapter1'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Device1'",
            "type='signal',sender='org.bluez',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.bluez.Battery1'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.bluez'",
        ]
    );
}

fn props_changed(
    iface: &str,
    changed: HashMap<&str, Value<'_>>,
    invalidated: Vec<&str>,
) -> zbus::Message {
    zbus::Message::signal(
        MOUSE,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
    )
    .expect("header")
    .build(&(iface, changed, invalidated))
    .expect("body")
}

#[test]
fn advertising_only_device_property_changes_are_dropped_and_all_other_signals_stay_relevant() {
    let cases = [
        (
            "RSSI only on Device1",
            props_changed(
                "org.bluez.Device1",
                HashMap::from([("RSSI", Value::from(-60i16))]),
                vec![],
            ),
            false,
        ),
        (
            "all advertising keys on Device1",
            props_changed(
                "org.bluez.Device1",
                HashMap::from([
                    ("RSSI", Value::from(-60i16)),
                    ("TxPower", Value::from(4i16)),
                    ("ManufacturerData", Value::from(0u8)),
                    ("ServiceData", Value::from(0u8)),
                    ("AdvertisingFlags", Value::from(0u8)),
                    ("AdvertisingData", Value::from(0u8)),
                ]),
                vec![],
            ),
            false,
        ),
        (
            "RSSI together with Connected on Device1",
            props_changed(
                "org.bluez.Device1",
                HashMap::from([
                    ("RSSI", Value::from(-60i16)),
                    ("Connected", Value::from(true)),
                ]),
                vec![],
            ),
            true,
        ),
        (
            "RSSI with invalidated property on Device1",
            props_changed(
                "org.bluez.Device1",
                HashMap::from([("RSSI", Value::from(-60i16))]),
                vec!["Connected"],
            ),
            true,
        ),
        (
            "Alias change on Device1",
            props_changed(
                "org.bluez.Device1",
                HashMap::from([("Alias", Value::from("MX Anywhere 3"))]),
                vec![],
            ),
            true,
        ),
        (
            "Adapter1 PropertiesChanged",
            props_changed(
                "org.bluez.Adapter1",
                HashMap::from([("RSSI", Value::from(-60i16))]),
                vec![],
            ),
            true,
        ),
        (
            "Battery1 PropertiesChanged",
            props_changed(
                "org.bluez.Battery1",
                HashMap::from([("Percentage", Value::from(55u8))]),
                vec![],
            ),
            true,
        ),
        (
            "InterfacesAdded signal",
            zbus::Message::signal("/", "org.freedesktop.DBus.ObjectManager", "InterfacesAdded")
                .expect("header")
                .build(&())
                .expect("body"),
            true,
        ),
        (
            "NameOwnerChanged signal",
            zbus::Message::signal(
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameOwnerChanged",
            )
            .expect("header")
            .build(&("org.bluez", "", ":1.42"))
            .expect("body"),
            true,
        ),
    ];
    for (label, message, expected) in cases {
        assert_eq!(is_relevant(&message), expected, "{label}");
    }
}

/// Waits for changes until a read satisfies `wanted`. A change that lands just before the action
/// it follows (BlueZ's own start-up signals, say) only costs one more turn.
async fn changed_until(
    watch: &mut BluetoothWatch,
    client: &zbus::Connection,
    wanted: impl Fn(&zbus::Result<BluetoothState>) -> bool,
) -> zbus::Result<BluetoothState> {
    let wait = async {
        for _ in 0..8 {
            watch.next_change().await.expect("still subscribed");
            let state = watch.read(client).await;
            if wanted(&state) {
                return state;
            }
        }
        panic!("the state never got there");
    };
    future::or(wait, async {
        async_io::Timer::after(LIMIT).await;
        panic!("no change within {LIMIT:?}");
    })
    .await
}

fn powered_with(count: usize) -> impl Fn(&zbus::Result<BluetoothState>) -> bool {
    move |state| {
        state
            .as_ref()
            .is_ok_and(|state| state.power == Power::On && state.devices.len() == count)
    }
}

#[test]
fn the_watch_wakes_on_every_kind_of_change_and_reads_afresh() {
    let (_bus, address) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("an address")
            .build()
            .await
            .expect("connect");
        let mut watch = BluetoothWatch::start_at(&client, TEST_DEST)
            .await
            .expect("subscribing needs no BlueZ");
        assert!(watch.read(&client).await.is_err(), "no BlueZ yet");

        // BlueZ appears.
        let bluez = mock_bluez::serve(&address, TEST_DEST).await.expect("serve");
        let state = changed_until(&mut watch, &client, powered_with(1))
            .await
            .expect("read");
        assert_eq!(
            state.devices,
            [ConnectedDevice {
                address: "02:00:00:00:00:01".to_owned(),
                name: "MX Anywhere 3".to_owned(),
                icon: "input-mouse-symbolic".to_owned(),
                battery_percent: Some(60),
            }]
        );

        // A headset connects: a new object.
        let server = bluez.object_server();
        server
            .at(HEADSET, mock_bluez::headset())
            .await
            .expect("add");
        let state = changed_until(&mut watch, &client, powered_with(2))
            .await
            .expect("read");
        assert_eq!(state.devices[0].name, "HK Headset");
        assert_eq!(state.devices[0].battery_percent, None);

        // The mouse's battery drops.
        let battery = server
            .interface::<_, MockBattery>(MOUSE)
            .await
            .expect("battery");
        {
            let mut level = battery.get_mut().await;
            level.percentage = 55;
            level
                .percentage_changed(battery.signal_emitter())
                .await
                .expect("signal");
        }
        let state = changed_until(&mut watch, &client, |state| {
            state
                .as_ref()
                .is_ok_and(|s| s.devices.iter().any(|d| d.battery_percent == Some(55)))
        })
        .await
        .expect("read");
        assert_eq!(state.devices[1].name, "MX Anywhere 3");

        // Advertising-only Device1 changes (RSSI during discovery) must not wake the watch.
        bluez
            .emit_signal(
                None::<&str>,
                MOUSE,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(
                    "org.bluez.Device1",
                    HashMap::from([("RSSI", Value::from(-60i16))]),
                    Vec::<&str>::new(),
                ),
            )
            .await
            .expect("emit RSSI");
        let woke = future::or(
            async {
                watch.next_change().await;
                true
            },
            async {
                async_io::Timer::after(Duration::from_millis(300)).await;
                false
            },
        )
        .await;
        assert!(!woke, "RSSI-only PropertiesChanged must not wake the watch");

        // The headset disconnects: a property change.
        let headset = server
            .interface::<_, MockDevice>(HEADSET)
            .await
            .expect("headset");
        {
            let mut device = headset.get_mut().await;
            device.connected = false;
            device
                .connected_changed(headset.signal_emitter())
                .await
                .expect("signal");
        }
        changed_until(&mut watch, &client, powered_with(1))
            .await
            .expect("read");

        // The adapter is switched off.
        let adapter = server
            .interface::<_, MockAdapter>(mock_bluez::ADAPTER)
            .await
            .expect("adapter");
        {
            let mut radio = adapter.get_mut().await;
            radio.powered = false;
            radio
                .powered_changed(adapter.signal_emitter())
                .await
                .expect("signal");
        }
        let state = changed_until(&mut watch, &client, |state| {
            state.as_ref().is_ok_and(|s| s.power == Power::Off)
        })
        .await
        .expect("read");
        assert!(state.devices.is_empty());

        // BlueZ leaves: giving up the name is what `bluetoothd` exiting looks like on the bus.
        assert!(bluez.release_name(TEST_DEST).await.expect("release"));
        assert!(
            changed_until(&mut watch, &client, |state| state.is_err())
                .await
                .is_err()
        );
    });
}

struct SlowManager;

#[interface(name = "org.freedesktop.DBus.ObjectManager")]
impl SlowManager {
    async fn get_managed_objects(
        &self,
    ) -> HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedValue>>> {
        async_io::Timer::after(Duration::from_millis(250)).await;
        HashMap::new()
    }
}

#[test]
fn a_bluez_that_does_not_answer_in_time_is_an_error() {
    let (_bus, address) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("an address")
            .build()
            .await
            .expect("connect");
        let _slow = zbus::connection::Builder::address(address.as_str())
            .expect("an address")
            .name(TEST_DEST)
            .expect("a name")
            .serve_at("/", SlowManager)
            .expect("serve")
            .build()
            .await
            .expect("connect");
        let watch = BluetoothWatch::start_at(&client, TEST_DEST)
            .await
            .expect("subscribe");
        match watch
            .read_with_timeout(&client, Duration::from_millis(50))
            .await
        {
            Err(zbus::Error::InputOutput(error)) => {
                assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
            }
            other => panic!("expected a timeout, got {other:?}"),
        }
    });
}

#[test]
fn a_discovery_burst_while_reading_does_not_stall_the_connection() {
    let (_bus, address) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("an address")
            .internal_executor(false)
            .build()
            .await
            .expect("connect");
        let work = async {
            let bluez = mock_bluez::serve(&address, TEST_DEST).await.expect("serve");
            let mut watch = BluetoothWatch::start_at(&client, TEST_DEST)
                .await
                .expect("subscribe");

            for rssi in 0..200i16 {
                bluez
                    .emit_signal(
                        None::<&str>,
                        MOUSE,
                        "org.freedesktop.DBus.Properties",
                        "PropertiesChanged",
                        &(
                            "org.bluez.Device1",
                            HashMap::from([("RSSI", Value::from(-90 + (rssi % 40)))]),
                            Vec::<&str>::new(),
                        ),
                    )
                    .await
                    .expect("emit RSSI");
            }

            let state = watch
                .read_with_timeout(&client, Duration::from_secs(2))
                .await
                .expect("read must not stall behind unpolled discovery signals");
            assert_eq!(state.power, Power::On);
            assert_eq!(state.devices.len(), 1);
            assert_eq!(state.devices[0].name, "MX Anywhere 3");

            let woke = future::or(
                async {
                    watch.next_change().await;
                    true
                },
                async {
                    async_io::Timer::after(Duration::from_millis(200)).await;
                    false
                },
            )
            .await;
            assert!(!woke, "RSSI-only burst must not wake the watch");
        };
        let drive = async {
            loop {
                client.executor().tick().await;
            }
        };
        future::or(work, drive).await;
    });
}
