//! Intel `i915` DRM sysfs frequencies, PCI model lookup, and `/proc/<pid>/fdinfo` reader with a
//! 30-second PID cache.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

use statsbar_core::gpu::{FdInfoClient, format_pci_fallback, parse_fdinfo, parse_pci_id_hex};

use crate::procfile::Reopening;

/// How long the cached DRM PID list is reused before scanning all of `/proc` again.
pub const RESCAN_INTERVAL_NANOS: u64 = 30_000_000_000;
/// Cap per-fdinfo reads so a pathological file cannot allocate unbounded memory.
const MAX_FDINFO_BYTES: u64 = 8192;
const MAX_SYSFS_BYTES: u64 = 1024;
/// Upper bound on cached DRM PIDs to keep memory bounded.
const MAX_CACHED_PIDS: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuSample {
    pub model: Option<String>,
    pub clients: Vec<FdInfoClient>,
    pub frequency_mhz: Option<u32>,
    pub min_frequency_mhz: Option<u32>,
    pub max_frequency_mhz: Option<u32>,
}

pub struct GpuReader {
    proc: PathBuf,
    model: Option<String>,
    act_freq: Option<Reopening>,
    min_freq: Option<u32>,
    max_freq: Option<u32>,
    cached_pids: Vec<u32>,
    last_scan_nanos: Option<u64>,
}

impl GpuReader {
    /// Discovers the Intel `i915` (or first) DRM card under `root/sys/class/drm`, resolves its
    /// model name once from `root/usr/share/misc/pci.ids`, and prepares `/proc` for fdinfo scans.
    pub fn open(root: &Path) -> io::Result<GpuReader> {
        let proc = root.join("proc");
        if !proc.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} is not a directory", proc.display()),
            ));
        }
        let card = find_drm_card(root);
        let model = card.as_deref().and_then(|c| read_model(root, c));
        let act_freq = card
            .as_deref()
            .map(|c| Reopening::new(c.join("gt_act_freq_mhz")));
        let min_freq = card
            .as_deref()
            .and_then(|c| read_u32_file(&c.join("gt_min_freq_mhz")));
        let max_freq = card
            .as_deref()
            .and_then(|c| read_u32_file(&c.join("gt_max_freq_mhz")));

        Ok(GpuReader {
            proc,
            model,
            act_freq,
            min_freq,
            max_freq,
            cached_pids: Vec::new(),
            last_scan_nanos: None,
        })
    }

    /// Forces the next `read` to perform a full `/proc` scan instead of using `cached_pids`.
    pub fn force_rescan(&mut self) {
        self.last_scan_nanos = None;
    }

    /// PIDs currently known to hold a DRM descriptor, in ascending order.
    pub fn cached_pids(&self) -> &[u32] {
        &self.cached_pids
    }

    pub fn read(&mut self, now_nanos: u64) -> io::Result<GpuSample> {
        let needs_scan = self
            .last_scan_nanos
            .is_none_or(|last| now_nanos.saturating_sub(last) >= RESCAN_INTERVAL_NANOS);
        let clients = if needs_scan {
            let clients = self.full_scan()?;
            self.last_scan_nanos = Some(now_nanos);
            clients
        } else {
            self.cached_scan()
        };
        let frequency_mhz = self
            .act_freq
            .as_mut()
            .and_then(|file| file.read(|text| text.trim().parse::<u32>().ok()).ok());

        Ok(GpuSample {
            model: self.model.clone(),
            clients,
            frequency_mhz,
            min_frequency_mhz: self.min_freq,
            max_frequency_mhz: self.max_freq,
        })
    }

    fn full_scan(&mut self) -> io::Result<Vec<FdInfoClient>> {
        let mut by_client: HashMap<u64, FdInfoClient> = HashMap::new();
        let mut pids = Vec::new();
        for entry in fs::read_dir(&self.proc)? {
            let Ok(entry) = entry else {
                continue;
            };
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
            else {
                continue;
            };
            if scan_pid_fdinfo(&entry.path().join("fdinfo"), &mut by_client)
                && pids.len() < MAX_CACHED_PIDS
            {
                pids.push(pid);
            }
        }
        pids.sort_unstable();
        self.cached_pids = pids;
        Ok(by_client.into_values().collect())
    }

    fn cached_scan(&mut self) -> Vec<FdInfoClient> {
        let mut by_client: HashMap<u64, FdInfoClient> = HashMap::new();
        self.cached_pids.retain(|&pid| {
            let dir = self.proc.join(pid.to_string()).join("fdinfo");
            scan_pid_fdinfo(&dir, &mut by_client)
        });
        by_client.into_values().collect()
    }
}

/// Scans one `/proc/<pid>/fdinfo` directory, inserting unique DRM clients into `by_client`.
/// Returns `true` if the process currently holds at least one readable DRM descriptor.
fn scan_pid_fdinfo(fdinfo_dir: &Path, by_client: &mut HashMap<u64, FdInfoClient>) -> bool {
    let Ok(entries) = fs::read_dir(fdinfo_dir) else {
        return false;
    };
    let mut found = false;
    for entry in entries {
        let Ok(entry) = entry else {
            continue;
        };
        let Ok(text) = read_capped(&entry.path(), MAX_FDINFO_BYTES) else {
            continue;
        };
        if let Some(client) = parse_fdinfo(&text) {
            found = true;
            by_client.entry(client.client_id).or_insert(client);
        }
    }
    found
}

fn find_drm_card(root: &Path) -> Option<PathBuf> {
    let drm = root.join("sys/class/drm");
    let mut cards: Vec<PathBuf> = fs::read_dir(&drm)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("card"))
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path())
        .collect();
    cards.sort();
    if let Some(i915) = cards.iter().find(|card| {
        read_capped(&card.join("device/uevent"), MAX_SYSFS_BYTES)
            .ok()
            .is_some_and(|text| text.lines().any(|line| line.trim() == "DRIVER=i915"))
    }) {
        return Some(i915.clone());
    }
    cards.into_iter().next()
}

fn read_model(root: &Path, card: &Path) -> Option<String> {
    let vendor_text = read_capped(&card.join("device/vendor"), MAX_SYSFS_BYTES).ok()?;
    let device_text = read_capped(&card.join("device/device"), MAX_SYSFS_BYTES).ok()?;
    let vendor = parse_pci_id_hex(&vendor_text)?;
    let device = parse_pci_id_hex(&device_text)?;
    if let Some(name) = stream_pci_ids(&root.join("usr/share/misc/pci.ids"), vendor, device) {
        return Some(name);
    }
    Some(format_pci_fallback(vendor, device))
}

/// Streams `pci.ids` line-by-line so the ~1.6 MB database is never loaded whole into RAM.
fn stream_pci_ids(path: &Path, vendor_id: u16, device_id: u16) -> Option<String> {
    let file = File::open(path).ok()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut in_vendor = false;
    loop {
        line.clear();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed_end = line.trim_end_matches(['\r', '\n']);
        if trimmed_end.is_empty() || trimmed_end.starts_with('#') {
            continue;
        }
        if !trimmed_end.starts_with('\t') {
            if trimmed_end.starts_with("C ") {
                return None;
            }
            let Some(id_str) = trimmed_end.split_whitespace().next() else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(vendor) = u16::from_str_radix(id_str, 16) {
                    if in_vendor {
                        return None;
                    }
                    in_vendor = vendor == vendor_id;
                }
            }
            continue;
        }
        if in_vendor && !trimmed_end.starts_with("\t\t") {
            let rest = &trimmed_end[1..];
            let Some((id_str, name)) = rest.split_once(' ') else {
                continue;
            };
            if id_str.len() == 4 {
                if let Ok(device) = u16::from_str_radix(id_str, 16) {
                    if device == device_id {
                        let name = name.trim();
                        if !name.is_empty() {
                            return Some(name.to_owned());
                        }
                    }
                }
            }
        }
    }
}

fn read_u32_file(path: &Path) -> Option<u32> {
    read_capped(path, MAX_SYSFS_BYTES)
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
}

fn read_capped(path: &Path, limit: u64) -> io::Result<String> {
    let mut bytes = Vec::new();
    File::open(path)?.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
