//! Local TCP listener: one JSON object per line, newline framed.
//!
//! The listener is bound to 127.0.0.1 only. Pausing drops the listener so clients
//! get a normal connection refusal, matching the menu's "暂停接收信封".

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::model::{Flags, Letter, PortPolicy, Theme};

pub enum TcpCmd {
    Pause,
    Resume,
}

pub type Deliver = Arc<dyn Fn(Letter) + Send + Sync>;
pub type OnChange = Arc<dyn Fn() + Send + Sync>;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn spawn(policy: PortPolicy, flags: Arc<Flags>, deliver: Deliver, rx: Receiver<TcpCmd>, on_change: OnChange) {
    *flags.tcp_policy.lock().unwrap_or_else(|e| e.into_inner()) = policy;
    thread::spawn(move || run(flags, deliver, rx, on_change));
}

/// Bind the first free port starting at `start` (auto mode), or exactly `start` (fixed mode).
pub fn bind_range(start: u16) -> Result<(u16, TcpListener), std::io::Error> {
    let mut last = None;
    let end = start.saturating_add(64);
    for candidate in start..=end {
        match TcpListener::bind(("127.0.0.1", candidate)) {
            Ok(l) => return Ok((candidate, l)),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::AddrInUse, "no free port")))
}

fn emit_warning(flags: &Flags, service: &'static str, port: u16, reason: String) {
    let cb = flags.warn.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(cb) = cb {
        cb(service, port, reason);
    }
}

fn run(flags: Arc<Flags>, deliver: Deliver, rx: Receiver<TcpCmd>, on_change: OnChange) {
    loop {
        let policy = *flags.tcp_policy.lock().unwrap_or_else(|e| e.into_inner());
        let mut listener: Option<TcpListener> = None;
        while !flags.paused() {
            if listener.is_none() {
                let attempt = if policy.fixed {
                    TcpListener::bind(("127.0.0.1", policy.requested))
                        .map(|l| (policy.requested, l))
                } else {
                    bind_range(policy.requested)
                };
                match attempt {
                    Ok((actual, l)) => {
                        if let Err(e) = l.set_nonblocking(true) {
                            eprintln!("feihong: set_nonblocking failed: {e}");
                        }
                        flags.tcp_port.store(actual, Ordering::SeqCst);
                        flags.tcp_warned.store(false, Ordering::SeqCst);
                        listener = Some(l);
                        flags.listening.store(true, Ordering::SeqCst);
                        *flags.bind_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        on_change();
                    }
                    Err(e) => {
                        flags.listening.store(false, Ordering::SeqCst);
                        let msg = format!("端口 {} 被占用（{e}）", policy.requested);
                        *flags.bind_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                        if policy.fixed && !flags.tcp_warned.swap(true, Ordering::SeqCst) {
                            emit_warning(&flags, "tcp", policy.requested, msg);
                        }
                        on_change();
                        // Retry after a short wait, but stay responsive to Pause.
                        match rx.recv_timeout(Duration::from_millis(1500)) {
                            Ok(TcpCmd::Pause) => {
                                flags.paused.store(true, Ordering::SeqCst);
                                break;
                            }
                            _ => continue,
                        }
                    }
                }
            }

            if let Some(l) = &listener {
                loop {
                    match l.accept() {
                        Ok((stream, _)) => {
                            let deliver = deliver.clone();
                            let flags = flags.clone();
                            thread::spawn(move || handle_conn(stream, deliver, flags));
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(e) => {
                            eprintln!("feihong: accept failed: {e}");
                            break;
                        }
                    }
                }
            }

            // Block until either a command arrives or it is time to poll accept again.
            if let Some(l) = &listener {
                // The listener itself is nonblocking; waiting here keeps idle CPU at zero
                // while still accepting within one poll interval.
                match rx.recv_timeout(Duration::from_millis(35)) {
                    Ok(TcpCmd::Pause) => {
                        drop(listener.take());
                        flags.listening.store(false, Ordering::SeqCst);
                        flags.paused.store(true, Ordering::SeqCst);
                        on_change();
                        break;
                    }
                    Ok(TcpCmd::Resume) => {}
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                let _ = l;
            }
        }

        // Paused: do not hold a socket at all. Wait for Resume.
        drop(listener);
        flags.listening.store(false, Ordering::SeqCst);
        *flags.bind_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        on_change();
        loop {
            match rx.recv() {
                Ok(TcpCmd::Resume) => {
                    flags.paused.store(false, Ordering::SeqCst);
                    break;
                }
                Ok(TcpCmd::Pause) => {}
                Err(_) => return,
            }
        }
    }
}

fn handle_conn(stream: TcpStream, deliver: Deliver, flags: Arc<Flags>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let Ok(reader_stream) = stream.try_clone() else { return };
    let mut reader = BufReader::new(reader_stream.take(256 * 1024));
    let mut writer = stream;
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = process_line(trimmed, &deliver, &flags);
        if writeln!(writer, "{reply}").is_err() || writer.flush().is_err() {
            break;
        }
        // One line = one transaction; keep the connection open for more lines until EOF.
    }
}

fn err_reply(message: &str) -> String {
    json!({ "ok": false, "error": message }).to_string()
}

fn process_line(line: &str, deliver: &Deliver, flags: &Flags) -> String {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return err_reply(&format!("invalid json: {e}")),
    };
    let obj = match value.as_object() {
        Some(o) => o,
        None => return err_reply("message must be a JSON object"),
    };
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("letter");
    match kind {
        "ping" => return json!({ "ok": true, "status": "pong" }).to_string(),
        "letter" => {}
        other => return err_reply(&format!("unknown type: {other}")),
    }
    let letter = match letter_from_object(obj) {
        Ok(letter) => letter,
        Err(err) => return err_reply(&err),
    };
    if flags.dnd() {
        return json!({
            "ok": false,
            "status": "dnd",
            "error": "Do Not Disturb is on: the letter was not accepted or stored",
        })
        .to_string();
    }
    let id = letter.id.clone();
    let theme = letter.theme.key();
    deliver(letter);
    json!({
        "ok": true,
        "status": "accepted",
        "id": id,
        "theme": theme,
    })
    .to_string()
}

/// Validate and build a [`Letter`] from a JSON object. Shared by the raw TCP line
/// protocol and the MCP `send_letter` tool.
pub fn letter_from_object(obj: &serde_json::Map<String, Value>) -> Result<Letter, String> {
    let theme_raw = obj.get("theme").and_then(Value::as_str).unwrap_or("parchment");
    let Some(theme) = Theme::parse(theme_raw) else {
        return Err(format!(
            "unknown theme: {theme_raw} (expected signal | parchment | feather)"
        ));
    };
    let Some(title) = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err("title is required".to_string());
    };
    if title.chars().count() > 200 {
        return Err("title is too long (max 200 characters)".to_string());
    }
    let body = obj.get("body").and_then(Value::as_str).unwrap_or("");
    if body.chars().count() > 8000 {
        return Err("body is too long (max 8000 characters)".to_string());
    }
    let sender = obj
        .get("sender")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("匿名")
        .to_string();
    let recipient = obj
        .get("recipient")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("你")
        .to_string();
    if sender.chars().count() > 40 || recipient.chars().count() > 40 {
        return Err("sender/recipient is too long (max 40 characters)".to_string());
    }
    let icon = obj
        .get("icon")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(4).collect::<String>());
    let sent_at = obj.get("sent_at").and_then(Value::as_str);
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 64)
        .map(str::to_string)
        .unwrap_or_else(new_id);
    Ok(Letter::new(
        id,
        theme,
        icon,
        sender,
        recipient,
        title.to_string(),
        body.to_string(),
        sent_at,
    ))
}

pub fn new_id() -> String {
    format!(
        "{:x}-{:x}",
        chrono::Utc::now().timestamp_millis() as u64 & 0xffff_ffff,
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

/// Canonical example line used by the README and tests.
#[allow(dead_code)]
pub fn example_payload() -> Value {
    json!({
        "type": "letter",
        "theme": "signal",
        "icon": "✦",
        "sender": "小秘书",
        "recipient": "老板",
        "title": "今晚 8 点发布窗口已确认",
        "body": "发布窗口定在今晚 20:00，相关同学已同步。\n回滚脚本与值班表放在同一份文档里。",
        "sent_at": "2026-12-25T09:30:00+08:00"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Flags;
    use std::sync::Mutex;

    fn deliver_into(out: Arc<Mutex<Vec<Letter>>>) -> Deliver {
        Arc::new(move |l| out.lock().unwrap().push(l))
    }

    #[test]
    fn parses_a_valid_letter() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let flags = Flags::new();
        let reply = process_line(
            r#"{"theme":"signal","icon":"✦","sender":"小秘书","recipient":"老板","title":"标题","body":"第一行\n第二行","sent_at":"2026-12-25T09:30:00+08:00"}"#,
            &deliver_into(out.clone()),
            &flags,
        );
        assert!(reply.contains(r#""ok":true"#), "{reply}");
        assert!(reply.contains(r#""status":"accepted""#), "{reply}");
        let letters = out.lock().unwrap();
        assert_eq!(letters.len(), 1);
        let l = &letters[0];
        assert_eq!(l.theme, Theme::Signal);
        assert_eq!(l.title, "标题");
        assert_eq!(l.sender, "小秘书");
        assert_eq!(l.recipient, "老板");
        assert_eq!(l.body, "第一行\n第二行");
        assert_eq!(l.date, "2026.12.25");
    }

    #[test]
    fn dnd_rejects_and_does_not_deliver() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let flags = Flags::new();
        flags.dnd.store(true, Ordering::SeqCst);
        let reply = process_line(r#"{"title":"被拒的信"}"#, &deliver_into(out.clone()), &flags);
        assert!(reply.contains(r#""ok":false"#), "{reply}");
        assert!(reply.contains(r#""status":"dnd""#), "{reply}");
        assert!(out.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_bad_input_without_delivering() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let flags = Flags::new();
        let d = deliver_into(out.clone());
        for bad in [
            "{oops",
            r#"{"theme":"signal"}"#,
            r#"{"theme":"vaporwave","title":"x"}"#,
            r#"{"type":"email","title":"x"}"#,
        ] {
            let reply = process_line(bad, &d, &flags);
            assert!(reply.contains(r#""ok":false"#), "{bad} -> {reply}");
        }
        assert!(out.lock().unwrap().is_empty());
    }

    #[test]
    fn ping_is_answered_without_delivering() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let flags = Flags::new();
        let reply = process_line(r#"{"type":"ping"}"#, &deliver_into(out.clone()), &flags);
        assert!(reply.contains(r#""status":"pong""#), "{reply}");
        assert!(out.lock().unwrap().is_empty());
    }
}
