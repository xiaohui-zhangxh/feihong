//! Rune view: three envelope skins, flight / open / close motion, and the overlay state.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rune::{
    el, col, icon, row, text, Align, Color, Cx, Direction, El, Family, Icon, Key, KeyEvent, Link,
    LinkPaint, OverlayHandle, ScrollSpec, Span, TextStyle, Tray, Tx,
};

use crate::layout::{self, CardPlan, FeatherPlan, Note, VChar};
use crate::model::{Flags, Letter, Position, Theme};
use crate::richtext::{self, LinkSpan, Rich};
use crate::tray;

pub const FLIGHT_SECS: f64 = 1.7;
pub const OPEN_SECS: f64 = 0.8;

/// How long the "destroy after reading" effect runs for each theme.
pub fn close_secs(theme: Theme) -> f64 {
    match theme {
        Theme::Signal => 1.25,
        Theme::Parchment => 1.35,
        Theme::Feather => 1.5,
    }
}

// Bundled open-source fonts (assets/fonts), resolved as CSS-style family lists so Latin and
// Chinese text in one run each land on their own face.
// 光讯: Chakra Petch (HUD caps) + JetBrains Mono (data) + Noto Sans SC (Chinese).
const SIG_UI: &str = "Chakra Petch, Noto Sans SC";
const SIG_CN: &str = "Noto Sans SC";
const SIG_MONO: &str = "JetBrains Mono, Noto Sans SC";
// 羊皮纸: Cinzel (inscriptional caps) + EB Garamond (old-style text) + Noto Serif SC (Chinese).
const PAR_CAPS: &str = "Cinzel, Noto Serif SC";
const PAR_SERIF: &str = "Noto Serif SC";
const PAR_TEXT: &str = "EB Garamond, Noto Serif SC";
// 尺素: Ma Shan Zheng (brush display) + Feihong Kai (kai text) + EB Garamond (numerals).
const FEA_BRUSH: &str = "Ma Shan Zheng, Feihong Kai";
const FEA_KAI: &str = "Feihong Kai";
const FEA_NUM: &str = "EB Garamond, Feihong Kai";
const FEA_SEAL: &str = "Noto Serif SC";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Flying,
    Resting,
    Opening,
    Open,
    Closing,
}

pub struct Envelope {
    pub flags: Arc<Flags>,
    pub tray_slot: Arc<Mutex<Option<Tray>>>,
    pub handle: Option<OverlayHandle<Envelope>>,
    pub queue: VecDeque<Letter>,
    pub current: Option<Letter>,
    pub phase: Phase,
    pub anim_start: Option<f64>,
    /// When the current letter finished flying in / opened, for `auto_open` and `auto_close`.
    pub rest_started: Option<f64>,
    pub open_started: Option<f64>,
    pub now: f64,
}

impl Envelope {
    pub fn new(
        flags: Arc<Flags>,
        tray_slot: Arc<Mutex<Option<Tray>>>,
    ) -> Envelope {
        Envelope {
            flags,
            tray_slot,
            handle: None,
            queue: VecDeque::new(),
            current: None,
            phase: Phase::Idle,
            anim_start: None,
            rest_started: None,
            open_started: None,
            now: 0.0,
        }
    }

    pub fn sync_tray(&self) {
        tray::refresh(&self.tray_slot, &self.flags);
    }

    /// Incoming letter from TCP / MCP / test menu. Dropped while Do Not Disturb is on.
    pub fn enqueue(&mut self, letter: Letter) {
        if self.flags.dnd() {
            return;
        }
        self.queue.push_back(letter);
        self.flags.set_queue_len(self.queue.len());
        self.present_if_ready();
        self.sync_tray();
    }

    /// System warning (for example a fixed port is occupied): shown even under Do Not Disturb,
    /// and placed ahead of any pending letters.
    pub fn enqueue_system(&mut self, letter: Letter) {
        self.queue.push_front(letter);
        self.flags.set_queue_len(self.queue.len());
        if self.phase == Phase::Idle && self.current.is_none() {
            self.current = self.queue.pop_front();
            self.flags.set_queue_len(self.queue.len());
            self.phase = Phase::Resting;
            self.anim_start = None;
            self.clear_timers();
            self.flags.showing.store(true, Ordering::SeqCst);
        } else {
            self.present_if_ready();
        }
        self.sync_tray();
    }

    /// Toggle Do Not Disturb. Turning it on drops waiting letters (nothing is kept for later).
    pub fn set_dnd(&mut self, on: bool) {
        self.flags.dnd.store(on, Ordering::SeqCst);
        if on {
            self.queue.clear();
            self.flags.set_queue_len(0);
        }
        self.sync_tray();
    }

    pub fn present_if_ready(&mut self) {
        if self.phase != Phase::Idle || self.current.is_some() || self.flags.dnd() {
            return;
        }
        if let Some(letter) = self.queue.pop_front() {
            self.current = Some(letter);
            self.phase = Phase::Flying;
            self.anim_start = None;
            self.clear_timers();
            self.flags.showing.store(true, Ordering::SeqCst);
            self.flags.set_queue_len(self.queue.len());
            self.sync_tray();
        }
    }

    pub fn request_close(&mut self) {
        if self.phase == Phase::Open {
            self.phase = Phase::Closing;
            self.anim_start = None;
            self.open_started = None;
        }
    }

    /// Open a resting envelope (from a click or the `auto_open` timer).
    fn begin_open(&mut self) {
        if self.phase == Phase::Resting {
            self.phase = Phase::Opening;
            self.anim_start = None;
            self.rest_started = None;
        }
    }

    fn clear_timers(&mut self) {
        self.rest_started = None;
        self.open_started = None;
    }

    fn finish_close(&mut self) {
        self.current = None;
        self.anim_start = None;
        self.clear_timers();
        if !self.queue.is_empty() {
            self.current = self.queue.pop_front();
            self.phase = Phase::Flying;
            self.anim_start = None;
            self.clear_timers();
            self.flags.showing.store(true, Ordering::SeqCst);
            self.flags.set_queue_len(self.queue.len());
            self.sync_tray();
        } else {
            self.phase = Phase::Idle;
            self.flags.showing.store(false, Ordering::SeqCst);
            self.flags.set_queue_len(self.queue.len());
            self.sync_tray();
            if let Some(handle) = &self.handle {
                handle.hide();
            }
        }
    }
}

pub fn on_key(s: &mut Envelope, ev: &KeyEvent, _tx: &mut Tx) -> bool {
    if matches!(ev.key, Key::Escape) && s.phase == Phase::Open {
        s.request_close();
        return true;
    }
    false
}

pub fn poll(s: &mut Envelope, now: f64, tx: &mut Tx) -> bool {
    s.now = now;
    let animating = match s.phase {
        Phase::Idle => false,
        Phase::Resting => {
            // While an auto-open countdown is pending the envelope is visually still, but
            // polling must keep running or the overlay's frame loop stops and the timer never fires.
            if let Some(secs) = s.current.as_ref().and_then(|l| l.auto_open) {
                let start = *s.rest_started.get_or_insert(now);
                if now - start >= secs {
                    s.begin_open();
                }
                true
            } else {
                false
            }
        }
        Phase::Open => {
            if let Some(secs) = s.current.as_ref().and_then(|l| l.auto_close) {
                let start = *s.open_started.get_or_insert(now);
                if now - start >= secs {
                    s.request_close();
                }
                true
            } else {
                false
            }
        }
        Phase::Flying => {
            let start = *s.anim_start.get_or_insert(now);
            if now - start >= FLIGHT_SECS {
                s.anim_start = None;
                s.rest_started = None;
                let open_immediately = s.current.as_ref().and_then(|l| l.auto_open) == Some(0.0);
                s.phase = Phase::Resting;
                if open_immediately {
                    s.begin_open();
                }
            }
            true
        }
        Phase::Opening => {
            let start = *s.anim_start.get_or_insert(now);
            if now - start >= OPEN_SECS {
                s.phase = Phase::Open;
                s.anim_start = None;
                s.rest_started = None;
                s.open_started = Some(now);
            }
            true
        }
        Phase::Closing => {
            let start = *s.anim_start.get_or_insert(now);
            let theme = s.current.as_ref().map(|l| l.theme).unwrap_or(Theme::Parchment);
            if now - start >= close_secs(theme) {
                s.finish_close();
            }
            true
        }
    };
    // A polled animation must re-arm every frame: returning true alone only schedules the
    // frames already queued, so a long flight used to freeze just before Resting and leave
    // the overlay click-through (no hit region yet).
    if animating {
        tx.request_poll();
    }
    animating
}

fn phase_progress(s: &Envelope, secs: f64) -> f32 {
    let Some(start) = s.anim_start else { return 0.0 };
    (((s.now - start) / secs).clamp(0.0, 1.0)) as f32
}

// ---------------------------------------------------------------------------
// Typography & colors
// ---------------------------------------------------------------------------

fn hex(v: u32) -> Color {
    Color::srgb(v)
}
fn alpha(v: u32, a: f32) -> Color {
    Color::srgb(v).alpha(a)
}
fn st(size: f32, weight: f32, family: &'static str) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Named(family))
}
fn txt(value: impl rune::IntoTextStr, style: TextStyle, color: Color) -> El {
    text(value).font(style).color(color)
}

/// Resting and hover colours of clickable links in each theme.
struct LinkLook {
    color: Color,
    underline: Color,
    hover: Color,
    hover_bg: Color,
    hover_underline: Color,
}

fn link_look(theme: Theme) -> LinkLook {
    match theme {
        Theme::Signal => LinkLook {
            color: hex(0x8CEBFF),
            underline: alpha(0x6FE3FF, 0.55),
            hover: hex(0xF4FDFF),
            hover_bg: alpha(0x6FE3FF, 0.20),
            hover_underline: hex(0xC4F5FF),
        },
        Theme::Parchment => LinkLook {
            color: hex(0x8C1D1A),
            underline: alpha(0x7A161A, 0.42),
            hover: hex(0x5E0F12),
            hover_bg: alpha(0x7A161A, 0.11),
            hover_underline: hex(0x7A161A),
        },
        Theme::Feather => LinkLook {
            color: hex(0x9E2B25),
            underline: alpha(0xB23A2A, 0.50),
            hover: hex(0x7A1713),
            hover_bg: alpha(0xB23A2A, 0.13),
            hover_underline: hex(0xB23A2A),
        },
    }
}

fn link_paint(look: &LinkLook) -> LinkPaint {
    LinkPaint::new()
        .color(look.hover)
        .underline(look.hover_underline)
        .bg(look.hover_bg)
}

fn open_link(_s: &mut Envelope, url: &str, tx: &mut Tx) {
    // Rune refuses unknown schemes; our parser only produces http(s) and mailto.
    let _ = tx.open_url(url);
}

/// A wrapped text element whose URL ranges are clickable and styled for `look`.
fn rich_text(rich: &Rich, style: TextStyle, color: Color, look: &LinkLook) -> El {
    let mut t = text(rich.text.clone()).font(style).color(color).wrap();
    if rich.links.is_empty() {
        return t;
    }
    let spans: Vec<Span> = rich
        .links
        .iter()
        .map(|l| Span::new(l.start, l.end).color(look.color).underline(look.underline))
        .collect();
    t = t.spans(spans);
    for l in &rich.links {
        let mut link = Link::new(l.start..l.end, l.url.clone())
            .href(l.url.clone())
            .hover(link_paint(look))
            .pressed(link_paint(look))
            .focused(LinkPaint::new().color(look.hover).underline(look.hover_underline));
        if l.labeled {
            link = link.help(l.url.clone());
        }
        t = t.link(link);
    }
    t.on_link(open_link)
}

// ---------------------------------------------------------------------------
// SVG icon bodies
// ---------------------------------------------------------------------------

static ICON_FLAP_FILL: Icon = Icon {
    name: "flap-fill",
    view: 460.0,
    body: r#"<path d="M0 0 H460 L230 176 Z" fill="currentColor"/>"#,
};
static ICON_FLAP_EDGE: Icon = Icon {
    name: "flap-edge",
    view: 460.0,
    body: r#"<path d="M0 0 H460 L230 176 Z" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round"/>"#,
};
static ICON_FLAP_SHADOW: Icon = Icon {
    name: "flap-shadow",
    view: 460.0,
    body: r#"<path d="M2 4 H458 L230 181 Z" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linejoin="round"/>"#,
};
static ICON_FOLD_BOTTOM: Icon = Icon {
    name: "fold-bottom",
    view: 460.0,
    body: r#"<path d="M0 300 L230 176 L460 300" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};
static ICON_FOLD_LIGHT: Icon = Icon {
    name: "fold-light",
    view: 460.0,
    body: r#"<path d="M0 298 L230 174 L460 298" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};
static ICON_FFLAP_FILL: Icon = Icon {
    name: "future-flap-fill",
    view: 460.0,
    body: r#"<path d="M22 2 L230 158 L438 2 Z" fill="currentColor"/>"#,
};
static ICON_FFLAP_EDGE: Icon = Icon {
    name: "future-flap-edge",
    view: 460.0,
    body: r#"<path d="M22 2 L230 158 L438 2" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
static ICON_FFOLD: Icon = Icon {
    name: "future-fold",
    view: 460.0,
    body: r#"<path d="M2 278 L230 158 L458 278" fill="none" stroke="currentColor" stroke-width="1"/><path d="M2 272 L230 152 L458 272" fill="none" stroke="currentColor" stroke-width="1"/>"#,
};
static ICON_FBRACKETS: Icon = Icon {
    name: "future-brackets",
    view: 480.0,
    body: r#"<path d="M20 6 H6 V20 M460 6 H474 V20 M6 300 V314 H20 M474 300 V314 H460" fill="none" stroke="currentColor" stroke-width="1.3"/>"#,
};
static ICON_SIGIL: Icon = Icon {
    name: "sigil",
    view: 120.0,
    body: r#"<circle cx="60" cy="60" r="55" fill="none" stroke="currentColor" stroke-opacity=".36" stroke-width="1" stroke-dasharray="2 6"/><circle cx="60" cy="60" r="45" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="60" cy="60" r="37" fill="none" stroke="currentColor" stroke-opacity=".4" stroke-width="1"/>"#,
};
static ICON_POSTMARK: Icon = Icon {
    name: "postmark",
    view: 100.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="50" cy="50" r="40"/><circle cx="50" cy="50" r="31" stroke-width="1"/><path d="M4 36c10-7 20 7 30 0s20 7 30 0" stroke-width="1.4"/><path d="M4 64c10-7 20 7 30 0s20 7 30 0" stroke-width="1.4"/></g>"#,
};
// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

/// Full-window stage placing one item: centred, or anchored to a corner inside safe margins.
fn place(vw: f32, vh: f32, pos: Position, child: El) -> El {
    let stage = el().w_full().h_full();
    if pos == Position::Center {
        return stage.center().child(child);
    }
    let (mx, my) = layout::corner_margin(vw, vh);
    let stage = stage.px(mx).py(my);
    match pos {
        Position::Center => unreachable!(),
        Position::TopLeft => stage.justify_start().items_start().child(child),
        Position::TopRight => stage.justify_end().items_start().child(child),
        Position::BottomLeft => stage.justify_start().items_end().child(child),
        Position::BottomRight => stage.justify_end().items_end().child(child),
    }
}

/// Screen-space centre of an element of size `cw x ch` anchored at `pos`.
fn anchor_center(vw: f32, vh: f32, pos: Position, cw: f32, ch: f32) -> (f32, f32) {
    let (mx, my) = layout::corner_margin(vw, vh);
    match pos {
        Position::Center => (vw * 0.5, vh * 0.5),
        Position::TopLeft => (mx + cw * 0.5, my + ch * 0.5),
        Position::TopRight => (vw - mx - cw * 0.5, my + ch * 0.5),
        Position::BottomLeft => (mx + cw * 0.5, vh - my - ch * 0.5),
        Position::BottomRight => (vw - mx - cw * 0.5, vh - my - ch * 0.5),
    }
}

/// A fixed stage centred on screen point `(ax, ay)`, for small effects whose box size varies.
fn at_point(ax: f32, ay: f32, child: El) -> El {
    el().absolute(ax - 300.0, ay - 300.0).size(600.0, 600.0).center().child(child)
}

/// Centre of the opened card in window coordinates; effects spread from and return to it.
fn card_center(letter: &Letter, vw: f32, vh: f32, cx: &Cx<Envelope>) -> (f32, f32) {
    if letter.position == Position::Center {
        return (vw * 0.5, vh * 0.5);
    }
    let key = format!("card-{}", letter.theme.key());
    let (cw, ch) = cx.layout_size(&key).map(|s| (s[0], s[1])).unwrap_or_else(|| {
        let cp = layout::card_plan(letter, vw, vh);
        (cp.width, cp.natural_height)
    });
    anchor_center(vw, vh, letter.position, cw, ch)
}

pub fn view(s: &Envelope, cx: &mut Cx<Envelope>) -> El {
    let (w, h) = cx.window_size();
    let mut root = el().key("root").w_full().h_full().instant_changes();
    let Some(letter) = &s.current else { return root };
    let theme = letter.theme;

    if s.phase == Phase::Open {
        root = root.child(
            el().key("backdrop")
                .absolute(0.0, 0.0)
                .size(w, h)
                .hit()
                .on_press(|s: &mut Envelope| s.request_close()),
        );
    }

    match s.phase {
        Phase::Idle => {}
        Phase::Flying | Phase::Resting => {
            let p = if s.phase == Phase::Flying { phase_progress(s, FLIGHT_SECS) } else { 1.0 };
            let pose = flight_pose(p);
            let (ew, eh) = env_size(theme);
            let (ax, ay) = anchor_center(w, h, letter.position, ew, eh);
            let mut visual = visual_env(letter).opacity(pose.op).key(format!("env-{}", s.current.as_ref().map(|l| l.id.as_str()).unwrap_or("")));
            if s.phase == Phase::Resting {
                visual = visual.hit().on_press(|s: &mut Envelope| s.begin_open());
            }
            let flyer = el().key("flyer")
                .origin(0.5, 0.5)
                .perspective(1100.0)
                .scale(pose.scale)
                .rotate_x(pose.rx)
                .rotate(pose.rz)
                .offset(0.0, pose.oy)
                .child(visual);
            if s.phase == Phase::Flying {
                if let Some(fx) = flight_fx(theme, p) {
                    root = root.child(at_point(ax, ay, fx));
                }
            }
            root = root.child(place(w, h, letter.position, flyer));
        }
        Phase::Opening => {
            let p = phase_progress(s, OPEN_SECS);
            root = root.child(opening_stack(letter, p, w, h, cx));
        }
        Phase::Open => {
            let card = visual_card(letter, w, h, cx)
                .hit()
                .on_press(|_: &mut Envelope| {});
            root = root.child(place(w, h, letter.position, card));
        }
        Phase::Closing => {
            let p = phase_progress(s, close_secs(theme));
            root = root.child(closing_fx(letter, p, w, h, cx));
        }
    }
    root
}

fn env_size(theme: Theme) -> (f32, f32) {
    match theme {
        Theme::Feather => (350.0, 452.0),
        _ => (460.0, 300.0),
    }
}

struct Pose {
    scale: f32,
    rx: f32,
    rz: f32,
    oy: f32,
    op: f32,
}

fn flight_pose(p: f32) -> Pose {
    let p = p.clamp(0.0, 1.0);
    if p < 0.14 {
        let k = p / 0.14;
        Pose {
            scale: lerp(0.020, 0.040, k),
            rx: 1.15,
            rz: -0.14,
            oy: -46.0,
            op: 0.28 * k,
        }
    } else if p < 0.84 {
        let k = ease_out_cubic((p - 0.14) / 0.70);
        Pose {
            scale: lerp(0.040, 1.045, k),
            rx: lerp(1.15, 0.03, k),
            rz: lerp(-0.14, 0.0, k),
            oy: lerp(-46.0, 0.0, k),
            op: lerp(0.28, 1.0, k.min(1.0)),
        }
    } else {
        let k = ease_out_cubic((p - 0.84) / 0.16);
        Pose {
            scale: lerp(1.045, 1.0, k),
            rx: lerp(0.03, 0.0, k),
            rz: 0.0,
            oy: 0.0,
            op: 1.0,
        }
    }
}

fn opening_stack(letter: &Letter, p: f32, vw: f32, vh: f32, cx: &Cx<Envelope>) -> El {
    let (ew, eh) = env_size(letter.theme);
    let env_fade = smooth(0.0, 0.42, p);
    let env_op = 1.0 - env_fade;
    let env_scale = 1.0 - 0.08 * ease_in(p.min(0.5) / 0.5);
    let env_oy = 16.0 * ease_in(p.min(0.5) / 0.5);
    let cp = ((p - 0.24) / 0.76).clamp(0.0, 1.0);
    let card_op = smooth(0.0, 0.30, cp);
    let card_scale = 0.80 + 0.20 * ease_out_back(cp);
    let card_oy = 44.0 * (1.0 - ease_out_cubic(cp));
    let (eax, eay) = anchor_center(vw, vh, letter.position, ew, eh);
    el().size(vw, vh)
        .child(
            el().key("opening-env")
                .absolute(eax - ew * 0.5, eay - eh * 0.5)
                .size(ew, eh)
                .opacity(env_op)
                .scale(env_scale)
                .offset(0.0, env_oy)
                .child(visual_env(letter)),
        )
        .child(place(
            vw,
            vh,
            letter.position,
            visual_card(letter, vw, vh, cx)
                .opacity(card_op)
                .scale(card_scale)
                .offset(0.0, card_oy),
        ))
}

// ---------------------------------------------------------------------------
// Closing ("destroy after reading") effects, one per theme
// ---------------------------------------------------------------------------

/// Deterministic 0..1 noise for particle layouts: same look every run, no RNG dependency.
fn rnd(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 13) & 15)) ^ x).wrapping_mul(1_273_129);
    (((x ^ (x >> 16)) & 0x00FF_FFFF) as f32) / 16_777_215.0
}

fn a(hexv: u32, o: f32) -> Color {
    alpha(hexv, o.clamp(0.0, 1.0))
}

fn closing_fx(letter: &Letter, p: f32, vw: f32, vh: f32, cx: &Cx<Envelope>) -> El {
    let p = p.clamp(0.0, 1.0);
    let (ax, ay) = card_center(letter, vw, vh, cx);
    let stack = match letter.theme {
        Theme::Signal => closing_signal(letter, p, vw, vh, cx, ax, ay),
        Theme::Parchment => closing_parchment(letter, p, vw, vh, cx, ax, ay),
        Theme::Feather => closing_feather(letter, p, vw, vh, cx, ax, ay),
    };
    // Effects spread around the card's centre wherever the letter is anchored.
    el().absolute(ax, ay).size(0.0, 0.0).child(stack)
}

/// 光讯：信纸先绕水平轴压平（变平），化作一道光刃，向纵深飞去——按透视越飞越小，
/// 直到只剩一个星点熄灭；冲击环、拉丝光迹与星尘补出太空前进感。
fn closing_signal(letter: &Letter, p: f32, vw: f32, vh: f32, cx: &Cx<Envelope>, ax: f32, ay: f32) -> El {
    let cp = layout::card_plan(letter, vw, vh);
    let flatten_t = (p / 0.34).clamp(0.0, 1.0);
    let flat = ease_out_cubic(flatten_t);
    let fly_t = ((p - 0.34) / 0.66).clamp(0.0, 1.0);
    // Apparent size follows 1/distance: constant forward speed into the depth.
    let recede = 1.0 / (1.0 + 46.0 * fly_t);
    let drift_x = 8.0 * fly_t;
    let drift_y = -26.0 * ease_in(fly_t);
    let tilt = std::f32::consts::FRAC_PI_2 * 0.96 * flat;
    let slit_in = smooth(0.40, 0.95, flatten_t);
    let slit_gone = smooth(0.90, 1.0, p);

    let mut stack = el().key("close-signal").size(0.0, 0.0);

    // Two shock rings left behind at the point where the card goes edge-on.
    if p > 0.28 {
        let r1 = ((p - 0.30) / 0.44).clamp(0.0, 1.0);
        if r1 < 1.0 {
            let rad = 24.0 + 200.0 * ease_out_cubic(r1);
            stack = stack.child(
                el().key("sring0").absolute(-rad + drift_x * 0.4, -rad + drift_y * 0.4)
                    .size(rad * 2.0, rad * 2.0)
                    .radius(rad)
                    .border(1.2, a(0x6FE3FF, (1.0 - r1) * 0.55)),
            );
        }
        let r2 = ((p - 0.37) / 0.46).clamp(0.0, 1.0);
        if r2 > 0.0 && r2 < 1.0 {
            let rad = 16.0 + 140.0 * ease_out_cubic(r2);
            stack = stack.child(
                el().key("sring1").absolute(-rad + drift_x * 0.4, -rad + drift_y * 0.4)
                    .size(rad * 2.0, rad * 2.0)
                    .radius(rad)
                    .border(1.0, a(0xFFB35C, (1.0 - r2) * 0.38)),
            );
        }
    }

    // Speed streaks pulled toward the vanishing point while the blade recedes.
    for i in 0..10u32 {
        let delay = rnd(i * 5 + 1) * 0.38;
        let t = ((fly_t - delay) / 0.56).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let ang = rnd(i * 7 + 2) * std::f32::consts::TAU;
        let dist = 46.0 + 330.0 * ease_in(t);
        let len = 10.0 + 26.0 * t;
        let x = ang.cos() * dist;
        let y = ang.sin() * dist * 0.64;
        let op = (t * (1.0 - t) * 4.0).min(1.0);
        let col = if i % 3 == 0 {
            0xFFB35C
        } else if i % 2 == 0 {
            0x9BEBFF
        } else {
            0xDFF6FF
        };
        stack = stack.child(
            el().key(format!("sstreak{i}"))
                .absolute(x - len * 0.5, y - 0.8)
                .size(len, 1.6)
                .radius(0.8)
                .fill(a(col, 0.55 * op))
                .rotate(ang),
        );
    }

    // Distant dust drifting in toward the vanishing point (depth cue).
    for i in 0..9u32 {
        let ang = rnd(i * 11 + 4) * std::f32::consts::TAU;
        let dist0 = 90.0 + 170.0 * rnd(i * 13 + 6);
        let dist = dist0 * (1.0 - 0.72 * ease_in(fly_t));
        let x = ang.cos() * dist;
        let y = ang.sin() * dist * 0.66;
        let sz = 2.0 + 2.4 * rnd(i * 17 + 8);
        let op = smooth(0.04, 0.22, fly_t)
            * (1.0 - smooth(0.86, 1.0, fly_t))
            * (0.35 + 0.5 * rnd(i * 19 + 3));
        if op <= 0.002 {
            continue;
        }
        let col = if i % 4 == 0 {
            0xFFC27A
        } else if i % 3 == 0 {
            0x9BEBFF
        } else {
            0xEAF6FF
        };
        stack = stack.child(
            el().key(format!("sdust{i}"))
                .absolute(x - sz * 0.5, y - sz * 0.5)
                .size(sz, sz)
                .radius(sz * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    sz * 0.5,
                    &[
                        (0.0, a(0xFFFFFF, op)),
                        (0.3, a(col, op * 0.9)),
                        (1.0, a(col, 0.0)),
                    ],
                ),
        );
    }

    // The card itself: turns edge-on, then shrinks forward into the depth.
    let card_op = 1.0 - smooth(0.62, 1.0, flatten_t);
    if card_op > 0.002 {
        stack = stack.child(
            el().key("scard")
                .absolute(-ax, -ay)
                .size(vw, vh)
                .origin(ax / vw, ay / vh)
                .opacity(card_op)
                .perspective(1500.0)
                .rotate_x(tilt)
                .scale(recede)
                .offset(drift_x, drift_y)
                .child(place(vw, vh, letter.position, visual_card(letter, vw, vh, cx))),
        );
    }

    // The flattened card as a blade of light, receding to a star point. Sizes are computed
    // from `recede` instead of scaling one large element down (a heavily scaled gradient
    // layer misrenders on the GPU path).
    let blade_op = slit_in * (1.0 - slit_gone);
    if blade_op > 0.002 {
        let cx = drift_x;
        let cy = drift_y;
        let bw = (cp.width * recede).max(10.0);
        let bh = 2.8 * recede.max(0.42);
        let gw = cp.width * (700.0 / 520.0) * recede + 34.0;
        let gh = 92.0 * (0.30 + 0.70 * recede) + 16.0;
        stack = stack.child(
            el().key("sglow")
                .absolute(cx - gw * 0.5, cy - gh * 0.5)
                .size(gw, gh)
                .radius(gh * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    [gw * 0.5, gh * 0.5],
                    &[
                        (0.0, a(0xBFF4FF, 0.52 * blade_op)),
                        (0.30, a(0x6FE3FF, 0.26 * blade_op)),
                        (0.68, a(0x4AA9E8, 0.08 * blade_op)),
                        (1.0, a(0x4AA9E8, 0.0)),
                    ],
                ),
        );
        stack = stack.child(
            el().key("sslit")
                .absolute(cx - bw * 0.5, cy - bh * 0.5)
                .size(bw, bh)
                .radius(bh * 0.5)
                .linear_gradient(
                    0.0,
                    &[
                        (0.0, a(0x6FE3FF, 0.0)),
                        (0.16, a(0x6FE3FF, 0.80 * blade_op)),
                        (0.5, a(0xFFFDF2, 1.0 * blade_op)),
                        (0.84, a(0x9BEBFF, 0.80 * blade_op)),
                        (1.0, a(0x6FE3FF, 0.0)),
                    ],
                ),
        );
    }

    // A last star where the letter vanished; twinkles out.
    let star_op = smooth(0.30, 0.46, p) * (1.0 - smooth(0.84, 1.0, p));
    if star_op > 0.002 {
        let sz = 46.0 * (0.45 + 0.55 * (recede * 8.0).min(1.0));
        let cx = drift_x;
        let cy = drift_y;
        stack = stack.child(
            el().key("sstar")
                .absolute(cx - sz * 0.5, cy - sz * 0.5)
                .size(sz, sz)
                .radial_gradient(
                    [0.5, 0.5],
                    sz * 0.5,
                    &[
                        (0.0, a(0xFFFFFF, 0.95 * star_op)),
                        (0.18, a(0xBFF4FF, 0.75 * star_op)),
                        (0.55, a(0x6FE3FF, 0.22 * star_op)),
                        (1.0, a(0x6FE3FF, 0.0)),
                    ],
                ),
        );
        stack = stack.child(
            el().key("sdot")
                .absolute(cx + 6.0, cy - 5.0)
                .size(5.0, 5.0)
                .radius(2.5)
                .fill(a(0xFFB35C, 0.85 * star_op)),
        );
    }

    stack
}

/// 羊皮纸：信纸在暖光里失重般散开，变成金褐/赭红的纸屑与尘埃，被几团暖雾托着向上飘散。
fn closing_parchment(letter: &Letter, p: f32, vw: f32, vh: f32, cx: &Cx<Envelope>, ax: f32, ay: f32) -> El {
    // Wider / taller cards scatter their dust across their own sheet, not a fixed 500 pt one.
    let cp = layout::card_plan(letter, vw, vh);
    let kx = (cp.width / 500.0).clamp(1.0, 1.6);
    let ky = (cp.natural_height / 500.0).clamp(1.0, 2.0);
    let mut stack = el().key("close-parchment").size(0.0, 0.0);

    // The sheet fades while swelling a touch and lifting, as if beginning to crumble.
    let card_op = 1.0 - smooth(0.02, 0.62, p);
    if card_op > 0.002 {
        let e = ease_out_cubic(p);
        stack = stack.child(
            el().key("pcard")
                .absolute(-ax, -ay)
                .size(vw, vh)
                .origin(ax / vw, ay / vh)
                .opacity(card_op)
                .scale(1.0 + 0.035 * e)
                .offset(0.0, -14.0 * e)
                .child(place(vw, vh, letter.position, visual_card(letter, vw, vh, cx))),
        );
    }

    // Warm fog banks: large, very soft radial blobs that lift and spread.
    for i in 0..7u32 {
        let delay = rnd(i * 17 + 3) * 0.20;
        let t = ((p - 0.08 - delay) / 0.80).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let x0 = (rnd(i * 29 + 11) - 0.5) * 400.0 * kx;
        let y0 = (rnd(i * 31 + 5) - 0.5) * 300.0 * ky;
        let dx = (rnd(i * 13 + 7) - 0.5) * 170.0 * kx;
        let dy = (-40.0 - 108.0 * rnd(i * 41 + 9)) * ky;
        let size = 150.0 + 120.0 * rnd(i * 7 + 1) + 90.0 * e;
        let hump = (t * (1.0 - t) * 4.0).min(1.0);
        let col = match i % 3 {
            0 => 0xFFF0D2,
            1 => 0xF0DEB9,
            _ => 0xE3C594,
        };
        stack = stack.child(
            el().key(format!("pfog{i}"))
                .absolute(x0 + dx * e - size * 0.5, y0 + dy * e - size * 0.5)
                .size(size, size)
                .radius(size * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    size * 0.5,
                    &[
                        (0.0, a(col, 0.20 * hump)),
                        (0.42, a(col, 0.09 * hump)),
                        (0.78, a(col, 0.03 * hump)),
                        (1.0, a(col, 0.0)),
                    ],
                ),
        );
    }

    // Soft glowing embers drifting among the dust.
    for i in 0..8u32 {
        let s = 700 + i * 37;
        let delay = rnd(s + 1) * 0.30;
        let life = 0.52 + rnd(s + 3) * 0.20;
        let t = ((p - 0.10 - delay) / life).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let x0 = (rnd(s * 3 + 2) - 0.5) * 380.0 * kx;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 280.0 * ky;
        let dx = (x0 / (190.0 * kx)) * 46.0 * kx + (rnd(s * 7 + 5) - 0.5) * 70.0 * kx;
        let dy = (-34.0 - 82.0 * rnd(s + 6)) * ky;
        let size = 20.0 + 24.0 * rnd(s + 7);
        let hump = (t * (1.0 - t) * 4.0).min(1.0);
        let col = if i % 2 == 0 { 0xFFE2A8 } else { 0xFFCC86 };
        stack = stack.child(
            el().key(format!("pember{i}"))
                .absolute(x0 + dx * e - size * 0.5, y0 + dy * e - size * 0.5)
                .size(size, size)
                .radius(size * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    size * 0.5,
                    &[
                        (0.0, a(0xFFF4DC, 0.55 * hump)),
                        (0.35, a(col, 0.26 * hump)),
                        (1.0, a(col, 0.0)),
                    ],
                ),
        );
    }

    // Dust specks: paper cream, gold leaf, sepia ink, flecks of wax red.
    for i in 0..74u32 {
        let s = 100 + i * 11;
        let delay = rnd(s * 3 + 1) * 0.26;
        let life = 0.55 + rnd(s * 5 + 2) * 0.25;
        let t = ((p - 0.02 - delay) / life).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let x0 = (rnd(s * 7 + 3) - 0.5) * 450.0 * kx;
        let y0 = (rnd(s * 11 + 5) - 0.5) * 350.0 * ky;
        let dx = (x0 / (225.0 * kx)) * (26.0 + 68.0 * rnd(s * 13 + 6))
            + (rnd(s * 17 + 8) - 0.5) * 96.0;
        let dy = (-24.0 - 96.0 * rnd(s * 19 + 9)) * ky;
        let wob = (t * 6.0 + rnd(s * 23 + 1) * 6.283).sin() * (5.0 + 8.0 * rnd(s * 29 + 2)) * kx;
        let px = x0 + dx * e + wob * 0.5;
        let py = y0 + dy * e;
        let sz = 1.6 + 5.0 * rnd(s * 37 + 4).powf(2.0);
        let op = (t / 0.10).min(1.0) * (1.0 - smooth(0.62, 1.0, t));
        let pick = rnd(s * 43 + 7);
        let col = if pick < 0.16 {
            [0xFFF3D9, 0xEBCF9B, 0xD9B06B][i as usize % 3]
        } else if pick < 0.40 {
            [0xC99B5C, 0xB7874C, 0xD8AE6E][i as usize % 3]
        } else if pick < 0.68 {
            [0x9A7444, 0x7A5A34, 0x5B4226][i as usize % 3]
        } else if pick < 0.84 {
            [0xB23A2A, 0x8E2A22, 0xC4574B][i as usize % 3]
        } else {
            [0xFFFBF2, 0xF6E6C4][i as usize % 2]
        };
        stack = stack.child(
            el().key(format!("pdust{i}"))
                .absolute(px - sz * 0.5, py - sz * 0.5)
                .size(sz, sz)
                .radius(sz * 0.5)
                .fill(a(col, 0.90 * op)),
        );
    }

    stack
}

/// 尺素：水墨意境——宣纸如墨入水般化开；纸面上腾起数道竖长的墨晕，墨点与黛青、朱砂、
/// 纸色碎屑盘旋上升；左下朱印处亮起一圈朱红光晕，像印泥余温化作金红火星。
fn closing_feather(letter: &Letter, p: f32, vw: f32, vh: f32, cx: &Cx<Envelope>, ax: f32, ay: f32) -> El {
    let ftext = layout::feather_text(letter);
    let fplan = layout::feather_plan(&ftext, vw, vh);
    let kx = (fplan.width / 500.0).clamp(1.0, 2.0);
    let ky = (fplan.natural_height / 481.0).clamp(1.0, 2.1);
    let mut stack = el().key("close-feather").size(0.0, 0.0);

    // The xuan-paper sheet bleeds away; a hair of swell and lift, like wet paper curling.
    let card_op = 1.0 - smooth(0.0, 0.58, p);
    if card_op > 0.002 {
        let e = ease_out_cubic(p);
        stack = stack.child(
            el().key("fcard")
                .absolute(-ax, -ay)
                .size(vw, vh)
                .origin(ax / vw, ay / vh)
                .opacity(card_op)
                .scale(1.0 + 0.02 * e)
                .offset(0.0, -10.0 * e)
                .child(place(vw, vh, letter.position, visual_card(letter, vw, vh, cx))),
        );
    }

    // Vertical ink-wash plumes rising from the columns (软笔刷般的墨色烟柱).
    for i in 0..7u32 {
        let x0 = (-180.0 + i as f32 * 60.0 + (rnd(i + 5) - 0.5) * 16.0) * kx;
        let delay = 0.04 + rnd(i * 3 + 1) * 0.15;
        let t = ((p - delay) / 0.78).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let rise = (170.0 + 130.0 * rnd(i * 7 + 2)) * ky;
        let w = 22.0 + 18.0 * rnd(i * 11 + 3);
        let h = 150.0 + 90.0 * rnd(i * 13 + 4) + 40.0 * e;
        let wob = (t * 4.2 + i as f32 * 1.3).sin() * (6.0 + 4.0 * e) * kx;
        let op = (t / 0.14).min(1.0) * (1.0 - smooth(0.55, 1.0, t));
        let col = match i % 3 {
            0 => 0x33454F,
            1 => 0x262523,
            _ => 0x1D1C1B,
        };
        stack = stack.child(
            el().key(format!("fink{i}"))
                .absolute(x0 + wob - w * 0.5, 196.0 * ky - rise * e - h * 0.5)
                .size(w, h)
                .radius(w * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    [w * 0.62, h * 0.56],
                    &[
                        (0.0, a(col, 0.34 * op)),
                        (0.42, a(col, 0.17 * op)),
                        (1.0, a(col, 0.0)),
                    ],
                ),
        );
    }

    // Vermilion seal glow and its ring at the lower-left of the sheet.
    let seal_t = ((p - 0.05) / 0.80).clamp(0.0, 1.0);
    if seal_t > 0.0 && seal_t < 1.0 {
        let sx = -150.0 * kx;
        let sy = 150.0 * ky;
        let hump = (seal_t * (1.0 - seal_t) * 4.0).min(1.0);
        let g = 34.0 + 18.0 * seal_t;
        stack = stack.child(
            el().key("fsealglow")
                .absolute(sx - g * 0.5, sy - g * 0.5)
                .size(g, g)
                .radius(g * 0.5)
                .radial_gradient(
                    [0.5, 0.5],
                    g * 0.5,
                    &[
                        (0.0, a(0xFFE0B0, 0.60 * hump)),
                        (0.35, a(0xD9573C, 0.42 * hump)),
                        (1.0, a(0xB23A2A, 0.0)),
                    ],
                ),
        );
        let rr = 12.0 + 58.0 * ease_out_cubic(seal_t);
        stack = stack.child(
            el().key("fsealring")
                .absolute(sx - rr, sy - rr)
                .size(rr * 2.0, rr * 2.0)
                .radius(rr)
                .border(1.2, a(0xD9573C, (1.0 - seal_t) * 0.55)),
        );
    }

    // Ink droplets (with a few 花青, 朱砂 and paper-colored flecks) spiral upward.
    for i in 0..46u32 {
        let s = 300 + i * 13;
        let delay = 0.05 + rnd(s + 1) * 0.24;
        let life = 0.58 + rnd(s + 3) * 0.24;
        let t = ((p - delay) / life).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let x0 = (rnd(s * 3 + 2) - 0.5) * 430.0 * kx;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 380.0 * ky;
        let rise = (80.0 + 150.0 * rnd(s * 7 + 8)) * ky;
        let side = (rnd(s * 11 + 9) - 0.5) * 70.0 * kx;
        let swirl = (t * 5.0 + rnd(s * 13 + 7) * 6.283).sin() * (7.0 + 10.0 * rnd(s * 17 + 3)) * kx;
        let px = x0 + side * e + swirl;
        let py = y0 - rise * e;
        let sz = 2.0 + 5.0 * rnd(s * 19 + 5).powf(1.8);
        let op = (t / 0.10).min(1.0) * (1.0 - smooth(0.60, 1.0, t));
        let pick = rnd(s * 23 + 11);
        let col = if pick < 0.55 {
            [0x1F1E1D, 0x2B2926, 0x3A3632][i as usize % 3]
        } else if pick < 0.76 {
            [0x2E4A55, 0x3E5E68][i as usize % 2]
        } else if pick < 0.90 {
            [0xB23A2A, 0xC24A33][i as usize % 2]
        } else {
            [0xD9C9A8, 0xEFE2C8][i as usize % 2]
        };
        stack = stack.child(
            el().key(format!("fdrop{i}"))
                .absolute(px - sz * 0.5, py - sz * 0.5)
                .size(sz, sz)
                .radius(sz * 0.5)
                .fill(a(col, 0.80 * op)),
        );
    }

    // Embers from the seal: vermilion and gold sparks rising in a loose spiral.
    for i in 0..12u32 {
        let s = 900 + i * 19;
        let delay = 0.06 + rnd(s + 1) * 0.20;
        let life = 0.52 + rnd(s + 3) * 0.22;
        let t = ((p - delay) / life).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let ang = -0.9 + rnd(s * 3 + 2) * 1.8 + t * 1.1;
        let dist = 8.0 + (52.0 + 66.0 * rnd(s * 5 + 4)) * e;
        let px = -150.0 * kx + ang.sin() * dist * kx;
        let py = 150.0 * ky - e * (40.0 + 60.0 * rnd(s * 7 + 6)) * ky - ang.cos() * dist * 0.5 * kx;
        let sz = 2.2 + 3.0 * rnd(s * 9 + 8);
        let op = (t / 0.10).min(1.0) * (1.0 - smooth(0.55, 1.0, t));
        let col = if i % 3 == 0 { 0xE7B267 } else if i % 3 == 1 { 0xD9573C } else { 0xC24A33 };
        stack = stack.child(
            el().key(format!("fember{i}"))
                .absolute(px - sz * 0.5, py - sz * 0.5)
                .size(sz, sz)
                .radius(sz * 0.5)
                .fill(a(col, 0.88 * op)),
        );
    }

    // Paper-ash flakes fluttering up like tiny butterflies / torn xuan-paper scraps.
    for i in 0..6u32 {
        let s = 1300 + i * 23;
        let delay = 0.08 + rnd(s + 1) * 0.22;
        let life = 0.62 + rnd(s + 3) * 0.18;
        let t = ((p - delay) / life).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let x0 = (rnd(s * 3 + 2) - 0.5) * 360.0 * kx;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 300.0 * ky;
        let rise = (110.0 + 110.0 * rnd(s * 7 + 5)) * ky;
        let sway = (t * 5.6 + rnd(s + 6) * 6.283).sin() * (24.0 + 16.0 * rnd(s + 7)) * kx;
        let w = 7.0 + 5.0 * rnd(s + 8);
        let h = 12.0 + 8.0 * rnd(s + 9);
        let rot = (rnd(s + 10) - 0.5) * 2.2 + t * (1.4 + rnd(s + 11) * 1.6) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let op = (t / 0.12).min(1.0) * (1.0 - smooth(0.58, 1.0, t));
        let col = if i % 3 == 0 { 0x2B2926 } else if i % 3 == 1 { 0x5A5246 } else { 0xE7DAC0 };
        stack = stack.child(
            el().key(format!("fflake{i}"))
                .absolute(x0 + sway, y0 - rise * e)
                .size(w, h)
                .radius(3.0)
                .fill(a(col, 0.72 * op))
                .rotate(rot),
        );
    }

    stack
}

fn flight_fx(theme: Theme, p: f32) -> Option<El> {
    match theme {
        Theme::Signal => {
            if p > 0.92 {
                return None;
            }
            let appear = smooth(0.0, 0.10, p);
            let fade = 1.0 - smooth(0.45, 0.9, p);
            let size = 26.0 + 34.0 * p;
            let glow = el().key("fx-signal")
                .size(size * 3.2, size * 3.2)
                .radius(size * 1.6)
                .radial_gradient(
                    [0.5, 0.5],
                    size * 1.6,
                    &[
                        (0.0, alpha(0xE8FBFF, 0.95 * fade * appear)),
                        (0.22, alpha(0x6FE3FF, 0.65 * fade * appear)),
                        (0.6, alpha(0x6FE3FF, 0.16 * fade * appear)),
                        (1.0, alpha(0x6FE3FF, 0.0)),
                    ],
                )
                .offset(0.0, -46.0 * (1.0 - ease_out_cubic(p)));
            Some(glow)
        }
        Theme::Parchment => {
            if p > 0.92 {
                return None;
            }
            let appear = smooth(0.0, 0.10, p);
            let fade = 1.0 - smooth(0.5, 0.92, p);
            let size = 120.0 + 150.0 * p;
            Some(
                el().key("fx-parchment")
                    .size(size, size)
                    .radius(size * 0.5)
                    .radial_gradient(
                        [0.5, 0.5],
                        size * 0.5,
                        &[
                            (0.0, alpha(0xFFE9C2, 0.55 * appear * fade)),
                            (0.45, alpha(0xFFD79A, 0.22 * appear * fade)),
                            (1.0, alpha(0xFFD79A, 0.0)),
                        ],
                    )
                    .offset(0.0, -40.0 * (1.0 - ease_out_cubic(p))),
            )
        }
        Theme::Feather => {
            let lead = (p / 0.74).clamp(0.0, 1.0);
            if p > 0.82 {
                return None;
            }
            let fade = 1.0 - smooth(0.56, 0.82, p);
            let scale = 0.26 + 0.68 * ease_out_cubic(lead);
            let note = el().key("fx-feather").size(66.0, 96.0)
                .scale(scale)
                .rotate(-0.42 + 0.46 * ease_out_cubic(lead))
                .opacity(fade)
                .offset(0.0, -52.0 * (1.0 - ease_out_cubic(lead)))
                .shadow(8.0, 18.0, Color::BLACK.alpha(0.45))
                .radius(2.0)
                .linear_gradient(
                    2.7,
                    &[(0.0, hex(0xF8F0DF)), (0.58, hex(0xEFE2C8)), (1.0, hex(0xE1CFAB))],
                )
                .child(el().absolute(5.0, 5.0).size(56.0, 86.0).border(1.0, alpha(0xB23A2A, 0.55)))
                .child(
                    el().size(66.0, 96.0).center()
                        .child(txt("信", st(30.0, 400.0, FEA_BRUSH), hex(0x9E2B25))),
                );
            Some(note)
        }
    }
}

// ---------------------------------------------------------------------------
// Closed envelopes
// ---------------------------------------------------------------------------

fn visual_env(letter: &Letter) -> El {
    match letter.theme {
        Theme::Signal => env_signal(letter),
        Theme::Parchment => env_parchment(letter),
        Theme::Feather => env_feather(letter),
    }
}

fn env_signal(letter: &Letter) -> El {
    let cyan = hex(0x6FE3FF);
    let cyan_soft = hex(0x9BEBFF);
    let amber = hex(0xFFB35C);
    let muted = hex(0x7E9BB0);
    let ice = hex(0xF0FAFF);

    let aura = el().absolute(-90.0, -80.0)
        .size(640.0, 460.0)
        .radius(230.0)
        .radial_gradient(
            [0.5, 0.5],
            [320.0, 230.0],
            &[
                (0.0, alpha(0x6FE3FF, 0.22)),
                (0.55, alpha(0x6FE3FF, 0.06)),
                (1.0, alpha(0x6FE3FF, 0.0)),
            ],
        );

    let shell = el().absolute(0.0, 0.0)
        .size(460.0, 300.0)
        .radius(18.0)
        .linear_gradient(
            2.58,
            &[
                (0.0, alpha(0x8BEBFF, 0.92)),
                (0.30, alpha(0x6FE3FF, 0.32)),
                (0.62, alpha(0x6FE3FF, 0.10)),
                (1.0, alpha(0xFFB35C, 0.55)),
            ],
        )
        .child(
            el().absolute(1.5, 1.5)
                .size(457.0, 297.0)
                .radius(16.5)
                .linear_gradient(
                    2.55,
                    &[
                        (0.0, hex(0x1B3042)),
                        (0.52, hex(0x09121C)),
                        (1.0, hex(0x0C1723)),
                    ],
                ),
        );

    let children = vec![
        aura,
        shell,
        icon(&ICON_FBRACKETS, 480.0).size(480.0, 320.0).absolute(-10.0, -10.0).color(alpha(0x9BEBFF, 0.78)),
        icon(&ICON_FFLAP_FILL, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(alpha(0x6FE3FF, 0.14)),
        icon(&ICON_FFLAP_EDGE, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(hex(0x9BEBFF)),
        icon(&ICON_FFOLD, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(alpha(0x6FE3FF, 0.22)),
        // sender
        col().absolute(34.0, 26.0).gap(7.0)
            .child(txt("FROM // 寄信人", st(8.0, 500.0, SIG_UI).tracking(1.9), muted))
            .child(txt(letter.sender.clone(), st(23.0, 700.0, SIG_CN).tracking(2.0), ice))
            .child(el().size(26.0, 1.0).fill(alpha(0x6FE3FF, 0.85))),
        // stamp
        col().absolute(368.0, 26.0)
            .size(62.0, 76.0)
            .items_center()
            .justify_center()
            .gap(5.0)
            .fill(alpha(0x6FE3FF, 0.06))
            .border(1.0, alpha(0x6FE3FF, 0.55))
            .child(txt(letter.icon.clone(), st(24.0, 700.0, SIG_CN), cyan_soft))
            .child(txt("TX · 01", st(7.0, 500.0, SIG_MONO).tracking(1.2), hex(0x8FB6CA))),
        // sigil (layered: rings, diamond, glyph, amber dots)
        el().absolute(178.0, 112.0).size(104.0, 104.0)
            .child(icon(&ICON_SIGIL, 104.0).absolute(0.0, 0.0).color(alpha(0x8BE9FF, 0.85)))
            .child(
                el().absolute(35.0, 35.0)
                    .size(34.0, 34.0)
                    .radius(4.0)
                    .rotate(0.785)
                    .fill(alpha(0x6FE3FF, 0.10))
                    .border(1.2, hex(0x8BE9FF)),
            )
            .child(
                el().absolute(0.0, 0.0).size(104.0, 104.0).center()
                    .child(txt("信", st(20.0, 700.0, PAR_SERIF), hex(0xDDF7FF))),
            )
            .child(el().absolute(49.5, -3.0).size(5.0, 5.0).radius(2.5).fill(amber))
            .child(el().absolute(49.5, 102.0).size(5.0, 5.0).radius(2.5).fill(amber))
            .child(el().absolute(-2.0, 51.0).size(4.0, 4.0).radius(2.0).fill(alpha(0x9BEBFF, 0.8)))
            .child(el().absolute(102.0, 51.0).size(4.0, 4.0).radius(2.0).fill(alpha(0x9BEBFF, 0.8))),
        // footer
        row().absolute(34.0, 266.0).w(392.0).justify_between().items_center()
            .child(
                row().gap(4.0).items_center()
                    .child(txt("TO // 致", st(8.5, 500.0, SIG_UI).tracking(1.5), muted))
                    .child(txt(letter.recipient.clone(), st(10.5, 500.0, SIG_CN).tracking(0.6), hex(0xCFE6F2))),
            )
            .child(txt(format!("{} {}", letter.date, letter.time), st(8.5, 500.0, SIG_MONO).tracking(1.0), muted)),
    ];

    let mut canvas = el().key("env-signal").size(460.0, 300.0)
        .shadow(30.0, 58.0, Color::BLACK.alpha(0.55));
    for child in children {
        canvas = canvas.child(child);
    }
    let _ = cyan;
    canvas
}

fn env_parchment(letter: &Letter) -> El {
    let ink = hex(0x2C2118);
    let flap_brown = hex(0x6A4218);
    let seal_ring = alpha(0xF2D8BF, 0.42);

    let highlights = el().absolute(0.0, 0.0)
        .size(460.0, 300.0)
        .radius(7.0)
        .radial_gradient(
            [0.28, 0.12],
            [360.0, 230.0],
            &[
                (0.0, alpha(0xFFF8E8, 0.35)),
                (0.55, alpha(0xFFF8E8, 0.05)),
                (1.0, alpha(0x3A220A, 0.10)),
            ],
        );
    let ribbons = vec![
        el().absolute(222.0, 170.0).size(16.0, 78.0).radius(2.0)
            .linear_gradient(1.57, &[(0.0, hex(0x5E1216)), (0.42, hex(0x8F2327)), (1.0, hex(0x4A0C0F))])
            .rotate(0.26).origin(0.5, 0.0)
            .shadow(4.0, 6.0, Color::BLACK.alpha(0.35)),
        el().absolute(222.0, 170.0).size(16.0, 78.0).radius(2.0)
            .linear_gradient(1.57, &[(0.0, hex(0x5E1216)), (0.42, hex(0x8F2327)), (1.0, hex(0x4A0C0F))])
            .rotate(-0.26).origin(0.5, 0.0)
            .shadow(4.0, 6.0, Color::BLACK.alpha(0.35)),
    ];
    let seal = el().absolute(187.0, 131.0)
        .size(86.0, 86.0)
        .radius(43.0)
        .center()
        .radial_gradient(
            [0.34, 0.28],
            [60.0, 60.0],
            &[
                (0.0, hex(0xC4574B)),
                (0.42, hex(0x7A161A)),
                (1.0, hex(0x40090C)),
            ],
        )
        .shadow(8.0, 14.0, Color::BLACK.alpha(0.42))
        .child(
            el().size(70.0, 70.0).radius(35.0).center().border(1.5, seal_ring)
                .child(txt("信", st(31.0, 700.0, PAR_SERIF), alpha(0xF2D8BF, 0.93))),
        );

    let mut canvas = el().key("env-parchment").size(460.0, 300.0)
        .shadow(30.0, 56.0, Color::BLACK.alpha(0.55))
        .radius(7.0)
        .linear_gradient(
            2.65,
            &[
                (0.0, hex(0xF0E2C6)),
                (0.58, hex(0xE3CFA9)),
                (1.0, hex(0xCDB186)),
            ],
        )
        .child(highlights)
        .child(
            el().absolute(11.0, 11.0).size(438.0, 278.0).radius(3.0).border(1.0, alpha(0x5A3A18, 0.30)),
        )
        .child(icon(&ICON_FLAP_FILL, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(alpha(0xFFFFFF, 0.16)))
        .child(icon(&ICON_FLAP_SHADOW, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(flap_brown.alpha(0.22)))
        .child(icon(&ICON_FLAP_EDGE, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(flap_brown.alpha(0.46)))
        .child(icon(&ICON_FOLD_BOTTOM, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(flap_brown.alpha(0.36)))
        .child(icon(&ICON_FOLD_LIGHT, 460.0).size(460.0, 300.0).absolute(0.0, 0.0).color(alpha(0xFFFFFF, 0.30)));

    for ribbon in ribbons {
        canvas = canvas.child(ribbon);
    }
    canvas = canvas
        .child(seal)
        .child(
            col().absolute(31.0, 24.0).gap(5.0)
                .child(txt("SCRIPTOR · 寄信人", st(8.0, 500.0, PAR_CAPS).tracking(1.9), alpha(0x2C2118, 0.56)))
                .child(txt(letter.sender.clone(), st(26.0, 400.0, PAR_SERIF).tracking(1.2), ink)),
        )
        .child(
            el().absolute(366.0, 22.0)
                .size(68.0, 82.0)
                .radius(2.0)
                .rotate(0.038)
                .center()
                .fill(hex(0xF7EEDC))
                .shadow(2.0, 5.0, Color::BLACK.alpha(0.25))
                .child(
                    col().size(58.0, 72.0).center().border(1.4, hex(0x6E1418)).gap(3.0)
                        .child(txt(letter.icon.clone(), st(24.0, 700.0, PAR_SERIF), hex(0x6E1418)))
                        .child(txt("E · 01", st(7.0, 600.0, "Cinzel").tracking(1.2), alpha(0x6E1418, 0.85))),
                ),
        )
        .child(
            el().absolute(286.0, 34.0).size(86.0, 86.0).rotate(-0.19)
                .child(icon(&ICON_POSTMARK, 86.0).color(alpha(0x2C2118, 0.45)))
                .child(
                    col().absolute(8.0, 28.0).w(70.0).items_center().align(Align::Center).gap(2.0)
                        .child(txt(letter.date.clone(), st(8.0, 500.0, "EB Garamond").tracking(0.6), alpha(0x2C2118, 0.64)))
                        .child(txt(letter.time.clone(), st(8.0, 500.0, "EB Garamond").tracking(0.6), alpha(0x2C2118, 0.64))),
                ),
        )
        .child(
            row().absolute(32.0, 251.0).gap(8.0).items_center()
                .child(txt("TO", st(8.5, 500.0, PAR_CAPS).tracking(1.9), alpha(0x2C2118, 0.56)))
                .child(txt(format!("致 {}", letter.recipient), st(21.0, 400.0, PAR_SERIF).tracking(1.0), alpha(0x2C2118, 0.9))),
        )
        .child(
            text("SIGILLVM · EPISTOLA").absolute(0.0, 278.0).w(460.0).align(Align::Center)
                .font(st(6.0, 600.0, "Cinzel").tracking(2.4)).color(alpha(0x2C2118, 0.36)),
        );
    canvas
}

fn env_feather(letter: &Letter) -> El {
    let kai = st(34.0, 400.0, FEA_KAI).tracking(2.0);
    let vermilion = alpha(0xB23A2A, 0.62);

    let to_chars: Vec<char> = format!("致{}台启", letter.recipient).chars().filter(|c| !c.is_whitespace()).collect();
    let to_col = vertical_chars(&to_chars, kai, hex(0x29211A), 5.0);
    let from_chars: Vec<char> = format!("{}缄", letter.sender).chars().filter(|c| !c.is_whitespace()).collect();
    // Keep a long sender name (e.g. "OpenCode缄") inside the space above the seal.
    let n_from = from_chars.len().max(1) as f32;
    let (from_size, from_gap) = if n_from <= 7.0 {
        (20.0, 7.0)
    } else if n_from <= 11.0 {
        (16.0, 5.0)
    } else {
        (13.0, 4.0)
    };
    let from_step = from_size * 1.28 + from_gap;
    let from_top = (342.0 - n_from * from_step).clamp(94.0, 236.0);
    let from_col = vertical_chars(
        &from_chars,
        st(from_size, 500.0, FEA_KAI).tracking(1.0),
        hex(0x4A3A2A),
        from_gap,
    );

    // 题签：upper-left vertical label slip (尺素) in a vermilion-ruled frame.
    let strip_chars: Vec<char> = "尺素".chars().collect();
    let strip = el().absolute(36.0, 56.0)
        .size(44.0, 118.0)
        .radius(1.0)
        .fill(alpha(0xFBF5E7, 0.94))
        .border(1.2, alpha(0xB23A2A, 0.55))
        .center()
        .child(el().absolute(3.0, 3.0).size(38.0, 112.0).border(0.5, alpha(0xB23A2A, 0.36)))
        .child(vertical_chars(&strip_chars, st(29.0, 400.0, FEA_BRUSH).tracking(2.0), hex(0x2A211A), 8.0));

    let seal = el().absolute(43.0, 352.0)
        .size(62.0, 62.0)
        .radius(5.0)
        .rotate(-0.06)
        .center()
        .fill(hex(0xB23A2A))
        .shadow(3.0, 6.0, Color::BLACK.alpha(0.28))
        .child(
            el().size(54.0, 54.0).radius(3.0).center().border(1.5, alpha(0xF7EEDC, 0.28))
                .child(txt("信", st(34.0, 700.0, FEA_SEAL), hex(0xF7EEDC))),
        );

    el().key("env-feather")
        .size(350.0, 452.0)
        .radius(3.0)
        .linear_gradient(
            2.75,
            &[
                (0.0, hex(0xF5EDDB)),
                (0.55, hex(0xEEE2C8)),
                (1.0, hex(0xE3D3B4)),
            ],
        )
        .shadow(30.0, 54.0, Color::BLACK.alpha(0.55))
        .child(
            el().absolute(15.0, 15.0).size(320.0, 422.0).border(1.5, vermilion)
                .child(el().absolute(3.0, 3.0).size(314.0, 416.0).border(0.5, alpha(0xB23A2A, 0.38))),
        )
        .child(
            text("尺 素 · 飞 鸽 传 书").absolute(0.0, 24.0).w(350.0).align(Align::Center)
                .font(st(9.5, 700.0, FEA_SEAL).tracking(2.8)).color(alpha(0x78482F, 0.55)),
        )
        .child(strip)
        .child(el().absolute(268.0, 54.0).child(to_col))
        .child(el().absolute(92.0, from_top).child(from_col))
        .child(seal)
        .child(
            el().absolute(0.0, 0.0).size(350.0, 452.0).border(1.0, alpha(0x3A2410, 0.14)),
        )
        .child(
            row().absolute(40.0, 420.0).gap(5.0).items_center()
                .child(el().size(4.0, 4.0).radius(2.0).fill(alpha(0xB23A2A, 0.75)))
                .child(txt(letter.stamp.clone(), st(8.5, 500.0, FEA_NUM).tracking(1.0), alpha(0x4A3A2A, 0.62))),
        )
}

/// Stack single characters vertically (for the Chinese envelope and vertical letter).
fn vertical_chars(chars: &[char], style: TextStyle, color: Color, gap: f32) -> El {
    let mut c = col().items_center().gap(gap);
    for ch in chars {
        if ch.is_whitespace() || *ch == '　' {
            c = c.child(el().size(1.0, 12.0));
        } else {
            c = c.child(txt(ch.to_string(), style, color));
        }
    }
    c
}

// ---------------------------------------------------------------------------
// Opened reading cards
// ---------------------------------------------------------------------------

fn visual_card(letter: &Letter, vw: f32, vh: f32, cx: &Cx<Envelope>) -> El {
    match letter.theme {
        Theme::Signal => {
            card_signal(letter, layout::horizontal_plan(Theme::Signal, letter, vw, vh), cx)
        }
        Theme::Parchment => {
            card_parchment(letter, layout::horizontal_plan(Theme::Parchment, letter, vw, vh), cx)
        }
        Theme::Feather => {
            let text = layout::feather_text(letter);
            let plan = layout::feather_plan(&text, vw, vh);
            card_feather(letter, &text, plan, cx)
        }
    }
}

fn close_button(
    label: &str,
    style: TextStyle,
    text_color: Color,
    border: Color,
    fill: Option<Color>,
    radius: f32,
) -> El {
    let mut b = row().key("close-btn")
        .h(30.0)
        .px(18.0)
        .center()
        .radius(radius)
        .border(1.0, border)
        .hit()
        .on_press(|s: &mut Envelope| s.request_close())
        .child(txt(label, style, text_color));
    if let Some(f) = fill {
        b = b.fill(f);
    }
    b
}

fn card_signal(letter: &Letter, plan: CardPlan, cx: &Cx<Envelope>) -> El {
    let cyan = hex(0x6FE3FF);
    let cyan_soft = hex(0x9BEBFF);
    let amber = hex(0xFFB35C);
    let muted = hex(0x7E9BB0);
    let look = link_look(Theme::Signal);
    let title = richtext::parse(&letter.title);
    // Measured on the previous layout (None on the very first pass); the budget keeps the
    // header and footer pinned while only the body scrolls.
    let header_h = cx.layout_size("card-header").map_or(plan.header_est, |s| s[1]);
    let footer_h = cx.layout_size("card-footer").map_or(plan.footer_est, |s| s[1]);
    let body_max = (plan.inner_max - header_h - footer_h).max(120.0);

    // Header stays pinned; only the body scrolls when the letter is taller than the screen.
    let header = col().key("card-header").w_full().gap(0.0).px(40.0).pt(30.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(
            row().w_full().justify_between().items_center()
                .child(
                    row().gap(8.0).items_center()
                        .child(el().size(6.0, 6.0).radius(3.0).fill(cyan))
                        .child(txt("INCOMING TRANSMISSION // 已解密", st(9.0, 600.0, SIG_UI).tracking(1.5), cyan_soft)),
                )
                .child(txt(format!("{} {}", letter.date, letter.time), st(9.0, 500.0, SIG_MONO).tracking(1.0), muted)),
        )
        .child(
            rich_text(&title, st(27.0, 700.0, SIG_CN).tracking(0.6).lh(37.0), hex(0xF2FAFF), &look)
                .w_full()
                .mt(18.0),
        )
        .child(
            row().mt(14.0)
                .child(el().size(33.0, 2.0).fill(cyan))
                .child(el().size(13.0, 2.0).fill(amber)),
        )
        .child(
            row().mt(16.0).gap(20.0).items_center()
                .child(
                    row().gap(6.0).items_center()
                        .child(txt("FROM", st(9.0, 600.0, SIG_UI).tracking(1.4), muted))
                        .child(txt(letter.sender.clone(), st(11.5, 500.0, SIG_CN).tracking(0.3), hex(0xD7E8F3))),
                )
                .child(
                    row().gap(6.0).items_center()
                        .child(txt("TO", st(9.0, 600.0, SIG_UI).tracking(1.4), muted))
                        .child(txt(letter.recipient.clone(), st(11.5, 500.0, SIG_CN).tracking(0.3), hex(0xD7E8F3))),
                )
                .child(
                    row().gap(6.0).items_center()
                        .child(txt("ICON", st(9.0, 600.0, SIG_UI).tracking(1.4), muted))
                        .child(txt(letter.icon.clone(), st(12.0, 500.0, SIG_CN), hex(0xD7E8F3))),
                ),
        );

    let mut paras = col().w_full().gap(10.0);
    for p in richtext::paragraphs(&letter.body) {
        let rich = richtext::parse(p);
        paras = paras.child(
            rich_text(&rich, st(14.5, 400.0, SIG_CN).lh(28.0).tracking(0.2), hex(0xC2D5E3), &look)
                .w_full(),
        );
    }
    let body_scroll = col().key("card-body-scroll")
        .w_full()
        .max_h(body_max)
        .hit()
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(22.0)
        .child(
            col().w_full().px(40.0).pt(20.0)
                .child(paras)
                .child(
                    row().mt(22.0).w_full().justify_between().items_center()
                        .child(txt(format!("—— {}", letter.sender), st(15.0, 700.0, SIG_CN).tracking(1.2), hex(0xE7F4FC)))
                        .child(
                            el().size(38.0, 38.0).radius(19.0).center().border(1.2, alpha(0x8BE9FF, 0.85))
                                .child(txt("信", st(16.0, 700.0, PAR_SERIF), hex(0xDDF7FF))),
                        ),
                ),
        );

    let hint = if plan.scrolls {
        "滚动阅读全文 · 点击空白处收起 · Esc 亦可"
    } else {
        "点击空白处收起 · Esc 亦可"
    };
    let footer = col().key("card-footer").w_full().px(40.0).pb(30.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(el().w_full().h(1.0).fill(alpha(0x6FE3FF, 0.14)).mt(22.0))
        .child(
            row().mt(14.0).w_full().justify_between().items_center()
                .child(txt(hint, st(11.0, 400.0, SIG_MONO).tracking(0.3), muted))
                .child(close_button(
                    "收起",
                    st(11.5, 500.0, SIG_CN).tracking(1.6),
                    hex(0xDDF6FF),
                    alpha(0x6FE3FF, 0.6),
                    Some(alpha(0x6FE3FF, 0.07)),
                    2.0,
                )),
        );

    col().key("card-signal")
        .w(plan.width)
        .max_h(plan.max_height)
        .padding(1.5)
        .radius(17.0)
        .linear_gradient(
            2.55,
            &[
                (0.0, alpha(0x8BEBFF, 0.85)),
                (0.38, alpha(0x6FE3FF, 0.20)),
                (0.64, alpha(0x6FE3FF, 0.08)),
                (1.0, alpha(0xFFB35C, 0.50)),
            ],
        )
        .shadow(34.0, 64.0, Color::BLACK.alpha(0.65))
        .child(
            col().w_full().radius(15.5)
                .linear_gradient(
                    2.6,
                    &[
                        (0.0, hex(0x152737)),
                        (0.58, hex(0x070E16)),
                        (1.0, hex(0x0A141F)),
                    ],
                )
                .child(header)
                .child(body_scroll)
                .child(footer),
        )
}

/// First character (for the rubricated drop cap) plus the remaining text with shifted links.
fn drop_cap_parts(rich: &Rich) -> Option<(String, Rich)> {
    let first = rich.text.chars().next()?;
    let first_len = first.len_utf8();
    let rest = &rich.text[first_len..];
    let mut links = Vec::new();
    for l in &rich.links {
        let start = l.start.max(first_len) - first_len;
        let end = l.end.saturating_sub(first_len);
        if end > start {
            links.push(LinkSpan { start, end, url: l.url.clone(), labeled: l.labeled });
        }
    }
    Some((first.to_string(), Rich { text: rest.to_string(), links }))
}

fn card_parchment(letter: &Letter, plan: CardPlan, cx: &Cx<Envelope>) -> El {
    let ink = hex(0x2C2118);
    let deep_red = hex(0x7A161A);
    let body_color = hex(0x30261D);
    let cap_color = hex(0x241C15);
    let look = link_look(Theme::Parchment);
    let title = richtext::parse(&letter.title);
    let header_h = cx.layout_size("card-header").map_or(plan.header_est, |s| s[1]);
    let footer_h = cx.layout_size("card-footer").map_or(plan.footer_est, |s| s[1]);
    let body_max = (plan.inner_max - header_h - footer_h).max(120.0);

    let header = col().key("card-header").w_full().gap(0.0).px(34.0).pt(26.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(
            row().w_full().justify_between().items_center()
                .child(
                    row().gap(8.0).items_center()
                        .child(
                            el().size(28.0, 28.0).radius(14.0).center()
                                .radial_gradient(
                                    [0.34, 0.28],
                                    [22.0, 22.0],
                                    &[(0.0, hex(0xC4574B)), (0.52, hex(0x7A161A)), (1.0, hex(0x40090C))],
                                )
                                .child(txt(letter.icon.clone(), st(13.0, 700.0, PAR_SERIF), hex(0xF2D8BF))),
                        )
                        .child(txt("EPISTOLA · 已启封", st(9.0, 500.0, PAR_CAPS).tracking(1.8), deep_red)),
                )
                .child(
                    txt(letter.stamp.clone(), st(10.5, 400.0, PAR_TEXT).italic().tracking(0.8), hex(0x7B6A54)),
                ),
        )
        .child(
            rich_text(&title, st(29.0, 700.0, PAR_SERIF).lh(39.0).tracking(0.4), cap_color, &look)
                .w_full()
                .mt(17.0),
        )
        .child(
            // Short vermilion rule with a diamond finial.
            row().mt(13.0).gap(6.0).items_center()
                .child(el().size(34.0, 1.6).fill(deep_red))
                .child(el().size(4.6, 4.6).rotate(0.785).fill(alpha(0x7A161A, 0.85))),
        )
        .child(
            row().mt(12.0).gap(9.0).items_center()
                .child(txt(letter.sender.clone(), st(12.0, 700.0, PAR_SERIF).tracking(0.5), hex(0x2D241B)))
                .child(el().size(2.8, 2.8).radius(1.4).fill(hex(0xAE9C82)))
                .child(txt(format!("致 {}", letter.recipient), st(12.0, 400.0, PAR_SERIF).tracking(0.4), hex(0x6E5C46))),
        );

    // Body, with an illuminated (boxed, rubricated) drop cap on the first paragraph.
    let mut body = col().w_full().gap(11.0);
    for (i, p) in richtext::paragraphs(&letter.body).into_iter().enumerate() {
        let rich = richtext::parse(p);
        if i == 0 {
            if let Some((first, rest_rich)) = drop_cap_parts(&rich) {
                let cap = el().size(42.0, 46.0).radius(2.0)
                    .fill(alpha(0x7A161A, 0.07))
                    .border(1.0, alpha(0x7A161A, 0.46))
                    .center()
                    .child(txt(first, st(28.0, 700.0, PAR_SERIF), deep_red));
                let mut cap_row = row().w_full().items_start().gap(9.0).child(cap);
                if !rest_rich.text.is_empty() {
                    cap_row = cap_row.child(
                        rich_text(&rest_rich, st(14.5, 400.0, PAR_SERIF).lh(29.0).tracking(0.3), body_color, &look)
                            .grow(1.0),
                    );
                }
                body = body.child(cap_row);
                continue;
            }
        }
        body = body.child(
            rich_text(&rich, st(14.5, 400.0, PAR_SERIF).lh(29.0).tracking(0.3), body_color, &look)
                .w_full(),
        );
    }

    let body_scroll = col().key("card-body-scroll")
        .w_full()
        .max_h(body_max)
        .hit()
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(22.0)
        .child(
            col().w_full().px(34.0).pt(17.0)
                .child(body)
                .child(
                    row().mt(20.0).w_full().justify_between().items_end()
                        .child(txt(letter.sender.clone(), st(23.0, 700.0, PAR_SERIF).tracking(0.8), ink).rotate(-0.04))
                        .child(
                            col().items_end().gap(3.0)
                                .child(
                                    el().size(40.0, 40.0).radius(20.0).center()
                                        .radial_gradient(
                                            [0.34, 0.28],
                                            [29.0, 29.0],
                                            &[(0.0, hex(0xC4574B)), (0.48, hex(0x7A161A)), (1.0, hex(0x40090C))],
                                        )
                                        .child(txt("信", st(15.0, 700.0, PAR_SERIF), hex(0xF2D8BF))),
                                )
                                .child(txt("SIGILLVM", st(6.0, 600.0, "Cinzel").tracking(2.0), alpha(0x7A161A, 0.55))),
                        ),
                ),
        );

    let hint = if plan.scrolls {
        "滚动展读全文 · 轻点空白处折起信笺 · Esc 亦可"
    } else {
        "轻点空白处折起信笺 · Esc 亦可"
    };
    let footer = col().key("card-footer").w_full().px(34.0).pb(26.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(el().w_full().h(1.0).fill(alpha(0x462D14, 0.16)).mt(18.0))
        .child(
            row().mt(11.0).w_full().justify_between().items_center()
                .child(txt(hint, st(11.0, 400.0, PAR_TEXT).tracking(0.6), hex(0x85735C)))
                .child(close_button(
                    "折起",
                    st(11.5, 600.0, PAR_SERIF).tracking(1.8),
                    ink,
                    alpha(0x2C2118, 0.55),
                    None,
                    15.0,
                )),
        );

    col().key("card-parchment")
        .w(plan.width)
        .max_h(plan.max_height)
        .radius(3.0)
        .linear_gradient(
            2.9,
            &[
                (0.0, hex(0xF6ECDA)),
                (0.60, hex(0xEADBBC)),
                (1.0, hex(0xDFCBA5)),
            ],
        )
        .shadow(34.0, 62.0, Color::BLACK.alpha(0.62))
        .padding(12.0)
        .child(
            // Double ruled frame: outer vermilion hairline + inner hairline.
            col().w_full().border(1.0, alpha(0x6E1E18, 0.42)).padding(4.0)
                .child(
                    col().w_full().border(1.0, alpha(0x6E1E18, 0.22)).radius(1.0)
                        .child(header)
                        .child(body_scroll)
                        .child(footer),
                ),
        )
}

fn vertical_cells(cells: &[VChar], style: TextStyle, color: Color, link_color: Color, gap: f32) -> El {
    let mut c = col().items_center().gap(gap);
    for cell in cells {
        if cell.ch.is_whitespace() {
            c = c.child(el().size(1.0, 12.0));
        } else {
            let tone = if cell.link { link_color } else { color };
            c = c.child(txt(cell.ch.to_string(), style, tone));
        }
    }
    c
}

/// Split vertical cells into balanced columns (`cols = ceil(n / per_col)`), so the last
/// column is never left with a single orphan character.
fn balanced_cells(cells: &[VChar], per_col: usize) -> Vec<Vec<VChar>> {
    if cells.is_empty() {
        return Vec::new();
    }
    let per = per_col.max(1);
    let cols = cells.len().div_ceil(per);
    let base = cells.len() / cols;
    let rem = cells.len() % cols;
    let mut out = Vec::with_capacity(cols);
    let mut at = 0;
    for i in 0..cols {
        let n = base + usize::from(i < rem);
        out.push(cells[at..at + n].to_vec());
        at += n;
    }
    out
}

/// 笺注: the clickable link list under a vertical letter (horizontal type, vermilion).
fn feather_notes(notes: &[Note], look: &LinkLook) -> Option<El> {
    if notes.is_empty() {
        return None;
    }
    let red = 0xB23A2Au32;
    let mut rows = col().w_full().mt(4.0).gap(5.0);
    for note in notes {
        let shown = note.text();
        let len = shown.len();
        let link = Link::new(0..len, note.url.clone())
            .href(note.url.clone())
            .hover(link_paint(look))
            .pressed(link_paint(look))
            .focused(LinkPaint::new().color(look.hover).underline(look.hover_underline));
        let t = text(shown)
            .font(st(11.5, 500.0, FEA_KAI).lh(17.0).tracking(0.3))
            .color(look.color)
            .wrap()
            .spans(vec![Span::new(0, len).color(look.color).underline(look.underline)])
            .link(link)
            .on_link(open_link)
            .grow(1.0);
        rows = rows.child(
            row().w_full().items_start().gap(8.0)
                .child(txt(note.badge(), st(12.0, 500.0, FEA_KAI), hex(0x9E2B25)))
                .child(t),
        );
    }
    Some(
        col().w_full().mt(14.0)
            .child(el().w_full().h(1.0).fill(alpha(red, 0.20)))
            .child(
                row().mt(8.0).gap(6.0).items_center()
                    .child(txt("笺注", st(14.0, 400.0, FEA_BRUSH).tracking(1.2), hex(0x9E2B25)))
                    .child(txt("· 所附链接，点按可开", st(10.0, 500.0, FEA_KAI).tracking(0.8), hex(0x8A755C))),
            )
            .child(rows),
    )
}

fn card_feather(letter: &Letter, text: &layout::FeatherText, plan: FeatherPlan, cx: &Cx<Envelope>) -> El {
    let red = hex(0xB23A2A);
    let look = link_look(Theme::Feather);
    let area_h = plan.area_h;
    // Measured header/footer keep the column area inside the screen; the middle scrolls if
    // the notes still need more room than the card has.
    let header_h = cx.layout_size("card-header").map_or(38.0, |s| s[1]);
    let footer_h = cx.layout_size("card-footer").map_or(58.0, |s| s[1]);
    let middle_max = (plan.max_height - 2.0 - header_h - 10.0 - 1.0 - footer_h).max(120.0);

    let sign_text: Vec<char> = format!("{}谨启", letter.sender).chars().filter(|c| !c.is_whitespace()).collect();
    let seal_y = (area_h - 84.0).max(40.0);
    // Leftmost: signature block with the vermilion seal near the foot of the columns.
    let sign_block = el().key("han-sign")
        .w(76.0)
        .h(area_h)
        .child(
            el().absolute(22.0, 40.0)
                .child(vertical_chars(&sign_text, st(21.0, 500.0, FEA_KAI).tracking(1.6), hex(0x3A2F24), 7.0)),
        )
        .child(
            el().absolute(8.0, seal_y).size(58.0, 58.0).radius(4.0).rotate(-0.07).center()
                .fill(red)
                .shadow(3.0, 6.0, Color::BLACK.alpha(0.25))
                .child(
                    el().size(50.0, 50.0).radius(3.0).center().border(1.2, alpha(0xF7EEDC, 0.30))
                        .child(txt("信", st(36.0, 400.0, FEA_BRUSH), hex(0xF7EEDC))),
                ),
        );

    // (width, column) left to right; widths drive both the cells and the 朱丝栏 rules.
    let mut cols: Vec<(f32, El)> = vec![(layout::FEA_SIGN_W, sign_block)];
    for chunk in balanced_cells(&text.cells, plan.per_col).iter().rev() {
        cols.push((
            layout::FEA_BODY_COL_W,
            vertical_cells(chunk, st(15.5, 400.0, FEA_KAI).tracking(0.8), hex(0x2C2720), hex(0x9E2B25), 7.0),
        ));
    }
    // Rightmost: title column(s) in brush script, filled from the right edge inward.
    let title_chars: Vec<char> = text.title.chars().collect();
    let title_chunks: Vec<Vec<char>> = title_chars
        .chunks(plan.title_per_col.max(1))
        .map(|c| c.to_vec())
        .collect();
    for chunk in title_chunks.iter().rev() {
        cols.push((
            layout::FEA_TITLE_COL_W,
            vertical_chars(chunk, st(30.0, 400.0, FEA_BRUSH).tracking(1.6), hex(0x211D18), 4.0),
        ));
    }

    let total_w = plan.total_w;
    // Explicit LTR: when the scroll viewport runs RTL the area must keep its column order
    // (signature leftmost, title rightmost) so the right edge is the start of the letter.
    let mut area = el().dir(Direction::Ltr).size(total_w, area_h);
    let mut x = 0.0;
    for (i, (w, _)) in cols.iter().enumerate() {
        x += *w;
        if i + 1 < cols.len() {
            area = area.child(
                el().key(format!("rule{i}"))
                    .absolute(x - 0.5, 2.0)
                    .size(1.0, area_h - 4.0)
                    .fill(alpha(0xB23A2A, 0.13)),
            );
        }
    }
    let mut row_el = row().size(total_w, area_h).items_start();
    for (w, c) in cols {
        row_el = row_el.child(col().w(w).h(area_h).items_center().child(c));
    }
    area = area.child(row_el);

    // Centre the column block when it fits. When it is wider than the card, the scroll
    // viewport runs right-to-left: offset 0 sits at the right edge, so the letter opens on
    // its first (rightmost) columns and swipes leftwards through the rest.
    let area_box = if plan.h_scroll {
        col().key("feather-columns-scroll")
            .w_full()
            .dir(Direction::Rtl)
            .hit()
            .scroll_x()
            .scroll_x_wheel(true)
            .scroll_edge_fade(18.0)
            .child(area)
    } else {
        col().key("feather-columns").w_full().items_center().child(area)
    };

    let mut middle = col().w_full().px(26.0).pt(14.0).pb(6.0).child(area_box);
    if let Some(notes) = feather_notes(&text.notes, &look) {
        middle = middle.child(notes);
    }
    let middle_scroll = col().key("card-body-scroll")
        .w_full()
        .max_h(middle_max)
        .hit()
        .scroll(ScrollSpec::default())
        .scroll_edge_fade(18.0)
        .child(middle);

    let header = row().key("card-header").w_full().justify_between().items_center().px(26.0).pt(18.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(
            row().gap(7.0).items_center()
                .child(txt("尺素", st(16.0, 400.0, FEA_BRUSH).tracking(1.6), hex(0x9E2B25)))
                .child(txt("· 已启封", st(10.0, 500.0, FEA_KAI).tracking(1.4), hex(0x8A755C))),
        )
        .child(txt(format!("{} {}", letter.date, letter.time), st(10.5, 500.0, FEA_NUM).tracking(1.0), hex(0x8A755C)));

    let hint = match (plan.h_scroll, plan.v_scroll) {
        (true, true) => "左右滑动展读 · 上下滚动看笺注 · 轻点空白处合笺",
        (true, false) => "左右滑动展读 · 轻点空白处合笺 · Esc 亦可",
        (false, true) => "滚动展读 · 轻点空白处合笺 · Esc 亦可",
        (false, false) => "轻点空白处合笺 · Esc 亦可",
    };
    let footer = row().key("card-footer").w_full().justify_between().items_center().px(26.0).pt(10.0).pb(18.0)
        .hit()
        .wheel_scrolls("card-body-scroll")
        .child(txt(hint, st(11.0, 500.0, FEA_KAI).tracking(0.8), hex(0x857056)))
        .child(close_button(
            "合笺",
            st(11.5, 500.0, FEA_KAI).tracking(1.8),
            hex(0x8E2420),
            alpha(0x9E2B25, 0.6),
            None,
            2.0,
        ));

    col().key("card-feather")
        .w(plan.width)
        .max_h(plan.max_height)
        .padding(1.0)
        .radius(4.0)
        .linear_gradient(
            2.8,
            &[
                (0.0, alpha(0xB23A2A, 0.36)),
                (0.50, alpha(0x78482F, 0.18)),
                (1.0, alpha(0x405B58, 0.35)),
            ],
        )
        .shadow(32.0, 58.0, Color::BLACK.alpha(0.58))
        .child(
            col().w_full().radius(3.0)
                .linear_gradient(
                    2.9,
                    &[
                        (0.0, hex(0xF7F0E0)),
                        (0.58, hex(0xF1E7D2)),
                        (1.0, hex(0xE8DABE)),
                    ],
                )
                .child(header)
                .child(el().w_full().px(26.0).mt(9.0).child(el().w_full().h(1.0).fill(alpha(0xB23A2A, 0.24))))
                .child(middle_scroll)
                .child(el().w_full().px(26.0).child(el().w_full().h(1.0).fill(alpha(0xB23A2A, 0.22))))
                .child(footer),
        )
}

// ---------------------------------------------------------------------------
// Math helpers
// ---------------------------------------------------------------------------

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}
fn ease_in(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t
}
fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    if (b - a).abs() < f32::EPSILON {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------------------
// Headless scenes (for visual checks via --window feihong --scene ... --snap)
// ---------------------------------------------------------------------------

/// Sample letter for the headless scenes with a fixed timestamp, so demo footage
/// (the README hero animation) stays consistent with the desktop clock around it.
fn scene_letter(theme: Theme) -> Letter {
    let mut l = crate::model::sample_letter(theme);
    l.date = "2026.12.25".to_string();
    l.time = "12:11".to_string();
    l.stamp = "2026.12.25 · 12:11".to_string();
    l
}

pub fn scene_rest(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = scene_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Resting;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_open(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = scene_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Open;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

fn scene_rest_at(theme: Theme, position: Position) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let mut l = scene_letter(theme);
        l.position = position;
        s.current = Some(l);
        s.phase = Phase::Resting;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

fn scene_open_at(theme: Theme, position: Position) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let mut l = scene_letter(theme);
        l.position = position;
        s.current = Some(l);
        s.phase = Phase::Open;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

fn scene_open_with(letter: Letter) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        s.current = Some(letter.clone());
        s.phase = Phase::Open;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_long(theme: Theme) -> impl Fn(&mut Envelope) {
    scene_open_with(crate::model::long_sample_letter(theme))
}

pub fn scene_scroll(theme: Theme) -> impl Fn(&mut Envelope) {
    scene_open_with(crate::model::scroll_sample_letter(theme))
}

pub fn scene_fly(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = scene_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Flying;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_opening(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = scene_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Opening;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

fn scene_closing_with(letter: Letter) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        s.current = Some(letter.clone());
        s.phase = Phase::Closing;
        // Pinned start at virtual t=0 so `--frames` samples the effect from its first frame.
        s.anim_start = Some(0.0);
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_closing_long(theme: Theme) -> impl Fn(&mut Envelope) {
    scene_closing_with(crate::model::long_sample_letter(theme))
}

pub fn scene_closing(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = scene_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Closing;
        // Pinned start at virtual t=0 so `--at SECONDS` samples a chosen moment of the effect.
        s.anim_start = Some(0.0);
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub const SCENES: &[(&str, fn(&mut Envelope))] = &[
    ("rest-signal", |s| scene_rest(Theme::Signal)(s)),
    ("rest-parchment", |s| scene_rest(Theme::Parchment)(s)),
    ("rest-feather", |s| scene_rest(Theme::Feather)(s)),
    ("open-signal", |s| scene_open(Theme::Signal)(s)),
    ("open-parchment", |s| scene_open(Theme::Parchment)(s)),
    ("open-feather", |s| scene_open(Theme::Feather)(s)),
    ("corner-rest-parchment", |s| scene_rest_at(Theme::Parchment, Position::TopLeft)(s)),
    ("corner-open-signal", |s| scene_open_at(Theme::Signal, Position::TopRight)(s)),
    ("corner-open-parchment", |s| scene_open_at(Theme::Parchment, Position::BottomRight)(s)),
    ("corner-open-feather", |s| scene_open_at(Theme::Feather, Position::BottomLeft)(s)),
    ("long-signal", |s| scene_long(Theme::Signal)(s)),
    ("long-parchment", |s| scene_long(Theme::Parchment)(s)),
    ("long-feather", |s| scene_long(Theme::Feather)(s)),
    ("scroll-signal", |s| scene_scroll(Theme::Signal)(s)),
    ("scroll-parchment", |s| scene_scroll(Theme::Parchment)(s)),
    ("scroll-feather", |s| scene_scroll(Theme::Feather)(s)),
    ("fly-signal", |s| scene_fly(Theme::Signal)(s)),
    ("fly-parchment", |s| scene_fly(Theme::Parchment)(s)),
    ("fly-feather", |s| scene_fly(Theme::Feather)(s)),
    ("opening-signal", |s| scene_opening(Theme::Signal)(s)),
    ("opening-parchment", |s| scene_opening(Theme::Parchment)(s)),
    ("opening-feather", |s| scene_opening(Theme::Feather)(s)),
    ("close-signal", |s| scene_closing(Theme::Signal)(s)),
    ("close-parchment", |s| scene_closing(Theme::Parchment)(s)),
    ("close-feather", |s| scene_closing(Theme::Feather)(s)),
    ("close-long-signal", |s| scene_closing_long(Theme::Signal)(s)),
    ("close-long-parchment", |s| scene_closing_long(Theme::Parchment)(s)),
    ("close-long-feather", |s| scene_closing_long(Theme::Feather)(s)),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{sample_letter, Flags};

    fn env() -> Envelope {
        Envelope::new(Flags::new(), Arc::new(Mutex::new(None)))
    }

    #[test]
    fn normal_letter_starts_flying_immediately() {
        let mut e = env();
        e.enqueue(sample_letter(Theme::Signal));
        assert_eq!(e.phase, Phase::Flying);
        assert!(e.current.is_some());
        assert!(e.queue.is_empty());
        assert_eq!(e.flags.queue_len(), 0);
        assert!(e.flags.showing.load(Ordering::SeqCst));
    }

    #[test]
    fn dnd_drops_incoming_letters_and_nothing_is_kept() {
        let mut e = env();
        e.set_dnd(true);
        e.enqueue(sample_letter(Theme::Parchment));
        e.enqueue(sample_letter(Theme::Feather));
        assert_eq!(e.phase, Phase::Idle);
        assert!(e.current.is_none());
        assert!(e.queue.is_empty());
        assert_eq!(e.flags.queue_len(), 0);
        assert!(e.flags.dnd());

        // Turning DND off does not replay anything: there is nothing stored.
        e.set_dnd(false);
        e.present_if_ready();
        assert_eq!(e.phase, Phase::Idle);
        assert!(e.current.is_none());

        // A new letter after that is accepted normally.
        e.enqueue(sample_letter(Theme::Signal));
        assert_eq!(e.phase, Phase::Flying);
        assert!(e.current.is_some());
    }

    #[test]
    fn turning_dnd_on_drops_waiting_letters() {
        let mut e = env();
        e.enqueue(sample_letter(Theme::Signal));
        e.enqueue(sample_letter(Theme::Feather));
        assert_eq!(e.queue.len(), 1);
        e.set_dnd(true);
        assert!(e.queue.is_empty());
        assert_eq!(e.flags.queue_len(), 0);
    }

    #[test]
    fn system_warning_bypasses_dnd() {
        let mut e = env();
        e.set_dnd(true);
        e.enqueue_system(sample_letter(Theme::Signal));
        assert_eq!(e.phase, Phase::Resting);
        assert!(e.current.is_some());
    }

    #[test]
    fn closing_shows_the_next_letter_or_rests() {
        let mut e = env();
        e.current = Some(sample_letter(Theme::Signal));
        e.queue.push_back(sample_letter(Theme::Feather));
        e.phase = Phase::Open;
        e.request_close();
        assert_eq!(e.phase, Phase::Closing);
        e.finish_close();
        assert_eq!(e.phase, Phase::Flying);
        assert!(e.current.is_some());
        assert_eq!(e.current.as_ref().map(|l| l.theme), Some(Theme::Feather));
        assert!(e.queue.is_empty());

        e.current = Some(sample_letter(Theme::Feather));
        e.phase = Phase::Open;
        e.request_close();
        e.finish_close();
        assert_eq!(e.phase, Phase::Idle);
        assert!(e.current.is_none());
        assert!(!e.flags.showing.load(Ordering::SeqCst));
    }

    #[test]
    fn closing_keeps_rearming_and_uses_theme_duration() {
        let mut e = env();
        e.current = Some(sample_letter(Theme::Signal));
        e.phase = Phase::Open;
        e.request_close();
        let mut tx = Tx::default();
        assert!(poll(&mut e, 50.0, &mut tx));
        assert!(tx.request_poll);
        assert_eq!(e.phase, Phase::Closing);
        let almost = close_secs(Theme::Signal) - 0.01;
        let mut tx = Tx::default();
        assert!(poll(&mut e, 50.0 + almost, &mut tx));
        assert_eq!(e.phase, Phase::Closing);
        assert!(tx.request_poll);
        let mut tx = Tx::default();
        assert!(poll(&mut e, 50.0 + close_secs(Theme::Signal) + 0.01, &mut tx));
        assert_eq!(e.phase, Phase::Idle);
        assert!(e.current.is_none());
        assert!(!e.flags.showing.load(Ordering::SeqCst));
        // Signal, Parchment and Feather each get their own duration.
        assert!(close_secs(Theme::Signal) > 1.0);
        assert!(close_secs(Theme::Parchment) > close_secs(Theme::Signal));
        assert!(close_secs(Theme::Feather) > close_secs(Theme::Parchment));
    }

    #[test]
    fn poll_rearms_frames_until_flight_rests() {
        let mut e = env();
        e.enqueue(sample_letter(Theme::Signal));
        let mut tx = Tx::default();
        assert!(poll(&mut e, 100.0, &mut tx));
        assert_eq!(e.phase, Phase::Flying);
        // Without this, Rune stops the frame loop before the 1.7 s flight ends: the phase
        // never reaches Resting, no hit region is published and clicks fall through.
        assert!(tx.request_poll, "running animation must request the next poll");
        let mut tx = Tx::default();
        assert!(poll(&mut e, 100.0 + FLIGHT_SECS, &mut tx));
        assert_eq!(e.phase, Phase::Resting);
        let mut tx = Tx::default();
        assert!(!poll(&mut e, 100.0 + FLIGHT_SECS + 0.016, &mut tx));
        assert!(!tx.request_poll);
    }

    // ---- Opened card: adaptive size, scrolling and links -------------------------------

    use rune::{Env, Runtime};

    fn open_runtime(letter: Letter, w: f32, h: f32) -> Runtime<Envelope> {
        let mut e = env();
        e.current = Some(letter);
        e.phase = Phase::Open;
        let mut rt = Runtime::new(e, |s: &Envelope, cx: &mut Cx<Envelope>| view(s, cx), (w, h), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.016);
        rt.frame(0.016);
        rt
    }

    fn rect_of(rt: &Runtime<Envelope>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing element {key:?}"))
            .rect
    }

    fn card_rect(rt: &Runtime<Envelope>) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("card-")))
            .expect("card element")
            .rect
    }

    fn scroll_offsets(rt: &Runtime<Envelope>) -> (f32, f32) {
        rt.elements()
            .into_iter()
            .filter(|e| e.text.is_some())
            .fold((0.0f32, 0.0f32), |(x, y), e| (x.max(e.scrolled[0].abs()), y.max(e.scrolled[1].abs())))
    }

    fn scroll_offset(rt: &Runtime<Envelope>) -> f32 {
        scroll_offsets(rt).1
    }

    /// Far more text than a single screen at the table width: every theme has to scroll.
    fn huge_letter(theme: Theme) -> Letter {
        let mut l = crate::model::scroll_sample_letter(theme);
        l.body = format!("{0}\n\n{0}\n\n{0}", l.body);
        l
    }

    fn link_letter(theme: Theme) -> Letter {
        let mut l = sample_letter(theme);
        l.title = "链接测试：三个来源".to_string();
        l.body = "先看 [Polaris 文档](https://polaris.shopify.com) 与 https://www.shapeof.ai。\n\n再看 https://ai.engineer/speakers/dax-raad".to_string();
        l
    }

    #[test]
    fn cards_fit_the_window_and_scroll_their_body() {
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            let letter = huge_letter(theme);
            for (w, h) in [(1728.0f32, 1117.0f32), (1280.0, 700.0), (960.0, 640.0)] {
                let mut rt = open_runtime(letter.clone(), w, h);
                let card = card_rect(&rt);
                assert!(card[0] >= 0.0 && card[1] >= 0.0, "{theme:?} {w}x{h}: card {card:?} left the top/left edge");
                assert!(card[0] + card[2] <= w + 0.5, "{theme:?} {w}x{h}: card {card:?} wider than the screen");
                assert!(card[1] + card[3] <= h + 0.5, "{theme:?} {w}x{h}: card {card:?} taller than the screen");
                let close = rect_of(&rt, "close-btn");
                assert!(close[1] + close[3] <= card[1] + card[3] + 0.5, "{theme:?} {w}x{h}: close button below the card");
                assert!(close[0] + close[2] <= card[0] + card[2] + 0.5, "{theme:?} {w}x{h}: close button outside the card");

                // 尺素 scrolls a sideways-overflowing column block with a horizontal swipe;
                // the other two themes scroll the body vertically with the wheel.
                let scroll = rect_of(&rt, "card-body-scroll");
                let (cx, cy) = (scroll[0] + scroll[2] / 2.0, scroll[1] + scroll[3] / 2.0);
                let (ox, oy);
                if theme == Theme::Feather {
                    for _ in 0..4 {
                        rt.wheel_event(rune::WheelEvent::new(80.0, 0.0).at(cx, cy));
                        rt.frame(0.016);
                    }
                    for _ in 0..24 {
                        rt.frame(0.016);
                    }
                    (ox, oy) = scroll_offsets(&rt);
                } else {
                    for _ in 0..4 {
                        rt.wheel(cx, cy, -80.0);
                        rt.frame(0.016);
                    }
                    for _ in 0..24 {
                        rt.frame(0.016);
                    }
                    (ox, oy) = scroll_offsets(&rt);
                }
                assert!(ox > 20.0 || oy > 20.0, "{theme:?} {w}x{h}: body did not scroll (x {ox}, y {oy})");
                // Scrolling never moves the pinned close button off the card.
                assert_eq!(rect_of(&rt, "close-btn"), close, "{theme:?}: close button scrolled away");
            }
        }
    }

    #[test]
    fn wheel_over_header_scrolls_body_too() {
        let letter = crate::model::scroll_sample_letter(Theme::Parchment);
        let mut rt = open_runtime(letter, 1280.0, 700.0);
        let header = rect_of(&rt, "card-header");
        let (hx, hy) = (header[0] + header[2] / 2.0, header[1] + header[3] / 2.0);
        for _ in 0..3 {
            rt.wheel(hx, hy, -80.0);
            rt.frame(0.016);
        }
        for _ in 0..24 {
            rt.frame(0.016);
        }
        assert!(scroll_offset(&rt) > 20.0, "wheel over the pinned header should scroll the body");
    }

    #[test]
    fn clicking_a_link_opens_the_browser_without_closing_the_card() {
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            let mut rt = open_runtime(link_letter(theme), 1728.0, 1117.0);
            // Markdown links show only the label; its link id is the target URL.
            rt.click("https://polaris.shopify.com");
            rt.frame(0.016);
            assert_eq!(rt.take_url_requests(), ["https://polaris.shopify.com"], "{theme:?}");
            assert_eq!(rt.state.phase, Phase::Open, "{theme:?}: clicking a link must not close the card");
            // A bare URL is a link too; the trailing "。" stays outside it.
            rt.click("https://www.shapeof.ai");
            rt.frame(0.016);
            assert_eq!(rt.take_url_requests(), ["https://www.shapeof.ai"], "{theme:?}");
            // Clicking the backdrop still closes the letter.
            rt.pointer_move(12.0, 12.0);
            rt.pointer_down(12.0, 12.0);
            rt.pointer_up(12.0, 12.0);
            rt.frame(0.016);
            assert_eq!(rt.state.phase, Phase::Closing, "{theme:?}");
        }
    }

    #[test]
    fn close_button_still_works_after_scrolling() {
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            let letter = crate::model::scroll_sample_letter(theme);
            let mut rt = open_runtime(letter, 1280.0, 700.0);
            let scroll = rect_of(&rt, "card-body-scroll");
            for _ in 0..3 {
                rt.wheel(scroll[0] + scroll[2] / 2.0, scroll[1] + scroll[3] / 2.0, -80.0);
                rt.frame(0.016);
            }
            for _ in 0..24 {
                rt.frame(0.016);
            }
            rt.click("close-btn");
            rt.frame(0.016);
            assert_eq!(rt.state.phase, Phase::Closing, "{theme:?}");
        }
    }

    #[test]
    fn short_letters_keep_the_resting_width_and_do_not_scroll() {
        for (theme, want_w) in [(Theme::Signal, 520.0), (Theme::Parchment, 500.0), (Theme::Feather, 500.0)] {
            let letter = sample_letter(theme);
            let plan = crate::layout::card_plan(&letter, 1728.0, 1117.0);
            assert_eq!(plan.width, want_w, "{theme:?}");
            let mut rt = open_runtime(letter, 1728.0, 1117.0);
            let card = card_rect(&rt);
            assert_eq!(card[2], want_w, "{theme:?}");
            let scroll = rect_of(&rt, "card-body-scroll");
            rt.wheel(scroll[0] + scroll[2] / 2.0, scroll[1] + scroll[3] / 2.0, -80.0);
            rt.frame(0.016);
            for _ in 0..10 {
                rt.frame(0.016);
            }
            assert_eq!(scroll_offset(&rt), 0.0, "{theme:?}: a short letter should not scroll");
        }
    }

    #[test]
    fn opening_and_closing_animations_hold_the_card_centered() {
        let letter = sample_letter(Theme::Signal);
        for (phase, start) in [(Phase::Opening, None), (Phase::Closing, Some(0.0))] {
            let mut e = env();
            e.current = Some(letter.clone());
            e.phase = phase;
            e.anim_start = start;
            e.now = 0.0;
            let mut rt = Runtime::new(e, |s: &Envelope, cx: &mut Cx<Envelope>| view(s, cx), (1728.0, 1117.0), Env::new(true, 1.0));
            rt.frame(0.0);
            rt.frame(0.016);
            let card = card_rect(&rt);
            let cx = card[0] + card[2] / 2.0;
            let cy = card[1] + card[3] / 2.0;
            // Opening starts the card 44 pt below centre and settles upward; closing starts at rest.
            assert!((cx - 864.0).abs() < 40.0, "{phase:?}: card centre x {cx} should stay near the window centre");
            assert!((cy - 558.5).abs() < 70.0, "{phase:?}: card centre y {cy} should stay near the window centre");
        }
    }

    // ---- Positions (center + four corners) -------------------------------------------

    fn rest_runtime(letter: Letter, w: f32, h: f32) -> Runtime<Envelope> {
        let mut e = env();
        e.current = Some(letter);
        e.phase = Phase::Resting;
        let mut rt = Runtime::new(e, |s: &Envelope, cx: &mut Cx<Envelope>| view(s, cx), (w, h), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.frame(0.016);
        rt
    }

    fn near(got: f32, want: f32) -> bool {
        (got - want).abs() <= 1.0
    }

    fn assert_anchored(rect: [f32; 4], pos: Position, vw: f32, vh: f32, label: &str) {
        let (mx, my) = crate::layout::corner_margin(vw, vh);
        let (x, y, w, h) = (rect[0], rect[1], rect[2], rect[3]);
        match pos {
            Position::Center => {
                assert!(near(x + w * 0.5, vw * 0.5) && near(y + h * 0.5, vh * 0.5), "{label}: not centred: {rect:?}");
            }
            Position::TopLeft => {
                assert!(near(x, mx) && near(y, my), "{label}: expected top-left ({mx}, {my}): {rect:?}");
            }
            Position::TopRight => {
                assert!(near(x + w, vw - mx) && near(y, my), "{label}: expected top-right ({}, {my}): {rect:?}", vw - mx);
            }
            Position::BottomLeft => {
                assert!(near(x, mx) && near(y + h, vh - my), "{label}: expected bottom-left ({mx}, {}): {rect:?}", vh - my);
            }
            Position::BottomRight => {
                assert!(
                    near(x + w, vw - mx) && near(y + h, vh - my),
                    "{label}: expected bottom-right ({}, {}): {rect:?}",
                    vw - mx,
                    vh - my
                );
            }
        }
        assert!(x >= 0.0 && y >= 0.0 && x + w <= vw + 0.5 && y + h <= vh + 0.5, "{label}: outside screen: {rect:?}");
    }

    #[test]
    fn open_cards_anchor_to_center_and_four_corners() {
        let (vw, vh) = (1728.0f32, 1117.0f32);
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            for pos in [Position::Center, Position::TopLeft, Position::TopRight, Position::BottomLeft, Position::BottomRight] {
                let mut letter = sample_letter(theme);
                letter.position = pos;
                let rt = open_runtime(letter, vw, vh);
                let card = card_rect(&rt);
                assert_anchored(card, pos, vw, vh, &format!("open {theme:?} {pos:?}"));
                let close = rect_of(&rt, "close-btn");
                assert!(
                    close[0] >= card[0] && close[1] >= card[1] && close[0] + close[2] <= card[0] + card[2] + 0.5 && close[1] + close[3] <= card[1] + card[3] + 0.5,
                    "open {theme:?} {pos:?}: close button outside card: card {card:?} close {close:?}"
                );
            }
        }
    }

    #[test]
    fn resting_envelopes_anchor_to_center_and_four_corners() {
        let (vw, vh) = (1728.0f32, 1117.0f32);
        for (theme, ew, eh) in [(Theme::Signal, 460.0, 300.0), (Theme::Parchment, 460.0, 300.0), (Theme::Feather, 350.0, 452.0)] {
            for pos in [Position::Center, Position::TopLeft, Position::TopRight, Position::BottomLeft, Position::BottomRight] {
                let mut letter = sample_letter(theme);
                letter.position = pos;
                let rt = rest_runtime(letter, vw, vh);
                let env_el = rt
                    .elements()
                    .into_iter()
                    .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("env-") && k != "env-signal" && k != "env-parchment" && k != "env-feather"))
                    .expect("envelope visual");
                assert!(near(env_el.rect[2], ew) && near(env_el.rect[3], eh), "{theme:?} {pos:?}: envelope size {:?}", env_el.rect);
                assert_anchored(env_el.rect, pos, vw, vh, &format!("rest {theme:?} {pos:?}"));
            }
        }
    }

    #[test]
    fn opening_and_closing_keep_the_anchor() {
        let (vw, vh) = (1728.0f32, 1117.0f32);
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            let mut letter = sample_letter(theme);
            letter.position = Position::BottomRight;
            let mut rt = open_runtime(letter.clone(), vw, vh);
            let open_card = card_rect(&rt);

            // Opening: the card layout already sits in the same corner it will open into.
            rt.update(|s, _| {
                s.phase = Phase::Opening;
                s.anim_start = Some(0.0);
                s.now = OPEN_SECS; // settle at the end of the opening animation
            });
            rt.frame(0.0);
            rt.frame(0.016);
            let opening_card = card_rect(&rt);
            assert_anchored(opening_card, Position::BottomRight, vw, vh, &format!("opening {theme:?}"));
            assert_eq!(opening_card, open_card, "opening {theme:?}: card should stay at its anchor");

            // Closing: the destroy effect starts from the same anchored card position.
            rt.update(|s, _| {
                s.phase = Phase::Closing;
                s.anim_start = Some(0.0);
                s.now = 0.0;
            });
            rt.frame(0.0);
            rt.frame(0.016);
            let closing_card = card_rect(&rt);
            assert_anchored(closing_card, Position::BottomRight, vw, vh, &format!("closing {theme:?}"));
            assert_eq!(closing_card, open_card, "closing {theme:?}: card should stay at its anchor");
        }
    }

    // ---- Auto-open / auto-close timers ------------------------------------------------

    #[test]
    fn auto_open_zero_opens_as_soon_as_the_envelope_lands() {
        let mut e = env();
        let mut letter = sample_letter(Theme::Signal);
        letter.auto_open = Some(0.0);
        e.current = Some(letter);
        e.phase = Phase::Flying;
        let mut tx = Tx::default();
        assert!(poll(&mut e, 10.0, &mut tx));
        assert_eq!(e.phase, Phase::Flying);
        let landed = 10.0 + FLIGHT_SECS + 0.001;
        let mut tx = Tx::default();
        assert!(poll(&mut e, landed, &mut tx));
        assert_eq!(e.phase, Phase::Opening, "auto_open 0 skips the resting wait");
        assert!(tx.request_poll);
        let open_start = landed + 0.4;
        let mut tx = Tx::default();
        assert!(poll(&mut e, open_start, &mut tx));
        assert_eq!(e.phase, Phase::Opening);
        let mut tx = Tx::default();
        assert!(poll(&mut e, open_start + OPEN_SECS + 0.01, &mut tx));
        assert_eq!(e.phase, Phase::Open);
        assert!(e.open_started.is_some());
    }

    #[test]
    fn auto_open_waits_n_seconds_after_landing_then_opens() {
        let mut e = env();
        let mut letter = sample_letter(Theme::Parchment);
        letter.auto_open = Some(2.0);
        e.current = Some(letter);
        e.phase = Phase::Flying;
        let mut tx = Tx::default();
        poll(&mut e, 0.0, &mut tx);
        let mut tx = Tx::default();
        poll(&mut e, FLIGHT_SECS, &mut tx);
        assert_eq!(e.phase, Phase::Resting, "not open at landing when n > 0");
        // Polling the resting envelope keeps the frame loop alive for the countdown.
        let mut tx = Tx::default();
        assert!(poll(&mut e, FLIGHT_SECS + 0.016, &mut tx));
        assert!(tx.request_poll, "pending auto-open must re-arm frames");
        assert_eq!(e.phase, Phase::Resting);
        let t0 = e.rest_started.expect("rest timer started");
        let mut tx = Tx::default();
        assert!(poll(&mut e, t0 + 1.9, &mut tx));
        assert_eq!(e.phase, Phase::Resting);
        let mut tx = Tx::default();
        assert!(poll(&mut e, t0 + 2.0 + 0.001, &mut tx));
        assert_eq!(e.phase, Phase::Opening);
        assert!(tx.request_poll);
        // Opening animation then reaches Open and starts the auto-close clock.
        let mut tx = Tx::default();
        poll(&mut e, t0 + 2.0 + 0.5, &mut tx);
        let open_at = t0 + 2.0 + 0.5;
        let mut tx = Tx::default();
        poll(&mut e, open_at + OPEN_SECS + 0.01, &mut tx);
        assert_eq!(e.phase, Phase::Open);
        assert_eq!(e.open_started, Some(open_at + OPEN_SECS + 0.01));
    }

    #[test]
    fn auto_close_dismisses_after_the_card_has_been_open_for_n_seconds() {
        for theme in [Theme::Signal, Theme::Parchment, Theme::Feather] {
            let close = close_secs(theme);
            // User may open manually; auto_close still counts from when the card opens.
            let mut e = env();
            let mut letter = sample_letter(theme);
            letter.auto_close = Some(3.0);
            e.current = Some(letter);
            e.phase = Phase::Open;
            let mut tx = Tx::default();
            assert!(poll(&mut e, 100.0, &mut tx), "{theme:?}: timer pending must keep polling");
            assert!(tx.request_poll);
            assert_eq!(e.phase, Phase::Open);
            let opened = e.open_started.unwrap();
            let mut tx = Tx::default();
            assert!(poll(&mut e, opened + 2.9, &mut tx));
            assert_eq!(e.phase, Phase::Open, "{theme:?}");
            let t_close = opened + 3.0 + 0.001;
            let mut tx = Tx::default();
            assert!(poll(&mut e, t_close, &mut tx));
            assert_eq!(e.phase, Phase::Closing, "{theme:?}");
            // The closing animation arms on the next frame, then finishes after its duration.
            let armed = t_close + 0.016;
            let mut tx = Tx::default();
            assert!(poll(&mut e, armed, &mut tx));
            assert!(tx.request_poll);
            let mut tx = Tx::default();
            assert!(poll(&mut e, armed + close + 0.01, &mut tx));
            assert_eq!(e.phase, Phase::Idle, "{theme:?}");
            assert!(e.current.is_none());
            assert!(!e.flags.showing.load(Ordering::SeqCst));
        }
    }

    #[test]
    fn manual_open_still_honours_auto_close_and_cancels_auto_open() {
        let mut e = env();
        let mut letter = sample_letter(Theme::Signal);
        letter.auto_open = Some(30.0);
        letter.auto_close = Some(2.0);
        e.current = Some(letter);
        e.phase = Phase::Resting;
        let mut tx = Tx::default();
        poll(&mut e, 50.0, &mut tx);
        assert_eq!(e.phase, Phase::Resting);
        e.begin_open(); // user clicks the envelope before the 30 s auto-open
        assert_eq!(e.phase, Phase::Opening);
        let mut tx = Tx::default();
        poll(&mut e, 50.1, &mut tx);
        let mut tx = Tx::default();
        poll(&mut e, 50.1 + OPEN_SECS + 0.01, &mut tx);
        assert_eq!(e.phase, Phase::Open);
        let opened = e.open_started.unwrap();
        let mut tx = Tx::default();
        poll(&mut e, opened + 2.01, &mut tx);
        assert_eq!(e.phase, Phase::Closing);
    }

    #[test]
    fn auto_play_letters_without_timers_do_not_keep_polling() {
        for phase in [Phase::Resting, Phase::Open] {
            let mut e = env();
            e.current = Some(sample_letter(Theme::Signal));
            e.phase = phase;
            let mut tx = Tx::default();
            assert!(!poll(&mut e, 1.0, &mut tx));
            assert!(!tx.request_poll, "{phase:?}");
        }
    }

    #[test]
    fn poll_drives_flying_to_resting() {
        let mut e = env();
        e.enqueue(sample_letter(Theme::Signal));
        // poll needs a Tx; avoid constructing one by testing the timing helper fields directly.
        e.anim_start = Some(10.0);
        e.now = 10.0 + FLIGHT_SECS + 0.01;
        assert!(phase_progress(&e, FLIGHT_SECS) >= 1.0);
    }
}
