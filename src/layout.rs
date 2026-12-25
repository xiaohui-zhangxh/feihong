//! Content-aware sizing for the opened cards.
//!
//! A short note keeps the original resting width, a long letter widens toward a reading
//! measure that keeps it off the screen edges, and no card grows taller than the display:
//! anything taller scrolls inside the card while its header and footer stay put.

use crate::model::{Letter, Theme};
use crate::richtext::{self, Rich};

/// Smallest card height we allow even on a tiny window.
pub const MIN_CARD_H: f32 = 300.0;

/// Horizontal breathing room between an opened card and the screen edges.
pub fn side_margin(vw: f32) -> f32 {
    (vw * 0.045).clamp(24.0, 64.0)
}

/// Vertical breathing room (clears the menu bar and the Dock).
pub fn edge_margin(vh: f32) -> f32 {
    (vh * 0.055).clamp(28.0, 72.0)
}

/// Inset from the display edges for a card / envelope anchored to a corner: close enough
/// to read as a corner, far enough to clear the menu bar, Dock and rounded display corners.
pub fn corner_margin(vw: f32, vh: f32) -> (f32, f32) {
    ((vw * 0.03).clamp(24.0, 48.0), (vh * 0.05).clamp(40.0, 56.0))
}

/// Tallest an opened card may ever be at this window height.
pub fn max_card_height(vh: f32) -> f32 {
    (vh - 2.0 * edge_margin(vh)).max(MIN_CARD_H)
}

/// Widest an opened card may ever be at this window width.
pub fn max_card_width(vw: f32) -> f32 {
    (vw - 2.0 * side_margin(vw)).max(300.0)
}

/// Width / height cap / scroll need for a horizontal reading card (`signal`, `parchment`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardPlan {
    pub width: f32,
    pub max_height: f32,
    /// Estimated that the body is taller than the viewport allows, so the footer hint
    /// mentions scrolling (the viewport itself is always scrollable).
    pub scrolls: bool,
    /// Estimated natural height before the viewport cap (used to aim the closing effects).
    pub natural_height: f32,
    /// First-pass header / footer heights before the view can measure the real ones.
    pub header_est: f32,
    pub footer_est: f32,
    /// Height available to the card's inner surface (max height minus outer padding / frames).
    pub inner_max: f32,
}

struct Metrics {
    min_w: f32,
    max_w: f32,
    /// Width taken by padding, borders and the content's horizontal padding.
    chrome_x: f32,
    title_size: f32,
    title_lh: f32,
    body_size: f32,
    body_lh: f32,
    para_gap: f32,
    /// Vertical chrome above / below the body inside the scroll area.
    header_base: f32,
    scroll_top: f32,
    sign_block: f32,
    footer: f32,
    /// First paragraph flows around a drop cap, costing extra text width on its first lines.
    dropcap: f32,
    /// Vertical space taken by the card's outer padding and border frames.
    chrome_y: f32,
}

fn metrics(theme: Theme) -> Metrics {
    match theme {
        Theme::Parchment => Metrics {
            min_w: 500.0,
            max_w: 720.0,
            chrome_x: 104.0,
            title_size: 29.0,
            title_lh: 39.0,
            body_size: 14.5,
            body_lh: 29.0,
            para_gap: 11.0,
            header_base: 118.0,
            scroll_top: 17.0,
            sign_block: 62.0,
            footer: 88.0,
            dropcap: 150.0,
            chrome_y: 36.0,
        },
        _ => Metrics {
            min_w: 520.0,
            max_w: 760.0,
            chrome_x: 83.0,
            title_size: 27.0,
            title_lh: 37.0,
            body_size: 14.5,
            body_lh: 28.0,
            para_gap: 10.0,
            header_base: 114.0,
            scroll_top: 20.0,
            sign_block: 60.0,
            footer: 98.0,
            dropcap: 0.0,
            chrome_y: 3.0,
        },
    }
}

/// Text width in "CJK character" units: a full-width character is 1, ASCII about half.
pub fn text_units(text: &str) -> f32 {
    text.chars()
        .map(|c| {
            if c.is_whitespace() {
                0.3
            } else if c.is_ascii() {
                0.56
            } else {
                1.0
            }
        })
        .sum()
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn round_half(v: f32) -> f32 {
    (v * 2.0).round() / 2.0
}

fn parsed_paragraphs(body: &str) -> Vec<Rich> {
    richtext::paragraphs(body).into_iter().map(richtext::parse).collect()
}

/// Plan a `signal` / `parchment` card for this letter and window size.
pub fn horizontal_plan(theme: Theme, letter: &Letter, vw: f32, vh: f32) -> CardPlan {
    let m = metrics(theme);
    let cap = m.max_w.min(max_card_width(vw)).max(m.min_w.min(vw - 48.0).max(300.0));
    let min_w = m.min_w.min(cap);

    let title = richtext::parse(&letter.title);
    let title_units = text_units(&title.text);
    let title_chars = title.text.chars().count() as f32;
    let paras = parsed_paragraphs(&letter.body);

    let mut body_units = 0.0f32;
    let mut raw_link_px = 0.0f32;
    for r in &paras {
        body_units += text_units(&r.text);
        for l in &r.links {
            if !l.labeled {
                let chars = r.text[l.start..l.end].chars().count() as f32;
                raw_link_px = raw_link_px.max(chars * m.body_size * 0.56 + 18.0);
            }
        }
    }

    // Reading load: a long body or a long title earns more width, up to the theme's cap.
    let load = body_units + title_units * 1.5;
    let t = smooth(90.0, 300.0, load);
    let mut width = min_w + (cap - min_w) * t;
    if title_chars > 0.0 {
        // Keep a long title to roughly two lines at full width.
        let want_inner = title_units * m.title_size / 2.15;
        width = width.max(m.chrome_x + want_inner);
    }
    if raw_link_px > 0.0 {
        // A raw URL should not have to break mid-address if a modestly wider card avoids it.
        width = width.max(m.chrome_x + raw_link_px);
    }
    let width = round_half(width.clamp(min_w, cap));
    let inner = (width - m.chrome_x).max(80.0);
    let max_h = max_card_height(vh);

    // Rough height estimate only decides whether the footer hint mentions scrolling.
    let title_lines = if title_chars <= 0.0 {
        1.0
    } else {
        ((title_units * m.title_size * 1.02 / inner).ceil()).max(1.0)
    };
    let mut body_h = 0.0f32;
    for (i, r) in paras.iter().enumerate() {
        let extra = if i == 0 { m.dropcap } else { 0.0 };
        let px = text_units(&r.text) * m.body_size + extra;
        let lines = (px / inner).ceil().max(1.0);
        if i > 0 {
            body_h += m.para_gap;
        }
        body_h += lines * m.body_lh;
    }
    let body_h = if paras.is_empty() { 0.0 } else { body_h };
    let natural = m.header_base
        + title_lines * m.title_lh
        + m.scroll_top
        + body_h
        + m.sign_block
        + m.footer;
    let scrolls = natural > max_h - 4.0;
    let header_est = m.header_base + title_lines * m.title_lh;

    CardPlan {
        width,
        max_height: max_h,
        scrolls,
        natural_height: natural.min(max_h),
        header_est,
        footer_est: m.footer,
        inner_max: (max_h - m.chrome_y).max(200.0),
    }
}

// ---------------------------------------------------------------------------
// 尺素 (feather): vertical columns that grow taller, then wider, then scroll
// ---------------------------------------------------------------------------

/// Characters of 15.5 pt Feihong Kai (line box 19.375) plus the 7 pt gap.
pub const FEA_BODY_STEP: f32 = 26.375;
/// Characters of 30 pt Ma Shan Zheng (line box 37.5) plus the 4 pt gap.
pub const FEA_TITLE_STEP: f32 = 41.5;
pub const FEA_BASE_AREA_H: f32 = 350.0;
pub const FEA_BODY_PER_COL: usize = 13;
pub const FEA_TITLE_PER_COL: usize = 8;
pub const FEA_SIGN_W: f32 = 76.0;
pub const FEA_BODY_COL_W: f32 = 36.0;
pub const FEA_TITLE_COL_W: f32 = 44.0;
/// Card padding (1 pt each side) + inner horizontal padding (26 pt each side).
pub const FEA_CHROME_X: f32 = 54.0;
/// Header, rules and footer outside the columns area and the link notes.
pub const FEA_CHROME_Y: f32 = 131.0;
pub const FEA_MIN_W: f32 = 500.0;
pub const FEA_MAX_W: f32 = 1000.0;

/// One cell of the vertical body; `link` cells are painted vermilion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VChar {
    pub ch: char,
    pub link: bool,
}

/// A link listed under 笺注 for a vertical letter.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub num: usize,
    pub marker: char,
    pub label: Option<String>,
    pub url: String,
}

impl Note {
    /// Row text shown in 笺注: `label · url` for Markdown links, otherwise the URL.
    pub fn text(&self) -> String {
        match &self.label {
            Some(label) if !label.is_empty() => format!("{label} · {}", self.url),
            _ => self.url.clone(),
        }
    }

    /// Badge text used in the notes list.
    pub fn badge(&self) -> String {
        if self.num < 10 {
            self.marker.to_string()
        } else {
            format!("({})", self.num + 1)
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FeatherText {
    pub cells: Vec<VChar>,
    pub notes: Vec<Note>,
    pub title: String,
}

fn marker_char(idx: usize) -> char {
    const MARKS: [char; 10] = ['①', '②', '③', '④', '⑤', '⑥', '⑦', '⑧', '⑨', '⑩'];
    MARKS.get(idx).copied().unwrap_or('注')
}

/// Turn the body into vertical cells. Bare URLs become a marker (①) and Markdown links keep
/// their label followed by the marker; both land in the notes list so every link stays
/// readable and clickable in horizontal type.
pub fn feather_text(letter: &Letter) -> FeatherText {
    let title = richtext::parse(&letter.title)
        .text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>();

    let mut cells = Vec::new();
    let mut notes: Vec<Note> = Vec::new();
    for (pi, para) in richtext::paragraphs(&letter.body).into_iter().enumerate() {
        if pi > 0 {
            cells.push(VChar { ch: '　', link: false });
        }
        let rich = richtext::parse(para);
        let text = rich.text.as_str();
        let mut cursor = 0usize;
        for l in &rich.links {
            for ch in text[cursor..l.start].chars() {
                cells.push(VChar { ch, link: false });
            }
            let shown = &text[l.start..l.end];
            let num = notes.len();
            let marker = marker_char(num);
            if l.labeled {
                for ch in shown.chars() {
                    cells.push(VChar { ch, link: true });
                }
                cells.push(VChar { ch: marker, link: true });
                notes.push(Note { num, marker, label: Some(shown.trim().to_string()), url: l.url.clone() });
            } else {
                cells.push(VChar { ch: marker, link: true });
                notes.push(Note { num, marker, label: None, url: l.url.clone() });
            }
            cursor = l.end;
        }
        for ch in text[cursor..].chars() {
            cells.push(VChar { ch, link: false });
        }
    }
    FeatherText { cells, notes, title }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeatherPlan {
    pub width: f32,
    pub max_height: f32,
    pub area_h: f32,
    pub per_col: usize,
    pub title_per_col: usize,
    pub body_cols: usize,
    pub title_cols: usize,
    /// Natural width of the columns (sign + body + title columns).
    pub total_w: f32,
    /// Columns are wider than the card: the column area scrolls sideways.
    pub h_scroll: bool,
    /// Notes (plus columns) are taller than the card allows: the middle scrolls down.
    pub v_scroll: bool,
    /// Estimated natural height before the viewport cap.
    pub natural_height: f32,
}

impl FeatherPlan {
    pub fn scrolls(&self) -> bool {
        self.h_scroll || self.v_scroll
    }
}

fn notes_height_est(notes: &[Note], text_w: f32) -> f32 {
    if notes.is_empty() {
        return 0.0;
    }
    // rule + gap + heading + gap, then one or more wrapped lines per link
    let mut h = 14.0 + 1.0 + 8.0 + 16.0 + 6.0;
    let text_w = text_w.max(120.0);
    for note in notes {
        let px = text_units(&note.text()) * 11.5;
        let lines = (px / text_w).ceil().max(1.0);
        h += lines * 17.0 + 5.0;
    }
    h
}

/// Plan a 尺素 card: keep the resting 500 pt width by letting columns grow taller first,
/// widen only when the height budget is used up, and scroll the column area sideways if
/// the content still needs more columns than the screen can show.
pub fn feather_plan(text: &FeatherText, vw: f32, vh: f32) -> FeatherPlan {
    let max_h = max_card_height(vh);
    let cap = max_card_width(vw).min(FEA_MAX_W);
    let min_w = FEA_MIN_W.min(cap);
    let body_len = text.cells.len();
    let title_len = text.title.chars().count();

    let notes_h = notes_height_est(&text.notes, (cap - FEA_CHROME_X - 24.0).max(120.0));
    let max_area_h = (max_h - FEA_CHROME_Y - notes_h).max(FEA_BASE_AREA_H);
    // area_h(n) = n * step + 8 for n > 13; keep that inside the height budget.
    let per_col_max = (((max_area_h - 8.0) / FEA_BODY_STEP).floor() as usize).max(FEA_BODY_PER_COL);

    let geom = |n: usize| -> (f32, usize, usize, usize, f32) {
        let area_h = if n <= FEA_BODY_PER_COL {
            FEA_BASE_AREA_H
        } else {
            (n as f32 * FEA_BODY_STEP + 8.0).max(FEA_BASE_AREA_H)
        };
        let title_per_col = (((area_h + 4.0) / FEA_TITLE_STEP).floor() as usize).clamp(FEA_TITLE_PER_COL, 20);
        let body_cols = if body_len == 0 { 0 } else { body_len.div_ceil(n) };
        let title_cols = if title_len == 0 { 0 } else { title_len.div_ceil(title_per_col) };
        let total_w = FEA_SIGN_W + body_cols as f32 * FEA_BODY_COL_W + title_cols as f32 * FEA_TITLE_COL_W;
        (area_h, title_per_col, body_cols, title_cols, total_w)
    };

    // First choice: the shortest columns that still fit the resting width.
    let mut chosen = None;
    for n in FEA_BODY_PER_COL..=per_col_max {
        let g = geom(n);
        if g.4 + FEA_CHROME_X <= min_w {
            chosen = Some((n, g));
            break;
        }
    }
    // Otherwise use the tallest columns the height budget allows (the narrowest layout).
    let (per_col, (area_h, title_per_col, body_cols, title_cols, total_w)) = match chosen {
        Some((n, g)) => (n, g),
        None => (per_col_max, geom(per_col_max)),
    };

    let want_w = total_w + FEA_CHROME_X;
    let width = round_half(want_w.clamp(min_w, cap.max(min_w)));
    let h_scroll = want_w > cap + 0.5;
    let v_scroll = area_h + notes_h + FEA_CHROME_Y > max_h + 0.5;
    let natural_height = (area_h + notes_h + FEA_CHROME_Y).min(max_h);

    FeatherPlan {
        width,
        max_height: max_h,
        area_h,
        per_col,
        title_per_col,
        body_cols,
        title_cols,
        total_w,
        h_scroll,
        v_scroll,
        natural_height,
    }
}

/// Fallback used by `closing_*` when only the card's bounds are needed.
pub fn card_plan(letter: &Letter, vw: f32, vh: f32) -> CardPlan {
    match letter.theme {
        Theme::Feather => {
            let plan = feather_plan(&feather_text(letter), vw, vh);
            CardPlan {
                width: plan.width,
                max_height: plan.max_height,
                scrolls: plan.scrolls(),
                natural_height: plan.natural_height,
                header_est: 0.0,
                footer_est: 0.0,
                inner_max: (plan.max_height - 2.0).max(200.0),
            }
        }
        _ => horizontal_plan(letter.theme, letter, vw, vh),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::sample_letter;

    fn letter(theme: Theme, title: &str, body: &str) -> Letter {
        let mut l = sample_letter(theme);
        l.title = title.to_string();
        l.body = body.to_string();
        l
    }

    #[test]
    fn short_notes_keep_the_resting_width() {
        for theme in [Theme::Signal, Theme::Parchment] {
            let plan = horizontal_plan(theme, &sample_letter(theme), 1728.0, 1117.0);
            let want = if theme == Theme::Signal { 520.0 } else { 500.0 };
            assert_eq!(plan.width, want, "{theme:?}");
            assert!(!plan.scrolls);
            assert!(plan.max_height < 1117.0 && plan.max_height > 900.0);
        }
    }

    #[test]
    fn long_letters_widen_but_stay_inside_the_screen() {
        let body = "这是一段很长的正文，用来确认卡片会随着内容变多而适当变宽。".repeat(45);
        for theme in [Theme::Signal, Theme::Parchment] {
            let l = letter(theme, "一个相当长的标题，确认标题也会把卡片撑宽一点", &body);
            let wide = horizontal_plan(theme, &l, 1728.0, 1117.0);
            let want_max = if theme == Theme::Signal { 760.0 } else { 720.0 };
            assert_eq!(wide.width, want_max, "{theme:?}");
            assert!(wide.scrolls, "{theme:?} long body should ask for scrolling");
            // On a narrower window the card shrinks to fit the screen.
            let narrow = horizontal_plan(theme, &l, 800.0, 700.0);
            assert!(narrow.width <= max_card_width(800.0) + 0.01);
            assert_eq!(narrow.max_height, max_card_height(700.0));
            assert!(narrow.max_height <= 700.0 - 2.0 * 28.0 + 0.01);
        }
    }

    #[test]
    fn width_grows_with_content_between_min_and_max() {
        for theme in [Theme::Signal, Theme::Parchment] {
            let short = horizontal_plan(theme, &sample_letter(theme), 1728.0, 1117.0).width;
            let mid = horizontal_plan(theme, &letter(theme, "中等长度的一封信", &"内容适中。".repeat(30)), 1728.0, 1117.0).width;
            let long = horizontal_plan(theme, &letter(theme, "很长的信", &"内容很多。".repeat(100)), 1728.0, 1117.0).width;
            assert!(short < mid && mid < long, "{theme:?}: {short} < {mid} < {long}");
        }
    }

    #[test]
    fn raw_url_keeps_enough_room_on_one_line() {
        let url = "https://www.microsoft.com/en-us/haxtoolkit/ai-guidelines/";
        let l = letter(Theme::Parchment, "来源", &format!("来源：{url}"));
        let plan = horizontal_plan(Theme::Parchment, &l, 1728.0, 1117.0);
        let inner = plan.width - 104.0;
        let url_px = url.chars().count() as f32 * 14.5 * 0.56;
        assert!(inner >= url_px, "inner {inner} should fit url {url_px}");
    }

    #[test]
    fn feather_short_note_matches_the_resting_card() {
        let l = sample_letter(Theme::Feather);
        let text = feather_text(&l);
        let plan = feather_plan(&text, 1728.0, 1117.0);
        assert_eq!(plan.width, 500.0);
        assert_eq!(plan.area_h, 350.0);
        assert_eq!(plan.per_col, 13);
        assert_eq!(plan.title_per_col, 8);
        assert!(!plan.h_scroll && !plan.v_scroll);
        assert_eq!(text.notes.len(), 0);
    }

    #[test]
    fn feather_body_grows_taller_columns_before_widening() {
        let l = letter(Theme::Feather, "长笺", &"山居无事，煮茶读书，候君一叙。".repeat(10));
        let text = feather_text(&l);
        let plan = feather_plan(&text, 1728.0, 1117.0);
        assert_eq!(plan.width, 500.0, "still fits the resting width by using taller columns");
        assert!(plan.per_col > 13);
        assert!(plan.area_h > 350.0);
        assert!(plan.area_h + FEA_CHROME_Y <= plan.max_height + 0.01);
        assert!(plan.body_cols as f32 * FEA_BODY_COL_W <= plan.total_w);
        assert!(!plan.h_scroll);
    }

    #[test]
    fn feather_very_long_body_widens_then_scrolls_horizontally() {
        let l = letter(Theme::Feather, "极长的信", &"内容很多。".repeat(120));
        let text = feather_text(&l);
        let wide = feather_plan(&text, 1728.0, 1117.0);
        assert!(wide.width > 500.0);
        assert!(wide.area_h + FEA_CHROME_Y <= wide.max_height + 0.01);
        // Far more text than any column budget can show: bounded width, horizontal scroll on.
        let huge = letter(Theme::Feather, "极长的信", &"内容很多。".repeat(600));
        let text = feather_text(&huge);
        let p = feather_plan(&text, 1728.0, 1117.0);
        assert!(p.h_scroll);
        assert_eq!(p.width, FEA_MAX_W);
        assert!(p.total_w + FEA_CHROME_X > p.width);
        // On a small window the card still fits inside the screen bounds.
        let small = feather_plan(&feather_text(&letter(Theme::Feather, "长笺", &"山居无事。".repeat(30))), 1280.0, 700.0);
        assert!(small.width <= max_card_width(1280.0) + 0.01);
        assert!(small.max_height <= 700.0);
    }

    #[test]
    fn feather_links_become_markers_and_notes() {
        let l = letter(
            Theme::Feather,
            "尺素一则",
            "读了 [Polaris 文档](https://polaris.shopify.com) 与 https://www.shapeof.ai 。",
        );
        let text = feather_text(&l);
        assert_eq!(text.notes.len(), 2);
        assert_eq!(text.notes[0].label.as_deref(), Some("Polaris 文档"));
        assert_eq!(text.notes[0].url, "https://polaris.shopify.com");
        assert_eq!(text.notes[0].text(), "Polaris 文档 · https://polaris.shopify.com");
        assert_eq!(text.notes[1].text(), "https://www.shapeof.ai");
        let shown: String = text.cells.iter().map(|c| c.ch).collect();
        assert_eq!(shown, "读了 Polaris 文档① 与 ② 。");
        assert_eq!(text.cells.iter().filter(|c| c.link).count(), "Polaris 文档①".chars().count() + 1);
    }
}

