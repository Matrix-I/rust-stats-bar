//! What the pages show, worked out from the daemon's events without GTK, so every figure
//! and colour can be tested.

use std::collections::VecDeque;

use statsbar_core::battery::{ChargeStatus, Estimate};
use statsbar_core::bluetooth::{BluetoothState, LOW_BATTERY_PERCENT, Power};
use statsbar_core::fan;
use statsbar_core::format::{
    HealthBand, flag_emoji, fmt_bytes, fmt_gb, fmt_minutes, fmt_process_memory, fmt_rate,
    fmt_uptime, health_band, rounded_int,
};
use statsbar_core::history::UsageHistory;
use statsbar_core::ipc::{BatteryPage, CpuPage, GpuPage, MemoryPage, NetworkPage, ProcessInfo};
use statsbar_core::memory::Pressure;
use statsbar_core::network::{ConnectionKind, WifiBand};
use statsbar_core::system::Thermal;

/// Shown for a figure the daemon could not read.
pub const MISSING: &str = "—";
/// Bounded sample count for the network throughput sparkline.
pub const THROUGHPUT_HISTORY_CAPACITY: usize = 60;
/// Bounded sample count for the GPU render utilisation history.
pub const GPU_HISTORY_CAPACITY: usize = 60;
/// Minimum vertical scale for the throughput sparkline (1.0 KB/s) so flat-zero doesn't collapse.
const MIN_SPARKLINE_SCALE_BPS: f64 = 1000.0;
/// Battery discharging charge warning/critical thresholds.
const BATTERY_LOW_PERCENT: u8 = 30;
const BATTERY_CRITICAL_PERCENT: u8 = 15;
/// Fan speed fraction above which the bar turns to warning tone.
const FAN_HIGH_FRACTION: f64 = 0.85;
/// The temperature ring's full scale, and where every reading is clamped.
const FULL_SCALE_CELSIUS: f64 = 100.0;
/// Temperatures below this stay quiet; above it they take the ring's colours (upstream).
const WARM_FROM_CELSIUS: f64 = 75.0;
const HOT_FROM_CELSIUS: f64 = 90.0;
/// Memory usage colours (upstream).
const BUSY_FROM_PERCENT: f64 = 70.0;
const FULL_FROM_PERCENT: f64 = 85.0;
/// GPU engine utilisation threshold above which the ring turns to bad tone.
const GPU_HOT_FROM_PERCENT: f64 = 90.0;

/// A colour, named by meaning; the window maps it to a libadwaita style class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// Secondary text, an empty track.
    Dim,
    Good,
    Warning,
    Bad,
    /// The CPU's system share.
    System,
    /// The CPU's user share and the cores' bars.
    User,
    /// Memory segments.
    App,
    Kernel,
    Cached,
    Free,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// 0–1 of the whole track.
    pub fraction: f64,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ring {
    pub segments: Vec<Segment>,
    pub center: String,
    pub center_tone: Option<Tone>,
    pub caption: &'static str,
}

/// A labelled figure. A row with a tone has a colour dot, as in a legend.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: &'static str,
    pub value: String,
    pub dot: Option<Tone>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Core {
    pub busy: f64,
    pub busy_text: String,
    pub temperature: Option<(String, Tone)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProcessRow {
    pub name: String,
    pub value: String,
    /// `Some` only when the daemon marked the process as quittable.
    pub quit: Option<QuitTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuitTarget {
    pub pid: u32,
    pub start_ticks: u64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CpuView {
    pub subtitle: Option<String>,
    pub rings: [Ring; 2],
    pub details: Vec<Row>,
    pub cores: Vec<Core>,
    pub frequency: Option<Row>,
    /// `None` until the daemon's first ranking: "Reading…".
    pub processes: Option<Vec<ProcessRow>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MemoryView {
    pub subtitle: String,
    pub rings: [Ring; 2],
    pub used: String,
    pub bar: Vec<Segment>,
    pub details: Vec<Row>,
    pub processes: Option<Vec<ProcessRow>>,
}

fn percent_text(value: f64) -> String {
    format!("{}%", rounded_int(value))
}

fn fraction(percent: f64) -> f64 {
    if !percent.is_finite() {
        return 0.0;
    }
    (percent / 100.0).clamp(0.0, 1.0)
}

/// Green, then orange from 75 °C and red from 90 °C, as upstream's temperature ring.
pub fn temperature_tone(celsius: f64) -> Tone {
    if celsius >= HOT_FROM_CELSIUS {
        Tone::Bad
    } else if celsius >= WARM_FROM_CELSIUS {
        Tone::Warning
    } else {
        Tone::Good
    }
}

pub fn thermal_tone(thermal: Thermal) -> Tone {
    match thermal {
        Thermal::Nominal => Tone::Good,
        Thermal::Fair | Thermal::Serious => Tone::Warning,
        Thermal::Critical => Tone::Bad,
    }
}

pub fn pressure_tone(pressure: Option<Pressure>) -> Tone {
    match pressure {
        None => Tone::Dim,
        Some(Pressure::Normal) => Tone::Good,
        Some(Pressure::Warning) => Tone::Warning,
        Some(Pressure::Critical) => Tone::Bad,
    }
}

pub fn usage_tone(percent: f64) -> Tone {
    if percent >= FULL_FROM_PERCENT {
        Tone::Bad
    } else if percent >= BUSY_FROM_PERCENT {
        Tone::Warning
    } else {
        Tone::Good
    }
}

fn quit_target(process: &ProcessInfo) -> Option<QuitTarget> {
    process.can_quit.then(|| QuitTarget {
        pid: process.pid,
        start_ticks: process.start_ticks,
        name: process.name.clone(),
    })
}

fn row(label: &'static str, value: String) -> Row {
    Row {
        label,
        value,
        dot: None,
    }
}

fn legend(label: &'static str, value: String, tone: Tone) -> Row {
    Row {
        label,
        value,
        dot: Some(tone),
    }
}

pub fn cpu_view(page: &CpuPage) -> CpuView {
    let load = page.load.as_ref();
    let usage = Ring {
        segments: load.map_or_else(Vec::new, |load| {
            vec![
                Segment {
                    fraction: fraction(load.system_percent),
                    tone: Tone::System,
                },
                Segment {
                    fraction: fraction(load.user_percent),
                    tone: Tone::User,
                },
            ]
        }),
        center: load.map_or_else(
            || MISSING.to_owned(),
            |load| percent_text(load.usage_percent()),
        ),
        center_tone: None,
        caption: "Usage",
    };
    let temperature = Ring {
        segments: page.temperature_c.map_or_else(Vec::new, |celsius| {
            vec![Segment {
                fraction: (celsius / FULL_SCALE_CELSIUS).clamp(0.0, 1.0),
                tone: temperature_tone(celsius),
            }]
        }),
        center: page.temperature_c.map_or_else(
            || MISSING.to_owned(),
            |celsius| format!("{}°", rounded_int(celsius)),
        ),
        center_tone: None,
        caption: "Temperature",
    };
    let share = |pick: fn(&statsbar_core::cpu::CpuLoad) -> f64| {
        load.map_or_else(|| MISSING.to_owned(), |load| percent_text(pick(load)))
    };
    let mut details = vec![
        legend("System", share(|load| load.system_percent), Tone::System),
        legend("User", share(|load| load.user_percent), Tone::User),
        legend("Idle", share(|load| load.idle_percent), Tone::Dim),
        legend(
            "Thermal",
            page.thermal
                .map_or_else(|| MISSING.to_owned(), |thermal| thermal.label().to_owned()),
            page.thermal.map_or(Tone::Dim, thermal_tone),
        ),
    ];
    if page.power_saver {
        details.push(row("Power saver", "On".to_owned()));
    }
    if let Some(load) = page.load_per_cpu {
        details.push(row(
            "Load avg / core (1/5/15m)",
            load.map(|value| format!("{value:.2}")).join(" / "),
        ));
    }
    details.push(row(
        "Uptime",
        page.uptime_seconds
            .map_or_else(|| MISSING.to_owned(), fmt_uptime),
    ));
    let cores = load.map_or_else(Vec::new, |load| {
        load.per_core_busy
            .iter()
            .enumerate()
            .map(|(index, &busy)| Core {
                busy: fraction(busy),
                busy_text: percent_text(busy),
                // A list of another length belongs to other CPUs, and the daemon then sends none.
                temperature: page.core_temperatures_c.get(index).copied().flatten().map(
                    |celsius| {
                        let tone = if celsius < WARM_FROM_CELSIUS {
                            Tone::Dim
                        } else {
                            temperature_tone(celsius)
                        };
                        (format!("{}°", rounded_int(celsius)), tone)
                    },
                ),
            })
            .collect()
    });
    CpuView {
        subtitle: page.model.clone(),
        rings: [usage, temperature],
        details,
        cores,
        frequency: page
            .frequency_mhz
            .map(|mhz| row("All cores", format!("{} MHz", rounded_int(mhz)))),
        processes: page.processes.as_ref().map(|processes| {
            processes
                .iter()
                .map(|entry| ProcessRow {
                    name: entry.process.name.clone(),
                    value: format!("{:.1}%", entry.cpu_percent),
                    quit: quit_target(&entry.process),
                })
                .collect()
        }),
    }
}

pub fn memory_view(page: &MemoryPage) -> MemoryView {
    let memory = &page.buckets;
    let usage_percent = memory.usage_percent();
    let pressure_tone = pressure_tone(page.pressure);
    let pressure = Ring {
        segments: vec![Segment {
            fraction: memory.pressure_fraction(),
            tone: pressure_tone,
        }],
        center: page.pressure.map_or_else(
            || MISSING.to_owned(),
            |pressure| pressure.label().to_owned(),
        ),
        center_tone: Some(pressure_tone),
        caption: "Pressure",
    };
    let usage = Ring {
        segments: vec![Segment {
            fraction: memory.fraction(memory.used()),
            tone: usage_tone(usage_percent),
        }],
        center: percent_text(usage_percent),
        center_tone: None,
        caption: "Usage",
    };
    // Compressed is inside App, so it is a figure, not a segment: the bar tiles the total.
    let bar = [
        (memory.app, Tone::App),
        (memory.kernel, Tone::Kernel),
        (memory.cached, Tone::Cached),
        (memory.free, Tone::Free),
    ]
    .into_iter()
    .map(|(bytes, tone)| Segment {
        fraction: memory.fraction(bytes),
        tone,
    })
    .collect();
    let mut details = vec![
        legend("App", fmt_gb(memory.app), Tone::App),
        legend("Kernel", fmt_gb(memory.kernel), Tone::Kernel),
        legend("Cached", fmt_gb(memory.cached), Tone::Cached),
        legend("Free", fmt_gb(memory.free), Tone::Free),
    ];
    if memory.compressed > 0 {
        details.push(row("Compressed", fmt_gb(memory.compressed)));
    }
    details.push(row("Swap", fmt_gb(memory.swap_used)));
    MemoryView {
        subtitle: format!("{} total", fmt_gb(memory.total)),
        rings: [pressure, usage],
        used: fmt_gb(memory.used()),
        bar,
        details,
        processes: page.processes.as_ref().map(|processes| {
            processes
                .iter()
                .map(|entry| ProcessRow {
                    name: entry.process.name.clone(),
                    value: fmt_process_memory(entry.bytes),
                    quit: quit_target(&entry.process),
                })
                .collect()
        }),
    }
}

/// Converts a 2-letter ASCII ISO-3166 alpha-2 country code (trimmed, case-insensitive) into its
/// regional indicator flag emoji. Returns `None` for any other input.
pub fn country_flag(code: &str) -> Option<String> {
    let flag = flag_emoji(code.trim());
    (!flag.is_empty()).then_some(flag)
}

/// Bounded ring buffer of `(download_bps, upload_bps)` samples for the network sparkline.
/// Clears automatically whenever the active interface changes or disconnects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ThroughputHistory {
    interface: Option<String>,
    samples: VecDeque<(f64, f64)>,
}

fn sanitize_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate > 0.0 {
        rate
    } else {
        0.0
    }
}

impl ThroughputHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&mut self, interface: Option<&str>, download_bps: f64, upload_bps: f64) {
        if interface != self.interface.as_deref() {
            self.samples.clear();
            self.interface = interface.map(str::to_owned);
        }
        if interface.is_none() {
            return;
        }
        if self.samples.len() >= THROUGHPUT_HISTORY_CAPACITY {
            self.samples.pop_front();
        }
        self.samples
            .push_back((sanitize_rate(download_bps), sanitize_rate(upload_bps)));
    }

    pub fn samples(&self) -> impl ExactSizeIterator<Item = (f64, f64)> + '_ {
        self.samples.iter().copied()
    }

    pub fn scale_max(&self) -> f64 {
        self.samples
            .iter()
            .fold(MIN_SPARKLINE_SCALE_BPS, |max, &(down, up)| {
                max.max(down).max(up)
            })
    }

    pub fn clear(&mut self) {
        self.samples.clear();
        self.interface = None;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct FanView {
    pub bar: Vec<Segment>,
    pub rows: Vec<Row>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BatteryView {
    pub subtitle: Option<String>,
    pub rings: [Ring; 2],
    pub details: Vec<Row>,
    pub adapter: Vec<Row>,
    pub fan: Option<FanView>,
    pub identity: Vec<Row>,
}

fn charge_tone(percent: u8, status: ChargeStatus) -> Tone {
    if status != ChargeStatus::Discharging {
        return Tone::Good;
    }
    if percent <= BATTERY_CRITICAL_PERCENT {
        Tone::Bad
    } else if percent <= BATTERY_LOW_PERCENT {
        Tone::Warning
    } else {
        Tone::Good
    }
}

fn health_tone(percent: f64) -> Tone {
    match health_band(percent) {
        HealthBand::Good => Tone::Good,
        HealthBand::Fair => Tone::Warning,
        HealthBand::Poor => Tone::Bad,
    }
}

pub fn battery_view(page: &BatteryPage) -> BatteryView {
    let figures = &page.figures;
    let subtitle_parts: Vec<&str> = [
        page.identity.manufacturer.as_deref(),
        page.identity.model.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .filter(|part| !part.is_empty())
    .collect();
    let subtitle = (!subtitle_parts.is_empty()).then(|| subtitle_parts.join(" "));

    let charge = Ring {
        segments: vec![Segment {
            fraction: fraction(f64::from(figures.percent)),
            tone: charge_tone(figures.percent, figures.status),
        }],
        center: format!("{}%", figures.percent),
        center_tone: None,
        caption: "Charge",
    };

    let health = Ring {
        segments: figures.health_percent.map_or_else(Vec::new, |health| {
            vec![Segment {
                fraction: fraction(health),
                tone: health_tone(health),
            }]
        }),
        center: figures
            .health_percent
            .map_or_else(|| MISSING.to_owned(), percent_text),
        center_tone: None,
        caption: "Health",
    };

    let mut details = vec![row("Status", figures.status.label().to_owned())];
    if let Some(estimate) = figures.estimate {
        match estimate {
            Estimate::ToEmpty { minutes } => details.push(row(
                "Time left",
                fmt_minutes(i64::try_from(minutes).unwrap_or(i64::MAX)),
            )),
            Estimate::ToFull { minutes } => details.push(row(
                "Time to full",
                fmt_minutes(i64::try_from(minutes).unwrap_or(i64::MAX)),
            )),
        }
    }
    if let Some(watts) = figures.power_watts {
        details.push(row("Power", format!("{watts:.1} W")));
    }
    if let (Some(full), Some(design)) = (figures.full_mah, figures.design_mah) {
        details.push(row("Capacity", format!("{full} / {design} mAh")));
    }
    if let Some(volts) = figures.voltage_volts {
        details.push(row("Voltage", format!("{volts:.2} V")));
    }
    if let Some(cycles) = figures.cycles {
        details.push(row("Cycles", cycles.to_string()));
    }
    if let Some(online) = figures.adapter_online {
        details.push(row(
            "Adapter",
            if online { "Connected" } else { "Not connected" }.to_owned(),
        ));
    }

    let mut adapter = Vec::new();
    if let Some(info) = &page.adapter {
        adapter.push(row(
            "Status",
            if info.online {
                "Connected"
            } else {
                "Disconnected"
            }
            .to_owned(),
        ));
        if let Some(usb_type) = &info.usb_type {
            adapter.push(row("Type", usb_type.clone()));
        }
        if let Some(watts) = info.max_watts {
            adapter.push(row("Max power", format!("{watts:.1} W")));
        }
        if let Some(volts) = info.voltage_volts {
            adapter.push(row("Voltage", format!("{volts:.1} V")));
        }
        if let Some(amps) = info.current_amps {
            adapter.push(row("Current", format!("{amps:.2} A")));
        }
    }

    let fan = page.fan.map(|speed| {
        let frac = fan::range_fraction(&speed).unwrap_or(0.0);
        let tone = if frac >= FAN_HIGH_FRACTION {
            Tone::Warning
        } else {
            Tone::User
        };
        FanView {
            bar: vec![Segment {
                fraction: frac,
                tone,
            }],
            rows: vec![
                row("Speed", format!("{} RPM", speed.rpm)),
                row(
                    "Range",
                    format!("{} – {} RPM", speed.min_rpm, speed.max_rpm),
                ),
            ],
        }
    });

    let mut identity = Vec::new();
    if let Some(manufacturer) = &page.identity.manufacturer {
        identity.push(row("Manufacturer", manufacturer.clone()));
    }
    if let Some(model) = &page.identity.model {
        identity.push(row("Model", model.clone()));
    }
    if let Some(serial) = &page.identity.serial {
        identity.push(row("Serial", serial.clone()));
    }
    if let Some(technology) = &page.identity.technology {
        identity.push(row("Technology", technology.clone()));
    }

    BatteryView {
        subtitle,
        rings: [charge, health],
        details,
        adapter,
        fan,
        identity,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkView {
    pub subtitle: String,
    pub throughput: Vec<Row>,
    pub wifi: Vec<Row>,
    pub connection: Vec<Row>,
    pub latency: Vec<Row>,
    pub public_ip: Vec<Row>,
}

fn wifi_band_label(band: WifiBand) -> &'static str {
    match band {
        WifiBand::Ghz24 => "2.4 GHz",
        WifiBand::Ghz5 => "5 GHz",
        WifiBand::Ghz6 => "6 GHz",
    }
}

pub fn network_view(page: &NetworkPage) -> NetworkView {
    let subtitle = match &page.info {
        Some(info) => match info.kind {
            ConnectionKind::Wifi => format!("{} · Wi-Fi", info.interface),
            ConnectionKind::Ethernet => format!("{} · Ethernet", info.interface),
            ConnectionKind::Other => info.interface.clone(),
        },
        None => "Disconnected".to_owned(),
    };

    let throughput = vec![
        legend(
            "Download",
            fmt_rate(page.throughput.download_rate),
            Tone::User,
        ),
        legend("Upload", fmt_rate(page.throughput.upload_rate), Tone::Good),
        row("Downloaded", fmt_bytes(page.throughput.download_total)),
        row("Uploaded", fmt_bytes(page.throughput.upload_total)),
    ];

    let mut wifi = Vec::new();
    if let Some(w) = page.info.as_ref().and_then(|info| info.wifi.as_ref()) {
        wifi.push(row(
            "Network",
            if w.ssid.is_empty() {
                MISSING.to_owned()
            } else {
                w.ssid.clone()
            },
        ));
        match (w.signal_percent, w.signal_dbm) {
            (Some(pct), Some(dbm)) => wifi.push(row("Signal", format!("{pct}% ({dbm} dBm)"))),
            (Some(pct), None) => wifi.push(row("Signal", format!("{pct}%"))),
            (None, Some(dbm)) => wifi.push(row("Signal", format!("{dbm} dBm"))),
            (None, None) => {}
        }
        if let Some(band) = w.band {
            let label = wifi_band_label(band);
            let value = match w.channel {
                Some(ch) => format!("{label} · Ch {ch}"),
                None => label.to_owned(),
            };
            wifi.push(row("Band", value));
        } else if let Some(freq) = w.frequency_mhz {
            wifi.push(row("Band", format!("{freq} MHz")));
        }
        if let Some(rate) = w.bitrate_mbps {
            wifi.push(row("Link rate", format!("{rate:.0} Mbps")));
        }
    }

    let mut connection = Vec::new();
    if let Some(info) = &page.info {
        connection.push(row("Interface", info.interface.clone()));
        if let Some(ipv4) = &info.ipv4 {
            connection.push(row("IPv4", ipv4.clone()));
        }
        if let Some(ipv6) = &info.ipv6 {
            connection.push(row("IPv6", ipv6.clone()));
        }
        if let Some(gateway) = &info.gateway {
            connection.push(row("Gateway", gateway.clone()));
        }
        if !info.dns.is_empty() {
            connection.push(row("DNS", info.dns.join(", ")));
        }
        if let Some(mac) = &info.mac {
            connection.push(row("MAC", mac.clone()));
        }
    }

    let latency = if page.info.is_none() {
        Vec::new()
    } else if let Some(ping) = page.ping {
        vec![
            row("Latency", format!("{:.1} ms", ping.mean_ms)),
            row("Jitter", format!("{:.1} ms", ping.jitter_ms)),
        ]
    } else {
        vec![row("Latency", MISSING.to_owned())]
    };

    let public_ip = if !page.public_ip_enabled || page.info.is_none() {
        Vec::new()
    } else {
        match &page.public_ip {
            None => vec![row("Status", "Reading…".to_owned())],
            Some(ip) => {
                let mut rows = Vec::new();
                if let Some(ipv4) = &ip.ipv4 {
                    rows.push(row("IPv4", ipv4.clone()));
                }
                if let Some(ipv6) = &ip.ipv6 {
                    rows.push(row("IPv6", ipv6.clone()));
                }
                if let Some(code) = ip
                    .country_code
                    .as_deref()
                    .map(str::trim)
                    .filter(|code| !code.is_empty())
                {
                    let value = country_flag(code)
                        .map_or_else(|| code.to_owned(), |flag| format!("{flag} {code}"));
                    rows.push(row("Country", value));
                }
                if rows.is_empty() {
                    vec![row("Public IP", MISSING.to_owned())]
                } else {
                    rows
                }
            }
        }
    };

    NetworkView {
        subtitle,
        throughput,
        wifi,
        connection,
        latency,
        public_ip,
    }
}

/// Bounded ring buffer of GPU render utilisation samples for the history chart.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuHistory {
    usage: UsageHistory,
}

impl Default for GpuHistory {
    fn default() -> GpuHistory {
        GpuHistory::new()
    }
}

impl GpuHistory {
    pub fn new() -> GpuHistory {
        GpuHistory {
            usage: UsageHistory::new(GPU_HISTORY_CAPACITY),
        }
    }

    pub fn push(&mut self, render_percent: f64) {
        self.usage.push(render_percent.clamp(0.0, 100.0));
    }

    pub fn clear(&mut self) {
        self.usage = UsageHistory::new(GPU_HISTORY_CAPACITY);
    }

    pub fn usage(&self) -> &UsageHistory {
        &self.usage
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpuView {
    pub subtitle: Option<String>,
    pub scope_note: &'static str,
    pub rings: [Ring; 3],
    pub details: Vec<Row>,
}

fn gpu_ring(value: Option<f64>, caption: &'static str) -> Ring {
    let Some(pct) = value else {
        return Ring {
            segments: Vec::new(),
            center: MISSING.to_owned(),
            center_tone: Some(Tone::Dim),
            caption,
        };
    };
    let finite = if pct.is_finite() {
        pct.clamp(0.0, 100.0)
    } else {
        0.0
    };
    let tone = if finite >= GPU_HOT_FROM_PERCENT {
        Tone::Bad
    } else if finite >= BUSY_FROM_PERCENT {
        Tone::Warning
    } else {
        Tone::User
    };
    Ring {
        segments: vec![Segment {
            fraction: fraction(pct),
            tone,
        }],
        center: format!("{}%", rounded_int(finite).clamp(0, 100)),
        center_tone: (tone != Tone::User).then_some(tone),
        caption,
    }
}

pub fn gpu_view(page: &GpuPage) -> GpuView {
    let rings = [
        gpu_ring(page.usage.map(|u| u.render_percent), "Render"),
        gpu_ring(page.usage.map(|u| u.video_percent), "Video"),
        gpu_ring(page.usage.map(|u| u.copy_percent), "Copy"),
    ];
    let details = vec![
        row(
            "Frequency",
            page.frequency_mhz
                .map_or_else(|| MISSING.to_owned(), |m| format!("{m} MHz")),
        ),
        row(
            "Range",
            match (page.min_frequency_mhz, page.max_frequency_mhz) {
                (Some(min), Some(max)) => format!("{min} – {max} MHz"),
                _ => MISSING.to_owned(),
            },
        ),
        row("Mapped memory", fmt_bytes(page.memory_bytes)),
    ];
    GpuView {
        subtitle: page.model.clone(),
        scope_note: "Your processes only",
        rings,
        details,
    }
}

/// One connected device on the Bluetooth page.
#[derive(Debug, Clone, PartialEq)]
pub struct DeviceRow {
    /// A themed symbolic icon name.
    pub icon: String,
    pub name: String,
    pub battery: String,
    /// `Bad` when low (upstream's red), `Dim` for a device without a battery level.
    pub battery_tone: Option<Tone>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BluetoothView {
    pub subtitle: String,
    /// Why the list is empty, when it is.
    pub placeholder: Option<&'static str>,
    pub devices: Vec<DeviceRow>,
}

pub fn bluetooth_view(state: &BluetoothState) -> BluetoothView {
    let (subtitle, placeholder) = match state.power {
        Power::Unavailable => (
            "Unavailable".to_owned(),
            Some("No Bluetooth adapter, or BlueZ is not running."),
        ),
        Power::Off => ("Off".to_owned(), Some("Bluetooth is off.")),
        Power::On if state.devices.is_empty() => ("On".to_owned(), Some("No connected devices.")),
        Power::On => (format!("{} connected", state.devices.len()), None),
    };
    let devices = state
        .devices
        .iter()
        .map(|device| DeviceRow {
            icon: device.icon.clone(),
            name: device.name.clone(),
            battery: device
                .battery_percent
                .map_or_else(|| MISSING.to_owned(), |percent| format!("{percent}%")),
            battery_tone: match device.battery_percent {
                None => Some(Tone::Dim),
                Some(percent) if percent <= LOW_BATTERY_PERCENT => Some(Tone::Bad),
                Some(_) => None,
            },
        })
        .collect();
    BluetoothView {
        subtitle,
        placeholder,
        devices,
    }
}
