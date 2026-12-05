use statsbar_readers::ping::{icmp_checksum, ping_host};
use std::time::Duration;

#[test]
fn icmp_checksum_matches_rfc_1071_echo_request() {
    let packet = [8u8, 0, 0, 0, 0x12, 0x34, 0x00, 0x01];
    let sum = icmp_checksum(&packet);
    let mut with_sum = packet;
    with_sum[2..4].copy_from_slice(&sum.to_be_bytes());
    assert_eq!(icmp_checksum(&with_sum), 0);

    // Odd-length payload pads trailing byte as high byte of a 16-bit word.
    let odd = [8u8, 0, 0, 0, 0x12, 0x34, 0x00, 0x01, 0xab];
    let odd_sum = icmp_checksum(&odd);
    let mut odd_with_sum = odd;
    odd_with_sum[2..4].copy_from_slice(&odd_sum.to_be_bytes());
    assert_eq!(icmp_checksum(&odd_with_sum), 0);
}

#[test]
fn ping_loopback_returns_bounded_stats() {
    let stats = ping_host("127.0.0.1", 2, Duration::from_secs(1))
        .expect("loopback ICMP should succeed on this host (ping_group_range allows it)")
        .expect("at least one loopback reply");
    assert!(stats.mean_ms >= 0.0 && stats.mean_ms < 500.0);
    assert!(stats.jitter_ms >= 0.0);
}

#[test]
fn ping_rejects_empty_host_and_zero_count() {
    assert!(ping_host("", 2, Duration::from_millis(100)).is_err());
    assert!(ping_host("   ", 2, Duration::from_millis(100)).is_err());
    assert_eq!(
        ping_host("127.0.0.1", 0, Duration::from_millis(100)).unwrap(),
        None
    );
}
