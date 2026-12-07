use statsbar_core::bluetooth::{
    Adapter, BluetoothState, ConnectedDevice, Device, Power, device_icon,
};

const HCI0: &str = "/org/bluez/hci0";
const HCI1: &str = "/org/bluez/hci1";

fn adapter(path: &str, powered: bool) -> Adapter {
    Adapter {
        path: path.to_owned(),
        powered,
    }
}

fn device(address: &str, alias: &str, connected: bool, battery: Option<u8>) -> Device {
    Device {
        adapter: HCI0.to_owned(),
        address: address.to_owned(),
        alias: Some(alias.to_owned()),
        name: Some(alias.to_owned()),
        icon: Some("input-mouse".to_owned()),
        connected,
        battery_percent: battery,
    }
}

fn names(state: &BluetoothState) -> Vec<(&str, Option<u8>)> {
    state
        .devices
        .iter()
        .map(|device| (device.name.as_str(), device.battery_percent))
        .collect()
}

#[test]
fn connected_devices_with_and_without_battery_are_listed_by_name() {
    let headset = Device {
        icon: Some("audio-headset".to_owned()),
        ..device("02:00:00:00:00:02", "HK Headset", true, None)
    };
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, true)],
        &[
            device("02:00:00:00:00:01", "MX Anywhere 3", true, Some(60)),
            headset,
        ],
    );
    assert_eq!(state.power, Power::On);
    assert_eq!(
        state.devices,
        [
            ConnectedDevice {
                address: "02:00:00:00:00:02".to_owned(),
                name: "HK Headset".to_owned(),
                icon: "audio-headset-symbolic".to_owned(),
                battery_percent: None,
            },
            ConnectedDevice {
                address: "02:00:00:00:00:01".to_owned(),
                name: "MX Anywhere 3".to_owned(),
                icon: "input-mouse-symbolic".to_owned(),
                battery_percent: Some(60),
            },
        ]
    );
}

#[test]
fn paired_but_disconnected_devices_are_not_listed() {
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, true)],
        &[
            device("02:00:00:00:00:01", "MX Anywhere 3", true, Some(60)),
            device("02:00:00:00:00:03", "Onyx Studio", false, None),
        ],
    );
    assert_eq!(names(&state), [("MX Anywhere 3", Some(60))]);
}

#[test]
fn an_adapter_that_is_off_lists_nothing_and_reads_off() {
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, false)],
        &[device("02:00:00:00:00:01", "MX Anywhere 3", true, Some(60))],
    );
    assert_eq!(
        state,
        BluetoothState {
            power: Power::Off,
            devices: Vec::new(),
        }
    );
}

#[test]
fn without_an_adapter_bluetooth_is_unavailable() {
    assert_eq!(
        BluetoothState::from_objects(&[], &[device("02:00:00:00:00:01", "X", true, None)]),
        BluetoothState::unavailable()
    );
    assert_eq!(BluetoothState::unavailable().power, Power::Unavailable);
    assert!(BluetoothState::unavailable().devices.is_empty());
}

#[test]
fn only_devices_of_a_powered_adapter_count_and_one_powered_adapter_means_on() {
    let on_hci1 = Device {
        adapter: HCI1.to_owned(),
        ..device("02:00:00:00:00:09", "Elsewhere", true, None)
    };
    let orphan = Device {
        adapter: "/org/bluez/hci7".to_owned(),
        ..device("02:00:00:00:00:08", "Orphan", true, None)
    };
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, true), adapter(HCI1, false)],
        &[
            device("02:00:00:00:00:01", "MX Anywhere 3", true, None),
            on_hci1,
            orphan,
        ],
    );
    assert_eq!(state.power, Power::On);
    assert_eq!(names(&state), [("MX Anywhere 3", None)]);
}

#[test]
fn the_name_falls_back_from_alias_to_name_to_address() {
    let blank_alias = Device {
        alias: Some("  ".to_owned()),
        name: Some("Keyboard K380".to_owned()),
        ..device("02:00:00:00:00:04", "", true, None)
    };
    let nothing = Device {
        alias: None,
        name: None,
        ..device("02:00:00:00:00:05", "", true, None)
    };
    let state = BluetoothState::from_objects(&[adapter(HCI0, true)], &[blank_alias, nothing]);
    assert_eq!(
        names(&state),
        [("02:00:00:00:00:05", None), ("Keyboard K380", None)]
    );
}

#[test]
fn names_sort_case_insensitively_then_by_address() {
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, true)],
        &[
            device("02:00:00:00:00:02", "mouse", true, None),
            device("02:00:00:00:00:01", "Mouse", true, None),
            device("02:00:00:00:00:03", "Apple", true, None),
        ],
    );
    let addresses: Vec<&str> = state.devices.iter().map(|d| d.address.as_str()).collect();
    assert_eq!(
        addresses,
        [
            "02:00:00:00:00:03",
            "02:00:00:00:00:01",
            "02:00:00:00:00:02"
        ]
    );
}

#[test]
fn a_battery_above_100_is_clamped() {
    let state = BluetoothState::from_objects(
        &[adapter(HCI0, true)],
        &[device("02:00:00:00:00:01", "Mouse", true, Some(130))],
    );
    assert_eq!(names(&state), [("Mouse", Some(100))]);
}

#[test]
fn bluez_icons_map_to_themed_symbolic_icons() {
    for (bluez, themed) in [
        (Some("input-mouse"), "input-mouse-symbolic"),
        (Some("input-keyboard"), "input-keyboard-symbolic"),
        (Some("input-gaming"), "input-gaming-symbolic"),
        (Some("audio-headset"), "audio-headset-symbolic"),
        (Some("audio-headphones"), "audio-headphones-symbolic"),
        (Some("audio-card"), "audio-speakers-symbolic"),
        (Some("phone"), "phone-symbolic"),
        (Some("computer"), "bluetooth-symbolic"),
        (None, "bluetooth-symbolic"),
    ] {
        assert_eq!(device_icon(bluez), themed, "{bluez:?}");
    }
}
