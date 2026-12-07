# Plan 07a — Bluetooth end-to-end run

Run on 2026-12-07 on Ubuntu 26.04.1 LTS, kernel 7.0.0-44-generic, GNOME Shell 50.1 on Wayland,
BlueZ 5.85 (`hci0` powered, `MX Anywhere 3 Mac` connected at 60 % battery, `HK Onyx Studio 8`
paired and disconnected), built with `rustc 1.100.0 (0ef1bc386 2026-11-09)`. The run used the
release builds of `statsbard` (3,684,856 bytes) and `statsbar-panel` (671,408 bytes) from
`feature/bluetooth` at `0de8534` (Tasks 1–6 committed), from
[the Plan 07a plan](../plans/2026-12-07-rust-statsbar-07a-bluetooth.md).

No desktop `statsbard` was running. Each run launched `target/release/statsbard` inside a private
`dbus-run-session` (with a minimal stand-in `org.kde.StatusNotifierWatcher`) and throwaway
`XDG_RUNTIME_DIR` (mode 0700, with `wayland-0` symlinked for the panel launch) and
`XDG_CONFIG_HOME`, connected to the **real** system bus (real BlueZ 5.85), leaving
`~/.config/statsbar/config.toml` untouched. Real Bluetooth MAC addresses below are redacted as
`XX:XX:XX:XX:XX:XX`.

## Results

| Check | Expected | Observed |
|---|---|---|
| Gates | `./scripts/check.sh` passes | Exit 0: 481 Rust tests passed, 0 failed, 1 ignored; `core purity: ok`; extension JS/shell tests (`clicks: all 28 passed`, `hooks: all 13 passed`, `install-extension: all passed`) |
| Release build & dep tree | Release binaries build; no `gtk`, `gdk`, or `tokio` in `statsbard` | `cargo build --release -p statsbard -p statsbar-panel` exited 0 (`statsbard` 3,684,856 B, `statsbar-panel` 671,408 B); `cargo tree -p statsbard -e normal \| grep -iE 'gtk\|gdk\|tokio'` matched 0 lines |
| 1. Tray menu (`statsbar-bluetooth` & Hub) | `IconName = bluetooth-active-symbolic`, empty `XAyatanaLabel`, `Open details…`, separator, `MX Anywhere 3 Mac · 60 %`, hidden reserved rows | `statsbar-bluetooth` (`org.kde.StatusNotifierItem-<pid>-8`): `IconName = 'bluetooth-active-symbolic'`, `Title = 'Bluetooth 1 connected'`, `XAyatanaLabel = ''`; `/MenuBar` returned 8 items (`Open details…`, separator, disabled `MX Anywhere 3 Mac · 60 %`, plus 5 hidden disabled reserved rows). `statsbar-hub` row 7 read `Bluetooth 1 connected` with `Show Bluetooth` checked |
| 2. Page (`Event::Bluetooth`) & handshake v3/v4 | `{"protocol":3}` rejected with `version_mismatch`; `{"protocol":4}` + subscribe returns `Event::Bluetooth` listing only connected devices (`HK Onyx Studio 8` absent) | `{"protocol":3}` received `{"protocol":4}` then `{"type":"error","reason":"version_mismatch","message":"statsbard speaks protocol 4, not 3; restart StatsBar"}`. `{"protocol":4}` + `{"type":"subscribe","page":"bluetooth"}` received `{"type":"bluetooth","power":"on","devices":[{"address":"XX:XX:XX:XX:XX:XX","name":"MX Anywhere 3 Mac","icon":"input-mouse-symbolic","battery_percent":60}]}`; disconnected `HK Onyx Studio 8` was absent |
| 3. Connect / disconnect without restart | Live connect adds device row and emits new `Event::Bluetooth`; disconnect removes it | **Not run** — disruptive live radio/device toggle skipped during unattended run; dynamic connect/disconnect and battery updates without restart are covered by `crates/daemon/tests/bluez.rs` and `crates/daemon/tests/daemon_ipc.rs` against mock BlueZ |
| 4. Adapter off / on | `bluetoothctl power off` switches icon to `bluetooth-disabled-symbolic`, rows to `Bluetooth is off`, Hub to `Bluetooth off`; `power on` restores | **Not run** — disruptive live radio/device toggle skipped during unattended run; adapter off/on transitions are covered by `crates/core/tests/bluetooth.rs`, `crates/daemon/tests/bluez.rs`, and `crates/daemon/tests/daemon_ipc.rs` against mock BlueZ |
| 5. Hidden and unwatched (`[items] bluetooth = false`) | No `statsbar-bluetooth` tray item; `MatchRules` rises while watched and drops back on unwatch | `statsbar-bluetooth` SNI was absent (7 SNIs registered: hub through gpu). Subscribing to `bluetooth` while hidden returned the live `Event::Bluetooth` snapshot. `busctl --system call org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.Debug.Stats GetConnectionStats s <unique-name>` returned `Call failed: Access denied` before, during, and after watching (unprivileged system-bus policy refuses `Debug.Stats`); watch drop and unsubscribe without restart are verified by `crates/daemon/tests/daemon_ipc.rs` (`the_bluetooth_page_follows_bluez_without_a_restart_and_unsubscribes_when_closed`) |
| 6. Panel (`--page bluetooth`) | `GSK_RENDERER=cairo statsbar-panel --page bluetooth` opens 1 window, reuses it, empty stderr; 6-tab switcher legible at `WIDTH = 360` | `--page bluetooth`: `count=1`, `Pss: 20257 kB`, empty stderr (`0 bytes`, zero GTK widget/layout warnings). Subsequent `--page cpu` and `--page bluetooth` both exited `0` with `count=1`. After `SIGTERM`, `0` `statsbar-panel` processes remained. Visual legibility of the 6-tab switcher at `WIDTH = 360` was not inspected by eye |
| 7. Threads and PSS | At most 5 threads per invariant; PSS recorded against 15 MB daemon budget | `ps -T -p <pid> -o tid=,comm=` reported 5 threads in every state (`statsbard` main, `async-io`, `blocking-1`, `statsbard` `ksni`, `statsbar-worker`). PSS: idle with Bluetooth shown `4275 kB`; while watching `bluetooth` `4275 kB`; hidden idle (`bluetooth = false`) `4039 kB`; hidden post-unwatch `4187 kB`. Daemon stderr was empty (`0 bytes`) in both runs |
| 8. Wayland single click | Left click on `statsbar-bluetooth` after `./scripts/install-extension.sh` and re-login opens Bluetooth page | **Not run** — requires `./scripts/install-extension.sh` and Wayland re-login; `clicks.js`, `hooks.js`, and `install-extension.sh` are verified by automated GJS/shell tests (`clicks: all 28 passed`, `hooks: all 13 passed`, `install-extension: all passed`) |
| CI coverage (`.github/workflows/ci.yml`) | Runner installs `dbus-daemon` and executes `bluez.rs` and `daemon_ipc.rs` | Verified: `.github/workflows/ci.yml` installs `dbus-daemon` (line 49) and runs `./scripts/check.sh` (line 62), so both `crates/daemon/tests/bluez.rs` (5 tests) and `crates/daemon/tests/daemon_ipc.rs` (14 tests) run in CI |

## Commands

```bash
./scripts/check.sh
cargo build --release -p statsbard -p statsbar-panel
cargo tree -p statsbard -e normal | grep -iE 'gtk|gdk|tokio'
# Inside private XDG_RUNTIME_DIR (0700, with wayland-0 symlinked), XDG_CONFIG_HOME,
# and dbus-run-session (with a stand-in org.kde.StatusNotifierWatcher) on the real system bus:
./target/release/statsbard
gdbus call --session --dest <bluetooth-sni> --object-path /StatusNotifierItem \
  --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierItem IconName
gdbus call --session --dest <bluetooth-sni> --object-path /StatusNotifierItem \
  --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierItem Title
gdbus call --session --dest <bluetooth-sni> --object-path /StatusNotifierItem \
  --method org.freedesktop.DBus.Properties.Get org.kde.StatusNotifierItem XAyatanaLabel
gdbus call --session --dest <bluetooth-sni> --object-path /MenuBar \
  --method com.canonical.dbusmenu.GetLayout -- 0 -1 '[]'
# Socket client to $XDG_RUNTIME_DIR/statsbar.sock sending {"protocol":3} then
# {"protocol":4} + {"type":"subscribe","page":"bluetooth"}
busctl --system call org.freedesktop.DBus /org/freedesktop/DBus \
  org.freedesktop.DBus.Debug.Stats GetConnectionStats s <daemon-unique-name>
GSK_RENDERER=cairo ./target/release/statsbar-panel --page bluetooth
ps -T -p <pid> -o tid=,comm=
grep Pss /proc/<pid>/smaps_rollup
```

## Not seen live

1. **Live device connect / disconnect without restart (Check 3):** Skipped to avoid disconnecting
   active user peripherals or toggling radio state during an unattended run. Dynamic
   `InterfacesAdded`, `InterfacesRemoved`, `PropertiesChanged` (`Adapter1`/`Device1`/`Battery1`),
   and `NameOwnerChanged` handling without daemon restart are covered by
   `crates/daemon/tests/bluez.rs` (5 tests) and `crates/daemon/tests/daemon_ipc.rs`
   (`the_bluetooth_page_follows_bluez_without_a_restart_and_unsubscribes_when_closed`,
   `the_shown_bluetooth_item_draws_bluez_and_its_page_opens_on_what_it_knows`).
2. **Live adapter power off / on (Check 4):** Skipped for the same reason. Adapter off,
   multi-adapter powered logic, and missing-adapter states are covered by
   `crates/core/tests/bluetooth.rs` (9 tests), `crates/daemon/tests/bluez.rs`, and
   `crates/daemon/tests/daemon_ipc.rs`.
3. **Live system-bus `MatchRules` count via `org.freedesktop.DBus.Debug.Stats` (Check 5):**
   `busctl --system call ... GetConnectionStats` returned `Call failed: Access denied` under the
   host system bus policy for an unprivileged user. Dropping `BluetoothWatch` when hidden and
   unwatched is verified on a private bus by `crates/daemon/tests/daemon_ipc.rs`.
4. **Interactive visual inspection of the 6-tab `ViewSwitcher` at `WIDTH = 360` (Check 6):**
   `statsbar-panel --page bluetooth` launched and reused a single Cairo window on Wayland with
   zero GTK warnings (`Pss: 20257 kB`); Bluetooth view formatting is covered by unit tests in
   `crates/panel/tests/view.rs`, but visual legibility of the 6 tabs
   (`CPU | Memory | Battery | Network | GPU | Bluetooth`) at 360 px width was not inspected by eye.
5. **GNOME Shell single-click on `statsbar-bluetooth` after Wayland re-login (Check 8):**
   Requires `./scripts/install-extension.sh` and logging out/in of the Wayland desktop session.
   Verified by automated GJS and shell tests (`./scripts/check-extension.sh`: `clicks: all 28
   passed`, `hooks: all 13 passed`, and `./scripts/test-install-extension.sh`: `install-extension:
   all passed`).
