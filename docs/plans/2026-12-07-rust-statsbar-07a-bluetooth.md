# Plan 07a — Bluetooth Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: subagent-driven-strict or executing-plans-strict. Tasks are `### Task N: <name>`; steps use `- [ ]`.

**Goal:** Show connected Bluetooth devices and their battery levels. This takes five pieces:
- a `statsbar-bluetooth` tray item showing an icon only, with the device rows in its menu;
- a Hub row and switch;
- IPC v4 `Page::Bluetooth` / `Event::Bluetooth(BluetoothState)`;
- a GTK4/libadwaita Bluetooth panel page;
- single-click support in the GNOME Shell extension.

All of it comes from BlueZ over the system bus, driven by D-Bus signals and never polled. Connecting a headset adds its row without a restart.

**Architecture:** This adds to the existing four-crate workspace and extension. It adds no dependencies and no daemon threads.
- `crates/core` gains:
  - a pure `bluetooth` module (`Adapter`, `Device`, `BluetoothState::from_objects`, `device_icon`);
  - `ReaderId::Bluetooth`, with `ReaderId::is_polled() == false`, so the timer never schedules it;
  - IPC v4.
- `crates/daemon` gains `bluez.rs` (`BluetoothWatch`). It holds:
  - six `zbus::MessageStream` match rules: `InterfacesAdded`, `InterfacesRemoved`, `PropertiesChanged` for `Adapter1`/`Device1`/`Battery1`, and `NameOwnerChanged` for `org.bluez`;
  - one `GetManagedObjects` read per change burst, on the daemon's existing system-bus connection, ticked by the main loop.
- `run.rs` holds the watch exactly while the item is shown or the page is watched (`Daemon::sync_bluetooth`). Dropping the watch removes its match rules.
- `crates/panel` adds `bluetooth_view`, `DevicesWidget`, `BluetoothWidgets` and a sixth tab.
- `extension` adds `'statsbar-bluetooth'` to `PAGE_ITEM_IDS`.

**Tech Stack:** Rust (edition 2024; workspace MSRV 1.85, daemon 1.87, panel 1.92) · `zbus` 5.19.0 (`MatchRule`, `MessageStream`, `fdo::ObjectManagerProxy`, all checked in `~/.cargo/registry/src/*/zbus-5.19.0` on 2026-12-07) · `futures-lite` 2.6.1 (`StreamExt::or`, `StreamExt::boxed_local`, `stream::BoxedLocal`, `future::poll_once`) · `serde` 1.0.229 · `gtk4` 0.11.5 + `libadwaita` 0.9.2 · GJS. No new dependencies.

**Branch:** `feature/bluetooth`

**Plan review:** Approved, round 2; rejected: none

---

## Confirmed Requirements

1. Plan 07 is split into **Plan 07a — Bluetooth** (this plan) and **Plan 07b — Displays**: Mutter `DisplayConfig` on a second, session-bus zbus connection, EDID diagonal, Hub rows. 07b is written right before it is executed. *(user, 2026-12-07)*
2. The Bluetooth tray item shows **an icon only**, with no `XAyatanaLabel`:
   - `bluetooth-active-symbolic` when an adapter is powered;
   - `bluetooth-disabled-symbolic` when every adapter is off;
   - `bluetooth-hardware-disabled-symbolic` when BlueZ or an adapter is missing.

   Its menu lists the connected devices with their battery. "Open details…" and a single left click open the Bluetooth page. *(user, 2026-12-07)*
3. Displays use Mutter's `display-name` for the name, and EDID only for the diagonal. They appear **only in the Hub**, one row per monitor: no panel page and no tray item. *(user, 2026-12-07; delivered by Plan 07b)*
4. Only **connected** devices on a **powered** adapter are listed, each with one battery level from `org.bluez.Battery1.Percentage`. There is no left/right/case split. *(roadmap Feature Map)*
5. Hardware target: this laptop's `hci0` with BlueZ 5.85. Verified on 2026-12-07:
   - `MX Anywhere 3 Mac` is connected with `Battery1.Percentage = 60` and `Icon = "input-mouse"`;
   - `HK Onyx Studio 8` is paired but not connected, with `Icon = "audio-card"` and no `Battery1`.

   *(roadmap Confirmed Requirement 5)*

## Decision Log

- Split 07a/07b, icon-only Bluetooth item, Mutter `display-name` for display names, and displays only in the Hub → not posted: this repository has no external issue tracker. They are recorded here and in the roadmap update (Task 7). The PR description repeats them.

## Scope Map

**Invariant:**
- BlueZ is read only while the Bluetooth item is shown or `Page::Bluetooth` is watched. When neither holds, `BluetoothWatch` is dropped, so the daemon holds none of its six match rules.
- While it is held, every adapter, device or battery change, and BlueZ appearing or leaving, leads to a fresh `GetManagedObjects` read, with no restart and no timer.
- Only connected devices on a powered adapter are listed.

| Path / Component | Status | Reason |
|---|---|---|
| `crates/core/src/bluetooth.rs` (`Power`, `Adapter`, `Device`, `ConnectedDevice`, `BluetoothState`, `device_icon`, `LOW_BATTERY_PERCENT`) | in (Task 1) | Pure reduction of BlueZ objects to what is shown |
| `crates/daemon/src/bluez.rs` (`BluetoothWatch`, `rules`, `parse_objects`, `is_relevant`) | in (Task 2) | The D-Bus boundary: subscription, advertising filter, coalescing, read with timeout |
| `crates/core/src/schedule.rs` (`ReaderId::Bluetooth`, `ReaderId::is_polled`, `interval_nanos`) | in (Task 3) | One more item, never on the timer |
| `crates/daemon/src/config.rs` (`Items::bluetooth`, `shown`, `set_shown`, `update_text`) | in (Task 3) | Show/hide persistence (`default = true`) |
| `crates/daemon/src/app.rs` (`READERS`, `slot`, arrays, `BluetoothLabel`, `record_bluetooth`, `bluetooth()`, `bluetooth_needs_read`, `forget`, `forget_label`, `overview`, `rows`) | in (Task 3) | State, label changes, and "read now" for an unpolled reader |
| `crates/daemon/src/summary.rs` (`bluetooth_rows`, `bluetooth_title`, `Overview::bluetooth`, `hub_rows`) | in (Task 3) | Menu rows, title, Hub row |
| `crates/daemon/src/tray.rs` (`metric_icon`, `bluetooth_icon`, `bluetooth_look`, `label_guide`, `BLUETOOTH_MENU_ROWS`, `reserved_rows`, `name`, `statsbar-bluetooth`) | in (Task 3) | The tray item |
| `crates/daemon/src/run.rs` (`Readers::close`, `Daemon::sample`, `Daemon.items`) | in (Task 3) | Exhaustive arms. Bluetooth is never sampled |
| `crates/core/src/ipc.rs` (`PROTOCOL_VERSION = 4`, `Page::Bluetooth`, `Event::Bluetooth`) | in (Task 4) | Wire format |
| `crates/daemon/src/{app,launch,pages,run}.rs` (`PAGES`, `readers_of`, `pages_for_reader`, `menu_page_of`, `page_arg`, `Pages::{refresh,close}`, `page_slot`, `published`, `sync_bluetooth`, `read_bluetooth`, `show_bluetooth`, `Wake::Bluetooth*`, `publish`) | in (Task 4) | Watch lifecycle, signal wake, publish, Refresh |
| `crates/panel/src/{cli,window}.rs` (`--page bluetooth`, `page_name`, `page_of_name`, `Event::Bluetooth` arm) | in (Task 4 compile and CLI; Task 5 widgets) | Panel accepts the new page |
| `crates/panel/src/{view,widgets,window}.rs` (`BluetoothView`, `DeviceRow`, `bluetooth_view`, `DevicesWidget`, `BluetoothWidgets`, sixth tab) | in (Task 5) | The page |
| `extension/statsbar@matrixi.github.io/clicks.js` (`PAGE_ITEM_IDS`) | in (Task 6) | Single left click opens the page |
| `docs/plans/2026-11-16-rust-statsbar-roadmap.md`, `docs/spikes/2026-12-07-07a-bluetooth-e2e.md` | in (Task 7) | Record Plan 06 done, the 07a/07b split and decisions, and live evidence |
| Paired but disconnected devices, connect/disconnect actions, scanning | out (follow-up: not in the roadmap's Feature Map; outside requested scope) | Upstream lists connected devices only |
| GATT Battery Service read for devices without `Battery1`, left/right/case levels | out (roadmap Feature Map: "One level per device; no left/right/case") | BlueZ's `Battery1` is the only source |
| Low-battery notifications for Bluetooth devices | out (follow-up: Plan 08 covers CPU and phones only; outside requested scope) | — |
| Displays (Mutter, EDID, Hub rows) | out (Plan 07b, user decision 2026-12-07) | Independent subsystem on the session bus |

## Impact Map

| Changed Shared Symbol | Caller / Consumer | Before / After | Status |
|---|---|---|---|
| `statsbar_core::schedule::ReaderId` (adds `Bluetooth`), `interval_nanos` | Exhaustive matches in `crates/daemon/src/{app,config,tray,run}.rs`; `crates/core/tests/schedule.rs`; `crates/daemon/tests/{app,app_pages,config,tray}.rs` | `READERS` 6 → 7, the per-reader arrays 6 → 7. `interval_nanos` returns `None` for an unpolled id; polled ids are unchanged | intended (Task 3; `schedule.rs` test `bluetooth_is_never_on_the_timer`, and the existing cadence tests pin the polled ids) |
| `crates/daemon/src/config.rs` `Items` (adds `bluetooth: bool`, default `true`) | `crates/daemon/tests/{app,config,summary,tray}.rs` literals; `daemon_ipc.rs` configs | Old files without the key parse as `true`. `update_text` writes `bluetooth`. Test literals and the `ALL_HIDDEN`/`CPU_SHOWN`/net-page configs gain `bluetooth = false` | intended (Task 3, `tests/config.rs`) |
| `crates/daemon/src/summary.rs` `Overview` (adds `bluetooth`), `hub_rows` | `app.rs::overview`, `Hub::new`, `tests/{summary,app,tray}.rs` | With default items the Hub gains a `Bluetooth —` row, then `Bluetooth 1 connected`/`Bluetooth off`/`Bluetooth unavailable` | intended (Task 3, `tests/summary.rs`, `tests/app.rs`, `tests/tray.rs`) |
| Hub menu (`tray.rs::Hub::menu`) | The desktop | Gains a `Show Bluetooth` switch after `Show GPU` | intended (Task 3, `tests/tray.rs`) |
| `statsbar_core::ipc::PROTOCOL_VERSION` 3 → 4, `Page::Bluetooth`, `Event::Bluetooth` | `crates/daemon/src/ipc.rs`, `crates/panel/src/link.rs`, `crates/daemon/tests/{protocol,ipc,ipc_accept_failure,daemon_ipc}.rs`, `crates/panel/tests/link.rs` | A v3 panel is rejected with `version_mismatch` | intended (Task 4) |
| `Page` exhaustive matches: `app.rs::{readers_of,pages_for_reader,menu_page_of}`, `run.rs::{page_slot,publish}`, `pages.rs::{refresh,close}`, `launch.rs::page_arg`, `panel/window.rs::{page_name,page_of_name}`, `panel/cli.rs` | Same files' tests | `PAGES` 5 → 6, `published` 5 → 6 | intended (Task 4, `tests/app_pages.rs`, `panel/tests/cli.rs`) |
| `MetricItem::menu` for `ReaderId::Bluetooth` | The desktop | Task 3: rows only, because `menu_page_of` is `None`. From Task 4: "Open details…", separator, 6 reserved rows | intended (Task 4, `tests/tray.rs`) |
| `extension/.../clicks.js` `PAGE_ITEM_IDS` | `extension.js`, `extension/tests/clicks.test.js` | Adds `'statsbar-bluetooth'` | intended (Task 6) |
| The daemon's system-bus connection (`run.rs::connect_system_bus`) | `ProfileWatch`, `NetworkWatch` | Unchanged. It gains up to six match rules while Bluetooth is read. zbus applies back-pressure to the shared socket reader while a stream is full, and the loop drains the Bluetooth stream on every pass | unchanged (`daemon_ipc.rs` Bluetooth test pins the rule count and the thread invariant) |

## Existing Data & States

- **`config.toml` without `bluetooth`:** `#[serde(default)]` makes it `true`, so the item appears after the upgrade. `update_text` writes the key and keeps `[network]` and unknown tables (Task 3, `tests/config.rs`).
- **BlueZ not running or no adapter at start:**
  - `BluetoothWatch::start` still succeeds, because match rules do not need the name to exist;
  - `read` fails, and the item shows `bluetooth-hardware-disabled-symbolic`, "Bluetooth unavailable";
  - the error is logged once per outage;
  - BlueZ appearing later raises `NameOwnerChanged`, which triggers a read (Tasks 2 and 4).
- **BlueZ stops while watched:** `NameOwnerChanged` arrives and the read fails, giving `Power::Unavailable` (Task 2 integration test).
- **Adapter switched off with devices still `Connected`:** no devices are listed and power is `Off` (Task 1).
- **Paired, disconnected devices (`HK Onyx Studio 8`) and GATT objects under a device:** not listed. GATT `PropertiesChanged` does not match any rule, so it causes no read (Tasks 1 and 2).
- **Bluetooth discovery flooding `Device1` `PropertiesChanged` (`RSSI`, `TxPower`, `ManufacturerData`, `ServiceData`, `AdvertisingFlags`, `AdvertisingData`):** `is_relevant` drops `Device1` `PropertiesChanged` signals whose changed keys are all advertising-only and that have no invalidated keys, so discovery does not trigger `GetManagedObjects` reads (Task 2 unit and integration tests).
- **Device with `Battery1.Percentage` above 100:** clamped to 100 (Task 1).
- **Device without `Address` or `Adapter`:** skipped (Task 2).
- **Device without `Alias` or with a blank one:** falls back to `Name`, then to the address (Task 1).
- **A burst of signals, such as a headset connecting with its battery and properties:** queued messages are drained, and one read answers them (Task 2).
- **Hidden item, page opened, closed, then reopened:**
  - opening the page reads at once (`bluetooth_needs_read`) and publishes;
  - closing it drops the watch and the state;
  - reopening it reads at once again even though `set_page_open` kept `last_read_nanos`, because `bluetooth` is `None` (Task 3 `app.rs` test, Task 4 `daemon_ipc.rs` test).
- **Hidden item shown via the Hub while its page is already open:** `show_item` populates the new tray item immediately from the cached `BluetoothState` via `refresh_item`, so it does not stay blank until the next BlueZ signal (Task 4 `run.rs` and `daemon_ipc.rs` test).
- **Shown item, page opened:** the page gets the current state at once (`sync_bluetooth` publishes when `published` is empty). Nothing is reread (Task 4 `daemon_ipc.rs` test).
- **Refresh on the Bluetooth page:** `App::refresh` clears `last_read_nanos` and the next pass rereads. The 0.5 s throttle applies (Task 3 test, Task 4 wiring).
- **No system bus (as in most `daemon_ipc.rs` sessions):** the state is `Unavailable` and no watch is held (Task 4).
- **Old `statsbar-panel` (v3) against the new daemon:** rejected with `version_mismatch` (Task 4).

## Global Constraints

- Follow the global user rules and the [roadmap's](2026-11-16-rust-statsbar-roadmap.md) Global Constraints.
- **Core purity (`scripts/check-core-purity.sh`):** `crates/core/src/bluetooth.rs` does no I/O and depends only on `serde`.
- **Daemon threads:** none added. The tests assert exactly `["async-io", "statsbar-worker", "statsbard", "statsbard"]` (`blocking-*` excluded), including with BlueZ watched.
- **Every D-Bus call is bounded:**
  - `BluetoothWatch::start` runs under `bounded(.., SETUP_TIMEOUT, ..)`;
  - `read` under `READ_TIMEOUT` = 2 s, the same as `nm.rs`;
  - signal queues hold at most `MAX_QUEUED` = 64 per rule.
- **No polling:** `ReaderId::Bluetooth` never appears in `App::due` or `next_wake_nanos`.
- **Lints and MSRV:** `unsafe_code = "forbid"` and `clippy::all = "deny"`. `Option::is_none_or` (1.82) is used only in `crates/daemon` (MSRV 1.87).
- **Formatting:** run `cargo fmt` (without `--all`, which would reformat vendored `ksni`) and check with `cargo fmt --check` in every Rust task's pass step.
- **Verification command:** `./scripts/check.sh`.
- **Commit policy:** commit only when asked. Tasks end with `Ready to commit: <files> — "<message>"`. Author `Linh Nguyen <114322429+Matrix-I@users.noreply.github.com>`, signed, with no co-author trailers.

## Technical Defaults

- **Unpolled reader (`ReaderId::is_polled`):** the item, Hub switch and config key reuse the `ReaderId` machinery, and the timer skips the reader. Making Bluetooth a separate concept would duplicate show/hide, config and tray plumbing.
- **Signals as triggers, not patches:** every matching signal causes one full `GetManagedObjects` read (dozens of objects, local). This is simpler and cannot drift from BlueZ, unlike merging `PropertiesChanged` bodies.
- **Match rules filter by `arg0`, and `is_relevant` drops advertising noise:** the rules filter on the interface (`Adapter1`, `Device1`, `Battery1`), so GATT characteristic notifications (for example a mouse's battery characteristic) never wake the loop. Because `arg0` cannot filter by property key and Bluetooth discovery floods `Device1` `PropertiesChanged` with `RSSI`, `TxPower`, `ManufacturerData`, `ServiceData`, `AdvertisingFlags`, and `AdvertisingData`, `is_relevant` drops any `Device1` `PropertiesChanged` whose changed keys are all in that set and that has no invalidated keys. `MAX_QUEUED = 64` absorbs short discovery bursts before the loop drains them.
- **Icons:** every icon was found in Yaru on 2026-12-07.
  - Item, initial: `bluetooth-symbolic`. Status: `bluetooth-active-symbolic`, `bluetooth-disabled-symbolic`, `bluetooth-hardware-disabled-symbolic`.
  - Devices map BlueZ `Icon` to:
    - `input-mouse`, `input-keyboard`, `input-gaming`, `audio-headset`, `audio-headphones` → the same name plus `-symbolic`;
    - `audio-card` → `audio-speakers-symbolic`;
    - `phone` → `phone-symbolic`;
    - anything else → `bluetooth-symbolic`.
  - Panel tab: `bluetooth-active-symbolic`.
- **Text:**
  - Menu device row: `"{name} · {n} %"`, or `"{name}"` without a battery.
  - Empty states: `No connected devices` / `Bluetooth is off` / `Bluetooth unavailable`.
  - Title and Hub row: `Bluetooth {n} connected` / `Bluetooth off` / `Bluetooth unavailable`.
  - Panel battery `"{n}%"`, in the `Bad` tone at or below 20 % (upstream's red threshold). A missing battery shows `—` in the `Dim` tone.
- **`BLUETOOTH_MENU_ROWS = 6`:** more devices than that still show. Extra rows are appended, which only renumbers menu ids beyond six devices.
- **Sorting:** by name, case-insensitive, then by address, so the order is stable across reads.

## Risks & Rollback

| Risk | Mitigation | Revert |
|---|---|---|
| A stuck Bluetooth stream blocks zbus's socket reader for the whole system connection, NM and power profiles included | The loop polls `next_change` on every pass, drops advertising-only `Device1` `PropertiesChanged` signals (`RSSI`, `TxPower`, `ManufacturerData`, `ServiceData`, `AdvertisingFlags`, `AdvertisingData`) without triggering reads, and drains bursts. The watch is dropped as soon as nothing shows Bluetooth. Each queue holds at most 64 | Hide the item in the Hub, or revert `feature/bluetooth` |
| `BluetoothWatch::start` fails (transient bus error or timeout) | Logged once and shown as `Unavailable`. Not retried until the item is hidden and shown again, a hidden item's page is opened, or Refresh is clicked (same policy as NetworkManager) | Toggle Bluetooth in the Hub, click Refresh, or restart `statsbard` |
| `bluetoothd` restarts and loses objects | `NameOwnerChanged` triggers a read, giving `Unavailable`, then `On` when it returns | — |
| A sixth tab in a 360 px `ViewSwitcherPolicy::Narrow` switcher is cramped | Task 7 inspects it live and records it | Raise `WIDTH` in `window.rs` |
| Protocol 3 → 4 rejects a running older panel | `version_mismatch` with a restart message | Revert the branch |
| A seventh tray item widens the panel at 125 % scale (roadmap risk) | Icon only, no label. It can be hidden in the Hub | `bluetooth = false` |
| Live check of connecting a headset needs hardware and the user | Task 7 runs it with the user present. Without the speaker, the run reconnects the mouse | Report it as unverified if neither is possible |

---

### Task 1: Core — Bluetooth state from BlueZ objects

**Type:** feature
**Test level:** unit (`cargo test -p statsbar-core --test bluetooth`)
**Files:**
- Create `crates/core/src/bluetooth.rs`
- Modify `crates/core/src/lib.rs` (module list, lines 7–22: add `pub mod bluetooth;` after `pub mod battery;`)
- Create `crates/core/tests/bluetooth.rs`

**Interfaces:**
- Consumes: `serde::{Deserialize, Serialize}`
- Produces:
  - `statsbar_core::bluetooth::LOW_BATTERY_PERCENT: u8 = 20`
  - `enum Power { Unavailable, Off, On }` (`Serialize`, `Deserialize`, snake_case)
  - `struct Adapter { pub path: String, pub powered: bool }`
  - `struct Device { pub adapter: String, pub address: String, pub alias: Option<String>, pub name: Option<String>, pub icon: Option<String>, pub connected: bool, pub battery_percent: Option<u8> }` (`Default`)
  - `struct ConnectedDevice { pub address: String, pub name: String, pub icon: String, pub battery_percent: Option<u8> }` (serde)
  - `struct BluetoothState { pub power: Power, pub devices: Vec<ConnectedDevice> }` (serde)
  - `BluetoothState::unavailable() -> BluetoothState`
  - `BluetoothState::from_objects(adapters: &[Adapter], devices: &[Device]) -> BluetoothState`
  - `fn device_icon(bluez_icon: Option<&str>) -> &'static str`

- [ ] **Step 1.1: Write the failing tests** in `crates/core/tests/bluetooth.rs`:

```rust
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
        &[device("02:00:00:00:00:01", "MX Anywhere 3", true, Some(60)), headset],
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
        ["02:00:00:00:00:03", "02:00:00:00:00:01", "02:00:00:00:00:02"]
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
```

- [ ] **Step 1.2: Run and expect FAIL.**
  - Command: `cargo test -p statsbar-core --test bluetooth`.
  - Expected: a compile error, `unresolved import statsbar_core::bluetooth`.

- [ ] **Step 1.3: Implement** `crates/core/src/bluetooth.rs`:

```rust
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
```

Then add `pub mod bluetooth;` after `pub mod battery;` in `crates/core/src/lib.rs`.

- [ ] **Step 1.4: Run and expect PASS.**
  - Commands: `cargo fmt`, `cargo test -p statsbar-core --test bluetooth`, and `./scripts/check-core-purity.sh`.
  - Expected: 9 passed, then `core purity: ok`.

- [ ] **Step 1.5:** Ready to commit: `crates/core/src/bluetooth.rs crates/core/src/lib.rs crates/core/tests/bluetooth.rs` — "feat(core): reduce BlueZ objects to the connected devices and power state"

---

### Task 2: Daemon — `BluetoothWatch` over BlueZ signals

**Type:** feature
**Test level:**
- unit: `parse_objects`, `rules`, and `is_relevant`;
- integration against a private `dbus-daemon` with a mock BlueZ (`cargo test -p statsbard --test bluez`).

**Files:**
- Create `crates/daemon/src/bluez.rs`
- Modify `crates/daemon/src/lib.rs` (module list: add `pub mod bluez;` after `pub mod autostart;`)
- Create `crates/daemon/tests/mock_bluez/mod.rs` (shared with Task 4's `daemon_ipc.rs`)
- Create `crates/daemon/tests/bluez.rs`

**Interfaces:**
- Consumes:
  - `statsbar_core::bluetooth::{Adapter, BluetoothState, Device}`;
  - `zbus::{Connection, MatchRule, MessageStream, Message}`;
  - `zbus::fdo::{ManagedObjects, ObjectManagerProxy}`;
  - `zbus::message::Type`;
  - `zbus::proxy::CacheProperties`;
  - `futures_lite::{future, stream::BoxedLocal, StreamExt}`;
  - `async_io::Timer`.
- Produces:
  - `statsbard::bluez::DESTINATION: &str = "org.bluez"`
  - `statsbard::bluez::READ_TIMEOUT: Duration` (2 s)
  - `pub fn rules(destination: &'static str) -> zbus::Result<Vec<MatchRule<'static>>>`
  - `pub fn parse_objects(objects: &ManagedObjects) -> (Vec<Adapter>, Vec<Device>)`
  - `pub fn is_relevant(message: &zbus::Message) -> bool`
  - `pub struct BluetoothWatch`
  - `BluetoothWatch::start(connection: &zbus::Connection) -> zbus::Result<BluetoothWatch>` (async)
  - `BluetoothWatch::start_at(connection: &zbus::Connection, destination: &'static str) -> zbus::Result<BluetoothWatch>` (async)
  - `BluetoothWatch::next_change(&mut self) -> Option<()>` (async)
  - `BluetoothWatch::read(&self, connection: &zbus::Connection) -> zbus::Result<BluetoothState>` (async)
  - `BluetoothWatch::read_with_timeout(&self, connection: &zbus::Connection, timeout: Duration) -> zbus::Result<BluetoothState>` (async)

- [ ] **Step 2.1: Write the shared mock** `crates/daemon/tests/mock_bluez/mod.rs`:

```rust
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
```

- [ ] **Step 2.2: Write the failing tests** in `crates/daemon/tests/bluez.rs`:

```rust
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

fn objects(list: Vec<(&str, Vec<(&str, Vec<(&str, OwnedValue)>)>)>) -> ManagedObjects {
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
            vec![("org.bluez.Adapter1", vec![("Powered", OwnedValue::from(true))])],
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
                ("org.bluez.Battery1", vec![("Percentage", OwnedValue::from(60u8))]),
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
                ("org.bluez.Battery1", vec![("Percentage", OwnedValue::from(60u32))]),
            ],
        ),
        // No address: skipped.
        (
            "/org/bluez/hci0/dev_bad",
            vec![("org.bluez.Device1", vec![("Adapter", path("/org/bluez/hci0"))])],
        ),
        // No adapter: skipped.
        (
            "/org/bluez/hci0/dev_02_00_00_00_00_07",
            vec![("org.bluez.Device1", vec![("Address", text("02:00:00:00:00:07"))])],
        ),
        // A GATT object is neither.
        (
            "/org/bluez/hci0/dev_02_00_00_00_00_01/service000a/char000b",
            vec![("org.bluez.GattCharacteristic1", vec![("UUID", text("2a19"))])],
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
        server.at(HEADSET, mock_bluez::headset()).await.expect("add");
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
```

- [ ] **Step 2.3: Run and expect FAIL.**
  - Command: `cargo test -p statsbard --test bluez`.
  - Expected: a compile error, `unresolved import statsbard::bluez`.

- [ ] **Step 2.4: Implement** `crates/daemon/src/bluez.rs`:

```rust
//! Bluetooth from BlueZ on the system bus. BlueZ publishes its adapters, devices and batteries
//! through `org.freedesktop.DBus.ObjectManager` at `/`, so one `GetManagedObjects` call reads
//! them all. Signals only say that something changed: an object added or removed, a property of
//! an adapter, device or battery, or BlueZ starting or stopping. Each burst of them is answered
//! with one fresh read, so no state is ever patched from a signal body.
//!
//! The streams live on the daemon's system connection, whose executor the main loop ticks. zbus
//! holds back that connection's socket reader while a stream's queue is full, so the loop must
//! keep calling `next_change`, and drop the watch as soon as nothing shows Bluetooth.

use std::collections::HashMap;
use std::io;
use std::time::Duration;

use async_io::Timer;
use futures_lite::stream::BoxedLocal;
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
/// Signals queued per rule. One is enough to trigger a read, and 64 absorbs short discovery
/// bursts before the loop drains them.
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

/// A subscription to BlueZ's changes. Dropping it removes its match rules from the bus.
pub struct BluetoothWatch {
    destination: &'static str,
    /// Local: the daemon's loop is single-threaded, so the streams need not be `Send`.
    changes: BoxedLocal<zbus::Result<Message>>,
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
        let mut changes: Option<BoxedLocal<zbus::Result<Message>>> = None;
        for rule in rules(destination)? {
            let stream =
                MessageStream::for_match_rule(rule, connection, Some(MAX_QUEUED)).await?;
            changes = Some(match changes {
                None => stream.boxed_local(),
                Some(earlier) => earlier.or(stream).boxed_local(),
            });
        }
        let changes = changes.ok_or_else(|| {
            zbus::Error::from(io::Error::other("no BlueZ match rule was built"))
        })?;
        Ok(BluetoothWatch {
            destination,
            changes,
        })
    }

    /// Waits for a relevant change (dropping advertising-only `Device1` `PropertiesChanged`
    /// signals), then takes every change already queued with it, so one read answers a burst.
    /// A stream error counts as relevant. `None` once the subscription has ended, which only
    /// happens when the connection does.
    pub async fn next_change(&mut self) -> Option<()> {
        loop {
            let item = self.changes.next().await?;
            let relevant = match item {
                Ok(message) => is_relevant(&message),
                Err(_) => true,
            };
            if relevant {
                while let Some(Some(_)) = future::poll_once(self.changes.next()).await {}
                return Some(());
            }
        }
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
            proxy.get_managed_objects().await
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
```

Add `pub mod bluez;` after `pub mod autostart;` in `crates/daemon/src/lib.rs`.

- [ ] **Step 2.5: Run and expect PASS.**
  - Commands: `cargo fmt`, `cargo test -p statsbard --test bluez`, then `cargo clippy -p statsbard --all-targets -- -D warnings`.
  - Expected: 5 passed, no warnings.

- [ ] **Step 2.6:** Ready to commit: `crates/daemon/src/bluez.rs crates/daemon/src/lib.rs crates/daemon/tests/bluez.rs crates/daemon/tests/mock_bluez/mod.rs` — "feat(daemon): watch BlueZ over D-Bus signals and read its objects on change"

---

### Task 3: The Bluetooth item — reader id, config, app state, rows, tray item

**Type:** feature
**Test level:** unit (`cargo test -p statsbar-core --test schedule`, `cargo test -p statsbard --test app --test app_pages --test config --test summary --test tray`)
**Files:**
- Modify `crates/core/src/schedule.rs` (lines 13–46)
- Modify `crates/core/tests/schedule.rs` (append a test)
- Modify `crates/daemon/src/config.rs` (lines 40–88, 126–136)
- Modify `crates/daemon/src/app.rs`:
  - lines 4–16: imports;
  - 18–26: `READERS`;
  - 84–90: after `BatteryLabel`;
  - 111–191: `App`, `slot`, `App::new`;
  - 193–201: after `is_read`;
  - 262–293: `forget`, `forget_label`;
  - after 392: `record_bluetooth`;
  - 421–454: accessors, `overview`, `rows`.
- Modify `crates/daemon/src/summary.rs` (lines 3–12, after 146, 172–222)
- Modify `crates/daemon/src/tray.rs` (lines 13–16, 25–36, 60–70, 92–118, 144–167, after `network_look` (ends at 342))
- Modify `crates/daemon/src/run.rs`:
  - lines 186–198: `Readers::close`;
  - 223: `items`;
  - 265: `items:` initialiser;
  - 508–579: `sample`.
- Modify tests:
  - `crates/daemon/tests/app.rs`: `ReaderId` import at line 5; `Items` literal at line 89; `every_item_is_due_at_start_in_hub_order` at lines 198–203; hub-row list at 375–384; new tests;
  - `crates/daemon/tests/config.rs`: lines 175–208; new test;
  - `crates/daemon/tests/summary.rs`: lines 115–122, 141–150, 152–159, 166–173, 292–299; new tests;
  - `crates/daemon/tests/tray.rs`: lines 10–24, 63–78, 87–97, 113–124, 151–169, 201–226; new tests;
  - `crates/daemon/tests/daemon_ipc.rs`: lines 402–403, 679.

**Interfaces:**
- Consumes: `statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power}` (Task 1)
- Produces:
  - `ReaderId::Bluetooth`; `ReaderId::is_polled(self) -> bool`
  - `Items { …, pub bluetooth: bool }`
  - `statsbard::app::BluetoothLabel { pub power: Power, pub connected: usize }`, `BluetoothLabel::of(state: &BluetoothState) -> BluetoothLabel`
  - `App::record_bluetooth(&mut self, now_nanos: u64, state: BluetoothState) -> Option<BluetoothLabel>`
  - `App::bluetooth(&self) -> Option<&BluetoothState>`
  - `App::bluetooth_needs_read(&self) -> bool`
  - `summary::bluetooth_rows(state: &BluetoothState) -> Vec<String>`; `summary::bluetooth_title(label: BluetoothLabel) -> String`; `Overview::bluetooth: Entry<&'a BluetoothState>`
  - `tray::BLUETOOTH_MENU_ROWS: usize = 6`; `tray::bluetooth_icon(power: Power) -> &'static str`; `tray::bluetooth_look(label: BluetoothLabel) -> Look`

- [ ] **Step 3.1: Write the failing tests.**

Append to `crates/core/tests/schedule.rs`:

```rust
#[test]
fn bluetooth_is_never_on_the_timer() {
    assert!(!ReaderId::Bluetooth.is_polled());
    for id in [
        ReaderId::Cpu,
        ReaderId::Memory,
        ReaderId::Battery,
        ReaderId::Fan,
        ReaderId::Network,
        ReaderId::Gpu,
    ] {
        assert!(id.is_polled(), "{id:?}");
    }
    for (visible, page_open, power_saver) in [
        (true, false, false),
        (false, true, false),
        (true, true, true),
    ] {
        let state = reader(ReaderId::Bluetooth, visible, page_open, None);
        assert_eq!(interval_nanos(&state, power_saver), None);
        assert!(due(u64::MAX, power_saver, &[state]).is_empty());
        assert_eq!(next_wake_nanos(power_saver, &[state]), None);
    }
}
```

In `crates/daemon/tests/config.rs`:
- in `saving_writes_every_item_key`, add `bluetooth: true,` after `gpu: false,` in the `Items` literal;
- add `("bluetooth", true),` after `("gpu", false),` in the expected list;
- append:

```rust
#[test]
fn missing_bluetooth_key_defaults_to_true_and_update_text_writes_it() {
    let parsed = config::parse("[items]\ngpu = false\n").expect("valid");
    assert!(parsed.items.bluetooth);
    let mut cfg = Config::default();
    cfg.items.bluetooth = false;
    let updated = config::update_text("[network]\npublic_ip = false\n", &cfg).expect("update");
    let reparsed = config::parse(&updated).expect("reparse");
    assert!(!reparsed.items.bluetooth);
    assert!(!reparsed.network.public_ip);
}
```

In `crates/daemon/tests/app.rs`:
- add `Bluetooth` to the `use statsbar_core::schedule::ReaderId::{…}` import at line 5;
- add `bluetooth: false,` after `gpu: false,` in the `Items` literal of `a_hidden_item_is_never_read` (line 89);
- update `every_item_is_due_at_start_in_hub_order` (lines 198–203) so `app.due(0)` equals the polled readers (`READERS.into_iter().filter(|id| id.is_polled()).collect::<Vec<_>>()`), `READERS` includes `Bluetooth` last (`[Cpu, Memory, Battery, Fan, Network, Gpu, Bluetooth]`), and `assert!(app.bluetooth_needs_read())`;
- add `"Bluetooth —",` after `"GPU —",` in `the_overview_has_a_dash_for_shown_items_without_a_value`;
- add `use statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power};` and `use statsbard::app::BluetoothLabel;` to the imports;
- append:

```rust
fn bluetooth(power: Power, batteries: &[Option<u8>]) -> BluetoothState {
    BluetoothState {
        power,
        devices: batteries
            .iter()
            .enumerate()
            .map(|(index, &battery_percent)| ConnectedDevice {
                address: format!("02:00:00:00:00:0{index}"),
                name: format!("Device {index}"),
                icon: "input-mouse-symbolic".to_owned(),
                battery_percent,
            })
            .collect(),
    }
}

#[test]
fn bluetooth_is_read_when_needed_never_by_the_timer_and_relabels_on_power_or_count() {
    let mut app = only(&[ReaderId::Bluetooth]);
    assert!(app.bluetooth_needs_read(), "a shown item reads at once");
    assert_eq!(app.next_wake_nanos(), None, "BlueZ signals, not the timer");
    assert!(app.due(u64::MAX).is_empty());

    assert_eq!(
        app.record_bluetooth(0, bluetooth(Power::On, &[Some(60)])),
        Some(BluetoothLabel {
            power: Power::On,
            connected: 1,
        })
    );
    assert!(!app.bluetooth_needs_read());
    assert_eq!(app.rows(ReaderId::Bluetooth), ["Device 0 · 60 %"]);

    assert_eq!(
        app.record_bluetooth(SECOND, bluetooth(Power::On, &[Some(55)])),
        None,
        "a battery change redraws rows, not the item"
    );
    assert_eq!(app.rows(ReaderId::Bluetooth), ["Device 0 · 55 %"]);

    assert_eq!(
        app.record_bluetooth(2 * SECOND, bluetooth(Power::Off, &[])),
        Some(BluetoothLabel {
            power: Power::Off,
            connected: 0,
        })
    );
    assert_eq!(app.rows(ReaderId::Bluetooth), ["Bluetooth is off"]);
    assert_eq!(
        summary::hub_rows(&app.overview()),
        ["Bluetooth off"],
        "the hub follows"
    );

    // The page's Refresh asks for a read on the next pass.
    app.set_page_open(ReaderId::Bluetooth, true);
    assert!(app.refresh(ReaderId::Bluetooth, 3 * SECOND));
    assert!(app.bluetooth_needs_read());

    // Hidden with its page closed: nothing is read and the state goes.
    app.set_page_open(ReaderId::Bluetooth, false);
    app.toggle(ReaderId::Bluetooth);
    assert!(!app.is_read(ReaderId::Bluetooth));
    assert!(!app.bluetooth_needs_read());
    assert_eq!(app.bluetooth(), None);
}

#[test]
fn a_hidden_bluetooth_items_page_reads_on_open_forgets_on_close_and_reads_on_reopen() {
    let mut app = only(&[]);
    assert!(!app.bluetooth_needs_read());
    app.set_page_open(ReaderId::Bluetooth, true);
    assert!(app.bluetooth_needs_read());
    app.record_bluetooth(0, bluetooth(Power::On, &[None]));
    assert!(!app.bluetooth_needs_read());
    assert_eq!(app.rows(ReaderId::Bluetooth), ["Device 0"]);
    app.set_page_open(ReaderId::Bluetooth, false);
    assert_eq!(app.bluetooth(), None);
    assert!(!app.bluetooth_needs_read());
    // Reopening keeps `last_read_nanos`, but `forget` cleared `bluetooth`, so it reads again.
    app.set_page_open(ReaderId::Bluetooth, true);
    assert!(app.bluetooth_needs_read());
    app.record_bluetooth(SECOND, bluetooth(Power::On, &[Some(70)]));
    assert!(!app.bluetooth_needs_read());
    assert_eq!(app.rows(ReaderId::Bluetooth), ["Device 0 · 70 %"]);
}
```

`only` is the existing helper in `tests/app.rs` (lines 13–25).

In `crates/daemon/tests/summary.rs`:
- add `bluetooth: Entry::Hidden,` after the `gpu:` field of the `Overview` literals at lines 115–122, 166–173 and 292–299 (the `waiting` literal at 302 uses `..overview`);
- add `"Bluetooth —"` after `"GPU —"` in `a_shown_metric_without_a_value_yet_reads_a_dash`;
- add `bluetooth: false,` to the `only_fan` literal;
- add `use statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power};` and `use statsbard::app::BluetoothLabel;` and `bluetooth_rows, bluetooth_title` to the `statsbard::summary` import;
- append:

```rust
fn device(name: &str, battery_percent: Option<u8>) -> ConnectedDevice {
    ConnectedDevice {
        address: "02:00:00:00:00:01".to_owned(),
        name: name.to_owned(),
        icon: "input-mouse-symbolic".to_owned(),
        battery_percent,
    }
}

#[test]
fn bluetooth_rows_list_devices_or_say_why_there_are_none() {
    let on = BluetoothState {
        power: Power::On,
        devices: vec![device("HK Headset", None), device("MX Anywhere 3", Some(60))],
    };
    assert_eq!(bluetooth_rows(&on), ["HK Headset", "MX Anywhere 3 · 60 %"]);
    let empty = BluetoothState {
        power: Power::On,
        devices: Vec::new(),
    };
    assert_eq!(bluetooth_rows(&empty), ["No connected devices"]);
    let off = BluetoothState {
        power: Power::Off,
        devices: Vec::new(),
    };
    assert_eq!(bluetooth_rows(&off), ["Bluetooth is off"]);
    assert_eq!(
        bluetooth_rows(&BluetoothState::unavailable()),
        ["Bluetooth unavailable"]
    );
}

#[test]
fn the_bluetooth_title_and_hub_row_name_the_state() {
    for (power, connected, expected) in [
        (Power::On, 2, "Bluetooth 2 connected"),
        (Power::On, 0, "Bluetooth 0 connected"),
        (Power::Off, 0, "Bluetooth off"),
        (Power::Unavailable, 0, "Bluetooth unavailable"),
    ] {
        assert_eq!(
            bluetooth_title(BluetoothLabel { power, connected }),
            expected
        );
    }
    let state = BluetoothState {
        power: Power::On,
        devices: vec![device("MX Anywhere 3", Some(60))],
    };
    let overview = Overview {
        cpu: Entry::Hidden,
        memory: Entry::Hidden,
        battery: Entry::Hidden,
        fan: Entry::Hidden,
        network: Entry::Hidden,
        gpu: Entry::Hidden,
        bluetooth: Entry::Value(&state),
    };
    assert_eq!(hub_rows(&overview), ["Bluetooth 1 connected"]);
}
```

In `crates/daemon/tests/tray.rs`:
- add `bluetooth: false,` to the `hub` helper's `Items`;
- add `"[ ] Show Bluetooth",` after `"[x] Show GPU",` in `the_hub_menu_lists_rows_switches_and_quit`;
- add `("Show Bluetooth", Command::Toggle(ReaderId::Bluetooth)),` after the `Show GPU` entry in `each_switch_and_quit_send_their_command`;
- in `every_metric_has_its_yaru_icon` (lines 151–169), add `"bluetooth-symbolic",` after `"video-display-symbolic",`;
- in `each_guide_is_its_widest_label` (lines 201–211), match `ReaderId::Bluetooth => ""` alongside `ReaderId::Network => "↓999M"` and `_ => "100%"`;
- in `metric_item_ids_are_stable_and_rows_are_not_clickable` (lines 214–226), add `"statsbar-bluetooth",` after `"statsbar-gpu",`;
- import `statsbar_core::bluetooth::Power`, `statsbard::app::BluetoothLabel` and `tray::{bluetooth_icon, bluetooth_look}` (the module is already imported as `tray`);
- append:

```rust
#[test]
fn the_bluetooth_item_is_an_icon_without_a_label_that_follows_the_power_state() {
    let (item, _receiver) = item(ReaderId::Bluetooth);
    assert_eq!(ksni::Tray::id(&item), "statsbar-bluetooth");
    assert_eq!(item.icon, "bluetooth-symbolic");
    assert_eq!(item.label, "");
    assert_eq!(ksni::Tray::x_ayatana_label_guide(&item), "");
    assert_eq!(tray::name(ReaderId::Bluetooth), "Bluetooth");
    for (power, icon) in [
        (Power::On, "bluetooth-active-symbolic"),
        (Power::Off, "bluetooth-disabled-symbolic"),
        (Power::Unavailable, "bluetooth-hardware-disabled-symbolic"),
    ] {
        assert_eq!(bluetooth_icon(power), icon);
        assert_eq!(
            bluetooth_look(BluetoothLabel {
                power,
                connected: 1,
            }),
            Look {
                icon: icon.to_owned(),
                label: String::new(),
                title: statsbard::summary::bluetooth_title(BluetoothLabel {
                    power,
                    connected: 1,
                }),
            }
        );
    }
}
```

In `crates/daemon/tests/daemon_ipc.rs`, append `bluetooth = false\n` after `gpu = false\n` in `ALL_HIDDEN`, `CPU_SHOWN`, and the net-page config at line 679. Without it, those sessions would show a seventh item, which the tests do not expect.

- [ ] **Step 3.2: Run and expect FAIL.**
  - Commands: `cargo test -p statsbar-core --test schedule` and `cargo test -p statsbard --test app --test config --test summary --test tray`.
  - Expected: compile errors: no variant `ReaderId::Bluetooth`, no field `bluetooth` on `Items`, `BluetoothLabel` unresolved.

- [ ] **Step 3.3: Implement.**

`crates/core/src/schedule.rs`: add `Bluetooth,` after `Gpu,` in `ReaderId`, then:

```rust
impl ReaderId {
    /// Whether the timer reads it. Bluetooth is read when BlueZ signals a change, so a shown
    /// Bluetooth item never wakes the loop on its own.
    pub fn is_polled(self) -> bool {
        !matches!(self, ReaderId::Bluetooth)
    }
}
```

Change the start of `interval_nanos` to:

```rust
pub fn interval_nanos(state: &ReaderState, power_saver: bool) -> Option<u64> {
    if !state.id.is_polled() || (!state.visible && !state.page_open) {
        return None;
    }
```

Change the doc comment above it to `/// How often a reader is read, or `None` when nothing shows its value or it is not on the timer.`.

`crates/daemon/src/config.rs`:
- add `pub bluetooth: bool,` after `pub gpu: bool,` in `Items`, and `bluetooth: true,` in `Default`;
- add `ReaderId::Bluetooth => self.bluetooth,` to `shown` and `ReaderId::Bluetooth => &mut self.bluetooth,` to `set_shown`;
- add `("bluetooth", shown.bluetooth),` after `("gpu", shown.gpu),` in `update_text`.

`crates/daemon/src/app.rs`:
- Imports: add `use statsbar_core::bluetooth::{BluetoothState, Power};`.
- `READERS`: `pub const READERS: [ReaderId; 7] = [ …, ReaderId::Gpu, ReaderId::Bluetooth ];`.
- `readers_of` is unchanged in this task.
- `pages_for_reader`: add `ReaderId::Bluetooth => &[],` (Task 4 makes it `&[Page::Bluetooth]`).
- `menu_page_of`: add `ReaderId::Bluetooth => None,` (Task 4 makes it `Some(Page::Bluetooth)`).
- After `BatteryLabel`:

```rust
/// What the Bluetooth item's icon and title show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BluetoothLabel {
    pub power: Power,
    pub connected: usize,
}

impl BluetoothLabel {
    pub fn of(state: &BluetoothState) -> BluetoothLabel {
        BluetoothLabel {
            power: state.power,
            connected: state.devices.len(),
        }
    }
}
```

- `App` fields: `readers: [ReaderState; 7]`, `failing: [bool; 7]`, plus `bluetooth: Option<BluetoothState>` and `bluetooth_label: Option<BluetoothLabel>` after `gpu_label`.
- `App::new`: `failing: [false; 7]`, `bluetooth: None`, `bluetooth_label: None`.
- `slot`: `ReaderId::Bluetooth => 6,`.
- After `is_read`:

```rust
    /// Whether Bluetooth is shown or watched and needs an immediate read: before its first read,
    /// after a Refresh, or when a hidden item's page reopens (`set_page_open` keeps
    /// `last_read_nanos` while `forget` clears `self.bluetooth`).
    pub fn bluetooth_needs_read(&self) -> bool {
        let state = &self.readers[slot(ReaderId::Bluetooth)];
        (state.visible || state.page_open)
            && (state.last_read_nanos.is_none() || self.bluetooth.is_none())
    }
```

- `forget`: `ReaderId::Bluetooth => self.bluetooth = None,`. `forget_label`: `ReaderId::Bluetooth => self.bluetooth_label = None,`.
- After `record_gpu`:

```rust
    /// Takes BlueZ's current state. Returns the new label when the power state or the number of
    /// connected devices changed; a battery change only changes the rows.
    pub fn record_bluetooth(
        &mut self,
        now_nanos: u64,
        state: BluetoothState,
    ) -> Option<BluetoothLabel> {
        self.mark_read(ReaderId::Bluetooth, now_nanos);
        let label = BluetoothLabel::of(&state);
        self.bluetooth = Some(state);
        changed(&mut self.bluetooth_label, label)
    }
```

- Accessor: `pub fn bluetooth(&self) -> Option<&BluetoothState> { self.bluetooth.as_ref() }`.
- `overview`: add `bluetooth: Entry::of(items.bluetooth, self.bluetooth()),`.
- `rows`: add `ReaderId::Bluetooth => self.bluetooth().map(summary::bluetooth_rows),`.

`crates/daemon/src/summary.rs`:
- Imports: add `use statsbar_core::bluetooth::{BluetoothState, Power};` and change `use crate::app::GpuStatus;` to `use crate::app::{BluetoothLabel, GpuStatus};`.
- After `gpu_rows`:

```rust
/// One row per connected device, or one saying why there is none.
pub fn bluetooth_rows(state: &BluetoothState) -> Vec<String> {
    match state.power {
        Power::Unavailable => vec!["Bluetooth unavailable".to_owned()],
        Power::Off => vec!["Bluetooth is off".to_owned()],
        Power::On if state.devices.is_empty() => vec!["No connected devices".to_owned()],
        Power::On => state
            .devices
            .iter()
            .map(|device| match device.battery_percent {
                Some(percent) => format!("{} · {percent} %", device.name),
                None => device.name.clone(),
            })
            .collect(),
    }
}

/// The item's title, also the hub's row.
pub fn bluetooth_title(label: BluetoothLabel) -> String {
    match label.power {
        Power::Unavailable => "Bluetooth unavailable".to_owned(),
        Power::Off => "Bluetooth off".to_owned(),
        Power::On => format!("Bluetooth {} connected", label.connected),
    }
}
```

- `Overview`: add `pub bluetooth: Entry<&'a BluetoothState>,`. In `Overview::waiting`, add `bluetooth: Entry::waiting(items.bluetooth),`.
- `hub_rows`: `Vec::with_capacity(7)`; after the GPU `push`:

```rust
    push(&mut rows, "Bluetooth", overview.bluetooth, |state| {
        bluetooth_title(BluetoothLabel::of(state))
    });
```

`crates/daemon/src/tray.rs`:
- Imports: `use statsbar_core::bluetooth::Power;` and `use crate::app::{BatteryLabel, BluetoothLabel, Command, READERS, menu_page_of};`.
- `metric_icon`: `// Until the first read says whether the radio is on.` then `ReaderId::Bluetooth => "bluetooth-symbolic",`.
- `label_guide`: add the arm `// No label: the icon is the item (user, 2026-12-07).` / `ReaderId::Bluetooth => "",`.
- After `GPU_MENU_ROWS`:

```rust
/// Device rows kept from the start; a seventh connected device adds a row.
pub const BLUETOOTH_MENU_ROWS: usize = 6;
```

- `reserved_rows`: `ReaderId::Bluetooth => BLUETOOTH_MENU_ROWS,`.
- `name`: `ReaderId::Bluetooth => "Bluetooth",`. `Tray::id`: `ReaderId::Bluetooth => "statsbar-bluetooth",`.
- After `network_look`:

```rust
/// The icon GNOME's own Bluetooth indicator would pick for the radio's state.
pub fn bluetooth_icon(power: Power) -> &'static str {
    match power {
        Power::On => "bluetooth-active-symbolic",
        Power::Off => "bluetooth-disabled-symbolic",
        Power::Unavailable => "bluetooth-hardware-disabled-symbolic",
    }
}

pub fn bluetooth_look(label: BluetoothLabel) -> Look {
    Look {
        icon: bluetooth_icon(label.power).to_owned(),
        label: String::new(),
        title: summary::bluetooth_title(label),
    }
}
```

`crates/daemon/src/run.rs`:
- `Readers::close`: add `// Its BlueZ subscription is held by the loop (`Daemon::sync_bluetooth`), not here.` / `ReaderId::Bluetooth => {}`.
- `Daemon.items`: `[Option<Handle<MetricItem>>; 7]`. In `Daemon::start`, `items: Default::default(),`.
- `sample`: add the arm, with the comment:

```rust
            // Never due: BlueZ's signals drive it (`ReaderId::is_polled`).
            ReaderId::Bluetooth => return,
```

- [ ] **Step 3.4: Run and expect PASS.**
  - Commands:
    - `cargo fmt`;
    - `cargo test -p statsbar-core --test schedule`;
    - `cargo test -p statsbard --test app --test app_pages --test config --test summary --test tray`;
    - `cargo clippy --workspace --all-targets -- -D warnings`.
  - Expected: every test passes, and clippy is clean.

- [ ] **Step 3.5:** Ready to commit: `crates/core/src/schedule.rs crates/core/tests/schedule.rs crates/daemon/src/{app,config,run,summary,tray}.rs crates/daemon/tests/{app,config,daemon_ipc,summary,tray}.rs` — "feat(daemon): add the Bluetooth item, its hub row and switch, never on the timer"

---

### Task 4: IPC v4 `Page::Bluetooth` and the BlueZ watch in the event loop

**Type:** feature
**Test level:**
- unit: protocol, app_pages, cli, tray;
- integration/e2e: the real `statsbard` binary against a stand-in BlueZ on a private system bus (`cargo test -p statsbard --test daemon_ipc bluetooth`).

**Files:**
- Modify `crates/core/src/ipc.rs` (imports, `PROTOCOL_VERSION`, `Page`, `Event`)
- Modify `crates/daemon/src/app.rs` (`PAGES`, `readers_of`, `pages_for_reader`, `menu_page_of`)
- Modify `crates/daemon/src/launch.rs` (`page_arg`, lines 79–87)
- Modify `crates/daemon/src/pages.rs` (`refresh` and `close`, lines 340–371)
- Modify `crates/daemon/src/run.rs` (imports, `Wake`, `Daemon.published`, `page_slot`, `run`, `publish`, `show_item`, new `sync_bluetooth`/`read_bluetooth`/`show_bluetooth`)
- Modify `crates/panel/src/cli.rs`, `crates/panel/src/window.rs` (`page_name`, `page_of_name`, the `Event` match, lines 39–58, 728–737)
- Modify tests:
  - `crates/daemon/tests/protocol.rs`: lines 28–29, 135; new test;
  - `crates/daemon/tests/ipc.rs`: lines 23, 434;
  - `crates/daemon/tests/ipc_accept_failure.rs`: line 25;
  - `crates/panel/tests/link.rs`: line 16;
  - `crates/daemon/tests/daemon_ipc.rs`: `Session`, `Panel`, `THREADS`/`threads`, `visible_menu`, `BLUETOOTH_SHOWN`, two new tests, lines 333–334;
  - `crates/daemon/tests/app_pages.rs`: lines 6, 45–57, 241–248;
  - `crates/daemon/tests/tray.rs`: lines 312–321, 426–434, 466–474;
  - `crates/panel/tests/cli.rs`.

**Interfaces:**
- Consumes: `BluetoothWatch` (Task 2), `App::{bluetooth_needs_read, record_bluetooth, bluetooth}`, `BluetoothLabel`, `tray::bluetooth_look` (Task 3)
- Produces:
  - `PROTOCOL_VERSION = 4`
  - `Page::Bluetooth` (`"bluetooth"`)
  - `Event::Bluetooth(BluetoothState)` (`{"type":"bluetooth","power":…,"devices":[…]}`)
  - `statsbar-panel --page bluetooth`

- [ ] **Step 4.1: Write the failing tests.**

`crates/daemon/tests/protocol.rs`:
- in `the_first_line_names_protocol_1`, change to `assert_eq!(PROTOCOL_VERSION, 4);` and `r#"{"protocol":4}"#`;
- line 135: `r#"{"protocol":4,"client":"x"}"#`;
- add the imports `statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power}`;
- append:

```rust
#[test]
fn a_bluetooth_event_has_this_exact_line() {
    let subscribe = Request::Subscribe {
        page: Page::Bluetooth,
    };
    assert_eq!(json(&subscribe), r#"{"type":"subscribe","page":"bluetooth"}"#);
    let event = Event::Bluetooth(BluetoothState {
        power: Power::On,
        devices: vec![ConnectedDevice {
            address: "02:00:00:00:00:01".to_owned(),
            name: "MX Anywhere 3".to_owned(),
            icon: "input-mouse-symbolic".to_owned(),
            battery_percent: Some(60),
        }],
    });
    let line = r#"{"type":"bluetooth","power":"on","devices":[{"address":"02:00:00:00:00:01","name":"MX Anywhere 3","icon":"input-mouse-symbolic","battery_percent":60}]}"#;
    assert_eq!(json(&event), line);
    assert_eq!(serde_json::from_str::<Event>(line).expect("parses"), event);
    let off: Event = serde_json::from_str(
        r#"{"type":"bluetooth","power":"off","devices":[],"later":1}"#,
    )
    .expect("unknown fields are ignored");
    assert_eq!(
        off,
        Event::Bluetooth(BluetoothState {
            power: Power::Off,
            devices: Vec::new(),
        })
    );
}
```

Protocol strings in the other tests:
- `crates/daemon/tests/ipc.rs:23`, `crates/daemon/tests/ipc_accept_failure.rs:25` and `crates/panel/tests/link.rs:16`: `{"protocol":3}` → `{"protocol":4}`.
- `crates/daemon/tests/ipc.rs:434`: `{"protocol":2}` → `{"protocol":3}`. The previous version is the one an old panel sends.
- `crates/daemon/tests/daemon_ipc.rs:333–334`: both `3` → `4`.

`crates/daemon/tests/app_pages.rs`:
- add `Bluetooth` to `use statsbar_core::schedule::ReaderId::{…}` at line 6;
- in `each_page_has_its_readers` (lines 45–57), add `assert_eq!(readers_of(Page::Bluetooth), &[Bluetooth]);` and `assert_eq!(pages_for_reader(Bluetooth), &[Page::Bluetooth]);`;
- in `every_metric_has_its_menu_page` (lines 241–248), add `assert_eq!(menu_page_of(Bluetooth), Some(Page::Bluetooth));`.

`crates/daemon/tests/tray.rs`:
- in `every_metric_menu_opens_its_page_above_reserved_rows` (lines 312–321), add `(ReaderId::Bluetooth, BLUETOOTH_MENU_ROWS),` and import `BLUETOOTH_MENU_ROWS`;
- in `open_details_sends_its_page` (lines 426–434), add `(ReaderId::Bluetooth, statsbar_core::ipc::Page::Bluetooth),` after `(ReaderId::Gpu, …)`;
- in `a_left_click_opens_each_items_page` (lines 466–474), add `(ReaderId::Bluetooth, statsbar_core::ipc::Page::Bluetooth),` after `(ReaderId::Gpu, …)`.

`crates/panel/tests/cli.rs`:
- add `assert_eq!(page_from_args(&args(&["--page", "bluetooth"])), Ok(Page::Bluetooth));`;
- in `anything_else_is_a_usage_error`, expect `"cpu|memory|battery|network|gpu|bluetooth"`.

`crates/daemon/tests/daemon_ipc.rs`:
- Add `mod mock_bluez;` at the top, and the imports `statsbar_core::bluetooth::{BluetoothState, Power}` and `zbus::fdo::DBusProxy` (`DBusProxy` is already imported).
- Add `const WATCH_BLUETOOTH: &str = "{\"type\":\"subscribe\",\"page\":\"bluetooth\"}\n";` and `const BLUETOOTH_SHOWN: &str = "[items]\ncpu = false\nmemory = false\nbattery = false\nfan = false\nnetwork = false\ngpu = false\nbluetooth = true\n";`.
- Give `Session` a stand-in system bus:

```rust
struct Session {
    _bus: Reaped,
    /// A second private bus standing in for the system bus, for a test that serves BlueZ on it.
    system: Option<(Reaped, String)>,
    watcher: zbus::Connection,
    registered: mpsc::Receiver<String>,
    address: String,
    dir: PathBuf,
}
```

- Rename the existing `fn new(name: &str, items: &str) -> Session` body to `fn build(name: &str, items: &str, system_bus: bool) -> Session`. Before constructing `Session`, add:

```rust
        let system = system_bus.then(|| {
            let mut bus = Reaped(
                Command::new("dbus-daemon")
                    .args(["--session", "--nofork", "--print-address=1"])
                    .stdout(Stdio::piped())
                    .spawn()
                    .expect("run dbus-daemon"),
            );
            let address = wait_for(&lines(bus.0.stdout.take().expect("piped")), "unix:");
            (bus, address)
        });
```

  Then add `system,` to the struct literal, and add:

```rust
    /// `items` is the `[items]` table the daemon starts with.
    fn new(name: &str, items: &str) -> Session {
        Session::build(name, items, false)
    }

    /// As `new`, with a private bus as the daemon's system bus.
    fn with_system_bus(name: &str, items: &str) -> Session {
        Session::build(name, items, true)
    }

    fn system_address(&self) -> &str {
        &self.system.as_ref().expect("a system bus").1
    }

    /// Reads `IconName` on `/StatusNotifierItem` for a registered tray item.
    fn icon_name(&self, item: &str) -> String {
        async_io::block_on(async {
            let reply = self
                .watcher
                .call_method(
                    Some(item),
                    "/StatusNotifierItem",
                    Some("org.freedesktop.DBus.Properties"),
                    "Get",
                    &("org.kde.StatusNotifierItem", "IconName"),
                )
                .await
                .expect("read IconName");
            let value: OwnedValue = reply.body().deserialize().expect("an IconName variant");
            String::try_from(value).expect("a string")
        })
    }
```

- In `command()`, replace the `DBUS_SYSTEM_BUS_ADDRESS` env with:

```rust
            // A private system bus or none, so this machine's power profile and BlueZ cannot
            // change what the daemon does.
            .env(
                "DBUS_SYSTEM_BUS_ADDRESS",
                match &self.system {
                    Some((_, address)) => address.clone(),
                    None => format!("unix:path={}/none", self.dir.display()),
                },
            )
```

- Add to `impl Panel`:

```rust
    /// Skips other pages' events sent before the switch.
    fn bluetooth_until(&mut self, wanted: impl Fn(&BluetoothState) -> bool) -> BluetoothState {
        for _ in 0..MAX_SKIPPED {
            match self.event() {
                Event::Bluetooth(state) if wanted(&state) => return state,
                Event::Bluetooth(_) | Event::Memory(_) | Event::Cpu(_) => {}
                other => panic!("not a page: {other:?}"),
            }
        }
        panic!("the Bluetooth page never got there");
    }
```

- Add the helpers and the two tests:

```rust
const THREADS: [&str; 4] = ["async-io", "statsbar-worker", "statsbard", "statsbard"];

fn threads(daemon: &Reaped) -> Vec<String> {
    let tasks = fs::read_dir(format!("/proc/{}/task", daemon.0.id())).expect("running");
    let mut names: Vec<String> = tasks
        .map(|task| fs::read_to_string(task.expect("listed").path().join("comm")).expect("comm"))
        .map(|name| name.trim_end().to_owned())
        .filter(|name| !name.starts_with("blocking-"))
        .collect();
    names.sort();
    names
}

/// Visible menu labels of a tray item, excluding the root menu node (`id == 0`).
fn visible_menu(session: &Session, item: &str) -> Vec<String> {
    let (_, entries) = session.menu(item);
    entries
        .into_iter()
        .filter(|(id, _, visible)| *id != 0 && *visible)
        .map(|(_, label, _)| label)
        .collect()
}

/// How many match rules the daemon holds on the stand-in system bus. The daemon is found by its
/// pid among the bus's unique names; dbus-daemon's statistics interface counts its rules.
fn system_match_rules(session: &Session, daemon: &Reaped) -> u32 {
    async_io::block_on(async {
        let connection = zbus::connection::Builder::address(session.system_address())?
            .build()
            .await?;
        let dbus = DBusProxy::new(&connection).await?;
        for name in dbus.list_names().await? {
            if !name.as_str().starts_with(':') {
                continue;
            }
            let Ok(pid) = dbus
                .get_connection_unix_process_id(name.clone().into())
                .await
            else {
                // A short-lived connection can vanish between ListNames and the pid lookup.
                continue;
            };
            if pid != daemon.0.id() {
                continue;
            }
            let reply = connection
                .call_method(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    Some("org.freedesktop.DBus.Debug.Stats"),
                    "GetConnectionStats",
                    &(name.as_str(),),
                )
                .await?;
            let stats: HashMap<String, OwnedValue> = reply.body().deserialize()?;
            let rules = stats.get("MatchRules").expect("a MatchRules entry");
            return Ok::<u32, zbus::Error>(u32::try_from(rules).expect("a count"));
        }
        panic!("the daemon is not on the system bus");
    })
    .expect("ask the bus")
}

/// The daemon's rule count once it is the same across two Memory events, a second apart.
fn steady_match_rules(session: &Session, daemon: &Reaped, panel: &mut Panel) -> u32 {
    let mut last = system_match_rules(session, daemon);
    for _ in 0..MAX_SKIPPED {
        panel.memory();
        let now = system_match_rules(session, daemon);
        if now == last {
            return now;
        }
        last = now;
    }
    panic!("the daemon's match rules never settled");
}

fn names_and_batteries(state: &BluetoothState) -> Vec<(String, Option<u8>)> {
    state
        .devices
        .iter()
        .map(|device| (device.name.clone(), device.battery_percent))
        .collect()
}

#[test]
fn the_bluetooth_page_follows_bluez_without_a_restart_and_unsubscribes_when_closed() {
    let session = Session::with_system_bus("bt", ALL_HIDDEN);
    let bluez = async_io::block_on(mock_bluez::serve(session.system_address(), "org.bluez"))
        .expect("serve BlueZ");
    let (daemon, _log, hub) = session.start();
    let mut panel = session.panel();
    // The loop serves the panel only after its own start-up, but the bus may still be removing
    // the rules of the failed NetworkManager and power-profile watches: wait for a steady count.
    panel.send(WATCH_MEMORY);
    let idle = steady_match_rules(&session, &daemon, &mut panel);

    panel.send(UNWATCH);
    panel.send(WATCH_BLUETOOTH);
    let first = panel.bluetooth_until(|state| state.power == Power::On);
    assert_eq!(
        names_and_batteries(&first),
        [("MX Anywhere 3".to_owned(), Some(60))]
    );
    assert_eq!(
        system_match_rules(&session, &daemon),
        idle + 6,
        "subscribed while watched"
    );
    assert_eq!(
        threads(&daemon),
        THREADS,
        "the thread invariant while watched"
    );

    // A headset connects: its row arrives from BlueZ's signal, with no restart and no timer.
    async_io::block_on(
        bluez
            .object_server()
            .at(mock_bluez::HEADSET, mock_bluez::headset()),
    )
    .expect("add the headset");
    let both = panel.bluetooth_until(|state| state.devices.len() == 2);
    assert_eq!(
        names_and_batteries(&both),
        [
            ("HK Headset".to_owned(), None),
            ("MX Anywhere 3".to_owned(), Some(60)),
        ]
    );

    // Hidden item, page closed: the subscription goes. The rules are removed once the loop has
    // seen the switch, so a few Memory events bound the wait.
    panel.send(UNWATCH);
    panel.send(WATCH_MEMORY);
    let mut rules = u32::MAX;
    for _ in 0..MAX_SKIPPED {
        match panel.event() {
            Event::Memory(_) => {}
            Event::Bluetooth(_) => continue,
            other => panic!("not a page: {other:?}"),
        }
        rules = system_match_rules(&session, &daemon);
        if rules == idle {
            break;
        }
    }
    assert_eq!(rules, idle, "nothing shows Bluetooth, so nothing is held");

    // Reopening the hidden item's page reads again and restores the six match rules.
    panel.send(UNWATCH);
    panel.send(WATCH_BLUETOOTH);
    let reopened = panel.bluetooth_until(|state| state.devices.len() == 2);
    assert_eq!(
        names_and_batteries(&reopened),
        [
            ("HK Headset".to_owned(), None),
            ("MX Anywhere 3".to_owned(), Some(60)),
        ]
    );
    assert_eq!(
        system_match_rules(&session, &daemon),
        idle + 6,
        "re-subscribed after reopening"
    );

    // Showing the item while its page is already open populates it immediately from cached state.
    session.click(&hub, "Show Bluetooth");
    let item = session
        .registered
        .recv_timeout(LIMIT)
        .expect("the Bluetooth item registers");
    // A new panel handshake runs on the main loop only after `toggle` -> `show_item` ->
    // `refresh_item` has finished.
    let _barrier = session.panel();
    assert_eq!(session.icon_name(&item), "bluetooth-active-symbolic");
    assert_eq!(
        visible_menu(&session, &item),
        ["Open details…", "", "HK Headset", "MX Anywhere 3 · 60 %"]
    );

    assert_eq!(threads(&daemon), THREADS, "the thread invariant");
}

#[test]
fn the_shown_bluetooth_item_draws_bluez_and_its_page_opens_on_what_it_knows() {
    let session = Session::with_system_bus("bt-shown", BLUETOOTH_SHOWN);
    let bluez = async_io::block_on(mock_bluez::serve(session.system_address(), "org.bluez"))
        .expect("serve BlueZ");
    let (_daemon, _log, _hub) = session.start();
    let item = session
        .registered
        .recv_timeout(LIMIT)
        .expect("the Bluetooth item registers");

    // Connecting a panel succeeds only after the loop's first pass (`sync_bluetooth`) has read
    // BlueZ and refreshed the shown item, so subscribing takes the publish-from-cache branch.
    let mut panel = session.panel();
    panel.send(WATCH_BLUETOOTH);
    let first = panel.bluetooth_until(|state| state.power == Power::On);
    assert_eq!(
        names_and_batteries(&first),
        [("MX Anywhere 3".to_owned(), Some(60))]
    );
    assert_eq!(session.icon_name(&item), "bluetooth-active-symbolic");
    assert_eq!(
        visible_menu(&session, &item),
        ["Open details…", "", "MX Anywhere 3 · 60 %"]
    );

    // Adding a headset updates both the page and the tray item's menu without a restart.
    async_io::block_on(
        bluez
            .object_server()
            .at(mock_bluez::HEADSET, mock_bluez::headset()),
    )
    .expect("add the headset");
    let both = panel.bluetooth_until(|state| state.devices.len() == 2);
    assert_eq!(
        names_and_batteries(&both),
        [
            ("HK Headset".to_owned(), None),
            ("MX Anywhere 3".to_owned(), Some(60)),
        ]
    );
    assert_eq!(
        visible_menu(&session, &item),
        ["Open details…", "", "HK Headset", "MX Anywhere 3 · 60 %"]
    );

    // Once MIN_REFRESH has elapsed, Refresh triggers a new read and publishes an event.
    std::thread::sleep(MIN_REFRESH);
    panel.send(REFRESH);
    match panel.event() {
        Event::Bluetooth(refreshed) => assert_eq!(refreshed, both),
        other => panic!("expected Bluetooth event after refresh, got {other:?}"),
    }
}
```

- [ ] **Step 4.2: Run and expect FAIL.**
  - Commands: `cargo test -p statsbard --test protocol --test app_pages --test tray --test daemon_ipc` and `cargo test -p statsbar-panel --test cli`.
  - Expected: compile errors, `no variant Page::Bluetooth`.

- [ ] **Step 4.3: Implement.**

`crates/core/src/ipc.rs`:
- Add `use crate::bluetooth::BluetoothState;`.
- Change to `pub const PROTOCOL_VERSION: u32 = 4;`.
- Add `Bluetooth,` after `Gpu,` in `Page`.
- Add `Bluetooth(BluetoothState),` after `Gpu(GpuPage),` in `Event`.

`crates/daemon/src/app.rs`:
- `PAGES: [Page; 6]`, adding `Page::Bluetooth`.
- `readers_of`: `Page::Bluetooth => &[ReaderId::Bluetooth],`.
- `pages_for_reader`: `ReaderId::Bluetooth => &[Page::Bluetooth],`.
- `menu_page_of`: `ReaderId::Bluetooth => Some(Page::Bluetooth),`.

`crates/daemon/src/launch.rs` `page_arg`: `Page::Bluetooth => "bluetooth",`.

`crates/daemon/src/pages.rs`:
- `refresh`: extend the no-op arm to `Page::Cpu | Page::Battery | Page::Gpu | Page::Bluetooth => {}`, with the comment line "Bluetooth's Refresh is `App::refresh` → `Daemon::sync_bluetooth`".
- `close`: `Page::Gpu | Page::Bluetooth => {}`.

`crates/daemon/src/run.rs`:
- Imports: add `use statsbar_core::bluetooth::{BluetoothState, Power};`, `BluetoothLabel` to `use crate::app::{…};`, `use crate::bluez::BluetoothWatch;`, and `bluetooth_look` to the `crate::tray` import.
- `Wake`: add `BluetoothChanged, BluetoothEnded,`.
- `Daemon.published`: `[Option<Event>; 6]`. `page_slot`: `Page::Bluetooth => 5,`.
- In `run`, before `let start = Instant::now();`, add `let mut bluetooth: Option<BluetoothWatch> = None;`.
- In the loop, right after `self.launcher.reap();`, add `self.sync_bluetooth(&mut bluetooth, system, now).await;`.
- After `net_watch`:

```rust
            let bt_watch = async {
                let Some(watch) = bluetooth.as_mut() else {
                    return future::pending().await;
                };
                match watch.next_change().await {
                    Some(()) => Wake::BluetoothChanged,
                    None => Wake::BluetoothEnded,
                }
            };
```

- Update the comment above the `or` chain to list `bluetooth`. The chain becomes `future::or(panel, future::or(net_watch, future::or(bt_watch, worker_done)))` in its innermost position.
- New arms:

```rust
                Wake::BluetoothChanged => {
                    let now = elapsed_nanos(start);
                    self.read_bluetooth(bluetooth.as_ref(), system, now).await;
                }
                Wake::BluetoothEnded => {
                    eprintln!("statsbard: BlueZ updates ended");
                    bluetooth = None;
                    self.show_bluetooth(elapsed_nanos(start), BluetoothState::unavailable())
                        .await;
                }
```

- `publish`: add the arm

```rust
            Page::Bluetooth => {
                let Some(state) = self.app.bluetooth() else {
                    return;
                };
                (Event::Bluetooth(state.clone()), Vec::new())
            }
```

- In `impl Daemon`, after `handle_network_change`:

```rust
    /// Holds the BlueZ subscription exactly while the Bluetooth item is shown or its page is
    /// watched, and reads when nothing has been read since it became needed: at start, on show,
    /// on a hidden item's page opening, after a Refresh. A shown item's page opens on what the
    /// item already knows; nothing changes until BlueZ says so.
    async fn sync_bluetooth(
        &mut self,
        watch: &mut Option<BluetoothWatch>,
        system: Option<&zbus::Connection>,
        now: u64,
    ) {
        let id = ReaderId::Bluetooth;
        if !self.app.is_read(id) {
            // Dropping the streams removes their match rules from the bus.
            *watch = None;
            return;
        }
        if self.app.bluetooth_needs_read() {
            if watch.is_none() {
                if let Some(connection) = system {
                    match bounded(
                        "BlueZ watch",
                        SETUP_TIMEOUT,
                        BluetoothWatch::start(connection),
                    )
                    .await
                    {
                        Ok(Ok(started)) => *watch = Some(started),
                        Ok(Err(error)) => eprintln!("statsbard: watching BlueZ failed: {error}"),
                        Err(error) => eprintln!("statsbard: {error}"),
                    }
                }
            }
            self.read_bluetooth(watch.as_ref(), system, now).await;
        } else if self.server.watched(Page::Bluetooth)
            && self.published[page_slot(Page::Bluetooth)].is_none()
        {
            self.publish(Page::Bluetooth, now);
        }
    }

    /// BlueZ's state now, or `Unavailable` without a bus, a watch or an answer. A failure is
    /// logged once per outage: an absent BlueZ stays `Unavailable` until it appears.
    async fn read_bluetooth(
        &mut self,
        watch: Option<&BluetoothWatch>,
        system: Option<&zbus::Connection>,
        now: u64,
    ) {
        let state = match (watch, system) {
            (Some(watch), Some(connection)) => match watch.read(connection).await {
                Ok(state) => state,
                Err(error) => {
                    if self
                        .app
                        .bluetooth()
                        .is_none_or(|known| known.power != Power::Unavailable)
                    {
                        eprintln!("statsbard: reading BlueZ failed: {error}");
                    }
                    BluetoothState::unavailable()
                }
            },
            _ => BluetoothState::unavailable(),
        };
        self.show_bluetooth(now, state).await;
    }

    async fn show_bluetooth(&mut self, now: u64, state: BluetoothState) {
        let redraw = self.app.record_bluetooth(now, state).map(bluetooth_look);
        self.refresh_item(ReaderId::Bluetooth, redraw).await;
        self.publish(Page::Bluetooth, now);
    }
```

- In `show_item`, in the `Ok(Ok(handle))` arm, populate a newly shown Bluetooth item immediately if its page was already open and holds state:

```rust
            Ok(Ok(handle)) => {
                self.items[slot(id)] = Some(handle);
                if id == ReaderId::Bluetooth {
                    if let Some(look) = self
                        .app
                        .bluetooth()
                        .map(|state| bluetooth_look(BluetoothLabel::of(state)))
                    {
                        self.refresh_item(id, Some(look)).await;
                    }
                }
            }
```

`crates/panel/src/cli.rs`:
- Add `Some("bluetooth") => Ok(Page::Bluetooth),`.
- Change both messages and the module doc to `cpu|memory|battery|network|gpu|bluetooth`.

`crates/panel/src/window.rs`:
- `page_name`: `Page::Bluetooth => "bluetooth",`. `page_of_name`: `"bluetooth" => Some(Page::Bluetooth),`.
- In the event match: `// Shown from Task 5 of Plan 07a.` / `Event::Bluetooth(_) => {}`. Task 5 replaces that line.

- [ ] **Step 4.4: Run and expect PASS.**
  - Commands:
    - `cargo fmt`;
    - `cargo test -p statsbard --test protocol --test ipc --test ipc_accept_failure --test app_pages --test tray --test daemon_ipc`;
    - `cargo test -p statsbar-panel --test cli --test link`;
    - `cargo clippy --workspace --all-targets -- -D warnings`.
  - Expected: all pass, including `the_bluetooth_page_follows_bluez_without_a_restart_and_unsubscribes_when_closed` and `the_shown_bluetooth_item_draws_bluez_and_its_page_opens_on_what_it_knows`.

- [ ] **Step 4.5:** Ready to commit:
  - Files: `crates/core/src/ipc.rs crates/daemon/src/{app,launch,pages,run}.rs crates/panel/src/{cli,window}.rs crates/daemon/tests/{protocol,ipc,ipc_accept_failure,app_pages,tray,daemon_ipc}.rs crates/panel/tests/{cli,link}.rs`
  - Message: "feat: serve the Bluetooth page over IPC v4 from BlueZ signals"

---

### Task 5: Panel — the Bluetooth page

**Type:** feature
**Test level:**
- unit: `cargo test -p statsbar-panel --test view`;
- the GTK widgets, by the live check in Task 7. The reason: the view model holds every figure and tone, and the widgets only copy them, like the existing pages.

**Files:**
- Modify `crates/panel/src/view.rs` (imports at lines 6–16; append `DeviceRow`, `BluetoothView`, `bluetooth_view`)
- Modify `crates/panel/src/widgets.rs` (imports at lines 7–15; append `DevicesWidget` after `RowsWidget`, line ~645)
- Modify `crates/panel/src/window.rs`:
  - module doc, lines 1–3;
  - imports, 13–27;
  - new `BluetoothWidgets` after `GpuWidgets` (~line 507);
  - `Panel` struct field;
  - the tab after GPU (~line 577);
  - the struct literal (~line 655);
  - the event arm.
- Modify `crates/panel/tests/view.rs` (append)

**Interfaces:**
- Consumes: `statsbar_core::bluetooth::{BluetoothState, Power, LOW_BATTERY_PERCENT}`
- Produces:
  - `view::DeviceRow { pub icon: String, pub name: String, pub battery: String, pub battery_tone: Option<Tone> }`
  - `view::BluetoothView { pub subtitle: String, pub placeholder: Option<&'static str>, pub devices: Vec<DeviceRow> }`
  - `view::bluetooth_view(state: &BluetoothState) -> BluetoothView`
  - `widgets::DevicesWidget { pub root: GtkBox }`, `DevicesWidget::new()`, `DevicesWidget::show(&self, rows: &[DeviceRow])`

- [ ] **Step 5.1: Write the failing test.** Append to `crates/panel/tests/view.rs`, adding `use statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power};` and `BluetoothView, DeviceRow, bluetooth_view` to the `statsbar_panel::view` import:

```rust
fn connected(name: &str, icon: &str, battery_percent: Option<u8>) -> ConnectedDevice {
    ConnectedDevice {
        address: "02:00:00:00:00:01".to_owned(),
        name: name.to_owned(),
        icon: icon.to_owned(),
        battery_percent,
    }
}

#[test]
fn the_bluetooth_page_lists_devices_with_low_and_missing_batteries_marked() {
    let state = BluetoothState {
        power: Power::On,
        devices: vec![
            connected("HK Headset", "audio-headset-symbolic", None),
            connected("Keyboard", "input-keyboard-symbolic", Some(20)),
            connected("MX Anywhere 3", "input-mouse-symbolic", Some(60)),
        ],
    };
    assert_eq!(
        bluetooth_view(&state),
        BluetoothView {
            subtitle: "3 connected".to_owned(),
            placeholder: None,
            devices: vec![
                DeviceRow {
                    icon: "audio-headset-symbolic".to_owned(),
                    name: "HK Headset".to_owned(),
                    battery: MISSING.to_owned(),
                    battery_tone: Some(Tone::Dim),
                },
                DeviceRow {
                    icon: "input-keyboard-symbolic".to_owned(),
                    name: "Keyboard".to_owned(),
                    battery: "20%".to_owned(),
                    battery_tone: Some(Tone::Bad),
                },
                DeviceRow {
                    icon: "input-mouse-symbolic".to_owned(),
                    name: "MX Anywhere 3".to_owned(),
                    battery: "60%".to_owned(),
                    battery_tone: None,
                },
            ],
        }
    );
}

#[test]
fn an_empty_bluetooth_page_says_why() {
    for (power, subtitle, placeholder) in [
        (Power::On, "On", "No connected devices."),
        (Power::Off, "Off", "Bluetooth is off."),
        (
            Power::Unavailable,
            "Unavailable",
            "No Bluetooth adapter, or BlueZ is not running.",
        ),
    ] {
        let view = bluetooth_view(&BluetoothState {
            power,
            devices: Vec::new(),
        });
        assert_eq!(view.subtitle, subtitle, "{power:?}");
        assert_eq!(view.placeholder, Some(placeholder), "{power:?}");
        assert!(view.devices.is_empty());
    }
}

#[test]
fn a_battery_just_above_the_low_mark_is_not_marked() {
    let view = bluetooth_view(&BluetoothState {
        power: Power::On,
        devices: vec![connected("Mouse", "input-mouse-symbolic", Some(21))],
    });
    assert_eq!(view.devices[0].battery_tone, None);
}
```

- [ ] **Step 5.2: Run and expect FAIL.**
  - Command: `cargo test -p statsbar-panel --test view`.
  - Expected: a compile error, `no bluetooth_view in view`.

- [ ] **Step 5.3: Implement.**

`crates/panel/src/view.rs`: add `use statsbar_core::bluetooth::{BluetoothState, LOW_BATTERY_PERCENT, Power};`, then append:

```rust
/// One connected device on the Bluetooth page.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    /// A themed symbolic icon name.
    pub icon: String,
    pub name: String,
    pub battery: String,
    /// `Bad` when low (upstream's red), `Dim` for a device without a battery level.
    pub battery_tone: Option<Tone>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BluetoothView {
    pub subtitle: String,
    /// Why the list is empty, when it is.
    pub placeholder: Option<&'static str>,
    pub devices: Vec<DeviceRow>,
}

pub fn bluetooth_view(state: &BluetoothState) -> BluetoothView {
    let (subtitle, placeholder) = match state.power {
        Power::Unavailable => (
            "Unavailable".to_owned(),
            Some("No Bluetooth adapter, or BlueZ is not running."),
        ),
        Power::Off => ("Off".to_owned(), Some("Bluetooth is off.")),
        Power::On if state.devices.is_empty() => {
            ("On".to_owned(), Some("No connected devices."))
        }
        Power::On => (format!("{} connected", state.devices.len()), None),
    };
    let devices = state
        .devices
        .iter()
        .map(|device| DeviceRow {
            icon: device.icon.clone(),
            name: device.name.clone(),
            battery: device
                .battery_percent
                .map_or_else(|| MISSING.to_owned(), |percent| format!("{percent}%")),
            battery_tone: match device.battery_percent {
                None => Some(Tone::Dim),
                Some(percent) if percent <= LOW_BATTERY_PERCENT => Some(Tone::Bad),
                Some(_) => None,
            },
        })
        .collect();
    BluetoothView {
        subtitle,
        placeholder,
        devices,
    }
}
```

`crates/panel/src/widgets.rs`: add `DeviceRow` to the `crate::view` import, then after `RowsWidget`:

```rust
struct DeviceWidget {
    root: GtkBox,
    icon: gtk::Image,
    name: Label,
    battery: Label,
}

/// The Bluetooth page's device list: icon, name, battery. The list grows as needed; unused rows
/// are hidden, not removed, as in `RowsWidget`.
pub struct DevicesWidget {
    pub root: GtkBox,
    rows: RefCell<Vec<DeviceWidget>>,
}

impl DevicesWidget {
    pub fn new() -> DevicesWidget {
        DevicesWidget {
            root: GtkBox::new(Orientation::Vertical, 10),
            rows: RefCell::default(),
        }
    }

    pub fn show(&self, rows: &[DeviceRow]) {
        let mut widgets = self.rows.borrow_mut();
        while widgets.len() < rows.len() {
            let icon = gtk::Image::new();
            icon.add_css_class("dim-label");
            let name = Label::builder()
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .build();
            let battery = Label::builder().xalign(1.0).build();
            battery.add_css_class("numeric");
            let root = GtkBox::new(Orientation::Horizontal, 10);
            root.append(&icon);
            root.append(&name);
            root.append(&battery);
            self.root.append(&root);
            widgets.push(DeviceWidget {
                root,
                icon,
                name,
                battery,
            });
        }
        for (index, widget) in widgets.iter().enumerate() {
            let Some(row) = rows.get(index) else {
                widget.root.set_visible(false);
                continue;
            };
            widget.root.set_visible(true);
            widget.icon.set_icon_name(Some(&row.icon));
            widget.name.set_label(&row.name);
            widget.battery.set_label(&row.battery);
            set_tone(&widget.battery, row.battery_tone);
        }
    }
}
```

`crates/panel/src/window.rs`:
- Module doc: `//! The window: a CPU | Memory | Battery | Network | GPU | Bluetooth switcher, the six pages, …`.
- Imports:
  - add `use statsbar_core::bluetooth::BluetoothState;`;
  - add `bluetooth_view` to the `crate::view` import;
  - add `DevicesWidget` to the `crate::widgets` import.
- After `impl GpuWidgets`:

```rust
struct BluetoothWidgets {
    stack: gtk::Stack,
    subtitle: Label,
    placeholder: Label,
    devices: DevicesWidget,
}

impl BluetoothWidgets {
    fn new() -> BluetoothWidgets {
        let content = page_box();
        let subtitle = subtitle_label();
        let placeholder = Label::builder().halign(Align::Center).wrap(true).build();
        placeholder.add_css_class("dim-label");
        let devices = DevicesWidget::new();
        content.append(&subtitle);
        content.append(&section("Connected Devices"));
        content.append(&placeholder);
        content.append(&devices.root);
        BluetoothWidgets {
            stack: waiting_stack(&content),
            subtitle,
            placeholder,
            devices,
        }
    }

    fn show(&self, state: &BluetoothState) {
        let view = bluetooth_view(state);
        self.subtitle.set_label(&view.subtitle);
        self.placeholder.set_visible(view.placeholder.is_some());
        self.placeholder.set_label(view.placeholder.unwrap_or(""));
        self.devices.show(&view.devices);
        self.stack.set_visible_child_name("content");
    }
}
```

- `Panel`: add the field `bluetooth: BluetoothWidgets,` after `gpu: GpuWidgets,`.
- In `Panel::new`, add `let bluetooth = BluetoothWidgets::new();` after `let gpu = GpuWidgets::new();`. After the GPU tab, add:

```rust
            pages.add_titled_with_icon(
                &scrolled(&bluetooth.stack),
                Some(page_name(Page::Bluetooth)),
                "Bluetooth",
                "bluetooth-active-symbolic",
            );
```

  Then add `bluetooth,` after `gpu,` in the `Panel { … }` literal.
- In the event match, replace the Task 4 line with `Event::Bluetooth(state) => panel.bluetooth.show(&state),`.

- [ ] **Step 5.4: Run and expect PASS.**
  - Commands: `cargo fmt`, `cargo test -p statsbar-panel`, and `cargo clippy -p statsbar-panel --all-targets -- -D warnings`.
  - Expected: all pass, and clippy is clean.

- [ ] **Step 5.5:** Ready to commit: `crates/panel/src/{view,widgets,window}.rs crates/panel/tests/view.rs` — "feat(panel): add the Bluetooth page with connected devices and battery levels"

---

### Task 6: Extension — a single click on the Bluetooth item opens its page

**Type:** feature
**Test level:** unit, GJS (`./scripts/check-extension.sh`)
**Files:**
- Modify `extension/statsbar@matrixi.github.io/clicks.js` (lines 9–16)
- Modify `extension/tests/clicks.test.js` (lines 47–52, 61, 81)

**Interfaces:**
- Consumes: the tray id `statsbar-bluetooth` (Task 3)
- Produces: `PAGE_ITEM_IDS` containing `'statsbar-bluetooth'`

- [ ] **Step 6.1: Write the failing test.** In `extension/tests/clicks.test.js`:
  - rename the test at line 47 to `'the page items are all seven metric items'` and change the expected sorted ids to `['statsbar-battery', 'statsbar-bluetooth', 'statsbar-cpu', 'statsbar-fan', 'statsbar-gpu', 'statsbar-memory', 'statsbar-network']`;
  - add `'statsbar-bluetooth'` to the id lists of the primary-press loop (line 61) and of the secondary/middle-press loop (line 81).

- [ ] **Step 6.2: Run and expect FAIL.**
  - Command: `./scripts/check-extension.sh`.
  - Expected: the `ids` assertion fails, and `a primary press on statsbar-bluetooth …` reports `ignored` instead of `opened`.

- [ ] **Step 6.3: Implement.** Add `'statsbar-bluetooth',` after `'statsbar-gpu',` in `PAGE_ITEM_IDS`.

- [ ] **Step 6.4: Run and expect PASS.**
  - Commands: `./scripts/check-extension.sh` and `./scripts/test-install-extension.sh`.
  - Expected: `clicks: all … passed`, `hooks: all 13 passed`, `install-extension: all passed`.

- [ ] **Step 6.5:** Ready to commit: `extension/statsbar@matrixi.github.io/clicks.js extension/tests/clicks.test.js` — "feat(extension): open the Bluetooth page on a single left click"

---

### Task 7: Verification, live evidence, and docs

**Type:** docs (plus the final gate)
**Test level:** e2e (live, on this laptop)
**Files:**
- Create `docs/spikes/2026-12-07-07a-bluetooth-e2e.md`
- Modify `docs/plans/2026-11-16-rust-statsbar-roadmap.md`:
  - the Plan 06 heading (line 367);
  - the Plan 07 section (lines 388–392);
  - the Feature Map Hub/Displays row (line 207);
  - the Bluetooth row (line 205).

**Interfaces:** none (RED: n/a — no executable behaviour, checked by the gate run and the evidence table below).

- [ ] **Step 7.1: Gates.** Run `./scripts/check.sh`, then `cargo build --release -p statsbard -p statsbar-panel`, then `cargo tree -p statsbard -e normal | grep -iE 'gtk|gdk|tokio'`. Expected: exit 0, and 0 matching lines. Quote the test totals.

- [ ] **Step 7.2: Live run.** Run it with the user present, because it reconnects Bluetooth devices. Mirror [the Plan 06 run](../spikes/2026-12-05-06-gpu-e2e.md):
  - launch `target/release/statsbard` in `dbus-run-session` with the stand-in `StatusNotifierWatcher` and throwaway `XDG_RUNTIME_DIR`/`XDG_CONFIG_HOME`;
  - give it the **real** system bus, so BlueZ is real.

  Record each of the following:
  1. **Tray menu.** `statsbar-bluetooth`: `gdbus call --session --dest <bluetooth-sni> --object-path /MenuBar --method com.canonical.dbusmenu.GetLayout -- 0 -1 '[]'`. Expected: `Open details…`, separator, `MX Anywhere 3 Mac · 60 %` (the live value), then hidden reserved rows. Also record `IconName` = `bluetooth-active-symbolic`, plus `Title`.
  2. **Page.** `socat` to `$XDG_RUNTIME_DIR/statsbar.sock`, send `{"protocol":4}` then `{"type":"subscribe","page":"bluetooth"}`. Expect an `Event::Bluetooth` line listing only connected devices; `HK Onyx Studio 8` must be absent while disconnected.
  3. **Connect without restart.** With the user's OK, run `bluetoothctl connect <speaker>` (HK Onyx Studio 8, MAC taken from `bluetoothctl devices`). A new `Event::Bluetooth` line and the tray menu must gain its row with no daemon restart. Then `bluetoothctl disconnect <speaker>` removes it. If the speaker is not available, use `bluetoothctl disconnect` / `connect <mouse>` (the mouse, MAC taken from `bluetoothctl devices`) instead, and say so.
  4. **Adapter off.** With the user's OK, run `bluetoothctl power off`. The icon becomes `bluetooth-disabled-symbolic`, the rows read `Bluetooth is off`, and the Hub reads `Bluetooth off`. Then `bluetoothctl power on` restores them.
  5. **Hidden and unwatched.** With `[items] bluetooth = false` and no page watched, `busctl --system call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.Debug.Stats GetConnectionStats s <daemon unique name>` reports `MatchRules` before and after watching the page. Expect +6 while watched and back to the baseline after unwatch. If the system bus refuses the Stats call, record the refusal and rely on the `daemon_ipc` test.
  6. **Panel.** Run `GSK_RENDERER=cairo statsbar-panel --page bluetooth`. One window, the Bluetooth tab selected, device icons and battery shown, and empty stderr. Also record whether the six-tab switcher at `WIDTH = 360` is legible.
  7. **Threads and PSS.** `ps -T -p <pid> -o tid=,comm=` and `grep Pss /proc/<pid>/smaps_rollup`, idle with Bluetooth shown and while watched.
  8. **Wayland single click.** After `./scripts/install-extension.sh` and a re-login, a left click on the Bluetooth icon opens the page. If the user does not re-login, report it as not run.

- [ ] **Step 7.3: Write** `docs/spikes/2026-12-07-07a-bluetooth-e2e.md`, in the same shape as the Plan 06 note:
  - the environment (kernel, GNOME, BlueZ 5.85, rustc, commit);
  - a Results table with an Expected and an Observed cell for each check in 7.2;
  - the Commands used;
  - every check not run, with the reason.

- [ ] **Step 7.4: Update the roadmap.**
  - The Plan 06 heading becomes `*(done, #14: …)*`.
  - Replace the Plan 07 section with two sections:
    - **Plan 07a — Bluetooth** *(written: `docs/plans/2026-12-07-rust-statsbar-07a-bluetooth.md`)*: its scope, tests, and evidence from the spike note.
    - **Plan 07b — Displays** *(next)*: Mutter `DisplayConfig.GetCurrentState` and `MonitorsChanged` on a second, session-bus connection ticked by the main loop; `display-name` as the name; EDID from `/sys/class/drm/card*-<connector>/edid` for the diagonal (detailed timing mm, falling back to bytes 21–22 cm); Hub rows only, proposed format `"{display-name} — {w} × {h} · {Hz} Hz · {scale} % · {diag}″"`; user decisions 2026-12-07.
  - Feature Map Hub row: `Mutter DisplayConfig.GetCurrentState (display-name); EDID for the diagonal`.
  - Feature Map Bluetooth row: unchanged, except "Connected accessories and battery" now links to Plan 07a.

- [ ] **Step 7.5: Final gate**, per the global rules:
  - read the full diff, untracked files included;
  - rerun `./scripts/check.sh`;
  - self-review: concurrency (only the main loop touches the watch), error paths, the timeouts, no polling, the thread invariant;
  - run `code-review-strict` on the whole branch.

  Fix or report every finding, and repeat at most twice.

- [ ] **Step 7.6: CI.** Check whether CI runs `daemon_ipc.rs` and `bluez.rs`. Both spawn `dbus-daemon`, which needs the `dbus-daemon` package on the runner: read `.github/workflows/*.yml` if present. If CI does not run them, the PR states it and quotes the local `./scripts/check.sh` totals.

- [ ] **Step 7.7:** Ready to commit: `docs/spikes/2026-12-07-07a-bluetooth-e2e.md docs/plans/2026-11-16-rust-statsbar-roadmap.md docs/plans/2026-12-07-rust-statsbar-07a-bluetooth.md` — "docs: record the Plan 07a Bluetooth run and split Plan 07"
