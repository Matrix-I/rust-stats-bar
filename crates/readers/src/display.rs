//! DRM sysfs EDID reader for attached displays.
//!
//! Reads only the 128-byte EDID base block from `<root>/sys/class/drm/card<N>-<connector>/edid`.
//! Connector names come from Mutter over D-Bus, so matching is done strictly against `read_dir`
//! entry names instead of interpolating the connector into a path.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use statsbar_core::display::{EDID_BASE_LEN, edid_diagonal_inches};

fn card_number_for_connector(dir_name: &str, connector: &str) -> Option<u32> {
    let rest = dir_name.strip_prefix("card")?;
    let (digits, tail) = rest.split_once('-')?;
    if tail != connector || digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn candidate_edid_paths(root: &Path, connector: &str) -> Vec<PathBuf> {
    if connector.is_empty() || connector.contains('/') || connector.contains('\0') {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
        return Vec::new();
    };
    let mut matches: Vec<(u32, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let card = card_number_for_connector(name.to_str()?, connector)?;
            Some((card, entry.path().join("edid")))
        })
        .collect();
    matches.sort_by_key(|(card, _)| *card);
    matches.into_iter().map(|(_, path)| path).collect()
}

fn read_base_block(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(EDID_BASE_LEN);
    file.take(EDID_BASE_LEN as u64).read_to_end(&mut buf).ok()?;
    (buf.len() == EDID_BASE_LEN).then_some(buf)
}

/// Returns the first readable 128-byte EDID base block for `connector` under
/// `<root>/sys/class/drm/card<N>-<connector>/edid`, in ascending numeric card order.
pub fn read_edid(root: &Path, connector: &str) -> Option<Vec<u8>> {
    candidate_edid_paths(root, connector)
        .into_iter()
        .find_map(|path| read_base_block(&path))
}

/// Computes the physical screen diagonal in inches for `connector` from DRM sysfs EDID.
/// Tries matching cards in ascending numeric order and returns the first valid diagonal.
pub fn read_edid_diagonal(root: &Path, connector: &str) -> Option<f64> {
    candidate_edid_paths(root, connector)
        .into_iter()
        .find_map(|path| read_base_block(&path).and_then(|bytes| edid_diagonal_inches(&bytes)))
}
