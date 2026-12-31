//! Loopback mock of the GitHub releases API for tests/ui/update_sim_test.sh (std only).
//!
//! Usage: update_mock_server <port> <releases.json> [requests.log] [delay_ms]
//!
//! Answers every HTTP GET with the current contents of <releases.json> (re-read on every
//! request, so the test can switch the simulated release between checks) and appends the
//! request line to <requests.log> when given. The optional delay_ms (WP4 F145 concurrency test)
//! sleeps before answering so two updater processes overlap. The updater reaches it only
//! through the loopback-only Z0_UPDATER_API_BASE test override. Test tool only — never used by
//! the app.
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::TcpListener;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(18124);
    let json_path = args.get(2).cloned().unwrap_or_else(|| "releases.json".to_string());
    let log_path = args.get(3).cloned().unwrap_or_default();
    let delay_ms: u64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(0);
    let listener = TcpListener::bind(("127.0.0.1", port)).expect("bind mock port");
    eprintln!("update_mock_server listening on 127.0.0.1:{port}");
    for stream in listener.incoming() {
        let Ok(mut s) = stream else { continue };
        let delay_ms = delay_ms;
        let log_path = log_path.clone();
        let json_path = json_path.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            let n = s.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let first = req.lines().next().unwrap_or("").to_string();
            if !log_path.is_empty() {
                if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
                    let _ = writeln!(f, "{first}");
                }
            }
            if delay_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms));
            }
            let body = std::fs::read_to_string(&json_path).unwrap_or_else(|_| "[]".to_string());
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        });
    }
}
