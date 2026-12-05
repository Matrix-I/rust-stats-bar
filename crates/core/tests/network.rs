use statsbar_core::network::{
    ConnectionKind, NetworkInfo, NmRaw, NmWifiRaw, PingStats, PublicIp, RouteError, WifiBand,
    WifiInfo, default_route_interface, is_interface_name, parse_country_code,
    parse_proc_net_wireless, parse_public_ip_reply, ping_stats, wifi_band_and_channel,
};

const HEADER: &str =
    "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";

/// `/proc/net/route` on this laptop on 2026-11-19.
fn this_laptop() -> String {
    format!(
        "{HEADER}wlo1\t00000000\t0164A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\n\
         wlo1\t0064A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n"
    )
}

fn default_route(interface: &str, flags: &str, metric: u32) -> String {
    format!("{interface}\t00000000\t0164A8C0\t{flags}\t0\t0\t{metric}\t00000000\t0\t0\t0\n")
}

fn interface(text: &str) -> Result<Option<String>, RouteError> {
    default_route_interface(text)
}

#[test]
fn finds_this_laptops_default_route() {
    assert_eq!(interface(&this_laptop()), Ok(Some("wlo1".to_owned())));
}

#[test]
fn the_lowest_metric_wins() {
    let text = format!(
        "{HEADER}{}{}",
        default_route("wlo1", "0003", 600),
        default_route("eno2", "0003", 100)
    );
    assert_eq!(interface(&text), Ok(Some("eno2".to_owned())));
}

#[test]
fn a_tie_goes_to_the_first_line() {
    let text = format!(
        "{HEADER}{}{}",
        default_route("eno2", "0003", 100),
        default_route("wlo1", "0003", 100)
    );
    assert_eq!(interface(&text), Ok(Some("eno2".to_owned())));
}

#[test]
fn a_route_that_is_not_up_is_ignored() {
    let text = format!(
        "{HEADER}{}{}",
        default_route("eno2", "0002", 100),
        default_route("wlo1", "0003", 600)
    );
    assert_eq!(interface(&text), Ok(Some("wlo1".to_owned())));
}

#[test]
fn no_default_route_or_an_empty_table_is_none() {
    let subnet_only =
        format!("{HEADER}wlo1\t0064A8C0\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0\n");
    for text in ["", HEADER, subnet_only.as_str()] {
        assert_eq!(interface(text), Ok(None), "{text:?}");
    }
}

#[test]
fn a_malformed_line_is_an_error_naming_it() {
    let bad_hex = format!(
        "{HEADER}{}wlo1\tZZ\t0\t0003\t0\t0\t600\t00000000\n",
        default_route("eno2", "0003", 100)
    );
    assert_eq!(interface(&bad_hex), Err(RouteError { line: 3 }));
    let short = format!("{HEADER}wlo1\t00000000\t0\n");
    assert_eq!(interface(&short), Err(RouteError { line: 2 }));
    assert_eq!(
        RouteError { line: 2 }.to_string(),
        "proc/net/route line 2 is malformed"
    );
}

#[test]
fn an_interface_name_that_could_escape_sys_class_net_is_an_error() {
    let text = format!("{HEADER}{}", default_route("..", "0003", 100));
    assert_eq!(interface(&text), Err(RouteError { line: 2 }));
}

#[test]
fn interface_names_follow_the_kernels_rules() {
    for name in ["wlo1", "eno2", "wwp0s20f0u5i12", "a-b_c.d"] {
        assert!(is_interface_name(name), "{name}");
    }
    for name in [
        "",
        ".",
        "..",
        "a/b",
        "a:b",
        "a b",
        "sixteen-chars-xx",
        "wlö1",
    ] {
        assert!(!is_interface_name(name), "{name}");
    }
}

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
        hw_address: Some("5C:80:B6:E0:D2:0B".to_owned()),
        ipv4_addresses: vec!["192.168.100.169".to_owned()],
        ipv4_gateway: Some("192.168.100.1".to_owned()),
        ipv4_dns: vec!["192.168.100.1".to_owned()],
        ipv6_addresses: vec![
            "fe80::21c3:325f:8bc9:3a85".to_owned(),
            "2405:4802:9133:50a0::4".to_owned(),
        ],
        ipv6_gateway: Some("fe80::1".to_owned()),
        ipv6_dns: vec!["fd00:db80::1".to_owned()],
        wifi: Some(NmWifiRaw {
            ssid: b"Mia".to_vec(),
            frequency_mhz: Some(5240),
            strength_percent: Some(72),
            bitrate_kbps: Some(1_733_300),
        }),
    };
    let info = NetworkInfo::from_nm(&wifi).expect("wifi info");
    assert_eq!(info.kind, ConnectionKind::Wifi);
    assert_eq!(info.ipv4.as_deref(), Some("192.168.100.169"));
    assert_eq!(info.ipv6.as_deref(), Some("2405:4802:9133:50a0::4"));
    assert_eq!(info.gateway.as_deref(), Some("192.168.100.1"));
    assert_eq!(info.dns, vec!["192.168.100.1", "fd00:db80::1"]);
    assert_eq!(
        info.wifi,
        Some(WifiInfo {
            ssid: "Mia".to_owned(),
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
    assert_eq!(ping_stats(&[f64::INFINITY]), None);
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
    assert_eq!(
        parse_public_ip_reply("203.0.113.5\n").as_deref(),
        Some("203.0.113.5")
    );
    assert_eq!(
        parse_public_ip_reply(" 2001:db8::1 ").as_deref(),
        Some("2001:db8::1")
    );
    assert_eq!(parse_public_ip_reply(""), None);
    assert_eq!(parse_public_ip_reply("   \n"), None);
    assert_eq!(parse_public_ip_reply("not-an-ip"), None);
    assert_eq!(parse_public_ip_reply(&"1".repeat(65)), None);

    assert_eq!(parse_country_code("vn\n").as_deref(), Some("VN"));
    assert_eq!(parse_country_code("US").as_deref(), Some("US"));
    assert_eq!(parse_country_code(""), None);
    assert_eq!(parse_country_code("USA"), None);
    assert_eq!(parse_country_code("12"), None);
    assert_eq!(parse_country_code(&"A".repeat(65)), None);

    assert_eq!(
        PublicIp::default(),
        PublicIp {
            ipv4: None,
            ipv6: None,
            country_code: None,
        }
    );
}
