//! A stand-in BlueZ for the tests: `ObjectManager` at `/`, one adapter, and devices and
//! batteries with the properties `statsbard::bluez` reads. Two test crates share it and each
//! uses part of it, hence the `dead_code` allowance.
#![allow(dead_code)]

use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath};

pub const ADAPTER: &str = "/org/bluez/hci0";
pub const MOUSE: &str = "/org/bluez/hci0/dev_02_00_00_00_00_01";
pub const HEADSET: &str = "/org/bluez/hci0/dev_02_00_00_00_00_02";

pub struct MockAdapter {
    pub powered: bool,
}

#[interface(name = "org.bluez.Adapter1")]
impl MockAdapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.powered
    }
}

pub struct MockDevice {
    pub address: &'static str,
    pub alias: &'static str,
    pub icon: &'static str,
    pub connected: bool,
}

#[interface(name = "org.bluez.Device1")]
impl MockDevice {
    #[zbus(property)]
    fn address(&self) -> String {
        self.address.to_owned()
    }

    #[zbus(property)]
    fn alias(&self) -> String {
        self.alias.to_owned()
    }

    #[zbus(property)]
    fn name(&self) -> String {
        self.alias.to_owned()
    }

    #[zbus(property)]
    fn icon(&self) -> String {
        self.icon.to_owned()
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }

    #[zbus(property)]
    fn adapter(&self) -> OwnedObjectPath {
        ObjectPath::try_from(ADAPTER).expect("a valid path").into()
    }
}

pub struct MockBattery {
    pub percentage: u8,
}

#[interface(name = "org.bluez.Battery1")]
impl MockBattery {
    #[zbus(property)]
    fn percentage(&self) -> u8 {
        self.percentage
    }
}

pub fn mouse() -> MockDevice {
    MockDevice {
        address: "02:00:00:00:00:01",
        alias: "MX Anywhere 3",
        icon: "input-mouse",
        connected: true,
    }
}

pub fn headset() -> MockDevice {
    MockDevice {
        address: "02:00:00:00:00:02",
        alias: "HK Headset",
        icon: "audio-headset",
        connected: true,
    }
}

/// BlueZ as `name` on the bus at `address`: one powered adapter and a connected mouse at 60 %.
pub async fn serve(address: &str, name: &'static str) -> zbus::Result<zbus::Connection> {
    zbus::connection::Builder::address(address)?
        .name(name)?
        .serve_at("/", zbus::fdo::ObjectManager)?
        .serve_at(ADAPTER, MockAdapter { powered: true })?
        .serve_at(MOUSE, mouse())?
        .serve_at(MOUSE, MockBattery { percentage: 60 })?
        .build()
        .await
}
