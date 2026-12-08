//! Attached displays from GNOME Mutter on the session bus.
//!
//! Calls `org.gnome.Mutter.DisplayConfig.GetCurrentState` on start and after each coalesced burst
//! of `MonitorsChanged` or `NameOwnerChanged` signals. Physical diagonals are read from DRM sysfs
//! EDID only for active connectors. Streams are drained on the connection's executor into a 1-slot
//! channel so unpolled signals never stall `zbus`'s shared socket reader; dropping the watch
//! cancels its drainers and removes its match rules from the bus.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::time::Duration;

use async_io::Timer;
use futures_lite::{StreamExt, future};
use statsbar_core::display::{Display, DisplayMode, LogicalMonitor, RawMonitor, active_displays};
use statsbar_readers::display::DrmEdidIndex;
use zbus::message::Type;
use zbus::zvariant::OwnedValue;
use zbus::{MatchRule, MessageStream};

pub const DESTINATION: &str = "org.gnome.Mutter.DisplayConfig";
pub const OBJECT_PATH: &str = "/org/gnome/Mutter/DisplayConfig";
pub const INTERFACE: &str = "org.gnome.Mutter.DisplayConfig";
const BUS_NAME: &str = "org.freedesktop.DBus";
/// Bounded call timeout, matching `bluez.rs` and `nm.rs`.
pub const READ_TIMEOUT: Duration = Duration::from_secs(2);
/// Signals queued per rule before the executor's drainer task pulls them into the 1-slot channel.
const MAX_QUEUED: usize = 64;

pub type Properties = HashMap<String, OwnedValue>;
pub type MonitorSpec = (String, String, String, String);
pub type ModeInfo = (String, i32, i32, f64, f64, Vec<f64>, Properties);
pub type MonitorInfo = (MonitorSpec, Vec<ModeInfo>, Properties);
pub type LogicalMonitorInfo = (i32, i32, f64, u32, bool, Vec<MonitorSpec>, Properties);
pub type CurrentState = (u32, Vec<MonitorInfo>, Vec<LogicalMonitorInfo>, Properties);

/// The two match rules: Mutter's `MonitorsChanged` signal and `NameOwnerChanged` for the
/// destination so Mutter starting, restarting, or leaving refreshes the Hub without polling.
pub fn rules(destination: &'static str) -> zbus::Result<Vec<MatchRule<'static>>> {
    Ok(vec![
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(destination)?
            .interface(INTERFACE)?
            .member("MonitorsChanged")?
            .path(OBJECT_PATH)?
            .build(),
        MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BUS_NAME)?
            .interface(BUS_NAME)?
            .member("NameOwnerChanged")?
            .arg(0, destination)?
            .build(),
    ])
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

fn current_mode(modes: &[ModeInfo]) -> Option<DisplayMode> {
    modes
        .iter()
        .find_map(|(_, width, height, refresh, _, _, props)| {
            if !flag(props, "is-current") {
                return None;
            }
            let width = u32::try_from(*width).ok().filter(|&v| v > 0)?;
            let height = u32::try_from(*height).ok().filter(|&v| v > 0)?;
            if !refresh.is_finite() || *refresh <= 0.0 {
                return None;
            }
            Some(DisplayMode {
                width,
                height,
                refresh_hz: *refresh,
            })
        })
}

/// Extracts physical and logical monitor records from a Mutter `GetCurrentState` reply.
pub fn parse_state(state: &CurrentState) -> (Vec<RawMonitor>, Vec<LogicalMonitor>) {
    let monitors = state
        .1
        .iter()
        .map(|((connector, _, _, _), modes, props)| RawMonitor {
            connector: connector.clone(),
            display_name: text(props, "display-name"),
            current_mode: current_mode(modes),
        })
        .collect();
    let logical = state
        .2
        .iter()
        .map(|(x, y, scale, _, primary, specs, _)| LogicalMonitor {
            x: *x,
            y: *y,
            scale: *scale,
            primary: *primary,
            connectors: specs
                .iter()
                .map(|(connector, _, _, _)| connector.clone())
                .collect(),
        })
        .collect();
    (monitors, logical)
}

/// A subscription to Mutter's display changes on the session bus.
pub struct DisplayWatch {
    destination: &'static str,
    changes: async_channel::Receiver<()>,
    _drainers: Vec<zbus::Task<()>>,
}

impl DisplayWatch {
    pub async fn start(connection: &zbus::Connection) -> zbus::Result<DisplayWatch> {
        DisplayWatch::start_at(connection, DESTINATION).await
    }

    /// Subscribes before any read so a display change between start and read is never lost.
    /// Succeeds even while Mutter is absent; `read` then fails until Mutter appears.
    pub async fn start_at(
        connection: &zbus::Connection,
        destination: &'static str,
    ) -> zbus::Result<DisplayWatch> {
        let (tx, rx) = async_channel::bounded::<()>(1);
        let rules = rules(destination)?;
        let mut drainers = Vec::with_capacity(rules.len());
        for rule in rules {
            let mut stream =
                MessageStream::for_match_rule(rule, connection, Some(MAX_QUEUED)).await?;
            let tx = tx.clone();
            drainers.push(connection.executor().spawn(
                async move {
                    while let Some(Ok(_)) = stream.next().await {
                        if matches!(
                            tx.try_send(()),
                            Err(async_channel::TrySendError::Closed(()))
                        ) {
                            break;
                        }
                    }
                },
                "statsbar-display-drain",
            ));
        }
        Ok(DisplayWatch {
            destination,
            changes: rx,
            _drainers: drainers,
        })
    }

    /// Waits for a display change (coalescing bursts into one wakeup). `None` once the
    /// subscription has ended (connection closed).
    pub async fn next_change(&mut self) -> Option<()> {
        self.changes.recv().await.ok()
    }

    pub async fn read(
        &self,
        connection: &zbus::Connection,
        root: &Path,
    ) -> zbus::Result<Vec<Display>> {
        self.read_with_timeout(connection, root, READ_TIMEOUT).await
    }

    pub async fn read_with_timeout(
        &self,
        connection: &zbus::Connection,
        root: &Path,
        timeout: Duration,
    ) -> zbus::Result<Vec<Display>> {
        let call = async {
            let reply = connection
                .call_method(
                    Some(self.destination),
                    OBJECT_PATH,
                    Some(INTERFACE),
                    "GetCurrentState",
                    &(),
                )
                .await?;
            reply.body().deserialize::<CurrentState>()
        };
        let state = future::or(call, async {
            Timer::after(timeout).await;
            Err(zbus::Error::from(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("Mutter DisplayConfig did not answer within {timeout:?}"),
            )))
        })
        .await?;
        let (monitors, logical) = parse_state(&state);
        let mut edid_index: Option<DrmEdidIndex> = None;
        Ok(active_displays(&monitors, &logical, |connector| {
            edid_index
                .get_or_insert_with(|| DrmEdidIndex::scan(root))
                .read_diagonal(connector)
        }))
    }
}
