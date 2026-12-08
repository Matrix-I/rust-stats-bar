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
    assert_close(edid_diagonal_inches(&laptop), 309.0_f64.hypot(173.0) / 25.4);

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
