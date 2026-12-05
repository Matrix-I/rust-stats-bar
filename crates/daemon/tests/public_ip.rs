use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use statsbard::public_ip::{Endpoints, fetch};

fn serve_once(body: &'static str, delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut req = [0u8; 512];
            let _ = stream.read(&mut req);
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{addr}/")
}

#[test]
fn fetch_parses_valid_replies() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.5\n", Duration::ZERO),
        ipv6: serve_once("2001:db8::1\n", Duration::ZERO),
        country: serve_once("vn\n", Duration::ZERO),
    };
    let ip = fetch(&endpoints, Duration::from_secs(2));
    assert_eq!(ip.ipv4.as_deref(), Some("203.0.113.5"));
    assert_eq!(ip.ipv6.as_deref(), Some("2001:db8::1"));
    assert_eq!(ip.country_code.as_deref(), Some("VN"));
}

#[test]
fn fetch_rejects_empty_oversized_and_invalid_replies() {
    let big: &'static str = Box::leak("1".repeat(512).into_boxed_str());
    let endpoints = Endpoints {
        ipv4: serve_once("", Duration::ZERO),
        ipv6: serve_once(big, Duration::ZERO),
        country: serve_once("INVALID", Duration::ZERO),
    };
    let ip = fetch(&endpoints, Duration::from_secs(2));
    assert_eq!(ip.ipv4, None);
    assert_eq!(ip.ipv6, None);
    assert_eq!(ip.country_code, None);
}

#[test]
fn fetch_enforces_shared_deadline() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.5", Duration::from_millis(600)),
        ipv6: serve_once("2001:db8::1", Duration::from_millis(600)),
        country: serve_once("US", Duration::from_millis(600)),
    };
    let start = Instant::now();
    let ip = fetch(&endpoints, Duration::from_millis(150));
    assert!(start.elapsed() < Duration::from_millis(500));
    assert_eq!(ip.ipv4, None);
    assert_eq!(ip.ipv6, None);
    assert_eq!(ip.country_code, None);
}
