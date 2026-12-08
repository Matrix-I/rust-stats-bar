//! What a page shows beyond its tray item's figures. Nothing here runs unless someone watches
//! that page, and closing it drops what it held.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use statsbar_core::battery::BatteryFigures;
use statsbar_core::cpu::CpuLoad;
use statsbar_core::fan::FanSpeed;
use statsbar_core::ipc::{
    BatteryPage, CpuPage, CpuProcess, MemoryPage, MemoryProcess, NetworkPage, Page, ProcessInfo,
};
use statsbar_core::memory::MemoryBuckets;
use statsbar_core::network::{NetworkInfo, PingStats, PublicIp};
use statsbar_core::process::{self, CpuSample, CpuUse};
use statsbar_core::system::Thermal;
use statsbar_core::throughput::Reading;
use statsbar_readers::battery::BatteryDetailsReader;
use statsbar_readers::cpu_details::CpuDetailsReader;
use statsbar_readers::network::WirelessSignalReader;
use statsbar_readers::pressure::PressureReader;
use statsbar_readers::processes::ProcessReader;

pub use statsbar_readers::cpu_details::Problem;

/// Rows in each table, as upstream.
const TOP_COUNT: usize = 6;
/// CPU time counts in 10 ms ticks, so a shorter interval mostly measures rounding.
const MIN_CPU_SCAN_NANOS: u64 = 500_000_000;
/// As upstream's memory table.
const MEMORY_SCAN_NANOS: u64 = 2_000_000_000;
const PUBLIC_IP_TTL_NANOS: u64 = 600_000_000_000;
const PING_INTERVAL_NANOS: u64 = 2_000_000_000;

/// The numbers only the kernel knows.
#[derive(Debug, Clone, Copy)]
pub struct System {
    pub own_uid: u32,
    pub page_size: u64,
    pub ticks_per_second: u64,
}

struct Cpu {
    details: CpuDetailsReader,
    previous: Option<(u64, Vec<CpuSample>)>,
    processes: Option<Vec<CpuProcess>>,
    failing: HashSet<&'static str>,
}

struct Memory {
    pressure: PressureReader,
    scanned_at: Option<u64>,
    processes: Option<Vec<MemoryProcess>>,
    failing: HashSet<&'static str>,
}

struct BatteryState {
    details: BatteryDetailsReader,
    failing: HashSet<&'static str>,
}

struct NetworkState {
    wireless: WirelessSignalReader,
    generation: u64,
    ping: Option<PingStats>,
    ping_requested_at: Option<u64>,
    public_ip: Option<PublicIp>,
    public_ip_fetched_at: Option<u64>,
    failing: HashSet<&'static str>,
}

/// Worker jobs requested while assembling a [`NetworkPage`] snapshot.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetworkWork {
    pub generation: u64,
    pub need_ping: bool,
    pub need_public_ip: bool,
}

pub struct Pages {
    root: PathBuf,
    ticks_per_second: u64,
    reader: ProcessReader,
    cpu: Option<Cpu>,
    memory: Option<Memory>,
    battery: Option<BatteryState>,
    network: Option<NetworkState>,
    next_net_generation: u64,
}

impl Pages {
    pub fn new(root: &Path, system: System) -> Pages {
        Pages {
            root: root.to_owned(),
            ticks_per_second: system.ticks_per_second,
            reader: ProcessReader::new(root, system.own_uid, system.page_size),
            cpu: None,
            memory: None,
            battery: None,
            network: None,
            next_net_generation: 1,
        }
    }

    /// The CPU page, and the problems that are new since the last call.
    pub fn cpu(
        &mut self,
        now_nanos: u64,
        load: Option<&CpuLoad>,
        power_saver: bool,
    ) -> (CpuPage, Vec<Problem>) {
        let cpu = self.cpu.get_or_insert_with(|| Cpu {
            details: CpuDetailsReader::new(&self.root),
            previous: None,
            processes: None,
            failing: HashSet::new(),
        });
        let (details, mut problems) = cpu.details.read();

        let rested = cpu
            .previous
            .as_ref()
            .is_none_or(|(at, _)| now_nanos.saturating_sub(*at) >= MIN_CPU_SCAN_NANOS);
        if rested {
            match self.reader.cpu_samples() {
                Ok(samples) => {
                    if let Some((at, previous)) = &cpu.previous {
                        let ranked = process::rank_by_cpu(
                            previous,
                            &samples,
                            now_nanos.saturating_sub(*at),
                            self.ticks_per_second,
                            TOP_COUNT,
                        );
                        cpu.processes = Some(label(&ranked, |pid| self.reader.identify(pid)));
                    }
                    cpu.previous = Some((now_nanos, samples));
                }
                Err(error) => problems.push(("processes", error)),
            }
        }

        let mut core_temperatures_c = details.core_celsius;
        if let Some(load) = load {
            // Different CPUs than the load's, for one sample after a hotplug: pair none of them.
            if load.per_core_busy.len() != core_temperatures_c.len() {
                core_temperatures_c = vec![None; load.per_core_busy.len()];
            }
        }
        let page = CpuPage {
            model: details.model,
            load: load.cloned(),
            temperature_c: details.package_celsius,
            thermal: details.package_celsius.map(Thermal::from_celsius),
            core_temperatures_c,
            frequency_mhz: details.frequency_mhz,
            load_per_cpu: details.load_per_cpu,
            uptime_seconds: details.uptime_seconds,
            power_saver,
            processes: cpu.processes.clone(),
        };
        (page, newly_failing(&mut cpu.failing, problems))
    }

    /// The Memory page, and the problems that are new since the last call.
    pub fn memory(&mut self, now_nanos: u64, buckets: MemoryBuckets) -> (MemoryPage, Vec<Problem>) {
        let memory = self.memory.get_or_insert_with(|| Memory {
            pressure: PressureReader::new(&self.root),
            scanned_at: None,
            processes: None,
            failing: HashSet::new(),
        });
        let mut problems = Vec::new();
        let pressure = memory
            .pressure
            .read()
            .map_err(|error| problems.push(("memory pressure", error)))
            .ok();

        let due = memory
            .scanned_at
            .is_none_or(|at| now_nanos.saturating_sub(at) >= MEMORY_SCAN_NANOS);
        if due {
            match self.reader.memory_samples() {
                Ok(samples) => {
                    memory.scanned_at = Some(now_nanos);
                    memory.processes = Some(
                        process::rank_by_memory(&samples, TOP_COUNT)
                            .iter()
                            .filter_map(|row| {
                                Some(MemoryProcess {
                                    process: self.reader.identify(row.pid)?,
                                    bytes: row.bytes,
                                })
                            })
                            .collect(),
                    );
                }
                Err(error) => problems.push(("processes", error)),
            }
        }

        let page = MemoryPage {
            buckets,
            pressure,
            processes: memory.processes.clone(),
        };
        (page, newly_failing(&mut memory.failing, problems))
    }

    /// The Battery page, and the problems that are new since the last call.
    pub fn battery(
        &mut self,
        figures: BatteryFigures,
        fan: Option<FanSpeed>,
    ) -> (BatteryPage, Vec<Problem>) {
        let state = self.battery.get_or_insert_with(|| BatteryState {
            details: BatteryDetailsReader::new(&self.root),
            failing: HashSet::new(),
        });
        let (identity, adapter, problems) = state.details.read();
        let page = BatteryPage {
            figures,
            identity,
            adapter,
            fan,
        };
        (page, newly_failing(&mut state.failing, problems))
    }

    /// The Network page, pending worker requests, and new problems since the last call.
    pub fn network(
        &mut self,
        now_nanos: u64,
        mut info: Option<NetworkInfo>,
        throughput: Reading,
        public_ip_enabled: bool,
    ) -> (NetworkPage, NetworkWork, Vec<Problem>) {
        let next_gen = &mut self.next_net_generation;
        let state = self.network.get_or_insert_with(|| {
            let generation = *next_gen;
            *next_gen += 1;
            NetworkState {
                wireless: WirelessSignalReader::new(&self.root),
                generation,
                ping: None,
                ping_requested_at: None,
                public_ip: None,
                public_ip_fetched_at: None,
                failing: HashSet::new(),
            }
        });
        let mut problems = Vec::new();
        let mut work = NetworkWork {
            generation: state.generation,
            need_ping: false,
            need_public_ip: false,
        };
        if let Some(info) = &mut info {
            if let Some(wifi) = &mut info.wifi {
                match state.wireless.read(&info.interface) {
                    Ok(dbm) => wifi.signal_dbm = dbm,
                    Err(error) => problems.push(("wireless signal", error)),
                }
            }
            // Wait for DHCP/SLAAC before probing ping or public IP so an Activating link does
            // not fail immediately and trigger the 10-minute public-IP cooldown.
            if info.ipv4.is_some() || info.ipv6.is_some() {
                let ping_due = state
                    .ping_requested_at
                    .is_none_or(|at| now_nanos.saturating_sub(at) >= PING_INTERVAL_NANOS);
                if ping_due {
                    state.ping_requested_at = Some(now_nanos);
                    work.need_ping = true;
                }
                if public_ip_enabled {
                    let ip_due = state
                        .public_ip_fetched_at
                        .is_none_or(|at| now_nanos.saturating_sub(at) >= PUBLIC_IP_TTL_NANOS);
                    if ip_due {
                        work.need_public_ip = true;
                    }
                }
            }
        }
        let public_ip = if public_ip_enabled {
            state.public_ip.clone()
        } else {
            None
        };
        let page = NetworkPage {
            info,
            throughput,
            ping: state.ping,
            public_ip,
            public_ip_enabled,
        };
        (page, work, newly_failing(&mut state.failing, problems))
    }

    /// Invalidates cached ping and public IP state after an interface or route change.
    pub fn on_interface_changed(&mut self) {
        self.next_net_generation += 1;
        if let Some(state) = &mut self.network {
            state.generation = self.next_net_generation;
            state.ping = None;
            state.ping_requested_at = None;
            state.public_ip = None;
            state.public_ip_fetched_at = None;
        }
    }

    /// Records a worker ping result when its generation still matches the active network page.
    pub fn record_ping(&mut self, generation: u64, stats: Option<PingStats>) -> bool {
        let Some(state) = &mut self.network else {
            return false;
        };
        if state.generation != generation {
            return false;
        }
        state.ping = stats;
        true
    }

    /// Records a worker public IP result when its generation still matches the active network page.
    pub fn record_public_ip(&mut self, generation: u64, now_nanos: u64, ip: PublicIp) -> bool {
        let Some(state) = &mut self.network else {
            return false;
        };
        if state.generation != generation {
            return false;
        }
        let any = ip.ipv4.is_some() || ip.ipv6.is_some() || ip.country_code.is_some();
        state.public_ip = any.then_some(ip);
        state.public_ip_fetched_at = Some(now_nanos);
        true
    }

    /// The page's Refresh: clears throttles so the next snapshot rescans or re-fetches.
    pub fn refresh(&mut self, page: Page) {
        match page {
            Page::Memory => {
                if let Some(memory) = &mut self.memory {
                    memory.scanned_at = None;
                }
            }
            Page::Network => {
                if let Some(net) = &mut self.network {
                    net.ping_requested_at = None;
                    net.public_ip_fetched_at = None;
                }
            }
            // The CPU table already follows every reading; battery details are static; GPU rescan
            // lives on `Readers`; Bluetooth's Refresh is `App::refresh` → `Daemon::sync_bluetooth`.
            Page::Cpu | Page::Battery | Page::Gpu | Page::Bluetooth => {}
        }
    }

    /// Nobody watches the page: its files close and its samples go.
    pub fn close(&mut self, page: Page) {
        match page {
            Page::Cpu => self.cpu = None,
            Page::Memory => self.memory = None,
            Page::Battery => self.battery = None,
            Page::Network => {
                self.next_net_generation += 1;
                self.network = None;
            }
            Page::Gpu | Page::Bluetooth => {}
        }
    }
}

/// Names the ranked processes, dropping those that exited or whose pid changed hands since the
/// scan.
fn label(
    ranked: &[CpuUse],
    mut identify: impl FnMut(u32) -> Option<ProcessInfo>,
) -> Vec<CpuProcess> {
    ranked
        .iter()
        .filter_map(|row| {
            let process = identify(row.pid)?;
            (process.start_ticks == row.start_ticks).then_some(CpuProcess {
                process,
                cpu_percent: row.percent,
            })
        })
        .collect()
}

/// The problems that were not failing last time, which are the ones worth logging.
fn newly_failing(failing: &mut HashSet<&'static str>, problems: Vec<Problem>) -> Vec<Problem> {
    let now: HashSet<&'static str> = problems.iter().map(|(what, _)| *what).collect();
    let new = problems
        .into_iter()
        .filter(|(what, _)| !failing.contains(what))
        .collect();
    *failing = now;
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn use_of(pid: u32, start_ticks: u64, percent: f64) -> CpuUse {
        CpuUse {
            pid,
            start_ticks,
            percent,
        }
    }

    fn info(pid: u32, start_ticks: u64) -> ProcessInfo {
        ProcessInfo {
            pid,
            start_ticks,
            name: format!("p{pid}"),
            can_quit: true,
        }
    }

    #[test]
    fn a_pid_that_changed_hands_since_the_scan_is_dropped() {
        let ranked = [
            use_of(1, 10, 90.0),
            use_of(2, 20, 80.0),
            use_of(3, 30, 70.0),
        ];
        // Pid 2 now belongs to a process that started later.
        let rows = label(&ranked, |pid| {
            Some(info(pid, if pid == 2 { 21 } else { pid as u64 * 10 }))
        });
        assert_eq!(
            rows,
            vec![
                CpuProcess {
                    process: info(1, 10),
                    cpu_percent: 90.0
                },
                CpuProcess {
                    process: info(3, 30),
                    cpu_percent: 70.0
                },
            ]
        );
    }

    #[test]
    fn a_process_that_exited_since_the_scan_is_dropped() {
        let ranked = [
            use_of(1, 10, 90.0),
            use_of(2, 20, 80.0),
            use_of(3, 30, 70.0),
        ];
        let rows = label(&ranked, |pid| {
            (pid != 2).then(|| info(pid, pid as u64 * 10))
        });
        assert_eq!(
            rows,
            vec![
                CpuProcess {
                    process: info(1, 10),
                    cpu_percent: 90.0
                },
                CpuProcess {
                    process: info(3, 30),
                    cpu_percent: 70.0
                },
            ]
        );
    }
}
