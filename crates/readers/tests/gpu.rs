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
