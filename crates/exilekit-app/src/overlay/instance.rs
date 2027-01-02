// SPDX-License-Identifier: AGPL-3.0-only
//! One window of the app: a second start shows its page in the first.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

/// Single-instance local IPC using TCP loopback port stored in a lockfile (works reliably across
/// Windows & tests without needing admin rights or named-pipe blocking issues).
pub struct InstanceServer {
    stop: Arc<AtomicBool>,
    addr_file: std::path::PathBuf,
    port: u16,
}

impl InstanceServer {
    pub fn listen(name: &str, on_message: impl Fn(String) + Send + 'static) -> Option<Self> {
        use std::io::Read;
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").ok()?;
        let port = listener.local_addr().ok()?.port();
        let addr_file = instance_path(name);
        std::fs::write(&addr_file, port.to_string()).ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = stop.clone();
        std::thread::Builder::new()
            .name("instance-ipc".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop_c.load(Ordering::Acquire) {
                        return;
                    }
                    let Ok(mut stream) = stream else {
                        std::thread::sleep(Duration::from_millis(30));
                        continue;
                    };
                    let mut buf = String::new();
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.read_to_string(&mut buf);
                    let msg = buf.trim().to_owned();
                    if !msg.is_empty() {
                        on_message(msg);
                    }
                }
            })
            .ok()?;
        Some(InstanceServer { stop, addr_file, port })
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(400)); // wakes the thread
        let _ = std::fs::remove_file(&self.addr_file);
    }
}

fn instance_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("{name}.port"))
}

/// Ask an already-open window to switch to `page` (and optional `tab`), returning true if delivered.
pub fn show_open(page: &str, tab: Option<&str>, name: &str) -> bool {
    use std::io::Write;
    use std::net::{SocketAddr, TcpStream};
    let Ok(text) = std::fs::read_to_string(instance_path(name)) else {
        return false;
    };
    let Ok(port) = text.trim().parse::<u16>() else {
        return false;
    };
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) else {
        return false;
    };
    let payload = serde_json::json!({"page": page, "tab": tab}).to_string();
    stream.write_all(payload.as_bytes()).is_ok()
}
