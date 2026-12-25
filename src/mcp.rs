//! Local MCP endpoint (Streamable HTTP, stateless) and the `/setup` page that tells an
//! AI assistant how to install and use Envelope as an MCP server.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::model::{Flags, PortPolicy};
use crate::server::{Deliver, OnChange};

pub const APP_VERSION: &str = "0.7.0";
const MCP_PROTOCOL_DEFAULT: &str = "2025-06-18";
const MCP_PROTOCOL_KNOWN: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

pub fn spawn(policy: PortPolicy, flags: Arc<Flags>, deliver: Deliver, on_change: OnChange) {
    *flags.mcp_policy.lock().unwrap_or_else(|e| e.into_inner()) = policy;
    thread::spawn(move || run(flags, deliver, on_change));
}

fn run(flags: Arc<Flags>, deliver: Deliver, on_change: OnChange) {
    loop {
        let policy = *flags.mcp_policy.lock().unwrap_or_else(|e| e.into_inner());
        let attempt = if policy.fixed {
            TcpListener::bind(("127.0.0.1", policy.requested)).map(|l| (policy.requested, l))
        } else {
            crate::server::bind_range(policy.requested)
        };
        match attempt {
            Ok((actual, listener)) => {
                flags.mcp_port.store(actual, Ordering::SeqCst);
                flags.mcp_warned.store(false, Ordering::SeqCst);
                flags.mcp_listening.store(true, Ordering::SeqCst);
                *flags.mcp_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
                on_change();
                for stream in listener.incoming() {
                    match stream {
                        Ok(stream) => {
                            let flags = flags.clone();
                            let deliver = deliver.clone();
                            let on_change = on_change.clone();
                            thread::spawn(move || {
                                handle_http(stream, flags, deliver, on_change);
                            });
                        }
                        Err(e) => {
                            eprintln!("feihong: mcp accept failed: {e}");
                            break;
                        }
                    }
                }
                flags.mcp_listening.store(false, Ordering::SeqCst);
                *flags.mcp_error.lock().unwrap_or_else(|e| e.into_inner()) =
                    Some(format!("MCP 端口 {} 已中断，正在重试…", policy.requested));
                on_change();
                thread::sleep(Duration::from_millis(500));
            }
            Err(e) => {
                flags.mcp_listening.store(false, Ordering::SeqCst);
                let msg = format!("端口 {} 被占用（{e}）", policy.requested);
                *flags.mcp_error.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg.clone());
                if policy.fixed && !flags.mcp_warned.swap(true, Ordering::SeqCst) {
                    let cb = flags.warn.lock().unwrap_or_else(|e| e.into_inner()).clone();
                    if let Some(cb) = cb {
                        cb("mcp", policy.requested, msg);
                    }
                }
                on_change();
                thread::sleep(Duration::from_millis(1500));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8], head_only: bool) {
    respond_extra(stream, status, content_type, body, head_only, "");
}

fn respond_extra(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
    extra_headers: &str,
) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Expose-Headers: Mcp-Session-Id\r\n{extra_headers}\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    if !head_only {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn handle_http(
    mut stream: TcpStream,
    flags: Arc<Flags>,
    deliver: Deliver,
    on_change: OnChange,
) {
    let mcp_port = flags.mcp_port();
    let tcp_port = flags.tcp_port();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let mut buf: Vec<u8> = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find_bytes(&buf, b"\r\n\r\n") {
                    header_end = pos;
                    break;
                }
                if buf.len() > 64 * 1024 {
                    respond(&mut stream, "431 Request Header Fields Too Large", "text/plain; charset=utf-8", b"headers too large", false);
                    return;
                }
            }
            Err(_) => return,
        }
    }

    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");

    let mut content_length = 0usize;
    let mut wants_html = false;
    let mut session: Option<String> = None;
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim();
            if key.eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().unwrap_or(0);
            } else if key.eq_ignore_ascii_case("accept")
                && value.to_ascii_lowercase().contains("text/html")
            {
                wants_html = true;
            } else if key.eq_ignore_ascii_case("mcp-session-id") {
                session = Some(value.trim().to_string());
            }
        }
    }
    if content_length > 1024 * 1024 {
        respond(&mut stream, "413 Payload Too Large", "application/json", br#"{"ok":false,"error":"payload too large"}"#, false);
        return;
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    body.truncate(content_length);

    let head_only = method == "HEAD";
    match (method, path) {
        ("OPTIONS", _) => respond(&mut stream, "204 No Content", "text/plain", b"", true),
        ("GET", "/setup") | ("GET", "/setup/") | ("HEAD", "/setup") | ("HEAD", "/setup/") => {
            if wants_html {
                let page = setup_html(tcp_port, mcp_port);
                respond(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes(), head_only);
            } else {
                let md = setup_markdown(tcp_port, mcp_port);
                respond(&mut stream, "200 OK", "text/markdown; charset=utf-8", md.as_bytes(), head_only);
            }
        }
        ("GET", "/") | ("HEAD", "/") => {
            if wants_html {
                let page = setup_html(tcp_port, mcp_port);
                respond(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes(), head_only);
            } else {
                let md = landing_markdown(tcp_port, mcp_port);
                respond(&mut stream, "200 OK", "text/markdown; charset=utf-8", md.as_bytes(), head_only);
            }
        }
        ("GET", "/health") | ("HEAD", "/health") => {
            let clients = flags.mcp_presence.snapshot();
            let online = flags.mcp_presence.online_count();
            let j = json!({
                "ok": true,
                "app": "feihong",
                "version": APP_VERSION,
                "paused": flags.paused(),
                "dnd": flags.dnd(),
                "mcp_lit": flags.mcp_presence.online(),
                "mcp_clients_online": online,
                "mcp_clients_total": clients.len(),
                "mcp_clients": clients.iter().map(client_json).collect::<Vec<_>>(),
                "setup": format!("http://127.0.0.1:{mcp_port}/setup"),
                "mcp": format!("http://127.0.0.1:{mcp_port}/mcp"),
            });
            respond(&mut stream, "200 OK", "application/json", j.to_string().as_bytes(), head_only);
        }
        ("POST", "/mcp") => {
            let (code, ctype, out, session_id) =
                handle_mcp_post(&body, &flags, &deliver, session.as_deref());
            // Presence changed: refresh the menu bar (count + lamp) right away.
            on_change();
            let status = match code {
                200 => "200 OK",
                202 => "202 Accepted",
                _ => "400 Bad Request",
            };
            if code == 202 {
                let extra = session_id
                    .as_deref()
                    .map(|sid| format!("Mcp-Session-Id: {sid}\r\n"))
                    .unwrap_or_default();
                let header = format!(
                    "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nCache-Control: no-store\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\n{extra}\r\n"
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.flush();
            } else {
                let extra = session_id
                    .as_deref()
                    .map(|sid| format!("Mcp-Session-Id: {sid}\r\n"))
                    .unwrap_or_default();
                respond_extra(&mut stream, status, &ctype, &out, false, &extra);
            }
        }
        ("GET", "/mcp") | ("DELETE", "/mcp") => {
            respond(
                &mut stream,
                "405 Method Not Allowed",
                "application/json",
                br#"{"ok":false,"error":"use POST /mcp with JSON-RPC 2.0 (Streamable HTTP, stateless)"}"#,
                false,
            );
        }
        _ => respond(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            format!("Not found. Try http://127.0.0.1:{mcp_port}/setup or POST http://127.0.0.1:{mcp_port}/mcp\n").as_bytes(),
            head_only,
        ),
    }
}

// ---------------------------------------------------------------------------
// MCP JSON-RPC dispatch
// ---------------------------------------------------------------------------

fn rpc_result(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}
fn rpc_error(id: &Value, code: i64, message: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message.into() } })
}

fn client_json(c: &crate::model::McpClientView) -> Value {
    json!({
        "name": c.name,
        "version": c.version,
        "online": c.online,
        "seconds_ago": c.seconds_ago,
        "requests": c.requests,
    })
}

/// Record MCP traffic for the client count / lamp. Returns a new session id when an
/// `initialize` was seen in this message.
fn observe(msg: &Value, flags: &Flags, session: Option<&str>) -> Option<String> {
    let method = msg.get("method").and_then(Value::as_str);
    if method == Some("initialize") {
        let info = msg.get("params").and_then(|p| p.get("clientInfo"));
        let name = info
            .and_then(|i| i.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("未命名客户端");
        let version = info
            .and_then(|i| i.get("version"))
            .and_then(Value::as_str)
            .unwrap_or("");
        return Some(flags.mcp_presence.hello(name, version));
    }
    // Tools, pings, initialized notifications and anything else count as activity.
    flags.mcp_presence.touch(session);
    None
}

fn handle_mcp_post(
    body: &[u8],
    flags: &Flags,
    deliver: &Deliver,
    session: Option<&str>,
) -> (u16, String, Vec<u8>, Option<String>) {
    let json_ct = "application/json".to_string();
    let parsed: Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(e) => {
            let err = rpc_error(&Value::Null, -32700, format!("Parse error: {e}"));
            return (400, json_ct, err.to_string().into_bytes(), None);
        }
    };
    match parsed {
        Value::Array(items) => {
            let mut out: Vec<Value> = Vec::new();
            let mut session_id: Option<String> = None;
            for item in &items {
                if let Some(sid) = observe(item, flags, session.or(session_id.as_deref())) {
                    session_id = Some(sid);
                }
                if let Some(resp) = dispatch(item, flags, deliver) {
                    out.push(resp);
                }
            }
            if out.is_empty() {
                (202, String::new(), Vec::new(), session_id)
            } else {
                (200, json_ct, Value::Array(out).to_string().into_bytes(), session_id)
            }
        }
        Value::Object(_) => {
            let session_id = observe(&parsed, flags, session);
            match dispatch(&parsed, flags, deliver) {
                Some(resp) => (200, json_ct, resp.to_string().into_bytes(), session_id),
                None => (202, String::new(), Vec::new(), session_id),
            }
        }
        _ => {
            let err = rpc_error(&Value::Null, -32600, "Invalid Request: expected a JSON-RPC object or batch");
            (400, json_ct, err.to_string().into_bytes(), None)
        }
    }
}

fn dispatch(
    msg: &Value,
    flags: &Flags,
    deliver: &Deliver,
) -> Option<Value> {
    let obj = msg.as_object()?;
    let id = obj.get("id")?.clone();
    let method = match obj.get("method").and_then(Value::as_str) {
        Some(m) => m,
        None => return Some(rpc_error(&id, -32600, "Invalid Request: missing method")),
    };
    let params = obj.get("params");
    match method {
        "initialize" => {
            let requested = params
                .and_then(|p| p.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(MCP_PROTOCOL_DEFAULT);
            let version = if MCP_PROTOCOL_KNOWN.contains(&requested) {
                requested
            } else {
                MCP_PROTOCOL_DEFAULT
            };
            Some(rpc_result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "feihong", "title": "飞鸿 Feihong", "version": APP_VERSION },
                    "instructions": "飞鸿（Feihong）是用户 Mac 顶部状态栏里的通知应用。用 send_letter 可以把一封信递到用户屏幕（默认居中，可用 position 指定四个角落；可用 auto_open / auto_close 自动打开与自动消失做屏幕消息自动播放）；get_status 可查询是否免打扰/暂停与接入情况。免打扰开启时信件会被拒绝（不接收也不暂存）；暂停接收时同样会被拒绝。主题：parchment 通用默认，signal 技术/发布/自动化，feather 中国古风竖排短笺。"
                }),
            ))
        }
        "ping" => Some(rpc_result(&id, json!({}))),
        "tools/list" => Some(rpc_result(&id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let Some(name) = params.and_then(|p| p.get("name")).and_then(Value::as_str) else {
                return Some(rpc_error(&id, -32602, "Invalid params: missing tool name"));
            };
            let args = params
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            match call_tool(name, &args, flags, deliver) {
                Ok(result) => Some(rpc_result(&id, result)),
                Err((code, message)) => Some(rpc_error(&id, code, message)),
            }
        }
        "resources/list" => Some(rpc_result(&id, json!({ "resources": [] }))),
        "resources/templates/list" => Some(rpc_result(&id, json!({ "resourceTemplates": [] }))),
        "prompts/list" => Some(rpc_result(&id, json!({ "prompts": [] }))),
        other => Some(rpc_error(&id, -32601, format!("Method not found: {other}"))),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "send_letter",
            "title": "递一封信到用户屏幕",
            "description": "Send a letter to the user's Mac screen as an envelope notification that flies in and waits to be opened. Use it when something is worth interrupting the user: a task is finished, a decision or input is needed, a reminder, a milestone, or a concise result summary. One letter per meaningful event; never for tiny progress steps. Optional auto_open / auto_close / position turn it into an auto-playing screen message: open by itself on arrival (auto_open 0/true) or after n seconds, disappear after n seconds, and anchor to center or a screen corner. Privacy: the title and body are visible on screen, so never include passwords, keys, tokens or other secrets. Returns status 'accepted' (delivered, flying in now). If the user has Do Not Disturb on, the letter is rejected without being stored (isError true, status 'dnd'); if receiving is paused, it is also rejected (isError true, status 'paused'). In those cases tell the user which setting is blocking delivery and ask them to turn it off in the menu-bar menu before sending again.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": {
                        "type": "string",
                        "description": "Short headline shown in large type on the letter. One sentence, max 200 characters."
                    },
                    "body": {
                        "type": "string",
                        "description": "Letter body. Use \\n between paragraphs. Keep it concise; max 8000 characters. Links: bare http(s):// or www. URLs and Markdown [label](https://...) links become clickable in the opened letter and open the browser. Long letters widen the card and scroll inside it, never off the screen. Shown on screen — no secrets."
                    },
                    "theme": {
                        "type": "string",
                        "enum": ["signal", "parchment", "feather"],
                        "default": "parchment",
                        "description": "Visual skin of the envelope. parchment (default): parchment paper, wax seal and ribbon — general / formal notes. signal: dark glass, cyan glow and lock ring — technical, releases, builds, automation, monitoring, engineering. feather: Chinese rice-paper vertical envelope with a red title slip and seal, opens to vertical writing read right to left — Chinese classical flavor, ceremonial or personal short notes (best under 60 Chinese characters; links move to a clickable 笺注 list under the columns)."
                    },
                    "icon": {
                        "type": "string",
                        "description": "Small glyph shown on the stamp or letterhead (an emoji or 1-2 characters). Defaults per theme: signal '✦', parchment '⚜', feather '信'."
                    },
                    "sender": {
                        "type": "string",
                        "description": "Who the letter is from. Put your own name here (for example 'OpenCode' or 'Claude'). Defaults to 'AI 助手'."
                    },
                    "recipient": {
                        "type": "string",
                        "description": "Who the letter is for. Defaults to '你'."
                    },
                    "sent_at": {
                        "type": "string",
                        "description": "Optional RFC 3339 timestamp (for example 2026-12-25T09:30:00+08:00). Defaults to now."
                    },
                    "auto_open": {
                        "type": ["number", "boolean"],
                        "minimum": 0,
                        "maximum": 3600,
                        "description": "Auto-open the letter: a number n opens the envelope by itself n seconds after it lands (0 = open as soon as it lands); true is the same as 0; false or omitted waits for the user to click. Combine with auto_close for auto-playing screen messages (e.g. while watching TV)."
                    },
                    "auto_close": {
                        "type": "number",
                        "minimum": 0,
                        "maximum": 3600,
                        "description": "Auto-dismiss: seconds the opened card stays on screen before it closes by itself (and plays the destroy effect). Omitted waits for the user to close it. Only counts after the card is open."
                    },
                    "position": {
                        "type": "string",
                        "enum": ["center", "top-left", "top-right", "bottom-left", "bottom-right"],
                        "default": "center",
                        "description": "Where the envelope and card appear on the display: center (default) or one of the four corners with a safe margin. The flight, open and destroy animations follow the same anchor."
                    }
                },
                "required": ["title"]
            }
        },
        {
            "name": "get_status",
            "title": "查询飞鸿状态",
            "description": "Read-only status of Feihong: whether receiving is paused, whether Do Not Disturb is on (Do Not Disturb rejects new letters without storing them), how many letters are waiting behind the one currently on screen, whether a letter is showing, and the actual TCP/MCP ports. Call it when the user says they did not see a letter or before sending something time-sensitive.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        }
    ])
}

fn tool_ok(text: impl Into<String>, structured: Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "structuredContent": structured,
        "isError": false
    })
}

fn tool_err(text: impl Into<String>, structured: Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": text.into() }],
        "structuredContent": structured,
        "isError": true
    })
}

fn call_tool(
    name: &str,
    args: &Value,
    flags: &Flags,
    deliver: &Deliver,
) -> Result<Value, (i64, String)> {
    match name {
        "send_letter" => {
            if flags.paused() {
                return Ok(tool_err(
                    "飞鸿当前处于「暂停接收」状态，这封信没有送出。请提示用户在顶部状态栏的飞鸿菜单里恢复接收（取消勾选「暂停接收信封」）。",
                    json!({ "ok": false, "status": "paused" }),
                ));
            }
            if flags.dnd() {
                return Ok(tool_err(
                    "飞鸿当前开启了「免打扰时不接收」，这封信被拒绝，既没有弹出也没有暂存。请告诉用户；如确需送达，请用户先在顶部状态栏的飞鸿菜单里取消勾选「免打扰时不接收」再重发。",
                    json!({ "ok": false, "status": "dnd" }),
                ));
            }
            let mut obj = match args.as_object() {
                Some(o) => o.clone(),
                None => {
                    return Ok(tool_err(
                        "信件参数必须是对象，例如 {\"title\":\"标题\",\"body\":\"正文\"}",
                        json!({ "ok": false, "error": "arguments must be an object" }),
                    ))
                }
            };
            let sender_missing = obj
                .get("sender")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_none();
            if sender_missing {
                obj.insert("sender".to_string(), json!("AI 助手"));
            }
            let letter = match crate::server::letter_from_object(&obj) {
                Ok(letter) => letter,
                Err(message) => {
                    return Ok(tool_err(
                        format!("信件参数无效：{message}"),
                        json!({ "ok": false, "error": message }),
                    ))
                }
            };
            let id = letter.id.clone();
            let theme = letter.theme.key();
            deliver(letter);
            Ok(tool_ok(
                format!("信已送达飞鸿并正在飞入用户屏幕（主题 {theme}，id {id}）。"),
                json!({
                    "ok": true,
                    "status": "accepted",
                    "id": id,
                    "theme": theme
                }),
            ))
        }
        "get_status" => {
            let paused = flags.paused();
            let dnd = flags.dnd();
            let queued = flags.queue_len();
            let showing = flags.showing.load(Ordering::SeqCst);
            let tcp_listening = flags.listening.load(Ordering::SeqCst);
            let mcp_listening = flags.mcp_listening.load(Ordering::SeqCst);
            let tcp_port = flags.tcp_port();
            let mcp_port = flags.mcp_port();
            let clients = flags.mcp_presence.snapshot();
            let online = flags.mcp_presence.online_count();
            let lit = flags.mcp_presence.online();
            let summary = if paused {
                "飞鸿已暂停接收（端口已关闭）。提示用户在状态栏飞鸿菜单取消「暂停接收信封」。".to_string()
            } else if dnd {
                "飞鸿当前开启了「免打扰时不接收」：新信件会被拒绝，不会弹出也不会暂存。提示用户先在状态栏飞鸿菜单取消勾选「免打扰时不接收」再发送。".to_string()
            } else {
                format!(
                    "飞鸿正在运行并接收信件。{}；当前有 {queued} 封在排队等待展示；MCP 灯{}，当前在线接入 {online} 个客户端。",
                    if showing { "屏幕上有信正在展示" } else { "屏幕当前没有信" },
                    if lit { "亮着" } else { "未亮" },
                )
            };
            Ok(tool_ok(
                summary,
                json!({
                    "ok": true,
                    "paused": paused,
                    "dnd": dnd,
                    "queue_len": queued,
                    "showing": showing,
                    "tcp_port": tcp_port,
                    "tcp_listening": tcp_listening,
                    "mcp_port": mcp_port,
                    "mcp_listening": mcp_listening,
                    "mcp_url": format!("http://127.0.0.1:{mcp_port}/mcp"),
                    "setup_url": format!("http://127.0.0.1:{mcp_port}/setup"),
                    "mcp_lit": lit,
                    "mcp_clients_online": online,
                    "mcp_clients_total": clients.len(),
                    "mcp_clients": clients.iter().map(client_json).collect::<Vec<_>>()
                }),
            ))
        }
        other => Err((-32602, format!("Unknown tool: {other}. Available tools: send_letter, get_status"))),
    }
}

// ---------------------------------------------------------------------------
// Setup prompt for AI
// ---------------------------------------------------------------------------

fn landing_markdown(tcp_port: u16, mcp_port: u16) -> String {
    format!(
        "# 飞鸿 Feihong\n\n运行中。\n\n- 给 AI 的接入与使用提示：http://127.0.0.1:{mcp_port}/setup\n- MCP 端点（Streamable HTTP）：http://127.0.0.1:{mcp_port}/mcp\n- 备用 TCP（NDJSON）：127.0.0.1:{tcp_port}\n"
    )
}

const SETUP_TEMPLATE: &str = r#"# 飞鸿 Feihong · AI 接入与使用提示（/setup）

你现在读到的是 **飞鸿（Feihong）** 写给 AI 助手的接入提示。读完这一页，你应当能自己把「飞鸿」接入为你的 MCP 工具，并用它给用户递信，不需要用户再解释。

## 一句话
飞鸿是常驻在用户 Mac 顶部状态栏的信封通知应用：你调用一次 `send_letter`，用户屏幕正中央就会从远处飞进一封信，落定后等待用户点击拆开阅读。

**用户可以直接把这句话发给你：**
`{{PROMPT}}`

## 服务已经在运行
- MCP 端点（Streamable HTTP，POST JSON-RPC 2.0）：`{{MCP}}/mcp`
- 本提示页：`{{MCP}}/setup`
- 备用纯 TCP（NDJSON，一行一条，字段与 `send_letter` 相同）：`{{TCP}}`
- 只监听本机 `127.0.0.1`，无需 API Key。你能读到本页，说明服务正在运行。
- 状态栏飞鸿菜单里的「● MCP」表示最近 60 秒有 AI 客户端接入（亮灯），并显示在线接入数量；`get_status` 返回 `mcp_lit`、`mcp_clients_online`、`mcp_clients`（客户端名、版本、最近请求时间与次数）。

## 第一步：把飞鸿装进你所在的 MCP 客户端

**如果你运行在 OpenCode：**
1. 执行：`opencode mcp add feihong --url {{MCP}}/mcp --global`
2. 执行 `opencode mcp list`，确认列表中出现 `feihong`（OpenCode 会自动加载配置变化）。
3. 如果当前会话里还没有 `feihong` 的工具，告诉用户重载或新开一个会话；安装完成后用 `send_letter` 给用户发一封确认信。

**其它 MCP 客户端（Claude Desktop / Claude Code / Cursor / Windsurf 等）：**
在客户端的 MCP 配置里添加一个 Streamable HTTP 服务器（字段名以你的客户端文档为准，常见写法如下），然后按客户端要求重新加载或重启：

```json
{
  "mcpServers": {
    "feihong": {
      "type": "http",
      "url": "{{MCP}}/mcp"
    }
  }
}
```

## 第二步：你会得到两个工具

### send_letter —— 递一封信到用户屏幕
| 参数 | 必填 | 默认 | 说明 |
|---|---|---|---|
| `title` | 是 | — | 标题，一句话，≤200 字符 |
| `body` | 否 | `""` | 正文，用 `\n` 分段，≤8000 字符。链接直接写 `https://…`、`www.…` 或 Markdown `[文字](https://…)`；短信用「光讯 / 羊皮纸」时链接在正文里可点击，用「尺素」时正文里显示为 ①② 并在下方「笺注」列出可点。长信会按内容自动加宽，超出屏幕时正文滚动，标题、落款与底部按钮始终可见 |
| `theme` | 否 | `parchment` | 信封皮肤：见下表 |
| `icon` | 否 | 随主题 | 邮票/信头上的小图标（emoji 或 1–2 个字）；默认 signal `✦`、parchment `⚜`、feather `信` |
| `sender` | 否 | `AI 助手` | 寄信人；建议填你自己的名字（如 `OpenCode`、`Claude`） |
| `recipient` | 否 | `你` | 收信人 |
| `sent_at` | 否 | 此刻 | 可选，RFC 3339 时间 |
| `auto_open` | 否 | 未设置 | 自动打开：数字 n = 信封落定后 n 秒自动拆开（0 或 `true` = 落定即打开）；`false` / 省略 = 等用户点击 |
| `auto_close` | 否 | 未设置 | 自动消失：信纸打开后 n 秒自动收起并播放销毁特效（0–3600 秒）；省略 = 等用户关闭 |
| `position` | 否 | `center` | 位置：`center`（居中）、`top-left`、`top-right`、`bottom-left`、`bottom-right`；信封、信纸与销毁特效都在这个位置 |

`theme` 怎么选：
- `parchment`（羊皮纸 · 火漆）：默认；日常、正式、通用消息。
- `signal`（光讯 · 科技未来）：技术、发布、构建、自动化、监控、研发进展。
- `feather`（尺素 · 飞鸽传书）：中国古风短笺，宣纸竖排从右往左读；适合仪式感、个人问候、中文短句，建议正文 ≤60 字；长文会先让竖列变高、再加宽卡片，仍放不下时可左右滑动展读，链接列在下方「笺注」。

**自动播放与位置**：`auto_open` + `auto_close` + `position` 可以把信变成不需要点击的屏幕消息：例如看剧时提醒 `{"theme":"signal","position":"top-right","auto_open":0,"auto_close":6}` 会从屏幕右上角飞入、自动拆开、6 秒后自动收起；用 `center` 则居中显示。`auto_open` 的数字从信封落定后起算；`auto_close` 从信纸打开后起算。OpenCode 的任务开始/结束自动通知见仓库里的 `integrations/opencode/feihong-notify` 插件。

**链接与长信**：标题或正文里的 `https://…` / `www.…` / `mailto:…` 以及 Markdown 链接 `[文字](https://…)` 会在拆信后变成可点击的链接（悬停高亮、手型光标，点击用默认浏览器打开，不会收起信）；句末标点不算链接的一部分。卡片宽度随内容自动调整（短笺保持原宽，长信最宽 720–760 pt，尺素最宽 1000 pt），高度不超过屏幕，超长正文在信纸内滚动或左右滑动，底部「收起 / 折起 / 合笺」按钮始终可见。写给 AI 的建议：链接给完整的 `https://` 地址或 `[文字](url)`，不要只写裸域名。

返回值：`structuredContent.status` 为 `accepted`（已收下，马上弹出）。如果用户开了「免打扰时不接收」，会返回 `isError: true`、`status: "dnd"`，信件被直接拒绝（不弹出，也不暂存）；如果用户暂停了接收，会返回 `isError: true`、`status: "paused"`。

### get_status —— 只读查询
返回是否暂停、是否免打扰、排队等待展示的信有几封、当前是否正在展示，以及实际使用的 TCP/MCP 端口。发信前或用户说“没看到信”时可以先调用它。

## 什么时候该递信
- **适合**：任务完成、需要用户拍板或补充信息、提醒、里程碑、异常需要人处理、一份简短的结果摘要。
- **不要**：为每一步小进展发信；不要连续轰炸。一个有意义的事件最多一封。正文控制在几段以内，把结论放最前面。
- **隐私**：标题和正文会直接显示在用户屏幕上，**不要把密码、密钥、Token、身份证号等敏感信息写进信里**。
- 返回 `dnd`（用户开着「免打扰时不接收」）：这封信被拒绝、没有暂存。告诉用户飞鸿处于免打扰，如确需送达，请用户先在顶部状态栏的飞鸿菜单里取消勾选「免打扰时不接收」再重新发送。
- 返回 `paused`（暂停接收）：提示用户在顶部状态栏的飞鸿菜单里取消「暂停接收信封」后重发。
- 端口：默认自动端口（TCP 从 7420、MCP 从 7421 起，被占用就自动加一）；本页的地址是实际在用的端口。用户也可以配置固定端口。

## 自检（有 shell 时可以直接试）
```sh
# 列出工具
curl -s -X POST {{MCP}}/mcp -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list"}'

# 发一封测试信
curl -s -X POST {{MCP}}/mcp -H 'Content-Type: application/json' -H 'Accept: application/json, text/event-stream' \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"send_letter","arguments":{"theme":"signal","sender":"OpenCode","title":"信道自检","body":"MCP 已接通飞鸿。"}}}'
```

或者走备用 TCP：
```sh
echo '{"theme":"parchment","sender":"OpenCode","title":"你好","body":"来自 TCP 的一封信"}' | nc -N {{TCP}}
```

## 如果连不上
- `{{MCP}}/setup` 打不开：飞鸿没有运行，或 MCP 端口不是 {{MCP_PORT}}。请用户启动 `飞鸿.app`（或 `cargo run --release` 产出的 `target/release/feihong`）；用户可在状态栏飞鸿菜单点「复制 AI 接入提示词」拿最新地址。
- 工具装好了但你的客户端看不到：重新加载 MCP 或重启客户端。
- 参数错误时工具会返回可读的 `isError` 说明，按提示修正后重试即可。
"#;

/// The one-line prompt a user can paste to an AI client (also copied from the menu bar).
pub fn setup_prompt(mcp_port: u16) -> String {
    format!(
        "读一下 http://127.0.0.1:{mcp_port}/setup ，按里面的说明完成飞鸿（Feihong）MCP 的安装和使用。"
    )
}

pub fn setup_markdown(tcp_port: u16, mcp_port: u16) -> String {
    let mcp = format!("http://127.0.0.1:{mcp_port}");
    let tcp = format!("127.0.0.1:{tcp_port}");
    SETUP_TEMPLATE
        .replace("{{PROMPT}}", &setup_prompt(mcp_port))
        .replace("{{MCP}}", &mcp)
        .replace("{{TCP}}", &tcp)
        .replace("{{MCP_PORT}}", &mcp_port.to_string())
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 64);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Human-friendly page for "打开 AI 接入说明": the copyable prompt first, then the full text.
pub fn setup_html(tcp_port: u16, mcp_port: u16) -> String {
    let prompt = html_escape(&setup_prompt(mcp_port));
    let md = html_escape(&setup_markdown(tcp_port, mcp_port));
    format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>飞鸿 · AI 接入说明</title>
<style>
:root{{color-scheme:light}}
*{{box-sizing:border-box}}
body{{margin:0;background:#101419;color:#232019;font-family:-apple-system,"PingFang SC",sans-serif;line-height:1.75}}
.wrap{{max-width:900px;margin:0 auto;padding:40px 24px 72px}}
header{{color:#f4efe2;margin-bottom:22px}}
header small{{display:block;font:600 11px/1 ui-monospace,monospace;letter-spacing:.18em;color:#b08a4a;text-transform:uppercase;margin-bottom:10px}}
header h1{{margin:0 0 6px;font:700 30px/1.3 "Songti SC","STSong",serif;letter-spacing:.03em}}
header p{{margin:0;color:#a9b1bc;font-size:13.5px}}
.prompt{{background:linear-gradient(160deg,#f8f1e3,#ecdfc8);border-radius:10px;padding:20px 22px;box-shadow:0 24px 50px -24px rgba(0,0,0,.8);margin-bottom:26px}}
.prompt .label{{font:600 11px/1 ui-monospace,monospace;letter-spacing:.14em;color:#8c1d22;margin-bottom:10px}}
.prompt code{{display:block;font:600 16px/1.75 -apple-system,"PingFang SC",sans-serif;color:#1c2430;word-break:break-word;user-select:all}}
.prompt .hint{{margin-top:10px;font-size:12px;color:#7a6a55}}
pre.md{{margin:0;background:#f7f1e4;color:#262019;border-radius:10px;padding:26px 28px;white-space:pre-wrap;word-break:break-word;font:14px/1.85 "PingFang SC",-apple-system,sans-serif;box-shadow:0 24px 50px -28px rgba(0,0,0,.8)}}
</style></head><body><div class="wrap">
<header><small>Feihong · AI Setup</small><h1>飞鸿 · AI 接入说明</h1><p>把下面这句话发给你的 AI 客户端，它读完即可完成飞鸿 MCP 的安装与使用。</p></header>
<div class="prompt"><div class="label">复制这段提示词发给 AI</div><code>{prompt}</code><div class="hint">也可以直接在 AI 客户端里说：「读一下 {mcp}</div></div>
<pre class="md">{md}</pre>
</div></body></html>"#,
        prompt = prompt,
        md = md,
        mcp = format!("http://127.0.0.1:{mcp_port}/setup"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Flags, Letter};
    use std::sync::Mutex;

    fn setup() -> (Arc<Flags>, Arc<Mutex<Vec<Letter>>>, Deliver) {
        let flags = Flags::new();
        let out = Arc::new(Mutex::new(Vec::new()));
        let o2 = out.clone();
        let deliver: Deliver = Arc::new(move |l| o2.lock().unwrap().push(l));
        (flags, out, deliver)
    }

    fn rpc(method: &str, params: Value) -> Value {
        json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
    }

    #[test]
    fn initialize_negotiates_known_version_and_declares_tools() {
        let (flags, _out, deliver) = setup();
        let req = rpc("initialize", json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
        let resp = dispatch(&req, &flags, &deliver).unwrap();
        assert_eq!(resp["result"]["protocolVersion"], "2025-06-18");
        assert!(resp["result"]["capabilities"]["tools"].is_object());
        assert_eq!(resp["result"]["serverInfo"]["name"], "feihong");

        let req = rpc("initialize", json!({"protocolVersion":"1999-01-01"}));
        let resp = dispatch(&req, &flags, &deliver).unwrap();
        assert_eq!(resp["result"]["protocolVersion"], MCP_PROTOCOL_DEFAULT);
    }

    #[test]
    fn notifications_get_no_response() {
        let (flags, _out, deliver) = setup();
        let note = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(dispatch(&note, &flags, &deliver).is_none());
        let (code, _ct, body, _sid) = handle_mcp_post(note.to_string().as_bytes(), &flags, &deliver, None);
        assert_eq!(code, 202);
        assert!(body.is_empty());
    }

    #[test]
    fn tools_list_includes_send_letter_and_get_status() {
        let (flags, _out, deliver) = setup();
        let resp = dispatch(&rpc("tools/list", json!({})), &flags, &deliver).unwrap();
        let tools = resp["result"]["tools"].as_array().unwrap();
        let names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
        assert!(names.contains(&"send_letter"));
        assert!(names.contains(&"get_status"));
        let send = tools.iter().find(|t| t["name"] == "send_letter").unwrap();
        for key in ["auto_open", "auto_close", "position"] {
            assert!(send["inputSchema"]["properties"].get(key).is_some(), "missing {key}");
        }
        let theme_enum = send["inputSchema"]["properties"]["theme"]["enum"].as_array().unwrap();
        assert!(theme_enum.iter().any(|v| v == "signal"));
        assert!(theme_enum.iter().any(|v| v == "parchment"));
        assert!(theme_enum.iter().any(|v| v == "feather"));
    }

    #[test]
    fn tools_call_send_letter_delivers_and_defaults_sender() {
        let (flags, out, deliver) = setup();
        let req = rpc(
            "tools/call",
            json!({"name":"send_letter","arguments":{"title":"测试标题","body":"正文","theme":"signal"}}),
        );
        let resp = dispatch(&req, &flags, &deliver).unwrap();
        assert_eq!(resp["result"]["isError"], false);
        assert_eq!(resp["result"]["structuredContent"]["status"], "accepted");
        assert_eq!(resp["result"]["structuredContent"]["theme"], "signal");
        let letters = out.lock().unwrap();
        assert_eq!(letters.len(), 1);
        assert_eq!(letters[0].title, "测试标题");
        assert_eq!(letters[0].sender, "AI 助手");
    }

    #[test]
    fn tools_call_reports_errors_and_paused_and_queued() {
        let (flags, out, deliver) = setup();
        // missing title -> isError true, nothing delivered
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"send_letter","arguments":{"body":"x"}})),
            &flags,
            &deliver,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], true);
        assert!(out.lock().unwrap().is_empty());

        // paused -> isError true, nothing delivered
        flags.paused.store(true, Ordering::SeqCst);
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"send_letter","arguments":{"title":"x"}})),
            &flags,
            &deliver,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(resp["result"]["structuredContent"]["status"], "paused");
        assert!(out.lock().unwrap().is_empty());
        flags.paused.store(false, Ordering::SeqCst);

        // dnd -> rejected and not stored
        flags.dnd.store(true, Ordering::SeqCst);
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"send_letter","arguments":{"title":"x"}})),
            &flags,
            &deliver,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(resp["result"]["structuredContent"]["status"], "dnd");
        assert_eq!(out.lock().unwrap().len(), 0);
        flags.dnd.store(false, Ordering::SeqCst);

        // unknown tool -> JSON-RPC invalid params
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"nope","arguments":{}})),
            &flags,
            &deliver,
        )
        .unwrap();
        assert_eq!(resp["error"]["code"], -32602);
    }

    #[test]
    fn setup_page_contains_install_command_and_current_ports() {
        let md = setup_markdown(7420, 7421);
        assert!(md.contains("http://127.0.0.1:7421/setup"));
        assert!(md.contains("opencode mcp add feihong --url http://127.0.0.1:7421/mcp --global"));
        assert!(md.contains("127.0.0.1:7420"));
        assert!(md.contains("send_letter"));
        assert!(md.contains("feather"));
        assert!(md.contains("免打扰时不接收"));
        assert!(md.contains("https://…"));
        assert!(md.contains("笺注"));
        assert!(md.contains("auto_open"));
        assert!(md.contains("bottom-right"));
        assert!(md.contains(&setup_prompt(7421)));
        let html = setup_html(7420, 7421);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("http://127.0.0.1:7421/setup"));
    }

    #[test]
    fn initialize_registers_client_and_lights_the_lamp() {
        let (flags, _out, _deliver) = setup();
        assert!(!flags.mcp_presence.online());
        let hello = rpc(
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"OpenCode","version":"2.6.7"}}),
        );
        let (code, _ct, _body, sid) = handle_mcp_post(hello.to_string().as_bytes(), &flags, &_deliver, None);
        assert_eq!(code, 200);
        let sid = sid.expect("session id header");
        assert!(flags.mcp_presence.online());
        assert_eq!(flags.mcp_presence.online_count(), 1);

        // A later call with the session header updates the same client's request count.
        let call = rpc("tools/call", json!({"name":"get_status","arguments":{}}));
        let (code, _ct, _body, _sid) = handle_mcp_post(call.to_string().as_bytes(), &flags, &_deliver, Some(&sid));
        assert_eq!(code, 200);
        let snap = flags.mcp_presence.snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].name, "OpenCode");
        assert_eq!(snap[0].version, "2.6.7");
        assert_eq!(snap[0].requests, 2);

        // A second client is counted separately.
        let hello2 = rpc(
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"Claude","version":"1.0"}}),
        );
        handle_mcp_post(hello2.to_string().as_bytes(), &flags, &_deliver, None);
        assert_eq!(flags.mcp_presence.online_count(), 2);
        assert_eq!(flags.mcp_presence.total_count(), 2);

        // Re-initializing the same client keeps one record.
        handle_mcp_post(hello.to_string().as_bytes(), &flags, &_deliver, None);
        assert_eq!(flags.mcp_presence.total_count(), 2);
    }

    #[test]
    fn get_status_reports_presence() {
        let (flags, _out, deliver) = setup();
        let hello = rpc(
            "initialize",
            json!({"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"OpenCode","version":"2.6.7"}}),
        );
        handle_mcp_post(hello.to_string().as_bytes(), &flags, &deliver, None);
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"get_status","arguments":{}})),
            &flags,
            &deliver,
        )
        .unwrap();
        let sc = &resp["result"]["structuredContent"];
        assert_eq!(sc["mcp_lit"], true);
        assert_eq!(sc["mcp_clients_online"], 1);
        assert_eq!(sc["mcp_clients"][0]["name"], "OpenCode");
    }

    #[test]
    fn get_status_reflects_flags() {
        let (flags, _out, deliver) = setup();
        flags.dnd.store(true, Ordering::SeqCst);
        flags.set_queue_len(3);
        let resp = dispatch(
            &rpc("tools/call", json!({"name":"get_status","arguments":{}})),
            &flags,
            &deliver,
        )
        .unwrap();
        assert_eq!(resp["result"]["isError"], false);
        assert_eq!(resp["result"]["structuredContent"]["dnd"], true);
        assert_eq!(resp["result"]["structuredContent"]["queue_len"], 3);
        assert_eq!(resp["result"]["structuredContent"]["mcp_url"], "http://127.0.0.1:7421/mcp");
    }
}
