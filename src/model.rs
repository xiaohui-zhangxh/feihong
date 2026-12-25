//! Plain data shared by the tray, the TCP listener and the overlay UI.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use chrono::{DateTime, Local, Utc};

pub const THEMES: [&str; 3] = ["signal", "parchment", "feather"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Signal,
    Parchment,
    Feather,
}

impl Theme {
    pub fn parse(raw: &str) -> Option<Theme> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "signal" | "future" | "光讯" | "科技" => Some(Theme::Signal),
            "parchment" | "classic" | "medieval" | "羊皮纸" | "火漆" | "复古" => Some(Theme::Parchment),
            "feather" | "han" | "fei" | "飞鸽" | "尺素" | "中国风" => Some(Theme::Feather),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Theme::Signal => "signal",
            Theme::Parchment => "parchment",
            Theme::Feather => "feather",
        }
    }

    pub fn default_icon(self) -> &'static str {
        match self {
            Theme::Signal => "✦",
            Theme::Parchment => "⚜",
            Theme::Feather => "信",
        }
    }

}

/// Where on the display the envelope and card sit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Center,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Position {
    pub fn parse(raw: &str) -> Option<Position> {
        match raw.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "center" | "centre" | "middle" | "" => Some(Position::Center),
            "top-left" | "topleft" | "left-top" => Some(Position::TopLeft),
            "top-right" | "topright" | "right-top" => Some(Position::TopRight),
            "bottom-left" | "bottomleft" | "left-bottom" => Some(Position::BottomLeft),
            "bottom-right" | "bottomright" | "right-bottom" => Some(Position::BottomRight),
            _ => None,
        }
    }

}

/// Maximum seconds accepted for `auto_open` / `auto_close`.
pub const MAX_AUTO_SECS: f64 = 3600.0;

#[derive(Clone, Debug)]
pub struct Letter {
    pub id: String,
    pub theme: Theme,
    pub icon: String,
    pub sender: String,
    pub recipient: String,
    pub title: String,
    pub body: String,
    /// "YYYY.MM.DD"
    pub date: String,
    /// "HH:MM"
    pub time: String,
    /// "YYYY.MM.DD · HH:MM"
    pub stamp: String,
    /// Where the envelope / card is anchored on the display (default centre).
    pub position: Position,
    /// Seconds after the envelope lands before it opens by itself; 0 opens as soon as it lands.
    pub auto_open: Option<f64>,
    /// Seconds the opened card stays before closing by itself.
    pub auto_close: Option<f64>,
}

impl Letter {
    pub fn new(
        id: String,
        theme: Theme,
        icon: Option<String>,
        sender: String,
        recipient: String,
        title: String,
        body: String,
        sent_at: Option<&str>,
    ) -> Letter {
        let (date, time, stamp) = format_sent(sent_at);
        Letter {
            id,
            theme,
            icon: icon.unwrap_or_else(|| theme.default_icon().to_string()),
            sender,
            recipient,
            title,
            body,
            date,
            time,
            stamp,
            position: Position::Center,
            auto_open: None,
            auto_close: None,
        }
    }

}

fn format_sent(sent_at: Option<&str>) -> (String, String, String) {
    let raw = sent_at.map(str::trim).filter(|s| !s.is_empty());
    if let Some(raw) = raw {
        if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
            let local = dt.with_timezone(&Local);
            let date = local.format("%Y.%m.%d").to_string();
            let time = local.format("%H:%M").to_string();
            let stamp = format!("{date} · {time}");
            return (date, time, stamp);
        }
        // Unparseable but present: show the raw string as a clock/stamp label.
        return (raw.to_string(), String::new(), raw.to_string());
    }
    let now = Utc::now().with_timezone(&Local);
    let date = now.format("%Y.%m.%d").to_string();
    let time = now.format("%H:%M").to_string();
    let stamp = format!("{date} · {time}");
    (date, time, stamp)
}

/// How a listener picks its port. Auto starts at the default and walks up while the port is
/// taken; fixed stays on the configured port and warns the user when it is occupied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortPolicy {
    pub requested: u16,
    pub fixed: bool,
}

impl PortPolicy {
    pub fn auto(default: u16) -> Self {
        PortPolicy { requested: default, fixed: false }
    }
    pub fn fixed(port: u16) -> Self {
        PortPolicy { requested: port, fixed: true }
    }
}

pub type WarnFn = std::sync::Arc<dyn Fn(&'static str, u16, String) + Send + Sync>;

/// Flags shared by the tray, the TCP thread and the overlay state.
pub struct Flags {
    pub dnd: AtomicBool,
    pub paused: AtomicBool,
    pub listening: AtomicBool,
    pub mcp_listening: AtomicBool,
    pub showing: AtomicBool,
    pub queue_len: AtomicUsize,
    /// Actual ports in use (auto mode updates these after binding; fixed mode keeps the configured one).
    pub tcp_port: AtomicU16,
    pub mcp_port: AtomicU16,
    pub tcp_warned: AtomicBool,
    pub mcp_warned: AtomicBool,
    pub tcp_policy: Mutex<PortPolicy>,
    pub mcp_policy: Mutex<PortPolicy>,
    pub bind_error: Mutex<Option<String>>,
    pub mcp_error: Mutex<Option<String>>,
    /// Called once per occupied fixed port (until the port frees up) to show an envelope warning.
    pub warn: Mutex<Option<WarnFn>>,
    /// Who has talked to the MCP endpoint recently (drives the count and the "lit" lamp).
    pub mcp_presence: McpPresence,
    /// Whether the tray icon currently shows the lit badge (kept in sync by the ticker/refresh).
    pub icon_lit: AtomicBool,
}

impl Flags {
    pub fn new() -> std::sync::Arc<Flags> {
        std::sync::Arc::new(Flags {
            dnd: AtomicBool::new(false),
            paused: AtomicBool::new(false),
            listening: AtomicBool::new(false),
            mcp_listening: AtomicBool::new(false),
            showing: AtomicBool::new(false),
            queue_len: AtomicUsize::new(0),
            tcp_port: AtomicU16::new(7420),
            mcp_port: AtomicU16::new(7421),
            tcp_warned: AtomicBool::new(false),
            mcp_warned: AtomicBool::new(false),
            tcp_policy: Mutex::new(PortPolicy::auto(7420)),
            mcp_policy: Mutex::new(PortPolicy::auto(7421)),
            bind_error: Mutex::new(None),
            mcp_error: Mutex::new(None),
            warn: Mutex::new(None),
            mcp_presence: McpPresence::new(),
            icon_lit: AtomicBool::new(false),
        })
    }

    pub fn dnd(&self) -> bool {
        self.dnd.load(Ordering::SeqCst)
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
    pub fn set_queue_len(&self, n: usize) {
        self.queue_len.store(n, Ordering::SeqCst);
    }
    pub fn queue_len(&self) -> usize {
        self.queue_len.load(Ordering::SeqCst)
    }
    pub fn tcp_port(&self) -> u16 {
        self.tcp_port.load(Ordering::SeqCst)
    }
    pub fn mcp_port(&self) -> u16 {
        self.mcp_port.load(Ordering::SeqCst)
    }
}


// ---------------------------------------------------------------------------
// MCP presence: who is using the MCP endpoint, and is the lamp on?
// ---------------------------------------------------------------------------

/// A client counts as connected while it has talked to `/mcp` within this window.
pub const MCP_ACTIVE_MS: u64 = 60_000;

/// The active window; `FEIHONG_MCP_ACTIVE_MS` overrides it (used by tests).
pub fn mcp_active_ms() -> u64 {
    std::env::var("FEIHONG_MCP_ACTIVE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(MCP_ACTIVE_MS)
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone)]
pub struct McpClientRecord {
    pub name: String,
    pub version: String,
    pub session: String,
    pub last_seen_ms: u64,
    pub requests: u64,
}

#[derive(Clone, Debug)]
pub struct McpClientView {
    pub name: String,
    pub version: String,
    pub online: bool,
    pub seconds_ago: u64,
    pub requests: u64,
}

impl McpClientView {
    pub fn label(&self) -> String {
        let who = if self.version.trim().is_empty() {
            self.name.clone()
        } else {
            format!("{} {}", self.name, self.version)
        };
        let ago = if self.seconds_ago < 5 {
            "刚刚".to_string()
        } else if self.seconds_ago < 60 {
            format!("{} 秒前", self.seconds_ago)
        } else {
            format!("{} 分钟前", self.seconds_ago / 60)
        };
        format!(
            "{} · {} · {} 次请求{}",
            who,
            ago,
            self.requests,
            if self.online { "" } else { " · 离线" }
        )
    }
}

/// Tracks MCP clients without sessions or cookies: distinct clients are keyed by
/// `clientInfo.name + version` from `initialize`; session ids only help attribute later calls.
pub struct McpPresence {
    clients: Mutex<Vec<McpClientRecord>>,
    last_activity_ms: AtomicU64,
    next_session: AtomicU64,
    /// Index (recency) of the last initialized client, for calls that omit a session header.
    last_client: AtomicUsize,
}

impl McpPresence {
    pub fn new() -> Self {
        McpPresence {
            clients: Mutex::new(Vec::new()),
            last_activity_ms: AtomicU64::new(0),
            next_session: AtomicU64::new(1),
            last_client: AtomicUsize::new(0),
        }
    }

    /// Mark that any MCP request arrived (the lamp cares about traffic even before init).
    pub fn touch_activity(&self) {
        self.last_activity_ms.store(epoch_ms().max(1), Ordering::SeqCst);
    }

    /// `initialize` from a client: register or update it and mint a session id.
    pub fn hello(&self, name: &str, version: &str) -> String {
        self.touch_activity();
        let name = if name.trim().is_empty() { "未命名客户端" } else { name.trim() };
        let version = version.trim();
        let session = format!("env-{}", self.next_session.fetch_add(1, Ordering::SeqCst));
        let now = epoch_ms();
        let mut list = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = list
            .iter()
            .position(|c| c.name == name && c.version == version)
        {
            let entry = &mut list[i];
            entry.session = session.clone();
            entry.last_seen_ms = now;
            entry.requests += 1;
            self.last_client.store(i, Ordering::SeqCst);
        } else {
            if list.len() >= 32 {
                // Drop the least recently seen client to keep the list bounded.
                if let Some((idx, _)) = list
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, c)| c.last_seen_ms)
                {
                    list.remove(idx);
                }
            }
            list.push(McpClientRecord {
                name: name.to_string(),
                version: version.to_string(),
                session: session.clone(),
                last_seen_ms: now,
                requests: 1,
            });
            self.last_client.store(list.len() - 1, Ordering::SeqCst);
        }
        session
    }

    /// Any other MCP request: attribute it to the matching session, or to the most recently
    /// initialized client (stateless clients may omit the header). Without any client yet,
    /// an "未标识客户端" record is created so the count still reflects traffic.
    pub fn touch(&self, session: Option<&str>) {
        self.touch_activity();
        let now = epoch_ms();
        let mut list = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sid) = session.filter(|s| !s.is_empty()) {
            if let Some(c) = list.iter_mut().find(|c| c.session == sid) {
                c.last_seen_ms = now;
                c.requests += 1;
                self.last_client.store(0, Ordering::SeqCst);
                return;
            }
        }
        if list.is_empty() {
            let session = format!("env-{}", self.next_session.fetch_add(1, Ordering::SeqCst));
            list.push(McpClientRecord {
                name: "未标识客户端".to_string(),
                version: String::new(),
                session,
                last_seen_ms: now,
                requests: 1,
            });
            self.last_client.store(0, Ordering::SeqCst);
            return;
        }
        let idx = self.last_client.load(Ordering::SeqCst).min(list.len() - 1);
        let c = &mut list[idx];
        c.last_seen_ms = now;
        c.requests += 1;
    }

    pub fn last_activity_ms(&self) -> u64 {
        self.last_activity_ms.load(Ordering::SeqCst)
    }

    /// The lamp is on while any MCP traffic arrived within the active window.
    pub fn online(&self) -> bool {
        let last = self.last_activity_ms();
        last > 0 && epoch_ms().saturating_sub(last) <= mcp_active_ms()
    }

    pub fn snapshot(&self) -> Vec<McpClientView> {
        let now = epoch_ms();
        let list = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        list.iter()
            .map(|c| {
                let ago = now.saturating_sub(c.last_seen_ms);
                McpClientView {
                    name: c.name.clone(),
                    version: c.version.clone(),
                    online: ago <= mcp_active_ms(),
                    seconds_ago: ago / 1000,
                    requests: c.requests,
                }
            })
            .collect()
    }

    pub fn online_count(&self) -> usize {
        self.snapshot().iter().filter(|c| c.online).count()
    }

    #[cfg(test)]
    pub fn total_count(&self) -> usize {
        self.clients.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

fn timed_letter(id_prefix: &str, theme: Theme, title: &str, body: &str) -> Letter {
    let now = Utc::now().with_timezone(&Local);
    Letter::new(
        format!("{id_prefix}-{}", now.timestamp_millis()),
        theme,
        Some(theme.default_icon().to_string()),
        "秘书".to_string(),
        "老板".to_string(),
        title.to_string(),
        body.to_string(),
        None,
    )
}

/// A realistic long letter (mixed Chinese / Latin, several paragraphs, four links) used by
/// the `long-*` headless scenes to check adaptive width and clickable links.
pub fn long_sample_letter(theme: Theme) -> Letter {
    let title = "交互体验学习：向 OpenCode / Shopify / AI UX 一手来源学，沉淀 2 个技能";
    let body = "今晚读了 OpenCode（Dax Raad）把开发者工具当 B2C 做——打开第一眼要不同、把首次到价值的步骤删到最少、每两周从空环境走一遍首次体验；Shopify Polaris 的 interaction states / accessibility 焦点 / error messages；NN/g、Microsoft HAX、Google PAIR 与 Shape of AI 的 AI UX 模式。\n\n提炼成两个技能：`self-learning`（只学有影响力的一手来源并沉淀成技能）与 `interaction-ux`（交互成本、退出与恢复、键盘焦点进入/循环/返回、AI 上下文/引用/修正）。\n\n来源：https://ai.engineer/speakers/dax-raad · https://polaris.shopify.com · https://www.shapeof.ai · https://www.microsoft.com/en-us/haxtoolkit/ai-guidelines/";
    timed_letter("long", theme, title, body)
}

/// A letter that is taller / wider than any screen on purpose, for the `scroll-*` scenes.
pub fn scroll_sample_letter(theme: Theme) -> Letter {
    let title = "本周学习备忘：交互体验、一手来源与两门课的下一步";
    let body = "今晚读了 OpenCode（Dax Raad）把开发者工具当 B2C 做——打开第一眼要不同、把首次到价值的步骤删到最少、每两周从空环境走一遍首次体验；Shopify Polaris 的 interaction states / accessibility 焦点 / error messages；NN/g、Microsoft HAX、Google PAIR 与 Shape of AI 的 AI UX 模式。\n\n提炼成两个技能：`self-learning`（只学有影响力的一手来源并沉淀成技能）与 `interaction-ux`（交互成本、退出与恢复、键盘焦点进入/循环/返回、AI 上下文/引用/修正）。\n\n来源：https://ai.engineer/speakers/dax-raad · https://polaris.shopify.com · https://www.shapeof.ai · https://www.microsoft.com/en-us/haxtoolkit/ai-guidelines/\n\n补记一：学习仓库里已经开好 UX 与 UI 两门课，每晚 03:30 学一门课的一个主题，笔记直接写进课程目录；学完用飞鸿发一封短信，只写主题、两三句收获和链接，不写长汇报。\n\n补记二：交互体验优先于功能数量。看界面先问好不好用、交互成本高不高、能不能随时退出与恢复；操作位置沿用平台惯例，搜索常驻可见，筛选统一用弹层与同一套排版，批量态退出入口始终可见。\n\n补记三：一手来源清单继续按主题整理——OpenCode、Shopify Polaris、NN/g、Microsoft HAX、Google PAIR、Shape of AI；每篇只留能迁移的做法，过时的结论删掉，不把模型偏好当成用户想法。\n\n补记四：下周把这封长信当作滚动与版式回归样本：标题、正文、落款、朱印和底部按钮在任何窗口尺寸下都不能被挤出屏幕；链接要能直接点开浏览器。";
    timed_letter("scroll", theme, title, body)
}

pub fn sample_letter(theme: Theme) -> Letter {
    let now = Utc::now().with_timezone(&Local);
    let (title, body, icon) = match theme {
        Theme::Signal => (
            "今晚 8 点发布窗口已确认",
            "老板：\n发布窗口定在今晚 20:00，相关同学已同步。回滚脚本与值班表放在同一份文档里，原定的评审改到明早 10:00，日历已更新，直接确认即可。",
            "✦",
        ),
        Theme::Parchment => (
            "今晚 8 点发布窗口已确认",
            "老板：\n发布窗口定在今晚 20:00，相关同学已同步。回滚脚本与值班表放在同一份文档里，原定的评审改到明早 10:00，日历已更新，直接确认即可。",
            "⚜",
        ),
        Theme::Feather => (
            "发布之期已定",
            "发布窗口定于今晚八时，诸事已备。回滚之策与值守名录，俱录于此。原定明晨十时之议，日历已改，祈确认。",
            "信",
        ),
    };
    Letter::new(
        format!("test-{}", now.timestamp_millis()),
        theme,
        Some(icon.to_string()),
        "小秘书".to_string(),
        "老板".to_string(),
        title.to_string(),
        body.to_string(),
        None,
    )
}
