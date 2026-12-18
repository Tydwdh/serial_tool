//! Nebula 设计令牌：颜色、字体与基础度量。
//!
//! 所有界面代码只引用这里的语义令牌，禁止在面板里硬编码色值或字号。

#![allow(dead_code)]

use gpui::{Font, FontFallbacks, FontWeight, Rgba, rgb, rgba};

// ── 表面层级 ──────────────────────────────────────────────
pub const BG_APP: u32 = 0x07080C;
pub const BG_RAIL: u32 = 0x0A0C12;
pub const BG_SIDEBAR: u32 = 0x0D1017;
pub const BG_PANEL: u32 = 0x10131C;
pub const BG_ELEVATED: u32 = 0x161A26;
pub const BG_HOVER: u32 = 0x1C2130;
pub const BG_SELECTED: u32 = 0x1E2540;
pub const BG_INPUT: u32 = 0x0B0E15;

// ── 描边 ──────────────────────────────────────────────────
pub const BORDER_SUBTLE: u32 = 0x161A25;
pub const BORDER: u32 = 0x222839;
pub const BORDER_STRONG: u32 = 0x2E3650;

// ── 文字 ──────────────────────────────────────────────────
pub const TEXT_PRIMARY: u32 = 0xEEF1F8;
pub const TEXT_SECONDARY: u32 = 0xA2ABBF;
pub const TEXT_MUTED: u32 = 0x646D82;
pub const TEXT_FAINT: u32 = 0x464E61;

// ── 语义强调色 ────────────────────────────────────────────
pub const ACCENT: u32 = 0x7C8CFF;
pub const ACCENT_SOFT: u32 = 0xA5B0FF;
pub const ACCENT_DEEP: u32 = 0x4B5BE0;
pub const CYAN: u32 = 0x5EEAD4;
pub const GREEN: u32 = 0x3DDC97;
pub const AMBER: u32 = 0xF6C453;
pub const RED: u32 = 0xF87171;
pub const PURPLE: u32 = 0xB18CFF;
pub const PINK: u32 = 0xF472B6;

// ── 透明叠加 ──────────────────────────────────────────────
pub const ACCENT_SOFT_BG: u32 = 0x7C8CFF1F;
pub const CYAN_SOFT_BG: u32 = 0x5EEAD41A;
pub const GREEN_SOFT_BG: u32 = 0x3DDC971A;
pub const AMBER_SOFT_BG: u32 = 0xF6C4531A;
pub const RED_SOFT_BG: u32 = 0xF871711A;
pub const PURPLE_SOFT_BG: u32 = 0xB18CFF1A;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

pub fn a(rgba_hex: u32) -> Rgba {
    rgba(rgba_hex)
}

/// 界面字体：Segoe UI 为主，中文回退到系统 CJK 字体。
pub fn ui_font(weight: FontWeight) -> Font {
    Font {
        family: "Segoe UI".into(),
        fallbacks: Some(FontFallbacks::from_fonts(vec![
            "Microsoft YaHei UI".into(),
            "Microsoft YaHei".into(),
            "PingFang SC".into(),
            "Noto Sans CJK SC".into(),
        ])),
        weight,
        ..Default::default()
    }
}

/// 等宽字体：用于终端、日志与读数。
pub fn mono_font(weight: FontWeight) -> Font {
    Font {
        family: "Cascadia Mono".into(),
        fallbacks: Some(FontFallbacks::from_fonts(vec![
            "Consolas".into(),
            "JetBrains Mono".into(),
            "Microsoft YaHei UI".into(),
        ])),
        weight,
        ..Default::default()
    }
}

pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;
