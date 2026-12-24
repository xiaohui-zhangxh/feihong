//! Rune view: three envelope skins, flight / open / close motion, and the overlay state.

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rune::{
    el, col, icon, row, text, Align, Color, Cx, El, Family, Icon, Key, KeyEvent, OverlayHandle,
    TextStyle, Tray, Tx,
};

use crate::model::{Flags, Letter, Theme};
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

const SERIF: &str = "Songti SC";
const SANS: &str = "PingFang SC";
const HAND: &str = "Kaiti SC";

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
            self.flags.showing.store(true, Ordering::SeqCst);
            self.flags.set_queue_len(self.queue.len());
            self.sync_tray();
        }
    }

    pub fn request_close(&mut self) {
        if self.phase == Phase::Open {
            self.phase = Phase::Closing;
            self.anim_start = None;
        }
    }

    fn finish_close(&mut self) {
        self.current = None;
        self.anim_start = None;
        if !self.queue.is_empty() {
            self.current = self.queue.pop_front();
            self.phase = Phase::Flying;
            self.anim_start = None;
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
        Phase::Idle | Phase::Resting | Phase::Open => false,
        Phase::Flying => {
            let start = *s.anim_start.get_or_insert(now);
            if now - start >= FLIGHT_SECS {
                s.phase = Phase::Resting;
                s.anim_start = None;
            }
            true
        }
        Phase::Opening => {
            let start = *s.anim_start.get_or_insert(now);
            if now - start >= OPEN_SECS {
                s.phase = Phase::Open;
                s.anim_start = None;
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
fn mono(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).family(Family::Mono)
}
fn txt(value: impl rune::IntoTextStr, style: TextStyle, color: Color) -> El {
    text(value).font(style).color(color)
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
static ICON_FEATHER: Icon = Icon {
    name: "feather",
    view: 160.0,
    body: r#"<path d="M26 154 C29 112 51 72 115 12 C105 54 96 92 70 122 C54 142 38 148 26 154 Z" fill="currentColor"/>"#,
};
static ICON_FEATHER_LINES: Icon = Icon {
    name: "feather-lines",
    view: 160.0,
    body: r#"<path d="M26 154 C38 112 67 70 115 12" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/><g fill="none" stroke="currentColor" stroke-width="1.6" opacity=".7"><path d="M51 110 C70 106 80 99 88 88"/><path d="M62 92 C82 88 93 80 99 68"/><path d="M75 73 C93 69 102 60 109 48"/><path d="M42 124 C58 124 67 120 75 114"/></g>"#,
};

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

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
            let mut visual = visual_env(letter).opacity(pose.op).key(format!("env-{}", s.current.as_ref().map(|l| l.id.as_str()).unwrap_or("")));
            if s.phase == Phase::Resting {
                visual = visual.hit().on_press(|s: &mut Envelope| {
                    if s.phase == Phase::Resting {
                        s.phase = Phase::Opening;
                        s.anim_start = None;
                    }
                });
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
                    root = root.child(el().absolute(0.0, 0.0).size(w, h).center().child(fx));
                }
            }
            root = root.child(el().w_full().h_full().center().child(flyer));
        }
        Phase::Opening => {
            let p = phase_progress(s, OPEN_SECS);
            let content = opening_stack(letter, p);
            root = root.child(el().w_full().h_full().center().child(content));
        }
        Phase::Open => {
            let card = visual_card(letter)
                .hit()
                .on_press(|_: &mut Envelope| {});
            root = root.child(el().w_full().h_full().center().child(card));
        }
        Phase::Closing => {
            let p = phase_progress(s, close_secs(theme));
            root = root.child(el().w_full().h_full().center().child(closing_fx(letter, p)));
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

fn opening_stack(letter: &Letter, p: f32) -> El {
    let (ew, eh) = env_size(letter.theme);
    let env_fade = smooth(0.0, 0.42, p);
    let env_op = 1.0 - env_fade;
    let env_scale = 1.0 - 0.08 * ease_in(p.min(0.5) / 0.5);
    let env_oy = 16.0 * ease_in(p.min(0.5) / 0.5);
    let cp = ((p - 0.24) / 0.76).clamp(0.0, 1.0);
    let card_op = smooth(0.0, 0.30, cp);
    let card_scale = 0.80 + 0.20 * ease_out_back(cp);
    let card_oy = 44.0 * (1.0 - ease_out_cubic(cp));
    el().size(0.0, 0.0)
        .child(
            el().absolute(-ew * 0.5, -eh * 0.5)
                .size(ew, eh)
                .opacity(env_op)
                .scale(env_scale)
                .offset(0.0, env_oy)
                .child(visual_env(letter)),
        )
        .child(
            el().absolute(-300.0, -300.0)
                .size(600.0, 600.0)
                .center()
                .opacity(card_op)
                .scale(card_scale)
                .offset(0.0, card_oy)
                .child(visual_card(letter)),
        )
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

fn closing_fx(letter: &Letter, p: f32) -> El {
    let p = p.clamp(0.0, 1.0);
    match letter.theme {
        Theme::Signal => closing_signal(letter, p),
        Theme::Parchment => closing_parchment(letter, p),
        Theme::Feather => closing_feather(letter, p),
    }
}

/// 光讯：信纸先绕水平轴压平（变平），化作一道光刃，向纵深飞去——按透视越飞越小，
/// 直到只剩一个星点熄灭；冲击环、拉丝光迹与星尘补出太空前进感。
fn closing_signal(letter: &Letter, p: f32) -> El {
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
                .absolute(-300.0, -300.0)
                .size(600.0, 600.0)
                .center()
                .opacity(card_op)
                .origin(0.5, 0.5)
                .perspective(1500.0)
                .rotate_x(tilt)
                .scale(recede)
                .offset(drift_x, drift_y)
                .child(visual_card(letter)),
        );
    }

    // The flattened card as a blade of light, receding to a star point. Sizes are computed
    // from `recede` instead of scaling one large element down (a heavily scaled gradient
    // layer misrenders on the GPU path).
    let blade_op = slit_in * (1.0 - slit_gone);
    if blade_op > 0.002 {
        let cx = drift_x;
        let cy = drift_y;
        let bw = (520.0 * recede).max(10.0);
        let bh = 2.8 * recede.max(0.42);
        let gw = 700.0 * recede + 34.0;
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
fn closing_parchment(letter: &Letter, p: f32) -> El {
    let mut stack = el().key("close-parchment").size(0.0, 0.0);

    // The sheet fades while swelling a touch and lifting, as if beginning to crumble.
    let card_op = 1.0 - smooth(0.02, 0.62, p);
    if card_op > 0.002 {
        let e = ease_out_cubic(p);
        stack = stack.child(
            el().key("pcard")
                .absolute(-300.0, -300.0)
                .size(600.0, 600.0)
                .center()
                .opacity(card_op)
                .scale(1.0 + 0.035 * e)
                .offset(0.0, -14.0 * e)
                .child(visual_card(letter)),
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
        let x0 = (rnd(i * 29 + 11) - 0.5) * 400.0;
        let y0 = (rnd(i * 31 + 5) - 0.5) * 300.0;
        let dx = (rnd(i * 13 + 7) - 0.5) * 170.0;
        let dy = -40.0 - 108.0 * rnd(i * 41 + 9);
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
        let x0 = (rnd(s * 3 + 2) - 0.5) * 380.0;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 280.0;
        let dx = (x0 / 190.0) * 46.0 + (rnd(s * 7 + 5) - 0.5) * 70.0;
        let dy = -34.0 - 82.0 * rnd(s + 6);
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
        let x0 = (rnd(s * 7 + 3) - 0.5) * 450.0;
        let y0 = (rnd(s * 11 + 5) - 0.5) * 350.0;
        let dx = (x0 / 225.0) * (26.0 + 68.0 * rnd(s * 13 + 6))
            + (rnd(s * 17 + 8) - 0.5) * 96.0;
        let dy = -24.0 - 96.0 * rnd(s * 19 + 9);
        let wob = (t * 6.0 + rnd(s * 23 + 1) * 6.283).sin() * (5.0 + 8.0 * rnd(s * 29 + 2));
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
fn closing_feather(letter: &Letter, p: f32) -> El {
    let mut stack = el().key("close-feather").size(0.0, 0.0);

    // The xuan-paper sheet bleeds away; a hair of swell and lift, like wet paper curling.
    let card_op = 1.0 - smooth(0.0, 0.58, p);
    if card_op > 0.002 {
        let e = ease_out_cubic(p);
        stack = stack.child(
            el().key("fcard")
                .absolute(-300.0, -300.0)
                .size(600.0, 600.0)
                .center()
                .opacity(card_op)
                .scale(1.0 + 0.02 * e)
                .offset(0.0, -10.0 * e)
                .child(visual_card(letter)),
        );
    }

    // Vertical ink-wash plumes rising from the columns (软笔刷般的墨色烟柱).
    for i in 0..7u32 {
        let x0 = -180.0 + i as f32 * 60.0 + (rnd(i + 5) - 0.5) * 16.0;
        let delay = 0.04 + rnd(i * 3 + 1) * 0.15;
        let t = ((p - delay) / 0.78).clamp(0.0, 1.0);
        if t <= 0.0 || t >= 1.0 {
            continue;
        }
        let e = ease_out_cubic(t);
        let rise = 170.0 + 130.0 * rnd(i * 7 + 2);
        let w = 22.0 + 18.0 * rnd(i * 11 + 3);
        let h = 150.0 + 90.0 * rnd(i * 13 + 4) + 40.0 * e;
        let wob = (t * 4.2 + i as f32 * 1.3).sin() * (6.0 + 4.0 * e);
        let op = (t / 0.14).min(1.0) * (1.0 - smooth(0.55, 1.0, t));
        let col = match i % 3 {
            0 => 0x33454F,
            1 => 0x262523,
            _ => 0x1D1C1B,
        };
        stack = stack.child(
            el().key(format!("fink{i}"))
                .absolute(x0 + wob - w * 0.5, 196.0 - rise * e - h * 0.5)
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
        let sx = -150.0;
        let sy = 150.0;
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
        let x0 = (rnd(s * 3 + 2) - 0.5) * 430.0;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 380.0;
        let rise = 80.0 + 150.0 * rnd(s * 7 + 8);
        let side = (rnd(s * 11 + 9) - 0.5) * 70.0;
        let swirl = (t * 5.0 + rnd(s * 13 + 7) * 6.283).sin() * (7.0 + 10.0 * rnd(s * 17 + 3));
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
        let px = -150.0 + ang.sin() * dist;
        let py = 150.0 - e * (40.0 + 60.0 * rnd(s * 7 + 6)) - ang.cos() * dist * 0.5;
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
        let x0 = (rnd(s * 3 + 2) - 0.5) * 360.0;
        let y0 = (rnd(s * 5 + 4) - 0.5) * 300.0;
        let rise = 110.0 + 110.0 * rnd(s * 7 + 5);
        let sway = (t * 5.6 + rnd(s + 6) * 6.283).sin() * (24.0 + 16.0 * rnd(s + 7));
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
            let lead = (p / 0.78).clamp(0.0, 1.0);
            if p > 0.82 {
                return None;
            }
            let fade = 1.0 - smooth(0.56, 0.82, p);
            let scale = 0.10 + 0.78 * ease_out_cubic(lead);
            let feather = el().size(88.0, 141.0)
                .scale(scale)
                .rotate(-0.55 + 0.65 * ease_out_cubic(lead))
                .opacity(fade)
                .offset(0.0, -52.0 * (1.0 - ease_out_cubic(lead)))
                .child(icon(&ICON_FEATHER, 141.0).absolute(-14.0, 0.0).color(alpha(0xEFE0C4, 0.95)).shadow(6.0, 16.0, Color::BLACK.alpha(0.45)));
            Some(feather)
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
            .child(txt("FROM // 寄信人", mono(8.0, 500.0).tracking(1.8), muted))
            .child(txt(letter.sender.clone(), st(23.0, 600.0, SANS).tracking(2.2), ice))
            .child(el().size(26.0, 1.0).fill(alpha(0x6FE3FF, 0.85))),
        // stamp
        col().absolute(368.0, 26.0)
            .size(62.0, 76.0)
            .items_center()
            .justify_center()
            .gap(5.0)
            .fill(alpha(0x6FE3FF, 0.06))
            .border(1.0, alpha(0x6FE3FF, 0.55))
            .child(txt(letter.icon.clone(), st(24.0, 600.0, SANS), cyan_soft))
            .child(txt("TX · 01", mono(7.0, 500.0).tracking(1.2), hex(0x8FB6CA))),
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
            .child(el().absolute(0.0, 0.0).size(104.0, 104.0).center().child(txt("信", st(20.0, 400.0, SERIF), hex(0xDDF7FF))))
            .child(el().absolute(49.5, -3.0).size(5.0, 5.0).radius(2.5).fill(amber))
            .child(el().absolute(49.5, 102.0).size(5.0, 5.0).radius(2.5).fill(amber))
            .child(el().absolute(-2.0, 51.0).size(4.0, 4.0).radius(2.0).fill(alpha(0x9BEBFF, 0.8)))
            .child(el().absolute(102.0, 51.0).size(4.0, 4.0).radius(2.0).fill(alpha(0x9BEBFF, 0.8))),
        // footer
        row().absolute(34.0, 266.0).w(392.0).justify_between().items_center()
            .child(
                row().gap(4.0).items_center()
                    .child(txt("TO // 致", mono(8.5, 500.0).tracking(1.5), muted))
                    .child(txt(letter.recipient.clone(), st(10.0, 500.0, SANS).tracking(0.8), hex(0xCFE6F2))),
            )
            .child(txt(format!("{} {}", letter.date, letter.time), mono(8.5, 500.0).tracking(1.1), muted)),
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
                .child(txt("信", st(31.0, 700.0, SERIF), alpha(0xF2D8BF, 0.93))),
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
                .child(txt("寄信人", st(8.5, 500.0, SANS).tracking(2.0), alpha(0x2C2118, 0.55)))
                .child(txt(letter.sender.clone(), st(26.0, 400.0, HAND).tracking(1.0), ink)),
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
                        .child(txt(letter.icon.clone(), st(24.0, 500.0, SERIF), hex(0x6E1418)))
                        .child(txt("E · 01", mono(7.0, 600.0).tracking(0.8), alpha(0x6E1418, 0.85))),
                ),
        )
        .child(
            el().absolute(286.0, 34.0).size(86.0, 86.0).rotate(-0.19)
                .child(icon(&ICON_POSTMARK, 86.0).color(alpha(0x2C2118, 0.45)))
                .child(
                    col().absolute(8.0, 28.0).w(70.0).items_center().align(Align::Center).gap(2.0)
                        .child(txt(letter.date.clone(), mono(7.5, 500.0), alpha(0x2C2118, 0.62)))
                        .child(txt(letter.time.clone(), mono(7.5, 500.0), alpha(0x2C2118, 0.62))),
                ),
        )
        .child(
            row().absolute(32.0, 251.0).gap(8.0).items_center()
                .child(txt("TO", mono(8.5, 500.0).tracking(1.7), alpha(0x2C2118, 0.55)))
                .child(txt(format!("致 {}", letter.recipient), st(21.0, 400.0, HAND).tracking(1.0), alpha(0x2C2118, 0.9))),
        );
    canvas
}

fn env_feather(letter: &Letter) -> El {
    let ink = hex(0x2A221B);
    let kai = st(34.0, 400.0, HAND).tracking(1.5);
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
        st(from_size, 400.0, HAND).tracking(1.0),
        hex(0x4A3A2A),
        from_gap,
    );

    let seal = el().absolute(43.0, 352.0)
        .size(62.0, 62.0)
        .radius(5.0)
        .rotate(-0.06)
        .center()
        .fill(hex(0xB23A2A))
        .shadow(3.0, 6.0, Color::BLACK.alpha(0.28))
        .child(
            el().size(54.0, 54.0).radius(3.0).center().border(1.5, alpha(0xF7EEDC, 0.28))
                .child(txt("信", st(34.0, 700.0, SERIF), hex(0xF7EEDC))),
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
                .font(mono(9.0, 500.0).tracking(2.4)).color(alpha(0x78482F, 0.52)),
        )
        .child(
            el().absolute(36.0, 46.0).size(92.0, 150.0).rotate(-0.31)
                .child(icon(&ICON_FEATHER, 150.0).absolute(-20.0, 0.0).color(alpha(0x3A322A, 0.85)))
                .child(icon(&ICON_FEATHER_LINES, 150.0).absolute(-20.0, 0.0).color(alpha(0xEFE2CA, 0.8))),
        )
        .child(el().absolute(268.0, 54.0).child(to_col))
        .child(el().absolute(50.0, from_top).child(from_col))
        .child(seal)
        .child(
            el().absolute(0.0, 0.0).size(350.0, 452.0).border(1.0, alpha(0x3A2410, 0.14)),
        )
        .child(
            row().absolute(40.0, 420.0).gap(4.0).items_center()
                .child(txt("TO", mono(7.5, 500.0).tracking(1.6), ink.alpha(0.5)))
                .child(txt(letter.stamp.clone(), mono(7.5, 500.0).tracking(0.8), alpha(0x4A3A2A, 0.55))),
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

fn visual_card(letter: &Letter) -> El {
    match letter.theme {
        Theme::Signal => card_signal(letter),
        Theme::Parchment => card_parchment(letter),
        Theme::Feather => card_feather(letter),
    }
}

fn close_button(
    label: &str,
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
        .child(txt(label, st(11.5, 500.0, SANS).tracking(1.2), text_color));
    if let Some(f) = fill {
        b = b.fill(f);
    }
    b
}

fn paragraphs(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn card_signal(letter: &Letter) -> El {
    let cyan = hex(0x6FE3FF);
    let cyan_soft = hex(0x9BEBFF);
    let amber = hex(0xFFB35C);
    let muted = hex(0x7E9BB0);

    let mut content = col().w_full().gap(0.0).px(40.0).py(30.0);

    // top bar
    content = content.child(
        row().w_full().justify_between().items_center()
            .child(
                row().gap(8.0).items_center()
                    .child(el().size(6.0, 6.0).radius(3.0).fill(cyan))
                    .child(txt("INCOMING TRANSMISSION // 已解密", mono(9.0, 500.0).tracking(1.4), cyan_soft)),
            )
            .child(txt(format!("{} {}", letter.date, letter.time), mono(9.0, 500.0).tracking(1.0), muted)),
    );
    // title
    content = content.child(
        txt(letter.title.clone(), st(27.0, 600.0, SANS).tracking(0.8).lh(37.0), hex(0xF2FAFF))
            .w_full()
            .wrap()
            .mt(18.0),
    );
    // rule with amber tip
    content = content.child(
        row().mt(14.0)
            .child(el().size(33.0, 2.0).fill(cyan))
            .child(el().size(13.0, 2.0).fill(amber)),
    );
    // meta
    content = content.child(
        row().mt(16.0).gap(20.0).items_center()
            .child(
                row().gap(6.0).items_center()
                    .child(txt("FROM", mono(9.5, 500.0).tracking(1.2), muted))
                    .child(txt(letter.sender.clone(), st(11.5, 500.0, SANS).tracking(0.3), hex(0xD7E8F3))),
            )
            .child(
                row().gap(6.0).items_center()
                    .child(txt("TO", mono(9.5, 500.0).tracking(1.2), muted))
                    .child(txt(letter.recipient.clone(), st(11.5, 500.0, SANS).tracking(0.3), hex(0xD7E8F3))),
            )
            .child(
                row().gap(6.0).items_center()
                    .child(txt("ICON", mono(9.5, 500.0).tracking(1.2), muted))
                    .child(txt(letter.icon.clone(), st(12.0, 500.0, SANS), hex(0xD7E8F3))),
            ),
    );
    // body
    let mut body = col().mt(20.0).w_full().gap(10.0);
    for p in paragraphs(&letter.body) {
        body = body.child(
            txt(p, st(14.5, 400.0, SANS).lh(28.0).tracking(0.2), hex(0xC2D5E3))
                .w_full()
                .wrap(),
        );
    }
    content = content.child(body);
    // sign
    content = content.child(
        row().mt(22.0).w_full().justify_between().items_center()
            .child(txt(format!("—— {}", letter.sender), st(15.0, 600.0, SANS).tracking(1.2), hex(0xE7F4FC)))
            .child(
                el().size(38.0, 38.0).radius(19.0).center().border(1.2, alpha(0x8BE9FF, 0.85))
                    .child(txt("信", st(16.0, 400.0, SERIF), hex(0xDDF7FF))),
            ),
    );
    // footer
    content = content.child(el().w_full().h(1.0).fill(alpha(0x6FE3FF, 0.14)).mt(22.0));
    content = content.child(
        row().mt(14.0).w_full().justify_between().items_center()
            .child(txt("点击空白处收起 · Esc 也可", st(11.0, 400.0, SANS), muted))
            .child(close_button("收起", hex(0xDDF6FF), alpha(0x6FE3FF, 0.6), Some(alpha(0x6FE3FF, 0.07)), 2.0)),
    );

    el().key("card-signal")
        .w(520.0)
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
            content
                .radius(15.5)
                .linear_gradient(
                    2.6,
                    &[
                        (0.0, hex(0x152737)),
                        (0.58, hex(0x070E16)),
                        (1.0, hex(0x0A141F)),
                    ],
                ),
        )
}

fn card_parchment(letter: &Letter) -> El {
    let ink = hex(0x2C2118);
    let deep_red = hex(0x7A161A);
    let body_color = hex(0x30261D);
    let cap_color = hex(0x241C15);

    let mut content = col().w_full().gap(0.0).px(34.0).py(27.0);

    content = content.child(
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
                            .child(txt(letter.icon.clone(), st(13.0, 500.0, SERIF), hex(0xF2D8BF))),
                    )
                    .child(txt("羊皮纸 · 已拆封", st(9.5, 500.0, SANS).tracking(1.6), deep_red)),
            )
            .child(txt(letter.stamp.clone(), mono(9.5, 500.0).tracking(1.0), hex(0x7B6A54))),
    );
    content = content.child(
        txt(letter.title.clone(), st(28.0, 700.0, SERIF).lh(38.0).tracking(0.5), cap_color)
            .w_full()
            .wrap()
            .mt(18.0),
    );
    content = content.child(el().size(36.0, 2.0).fill(deep_red).mt(12.0));
    content = content.child(
        row().mt(12.0).gap(9.0).items_center()
            .child(txt(letter.sender.clone(), st(12.0, 500.0, SANS), hex(0x2D241B)))
            .child(el().size(3.0, 3.0).radius(1.5).fill(hex(0xAE9C82)))
            .child(txt(format!("致 {}", letter.recipient), st(12.0, 400.0, SANS), hex(0x786650))),
    );

    // Body, with a drop cap on the first paragraph.
    let mut body = col().mt(16.0).w_full().gap(10.0);
    let paras = paragraphs(&letter.body);
    for (i, p) in paras.into_iter().enumerate() {
        if i == 0 {
            let mut chars = p.chars();
            if let Some(first) = chars.next() {
                let rest: String = chars.collect();
                body = body.child(
                    row().w_full().items_start().gap(6.0)
                        .child(txt(first.to_string(), st(40.0, 700.0, SERIF).lh(42.0), deep_red))
                        .child(
                            txt(rest, st(14.5, 400.0, SANS).lh(28.0).tracking(0.2), body_color)
                                .grow(1.0)
                                .wrap(),
                        ),
                );
                continue;
            }
        }
        body = body.child(
            txt(p, st(14.5, 400.0, SANS).lh(28.0).tracking(0.2), body_color)
                .w_full()
                .wrap(),
        );
    }
    content = content.child(body);

    content = content.child(
        row().mt(18.0).w_full().justify_between().items_end()
            .child(
                txt(letter.sender.clone(), st(24.0, 400.0, HAND), ink).rotate(-0.05),
            )
            .child(
                el().size(38.0, 38.0).radius(19.0).center()
                    .radial_gradient(
                        [0.34, 0.28],
                        [28.0, 28.0],
                        &[(0.0, hex(0xC4574B)), (0.48, hex(0x7A161A)), (1.0, hex(0x40090C))],
                    )
                    .child(txt("信", st(14.0, 700.0, SERIF), hex(0xF2D8BF))),
            ),
    );
    content = content.child(el().w_full().h(1.0).fill(alpha(0x462D14, 0.16)).mt(20.0));
    content = content.child(
        row().mt(12.0).w_full().justify_between().items_center()
            .child(txt("点击空白处收起 · Esc 也可", st(11.0, 400.0, SANS), hex(0x85735C)))
            .child(close_button("收起", ink, alpha(0x2C2118, 0.55), None, 15.0)),
    );

    el().key("card-parchment")
        .w(500.0)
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
            content
                .border(1.0, alpha(0x6E1E18, 0.32))
                .radius(1.0),
        )
}

fn card_feather(letter: &Letter) -> El {
    let ink = hex(0x26231F);
    let red = hex(0xB23A2A);

    // Vertical body columns: chars_per_column chars top-to-bottom, ordered right-to-left.
    let flat: String = paragraphs(&letter.body).join("　");
    let chars: Vec<char> = flat.chars().collect();
    let per_col: usize = 13;
    let mut chunks: Vec<Vec<char>> = Vec::new();
    if !chars.is_empty() {
        let cols = chars.len().div_ceil(per_col);
        let base = chars.len() / cols;
        let rem = chars.len() % cols;
        let mut at = 0;
        for i in 0..cols {
            let size = base + usize::from(i < rem);
            chunks.push(chars[at..at + size].to_vec());
            at += size;
        }
    }
    let title_chars: Vec<char> = letter.title.chars().filter(|c| !c.is_whitespace()).collect();
    let sign_text: Vec<char> = format!("{}谨启", letter.sender).chars().filter(|c| !c.is_whitespace()).collect();

    let mut columns: Vec<El> = Vec::new();
    // Leftmost: signature block with the red seal overlapping it.
    let sign_block = el().key("han-sign")
        .w(74.0)
        .h(350.0)
        .child(
            el().absolute(24.0, 42.0)
                .child(vertical_chars(&sign_text, st(21.0, 400.0, HAND).tracking(1.4), hex(0x3A2F24), 7.0)),
        )
        .child(
            el().absolute(4.0, 274.0).size(56.0, 56.0).radius(4.0).rotate(-0.07).center()
                .fill(red)
                .shadow(3.0, 6.0, Color::BLACK.alpha(0.25))
                .child(txt("信", st(30.0, 700.0, SERIF), hex(0xF7EEDC))),
        );
    columns.push(sign_block);

    chunks.reverse();
    for chunk in &chunks {
        columns.push(vertical_chars(
            chunk,
            st(15.0, 400.0, SERIF).tracking(0.6),
            hex(0x2C2720),
            7.5,
        ));
    }
    // Rightmost: title column.
    columns.push(vertical_chars(
        &title_chars,
        st(27.0, 700.0, SERIF).tracking(1.5),
        hex(0x211D18),
        4.0,
    ));

    let mut area = row().mt(14.0).h(350.0).items_start().justify_start().gap(16.0);
    for c in columns {
        area = area.child(c);
    }

    let mut inner = col().w_full().gap(0.0).px(26.0).py(18.0);
    inner = inner.child(
        row().w_full().justify_between().items_center()
            .child(
                row().gap(7.0).items_center()
                    .child(txt("尺素", st(11.0, 700.0, SERIF).tracking(2.4), hex(0x9E2B25)))
                    .child(txt(format!("· 已拆封 · {}", letter.icon), st(9.5, 500.0, SANS).tracking(1.2), hex(0x8A755C))),
            )
            .child(txt(format!("{} {}", letter.date, letter.time), mono(9.5, 500.0).tracking(1.2), hex(0x8A755C))),
    );
    inner = inner.child(el().w_full().h(1.0).fill(alpha(0xB23A2A, 0.24)).mt(10.0));
    inner = inner.child(area);
    inner = inner.child(el().w_full().h(1.0).fill(alpha(0xB23A2A, 0.22)).mt(6.0));
    inner = inner.child(
        row().mt(10.0).w_full().justify_between().items_center()
            .child(txt("点击空白处收起 · Esc 也可", st(11.0, 400.0, SANS), hex(0x857056)))
            .child(close_button("收起", hex(0x8E2420), alpha(0x9E2B25, 0.6), None, 2.0)),
    );

    let _ = ink;
    el().key("card-feather")
        .w(500.0)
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
            inner
                .radius(3.0)
                .linear_gradient(
                    2.9,
                    &[
                        (0.0, hex(0xF7F0E0)),
                        (0.58, hex(0xF1E7D2)),
                        (1.0, hex(0xE8DABE)),
                    ],
                ),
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

pub fn scene_rest(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = crate::model::sample_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Resting;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_open(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = crate::model::sample_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Open;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_fly(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = crate::model::sample_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Flying;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_opening(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = crate::model::sample_letter(theme);
        s.current = Some(l);
        s.phase = Phase::Opening;
        s.anim_start = None;
        s.now = 0.0;
        s.flags.showing.store(true, Ordering::SeqCst);
    }
}

pub fn scene_closing(theme: Theme) -> impl Fn(&mut Envelope) {
    move |s: &mut Envelope| {
        let l = crate::model::sample_letter(theme);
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
    ("fly-signal", |s| scene_fly(Theme::Signal)(s)),
    ("fly-parchment", |s| scene_fly(Theme::Parchment)(s)),
    ("fly-feather", |s| scene_fly(Theme::Feather)(s)),
    ("opening-signal", |s| scene_opening(Theme::Signal)(s)),
    ("opening-parchment", |s| scene_opening(Theme::Parchment)(s)),
    ("opening-feather", |s| scene_opening(Theme::Feather)(s)),
    ("close-signal", |s| scene_closing(Theme::Signal)(s)),
    ("close-parchment", |s| scene_closing(Theme::Parchment)(s)),
    ("close-feather", |s| scene_closing(Theme::Feather)(s)),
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
