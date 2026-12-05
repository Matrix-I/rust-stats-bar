//! Public IPv4, IPv6, and country code lookup over HTTPS. Runs on `statsbar-worker` only.

use std::time::{Duration, Instant};

use statsbar_core::network::{PublicIp, parse_country_code, parse_public_ip_reply};
use ureq::Agent;

const MAX_BODY_BYTES: u64 = 256;
pub const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Endpoints {
    pub ipv4: String,
    pub ipv6: String,
    pub country: String,
}

impl Endpoints {
    pub fn production() -> Endpoints {
        Endpoints {
            ipv4: "https://api.ipify.org".to_owned(),
            ipv6: "https://api6.ipify.org".to_owned(),
            country: "https://ipinfo.io/country".to_owned(),
        }
    }
}

pub fn fetch(endpoints: &Endpoints, total_timeout: Duration) -> PublicIp {
    let deadline = Instant::now() + total_timeout;
    PublicIp {
        ipv4: fetch_one(&endpoints.ipv4, deadline).and_then(|s| parse_public_ip_reply(&s)),
        ipv6: fetch_one(&endpoints.ipv6, deadline).and_then(|s| parse_public_ip_reply(&s)),
        country_code: fetch_one(&endpoints.country, deadline).and_then(|s| parse_country_code(&s)),
    }
}

fn fetch_one(url: &str, deadline: Instant) -> Option<String> {
    let remaining = deadline.checked_duration_since(Instant::now())?;
    if remaining.is_zero() {
        return None;
    }
    let agent: Agent = Agent::config_builder()
        .timeout_global(Some(remaining))
        .build()
        .into();
    let mut response = agent.get(url).call().ok()?;
    response
        .body_mut()
        .with_config()
        .limit(MAX_BODY_BYTES)
        .read_to_string()
        .ok()
}
