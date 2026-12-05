//! Single named worker thread (`statsbar-worker`) for blocking HTTP and ICMP calls so they never
//! stall the daemon's main polling or tray loop.

use std::thread;
use std::time::Duration;

use async_channel::{Receiver, Sender, bounded};
use statsbar_core::network::{PingStats, PublicIp};
use statsbar_readers::ping::ping_host;

use crate::public_ip::{self, Endpoints};

const PING_COUNT: usize = 3;
const PING_TIMEOUT: Duration = Duration::from_secs(1);

enum WorkerJob {
    Ping { generation: u64, host: String },
    PublicIp { generation: u64 },
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkerResult {
    Ping {
        generation: u64,
        stats: Option<PingStats>,
    },
    PublicIp {
        generation: u64,
        ip: PublicIp,
    },
}

pub struct Worker {
    jobs: Sender<WorkerJob>,
    results: Receiver<WorkerResult>,
    ping_in_flight: bool,
    public_ip_in_flight: bool,
}

impl Worker {
    pub fn spawn(endpoints: Endpoints) -> Worker {
        let (job_tx, job_rx) = bounded::<WorkerJob>(4);
        let (res_tx, res_rx) = bounded::<WorkerResult>(4);
        thread::Builder::new()
            .name("statsbar-worker".to_owned())
            .spawn(move || {
                while let Ok(job) = job_rx.recv_blocking() {
                    let result = match job {
                        WorkerJob::Ping { generation, host } => {
                            let stats = ping_host(&host, PING_COUNT, PING_TIMEOUT).ok().flatten();
                            WorkerResult::Ping { generation, stats }
                        }
                        WorkerJob::PublicIp { generation } => WorkerResult::PublicIp {
                            generation,
                            ip: public_ip::fetch(&endpoints, public_ip::TIMEOUT),
                        },
                    };
                    if res_tx.send_blocking(result).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn statsbar-worker thread");
        Worker {
            jobs: job_tx,
            results: res_rx,
            ping_in_flight: false,
            public_ip_in_flight: false,
        }
    }

    /// Queues a ping burst unless one is already in flight. Never blocks.
    pub fn request_ping(&mut self, generation: u64, host: String) -> bool {
        if self.ping_in_flight {
            return false;
        }
        if self
            .jobs
            .try_send(WorkerJob::Ping { generation, host })
            .is_ok()
        {
            self.ping_in_flight = true;
            true
        } else {
            false
        }
    }

    /// Queues a public IP lookup unless one is already in flight. Never blocks.
    pub fn request_public_ip(&mut self, generation: u64) -> bool {
        if self.public_ip_in_flight {
            return false;
        }
        if self
            .jobs
            .try_send(WorkerJob::PublicIp { generation })
            .is_ok()
        {
            self.public_ip_in_flight = true;
            true
        } else {
            false
        }
    }

    pub async fn recv(&mut self) -> Option<WorkerResult> {
        let result = self.results.recv().await.ok()?;
        match &result {
            WorkerResult::Ping { .. } => self.ping_in_flight = false,
            WorkerResult::PublicIp { .. } => self.public_ip_in_flight = false,
        }
        Some(result)
    }
}
