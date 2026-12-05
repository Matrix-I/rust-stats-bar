# Plan 05b — Battery & Network panel end-to-end run

Run on 2026-12-05 on Ubuntu 26.04.1 LTS, GNOME Shell 50.1 on Wayland, Dell laptop (`BAT0`, `dell_smm`, `wlo1`), using `target/debug/statsbard` and `target/debug/statsbar-panel` built from `feature/battery-network-panel` with `GSK_RENDERER=cairo` and an isolated `XDG_CONFIG_HOME` temporary directory (leaving `~/.config/statsbar/config.toml` untouched).

## Results

| Check | Expected | Observed |
|---|---|---|
| Gates | `./scripts/check.sh` passes | Exit 0: `fmt`, `clippy --workspace --all-targets`, full `cargo test --workspace`, `core purity: ok`, `clicks: all 22 passed`, `hooks: all 13 passed`, `install-extension: all passed` |
| Daemon GTK invariant | `statsbard` links no GTK | `cargo tree -p statsbard -e normal \| grep -c gtk` printed `0` |
| D-Bus tray menus (`com.canonical.dbusmenu GetLayout`) | `"Open details…"` first, separator second, reserved rows matching summary max | `statsbar-battery`: 11 items (`Open details…`, separator, `Charge 80 %`, …); `statsbar-fan`: 4 items (`Open details…`, separator, `Speed 4087 RPM`, …); `statsbar-network`: 7 items (`Open details…`, separator, `Interface wlo1`, …) |
| Battery page vs `BAT0` & `dell_smm` | Matches host `BAT0/uevent` and `dell_smm` | Host `BAT0`: `80%`, `Not charging`, `SMP`, `DELL C5GV285`, `8.077 V`, `5803 / 8948 mAh` (64.9%); `dell_smm`: `4096 RPM` (max `5300`). IPC v2 `Event::Battery`: `percent=80`, `status=not_charging`, `voltage_volts=8.079`, `full_mah=5803`, `design_mah=8948`, `health_percent=64.85`, `SMP` / `DELL C5GV285`, USB-C PD `60.0 W` (`20.0 V`, `3.0 A`), `fan={rpm: 4087, min_rpm: 0, max_rpm: 5300}` |
| Network page vs `nmcli device show wlo1` | Matches host `nmcli` and Wi-Fi details | Host `nmcli`: `wlo1`, `5C:80:B6:E0:D2:0B`, `192.168.100.169/24`, gw `192.168.100.1`, DNS `192.168.100.1`. IPC v2 `Event::Network`: `wlo1` (`wifi`), `5C:80:B6:E0:D2:0B`, `192.168.100.169`, IPv6 `2405:4802:9133:50a0:600:6ea8:4893:7804`, gw `192.168.100.1`, DNS `["192.168.100.1", "fd00:db80::1"]`, Wi-Fi `Mia` (`74%`, `-46 dBm`, `5240 MHz`, `ghz5` ch `48`, `1733.3 Mbps`) |
| Panel launch & single-instance reuse | `--page battery` opens 1 window; `--page network` reuses it | `--page battery`: `count=1`; `--page network`: second process exited `0`, `count=1`; zero GTK widget/layout warnings (only host missing `at-spi/bus`) |
| Closed-page cadence after exit | Closing panel leaves 0 panel processes and returns daemon reads to baseline | Daemon `syscr/s`: `18.0/s` before panel → `26.0/s` (Battery open) → `57.5/s` (Network open) → `16.0/s` after panel closed (`pgrep -x statsbar-panel` exit `1`); daemon stderr empty |

## Not seen live

1. **GNOME Shell single-click on Battery, Fan, and Network after Wayland re-login:** Reloading `extension/statsbar@matrixi.github.io/clicks.js` in GNOME Shell on Wayland requires logging out and back in. Verified by `gjs` unit tests (`./scripts/check-extension.sh`, 22/22 `clicks` tests + 13/13 `hooks` tests) and `./scripts/test-install-extension.sh` (per user confirmation in Plan 05b).
2. **AT-SPI widget text scraping:** `at-spi-bus-launcher` was not running in this session; page rendering and formatting are verified by 25 unit tests in `crates/panel/tests/view.rs` plus live panel launch and IPC v2 event capture above.
