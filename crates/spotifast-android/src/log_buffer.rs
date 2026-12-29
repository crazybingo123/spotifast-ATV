//! Bounded, redacted in-memory diagnostic log buffer for Android.
//!
//! Captures Rust (`log` crate) and Kotlin UI lifecycle events so users can
//! export or share logs directly from the app without `adb logcat`.
//! Automatically masks query parameters and JSON fields that could carry
//! OAuth codes, verifiers, or tokens.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_LINES: usize = 2000;
const MAX_BYTES: usize = 256 * 1024;

const SENSITIVE_KEYS: &[&str] = &[
    "access_token",
    "refresh_token",
    "client_secret",
    "code_verifier",
    "code_challenge",
    "authorization",
    "cookie",
    "code",
    "state",
];

struct LogBuffer {
    lines: VecDeque<String>,
    total_bytes: usize,
    dropped: u64,
}

impl LogBuffer {
    fn new() -> Self {
        Self {
            lines: VecDeque::with_capacity(256),
            total_bytes: 0,
            dropped: 0,
        }
    }

    fn push(&mut self, line: String) {
        let len = line.len() + 1;
        while (self.lines.len() >= MAX_LINES || self.total_bytes + len > MAX_BYTES)
            && !self.lines.is_empty()
        {
            if let Some(old) = self.lines.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.len() + 1);
                self.dropped += 1;
            }
        }
        self.total_bytes += len;
        self.lines.push_back(line);
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.total_bytes = 0;
        self.dropped = 0;
    }
}

static BUFFER: OnceLock<Mutex<LogBuffer>> = OnceLock::new();
static BOOT: OnceLock<Instant> = OnceLock::new();

fn buffer() -> &'static Mutex<LogBuffer> {
    BUFFER.get_or_init(|| Mutex::new(LogBuffer::new()))
}

fn elapsed_ms() -> u64 {
    BOOT.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Returns true if a log record should be retained in the in-memory ring buffer.
/// Keeps `Debug`+ for `spotifast*` crates and `Info`+ for third-party crates.
pub fn should_capture(level: log::Level, target: &str) -> bool {
    if target.starts_with("spotifast") || target.starts_with("Spotifast") {
        level <= log::Level::Debug
    } else {
        level <= log::Level::Info
    }
}

/// Redacts values of sensitive URL query parameters (`key=value`) and JSON
/// string fields (`"key":"value"`) before storing or exporting a log line.
pub fn redact_sensitive(input: &str) -> String {
    let mut out = input.to_string();
    for key in SENSITIVE_KEYS {
        // Mask URL/key=value forms (only when preceded by start, `?`, `&`, whitespace, or `;`).
        out = redact_kv(&out, key);
        // Mask JSON `"key":"..."` forms.
        out = redact_json_str(&out, key);
    }
    out
}

fn redact_kv(input: &str, key: &str) -> String {
    let needle = format!("{key}=");
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find(&needle) {
        let start = cursor + rel;
        let preceded_ok = start == 0
            || matches!(
                input.as_bytes()[start - 1],
                b'?' | b'&' | b';' | b' ' | b'\t' | b'(' | b'[' | b'"' | b'\''
            );
        if !preceded_ok {
            result.push_str(&input[cursor..start + needle.len()]);
            cursor = start + needle.len();
            continue;
        }
        let val_start = start + needle.len();
        let val_end = input[val_start..]
            .find(|c: char| matches!(c, '&' | ' ' | '\t' | '\r' | '\n' | '#' | ')' | ']' | '"' | '\'' | ','))
            .map_or(input.len(), |off| val_start + off);
        result.push_str(&input[cursor..val_start]);
        if val_end > val_start {
            result.push_str("<redacted>");
        }
        cursor = val_end;
    }
    result.push_str(&input[cursor..]);
    result
}

fn redact_json_str(input: &str, key: &str) -> String {
    let needle = format!("\"{key}\"");
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = lower[cursor..].find(&needle) {
        let start = cursor + rel;
        let after_key = start + needle.len();
        let bytes = input.as_bytes();
        let mut idx = after_key;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b':' {
            result.push_str(&input[cursor..after_key]);
            cursor = after_key;
            continue;
        }
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b'"' {
            result.push_str(&input[cursor..idx]);
            cursor = idx;
            continue;
        }
        let val_start = idx + 1;
        let mut val_end = val_start;
        while val_end < bytes.len() {
            if bytes[val_end] == b'\\' && val_end + 1 < bytes.len() {
                val_end += 2;
                continue;
            }
            if bytes[val_end] == b'"' {
                break;
            }
            val_end += 1;
        }
        result.push_str(&input[cursor..val_start]);
        result.push_str("<redacted>");
        cursor = val_end;
    }
    result.push_str(&input[cursor..]);
    result
}

pub fn record(level: log::Level, target: &str, message: &str) {
    if !should_capture(level, target) {
        return;
    }
    let clean = redact_sensitive(message);
    let line = format!("+{:>8}ms [{:<5}] {}: {}", elapsed_ms(), level, target, clean);
    let mut guard = buffer().lock().unwrap_or_else(|p| p.into_inner());
    guard.push(line);
}

pub fn append_external(tag: &str, message: &str) {
    let clean = redact_sensitive(message);
    let line = format!("+{:>8}ms [APP  ] {}: {}", elapsed_ms(), tag, clean);
    let mut guard = buffer().lock().unwrap_or_else(|p| p.into_inner());
    guard.push(line);
}

pub fn export_text() -> String {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let guard = buffer().lock().unwrap_or_else(|p| p.into_inner());
    let mut out = String::with_capacity(guard.total_bytes + 256);
    out.push_str(&format!(
        "=== Spotifast Android Diagnostic Log ===\n\
         Core version: {}\n\
         Export unix time: {unix_secs}\n\
         Buffered lines: {} (dropped oldest: {})\n\
         ========================================\n",
        crate::core_version(),
        guard.lines.len(),
        guard.dropped
    ));
    for line in &guard.lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn clear() {
    let mut guard = buffer().lock().unwrap_or_else(|p| p.into_inner());
    guard.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_oauth_query_params_and_json_tokens() {
        let raw_url = "callback http://127.0.0.1:8989/login?code=SECRET123&state=XYZ789#frag";
        let redacted = redact_sensitive(raw_url);
        assert!(!redacted.contains("SECRET123"));
        assert!(!redacted.contains("XYZ789"));
        assert!(redacted.contains("code=<redacted>"));
        assert!(redacted.contains("state=<redacted>"));

        let raw_json = r#"{"access_token":"tok_abc","refresh_token": "ref_def","ok":true}"#;
        let redacted_json = redact_sensitive(raw_json);
        assert!(!redacted_json.contains("tok_abc"));
        assert!(!redacted_json.contains("ref_def"));
        assert!(redacted_json.contains(r#""ok":true"#));
    }

    #[test]
    fn buffer_enforces_line_cap() {
        let mut buf = LogBuffer::new();
        for i in 0..(MAX_LINES + 50) {
            buf.push(format!("line {i}"));
        }
        assert_eq!(buf.lines.len(), MAX_LINES);
        assert_eq!(buf.dropped, 50);
        assert_eq!(buf.lines.front().map(String::as_str), Some("line 50"));
    }

    #[test]
    fn capture_filter_allows_debug_for_spotifast_only() {
        assert!(should_capture(log::Level::Debug, "spotifast::backend"));
        assert!(should_capture(log::Level::Debug, "spotifast_android::actor"));
        assert!(!should_capture(log::Level::Debug, "tokio::net"));
        assert!(should_capture(log::Level::Info, "tokio::net"));
    }
}
