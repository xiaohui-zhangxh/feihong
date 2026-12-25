//! 信封 · Envelope — a macOS menu-bar app that listens on a local TCP port and
//! renders each incoming JSON letter as an envelope that flies in and waits to be opened.
//!
//! Built with OpenCode's Rune UI framework (Rust, native GPU rendering).

mod layout;
mod mcp;
mod model;
mod richtext;
mod server;
mod tray;
mod ui;

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rune::{
    el, App, AppHandle, AppSpec, Cx, DisplayTarget, El, KeyPolicy, OverlayHandle, OverlayInput,
    OverlayOptions, OverlayPlacement, OverlaySpec, Tray, TrayEvent, TraySpec,
};
use serde_json::Value;

use model::{Flags, Letter, PortPolicy, Theme, WarnFn, THEMES};
use server::{Deliver, OnChange, TcpCmd};
use ui::Envelope;

struct Host;

fn host_view(_: &Host, _: &mut Cx<Host>) -> El {
    el()
}

/// Open-source fonts bundled into the binary (subset to GB2312 + Latin; licences under
/// assets/fonts/licenses). Each theme pairs a Latin face with a Chinese face via CSS-style
/// family lists in `ui.rs`.
const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/NotoSansSC-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSansSC-Bold.ttf"),
    include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf"),
    include_bytes!("../assets/fonts/ChakraPetch-SemiBold.ttf"),
    include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
    include_bytes!("../assets/fonts/NotoSerifSC-Regular.ttf"),
    include_bytes!("../assets/fonts/NotoSerifSC-Bold.ttf"),
    include_bytes!("../assets/fonts/Cinzel-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Cinzel-Bold.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Regular.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Medium.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-SemiBold.ttf"),
    include_bytes!("../assets/fonts/EBGaramond-Italic.ttf"),
    include_bytes!("../assets/fonts/FeihongKai-Regular.ttf"),
    include_bytes!("../assets/fonts/FeihongKai-Medium.ttf"),
    include_bytes!("../assets/fonts/MaShanZheng-Regular.ttf"),
];

struct PortPlan {
    tcp: PortPolicy,
    mcp: PortPolicy,
}

fn config_path() -> PathBuf {
    if let Ok(path) = std::env::var("FEIHONG_CONFIG") {
        if !path.trim().is_empty() {
            return PathBuf::from(path);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("Feihong")
        .join("config.json")
}

fn parse_fixed(raw: &str, label: &str) -> Option<u16> {
    match raw.trim().parse::<u16>() {
        Ok(p) if p > 0 => Some(p),
        _ => {
            eprintln!("feihong: ignoring invalid {label} port value {raw:?}");
            None
        }
    }
}

/// Port configuration, lowest priority first: built-in auto defaults, config file
/// (`~/Library/Application Support/Feihong/config.json`, or $FEIHONG_CONFIG),
/// environment (`FEIHONG_PORT` / `FEIHONG_MCP_PORT`), command line (`--port` / `--mcp-port`).
///
/// Auto mode starts at 7420 (TCP) / 7421 (MCP) and takes the next free port. Any configured
/// port is fixed: it never walks to another port; if occupied the app shows an envelope warning.
fn load_port_plan() -> PortPlan {
    let mut tcp = PortPolicy::auto(7420);
    let mut mcp = PortPolicy::auto(7421);

    let path = config_path();
    if let Ok(text) = fs::read_to_string(&path) {
        match serde_json::from_str::<Value>(&text) {
            Ok(value) => {
                let port = value.get("tcp_port").or_else(|| value.get("port")).and_then(Value::as_u64);
                if let Some(p) = port {
                    if (1..=65535).contains(&p) {
                        tcp = PortPolicy::fixed(p as u16);
                    }
                }
                if let Some(p) = value.get("mcp_port").and_then(Value::as_u64) {
                    if (1..=65535).contains(&p) {
                        mcp = PortPolicy::fixed(p as u16);
                    }
                }
            }
            Err(e) => eprintln!("feihong: ignoring {}: {e}", path.display()),
        }
    }

    if let Ok(v) = std::env::var("FEIHONG_PORT") {
        if let Some(p) = parse_fixed(&v, "FEIHONG_PORT") {
            tcp = PortPolicy::fixed(p);
        }
    }
    if let Ok(v) = std::env::var("FEIHONG_MCP_PORT") {
        if let Some(p) = parse_fixed(&v, "FEIHONG_MCP_PORT") {
            mcp = PortPolicy::fixed(p);
        }
    }

    let args: Vec<String> = std::env::args().collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--port" | "-p" => {
                if let Some(v) = args.get(i + 1).and_then(|v| parse_fixed(v, "--port")) {
                    tcp = PortPolicy::fixed(v);
                }
                i += 1;
            }
            "--mcp-port" => {
                if let Some(v) = args.get(i + 1).and_then(|v| parse_fixed(v, "--mcp-port")) {
                    mcp = PortPolicy::fixed(v);
                }
                i += 1;
            }
            other => {
                if let Some(v) = other.strip_prefix("--port=").and_then(|v| parse_fixed(v, "--port")) {
                    tcp = PortPolicy::fixed(v);
                } else if let Some(v) = other
                    .strip_prefix("--mcp-port=")
                    .and_then(|v| parse_fixed(v, "--mcp-port"))
                {
                    mcp = PortPolicy::fixed(v);
                }
            }
        }
        i += 1;
    }
    PortPlan { tcp, mcp }
}

fn is_headless() -> bool {
    std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap"
                | "--tree"
                | "--script"
                | "--list-scenes"
                | "--list-windows"
                | "--trace"
                | "--strip"
                | "--video"
                | "--frames"
                | "--plan"
                | "--playground"
                | "--help"
                | "-h"
        ) || a.starts_with("--snap=")
            || a.starts_with("--scene=")
    })
}

/// Queue a letter for the overlay. Returns immediately; the overlay update runs on the UI thread.
fn deliver(letter: Letter, overlay: &OverlayHandle<Envelope>, flags: &Arc<Flags>) {
    let blocked = flags.dnd();
    overlay.update(move |s, _| s.enqueue(letter));
    if !blocked {
        overlay.show();
    }
}

fn copy_text(text: &str) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    if let Ok(mut child) = Command::new("pbcopy").stdin(Stdio::piped()).spawn() {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
    }
}

fn open_url(url: &str) {
    if let Err(e) = std::process::Command::new("open").arg(url).spawn() {
        eprintln!("feihong: could not open {url}: {e}");
    }
}

fn warning_letter(service: &str, port: u16) -> Letter {
    let (title, body) = match service {
        "tcp" => (
            format!("TCP 端口 {port} 被占用"),
            format!(
                "配置的固定接收端口 {port} 现在被其他程序占用，飞鸿暂时无法接收信件，正在后台重试。\n\n请关闭占用该端口的程序，或修改配置文件里的 \"tcp_port\"（~/Library/Application Support/Feihong/config.json）后重启飞鸿。\n\n排查命令：lsof -nP -iTCP:{port} -sTCP:LISTEN"
            ),
        ),
        _ => (
            format!("MCP 端口 {port} 被占用"),
            format!(
                "配置的固定 MCP 端口 {port} 现在被其他程序占用，给 AI 用的接入地址（/setup 与 /mcp）暂时打不开，正在后台重试。\n\n请关闭占用该端口的程序，或修改配置文件里的 \"mcp_port\"（~/Library/Application Support/Feihong/config.json）后重启飞鸿。\n\n排查命令：lsof -nP -iTCP:{port} -sTCP:LISTEN"
            ),
        ),
    };
    Letter::new(
        server::new_id(),
        Theme::Signal,
        Some("!".to_string()),
        "飞鸿".to_string(),
        "你".to_string(),
        title,
        body,
        None,
    )
}

fn handle_menu(
    id: &str,
    flags: &Arc<Flags>,
    tray_slot: &Arc<Mutex<Option<Tray>>>,
    overlay: &OverlayHandle<Envelope>,
    deliver_fn: &Deliver,
    tcp_tx: &std::sync::mpsc::Sender<TcpCmd>,
    app: &AppHandle<Host>,
) {
    match id {
        "pause" => {
            let next = !flags.paused();
            flags.paused.store(next, Ordering::SeqCst);
            let _ = tcp_tx.send(if next { TcpCmd::Pause } else { TcpCmd::Resume });
            tray::refresh(tray_slot, flags);
        }
        "dnd" => {
            let next = !flags.dnd();
            flags.dnd.store(next, Ordering::SeqCst);
            overlay.update(move |s, _| s.set_dnd(next));
            tray::refresh(tray_slot, flags);
        }
        "test:signal" => deliver_fn(model::sample_letter(Theme::Signal)),
        "test:parchment" => deliver_fn(model::sample_letter(Theme::Parchment)),
        "test:feather" => deliver_fn(model::sample_letter(Theme::Feather)),
        "test:all" => {
            for key in THEMES {
                if let Some(theme) = Theme::parse(key) {
                    deliver_fn(model::sample_letter(theme));
                }
            }
        }
        "copy_setup" => copy_text(&mcp::setup_prompt(flags.mcp_port())),
        "open_setup" => open_url(&format!("http://127.0.0.1:{}/setup", flags.mcp_port())),
        "quit" => app.quit(),
        _ => {}
    }
}

fn main() {
    let plan = load_port_plan();
    let headless = is_headless();

    let flags = Flags::new();
    flags.tcp_port.store(plan.tcp.requested, Ordering::SeqCst);
    flags.mcp_port.store(plan.mcp.requested, Ordering::SeqCst);
    if std::env::var_os("FEIHONG_START_PAUSED").is_some() {
        flags.paused.store(true, Ordering::SeqCst);
    }
    if std::env::var_os("FEIHONG_START_DND").is_some() {
        flags.dnd.store(true, Ordering::SeqCst);
    }
    let tray_slot: Arc<Mutex<Option<Tray>>> = Arc::new(Mutex::new(None));

    let mut app = App::new(AppSpec::<Host> {
        fonts: FONTS,
        families: ("Noto Sans SC, Chakra Petch, EB Garamond, Feihong Kai", "JetBrains Mono"),
        ..AppSpec::new("飞鸿", (1.0, 1.0), || Host, host_view)
    })
    .windowless()
    .keep_running();
    #[cfg(target_os = "macos")]
    {
        app = app.accessory();
    }
    let app_handle = app.handle();

    let mut spec = OverlaySpec::new("feihong", (1728.0, 1117.0), ui::view);
    spec.options = OverlayOptions {
        placement: Some(OverlayPlacement::FullScreen),
        display: DisplayTarget::UnderPointer,
        input: OverlayInput::Regions,
        keys: KeyPolicy::OnDemand,
        prewarm: false,
        ..OverlayOptions::default()
    };
    spec.poll = Some(ui::poll);
    spec.on_key = Some(ui::on_key);
    spec.scenes = ui::SCENES;
    let overlay = app.overlay(
        spec,
        Envelope::new(flags.clone(), tray_slot.clone()),
    );
    let overlay_for_state = overlay.clone();
    overlay.update(move |s, _| s.handle = Some(overlay_for_state));

    if !headless {
        let deliver_arc: Deliver = {
            let overlay = overlay.clone();
            let flags = flags.clone();
            Arc::new(move |letter| deliver(letter, &overlay, &flags))
        };

        // Fixed-port conflicts are reported as an envelope that pops even under Do Not Disturb.
        let warn_fn: WarnFn = {
            let overlay = overlay.clone();
            Arc::new(move |service, port, _reason| {
                let letter = warning_letter(service, port);
                let ov = overlay.clone();
                overlay.update(move |s, _| s.enqueue_system(letter));
                ov.show();
            })
        };
        *flags.warn.lock().unwrap_or_else(|e| e.into_inner()) = Some(warn_fn);

        let (tcp_tx, tcp_rx) = std::sync::mpsc::channel::<TcpCmd>();
        let tray_slot_cb = tray_slot.clone();
        let flags_cb = flags.clone();
        let overlay_cb = overlay.clone();
        let app_cb = app_handle.clone();
        let deliver_cb = deliver_arc.clone();
        let tx_cb = tcp_tx.clone();

        let tray_spec = TraySpec::new("com.feihong.menubar", "飞鸿", tray::tray_icon(false))
            .tooltip(format!("飞鸿 · 127.0.0.1:{}", flags.tcp_port()))
            .menu_on_primary_click(true)
            .menu(tray::build_menu(&flags));
        match Tray::new(tray_spec, move |event| {
            if let TrayEvent::Menu(id) = event {
                handle_menu(
                    id.as_str(),
                    &flags_cb,
                    &tray_slot_cb,
                    &overlay_cb,
                    &deliver_cb,
                    &tx_cb,
                    &app_cb,
                );
            }
        }) {
            Ok(icon) => {
                *tray_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(icon);
            }
            Err(err) => eprintln!("feihong: tray icon unavailable: {err}"),
        }

        let on_change: OnChange = {
            let tray_slot = tray_slot.clone();
            let flags = flags.clone();
            Arc::new(move || tray::refresh(&tray_slot, &flags))
        };
        server::spawn(
            plan.tcp,
            flags.clone(),
            deliver_arc.clone(),
            tcp_rx,
            on_change.clone(),
        );
        // Let the TCP listener claim its port first so the MCP port walks past it
        // deterministically (7420 busy -> TCP 7421, MCP 7422).
        for _ in 0..200 {
            if flags.listening.load(Ordering::SeqCst)
                || flags.paused()
                || flags.bind_error.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        mcp::spawn(plan.mcp, flags.clone(), deliver_arc.clone(), on_change);

        // Lamp ticker: the blue "client connected" badge goes out once MCP traffic has been
        // silent for the presence window (tray::refresh flips the icon when the state changed).
        let tick_flags = flags.clone();
        let tick_slot = tray_slot.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(2));
            let lit = tick_flags.mcp_presence.online();
            if tick_flags.icon_lit.load(Ordering::SeqCst) != lit {
                tray::refresh(&tick_slot, &tick_flags);
            }
        });
    }

    app.run();

    if let Ok(mut guard) = tray_slot.lock() {
        guard.take();
    };
}
