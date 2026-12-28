//! Hardened LAN Phone Companion HTTP server on port `8990`.
//!
//! Security properties:
//! - Binds strictly to the TV's active LAN interface IP (never `0.0.0.0`).
//! - Uses a fresh 128-bit random session token (`/pair?t=<token>`) plus a
//!   6-character pairing code shown on the TV screen.
//! - Issues an `HttpOnly; SameSite=Strict` session cookie after pairing.
//! - Validates `Host` (DNS rebinding guard) and `Origin` (CSRF guard) on POSTs.
//! - Sets `Referrer-Policy: no-referrer`, `Cache-Control: no-store`,
//!   `X-Content-Type-Options: nosniff`.
//! - Enforces body size caps (64 KiB JSON/OAuth, 40 MiB MilkDrop uploads).
//! - Auto-expires after 10 minutes.

use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

pub const COMPANION_PORT: u16 = 8990;
pub const SESSION_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_JSON_BODY: usize = 64 * 1024;
const MAX_UPLOAD_BODY: usize = 40 * 1024 * 1024;
const COOKIE_NAME: &str = "spotifast_pair";

#[derive(Clone, Debug, Serialize)]
pub struct CompanionInfo {
    pub url: String,
    pub pairing_code: String,
    pub host_header: String,
    pub expires_in_secs: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AuthWizardState {
    pub web_auth_url: Option<String>,
    pub playback_auth_url: Option<String>,
    pub status_message: String,
    pub client_id: String,
}

pub trait CompanionCallbacks: Send + Sync + 'static {
    fn on_start_web_signin(&self, client_id: &str) -> Result<String, String>;
    fn on_start_playback_signin(&self) -> Result<String, String>;
    fn on_submit_redirect(&self, url: &str) -> Result<(), String>;
    fn on_theme_uploaded(&self, name: &str) -> Result<(), String>;
    fn on_presets_uploaded(&self, count: usize) -> Result<(), String>;
}

struct SharedCompanion {
    token: String,
    pairing_code: String,
    expected_host: String,
    expected_origin: String,
    expires_at: Instant,
    themes_dir: PathBuf,
    milkdrop_dir: PathBuf,
    auth_state: Mutex<AuthWizardState>,
    callbacks: Arc<dyn CompanionCallbacks>,
}

pub struct CompanionHandle {
    pub info: CompanionInfo,
    cancel_tx: watch::Sender<bool>,
    shared: Arc<SharedCompanion>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl CompanionHandle {
    pub fn set_auth_url(&self, url: String, playback: bool) {
        let mut st = self
            .shared
            .auth_state
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if playback {
            st.playback_auth_url = Some(url);
            st.status_message = "Ready for Step 2: authorize playback in Spotify.".to_string();
        } else {
            st.web_auth_url = Some(url);
            st.status_message = "Ready for Step 1: authorize Web API in Spotify.".to_string();
        }
    }

    pub fn stop(&self) {
        let _ = self.cancel_tx.send(true);
        if let Some(handle) = self.thread.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = handle.join();
        }
    }
}

impl Drop for CompanionHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

fn generate_token_and_code() -> (String, String) {
    let mut token_bytes = [0u8; 16];
    let mut code_bytes = [0u8; 6];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom")
        && f.read_exact(&mut token_bytes).is_ok()
        && f.read_exact(&mut code_bytes).is_ok()
    {
        // Independent entropy for both token and pairing code.
    } else {
        // Fallback only for non-Unix test environments; Android always has /dev/urandom.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        token_bytes.copy_from_slice(&nanos.to_le_bytes());
        code_bytes.copy_from_slice(&nanos.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_be_bytes()[..6]);
    }
    let token: String = token_bytes.iter().map(|b| format!("{b:02x}")).collect();
    let code_chars: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let code: String = code_bytes
        .iter()
        .map(|b| code_chars[(*b as usize) % code_chars.len()] as char)
        .collect();
    (token, code)
}

fn ct_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn start_companion(
    lan_ip: IpAddr,
    themes_dir: PathBuf,
    milkdrop_dir: PathBuf,
    callbacks: Arc<dyn CompanionCallbacks>,
) -> Result<CompanionHandle, String> {
    let addr = SocketAddr::new(lan_ip, COMPANION_PORT);
    let std_listener =
        std::net::TcpListener::bind(addr).map_err(|e| format!("bind {addr}: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("nonblocking: {e}"))?;

    let (token, pairing_code) = generate_token_and_code();
    let host_header = addr.to_string();
    let expected_origin = format!("http://{host_header}");
    let url = format!("{expected_origin}/pair?t={token}");
    let expires_at = Instant::now() + SESSION_TTL;

    let shared = Arc::new(SharedCompanion {
        token,
        pairing_code: pairing_code.clone(),
        expected_host: host_header.clone(),
        expected_origin,
        expires_at,
        themes_dir,
        milkdrop_dir,
        auth_state: Mutex::new(AuthWizardState {
            status_message: "Enter your Spotify Client ID to begin Step 1.".to_string(),
            ..AuthWizardState::default()
        }),
        callbacks,
    });

    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let server_shared = Arc::clone(&shared);

    let thread_handle = std::thread::Builder::new()
        .name("spotifast-companion".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let Ok(listener) = TcpListener::from_std(std_listener) else {
                    return;
                };
                let conn_limit = Arc::new(tokio::sync::Semaphore::new(8));
                let deadline = tokio::time::sleep(SESSION_TTL);
                tokio::pin!(deadline);

                loop {
                    tokio::select! {
                        accepted = listener.accept() => {
                            if let Ok((stream, _peer)) = accepted {
                                if let Ok(permit) = Arc::clone(&conn_limit).try_acquire_owned() {
                                    let s = Arc::clone(&server_shared);
                                    tokio::spawn(async move {
                                        let _permit = permit;
                                        let _ = handle_conn(stream, s).await;
                                    });
                                }
                            }
                        }
                        _ = cancel_rx.changed() => {
                            if *cancel_rx.borrow() {
                                break;
                            }
                        }
                        _ = &mut deadline => {
                            break;
                        }
                    }
                }
            });
        })
        .map_err(|e| format!("spawn companion thread: {e}"))?;

    Ok(CompanionHandle {
        info: CompanionInfo {
            url,
            pairing_code,
            host_header,
            expires_in_secs: SESSION_TTL.as_secs(),
        },
        cancel_tx,
        shared,
        thread: Mutex::new(Some(thread_handle)),
    })
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn cookie_token(headers: &[(String, String)]) -> Option<String> {
    let raw = header_value(headers, "cookie")?;
    for part in raw.split(';') {
        let part = part.trim();
        if let Some(val) = part.strip_prefix(&format!("{COOKIE_NAME}=")) {
            return Some(val.to_string());
        }
    }
    None
}

fn valid_host(headers: &[(String, String)], expected_host: &str) -> bool {
    header_value(headers, "host").is_some_and(|h| h.eq_ignore_ascii_case(expected_host))
}

fn valid_origin(headers: &[(String, String)], expected_origin: &str) -> bool {
    match header_value(headers, "origin") {
        Some(origin) => origin.eq_ignore_ascii_case(expected_origin),
        None => header_value(headers, "x-spotifast-companion") == Some("1"),
    }
}

async fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Referrer-Policy: no-referrer\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\
         {extra_headers}\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.shutdown().await
}

async fn write_json(stream: &mut TcpStream, status: &str, val: serde_json::Value) {
    let body = serde_json::to_vec(&val).unwrap_or_else(|_| b"{}".to_vec());
    let _ = write_response(stream, status, "application/json; charset=utf-8", "", &body).await;
}

async fn handle_conn(mut stream: TcpStream, shared: Arc<SharedCompanion>) -> std::io::Result<()> {
    if Instant::now() >= shared.expires_at {
        return write_response(
            &mut stream,
            "410 Gone",
            "text/plain",
            "",
            b"Session expired",
        )
        .await;
    }

    // Read headers (bounded to 16 KiB).
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut tmp))
            .await
            .ok()
            .and_then(|r| r.ok())
            .unwrap_or(0);
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 16 * 1024 {
            return write_response(
                &mut stream,
                "431 Request Header Fields Too Large",
                "text/plain",
                "",
                b"Headers too large",
            )
            .await;
        }
    };

    let head_str = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head_str.split("\r\n");
    let Some(req_line) = lines.next() else {
        return Ok(());
    };
    let mut parts = req_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return Ok(());
    };

    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }

    if !valid_host(&headers, &shared.expected_host) {
        return write_response(
            &mut stream,
            "403 Forbidden",
            "text/plain",
            "",
            b"Invalid Host",
        )
        .await;
    }

    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let already_body = &buf[header_end + 4..];

    // Pairing handshake sets HttpOnly; SameSite=Strict cookie.
    if method == "GET" && path == "/pair" {
        let q_token = query
            .split('&')
            .find_map(|p| p.strip_prefix("t="))
            .unwrap_or("");
        if !ct_eq(q_token, &shared.token) {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain",
                "",
                b"Invalid pairing token",
            )
            .await;
        }
        let cookie = format!(
            "Set-Cookie: {COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/\r\n",
            shared.token
        );
        return write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            &cookie,
            COMPANION_HTML.as_bytes(),
        )
        .await;
    }

    // Manual 6-character pairing-code handshake for users who type http://<tv-ip>:8990/
    if method == "POST" && path == "/pair-code" {
        if !valid_origin(&headers, &shared.expected_origin) {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain",
                "",
                b"Invalid Origin",
            )
            .await;
        }
        let content_len: usize = header_value(&headers, "content-length")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0)
            .min(1024);
        let mut body = Vec::with_capacity(content_len);
        body.extend_from_slice(&already_body[..already_body.len().min(content_len)]);
        while body.len() < content_len {
            let need = (content_len - body.len()).min(1024);
            let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut tmp[..need]))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or(0);
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }
        let code = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|v| v.get("code").and_then(|c| c.as_str()).map(str::to_string))
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if !ct_eq(&code, &shared.pairing_code) {
            write_json(
                &mut stream,
                "403 Forbidden",
                serde_json::json!({"ok": false, "error": "Invalid pairing code"}),
            )
            .await;
            return Ok(());
        }
        let cookie = format!(
            "Set-Cookie: {COOKIE_NAME}={}; HttpOnly; SameSite=Strict; Path=/\r\n",
            shared.token
        );
        let ok_body = b"{\"ok\":true}";
        return write_response(
            &mut stream,
            "200 OK",
            "application/json; charset=utf-8",
            &cookie,
            ok_body,
        )
        .await;
    }

    // All other routes require the pairing cookie.
    let authed = cookie_token(&headers).is_some_and(|t| ct_eq(&t, &shared.token));
    if !authed {
        if method == "GET" && (path == "/" || path == "/index.html") {
            return write_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                "",
                PAIR_CODE_HTML.as_bytes(),
            )
            .await;
        }
        return write_response(
            &mut stream,
            "401 Unauthorized",
            "text/plain",
            "",
            b"Scan the TV QR code or enter the pairing code at /",
        )
        .await;
    }

    if method == "GET" && (path == "/" || path == "/index.html") {
        return write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            "",
            COMPANION_HTML.as_bytes(),
        )
        .await;
    }

    if method == "GET" && path == "/api/state" {
        let st = shared
            .auth_state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        write_json(
            &mut stream,
            "200 OK",
            serde_json::to_value(st).unwrap_or_default(),
        )
        .await;
        return Ok(());
    }

    if method == "POST" {
        if !valid_origin(&headers, &shared.expected_origin) {
            return write_response(
                &mut stream,
                "403 Forbidden",
                "text/plain",
                "",
                b"Invalid Origin",
            )
            .await;
        }

        let max_len = if path == "/api/upload/presets" {
            MAX_UPLOAD_BODY
        } else {
            MAX_JSON_BODY
        };
        let content_len: usize = header_value(&headers, "content-length")
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if content_len > max_len {
            return write_response(
                &mut stream,
                "413 Payload Too Large",
                "text/plain",
                "",
                b"Upload too large",
            )
            .await;
        }

        let mut body = Vec::with_capacity(content_len.min(64 * 1024));
        body.extend_from_slice(&already_body[..already_body.len().min(content_len)]);
        while body.len() < content_len {
            let need = (content_len - body.len()).min(16 * 1024);
            let n = tokio::time::timeout(Duration::from_secs(30), stream.read(&mut tmp[..need]))
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or(0);
            if n == 0 {
                break;
            }
            body.extend_from_slice(&tmp[..n]);
        }

        match path {
            "/api/auth/web" => {
                let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": "invalid json"}),
                    )
                    .await;
                    return Ok(());
                };
                let client_id = v
                    .get("client_id")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .trim();
                match shared.callbacks.on_start_web_signin(client_id) {
                    Ok(url) => {
                        shared
                            .auth_state
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .client_id = client_id.to_string();
                        write_json(
                            &mut stream,
                            "200 OK",
                            serde_json::json!({"ok": true, "url": url}),
                        )
                        .await;
                    }
                    Err(err) => {
                        write_json(
                            &mut stream,
                            "400 Bad Request",
                            serde_json::json!({"ok": false, "error": err}),
                        )
                        .await
                    }
                }
            }
            "/api/auth/playback" => match shared.callbacks.on_start_playback_signin() {
                Ok(url) => {
                    write_json(
                        &mut stream,
                        "200 OK",
                        serde_json::json!({"ok": true, "url": url}),
                    )
                    .await
                }
                Err(err) => {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": err}),
                    )
                    .await
                }
            },
            "/api/auth/redirect" => {
                let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body) else {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": "invalid json"}),
                    )
                    .await;
                    return Ok(());
                };
                let url = v.get("url").and_then(|x| x.as_str()).unwrap_or("").trim();
                match shared.callbacks.on_submit_redirect(url) {
                    Ok(()) => {
                        write_json(&mut stream, "200 OK", serde_json::json!({"ok": true})).await
                    }
                    Err(err) => {
                        write_json(
                            &mut stream,
                            "400 Bad Request",
                            serde_json::json!({"ok": false, "error": err}),
                        )
                        .await
                    }
                }
            }
            "/api/upload/theme" => {
                let name = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("name="))
                    .unwrap_or("custom-theme.json");
                let safe_name = sanitize_filename(name, "json");
                if serde_json::from_slice::<serde_json::Value>(&body).is_err() {
                    write_json(
                        &mut stream,
                        "400 Bad Request",
                        serde_json::json!({"ok": false, "error": "theme must be valid JSON"}),
                    )
                    .await;
                    return Ok(());
                }
                let _ = std::fs::create_dir_all(&shared.themes_dir);
                let out_path = shared.themes_dir.join(&safe_name);
                match std::fs::write(&out_path, &body) {
                    Ok(()) => {
                        let _ = shared.callbacks.on_theme_uploaded(&safe_name);
                        write_json(
                            &mut stream,
                            "200 OK",
                            serde_json::json!({"ok": true, "name": safe_name}),
                        )
                        .await;
                    }
                    Err(e) => {
                        write_json(
                            &mut stream,
                            "500 Internal Server Error",
                            serde_json::json!({"ok": false, "error": e.to_string()}),
                        )
                        .await
                    }
                }
            }
            "/api/upload/presets" => {
                let name = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("name="))
                    .unwrap_or("presets.zip");
                let _ = std::fs::create_dir_all(&shared.milkdrop_dir);
                if name.to_ascii_lowercase().ends_with(".milk") {
                    let safe_name = sanitize_filename(name, "milk");
                    match std::fs::write(shared.milkdrop_dir.join(&safe_name), &body) {
                        Ok(()) => {
                            let _ = shared.callbacks.on_presets_uploaded(1);
                            write_json(
                                &mut stream,
                                "200 OK",
                                serde_json::json!({"ok": true, "count": 1}),
                            )
                            .await;
                        }
                        Err(e) => {
                            write_json(
                                &mut stream,
                                "500 Internal Server Error",
                                serde_json::json!({"ok": false, "error": e.to_string()}),
                            )
                            .await
                        }
                    }
                } else {
                    match spotifast::milkdrop::unpack_presets(&body, &shared.milkdrop_dir) {
                        Ok(count) => {
                            let _ = shared.callbacks.on_presets_uploaded(count);
                            write_json(
                                &mut stream,
                                "200 OK",
                                serde_json::json!({"ok": true, "count": count}),
                            )
                            .await;
                        }
                        Err(e) => {
                            write_json(
                                &mut stream,
                                "400 Bad Request",
                                serde_json::json!({"ok": false, "error": e}),
                            )
                            .await
                        }
                    }
                }
            }
            _ => {
                write_json(
                    &mut stream,
                    "404 Not Found",
                    serde_json::json!({"ok": false, "error": "not found"}),
                )
                .await
            }
        }
        return Ok(());
    }

    write_response(&mut stream, "404 Not Found", "text/plain", "", b"Not found").await
}

fn sanitize_filename(raw: &str, required_ext: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("upload");
    let cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if cleaned.is_empty() || cleaned.starts_with('.') {
        format!("upload.{required_ext}")
    } else if cleaned
        .to_ascii_lowercase()
        .ends_with(&format!(".{required_ext}"))
    {
        cleaned
    } else {
        format!("{cleaned}.{required_ext}")
    }
}

const COMPANION_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Spotifast TV Companion</title>
<style>
  body{font-family:system-ui,-apple-system,sans-serif;background:#121214;color:#f2f2f5;margin:0;padding:18px;max-width:640px;margin-inline:auto}
  h1{font-size:20px;margin:0 0 12px}
  .tabs{display:flex;gap:8px;margin-bottom:16px}
  button{background:#232329;color:#f2f2f5;border:1px solid #3a3a44;border-radius:8px;padding:10px 14px;font-size:14px;cursor:pointer}
  button.primary{background:#1db954;color:#0a0a0c;border-color:#1db954;font-weight:600}
  .card{background:#1a1a1f;border:1px solid #2b2b33;border-radius:12px;padding:16px;margin-bottom:14px}
  input,textarea{width:100%;box-sizing:border-box;background:#101014;color:#fff;border:1px solid #383842;border-radius:8px;padding:10px;margin:8px 0 12px;font-size:14px}
  .muted{color:#a0a0ac;font-size:13px}
  .hidden{display:none}
  #status{padding:10px 12px;border-radius:8px;background:#1d2420;color:#8ee8ab;font-size:13px;margin-top:10px}
</style>
</head>
<body>
<h1>Spotifast TV Companion</h1>
<div class="tabs">
  <button onclick="showTab('auth')">Sign-In</button>
  <button onclick="showTab('themes')">Themes</button>
  <button onclick="showTab('presets')">MilkDrop</button>
</div>
<div id="tab-auth">
  <div class="card">
    <strong>Step 1 — Web API (Personal Spotify Client ID)</strong>
    <p class="muted">Create a Spotify Developer app with redirect URI <code>http://127.0.0.1:8989/login</code>, then paste its 32-char Client ID.</p>
    <input id="clientId" placeholder="Spotify Client ID">
    <button class="primary" onclick="startWeb()">Authorize Web API in Spotify</button>
  </div>
  <div class="card">
    <strong>Step 2 — Playback Grant</strong>
    <p class="muted">After Step 1 completes, authorize playback (redirects to <code>127.0.0.1:8898/login</code>).</p>
    <button onclick="startPlayback()">Authorize Playback in Spotify</button>
  </div>
  <div class="card">
    <strong>Paste Redirect Callback URL</strong>
    <p class="muted">After Spotify redirects to the <code>127.0.0.1</code> error page on your phone, copy the full address-bar URL and paste it here.</p>
    <textarea id="redirectUrl" rows="3" placeholder="http://127.0.0.1:8989/login?code=...&state=..."></textarea>
    <button class="primary" onclick="submitRedirect()">Submit Callback URL</button>
  </div>
</div>
<div id="tab-themes" class="hidden">
  <div class="card">
    <strong>Upload Custom Theme (.json)</strong>
    <input id="themeFile" type="file" accept=".json,application/json">
    <button class="primary" onclick="uploadTheme()">Upload Theme</button>
  </div>
</div>
<div id="tab-presets" class="hidden">
  <div class="card">
    <strong>Upload MilkDrop Preset (.milk or .zip)</strong>
    <input id="presetFile" type="file" accept=".milk,.zip">
    <button class="primary" onclick="uploadPreset()">Upload Presets</button>
  </div>
</div>
<div id="status">Paired with Spotifast TV.</div>
<script>
const statusEl = document.getElementById('status');
function showTab(name){
  ['auth','themes','presets'].forEach(t=>document.getElementById('tab-'+t).classList.toggle('hidden', t!==name));
}
async function postJson(url, data){
  const r = await fetch(url,{method:'POST',headers:{'Content-Type':'application/json','X-Spotifast-Companion':'1'},body:JSON.stringify(data)});
  return r.json();
}
async function startWeb(){
  const cid = document.getElementById('clientId').value.trim();
  const res = await postJson('/api/auth/web',{client_id:cid});
  if(res.ok && res.url){ statusEl.textContent='Opening Spotify...'; window.open(res.url,'_blank','noopener'); }
  else statusEl.textContent='Error: '+(res.error||'failed');
}
async function startPlayback(){
  const res = await postJson('/api/auth/playback',{});
  if(res.ok && res.url){ statusEl.textContent='Opening Spotify playback auth...'; window.open(res.url,'_blank','noopener'); }
  else statusEl.textContent='Error: '+(res.error||'failed');
}
async function submitRedirect(){
  const u = document.getElementById('redirectUrl').value.trim();
  const res = await postJson('/api/auth/redirect',{url:u});
  statusEl.textContent = res.ok ? 'Callback submitted to TV!' : 'Error: '+(res.error||'failed');
}
async function uploadTheme(){
  const f = document.getElementById('themeFile').files[0]; if(!f) return;
  const r = await fetch('/api/upload/theme?name='+encodeURIComponent(f.name),{method:'POST',headers:{'X-Spotifast-Companion':'1'},body:await f.arrayBuffer()});
  const res = await r.json();
  statusEl.textContent = res.ok ? 'Uploaded theme '+res.name : 'Error: '+(res.error||'failed');
}
async function uploadPreset(){
  const f = document.getElementById('presetFile').files[0]; if(!f) return;
  const r = await fetch('/api/upload/presets?name='+encodeURIComponent(f.name),{method:'POST',headers:{'X-Spotifast-Companion':'1'},body:await f.arrayBuffer()});
  const res = await r.json();
  statusEl.textContent = res.ok ? 'Installed '+res.count+' preset(s)' : 'Error: '+(res.error||'failed');
}
</script>
</body>
</html>
"#;

const PAIR_CODE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Pair with Spotifast TV</title>
<style>
  body{font-family:system-ui,-apple-system,sans-serif;background:#121214;color:#f2f2f5;margin:0;padding:24px;max-width:440px;margin-inline:auto}
  h1{font-size:22px;margin:0 0 10px}
  .card{background:#1a1a1f;border:1px solid #2b2b33;border-radius:14px;padding:20px;margin-top:16px}
  input{width:100%;box-sizing:border-box;background:#101014;color:#fff;border:1px solid #383842;border-radius:10px;padding:14px;font-size:22px;letter-spacing:4px;text-transform:uppercase;text-align:center;margin:12px 0}
  button{width:100%;background:#1db954;color:#0a0a0c;border:none;border-radius:999px;padding:12px 16px;font-size:15px;font-weight:700;cursor:pointer}
  .muted{color:#a0a0ac;font-size:13px;margin:0}
  #msg{margin-top:12px;font-size:13px;color:#ff8a8a}
</style>
</head>
<body>
<h1>Spotifast TV</h1>
<p class="muted">Enter the 6-character pairing code shown on your TV.</p>
<div class="card">
  <input id="code" maxlength="6" autocomplete="off" placeholder="XXXXXX">
  <button onclick="pair()">Pair TV</button>
  <div id="msg"></div>
</div>
<script>
async function pair(){
  const code = document.getElementById('code').value.trim().toUpperCase();
  const r = await fetch('/pair-code',{method:'POST',headers:{'Content-Type':'application/json','X-Spotifast-Companion':'1'},body:JSON.stringify({code})});
  const res = await r.json();
  if(res.ok){ window.location.href = '/'; }
  else { document.getElementById('msg').textContent = res.error || 'Pairing failed'; }
}
</script>
</body>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopCallbacks;

    impl CompanionCallbacks for NoopCallbacks {
        fn on_start_web_signin(&self, _: &str) -> Result<String, String> {
            Ok(String::new())
        }
        fn on_start_playback_signin(&self) -> Result<String, String> {
            Ok(String::new())
        }
        fn on_submit_redirect(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn on_theme_uploaded(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn on_presets_uploaded(&self, _: usize) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn constant_time_compare_works() {
        assert!(ct_eq("abc123", "abc123"));
        assert!(!ct_eq("abc123", "abc124"));
        assert!(!ct_eq("abc", "abcd"));
    }

    #[test]
    fn host_and_origin_validation_blocks_rebinding_and_csrf() {
        let headers = vec![
            ("Host".to_string(), "192.168.1.50:8990".to_string()),
            ("Origin".to_string(), "http://192.168.1.50:8990".to_string()),
        ];
        assert!(valid_host(&headers, "192.168.1.50:8990"));
        assert!(!valid_host(&headers, "evil.example:8990"));
        assert!(valid_origin(&headers, "http://192.168.1.50:8990"));
        assert!(!valid_origin(&headers, "http://evil.example"));
    }

    #[test]
    fn token_and_code_have_expected_lengths() {
        let (tok, code) = generate_token_and_code();
        assert_eq!(tok.len(), 32);
        assert!(tok.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(code.len(), 6);
        assert!(code.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn sanitizes_upload_filenames() {
        assert_eq!(
            sanitize_filename("../../evil/my theme!.json", "json"),
            "mytheme.json"
        );
        assert_eq!(sanitize_filename("cool.milk", "milk"), "cool.milk");
        assert_eq!(sanitize_filename(".hidden", "json"), "upload.json");
    }

    #[test]
    fn stop_releases_companion_port_for_immediate_rebind() {
        let dir = std::env::temp_dir().join(format!("spotifast-comp-test-{}", std::process::id()));
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let first = start_companion(ip, dir.clone(), dir.clone(), Arc::new(NoopCallbacks))
            .expect("initial companion bind should succeed");
        first.stop();
        let second = start_companion(ip, dir.clone(), dir, Arc::new(NoopCallbacks))
            .expect("rebind after stop should succeed without EADDRINUSE");
        assert_ne!(first.info.url, second.info.url);
        second.stop();
    }
}
