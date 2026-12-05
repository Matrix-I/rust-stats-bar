# Plan 05b — Battery & Network Panel Pages and Click Extension

**Goal:** Add GTK4/libadwaita Battery and Network pages (with a 60-sample Cairo throughput sparkline) to `statsbar-panel` speaking IPC v2, wire `"Open details…"` and single-click activation for Battery, Fan, and Network in `statsbard`, and enable single-click opening for those three items in the GNOME Shell extension.

**Architecture:** Extends `crates/panel` (`cli.rs`, `view.rs`, `widgets.rs`, `window.rs`) with pure testable view models (`BatteryView`, `NetworkView`, `ThroughputHistory`, `country_flag`) and reusable GTK/Cairo widgets (`SparklineWidget`, `BatteryWidgets`, `NetworkWidgets`); extends `crates/daemon` (`app.rs`, `tray.rs`) so Battery, Fan, and Network expose `"Open details…"` with reserved menu rows and left-click activation; extends `extension/statsbar@matrixi.github.io/clicks.js` (`PAGE_ITEM_IDS`). No `crates/core` or IPC protocol changes required.

**Branch:** `feature/battery-network-panel`

---

## Confirmed Requirements

1. **Fan tray item (`statsbar-fan`):** Both `"Open details…"` in `tray.rs` and single-click in `clicks.js` open `Page::Battery` (which displays the read-only `FanSpeed` section). *(user, 2026-12-05)*
2. **Network throughput visual:** Numeric download/upload rate and session total rows plus a 60-sample upload/download Cairo sparkline buffered in `statsbar-panel` while open (reset when the active interface changes or disconnects). *(user, 2026-12-05)*
3. **E2E verification:** Verify `clicks.js` via `gjs` unit tests (`./scripts/check-extension.sh` & `./scripts/test-install-extension.sh`) and run live E2E of `statsbard` + `statsbar-panel` (`--page battery`, `--page network`, `"Open details…"`, matching `BAT0`, `dell_smm`, `nmcli device show`, and closed-page cadence after exit) without pausing for a Wayland session restart. *(user, 2026-12-05)*

## Scope Map

| Path / Component | Task | Purpose |
|---|---|---|
| `crates/panel/src/cli.rs`, `crates/panel/tests/cli.rs` | Task 1 | Accept `--page battery` and `--page network` |
| `crates/panel/src/view.rs`, `crates/panel/tests/view.rs` | Task 1 | Pure `BatteryView`, `NetworkView`, `FanView`, `ThroughputHistory`, `country_flag` |
| `crates/panel/src/widgets.rs` | Task 2 | `SparklineWidget` (Cairo 60-sample download/upload chart + scale label) |
| `crates/panel/src/window.rs` | Task 2 | `BatteryWidgets`, `NetworkWidgets`, 4-tab `ViewStack`, `Event::Battery`/`Network` handling |
| `crates/daemon/src/app.rs`, `crates/daemon/src/tray.rs`, `crates/daemon/tests/{app_pages,tray}.rs` | Task 3 | `menu_page_of` + reserved rows for Battery (9), Fan (2), Network (5) |
| `extension/statsbar@matrixi.github.io/clicks.js`, `extension/tests/clicks.test.js` | Task 3 | Add `statsbar-battery`, `statsbar-fan`, `statsbar-network` to `PAGE_ITEM_IDS` |
| `docs/spikes/2026-12-05-05b-battery-network-panel-e2e.md`, `docs/plans/2026-11-16-rust-statsbar-roadmap.md` | Task 4 | Record E2E evidence and mark Plan 05b complete |

---

## Tasks

### Task 1: Panel CLI & Pure View Models (`crates/panel/src/{cli,view}.rs`)
- [ ] Extend `cli::page_from_args` to accept `--page battery` and `--page network` with updated usage text and tests in `crates/panel/tests/cli.rs`.
- [ ] Add `country_flag(code: &str) -> Option<String>` in `view.rs` converting 2-letter ASCII alpha-2 country codes to Unicode regional indicator flags.
- [ ] Add `ThroughputHistory` in `view.rs` (bounded 60-sample ring buffer of `(download_bps, upload_bps)`, ignores/clamps negative or non-finite inputs, tracks active interface to clear on change/disconnect, exposes `scale_max()` with floor `1000.0` B/s).
- [ ] Add `BatteryView` + `FanView` + `battery_view(&BatteryPage)` in `view.rs`:
  - Subtitle from manufacturer/model when present.
  - Two rings: Charge (`percent`, discharging low thresholds: `<= 15%` Bad, `<= 30%` Warning, else Good) and Health (`health_band` → Good/Warning/Bad, or `MISSING`).
  - Details rows (Status, Time left / Time to full, Power, Capacity, Voltage, Cycles, Adapter online).
  - Optional USB-C PD Adapter rows (Status, Type, Max power, Voltage, Current).
  - Optional Fan view (bar fraction via `fan::range_fraction`, Speed RPM, Range min–max RPM).
  - Optional Hardware identity rows (Manufacturer, Model, Serial, Technology).
- [ ] Add `NetworkView` + `network_view(&NetworkPage)` in `view.rs`:
  - Subtitle (`"{interface} · {kind}"` or `"Disconnected"`).
  - Throughput rows (Download `Tone::User`, Upload `Tone::Good`, Downloaded, Uploaded).
  - Optional Wi-Fi rows (SSID, Signal `%` / `dBm`, Band & Channel / MHz, Link rate Mbps).
  - Connection rows (Interface, IPv4, IPv6, Gateway, DNS, MAC).
  - Latency rows (Latency ms, Jitter ms; `MISSING` when connected and ping not yet available).
  - Public IP rows (hidden when `!public_ip_enabled`; IPv4, IPv6, Country with flag; `"Reading…"` when enabled, connected, and not yet fetched).
- [ ] Write thorough unit tests in `crates/panel/tests/view.rs` first, then implement until green.

### Task 2: Panel Widgets & Window (`crates/panel/src/{widgets,window}.rs`)
- [ ] Add `SparklineWidget` in `crates/panel/src/widgets.rs` using Cairo (`DrawingArea` height 56 px, subtle track + baseline, download series in `Tone::User` with subtle area fill, upload series in `Tone::Good`, peak scale caption label).
- [ ] Update `crates/panel/src/window.rs`:
  - `page_of_name` supports `"battery"` and `"network"`.
  - Add `BatteryWidgets` and `NetworkWidgets` reusing widgets in place.
  - Add Battery (`battery-good-symbolic`) and Network (`network-transmit-receive-symbolic`) pages to `adw::ViewStack` with `ViewSwitcherPolicy::Narrow` and width `360` so all 4 tabs fit cleanly.
  - Wire `Event::Battery` and `Event::Network` in `Panel::attach`.
  - Update `NetworkWidgets` to reset `ThroughputHistory` when active interface changes or disconnects.

### Task 3: Daemon Tray Menus & GNOME Shell Extension
- [ ] Update `crates/daemon/src/app.rs` `menu_page_of`: `Battery | Fan => Some(Page::Battery)`, `Network => Some(Page::Network)`.
- [ ] Update `crates/daemon/src/tray.rs`: define `BATTERY_MENU_ROWS = 9`, `FAN_MENU_ROWS = 2`, `NETWORK_MENU_ROWS = 5` and return them from `reserved_rows`.
- [ ] Update/add tests in `crates/daemon/tests/app_pages.rs` and `crates/daemon/tests/tray.rs` verifying `"Open details…"`, reserved rows, and left-click `activate()` for Battery, Fan, and Network.
- [ ] Update `extension/statsbar@matrixi.github.io/clicks.js` `PAGE_ITEM_IDS` to include `statsbar-battery`, `statsbar-fan`, and `statsbar-network`, with unit tests in `extension/tests/clicks.test.js`.

### Task 4: Verification, Live E2E, Review, Docs, and PR
- [ ] Run `./scripts/check.sh` and confirm 100% pass.
- [ ] Run live E2E against `statsbard` + `statsbar-panel` on Battery and Network pages, compare figures against `BAT0/uevent`, `dell_smm`, and `nmcli device show`, and verify closed-page cadence after panel exit. Write `docs/spikes/2026-12-05-05b-battery-network-panel-e2e.md`.
- [ ] Run independent `reviewer` subagent audit on full diff; resolve any findings and re-run `./scripts/check.sh`.
- [ ] Update `docs/plans/2026-11-16-rust-statsbar-roadmap.md` Plan 05b entry with evidence.
- [ ] Commit cleanly on `feature/battery-network-panel`, push, and open PR.
