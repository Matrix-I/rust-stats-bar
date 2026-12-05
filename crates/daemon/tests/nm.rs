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

struct MockWireless;
#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl MockWireless {
    #[zbus(property)]
    fn bitrate(&self) -> u32 {
        1_733_300
    }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        ObjectPath::try_from("/org/freedesktop/NetworkManager/AccessPoint/1")
            .unwrap()
            .into()
    }
}

struct MockAp;
#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl MockAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> {
        b"Mia".to_vec()
    }
    #[zbus(property)]
    fn frequency(&self) -> u32 {
        5240
    }
    #[zbus(property)]
    fn strength(&self) -> u8 {
        72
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
            Value::from("192.168.100.169").try_into().unwrap(),
        );
        vec![m]
    }
    #[zbus(property)]
    fn gateway(&self) -> String {
        "192.168.100.1".to_owned()
    }
    #[zbus(property)]
    fn nameserver_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut m = HashMap::new();
        m.insert(
            "address".to_owned(),
            Value::from("192.168.100.1").try_into().unwrap(),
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
            Value::from("2405:4802::4").try_into().unwrap(),
        );
        vec![link, global]
    }
    #[zbus(property)]
    fn gateway(&self) -> String {
        "fe80::ff".to_owned()
    }
    #[zbus(property)]
    fn nameservers(&self) -> Vec<Vec<u8>> {
        vec![[0xfd, 0, 0xdb, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1].to_vec()]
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
                    mac: "5C:80:B6:E0:D2:0B",
                },
            )
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/Devices/3", MockWireless)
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
            .serve_at("/org/freedesktop/NetworkManager/AccessPoint/1", MockAp)
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/IP4Config/3", MockIp4)
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/IP6Config/3", MockIp6)
            .unwrap()
            .build()
            .await
            .unwrap();

        let mut watch = NetworkWatch::start_at(&client, TEST_DEST).await.unwrap();
        let info = watch.read(&client).await.expect("wifi info");
        assert_eq!(info.interface, "wlo1");
        assert_eq!(info.kind, ConnectionKind::Wifi);
        assert_eq!(info.mac.as_deref(), Some("5C:80:B6:E0:D2:0B"));
        assert_eq!(info.ipv4.as_deref(), Some("192.168.100.169"));
        assert_eq!(info.ipv6.as_deref(), Some("2405:4802::4"));
        assert_eq!(info.gateway.as_deref(), Some("192.168.100.1"));
        assert_eq!(info.dns, vec!["192.168.100.1", "fd00:db80::1"]);
        let wifi = info.wifi.expect("wifi details");
        assert_eq!(wifi.ssid, "Mia");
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
        let eth = watch.read(&client).await.expect("ipv6-only ethernet");
        assert_eq!(eth.interface, "enp0s25");
        assert_eq!(eth.kind, ConnectionKind::Ethernet);
        assert_eq!(eth.mac.as_deref(), Some("AA:BB:CC:DD:EE:FF"));
        assert_eq!(eth.ipv4, None);
        assert_eq!(eth.ipv6.as_deref(), Some("2405:4802::4"));
        assert_eq!(eth.gateway.as_deref(), Some("fe80::ff"));
        assert_eq!(eth.dns, vec!["fd00:db80::1"]);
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
        assert_eq!(watch.read(&client).await, None);
    });
}
