//! `statsbard::display`: Mutter `GetCurrentState` parsing, match rules, and `DisplayWatch`
//! against a stand-in `org.gnome.Mutter.DisplayConfig` on a private bus.

mod mock_display;

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures_lite::future;
use mock_display::{MockDisplay, logical, mode, monitor, state};
use statsbar_core::display::{Display, DisplayMode, EDID_BASE_LEN, LogicalMonitor, RawMonitor};
use statsbard::display::{CurrentState, DisplayWatch, OBJECT_PATH, parse_state, rules};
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
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("display-{}-{name}", std::process::id()));
        match fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => panic!("clearing {}: {error}", dir.display()),
        }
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
    edid[54 + 14] = (((width_mm >> 8) as u8 & 0x0F) << 4) | ((height_mm >> 8) as u8 & 0x0F);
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
            monitor("DP-1", None, vec![mode("bad", -1920, 1080, 60.0, true)]),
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
    let rules: Vec<String> = rules(TEST_DEST)
        .expect("build rules")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        rules,
        [
            "type='signal',sender='io.github.MatrixI.TestDisplayConfig',interface='org.gnome.Mutter.DisplayConfig',member='MonitorsChanged',path='/org/gnome/Mutter/DisplayConfig'",
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='io.github.MatrixI.TestDisplayConfig'",
        ]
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
            assert!(
                mock.connection
                    .release_name(TEST_DEST)
                    .await
                    .expect("release")
            );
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
            let ended = future::or(async { watch.next_change().await.is_none() }, async {
                async_io::Timer::after(LIMIT).await;
                false
            })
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
