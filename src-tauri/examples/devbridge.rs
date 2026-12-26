//! Hosts the real backend without a window, so end-to-end tests can drive the UI in a browser.
//!
//! `cargo run -p bakunet --features devbridge --example devbridge -- DATA_DIR [PORT]`
//!
//! Development only. It listens on loopback, and every call needs a custom header, which a foreign
//! web page cannot send without a CORS preflight that this server never answers.

use bakunet_lib::{configure, secrets::MemoryStore};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};
use tauri::{
    Listener,
    test::{INVOKE_KEY, get_ipc_response, mock_builder},
    webview::InvokeRequest,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const EVENTS: &[&str] =
    &["settings", "network", "devices", "discovery", "monitors", "topology", "integrations", "events", "bandwidth", "connectivity", "diag"];
const SHIM: &str = include_str!("devbridge.js");

/// Sequence number, event name, JSON payload
type Entry = (u64, String, String);

#[derive(Default)]
struct Log {
    /// Last sequence number, and recent events
    items: Mutex<(u64, VecDeque<Entry>)>,
    ready: Condvar,
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("usage: devbridge DATA_DIR [PORT]"));
    let port: u16 = args.next().and_then(|p| p.parse().ok()).unwrap_or(1431);
    let app = configure(mock_builder(), Arc::new(MemoryStore::default()), Some(dir)).build(tauri::generate_context!()).expect("build app");
    let log = Arc::new(Log::default());
    for name in EVENTS {
        let log = log.clone();
        app.listen_any(*name, move |e| {
            let mut g = log.items.lock().unwrap();
            g.0 += 1;
            let seq = g.0;
            g.1.push_back((seq, (*name).into(), e.payload().into()));
            while g.1.len() > 2000 {
                g.1.pop_front();
            }
            log.ready.notify_all();
        });
    }
    // The same policy as the app, so tests notice a violation. Only the bridge's own calls are added.
    let csp =
        app.config().app.security.csp.as_ref().expect("a content security policy").to_string().replace("connect-src", "connect-src 'self'");
    let csp: Arc<str> = csp.into();
    let handle = app.handle().clone();
    let serve_all = move || {
        tauri::async_runtime::block_on(async move {
            let l = TcpListener::bind(("127.0.0.1", port)).await.expect("bind");
            println!("BakuNet dev bridge: http://127.0.0.1:{port}");
            while let Ok((s, _)) = l.accept().await {
                let (h, log, csp) = (handle.clone(), log.clone(), csp.clone());
                tauri::async_runtime::spawn(async move { drop(serve(s, h, log, &csp).await) });
            }
        });
    };
    // The state exists once the app is ready. A request before that would fail.
    let mut serve_all = Some(serve_all);
    app.run(move |_, event| {
        if let tauri::RunEvent::Ready = event
            && let Some(f) = serve_all.take()
        {
            std::thread::spawn(f);
        }
    });
}

async fn serve(stream: TcpStream, app: tauri::AppHandle<tauri::test::MockRuntime>, log: Arc<Log>, csp: &str) -> std::io::Result<()> {
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).await?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("/").to_string());
    let (mut len, mut trusted) = (0usize, false);
    loop {
        let mut h = String::new();
        r.read_line(&mut h).await?;
        let h = h.trim().to_ascii_lowercase();
        if h.is_empty() {
            break;
        }
        if let Some(v) = h.strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        trusted |= h == "x-bakunet-bridge: 1";
    }
    let mut body = vec![0; len.min(10_000_000)];
    r.read_exact(&mut body).await?;
    let (code, kind, out): (&str, &str, Vec<u8>) = match (method.as_str(), path.as_str()) {
        ("POST", _) if !trusted => ("403 Forbidden", "text/plain", vec![]),
        ("POST", p) if p.starts_with("/invoke/") => {
            let cmd = p["/invoke/".len()..].replace("%7C", "|");
            let args: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
            let done = tokio::task::spawn_blocking(move || {
                use tauri::Manager;
                let w = app.get_webview_window("main").expect("main window");
                let url = if cfg!(any(windows, target_os = "android")) { "http://tauri.localhost" } else { "tauri://localhost" };
                get_ipc_response(
                    &w,
                    InvokeRequest {
                        cmd,
                        callback: tauri::ipc::CallbackFn(0),
                        error: tauri::ipc::CallbackFn(1),
                        url: url.parse().unwrap(),
                        body: args.into(),
                        headers: Default::default(),
                        invoke_key: INVOKE_KEY.into(),
                    },
                )
            })
            .await;
            match done {
                Ok(Ok(b)) => {
                    ("200 OK", "application/json", b.deserialize::<serde_json::Value>().unwrap_or_default().to_string().into_bytes())
                }
                Ok(Err(e)) => ("400 Bad Request", "application/json", e.to_string().into_bytes()),
                Err(e) => ("500 Internal Server Error", "application/json", serde_json::json!(e.to_string()).to_string().into_bytes()),
            }
        }
        ("POST", p) if p.starts_with("/events/") => {
            let after: u64 = p["/events/".len()..].parse().unwrap_or(0);
            let out = tokio::task::spawn_blocking(move || {
                let g = log.items.lock().unwrap();
                let (g, _) = log.ready.wait_timeout_while(g, Duration::from_secs(20), |g| g.0 <= after).unwrap();
                let list: Vec<String> = g.1.iter().filter(|e| e.0 > after).map(|(n, k, v)| format!("[{n},\"{k}\",{v}]")).collect();
                format!("[{}]", list.join(","))
            })
            .await
            .unwrap_or_default();
            ("200 OK", "application/json", out.into_bytes())
        }
        ("GET", "/devbridge.js") => ("200 OK", "text/javascript", SHIM.into()),
        ("GET", p) => {
            let name = p.split('?').next().unwrap_or("/").trim_start_matches('/');
            let name = if name.is_empty() { "index.html" } else { name };
            let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../dist").join(name);
            match std::fs::read(&file) {
                Ok(b) if !name.contains("..") => {
                    let kind = match name.rsplit('.').next() {
                        Some("html") => "text/html",
                        Some("js") => "text/javascript",
                        Some("css") => "text/css",
                        Some("svg") => "image/svg+xml",
                        _ => "application/octet-stream",
                    };
                    let b = if name == "index.html" {
                        String::from_utf8_lossy(&b).replacen("<head>", "<head><script src=\"/devbridge.js\"></script>", 1).into_bytes()
                    } else {
                        b
                    };
                    ("200 OK", kind, b)
                }
                _ => ("404 Not Found", "text/plain", vec![]),
            }
        }
        _ => ("405 Method Not Allowed", "text/plain", vec![]),
    };
    let mut s = r.into_inner();
    s.write_all(
        format!(
            "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {csp}\r\nConnection: close\r\n\r\n",
            out.len()
        )
        .as_bytes(),
    )
    .await?;
    s.write_all(&out).await
}
