//! The pages' figures and colours, from daemon events.

use statsbar_core::battery::{
    AdapterInfo, BatteryFigures, BatteryIdentity, ChargeStatus, Estimate,
};
use statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power};
use statsbar_core::cpu::CpuLoad;
use statsbar_core::fan::FanSpeed;
use statsbar_core::gpu::EngineUsage;
use statsbar_core::ipc::{
    BatteryPage, CpuPage, CpuProcess, GpuPage, MemoryPage, MemoryProcess, NetworkPage, ProcessInfo,
};
use statsbar_core::memory::{MemoryBuckets, Pressure};
use statsbar_core::network::{
    ConnectionKind, NetworkInfo, PingStats, PublicIp, WifiBand, WifiInfo,
};
use statsbar_core::system::Thermal;
use statsbar_core::throughput::Reading;
use statsbar_panel::view::{
    BluetoothView, DeviceRow, GPU_HISTORY_CAPACITY, GpuHistory, MISSING, QuitTarget, Row, Segment,
    THROUGHPUT_HISTORY_CAPACITY, ThroughputHistory, Tone, battery_view, bluetooth_view,
    country_flag, cpu_view, gpu_view, memory_view, network_view, pressure_tone, temperature_tone,
    thermal_tone, usage_tone,
};

const GIB: u64 = 1 << 30;

fn process(pid: u32, name: &str, can_quit: bool) -> ProcessInfo {
    ProcessInfo {
        pid,
        start_ticks: u64::from(pid) * 10,
        name: name.to_owned(),
        can_quit,
    }
}

fn first_cpu_page() -> CpuPage {
    CpuPage {
        model: None,
        load: None,
        temperature_c: None,
        thermal: None,
        core_temperatures_c: Vec::new(),
        frequency_mhz: None,
        load_per_cpu: None,
        uptime_seconds: None,
        power_saver: false,
        processes: None,
    }
}

fn full_cpu_page() -> CpuPage {
    CpuPage {
        model: Some("Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz".to_owned()),
        load: Some(CpuLoad {
            system_percent: 12.5,
            user_percent: 25.0,
            idle_percent: 62.5,
            per_core_busy: vec![50.0, 12.6],
        }),
        temperature_c: Some(57.0),
        thermal: Some(Thermal::Nominal),
        core_temperatures_c: vec![Some(56.0), Some(80.4)],
        frequency_mhz: Some(2345.6),
        load_per_cpu: Some([0.254, 0.3, 1.0]),
        uptime_seconds: Some(3_700.0),
        power_saver: false,
        processes: Some(vec![
            CpuProcess {
                process: process(42, "firefox", true),
                cpu_percent: 105.04,
            },
            CpuProcess {
                process: process(1, "systemd", false),
                cpu_percent: 0.0,
            },
        ]),
    }
}

#[test]
fn a_full_cpu_page_reads_as_upstream() {
    let view = cpu_view(&full_cpu_page());
    assert_eq!(
        view.subtitle.as_deref(),
        Some("Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz")
    );
    let [usage, temperature] = &view.rings;
    // Half-way values round away from zero.
    assert_eq!(usage.center, "38%");
    assert_eq!(usage.caption, "Usage");
    assert_eq!(
        usage.segments,
        [
            Segment {
                fraction: 0.125,
                tone: Tone::System
            },
            Segment {
                fraction: 0.25,
                tone: Tone::User
            },
        ]
    );
    assert_eq!(temperature.center, "57°");
    assert_eq!(
        temperature.segments,
        [Segment {
            fraction: 0.57,
            tone: Tone::Good
        }]
    );
    let details: Vec<_> = view
        .details
        .iter()
        .map(|row| (row.label, row.value.as_str(), row.dot))
        .collect();
    assert_eq!(
        details,
        [
            ("System", "13%", Some(Tone::System)),
            ("User", "25%", Some(Tone::User)),
            ("Idle", "63%", Some(Tone::Dim)),
            ("Thermal", "Nominal", Some(Tone::Good)),
            ("Load avg / core (1/5/15m)", "0.25 / 0.30 / 1.00", None),
            ("Uptime", "1 hour, 1 minute", None),
        ]
    );
    assert_eq!(view.cores.len(), 2);
    assert_eq!(view.cores[0].busy, 0.5);
    assert_eq!(view.cores[0].busy_text, "50%");
    // Quiet below 75 °C, the ring's colours above it.
    assert_eq!(
        view.cores[0].temperature,
        Some(("56°".to_owned(), Tone::Dim))
    );
    assert_eq!(
        view.cores[1].temperature,
        Some(("80°".to_owned(), Tone::Warning))
    );
    let frequency = view.frequency.unwrap();
    assert_eq!(
        (frequency.label, frequency.value.as_str()),
        ("All cores", "2346 MHz")
    );
    let processes = view.processes.unwrap();
    assert_eq!(processes[0].name, "firefox");
    assert_eq!(processes[0].value, "105.0%");
    assert_eq!(
        processes[0].quit,
        Some(QuitTarget {
            pid: 42,
            start_ticks: 420,
            name: "firefox".to_owned()
        })
    );
    assert_eq!(processes[1].value, "0.0%");
    assert_eq!(processes[1].quit, None);
}

#[test]
fn the_first_cpu_page_shows_dashes_and_reading() {
    let view = cpu_view(&first_cpu_page());
    assert_eq!(view.subtitle, None);
    for ring in &view.rings {
        assert_eq!(ring.center, MISSING);
        assert!(ring.segments.is_empty());
    }
    let values: Vec<_> = view
        .details
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        values,
        [
            ("System", MISSING),
            ("User", MISSING),
            ("Idle", MISSING),
            ("Thermal", MISSING),
            ("Uptime", MISSING),
        ]
    );
    assert_eq!(view.details[3].dot, Some(Tone::Dim));
    assert!(view.cores.is_empty());
    assert_eq!(view.frequency, None);
    assert_eq!(view.processes, None);
}

#[test]
fn power_saver_adds_its_row_before_the_load() {
    let page = CpuPage {
        power_saver: true,
        ..full_cpu_page()
    };
    let labels: Vec<_> = cpu_view(&page)
        .details
        .iter()
        .map(|row| row.label)
        .collect();
    assert_eq!(labels[4], "Power saver");
    assert_eq!(cpu_view(&page).details[4].value, "On");
    assert_eq!(labels[5], "Load avg / core (1/5/15m)");
}

#[test]
fn a_core_without_a_sensor_or_past_the_list_has_no_temperature() {
    let page = CpuPage {
        core_temperatures_c: vec![None],
        ..full_cpu_page()
    };
    let view = cpu_view(&page);
    assert_eq!(view.cores[0].temperature, None);
    assert_eq!(view.cores[1].temperature, None);
}

#[test]
fn a_reading_past_full_scale_fills_the_ring_and_no_more() {
    let page = CpuPage {
        temperature_c: Some(105.0),
        ..full_cpu_page()
    };
    let view = cpu_view(&page);
    assert_eq!(view.rings[1].center, "105°");
    assert_eq!(
        view.rings[1].segments,
        [Segment {
            fraction: 1.0,
            tone: Tone::Bad
        }]
    );
}

#[test]
fn temperature_tones_change_at_75_and_90() {
    assert_eq!(temperature_tone(74.9), Tone::Good);
    assert_eq!(temperature_tone(75.0), Tone::Warning);
    assert_eq!(temperature_tone(89.9), Tone::Warning);
    assert_eq!(temperature_tone(90.0), Tone::Bad);
}

#[test]
fn every_level_has_its_tone_and_missing_psi_is_dim() {
    assert_eq!(thermal_tone(Thermal::Nominal), Tone::Good);
    assert_eq!(thermal_tone(Thermal::Fair), Tone::Warning);
    assert_eq!(thermal_tone(Thermal::Serious), Tone::Warning);
    assert_eq!(thermal_tone(Thermal::Critical), Tone::Bad);
    assert_eq!(pressure_tone(None), Tone::Dim);
    assert_eq!(pressure_tone(Some(Pressure::Normal)), Tone::Good);
    assert_eq!(pressure_tone(Some(Pressure::Warning)), Tone::Warning);
    assert_eq!(pressure_tone(Some(Pressure::Critical)), Tone::Bad);
}

#[test]
fn usage_tones_change_at_70_and_85() {
    assert_eq!(usage_tone(69.9), Tone::Good);
    assert_eq!(usage_tone(70.0), Tone::Warning);
    assert_eq!(usage_tone(84.9), Tone::Warning);
    assert_eq!(usage_tone(85.0), Tone::Bad);
}

fn memory_page(compressed: u64, pressure: Option<Pressure>) -> MemoryPage {
    MemoryPage {
        buckets: MemoryBuckets {
            total: 16 * GIB,
            app: 6 * GIB,
            kernel: 2 * GIB,
            cached: 4 * GIB,
            free: 4 * GIB,
            swap_used: GIB / 2,
            compressed,
        },
        pressure,
        processes: Some(vec![MemoryProcess {
            process: process(7, "code", true),
            bytes: 300 * (1 << 20),
        }]),
    }
}

#[test]
fn a_memory_page_reads_as_upstream() {
    let view = memory_view(&memory_page(GIB, Some(Pressure::Normal)));
    assert_eq!(view.subtitle, "16.00 GB total");
    let [pressure, usage] = &view.rings;
    assert_eq!(pressure.center, "Normal");
    assert_eq!(pressure.center_tone, Some(Tone::Good));
    // (kernel + zswap) / total.
    assert_eq!(
        pressure.segments,
        [Segment {
            fraction: 3.0 / 16.0,
            tone: Tone::Good
        }]
    );
    assert_eq!(usage.center, "50%");
    assert_eq!(
        usage.segments,
        [Segment {
            fraction: 0.5,
            tone: Tone::Good
        }]
    );
    assert_eq!(view.used, "8.00 GB");
    let bar: Vec<_> = view
        .bar
        .iter()
        .map(|segment| (segment.tone, segment.fraction))
        .collect();
    assert_eq!(
        bar,
        [
            (Tone::App, 0.375),
            (Tone::Kernel, 0.125),
            (Tone::Cached, 0.25),
            (Tone::Free, 0.25)
        ]
    );
    let details: Vec<_> = view
        .details
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("App", "6.00 GB"),
            ("Kernel", "2.00 GB"),
            ("Cached", "4.00 GB"),
            ("Free", "4.00 GB"),
            ("Compressed", "1.00 GB"),
            ("Swap", "0.50 GB"),
        ]
    );
    let processes = view.processes.unwrap();
    assert_eq!(
        (processes[0].name.as_str(), processes[0].value.as_str()),
        ("code", "300 MB")
    );
    assert_eq!(processes[0].quit.as_ref().map(|target| target.pid), Some(7));
}

#[test]
fn without_zswap_or_psi_the_row_is_left_out_and_pressure_is_a_dash() {
    let view = memory_view(&memory_page(0, None));
    assert!(view.details.iter().all(|row| row.label != "Compressed"));
    assert_eq!(view.rings[0].center, MISSING);
    assert_eq!(view.rings[0].center_tone, Some(Tone::Dim));
    assert_eq!(view.rings[0].segments[0].tone, Tone::Dim);
}

#[test]
fn an_unknown_total_gives_empty_fractions() {
    let page = MemoryPage {
        buckets: MemoryBuckets::default(),
        pressure: None,
        processes: None,
    };
    let view = memory_view(&page);
    assert!(view.bar.iter().all(|segment| segment.fraction == 0.0));
    assert_eq!(view.rings[1].center, "0%");
    assert_eq!(view.processes, None);
}

#[test]
fn country_flag_converts_valid_alpha2_and_rejects_invalid() {
    assert_eq!(country_flag("US").as_deref(), Some("🇺🇸"));
    assert_eq!(country_flag("vn").as_deref(), Some("🇻🇳"));
    assert_eq!(country_flag(" jp ").as_deref(), Some("🇯🇵"));
    for bad in ["", "U", "USA", "12", "V1", "🇻🇳", "  "] {
        assert_eq!(country_flag(bad), None, "expected None for {bad:?}");
    }
}

#[test]
fn throughput_history_caps_at_60_and_tracks_scale_max() {
    let mut history = ThroughputHistory::new();
    assert_eq!(history.samples().len(), 0);
    assert_eq!(history.scale_max(), 1000.0);

    for i in 0..70 {
        history.record(Some("wlan0"), f64::from(i) * 100.0, 50.0);
    }
    assert_eq!(history.samples().len(), THROUGHPUT_HISTORY_CAPACITY);
    let samples: Vec<_> = history.samples().collect();
    assert_eq!(samples.first(), Some(&(1000.0, 50.0)));
    assert_eq!(samples.last(), Some(&(6900.0, 50.0)));
    assert_eq!(history.scale_max(), 6900.0);

    history.clear();
    assert_eq!(history.samples().len(), 0);
    assert_eq!(history.scale_max(), 1000.0);
}

#[test]
fn throughput_history_resets_on_interface_change_and_disconnect() {
    let mut history = ThroughputHistory::new();
    history.record(Some("wlan0"), 5000.0, 1000.0);
    history.record(Some("wlan0"), 6000.0, 2000.0);
    assert_eq!(history.samples().len(), 2);

    // Switching interface clears prior history and starts with the new sample.
    history.record(Some("eth0"), 2500.0, 500.0);
    assert_eq!(history.samples().collect::<Vec<_>>(), vec![(2500.0, 500.0)]);
    assert_eq!(history.scale_max(), 2500.0);

    // Disconnecting clears the buffer and keeps it empty.
    history.record(None, 9999.0, 9999.0);
    assert_eq!(history.samples().len(), 0);
    assert_eq!(history.scale_max(), 1000.0);
}

#[test]
fn throughput_history_sanitizes_non_finite_and_negative_rates() {
    let mut history = ThroughputHistory::new();
    history.record(Some("wlan0"), f64::NAN, -50.0);
    history.record(Some("wlan0"), f64::INFINITY, f64::NEG_INFINITY);
    assert_eq!(
        history.samples().collect::<Vec<_>>(),
        vec![(0.0, 0.0), (0.0, 0.0)]
    );
    assert_eq!(history.scale_max(), 1000.0);
}

fn full_battery_page() -> BatteryPage {
    BatteryPage {
        figures: BatteryFigures {
            percent: 78,
            status: ChargeStatus::Discharging,
            estimate: Some(Estimate::ToEmpty { minutes: 185 }),
            power_watts: Some(12.34),
            health_percent: Some(84.6),
            full_mah: Some(4230),
            design_mah: Some(5000),
            voltage_volts: Some(11.425),
            cycles: Some(142),
            adapter_online: Some(false),
        },
        identity: BatteryIdentity {
            manufacturer: Some("BYD".to_owned()),
            model: Some("DELL 7FMXV".to_owned()),
            serial: Some("12345".to_owned()),
            technology: Some("Li-poly".to_owned()),
        },
        adapter: Some(AdapterInfo {
            online: true,
            max_watts: Some(65.0),
            voltage_volts: Some(20.0),
            current_amps: Some(3.25),
            usb_type: Some("PD".to_owned()),
        }),
        fan: Some(FanSpeed {
            rpm: 3100,
            min_rpm: 0,
            max_rpm: 5300,
        }),
    }
}

#[test]
fn a_full_battery_page_maps_rings_details_adapter_fan_and_identity() {
    let view = battery_view(&full_battery_page());
    assert_eq!(view.subtitle.as_deref(), Some("BYD DELL 7FMXV"));

    let [charge, health] = &view.rings;
    assert_eq!(charge.caption, "Charge");
    assert_eq!(charge.center, "78%");
    assert_eq!(
        charge.segments,
        [Segment {
            fraction: 0.78,
            tone: Tone::Good
        }]
    );
    assert_eq!(health.caption, "Health");
    assert_eq!(health.center, "85%");
    assert_eq!(
        health.segments,
        [Segment {
            fraction: 0.846,
            tone: Tone::Good
        }]
    );

    let details: Vec<_> = view
        .details
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("Status", "Discharging"),
            ("Time left", "3h 05m"),
            ("Power", "12.3 W"),
            ("Capacity", "4230 / 5000 mAh"),
            ("Voltage", "11.43 V"),
            ("Cycles", "142"),
            ("Adapter", "Not connected"),
        ]
    );

    let adapter: Vec<_> = view
        .adapter
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        adapter,
        [
            ("Status", "Connected"),
            ("Type", "PD"),
            ("Max power", "65.0 W"),
            ("Voltage", "20.0 V"),
            ("Current", "3.25 A"),
        ]
    );

    let fan = view.fan.expect("fan view present");
    assert_eq!(fan.bar.len(), 1);
    assert_eq!(fan.bar[0].tone, Tone::User);
    assert!((fan.bar[0].fraction - (3100.0 / 5300.0)).abs() < 1e-9);
    let fan_rows: Vec<_> = fan
        .rows
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(fan_rows, [("Speed", "3100 RPM"), ("Range", "0 – 5300 RPM")]);

    let identity: Vec<_> = view
        .identity
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        identity,
        [
            ("Manufacturer", "BYD"),
            ("Model", "DELL 7FMXV"),
            ("Serial", "12345"),
            ("Technology", "Li-poly"),
        ]
    );
}

#[test]
fn battery_charge_ring_tones_follow_discharging_thresholds_only() {
    let mut page = full_battery_page();
    for (percent, status, expected) in [
        (15, ChargeStatus::Discharging, Tone::Bad),
        (16, ChargeStatus::Discharging, Tone::Warning),
        (30, ChargeStatus::Discharging, Tone::Warning),
        (31, ChargeStatus::Discharging, Tone::Good),
        (10, ChargeStatus::Charging, Tone::Good),
        (15, ChargeStatus::NotCharging, Tone::Good),
    ] {
        page.figures.percent = percent;
        page.figures.status = status;
        let view = battery_view(&page);
        assert_eq!(
            view.rings[0].segments[0].tone, expected,
            "percent={percent} status={status:?}"
        );
    }
}

#[test]
fn battery_health_ring_handles_missing_and_bands() {
    let mut page = full_battery_page();
    page.figures.health_percent = None;
    let missing = battery_view(&page);
    assert_eq!(missing.rings[1].center, MISSING);
    assert!(missing.rings[1].segments.is_empty());

    for (health, expected) in [
        (80.0, Tone::Good),
        (79.9, Tone::Warning),
        (60.0, Tone::Warning),
        (59.9, Tone::Bad),
    ] {
        page.figures.health_percent = Some(health);
        let view = battery_view(&page);
        assert_eq!(view.rings[1].segments[0].tone, expected, "health={health}");
    }

    // Non-finite health percentage produces a finite 0.0 ring fraction.
    page.figures.health_percent = Some(f64::NAN);
    let nan_view = battery_view(&page);
    assert_eq!(nan_view.rings[1].segments[0].fraction, 0.0);
}

#[test]
fn battery_page_without_optional_sections_leaves_them_empty() {
    let page = BatteryPage {
        figures: BatteryFigures {
            percent: 50,
            status: ChargeStatus::Charging,
            estimate: Some(Estimate::ToFull { minutes: 45 }),
            power_watts: None,
            health_percent: None,
            full_mah: None,
            design_mah: None,
            voltage_volts: None,
            cycles: None,
            adapter_online: Some(true),
        },
        identity: BatteryIdentity::default(),
        adapter: None,
        fan: None,
    };
    let view = battery_view(&page);
    assert_eq!(view.subtitle, None);
    assert!(view.adapter.is_empty());
    assert_eq!(view.fan, None);
    assert!(view.identity.is_empty());
    let details: Vec<_> = view
        .details
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        details,
        [
            ("Status", "Charging"),
            ("Time to full", "0h 45m"),
            ("Adapter", "Connected"),
        ]
    );
}

#[test]
fn battery_fan_over_max_rpm_clamps_to_full_bar_with_warning_tone() {
    let mut page = full_battery_page();
    page.fan = Some(FanSpeed {
        rpm: 6040,
        min_rpm: 0,
        max_rpm: 5300,
    });
    let fan = battery_view(&page).fan.unwrap();
    assert_eq!(
        fan.bar,
        [Segment {
            fraction: 1.0,
            tone: Tone::Warning
        }]
    );

    // Inverted or zero range falls back to 0.0 fraction with User tone.
    page.fan = Some(FanSpeed {
        rpm: 1200,
        min_rpm: 2000,
        max_rpm: 2000,
    });
    let fan = battery_view(&page).fan.unwrap();
    assert_eq!(
        fan.bar,
        [Segment {
            fraction: 0.0,
            tone: Tone::User
        }]
    );
}

fn full_wifi_network_page() -> NetworkPage {
    NetworkPage {
        info: Some(NetworkInfo {
            interface: "wlan0".to_owned(),
            kind: ConnectionKind::Wifi,
            mac: Some("AA:BB:CC:DD:EE:FF".to_owned()),
            ipv4: Some("192.168.1.42".to_owned()),
            ipv6: Some("2001:db8::42".to_owned()),
            gateway: Some("192.168.1.1".to_owned()),
            dns: vec!["1.1.1.1".to_owned(), "8.8.8.8".to_owned()],
            wifi: Some(WifiInfo {
                ssid: "HomeNet".to_owned(),
                signal_percent: Some(82),
                signal_dbm: Some(-53),
                frequency_mhz: Some(5180),
                band: Some(WifiBand::Ghz5),
                channel: Some(36),
                bitrate_mbps: Some(866.7),
            }),
        }),
        throughput: Reading {
            download_total: 2_500_000,
            upload_total: 500_000,
            download_rate: 1_250_000.0,
            upload_rate: 64_000.0,
        },
        ping: Some(PingStats {
            mean_ms: 14.24,
            jitter_ms: 1.86,
        }),
        public_ip: Some(PublicIp {
            ipv4: Some("203.0.113.5".to_owned()),
            ipv6: Some("2001:db8::1".to_owned()),
            country_code: Some("VN".to_owned()),
        }),
        public_ip_enabled: true,
    }
}

#[test]
fn a_full_wifi_network_page_maps_all_sections() {
    let view = network_view(&full_wifi_network_page());
    assert_eq!(view.subtitle, "wlan0 · Wi-Fi");

    let throughput: Vec<_> = view
        .throughput
        .iter()
        .map(|row| (row.label, row.value.as_str(), row.dot))
        .collect();
    assert_eq!(
        throughput,
        [
            ("Download", "1.2 MB/s", Some(Tone::User)),
            ("Upload", "64.0 KB/s", Some(Tone::Good)),
            ("Downloaded", "2.5 MB", None),
            ("Uploaded", "500.0 KB", None),
        ]
    );

    let wifi: Vec<_> = view
        .wifi
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        wifi,
        [
            ("Network", "HomeNet"),
            ("Signal", "82% (-53 dBm)"),
            ("Band", "5 GHz · Ch 36"),
            ("Link rate", "867 Mbps"),
        ]
    );

    let connection: Vec<_> = view
        .connection
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        connection,
        [
            ("Interface", "wlan0"),
            ("IPv4", "192.168.1.42"),
            ("IPv6", "2001:db8::42"),
            ("Gateway", "192.168.1.1"),
            ("DNS", "1.1.1.1, 8.8.8.8"),
            ("MAC", "AA:BB:CC:DD:EE:FF"),
        ]
    );

    let latency: Vec<_> = view
        .latency
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(latency, [("Latency", "14.2 ms"), ("Jitter", "1.9 ms")]);

    let public_ip: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        public_ip,
        [
            ("IPv4", "203.0.113.5"),
            ("IPv6", "2001:db8::1"),
            ("Country", "🇻🇳 VN"),
        ]
    );
}

#[test]
fn an_ethernet_ipv6_only_network_page_omits_wifi_and_ipv4() {
    let page = NetworkPage {
        info: Some(NetworkInfo {
            interface: "enp0s31f6".to_owned(),
            kind: ConnectionKind::Ethernet,
            mac: None,
            ipv4: None,
            ipv6: Some("2001:db8::99".to_owned()),
            gateway: Some("fe80::1".to_owned()),
            dns: Vec::new(),
            wifi: None,
        }),
        throughput: Reading::default(),
        ping: None,
        public_ip: None,
        public_ip_enabled: false,
    };
    let view = network_view(&page);
    assert_eq!(view.subtitle, "enp0s31f6 · Ethernet");
    assert!(view.wifi.is_empty());
    let connection: Vec<_> = view
        .connection
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        connection,
        [
            ("Interface", "enp0s31f6"),
            ("IPv6", "2001:db8::99"),
            ("Gateway", "fe80::1"),
        ]
    );
    let latency: Vec<_> = view
        .latency
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(latency, [("Latency", MISSING)]);
    assert!(view.public_ip.is_empty());
}

#[test]
fn a_disconnected_network_page_clears_connection_wifi_latency_and_public_ip() {
    let page = NetworkPage {
        info: None,
        throughput: Reading::default(),
        ping: None,
        public_ip: None,
        public_ip_enabled: true,
    };
    let view = network_view(&page);
    assert_eq!(view.subtitle, "Disconnected");
    assert!(view.wifi.is_empty());
    assert!(view.connection.is_empty());
    assert!(view.latency.is_empty());
    assert!(view.public_ip.is_empty());
}

#[test]
fn network_public_ip_states_disabled_loading_empty_and_loaded() {
    let mut page = full_wifi_network_page();

    // Disabled -> empty.
    page.public_ip_enabled = false;
    assert!(network_view(&page).public_ip.is_empty());

    // Enabled + None -> Reading…
    page.public_ip_enabled = true;
    page.public_ip = None;
    let view = network_view(&page);
    let loading: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(loading, [("Status", "Reading…")]);

    // Enabled + Some with all None -> Public IP: —
    page.public_ip = Some(PublicIp::default());
    let view = network_view(&page);
    let empty: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(empty, [("Public IP", MISSING)]);

    // Invalid country code falls back to raw code without flag.
    page.public_ip = Some(PublicIp {
        ipv4: None,
        ipv6: None,
        country_code: Some("ZZZ".to_owned()),
    });
    let view = network_view(&page);
    let raw_country: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(raw_country, [("Country", "ZZZ")]);

    // Whitespace-padded country code is trimmed; whitespace-only is skipped.
    page.public_ip = Some(PublicIp {
        ipv4: None,
        ipv6: None,
        country_code: Some(" US ".to_owned()),
    });
    let view = network_view(&page);
    let trimmed_country: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(trimmed_country, [("Country", "🇺🇸 US")]);

    page.public_ip = Some(PublicIp {
        ipv4: None,
        ipv6: None,
        country_code: Some("   ".to_owned()),
    });
    let view = network_view(&page);
    let blank_country: Vec<_> = view
        .public_ip
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(blank_country, [("Public IP", MISSING)]);
}

#[test]
fn network_wifi_signal_and_band_fallbacks() {
    let mut page = full_wifi_network_page();
    let info = page.info.as_mut().unwrap();
    info.kind = ConnectionKind::Other;
    info.wifi = Some(WifiInfo {
        ssid: "Cafe".to_owned(),
        signal_percent: Some(60),
        signal_dbm: None,
        frequency_mhz: Some(2412),
        band: None,
        channel: None,
        bitrate_mbps: None,
    });
    let view = network_view(&page);
    assert_eq!(view.subtitle, "wlan0");
    let wifi: Vec<_> = view
        .wifi
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        wifi,
        [("Network", "Cafe"), ("Signal", "60%"), ("Band", "2412 MHz"),]
    );

    let info = page.info.as_mut().unwrap();
    info.wifi = Some(WifiInfo {
        ssid: "Office".to_owned(),
        signal_percent: None,
        signal_dbm: Some(-70),
        frequency_mhz: None,
        band: Some(WifiBand::Ghz6),
        channel: None,
        bitrate_mbps: None,
    });
    let view = network_view(&page);
    let wifi: Vec<_> = view
        .wifi
        .iter()
        .map(|row| (row.label, row.value.as_str()))
        .collect();
    assert_eq!(
        wifi,
        [
            ("Network", "Office"),
            ("Signal", "-70 dBm"),
            ("Band", "6 GHz"),
        ]
    );
}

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
    assert_eq!(view.rings[0].center_tone, None);
    assert_eq!(view.rings[0].segments[0].tone, Tone::User);
    assert_eq!(view.rings[1].caption, "Video");
    assert_eq!(view.rings[1].center, "72%");
    assert_eq!(view.rings[1].center_tone, Some(Tone::Warning));
    assert_eq!(view.rings[1].segments[0].tone, Tone::Warning);
    assert_eq!(view.rings[2].caption, "Copy");
    assert_eq!(view.rings[2].center, "94%");
    assert_eq!(view.rings[2].center_tone, Some(Tone::Bad));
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
        assert_eq!(ring.center_tone, Some(Tone::Dim));
        assert!(ring.segments.is_empty());
    }
    assert_eq!(view.details[0].value, MISSING);
    assert_eq!(view.details[1].value, MISSING);
    assert_eq!(view.details[2].value, "0 bytes");
}

#[test]
fn gpu_view_tone_thresholds_and_partial_range() {
    let page = GpuPage {
        model: None,
        usage: Some(EngineUsage {
            render_percent: 69.9,
            video_percent: 70.0,
            copy_percent: 89.9,
        }),
        frequency_mhz: Some(400),
        min_frequency_mhz: Some(300),
        max_frequency_mhz: None,
        memory_bytes: 0,
    };
    let view = gpu_view(&page);
    assert_eq!(view.rings[0].segments[0].tone, Tone::User);
    assert_eq!(view.rings[0].center_tone, None);
    assert_eq!(view.rings[1].segments[0].tone, Tone::Warning);
    assert_eq!(view.rings[1].center_tone, Some(Tone::Warning));
    assert_eq!(view.rings[2].segments[0].tone, Tone::Warning);
    assert_eq!(view.rings[2].center_tone, Some(Tone::Warning));
    assert_eq!(view.details[1].value, MISSING);

    let hot = GpuPage {
        usage: Some(EngineUsage {
            render_percent: 90.0,
            video_percent: 0.0,
            copy_percent: 0.0,
        }),
        ..page
    };
    let hot_view = gpu_view(&hot);
    assert_eq!(hot_view.rings[0].segments[0].tone, Tone::Bad);
    assert_eq!(hot_view.rings[0].center_tone, Some(Tone::Bad));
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
    assert_eq!(view.rings[1].center, "0%");
    assert_eq!(view.rings[2].segments[0].fraction, 0.0);
    assert_eq!(view.rings[2].center, "0%");
}

#[test]
fn gpu_history_bounds_to_60_samples_and_clears() {
    let mut history = GpuHistory::new();
    for i in 0..75 {
        history.push(f64::from(i));
    }
    assert_eq!(history.usage().len(), GPU_HISTORY_CAPACITY);
    assert_eq!(history.usage().len(), 60);
    let samples: Vec<f64> = history.usage().samples().collect();
    assert_eq!(samples.first(), Some(&15.0));
    assert_eq!(samples.last(), Some(&74.0));
    history.clear();
    assert!(history.usage().is_empty());
}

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
