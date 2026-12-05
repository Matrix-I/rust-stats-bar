use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::{Duration, Instant};

use statsbard::public_ip::Endpoints;
use statsbard::worker::{Worker, WorkerResult};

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
fn worker_runs_off_main_thread_coalesces_jobs_and_preserves_generation() {
    let endpoints = Endpoints {
        ipv4: serve_once("203.0.113.9", Duration::from_millis(150)),
        ipv6: serve_once("", Duration::ZERO),
        country: serve_once("US", Duration::ZERO),
    };
    let mut worker = Worker::spawn(endpoints);

    let start = Instant::now();
    assert!(worker.request_public_ip(7));
    assert!(
        !worker.request_public_ip(7),
        "duplicate in-flight public_ip must coalesce"
    );
    assert!(worker.request_ping(7, "127.0.0.1".to_owned()));
    assert!(
        !worker.request_ping(7, "127.0.0.1".to_owned()),
        "duplicate in-flight ping must coalesce"
    );
    assert!(
        start.elapsed() < Duration::from_millis(50),
        "requests must not block caller"
    );

    let mut saw_ip = false;
    let mut saw_ping = false;
    for _ in 0..2 {
        match async_io::block_on(worker.recv()).expect("worker result") {
            WorkerResult::PublicIp { generation, ip } => {
                assert_eq!(generation, 7);
                assert_eq!(ip.ipv4.as_deref(), Some("203.0.113.9"));
                assert_eq!(ip.country_code.as_deref(), Some("US"));
                saw_ip = true;
            }
            WorkerResult::Ping { generation, stats } => {
                assert_eq!(generation, 7);
                assert!(stats.is_some());
                saw_ping = true;
            }
        }
    }
    assert!(saw_ip && saw_ping);
    assert!(worker.request_public_ip(8));
    assert!(worker.request_ping(8, "127.0.0.1".to_owned()));
}
