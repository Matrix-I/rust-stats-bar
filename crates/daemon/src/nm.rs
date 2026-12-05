//! Active network connection state from NetworkManager on the system bus.

use std::collections::HashMap;
use std::io;
use std::net::Ipv6Addr;
use std::time::Duration;

use async_io::Timer;
use futures_lite::{StreamExt, future};
use statsbar_core::network::{NetworkInfo, NmRaw, NmWifiRaw};
use zbus::proxy::{Builder, CacheProperties, PropertyStream};
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const DESTINATION: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_IFACE: &str = "org.freedesktop.NetworkManager";
const ACTIVE_IFACE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const DEVICE_IFACE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS_IFACE: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP_IFACE: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4_IFACE: &str = "org.freedesktop.NetworkManager.IP4Config";
const IP6_IFACE: &str = "org.freedesktop.NetworkManager.IP6Config";
const READ_TIMEOUT: Duration = Duration::from_secs(2);

pub struct NetworkWatch {
    destination: &'static str,
    proxy: zbus::Proxy<'static>,
    changes: PropertyStream<'static, OwnedObjectPath>,
}

impl NetworkWatch {
    pub async fn start(connection: &zbus::Connection) -> zbus::Result<NetworkWatch> {
        Self::start_at(connection, DESTINATION).await
    }

    pub async fn start_at(
        connection: &zbus::Connection,
        destination: &'static str,
    ) -> zbus::Result<NetworkWatch> {
        let builder = Builder::new(connection)
            .destination(destination)?
            .path(NM_PATH)?
            .interface(NM_IFACE)?
            .cache_properties(CacheProperties::Yes);
        let proxy: zbus::Proxy<'static> = future::or(builder.build(), async {
            Timer::after(READ_TIMEOUT).await;
            Err(io::Error::new(io::ErrorKind::TimedOut, "NetworkManager start timed out").into())
        })
        .await?;
        let changes = proxy
            .receive_property_changed::<OwnedObjectPath>("PrimaryConnection")
            .await;
        Ok(NetworkWatch {
            destination,
            proxy,
            changes,
        })
    }

    pub async fn next_change(&mut self) -> Option<()> {
        self.changes.next().await.map(|_| ())
    }

    pub async fn read(&self, connection: &zbus::Connection) -> Option<NetworkInfo> {
        self.read_state(connection).await.1
    }

    pub async fn read_with_timeout(
        &self,
        connection: &zbus::Connection,
        timeout: Duration,
    ) -> Option<NetworkInfo> {
        self.read_state_with_timeout(connection, timeout).await.1
    }

    pub async fn read_state(
        &self,
        connection: &zbus::Connection,
    ) -> (Option<String>, Option<NetworkInfo>) {
        self.read_state_with_timeout(connection, READ_TIMEOUT).await
    }

    async fn read_state_with_timeout(
        &self,
        connection: &zbus::Connection,
        timeout: Duration,
    ) -> (Option<String>, Option<NetworkInfo>) {
        let fut = async { self.read_inner(connection).await };
        let timed_out = async {
            Timer::after(timeout).await;
            (None, None)
        };
        future::or(fut, timed_out).await
    }

    async fn read_inner(
        &self,
        connection: &zbus::Connection,
    ) -> (Option<String>, Option<NetworkInfo>) {
        let Ok(primary) = self
            .proxy
            .get_property::<OwnedObjectPath>("PrimaryConnection")
            .await
        else {
            return (None, None);
        };
        if primary.as_str() == "/" || primary.as_str().is_empty() {
            return (None, None);
        }
        let primary_path = primary.as_str().to_owned();
        let info = self.read_active(connection, &primary_path).await;
        (Some(primary_path), info)
    }

    async fn read_active(
        &self,
        connection: &zbus::Connection,
        primary_path: &str,
    ) -> Option<NetworkInfo> {
        let active = proxy_uncached(connection, self.destination, primary_path, ACTIVE_IFACE)
            .await
            .ok()?;
        let devices: Vec<OwnedObjectPath> = active.get_property("Devices").await.ok()?;
        let dev_path = devices.first()?;
        let dev = proxy_uncached(
            connection,
            self.destination,
            dev_path.as_str(),
            DEVICE_IFACE,
        )
        .await
        .ok()?;

        let ip_iface: String = dev.get_property("IpInterface").await.unwrap_or_default();
        let interface = if !ip_iface.trim().is_empty() {
            ip_iface
        } else {
            dev.get_property::<String>("Interface").await.ok()?
        };
        let device_type: u32 = dev.get_property("DeviceType").await.unwrap_or(0);
        let hw_address: Option<String> = dev.get_property("HwAddress").await.ok();

        let (ipv4_addresses, ipv4_gateway, ipv4_dns) = match active
            .get_property::<OwnedObjectPath>("Ip4Config")
            .await
            .ok()
            .filter(|p| p.as_str() != "/")
        {
            Some(path) => read_ip4(connection, self.destination, path.as_str()).await,
            None => (Vec::new(), None, Vec::new()),
        };

        let (ipv6_addresses, ipv6_gateway, ipv6_dns) = match active
            .get_property::<OwnedObjectPath>("Ip6Config")
            .await
            .ok()
            .filter(|p| p.as_str() != "/")
        {
            Some(path) => read_ip6(connection, self.destination, path.as_str()).await,
            None => (Vec::new(), None, Vec::new()),
        };

        let wifi = if device_type == 2 {
            let specific = active
                .get_property::<OwnedObjectPath>("SpecificObject")
                .await
                .ok();
            read_wifi(connection, self.destination, dev_path.as_str(), specific).await
        } else {
            None
        };

        NetworkInfo::from_nm(&NmRaw {
            interface,
            device_type,
            hw_address,
            ipv4_addresses,
            ipv4_gateway,
            ipv4_dns,
            ipv6_addresses,
            ipv6_gateway,
            ipv6_dns,
            wifi,
        })
    }
}

async fn proxy_uncached<'a>(
    connection: &zbus::Connection,
    destination: &'a str,
    path: &'a str,
    interface: &'a str,
) -> zbus::Result<zbus::Proxy<'a>> {
    Builder::new(connection)
        .destination(destination)?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

fn extract_addresses(list: Vec<HashMap<String, OwnedValue>>) -> Vec<String> {
    list.into_iter()
        .filter_map(|mut map| map.remove("address"))
        .filter_map(|val| String::try_from(val).ok())
        .collect()
}

async fn read_ip4(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
) -> (Vec<String>, Option<String>, Vec<String>) {
    let Ok(proxy) = proxy_uncached(connection, destination, path, IP4_IFACE).await else {
        return (Vec::new(), None, Vec::new());
    };
    let addresses = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("AddressData")
        .await
        .map(extract_addresses)
        .unwrap_or_default();
    let gateway = proxy.get_property::<String>("Gateway").await.ok();
    let dns = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("NameserverData")
        .await
        .map(extract_addresses)
        .unwrap_or_default();
    (addresses, gateway, dns)
}

async fn read_ip6(
    connection: &zbus::Connection,
    destination: &str,
    path: &str,
) -> (Vec<String>, Option<String>, Vec<String>) {
    let Ok(proxy) = proxy_uncached(connection, destination, path, IP6_IFACE).await else {
        return (Vec::new(), None, Vec::new());
    };
    let addresses = proxy
        .get_property::<Vec<HashMap<String, OwnedValue>>>("AddressData")
        .await
        .map(extract_addresses)
        .unwrap_or_default();
    let gateway = proxy.get_property::<String>("Gateway").await.ok();
    let dns = proxy
        .get_property::<Vec<Vec<u8>>>("Nameservers")
        .await
        .unwrap_or_default()
        .into_iter()
        .filter_map(|bytes| <[u8; 16]>::try_from(bytes).ok())
        .map(|octets| Ipv6Addr::from(octets).to_string())
        .collect();
    (addresses, gateway, dns)
}

async fn read_wifi(
    connection: &zbus::Connection,
    destination: &str,
    device_path: &str,
    specific: Option<OwnedObjectPath>,
) -> Option<NmWifiRaw> {
    let wireless = proxy_uncached(connection, destination, device_path, WIRELESS_IFACE)
        .await
        .ok()?;
    let bitrate_kbps = wireless.get_property::<u32>("Bitrate").await.ok();
    let ap_path = wireless
        .get_property::<OwnedObjectPath>("ActiveAccessPoint")
        .await
        .ok()
        .filter(|p| p.as_str() != "/")
        .or_else(|| specific.filter(|p| p.as_str() != "/"))?;
    let ap = proxy_uncached(connection, destination, ap_path.as_str(), AP_IFACE)
        .await
        .ok()?;
    let ssid = ap.get_property::<Vec<u8>>("Ssid").await.ok()?;
    let frequency_mhz = ap.get_property::<u32>("Frequency").await.ok();
    let strength_percent = ap.get_property::<u8>("Strength").await.ok();
    Some(NmWifiRaw {
        ssid,
        frequency_mhz,
        strength_percent,
        bitrate_kbps,
    })
}
