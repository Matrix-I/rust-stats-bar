# Plan 07b — Displays Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: subagent-driven-strict or executing-plans-strict. Tasks are `### Task N: <name>`; steps use `- [ ]`.

**Goal:** Show attached active displays in the Hub tray menu, driven by GNOME Mutter's `org.gnome.Mutter.DisplayConfig` (`GetCurrentState` and `MonitorsChanged`) over a second, session-bus `zbus` connection ticked by the main loop, with physical diagonals parsed from `/sys/class/drm/card*-<connector>/edid`. Displays appear only in the Hub (no tray item, no panel page, no IPC change, no polling, and no new daemon threads).

**Architecture:** This extends three existing crates (`crates/core`, `crates/readers`, `crates/daemon`) with no new dependencies, no IPC protocol bump (stays v4), and no changes to `crates/panel` or `extension/`.
- `crates/core` gains a pure `display` module:
  - `edid_diagonal_inches(&[u8]) -> Option<f64>` (128-byte EDID base block: header + checksum check, first Detailed Timing Descriptor with positive mm, falling back to bytes 21–22 cm);
  - `DisplayMode`, `RawMonitor`, `LogicalMonitor`, `Display`, and `active_displays` (joins active `logical_monitors` with `monitors` that have an `is-current` mode, falls back from blank/missing `display-name` to connector, reads EDID diagonal only for active connectors, deduplicates connectors, and sorts primary first, then `(x, y)`, then connector).
- `crates/readers` gains `display`: `read_edid(root, connector)` and `read_edid_diagonal(root, connector)` scanning `<root>/sys/class/drm/card<N>-<connector>/edid` in ascending numeric card order, capped at 128 bytes.
- `crates/daemon` gains:
  - `display.rs` (`DisplayWatch`, `parse_state`, `rules`): subscribes on the daemon's session-bus `zbus::Connection` to `MonitorsChanged` on `/org/gnome/Mutter/DisplayConfig` and `NameOwnerChanged` for `org.gnome.Mutter.DisplayConfig`, drains signals on `connection.executor()` into a 1-slot coalescing channel (same pattern as `bluez.rs`), and calls `GetCurrentState` with a 2 s timeout;
  - `summary::display_row` and `summary::display_rows` formatting `"{display-name} — {w} × {h} · {Hz} Hz · {scale} % · {diag}″"` (omitting ` · {diag}″` when EDID has no valid size);
  - `Hub.displays` in `tray.rs`, rendering display rows in their own non-clickable section below metric overview rows and above `Show …` switches, hidden completely when empty;
  - `connect_session_bus` and `drive_bus` in `run.rs`, ticking both the system and session `zbus` executors on the main loop (`internal_executor(false)`), wiring `Wake::DisplaysChanged` / `Wake::DisplaysEnded` into `Daemon::run`, and updating `Hub` via `refresh_hub`.

**Tech Stack:** Rust (edition 2024; workspace MSRV 1.85, daemon 1.87) · `zbus` 5.19.0 (`Builder::session`, `internal_executor(false)`, `MatchRule`, `MessageStream`, `Connection::call_method`, `zvariant::OwnedValue`, all checked in `~/.cargo/registry/src/*/zbus-5.19.0` and `zvariant-5.15.1` on 2026-12-08) · `futures-lite` 2.6.1 (`future::or`, `future::pending`, `StreamExt`) · `async-channel` 2.5.0 · `async-io` 2.6.0. No new dependencies.

**Branch:** `feature/displays`

**Plan review:** Approved, round 3; rejected: none

---

## Confirmed Requirements

1. Plan 07b delivers **Displays**: Mutter `DisplayConfig.GetCurrentState` and `MonitorsChanged` on a second, session-bus `zbus` connection ticked by the main loop; `display-name` for the monitor name; EDID from `/sys/class/drm/card*-<connector>/edid` only for the diagonal (detailed timing mm, falling back to bytes 21–22 cm); Hub rows only (no panel page and no tray item). *(user, 2026-12-07; roadmap)*
2. **Row format:** `"{display-name} — {w} × {h} · {Hz} Hz · {scale} % · {diag}″"` — rounded whole Hz, rounded whole scale % always shown (including `100 %`), 1-decimal diagonal, omitting ` · {diag}″` when EDID is missing or invalid. On this laptop (`309 × 173 mm`, `59.999 Hz`, `1.25` scale): `Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″`. *(user, 2026-12-08)*
3. **Hub menu placement & empty/unavailable state:** Display rows appear in their own section directly below metric overview rows and above `Show …` switches (separated by dividers). When Mutter `DisplayConfig` is unavailable (non-GNOME / no session bus / call fails) or reports 0 active displays, the display section is hidden completely (no rows, no extra separator). *(user, 2026-12-08)*
4. **Active monitors & ordering:** Only active monitors (present in `logical_monitors` with an `is-current` mode) are listed; disabled/inactive monitors are omitted. Multi-monitor order is primary first, then logical `(x, y)` position, then connector name, with no primary tag. *(user, 2026-12-08)*
5. **Hardware target:** This laptop's Intel UHD 620 (`eDP-1`, `/sys/class/drm/card1-eDP-1/edid`, 128 bytes, checksum 0, DTD[0] `309 × 173 mm`, bytes 21–22 `31 × 17 cm`), Ubuntu 26.04, GNOME Shell 50.1 on Wayland (`org.gnome.Mutter.DisplayConfig` verified via `busctl --user introspect` and `gdbus call` on 2026-12-08). *(roadmap Confirmed Requirement 5)*

## Decision Log

- Row format (`1A`), Hub placement and hidden unavailable/empty section (`2a-A`, `2b-A`), and active-only primary-first ordering (`3A`) → not posted: this repository has no external issue tracker. Recorded here, in the roadmap update (Task 6), and in the PR description.

## Scope Map

**Invariant:**
- Attached displays are read only from Mutter `org.gnome.Mutter.DisplayConfig` (`GetCurrentState`) on the daemon's own session-bus `zbus` connection ticked by the main loop, with zero polling and zero added daemon threads.
- `MonitorsChanged` and `NameOwnerChanged` bursts coalesce into a single bounded refresh without restarting `statsbard`; dropping the watch removes its match rules from the bus.
- Only active monitors (in `logical_monitors` with an `is-current` mode) appear in the Hub menu, formatted as `"{display-name} — {w} × {h} · {Hz} Hz · {scale} % · {diag}″"` (omitting ` · {diag}″` without valid EDID), ordered primary → `(x, y)` → connector, in their own section below metric overview rows and above `Show …` switches, hidden when empty or unavailable.

| Path / Component | Status | Reason |
|---|---|---|
| `crates/core/src/display.rs`, `crates/core/src/lib.rs`, `crates/core/tests/display.rs` | in (Task 1) | Pure EDID diagonal parser and Mutter state reduction |
| `crates/readers/src/display.rs`, `crates/readers/src/lib.rs`, `crates/readers/tests/display.rs` | in (Task 2) | Bounded `/sys/class/drm/card<N>-<connector>/edid` sysfs reader |
| `crates/daemon/src/display.rs`, `crates/daemon/src/lib.rs`, `crates/daemon/tests/{mock_display/mod.rs,display.rs}` | in (Task 3) | Mutter `DisplayConfig` D-Bus subscription, coalescing drainer, timeout-bounded `GetCurrentState` parser |
| `crates/daemon/src/summary.rs`, `crates/daemon/src/tray.rs`, `crates/daemon/tests/{summary.rs,tray.rs}` | in (Task 4) | Hub display row formatting and `Hub::menu` section layout |
| `crates/daemon/src/run.rs`, `crates/daemon/tests/daemon_ipc.rs` | in (Task 5) | Session-bus `zbus` connection, main-loop executor ticking, `Wake::Displays*`, Hub updates, real-binary integration tests |
| `docs/spikes/2026-12-08-07b-displays-e2e.md`, `docs/plans/2026-11-16-rust-statsbar-roadmap.md` | in (Task 6) | Live E2E evidence and roadmap update |
| `crates/core/src/schedule.rs`, `crates/daemon/src/{app,config}.rs` | out (user excluded: Hub rows only, no tray item, no config switch, never polled) | Displays has no `ReaderId`, no timer cadence, and no show/hide toggle |
| `crates/core/src/ipc.rs`, `crates/panel/`, `extension/` | out (user excluded: Hub rows only, no panel page and no tray item) | IPC stays at v4; no panel tab or click extension target |
| Non-GNOME Wayland (`wlr-output-management`) or X11 (`XRandR`) display readers | out (follow-up: roadmap Feature Map marks Attached displays as GNOME-only; hardware target is GNOME Shell 50.1) | Outside requested scope |
| Monitor brightness, Night Light, or mode-switching actions | out (follow-up: not in roadmap Feature Map; outside requested scope) | Display rows are read-only overview rows |

## Impact Map

| Changed Shared Symbol | Caller / Consumer | Before / After | Status |
|---|---|---|---|
| `crates/daemon/src/tray.rs` `Hub` (adds `pub displays: Vec<String>`) | `Hub::new` (`run.rs:275`, `tests/tray.rs:29`), `Daemon::refresh_hub` (`run.rs:874`), `Hub::menu` (`tray.rs:291`, `tests/tray.rs`) | `Hub::new` initializes `displays: Vec::new()`; no external struct literals exist. When `displays` is empty, `Hub::menu()` is unchanged; when non-empty, `Hub::menu()` inserts display rows + separator between metric overview rows and `Show CPU` | intended (Task 4, `tests/tray.rs`; existing tests pin the empty-displays layout, new tests assert non-empty layout) |
| `crates/daemon/src/run.rs` `run()` executor driver | `ProfileWatch`, `NetworkWatch`, `BluetoothWatch` on the system-bus `zbus::Connection` | Previously ticked only `system.executor()`; now ticks both `system.executor()` and `session.executor()` on the main thread via `future::or(drive_bus(system.as_ref()), drive_bus(session.as_ref()))` | unchanged for system-bus watchers (Task 5: existing `daemon_ipc.rs` Bluetooth/IPC tests + new display test pin both buses and the 4-thread invariant) |
| `crates/daemon/src/run.rs` `Daemon::run` (private, adds `session: Option<&zbus::Connection>`) | `run()` (`run.rs:145`) only | Starts `DisplayWatch`, runs initial `read_displays`, handles `Wake::DisplaysChanged` / `Wake::DisplaysEnded` | intended (Task 5, `tests/daemon_ipc.rs`) |
| `crates/daemon/src/run.rs` `Daemon.hub_shown` (private, tuple → `HubShown` struct) | `Daemon::start`, `Daemon::refresh_hub` (`run.rs:283, 864-884`) | Tracks display rows alongside metric rows, items, and launch-at-login so unchanged passes skip `ksni` updates | intended (Task 5, `tests/daemon_ipc.rs`) |

## Existing Data & States

- **No session bus or malformed `DBUS_SESSION_BUS_ADDRESS`:** `connect_session_bus()` logs once and returns `None`; `Daemon::run` skips `DisplayWatch`, keeps `self.displays` empty, and hides the display section (Task 5; `Daemon::read_displays` handles `None`).
- **Non-GNOME session or Mutter `DisplayConfig` absent at daemon start (also all existing `daemon_ipc.rs` tests):** `DisplayWatch::start` still succeeds (match rules do not require the bus name to exist); initial `read` fails (`ServiceUnknown`), logs once (`displays_failing = true`), and keeps `self.displays` empty so the Hub hides the section. When `org.gnome.Mutter.DisplayConfig` registers later, `NameOwnerChanged` wakes the loop and populates the Hub without restart (Tasks 3 and 5).
- **Mutter restarts or leaves the session bus while running:** `NameOwnerChanged` triggers `read`, which fails, clears `self.displays` (hiding stale rows), and logs once; when Mutter returns, `NameOwnerChanged` refreshes and clears `displays_failing` (Tasks 3 and 5).
- **Session bus disconnects while running:** drainers exit, `next_change()` yields `None` (`Wake::DisplaysEnded`), `display_watch` is dropped, `self.displays` is cleared, and `refresh_hub()` hides stale rows (Task 5).
- **0 active displays (e.g. lid closed with no external monitor, or empty `logical_monitors`):** `active_displays` returns empty `Vec`, Hub hides the display section with no stray separator (Tasks 1, 4, 5).
- **All metric tray items hidden (`Hub.rows` empty) while 1+ displays are active:** `Hub::menu()` shows the display rows at the top followed by one separator and `Show CPU`, with no leading separator (Tasks 4 and 5).
- **Connected but disabled monitor (present in `monitors`, absent from `logical_monitors` or no `is-current` mode):** omitted by `active_displays`; its EDID is never read (Tasks 1 and 3).
- **Monitor missing `display-name` or whitespace-only `display-name`:** falls back to `connector` (e.g. `DP-1`) (Tasks 1 and 3).
- **EDID missing, 0-byte (as `card1-DP-1/edid` on this laptop), truncated (< 128 bytes), bad header, bad checksum, or EDID 1.4 aspect-ratio zero byte in bytes 21–22:** `edid_diagonal_inches` returns `None`, and `display_row` omits ` · {diag}″` (Tasks 1, 2, 4).
- **EDID with non-timing DTD[0] or 0-mm DTD[0]:** scans DTD[0..4] for the first DTD with both `width_mm > 0 && height_mm > 0`, then falls back to bytes 21–22 cm when both are `> 0` (Task 1).
- **EDID > 128 bytes (extension blocks, e.g. 256 bytes):** `read_edid` caps reads at 128 bytes; `edid_diagonal_inches` reads `bytes[..128]` (Tasks 1 and 2).
- **Multi-card DRM (`card0-HDMI-A-1/edid` empty or corrupt, `card1-HDMI-A-1/edid` valid; `card2` vs `card10`):** cards are tried in ascending numeric order, skipping empty/unreadable/invalid entries (Task 2).
- **Malformed D-Bus values (non-positive width/height, non-positive/NaN refresh or scale, mirrored monitors, duplicate connector in `logical_monitors`, path-traversal connector like `../etc/passwd`):** rejected or safely deduplicated without panicking or reading outside `sys/class/drm` (Tasks 1, 2, 3).
- **Burst of `MonitorsChanged` signals during hotplug/mode switch:** drained on `session.executor()` into the 1-slot coalescing channel so one `GetCurrentState` answers the burst (Task 3).

## Global Constraints

- Follow the global user rules and the [roadmap's](2026-11-16-rust-statsbar-roadmap.md) Global Constraints.
- **Core purity (`scripts/check-core-purity.sh`):** `crates/core/src/display.rs` does no I/O, reads no clock, has no `unsafe`, and depends only on `serde` (actually needs no external crates at all).
- **Daemon threads:** none added. `crates/daemon/tests/daemon_ipc.rs` asserts `THREADS = ["async-io", "statsbar-worker", "statsbard", "statsbard"]` (`blocking-*` excluded) with `DisplayWatch` active on the session bus.
- **Every D-Bus call is bounded:**
  - `connect_session_bus` and `DisplayWatch::start` run under `bounded(.., SETUP_TIMEOUT, ..)` (5 s);
  - `DisplayWatch::read` runs under `READ_TIMEOUT` = 2 s;
  - signal streams cap queued messages at `MAX_QUEUED` = 64 per rule.
- **No polling:** Displays is not a `ReaderId` and never appears in `App::due` or `next_wake_nanos`.
- **Lints and MSRV:** `unsafe_code = "forbid"` and `clippy::all = "deny"`. Workspace MSRV is 1.85 (`crates/daemon` MSRV is 1.87) — do not use `let`-chains (1.88).
- **Formatting:** run `cargo fmt` (without `--all`, which would touch vendored `ksni`) and verify with `cargo fmt --check` in every Rust task.
- **Verification command:** `./scripts/check.sh`.
- **Commit policy:** commit only when asked. Tasks end with `Ready to commit: <files> — "<message>"`. Sole author and committer using the user's verified Git identity, signed, with no co-author trailers.

## Technical Defaults

- **EDID base-block checksum verified:** `edid_diagonal_inches` checks both the 8-byte EDID magic header and the 128-byte modulo-256 checksum (`sum == 0`, verified on this laptop's live `/sys/class/drm/card1-eDP-1/edid`) so corrupted blobs are rejected cleanly instead of yielding bogus diagonals.
- **128-byte capped EDID read:** Both DTDs (bytes 54..126) and basic size (bytes 21..22) plus checksum (byte 127) live in the 128-byte base block; capping reads at `EDID_BASE_LEN = 128` avoids reading extension blocks and bounds memory.
- **Display name fallback:** If Mutter omits `display-name` or provides a whitespace-only string, fall back to the connector name (e.g. `eDP-1`), matching how Bluetooth falls back from `Alias` → `Name` → `Address`.
- **Physical mode resolution (`width × height`):** Uses the `is-current` mode's pixel dimensions from Mutter's `modes` list (ignoring rotation `transform`), matching upstream StatsBar.
- **Subscribe to `NameOwnerChanged` in addition to `MonitorsChanged`:** Mirrors `bluez.rs` so starting `statsbard` before Mutter or restarting GNOME Shell refreshes displays automatically without polling.
- **No reserved hidden rows in `Hub::menu` for displays:** `ksni::MenuItem::Separator` has no `visible` field, so hiding the display section cleanly requires omitting its rows and separator when empty. Initial `DisplayWatch::start` + `read_displays` finishes in milliseconds at daemon startup before any user opens the Hub menu, and `MonitorsChanged` fires only on rare hotplug/mode changes (never on a timer).
- **Pure/reader/daemon split:** `crates/core/src/display.rs` owns EDID math and state reduction; `crates/readers/src/display.rs` owns sysfs EDID reading (`root: &Path`); `crates/daemon/src/display.rs` owns `zbus` subscriptions and D-Bus deserialization; `crates/daemon/src/summary.rs` owns Hub row strings — matching every existing metric in the workspace.

## Risks & Rollback

| Risk | Mitigation | Revert |
|---|---|---|
| Second `zbus::Connection` (session bus) adds a background thread and breaks the daemon thread invariant | Built with `Builder::session()?.internal_executor(false)` and ticked on the main loop alongside the system bus via `future::or(drive_bus(system), drive_bus(session))`; verified by `THREADS` assertion in `daemon_ipc.rs` and `ps -T` in Task 6 E2E | Revert the `feature/displays` branch; no persisted state or IPC format changed |
| Unpolled signals on the session bus fill a stream queue and stall `zbus`'s socket reader | Each `MessageStream` (`MAX_QUEUED = 64`) is drained on `session.executor()` into a 1-slot coalescing `async_channel::bounded::<()>(1)`, matching `bluez.rs` | As above |
| Non-GNOME desktop or Mutter restart/outage causes noisy logs or stale Hub rows | `DisplayWatch::start` succeeds even when Mutter is absent; read failures clear `self.displays` (hiding the section) and log once per outage; `NameOwnerChanged` recovers automatically | As above |
| Untrusted or malformed D-Bus connector name (`../`) or oversized/corrupt EDID file | `crates/readers/src/display.rs` matches `read_dir` entry names against `card<digits>-<connector>` (never joins `connector` into a path) and caps reads at 128 bytes; `edid_diagonal_inches` validates header, checksum, and positive sizes | As above |
| Persisted data, IPC protocol, or config format impact | None: no config keys, no files written, IPC remains v4 | None needed |

---

### Task 1: Pure display model, EDID diagonal parser, and Mutter state reduction (`crates/core`)

**Type:** feature
**Test level:** unit
**Files:**
- Create: `crates/core/src/display.rs`
- Modify: `crates/core/src/lib.rs:7-23`
- Create: `crates/core/tests/display.rs`

**Interfaces:**
- Consumes: nothing outside `core` / `std` (pure layer).
- Produces:
  - `statsbar_core::display::EDID_BASE_LEN: usize` (`128`)
  - `statsbar_core::display::DisplayMode { pub width: u32, pub height: u32, pub refresh_hz: f64 }`
  - `statsbar_core::display::RawMonitor { pub connector: String, pub display_name: Option<String>, pub current_mode: Option<DisplayMode> }`
  - `statsbar_core::display::LogicalMonitor { pub x: i32, pub y: i32, pub scale: f64, pub primary: bool, pub connectors: Vec<String> }`
  - `statsbar_core::display::Display { pub connector: String, pub name: String, pub width: u32, pub height: u32, pub refresh_hz: f64, pub scale: f64, pub diagonal_inches: Option<f64>, pub primary: bool, pub x: i32, pub y: i32 }`
  - `statsbar_core::display::edid_diagonal_inches(bytes: &[u8]) -> Option<f64>`
  - `statsbar_core::display::active_displays<F: FnMut(&str) -> Option<f64>>(monitors: &[RawMonitor], logical: &[LogicalMonitor], diagonal: F) -> Vec<Display>`

- [x] **Step 1.1: Write failing unit tests in `crates/core/tests/display.rs`**

Create `crates/core/tests/display.rs`:

```rust
use statsbar_core::display::{
    Display, DisplayMode, EDID_BASE_LEN, LogicalMonitor, RawMonitor, active_displays,
    edid_diagonal_inches,
};

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// Builds a checksum-valid 128-byte EDID base block with optional cm fields and DTD entries.
fn build_edid(width_cm: u8, height_cm: u8, dtds: &[(usize, u16, u16, u16)]) -> [u8; EDID_BASE_LEN] {
    let mut edid = [0u8; EDID_BASE_LEN];
    edid[..8].copy_from_slice(&HEADER);
    edid[21] = width_cm;
    edid[22] = height_cm;
    for &(slot, px_clock, width_mm, height_mm) in dtds {
        let off = 54 + slot * 18;
        let [lo, hi] = px_clock.to_le_bytes();
        edid[off] = lo;
        edid[off + 1] = hi;
        edid[off + 12] = (width_mm & 0xFF) as u8;
        edid[off + 13] = (height_mm & 0xFF) as u8;
        edid[off + 14] = (((width_mm >> 8) as u8 & 0x0F) << 4) | ((height_mm >> 8) as u8 & 0x0F);
    }
    let sum = edid[..127].iter().copied().fold(0u8, u8::wrapping_add);
    edid[127] = 0u8.wrapping_sub(sum);
    edid
}

fn assert_close(actual: Option<f64>, expected: f64) {
    let actual = actual.unwrap_or_else(|| panic!("expected Some({expected}), got None"));
    assert!(
        (actual - expected).abs() < 1e-6,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn edid_uses_detailed_timing_mm_over_cm_fields() {
    // Matches this laptop's BOE panel: DTD[0] = 309 x 173 mm, bytes 21-22 = 31 x 17 cm.
    let laptop = build_edid(31, 17, &[(0, 14137, 309, 173)]);
    assert_close(
        edid_diagonal_inches(&laptop),
        309.0_f64.hypot(173.0) / 25.4,
    );

    // 12-bit mm values above 255 mm exercise the upper nibbles packed in byte 14.
    let monitor_27 = build_edid(60, 34, &[(0, 53325, 597, 336)]);
    assert_close(
        edid_diagonal_inches(&monitor_27),
        597.0_f64.hypot(336.0) / 25.4,
    );
}

#[test]
fn edid_skips_non_timing_and_zero_size_dtds_before_using_later_dtd() {
    // Slot 0 is a non-timing descriptor (px_clock == 0); slot 1 is a valid DTD.
    let mut non_timing_first = build_edid(60, 34, &[(1, 14850, 527, 296)]);
    non_timing_first[54 + 3] = 0xFC; // monitor name descriptor tag
    let sum = non_timing_first[..127]
        .iter()
        .copied()
        .fold(0u8, u8::wrapping_add);
    non_timing_first[127] = 0u8.wrapping_sub(sum);
    assert_close(
        edid_diagonal_inches(&non_timing_first),
        527.0_f64.hypot(296.0) / 25.4,
    );

    // Slot 0 has px_clock != 0 but 0 mm vertical size; slot 1 has valid mm.
    let zero_mm_first = build_edid(60, 34, &[(0, 14850, 527, 0), (1, 14850, 527, 296)]);
    assert_close(
        edid_diagonal_inches(&zero_mm_first),
        527.0_f64.hypot(296.0) / 25.4,
    );
}

#[test]
fn edid_falls_back_to_bytes_21_22_cm_and_rejects_aspect_ratio_zeros() {
    let cm_only = build_edid(60, 34, &[]);
    assert_close(edid_diagonal_inches(&cm_only), 60.0_f64.hypot(34.0) / 2.54);

    // In EDID 1.4, a zero in byte 21 or 22 encodes aspect ratio rather than physical cm.
    assert_eq!(edid_diagonal_inches(&build_edid(16, 0, &[])), None);
    assert_eq!(edid_diagonal_inches(&build_edid(0, 9, &[])), None);
    assert_eq!(edid_diagonal_inches(&build_edid(0, 0, &[])), None);
}

#[test]
fn edid_accepts_extension_blocks_and_rejects_malformed_inputs() {
    let mut with_ext = Vec::with_capacity(256);
    with_ext.extend_from_slice(&build_edid(31, 17, &[(0, 14137, 309, 173)]));
    with_ext.extend_from_slice(&[0u8; 128]);
    assert_close(
        edid_diagonal_inches(&with_ext),
        309.0_f64.hypot(173.0) / 25.4,
    );

    assert_eq!(edid_diagonal_inches(&[]), None);
    assert_eq!(edid_diagonal_inches(&[0u8; 127]), None);

    let mut bad_header = build_edid(31, 17, &[(0, 14137, 309, 173)]);
    bad_header[0] = 0x01;
    let sum = bad_header[..127]
        .iter()
        .copied()
        .fold(0u8, u8::wrapping_add);
    bad_header[127] = 0u8.wrapping_sub(sum);
    assert_eq!(edid_diagonal_inches(&bad_header), None);

    let mut bad_checksum = build_edid(31, 17, &[(0, 14137, 309, 173)]);
    bad_checksum[127] = bad_checksum[127].wrapping_add(1);
    assert_eq!(edid_diagonal_inches(&bad_checksum), None);
}

fn mode(width: u32, height: u32, refresh_hz: f64) -> DisplayMode {
    DisplayMode {
        width,
        height,
        refresh_hz,
    }
}

#[test]
fn active_displays_orders_primary_first_then_position_then_connector() {
    let monitors = vec![
        RawMonitor {
            connector: "HDMI-A-1".to_owned(),
            display_name: Some("Top Left".to_owned()),
            current_mode: Some(mode(2560, 1440, 143.97)),
        },
        RawMonitor {
            connector: "eDP-1".to_owned(),
            display_name: Some("Built-in display".to_owned()),
            current_mode: Some(mode(1920, 1080, 59.999)),
        },
        RawMonitor {
            connector: "DP-2".to_owned(),
            display_name: Some("  ".to_owned()),
            current_mode: Some(mode(3840, 2160, 60.0)),
        },
        RawMonitor {
            connector: "DP-1".to_owned(),
            display_name: None,
            current_mode: Some(mode(3840, 2160, 60.0)),
        },
        RawMonitor {
            connector: "DP-3".to_owned(),
            display_name: Some("Far Right".to_owned()),
            current_mode: Some(mode(1920, 1080, 60.0)),
        },
    ];
    let logical = vec![
        // Larger x (3840) with y = 0: must sort after x = 0, y = 1080 (pins x before y/connector).
        LogicalMonitor {
            x: 3840,
            y: 0,
            scale: 1.0,
            primary: false,
            connectors: vec!["DP-3".to_owned()],
        },
        // Mirrored logical monitor at x = 0, y = 1080: DP-1 < DP-2 pins connector tie-break,
        // and y = 1080 > y = 0 pins y before connector against HDMI-A-1 at (0, 0).
        LogicalMonitor {
            x: 0,
            y: 1080,
            scale: 1.5,
            primary: false,
            connectors: vec!["DP-2".to_owned(), "DP-1".to_owned()],
        },
        // Non-primary at (0, 0) with larger connector name than DP-1/DP-2.
        LogicalMonitor {
            x: 0,
            y: 0,
            scale: 1.0,
            primary: false,
            connectors: vec!["HDMI-A-1".to_owned()],
        },
        // Primary at larger x (1920): must still come first (pins primary before x).
        LogicalMonitor {
            x: 1920,
            y: 0,
            scale: 1.25,
            primary: true,
            connectors: vec!["eDP-1".to_owned()],
        },
    ];

    let result = active_displays(&monitors, &logical, |connector| match connector {
        "eDP-1" => Some(13.94),
        "HDMI-A-1" => Some(27.0),
        _ => None,
    });

    assert_eq!(
        result,
        vec![
            Display {
                connector: "eDP-1".to_owned(),
                name: "Built-in display".to_owned(),
                width: 1920,
                height: 1080,
                refresh_hz: 59.999,
                scale: 1.25,
                diagonal_inches: Some(13.94),
                primary: true,
                x: 1920,
                y: 0,
            },
            Display {
                connector: "HDMI-A-1".to_owned(),
                name: "Top Left".to_owned(),
                width: 2560,
                height: 1440,
                refresh_hz: 143.97,
                scale: 1.0,
                diagonal_inches: Some(27.0),
                primary: false,
                x: 0,
                y: 0,
            },
            Display {
                connector: "DP-1".to_owned(),
                name: "DP-1".to_owned(),
                width: 3840,
                height: 2160,
                refresh_hz: 60.0,
                scale: 1.5,
                diagonal_inches: None,
                primary: false,
                x: 0,
                y: 1080,
            },
            Display {
                connector: "DP-2".to_owned(),
                name: "DP-2".to_owned(),
                width: 3840,
                height: 2160,
                refresh_hz: 60.0,
                scale: 1.5,
                diagonal_inches: None,
                primary: false,
                x: 0,
                y: 1080,
            },
            Display {
                connector: "DP-3".to_owned(),
                name: "Far Right".to_owned(),
                width: 1920,
                height: 1080,
                refresh_hz: 60.0,
                scale: 1.0,
                diagonal_inches: None,
                primary: false,
                x: 3840,
                y: 0,
            },
        ]
    );
}

#[test]
fn active_displays_omits_inactive_invalid_and_duplicate_entries_and_skips_inactive_edid() {
    let monitors = vec![
        RawMonitor {
            connector: "eDP-1".to_owned(),
            display_name: Some("Built-in display".to_owned()),
            current_mode: Some(mode(1920, 1080, 60.0)),
        },
        // Connected but absent from logical_monitors (e.g. disabled in Settings).
        RawMonitor {
            connector: "HDMI-A-1".to_owned(),
            display_name: Some("Disabled".to_owned()),
            current_mode: Some(mode(1920, 1080, 60.0)),
        },
        // In logical_monitors but no is-current mode.
        RawMonitor {
            connector: "DP-1".to_owned(),
            display_name: Some("No Mode".to_owned()),
            current_mode: None,
        },
        // Invalid mode dimensions / refresh.
        RawMonitor {
            connector: "DP-2".to_owned(),
            display_name: Some("Zero Width".to_owned()),
            current_mode: Some(mode(0, 1080, 60.0)),
        },
        RawMonitor {
            connector: "DP-3".to_owned(),
            display_name: Some("Bad Refresh".to_owned()),
            current_mode: Some(mode(1920, 1080, f64::NAN)),
        },
        RawMonitor {
            connector: "DP-4".to_owned(),
            display_name: Some("Bad Scale".to_owned()),
            current_mode: Some(mode(1920, 1080, 60.0)),
        },
    ];
    let logical = vec![
        LogicalMonitor {
            x: 0,
            y: 0,
            scale: 1.0,
            primary: true,
            connectors: vec![
                "eDP-1".to_owned(),
                "eDP-1".to_owned(), // duplicate connector
                "DP-1".to_owned(),
                "DP-2".to_owned(),
                "DP-3".to_owned(),
                "MISSING-1".to_owned(),
            ],
        },
        LogicalMonitor {
            x: 1920,
            y: 0,
            scale: 0.0,
            primary: false,
            connectors: vec!["DP-4".to_owned()],
        },
    ];

    let mut looked_up = Vec::new();
    let result = active_displays(&monitors, &logical, |connector| {
        looked_up.push(connector.to_owned());
        Some(f64::NAN) // non-finite diagonal must collapse to None
    });

    assert_eq!(looked_up, vec!["eDP-1"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].connector, "eDP-1");
    assert_eq!(result[0].diagonal_inches, None);
}
```

- [x] **Step 1.2: Run the test, expect FAIL**

Run:
```bash
cargo test -p statsbar-core --test display
```
Expected: FAIL to compile (`unresolved import statsbar_core::display`).

- [x] **Step 1.3: Implement `crates/core/src/display.rs` and export it in `crates/core/src/lib.rs`**

Create `crates/core/src/display.rs`:

```rust
//! Pure display state reduction and EDID diagonal parsing.
//!
//! Mutter's `org.gnome.Mutter.DisplayConfig.GetCurrentState` supplies physical monitors (names
//! and modes) and active logical monitors (placement, scale, primary flag). Physical diagonals
//! come from the 128-byte EDID base block: first Detailed Timing Descriptor with non-zero mm
//! dimensions, falling back to Basic Display Parameters bytes 21–22 (cm).

/// Size of an EDID 1.3/1.4 base block in bytes.
pub const EDID_BASE_LEN: usize = 128;

const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
const MM_PER_INCH: f64 = 25.4;
const CM_PER_INCH: f64 = 2.54;

/// A monitor's active pixel mode from Mutter's `DisplayConfig`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
}

/// One physical monitor entry from `GetCurrentState`.
#[derive(Debug, Clone, PartialEq)]
pub struct RawMonitor {
    pub connector: String,
    /// Mutter's `display-name` property, if present.
    pub display_name: Option<String>,
    /// The mode marked `is-current = true`, if any.
    pub current_mode: Option<DisplayMode>,
}

/// One active logical monitor entry from `GetCurrentState`.
#[derive(Debug, Clone, PartialEq)]
pub struct LogicalMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub primary: bool,
    pub connectors: Vec<String>,
}

/// One active display ready to format in the Hub menu.
#[derive(Debug, Clone, PartialEq)]
pub struct Display {
    pub connector: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: f64,
    pub scale: f64,
    pub diagonal_inches: Option<f64>,
    pub primary: bool,
    pub x: i32,
    pub y: i32,
}

/// Computes the physical screen diagonal in inches from an EDID blob.
///
/// Validates the 8-byte EDID magic header and 128-byte base-block checksum. Prefers the first
/// Detailed Timing Descriptor (bytes 54..126) with non-zero width and height in millimetres,
/// then falls back to bytes 21–22 (centimetres) when both are non-zero. Returns `None` for
/// truncated, malformed, or aspect-ratio-only EDIDs.
pub fn edid_diagonal_inches(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < EDID_BASE_LEN || bytes[..8] != EDID_HEADER {
        return None;
    }
    let checksum = bytes[..EDID_BASE_LEN]
        .iter()
        .copied()
        .fold(0u8, u8::wrapping_add);
    if checksum != 0 {
        return None;
    }

    for slot in 0..4 {
        let off = 54 + slot * 18;
        let pixel_clock = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
        if pixel_clock == 0 {
            continue;
        }
        let width_mm = u16::from(bytes[off + 12]) | (u16::from(bytes[off + 14] >> 4) << 8);
        let height_mm = u16::from(bytes[off + 13]) | (u16::from(bytes[off + 14] & 0x0F) << 8);
        if width_mm > 0 && height_mm > 0 {
            return Some(f64::from(width_mm).hypot(f64::from(height_mm)) / MM_PER_INCH);
        }
    }

    let width_cm = bytes[21];
    let height_cm = bytes[22];
    if width_cm > 0 && height_cm > 0 {
        return Some(f64::from(width_cm).hypot(f64::from(height_cm)) / CM_PER_INCH);
    }
    None
}

/// Reduces Mutter's physical and logical monitors to active displays, ordered primary first,
/// then logical `(x, y)`, then connector name.
///
/// `diagonal` is called only for active monitors with a valid mode and scale, so callers avoid
/// reading EDID for disabled or disconnected outputs.
pub fn active_displays<F>(
    monitors: &[RawMonitor],
    logical: &[LogicalMonitor],
    mut diagonal: F,
) -> Vec<Display>
where
    F: FnMut(&str) -> Option<f64>,
{
    let mut displays = Vec::new();
    let mut seen: Vec<&str> = Vec::new();

    for group in logical {
        if !group.scale.is_finite() || group.scale <= 0.0 {
            continue;
        }
        for connector in &group.connectors {
            if seen.contains(&connector.as_str()) {
                continue;
            }
            let Some(monitor) = monitors.iter().find(|m| m.connector == *connector) else {
                continue;
            };
            let Some(mode) = monitor.current_mode else {
                continue;
            };
            if mode.width == 0
                || mode.height == 0
                || !mode.refresh_hz.is_finite()
                || mode.refresh_hz <= 0.0
            {
                continue;
            }
            seen.push(connector.as_str());
            let name = monitor
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .unwrap_or(&monitor.connector)
                .to_owned();
            let diagonal_inches = diagonal(&monitor.connector)
                .filter(|inches| inches.is_finite() && *inches > 0.0);
            displays.push(Display {
                connector: monitor.connector.clone(),
                name,
                width: mode.width,
                height: mode.height,
                refresh_hz: mode.refresh_hz,
                scale: group.scale,
                diagonal_inches,
                primary: group.primary,
                x: group.x,
                y: group.y,
            });
        }
    }

    displays.sort_by(|a, b| {
        b.primary
            .cmp(&a.primary)
            .then_with(|| a.x.cmp(&b.x))
            .then_with(|| a.y.cmp(&b.y))
            .then_with(|| a.connector.cmp(&b.connector))
    });
    displays
}
```

Edit `crates/core/src/lib.rs` (add `pub mod display;` after `pub mod cpu;`):

```rust
pub mod cpu;
pub mod display;
pub mod fan;
```

- [x] **Step 1.4: Run tests, purity gate, fmt, and clippy — expect PASS**

Run:
```bash
cargo test -p statsbar-core --test display
./scripts/check-core-purity.sh
cargo fmt --check
cargo clippy -p statsbar-core --all-targets -- -D warnings
```
Expected: all 6 tests in `display` pass, `core purity: ok`, fmt and clippy clean.

- [x] **Step 1.5: Commit checkpoint**

Ready to commit: `crates/core/src/display.rs crates/core/src/lib.rs crates/core/tests/display.rs` — `"feat(core): add EDID diagonal parser and Mutter display state reduction"`

---

### Task 2: DRM sysfs EDID reader (`crates/readers`)

**Type:** feature
**Test level:** integration (real filesystem fixture trees via `Tree::new`)
**Files:**
- Create: `crates/readers/src/display.rs`
- Modify: `crates/readers/src/lib.rs:10-21`
- Create: `crates/readers/tests/display.rs`

**Interfaces:**
- Consumes: `statsbar_core::display::{EDID_BASE_LEN, edid_diagonal_inches}`
- Produces:
  - `statsbar_readers::display::read_edid(root: &Path, connector: &str) -> Option<Vec<u8>>`
  - `statsbar_readers::display::read_edid_diagonal(root: &Path, connector: &str) -> Option<f64>`

- [x] **Step 2.1: Write failing integration tests in `crates/readers/tests/display.rs`**

Create `crates/readers/tests/display.rs`:

```rust
mod support;

use statsbar_core::display::EDID_BASE_LEN;
use statsbar_readers::display::{read_edid, read_edid_diagonal};
use support::Tree;

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

fn valid_edid(width_mm: u16, height_mm: u16) -> [u8; EDID_BASE_LEN] {
    let mut edid = [0u8; EDID_BASE_LEN];
    edid[..8].copy_from_slice(&HEADER);
    edid[54] = 0x39;
    edid[55] = 0x37;
    edid[54 + 12] = (width_mm & 0xFF) as u8;
    edid[54 + 13] = (height_mm & 0xFF) as u8;
    edid[54 + 14] =
        (((width_mm >> 8) as u8 & 0x0F) << 4) | ((height_mm >> 8) as u8 & 0x0F);
    let sum = edid[..127].iter().copied().fold(0u8, u8::wrapping_add);
    edid[127] = 0u8.wrapping_sub(sum);
    edid
}

#[test]
fn reads_edid_and_diagonal_for_matching_connector_and_caps_at_base_block() {
    let tree = Tree::new("display_basic");
    let laptop = valid_edid(309, 173);
    let mut extended = Vec::with_capacity(4096);
    extended.extend_from_slice(&laptop);
    extended.resize(4096, 0xAA);

    tree.write("sys/class/drm/card1-eDP-1/edid", &extended);
    tree.write("sys/class/drm/card1-DP-1/edid", b"");
    tree.write("sys/class/drm/card1-DP-10/edid", valid_edid(597, 336));
    tree.write("sys/class/drm/version", "drm 1.1.0");

    let bytes = read_edid(&tree.root, "eDP-1").expect("reads eDP-1");
    assert_eq!(bytes.len(), EDID_BASE_LEN);
    assert_eq!(bytes.as_slice(), &laptop);

    let diag = read_edid_diagonal(&tree.root, "eDP-1").expect("diagonal");
    let expected = 309.0_f64.hypot(173.0) / 25.4;
    assert!((diag - expected).abs() < 1e-6, "got {diag}");

    // Empty DP-1 must not match card1-DP-10.
    assert_eq!(read_edid(&tree.root, "DP-1"), None);
    assert_eq!(read_edid_diagonal(&tree.root, "DP-1"), None);
    assert!(read_edid_diagonal(&tree.root, "DP-10").is_some());
}

#[test]
fn orders_cards_numerically_and_skips_empty_or_corrupt_entries() {
    let tree = Tree::new("display_multi_card");
    let edid_card2 = valid_edid(527, 296);
    let edid_card10 = valid_edid(597, 336);
    tree.write("sys/class/drm/card10-DP-1/edid", edid_card10);
    tree.write("sys/class/drm/card2-DP-1/edid", edid_card2);

    // card2 must sort before card10 numerically (not lexicographically).
    assert_eq!(
        read_edid(&tree.root, "DP-1").as_deref(),
        Some(edid_card2.as_slice())
    );

    // card0 has a 0-byte EDID; card1 has a corrupt 128-byte EDID; card2 has a valid EDID.
    tree.write("sys/class/drm/card0-HDMI-A-1/edid", b"");
    tree.write("sys/class/drm/card1-HDMI-A-1/edid", [0xFFu8; EDID_BASE_LEN]);
    tree.write("sys/class/drm/card2-HDMI-A-1/edid", edid_card2);
    // Ignored non-card entries.
    tree.write("sys/class/drm/cardx-HDMI-A-1/edid", edid_card10);
    tree.write("sys/class/drm/renderD128/edid", edid_card10);

    let diag = read_edid_diagonal(&tree.root, "HDMI-A-1").expect("falls through to card2");
    let expected = 527.0_f64.hypot(296.0) / 25.4;
    assert!((diag - expected).abs() < 1e-6, "got {diag}");
}

#[test]
fn handles_missing_drm_truncated_edid_and_invalid_connector_names() {
    let empty = Tree::new("display_missing");
    assert_eq!(read_edid(&empty.root, "eDP-1"), None);
    assert_eq!(read_edid_diagonal(&empty.root, "eDP-1"), None);

    let tree = Tree::new("display_invalid");
    tree.write("sys/class/drm/card1-eDP-1/edid", [0u8; 64]);
    assert_eq!(read_edid(&tree.root, "eDP-1"), None);

    tree.write("etc/passwd", valid_edid(309, 173));
    for bad in ["", "../etc/passwd", "eDP-1/edid", "eDP-1\0", "HDMI-A"] {
        assert_eq!(read_edid(&tree.root, bad), None, "bad connector {bad:?}");
        assert_eq!(
            read_edid_diagonal(&tree.root, bad),
            None,
            "bad connector {bad:?}"
        );
    }
}
```

- [x] **Step 2.2: Run the test, expect FAIL**

Run:
```bash
cargo test -p statsbar-readers --test display
```
Expected: FAIL to compile (`unresolved import statsbar_readers::display`).

- [x] **Step 2.3: Implement `crates/readers/src/display.rs` and export it in `crates/readers/src/lib.rs`**

Create `crates/readers/src/display.rs`:

```rust
//! DRM sysfs EDID reader for attached displays.
//!
//! Reads only the 128-byte EDID base block from `<root>/sys/class/drm/card<N>-<connector>/edid`.
//! Connector names come from Mutter over D-Bus, so matching is done strictly against `read_dir`
//! entry names instead of interpolating the connector into a path.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use statsbar_core::display::{EDID_BASE_LEN, edid_diagonal_inches};

fn card_number_for_connector(dir_name: &str, connector: &str) -> Option<u32> {
    let rest = dir_name.strip_prefix("card")?;
    let (digits, tail) = rest.split_once('-')?;
    if tail != connector || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn candidate_edid_paths(root: &Path, connector: &str) -> Vec<PathBuf> {
    if connector.is_empty() || connector.contains('/') || connector.contains('\0') {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
        return Vec::new();
    };
    let mut matches: Vec<(u32, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let card = card_number_for_connector(name.to_str()?, connector)?;
            Some((card, entry.path().join("edid")))
        })
        .collect();
    matches.sort_by_key(|(card, _)| *card);
    matches.into_iter().map(|(_, path)| path).collect()
}

fn read_base_block(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(EDID_BASE_LEN);
    file.take(EDID_BASE_LEN as u64).read_to_end(&mut buf).ok()?;
    (buf.len() == EDID_BASE_LEN).then_some(buf)
}

/// Returns the first readable 128-byte EDID base block for `connector` under
/// `<root>/sys/class/drm/card<N>-<connector>/edid`, in ascending numeric card order.
pub fn read_edid(root: &Path, connector: &str) -> Option<Vec<u8>> {
    candidate_edid_paths(root, connector)
        .into_iter()
        .find_map(|path| read_base_block(&path))
}

/// Computes the physical screen diagonal in inches for `connector` from DRM sysfs EDID.
/// Tries matching cards in ascending numeric order and returns the first valid diagonal.
pub fn read_edid_diagonal(root: &Path, connector: &str) -> Option<f64> {
    candidate_edid_paths(root, connector)
        .into_iter()
        .find_map(|path| read_base_block(&path).and_then(|bytes| edid_diagonal_inches(&bytes)))
}
```

Edit `crates/readers/src/lib.rs` (add `pub mod display;` after `pub mod cpu_details;`):

```rust
pub mod cpu_details;
pub mod display;
pub mod fan;
```

- [x] **Step 2.4: Run tests, fmt, and clippy — expect PASS**

Run:
```bash
cargo test -p statsbar-readers --test display
cargo fmt --check
cargo clippy -p statsbar-readers --all-targets -- -D warnings
```
Expected: all 3 integration tests pass, fmt and clippy clean.

- [x] **Step 2.5: Commit checkpoint**

Ready to commit: `crates/readers/src/display.rs crates/readers/src/lib.rs crates/readers/tests/display.rs` — `"feat(readers): read DRM sysfs EDID base block for display diagonals"`

---

### Task 3: Mutter `DisplayConfig` D-Bus watch and parser (`crates/daemon/src/display.rs`)

**Type:** feature
**Test level:** integration (unit tests for `parse_state` and `rules`, plus private `dbus-daemon` integration tests for `DisplayWatch` with fixture EDID tree)
**Files:**
- Create: `crates/daemon/src/display.rs`
- Modify: `crates/daemon/src/lib.rs:5-20`
- Create: `crates/daemon/tests/mock_display/mod.rs`
- Create: `crates/daemon/tests/display.rs`

**Interfaces:**
- Consumes:
  - `statsbar_core::display::{Display, DisplayMode, LogicalMonitor, RawMonitor, active_displays}`
  - `statsbar_readers::display::read_edid_diagonal`
- Produces:
  - `statsbard::display::{DESTINATION, OBJECT_PATH, INTERFACE, READ_TIMEOUT}`
  - `statsbard::display::{MonitorSpec, ModeInfo, MonitorInfo, LogicalMonitorInfo, CurrentState}`
  - `statsbard::display::rules(destination: &'static str) -> zbus::Result<Vec<zbus::MatchRule<'static>>>`
  - `statsbard::display::parse_state(state: &CurrentState) -> (Vec<RawMonitor>, Vec<LogicalMonitor>)`
  - `statsbard::display::DisplayWatch::{start, start_at, next_change, read, read_with_timeout}`

- [x] **Step 3.1: Create shared stand-in Mutter mock in `crates/daemon/tests/mock_display/mod.rs` and failing tests in `crates/daemon/tests/display.rs`** — deviated: `zbus 5.19.0` exposes `MatchRule::path_spec()` (`PathSpec::Path(path)`) instead of `.path()`

Create `crates/daemon/tests/mock_display/mod.rs`:

```rust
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

pub fn mode(
    id: &str,
    width: i32,
    height: i32,
    refresh_hz: f64,
    is_current: bool,
) -> ModeInfo {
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

pub fn monitor(
    connector: &str,
    display_name: Option<&str>,
    modes: Vec<ModeInfo>,
) -> MonitorInfo {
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
```

Create `crates/daemon/tests/display.rs`:

```rust
//! `statsbard::display`: Mutter `GetCurrentState` parsing, match rules, and `DisplayWatch`
//! against a stand-in `org.gnome.Mutter.DisplayConfig` on a private bus.

mod mock_display;

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_lite::future;
use mock_display::{MockDisplay, logical, mode, monitor, state};
use statsbar_core::display::{Display, DisplayMode, EDID_BASE_LEN, LogicalMonitor, RawMonitor};
use statsbard::display::{
    CurrentState, DisplayWatch, INTERFACE, OBJECT_PATH, parse_state, rules,
};
use zbus::interface;
use zbus::zvariant::OwnedValue;

const TEST_DEST: &str = "io.github.MatrixI.TestDisplayConfig";
const LIMIT: Duration = Duration::from_secs(10);
const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct TempTree(PathBuf);

impl TempTree {
    fn new(name: &str) -> TempTree {
        let dir = std::env::temp_dir().join(format!("sbard-disp-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp root");
        TempTree(dir)
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        fs::write(path, bytes).expect("write");
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn valid_edid(width_mm: u16, height_mm: u16) -> [u8; EDID_BASE_LEN] {
    let mut edid = [0u8; EDID_BASE_LEN];
    edid[..8].copy_from_slice(&EDID_HEADER);
    edid[54] = 0x39;
    edid[55] = 0x37;
    edid[54 + 12] = (width_mm & 0xFF) as u8;
    edid[54 + 13] = (height_mm & 0xFF) as u8;
    edid[54 + 14] =
        (((width_mm >> 8) as u8 & 0x0F) << 4) | ((height_mm >> 8) as u8 & 0x0F);
    let sum = edid[..127].iter().copied().fold(0u8, u8::wrapping_add);
    edid[127] = 0u8.wrapping_sub(sum);
    edid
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
        .expect("bus address");
    (Reaped(child), line.trim().to_owned())
}

async fn match_rule_count(connection: &zbus::Connection) -> u32 {
    let unique = connection.unique_name().expect("unique name").as_str();
    let reply = connection
        .call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus.Debug.Stats"),
            "GetConnectionStats",
            &(unique,),
        )
        .await
        .expect("GetConnectionStats");
    let stats: HashMap<String, OwnedValue> = reply.body().deserialize().expect("stats map");
    let count = stats.get("MatchRules").expect("MatchRules entry");
    u32::try_from(count).expect("u32 count")
}

async fn changed_until<F>(
    watch: &mut DisplayWatch,
    client: &zbus::Connection,
    root: &std::path::Path,
    mut predicate: F,
) -> zbus::Result<Vec<Display>>
where
    F: FnMut(&zbus::Result<Vec<Display>>) -> bool,
{
    future::or(
        async {
            for _ in 0..16 {
                watch.next_change().await.expect("watch stays open");
                let result = watch.read(client, root).await;
                if predicate(&result) {
                    return result;
                }
            }
            panic!("expected display state never arrived");
        },
        async {
            async_io::Timer::after(LIMIT).await;
            panic!("waiting for display change timed out");
        },
    )
    .await
}

#[test]
fn parse_state_extracts_current_modes_display_names_and_logical_monitors() {
    let raw = state(
        1,
        vec![
            monitor(
                "eDP-1",
                Some("Built-in display"),
                vec![
                    mode("1600x900@60", 1600, 900, 60.0, false),
                    mode("1920x1080@59.999", 1920, 1080, 59.999, true),
                ],
            ),
            monitor(
                "DP-1",
                None,
                vec![mode("bad", -1920, 1080, 60.0, true)],
            ),
            monitor(
                "HDMI-A-1",
                Some("Off Monitor"),
                vec![mode("1920x1080@60", 1920, 1080, 60.0, false)],
            ),
        ],
        vec![logical(0, 0, 1.25, true, &["eDP-1"])],
    );

    let (monitors, groups) = parse_state(&raw);
    assert_eq!(
        monitors,
        vec![
            RawMonitor {
                connector: "eDP-1".to_owned(),
                display_name: Some("Built-in display".to_owned()),
                current_mode: Some(DisplayMode {
                    width: 1920,
                    height: 1080,
                    refresh_hz: 59.999,
                }),
            },
            RawMonitor {
                connector: "DP-1".to_owned(),
                display_name: None,
                current_mode: None,
            },
            RawMonitor {
                connector: "HDMI-A-1".to_owned(),
                display_name: Some("Off Monitor".to_owned()),
                current_mode: None,
            },
        ]
    );
    assert_eq!(
        groups,
        vec![LogicalMonitor {
            x: 0,
            y: 0,
            scale: 1.25,
            primary: true,
            connectors: vec!["eDP-1".to_owned()],
        }]
    );
}

#[test]
fn rules_subscribe_to_monitors_changed_and_name_owner_changed() {
    let rules = rules(TEST_DEST).expect("build rules");
    assert_eq!(rules.len(), 2);
    assert_eq!(
        rules[0].interface().map(|iface| iface.as_str()),
        Some(INTERFACE)
    );
    assert_eq!(
        rules[0].member().map(|member| member.as_str()),
        Some("MonitorsChanged")
    );
    assert_eq!(
        rules[0].path().map(|path| path.as_str()),
        Some(OBJECT_PATH)
    );
    assert_eq!(
        rules[1].member().map(|member| member.as_str()),
        Some("NameOwnerChanged")
    );
}

#[test]
fn watch_follows_appearance_monitors_changed_coalescing_disappearance_and_drop() {
    let (_bus, address) = private_bus();
    let tree = TempTree::new("lifecycle");
    tree.write("sys/class/drm/card1-eDP-1/edid", &valid_edid(309, 173));

    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("address")
            .internal_executor(false)
            .build()
            .await
            .expect("connect");

        let work = async {
            let baseline = match_rule_count(&client).await;
            let mut watch = DisplayWatch::start_at(&client, TEST_DEST)
                .await
                .expect("start_at succeeds even while Mutter is absent");
            assert_eq!(match_rule_count(&client).await, baseline + 2);
            assert!(
                watch.read(&client, &tree.0).await.is_err(),
                "read fails while Mutter is absent"
            );

            // Mutter appears: NameOwnerChanged wakes the watch.
            let initial = state(
                1,
                vec![
                    monitor(
                        "eDP-1",
                        Some("Built-in display"),
                        vec![mode("1920x1080@59.999", 1920, 1080, 59.999, true)],
                    ),
                    monitor(
                        "HDMI-A-1",
                        Some("Disabled"),
                        vec![mode("1920x1080@60", 1920, 1080, 60.0, false)],
                    ),
                ],
                vec![logical(0, 0, 1.25, true, &["eDP-1"])],
            );
            let mock = MockDisplay::serve(&address, TEST_DEST, initial)
                .await
                .expect("serve mock");

            let displays = changed_until(&mut watch, &client, &tree.0, |res| {
                res.as_ref().is_ok_and(|list| list.len() == 1)
            })
            .await
            .expect("read after Mutter appeared");
            assert_eq!(displays[0].name, "Built-in display");
            assert_eq!(displays[0].width, 1920);
            assert_eq!(displays[0].height, 1080);
            assert!((displays[0].scale - 1.25).abs() < 1e-6);
            let diag = displays[0].diagonal_inches.expect("EDID diagonal");
            assert!((diag - (309.0_f64.hypot(173.0) / 25.4)).abs() < 1e-6);

            // External monitor attached and made primary: MonitorsChanged refreshes without restart.
            let two = state(
                2,
                vec![
                    monitor(
                        "eDP-1",
                        Some("Built-in display"),
                        vec![mode("1920x1080@59.999", 1920, 1080, 59.999, true)],
                    ),
                    monitor(
                        "DP-1",
                        Some("Dell U2723QE"),
                        vec![mode("3840x2160@60", 3840, 2160, 60.0, true)],
                    ),
                ],
                vec![
                    logical(0, 0, 1.25, false, &["eDP-1"]),
                    logical(2560, 0, 1.5, true, &["DP-1"]),
                ],
            );
            mock.set_and_notify(two).await.expect("notify two");
            // Burst of extra MonitorsChanged signals must coalesce into one wakeup.
            mock.notify().await.expect("burst 1");
            mock.notify().await.expect("burst 2");
            // Flush both connections through dbus-daemon so all three signals reach the drainer
            // before we consume the single coalesced wakeup.
            let _ = match_rule_count(&mock.connection).await;
            let _ = match_rule_count(&client).await;
            future::yield_now().await;

            watch.next_change().await.expect("coalesced wakeup");
            let displays = watch.read(&client, &tree.0).await.expect("read two");
            assert_eq!(displays.len(), 2);
            assert_eq!(displays[0].name, "Dell U2723QE");
            assert_eq!(displays[0].diagonal_inches, None);
            assert_eq!(displays[1].name, "Built-in display");

            let extra_wakeup = future::or(
                async {
                    watch.next_change().await;
                    true
                },
                async {
                    async_io::Timer::after(Duration::from_millis(150)).await;
                    false
                },
            )
            .await;
            assert!(
                !extra_wakeup,
                "three MonitorsChanged signals must coalesce into one wakeup"
            );

            // Mutter leaves the bus: NameOwnerChanged triggers an error read.
            assert!(mock.connection.release_name(TEST_DEST).await.expect("release"));
            assert!(
                changed_until(&mut watch, &client, &tree.0, |res| res.is_err())
                    .await
                    .is_err()
            );

            // Dropping the watch removes both match rules from the bus.
            drop(watch);
            for _ in 0..16 {
                if match_rule_count(&client).await == baseline {
                    break;
                }
                async_io::Timer::after(Duration::from_millis(20)).await;
            }
            assert_eq!(
                match_rule_count(&client).await,
                baseline,
                "match rules removed on drop"
            );
        };
        let drive = async {
            loop {
                client.executor().tick().await;
            }
        };
        future::or(work, drive).await;
    });
}

struct SlowDisplayConfig;

#[interface(name = "org.gnome.Mutter.DisplayConfig")]
impl SlowDisplayConfig {
    async fn get_current_state(&self) -> CurrentState {
        async_io::Timer::after(Duration::from_millis(250)).await;
        (0, Vec::new(), Vec::new(), HashMap::new())
    }
}

#[test]
fn a_hung_mutter_call_times_out() {
    let (_bus, address) = private_bus();
    let tree = TempTree::new("timeout");
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("address")
            .build()
            .await
            .expect("connect");
        let _slow = zbus::connection::Builder::address(address.as_str())
            .expect("address")
            .name(TEST_DEST)
            .expect("name")
            .serve_at(OBJECT_PATH, SlowDisplayConfig)
            .expect("serve")
            .build()
            .await
            .expect("connect");

        let watch = DisplayWatch::start_at(&client, TEST_DEST)
            .await
            .expect("subscribe");
        match watch
            .read_with_timeout(&client, &tree.0, Duration::from_millis(50))
            .await
        {
            Err(zbus::Error::InputOutput(error)) => {
                assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
            }
            other => panic!("expected timeout, got {other:?}"),
        }
    });
}

#[test]
fn watch_ends_when_the_bus_disconnects() {
    let (bus, address) = private_bus();
    async_io::block_on(async {
        let client = zbus::connection::Builder::address(address.as_str())
            .expect("address")
            .internal_executor(false)
            .build()
            .await
            .expect("connect");

        let work = async {
            let mut watch = DisplayWatch::start_at(&client, TEST_DEST)
                .await
                .expect("subscribe");
            drop(bus);
            let ended = future::or(
                async { watch.next_change().await.is_none() },
                async {
                    async_io::Timer::after(LIMIT).await;
                    false
                },
            )
            .await;
            assert!(ended, "watch must end when the session bus disconnects");
        };
        let drive = async {
            loop {
                client.executor().tick().await;
            }
        };
        future::or(work, drive).await;
    });
}
```

- [x] **Step 3.2: Run the test, expect FAIL**

Run:
```bash
cargo test -p statsbard --test display
```
Expected: FAIL to compile (`unresolved import statsbard::display`).

- [x] **Step 3.3: Implement `crates/daemon/src/display.rs` and export it in `crates/daemon/src/lib.rs`**

Create `crates/daemon/src/display.rs`:

```rust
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
use statsbar_readers::display::read_edid_diagonal;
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
    modes.iter().find_map(|(_, width, height, refresh, _, _, props)| {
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
            connectors: specs.iter().map(|(connector, _, _, _)| connector.clone()).collect(),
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
        Ok(active_displays(&monitors, &logical, |connector| {
            read_edid_diagonal(root, connector)
        }))
    }
}
```

Edit `crates/daemon/src/lib.rs` (add `pub mod display;` after `pub mod config;`):

```rust
pub mod config;
pub mod display;
pub mod fsutil;
```

- [x] **Step 3.4: Run tests, fmt, and clippy — expect PASS**

Run:
```bash
cargo test -p statsbard --test display
cargo fmt --check
cargo clippy -p statsbard --all-targets -- -D warnings
```
Expected: all 5 tests in `display` pass, fmt and clippy clean.

- [x] **Step 3.5: Commit checkpoint**

Ready to commit: `crates/daemon/src/display.rs crates/daemon/src/lib.rs crates/daemon/tests/mock_display/mod.rs crates/daemon/tests/display.rs` — `"feat(daemon): add signal-driven Mutter DisplayConfig watch and parser"`

---

### Task 4: Hub display row formatting and `Hub::menu` layout (`summary.rs` and `tray.rs`)

**Type:** feature
**Test level:** unit
**Files:**
- Modify: `crates/daemon/src/summary.rs:1-20, 250-262`
- Modify: `crates/daemon/src/tray.rs:238-320`
- Modify: `crates/daemon/tests/summary.rs:1-15, 395-413`
- Modify: `crates/daemon/tests/tray.rs:63-114`

**Interfaces:**
- Consumes: `statsbar_core::display::Display`, `statsbar_core::format::rounded_int`
- Produces:
  - `statsbard::summary::display_row(display: &Display) -> String`
  - `statsbard::summary::display_rows(displays: &[Display]) -> Vec<String>`
  - `statsbard::tray::Hub.displays: Vec<String>` (rendered in its own section below metric overview rows and above `Show …` switches, hidden when empty)

- [x] **Step 4.1: Add failing unit tests in `crates/daemon/tests/summary.rs` and `crates/daemon/tests/tray.rs`**

In `crates/daemon/tests/summary.rs`, import `statsbar_core::display::Display` and `display_row, display_rows` from `statsbard::summary`, and append:

```rust
#[test]
fn display_row_formats_resolution_rate_scale_and_optional_diagonal() {
    let laptop = Display {
        connector: "eDP-1".to_owned(),
        name: "Built-in display".to_owned(),
        width: 1920,
        height: 1080,
        refresh_hz: 59.999_149_322_509_766,
        scale: 1.25,
        diagonal_inches: Some(309.0_f64.hypot(173.0) / 25.4),
        primary: true,
        x: 0,
        y: 0,
    };
    assert_eq!(
        display_row(&laptop),
        "Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″"
    );

    let external_no_edid = Display {
        connector: "DP-1".to_owned(),
        name: "Dell U2723QE".to_owned(),
        width: 3840,
        height: 2160,
        refresh_hz: 143.85,
        scale: 1.0,
        diagonal_inches: None,
        primary: false,
        x: 1920,
        y: 0,
    };
    assert_eq!(
        display_row(&external_no_edid),
        "Dell U2723QE — 3840 × 2160 · 144 Hz · 100 %"
    );

    let fractional_scale_bad_diag = Display {
        connector: "HDMI-A-1".to_owned(),
        name: "HDMI-A-1".to_owned(),
        width: 2560,
        height: 1440,
        refresh_hz: 74.97,
        scale: 1.333_333_3,
        diagonal_inches: Some(f64::NAN),
        primary: false,
        x: 0,
        y: 0,
    };
    assert_eq!(
        display_row(&fractional_scale_bad_diag),
        "HDMI-A-1 — 2560 × 1440 · 75 Hz · 133 %"
    );

    assert_eq!(
        display_rows(&[laptop, external_no_edid]),
        [
            "Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″",
            "Dell U2723QE — 3840 × 2160 · 144 Hz · 100 %",
        ]
    );
    assert!(display_rows(&[]).is_empty());
}
```

In `crates/daemon/tests/tray.rs`, add tests after `hub_rows_are_not_clickable`:

```rust
#[test]
fn hub_menu_places_displays_in_their_own_section_between_metrics_and_switches() {
    let (mut hub, _receiver) = hub(8);
    hub.rows = vec!["CPU 24 %".to_owned()];
    hub.displays = vec![
        "Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″".to_owned(),
        "Dell U2723QE — 3840 × 2160 · 60 Hz · 100 %".to_owned(),
    ];
    let menu = hub.menu();
    assert_eq!(
        labels(&menu),
        [
            "CPU 24 %",
            "---",
            "Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″",
            "Dell U2723QE — 3840 × 2160 · 60 Hz · 100 %",
            "---",
            "[x] Show CPU",
            "[ ] Show Memory",
            "[x] Show Battery",
            "[ ] Show Fan",
            "[x] Show Network",
            "[x] Show GPU",
            "[ ] Show Bluetooth",
            "---",
            "[x] Launch at login",
            "---",
            "Quit",
        ]
    );
    match &menu[2] {
        MenuItem::Standard(item) => assert!(!item.enabled, "display rows are not clickable"),
        other => panic!("expected a display row, got {other:?}"),
    }
}

#[test]
fn hub_menu_with_hidden_metrics_and_active_displays_has_no_leading_separator() {
    let (mut hub, _receiver) = hub(8);
    hub.rows.clear();
    hub.displays = vec!["Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″".to_owned()];
    let menu = labels(&hub.menu());
    assert_eq!(
        menu[..3],
        [
            "Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″",
            "---",
            "[x] Show CPU",
        ]
    );
}
```

- [x] **Step 4.2: Run the tests, expect FAIL**

Run:
```bash
cargo test -p statsbard --test summary --test tray
```
Expected: FAIL to compile (`display_row` / `display_rows` not found in `statsbard::summary`; no field `displays` on `Hub`).

- [x] **Step 4.3: Implement `display_row`/`display_rows` in `crates/daemon/src/summary.rs` and `Hub.displays` in `crates/daemon/src/tray.rs`**

In `crates/daemon/src/summary.rs`, add `use statsbar_core::display::Display;` at the top and append:

```rust
/// One active display row for the Hub menu:
/// `"{name} — {w} × {h} · {Hz} Hz · {scale} % · {diag}″"`, omitting the diagonal when absent.
pub fn display_row(display: &Display) -> String {
    let hz = rounded_int(display.refresh_hz).max(0);
    let scale = rounded_int(display.scale * 100.0).max(0);
    match display
        .diagonal_inches
        .filter(|inches| inches.is_finite() && *inches > 0.0)
    {
        Some(diag) => format!(
            "{} — {} × {} · {hz} Hz · {scale} % · {diag:.1}″",
            display.name, display.width, display.height
        ),
        None => format!(
            "{} — {} × {} · {hz} Hz · {scale} %",
            display.name, display.width, display.height
        ),
    }
}

pub fn display_rows(displays: &[Display]) -> Vec<String> {
    displays.iter().map(display_row).collect()
}
```

In `crates/daemon/src/tray.rs`, update `Hub`, `Hub::new`, and `Hub::menu`:

```rust
pub struct Hub {
    pub rows: Vec<String>,
    pub displays: Vec<String>,
    pub items: Items,
    pub launch_at_login: bool,
    commands: Sender<Command>,
}

impl Hub {
    pub fn new(commands: Sender<Command>, items: Items, launch_at_login: bool) -> Hub {
        Hub {
            // Placeholders now, so the first values only relabel rows. Adding rows later would
            // change the layout, which makes ksni renumber every menu id and lose a click sent
            // with an old one.
            rows: summary::hub_rows(&Overview::waiting(&items)),
            displays: Vec::new(),
            items,
            launch_at_login,
            commands,
        }
    }
```

In `Hub::menu(&self)`:

```rust
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut menu: Vec<MenuItem<Self>> = self.rows.iter().map(|text| row(text)).collect();
        if !menu.is_empty() {
            menu.push(MenuItem::Separator);
        }
        if !self.displays.is_empty() {
            menu.extend(self.displays.iter().map(|text| row(text)));
            menu.push(MenuItem::Separator);
        }
        for id in READERS {
```

- [x] **Step 4.4: Run tests, fmt, and clippy — expect PASS**

Run:
```bash
cargo test -p statsbard --test summary --test tray
cargo fmt --check
cargo clippy -p statsbard --all-targets -- -D warnings
```
Expected: all tests in `summary` and `tray` pass (including existing empty-displays Hub layout tests), fmt and clippy clean.

- [x] **Step 4.5: Commit checkpoint**

Ready to commit: `crates/daemon/src/summary.rs crates/daemon/src/tray.rs crates/daemon/tests/summary.rs crates/daemon/tests/tray.rs` — `"feat(daemon): format display rows and show display section in Hub menu"`

---

### Task 5: Session-bus `zbus` connection and main-loop display wiring (`run.rs` + real binary test)

**Type:** feature
**Test level:** integration (real `statsbard` binary on private session bus with mock `org.gnome.Mutter.DisplayConfig` in `crates/daemon/tests/daemon_ipc.rs`)
**Files:**
- Modify: `crates/daemon/src/run.rs:1-45, 140-265, 275-305, 303-505, 860-890`
- Modify: `crates/daemon/tests/daemon_ipc.rs:1-35, 1090-1112`

**Interfaces:**
- Consumes:
  - `statsbar_core::display::Display`
  - `statsbard::display::DisplayWatch`
  - `statsbard::summary::display_rows`
  - `statsbard::tray::Hub.displays`
- Produces:
  - `statsbard` connects a second `zbus::Connection` to the session bus (`internal_executor(false)`), ticks both system and session executors on the main loop, refreshes Hub display rows on startup and on `MonitorsChanged` / `NameOwnerChanged`, hides the display section when Mutter is absent/fails or reports 0 active displays, and keeps `THREADS = ["async-io", "statsbar-worker", "statsbard", "statsbard"]`.

- [x] **Step 5.1: Write failing real-binary integration tests in `crates/daemon/tests/daemon_ipc.rs`** — deviated: appended `.expect("dbusmenu signal")` to `stream.next().await.expect("bus stays up")` to satisfy `unused_must_use` under `-D warnings`

In `crates/daemon/tests/daemon_ipc.rs`, add `mod mock_display;` beside `mod mock_bluez;` at line 5, import `zbus::message::Type` and `zbus::{MatchRule, MessageStream}`, and append two tests at the end of the file:

```rust
/// Waits for a tray item's visible menu labels to satisfy `predicate`, reacting to `com.canonical.dbusmenu`
/// signals on the test's session bus instead of sleeping.
fn hub_menu_until<F>(session: &Session, hub: &str, mut predicate: F) -> Vec<String>
where
    F: FnMut(&[String]) -> bool,
{
    let current = visible_menu(session, hub);
    if predicate(&current) {
        return current;
    }
    async_io::block_on(async {
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(hub)
            .expect("hub sender")
            .interface(DBUSMENU)
            .expect("dbusmenu iface")
            .build();
        let mut stream = MessageStream::for_match_rule(rule, &session.watcher, Some(32))
            .await
            .expect("watch dbusmenu signals");
        // Re-check after subscribing so an update that raced subscription is never missed.
        let current = visible_menu_async(&session.watcher, hub).await;
        if predicate(&current) {
            return current;
        }
        future::or(
            async {
                for _ in 0..MAX_SKIPPED {
                    stream.next().await.expect("bus stays up");
                    let menu = visible_menu_async(&session.watcher, hub).await;
                    if predicate(&menu) {
                        return menu;
                    }
                }
                panic!("Hub menu never reached expected state");
            },
            async {
                async_io::Timer::after(LIMIT).await;
                panic!("waiting for Hub menu update timed out");
            },
        )
        .await
    })
}

async fn visible_menu_async(watcher: &zbus::Connection, item: &str) -> Vec<String> {
    let reply = watcher
        .call_method(
            Some(item),
            "/MenuBar",
            Some(DBUSMENU),
            "GetGroupProperties",
            &(Vec::<i32>::new(), vec!["label", "visible"]),
        )
        .await
        .expect("list the menu");
    let rows: Vec<(i32, HashMap<String, OwnedValue>)> =
        reply.body().deserialize().expect("menu rows");
    let mut entries: Vec<(i32, String, bool)> = rows
        .into_iter()
        .map(|(id, properties)| {
            let label = properties
                .get("label")
                .and_then(|value| <&str>::try_from(value).ok())
                .unwrap_or("")
                .to_owned();
            let visible = properties
                .get("visible")
                .and_then(|value| bool::try_from(value).ok())
                .unwrap_or(true);
            (id, label, visible)
        })
        .collect();
    entries.sort_by_key(|(id, _, _)| *id);
    entries
        .into_iter()
        .filter(|(id, _, visible)| *id != 0 && *visible)
        .map(|(_, label, _)| label)
        .collect()
}

#[test]
fn hub_shows_active_displays_updates_on_monitors_changed_and_keeps_thread_invariant() {
    // Use `with_system_bus` + mock BlueZ so BOTH system and session `zbus::Connection`s are
    // connected and ticked concurrently on the main loop while asserting the 4-thread invariant.
    let session = Session::with_system_bus("displays", CPU_SHOWN);
    let _bluez = async_io::block_on(mock_bluez::serve(session.system_address(), "org.bluez"))
        .expect("serve mock BlueZ on system bus");
    // Use synthetic connector names with no /sys/class/drm EDID so the row is deterministic
    // on both this laptop and headless CI runners.
    let initial = mock_display::state(
        1,
        vec![
            mock_display::monitor(
                "TEST-1",
                Some("Built-in display"),
                vec![mock_display::mode("1920x1080@59.999", 1920, 1080, 59.999, true)],
            ),
            mock_display::monitor(
                "TEST-OFF",
                Some("Disabled"),
                vec![mock_display::mode("1920x1080@60", 1920, 1080, 60.0, false)],
            ),
        ],
        vec![mock_display::logical(0, 0, 1.25, true, &["TEST-1"])],
    );
    let mock = async_io::block_on(mock_display::MockDisplay::serve(
        &session.address,
        statsbard::display::DESTINATION,
        initial,
    ))
    .expect("serve mock Mutter");

    let (daemon, _log, hub) = session.start();
    // Panel handshake runs inside the event loop after initial `read_displays` + `refresh_hub`.
    let mut panel = session.panel();
    // Verify the system-bus executor is also actively driven alongside the session-bus executor.
    panel.send(WATCH_BLUETOOTH);
    let bt = panel.bluetooth_until(|state| state.power == Power::On);
    assert_eq!(bt.devices.len(), 1);

    let menu = visible_menu(&session, &hub);
    assert!(menu[0].starts_with("CPU "), "overview row first: {menu:?}");
    assert_eq!(
        menu[1..5],
        [
            "",
            "Built-in display — 1920 × 1080 · 60 Hz · 125 %",
            "",
            "Show CPU",
        ]
    );
    assert_eq!(
        threads(&daemon),
        THREADS,
        "system + session zbus connections must not add a daemon thread"
    );

    // Attach a primary external display at larger x: Hub updates and reorders primary-first without restart.
    let two = mock_display::state(
        2,
        vec![
            mock_display::monitor(
                "TEST-1",
                Some("Built-in display"),
                vec![mock_display::mode("1920x1080@59.999", 1920, 1080, 59.999, true)],
            ),
            mock_display::monitor(
                "TEST-2",
                Some("Dell U2723QE"),
                vec![mock_display::mode("3840x2160@60", 3840, 2160, 60.0, true)],
            ),
        ],
        vec![
            mock_display::logical(0, 0, 1.25, false, &["TEST-1"]),
            mock_display::logical(2560, 0, 1.5, true, &["TEST-2"]),
        ],
    );
    async_io::block_on(mock.set_and_notify(two)).expect("emit MonitorsChanged (two)");
    let menu = hub_menu_until(&session, &hub, |rows| {
        rows.iter().any(|row| row.starts_with("Dell U2723QE"))
    });
    assert_eq!(
        menu[1..6],
        [
            "",
            "Dell U2723QE — 3840 × 2160 · 60 Hz · 150 %",
            "Built-in display — 1920 × 1080 · 60 Hz · 125 %",
            "",
            "Show CPU",
        ]
    );

    // 0 active displays: section and its separator disappear cleanly.
    let empty = mock_display::state(3, Vec::new(), Vec::new());
    async_io::block_on(mock.set_and_notify(empty)).expect("emit MonitorsChanged (empty)");
    let menu = hub_menu_until(&session, &hub, |rows| {
        rows.get(2).map(String::as_str) == Some("Show CPU")
    });
    assert_eq!(menu[1..3], ["", "Show CPU"]);
    assert_eq!(threads(&daemon), THREADS, "thread invariant after updates");
}

#[test]
fn hub_hides_displays_when_mutter_is_absent_and_recovers_when_mutter_appears() {
    let session = Session::new("displays-late", ALL_HIDDEN);
    let (daemon, _log, hub) = session.start();
    let _barrier = session.panel();

    // No metric rows and no Mutter: Hub starts directly at `Show CPU` with no separator.
    let menu = visible_menu(&session, &hub);
    assert_eq!(menu[0], "Show CPU");

    // Mutter starts later on the session bus: NameOwnerChanged refreshes the Hub.
    let one = mock_display::state(
        1,
        vec![mock_display::monitor(
            "TEST-1",
            Some("Studio Display"),
            vec![mock_display::mode("2560x1440@60", 2560, 1440, 60.0, true)],
        )],
        vec![mock_display::logical(0, 0, 1.0, true, &["TEST-1"])],
    );
    let mock = async_io::block_on(mock_display::MockDisplay::serve(
        &session.address,
        statsbard::display::DESTINATION,
        one,
    ))
    .expect("serve late Mutter");

    let menu = hub_menu_until(&session, &hub, |rows| {
        rows.first().map(String::as_str) == Some("Studio Display — 2560 × 1440 · 60 Hz · 100 %")
    });
    assert_eq!(
        menu[..3],
        [
            "Studio Display — 2560 × 1440 · 60 Hz · 100 %",
            "",
            "Show CPU",
        ]
    );

    // Mutter leaves: stale display row is cleared without restart.
    assert!(
        async_io::block_on(mock.connection.release_name(statsbard::display::DESTINATION))
            .expect("release name")
    );
    let menu = hub_menu_until(&session, &hub, |rows| {
        rows.first().map(String::as_str) == Some("Show CPU")
    });
    assert_eq!(menu[0], "Show CPU");
    assert_eq!(threads(&daemon), THREADS);
}
```

- [x] **Step 5.2: Run the new tests, expect FAIL**

Run:
```bash
cargo test -p statsbard --test daemon_ipc hub_shows_active_displays
cargo test -p statsbard --test daemon_ipc hub_hides_displays_when_mutter_is_absent
```
Expected: FAIL (`hub_shows_active_displays...` fails because `menu[1..5]` has `["", "Show CPU", ...]` with no display row; `hub_hides_displays...` times out waiting for `"Studio Display..."`).

- [x] **Step 5.3: Wire session bus, `DisplayWatch`, and Hub display rows into `crates/daemon/src/run.rs`**

In `crates/daemon/src/run.rs`:

1. Update the module doc comment (lines 1-4) to reflect that the daemon's two `zbus` connections (system and session) are both ticked on the main thread, and add imports:
   - `use statsbar_core::display::Display;`
   - `use crate::display::DisplayWatch;`

2. In `run()` (lines 143-155), connect both buses and tick both executors on the main loop:

```rust
    let system = connect_system_bus().await;
    let session = connect_session_bus().await;

    let work = daemon.run(receiver, system.as_ref(), session.as_ref());
    let drive = future::or(drive_bus(system.as_ref()), drive_bus(session.as_ref()));
    future::or(work, drive).await
}

async fn drive_bus(connection: Option<&zbus::Connection>) -> Result<(), BoxError> {
    match connection {
        Some(connection) => loop {
            connection.executor().tick().await;
        },
        None => future::pending().await,
    }
}
```

3. Update the doc comment on `connect_system_bus()` (line 157: `"The daemon's system-bus zbus connection, used for power profiles, NetworkManager, and BlueZ."`) and add `connect_session_bus()` right after `connect_system_bus()` (after line 178):

```rust
/// The daemon's session-bus `zbus` connection, used for Mutter `DisplayConfig`. Any failure
/// leaves displays empty instead of stopping the daemon.
async fn connect_session_bus() -> Option<zbus::Connection> {
    let builder = match zbus::connection::Builder::session() {
        Ok(builder) => builder.internal_executor(false),
        Err(error) => {
            eprintln!("statsbard: no session bus address, displays unavailable: {error}");
            return None;
        }
    };
    match bounded("session bus connect", SETUP_TIMEOUT, builder.build()).await {
        Ok(Ok(connection)) => Some(connection),
        Ok(Err(error)) => {
            eprintln!("statsbard: no session bus, displays unavailable: {error}");
            None
        }
        Err(error) => {
            eprintln!("statsbard: {error}; displays unavailable");
            None
        }
    }
}
```

4. Add `DisplaysChanged` and `DisplaysEnded` to `enum Wake` (around line 217):

```rust
enum Wake {
    Timer,
    Command(Command),
    CommandsClosed,
    Profile(Result<String, BoxError>),
    ProfileEnded,
    Panel(Change),
    NetworkChanged,
    NetworkEnded,
    BluetoothChanged,
    BluetoothEnded,
    DisplaysChanged,
    DisplaysEnded,
    Worker(WorkerResult),
}
```

5. Define `HubShown` and update `Daemon` fields (around line 231) and `Daemon::start` (around line 277):

```rust
#[derive(Clone, PartialEq, Eq)]
struct HubShown {
    rows: Vec<String>,
    displays: Vec<String>,
    items: Items,
    launch_at_login: bool,
}
```

In `struct Daemon`:
- change `hub_shown: Option<(Vec<String>, Items, bool)>,` to `hub_shown: Option<HubShown>,`
- add `displays: Vec<Display>,`
- add `displays_failing: bool,`

In `Daemon::start`:
- initialize `displays: Vec::new(),` and `displays_failing: false,`.

6. In `Daemon::run`, take `session: Option<&zbus::Connection>`, start `DisplayWatch`, run initial `read_displays`, race `display_watch` into `events`, and handle `Wake::DisplaysChanged` / `Wake::DisplaysEnded`:

```rust
    async fn run(
        &mut self,
        commands: Receiver<Command>,
        system: Option<&zbus::Connection>,
        session: Option<&zbus::Connection>,
    ) -> Result<(), BoxError> {
        // ... existing profiles and nm setup ...

        let mut display_watch = match session {
            Some(connection) => match bounded(
                "display watch",
                SETUP_TIMEOUT,
                DisplayWatch::start(connection),
            )
            .await
            {
                Ok(Ok(watch)) => Some(watch),
                Ok(Err(error)) => {
                    eprintln!("statsbard: watching displays failed: {error}");
                    None
                }
                Err(error) => {
                    eprintln!("statsbard: {error}");
                    None
                }
            },
            None => None,
        };
        if display_watch.is_some() {
            self.read_displays(display_watch.as_ref(), session).await;
        }
```

Inside the main `loop`, add `disp_watch` alongside `bt_watch`:

```rust
            let disp_watch = async {
                let Some(watch) = display_watch.as_mut() else {
                    return future::pending().await;
                };
                match watch.next_change().await {
                    Some(()) => Wake::DisplaysChanged,
                    None => Wake::DisplaysEnded,
                }
            };
```

Include `disp_watch` in `events`:

```rust
            let events = future::or(
                command,
                future::or(
                    profile,
                    future::or(
                        panel,
                        future::or(
                            net_watch,
                            future::or(bt_watch, future::or(disp_watch, worker_done)),
                        ),
                    ),
                ),
            );
```

Handle the two new `Wake` arms:

```rust
                Wake::DisplaysChanged => {
                    self.read_displays(display_watch.as_ref(), session).await;
                }
                Wake::DisplaysEnded => {
                    eprintln!("statsbard: display updates ended");
                    display_watch = None;
                    self.displays.clear();
                }
```

7. Add `Daemon::read_displays` (beside `read_bluetooth`):

```rust
    /// Reads active displays from Mutter and their EDID diagonals. Logs once per outage and
    /// clears stale rows on failure so the Hub hides the section until Mutter returns.
    async fn read_displays(
        &mut self,
        watch: Option<&DisplayWatch>,
        session: Option<&zbus::Connection>,
    ) {
        match (watch, session) {
            (Some(watch), Some(connection)) => {
                match watch.read(connection, &self.files.root).await {
                    Ok(displays) => {
                        self.displays = displays;
                        self.displays_failing = false;
                    }
                    Err(error) => {
                        self.displays.clear();
                        if !std::mem::replace(&mut self.displays_failing, true) {
                            eprintln!("statsbard: reading displays failed: {error}");
                        }
                    }
                }
            }
            _ => {
                self.displays.clear();
            }
        }
    }
```

8. Update `Daemon::refresh_hub` (lines 864-884):

```rust
    async fn refresh_hub(&mut self) {
        let shown = HubShown {
            rows: summary::hub_rows(&self.app.overview()),
            displays: summary::display_rows(&self.displays),
            items: self.app.config.items.clone(),
            launch_at_login: self.app.launch_at_login,
        };
        if self.hub_shown.as_ref() == Some(&shown) {
            return;
        }
        let next = shown.clone();
        let delivered = update(&self.hub, "hub update", move |hub: &mut Hub| {
            hub.rows = next.rows;
            hub.displays = next.displays;
            hub.items = next.items;
            hub.launch_at_login = next.launch_at_login;
        })
        .await;
        // Only a delivered update counts as shown, so a timed-out one is retried next pass.
        if delivered {
            self.hub_shown = Some(shown);
        }
    }
```

- [x] **Step 5.4: Run full daemon tests, fmt, and clippy — expect PASS**

Run:
```bash
cargo test -p statsbard --test daemon_ipc
cargo test --workspace
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```
Expected: all `daemon_ipc` tests (both new display tests and all existing CPU/Memory/GPU/Bluetooth tests) pass, full workspace tests pass, fmt and clippy clean.

- [x] **Step 5.5: Commit checkpoint**

Ready to commit: `crates/daemon/src/run.rs crates/daemon/tests/daemon_ipc.rs` — `"feat(daemon): wire session-bus DisplayWatch into main loop and Hub"`

---

### Task 6: Verification, Live E2E Check, and Docs

**Type:** docs
**Test level:** e2e
**Files:**
- Create: `docs/spikes/2026-12-08-07b-displays-e2e.md`
- Modify: `docs/plans/2026-11-16-rust-statsbar-roadmap.md:388-435`

**Interfaces:**
- Consumes: the built `statsbard` binary and live GNOME Shell 50.1 session bus (`org.gnome.Mutter.DisplayConfig`) + `/sys/class/drm/card1-eDP-1/edid`.
- Produces: live E2E evidence doc (`docs/spikes/2026-12-08-07b-displays-e2e.md`) and updated roadmap (`docs/plans/2026-11-16-rust-statsbar-roadmap.md`).

RED: n/a — no executable behavior, checked by `./scripts/check.sh`, release build/dependency audit, and live E2E evidence against real Mutter and DRM sysfs.

- [x] **Step 6.1: Run full verification suite and release dependency audit**

Run:
```bash
./scripts/check.sh
cargo build --release --workspace
cargo tree -p statsbard
```
Expected:
- `./scripts/check.sh` exits 0 (fmt, clippy, all workspace Rust tests including `core/tests/display.rs`, `readers/tests/display.rs`, `daemon/tests/display.rs`, `daemon/tests/daemon_ipc.rs`, `check-core-purity.sh`, extension tests).
- `cargo tree -p statsbard` shows zero `gtk4`, `gdk4`, `libadwaita`, or `tokio` crates and no newly added dependencies.
- Note CI parity: `.github/workflows/ci.yml` installs `dbus-daemon` and runs `./scripts/check.sh`, so all new unit and private-bus integration tests run in CI.

- [x] **Step 6.2: Run live end-to-end check against real Mutter `DisplayConfig` and `/sys/class/drm/card1-eDP-1/edid`** — noted: desktop screen was locked (`ubuntu-appindicators` `INACTIVE`), so live SNI registration used a temporary stand-in `org.kde.StatusNotifierWatcher` while querying the real `org.gnome.Mutter.DisplayConfig` and `/sys/class/drm/card1-eDP-1/edid`

Start the release `statsbard` against the live GNOME session bus in an isolated temporary `XDG_CONFIG_HOME` / `XDG_RUNTIME_DIR` (with all metric items hidden or default, and ensure no other `statsbard` is running first), then inspect:
1. Live Mutter state (`gdbus call --session --dest org.gnome.Mutter.DisplayConfig --object-path /org/gnome/Mutter/DisplayConfig --method org.gnome.Mutter.DisplayConfig.GetCurrentState`) and `/sys/class/drm/card1-eDP-1/edid` (128 bytes, `309 × 173 mm` → `13.9″`).
2. Hub `com.canonical.dbusmenu` `GetGroupProperties` on the registered `statsbar-hub` item over the live session bus: confirm `Built-in display — 1920 × 1080 · 60 Hz · 125 % · 13.9″` appears in its own section between the metric overview rows and `Show CPU`.
3. Thread list (`ps -T -p <pid> -o comm=`) and memory (`grep Pss /proc/<pid>/smaps_rollup`): confirm 4 named threads (`async-io`, `statsbar-worker`, `statsbard` ×2, plus at most `blocking-*`), zero extra threads, and record idle PSS.
4. No-polling check: with all metric items hidden and no panel connected, read `/proc/<pid>/io` `syscr` 5 seconds apart and confirm zero display-driven reads while idle.
5. Stderr log: confirm empty stderr during normal GNOME operation.
6. Stop `statsbard` cleanly and remove the temporary directory.
7. Report any step not exercised live on host (e.g. physical HDMI/DP external monitor hotplug if none is attached) explicitly as verified by `tests/display.rs` and `tests/daemon_ipc.rs`.

- [x] **Step 6.3: Write `docs/spikes/2026-12-08-07b-displays-e2e.md` and update `docs/plans/2026-11-16-rust-statsbar-roadmap.md`**

- Create `docs/spikes/2026-12-08-07b-displays-e2e.md` recording the exact commands, live Hub menu rows, Mutter/EDID figures, thread list, idle PSS, no-polling `syscr` numbers, stderr check, and any unverified live steps.
- Update `docs/plans/2026-11-16-rust-statsbar-roadmap.md`:
  - mark Plan 07a as `*(done, #15: ...)*`;
  - update Plan 07b with the plan link (`docs/plans/2026-12-08-rust-statsbar-07b-displays.md`), confirmed decisions (2026-12-08), and recorded E2E evidence link;
  - move `*(next)*` to Plan 08 — Temperature alerts.

- [x] **Step 6.4: Final gate**

1. Read the full `git diff` (and untracked files): confirm nothing unrelated, no debug output, no TODOs, no commented-out code, no secrets.
2. Re-run `./scripts/check.sh` after the doc edits; quote exact command and results.
3. Run the self-review checklist (requirements, edge cases, concurrency, error paths, performance, security, robustness, naming/APIs, tests, design).
4. Run `code-review-strict` on the branch and address or report every finding.

- [x] **Step 6.5: Commit checkpoint**

Ready to commit: `docs/spikes/2026-12-08-07b-displays-e2e.md docs/plans/2026-11-16-rust-statsbar-roadmap.md docs/plans/2026-12-08-rust-statsbar-07b-displays.md` — `"docs: record Plan 07b displays E2E evidence and update roadmap"`
