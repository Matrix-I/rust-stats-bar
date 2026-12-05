# Plan 06 — GPU Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: subagent-driven-strict or executing-plans-strict. Tasks are `### Task N: <name>`; steps use `- [ ]`.

**Goal:** Add Intel `i915` GPU monitoring end-to-end: a `/proc/<pid>/fdinfo` reader with a 30-second PID cache and `drm-client-id` deduplication, DRM sysfs frequency and `/usr/share/misc/pci.ids` model lookup, a `statsbar-gpu` tray item with summary menu and hub row, IPC v3 `Page::Gpu` / `Event::Gpu(GpuPage)`, a GTK4/libadwaita GPU panel page with three engine utilisation rings (`Render`, `Video`, `Copy`) and a 60-sample render history chart, and GNOME Shell single-click extension support.

**Architecture:** Extends the existing four-crate workspace and GNOME Shell extension with zero new dependencies and zero new daemon threads: `crates/core` gains pure `gpu` parsers/math, `ReaderId::Gpu`, and IPC v3 (`Page::Gpu`, `Event::Gpu(GpuPage)`); `crates/readers` gains `GpuReader` (DRM sysfs + one-shot `pci.ids` lookup + `/proc/<pid>/fdinfo` with 30 s PID cache); `crates/daemon` wires `ReaderId::Gpu` and `Page::Gpu` through config, `App`, tray, summary, `Pages`, `launch`, and `run`; `crates/panel` adds `GpuHistory` (`UsageHistory::new(60)`), `GpuView`, `HistoryChartWidget`, and `GpuWidgets`; `extension` adds `'statsbar-gpu'` to `PAGE_ITEM_IDS`.

**Tech Stack:** Rust (edition 2024; workspace MSRV 1.85, daemon MSRV 1.87, panel MSRV 1.92) · `serde` 1.0.229 · `serde_json` 1.0.154 · `toml` 1.2.1 · `gtk4` 0.11.5 + `libadwaita` 0.9.2 · GJS (`extension/tests/clicks.test.js`). No new dependencies.

**Branch:** `feature/gpu`

**Plan review:** Approved, round 2; rejected: none

---

## Confirmed Requirements

1. GPU tray item `XAyatanaLabel` and Hub overview row display `max(render, video, copy)` percentage (`0–100%`). *(user, 2026-12-05 — option 1A)*
2. GPU panel page's 60-sample history chart plots a single `render` utilisation series (`0–100%`) using `statsbar_core::history::UsageHistory`. *(user, 2026-12-05 — option 2A)*
3. Single plan covering `core`, `readers`, `daemon` (IPC v3), `panel`, and GNOME Shell `extension` in one branch (`feature/gpu`). *(user, 2026-12-05 — option 3A)*
4. Hardware target: Intel UHD 620 (`i915`, PCI `8086:3ea0`, verified at `/sys/class/drm/card1`, `/usr/share/misc/pci.ids` present on host); no AMD/NVIDIA code; no root-only GPU power draw. *(roadmap Confirmed Requirement 5 & Feature Map)*
5. Three utilisation rings are `Render`, `Video`, and `Copy` (`drm-engine-render`, `drm-engine-video`, `drm-engine-copy`, deduplicated per `drm-client-id`); UI states `"Your processes only"`; driver-mapped memory sums `drm-total-system0` per unique `drm-client-id`; PIDs with a DRM fd are cached and rescanned every 30 s; nothing is read while the GPU tray item is hidden and the GPU panel page is closed. *(roadmap Risks & Feature Map)*

## Decision Log

- GPU tray metric (`max(render, video, copy)`), 60-sample history chart series (`render` via `UsageHistory`), and single-plan scope (`feature/gpu`) → not posted: no external issue tracker for this repo; recorded in this plan and reflected in the roadmap update (Task 8) and PR description.

## Scope Map

**Invariant:** GPU fdinfo scanning, DRM sysfs frequency reads, and PID caching run strictly while the GPU tray item is visible or `Page::Gpu` is watched; when both are inactive `GpuReader` is dropped (closing its open sysfs handle and clearing its PID cache), duplicate fds sharing a `drm-client-id` are counted once, exited/new/backwards engine counters never produce spikes or negative percentages, and the UI labels fdinfo metrics as `"Your processes only"`.

| Path / Component | Status | Reason |
|---|---|---|
| `crates/core/src/gpu.rs` (`FdInfoClient`, `EngineUsage`, `parse_fdinfo`, `EngineUsage::between`, `total_memory_bytes`, `parse_pci_id_hex`, `lookup_pci_device`, `format_pci_fallback`) | in (Task 1) | Pure parsers, deduplication, and utilisation math |
| `crates/readers/src/gpu.rs` (`GpuReader`, `GpuSample`, DRM `cardN` discovery, `gt_*_freq_mhz`, `pci.ids` lookup, 30 s PID cache) | in (Task 2) | Real procfs/sysfs reader respecting monotonic timestamps and zero-open-file drop |
| `crates/core/src/schedule.rs` (`ReaderId::Gpu`) | in (Task 3) | Schedules GPU polling on the shared single timer |
| `crates/daemon/src/config.rs` (`Items::gpu`, `update_text`) | in (Task 3) | Show/hide persistence for GPU item (`default = true`) |
| `crates/daemon/src/app.rs` (`READERS`, `slot`, `App::record_gpu`, `gpu()`, `overview()`, `rows()`, `forget`) | in (Task 3) | Tracks previous fdinfo snapshot, latest `GpuStatus`, tray label, and clean reset on hide/close |
| `crates/daemon/src/summary.rs` (`gpu_rows`, `Overview::gpu`, `hub_rows`) | in (Task 3) | Tray menu rows and Hub overview row |
| `crates/daemon/src/tray.rs` (`metric_icon`, `label_guide`, `GPU_MENU_ROWS`, `name`, `statsbar-gpu`) | in (Task 3) | GPU tray item with `video-display-symbolic` icon and `XAyatanaLabel` |
| `crates/core/src/ipc.rs` (`PROTOCOL_VERSION = 3`, `Page::Gpu`, `Event::Gpu(GpuPage)`, `GpuPage`) | in (Task 4) | IPC v3 wire format for GPU page |
| `crates/daemon/src/{app,launch,pages,run}.rs` (`PAGES`, `readers_of`, `pages_for_reader`, `menu_page_of`, `Pages::gpu`, `Readers::gpu`, `Daemon::sample`, `Daemon::publish`) | in (Task 4) | End-to-end daemon polling, `Page::Gpu` snapshots, Refresh rescan, and `Readers::close(ReaderId::Gpu)` |
| `crates/panel/src/{cli,view}.rs` (`--page gpu`, `GpuHistory`, `GpuView`, `gpu_view`) | in (Task 5) | CLI arg parsing and GTK-free GPU view model with 60-sample `UsageHistory` |
| `crates/panel/src/{widgets,window}.rs` (`HistoryChartWidget`, `GpuWidgets`, `ViewStack` GPU tab, `Event::Gpu`, `clear_history` on disconnect) | in (Task 6) | GTK4/libadwaita GPU page with 3 rings, 60-sample chart, and details |
| `extension/statsbar@matrixi.github.io/clicks.js` (`PAGE_ITEM_IDS` += `'statsbar-gpu'`) | in (Task 7) | Single left click on GPU tray item opens `Page::Gpu` |
| `docs/plans/2026-11-16-rust-statsbar-roadmap.md` & `docs/spikes/2026-12-05-06-gpu-e2e.md` | in (Task 8) | Record Plan 05b & Plan 06 completion and live E2E evidence |
| `drm-engine-video-enhance` engine counter | out (roadmap Feature Map) | Roadmap fixes the three rings to `render`, `video`, `copy` |
| Root-only GPU power draw / RAPL / AMD / NVIDIA | out (roadmap Confirmed Requirement 5 & Feature Map) | Explicitly excluded for v1 on this Intel UHD 620 host |
| Per-process GPU process table | out (follow-up: not in roadmap Plan 06; outside requested scope) | Roadmap Plan 06 specifies three rings, 60-sample history chart, model, frequency, and driver-mapped memory |

## Impact Map

| Changed Shared Symbol | Caller / Consumer | Before / After | Status |
|---|---|---|---|
| `statsbar_core::schedule::ReaderId` (adds `Gpu`) | `crates/daemon/src/{config,app,tray,run}.rs`, `crates/daemon/tests/{app,app_pages,config,summary,tray}.rs` | Exhaustive matches updated; `READERS` grows from 5 to 6; `App.readers`/`failing`/`Daemon.items` grow from 5 to 6 | intended (Tasks 3 & 4, unit & tray tests) |
| `crates/daemon/src/config.rs` `Items` (adds `pub gpu: bool`, default `true`) | `crates/daemon/src/{config,app,summary}.rs`, `crates/daemon/tests/{config,app,summary,tray,daemon_ipc}.rs` | Old `config.toml` without `gpu` parses with `gpu = true`; `update_text` writes `gpu`; `daemon_ipc.rs` hidden-item configs add `gpu = false` so tests don't spawn a GPU item | intended (Tasks 3 & 4, `tests/config.rs` + `daemon_ipc.rs`) |
| `crates/daemon/src/summary.rs` `Overview` (adds `pub gpu: Entry<&'a EngineUsage>`) | `crates/daemon/src/{app,summary}.rs`, `crates/daemon/tests/summary.rs` | `Overview::waiting` and `hub_rows` include GPU entry | intended (Task 3, `tests/summary.rs`) |
| `statsbar_core::ipc::PROTOCOL_VERSION` (`2` → `3`) | `crates/daemon/src/ipc.rs`, `crates/panel/src/link.rs`, `crates/daemon/tests/{protocol,ipc,ipc_accept_failure,daemon_ipc}.rs`, `crates/panel/tests/link.rs` | Handshake requires version `3` instead of `2`; v2 clients rejected with `ErrorReason::VersionMismatch` | intended (Task 4, all 5 test files updated) |
| `statsbar_core::ipc::Page` (adds `Gpu`) & `Event` (adds `Gpu(GpuPage)`) | `crates/daemon/src/{app,launch,pages,run}.rs`, `crates/daemon/tests/{protocol,app_pages,tray,pages,daemon_ipc}.rs`, `crates/panel/src/{cli,window}.rs`, `crates/panel/tests/cli.rs` | `PAGES` grows from 4 to 5; `Daemon.published` grows from 4 to 5; `panel/window.rs` handles `Page::Gpu` and `Event::Gpu` (stub in Task 4, full widget in Task 6) | intended (Tasks 4, 5 & 6, protocol/CLI/view/daemon_ipc tests) |
| `extension/statsbar@matrixi.github.io/clicks.js` `PAGE_ITEM_IDS` | `extension/statsbar@matrixi.github.io/clicks.js`, `extension/tests/clicks.test.js` | Adds `'statsbar-gpu'` to the set of primary-click-to-open indicator IDs | intended (Task 7, `extension/tests/clicks.test.js`) |
| `crates/core/src/history.rs` `UsageHistory` | `crates/panel/src/view.rs` (new consumer) | Unchanged API; `GpuHistory` wraps `UsageHistory::new(60)` | unchanged (existing pure API) |

## Existing Data & States

- **Existing `~/.config/statsbar/config.toml` without `gpu` key:** `Items` uses `#[serde(default)]`, so `gpu` defaults to `true`; `update_text` writes `gpu` alongside existing `[items]` keys while preserving `[network]` and unknown tables (Task 3, `crates/daemon/tests/config.rs`).
- **Two or more fds in one process (or across processes) sharing the same `drm-client-id`:** Deduplicated by `client_id` in both `GpuReader` and `EngineUsage::between` / `total_memory_bytes`, so engine nanoseconds and `drm-total-system0` bytes are counted once (Tasks 1 & 2, `crates/core/tests/gpu.rs` + `crates/readers/tests/gpu.rs`).
- **Process with DRM fd exits between samples:** Absent from current sample; `GpuReader` drops the dead PID from `cached_pids`; `EngineUsage::between` treats the exited client as contributing 0 without affecting surviving clients (Tasks 1 & 2).
- **New DRM client appears between samples (or after 30 s rescan):** Absent from previous sample; `EngineUsage::between` contributes 0 for that interval and establishes its baseline for the next tick (no lifetime-counter spike) (Task 1).
- **Engine counter goes backwards (e.g., driver reset or client-id reuse):** `saturating_sub` yields 0 delta instead of underflow or panic (Task 1).
- **No own processes hold a DRM fd (headless or idle session):** `GpuReader::read` succeeds with empty `clients`, reporting 0% utilisation after the second sample and `0 bytes` mapped memory (Tasks 1 & 2).
- **Missing `/sys/class/drm/card*` or unreadable `gt_act_freq_mhz` or missing `/usr/share/misc/pci.ids`:** `model` falls back to `"8086:3ea0"` when `vendor`/`device` exist or `None` when DRM sysfs is absent; frequencies are `None`; fdinfo reading still works (Task 2).
- **Old `statsbar-panel` (protocol v2) connecting to new `statsbard` (protocol v3):** Rejected during handshake with `ErrorReason::VersionMismatch` (Task 4, `crates/daemon/tests/protocol.rs` + `crates/daemon/tests/ipc.rs`).
- **Hidden GPU tray item while `Page::Gpu` opens and closes:** Opening `Page::Gpu` opens `GpuReader` and polls at 1 s; closing `Page::Gpu` drops `GpuReader` (closing its sysfs handle and clearing `cached_pids`) and drops cached GPU state (Task 4, `crates/daemon/tests/app_pages.rs` + `daemon_ipc.rs`).
- **Daemon disconnects while panel is on `Page::Gpu`:** `Panel::fail` clears `GpuHistory` so reconnecting starts a fresh chart without a stale gap (Task 6).

## Global Constraints

- Follow global user rules and [2026-11-16-rust-statsbar-roadmap.md](2026-11-16-rust-statsbar-roadmap.md) Global Constraints.
- **Core purity (`scripts/check-core-purity.sh`):** `crates/core` does no I/O, reads no clock, spawns nothing, has no `unsafe`, no `build.rs`, no `std::fs`/`std::net`/`std::io`/`SystemTime`/`Instant::now`, and depends only on `serde`.
- **Daemon thread & runtime invariant:** `statsbard` never links GTK, never starts a tokio runtime, and adds zero new threads in Plan 06 (`statsbard` ×2, `async-io`, `blocking-1`, `statsbar-worker`).
- **No host clock in logic or tests:** `GpuReader::read(now_nanos: u64)` takes monotonic nanoseconds from the caller; tests pass deterministic synthetic timestamps.
- **Lints & MSRV:** workspace `unsafe_code = "forbid"`, `clippy::all = "deny"`, `crates/core` MSRV `1.85`, `crates/daemon` MSRV `1.87`, `crates/panel` MSRV `1.92`.
- **Verification command:** `./scripts/check.sh` (runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `./scripts/check-core-purity.sh`, `./scripts/check-extension.sh`, `./scripts/test-install-extension.sh`).
- **Commit policy:** Commit and push only when asked; tasks end with `Ready to commit: <files> — "<message>"`, never `git commit`.

## Technical Defaults

- **Protocol version bump (`2` → `3`):** `crates/core/src/ipc.rs:5` requires a new `PROTOCOL_VERSION` whenever `Page` or `Event` variants are added.
- **Tray & tab icon (`video-display-symbolic`):** Verified present in `/usr/share/icons/Yaru/scalable/devices/video-display-symbolic.svg` on this host; matches Yaru symbolic conventions of the other 5 items.
- **PID rescan cadence (`30_000_000_000` ns = 30 s):** Matches roadmap Risks line 121; `Refresh` forces an immediate rescan on the next read.
- **Card discovery:** Scan `<root>/sys/class/drm` for `card<digits>` entries (skipping connector symlinks like `card1-eDP-1`), preferring the card whose `device/uevent` contains `DRIVER=i915` (verified at `/sys/class/drm/card1` on this host) and falling back to the first `card<digits>`.
- **One-shot `pci.ids` streaming lookup:** `/usr/share/misc/pci.ids` is ~1.58 MB; stream line-by-line once when `GpuReader` opens, cache `model: Option<String>`, never re-read on ticks.
- **60-sample history ownership:** Keep `GpuHistory` (`UsageHistory::new(60)`) in `crates/panel` (mirroring `ThroughputHistory` in Plan 05b), cleared on disconnect in `Panel::fail`, so the daemon holds zero history memory while the panel is closed.
- **Utilisation ring tone thresholds:** Uniform across all three engines — `< 70%` → `Tone::User`, `70%..90%` → `Tone::Warning`, `≥ 90%` → `Tone::Bad`, matching Memory/CPU HIG tones.
- **Menu reserved rows (`GPU_MENU_ROWS = 5`):** `Render`, `Video`, `Copy`, `Frequency` (when available), and `Memory` (always shown), keeping menu IDs stable across updates.

## Risks & Rollback

| Risk | Mitigation | Revert |
|---|---|---|
| Scanning `/proc/<pid>/fdinfo` across all processes can be costly on busy desktops | Cache only PIDs that hold a DRM fd and rescan all PIDs at most once every 30 s; skip unreadable foreign-user `fdinfo` dirs immediately; drop reader when item hidden and page closed | Hide GPU item in Hub or revert branch `feature/gpu` |
| `/sys/class/drm/card0` does not exist on this host (i915 is `card1`) | Discover `card<digits>` dynamically and prefer `DRIVER=i915`, tested against a `card1` fixture tree | Automatic discovery |
| Protocol bump `2` → `3` rejects an older running `statsbar-panel` | Handshake returns `ErrorReason::VersionMismatch` with a clear restart message | Revert branch `feature/gpu` |
| Adding 5th tab (`GPU`) to `adw::ViewSwitcher` in `WIDTH = 360` window | `ViewSwitcherPolicy::Narrow` uses compact icon-over-label tabs; verify legibility in Task 8 live E2E run | Widen `WIDTH` in `window.rs` if cramped |
| `glmark2` is not installed on this host (only `ffmpeg` verified) | Task 8 E2E uses `ffmpeg` / desktop video playback (or `glmark2` if installed) to drive Intel UHD 620 render/video engines and records exact observations | Document tool used in E2E spike note |
| New `[items] gpu` key in `~/.config/statsbar/config.toml` | Additive optional key (`#[serde(default)]`), backward compatible with older files | Delete `gpu` line from `config.toml` |

---

### Task 1: Core — GPU fdinfo parser, PCI ID lookup, and engine usage math

**Type:** feature  
**Test level:** unit (`cargo test -p statsbar-core --test gpu`)  
**Files:**
- Create `crates/core/src/gpu.rs`
- Modify `crates/core/src/lib.rs` (lines 7–21, add `pub mod gpu;`)
- Create `crates/core/tests/gpu.rs`

**Interfaces:**
- Consumes: `serde::{Deserialize, Serialize}` (existing `crates/core` dependency)
- Produces:
  - `statsbar_core::gpu::FdInfoClient { pub client_id: u64, pub render_ns: u64, pub video_ns: u64, pub copy_ns: u64, pub memory_bytes: u64 }`
  - `statsbar_core::gpu::EngineUsage { pub render_percent: f64, pub video_percent: f64, pub copy_percent: f64 }`
  - `EngineUsage::between(previous: &[FdInfoClient], current: &[FdInfoClient], elapsed_nanos: u64) -> Option<EngineUsage>`
  - `EngineUsage::max_percent(&self) -> f64`
  - `statsbar_core::gpu::total_memory_bytes(clients: &[FdInfoClient]) -> u64`
  - `statsbar_core::gpu::parse_fdinfo(text: &str) -> Option<FdInfoClient>`
  - `statsbar_core::gpu::parse_pci_id_hex(text: &str) -> Option<u16>`
  - `statsbar_core::gpu::lookup_pci_device(pci_ids: &str, vendor_id: u16, device_id: u16) -> Option<String>`
  - `statsbar_core::gpu::format_pci_fallback(vendor_id: u16, device_id: u16) -> String`

- [x] **Step 1.1: Write failing unit tests in `crates/core/tests/gpu.rs`**

Create `crates/core/tests/gpu.rs`:

```rust
use statsbar_core::gpu::{
    EngineUsage, FdInfoClient, format_pci_fallback, lookup_pci_device, parse_fdinfo,
    parse_pci_id_hex, total_memory_bytes,
};

const I915_FDINFO: &str = "\
pos:\t0
flags:\t02100002
mnt_id:\t7434
ino:\t832
drm-driver:\ti915
drm-client-id:\t36817
drm-pdev:\t0000:00:02.0
drm-total-system0:\t136704 KiB
drm-shared-system0:\t54 MiB
drm-active-system0:\t0
drm-resident-system0:\t78280 KiB
drm-purgeable-system0:\t22804 KiB
drm-engine-render:\t7415361432 ns
drm-engine-copy:\t120000 ns
drm-engine-video:\t5000000 ns
drm-engine-video-enhance:\t999999 ns
";

#[test]
fn parses_i915_fdinfo_and_ignores_video_enhance() {
    let client = parse_fdinfo(I915_FDINFO).expect("valid i915 fdinfo");
    assert_eq!(
        client,
        FdInfoClient {
            client_id: 36817,
            render_ns: 7_415_361_432,
            video_ns: 5_000_000,
            copy_ns: 120_000,
            memory_bytes: 136_704 * 1024,
        }
    );
}

#[test]
fn parses_memory_units_bytes_kib_mib_gib_and_zero() {
    let mib = "drm-driver:\ti915\ndrm-client-id:\t1\ndrm-total-system0:\t54 MiB\n";
    assert_eq!(parse_fdinfo(mib).unwrap().memory_bytes, 54 * 1024 * 1024);

    let gib = "drm-driver:\ti915\ndrm-client-id:\t2\ndrm-total-system0:\t2 GiB\n";
    assert_eq!(
        parse_fdinfo(gib).unwrap().memory_bytes,
        2 * 1024 * 1024 * 1024
    );

    let raw = "drm-driver:\ti915\ndrm-client-id:\t3\ndrm-total-system0:\t4096\n";
    assert_eq!(parse_fdinfo(raw).unwrap().memory_bytes, 4096);

    let zero = "drm-driver:\ti915\ndrm-client-id:\t4\ndrm-total-system0:\t0\n";
    assert_eq!(parse_fdinfo(zero).unwrap().memory_bytes, 0);
}

#[test]
fn non_drm_fdinfo_returns_none() {
    let regular = "pos:\t0\nflags:\t0100002\nmnt_id:\t24\nino:\t1024\n";
    assert_eq!(parse_fdinfo(regular), None);
    let missing_id = "drm-driver:\ti915\ndrm-engine-render:\t100 ns\n";
    assert_eq!(parse_fdinfo(missing_id), None);
}

#[test]
fn two_fds_sharing_one_client_id_are_counted_once() {
    let prev = [
        FdInfoClient {
            client_id: 42,
            render_ns: 1_000_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 100 * 1024,
        },
        FdInfoClient {
            client_id: 42,
            render_ns: 1_000_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 100 * 1024,
        },
    ];
    let curr = [
        FdInfoClient {
            client_id: 42,
            render_ns: 1_250_000_000,
            video_ns: 100_000_000,
            copy_ns: 50_000_000,
            memory_bytes: 100 * 1024,
        },
        FdInfoClient {
            client_id: 42,
            render_ns: 1_250_000_000,
            video_ns: 100_000_000,
            copy_ns: 50_000_000,
            memory_bytes: 100 * 1024,
        },
    ];
    let usage = EngineUsage::between(&prev, &curr, 1_000_000_000).expect("usage");
    assert!((usage.render_percent - 25.0).abs() < 1e-6);
    assert!((usage.video_percent - 10.0).abs() < 1e-6);
    assert!((usage.copy_percent - 5.0).abs() < 1e-6);
    assert!((usage.max_percent() - 25.0).abs() < 1e-6);
    assert_eq!(total_memory_bytes(&curr), 100 * 1024);
}

#[test]
fn exited_client_and_new_client_do_not_distort_usage() {
    let prev = [
        FdInfoClient {
            client_id: 1,
            render_ns: 500_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 1024,
        },
        FdInfoClient {
            client_id: 2,
            render_ns: 9_000_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 2048,
        },
    ];
    let curr = [
        FdInfoClient {
            client_id: 1,
            render_ns: 700_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 1024,
        },
        // Client 2 exited; client 3 appeared with large accumulated runtime.
        FdInfoClient {
            client_id: 3,
            render_ns: 8_000_000_000,
            video_ns: 4_000_000_000,
            copy_ns: 0,
            memory_bytes: 4096,
        },
    ];
    let usage = EngineUsage::between(&prev, &curr, 1_000_000_000).expect("usage");
    assert!((usage.render_percent - 20.0).abs() < 1e-6);
    assert!((usage.video_percent - 0.0).abs() < 1e-6);
    assert!((usage.copy_percent - 0.0).abs() < 1e-6);
    assert_eq!(total_memory_bytes(&curr), 5120);
}

#[test]
fn engine_counter_going_backwards_contributes_zero() {
    let prev = [FdInfoClient {
        client_id: 7,
        render_ns: 5_000_000_000,
        video_ns: 3_000_000_000,
        copy_ns: 1_000_000_000,
        memory_bytes: 0,
    }];
    let curr = [FdInfoClient {
        client_id: 7,
        render_ns: 2_000_000_000,
        video_ns: 3_500_000_000,
        copy_ns: 0,
        memory_bytes: 0,
    }];
    let usage = EngineUsage::between(&prev, &curr, 1_000_000_000).expect("usage");
    assert!((usage.render_percent - 0.0).abs() < 1e-6);
    assert!((usage.video_percent - 50.0).abs() < 1e-6);
    assert!((usage.copy_percent - 0.0).abs() < 1e-6);
    assert!((usage.max_percent() - 50.0).abs() < 1e-6);
}

#[test]
fn zero_elapsed_returns_none_and_high_delta_clamps_to_100() {
    let prev = [FdInfoClient {
        client_id: 1,
        render_ns: 0,
        video_ns: 0,
        copy_ns: 0,
        memory_bytes: 0,
    }];
    let curr = [FdInfoClient {
        client_id: 1,
        render_ns: 2_500_000_000,
        video_ns: 0,
        copy_ns: 0,
        memory_bytes: 0,
    }];
    assert_eq!(EngineUsage::between(&prev, &curr, 0), None);
    let empty = EngineUsage::between(&[], &[], 1_000_000_000).expect("empty usage");
    assert_eq!(empty, EngineUsage::default());
    assert_eq!(total_memory_bytes(&[]), 0);
    let usage = EngineUsage::between(&prev, &curr, 1_000_000_000).expect("usage");
    assert!((usage.render_percent - 100.0).abs() < 1e-6);
}

#[test]
fn pci_id_hex_and_lookup() {
    assert_eq!(parse_pci_id_hex("0x8086\n"), Some(0x8086));
    assert_eq!(parse_pci_id_hex("3ea0"), Some(0x3ea0));
    assert_eq!(parse_pci_id_hex("not-hex"), None);
    assert_eq!(format_pci_fallback(0x8086, 0x3ea0), "8086:3ea0");

    let table = "\
# comment
10de  NVIDIA Corporation
\t3ea0  Wrong Vendor Device
8086  Intel Corporation
\t3ea0  WhiskeyLake-U GT2 [UHD Graphics 620]
\t\t1028 08b8  Dell Latitude
8087  Other Vendor
\t9999  Something Else
";
    assert_eq!(
        lookup_pci_device(table, 0x8086, 0x3ea0).as_deref(),
        Some("WhiskeyLake-U GT2 [UHD Graphics 620]")
    );
    assert_eq!(lookup_pci_device(table, 0x8086, 0x9999), None);
    assert_eq!(lookup_pci_device(table, 0x1002, 0x3ea0), None);
}
```

- [x] **Step 1.2: Run test to verify RED**

Run: `cargo test -p statsbar-core --test gpu`  
Expected: FAIL — compile error (`unresolved import statsbar_core::gpu`).

- [x] **Step 1.3: Implement `crates/core/src/gpu.rs` and export it in `crates/core/src/lib.rs`**

Add `pub mod gpu;` to `crates/core/src/lib.rs` (in alphabetical order between `format` and `history`).

Create `crates/core/src/gpu.rs`:

```rust
//! Intel `i915` DRM fdinfo parsing, PCI device name lookup, and engine utilisation math.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// One DRM client parsed from `/proc/<pid>/fdinfo/<fd>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FdInfoClient {
    pub client_id: u64,
    pub render_ns: u64,
    pub video_ns: u64,
    pub copy_ns: u64,
    /// `drm-total-system0` in bytes.
    pub memory_bytes: u64,
}

/// GPU engine utilisation over one sampling interval, each clamped to `0.0..=100.0`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct EngineUsage {
    pub render_percent: f64,
    pub video_percent: f64,
    pub copy_percent: f64,
}

impl EngineUsage {
    /// Engine utilisation across all clients present in both `previous` and `current`.
    ///
    /// Duplicate entries sharing a `client_id` are counted once (keeping the first seen).
    /// Exited clients and newly appeared clients contribute 0 for the interval, and a counter
    /// that went backwards saturates at 0. Returns `None` when `elapsed_nanos == 0`.
    pub fn between(
        previous: &[FdInfoClient],
        current: &[FdInfoClient],
        elapsed_nanos: u64,
    ) -> Option<EngineUsage> {
        if elapsed_nanos == 0 {
            return None;
        }
        let prev = dedup(previous);
        let curr = dedup(current);
        let mut render_delta = 0u64;
        let mut video_delta = 0u64;
        let mut copy_delta = 0u64;

        for (id, cur) in &curr {
            let Some(old) = prev.get(id) else {
                continue;
            };
            render_delta = render_delta.saturating_add(cur.render_ns.saturating_sub(old.render_ns));
            video_delta = video_delta.saturating_add(cur.video_ns.saturating_sub(old.video_ns));
            copy_delta = copy_delta.saturating_add(cur.copy_ns.saturating_sub(old.copy_ns));
        }

        let elapsed = elapsed_nanos as f64;
        Some(EngineUsage {
            render_percent: (render_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
            video_percent: (video_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
            copy_percent: (copy_delta as f64 / elapsed * 100.0).clamp(0.0, 100.0),
        })
    }

    /// Peak utilisation across the three tracked engines.
    pub fn max_percent(&self) -> f64 {
        self.render_percent
            .max(self.video_percent)
            .max(self.copy_percent)
    }
}

/// Sum of `drm-total-system0` across unique `drm-client-id`s.
pub fn total_memory_bytes(clients: &[FdInfoClient]) -> u64 {
    dedup(clients)
        .values()
        .fold(0u64, |acc, client| acc.saturating_add(client.memory_bytes))
}

fn dedup(clients: &[FdInfoClient]) -> HashMap<u64, FdInfoClient> {
    let mut map = HashMap::with_capacity(clients.len());
    for &client in clients {
        map.entry(client.client_id).or_insert(client);
    }
    map
}

/// Parses one `/proc/<pid>/fdinfo/<fd>` file. Returns `None` if it is not a DRM descriptor.
pub fn parse_fdinfo(text: &str) -> Option<FdInfoClient> {
    let mut has_driver = false;
    let mut client_id = None;
    let mut render_ns = 0u64;
    let mut video_ns = 0u64;
    let mut copy_ns = 0u64;
    let mut memory_bytes = 0u64;

    for line in text.lines() {
        let Some((key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let value = raw_value.trim();
        match key.trim() {
            "drm-driver" => has_driver = !value.is_empty(),
            "drm-client-id" => client_id = value.parse::<u64>().ok(),
            "drm-engine-render" => {
                if let Some(ns) = parse_nanos(value) {
                    render_ns = ns;
                }
            }
            "drm-engine-video" => {
                if let Some(ns) = parse_nanos(value) {
                    video_ns = ns;
                }
            }
            "drm-engine-copy" => {
                if let Some(ns) = parse_nanos(value) {
                    copy_ns = ns;
                }
            }
            "drm-total-system0" => {
                if let Some(bytes) = parse_memory_bytes(value) {
                    memory_bytes = bytes;
                }
            }
            _ => {}
        }
    }

    if !has_driver {
        return None;
    }
    Some(FdInfoClient {
        client_id: client_id?,
        render_ns,
        video_ns,
        copy_ns,
        memory_bytes,
    })
}

fn parse_nanos(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number = parts.next()?.parse::<u64>().ok()?;
    match parts.next() {
        Some("ns") | None => Some(number),
        Some(_) => None,
    }
}

fn parse_memory_bytes(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    let number = parts.next()?.parse::<u64>().ok()?;
    let scale = match parts.next() {
        None | Some("B") => 1u64,
        Some("KiB") => 1024,
        Some("MiB") => 1024 * 1024,
        Some("GiB") => 1024 * 1024 * 1024,
        Some(_) => return None,
    };
    Some(number.saturating_mul(scale))
}

/// Parses a hex PCI vendor or device ID from sysfs (e.g. `0x8086`).
pub fn parse_pci_id_hex(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u16::from_str_radix(hex, 16).ok()
}

/// Looks up a PCI device name in the text of `/usr/share/misc/pci.ids`.
pub fn lookup_pci_device(pci_ids: &str, vendor_id: u16, device_id: u16) -> Option<String> {
    let mut in_vendor = false;
    for line in pci_ids.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with('\t') {
            if line.starts_with("C ") {
                return None;
            }
            let mut parts = line.split_whitespace();
            let Some(id_str) = parts.next() else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(vendor) = u16::from_str_radix(id_str, 16) {
                    if in_vendor {
                        return None;
                    }
                    in_vendor = vendor == vendor_id;
                }
            }
            continue;
        }
        if in_vendor && !line.starts_with("\t\t") {
            let rest = &line[1..];
            let Some((id_str, name)) = rest.split_once(' ') else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(device) = u16::from_str_radix(id_str, 16) {
                    if device == device_id {
                        let trimmed = name.trim();
                        if !trimmed.is_empty() {
                            return Some(trimmed.to_owned());
                        }
                    }
                }
            }
        }
    }
    None
}

/// Fallback model label when `/usr/share/misc/pci.ids` is missing or lacks the device.
pub fn format_pci_fallback(vendor_id: u16, device_id: u16) -> String {
    format!("{vendor_id:04x}:{device_id:04x}")
}
```

- [x] **Step 1.4: Run tests and purity check to verify GREEN**

Run: `cargo test -p statsbar-core --test gpu && ./scripts/check-core-purity.sh`  
Expected: PASS (all 7 tests pass, purity gate exits 0).

- [x] **Step 1.5: Commit checkpoint**

Ready to commit: `crates/core/src/gpu.rs`, `crates/core/src/lib.rs`, `crates/core/tests/gpu.rs` — `"feat(core): add GPU fdinfo parser, PCI ID lookup, and engine usage math"`

---

### Task 2: Readers — DRM sysfs, `pci.ids`, and `/proc/<pid>/fdinfo` reader with 30 s PID cache

**Type:** feature  
**Test level:** integration (`cargo test -p statsbar-readers --test gpu`, against fixture trees on disk)  
**Files:**
- Create `crates/readers/src/gpu.rs`
- Modify `crates/readers/src/lib.rs` (lines 10–20, add `pub mod gpu;`)
- Create `crates/readers/tests/gpu.rs`

**Interfaces:**
- Consumes: `statsbar_core::gpu::{FdInfoClient, format_pci_fallback, parse_fdinfo, parse_pci_id_hex}`, `crate::procfile::Reopening`
- Produces:
  - `statsbar_readers::gpu::RESCAN_INTERVAL_NANOS: u64` (`30_000_000_000`)
  - `statsbar_readers::gpu::GpuSample { pub model: Option<String>, pub clients: Vec<FdInfoClient>, pub frequency_mhz: Option<u32>, pub min_frequency_mhz: Option<u32>, pub max_frequency_mhz: Option<u32> }`
  - `statsbar_readers::gpu::GpuReader::open(root: &Path) -> io::Result<GpuReader>`
  - `statsbar_readers::gpu::GpuReader::read(&mut self, now_nanos: u64) -> io::Result<GpuSample>`
  - `statsbar_readers::gpu::GpuReader::force_rescan(&mut self)`
  - `statsbar_readers::gpu::GpuReader::cached_pids(&self) -> &[u32]`

- [x] **Step 2.1: Write failing integration tests in `crates/readers/tests/gpu.rs`**

Create `crates/readers/tests/gpu.rs`:

```rust
mod support;

use std::fs;
use std::path::Path;

use statsbar_readers::gpu::{GpuReader, RESCAN_INTERVAL_NANOS};
use support::Tree;

fn write_drm_card1(root: &Path) {
    let f = |rel: &str, text: &str| {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    // Non-i915 card0 and connector entry must be skipped in favour of i915 card1.
    f("sys/class/drm/card0/device/uevent", "DRIVER=simpledrm\n");
    f("sys/class/drm/card1-eDP-1/status", "connected\n");
    f("sys/class/drm/card1/gt_act_freq_mhz", "950\n");
    f("sys/class/drm/card1/gt_min_freq_mhz", "300\n");
    f("sys/class/drm/card1/gt_max_freq_mhz", "1100\n");
    f("sys/class/drm/card1/device/vendor", "0x8086\n");
    f("sys/class/drm/card1/device/device", "0x3ea0\n");
    f(
        "sys/class/drm/card1/device/uevent",
        "DRIVER=i915\nPCI_ID=8086:3EA0\n",
    );
    f(
        "usr/share/misc/pci.ids",
        "8086  Intel Corporation\n\t3ea0  WhiskeyLake-U GT2 [UHD Graphics 620]\n",
    );
}

fn write_fdinfo(root: &Path, pid: u32, fd: u32, client_id: u64, render_ns: u64, kib: u64) {
    let p = root.join(format!("proc/{pid}/fdinfo/{fd}"));
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        p,
        format!(
            "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t{client_id}\ndrm-total-system0:\t{kib} KiB\ndrm-engine-render:\t{render_ns} ns\ndrm-engine-video:\t0 ns\ndrm-engine-copy:\t0 ns\n"
        ),
    )
    .unwrap();
}

#[test]
fn reads_card1_model_frequencies_and_deduplicates_client_fds() {
    let fixture = Tree::new("gpu-basic");
    write_drm_card1(&fixture.root);
    // Two fds in pid 100 sharing client_id 36817.
    write_fdinfo(&fixture.root, 100, 17, 36817, 1_000_000, 136_704);
    write_fdinfo(&fixture.root, 100, 18, 36817, 1_000_000, 136_704);
    // Non-DRM fd in pid 200 must not enter cached_pids.
    fixture.write("proc/200/fdinfo/3", "pos:\t0\nflags:\t0100002\n");

    let mut reader = GpuReader::open(&fixture.root).expect("open");
    let sample = reader.read(1_000_000_000).expect("read");
    assert_eq!(
        sample.model.as_deref(),
        Some("WhiskeyLake-U GT2 [UHD Graphics 620]")
    );
    assert_eq!(sample.frequency_mhz, Some(950));
    assert_eq!(sample.min_frequency_mhz, Some(300));
    assert_eq!(sample.max_frequency_mhz, Some(1100));
    assert_eq!(sample.clients.len(), 1);
    assert_eq!(sample.clients[0].client_id, 36817);
    assert_eq!(sample.clients[0].memory_bytes, 136_704 * 1024);
    assert_eq!(reader.cached_pids(), &[100]);
}

#[test]
fn pid_cache_avoids_full_scan_until_30s_or_force_rescan_and_evicts_exited_pids() {
    let fixture = Tree::new("gpu-cache");
    write_drm_card1(&fixture.root);
    write_fdinfo(&fixture.root, 100, 5, 10, 1_000_000, 100);

    let mut reader = GpuReader::open(&fixture.root).expect("open");
    let s1 = reader.read(1_000_000_000).expect("first scan");
    assert_eq!(s1.clients.len(), 1);
    assert_eq!(reader.cached_pids(), &[100]);

    // New DRM pid 200 appears before 30 s elapsed: cached read does not pick it up yet.
    write_fdinfo(&fixture.root, 200, 6, 20, 2_000_000, 200);
    let s2 = reader.read(10_000_000_000).expect("cached read");
    assert_eq!(s2.clients.len(), 1);
    assert_eq!(reader.cached_pids(), &[100]);

    // Pid 100 exits: evicted from cache on next cached read.
    fs::remove_dir_all(fixture.root.join("proc/100")).unwrap();
    let s3 = reader.read(20_000_000_000).expect("after exit");
    assert!(s3.clients.is_empty());
    assert!(reader.cached_pids().is_empty());

    // At >= 30 s after first scan, full rescan discovers pid 200.
    let s4 = reader
        .read(1_000_000_000 + RESCAN_INTERVAL_NANOS)
        .expect("rescan");
    assert_eq!(s4.clients.len(), 1);
    assert_eq!(s4.clients[0].client_id, 20);
    assert_eq!(reader.cached_pids(), &[200]);

    // force_rescan discovers pid 300 immediately even before another 30 s.
    write_fdinfo(&fixture.root, 300, 7, 30, 3_000_000, 300);
    reader.force_rescan();
    let s5 = reader
        .read(1_000_000_000 + RESCAN_INTERVAL_NANOS + 1_000_000_000)
        .expect("forced rescan");
    assert_eq!(s5.clients.len(), 2);
    assert_eq!(reader.cached_pids(), &[200, 300]);
}

#[test]
fn missing_pci_ids_falls_back_to_hex_and_missing_drm_sysfs_still_reads_proc() {
    let fixture = Tree::new("gpu-fallback");
    fixture.write("sys/class/drm/card0/device/vendor", "0x8086\n");
    fixture.write("sys/class/drm/card0/device/device", "0x3ea0\n");
    fixture.write("proc/50/fdinfo/1", "pos:\t0\n");

    let mut reader = GpuReader::open(&fixture.root).expect("open");
    let sample = reader.read(1_000_000_000).expect("read");
    assert_eq!(sample.model.as_deref(), Some("8086:3ea0"));
    assert_eq!(sample.frequency_mhz, None);
    assert!(sample.clients.is_empty());

    let no_drm = Tree::new("gpu-no-drm");
    no_drm.write("proc/50/fdinfo/1", "pos:\t0\n");
    let mut reader2 = GpuReader::open(&no_drm.root).expect("open without drm");
    let sample2 = reader2.read(1_000_000_000).expect("read without drm");
    assert_eq!(sample2.model, None);
    assert_eq!(sample2.frequency_mhz, None);
    assert!(sample2.clients.is_empty());
}
```

- [x] **Step 2.2: Run test to verify RED**

Run: `cargo test -p statsbar-readers --test gpu`  
Expected: FAIL — compile error (`unresolved import statsbar_readers::gpu`).

- [x] **Step 2.3: Implement `crates/readers/src/gpu.rs` and export it in `crates/readers/src/lib.rs`**

Add `pub mod gpu;` to `crates/readers/src/lib.rs` (in alphabetical order between `fan` and `memory`).

Create `crates/readers/src/gpu.rs`:

```rust
//! Intel `i915` DRM sysfs frequencies, PCI model lookup, and `/proc/<pid>/fdinfo` reader with a
//! 30-second PID cache.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use statsbar_core::gpu::{FdInfoClient, format_pci_fallback, parse_fdinfo, parse_pci_id_hex};

use crate::procfile::Reopening;

/// How long the cached DRM PID list is reused before scanning all of `/proc` again.
pub const RESCAN_INTERVAL_NANOS: u64 = 30_000_000_000;
/// Cap per-fdinfo reads so a pathological file cannot allocate unbounded memory.
const MAX_FDINFO_BYTES: u64 = 8192;
const MAX_SYSFS_BYTES: u64 = 1024;
/// Upper bound on cached DRM PIDs to keep memory bounded.
const MAX_CACHED_PIDS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuSample {
    pub model: Option<String>,
    pub clients: Vec<FdInfoClient>,
    pub frequency_mhz: Option<u32>,
    pub min_frequency_mhz: Option<u32>,
    pub max_frequency_mhz: Option<u32>,
}

pub struct GpuReader {
    proc: PathBuf,
    model: Option<String>,
    act_freq: Option<Reopening>,
    min_freq: Option<u32>,
    max_freq: Option<u32>,
    cached_pids: Vec<u32>,
    last_scan_nanos: Option<u64>,
}

impl GpuReader {
    /// Discovers the Intel `i915` (or first) DRM card under `root/sys/class/drm`, resolves its
    /// model name once from `root/usr/share/misc/pci.ids`, and prepares `/proc` for fdinfo scans.
    pub fn open(root: &Path) -> io::Result<GpuReader> {
        let proc = root.join("proc");
        if !proc.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is not a directory", proc.display()),
            ));
        }
        let card = find_drm_card(root);
        let model = card.as_deref().and_then(|c| read_model(root, c));
        let act_freq = card
            .as_deref()
            .map(|c| Reopening::new(c.join("gt_act_freq_mhz")));
        let min_freq = card
            .as_deref()
            .and_then(|c| read_u32_file(&c.join("gt_min_freq_mhz")));
        let max_freq = card
            .as_deref()
            .and_then(|c| read_u32_file(&c.join("gt_max_freq_mhz")));

        Ok(GpuReader {
            proc,
            model,
            act_freq,
            min_freq,
            max_freq,
            cached_pids: Vec::new(),
            last_scan_nanos: None,
        })
    }

    /// Forces the next `read` to perform a full `/proc` scan instead of using `cached_pids`.
    pub fn force_rescan(&mut self) {
        self.last_scan_nanos = None;
    }

    /// PIDs currently known to hold a DRM descriptor, in ascending order.
    pub fn cached_pids(&self) -> &[u32] {
        &self.cached_pids
    }

    pub fn read(&mut self, now_nanos: u64) -> io::Result<GpuSample> {
        let needs_scan = self
            .last_scan_nanos
            .is_none_or(|last| now_nanos.saturating_sub(last) >= RESCAN_INTERVAL_NANOS);
        let clients = if needs_scan {
            let clients = self.full_scan()?;
            self.last_scan_nanos = Some(now_nanos);
            clients
        } else {
            self.cached_scan()
        };
        let frequency_mhz = self
            .act_freq
            .as_mut()
            .and_then(|file| file.read(|text| text.trim().parse::<u32>().ok()).ok());

        Ok(GpuSample {
            model: self.model.clone(),
            clients,
            frequency_mhz,
            min_frequency_mhz: self.min_freq,
            max_frequency_mhz: self.max_freq,
        })
    }

    fn full_scan(&mut self) -> io::Result<Vec<FdInfoClient>> {
        let mut by_client: HashMap<u64, FdInfoClient> = HashMap::new();
        let mut pids = Vec::new();
        for entry in fs::read_dir(&self.proc)? {
            let Ok(entry) = entry else {
                continue;
            };
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            if scan_pid_fdinfo(&entry.path().join("fdinfo"), &mut by_client)
                && pids.len() < MAX_CACHED_PIDS
            {
                pids.push(pid);
            }
        }
        pids.sort_unstable();
        self.cached_pids = pids;
        Ok(by_client.into_values().collect())
    }

    fn cached_scan(&mut self) -> Vec<FdInfoClient> {
        let mut by_client: HashMap<u64, FdInfoClient> = HashMap::new();
        self.cached_pids.retain(|&pid| {
            let dir = self.proc.join(pid.to_string()).join("fdinfo");
            scan_pid_fdinfo(&dir, &mut by_client)
        });
        by_client.into_values().collect()
    }
}

/// Scans one `/proc/<pid>/fdinfo` directory, inserting unique DRM clients into `by_client`.
/// Returns `true` if the process currently holds at least one readable DRM descriptor.
fn scan_pid_fdinfo(fdinfo_dir: &Path, by_client: &mut HashMap<u64, FdInfoClient>) -> bool {
    let Ok(entries) = fs::read_dir(fdinfo_dir) else {
        return false;
    };
    let mut found = false;
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(text) = read_capped(&entry.path(), MAX_FDINFO_BYTES) else {
            continue;
        };
        if let Some(client) = parse_fdinfo(&text) {
            found = true;
            by_client.entry(client.client_id).or_insert(client);
        }
    }
    found
}

fn find_drm_card(root: &Path) -> Option<PathBuf> {
    let drm = root.join("sys/class/drm");
    let mut cards: Vec<PathBuf> = fs::read_dir(&drm)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("card"))
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path())
        .collect();
    cards.sort();
    if let Some(i915) = cards.iter().find(|card| {
        read_capped(&card.join("device/uevent"), MAX_SYSFS_BYTES)
            .ok()
            .is_some_and(|text| text.lines().any(|line| line.trim() == "DRIVER=i915"))
    }) {
        return Some(i915.clone());
    }
    cards.into_iter().next()
}

fn read_model(root: &Path, card: &Path) -> Option<String> {
    let vendor_text = read_capped(&card.join("device/vendor"), MAX_SYSFS_BYTES).ok()?;
    let device_text = read_capped(&card.join("device/device"), MAX_SYSFS_BYTES).ok()?;
    let vendor = parse_pci_id_hex(&vendor_text)?;
    let device = parse_pci_id_hex(&device_text)?;
    if let Some(name) = stream_pci_ids(&root.join("usr/share/misc/pci.ids"), vendor, device) {
        return Some(name);
    }
    Some(format_pci_fallback(vendor, device))
}

/// Streams `pci.ids` line-by-line so the ~1.6 MB database is never loaded whole into RAM.
fn stream_pci_ids(path: &Path, vendor_id: u16, device_id: u16) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut in_vendor = false;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed_end = line.trim_end_matches(['\r', '\n']);
        if trimmed_end.is_empty() || trimmed_end.starts_with('#') {
            continue;
        }
        if !trimmed_end.starts_with('\t') {
            if trimmed_end.starts_with("C ") {
                return None;
            }
            let Some(id_str) = trimmed_end.split_whitespace().next() else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(vendor) = u16::from_str_radix(id_str, 16) {
                    if in_vendor {
                        return None;
                    }
                    in_vendor = vendor == vendor_id;
                }
            }
            continue;
        }
        if in_vendor && !trimmed_end.starts_with("\t\t") {
            let rest = &trimmed_end[1..];
            let Some((id_str, name)) = rest.split_once(' ') else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(device) = u16::from_str_radix(id_str, 16) {
                    if device == device_id {
                        let name = name.trim();
                        if !name.is_empty() {
                            return Some(name.to_owned());
                        }
                    }
                }
            }
        }
    }
}

fn read_u32_file(path: &Path) -> Option<u32> {
    read_capped(path, MAX_SYSFS_BYTES)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
}

fn read_capped(path: &Path, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
```

- [x] **Step 2.4: Run tests to verify GREEN**

Run: `cargo test -p statsbar-readers --test gpu`  
Expected: PASS (all 3 integration tests pass).

- [x] **Step 2.5: Commit checkpoint**

Ready to commit: `crates/readers/src/gpu.rs`, `crates/readers/src/lib.rs`, `crates/readers/tests/gpu.rs` — `"feat(readers): add Intel i915 DRM sysfs and fdinfo reader with 30 s PID cache"`

---

### Task 3: Core & Daemon — `ReaderId::Gpu`, config, `App` state, summary, and tray item

**Type:** feature  
**Test level:** unit (`cargo test -p statsbar-daemon --test config --test app --test summary --test tray`)  
**Files:**
- Modify `crates/core/src/schedule.rs` (lines 13–20: add `ReaderId::Gpu`)
- Modify `crates/daemon/src/config.rs` (lines 41–84, 123–131: add `Items::gpu`)
- Modify `crates/daemon/src/app.rs` (lines 17–24, 43–60, 88–119, 141–161, 232–258, 331–388: add `GpuStatus`, `record_gpu`, `gpu()`, `overview()`, `rows()`)
- Modify `crates/daemon/src/summary.rs` (lines 1–10, 121–209: add `gpu_rows`, `Overview::gpu`, `hub_rows`)
- Modify `crates/daemon/src/tray.rs` (lines 25–35, 62–67, 90–112, 139–159: add `GPU_MENU_ROWS`, icon, label guide, name, `"statsbar-gpu"`)
- Modify `crates/daemon/src/run.rs` (lines 174–196, 220, 260, 504–566: expand `items` to 6 and add temporary `ReaderId::Gpu` stub wired fully in Task 4)
- Modify `crates/daemon/tests/{config,app,app_pages,summary,tray,daemon_ipc}.rs`

**Interfaces:**
- Consumes: `statsbar_core::gpu::{EngineUsage, FdInfoClient, total_memory_bytes}` (Task 1), `statsbar_readers::gpu::GpuSample` (Task 2)
- Produces:
  - `statsbar_core::schedule::ReaderId::Gpu`
  - `statsbard::config::Items::gpu: bool` (default `true`)
  - `statsbard::app::GpuStatus { pub model: Option<String>, pub usage: Option<EngineUsage>, pub frequency_mhz: Option<u32>, pub min_frequency_mhz: Option<u32>, pub max_frequency_mhz: Option<u32>, pub memory_bytes: u64 }`
  - `App::record_gpu(&mut self, now_nanos: u64, sample: GpuSample) -> Option<u8>`
  - `App::gpu(&self) -> Option<&GpuStatus>`
  - `statsbard::summary::gpu_rows(status: &GpuStatus) -> Vec<String>`
  - `statsbard::tray::GPU_MENU_ROWS: usize` (`5`)

- [x] **Step 3.1: Write failing tests for GPU config, `App::record_gpu`, summary, and tray item**

Add tests in:
1. `crates/daemon/tests/config.rs`: update `Items { ... }` struct literals to include `gpu: true` (or `gpu: false` in hidden-config tests), change `unknown_keys_and_tables_are_ignored` (line 44) from `gpu = true` to `future_item = true` so it still tests an unknown `[items]` key, and add:
```rust
#[test]
fn missing_gpu_key_defaults_to_true_and_update_text_writes_gpu() {
    let parsed = config::parse("[items]\ncpu = false\n").expect("valid");
    assert!(parsed.items.gpu);
    let mut cfg = Config::default();
    cfg.items.gpu = false;
    let updated = config::update_text("[network]\npublic_ip = false\n", &cfg).expect("update");
    let reparsed = config::parse(&updated).expect("reparse");
    assert!(!reparsed.items.gpu);
    assert!(!reparsed.network.public_ip);
}
```
2. `crates/daemon/tests/app.rs`: in `a_hidden_item_is_never_read` (line 89), set `gpu: false` so `assert_eq!(app.due(0), vec![Memory])` remains valid; update `READERS` assertion (line 201) to include `Gpu`; update `hub_rows(&app.overview())` assertion (line 375) to include `"GPU —"`; and add:
```rust
#[test]
fn gpu_first_sample_sets_baseline_and_second_updates_label_with_max_engine() {
    let mut app = App::new(Config::default(), false);
    let first = statsbar_readers::gpu::GpuSample {
        model: Some("UHD Graphics 620".to_owned()),
        clients: vec![statsbar_core::gpu::FdInfoClient {
            client_id: 1,
            render_ns: 1_000_000_000,
            video_ns: 0,
            copy_ns: 0,
            memory_bytes: 64 * 1024 * 1024,
        }],
        frequency_mhz: Some(600),
        min_frequency_mhz: Some(300),
        max_frequency_mhz: Some(1100),
    };
    assert_eq!(app.record_gpu(1_000_000_000, first), None);
    assert!(app.gpu().expect("status").usage.is_none());

    let second = statsbar_readers::gpu::GpuSample {
        model: Some("UHD Graphics 620".to_owned()),
        clients: vec![statsbar_core::gpu::FdInfoClient {
            client_id: 1,
            render_ns: 1_100_000_000,
            video_ns: 450_000_000,
            copy_ns: 0,
            memory_bytes: 64 * 1024 * 1024,
        }],
        frequency_mhz: Some(800),
        min_frequency_mhz: Some(300),
        max_frequency_mhz: Some(1100),
    };
    // max(render=10%, video=45%, copy=0%) == 45%
    assert_eq!(app.record_gpu(2_000_000_000, second), Some(45));
    assert_eq!(app.rows(ReaderId::Gpu)[0], "Render 10 %");
    assert_eq!(app.rows(ReaderId::Gpu)[1], "Video 45 %");
    assert_eq!(app.rows(ReaderId::Gpu)[2], "Copy 0 %");
    assert_eq!(app.rows(ReaderId::Gpu)[3], "Frequency 800 MHz");
    assert_eq!(app.rows(ReaderId::Gpu)[4], "Memory 67.1 MB");

    // Toggling GPU off clears cached status and baseline.
    assert!(!app.toggle(ReaderId::Gpu));
    assert!(app.gpu().is_none());
}
```
3. `crates/daemon/tests/summary.rs`: update `Overview { ... }` and `Items { ... }` literals to include `gpu`, and assert hub row `"GPU 45 %"` when `gpu: Entry::Value(&usage)` and `"GPU —"` when waiting.
4. `crates/daemon/tests/tray.rs`: update `hub()` (line 17) `Items { ... }` literal to include `gpu: true`, update `the_hub_menu_lists_rows_switches_and_quit` (lines 59–89) to include `"GPU —"` and `("Show GPU", Command::Toggle(ReaderId::Gpu))`, update `a_new_hub_already_has_a_row_for_each_shown_metric` (lines 141–158) to expect `"GPU —"`, update `every_metric_has_its_yaru_icon` and item IDs to include `"video-display-symbolic"` and `"statsbar-gpu"`, and assert `label_guide(ReaderId::Gpu) == "100%"` and `name(ReaderId::Gpu) == "GPU"`.

- [x] **Step 3.2: Run tests to verify RED**

Run: `cargo test -p statsbar-daemon --test config --test app --test summary --test tray`  
Expected: FAIL — compile error (`no variant named Gpu found for enum ReaderId`).

- [x] **Step 3.3: Implement `ReaderId::Gpu`, config, `App`, summary, tray, and `run.rs` array sizing**

1. `crates/core/src/schedule.rs`: add `Gpu` to `ReaderId`.
2. `crates/daemon/src/config.rs`:
   - Add `pub gpu: bool` to `Items` (`Default` sets `gpu: true`).
   - Add `ReaderId::Gpu => self.gpu` in `shown`, `ReaderId::Gpu => &mut self.gpu` in `set_shown`, and `("gpu", shown.gpu)` in `update_text`.
3. `crates/daemon/src/app.rs`:
   - Expand `READERS` to `[ReaderId; 6]` adding `ReaderId::Gpu` at slot 5 (`slot(ReaderId::Gpu) => 5`).
   - Temporarily return `&[]` from `pages_for_reader(ReaderId::Gpu)` and `None` from `menu_page_of(ReaderId::Gpu)` (Task 4 adds `Page::Gpu` and switches both).
   - Add:
     ```rust
     #[derive(Debug, Clone, PartialEq)]
     pub struct GpuStatus {
         pub model: Option<String>,
         pub usage: Option<EngineUsage>,
         pub frequency_mhz: Option<u32>,
         pub min_frequency_mhz: Option<u32>,
         pub max_frequency_mhz: Option<u32>,
         pub memory_bytes: u64,
     }
     ```
   - Add `gpu_previous: Option<(u64, Vec<FdInfoClient>)>`, `gpu: Option<GpuStatus>`, `gpu_label: Option<u8>` to `App` (resize `readers` and `failing` to `[_; 6]`).
   - Clear `gpu_previous` and `gpu` in `forget(ReaderId::Gpu)` and `gpu_label` in `forget_label(ReaderId::Gpu)`.
   - Implement `record_gpu(&mut self, now_nanos: u64, sample: GpuSample) -> Option<u8>`:
     ```rust
     pub fn record_gpu(&mut self, now_nanos: u64, sample: GpuSample) -> Option<u8> {
         self.mark_read(ReaderId::Gpu, now_nanos);
         let usage = self
             .gpu_previous
             .as_ref()
             .and_then(|(prev_ns, prev_clients)| {
                 EngineUsage::between(
                     prev_clients,
                     &sample.clients,
                     now_nanos.saturating_sub(*prev_ns),
                 )
             });
         let memory_bytes = total_memory_bytes(&sample.clients);
         self.gpu_previous = Some((now_nanos, sample.clients));
         self.gpu = Some(GpuStatus {
             model: sample.model,
             usage,
             frequency_mhz: sample.frequency_mhz,
             min_frequency_mhz: sample.min_frequency_mhz,
             max_frequency_mhz: sample.max_frequency_mhz,
             memory_bytes,
         });
         let value = percent(usage?.max_percent());
         changed(&mut self.gpu_label, value)
     }
     ```
   - Add `pub fn gpu(&self) -> Option<&GpuStatus> { self.gpu.as_ref() }`, wire `overview()` (`gpu: Entry::of(items.gpu, self.gpu().and_then(|s| s.usage.as_ref()))`) and `rows(ReaderId::Gpu)` (`self.gpu().map(summary::gpu_rows)`).
4. `crates/daemon/src/summary.rs`:
   - Add `pub fn gpu_rows(status: &GpuStatus) -> Vec<String>`:
     - If `let Some(usage) = status.usage`, push `Render {} %`, `Video {} %`, `Copy {} %`.
     - If `let Some(mhz) = status.frequency_mhz`, push `format!("Frequency {mhz} MHz")`.
     - Always push `format!("Memory {}", fmt_bytes(status.memory_bytes))`.
   - Add `pub gpu: Entry<&'a EngineUsage>` to `Overview`, `Overview::waiting`, and `hub_rows` (`Vec::with_capacity(6)`, `push(&mut rows, "GPU", overview.gpu, |u| format!("GPU {} %", percent(u.max_percent())))`).
5. `crates/daemon/src/tray.rs`:
   - `metric_icon(ReaderId::Gpu) => "video-display-symbolic"`.
   - `label_guide(ReaderId::Gpu) => "100%"`.
   - `pub const GPU_MENU_ROWS: usize = 5;` and `reserved_rows(ReaderId::Gpu) => GPU_MENU_ROWS`.
   - `name(ReaderId::Gpu) => "GPU"`.
   - `MetricItem::id` → `ReaderId::Gpu => "statsbar-gpu"`.
6. `crates/daemon/src/run.rs`:
   - Resize `Daemon.items` to `[Option<Handle<MetricItem>>; 6]` (initialize `[None, None, None, None, None, None]`).
   - Add temporary `ReaderId::Gpu => {}` in `Readers::close` and `ReaderId::Gpu => Ok(None)` in `Daemon::sample` (replaced with real `GpuReader` in Task 4).
7. `crates/daemon/tests/daemon_ipc.rs`:
   - Add `gpu = false\n` to `ALL_HIDDEN`, `CPU_SHOWN` (lines 402–404), and line 680 so existing hidden-item tests do not spawn `statsbar-gpu`.

- [x] **Step 3.4: Run workspace tests to verify GREEN**

Run: `cargo test --workspace`  
Expected: PASS (all unit and integration tests pass).

- [x] **Step 3.5: Commit checkpoint**

Ready to commit: `crates/core/src/schedule.rs`, `crates/daemon/src/{config,app,summary,tray,run}.rs`, `crates/daemon/tests/{config,app,app_pages,summary,tray,daemon_ipc}.rs` — `"feat(daemon): add GPU tray item, config toggle, app state, and hub summary"`

---

### Task 4: Core & Daemon — IPC v3 (`Page::Gpu`, `Event::Gpu(GpuPage)`) and `GpuReader` daemon wiring

**Type:** feature  
**Test level:** integration (`cargo test -p statsbar-daemon --test protocol --test ipc --test app_pages --test tray --test daemon_ipc` and `cargo test -p statsbar-panel --test link`)  
**Files:**
- Modify `crates/core/src/ipc.rs` (lines 17, 32–39, 53–66, 137–145: `PROTOCOL_VERSION = 3`, `Page::Gpu`, `Event::Gpu(GpuPage)`, `GpuPage`)
- Modify `crates/daemon/src/app.rs` (lines 26, 33–60: `PAGES` size 5, `readers_of`, `pages_for_reader`, `menu_page_of(ReaderId::Gpu) => Some(Page::Gpu)`)
- Modify `crates/daemon/src/launch.rs` (lines 79–86: `Page::Gpu => "gpu"`)
- Modify `crates/daemon/src/pages.rs` (lines 340–370: `Page::Gpu` arms in `refresh` / `close`)
- Modify `crates/daemon/src/run.rs` (lines 174–260, 486–675: `Readers::gpu`, `Daemon.published` size 5, `page_slot(Page::Gpu) => 4`, `Daemon::sample(ReaderId::Gpu)` with `GpuReader`, `Daemon::publish(Page::Gpu)`, `Change::Refresh(Page::Gpu)` calling `readers.gpu.as_mut().map(GpuReader::force_rescan)`)
- Modify `crates/panel/src/window.rs` (lines 36–53, 649–656: temporary compile-compatibility match arms `Page::Gpu => "gpu"` and `Event::Gpu(_) => {}`, replaced by full widget in Task 6)
- Modify `crates/daemon/tests/{protocol,ipc,ipc_accept_failure,app_pages,tray,daemon_ipc}.rs`, `crates/panel/tests/link.rs`

**Interfaces:**
- Consumes: `statsbar_core::gpu::EngineUsage` (Task 1), `statsbar_readers::gpu::GpuReader` (Task 2), `App::record_gpu` / `App::gpu` (Task 3)
- Produces:
  - `statsbar_core::ipc::PROTOCOL_VERSION = 3`
  - `statsbar_core::ipc::Page::Gpu`
  - `statsbar_core::ipc::Event::Gpu(GpuPage)`
  - `statsbar_core::ipc::GpuPage { pub model: Option<String>, pub usage: Option<EngineUsage>, pub frequency_mhz: Option<u32>, pub min_frequency_mhz: Option<u32>, pub max_frequency_mhz: Option<u32>, pub memory_bytes: u64 }`

- [x] **Step 4.1: Write failing protocol, app_pages, tray, and `daemon_ipc` tests**

1. `crates/daemon/tests/protocol.rs`:
   - Update `PROTOCOL_VERSION` assertions from `2` to `3` (lines 27, 28, 134).
   - Update `an_unknown_request_or_page_does_not_parse` (line 161) from `"page":"gpu"` to `"page":"unknown"`.
   - Add round-trip test for `Request::Subscribe { page: Page::Gpu }` (`"page":"gpu"`) and `Event::Gpu(GpuPage { ... })` (`"type":"gpu"`).
2. `crates/daemon/tests/ipc.rs`, `crates/daemon/tests/ipc_accept_failure.rs`, `crates/panel/tests/link.rs`:
   - Update `HELLO` constant from `{\"protocol\":2}\n` to `{\"protocol\":3}\n`.
   - In `crates/daemon/tests/ipc.rs`, add test verifying protocol `2` is rejected with `ErrorReason::VersionMismatch`.
3. `crates/daemon/tests/app_pages.rs`:
   - Assert `readers_of(Page::Gpu) == &[Gpu]`, `pages_for_reader(Gpu) == &[Page::Gpu]`, `menu_page_of(Gpu) == Some(Page::Gpu)`.
4. `crates/daemon/tests/tray.rs`:
   - Add `(ReaderId::Gpu, GPU_MENU_ROWS)` and `(ReaderId::Gpu, Page::Gpu)` to the menu reserved-rows and `"Open details…"` / `activate` tests.
5. `crates/daemon/tests/daemon_ipc.rs`:
   - Update `panel()` handshake from `{\"protocol\":2}\n` to `{\"protocol\":3}\n` (lines 332–333).
   - Add integration test `gpu_page_streams_when_watched_even_when_hidden`: starts daemon with `ALL_HIDDEN` (including `gpu = false`), connects a panel client, sends `{"type":"subscribe","page":"gpu"}\n`, waits for two `Event::Gpu(page)` frames and asserts the second frame has `page.usage.is_some()` with all three percentages in `0.0..=100.0`, sends `UNWATCH`, then subscribes to `WATCH_MEMORY` and reads one `Memory` frame so `sync_pages()` has run, asserts `!holds(&daemon, "/sys/class/drm/card1/gt_act_freq_mhz")` (when that sysfs file exists on the host), and verifies the daemon remains within the 4-thread test invariant.

- [x] **Step 4.2: Run tests to verify RED**

Run: `cargo test -p statsbar-daemon --test protocol --test ipc --test app_pages --test tray`  
Expected: FAIL — compile error (`no variant named Gpu found for enum Page`, `PROTOCOL_VERSION` is 2).

- [x] **Step 4.3: Implement IPC v3 and daemon `GpuReader` wiring**

1. `crates/core/src/ipc.rs`:
   - Import `crate::gpu::EngineUsage;`.
   - Set `pub const PROTOCOL_VERSION: u32 = 3;`.
   - Add `Gpu` to `Page` and `Gpu(GpuPage)` to `Event`.
   - Define `GpuPage`:
     ```rust
     #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
     pub struct GpuPage {
         pub model: Option<String>,
         /// `None` until the second sample.
         pub usage: Option<EngineUsage>,
         pub frequency_mhz: Option<u32>,
         pub min_frequency_mhz: Option<u32>,
         pub max_frequency_mhz: Option<u32>,
         /// Sum of `drm-total-system0` across this user's unique DRM clients.
         pub memory_bytes: u64,
     }
     ```
2. `crates/daemon/src/app.rs`:
   - Expand `PAGES` to `[Page; 5]` adding `Page::Gpu`.
   - Map `Page::Gpu => &[ReaderId::Gpu]` in `readers_of`, `ReaderId::Gpu => &[Page::Gpu]` in `pages_for_reader`, and `ReaderId::Gpu => Some(Page::Gpu)` in `menu_page_of`.
3. `crates/daemon/src/launch.rs`:
   - Add `Page::Gpu => "gpu"` in `page_arg`.
4. `crates/daemon/src/pages.rs`:
   - Add `Page::Gpu` to `refresh` (`Page::Cpu | Page::Battery | Page::Gpu => {}`) and `close` (`Page::Gpu => {}`).
5. `crates/daemon/src/run.rs`:
   - Import `statsbar_core::ipc::GpuPage` and `statsbar_readers::gpu::GpuReader`.
   - Add `gpu: Option<GpuReader>` to `Readers` and `ReaderId::Gpu => self.gpu = None` in `Readers::close`.
   - Resize `Daemon.published` to `[Option<Event>; 5]` and add `Page::Gpu => 4` in `page_slot`.
   - In `Daemon::sample`:
     ```rust
     ReaderId::Gpu => read_with(
         &mut readers.gpu,
         || GpuReader::open(root),
         |reader| reader.read(now),
     )
     .map(|sample| {
         app.record_gpu(now, sample)
             .map(|value| percent_look(id, value))
     }),
     ```
   - In `Daemon::handle_panel` (`Change::Refresh(page)`): when `taken && page == Page::Gpu`, call `if let Some(gpu) = &mut self.readers.gpu { gpu.force_rescan(); }`.
   - In `Daemon::publish`:
     ```rust
     Page::Gpu => {
         let Some(status) = self.app.gpu() else {
             return;
         };
         (
             Event::Gpu(GpuPage {
                 model: status.model.clone(),
                 usage: status.usage,
                 frequency_mhz: status.frequency_mhz,
                 min_frequency_mhz: status.min_frequency_mhz,
                 max_frequency_mhz: status.max_frequency_mhz,
                 memory_bytes: status.memory_bytes,
             }),
             Vec::new(),
         )
     }
     ```
6. `crates/panel/src/window.rs`:
   - Add `Page::Gpu => "gpu"` in `page_name`, `"gpu" => Some(Page::Gpu)` in `page_of_name`, and `Event::Gpu(_) => {}` in `attach` so `crates/panel` compiles cleanly before Tasks 5–6.

- [x] **Step 4.4: Run workspace tests to verify GREEN**

Run: `cargo test --workspace`  
Expected: PASS (all unit and integration tests including `daemon_ipc` pass).

- [x] **Step 4.5: Commit checkpoint**

Ready to commit: `crates/core/src/ipc.rs`, `crates/daemon/src/{app,launch,pages,run}.rs`, `crates/panel/src/window.rs`, `crates/daemon/tests/{protocol,ipc,ipc_accept_failure,app_pages,tray,daemon_ipc}.rs`, `crates/panel/tests/link.rs` — `"feat(ipc): bump protocol to v3 and serve GPU page over daemon socket"`

---

### Task 5: Panel — CLI `--page gpu`, `GpuHistory`, and `GpuView` model

**Type:** feature  
**Test level:** unit (`cargo test -p statsbar-panel --test cli --test view`)  
**Files:**
- Modify `crates/panel/src/cli.rs` (lines 1–23: accept `--page gpu`)
- Modify `crates/panel/src/view.rs` (add `GPU_HISTORY_CAPACITY`, `GpuHistory`, `GpuView`, `gpu_view`)
- Modify `crates/panel/tests/cli.rs`
- Modify `crates/panel/tests/view.rs`

**Interfaces:**
- Consumes: `statsbar_core::ipc::{GpuPage, Page}`, `statsbar_core::gpu::EngineUsage`, `statsbar_core::history::UsageHistory`, `statsbar_core::format::{fmt_bytes, rounded_int}`
- Produces:
  - `statsbar_panel::cli::page_from_args` accepting `--page gpu` → `Ok(Page::Gpu)`
  - `statsbar_panel::view::GPU_HISTORY_CAPACITY: usize` (`60`)
  - `statsbar_panel::view::GpuHistory` (`new()`, `push(f64)`, `clear()`, `usage(&self) -> &UsageHistory`)
  - `statsbar_panel::view::GpuView { pub subtitle: Option<String>, pub scope_note: &'static str, pub rings: [Ring; 3], pub details: Vec<Row> }`
  - `statsbar_panel::view::gpu_view(page: &GpuPage) -> GpuView`

- [x] **Step 5.1: Write failing tests in `crates/panel/tests/cli.rs` and `crates/panel/tests/view.rs`**

1. `crates/panel/tests/cli.rs`: add assertion that `page_from_args(&["--page".into(), "gpu".into()]) == Ok(Page::Gpu)`, replace `&["--page", "gpu"]` in `anything_else_is_a_usage_error` (line 32) with `&["--page", "unknown"]`, and update the expected usage string (line 38) to `"cpu|memory|battery|network|gpu"`.
2. `crates/panel/tests/view.rs`: add tests:
```rust
#[test]
fn gpu_view_formats_three_rings_tones_details_and_scope_note() {
    let page = GpuPage {
        model: Some("WhiskeyLake-U GT2 [UHD Graphics 620]".to_owned()),
        usage: Some(EngineUsage {
            render_percent: 24.4,
            video_percent: 72.0,
            copy_percent: 93.6,
        }),
        frequency_mhz: Some(950),
        min_frequency_mhz: Some(300),
        max_frequency_mhz: Some(1100),
        memory_bytes: 136_704 * 1024,
    };
    let view = gpu_view(&page);
    assert_eq!(
        view.subtitle.as_deref(),
        Some("WhiskeyLake-U GT2 [UHD Graphics 620]")
    );
    assert_eq!(view.scope_note, "Your processes only");
    assert_eq!(view.rings[0].caption, "Render");
    assert_eq!(view.rings[0].center, "24%");
    assert_eq!(view.rings[0].segments[0].tone, Tone::User);
    assert_eq!(view.rings[1].caption, "Video");
    assert_eq!(view.rings[1].center, "72%");
    assert_eq!(view.rings[1].segments[0].tone, Tone::Warning);
    assert_eq!(view.rings[2].caption, "Copy");
    assert_eq!(view.rings[2].center, "94%");
    assert_eq!(view.rings[2].segments[0].tone, Tone::Bad);
    assert_eq!(
        view.details,
        vec![
            Row {
                label: "Frequency",
                value: "950 MHz".to_owned(),
                dot: None,
            },
            Row {
                label: "Range",
                value: "300 – 1100 MHz".to_owned(),
                dot: None,
            },
            Row {
                label: "Mapped memory",
                value: "140.0 MB".to_owned(),
                dot: None,
            },
        ]
    );
}

#[test]
fn gpu_view_before_second_sample_and_missing_sysfs_shows_dashes() {
    let page = GpuPage {
        model: None,
        usage: None,
        frequency_mhz: None,
        min_frequency_mhz: None,
        max_frequency_mhz: None,
        memory_bytes: 0,
    };
    let view = gpu_view(&page);
    assert_eq!(view.subtitle, None);
    for ring in &view.rings {
        assert_eq!(ring.center, MISSING);
        assert!(ring.segments.is_empty());
    }
    assert_eq!(view.details[0].value, MISSING);
    assert_eq!(view.details[1].value, MISSING);
    assert_eq!(view.details[2].value, "0 bytes");
}

#[test]
fn gpu_view_clamps_nan_usage_to_zero() {
    let page = GpuPage {
        model: None,
        usage: Some(EngineUsage {
            render_percent: f64::NAN,
            video_percent: f64::INFINITY,
            copy_percent: -5.0,
        }),
        frequency_mhz: None,
        min_frequency_mhz: None,
        max_frequency_mhz: None,
        memory_bytes: 0,
    };
    let view = gpu_view(&page);
    assert_eq!(view.rings[0].segments[0].fraction, 0.0);
    assert_eq!(view.rings[0].center, "0%");
    assert_eq!(view.rings[1].segments[0].fraction, 0.0);
    assert_eq!(view.rings[2].segments[0].fraction, 0.0);
}

#[test]
fn gpu_history_bounds_to_60_samples_and_clears() {
    let mut history = GpuHistory::new();
    for i in 0..75 {
        history.push(f64::from(i));
    }
    assert_eq!(history.usage().len(), 60);
    let samples: Vec<f64> = history.usage().samples().collect();
    assert_eq!(samples.first(), Some(&15.0));
    assert_eq!(samples.last(), Some(&74.0));
    history.clear();
    assert!(history.usage().is_empty());
}
```

- [x] **Step 5.2: Run tests to verify RED**

Run: `cargo test -p statsbar-panel --test cli --test view`  
Expected: FAIL — compile error (`unresolved import GpuHistory / gpu_view`, CLI rejects `"gpu"`).

- [x] **Step 5.3: Implement `cli.rs` and `view.rs` GPU additions**

1. `crates/panel/src/cli.rs`: add `Some("gpu") => Ok(Page::Gpu)` and update error/usage strings to `cpu|memory|battery|network|gpu`.
2. `crates/panel/src/view.rs`:
   - Import `statsbar_core::history::UsageHistory;` and `GpuPage` from `statsbar_core::ipc`.
   - Add `pub const GPU_HISTORY_CAPACITY: usize = 60;` and `const GPU_HOT_FROM_PERCENT: f64 = 90.0;`.
   - Add `GpuHistory`:
     ```rust
     #[derive(Debug, Clone, PartialEq)]
     pub struct GpuHistory {
         usage: UsageHistory,
     }

     impl Default for GpuHistory {
         fn default() -> GpuHistory {
             GpuHistory::new()
         }
     }

     impl GpuHistory {
         pub fn new() -> GpuHistory {
             GpuHistory {
                 usage: UsageHistory::new(GPU_HISTORY_CAPACITY),
             }
         }

         pub fn push(&mut self, render_percent: f64) {
             self.usage.push(render_percent.clamp(0.0, 100.0));
         }

         pub fn clear(&mut self) {
             self.usage = UsageHistory::new(GPU_HISTORY_CAPACITY);
         }

         pub fn usage(&self) -> &UsageHistory {
             &self.usage
         }
     }
     ```
   - Add `GpuView` and `gpu_view(page: &GpuPage) -> GpuView`:
     - `scope_note: "Your processes only"`.
     - Helper `gpu_ring(value: Option<f64>, caption: &'static str) -> Ring`: when `None`, empty segments, `center: MISSING.to_owned()`, `center_tone: Some(Tone::Dim)`. When `Some(pct)`, let `finite = if pct.is_finite() { pct.clamp(0.0, 100.0) } else { 0.0 }`, `tone = if finite >= GPU_HOT_FROM_PERCENT { Tone::Bad } else if finite >= BUSY_FROM_PERCENT { Tone::Warning } else { Tone::User }`, single segment with `fraction: fraction(pct)` (reusing the existing `fraction` helper at `crates/panel/src/view.rs:126` so `NaN`/infinities become `0.0`), `center: format!("{}%", rounded_int(finite).clamp(0, 100))`, `center_tone: (tone != Tone::User).then_some(tone)`.
     - Three rings: `Render`, `Video`, `Copy`.
     - Details rows:
       - `"Frequency"`: `page.frequency_mhz.map_or_else(|| MISSING.to_owned(), |m| format!("{m} MHz"))`
       - `"Range"`: `match (page.min_frequency_mhz, page.max_frequency_mhz) { (Some(min), Some(max)) => format!("{min} – {max} MHz"), _ => MISSING.to_owned() }`
       - `"Mapped memory"`: `fmt_bytes(page.memory_bytes)`

- [x] **Step 5.4: Run panel tests to verify GREEN**

Run: `cargo test -p statsbar-panel --test cli --test view`  
Expected: PASS (all CLI and view tests pass).

- [x] **Step 5.5: Commit checkpoint**

Ready to commit: `crates/panel/src/{cli,view}.rs`, `crates/panel/tests/{cli,view}.rs` — `"feat(panel): add GPU CLI page flag, 60-sample GpuHistory, and GpuView model"`

---

### Task 6: Panel — GTK4 `HistoryChartWidget` and `GpuWidgets` page

**Type:** feature  
**Test level:** unit + build (`cargo test -p statsbar-panel && cargo clippy -p statsbar-panel --all-targets -- -D warnings`; GTK drawing and live window verified E2E in Task 8)  
**Files:**
- Modify `crates/panel/src/widgets.rs` (add `HistoryChartWidget` drawing `UsageHistory::plot_points(width, height, 100.0)`)
- Modify `crates/panel/src/window.rs` (add `GpuWidgets`, register `"GPU"` tab in `ViewStack` with `"video-display-symbolic"`, dispatch `Event::Gpu` in `attach`, call `self.gpu.clear_history()` in `fail`)

**Interfaces:**
- Consumes: `statsbar_core::history::UsageHistory`, `crate::view::{GpuHistory, GpuView, gpu_view}`, `crate::widgets::{RingWidget, RowsWidget, section}` (Task 5)
- Produces:
  - `statsbar_panel::widgets::HistoryChartWidget::new(caption: &str) -> HistoryChartWidget`
  - `statsbar_panel::widgets::HistoryChartWidget::show(&self, history: &UsageHistory)`
  - Live `Page::Gpu` tab in `statsbar-panel`

- [x] **Step 6.1: Add a test pinning `UsageHistory::plot_points` geometry for the 0–100% chart in `crates/panel/tests/view.rs`**

Add to `crates/panel/tests/view.rs`:
```rust
#[test]
fn gpu_history_plot_points_anchor_newest_sample_at_right_edge() {
    let mut history = GpuHistory::new();
    history.push(0.0);
    history.push(50.0);
    history.push(100.0);
    let points = history.usage().plot_points(118.0, 56.0, 100.0);
    assert_eq!(points.len(), 3);
    assert!((points[2].0 - 118.0).abs() < 1e-6);
    assert!((points[2].1 - 0.0).abs() < 1e-6);
    assert!((points[1].1 - 28.0).abs() < 1e-6);
    assert!((points[0].1 - 56.0).abs() < 1e-6);
}
```

- [x] **Step 6.2: Run test to verify baseline passes and check GTK widget APIs**

Run: `cargo test -p statsbar-panel --test view gpu_history_plot_points`  
Expected: PASS (confirms `UsageHistory::plot_points` geometry before wiring Cairo draw).

- [x] **Step 6.3: Implement `HistoryChartWidget` in `crates/panel/src/widgets.rs` and `GpuWidgets` in `crates/panel/src/window.rs`**

1. In `crates/panel/src/widgets.rs`:
   - Import `statsbar_core::history::UsageHistory;`.
   - Add `HistoryChartWidget`:
     ```rust
     /// A 60-sample 0–100% utilisation history chart backed by [`UsageHistory`].
     pub struct HistoryChartWidget {
         pub root: GtkBox,
         area: DrawingArea,
         data: Rc<RefCell<UsageHistory>>,
     }

     impl HistoryChartWidget {
         pub fn new(caption: &str) -> HistoryChartWidget {
             let data = Rc::new(RefCell::new(UsageHistory::new(
                 crate::view::GPU_HISTORY_CAPACITY,
             )));
             let scale = Label::builder().label(caption).xalign(1.0).build();
             scale.add_css_class("caption");
             scale.add_css_class("numeric");
             scale.add_css_class("dim-label");
             let area = DrawingArea::builder()
                 .content_height(SPARKLINE_HEIGHT)
                 .hexpand(true)
                 .build();
             let drawn = Rc::clone(&data);
             area.set_draw_func(move |area, context, width, height| {
                 let (width, height) = (f64::from(width), f64::from(height));
                 if width <= 0.0 || height <= 0.0 {
                     return;
                 }
                 let foreground = area.color();
                 context.set_source_color(&foreground.with_alpha(TRACK_ALPHA));
                 context.rectangle(0.0, 0.0, width, height);
                 let _ = context.fill();

                 context.set_line_width(1.0);
                 context.set_source_color(&foreground.with_alpha(SPARKLINE_MIDLINE_ALPHA));
                 context.move_to(0.0, height / 2.0);
                 context.line_to(width, height / 2.0);
                 let _ = context.stroke();

                 let history = drawn.borrow();
                 let pad = SPARKLINE_LINE_WIDTH;
                 let usable = (height - 2.0 * pad).max(1.0);
                 let points: Vec<(f64, f64)> = history
                     .plot_points(width, usable, 100.0)
                     .into_iter()
                     .map(|(x, y)| (x, y + pad))
                     .collect();
                 if points.is_empty() {
                     return;
                 }
                 if points.len() == 1 {
                     let (x, y) = points[0];
                     context.set_source_color(&rgba(Tone::User, foreground));
                     context.arc((x - pad).max(pad), y, 2.0, 0.0, std::f64::consts::TAU);
                     let _ = context.fill();
                     return;
                 }

                 context.move_to(points[0].0, height);
                 for &(x, y) in &points {
                     context.line_to(x, y);
                 }
                 context.line_to(points[points.len() - 1].0, height);
                 context.close_path();
                 context.set_source_color(
                     &rgba(Tone::User, foreground).with_alpha(SPARKLINE_FILL_ALPHA),
                 );
                 let _ = context.fill();

                 context.set_line_width(SPARKLINE_LINE_WIDTH);
                 context.set_line_join(cairo::LineJoin::Round);
                 context.set_line_cap(cairo::LineCap::Round);
                 context.set_source_color(&rgba(Tone::User, foreground));
                 for (index, &(x, y)) in points.iter().enumerate() {
                     if index == 0 {
                         context.move_to(x, y);
                     } else {
                         context.line_to(x, y);
                     }
                 }
                 let _ = context.stroke();
             });

             let root = GtkBox::new(Orientation::Vertical, 4);
             root.append(&scale);
             root.append(&area);
             HistoryChartWidget { root, area, data }
         }

         pub fn show(&self, history: &UsageHistory) {
             *self.data.borrow_mut() = history.clone();
             self.area.queue_draw();
         }
     }
     ```

2. In `crates/panel/src/window.rs`:
   - Import `GpuPage` from `statsbar_core::ipc`, `GpuHistory` and `gpu_view` from `crate::view`, and `HistoryChartWidget` from `crate::widgets`.
   - Add `GpuWidgets`:
     ```rust
     struct GpuWidgets {
         stack: gtk::Stack,
         subtitle: Label,
         scope: Label,
         rings: [RingWidget; 3],
         chart: HistoryChartWidget,
         details: RowsWidget,
         history: RefCell<GpuHistory>,
     }

     impl GpuWidgets {
         fn new() -> GpuWidgets {
             let content = page_box();
             let subtitle = subtitle_label();
             let rings = [RingWidget::new(), RingWidget::new(), RingWidget::new()];
             let ring_row = GtkBox::new(Orientation::Horizontal, 16);
             ring_row.set_halign(Align::Center);
             for ring in &rings {
                 ring_row.append(&ring.root);
             }
             let scope = Label::builder().halign(Align::Center).build();
             scope.add_css_class("caption");
             scope.add_css_class("dim-label");
             let chart = HistoryChartWidget::new("100%");
             let details = RowsWidget::new();
             content.append(&subtitle);
             content.append(&ring_row);
             content.append(&scope);
             content.append(&section("Render History"));
             content.append(&chart.root);
             content.append(&section("Details"));
             content.append(&details.root);
             GpuWidgets {
                 stack: waiting_stack(&content),
                 subtitle,
                 scope,
                 rings,
                 chart,
                 details,
                 history: RefCell::new(GpuHistory::new()),
             }
         }

         fn show(&self, page: &GpuPage) {
             let view = gpu_view(page);
             self.subtitle.set_visible(view.subtitle.is_some());
             self.subtitle
                 .set_label(view.subtitle.as_deref().unwrap_or(""));
             self.scope.set_label(view.scope_note);
             for (widget, ring) in self.rings.iter().zip(&view.rings) {
                 widget.show(ring);
             }
             if let Some(usage) = page.usage {
                 self.history.borrow_mut().push(usage.render_percent);
             }
             self.chart.show(self.history.borrow().usage());
             self.details.show(&view.details);
             self.stack.set_visible_child_name("content");
         }

         fn clear_history(&self) {
             self.history.borrow_mut().clear();
             self.chart.show(self.history.borrow().usage());
         }
     }
     ```
   - In `Panel::new`: construct `let gpu = GpuWidgets::new();`, add tab `pages.add_titled_with_icon(&scrolled(&gpu.stack), Some(page_name(Page::Gpu)), "GPU", "video-display-symbolic");`, store `gpu` on `Panel`.
   - In `Panel::attach`: `Event::Gpu(page) => panel.gpu.show(&page)`.
   - In `Panel::fail`: `self.gpu.clear_history();`.

- [x] **Step 6.4: Build and run panel tests + clippy to verify GREEN**

Run: `cargo test -p statsbar-panel && cargo clippy -p statsbar-panel --all-targets -- -D warnings`  
Expected: PASS (zero warnings, all tests pass).

- [x] **Step 6.5: Commit checkpoint**

Ready to commit: `crates/panel/src/{widgets,window}.rs`, `crates/panel/tests/view.rs` — `"feat(panel): add GPU page with three engine rings and 60-sample render history chart"`

---

### Task 7: GNOME Shell extension — single-click support for `statsbar-gpu`

**Type:** feature  
**Test level:** unit (`./scripts/check-extension.sh`)  
**Files:**
- Modify `extension/statsbar@matrixi.github.io/clicks.js` (lines 9–15: add `'statsbar-gpu'` to `PAGE_ITEM_IDS`)
- Modify `extension/tests/clicks.test.js` (lines 50, 61, 81: include `'statsbar-gpu'`)

**Interfaces:**
- Consumes: `statsbard`'s `MetricItem::id()` returning `"statsbar-gpu"` (Task 3)
- Produces: single primary click on `statsbar-gpu` calling `_indicator.open(...)`

- [x] **Step 7.1: Update `extension/tests/clicks.test.js` to expect `'statsbar-gpu'`**

In `extension/tests/clicks.test.js`:
- Line 47: update test description from `'the page items are all five metric items'` to `'the page items are all six metric items'`.
- Line 50: add `'statsbar-gpu'` to the sorted `PAGE_ITEM_IDS` array (`['statsbar-battery', 'statsbar-cpu', 'statsbar-fan', 'statsbar-gpu', 'statsbar-memory', 'statsbar-network']`).
- Line 61: add `'statsbar-gpu'` to the primary-click loop.
- Line 81: add `'statsbar-gpu'` to the non-primary-click ignored loop.

- [x] **Step 7.2: Run extension test to verify RED**

Run: `./scripts/check-extension.sh`  
Expected: FAIL — `PAGE_ITEM_IDS` mismatch (`statsbar-gpu` missing).

- [x] **Step 7.3: Add `'statsbar-gpu'` to `PAGE_ITEM_IDS` in `extension/statsbar@matrixi.github.io/clicks.js`**

Add `'statsbar-gpu',` to `PAGE_ITEM_IDS` in `extension/statsbar@matrixi.github.io/clicks.js`.

- [x] **Step 7.4: Run extension checks to verify GREEN**

Run: `./scripts/check-extension.sh && ./scripts/test-install-extension.sh`  
Expected: PASS (both scripts exit 0).

- [x] **Step 7.5: Commit checkpoint**

Ready to commit: `extension/statsbar@matrixi.github.io/clicks.js`, `extension/tests/clicks.test.js` — `"feat(extension): open GPU page on single left click"`

---

### Task 8: Verification & Docs

**Type:** feature (verification & documentation)  
**Test level:** full suite + live e2e (`./scripts/check.sh` + live `statsbard` / `statsbar-panel`)  
**Files:**
- Create `docs/spikes/2026-12-05-06-gpu-e2e.md`
- Modify `docs/plans/2026-11-16-rust-statsbar-roadmap.md` (mark Plan 05b done and Plan 06 written + E2E evidence)

**Interfaces:**
- Consumes: built `statsbard`, `statsbar-panel`, and `extension/statsbar@matrixi.github.io` from Tasks 1–7
- Produces: verified build, E2E evidence doc, updated roadmap

- [x] **Step 8.1: Run the full automated check suite**

Run: `./scripts/check.sh`  
Expected: PASS — `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `check-core-purity.sh`, `check-extension.sh`, and `test-install-extension.sh` all exit 0. (CI runs the same `./scripts/check.sh` checks except live GNOME/DRM hardware E2E.)

- [x] **Step 8.2: Run live end-to-end verification on this Intel UHD 620 laptop**

1. Build release binaries: `cargo build --release -p statsbard -p statsbar-panel`.
2. Start `statsbard` and open `statsbar-panel --page gpu` (or click the GPU tray item after reinstalling the extension via `./scripts/install-extension.sh` if needed):
   - Verify model displays `WhiskeyLake-U GT2 [UHD Graphics 620]`, frequency matches `/sys/class/drm/card1/gt_act_freq_mhz`, range shows `300 – 1100 MHz`, and `"Your processes only"` is shown.
   - Drive GPU load (e.g., `glmark2` if installed, or play a hardware-accelerated video / WebGL page / `ffmpeg` VA-API or desktop compositor motion) and observe the `Render` (and/or `Video`) ring and 60-sample render history chart rise above idle, then return toward idle afterward.
   - Hide the GPU tray item via Hub and close the panel; verify via `/proc/<pid>/fd` that `statsbard` holds no `/sys/class/drm/card1/gt_act_freq_mhz` descriptor open and stays within the 5-thread invariant (`statsbard` ×2, `async-io`, `blocking-1`, `statsbar-worker`).
   - Verify IPC v2 handshake is rejected with `version_mismatch` and v3 succeeds.
   - Verify the 5-tab `ViewSwitcher` (`CPU | Memory | Battery | Network | GPU`) is legible at `WIDTH = 360`.
3. Record exact commands, observed numbers, thread count, PSS, and any verification gaps in `docs/spikes/2026-12-05-06-gpu-e2e.md`.

- [x] **Step 8.3: Update `docs/plans/2026-11-16-rust-statsbar-roadmap.md`**

Update Plan 05b status (already merged in `#13`) and Plan 06 status with link to `docs/plans/2026-12-05-rust-statsbar-06-gpu.md` and `docs/spikes/2026-12-05-06-gpu-e2e.md`.

- [x] **Step 8.4: Final gate**

1. Inspect `git status` and `git diff` (no stray files, no debug prints, no secrets).
2. Re-run `./scripts/check.sh` and confirm green.
3. Run `code-review-strict` on the whole branch before reporting done.

- [x] **Step 8.5: Commit checkpoint**

Ready to commit: `docs/spikes/2026-12-05-06-gpu-e2e.md`, `docs/plans/2026-11-16-rust-statsbar-roadmap.md` — `"docs: record Plan 06 GPU end-to-end verification and update roadmap"`
