use statsbar_core::gpu::{
    EngineUsage, FdInfoClient, PciIdsLookup, PciLookupStep, format_pci_fallback, lookup_pci_device,
    parse_fdinfo, parse_pci_id_hex, total_memory_bytes,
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

#[test]
fn pci_ids_lookup_steps_through_comments_wrong_vendor_class_section_and_match() {
    let mut lookup = PciIdsLookup::new(0x8086, 0x3ea0);
    assert_eq!(lookup.step("# comment\n"), PciLookupStep::Continue);
    assert_eq!(lookup.step(""), PciLookupStep::Continue);
    assert_eq!(
        lookup.step("10de  NVIDIA Corporation\n"),
        PciLookupStep::Continue
    );
    assert_eq!(
        lookup.step("\t3ea0  Wrong Vendor Device\n"),
        PciLookupStep::Continue
    );
    assert_eq!(
        lookup.step("8086  Intel Corporation\n"),
        PciLookupStep::Continue
    );
    assert_eq!(
        lookup.step("\t1234  Other Intel Device\n"),
        PciLookupStep::Continue
    );
    assert_eq!(
        lookup.step("\t\t1028 3ea0  Subsystem Ignored\n"),
        PciLookupStep::Continue
    );
    assert_eq!(
        lookup.step("\t3ea0  WhiskeyLake-U GT2 [UHD Graphics 620]\r\n"),
        PciLookupStep::Found("WhiskeyLake-U GT2 [UHD Graphics 620]".to_owned())
    );

    // Leaving the matching vendor section terminates the search.
    let mut next_vendor = PciIdsLookup::new(0x8086, 0x9999);
    assert_eq!(
        next_vendor.step("8086  Intel Corporation"),
        PciLookupStep::Continue
    );
    assert_eq!(
        next_vendor.step("\t3ea0  WhiskeyLake-U GT2 [UHD Graphics 620]"),
        PciLookupStep::Continue
    );
    assert_eq!(next_vendor.step("8087  Other Vendor"), PciLookupStep::Done);

    // Reaching the PCI device classes section (`C `) terminates the search.
    let mut class_section = PciIdsLookup::new(0x1002, 0x3ea0);
    assert_eq!(
        class_section.step("8086  Intel Corporation"),
        PciLookupStep::Continue
    );
    assert_eq!(
        class_section.step("C 00  Unclassified device"),
        PciLookupStep::Done
    );
}
