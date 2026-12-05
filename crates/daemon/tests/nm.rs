use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_lite::future;
use statsbar_core::network::{ConnectionKind, WifiBand};
use statsbard::nm::NetworkWatch;
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const TEST_DEST: &str = "io.github.MatrixI.TestNetworkManager";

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
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (Reaped(child), line.trim().to_owned())
}

struct MockNm {
    primary: OwnedObjectPath,
}
#[interface(name = "org.freedesktop.NetworkManager")]
impl MockNm {
    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        self.primary.clone()
    }
}

struct MockActive {
    device: &'static str,
    ip4: &'static str,
    ip6: &'static str,
    specific: &'static str,
}
#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl MockActive {
    #[zbus(property)]
    fn devices(&self) -> Vec<OwnedObjectPath> {
        vec![ObjectPath::try_from(self.device).unwrap().into()]
    }
    #[zbus(property)]
    fn ip4_config(&self) -> OwnedObjectPath {
        ObjectPath::try_from(self.ip4).unwrap().into()
    }
    #[zbus(property)]
    fn ip6_config(&self) -> OwnedObjectPath {
        ObjectPath::try_from(self.ip6).unwrap().into()
    }
    #[zbus(property)]
    fn specific_object(&self) -> OwnedObjectPath {
        ObjectPath::try_from(self.specific).unwrap().into()
    }
}

struct MockDevice {
    ip_iface: &'static str,
    iface: &'static str,
    dev_type: u32,
    mac: &'static str,
}
#[interface(name = "org.freedesktop.NetworkManager.Device")]
impl MockDevice {
    #[zbus(property)]
    fn ip_interface(&self) -> String {
        self.ip_iface.to_owned()
    }
    #[zbus(property)]
    fn interface(&self) -> String {
        self.iface.to_owned()
    }
    #[zbus(property)]
    fn device_type(&self) -> u32 {
        self.dev_type
    }
    #[zbus(property)]
    fn hw_address(&self) -> String {
        self.mac.to_owned()
    }
}

struct MockWireless {
    active_ap: &'static str,
}
#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl MockWireless {
    #[zbus(property)]
    fn bitrate(&self) -> u32 {
        1_733_300
    }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        ObjectPath::try_from(self.active_ap).unwrap().into()
    }
}

struct MockAp {
    ssid: &'static [u8],
    frequency: u32,
}
#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl MockAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        self.ssid.to_vec()
    }
    #[zbus(property)]
    fn frequency(&self) -> u32 {
        self.frequency
    }
    #[zbus(property)]
    fn strength(&self) -> u8 {
        72
    }
}

struct MockSlowActive;
#[interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl MockSlowActive {
    #[zbus(property)]
    async fn devices(&self) -> Vec<OwnedObjectPath> {
        async_io::Timer::after(Duration::from_millis(250)).await;
        vec![
            ObjectPath::try_from("/org/freedesktop/NetworkManager/Devices/3")
                .unwrap()
                .into(),
        ]
    }
}

struct MockIp4;
#[interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl MockIp4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut m = HashMap::new();
        m.insert(
            "address".to_owned(),
            Value::from("192.0.2.10").try_into().unwrap(),
        );
        vec![m]
    }
    #[zbus(property)]
    fn gateway(&self) -> String {
        "192.0.2.1".to_owned()
    }
    #[zbus(property)]
    fn nameserver_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut m = HashMap::new();
        m.insert(
            "address".to_owned(),
            Value::from("192.0.2.1").try_into().unwrap(),
        );
        vec![m]
    }
}

struct MockIp6;
#[interface(name = "org.freedesktop.NetworkManager.IP6Config")]
impl MockIp6 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut link = HashMap::new();
        link.insert(
            "address".to_owned(),
            Value::from("fe80::1").try_into().unwrap(),
        );
        let mut global = HashMap::new();
        global.insert(
            "address".to_owned(),
            Value::from("2001:db8::4").try_into().unwrap(),
        );
        vec![link, global]
    }
    #[zbus(property)]
    fn gateway(&self) -> String {
        "fe80::ff".to_owned()
    }
    #[zbus(property)]
    fn nameservers(&self) -> Vec<Vec<u8>> {
        vec![
            [
                0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x53,
            ]
            .to_vec(),
        ]
    }
}

#[test]
fn network_watch_reads_wifi_ipv6_ethernet_disconnect_and_missing_service() {
    let (_bus, addr) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();
        assert!(NetworkWatch::start_at(&client, TEST_DEST).await.is_err());

        let server = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .name(TEST_DEST)
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager",
                MockNm {
                    primary: ObjectPath::try_from(
                        "/org/freedesktop/NetworkManager/ActiveConnection/2",
                    )
                    .unwrap()
                    .into(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/2",
                MockActive {
                    device: "/org/freedesktop/NetworkManager/Devices/3",
                    ip4: "/org/freedesktop/NetworkManager/IP4Config/3",
                    ip6: "/org/freedesktop/NetworkManager/IP6Config/3",
                    specific: "/org/freedesktop/NetworkManager/AccessPoint/1",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/3",
                MockActive {
                    device: "/org/freedesktop/NetworkManager/Devices/4",
                    ip4: "/",
                    ip6: "/org/freedesktop/NetworkManager/IP6Config/3",
                    specific: "/",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/3",
                MockDevice {
                    ip_iface: "wlo1",
                    iface: "wlo1",
                    dev_type: 2,
                    mac: "02:00:00:00:00:01",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/3",
                MockWireless {
                    active_ap: "/org/freedesktop/NetworkManager/AccessPoint/1",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/4",
                MockDevice {
                    ip_iface: "",
                    iface: "enp0s25",
                    dev_type: 1,
                    mac: "AA:BB:CC:DD:EE:FF",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/AccessPoint/1",
                MockAp {
                    ssid: b"TestNet",
                    frequency: 5240,
                },
            )
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/IP4Config/3", MockIp4)
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/IP6Config/3", MockIp6)
            .unwrap()
            .build()
            .await
            .unwrap();

        let mut watch = NetworkWatch::start_at(&client, TEST_DEST).await.unwrap();
        let (primary, info) = watch.read_state(&client).await;
        assert_eq!(
            primary.as_deref(),
            Some("/org/freedesktop/NetworkManager/ActiveConnection/2")
        );
        let info = info.expect("wifi info");
        assert_eq!(info.interface, "wlo1");
        assert_eq!(info.kind, ConnectionKind::Wifi);
        assert_eq!(info.mac.as_deref(), Some("02:00:00:00:00:01"));
        assert_eq!(info.ipv4.as_deref(), Some("192.0.2.10"));
        assert_eq!(info.ipv6.as_deref(), Some("2001:db8::4"));
        assert_eq!(info.gateway.as_deref(), Some("192.0.2.1"));
        assert_eq!(info.dns, vec!["192.0.2.1", "2001:db8::53"]);
        let wifi = info.wifi.expect("wifi details");
        assert_eq!(wifi.ssid, "TestNet");
        assert_eq!(wifi.signal_percent, Some(72));
        assert_eq!(wifi.frequency_mhz, Some(5240));
        assert_eq!(wifi.band, Some(WifiBand::Ghz5));
        assert_eq!(wifi.channel, Some(48));
        assert_eq!(wifi.bitrate_mbps, Some(1733.3));

        // Drain initial cached value notification.
        let _ = future::or(async { watch.next_change().await }, async {
            async_io::Timer::after(Duration::from_millis(200)).await;
            None
        })
        .await;

        // Switch to IPv6-only Ethernet with empty IpInterface (falls back to Interface).
        let iface_ref = server
            .object_server()
            .interface::<_, MockNm>("/org/freedesktop/NetworkManager")
            .await
            .unwrap();
        {
            let mut nm = iface_ref.get_mut().await;
            nm.primary = ObjectPath::try_from("/org/freedesktop/NetworkManager/ActiveConnection/3")
                .unwrap()
                .into();
            nm.primary_connection_changed(iface_ref.signal_emitter())
                .await
                .unwrap();
        }
        assert!(watch.next_change().await.is_some());
        let (eth_primary, eth) = watch.read_state(&client).await;
        assert_eq!(
            eth_primary.as_deref(),
            Some("/org/freedesktop/NetworkManager/ActiveConnection/3")
        );
        let eth = eth.expect("ipv6-only ethernet");
        assert_eq!(eth.interface, "enp0s25");
        assert_eq!(eth.kind, ConnectionKind::Ethernet);
        assert_eq!(eth.mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(eth.ipv4, None);
        assert_eq!(eth.ipv6.as_deref(), Some("2001:db8::4"));
        assert_eq!(eth.gateway.as_deref(), Some("fe80::ff"));
        assert_eq!(eth.dns, vec!["2001:db8::53"]);
        assert_eq!(eth.wifi, None);

        // Emit disconnect ("/").
        {
            let mut nm = iface_ref.get_mut().await;
            nm.primary = ObjectPath::try_from("/").unwrap().into();
            nm.primary_connection_changed(iface_ref.signal_emitter())
                .await
                .unwrap();
        }
        assert!(watch.next_change().await.is_some());
        assert_eq!(watch.read_state(&client).await, (None, None));
        assert_eq!(watch.read(&client).await, None);
    });
}

#[test]
fn network_watch_falls_back_to_specific_object_and_tracks_same_interface_switch() {
    let (_bus, addr) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();

        let server = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .name(TEST_DEST)
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager",
                MockNm {
                    primary: ObjectPath::try_from(
                        "/org/freedesktop/NetworkManager/ActiveConnection/2",
                    )
                    .unwrap()
                    .into(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/2",
                MockActive {
                    device: "/org/freedesktop/NetworkManager/Devices/3",
                    ip4: "/org/freedesktop/NetworkManager/IP4Config/3",
                    ip6: "/",
                    specific: "/org/freedesktop/NetworkManager/AccessPoint/1",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/4",
                MockActive {
                    device: "/org/freedesktop/NetworkManager/Devices/5",
                    ip4: "/org/freedesktop/NetworkManager/IP4Config/3",
                    ip6: "/",
                    specific: "/org/freedesktop/NetworkManager/AccessPoint/2",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/3",
                MockDevice {
                    ip_iface: "wlo1",
                    iface: "wlo1",
                    dev_type: 2,
                    mac: "02:00:00:00:00:01",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/3",
                MockWireless {
                    active_ap: "/org/freedesktop/NetworkManager/AccessPoint/1",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/5",
                MockDevice {
                    ip_iface: "wlo1",
                    iface: "wlo1",
                    dev_type: 2,
                    mac: "02:00:00:00:00:01",
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/5",
                MockWireless { active_ap: "/" },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/AccessPoint/1",
                MockAp {
                    ssid: b"TestNet",
                    frequency: 5240,
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/AccessPoint/2",
                MockAp {
                    ssid: b"FallbackNet",
                    frequency: 5180,
                },
            )
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/IP4Config/3", MockIp4)
            .unwrap()
            .build()
            .await
            .unwrap();

        let mut watch = NetworkWatch::start_at(&client, TEST_DEST).await.unwrap();
        let (primary1, info1) = watch.read_state(&client).await;
        assert_eq!(
            primary1.as_deref(),
            Some("/org/freedesktop/NetworkManager/ActiveConnection/2")
        );
        assert_eq!(info1.as_ref().map(|i| i.interface.as_str()), Some("wlo1"));
        assert_eq!(
            info1.and_then(|i| i.wifi).map(|w| w.ssid),
            Some("TestNet".to_owned())
        );

        let _ = future::or(async { watch.next_change().await }, async {
            async_io::Timer::after(Duration::from_millis(200)).await;
            None
        })
        .await;

        // Switch PrimaryConnection to another ActiveConnection on the same interface ("wlo1")
        // whose Device.Wireless.ActiveAccessPoint == "/" so it falls back to SpecificObject.
        let iface_ref = server
            .object_server()
            .interface::<_, MockNm>("/org/freedesktop/NetworkManager")
            .await
            .unwrap();
        {
            let mut nm = iface_ref.get_mut().await;
            nm.primary = ObjectPath::try_from("/org/freedesktop/NetworkManager/ActiveConnection/4")
                .unwrap()
                .into();
            nm.primary_connection_changed(iface_ref.signal_emitter())
                .await
                .unwrap();
        }
        assert!(watch.next_change().await.is_some());

        let (primary2, _) = watch.read_state(&client).await;
        assert_eq!(
            primary2.as_deref(),
            Some("/org/freedesktop/NetworkManager/ActiveConnection/4")
        );
        let info2 = watch.read(&client).await.expect("specific object fallback");
        assert_eq!(info2.interface, "wlo1");
        let wifi = info2.wifi.expect("wifi details from SpecificObject");
        assert_eq!(wifi.ssid, "FallbackNet");
        assert_eq!(wifi.band, Some(WifiBand::Ghz5));
        assert_eq!(wifi.channel, Some(36));
    });
}

#[test]
fn network_watch_read_with_timeout_returns_none_on_expiry() {
    let (_bus, addr) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .build()
            .await
            .unwrap();

        let _server = zbus::connection::Builder::address(addr.as_str())
            .unwrap()
            .name(TEST_DEST)
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager",
                MockNm {
                    primary: ObjectPath::try_from(
                        "/org/freedesktop/NetworkManager/ActiveConnection/9",
                    )
                    .unwrap()
                    .into(),
                },
            )
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/ActiveConnection/9",
                MockSlowActive,
            )
            .unwrap()
            .build()
            .await
            .unwrap();

        let watch = NetworkWatch::start_at(&client, TEST_DEST).await.unwrap();
        assert_eq!(watch.read_with_timeout(&client, Duration::ZERO).await, None);
        assert_eq!(
            watch
                .read_with_timeout(&client, Duration::from_millis(20))
                .await,
            None
        );
    });
}
