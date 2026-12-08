mod support;

use statsbar_core::display::EDID_BASE_LEN;
use statsbar_readers::display::{DrmEdidIndex, read_edid, read_edid_diagonal};
use support::Tree;

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

fn valid_edid(width_mm: u16, height_mm: u16) -> [u8; EDID_BASE_LEN] {
    let mut edid = [0u8; EDID_BASE_LEN];
    edid[..8].copy_from_slice(&HEADER);
    edid[54] = 0x39;
    edid[55] = 0x37;
    edid[54 + 12] = (width_mm & 0xFF) as u8;
    edid[54 + 13] = (height_mm & 0xFF) as u8;
    edid[54 + 14] = (((width_mm >> 8) as u8 & 0x0F) << 4) | ((height_mm >> 8) as u8 & 0x0F);
    let sum = edid[..127].iter().copied().fold(0u8, u8::wrapping_add);
    edid[127] = 0u8.wrapping_sub(sum);
    edid
}

#[test]
fn reads_edid_and_diagonal_for_matching_connector_and_caps_at_base_block() {
    let tree = Tree::new("display_basic");
    let laptop = valid_edid(309, 173);
    let mut extended = Vec::with_capacity(4096);
    extended.extend_from_slice(&laptop);
    extended.resize(4096, 0xAA);

    tree.write("sys/class/drm/card1-eDP-1/edid", &extended);
    tree.write("sys/class/drm/card1-DP-1/edid", b"");
    tree.write("sys/class/drm/card1-DP-10/edid", valid_edid(597, 336));
    tree.write("sys/class/drm/version", "drm 1.1.0");

    let bytes = read_edid(&tree.root, "eDP-1").expect("reads eDP-1");
    assert_eq!(bytes.len(), EDID_BASE_LEN);
    assert_eq!(bytes.as_slice(), &laptop);

    let diag = read_edid_diagonal(&tree.root, "eDP-1").expect("diagonal");
    let expected = 309.0_f64.hypot(173.0) / 25.4;
    assert!((diag - expected).abs() < 1e-6, "got {diag}");

    // Empty DP-1 must not match card1-DP-10.
    assert_eq!(read_edid(&tree.root, "DP-1"), None);
    assert_eq!(read_edid_diagonal(&tree.root, "DP-1"), None);
    assert!(read_edid_diagonal(&tree.root, "DP-10").is_some());
}

#[test]
fn orders_cards_numerically_and_skips_empty_or_corrupt_entries() {
    let tree = Tree::new("display_multi_card");
    let edid_card2 = valid_edid(527, 296);
    let edid_card10 = valid_edid(597, 336);
    tree.write("sys/class/drm/card10-DP-1/edid", edid_card10);
    tree.write("sys/class/drm/card2-DP-1/edid", edid_card2);

    // card2 must sort before card10 numerically (not lexicographically).
    assert_eq!(
        read_edid(&tree.root, "DP-1").as_deref(),
        Some(edid_card2.as_slice())
    );

    // card0 has a 0-byte EDID; card1 has a corrupt 128-byte EDID; card2 has a valid EDID.
    tree.write("sys/class/drm/card0-HDMI-A-1/edid", b"");
    tree.write("sys/class/drm/card1-HDMI-A-1/edid", [0xFFu8; EDID_BASE_LEN]);
    tree.write("sys/class/drm/card2-HDMI-A-1/edid", edid_card2);
    // Ignored non-card entries.
    tree.write("sys/class/drm/cardx-HDMI-A-1/edid", edid_card10);
    tree.write("sys/class/drm/renderD128/edid", edid_card10);

    let diag = read_edid_diagonal(&tree.root, "HDMI-A-1").expect("falls through to card2");
    let expected = 527.0_f64.hypot(296.0) / 25.4;
    assert!((diag - expected).abs() < 1e-6, "got {diag}");
}

#[test]
fn handles_missing_drm_truncated_edid_and_invalid_connector_names() {
    let empty = Tree::new("display_missing");
    assert_eq!(read_edid(&empty.root, "eDP-1"), None);
    assert_eq!(read_edid_diagonal(&empty.root, "eDP-1"), None);

    let tree = Tree::new("display_invalid");
    tree.write("sys/class/drm/card1-eDP-1/edid", [0u8; 64]);
    assert_eq!(read_edid(&tree.root, "eDP-1"), None);

    tree.write("etc/passwd", valid_edid(309, 173));
    for bad in ["", "../etc/passwd", "eDP-1/edid", "eDP-1\0", "HDMI-A"] {
        assert_eq!(read_edid(&tree.root, bad), None, "bad connector {bad:?}");
        assert_eq!(
            read_edid_diagonal(&tree.root, bad),
            None,
            "bad connector {bad:?}"
        );
    }
}

#[test]
fn drm_edid_index_scans_once_and_resolves_multiple_connectors_in_card_order() {
    let missing = Tree::new("display_index_missing");
    let empty_index = DrmEdidIndex::scan(&missing.root);
    assert_eq!(empty_index.read_edid("eDP-1"), None);
    assert_eq!(empty_index.read_diagonal("eDP-1"), None);

    let tree = Tree::new("display_index_multi");
    let edid_laptop = valid_edid(309, 173);
    let edid_card2 = valid_edid(527, 296);
    let edid_card10 = valid_edid(597, 336);
    tree.write("sys/class/drm/card1-eDP-1/edid", edid_laptop);
    tree.write("sys/class/drm/card10-DP-1/edid", edid_card10);
    tree.write("sys/class/drm/card2-DP-1/edid", edid_card2);
    // card0 empty, card1 corrupt, card2 valid for HDMI-A-1.
    tree.write("sys/class/drm/card0-HDMI-A-1/edid", b"");
    tree.write("sys/class/drm/card1-HDMI-A-1/edid", [0xFFu8; EDID_BASE_LEN]);
    tree.write("sys/class/drm/card2-HDMI-A-1/edid", edid_card2);
    // Ignored entries.
    tree.write("sys/class/drm/cardx-DP-1/edid", edid_card10);
    tree.write("sys/class/drm/card1-/edid", edid_card10);
    tree.write("sys/class/drm/renderD128/edid", edid_card10);
    tree.write("etc/passwd", edid_laptop);

    let index = DrmEdidIndex::scan(&tree.root);

    // Multiple connectors resolved from the single scan.
    assert_eq!(
        index.read_edid("eDP-1").as_deref(),
        Some(edid_laptop.as_slice())
    );
    let edp_diag = index.read_diagonal("eDP-1").expect("eDP-1 diagonal");
    assert!((edp_diag - 309.0_f64.hypot(173.0) / 25.4).abs() < 1e-6);

    // Numeric card ordering: card2 before card10.
    assert_eq!(
        index.read_edid("DP-1").as_deref(),
        Some(edid_card2.as_slice())
    );
    let dp_diag = index.read_diagonal("DP-1").expect("DP-1 diagonal");
    assert!((dp_diag - 527.0_f64.hypot(296.0) / 25.4).abs() < 1e-6);

    // Falls through empty card0 and corrupt card1 to valid card2.
    let hdmi_diag = index.read_diagonal("HDMI-A-1").expect("HDMI-A-1 diagonal");
    assert!((hdmi_diag - 527.0_f64.hypot(296.0) / 25.4).abs() < 1e-6);

    // Invalid and unknown connector names return None.
    for bad in ["", "../etc/passwd", "eDP-1/edid", "eDP-1\0", "DP-2"] {
        assert_eq!(index.read_edid(bad), None, "bad connector {bad:?}");
        assert_eq!(index.read_diagonal(bad), None, "bad connector {bad:?}");
    }
}
