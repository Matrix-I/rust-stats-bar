//! A stand-in `org.gnome.Mutter.DisplayConfig` for tests. Shared by `tests/display.rs` and
//! `tests/daemon_ipc.rs`, so unused helpers in either binary are expected.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use statsbard::display::{
    CurrentState, INTERFACE, LogicalMonitorInfo, ModeInfo, MonitorInfo, OBJECT_PATH,
};
use zbus::interface;
use zbus::zvariant::{OwnedValue, Str};

pub fn text(value: &str) -> OwnedValue {
    OwnedValue::from(Str::from(value.to_owned()))
}

pub fn mode(id: &str, width: i32, height: i32, refresh_hz: f64, is_current: bool) -> ModeInfo {
    let mut props = HashMap::new();
    if is_current {
        props.insert("is-current".to_owned(), OwnedValue::from(true));
    }
    (
        id.to_owned(),
        width,
        height,
        refresh_hz,
        1.0,
        vec![1.0, 1.25, 1.5, 2.0],
        props,
    )
}

pub fn monitor(connector: &str, display_name: Option<&str>, modes: Vec<ModeInfo>) -> MonitorInfo {
    let mut props = HashMap::new();
    if let Some(name) = display_name {
        props.insert("display-name".to_owned(), text(name));
    }
    (
        (
            connector.to_owned(),
            "BOE".to_owned(),
            "0x07bb".to_owned(),
            "0x00000000".to_owned(),
        ),
        modes,
        props,
    )
}

pub fn logical(
    x: i32,
    y: i32,
    scale: f64,
    primary: bool,
    connectors: &[&str],
) -> LogicalMonitorInfo {
    let specs = connectors
        .iter()
        .map(|connector| {
            (
                (*connector).to_owned(),
                "BOE".to_owned(),
                "0x07bb".to_owned(),
                "0x00000000".to_owned(),
            )
        })
        .collect();
    (x, y, scale, 0, primary, specs, HashMap::new())
}

pub fn state(
    serial: u32,
    monitors: Vec<MonitorInfo>,
    logical_monitors: Vec<LogicalMonitorInfo>,
) -> CurrentState {
    (serial, monitors, logical_monitors, HashMap::new())
}

pub struct MockDisplayConfig {
    state: Arc<Mutex<CurrentState>>,
}

#[interface(name = "org.gnome.Mutter.DisplayConfig")]
impl MockDisplayConfig {
    async fn get_current_state(&self) -> CurrentState {
        self.state.lock().expect("mock state lock").clone()
    }
}

pub struct MockDisplay {
    pub connection: zbus::Connection,
    state: Arc<Mutex<CurrentState>>,
}

impl MockDisplay {
    pub async fn serve(
        address: &str,
        name: &'static str,
        initial: CurrentState,
    ) -> zbus::Result<MockDisplay> {
        let state = Arc::new(Mutex::new(initial));
        let connection = zbus::connection::Builder::address(address)?
            .name(name)?
            .serve_at(
                OBJECT_PATH,
                MockDisplayConfig {
                    state: Arc::clone(&state),
                },
            )?
            .build()
            .await?;
        Ok(MockDisplay { connection, state })
    }

    pub async fn set_and_notify(&self, next: CurrentState) -> zbus::Result<()> {
        {
            let mut guard = self.state.lock().expect("mock state lock");
            *guard = next;
        }
        self.notify().await
    }

    pub async fn notify(&self) -> zbus::Result<()> {
        self.connection
            .emit_signal(None::<&str>, OBJECT_PATH, INTERFACE, "MonitorsChanged", &())
            .await
    }
}
