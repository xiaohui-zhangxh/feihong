//! macOS menu-bar item, icon and dynamic menu for the envelope app.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use rune::{Tray, TrayIcon, TrayItem};

use crate::model::Flags;

/// Template envelope glyph. `lit` adds a filled "lamp" dot with a clear halo in the top-right
/// corner while an AI client is connected to the MCP endpoint.
pub fn tray_icon(lit: bool) -> TrayIcon {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];

    // Envelope outline in a 44×44 template glyph (2× of a 22 pt status item).
    let sdf_round_rect = |x: f32, y: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32| -> f32 {
        let dx = (x - cx).abs() - (hx - r);
        let dy = (y - cy).abs() - (hy - r);
        let ax = dx.max(0.0);
        let ay = dy.max(0.0);
        (ax * ax + ay * ay).sqrt() + dx.max(dy).min(0.0) - r
    };
    let seg_dist = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let (vx, vy) = (bx - ax, by - ay);
        let (wx, wy) = (px - ax, py - ay);
        let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
        let (dx, dy) = (px - (ax + vx * t), py - (ay + vy * t));
        (dx * dx + dy * dy).sqrt()
    };

    for y in 0..SIZE {
        for x in 0..SIZE {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let body = sdf_round_rect(px, py, 22.0, 22.5, 16.5, 11.0, 3.0).abs();
            let body_a = (1.5 - body).clamp(0.0, 1.0);
            let v1 = seg_dist(px, py, 8.2, 14.2, 22.0, 25.0).abs();
            let v2 = seg_dist(px, py, 22.0, 25.0, 35.8, 14.2).abs();
            let flap_a = (1.45 - v1.min(v2)).clamp(0.0, 1.0);
            let seal = (px - 22.0).hypot(py - 25.6);
            let seal_a = (2.9 - seal).clamp(0.0, 1.0);
            let mut cover = body_a.max(flap_a * 0.95).max(seal_a * 0.95);
            if lit {
                let d = (px - 34.5).hypot(py - 9.5);
                if d < 4.6 {
                    cover = 1.0;
                } else if d < 7.0 {
                    cover = 0.0;
                }
            }
            let alpha = (cover * 255.0).round() as u8;
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[255, 255, 255, alpha]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels).template(true)
}

pub fn build_menu(flags: &Flags) -> Vec<TrayItem> {
    let paused = flags.paused();
    let dnd = flags.dnd();
    let tcp_port = flags.tcp_port();
    let mcp_port = flags.mcp_port();
    let tcp_status = if paused {
        "○ 已暂停接收".to_string()
    } else if flags.listening.load(Ordering::SeqCst) {
        format!("● 正在收听 · 127.0.0.1:{tcp_port}")
    } else {
        let err = flags
            .bind_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "正在启动…".to_string());
        format!("✕ {err}")
    };
    let clients = flags.mcp_presence.snapshot();
    let online = clients.iter().filter(|c| c.online).count();
    let lit = flags.mcp_presence.online();
    let mcp_status = if flags.mcp_listening.load(Ordering::SeqCst) {
        if lit {
            format!("● MCP · 已接入 {online} 个 AI 客户端 · 127.0.0.1:{mcp_port}/mcp")
        } else if clients.is_empty() {
            format!("○ MCP · 尚未接入 AI 客户端 · 127.0.0.1:{mcp_port}/mcp")
        } else {
            format!("○ MCP · 暂无在线客户端（共接入过 {} 个）· 127.0.0.1:{mcp_port}/mcp", clients.len())
        }
    } else {
        flags
            .mcp_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| format!("MCP · 127.0.0.1:{mcp_port} 启动中…"))
    };
    let mut items = vec![
        TrayItem::action("status", tcp_status).enabled(false),
        TrayItem::action("mcp_status", mcp_status).enabled(false),
    ];
    if !clients.is_empty() {
        let mut rows: Vec<TrayItem> = clients
            .iter()
            .map(|c| TrayItem::action("mcp_client", format!("  {}", c.label())).enabled(false))
            .collect();
        rows.push(TrayItem::Separator);
        rows.push(TrayItem::action("mcp_hint", "在线 = 最近 60 秒内调用过 MCP").enabled(false));
        items.push(TrayItem::submenu(format!("已接入的 AI 客户端（{}）", clients.len()), rows));
    }
    items.push(TrayItem::Separator);
    items.extend(vec![
        TrayItem::check("pause", "暂停接收信封", paused),
        TrayItem::check("dnd", "免打扰时不接收", dnd),
        TrayItem::Separator,
        TrayItem::submenu(
            "发一封测试信",
            vec![
                TrayItem::action("test:signal", "光讯 · 科技未来"),
                TrayItem::action("test:parchment", "羊皮纸 · 火漆"),
                TrayItem::action("test:feather", "尺素 · 飞鸽传书"),
                TrayItem::Separator,
                TrayItem::action("test:all", "三封连发"),
            ],
        ),
        TrayItem::action("copy_setup", "复制 AI 接入提示词"),
        TrayItem::action("open_setup", "打开 AI 接入说明"),
        TrayItem::Separator,
        TrayItem::action("quit", "退出飞鸿"),
    ]);
    items
}

pub fn refresh(tray_slot: &Arc<Mutex<Option<Tray>>>, flags: &Flags) {
    if let Ok(guard) = tray_slot.lock() {
        if let Some(tray) = guard.as_ref() {
            let lit = flags.mcp_presence.online();
            if flags.icon_lit.swap(lit, Ordering::SeqCst) != lit {
                if let Err(err) = tray.set_icon(tray_icon(lit)) {
                    eprintln!("feihong: set_icon failed: {err}");
                }
            }
            tray.set_menu(build_menu(flags));
            tray.set_tooltip(if flags.dnd() {
                "飞鸿 · 免打扰时不接收".to_string()
            } else if flags.paused() {
                "飞鸿 · 已暂停接收".to_string()
            } else {
                format!("飞鸿 · 127.0.0.1:{}", flags.tcp_port())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(items: &[TrayItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                TrayItem::Action { label, .. } => label.clone(),
                TrayItem::Check { label, .. } => label.clone(),
                TrayItem::Submenu { label, .. } => format!("{label} >"),
                TrayItem::KeyEquivalent { item, .. } => match item.as_ref() {
                    TrayItem::Action { label, .. } | TrayItem::Check { label, .. } => label.clone(),
                    _ => String::new(),
                },
                _ => "---".to_string(),
            })
            .collect()
    }

    #[test]
    fn menu_matches_the_requested_items() {
        let flags = Flags::new();
        flags.mcp_listening.store(true, Ordering::SeqCst);
        let labels = labels(&build_menu(&flags));
        assert!(labels.iter().any(|l| l == "免打扰时不接收"), "{labels:?}");
        assert!(labels.iter().any(|l| l.contains("○ MCP")), "{labels:?}");
        assert!(labels.iter().any(|l| l == "复制 AI 接入提示词"), "{labels:?}");
        assert!(labels.iter().any(|l| l == "打开 AI 接入说明"), "{labels:?}");
        assert!(!labels.iter().any(|l| l.contains("复制收听地址")), "{labels:?}");
        assert!(!labels.iter().any(|l| l.contains("暂存")), "{labels:?}");
        assert!(!labels.iter().any(|l| l.contains("接入地址")), "{labels:?}");
    }

    #[test]
    fn menu_shows_connected_client_count_when_lit() {
        let flags = Flags::new();
        flags.mcp_listening.store(true, Ordering::SeqCst);
        flags.mcp_presence.hello("OpenCode", "2.6.7");
        flags.mcp_presence.hello("Claude", "1.2");
        let menu_labels = labels(&build_menu(&flags));
        assert!(
            menu_labels.iter().any(|l| l.contains("● MCP · 已接入 2 个 AI 客户端")),
            "{menu_labels:?}"
        );
        assert!(
            menu_labels.iter().any(|l| l.starts_with("已接入的 AI 客户端（2）")),
            "{menu_labels:?}"
        );
        let m = build_menu(&flags);
        let sub = m
            .iter()
            .find_map(|i| match i {
                TrayItem::Submenu { items, .. } => Some(items.clone()),
                _ => None,
            })
            .unwrap();
        let row_labels = labels(&sub).join(" | ");
        assert!(row_labels.contains("OpenCode 2.6.7"), "{row_labels}");
        assert!(row_labels.contains("Claude 1.2"), "{row_labels}");
    }

    #[test]
    fn icon_differs_between_idle_and_lit() {
        let a = format!("{:?}", tray_icon(false));
        let b = format!("{:?}", tray_icon(true));
        assert_ne!(a, b);
    }
}
