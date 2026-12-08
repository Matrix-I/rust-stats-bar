//! DRM sysfs EDID reader for attached displays.
//!
//! Reads only the 128-byte EDID base block from `<root>/sys/class/drm/card<N>-<connector>/edid`.
//! Connector names come from Mutter over D-Bus, so matching is done strictly against `read_dir`
//! entry names instead of interpolating the connector into a path.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use statsbar_core::display::{EDID_BASE_LEN, edid_diagonal_inches};

fn is_valid_connector(connector: &str) -> bool {
    !connector.is_empty() && !connector.contains('/') && !connector.contains('\0')
}

fn parse_card_connector(dir_name: &str) -> Option<(u32, &str)> {
    let rest = dir_name.strip_prefix("card")?;
    let (digits, connector) = rest.split_once('-')?;
    if digits.is_empty()
        || !is_valid_connector(connector)
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let card = digits.parse::<u32>().ok()?;
    Some((card, connector))
}

fn read_base_block(path: &Path) -> Option<Vec<u8>> {
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity(EDID_BASE_LEN);
    file.take(EDID_BASE_LEN as u64).read_to_end(&mut buf).ok()?;
    (buf.len() == EDID_BASE_LEN).then_some(buf)
}

/// Index of DRM connector EDID paths scanned once from `<root>/sys/class/drm`.
///
/// Connector names come from Mutter over D-Bus; keys are collected from `read_dir` entry names
/// rather than interpolated into filesystem paths, and each connector's paths are sorted in
/// ascending numeric card order.
#[derive(Debug, Default)]
pub struct DrmEdidIndex {
    by_connector: HashMap<String, Vec<PathBuf>>,
}

impl DrmEdidIndex {
    /// Scans `<root>/sys/class/drm` once and indexes all `card<N>-<connector>/edid` paths
    /// in ascending numeric card order per connector.
    pub fn scan(root: &Path) -> Self {
        let Ok(entries) = fs::read_dir(root.join("sys/class/drm")) else {
            return Self::default();
        };
        let mut grouped: HashMap<String, Vec<(u32, PathBuf)>> = HashMap::new();
        for entry in entries.filter_map(Result::ok) {
            let name = entry.file_name();
            let Some((card, connector)) = name.to_str().and_then(parse_card_connector) else {
                continue;
            };
            grouped
                .entry(connector.to_owned())
                .or_default()
                .push((card, entry.path().join("edid")));
        }
        let by_connector = grouped
            .into_iter()
            .map(|(connector, mut paths)| {
                paths.sort_by_key(|(card, _)| *card);
                (connector, paths.into_iter().map(|(_, path)| path).collect())
            })
            .collect();
        Self { by_connector }
    }

    fn paths(&self, connector: &str) -> &[PathBuf] {
        if !is_valid_connector(connector) {
            return &[];
        }
        self.by_connector.get(connector).map_or(&[], Vec::as_slice)
    }

    /// Returns the first readable 128-byte EDID base block for `connector`, in ascending
    /// numeric card order.
    pub fn read_edid(&self, connector: &str) -> Option<Vec<u8>> {
        self.paths(connector)
            .iter()
            .find_map(|path| read_base_block(path))
    }

    /// Computes the physical screen diagonal in inches for `connector`, trying matching
    /// cards in ascending numeric order and returning the first valid diagonal.
    pub fn read_diagonal(&self, connector: &str) -> Option<f64> {
        self.paths(connector)
            .iter()
            .find_map(|path| read_base_block(path).and_then(|bytes| edid_diagonal_inches(&bytes)))
    }
}

/// Returns the first readable 128-byte EDID base block for `connector` under
/// `<root>/sys/class/drm/card<N>-<connector>/edid`, in ascending numeric card order.
pub fn read_edid(root: &Path, connector: &str) -> Option<Vec<u8>> {
    if !is_valid_connector(connector) {
        return None;
    }
    DrmEdidIndex::scan(root).read_edid(connector)
}

/// Computes the physical screen diagonal in inches for `connector` from DRM sysfs EDID.
/// Tries matching cards in ascending numeric order and returns the first valid diagonal.
pub fn read_edid_diagonal(root: &Path, connector: &str) -> Option<f64> {
    if !is_valid_connector(connector) {
        return None;
    }
    DrmEdidIndex::scan(root).read_diagonal(connector)
}
