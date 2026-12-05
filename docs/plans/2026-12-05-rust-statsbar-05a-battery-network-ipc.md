# Plan 05a — Battery & Network IPC, NetworkManager, Ping, Public IP, and Worker Thread Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: subagent-driven-strict or executing-plans-strict. Tasks are `### Task N: <name>`; steps use `- [ ]`.

**Goal:** Serve live `BatteryPage` (battery figures, hardware identity, USB-C PD adapter, read-only fan speed) and `NetworkPage` (NetworkManager interface/IP/DNS/Wi-Fi details, `/proc/net/wireless` dBm, throughput, ICMP ping latency/jitter, and cached public IP + country code) over `statsbard`'s Unix socket, replacing `/proc/net/route` with NetworkManager for the tray's active interface and introducing the single named daemon worker thread for blocking HTTP and ICMP calls.

**Architecture:** Extends the existing workspace (`crates/core` pure parsers/protocol v2, `crates/readers` sysfs/procfs/ICMP readers, `crates/daemon` NetworkManager D-Bus watcher on the main-loop `zbus` connection + one named `statsbar-worker` thread for blocking HTTP/ICMP + `Battery`/`Network` page states, `crates/panel` compile-compatibility match arms for protocol v2). Panel GTK views and GNOME single-click extension updates follow in Plan 05b.

**Tech Stack:** Rust 1.100.0 (edition 2024; workspace MSRV 1.85, daemon MSRV 1.87, panel MSRV 1.92) · `serde` 1.0.229 · `serde_json` 1.0.154 · `toml` 1.2.1 · `rustix` 1.1.6 (`net` feature for unprivileged ICMP datagram sockets) · `zbus` 5.19.0 (`async-io`, main-loop executor, NetworkManager system bus) · `ureq` 3.5.2 (pinned, MIT OR Apache-2.0, MSRV 1.85.0, blocking HTTP on `statsbar-worker` only).

**Branch:** `feature/battery-network-ipc`

**Plan review:** Approved, round 3; rejected: none

---

## Confirmed Requirements

1. Split Plan 05 into **Plan 05a** (daemon worker thread, NetworkManager reader, Wi-Fi/DNS/ping/public IP, Battery & Network IPC) and **Plan 05b** (GTK panel Battery & Network pages + GNOME single-click extension). *(user, 2026-12-05)*
2. Add `ureq = "=3.5.2"` (MIT OR Apache-2.0, MSRV 1.85.0, verified on crates.io 2026-12-05) to `crates/daemon` for HTTPS public-IP lookups (`api.ipify.org`, `api6.ipify.org`, `ipinfo.io/country`). *(user, 2026-12-05)*
3. ICMP ping target defaults to `"1.1.1.1"` and is configurable via `[network] ping_host` in `~/.config/statsbar/config.toml`; reports `None` when offline or unreachable. *(user, 2026-12-05)*
4. Public IP lookup is controlled by `[network] public_ip = true` (opt-out) and runs on `statsbar-worker` **only while `Page::Network` is watched** (cached up to 10 min, cleared immediately on default-route interface change or disconnect). *(user, 2026-12-05)*
5. `BatteryPage` includes the read-only `FanSpeed` section; opening `Page::Battery` polls both `ReaderId::Battery` and `ReaderId::Fan` at 1 s cadence even when the Fan tray item is hidden. Tray `"Open details…"` for Battery/Network/Fan and GNOME single-click extension updates ship in Plan 05b alongside the GTK pages. *(user, 2026-12-05)*
6. NetworkManager replaces `/proc/net/route` for the tray's active interface (closing Plan 03's IPv6-only default-route gap), falling back to `/proc/net/route` when NetworkManager is unavailable (e.g., private-bus tests). *(roadmap Plan 05)*

## Decision Log

- Plan 05 split (05a/05b), `ureq = "=3.5.2"` addition, ping target default `"1.1.1.1"` + `[network] ping_host`, `[network] public_ip = true` on-demand-only policy, Fan-on-Battery-page coupling → not posted: no external issue tracker for this repo; recorded in this plan and reflected in the roadmap update (Task 8) and PR description.

## Scope Map

**Invariant:** Every expensive or external network/battery detail read (USB-C adapter, `/proc/net/wireless`, ICMP ping, HTTPS public IP, and Fan when its tray item is hidden) runs strictly while its page is watched, never blocks the daemon's main polling/tray loop, respects explicit timeouts and size bounds, and closes/drops its state when the last watcher leaves; public IP and ping are cleared immediately when the active interface changes or disconnects, and in-flight worker results from a prior interface or closed page are never applied.

| Path / Component | Status | Reason |
|---|---|---|
| `crates/core/src/battery.rs` (`BatteryIdentity`, `AdapterInfo`, serde derives) | in (Task 1) | Pure parsers and serializable battery types for `BatteryPage` |
| `crates/core/src/fan.rs`, `crates/core/src/throughput.rs` (serde derives) | in (Task 1) | Required to serialize `FanSpeed` and `Reading` inside IPC events |
| `crates/core/src/network.rs` (`NetworkInfo`, `WifiInfo`, `PingStats`, `PublicIp`, NM/wireless/public-IP parsers) | in (Task 2) | Pure parsing and formatting for NetworkManager, Wi-Fi, ping, and public IP |
| `crates/core/src/ipc.rs` (`PROTOCOL_VERSION = 2`, `Page::Battery`, `Page::Network`, `BatteryPage`, `NetworkPage`) | in (Task 3) | Wire protocol for the new pages |
| `crates/panel/src/window.rs` (exhaustive `Event` and `page_name` match arms) | in (Task 3) | Workspace build & protocol v2 compatibility; UI rendering deferred to Plan 05b |
| `crates/readers/src/battery.rs` (`BatteryDetailsReader`: bounded `ProcFile` identity + `ucsi-source-psy-USBC000:001`) | in (Task 4) | Lazy detail reader for `BatteryPage` |
| `crates/readers/src/network.rs` (`InterfaceCounters`, `WirelessSignalReader`) | in (Task 4) | Direct-interface counters (for NM) and `/proc/net/wireless` dBm |
| `crates/readers/src/ping.rs` (unprivileged ICMPv4/v6 echo) | in (Task 4) | Bounded-timeout ICMP ping on `statsbar-worker` |
| `crates/daemon/src/config.rs` (`[network] public_ip`, `ping_host`) | in (Task 5) | Config keys for public IP toggle and ping target |
| `crates/daemon/src/public_ip.rs` (`ureq` HTTPS client, shared 5 s deadline, 256-byte limit) | in (Task 5) | Blocking public IP fetcher with injectable endpoints for local HTTP tests |
| `crates/daemon/src/worker.rs` (`statsbar-worker` thread, bounded channels, coalescing, `generation` tag) | in (Task 5) | Keeps blocking HTTP/ICMP off main loop and tags results with generation |
| `crates/daemon/src/nm.rs` (NetworkManager D-Bus watcher on main-loop `zbus`) | in (Task 6) | Active interface, IPv4/6, DNS, Wi-Fi via D-Bus signals |
| `crates/daemon/src/pages.rs` (`BatteryState`, `NetworkState` with `generation` guard, `on_interface_changed`, `close`) | in (Task 7) | Prevents stale in-flight worker results from overwriting cleared/closed state |
| `crates/daemon/src/run.rs` (`Readers::close` closing `iface_counters`, `Wake::NetworkChanged`/`NetworkEnded`, NM refresh while `Page::Network` watched, fallback-mode interface change detection, Fan-with-Battery) | in (Task 7) | Enforces fd cleanup, route-change invalidation in both NM and fallback modes, and fresh Wi-Fi/DHCP data |
| `crates/daemon/src/tray.rs` `"Open details…"` for Battery/Network/Fan | out (follow-up: Plan 05b; outside requested scope) | Panel cannot open Battery/Network pages until Plan 05b adds GTK views |
| `crates/panel` Battery & Network GTK views + `cli.rs` `--page battery\|network` | out (follow-up: Plan 05b; outside requested scope) | Explicitly split into Plan 05b by user decision #1 |
| `extension/statsbar@matrixi.github.io/clicks.js` (`PAGE_ITEM_IDS`) | out (follow-up: Plan 05b; outside requested scope) | Ships with Plan 05b when panel pages exist |

## Impact Map

| Changed Shared Symbol | Caller / Consumer | Before / After | Status |
|---|---|---|---|
| `statsbar_core::ipc::PROTOCOL_VERSION` (`1` → `2`) | `crates/daemon/src/ipc.rs`, `crates/panel/src/link.rs`, `crates/daemon/tests/protocol.rs:27-28,134`, `crates/daemon/tests/ipc.rs:23,414`, `crates/daemon/tests/ipc_accept_failure.rs:25`, `crates/daemon/tests/daemon_ipc.rs:332-333`, `crates/panel/tests/link.rs:16,165,168` | Handshake requires version `2` instead of `1` | intended (Task 3, all 5 test files updated) |
| `statsbar_core::ipc::Page` (adds `Battery`, `Network`) | `crates/daemon/src/{app,pages,run,launch}.rs`, `crates/panel/src/window.rs:34-38` | Exhaustive matches updated; `published` expanded to `[Option<Event>; 4]` in Task 3; `launch.rs` maps `"battery"`/`"network"`; `panel/window.rs` maps `"battery"`/`"network"` in `page_name` | intended (Tasks 3 & 7, unit & IPC tests) |
| `statsbar_core::ipc::Event` (adds `Battery(BatteryPage)`, `Network(NetworkPage)`) | `crates/panel/src/window.rs:434-439` (`attach`) | Ignores `Event::Battery` / `Event::Network` until Plan 05b | intended (Task 3, `cargo test --workspace`) |
| `crates/daemon/src/config.rs` `Config` (adds `pub network: NetworkConfig`) | `crates/daemon/src/{app,run}.rs`, `crates/daemon/tests/{config.rs:18,175, app.rs:18,82, app_pages.rs:18}` | `Config::default()` sets `network.public_ip = true`, `network.ping_host = "1.1.1.1"`; struct literals updated with `network: NetworkConfig::default()` (or `..Config::default()`); existing TOML files without `[network]` parse identically; `update_text` preserves `[network]` | intended (Task 5, `tests/config.rs` + `app.rs` + `app_pages.rs`) |
| `crates/daemon/src/app.rs` `PAGES`, `readers_of`, `pages_for_reader`, `menu_page_of` | `crates/daemon/src/{run,tray}.rs`, `crates/daemon/tests/{app_pages.rs:7,40-41,226-231, tray.rs}` | `PAGES` has 4 entries; `readers_of(Page::Battery)` returns `&[Battery, Fan]`; `tray.rs` uses `menu_page_of` (only `Cpu`/`Memory` in 05a) so tray menus stay unchanged until 05b; `app.fan()` keeps returning `Option<&FanSpeed>` | intended (Task 7, `tests/app_pages.rs` + `tests/tray.rs` pinning unchanged menus) |
| `crates/daemon/src/run.rs` spawning `statsbar-worker` | `crates/daemon/tests/daemon_ipc.rs:438-441` (thread invariant check) | Thread list changes from `["async-io", "statsbard", "statsbard"]` to `["async-io", "statsbar-worker", "statsbard", "statsbard"]` | intended (Task 7, `tests/daemon_ipc.rs`) |
| `crates/daemon/src/run.rs` Network sampling | `Daemon::sample(ReaderId::Network)` | Uses NetworkManager active interface + `InterfaceCounters` when NM is available (fixing IPv6-only routes), falling back to `NetworkReader` (`/proc/net/route`) when NM is unavailable | intended (Task 7, `tests/daemon_ipc.rs` fallback test + live e2e) |
| `crates/core/src/battery.rs` `ChargeStatus`, `Estimate`, `BatteryFigures`, `fan::FanSpeed`, `throughput::Reading` | All existing callers in `core`, `readers`, `daemon` | Only adds `Serialize, Deserialize` derives; all fields and `Copy` bounds unchanged | unchanged (additive trait impls only) |

## Existing Data & States

- **Existing `~/.config/statsbar/config.toml` without `[network]`:** Parses with `#[serde(default)]` to `public_ip = true`, `ping_host = "1.1.1.1"`; saving item toggles via `update_text` preserves any user-edited `[network]` keys (Task 5, `crates/daemon/tests/config.rs`).
- **Existing `config.toml` with `[network] public_ip = false`:** Daemon never schedules `WorkerJob::PublicIp`, reports `public_ip: None, public_ip_enabled: false` in `NetworkPage` (Tasks 5 & 7, `crates/daemon/tests/pages.rs`).
- **Invalid/empty `ping_host` in `config.toml`:** Treated as unresolvable by ping reader (returns `Err`, mapped to `None`, never panics) (Task 4, `crates/readers/tests/ping.rs`).
- **Machine without `ucsi-source-psy-USBC000:001` or without `dell_smm` fan:** `BatteryPage.adapter` and `BatteryPage.fan` are `None`; `BatteryPage` still publishes `figures` and `identity` (Tasks 4 & 7, `crates/readers/tests/battery.rs` + `crates/daemon/tests/pages.rs`).
- **IPv6-only active connection (no IPv4 default route, `ipv4_gateway = Some("")`):** NetworkManager provides the active interface, IPv6 address, IPv6 gateway, and IPv6 DNS; `InterfaceCounters` reads its `rx_bytes`/`tx_bytes` directly instead of returning `No active interface` (Tasks 2, 4, 6, 7).
- **Network disconnected or interface switches (`wlo1` → `enp0s25` or `None`):** Cached `PublicIp` and `PingStats` are cleared immediately, `generation` increments so in-flight worker results from the old network are dropped, and immediate re-publish uses `Reading::default()` rather than pairing the old interface's rates with the new interface (Task 7, `crates/daemon/tests/pages.rs`).
- **Offline / unreachable public IP endpoints (all fields `None`):** Stores `public_ip = None` and records `public_ip_fetched_at = Some(now_nanos)` so the daemon respects the 10-minute cooldown instead of hammering the endpoints every second; manual `Refresh` clears the timestamp to retry (Task 7, `crates/daemon/tests/pages.rs`).
- **Old `statsbar-panel` (protocol v1) connecting to new `statsbard` (protocol v2):** Rejected during handshake with `ErrorReason::VersionMismatch` (Task 3, `crates/daemon/tests/protocol.rs` + `crates/daemon/tests/ipc.rs`).
- **Hidden Fan item while `Page::Battery` opens and closes:** Opening `Page::Battery` opens `FanReader` and polls it at 1 s; closing `Page::Battery` closes `FanReader` and drops its cached reading (Task 7, `crates/daemon/tests/app_pages.rs`).

## Global Constraints

- Follow global user rules and [2026-11-16-rust-statsbar-roadmap.md](2026-11-16-rust-statsbar-roadmap.md) Global Constraints.
- **Core purity (`scripts/check-core-purity.sh`):** `crates/core` does no I/O, reads no clock, spawns nothing, has no `unsafe`, no `build.rs`, no `std::net`/`std::fs`/`std::time`, and depends only on `serde` (use `core::net::IpAddr`).
- **Daemon thread & runtime invariant:** `statsbard` never links GTK and never starts a tokio runtime. Bounded threads: main loop (driving `zbus`), `async-io` reactor, `ksni` driver, `blocking-1` (zbus), and **one** named worker thread `statsbar-worker` (added in Task 5).
- **Lints & MSRV:** workspace `unsafe_code = "forbid"`, `clippy::all = "deny"`, `crates/core` MSRV `1.85` (do not use APIs stabilized after 1.85 in `crates/core`).
- **Verification command:** `./scripts/check.sh` (runs `cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `scripts/check-core-purity.sh`, `scripts/check-extension.sh`, `scripts/test-install-extension.sh`).
- **Commit policy:** Commit and push only when asked; tasks end with `Ready to commit: <files> — "<message>"`, never `git commit`.

## Technical Defaults

- **Protocol version bump (`1` → `2`)** — `crates/core/src/ipc.rs:5` requires a new `PROTOCOL_VERSION` whenever `Page` or `Event` variants are added.
- **Keep `NetworkManager` watcher and `ureq` in `crates/daemon`, not `crates/readers`** — matches `power.rs` (UPower D-Bus in `crates/daemon`) and keeps `crates/readers` focused on local procfs/sysfs/socket reads without pulling `zbus` or `ureq` into `crates/readers`.
- **Add `rustix = { version = "=1.1.6", features = ["net"] }` to `crates/readers/Cargo.toml`** — already pinned in `Cargo.lock` (used by `crates/daemon` and `crates/panel`), so zero new dependencies enter the workspace.
- **Jitter definition:** mean absolute difference between consecutive RTT samples (`sum(|s[i] - s[i-1]|) / (n - 1)`, `0.0` for 1 sample) — standard simple jitter metric matching upstream StatsBar.
- **Public IP cache TTL & shared deadline:** 10 minutes (`600_000_000_000` ns), matching Roadmap Risks line 124; a single shared 5 s deadline covers all 3 HTTP requests in `public_ip::fetch` (so worst-case worker block is 5 s, not 15 s); response body capped at 256 bytes.
- **Ping burst & throttle:** 3 ICMP echo requests per burst, 1 s receive timeout per echo (max ~3 s per burst on `statsbar-worker`), dispatched at most once every 2 s while `Page::Network` is watched.
- **IPv6 selection from NM `AddressData`:** pick the first non-link-local (`!addr.starts_with("fe80:")`) IPv6 address, falling back to the first address if only link-local exists.
- **NM refresh while `Page::Network` is watched:** signal-only when `Page::Network` is closed (zero idle D-Bus polling); while `Page::Network` is watched, `sample(ReaderId::Network)` refreshes `nm.read` at 1 s so DHCP IPv4/DNS (which arrive after `PrimaryConnection` changes to `Activating`) and Wi-Fi signal/bitrate stay current.

## Risks & Rollback

| Risk | Mitigation | Revert |
|---|---|---|
| `ureq = "=3.5.2"` pulls in `rustls` and increases daemon binary size / RSS | `ureq` runs only on `statsbar-worker` and only when `Page::Network` is watched; release profile uses fat LTO + `opt-level = "s"` + `strip = true`. Measure idle PSS in Task 8 | Remove `ureq` from `crates/daemon/Cargo.toml` and `public_ip.rs`; set `public_ip = false` |
| Unprivileged ICMP datagram sockets fail if `net.ipv4.ping_group_range` is restricted | Confirmed `0 2147483647` on this host; `ping` returns `Err` cleanly and `NetworkPage.ping` becomes `None` without crashing | Ping degrades to `None` |
| Custom hostname in `[network] ping_host` uses libc `getaddrinfo` without an explicit DNS timeout | Default is IP literal `"1.1.1.1"` (no DNS lookup); runs on `statsbar-worker`, never the main loop | Set `ping_host = "1.1.1.1"` |
| NetworkManager D-Bus unavailable in minimal/CI environments | `NetworkWatch::start` logs and returns `None`; daemon falls back to `NetworkReader` (`/proc/net/route`) | Automatic fallback |
| Protocol bump `1` → `2` breaks an older running `statsbar-panel` | Handshake rejects with explicit `VersionMismatch` message telling user to restart StatsBar | Revert branch `feature/battery-network-ipc` |
| New `[network]` config table in `~/.config/statsbar/config.toml` | All keys optional (`#[serde(default)]`); `update_text` leaves `[network]` intact | Delete `[network]` section from `config.toml` |

---

### Task 1: Core — Battery identity, USB-C adapter, and serde derives

**Type:** feature  
**Test level:** unit (`cargo test -p statsbar-core`)  
**Files:**
- Modify `crates/core/src/battery.rs` (lines 11–128, append helpers)
- Modify `crates/core/src/fan.rs` (lines 5–9)
- Modify `crates/core/src/throughput.rs` (lines 12–19)
- Modify `crates/core/tests/battery.rs` (append tests)

**Interfaces:**
- Produces:
  - `Serialize, Deserialize` on `ChargeStatus`, `Estimate`, `BatteryFigures`, `FanSpeed`, `Reading`
  - `pub struct BatteryIdentity { pub manufacturer: Option<String>, pub model: Option<String>, pub serial: Option<String>, pub technology: Option<String> }`
  - `pub fn parse_uevent_identity(text: &str) -> BatteryIdentity`
  - `pub struct AdapterInfo { pub online: bool, pub max_watts: Option<f64>, pub voltage_volts: Option<f64>, pub current_amps: Option<f64>, pub usb_type: Option<String> }`
  - `pub fn parse_ucsi_uevent(text: &str) -> Option<AdapterInfo>`

- [x] **Step 1: Write failing tests in `crates/core/tests/battery.rs`**

Append to `crates/core/tests/battery.rs`:

```rust
use statsbar_core::battery::{AdapterInfo, BatteryIdentity, parse_ucsi_uevent, parse_uevent_identity};

#[test]
fn uevent_identity_parses_strings_and_drops_blanks() {
    let text = "\
POWER_SUPPLY_NAME=BAT0
POWER_SUPPLY_TECHNOLOGY=Li-poly
POWER_SUPPLY_MODEL_NAME=DELL C5GV285
POWER_SUPPLY_MANUFACTURER=SMP
POWER_SUPPLY_SERIAL_NUMBER=0000
";
    assert_eq!(
        parse_uevent_identity(text),
        BatteryIdentity {
            manufacturer: Some("SMP".to_owned()),
            model: Some("DELL C5GV285".to_owned()),
            serial: Some("0000".to_owned()),
            technology: Some("Li-poly".to_owned()),
        }
    );

    let blank = "POWER_SUPPLY_MODEL_NAME=   \nPOWER_SUPPLY_SERIAL_NUMBER=\n";
    assert_eq!(parse_uevent_identity(blank), BatteryIdentity::default());
}

#[test]
fn ucsi_uevent_parses_pd_adapter_and_handles_offline_and_malformed() {
    let text = "\
POWER_SUPPLY_NAME=ucsi-source-psy-USBC000:001
POWER_SUPPLY_ONLINE=1
POWER_SUPPLY_VOLTAGE_MAX=20000000
POWER_SUPPLY_CURRENT_MAX=3000000
POWER_SUPPLY_USB_TYPE=C [PD] PD_PPS
";
    let info = parse_ucsi_uevent(text).expect("valid UCSI uevent");
    assert_eq!(
        info,
        AdapterInfo {
            online: true,
            max_watts: Some(60.0),
            voltage_volts: Some(20.0),
            current_amps: Some(3.0),
            usb_type: Some("PD".to_owned()),
        }
    );

    let offline = "POWER_SUPPLY_ONLINE=0\nPOWER_SUPPLY_USB_TYPE=[C] PD\n";
    assert_eq!(
        parse_ucsi_uevent(offline),
        Some(AdapterInfo {
            online: false,
            max_watts: None,
            voltage_volts: None,
            current_amps: None,
            usb_type: Some("C".to_owned()),
        })
    );

    assert_eq!(parse_ucsi_uevent("POWER_SUPPLY_ONLINE=2\n"), None);
    assert_eq!(parse_ucsi_uevent("POWER_SUPPLY_VOLTAGE_MAX=20000000\n"), None);
    assert_eq!(
        parse_ucsi_uevent("POWER_SUPPLY_ONLINE=1\nPOWER_SUPPLY_VOLTAGE_MAX=abc\n"),
        None
    );
}
```

- [x] **Step 2: Run test to verify RED**

Run: `cargo test -p statsbar-core --test battery`  
Expected: FAIL — unresolved imports `AdapterInfo`, `BatteryIdentity`, `parse_ucsi_uevent`, `parse_uevent_identity`.

- [x] **Step 3: Implement minimal changes in `crates/core/src/battery.rs`, `fan.rs`, and `throughput.rs`**

In `crates/core/src/battery.rs`:
1. Add `use serde::{Deserialize, Serialize};` at the top.
2. Derive `Serialize, Deserialize` on `ChargeStatus` (`#[serde(rename_all = "snake_case")]`), `Estimate` (`#[serde(tag = "kind", rename_all = "snake_case")]`), and `BatteryFigures`.
3. Append:

```rust
/// Static hardware metadata from `BAT0/uevent`. Empty/whitespace-only values become `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatteryIdentity {
    pub manufacturer: Option<String>,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub technology: Option<String>,
}

pub fn parse_uevent_identity(text: &str) -> BatteryIdentity {
    let mut identity = BatteryIdentity::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        match key {
            "POWER_SUPPLY_MANUFACTURER" => identity.manufacturer = Some(trimmed.to_owned()),
            "POWER_SUPPLY_MODEL_NAME" => identity.model = Some(trimmed.to_owned()),
            "POWER_SUPPLY_SERIAL_NUMBER" => identity.serial = Some(trimmed.to_owned()),
            "POWER_SUPPLY_TECHNOLOGY" => identity.technology = Some(trimmed.to_owned()),
            _ => {}
        }
    }
    identity
}

/// Negotiated USB-C Power Delivery adapter details from `ucsi-source-psy-*/uevent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdapterInfo {
    pub online: bool,
    pub max_watts: Option<f64>,
    pub voltage_volts: Option<f64>,
    pub current_amps: Option<f64>,
    /// The active bracketed token from `POWER_SUPPLY_USB_TYPE` (e.g., `PD` from `C [PD] PD_PPS`).
    pub usb_type: Option<String>,
}

/// Parses a UCSI power-supply `uevent`. Requires `POWER_SUPPLY_ONLINE` (`0` or `1`); returns
/// `None` if it is missing or any numeric field read is malformed.
pub fn parse_ucsi_uevent(text: &str) -> Option<AdapterInfo> {
    let mut online = None;
    let mut voltage_max_uv: Option<u64> = None;
    let mut current_max_ua: Option<u64> = None;
    let mut usb_type = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "POWER_SUPPLY_ONLINE" => {
                online = Some(match value.trim() {
                    "0" => false,
                    "1" => true,
                    _ => return None,
                });
            }
            "POWER_SUPPLY_VOLTAGE_MAX" => voltage_max_uv = Some(value.trim().parse().ok()?),
            "POWER_SUPPLY_CURRENT_MAX" => current_max_ua = Some(value.trim().parse().ok()?),
            "POWER_SUPPLY_USB_TYPE" => usb_type = parse_active_usb_type(value),
            _ => {}
        }
    }
    let online = online?;
    let voltage_volts = voltage_max_uv.filter(|&v| v > 0).map(|v| v as f64 / MICRO);
    let current_amps = current_max_ua.filter(|&c| c > 0).map(|c| c as f64 / MICRO);
    let max_watts = voltage_volts.zip(current_amps).map(|(v, a)| v * a);
    Some(AdapterInfo {
        online,
        max_watts,
        voltage_volts,
        current_amps,
        usb_type,
    })
}

fn parse_active_usb_type(value: &str) -> Option<String> {
    let start = value.find('[')? + 1;
    let rest = &value[start..];
    let end = rest.find(']')?;
    let active = rest[..end].trim();
    (!active.is_empty()).then(|| active.to_owned())
}
```

In `crates/core/src/fan.rs`: add `use serde::{Deserialize, Serialize};` and derive `Serialize, Deserialize` on `FanSpeed`.  
In `crates/core/src/throughput.rs`: add `use serde::{Deserialize, Serialize};` and derive `Serialize, Deserialize` on `Reading`.

- [x] **Step 4: Run tests and purity gate to verify GREEN**

Run: `cargo test -p statsbar-core && ./scripts/check-core-purity.sh`  
Expected: PASS.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/core/src/battery.rs crates/core/src/fan.rs crates/core/src/throughput.rs crates/core/tests/battery.rs` — `feat(core): add battery identity, UCSI adapter parser, and serde derives`

---

### Task 2: Core — NetworkManager model, Wi-Fi band/channel, wireless dBm, ping stats, and public IP parsers

**Type:** feature  
**Test level:** unit (`cargo test -p statsbar-core && ./scripts/check-core-purity.sh`)  
**Files:**
- Modify `crates/core/src/network.rs`
- Modify `crates/core/tests/network.rs`

**Interfaces:**
- Produces in `statsbar_core::network`:
  - `ConnectionKind { Ethernet, Wifi, Other }`
  - `WifiBand { Ghz24, Ghz5, Ghz6 }`
  - `pub fn wifi_band_and_channel(freq_mhz: u32) -> Option<(WifiBand, u16)>`
  - `WifiInfo`, `NetworkInfo`, `NmRaw`, `NmWifiRaw`, `NetworkInfo::from_nm(&NmRaw) -> Option<NetworkInfo>`
  - `pub fn parse_proc_net_wireless(text: &str, interface: &str) -> Option<i32>`
  - `PingStats { pub mean_ms: f64, pub jitter_ms: f64 }` + `pub fn ping_stats(samples_ms: &[f64]) -> Option<PingStats>`
  - `PublicIp { pub ipv4: Option<String>, pub ipv6: Option<String>, pub country_code: Option<String> }`
  - `pub fn parse_public_ip_reply(text: &str) -> Option<String>`
  - `pub fn parse_country_code(text: &str) -> Option<String>`

- [x] **Step 1: Write failing tests in `crates/core/tests/network.rs`**

Append to `crates/core/tests/network.rs`:

```rust
use statsbar_core::network::{
    ConnectionKind, NetworkInfo, NmRaw, NmWifiRaw, PingStats, WifiBand, WifiInfo,
    parse_country_code, parse_proc_net_wireless, parse_public_ip_reply, ping_stats,
    wifi_band_and_channel,
};

#[test]
fn wifi_frequency_maps_to_band_and_channel() {
    assert_eq!(wifi_band_and_channel(2412), Some((WifiBand::Ghz24, 1)));
    assert_eq!(wifi_band_and_channel(2437), Some((WifiBand::Ghz24, 6)));
    assert_eq!(wifi_band_and_channel(2472), Some((WifiBand::Ghz24, 13)));
    assert_eq!(wifi_band_and_channel(2484), Some((WifiBand::Ghz24, 14)));
    assert_eq!(wifi_band_and_channel(5180), Some((WifiBand::Ghz5, 36)));
    assert_eq!(wifi_band_and_channel(5240), Some((WifiBand::Ghz5, 48)));
    assert_eq!(wifi_band_and_channel(5955), Some((WifiBand::Ghz6, 1)));
    assert_eq!(wifi_band_and_channel(6115), Some((WifiBand::Ghz6, 33)));
    assert_eq!(wifi_band_and_channel(0), None);
    assert_eq!(wifi_band_and_channel(2413), None);
    assert_eq!(wifi_band_and_channel(9000), None);
}

#[test]
fn nm_raw_builds_wifi_wired_ipv6_only_empty_v4_gw_and_rejects_bad_interface() {
    let wifi = NmRaw {
        interface: "wlo1".to_owned(),
        device_type: 2,
        hw_address: Some("02:00:00:00:00:01".to_owned()),
        ipv4_addresses: vec!["192.0.2.10".to_owned()],
        ipv4_gateway: Some("192.0.2.1".to_owned()),
        ipv4_dns: vec!["192.0.2.1".to_owned()],
        ipv6_addresses: vec![
            "fe80::21c3:325f:8bc9:3a85".to_owned(),
            "2001:db8::4".to_owned(),
        ],
        ipv6_gateway: Some("fe80::1".to_owned()),
        ipv6_dns: vec!["2001:db8::53".to_owned()],
        wifi: Some(NmWifiRaw {
            ssid: b"TestNet".to_vec(),
            frequency_mhz: Some(5240),
            strength_percent: Some(72),
            bitrate_kbps: Some(1_733_300),
        }),
    };
    let info = NetworkInfo::from_nm(&wifi).expect("wifi info");
    assert_eq!(info.kind, ConnectionKind::Wifi);
    assert_eq!(info.ipv4.as_deref(), Some("192.0.2.10"));
    assert_eq!(info.ipv6.as_deref(), Some("2001:db8::4"));
    assert_eq!(info.gateway.as_deref(), Some("192.0.2.1"));
    assert_eq!(info.dns, vec!["192.0.2.1", "2001:db8::53"]);
    assert_eq!(
        info.wifi,
        Some(WifiInfo {
            ssid: "TestNet".to_owned(),
            signal_percent: Some(72),
            signal_dbm: None,
            frequency_mhz: Some(5240),
            band: Some(WifiBand::Ghz5),
            channel: Some(48),
            bitrate_mbps: Some(1733.3),
        })
    );

    let wired_no_v6 = NmRaw {
        interface: "enp0s25".to_owned(),
        device_type: 1,
        hw_address: None,
        ipv4_addresses: vec!["10.0.0.2".to_owned()],
        ipv4_gateway: Some("10.0.0.1".to_owned()),
        ipv4_dns: vec!["10.0.0.1".to_owned()],
        ipv6_addresses: vec![],
        ipv6_gateway: None,
        ipv6_dns: vec![],
        wifi: None,
    };
    let info = NetworkInfo::from_nm(&wired_no_v6).expect("wired info");
    assert_eq!(info.kind, ConnectionKind::Ethernet);
    assert_eq!(info.ipv6, None);
    assert_eq!(info.wifi, None);

    // IPv6-only where NM reports empty string "" for ipv4_gateway must fall back to ipv6_gateway.
    let v6_only = NmRaw {
        interface: "enp0s25".to_owned(),
        device_type: 1,
        hw_address: None,
        ipv4_addresses: vec![],
        ipv4_gateway: Some("".to_owned()),
        ipv4_dns: vec![],
        ipv6_addresses: vec!["fe80::1".to_owned()],
        ipv6_gateway: Some("fe80::ff".to_owned()),
        ipv6_dns: vec!["2001:4860:4860::8888".to_owned()],
        wifi: None,
    };
    let info = NetworkInfo::from_nm(&v6_only).expect("v6 only");
    assert_eq!(info.ipv4, None);
    assert_eq!(info.ipv6.as_deref(), Some("fe80::1"));
    assert_eq!(info.gateway.as_deref(), Some("fe80::ff"));

    let bad = NmRaw {
        interface: "../bad".to_owned(),
        ..wired_no_v6
    };
    assert_eq!(NetworkInfo::from_nm(&bad), None);
}

#[test]
fn proc_net_wireless_extracts_dbm_for_matching_interface() {
    let text = "\
Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE
 face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22
  wlo1: 0000   62.  -48.  -256        0      0      0      0    105        0
";
    assert_eq!(parse_proc_net_wireless(text, "wlo1"), Some(-48));
    assert_eq!(parse_proc_net_wireless(text, "eth0"), None);
}

#[test]
fn ping_stats_computes_mean_and_jitter_and_rejects_invalid() {
    assert_eq!(ping_stats(&[]), None);
    assert_eq!(ping_stats(&[-1.0]), None);
    assert_eq!(ping_stats(&[f64::NAN]), None);
    assert_eq!(
        ping_stats(&[12.5]),
        Some(PingStats {
            mean_ms: 12.5,
            jitter_ms: 0.0,
        })
    );
    let stats = ping_stats(&[10.0, 14.0, 12.0]).expect("valid samples");
    assert!((stats.mean_ms - 12.0).abs() < 1e-9);
    assert!((stats.jitter_ms - 3.0).abs() < 1e-9);
}

#[test]
fn public_ip_and_country_parsers_reject_empty_oversized_and_non_address() {
    assert_eq!(parse_public_ip_reply("203.0.113.5\n").as_deref(), Some("203.0.113.5"));
    assert_eq!(parse_public_ip_reply(" 2001:db8::1 ").as_deref(), Some("2001:db8::1"));
    assert_eq!(parse_public_ip_reply(""), None);
    assert_eq!(parse_public_ip_reply("   \n"), None);
    assert_eq!(parse_public_ip_reply("not-an-ip"), None);
    assert_eq!(parse_public_ip_reply(&"1".repeat(65)), None);

    assert_eq!(parse_country_code("vn\n").as_deref(), Some("VN"));
    assert_eq!(parse_country_code("US").as_deref(), Some("US"));
    assert_eq!(parse_country_code(""), None);
    assert_eq!(parse_country_code("USA"), None);
    assert_eq!(parse_country_code("12"), None);
}
```

- [x] **Step 2: Run test to verify RED**

Run: `cargo test -p statsbar-core --test network`  
Expected: FAIL — unresolved imports in `statsbar_core::network`.

- [x] **Step 3: Implement minimal code in `crates/core/src/network.rs`**

Add `use core::net::IpAddr;` (pure `core`, never `std::net` so `check-core-purity.sh` stays green) and `use serde::{Deserialize, Serialize};` to `crates/core/src/network.rs`, and append:

```rust
const MAX_PUBLIC_IP_BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    Ethernet,
    Wifi,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WifiBand {
    Ghz24,
    Ghz5,
    Ghz6,
}

/// Maps a Wi-Fi center frequency in MHz to its band and IEEE 802.11 channel number.
pub fn wifi_band_and_channel(freq_mhz: u32) -> Option<(WifiBand, u16)> {
    if freq_mhz == 2484 {
        return Some((WifiBand::Ghz24, 14));
    }
    if (2412..=2472).contains(&freq_mhz) && (freq_mhz - 2407) % 5 == 0 {
        return Some((WifiBand::Ghz24, u16::try_from((freq_mhz - 2407) / 5).ok()?));
    }
    if (5180..=5885).contains(&freq_mhz) && (freq_mhz - 5000) % 5 == 0 {
        return Some((WifiBand::Ghz5, u16::try_from((freq_mhz - 5000) / 5).ok()?));
    }
    if (5955..=7115).contains(&freq_mhz) && (freq_mhz - 5950) % 5 == 0 {
        return Some((WifiBand::Ghz6, u16::try_from((freq_mhz - 5950) / 5).ok()?));
    }
    None
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WifiInfo {
    pub ssid: String,
    pub signal_percent: Option<u8>,
    pub signal_dbm: Option<i32>,
    pub frequency_mhz: Option<u32>,
    pub band: Option<WifiBand>,
    pub channel: Option<u16>,
    pub bitrate_mbps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkInfo {
    pub interface: String,
    pub kind: ConnectionKind,
    pub mac: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    pub wifi: Option<WifiInfo>,
}

/// Raw Wi-Fi fields extracted from NetworkManager D-Bus properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmWifiRaw {
    pub ssid: Vec<u8>,
    pub frequency_mhz: Option<u32>,
    pub strength_percent: Option<u8>,
    pub bitrate_kbps: Option<u32>,
}

/// Raw active-connection fields extracted from NetworkManager D-Bus properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NmRaw {
    pub interface: String,
    /// `org.freedesktop.NetworkManager.Device.DeviceType` (1 = Ethernet, 2 = Wi-Fi).
    pub device_type: u32,
    pub hw_address: Option<String>,
    pub ipv4_addresses: Vec<String>,
    pub ipv4_gateway: Option<String>,
    pub ipv4_dns: Vec<String>,
    pub ipv6_addresses: Vec<String>,
    pub ipv6_gateway: Option<String>,
    pub ipv6_dns: Vec<String>,
    pub wifi: Option<NmWifiRaw>,
}

fn non_empty(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

impl NetworkInfo {
    pub fn from_nm(raw: &NmRaw) -> Option<NetworkInfo> {
        if !is_interface_name(&raw.interface) {
            return None;
        }
        let kind = match raw.device_type {
            1 => ConnectionKind::Ethernet,
            2 => ConnectionKind::Wifi,
            _ => ConnectionKind::Other,
        };
        let mac = non_empty(raw.hw_address.as_deref());
        let ipv4 = raw
            .ipv4_addresses
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .map(str::to_owned);
        // Prefer a global or ULA IPv6 address over link-local (`fe80:`).
        let ipv6 = raw
            .ipv6_addresses
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty() && !s.to_ascii_lowercase().starts_with("fe80:"))
            .or_else(|| {
                raw.ipv6_addresses
                    .iter()
                    .map(|s| s.trim())
                    .find(|s| !s.is_empty())
            })
            .map(str::to_owned);
        let gateway = non_empty(raw.ipv4_gateway.as_deref())
            .or_else(|| non_empty(raw.ipv6_gateway.as_deref()));
        let mut dns = Vec::new();
        for addr in raw.ipv4_dns.iter().chain(&raw.ipv6_dns) {
            let trimmed = addr.trim();
            if !trimmed.is_empty() && !dns.iter().any(|existing| existing == trimmed) {
                dns.push(trimmed.to_owned());
            }
        }
        let wifi = raw.wifi.as_ref().map(|w| {
            let (band, channel) = w
                .frequency_mhz
                .and_then(wifi_band_and_channel)
                .map_or((None, None), |(b, c)| (Some(b), Some(c)));
            let bitrate_mbps = w
                .bitrate_kbps
                .filter(|&k| k > 0)
                .map(|k| k as f64 / 1000.0);
            WifiInfo {
                ssid: String::from_utf8_lossy(&w.ssid).into_owned(),
                signal_percent: w.strength_percent,
                signal_dbm: None,
                frequency_mhz: w.frequency_mhz.filter(|&f| f > 0),
                band,
                channel,
                bitrate_mbps,
            }
        });
        Some(NetworkInfo {
            interface: raw.interface.clone(),
            kind,
            mac,
            ipv4,
            ipv6,
            gateway,
            dns,
            wifi,
        })
    }
}

/// Extracts the signal level in dBm for `interface` from `/proc/net/wireless`.
pub fn parse_proc_net_wireless(text: &str, interface: &str) -> Option<i32> {
    for line in text.lines().skip(2) {
        let Some((iface, rest)) = line.split_once(':') else {
            continue;
        };
        if iface.trim() != interface {
            continue;
        }
        // Columns after `:`: status, link, level, noise...
        let level = rest.split_whitespace().nth(2)?;
        return level.trim_end_matches('.').parse::<i32>().ok();
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PingStats {
    pub mean_ms: f64,
    pub jitter_ms: f64,
}

/// Computes mean latency and mean absolute consecutive difference (jitter) in milliseconds.
/// Returns `None` on empty input or any non-finite/negative sample.
pub fn ping_stats(samples_ms: &[f64]) -> Option<PingStats> {
    if samples_ms.is_empty() || samples_ms.iter().any(|s| !s.is_finite() || *s < 0.0) {
        return None;
    }
    let mean_ms = samples_ms.iter().sum::<f64>() / samples_ms.len() as f64;
    let jitter_ms = if samples_ms.len() < 2 {
        0.0
    } else {
        let diffs: f64 = samples_ms.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
        diffs / (samples_ms.len() - 1) as f64
    };
    Some(PingStats { mean_ms, jitter_ms })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicIp {
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub country_code: Option<String>,
}

/// Validates a plain-text public IP reply (trimmed, `<= 64` bytes, parses as `IpAddr`).
pub fn parse_public_ip_reply(text: &str) -> Option<String> {
    if text.len() > MAX_PUBLIC_IP_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let addr: IpAddr = trimmed.parse().ok()?;
    Some(addr.to_string())
}

/// Validates a 2-letter ISO 3166-1 alpha-2 country code reply (e.g., from `ipinfo.io/country`).
pub fn parse_country_code(text: &str) -> Option<String> {
    if text.len() > MAX_PUBLIC_IP_BYTES {
        return None;
    }
    let trimmed = text.trim();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}
```

- [x] **Step 4: Run tests, clippy, and purity gate to verify GREEN**

Run: `cargo test -p statsbar-core && cargo clippy -p statsbar-core --all-targets && ./scripts/check-core-purity.sh`  
Expected: PASS.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/core/src/network.rs crates/core/tests/network.rs` — `feat(core): add NetworkManager, wireless dBm, ping, and public IP parsers`

---

### Task 3: Core, Daemon & Panel — IPC Protocol v2 (`BatteryPage`, `NetworkPage`)

**Type:** feature  
**Test level:** unit & integration (`cargo test --workspace`)  
**Files:**
- Modify `crates/core/src/ipc.rs` (lines 9–119)
- Modify `crates/daemon/src/launch.rs` (lines 79–84)
- Modify `crates/daemon/src/pages.rs` (lines 184–189)
- Modify `crates/daemon/src/app.rs` (lines 33–38)
- Modify `crates/daemon/src/run.rs` (lines 213, 216–221, 450–464)
- Modify `crates/panel/src/window.rs` (lines 34–38, 434–439)
- Modify `crates/daemon/tests/protocol.rs` (lines 27–28, 134, append test)
- Modify `crates/daemon/tests/ipc.rs` (lines 23, 414)
- Modify `crates/daemon/tests/ipc_accept_failure.rs` (line 25)
- Modify `crates/daemon/tests/daemon_ipc.rs` (lines 332–333)
- Modify `crates/panel/tests/link.rs` (lines 16, 165, 168)

**Interfaces:**
- Produces in `statsbar_core::ipc`:
  - `pub const PROTOCOL_VERSION: u32 = 2;`
  - `Page::{Cpu, Memory, Battery, Network}`
  - `Event::{Cpu(CpuPage), Memory(MemoryPage), Battery(BatteryPage), Network(NetworkPage), Error { .. }}`
  - `pub struct BatteryPage { pub figures: BatteryFigures, pub identity: BatteryIdentity, pub adapter: Option<AdapterInfo>, pub fan: Option<FanSpeed> }`
  - `pub struct NetworkPage { pub info: Option<NetworkInfo>, pub throughput: Reading, pub ping: Option<PingStats>, pub public_ip: Option<PublicIp>, pub public_ip_enabled: bool }`

- [x] **Step 1: Write failing protocol tests in `crates/daemon/tests/protocol.rs`**

Update `crates/daemon/tests/protocol.rs`:
1. Update `assert_eq!(PROTOCOL_VERSION, 1);` (line 27) to `assert_eq!(PROTOCOL_VERSION, 2);`, line 28 `"{\"protocol\":1}"` to `"{\"protocol\":2}"`, and line 134 `r#"{"protocol":1,"client":"x"}"#` to `r#"{"protocol":2,"client":"x"}"#`.
2. Append:

```rust
#[test]
fn battery_and_network_pages_round_trip_and_ignore_unknown_fields() {
    use statsbar_core::battery::{BatteryFigures, BatteryIdentity, ChargeStatus};
    use statsbar_core::fan::FanSpeed;
    use statsbar_core::ipc::{BatteryPage, NetworkPage};
    use statsbar_core::network::{PingStats, PublicIp};
    use statsbar_core::throughput::Reading;

    assert_eq!(
        serde_json::to_string(&Request::Subscribe { page: Page::Battery }).unwrap(),
        r#"{"type":"subscribe","page":"battery"}"#
    );
    assert_eq!(
        serde_json::to_string(&Request::Subscribe { page: Page::Network }).unwrap(),
        r#"{"type":"subscribe","page":"network"}"#
    );

    let battery = Event::Battery(BatteryPage {
        figures: BatteryFigures {
            percent: 80,
            status: ChargeStatus::NotCharging,
            estimate: None,
            power_watts: Some(0.0),
            health_percent: Some(64.8),
            full_mah: Some(5803),
            design_mah: Some(8948),
            voltage_volts: Some(8.082),
            cycles: None,
            adapter_online: Some(true),
        },
        identity: BatteryIdentity::default(),
        adapter: None,
        fan: Some(FanSpeed {
            rpm: 2400,
            min_rpm: 0,
            max_rpm: 5300,
        }),
    });
    let mut value: serde_json::Value =
        serde_json::from_str(&serde_json::to_string(&battery).unwrap()).unwrap();
    value["extra_future_field"] = serde_json::json!(true);
    let parsed: Event = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, battery);

    let network = Event::Network(NetworkPage {
        info: None,
        throughput: Reading {
            download_total: 100,
            upload_total: 50,
            download_rate: 10.0,
            upload_rate: 5.0,
        },
        ping: Some(PingStats {
            mean_ms: 11.2,
            jitter_ms: 0.8,
        }),
        public_ip: Some(PublicIp {
            ipv4: Some("203.0.113.5".to_owned()),
            ipv6: None,
            country_code: Some("VN".to_owned()),
        }),
        public_ip_enabled: true,
    });
    let parsed: Event =
        serde_json::from_str(&serde_json::to_string(&network).unwrap()).unwrap();
    assert_eq!(parsed, network);
}
```

- [x] **Step 2: Run test to verify RED**

Run: `cargo test -p statsbard --test protocol`  
Expected: FAIL — `PROTOCOL_VERSION` is 1 and `Page::Battery`, `Page::Network`, `BatteryPage`, `NetworkPage` do not exist.

- [x] **Step 3: Implement protocol v2 and update all exhaustive matches & v1 test fixtures**

1. In `crates/core/src/ipc.rs`:
   - Import `AdapterInfo, BatteryFigures, BatteryIdentity` from `crate::battery`, `FanSpeed` from `crate::fan`, `NetworkInfo, PingStats, PublicIp` from `crate::network`, `Reading` from `crate::throughput`.
   - Set `pub const PROTOCOL_VERSION: u32 = 2;`.
   - Add `Battery, Network` to `Page` and `Battery(BatteryPage), Network(NetworkPage)` to `Event`.
   - Append:

```rust
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryPage {
    pub figures: BatteryFigures,
    pub identity: BatteryIdentity,
    pub adapter: Option<AdapterInfo>,
    pub fan: Option<FanSpeed>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkPage {
    /// `None` when disconnected or NetworkManager is unavailable.
    pub info: Option<NetworkInfo>,
    pub throughput: Reading,
    pub ping: Option<PingStats>,
    pub public_ip: Option<PublicIp>,
    pub public_ip_enabled: bool,
}
```

2. Update exhaustive matches so the workspace compiles cleanly at the end of Task 3:
   - `crates/daemon/src/launch.rs` (`page_arg`): add `Page::Battery => "battery", Page::Network => "network",`.
   - `crates/daemon/src/app.rs` (`reader_of`): add `Page::Battery => ReaderId::Battery, Page::Network => ReaderId::Network,`.
   - `crates/daemon/src/pages.rs` (`close`): add `Page::Battery | Page::Network => {}` (filled in Task 7).
   - `crates/daemon/src/run.rs`: expand `published: [Option<Event>; 4]`, expand `page_slot` (`Page::Battery => 2, Page::Network => 3`), and in `publish` add `Page::Battery | Page::Network => return,` (filled in Task 7).
   - `crates/panel/src/window.rs`: in `page_name` add `Page::Battery => "battery", Page::Network => "network",`; in `attach` add `Event::Battery(_) | Event::Network(_) => {},`.
3. Update the hardcoded protocol version literals in existing IPC tests:
   - `crates/daemon/tests/ipc.rs:23` (`HELLO` → `"{\"protocol\":2}\n"`) and `:414` (`client.send("{\"protocol\":2}\n")` → `client.send("{\"protocol\":99}\n")` so `another_protocol_version_is_refused` still sends a mismatched version).
   - `crates/daemon/tests/ipc_accept_failure.rs:25` (`"{\"protocol\":2}\n"`).
   - `crates/daemon/tests/daemon_ipc.rs:332-333` (`"{\"protocol\":2}\n"`).
   - `crates/panel/tests/link.rs:16` (`HELLO` → `"{\"protocol\":2}\n"`) and `:165,168` (`"{\"protocol\":2}\n"` → `"{\"protocol\":99}\n"` and `Err(LinkError::VersionMismatch { daemon: 99 })`).

- [x] **Step 4: Run tests to verify GREEN**

Run: `cargo test --workspace`
Expected: PASS across `statsbar-core`, `statsbar-readers`, `statsbard`, and `statsbar-panel`.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/core/src/ipc.rs crates/daemon/src/app.rs crates/daemon/src/launch.rs crates/daemon/src/pages.rs crates/daemon/src/run.rs crates/panel/src/window.rs crates/daemon/tests/protocol.rs crates/daemon/tests/ipc.rs crates/daemon/tests/ipc_accept_failure.rs crates/daemon/tests/daemon_ipc.rs crates/panel/tests/link.rs` — `feat(ipc): bump protocol to v2 with BatteryPage and NetworkPage`

---

### Task 4: Readers — Battery details, direct interface counters, `/proc/net/wireless`, and unprivileged ICMP ping

**Type:** feature  
**Test level:** integration (`cargo test -p statsbar-readers` against fixture filesystem trees and real loopback ICMP socket `127.0.0.1`)  
**Files:**
- Modify `crates/readers/Cargo.toml` (add `rustix = { version = "=1.1.6", features = ["net"] }`)
- Modify `crates/readers/src/battery.rs` (add `BatteryDetailsReader`)
- Modify `crates/readers/src/network.rs` (add `InterfaceCounters`, `WirelessSignalReader`)
- Create `crates/readers/src/ping.rs`
- Modify `crates/readers/src/lib.rs` (export `pub mod ping;`)
- Modify `crates/readers/tests/battery.rs`
- Modify `crates/readers/tests/network.rs`
- Create `crates/readers/tests/ping.rs`

**Interfaces:**
- Produces:
  - `BatteryDetailsReader::new(root: &Path)` → `read(&mut self) -> (BatteryIdentity, Option<AdapterInfo>, Vec<Problem>)`
  - `InterfaceCounters::new(root: &Path)` → `read(&mut self, interface: &str) -> io::Result<Sample>`
  - `WirelessSignalReader::new(root: &Path)` → `read(&mut self, interface: &str) -> io::Result<Option<i32>>`
  - `ping::icmp_checksum(data: &[u8]) -> u16`
  - `ping::ping_host(host: &str, count: usize, timeout: Duration) -> io::Result<Option<PingStats>>`

- [x] **Step 1: Write failing tests in `crates/readers/tests/battery.rs`, `crates/readers/tests/network.rs`, and `crates/readers/tests/ping.rs`**

In `crates/readers/tests/battery.rs` (add `mod support;` at top):

```rust
#[test]
fn battery_details_reads_identity_ucsi_missing_and_malformed() {
    let tree = support::Tree::new("battery-details");
    tree.write(
        "sys/class/power_supply/BAT0/uevent",
        "POWER_SUPPLY_MANUFACTURER=SMP\nPOWER_SUPPLY_MODEL_NAME=DELL C5GV285\nPOWER_SUPPLY_SERIAL_NUMBER=0000\nPOWER_SUPPLY_TECHNOLOGY=Li-poly\n",
    );
    tree.write(
        "sys/class/power_supply/ucsi-source-psy-USBC000:001/uevent",
        "POWER_SUPPLY_ONLINE=1\nPOWER_SUPPLY_VOLTAGE_MAX=20000000\nPOWER_SUPPLY_CURRENT_MAX=3000000\nPOWER_SUPPLY_USB_TYPE=C [PD] PD_PPS\n",
    );

    let mut reader = statsbar_readers::battery::BatteryDetailsReader::new(&tree.root);
    let (identity, adapter, problems) = reader.read();
    assert!(problems.is_empty(), "unexpected problems: {problems:?}");
    assert_eq!(identity.manufacturer.as_deref(), Some("SMP"));
    assert_eq!(identity.model.as_deref(), Some("DELL C5GV285"));
    assert_eq!(identity.serial.as_deref(), Some("0000"));
    assert_eq!(identity.technology.as_deref(), Some("Li-poly"));
    assert_eq!(adapter.as_ref().and_then(|a| a.max_watts), Some(60.0));
    assert_eq!(adapter.as_ref().and_then(|a| a.usb_type.as_deref()), Some("PD"));

    // Malformed UCSI reports a Problem and returns adapter = None.
    tree.write(
        "sys/class/power_supply/ucsi-source-psy-USBC000:001/uevent",
        "POWER_SUPPLY_ONLINE=notabool\n",
    );
    let (_, adapter, problems) = reader.read();
    assert_eq!(adapter, None);
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].0, "usb-c adapter");

    // Missing UCSI is not an error.
    let no_ucsi = support::Tree::new("battery-details-no-ucsi");
    no_ucsi.write(
        "sys/class/power_supply/BAT0/uevent",
        "POWER_SUPPLY_MANUFACTURER=SMP\n",
    );
    let mut reader = statsbar_readers::battery::BatteryDetailsReader::new(&no_ucsi.root);
    let (identity, adapter, problems) = reader.read();
    assert!(problems.is_empty());
    assert_eq!(identity.manufacturer.as_deref(), Some("SMP"));
    assert_eq!(adapter, None);
}
```

In `crates/readers/tests/network.rs` (add `mod support;` at top):

```rust
#[test]
fn interface_counters_reads_switches_and_rejects_bad_name_or_counter() {
    let tree = support::Tree::new("iface-counters");
    tree.write("sys/class/net/wlo1/statistics/rx_bytes", "12345\n");
    tree.write("sys/class/net/wlo1/statistics/tx_bytes", "6789\n");
    tree.write("sys/class/net/enp0s25/statistics/rx_bytes", "999\n");
    tree.write("sys/class/net/enp0s25/statistics/tx_bytes", "111\n");

    let mut counters = statsbar_readers::network::InterfaceCounters::new(&tree.root);
    let sample = counters.read("wlo1").expect("reads wlo1");
    assert_eq!(sample.interface, "wlo1");
    assert_eq!((sample.rx_bytes, sample.tx_bytes), (12345, 6789));

    let switched = counters.read("enp0s25").expect("switches to enp0s25");
    assert_eq!(switched.interface, "enp0s25");
    assert_eq!((switched.rx_bytes, switched.tx_bytes), (999, 111));

    let err = counters.read("../etc").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);

    tree.write("sys/class/net/enp0s25/statistics/rx_bytes", "oops\n");
    let err = counters.read("enp0s25").unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn wireless_signal_reader_reads_dbm_and_handles_missing_file() {
    let tree = support::Tree::new("wireless-signal");
    tree.write(
        "proc/net/wireless",
        "Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE\n face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n  wlo1: 0000   62.  -48.  -256        0      0      0      0    105        0\n",
    );
    let mut reader = statsbar_readers::network::WirelessSignalReader::new(&tree.root);
    assert_eq!(reader.read("wlo1").unwrap(), Some(-48));
    assert_eq!(reader.read("enp0s25").unwrap(), None);

    let empty = support::Tree::new("wireless-missing");
    let mut reader = statsbar_readers::network::WirelessSignalReader::new(&empty.root);
    assert_eq!(reader.read("wlo1").unwrap(), None);
}
```

Create `crates/readers/tests/ping.rs`:

```rust
use std::time::Duration;
use statsbar_readers::ping::{icmp_checksum, ping_host};

#[test]
fn icmp_checksum_matches_rfc_1071_echo_request() {
    let packet = [8u8, 0, 0, 0, 0x12, 0x34, 0x00, 0x01];
    let sum = icmp_checksum(&packet);
    let mut with_sum = packet;
    with_sum[2..4].copy_from_slice(&sum.to_be_bytes());
    assert_eq!(icmp_checksum(&with_sum), 0);
}

#[test]
fn ping_loopback_returns_bounded_stats() {
    let stats = ping_host("127.0.0.1", 2, Duration::from_secs(1))
        .expect("loopback ICMP should succeed on this host (ping_group_range allows it)")
        .expect("at least one loopback reply");
    assert!(stats.mean_ms >= 0.0 && stats.mean_ms < 500.0);
    assert!(stats.jitter_ms >= 0.0);
}

#[test]
fn ping_rejects_empty_host_and_zero_count() {
    assert!(ping_host("", 2, Duration::from_millis(100)).is_err());
    assert_eq!(ping_host("127.0.0.1", 0, Duration::from_millis(100)).unwrap(), None);
}
```

- [x] **Step 2: Run tests to verify RED**

Run: `cargo test -p statsbar-readers`  
Expected: FAIL — `BatteryDetailsReader`, `InterfaceCounters`, `WirelessSignalReader`, `ping` do not exist.

- [x] **Step 3: Implement the readers**

1. Add `rustix = { version = "=1.1.6", features = ["net"] }` to `crates/readers/Cargo.toml`.
2. In `crates/readers/src/battery.rs`, add `BatteryDetailsReader` (using bounded `ProcFile` for `BAT0/uevent` and `Reopening::read(parse)` with the real signature from `crates/readers/src/procfile.rs:74`):

```rust
use std::path::PathBuf;
use statsbar_core::battery::{AdapterInfo, BatteryIdentity, parse_ucsi_uevent, parse_uevent_identity};
use crate::cpu_details::Problem;
use crate::procfile::Reopening;

const UCSI_ADAPTER: &str = "sys/class/power_supply/ucsi-source-psy-USBC000:001/uevent";

pub struct BatteryDetailsReader {
    root: PathBuf,
    identity: Option<BatteryIdentity>,
    ucsi: Reopening,
}

impl BatteryDetailsReader {
    pub fn new(root: &Path) -> BatteryDetailsReader {
        BatteryDetailsReader {
            root: root.to_owned(),
            identity: None,
            ucsi: Reopening::new(root.join(UCSI_ADAPTER)),
        }
    }

    pub fn read(&mut self) -> (BatteryIdentity, Option<AdapterInfo>, Vec<Problem>) {
        let mut problems = Vec::new();
        if self.identity.is_none() {
            match ProcFile::open(&self.root.join(BATTERY))
                .and_then(|mut file| file.read().map(parse_uevent_identity))
            {
                Ok(identity) => self.identity = Some(identity),
                Err(error) => problems.push(("battery identity", error)),
            }
        }
        let adapter = match self.ucsi.read(parse_ucsi_uevent) {
            Ok(info) => Some(info),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                problems.push(("usb-c adapter", error));
                None
            }
        };
        (
            self.identity.clone().unwrap_or_default(),
            adapter,
            problems,
        )
    }
}
```

3. In `crates/readers/src/network.rs`, add `InterfaceCounters` and `WirelessSignalReader`:

```rust
use statsbar_core::network::{is_interface_name, parse_proc_net_wireless};
use crate::procfile::Reopening;

/// Reads `rx_bytes` and `tx_bytes` for a caller-supplied interface (such as NetworkManager's
/// active interface), keeping its files open while the interface stays the same.
pub struct InterfaceCounters {
    root: PathBuf,
    counters: Option<Counters>,
}

impl InterfaceCounters {
    pub fn new(root: &Path) -> InterfaceCounters {
        InterfaceCounters {
            root: root.to_owned(),
            counters: None,
        }
    }

    pub fn read(&mut self, interface: &str) -> io::Result<Sample> {
        if !is_interface_name(interface) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid network interface name",
            ));
        }
        let counters = match self.counters.take() {
            Some(counters) if counters.interface == interface => counters,
            _ => Counters::open(&self.root, interface.to_owned())?,
        };
        let counters = self.counters.insert(counters);
        let rx_bytes = read_counter(&mut counters.rx, "rx_bytes")?;
        let tx_bytes = read_counter(&mut counters.tx, "tx_bytes")?;
        Ok(Sample {
            interface: counters.interface.clone(),
            rx_bytes,
            tx_bytes,
        })
    }
}

pub struct WirelessSignalReader {
    file: Reopening,
}

impl WirelessSignalReader {
    pub fn new(root: &Path) -> WirelessSignalReader {
        WirelessSignalReader {
            file: Reopening::new(root.join("proc/net/wireless")),
        }
    }

    pub fn read(&mut self, interface: &str) -> io::Result<Option<i32>> {
        match self
            .file
            .read(|text| Some(parse_proc_net_wireless(text, interface)))
        {
            Ok(dbm) => Ok(dbm),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}
```

4. Create `crates/readers/src/ping.rs` (using `rustix::net::sockopt::Timeout` and `recvfrom` returning `(len, _, _)` for `&mut [u8; 128]`):

```rust
//! Unprivileged ICMPv4/ICMPv6 echo (`SOCK_DGRAM` + `IPPROTO_ICMP`/`IPPROTO_ICMPV6`), relying on
//! Linux `net.ipv4.ping_group_range`. Blocking — run on `statsbar-worker`, never the main loop.

use std::io;
use std::net::{IpAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs};
use std::time::{Duration, Instant};

use rustix::net::sockopt::{Timeout, set_socket_timeout};
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType, ipproto, recvfrom, sendto,
    socket_with,
};
use statsbar_core::network::{PingStats, ping_stats};

const ICMPV4_ECHO_REQUEST: u8 = 8;
const ICMPV4_ECHO_REPLY: u8 = 0;
const ICMPV6_ECHO_REQUEST: u8 = 128;
const ICMPV6_ECHO_REPLY: u8 = 129;

/// RFC 1071 16-bit one's complement checksum.
pub fn icmp_checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for chunk in &mut chunks {
        sum += u32::from(u16::from_be_bytes([chunk[0], chunk[1]]));
    }
    if let Some(&byte) = chunks.remainder().first() {
        sum += u32::from(u16::from_be_bytes([byte, 0]));
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// Sends `count` ICMP echo requests to `host` with per-echo `timeout`, returning mean latency and
/// jitter across replies received.
pub fn ping_host(host: &str, count: usize, timeout: Duration) -> io::Result<Option<PingStats>> {
    if host.trim().is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty ping host"));
    }
    if count == 0 {
        return Ok(None);
    }
    let addr = resolve(host)?;
    let (domain, proto, req_type, reply_type) = match addr {
        IpAddr::V4(_) => (
            AddressFamily::INET,
            ipproto::ICMP,
            ICMPV4_ECHO_REQUEST,
            ICMPV4_ECHO_REPLY,
        ),
        IpAddr::V6(_) => (
            AddressFamily::INET6,
            ipproto::ICMPV6,
            ICMPV6_ECHO_REQUEST,
            ICMPV6_ECHO_REPLY,
        ),
    };
    let sock = socket_with(domain, SocketType::DGRAM, SocketFlags::CLOEXEC, Some(proto))
        .map_err(io::Error::from)?;
    set_socket_timeout(&sock, Timeout::Send, Some(timeout)).map_err(io::Error::from)?;

    let mut samples = Vec::with_capacity(count);
    let mut buf = [0u8; 128];
    let limit = u16::try_from(count).unwrap_or(u16::MAX);
    for seq in 1..=limit {
        let mut packet = [0u8; 8];
        packet[0] = req_type;
        packet[6..8].copy_from_slice(&seq.to_be_bytes());
        if matches!(addr, IpAddr::V4(_)) {
            let sum = icmp_checksum(&packet);
            packet[2..4].copy_from_slice(&sum.to_be_bytes());
        }
        let sent_at = Instant::now();
        let send_res = match addr {
            IpAddr::V4(v4) => sendto(&sock, &packet, SendFlags::empty(), &SocketAddrV4::new(v4, 0)),
            IpAddr::V6(v6) => {
                sendto(&sock, &packet, SendFlags::empty(), &SocketAddrV6::new(v6, 0, 0, 0))
            }
        };
        if send_res.is_err() {
            continue;
        }
        loop {
            let Some(remaining) = timeout.checked_sub(sent_at.elapsed()) else {
                break;
            };
            if remaining.is_zero() {
                break;
            }
            let _ = set_socket_timeout(&sock, Timeout::Recv, Some(remaining));
            match recvfrom(&sock, &mut buf, RecvFlags::empty()) {
                Ok((len, _, _)) if len >= 8 => {
                    let init = &buf[..len.min(buf.len())];
                    let r_type = init[0];
                    let r_seq = u16::from_be_bytes([init[6], init[7]]);
                    if r_type == reply_type && r_seq == seq {
                        samples.push(sent_at.elapsed().as_secs_f64() * 1000.0);
                        break;
                    }
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    }
    Ok(ping_stats(&samples))
}

fn resolve(host: &str) -> io::Result<IpAddr> {
    if let Ok(ip) = host.trim().parse::<IpAddr>() {
        return Ok(ip);
    }
    (host.trim(), 0)
        .to_socket_addrs()?
        .next()
        .map(|addr| addr.ip())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no address for ping host"))
}
```

5. Export `pub mod ping;` in `crates/readers/src/lib.rs`.

- [x] **Step 4: Run tests to verify GREEN**

Run: `cargo test -p statsbar-readers`  
Expected: PASS (including `ping_loopback_returns_bounded_stats` against real loopback ICMP socket).

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/readers/Cargo.toml Cargo.lock crates/readers/src/battery.rs crates/readers/src/network.rs crates/readers/src/ping.rs crates/readers/src/lib.rs crates/readers/tests/battery.rs crates/readers/tests/network.rs crates/readers/tests/ping.rs` — `feat(readers): add battery details, interface counters, wireless dBm, and ICMP ping`

---

### Task 5: Daemon — Config `[network]`, `ureq` Public IP client, and `statsbar-worker` thread

**Type:** feature  
**Test level:** integration (`cargo test -p statsbard --test config --test public_ip --test worker --test app --test app_pages` against a real local `TcpListener` HTTP server)  
**Files:**
- Modify `crates/daemon/Cargo.toml` (add `ureq = "=3.5.2"`)
- Modify `crates/daemon/src/config.rs` (add `NetworkConfig`)
- Create `crates/daemon/src/public_ip.rs`
- Create `crates/daemon/src/worker.rs`
- Modify `crates/daemon/src/lib.rs` (export `pub mod public_ip; pub mod worker;`)
- Modify `crates/daemon/tests/config.rs` (update `Config { items }` literals at lines 18, 175 + add `[network]` test)
- Modify `crates/daemon/tests/app.rs` (update `Config { items }` literals at lines 18, 82)
- Modify `crates/daemon/tests/app_pages.rs` (update `Config { items }` literal at line 18)
- Create `crates/daemon/tests/public_ip.rs`
- Create `crates/daemon/tests/worker.rs`

**Interfaces:**
- Produces:
  - `config::NetworkConfig { pub public_ip: bool, pub ping_host: String }` on `Config { pub items: Items, pub network: NetworkConfig }`
  - `public_ip::Endpoints { pub ipv4: String, pub ipv6: String, pub country: String }` (with `Endpoints::production()`)
  - `public_ip::fetch(endpoints: &Endpoints, timeout: Duration) -> PublicIp`
  - `worker::Worker::spawn(endpoints: Endpoints)` → `request_ping(&mut self, generation: u64, host: String) -> bool`, `request_public_ip(&mut self, generation: u64) -> bool`, `recv(&mut self)` (async), `WorkerResult::{Ping { generation: u64, stats: Option<PingStats> }, PublicIp { generation: u64, ip: PublicIp }}`

- [x] **Step 1: Write failing tests in `crates/daemon/tests/config.rs`, `public_ip.rs`, and `worker.rs`**

Append to `crates/daemon/tests/config.rs`:

```rust
#[test]
fn network_config_defaults_parses_and_survives_item_save() {
    let default = statsbard::config::parse("").unwrap();
    assert!(default.network.public_ip);
    assert_eq!(default.network.ping_host, "1.1.1.1");

    let custom_text = "[network]\npublic_ip = false\nping_host = \"8.8.8.8\"\n";
    let custom = statsbard::config::parse(custom_text).unwrap();
    assert!(!custom.network.public_ip);
    assert_eq!(custom.network.ping_host, "8.8.8.8");

    let mut updated = custom.clone();
    updated.items.cpu = false;
    let rewritten = statsbard::config::update_text(custom_text, &updated).unwrap();
    let reparsed = statsbard::config::parse(&rewritten).unwrap();
    assert!(!reparsed.items.cpu);
    assert!(!reparsed.network.public_ip);
    assert_eq!(reparsed.network.ping_host, "8.8.8.8");
}
```

Create `crates/daemon/tests/public_ip.rs`:

```rust
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use statsbard::public_ip::{Endpoints, fetch};

fn serve_once(body: &'static str, delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 512];
            let _ = stream.read(&mut req);
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}/")
}

#[test]
fn fetch_parses_valid_replies() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.5\n", Duration::ZERO),
        ipv6: serve_once("2001:db8::1\n", Duration::ZERO),
        country: serve_once("vn\n", Duration::ZERO),
    };
    let ip = fetch(&endpoints, Duration::from_secs(2));
    assert_eq!(ip.ipv4.as_deref(), Some("203.0.113.5"));
    assert_eq!(ip.ipv6.as_deref(), Some("2001:db8::1"));
    assert_eq!(ip.country_code.as_deref(), Some("VN"));
}

#[test]
fn fetch_rejects_empty_oversized_and_invalid_replies() {
    let big: &'static str = Box::leak("1".repeat(512).into_boxed_str());
    let endpoints = Endpoints {
        ipv4: serve_once("", Duration::ZERO),
        ipv6: serve_once(big, Duration::ZERO),
        country: serve_once("INVALID", Duration::ZERO),
    };
    let ip = fetch(&endpoints, Duration::from_secs(2));
    assert_eq!(ip.ipv4, None);
    assert_eq!(ip.ipv6, None);
    assert_eq!(ip.country_code, None);
}

#[test]
fn fetch_enforces_shared_deadline() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.5", Duration::from_millis(600)),
        ipv6: serve_once("2001:db8::1", Duration::from_millis(600)),
        country: serve_once("US", Duration::from_millis(600)),
    };
    let start = Instant::now();
    let ip = fetch(&endpoints, Duration::from_millis(150));
    assert!(start.elapsed() < Duration::from_millis(500));
    assert_eq!(ip.ipv4, None);
    assert_eq!(ip.ipv6, None);
    assert_eq!(ip.country_code, None);
}
```

Create `crates/daemon/tests/worker.rs`:

```rust
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use statsbard::public_ip::Endpoints;
use statsbard::worker::{Worker, WorkerResult};

fn serve_once(body: &'static str, delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 512];
            let _ = stream.read(&mut req);
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}/")
}

#[test]
fn worker_runs_off_main_thread_coalesces_jobs_and_preserves_generation() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.9", Duration::from_millis(150)),
        ipv6: serve_once("", Duration::ZERO),
        country: serve_once("US", Duration::ZERO),
    };
    let mut worker = Worker::spawn(endpoints);

    let start = Instant::now();
    assert!(worker.request_public_ip(7));
    assert!(!worker.request_public_ip(7), "duplicate in-flight public_ip must coalesce");
    assert!(worker.request_ping(7, "127.0.0.1".to_owned()));
    assert!(!worker.request_ping(7, "127.0.0.1".to_owned()), "duplicate in-flight ping must coalesce");
    assert!(start.elapsed() < Duration::from_millis(50), "requests must not block caller");

    let mut saw_ip = false;
    let mut saw_ping = false;
    for _ in 0..2 {
        match async_io::block_on(worker.recv()).expect("worker result") {
            WorkerResult::PublicIp { generation, ip } => {
                assert_eq!(generation, 7);
                assert_eq!(ip.ipv4.as_deref(), Some("203.0.113.9"));
                assert_eq!(ip.country_code.as_deref(), Some("US"));
                saw_ip = true;
            }
            WorkerResult::Ping { generation, stats } => {
                assert_eq!(generation, 7);
                assert!(stats.is_some());
                saw_ping = true;
            }
        }
    }
    assert!(saw_ip && saw_ping);
    assert!(worker.request_public_ip(8));
    assert!(worker.request_ping(8, "127.0.0.1".to_owned()));
}
```

- [x] **Step 2: Run tests to verify RED**

Run: `cargo test -p statsbard --test config --test public_ip --test worker`  
Expected: FAIL — `NetworkConfig`, `public_ip`, and `worker` do not exist.

- [x] **Step 3: Implement `config.rs`, `public_ip.rs`, `worker.rs`, and update `Config` literals in tests**

1. Add `ureq = "=3.5.2"` to `crates/daemon/Cargo.toml` and run `cargo check -p statsbard` to update `Cargo.lock`.
2. In `crates/daemon/src/config.rs`, add `NetworkConfig`:

```rust
pub const DEFAULT_PING_HOST: &str = "1.1.1.1";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub public_ip: bool,
    pub ping_host: String,
}

impl Default for NetworkConfig {
    fn default() -> NetworkConfig {
        NetworkConfig {
            public_ip: true,
            ping_host: DEFAULT_PING_HOST.to_owned(),
        }
    }
}
```
Add `pub network: NetworkConfig` to `Config`. Update `Config { items }` literals in `crates/daemon/tests/config.rs:18,175`, `crates/daemon/tests/app.rs:18,82`, and `crates/daemon/tests/app_pages.rs:18` to `Config { items, ..Config::default() }`.

3. Create `crates/daemon/src/public_ip.rs` (sharing one 5 s deadline across all 3 requests):

```rust
//! Public IPv4, IPv6, and country code lookup over HTTPS. Runs on `statsbar-worker` only.

use std::time::{Duration, Instant};

use statsbar_core::network::{PublicIp, parse_country_code, parse_public_ip_reply};
use ureq::Agent;

const MAX_BODY_BYTES: u64 = 256;
pub const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub ipv4: String,
    pub ipv6: String,
    pub country: String,
}

impl Endpoints {
    pub fn production() -> Endpoints {
        Endpoints {
            ipv4: "https://api.ipify.org".to_owned(),
            ipv6: "https://api6.ipify.org".to_owned(),
            country: "https://ipinfo.io/country".to_owned(),
        }
    }
}

pub fn fetch(endpoints: &Endpoints, total_timeout: Duration) -> PublicIp {
    let deadline = Instant::now() + total_timeout;
    PublicIp {
        ipv4: fetch_one(&endpoints.ipv4, deadline).and_then(|s| parse_public_ip_reply(&s)),
        ipv6: fetch_one(&endpoints.ipv6, deadline).and_then(|s| parse_public_ip_reply(&s)),
        country_code: fetch_one(&endpoints.country, deadline).and_then(|s| parse_country_code(&s)),
    }
}

fn fetch_one(url: &str, deadline: Instant) -> Option<String> {
    let remaining = deadline.checked_duration_since(Instant::now())?;
    if remaining.is_zero() {
        return None;
    }
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(remaining))
        .build()
        .into();
    let mut response = agent.get(url).call().ok()?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .ok()
}
```

4. Create `crates/daemon/src/worker.rs` (tagging jobs and results with `generation: u64`):

```rust
//! Single named worker thread (`statsbar-worker`) for blocking HTTP and ICMP calls so they never
//! stall the daemon's main polling or tray loop.

use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender, bounded};
use statsbar_core::network::{PingStats, PublicIp};
use statsbar_readers::ping::ping_host;

use crate::public_ip::{self, Endpoints};

const PING_COUNT: usize = 3;
const PING_TIMEOUT: Duration = Duration::from_secs(1);

enum WorkerJob {
    Ping { generation: u64, host: String },
    PublicIp { generation: u64 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkerResult {
    Ping {
        generation: u64,
        stats: Option<PingStats>,
    },
    PublicIp {
        generation: u64,
        ip: PublicIp,
    },
}

pub struct Worker {
    jobs: Sender<WorkerJob>,
    results: Receiver<WorkerResult>,
    ping_in_flight: bool,
    public_ip_in_flight: bool,
}

impl Worker {
    pub fn spawn(endpoints: Endpoints) -> Worker {
        let (job_tx, job_rx) = bounded::<WorkerJob>(4);
        let (res_tx, res_rx) = bounded::<WorkerResult>(4);
        thread::Builder::new()
            .name("statsbar-worker".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv_blocking() {
                    let result = match job {
                        WorkerJob::Ping { generation, host } => {
                            let stats = ping_host(&host, PING_COUNT, PING_TIMEOUT).ok().flatten();
                            WorkerResult::Ping { generation, stats }
                        }
                        WorkerJob::PublicIp { generation } => WorkerResult::PublicIp {
                            generation,
                            ip: public_ip::fetch(&endpoints, public_ip::TIMEOUT),
                        },
                    };
                    if res_tx.send_blocking(result).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn statsbar-worker thread");
        Worker {
            jobs: job_tx,
            results: res_rx,
            ping_in_flight: false,
            public_ip_in_flight: false,
        }
    }

    /// Queues a ping burst unless one is already in flight. Never blocks.
    pub fn request_ping(&mut self, generation: u64, host: String) -> bool {
        if self.ping_in_flight {
            return false;
        }
        if self
            .jobs
            .try_send(WorkerJob::Ping { generation, host })
            .is_ok()
        {
            self.ping_in_flight = true;
            true
        } else {
            false
        }
    }

    /// Queues a public IP lookup unless one is already in flight. Never blocks.
    pub fn request_public_ip(&mut self, generation: u64) -> bool {
        if self.public_ip_in_flight {
            return false;
        }
        if self
            .jobs
            .try_send(WorkerJob::PublicIp { generation })
            .is_ok()
        {
            self.public_ip_in_flight = true;
            true
        } else {
            false
        }
    }

    pub async fn recv(&mut self) -> Option<WorkerResult> {
        let result = self.results.recv().await.ok()?;
        match &result {
            WorkerResult::Ping { .. } => self.ping_in_flight = false,
            WorkerResult::PublicIp { .. } => self.public_ip_in_flight = false,
        }
        Some(result)
    }
}
```

5. Export `pub mod public_ip; pub mod worker;` in `crates/daemon/src/lib.rs`.

- [x] **Step 4: Run tests to verify GREEN**

Run: `cargo test -p statsbard --test config --test public_ip --test worker --test app --test app_pages`  
Expected: PASS.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/daemon/Cargo.toml Cargo.lock crates/daemon/src/config.rs crates/daemon/src/public_ip.rs crates/daemon/src/worker.rs crates/daemon/src/lib.rs crates/daemon/tests/config.rs crates/daemon/tests/app.rs crates/daemon/tests/app_pages.rs crates/daemon/tests/public_ip.rs crates/daemon/tests/worker.rs` — `feat(daemon): add [network] config, bounded ureq public IP fetcher, and worker thread`

---

### Task 6: Daemon — NetworkManager D-Bus watcher (`crates/daemon/src/nm.rs`)

**Type:** feature  
**Test level:** integration (`cargo test -p statsbard --test nm` against a mock NetworkManager D-Bus service on a private `dbus-daemon`)  
**Files:**
- Create `crates/daemon/src/nm.rs`
- Modify `crates/daemon/src/lib.rs` (export `pub mod nm;`)
- Create `crates/daemon/tests/nm.rs`

**Interfaces:**
- Produces in `statsbard::nm`:
  - `NetworkWatch::start(connection: &zbus::Connection) -> zbus::Result<NetworkWatch>`
  - `NetworkWatch::start_at(connection: &zbus::Connection, destination: &'static str) -> zbus::Result<NetworkWatch>`
  - `NetworkWatch::read(&self, connection: &zbus::Connection) -> Option<NetworkInfo>` (async, bounded by `CALL_TIMEOUT`)
  - `NetworkWatch::next_change(&mut self) -> Option<()>` (async, yields on `PrimaryConnection` `PropertiesChanged`)

- [x] **Step 1: Write failing integration test in `crates/daemon/tests/nm.rs`**

Create `crates/daemon/tests/nm.rs` testing: (1) Wi-Fi with IPv4 + global IPv6 + IPv4/IPv6 DNS + 5 GHz band/channel, (2) Ethernet (`DeviceType = 1`, `IpInterface = ""` falling back to `Interface = "enp0s25"`, IPv6-only with `Ip4Config = "/"`), (3) disconnect (`PrimaryConnection = "/"`), and (4) missing service returning `Err`:

```rust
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
    fn ip_interface(&self) -> String { self.ip_iface.to_owned() }
    #[zbus(property)]
    fn interface(&self) -> String { self.iface.to_owned() }
    #[zbus(property)]
    fn device_type(&self) -> u32 { self.dev_type }
    #[zbus(property)]
    fn hw_address(&self) -> String { self.mac.to_owned() }
}

struct MockWireless;
#[interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl MockWireless {
    #[zbus(property)]
    fn bitrate(&self) -> u32 { 1_733_300 }
    #[zbus(property)]
    fn active_access_point(&self) -> OwnedObjectPath {
        ObjectPath::try_from("/org/freedesktop/NetworkManager/AccessPoint/1").unwrap().into()
    }
}

struct MockAp;
#[interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl MockAp {
    #[zbus(property)]
    fn ssid(&self) -> Vec<u8> { b"TestNet".to_vec() }
    #[zbus(property)]
    fn frequency(&self) -> u32 { 5240 }
    #[zbus(property)]
    fn strength(&self) -> u8 { 72 }
}

struct MockIp4;
#[interface(name = "org.freedesktop.NetworkManager.IP4Config")]
impl MockIp4 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut m = HashMap::new();
        m.insert("address".to_owned(), Value::from("192.0.2.10").try_into().unwrap());
        vec![m]
    }
    #[zbus(property)]
    fn gateway(&self) -> String { "192.0.2.1".to_owned() }
    #[zbus(property)]
    fn nameserver_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut m = HashMap::new();
        m.insert("address".to_owned(), Value::from("192.0.2.1").try_into().unwrap());
        vec![m]
    }
}

struct MockIp6;
#[interface(name = "org.freedesktop.NetworkManager.IP6Config")]
impl MockIp6 {
    #[zbus(property)]
    fn address_data(&self) -> Vec<HashMap<String, OwnedValue>> {
        let mut link = HashMap::new();
        link.insert("address".to_owned(), Value::from("fe80::1").try_into().unwrap());
        let mut global = HashMap::new();
        global.insert("address".to_owned(), Value::from("2001:db8::4").try_into().unwrap());
        vec![link, global]
    }
    #[zbus(property)]
    fn gateway(&self) -> String { "fe80::ff".to_owned() }
    #[zbus(property)]
    fn nameservers(&self) -> Vec<Vec<u8>> {
        vec![[0x20, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x53].to_vec()]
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
                    primary: ObjectPath::try_from("/org/freedesktop/NetworkManager/ActiveConnection/2")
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
                MockDevice { ip_iface: "wlo1", iface: "wlo1", dev_type: 2, mac: "02:00:00:00:00:01" },
            )
            .unwrap()
            .serve_at("/org/freedesktop/NetworkManager/Devices/3", MockWireless)
            .unwrap()
            .serve_at(
                "/org/freedesktop/NetworkManager/Devices/4",
                MockDevice { ip_iface: "", iface: "enp0s25", dev_type: 1, mac: "AA:BB:CC:DD:EE:FF" },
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
        assert_eq!(info.ipv4.as_deref(), Some("192.0.2.10"));
        assert_eq!(info.ipv6.as_deref(), Some("2001:db8::4"));
        assert_eq!(info.dns, vec!["192.0.2.1", "2001:db8::53"]);
        let wifi = info.wifi.expect("wifi details");
        assert_eq!(wifi.ssid, "TestNet");
        assert_eq!(wifi.band, Some(WifiBand::Ghz5));
        assert_eq!(wifi.channel, Some(48));

        // Drain initial cached value notification.
        let _ = future::or(
            async { watch.next_change().await },
            async { async_io::Timer::after(Duration::from_millis(200)).await; None },
        )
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
            nm.primary_connection_changed(iface_ref.signal_emitter()).await.unwrap();
        }
        assert!(watch.next_change().await.is_some());
        let eth = watch.read(&client).await.expect("ipv6-only ethernet");
        assert_eq!(eth.interface, "enp0s25");
        assert_eq!(eth.kind, ConnectionKind::Ethernet);
        assert_eq!(eth.ipv4, None);
        assert_eq!(eth.ipv6.as_deref(), Some("2001:db8::4"));
        assert_eq!(eth.gateway.as_deref(), Some("fe80::ff"));
        assert_eq!(eth.wifi, None);

        // Emit disconnect ("/").
        {
            let mut nm = iface_ref.get_mut().await;
            nm.primary = ObjectPath::try_from("/").unwrap().into();
            nm.primary_connection_changed(iface_ref.signal_emitter()).await.unwrap();
        }
        assert!(watch.next_change().await.is_some());
        assert_eq!(watch.read(&client).await, None);
    });
}
```

- [x] **Step 2: Run test to verify RED**

Run: `cargo test -p statsbard --test nm`  
Expected: FAIL — `statsbard::nm` does not exist.

- [x] **Step 3: Implement `crates/daemon/src/nm.rs`**

Create `crates/daemon/src/nm.rs`:

```rust
//! Active network connection state from NetworkManager on the system bus.

use std::collections::HashMap;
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
        let proxy: zbus::Proxy<'static> = Builder::new(connection)
            .destination(destination)?
            .path(NM_PATH)?
            .interface(NM_IFACE)?
            .cache_properties(CacheProperties::Yes)
            .build()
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
        let fut = async { self.read_inner(connection).await };
        let timeout = async {
            Timer::after(READ_TIMEOUT).await;
            None
        };
        future::or(fut, timeout).await
    }

    async fn read_inner(&self, connection: &zbus::Connection) -> Option<NetworkInfo> {
        let primary: OwnedObjectPath = self.proxy.get_property("PrimaryConnection").await.ok()?;
        if primary.as_str() == "/" || primary.as_str().is_empty() {
            return None;
        }
        let active = proxy_uncached(connection, self.destination, primary.as_str(), ACTIVE_IFACE)
            .await
            .ok()?;
        let devices: Vec<OwnedObjectPath> = active.get_property("Devices").await.ok()?;
        let dev_path = devices.first()?;
        let dev = proxy_uncached(connection, self.destination, dev_path.as_str(), DEVICE_IFACE)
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
```

Export `pub mod nm;` in `crates/daemon/src/lib.rs`.

- [x] **Step 4: Run test to verify GREEN**

Run: `cargo test -p statsbard --test nm`  
Expected: PASS.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/daemon/src/nm.rs crates/daemon/src/lib.rs crates/daemon/tests/nm.rs` — `feat(daemon): add NetworkManager D-Bus watcher`

---

### Task 7: Daemon — Wire `Page::Battery`, `Page::Network`, Fan-with-Battery scheduling, NetworkManager, and Worker into `App`, `Pages`, and `Daemon`

**Type:** feature  
**Test level:** integration (`cargo test -p statsbard --test app_pages --test pages --test daemon_ipc --test tray`)  
**Files:**
- Modify `crates/daemon/src/app.rs`
- Modify `crates/daemon/src/tray.rs` (use `menu_page_of` so tray menus stay unchanged until Plan 05b)
- Modify `crates/daemon/src/pages.rs`
- Modify `crates/daemon/src/run.rs`
- Modify `crates/daemon/tests/app_pages.rs`
- Modify `crates/daemon/tests/pages.rs`
- Modify `crates/daemon/tests/daemon_ipc.rs`

**Interfaces:**
- Produces:
  - `app::PAGES: [Page; 4] = [Page::Cpu, Page::Memory, Page::Battery, Page::Network]`
  - `app::readers_of(Page) -> &'static [ReaderId]` (`Page::Battery => &[ReaderId::Battery, ReaderId::Fan]`)
  - `app::pages_for_reader(ReaderId) -> &'static [Page]`
  - `app::menu_page_of(ReaderId) -> Option<Page>` (returns `Some(Cpu | Memory)` in 05a; extended in 05b)
  - `Pages::battery(&mut self, figures: BatteryFigures, fan: Option<FanSpeed>) -> (BatteryPage, Vec<Problem>)`
  - `Pages::network(&mut self, now_nanos: u64, info: Option<NetworkInfo>, throughput: Reading, public_ip_enabled: bool) -> (NetworkPage, NetworkWork, Vec<Problem>)`
  - `Pages::on_interface_changed(&mut self)` (increments `generation`, clears cached `PublicIp` and `PingStats`)
  - `Pages::record_ping(&mut self, generation: u64, stats: Option<PingStats>) -> bool`
  - `Pages::record_public_ip(&mut self, generation: u64, now_nanos: u64, ip: PublicIp) -> bool`

- [x] **Step 1: Write failing tests in `crates/daemon/tests/app_pages.rs`, `pages.rs`, and `daemon_ipc.rs`**

1. In `crates/daemon/tests/app_pages.rs`:
   - Update lines 7, 40–41, 226–231 to test `readers_of`, `pages_for_reader`, and `menu_page_of`, and append:

```rust
#[test]
fn opening_battery_page_reads_both_battery_and_fan_when_hidden() {
    use statsbar_core::ipc::Page;
    use statsbar_core::schedule::ReaderId::{Battery, Fan};
    use statsbard::app::{App, menu_page_of, pages_for_reader, readers_of};
    use statsbard::config::Config;

    assert_eq!(readers_of(Page::Battery), &[Battery, Fan]);
    assert_eq!(pages_for_reader(Fan), &[Page::Battery]);
    assert_eq!(menu_page_of(Battery), None);
    assert_eq!(menu_page_of(Fan), None);

    let mut config = Config::default();
    config.items.battery = false;
    config.items.fan = false;
    let mut app = App::new(config, false);
    app.power_saver = true;
    assert!(!app.is_read(Battery) && !app.is_read(Fan));

    for &id in readers_of(Page::Battery) {
        app.set_page_open(id, true);
    }
    assert!(app.is_read(Battery) && app.is_read(Fan));
    let due = app.due(0);
    assert!(due.contains(&Battery) && due.contains(&Fan));

    for &id in readers_of(Page::Battery) {
        app.set_page_open(id, false);
    }
    assert!(!app.is_read(Battery) && !app.is_read(Fan));
}
```

2. Append to `crates/daemon/tests/pages.rs` (using `CARGO_TARGET_TMPDIR` like the existing `Machine` helper):

```rust
#[test]
fn battery_page_reads_details_fan_and_closes_cleanly() {
    use statsbar_core::battery::{BatteryFigures, ChargeStatus};
    use statsbar_core::fan::FanSpeed;
    use statsbar_core::ipc::Page;
    use statsbard::pages::{Pages, System};

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("pages-battery-test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sys/class/power_supply/BAT0")).unwrap();
    std::fs::write(
        root.join("sys/class/power_supply/BAT0/uevent"),
        "POWER_SUPPLY_MANUFACTURER=SMP\nPOWER_SUPPLY_MODEL_NAME=DELL\n",
    )
    .unwrap();
    let mut pages = Pages::new(&root, System { own_uid: 1000, page_size: 4096, ticks_per_second: 100 });
    let figures = BatteryFigures {
        percent: 80,
        status: ChargeStatus::NotCharging,
        estimate: None,
        power_watts: None,
        health_percent: None,
        full_mah: None,
        design_mah: None,
        voltage_volts: None,
        cycles: None,
        adapter_online: Some(true),
    };
    let fan = Some(FanSpeed { rpm: 2000, min_rpm: 0, max_rpm: 5300 });
    let (page, problems) = pages.battery(figures, fan);
    assert!(problems.is_empty());
    assert_eq!(page.identity.manufacturer.as_deref(), Some("SMP"));
    assert_eq!(page.adapter, None);
    assert_eq!(page.fan, fan);
    pages.close(Page::Battery);
}

#[test]
fn network_page_enriches_wifi_throttles_caches_guards_generation_and_handles_disconnect() {
    use statsbar_core::ipc::Page;
    use statsbar_core::network::{ConnectionKind, NetworkInfo, PingStats, PublicIp, WifiInfo};
    use statsbar_core::throughput::Reading;
    use statsbard::pages::{Pages, System};

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("pages-network-test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("proc/net")).unwrap();
    std::fs::write(
        root.join("proc/net/wireless"),
        "Inter-| sta-|   Quality        |   Discarded packets               | Missed | WE\n face | tus | link level noise |  nwid  crypt   frag  retry   misc | beacon | 22\n  wlo1: 0000   62.  -48.  -256        0      0      0      0    105        0\n",
    )
    .unwrap();
    let mut pages = Pages::new(&root, System { own_uid: 1000, page_size: 4096, ticks_per_second: 100 });

    let info = NetworkInfo {
        interface: "wlo1".to_owned(),
        kind: ConnectionKind::Wifi,
        mac: None,
        ipv4: Some("192.168.1.2".to_owned()),
        ipv6: None,
        gateway: Some("192.168.1.1".to_owned()),
        dns: vec![],
        wifi: Some(WifiInfo {
            ssid: "TestNet".to_owned(),
            signal_percent: Some(72),
            signal_dbm: None,
            frequency_mhz: Some(5240),
            band: None,
            channel: None,
            bitrate_mbps: None,
        }),
    };
    let reading = Reading::default();

    // Disconnected (info = None) requests neither ping nor public IP.
    let (page, work, _) = pages.network(500_000_000, None, reading, true);
    assert!(!work.need_ping && !work.need_public_ip);
    assert_eq!(page.info, None);

    // Connected: enriches signal_dbm and requests ping + public IP.
    let (page, work, _) = pages.network(1_000_000_000, Some(info.clone()), reading, true);
    assert_eq!(page.info.as_ref().and_then(|i| i.wifi.as_ref()).and_then(|w| w.signal_dbm), Some(-48));
    assert!(work.need_ping && work.need_public_ip);
    let gen1 = work.generation;

    assert!(pages.record_ping(gen1, Some(PingStats { mean_ms: 10.0, jitter_ms: 1.0 })));
    assert!(pages.record_public_ip(
        gen1,
        1_000_000_000,
        PublicIp { ipv4: Some("203.0.113.5".to_owned()), ipv6: None, country_code: Some("VN".to_owned()) },
    ));

    // 1 s later: ping throttled (2 s), public IP cached (10 min).
    let (page, work, _) = pages.network(2_000_000_000, Some(info.clone()), reading, true);
    assert!(!work.need_ping && !work.need_public_ip);
    assert_eq!(page.ping.map(|p| p.mean_ms), Some(10.0));
    assert_eq!(page.public_ip.as_ref().and_then(|p| p.ipv4.as_deref()), Some("203.0.113.5"));

    // Route change clears state and bumps generation; stale gen1 results are ignored.
    pages.on_interface_changed();
    assert!(!pages.record_public_ip(
        gen1,
        2_100_000_000,
        PublicIp { ipv4: Some("198.51.100.1".to_owned()), ipv6: None, country_code: None },
    ));
    let (page, work, _) = pages.network(2_500_000_000, Some(info.clone()), reading, true);
    assert_eq!(page.ping, None);
    assert_eq!(page.public_ip, None);
    assert!(work.need_ping && work.need_public_ip && work.generation > gen1);

    // All-None PublicIp reply respects 10 min cooldown (does not hammer endpoints every 1 s).
    assert!(pages.record_public_ip(work.generation, 2_500_000_000, PublicIp::default()));
    let (page, work2, _) = pages.network(3_500_000_000, Some(info.clone()), reading, true);
    assert_eq!(page.public_ip, None);
    assert!(!work2.need_public_ip);

    // Manual refresh clears cooldown; disabled public_ip never requests it.
    pages.refresh(Page::Network);
    let (_, work3, _) = pages.network(3_600_000_000, Some(info.clone()), reading, true);
    assert!(work3.need_ping && work3.need_public_ip);
    let (page, work4, _) = pages.network(3_700_000_000, Some(info), reading, false);
    assert!(!work4.need_public_ip && !page.public_ip_enabled);

    // Closing drops state and rejects late worker results.
    pages.close(Page::Network);
    assert!(!pages.record_ping(work3.generation, Some(PingStats { mean_ms: 5.0, jitter_ms: 0.0 })));
}
```

3. In `crates/daemon/tests/daemon_ipc.rs`:
   - Update line 440 thread invariant assertion to `["async-io", "statsbar-worker", "statsbard", "statsbard"]`.
   - Append a test subscribing to `Page::Network` on the real `statsbard` binary (with `[network]\npublic_ip = false\n` so CI makes zero external HTTP calls; live `BAT0`/`dell_smm` `Event::Battery` is verified in Task 8 because `ubuntu-latest` CI has no laptop battery or `dell_smm` hwmon):

```rust
#[test]
fn network_page_is_served_over_socket_with_public_ip_disabled() {
    let config = "[items]\ncpu = false\nmemory = false\nbattery = false\nfan = false\nnetwork = false\n\n[network]\npublic_ip = false\n";
    let session = Session::new("net-page", config);
    let (_daemon, _log, _hub) = session.start();
    let mut panel = session.panel();
    panel.send("{\"type\":\"subscribe\",\"page\":\"network\"}\n");
    let page = match panel.event() {
        Event::Network(page) => page,
        other => panic!("expected Network event, got {other:?}"),
    };
    assert!(!page.public_ip_enabled);
    assert_eq!(page.public_ip, None);
}
```

- [x] **Step 2: Run tests to verify RED**

Run: `cargo test -p statsbard --test app_pages --test pages --test daemon_ipc`  
Expected: FAIL — `readers_of`, `menu_page_of`, `Pages::battery`, `Pages::network`, and `statsbar-worker` thread do not exist in `Daemon` yet.

- [x] **Step 3: Implement wiring in `app.rs`, `tray.rs`, `pages.rs`, and `run.rs`**

1. **`crates/daemon/src/app.rs`:**
   - Replace `PAGES` with `pub const PAGES: [Page; 4] = [Page::Cpu, Page::Memory, Page::Battery, Page::Network];`.
   - Replace `reader_of` / `page_of` with:

```rust
pub fn readers_of(page: Page) -> &'static [ReaderId] {
    match page {
        Page::Cpu => &[ReaderId::Cpu],
        Page::Memory => &[ReaderId::Memory],
        Page::Battery => &[ReaderId::Battery, ReaderId::Fan],
        Page::Network => &[ReaderId::Network],
    }
}

pub fn pages_for_reader(id: ReaderId) -> &'static [Page] {
    match id {
        ReaderId::Cpu => &[Page::Cpu],
        ReaderId::Memory => &[Page::Memory],
        ReaderId::Battery | ReaderId::Fan => &[Page::Battery],
        ReaderId::Network => &[Page::Network],
    }
}

/// Which page a tray item's "Open details…" opens. Battery, Fan, and Network join in Plan 05b.
pub fn menu_page_of(id: ReaderId) -> Option<Page> {
    match id {
        ReaderId::Cpu => Some(Page::Cpu),
        ReaderId::Memory => Some(Page::Memory),
        ReaderId::Battery | ReaderId::Fan | ReaderId::Network => None,
    }
}
```
*(Keep existing `pub fn battery(&self) -> Option<&BatteryFigures>` and `pub fn fan(&self) -> Option<&FanSpeed>` unchanged!)*

2. **`crates/daemon/src/tray.rs`:** switch `page_of(self.reader)` calls in `MetricItem::activate` and `MetricItem::menu` to `menu_page_of(self.reader)`.

3. **`crates/daemon/src/pages.rs`:** add `BatteryState`, `NetworkState`, `NetworkWork`, fields `battery: Option<BatteryState>`, `network: Option<NetworkState>`, `next_net_generation: u64` (initialized to `1` in `Pages::new`), and the following methods:

```rust
const PUBLIC_IP_TTL_NANOS: u64 = 600_000_000_000;
const PING_INTERVAL_NANOS: u64 = 2_000_000_000;

struct BatteryState {
    details: BatteryDetailsReader,
    failing: HashSet<&'static str>,
}

struct NetworkState {
    wireless: WirelessSignalReader,
    generation: u64,
    ping: Option<PingStats>,
    ping_requested_at: Option<u64>,
    public_ip: Option<PublicIp>,
    public_ip_fetched_at: Option<u64>,
    failing: HashSet<&'static str>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetworkWork {
    pub generation: u64,
    pub need_ping: bool,
    pub need_public_ip: bool,
}

impl Pages {
    pub fn battery(
        &mut self,
        figures: BatteryFigures,
        fan: Option<FanSpeed>,
    ) -> (BatteryPage, Vec<Problem>) {
        let state = self.battery.get_or_insert_with(|| BatteryState {
            details: BatteryDetailsReader::new(&self.root),
            failing: HashSet::new(),
        });
        let (identity, adapter, problems) = state.details.read();
        let page = BatteryPage {
            figures,
            identity,
            adapter,
            fan,
        };
        (page, newly_failing(&mut state.failing, problems))
    }

    pub fn network(
        &mut self,
        now_nanos: u64,
        mut info: Option<NetworkInfo>,
        throughput: Reading,
        public_ip_enabled: bool,
    ) -> (NetworkPage, NetworkWork, Vec<Problem>) {
        let next_gen = &mut self.next_net_generation;
        let state = self.network.get_or_insert_with(|| {
            let generation = *next_gen;
            *next_gen += 1;
            NetworkState {
                wireless: WirelessSignalReader::new(&self.root),
                generation,
                ping: None,
                ping_requested_at: None,
                public_ip: None,
                public_ip_fetched_at: None,
                failing: HashSet::new(),
            }
        });
        let mut problems = Vec::new();
        let mut work = NetworkWork {
            generation: state.generation,
            need_ping: false,
            need_public_ip: false,
        };
        if let Some(info) = &mut info {
            if let Some(wifi) = &mut info.wifi {
                match state.wireless.read(&info.interface) {
                    Ok(dbm) => wifi.signal_dbm = dbm,
                    Err(error) => problems.push(("wireless signal", error)),
                }
            }
            let ping_due = state
                .ping_requested_at
                .is_none_or(|at| now_nanos.saturating_sub(at) >= PING_INTERVAL_NANOS);
            if ping_due {
                state.ping_requested_at = Some(now_nanos);
                work.need_ping = true;
            }
            if public_ip_enabled {
                let ip_due = state
                    .public_ip_fetched_at
                    .is_none_or(|at| now_nanos.saturating_sub(at) >= PUBLIC_IP_TTL_NANOS);
                if ip_due {
                    work.need_public_ip = true;
                }
            }
        }
        let public_ip = if public_ip_enabled {
            state.public_ip.clone()
        } else {
            None
        };
        let page = NetworkPage {
            info,
            throughput,
            ping: state.ping,
            public_ip,
            public_ip_enabled,
        };
        (page, work, newly_failing(&mut state.failing, problems))
    }

    pub fn on_interface_changed(&mut self) {
        self.next_net_generation += 1;
        if let Some(state) = &mut self.network {
            state.generation = self.next_net_generation;
            state.ping = None;
            state.ping_requested_at = None;
            state.public_ip = None;
            state.public_ip_fetched_at = None;
        }
    }

    pub fn record_ping(&mut self, generation: u64, stats: Option<PingStats>) -> bool {
        let Some(state) = &mut self.network else {
            return false;
        };
        if state.generation != generation {
            return false;
        }
        state.ping = stats;
        true
    }

    pub fn record_public_ip(&mut self, generation: u64, now_nanos: u64, ip: PublicIp) -> bool {
        let Some(state) = &mut self.network else {
            return false;
        };
        if state.generation != generation {
            return false;
        }
        let any = ip.ipv4.is_some() || ip.ipv6.is_some() || ip.country_code.is_some();
        state.public_ip = any.then_some(ip);
        state.public_ip_fetched_at = Some(now_nanos);
        true
    }

    pub fn refresh(&mut self, page: Page) {
        match page {
            Page::Memory => {
                if let Some(memory) = &mut self.memory {
                    memory.scanned_at = None;
                }
            }
            Page::Network => {
                if let Some(net) = &mut self.network {
                    net.ping_requested_at = None;
                    net.public_ip_fetched_at = None;
                }
            }
            Page::Cpu | Page::Battery => {}
        }
    }

    pub fn close(&mut self, page: Page) {
        match page {
            Page::Cpu => self.cpu = None,
            Page::Memory => self.memory = None,
            Page::Battery => self.battery = None,
            Page::Network => {
                self.next_net_generation += 1;
                self.network = None;
            }
        }
    }
}
```

4. **`crates/daemon/src/run.rs`:**
   - Add `iface_counters: Option<InterfaceCounters>` to `Readers` and close both in `Readers::close`:

```rust
ReaderId::Network => {
    self.network = None;
    self.iface_counters = None;
}
```

   - Add `worker: Worker`, `nm_info: Option<NetworkInfo>`, `last_interface: Option<String>` to `Daemon` (spawn `Worker::spawn(Endpoints::production())` in `Daemon::start`).
   - Add `Wake::NetworkChanged`, `Wake::NetworkEnded`, `Wake::Worker(WorkerResult)` to `Wake`.
   - Keep `mut nm: Option<NetworkWatch>` as a local variable in `Daemon::run` (identical to `mut profiles`, so `future::or` has disjoint borrows and zero borrow conflicts):

```rust
let mut nm = match system {
    Some(connection) => match bounded(
        "network watch",
        SETUP_TIMEOUT,
        NetworkWatch::start(connection),
    )
    .await
    {
        Ok(Ok(watch)) => {
            self.nm_info = watch.read(connection).await;
            self.last_interface = self.nm_info.as_ref().map(|i| i.interface.clone());
            Some(watch)
        }
        Ok(Err(error)) => {
            eprintln!("statsbard: NetworkManager unavailable: {error}");
            None
        }
        Err(error) => {
            eprintln!("statsbard: {error}");
            None
        }
    },
    None => None,
};
```

   - Inside the loop: pass `nm.as_ref(), system` into `self.sample(id, now, nm.as_ref(), system).await`. Add `net_watch` and `worker_done` futures to `future::or`, and handle them:

```rust
let net_watch = async {
    let Some(watch) = nm.as_mut() else {
        return future::pending().await;
    };
    match watch.next_change().await {
        Some(()) => Wake::NetworkChanged,
        None => Wake::NetworkEnded,
    }
};
let worker_done = async {
    match self.worker.recv().await {
        Some(result) => Wake::Worker(result),
        None => future::pending().await,
    }
};
```
And in `match wake`:

```rust
Wake::NetworkChanged => {
    if let (Some(watch), Some(conn)) = (nm.as_ref(), system) {
        self.nm_info = watch.read(conn).await;
        let iface = self.nm_info.as_ref().map(|i| i.interface.clone());
        self.handle_interface_change(iface, elapsed_nanos(start));
    }
}
Wake::NetworkEnded => {
    eprintln!("statsbard: NetworkManager updates ended; falling back to /proc/net/route");
    nm = None;
    self.nm_info = None;
    self.handle_interface_change(None, elapsed_nanos(start));
}
Wake::Worker(result) => {
    let now = elapsed_nanos(start);
    let applied = match result {
        WorkerResult::Ping { generation, stats } => self.pages.record_ping(generation, stats),
        WorkerResult::PublicIp { generation, ip } => {
            self.pages.record_public_ip(generation, now, ip)
        }
    };
    if applied && self.server.watched(Page::Network) {
        self.publish(Page::Network, now);
    }
}
```

   - Add `handle_interface_change`, update `sample` (including NM refresh while `Page::Network` watched and fallback-mode interface change check), `sync_pages`, `handle_panel`, and `publish`:

```rust
fn handle_interface_change(&mut self, interface: Option<String>, now: u64) {
    if interface == self.last_interface {
        return;
    }
    self.last_interface = interface;
    self.pages.on_interface_changed();
    self.published[page_slot(Page::Network)] = None;
    if self.server.watched(Page::Network) {
        self.publish(Page::Network, now);
    }
}
```
In `sample(ReaderId::Network)` (before calling `read_with`):
```rust
if let (Some(watch), Some(conn)) = (nm, system) {
    if self.server.watched(Page::Network) {
        self.nm_info = watch.read(conn).await;
        let iface = self.nm_info.as_ref().map(|i| i.interface.clone());
        self.handle_interface_change(iface, now);
    }
}
```
And for the `ReaderId::Network` arm:
```rust
ReaderId::Network => {
    let sample_result = if nm.is_some() {
        match self.nm_info.as_ref().map(|i| i.interface.as_str()) {
            Some(iface) => {
                let counters = readers
                    .iface_counters
                    .get_or_insert_with(|| InterfaceCounters::new(root));
                counters.read(iface).map(Some)
            }
            None => Ok(None),
        }
    } else {
        read_with(
            &mut readers.network,
            || NetworkReader::open(root),
            NetworkReader::read,
        )
    };
    sample_result.map(|sample| {
        if nm.is_none() {
            let iface = sample.as_ref().map(|s| s.interface.clone());
            if iface != self.last_interface {
                self.last_interface = iface;
                self.pages.on_interface_changed();
                self.published[page_slot(Page::Network)] = None;
            }
        }
        let download = app.record_network(now, sample.as_ref())?;
        app.network()
            .map(|status| network_look(&download, &status.reading))
    })
}
```
In `sample` completion: `for &page in pages_for_reader(id) { self.publish(page, now); }`.  
In `sync_pages`:
```rust
fn sync_pages(&mut self) {
    for id in READERS {
        let open = PAGES
            .iter()
            .any(|&page| self.server.watched(page) && readers_of(page).contains(&id));
        self.app.set_page_open(id, open);
        if !self.app.is_read(id) {
            self.readers.close(id);
        }
    }
    for page in PAGES {
        if !self.server.watched(page) {
            self.pages.close(page);
            self.published[page_slot(page)] = None;
        }
    }
}
```
In `handle_panel(Change::Refresh(page))` (non-short-circuiting loop so both `Battery` and `Fan` refresh):
```rust
Change::Refresh(page) => {
    let mut taken = false;
    for &id in readers_of(page) {
        if self.app.refresh(id, now) {
            taken = true;
        }
    }
    if taken {
        self.pages.refresh(page);
    }
}
```
In `publish`:
```rust
Page::Battery => {
    let Some(&figures) = self.app.battery() else {
        return;
    };
    let (snapshot, problems) = self.pages.battery(figures, self.app.fan().copied());
    (Event::Battery(snapshot), problems)
}
Page::Network => {
    let target_iface = self.nm_info.as_ref().map(|i| i.interface.as_str());
    let reading = self
        .app
        .network()
        .filter(|status| {
            target_iface.is_none() || status.interface.as_deref() == target_iface
        })
        .map_or_else(Reading::default, |status| status.reading);
    let (snapshot, work, problems) = self.pages.network(
        now,
        self.nm_info.clone(),
        reading,
        self.app.config.network.public_ip,
    );
    if work.need_ping {
        self.worker
            .request_ping(work.generation, self.app.config.network.ping_host.clone());
    }
    if work.need_public_ip {
        self.worker.request_public_ip(work.generation);
    }
    (Event::Network(snapshot), problems)
}
```

- [x] **Step 4: Run full workspace tests to verify GREEN**

Run: `cargo test --workspace`  
Expected: PASS across all crates and integration tests.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `crates/daemon/src/app.rs crates/daemon/src/tray.rs crates/daemon/src/pages.rs crates/daemon/src/run.rs crates/daemon/tests/app_pages.rs crates/daemon/tests/pages.rs crates/daemon/tests/daemon_ipc.rs` — `feat(daemon): serve BatteryPage and NetworkPage over IPC with NM and worker thread`

---

### Task 8: Verification, End-to-End Check & Docs

**Type:** docs  
**Test level:** e2e (`./scripts/check.sh` + live `statsbard` run on this host)  
**Files:**
- Create `docs/spikes/2026-12-05-05a-battery-network-ipc-e2e.md`
- Modify `docs/plans/2026-11-16-rust-statsbar-roadmap.md` (split Plan 05 into 05a written + 05b upcoming, record e2e evidence)

**Interfaces:** none (verification and documentation only; `RED: n/a — no executable behavior, checked by ./scripts/check.sh and diff review`)

- [x] **Step 1: Run full automated check suite**

Run: `./scripts/check.sh`  
Expected: PASS (`cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `scripts/check-core-purity.sh`, `scripts/check-extension.sh`, `scripts/test-install-extension.sh`).

- [x] **Step 2: Run live end-to-end verification on this machine**

Build release binary: `cargo build --workspace --release --locked`  
Run `target/release/statsbard` in a private `XDG_RUNTIME_DIR` + `XDG_CONFIG_HOME` (so it does not disturb any running desktop daemon), and verify with a short Python socket client:
1. Handshake with `{"protocol":2}` succeeds; `{"protocol":1}` is rejected with `version_mismatch`.
2. `{"type":"subscribe","page":"battery"}` yields `Event::Battery` within 1 s whose `figures`, `identity`, `adapter` (when USB-C PD connected), and `fan` match `/sys/class/power_supply/BAT0/uevent`, `ucsi-source-psy-USBC000:001/uevent`, and `dell_smm`.
3. `{"type":"subscribe","page":"network"}` yields `Event::Network` whose `info` matches `nmcli device show wlo1` and `/proc/net/wireless`, with non-null `ping` (`mean_ms`, `jitter_ms`) and `public_ip`.
4. With `public_ip = false` in config, `public_ip` is `None` and `public_ip_enabled` is `false`.
5. Measure thread list (`ps -T -p <pid> -o tid,comm`) and PSS (`grep Pss /proc/<pid>/smaps_rollup`): confirm at most 5 threads (main, `async-io`, `ksni`, `blocking-1`, `statsbar-worker`) and record idle PSS.
6. Verify a stalled public-IP fetch (measured in `tests/worker.rs` and live run) does not delay CPU page ticks.

- [x] **Step 3: Record end-to-end evidence and update roadmap**

1. Write `docs/spikes/2026-12-05-05a-battery-network-ipc-e2e.md` with exact commands, observed values, comparisons against `nmcli`/`BAT0`/`dell_smm`, thread count, PSS, and any untested edge cases (e.g., live IPv6-only network or live disconnect if not toggled on host).
2. Update `docs/plans/2026-11-16-rust-statsbar-roadmap.md` to split Plan 05 into **Plan 05a** *(written)* with link to this plan and e2e doc, and **Plan 05b — Battery & Network panel pages and click extension** *(next)*.

- [x] **Step 4: Final gate check**

Run: `./scripts/check.sh` and `git status` / `git diff --stat`.  
Note in PR: CI runs all unit and fixture/private-bus integration tests (`./scripts/check.sh`), including loopback ICMP if allowed by the runner; live NetworkManager/hardware/public-IP verification is recorded in `docs/spikes/2026-12-05-05a-battery-network-ipc-e2e.md`.

- [x] **Step 5: Commit checkpoint**

Ready to commit: `docs/spikes/2026-12-05-05a-battery-network-ipc-e2e.md docs/plans/2026-11-16-rust-statsbar-roadmap.md docs/plans/2026-12-05-rust-statsbar-05a-battery-network-ipc.md` — `docs: record Plan 05a e2e results and update roadmap`
