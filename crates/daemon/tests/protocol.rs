//! The wire format shared with `statsbar-panel`. It lives here because `statsbar-core` may not
//! take `serde_json`, not even for its tests.

use statsbar_core::bluetooth::{BluetoothState, ConnectedDevice, Power};
use statsbar_core::cpu::CpuLoad;
use statsbar_core::gpu::EngineUsage;
use statsbar_core::ipc::{
    CpuPage, CpuProcess, ErrorReason, Event, GpuPage, Hello, MemoryPage, MemoryProcess,
    PROTOCOL_VERSION, Page, ProcessInfo, Request,
};
use statsbar_core::memory::{MemoryBuckets, Pressure};
use statsbar_core::system::Thermal;

fn firefox() -> ProcessInfo {
    ProcessInfo {
        pid: 4242,
        start_ticks: 9001,
        name: "firefox".to_owned(),
        can_quit: true,
    }
}

fn json<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("serialises")
}

#[test]
fn the_first_line_names_protocol_1() {
    assert_eq!(PROTOCOL_VERSION, 4);
    assert_eq!(json(&Hello::current()), r#"{"protocol":4}"#);
}

#[test]
fn requests_have_these_exact_lines() {
    for (request, line) in [
        (
            Request::Subscribe { page: Page::Cpu },
            r#"{"type":"subscribe","page":"cpu"}"#,
        ),
        (
            Request::Subscribe { page: Page::Memory },
            r#"{"type":"subscribe","page":"memory"}"#,
        ),
        (Request::Unsubscribe, r#"{"type":"unsubscribe"}"#),
        (Request::Refresh, r#"{"type":"refresh"}"#),
    ] {
        assert_eq!(json(&request), line);
        assert_eq!(
            serde_json::from_str::<Request>(line).expect("parses"),
            request
        );
    }
}

#[test]
fn a_cpu_event_has_this_exact_line() {
    let event = Event::Cpu(CpuPage {
        model: Some("i5".to_owned()),
        load: Some(CpuLoad {
            system_percent: 10.0,
            user_percent: 20.5,
            idle_percent: 69.5,
            per_core_busy: vec![30.5],
        }),
        temperature_c: Some(84.0),
        thermal: Some(Thermal::Fair),
        core_temperatures_c: vec![None],
        frequency_mhz: Some(1900.0),
        load_per_cpu: Some([1.0, 0.5, 0.25]),
        uptime_seconds: Some(3600.0),
        power_saver: false,
        processes: Some(vec![CpuProcess {
            process: firefox(),
            cpu_percent: 12.5,
        }]),
    });
    let line = concat!(
        r#"{"type":"cpu","model":"i5","load":{"system_percent":10.0,"user_percent":20.5,"#,
        r#""idle_percent":69.5,"per_core_busy":[30.5]},"temperature_c":84.0,"thermal":"fair","#,
        r#""core_temperatures_c":[null],"frequency_mhz":1900.0,"load_per_cpu":[1.0,0.5,0.25],"#,
        r#""uptime_seconds":3600.0,"power_saver":false,"processes":[{"process":{"pid":4242,"#,
        r#""start_ticks":9001,"name":"firefox","can_quit":true},"cpu_percent":12.5}]}"#,
    );
    assert_eq!(json(&event), line);
    assert_eq!(serde_json::from_str::<Event>(line).expect("parses"), event);
}

#[test]
fn a_memory_event_has_this_exact_line() {
    let event = Event::Memory(MemoryPage {
        buckets: MemoryBuckets {
            total: 1000,
            app: 400,
            kernel: 150,
            cached: 300,
            free: 150,
            swap_used: 7,
            compressed: 100,
        },
        pressure: Some(Pressure::Warning),
        processes: Some(vec![MemoryProcess {
            process: firefox(),
            bytes: 4096,
        }]),
    });
    let line = concat!(
        r#"{"type":"memory","buckets":{"total":1000,"app":400,"kernel":150,"cached":300,"#,
        r#""free":150,"swap_used":7,"compressed":100},"pressure":"warning","processes":["#,
        r#"{"process":{"pid":4242,"start_ticks":9001,"name":"firefox","can_quit":true},"#,
        r#""bytes":4096}]}"#,
    );
    assert_eq!(json(&event), line);
    assert_eq!(serde_json::from_str::<Event>(line).expect("parses"), event);
}

#[test]
fn errors_have_these_exact_reasons() {
    for (reason, name) in [
        (ErrorReason::VersionMismatch, "version_mismatch"),
        (ErrorReason::BadRequest, "bad_request"),
        (ErrorReason::Busy, "busy"),
        (ErrorReason::HandshakeTimeout, "handshake_timeout"),
    ] {
        let event = Event::Error {
            reason,
            message: "why".to_owned(),
        };
        let line = format!(r#"{{"type":"error","reason":"{name}","message":"why"}}"#);
        assert_eq!(json(&event), line);
        assert_eq!(serde_json::from_str::<Event>(&line).expect("parses"), event);
    }
}

#[test]
fn unknown_fields_are_ignored() {
    let hello: Hello = serde_json::from_str(r#"{"protocol":4,"client":"x"}"#).expect("parses");
    assert_eq!(hello, Hello::current());
    let request: Request =
        serde_json::from_str(r#"{"type":"refresh","later":true}"#).expect("parses");
    assert_eq!(request, Request::Refresh);
    let request: Request =
        serde_json::from_str(r#"{"type":"subscribe","page":"cpu","later":1}"#).expect("parses");
    assert_eq!(request, Request::Subscribe { page: Page::Cpu });
}

#[test]
fn an_absent_optional_field_reads_as_none() {
    let line = r#"{"type":"cpu","core_temperatures_c":[],"power_saver":true}"#;
    let Event::Cpu(page) = serde_json::from_str(line).expect("parses") else {
        panic!("not a cpu event");
    };
    assert_eq!(
        (page.load, page.processes, page.thermal),
        (None, None, None)
    );
    assert!(page.power_saver);
}

#[test]
fn an_unknown_request_or_page_does_not_parse() {
    for line in [
        r#"{"type":"kill","pid":1}"#,
        r#"{"type":"subscribe","page":"unknown"}"#,
    ] {
        assert!(serde_json::from_str::<Request>(line).is_err(), "{line}");
    }
}

#[test]
fn battery_and_network_pages_round_trip_and_ignore_unknown_fields() {
    use statsbar_core::battery::{BatteryFigures, BatteryIdentity, ChargeStatus};
    use statsbar_core::fan::FanSpeed;
    use statsbar_core::ipc::{BatteryPage, NetworkPage};
    use statsbar_core::network::{PingStats, PublicIp};
    use statsbar_core::throughput::Reading;

    assert_eq!(
        serde_json::to_string(&Request::Subscribe {
            page: Page::Battery
        })
        .unwrap(),
        r#"{"type":"subscribe","page":"battery"}"#
    );
    assert_eq!(
        serde_json::to_string(&Request::Subscribe {
            page: Page::Network
        })
        .unwrap(),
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
    let parsed: Event = serde_json::from_str(&serde_json::to_string(&network).unwrap()).unwrap();
    assert_eq!(parsed, network);
}

#[test]
fn gpu_page_round_trips_and_ignores_unknown_fields() {
    let subscribe_line = r#"{"type":"subscribe","page":"gpu"}"#;
    let subscribe = Request::Subscribe { page: Page::Gpu };
    assert_eq!(json(&subscribe), subscribe_line);
    assert_eq!(
        serde_json::from_str::<Request>(subscribe_line).expect("parses"),
        subscribe
    );

    let gpu = Event::Gpu(GpuPage {
        model: Some("WhiskeyLake-U GT2 [UHD Graphics 620]".to_owned()),
        usage: Some(EngineUsage {
            render_percent: 12.5,
            video_percent: 45.0,
            copy_percent: 0.0,
        }),
        frequency_mhz: Some(800),
        min_frequency_mhz: Some(300),
        max_frequency_mhz: Some(1100),
        memory_bytes: 67_108_864,
    });
    let mut value: serde_json::Value = serde_json::from_str(&json(&gpu)).expect("serialises");
    assert_eq!(value["type"], "gpu");
    value["extra_future_field"] = serde_json::json!(true);
    let parsed: Event = serde_json::from_value(value).expect("parses");
    assert_eq!(parsed, gpu);

    let Event::Gpu(minimal) =
        serde_json::from_str(r#"{"type":"gpu","memory_bytes":0}"#).expect("parses")
    else {
        panic!("not a gpu event");
    };
    assert_eq!(
        (
            minimal.model,
            minimal.usage,
            minimal.frequency_mhz,
            minimal.min_frequency_mhz,
            minimal.max_frequency_mhz,
            minimal.memory_bytes,
        ),
        (None, None, None, None, None, 0)
    );
}

#[test]
fn a_bluetooth_event_has_this_exact_line() {
    let subscribe = Request::Subscribe {
        page: Page::Bluetooth,
    };
    assert_eq!(
        json(&subscribe),
        r#"{"type":"subscribe","page":"bluetooth"}"#
    );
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
    let off: Event =
        serde_json::from_str(r#"{"type":"bluetooth","power":"off","devices":[],"later":1}"#)
            .expect("unknown fields are ignored");
    assert_eq!(
        off,
        Event::Bluetooth(BluetoothState {
            power: Power::Off,
            devices: Vec::new(),
        })
    );
}
