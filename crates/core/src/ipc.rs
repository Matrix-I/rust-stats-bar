//! What `statsbard` and `statsbar-panel` say to each other: one JSON object per line. The first
//! line each way is a [`Hello`]. Then the panel sends [`Request`]s and the daemon [`Event`]s.
//!
//! Receivers ignore fields they do not know, and an absent optional field reads as `None`, so a
//! field can be added within a version. Anything else needs a new [`PROTOCOL_VERSION`].

use serde::{Deserialize, Serialize};

use crate::battery::{AdapterInfo, BatteryFigures, BatteryIdentity};
use crate::bluetooth::BluetoothState;
use crate::cpu::CpuLoad;
use crate::fan::FanSpeed;
use crate::gpu::EngineUsage;
use crate::memory::{MemoryBuckets, Pressure};
use crate::network::{NetworkInfo, PingStats, PublicIp};
use crate::system::Thermal;
use crate::throughput::Reading;

pub const PROTOCOL_VERSION: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: u32,
}

impl Hello {
    pub fn current() -> Hello {
        Hello {
            protocol: PROTOCOL_VERSION,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Cpu,
    Memory,
    Battery,
    Network,
    Gpu,
    Bluetooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Request {
    /// Replaces the connection's earlier subscription: a connection watches one page.
    Subscribe {
        page: Page,
    },
    Unsubscribe,
    /// Read the subscribed page again without waiting for its interval.
    Refresh,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Cpu(CpuPage),
    Memory(MemoryPage),
    Battery(BatteryPage),
    Network(NetworkPage),
    Gpu(GpuPage),
    Bluetooth(BluetoothState),
    /// The last line before the daemon closes a connection for a protocol reason. A connection
    /// it drops for its uid, a stalled reader or a failed write gets none.
    Error {
        reason: ErrorReason,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorReason {
    VersionMismatch,
    BadRequest,
    Busy,
    HandshakeTimeout,
}

/// Names one process. The panel compares `start_ticks` again before it signals `pid`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessInfo {
    pub pid: u32,
    pub start_ticks: u64,
    pub name: String,
    pub can_quit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuProcess {
    pub process: ProcessInfo,
    /// 100 is one core.
    pub cpu_percent: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryProcess {
    pub process: ProcessInfo,
    /// Resident − shared.
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpuPage {
    pub model: Option<String>,
    /// `None` until the second sample.
    pub load: Option<CpuLoad>,
    /// The package sensor.
    pub temperature_c: Option<f64>,
    pub thermal: Option<Thermal>,
    /// In the order of `load.per_core_busy`. Two logical CPUs of one core share a value.
    pub core_temperatures_c: Vec<Option<f64>>,
    /// The mean over the online CPUs.
    pub frequency_mhz: Option<f64>,
    /// 1, 5 and 15 minute averages, each divided by the number of online CPUs.
    pub load_per_cpu: Option<[f64; 3]>,
    pub uptime_seconds: Option<f64>,
    pub power_saver: bool,
    /// `None` until the first ranking.
    pub processes: Option<Vec<CpuProcess>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MemoryPage {
    pub buckets: MemoryBuckets,
    /// `None` when PSI cannot be read.
    pub pressure: Option<Pressure>,
    /// `None` until the first ranking.
    pub processes: Option<Vec<MemoryProcess>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BatteryPage {
    pub figures: BatteryFigures,
    pub identity: BatteryIdentity,
    pub adapter: Option<AdapterInfo>,
    pub fan: Option<FanSpeed>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NetworkPage {
    /// `None` when disconnected or NetworkManager is unavailable.
    pub info: Option<NetworkInfo>,
    pub throughput: Reading,
    pub ping: Option<PingStats>,
    pub public_ip: Option<PublicIp>,
    pub public_ip_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GpuPage {
    pub model: Option<String>,
    /// `None` until the second sample.
    pub usage: Option<EngineUsage>,
    pub frequency_mhz: Option<u32>,
    pub min_frequency_mhz: Option<u32>,
    pub max_frequency_mhz: Option<u32>,
    /// Sum of `drm-total-system0` across this user's unique DRM clients.
    pub memory_bytes: u64,
}
