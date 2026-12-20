//! 配色・フォント・テーマ（Apple の HIG / apple-design-skill のトークンに準拠）
//!
//! ライト: grouped #F2F2F7 / cell #FFFFFF / label #000 / secondary label ≒ rgba(60,60,67,.73)
//! ダーク: grouped #000000 / cell #1C1C1E / label #FFF / secondary label ≒ rgba(235,235,245,.6)
//! アクセント色は白文字とのコントラスト 4.5:1 以上になる塗り色・文字色を別に持つ。

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Visuals};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "自動",
            ThemeMode::Light => "ライト",
            ThemeMode::Dark => "ダーク",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Accent {
    #[default]
    Pink,
    Blue,
    Purple,
    Mint,
    Orange,
}

impl Accent {
    pub const ALL: [Accent; 5] = [Accent::Pink, Accent::Blue, Accent::Purple, Accent::Mint, Accent::Orange];

    pub fn label(self) -> &'static str {
        match self {
            Accent::Pink => "ピンク",
            Accent::Blue => "ブルー",
            Accent::Purple => "パープル",
            Accent::Mint => "ミント",
            Accent::Orange => "オレンジ",
        }
    }

    /// (アクセント, 塗り(白文字 4.5:1 以上), 文字色(背景に対し 4.5:1 以上))
    fn colors(self, dark: bool) -> (Color32, Color32, Color32) {
        let h = |x: u32| Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8);
        match (self, dark) {
            (Accent::Pink, false) => (h(0xFF2D55), h(0xDE274A), h(0xDE274A)),
            (Accent::Pink, true) => (h(0xFF375F), h(0xDB2F52), h(0xFF375F)),
            (Accent::Blue, false) => (h(0x007AFF), h(0x0071EC), h(0x0062CE)),
            (Accent::Blue, true) => (h(0x0A84FF), h(0x0974DF), h(0x3F9EFF)),
            (Accent::Purple, false) => (h(0xAF52DE), h(0xA44DD1), h(0xA44DD1)),
            (Accent::Purple, true) => (h(0xBF5AF2), h(0xA44DD0), h(0xBF5AF2)),
            (Accent::Mint, false) => (h(0x00C7BE), h(0x00837D), h(0x00837D)),
            (Accent::Mint, true) => (h(0x63E6E2), h(0x367E7C), h(0x63E6E2)),
            (Accent::Orange, false) => (h(0xFF9500), h(0xAB6400), h(0xAB6400)),
            (Accent::Orange, true) => (h(0xFF9F0A), h(0xA66706), h(0xFF9F0A)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// ウィンドウ（systemGroupedBackground）
    pub bg: Color32,
    /// サイドバー
    pub sidebar: Color32,
    /// カード（secondarySystemGroupedBackground）
    pub cell: Color32,
    /// セグメントの選択部分など
    pub elevated: Color32,
    /// 入力欄の背景
    pub field: Color32,
    pub label: Color32,
    pub label2: Color32,
    pub label3: Color32,
    pub separator: Color32,
    /// 控えめなコントロールの塗り（fill-2）
    pub fill: Color32,
    pub fill_hover: Color32,
    pub fill_press: Color32,
    /// スイッチ OFF のトラック
    pub switch_off: Color32,
    pub accent: Color32,
    pub accent_fill: Color32,
    pub accent_text: Color32,
    /// アクセントを薄くした背景
    pub accent_soft: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub danger: Color32,
    pub danger_text: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub stripe: Color32,
    pub shadow: Color32,
}

fn rgb(x: u32) -> Color32 {
    Color32::from_rgb((x >> 16) as u8, (x >> 8) as u8, x as u8)
}

/// ガンマ空間で事前乗算した半透明色（egui の from_rgba_unmultiplied は線形空間で乗算するため明るくなりすぎる）
pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let m = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(r), m(g), m(b), a)
}

fn with_alpha(c: Color32, a: u8) -> Color32 {
    rgba(c.r(), c.g(), c.b(), a)
}

pub fn palette(dark: bool, accent: Accent) -> Palette {
    let (a, af, at) = accent.colors(dark);
    if dark {
        Palette {
            dark,
            bg: rgb(0x000000),
            sidebar: rgb(0x111113),
            cell: rgb(0x1C1C1E),
            elevated: rgb(0x636366),
            field: rgb(0x2C2C2E),
            label: rgb(0xFFFFFF),
            label2: rgb(0x98989F),
            label3: rgb(0x5A5A5F),
            separator: rgb(0x38383A),
            fill: rgba(120, 120, 128, 61),
            fill_hover: rgba(120, 120, 128, 82),
            fill_press: rgba(120, 120, 128, 110),
            switch_off: rgb(0x39393D),
            accent: a,
            accent_fill: af,
            accent_text: at,
            accent_soft: with_alpha(a, 46),
            success: rgb(0x30D158),
            success_soft: with_alpha(rgb(0x30D158), 40),
            danger: rgb(0xFF453A),
            danger_text: rgb(0xFF6961),
            danger_soft: with_alpha(rgb(0xFF453A), 40),
            warning: rgb(0xFF9F0A),
            stripe: rgba(255, 255, 255, 8),
            shadow: Color32::from_black_alpha(140),
        }
    } else {
        Palette {
            dark,
            bg: rgb(0xF2F2F7),
            sidebar: rgb(0xEBEBF0),
            cell: rgb(0xFFFFFF),
            elevated: rgb(0xFFFFFF),
            field: rgb(0xF2F2F7),
            label: rgb(0x000000),
            label2: rgb(0x6C6C70),
            label3: rgb(0xAEAEB2),
            separator: rgb(0xD8D8DC),
            fill: rgba(120, 120, 128, 31),
            fill_hover: rgba(120, 120, 128, 46),
            fill_press: rgba(120, 120, 128, 66),
            switch_off: rgb(0xE5E5EA),
            accent: a,
            accent_fill: af,
            accent_text: at,
            accent_soft: with_alpha(a, 30),
            success: rgb(0x34C759),
            success_soft: with_alpha(rgb(0x34C759), 32),
            danger: rgb(0xFF3B30),
            danger_text: rgb(0xD70015),
            danger_soft: with_alpha(rgb(0xFF3B30), 26),
            warning: rgb(0xFF9500),
            stripe: rgba(0, 0, 0, 7),
            shadow: Color32::from_black_alpha(22),
        }
    }
}

pub const BOLD: &str = "bold";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// 文字サイズ（macOS のテキストスタイルを Windows 向けに少し大きく）
pub mod size {
    pub const LARGE_TITLE: f32 = 26.0;
    pub const TITLE: f32 = 20.0;
    pub const HEADLINE: f32 = 14.0;
    pub const BODY: f32 = 14.0;
    pub const CALLOUT: f32 = 13.0;
    pub const CAPTION: f32 = 11.5;
}

fn load_font(candidates: &[(&str, u32)]) -> Option<FontData> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    for (file, index) in candidates {
        let p = PathBuf::from(&windir).join("Fonts").join(file);
        if let Ok(bytes) = std::fs::read(&p) {
            let mut fd = FontData::from_owned(bytes);
            fd.index = *index;
            return Some(fd);
        }
    }
    None
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let defaults: Vec<String> = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    // BIZ UDPゴシック（読みやすく、やわらかい印象）→ 游ゴシック → メイリオ
    if let Some(fd) = load_font(&[("BIZ-UDGothicR.ttc", 1), ("YuGothM.ttc", 0), ("meiryo.ttc", 0)]) {
        fonts.font_data.insert("jp".into(), Arc::new(fd));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "jp".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("jp".into());
    }
    let mut bold_family = Vec::new();
    if let Some(fd) = load_font(&[("BIZ-UDGothicB.ttc", 1), ("YuGothB.ttc", 0), ("meiryob.ttc", 0)]) {
        fonts.font_data.insert("jp_bold".into(), Arc::new(fd));
        bold_family.push("jp_bold".to_string());
    }
    bold_family.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or(defaults));
    fonts.families.insert(FontFamily::Name(BOLD.into()), bold_family);
    ctx.set_fonts(fonts);

    ctx.style_mut(|style| {
        style.text_styles.insert(TextStyle::Small, regular(size::CAPTION));
        style.text_styles.insert(TextStyle::Body, regular(size::BODY));
        style.text_styles.insert(TextStyle::Button, regular(size::BODY));
        style.text_styles.insert(TextStyle::Heading, bold(size::TITLE));
        style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.0));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size = egui::vec2(40.0, 26.0);
        style.spacing.slider_width = 150.0;
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.window_margin = egui::Margin::same(16);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = true;
        style.animation_time = 0.18;
    });
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.cell;
    v.window_stroke = Stroke::new(1.0, p.separator);
    v.window_corner_radius = CornerRadius::same(14);
    v.menu_corner_radius = CornerRadius::same(10);
    v.window_shadow = Shadow { offset: [0, 10], blur: 28, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: p.shadow };
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.stripe;
    v.code_bg_color = p.fill;
    v.hyperlink_color = p.accent_text;
    v.warn_fg_color = p.warning;
    v.error_fg_color = p.danger_text;
    v.selection.bg_fill = with_alpha(p.accent, if p.dark { 90 } else { 70 });
    v.selection.stroke = Stroke::new(1.0, p.accent_text);
    v.text_cursor.stroke = Stroke::new(2.0, p.accent);
    v.slider_trailing_fill = true;
    v.striped = false;
    v.button_frame = true;
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.cell;
    w.noninteractive.weak_bg_fill = p.cell;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.label);
    w.noninteractive.corner_radius = CornerRadius::same(10);

    w.inactive.bg_fill = p.fill;
    w.inactive.weak_bg_fill = p.fill;
    w.inactive.bg_stroke = Stroke::NONE;
    w.inactive.fg_stroke = Stroke::new(1.0, p.label);
    w.inactive.corner_radius = CornerRadius::same(8);
    w.inactive.expansion = 0.0;

    w.hovered.bg_fill = p.fill_hover;
    w.hovered.weak_bg_fill = p.fill_hover;
    w.hovered.bg_stroke = Stroke::NONE;
    w.hovered.fg_stroke = Stroke::new(1.5, p.label);
    w.hovered.corner_radius = CornerRadius::same(8);
    w.hovered.expansion = 0.0;

    w.active.bg_fill = p.fill_press;
    w.active.weak_bg_fill = p.fill_press;
    w.active.bg_stroke = Stroke::NONE;
    w.active.fg_stroke = Stroke::new(1.5, p.label);
    w.active.corner_radius = CornerRadius::same(8);
    w.active.expansion = 0.0;

    w.open.bg_fill = p.fill;
    w.open.weak_bg_fill = p.fill_hover;
    w.open.bg_stroke = Stroke::NONE;
    w.open.fg_stroke = Stroke::new(1.0, p.label);
    w.open.corner_radius = CornerRadius::same(8);

    ctx.set_visuals(v);
}
