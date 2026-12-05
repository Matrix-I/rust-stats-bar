# Plan 05a — Battery & Network daemon IPC end-to-end run

Run on 2026-12-05 on Ubuntu 26.04.1 LTS, kernel 7.0.0-44-generic, built with rustc 1.100.0
(0ef1bc386 2026-11-09). The run used the release build of `statsbard` (3,566,328 bytes) from
`feature/battery-network-ipc` at `4023c23` (Tasks 1–7 committed), from
[the Plan 05a plan](../plans/2026-12-05-rust-statsbar-05a-battery-network-ipc.md).

No desktop `statsbard` was running. Each run launched `target/release/statsbard` inside a private
`dbus-run-session` (with a minimal stand-in `org.kde.StatusNotifierWatcher`) and throwaway
`XDG_RUNTIME_DIR` (mode 0700) and `XDG_CONFIG_HOME`, while leaving `DBUS_SYSTEM_BUS_ADDRESS` unset
so the host's real NetworkManager and `power-profiles-daemon` on the system bus were exercised live.
Personal identifiers (MAC address, Wi-Fi SSID, battery serial, LAN/gateway/DNS addresses, and public IPv4/IPv6 addresses) are
masked below.

## Results

| Check | Expected | Observed |
|---|---|---|
| Gates | `./scripts/check.sh` passes | Exit 0: 408 Rust tests passed, 0 failed, 1 ignored; `core purity: ok`; extension JS tests (`clicks: all 16 passed`, `hooks: all 13 passed`, `install-extension: all passed`) |
| Audit | No vulnerability | `cargo audit` (0.23.0) exit 0, 0 vulnerabilities; 4 allowed warnings (the 3 unmaintained `zvariant`/`zbus_names`/`zvariant_derive` advisories of Plan 03b plus `pin-project-lite` 0.2.17 yanked) |
| Release build & tree | Release workspace builds `--locked`; no `gtk`, `gdk`, or `tokio` in `statsbard` | `cargo build --workspace --release --locked` exited 0; `cargo tree -p statsbard -e normal` printed 253 lines, none naming `gtk`, `gdk`, or `tokio` |
| Handshake v1 / v2 | `{"protocol":2}` accepted; `{"protocol":1}` rejected with `version_mismatch` | `{"protocol":1}` received `{"protocol":2}` followed by `{"type":"error","reason":"version_mismatch","message":"statsbard speaks protocol 2, not 1; restart StatsBar"}`; `{"protocol":2}` received `{"protocol":2}` and accepted subscriptions |
| Battery page | `Event::Battery` within 1 s matching `BAT0/uevent`, `ucsi-source-psy-USBC000:001/uevent`, and `dell_smm` | Received in `0.945 s`: `percent: 78`, `status: "discharging"`, `voltage_volts: 7.878`, `power_watts: 7.40532` (7.878 V × 0.940 A), `estimate: {"kind":"to_empty","minutes":288}` (4512 / 940 × 60), `health_percent: 64.85`, `full_mah: 5803`, `design_mah: 8948`, `cycles: null` (`CYCLE_COUNT=0`), `adapter_online: false`; `identity`: `SMP` / `DELL C5GV285` / `<serial>` / `Li-poly`; `adapter`: `online: false`, `voltage_volts: 5.0`, `current_amps: null`, `max_watts: null`, `usb_type: "C"` (`[C] PD PD_PPS`); `fan`: `rpm: 3473`, `min_rpm: 0`, `max_rpm: 5300` — exact match to `BAT0/uevent`, UCSI `uevent`, and `hwmon6` (`dell_smm`) read alongside |
| Network page | `Event::Network` matching `nmcli device show wlo1` and `/proc/net/wireless`, with non-null `ping` and `public_ip` | First event at `0.01 s` (`ping: null`, `public_ip: null`, `public_ip_enabled: true`); populated event at `4.02 s`: `interface: "wlo1"`, `kind: "wifi"`, `mac: "<masked>"`, `ipv4: "<masked>"`, `ipv6: "<masked>/64 addr"`, `gateway: "<masked>"`, `dns: ["<masked>", "<masked>"]` — exact match to `nmcli device show wlo1`. `wifi`: `ssid: "<masked>"`, `signal_percent: 73`, `signal_dbm: -53` (matches `/proc/net/wireless` `-53.`), `frequency_mhz: 5240`, `band: "ghz5"`, `channel: 48`, `bitrate_mbps: 1733.3`. `ping`: `mean_ms: 56.70`, `jitter_ms: 0.37`. `public_ip`: valid IPv4 (`<masked>`), valid IPv6 (`<masked>`), `country_code: "VN"` |
| `public_ip = false` | `public_ip` stays `null` and `public_ip_enabled` is `false` | Second run with `[network]\npublic_ip = false`: after 4 events on `network`, `public_ip: null`, `public_ip_enabled: false`, while `ping` still populated (`mean_ms: 61.19`, `jitter_ms: 1.28`) |
| Non-blocking worker | Public-IP & ping fetch do not delay CPU page ticks | Subscribed to `cpu` and `network` concurrently while public-IP + ping ran: 5 `cpu` events arrived with gaps `[0.993, 1.010, 1.003, 1.001]` s. Stalled-worker non-blocking and coalescing are also pinned in `crates/daemon/tests/worker.rs` |
| Threads | At most 5 threads per invariant | `ps -T -p <pid> -o tid=,comm=` reported 5 threads idle, active, and post-unsubscribe: `statsbard` (main), `async-io`, `blocking-1`, `statsbard` (`ksni`), `statsbar-worker` |
| Memory (PSS) | Recorded against Plan 04a's 3285 kB idle and 15 MB budget | Idle (before TLS fetch): `Pss: 3781 kB`. Active and post-unsubscribe (after `ureq`/`rustls` public-IP fetch): `Pss: 5274 kB` |

## Commands

```bash
./scripts/check.sh
cargo audit
cargo build --workspace --release --locked
cargo tree -p statsbard -e normal | grep -iE 'gtk|gdk|tokio'
nmcli device show wlo1
cat /sys/class/power_supply/BAT0/uevent
cat /sys/class/power_supply/ucsi-source-psy-USBC000:001/uevent
cat /sys/class/hwmon/hwmon6/fan1_{input,min,max,target}
cat /proc/net/wireless
# Inside private XDG_RUNTIME_DIR (0700), XDG_CONFIG_HOME, and dbus-run-session
# (with host system bus intact and a stand-in org.kde.StatusNotifierWatcher):
./target/release/statsbard
ps -T -p <pid> -o tid=,comm=
grep Pss /proc/<pid>/smaps_rollup
```

## Not seen live

1. **USB-C PD charger plugged in.** The laptop was running on battery during the run (`AC/uevent`
   `POWER_SUPPLY_ONLINE=0`, UCSI `POWER_SUPPLY_ONLINE=0`, `CURRENT_MAX=0`), so `adapter.online`
   was `false` and `max_watts`/`current_amps` were `null`. Online PD parsing (`max_watts`,
   `voltage_volts`, `current_amps`, `usb_type`) is covered by unit tests in `crates/core/tests/battery.rs`.
2. **Live network disconnect / default-route switch / IPv6-only route.** The host stayed on Wi-Fi
   (`wlo1`) throughout the run; disconnect, interface switch, and IPv6-only primary connection
   transitions are covered by NetworkManager watcher tests in `crates/daemon/tests/nm.rs` and core
   tests in `crates/core/tests/network.rs`.
3. **Live stalled public-IP endpoint.** The live run exercised real `api.ipify.org`, `api6.ipify.org`,
   and `ipinfo.io` responses without delaying concurrent 1 s CPU ticks; a deliberately stalled
   worker job holding its slot while the main loop continues is covered deterministically in
   `crates/daemon/tests/worker.rs`.
4. **Panel UI and GNOME click extension for Battery/Network.** Deferred to Plan 05b; this run
   verified the protocol v2 IPC stream directly with a socket client.
