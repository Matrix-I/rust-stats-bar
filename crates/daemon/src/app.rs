//! What the daemon knows and decides, with no I/O: which items are shown, when each reader is
//! due, and whether a new sample changes a label. The event loop does the reading and drawing.

use statsbar_core::battery::{BatteryFigures, BatteryInfo, ChargeStatus};
use statsbar_core::bluetooth::{BluetoothState, Power};
use statsbar_core::cpu::{CoreTicks, CpuLoad};
use statsbar_core::fan::{self, FanSpeed};
use statsbar_core::gpu::{EngineUsage, FdInfoClient, total_memory_bytes};
use statsbar_core::ipc::Page;
use statsbar_core::label;
use statsbar_core::memory::{MemInfo, MemoryBuckets};
use statsbar_core::schedule::{self, ReaderId, ReaderState};
use statsbar_core::throughput::{Reading, Sample, ThroughputTracker};
use statsbar_readers::gpu::GpuSample;

use crate::config::Config;
use crate::summary::{self, Entry, Overview, percent};

/// Every metric, in the order of the hub's rows and switches and of the items' first spawn.
pub const READERS: [ReaderId; 7] = [
    ReaderId::Cpu,
    ReaderId::Memory,
    ReaderId::Battery,
    ReaderId::Fan,
    ReaderId::Network,
    ReaderId::Gpu,
    ReaderId::Bluetooth,
];

/// Every page the panel can open.
pub const PAGES: [Page; 6] = [
    Page::Cpu,
    Page::Memory,
    Page::Battery,
    Page::Network,
    Page::Gpu,
    Page::Bluetooth,
];

/// A refresh sooner than this after the last read is ignored: the next read is under a second
/// away anyway, and a load over a few milliseconds of ticks is noise.
const MIN_REFRESH_NANOS: u64 = 500_000_000;

/// The readers behind a page.
pub fn readers_of(page: Page) -> &'static [ReaderId] {
    match page {
        Page::Cpu => &[ReaderId::Cpu],
        Page::Memory => &[ReaderId::Memory],
        Page::Battery => &[ReaderId::Battery, ReaderId::Fan],
        Page::Network => &[ReaderId::Network],
        Page::Gpu => &[ReaderId::Gpu],
        Page::Bluetooth => &[ReaderId::Bluetooth],
    }
}

/// The pages affected when a reader produces a sample.
pub fn pages_for_reader(id: ReaderId) -> &'static [Page] {
    match id {
        ReaderId::Cpu => &[Page::Cpu],
        ReaderId::Memory => &[Page::Memory],
        ReaderId::Battery | ReaderId::Fan => &[Page::Battery],
        ReaderId::Network => &[Page::Network],
        ReaderId::Gpu => &[Page::Gpu],
        ReaderId::Bluetooth => &[Page::Bluetooth],
    }
}

/// Which page a tray item's "Open details…" and left click open.
pub fn menu_page_of(id: ReaderId) -> Option<Page> {
    match id {
        ReaderId::Cpu => Some(Page::Cpu),
        ReaderId::Memory => Some(Page::Memory),
        ReaderId::Battery | ReaderId::Fan => Some(Page::Battery),
        ReaderId::Network => Some(Page::Network),
        ReaderId::Gpu => Some(Page::Gpu),
        ReaderId::Bluetooth => Some(Page::Bluetooth),
    }
}

/// A menu click, sent from the `ksni` thread to the main loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle(ReaderId),
    ToggleLaunchAtLogin,
    /// "Open details…" in a metric's menu.
    OpenPage(Page),
    Quit,
}

/// What the battery's tray label shows: the charge, and whether its icon has the charging bolt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatteryLabel {
    pub percent: u8,
    /// Only the kernel's `Charging` status shows the bolt.
    pub charging: bool,
}

/// What the Bluetooth item's icon and title show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BluetoothLabel {
    pub power: Power,
    pub connected: usize,
}

impl BluetoothLabel {
    pub fn of(state: &BluetoothState) -> BluetoothLabel {
        BluetoothLabel {
            power: state.power,
            connected: state.devices.len(),
        }
    }
}

/// The network figures of the last sample.
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkStatus {
    /// `None` when there was no default route.
    pub interface: Option<String>,
    pub reading: Reading,
}

/// The GPU figures of the last sample.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuStatus {
    pub model: Option<String>,
    pub usage: Option<EngineUsage>,
    pub frequency_mhz: Option<u32>,
    pub min_frequency_mhz: Option<u32>,
    pub max_frequency_mhz: Option<u32>,
    pub memory_bytes: u64,
}

pub struct App {
    pub config: Config,
    pub launch_at_login: bool,
    pub power_saver: bool,
    /// Indexed by `slot`.
    readers: [ReaderState; 7],
    failing: [bool; 7],
    cpu_previous: Option<Vec<CoreTicks>>,
    cpu: Option<CpuLoad>,
    cpu_label: Option<u8>,
    memory: Option<MemoryBuckets>,
    memory_label: Option<u8>,
    battery: Option<BatteryFigures>,
    battery_label: Option<BatteryLabel>,
    fan: Option<FanSpeed>,
    fan_label: Option<u8>,
    throughput: ThroughputTracker,
    network: Option<NetworkStatus>,
    /// The label's download text and the item's title, as last drawn.
    network_label: Option<(String, String)>,
    gpu_previous: Option<(u64, Vec<FdInfoClient>)>,
    gpu: Option<GpuStatus>,
    gpu_label: Option<u8>,
    bluetooth: Option<BluetoothState>,
    bluetooth_label: Option<BluetoothLabel>,
}

/// Where `id` sits in `READERS`, and in every per-reader array.
pub fn slot(id: ReaderId) -> usize {
    match id {
        ReaderId::Cpu => 0,
        ReaderId::Memory => 1,
        ReaderId::Battery => 2,
        ReaderId::Fan => 3,
        ReaderId::Network => 4,
        ReaderId::Gpu => 5,
        ReaderId::Bluetooth => 6,
    }
}

fn fresh(id: ReaderId, visible: bool) -> ReaderState {
    ReaderState {
        id,
        visible,
        page_open: false,
        last_read_nanos: None,
    }
}

/// `Some(value)` when it differs from what the label shows, which is then updated.
fn changed<T: Clone + PartialEq>(shown: &mut Option<T>, value: T) -> Option<T> {
    if shown.as_ref() == Some(&value) {
        None
    } else {
        *shown = Some(value.clone());
        Some(value)
    }
}

impl App {
    pub fn new(config: Config, launch_at_login: bool) -> App {
        App {
            readers: READERS.map(|id| fresh(id, config.items.shown(id))),
            config,
            launch_at_login,
            power_saver: false,
            failing: [false; 7],
            cpu_previous: None,
            cpu: None,
            cpu_label: None,
            memory: None,
            memory_label: None,
            battery: None,
            battery_label: None,
            fan: None,
            fan_label: None,
            throughput: ThroughputTracker::default(),
            network: None,
            network_label: None,
            gpu_previous: None,
            gpu: None,
            gpu_label: None,
            bluetooth: None,
            bluetooth_label: None,
        }
    }

    pub fn is_visible(&self, id: ReaderId) -> bool {
        self.readers[slot(id)].visible
    }

    /// Whether anything shows the metric: its item or its page.
    pub fn is_read(&self, id: ReaderId) -> bool {
        let state = &self.readers[slot(id)];
        state.visible || state.page_open
    }

    /// Whether Bluetooth is shown or watched and needs an immediate read: before its first read,
    /// after a Refresh, or when a hidden item's page reopens (`set_page_open` keeps
    /// `last_read_nanos` while `forget` clears `self.bluetooth`).
    pub fn bluetooth_needs_read(&self) -> bool {
        let state = &self.readers[slot(ReaderId::Bluetooth)];
        (state.visible || state.page_open)
            && (state.last_read_nanos.is_none() || self.bluetooth.is_none())
    }

    /// Records whether someone watches the page. A hidden item's page starts from a fresh sample
    /// when it opens and drops it when it closes; a shown item's only changes the interval.
    /// The time of the last read stays, so opening and closing a page over and over reads no
    /// more often than the page's interval.
    pub fn set_page_open(&mut self, id: ReaderId, open: bool) {
        let index = slot(id);
        if self.readers[index].page_open == open {
            return;
        }
        if !self.readers[index].visible {
            let last_read_nanos = self.readers[index].last_read_nanos;
            self.forget(id);
            self.readers[index] = fresh(id, false);
            self.readers[index].last_read_nanos = last_read_nanos;
            self.failing[index] = false;
        }
        self.readers[index].page_open = open;
    }

    /// The page's Refresh: due now, unless it was read a moment ago. Returns whether it was
    /// taken.
    pub fn refresh(&mut self, id: ReaderId, now_nanos: u64) -> bool {
        let state = &mut self.readers[slot(id)];
        let rested = state
            .last_read_nanos
            .is_some_and(|last| now_nanos.saturating_sub(last) >= MIN_REFRESH_NANOS);
        let taken = state.page_open && rested;
        if taken {
            state.last_read_nanos = None;
        }
        taken
    }

    pub fn due(&self, now_nanos: u64) -> Vec<ReaderId> {
        schedule::due(now_nanos, self.power_saver, &self.readers)
    }

    pub fn next_wake_nanos(&self) -> Option<u64> {
        schedule::next_wake_nanos(self.power_saver, &self.readers)
    }

    /// Flips an item's visibility in the config and the schedule, and returns the new value.
    /// Hiding drops the item's samples, so an item shown again starts from a fresh reading and is
    /// due at once, instead of showing a stale value. While its page is open the samples stay
    /// current and are kept; only the drawn label is forgotten, because a shown item starts blank.
    pub fn toggle(&mut self, id: ReaderId) -> bool {
        let visible = !self.is_visible(id);
        self.config.items.set_shown(id, visible);
        if self.readers[slot(id)].page_open {
            self.forget_label(id);
            self.readers[slot(id)].visible = visible;
            return visible;
        }
        self.forget(id);
        self.readers[slot(id)] = fresh(id, visible);
        self.failing[slot(id)] = false;
        visible
    }

    fn forget(&mut self, id: ReaderId) {
        self.forget_label(id);
        match id {
            ReaderId::Cpu => {
                self.cpu_previous = None;
                self.cpu = None;
            }
            ReaderId::Memory => self.memory = None,
            ReaderId::Battery => self.battery = None,
            ReaderId::Fan => self.fan = None,
            ReaderId::Network => {
                // A new session: the totals count from when the item is shown again.
                self.throughput = ThroughputTracker::default();
                self.network = None;
            }
            ReaderId::Gpu => {
                self.gpu_previous = None;
                self.gpu = None;
            }
            ReaderId::Bluetooth => self.bluetooth = None,
        }
    }

    fn forget_label(&mut self, id: ReaderId) {
        match id {
            ReaderId::Cpu => self.cpu_label = None,
            ReaderId::Memory => self.memory_label = None,
            ReaderId::Battery => self.battery_label = None,
            ReaderId::Fan => self.fan_label = None,
            ReaderId::Network => self.network_label = None,
            ReaderId::Gpu => self.gpu_label = None,
            ReaderId::Bluetooth => self.bluetooth_label = None,
        }
    }

    /// Takes a `/proc/stat` sample. Returns the new label value when it changed. The first sample,
    /// and one taken after a core went offline, only set the baseline.
    pub fn record_cpu(&mut self, now_nanos: u64, ticks: Vec<CoreTicks>) -> Option<u8> {
        self.mark_read(ReaderId::Cpu, now_nanos);
        let load = self
            .cpu_previous
            .as_deref()
            .and_then(|previous| CpuLoad::between(previous, &ticks));
        self.cpu_previous = Some(ticks);
        let load = load?;
        let value = percent(load.usage_percent());
        self.cpu = Some(load);
        changed(&mut self.cpu_label, value)
    }

    /// Takes a `/proc/meminfo` sample. Returns the new label value when it changed.
    pub fn record_memory(&mut self, now_nanos: u64, info: &MemInfo) -> Option<u8> {
        self.mark_read(ReaderId::Memory, now_nanos);
        let buckets = MemoryBuckets::from_meminfo(info);
        let value = percent(buckets.usage_percent());
        self.memory = Some(buckets);
        changed(&mut self.memory_label, value)
    }

    /// Takes a battery sample. Returns the new label when its percent or its charging bolt
    /// changed.
    pub fn record_battery(
        &mut self,
        now_nanos: u64,
        info: &BatteryInfo,
        adapter_online: Option<bool>,
    ) -> Option<BatteryLabel> {
        self.mark_read(ReaderId::Battery, now_nanos);
        let figures = BatteryFigures::new(info, adapter_online);
        let label = BatteryLabel {
            percent: figures.percent,
            charging: figures.status == ChargeStatus::Charging,
        };
        self.battery = Some(figures);
        changed(&mut self.battery_label, label)
    }

    /// Takes a fan sample. Returns the new label value, its share of the fan's range clamped at
    /// 100 (requirement 3), when it changed. A fan whose range is empty has rows but no label.
    pub fn record_fan(&mut self, now_nanos: u64, speed: FanSpeed) -> Option<u8> {
        self.mark_read(ReaderId::Fan, now_nanos);
        self.fan = Some(speed);
        let value = percent(fan::range_fraction(&speed)? * 100.0);
        changed(&mut self.fan_label, value)
    }

    /// Takes a network sample, `None` when there is no default route. Returns the label's
    /// download text when it or the item's title changed. The title carries both rates, finer
    /// than the label, and it must stay as current as the hub row that repeats it.
    pub fn record_network(&mut self, now_nanos: u64, sample: Option<&Sample>) -> Option<String> {
        self.mark_read(ReaderId::Network, now_nanos);
        let reading = self.throughput.update(sample, now_nanos);
        self.network = Some(NetworkStatus {
            interface: sample.map(|sample| sample.interface.clone()),
            reading,
        });
        changed(
            &mut self.network_label,
            (
                label::rate_text(reading.download_rate),
                summary::network_title(&reading),
            ),
        )
        .map(|(download, _)| download)
    }

    /// Takes a GPU sample. Returns the peak engine percentage when it changed. The first sample
    /// sets the fdinfo baseline and keeps `usage` as `None`.
    pub fn record_gpu(&mut self, now_nanos: u64, sample: GpuSample) -> Option<u8> {
        self.mark_read(ReaderId::Gpu, now_nanos);
        let usage = self
            .gpu_previous
            .as_ref()
            .and_then(|(prev_ns, prev_clients)| {
                EngineUsage::between(
                    prev_clients,
                    &sample.clients,
                    now_nanos.saturating_sub(*prev_ns),
                )
            });
        let memory_bytes = total_memory_bytes(&sample.clients);
        self.gpu_previous = Some((now_nanos, sample.clients));
        self.gpu = Some(GpuStatus {
            model: sample.model,
            usage,
            frequency_mhz: sample.frequency_mhz,
            min_frequency_mhz: sample.min_frequency_mhz,
            max_frequency_mhz: sample.max_frequency_mhz,
            memory_bytes,
        });
        let value = percent(usage?.max_percent());
        changed(&mut self.gpu_label, value)
    }

    /// Takes BlueZ's current state. Returns the new label when the power state or the number of
    /// connected devices changed; a battery change only changes the rows.
    pub fn record_bluetooth(
        &mut self,
        now_nanos: u64,
        state: BluetoothState,
    ) -> Option<BluetoothLabel> {
        self.mark_read(ReaderId::Bluetooth, now_nanos);
        let label = BluetoothLabel::of(&state);
        self.bluetooth = Some(state);
        changed(&mut self.bluetooth_label, label)
    }

    /// A failed read still counts as a read, so a broken file is retried each interval, not in a
    /// busy loop. Returns true for the first failure in a row, which is the one worth logging.
    pub fn record_error(&mut self, id: ReaderId, now_nanos: u64) -> bool {
        self.readers[slot(id)].last_read_nanos = Some(now_nanos);
        !std::mem::replace(&mut self.failing[slot(id)], true)
    }

    pub fn cpu(&self) -> Option<&CpuLoad> {
        self.cpu.as_ref()
    }

    pub fn memory(&self) -> Option<&MemoryBuckets> {
        self.memory.as_ref()
    }

    pub fn battery(&self) -> Option<&BatteryFigures> {
        self.battery.as_ref()
    }

    pub fn fan(&self) -> Option<&FanSpeed> {
        self.fan.as_ref()
    }

    pub fn network(&self) -> Option<&NetworkStatus> {
        self.network.as_ref()
    }

    pub fn gpu(&self) -> Option<&GpuStatus> {
        self.gpu.as_ref()
    }

    pub fn bluetooth(&self) -> Option<&BluetoothState> {
        self.bluetooth.as_ref()
    }

    /// What the hub shows: each metric hidden, waiting for its first value, or with it.
    pub fn overview(&self) -> Overview<'_> {
        let items = &self.config.items;
        Overview {
            cpu: Entry::of(items.cpu, self.cpu()),
            memory: Entry::of(items.memory, self.memory()),
            battery: Entry::of(items.battery, self.battery()),
            fan: Entry::of(items.fan, self.fan()),
            network: Entry::of(items.network, self.network().map(|status| &status.reading)),
            gpu: Entry::of(
                items.gpu,
                self.gpu().and_then(|status| status.usage.as_ref()),
            ),
            bluetooth: Entry::of(items.bluetooth, self.bluetooth()),
        }
    }

    /// A metric item's menu rows, empty before its first value.
    pub fn rows(&self, id: ReaderId) -> Vec<String> {
        match id {
            ReaderId::Cpu => self.cpu().map(summary::cpu_rows),
            ReaderId::Memory => self.memory().map(summary::memory_rows),
            ReaderId::Battery => self.battery().map(summary::battery_rows),
            ReaderId::Fan => self.fan().map(summary::fan_rows),
            ReaderId::Network => self
                .network()
                .map(|status| summary::network_rows(status.interface.as_deref(), &status.reading)),
            ReaderId::Gpu => self.gpu().map(summary::gpu_rows),
            ReaderId::Bluetooth => self.bluetooth().map(summary::bluetooth_rows),
        }
        .unwrap_or_default()
    }

    fn mark_read(&mut self, id: ReaderId, now_nanos: u64) {
        self.readers[slot(id)].last_read_nanos = Some(now_nanos);
        self.failing[slot(id)] = false;
    }
}
