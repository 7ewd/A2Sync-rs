//! Apple 風のコンポーネント（カード、グループ化した行、スイッチ、セグメント、ボタンなど）

use super::theme::{bold, regular, size, Palette};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Frame, Layout, Margin, Rect, Response, RichText, Sense, Shadow, Shape, Stroke, Ui, WidgetInfo, WidgetType};

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

fn shade(c: Color32, amount: f32) -> Color32 {
    if amount >= 0.0 {
        lerp_color(c, Color32::WHITE, amount)
    } else {
        lerp_color(c, Color32::BLACK, -amount)
    }
}

/// カード（角丸 14、ライトでは柔らかい影）
pub fn card_frame(p: &Palette) -> Frame {
    Frame::new()
        .fill(p.cell)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(14, 10))
        .shadow(if p.dark { Shadow::NONE } else { Shadow { offset: [0, 1], blur: 6, spread: 0, color: p.shadow } })
}

/// セクション見出し + カード
pub fn section<R>(ui: &mut Ui, p: &Palette, title: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(RichText::new(title).font(bold(size::CAPTION)).color(p.label2));
    });
    ui.add_space(2.0);
    let r = card_frame(p)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner;
    ui.add_space(8.0);
    r
}

/// セクション下の補足説明
pub fn footnote(ui: &mut Ui, p: &Palette, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add_space(6.0);
        ui.label(RichText::new(text).font(regular(size::CAPTION)).color(p.label2));
    });
}

/// 行：左にラベル、右にコントロール
pub fn row(ui: &mut Ui, p: &Palette, label: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    let h = 30.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::left_to_right(Align::Center), |ui| {
        let r = ui.label(RichText::new(label).color(p.label));
        if !hint.is_empty() {
            r.on_hover_text(hint);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// 行の間の区切り線
pub fn divider(ui: &mut Ui, p: &Palette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
    ui.painter().line_segment([rect.left_center(), rect.right_center()], Stroke::new(0.7, p.separator));
}

/// iOS 風スイッチ
pub fn switch(ui: &mut Ui, p: &Palette, on: &mut bool) -> Response {
    let size = vec2(40.0, 24.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *on, ""));
    let t = ui.ctx().animate_bool_with_time(resp.id, *on, 0.16);
    let enabled = ui.is_enabled();
    let mut track = lerp_color(p.switch_off, p.accent_fill, t);
    if !enabled {
        track = lerp_color(track, p.cell, 0.5);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), track);
    let r = rect.height() / 2.0 - 2.0;
    let x = egui::lerp((rect.left() + 2.0 + r)..=(rect.right() - 2.0 - r), t);
    let c = pos2(x, rect.center().y);
    painter.circle_filled(c + vec2(0.0, 1.0), r + 0.5, Color32::from_black_alpha(if p.dark { 70 } else { 35 }));
    painter.circle_filled(c, r, Color32::WHITE);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// スイッチの行
pub fn switch_row(ui: &mut Ui, p: &Palette, label: &str, hint: &str, on: &mut bool) -> bool {
    let mut changed = false;
    row(ui, p, label, hint, |ui| {
        changed = switch(ui, p, on).changed();
    });
    changed
}

/// セグメントコントロール
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, p: &Palette, id_salt: &str, value: &mut T, opts: &[(T, &str)], seg_w: f32) -> bool {
    let h = 28.0;
    let n = opts.len() as f32;
    let (rect, _) = ui.allocate_exact_size(vec2(seg_w * n + 4.0, h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, CornerRadius::same(9), p.fill);
    let mut changed = false;
    for (i, (v, label)) in opts.iter().enumerate() {
        let seg = Rect::from_min_size(rect.min + vec2(2.0 + i as f32 * seg_w, 2.0), vec2(seg_w, h - 4.0));
        let resp = ui.interact(seg, ui.id().with((id_salt, i)), Sense::click());
        let selected = *value == *v;
        if selected {
            painter.rect_filled(seg.translate(vec2(0.0, 1.0)), CornerRadius::same(7), Color32::from_black_alpha(if p.dark { 60 } else { 18 }));
            painter.rect_filled(seg, CornerRadius::same(7), p.elevated);
        } else if resp.hovered() {
            painter.rect_filled(seg, CornerRadius::same(7), p.fill);
        }
        let font = if selected { bold(size::CALLOUT) } else { regular(size::CALLOUT) };
        painter.text(seg.center(), egui::Align2::CENTER_CENTER, *label, font, p.label);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if resp.clicked() && !selected {
            *value = *v;
            changed = true;
        }
    }
    changed
}

fn paint_button(ui: &mut Ui, text: &str, font: egui::FontId, fg: Color32, bg: Color32, enabled: bool, min_w: f32) -> Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let pad = vec2(14.0, 7.0);
    let mut sz = galley.size() + pad * 2.0;
    sz.x = sz.x.max(min_w);
    sz.y = sz.y.max(30.0);
    let (rect, resp) = ui.allocate_exact_size(sz, if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    let bg = if !enabled {
        bg
    } else if resp.is_pointer_button_down_on() {
        shade(bg, -0.12)
    } else if resp.hovered() {
        shade(bg, 0.08)
    } else {
        bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, fg);
    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// 主ボタン（アクセント塗り・白文字）
pub fn button_primary(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, bg) = if enabled { (Color32::WHITE, p.accent_fill) } else { (p.label3, p.fill) };
    paint_button(ui, text, bold(size::BODY), fg, bg, enabled, 96.0)
}

/// 色付きボタン（薄いアクセント背景・アクセント文字）
pub fn button_tinted(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let (fg, bg) = if enabled { (p.accent_text, p.accent_soft) } else { (p.label3, p.fill) };
    paint_button(ui, text, regular(size::BODY), fg, bg, enabled, 0.0)
}

/// グレーのボタン
pub fn button_gray(ui: &mut Ui, p: &Palette, text: &str, enabled: bool) -> Response {
    let fg = if enabled { p.label } else { p.label3 };
    paint_button(ui, text, regular(size::CALLOUT), fg, p.fill, enabled, 0.0)
}

/// 中止などの破壊的操作
pub fn button_destructive(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    paint_button(ui, text, bold(size::BODY), p.danger_text, p.danger_soft, true, 96.0)
}

/// 文字だけのボタン
pub fn button_plain(ui: &mut Ui, p: &Palette, text: &str) -> Response {
    let r = ui.add(egui::Label::new(RichText::new(text).color(p.accent_text)).sense(Sense::click()));
    if r.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    r
}

/// 小さなラベル付きの丸チップ
pub fn chip(ui: &mut Ui, p: &Palette, text: &str) {
    Frame::new()
        .fill(p.accent_soft)
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(regular(size::CAPTION)).color(p.accent_text));
        });
}

/// 角丸の進捗バー
pub fn progress(ui: &mut Ui, p: &Palette, frac: f32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let r = CornerRadius::same((height / 2.0) as u8);
    ui.painter().rect_filled(rect, r, p.fill);
    let fw = (rect.width() * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { height } else { 0.0 });
    if fw > 0.0 {
        let fr = Rect::from_min_size(rect.min, vec2(fw, height));
        ui.painter().rect_filled(fr, r, p.accent);
    }
}

/// アプリのマーク（アイコン画像。読めなければ角丸の正方形に音符）
pub fn app_mark(ui: &mut Ui, p: &Palette, icon: Option<&egui::TextureHandle>, side: f32) {
    if let Some(tex) = icon {
        ui.add(egui::Image::new((tex.id(), vec2(side, side))).corner_radius(CornerRadius::same((side * 0.22) as u8)));
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let r = CornerRadius::same((side * 0.28) as u8);
    let painter = ui.painter();
    painter.rect_filled(rect, r, p.accent);
    // 上半分を少し明るく（やわらかいグラデーション風）
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.center().y));
    painter.rect_filled(
        top,
        CornerRadius { nw: r.nw, ne: r.ne, sw: 0, se: 0 },
        Color32::from_white_alpha(38),
    );
    painter.text(rect.center() + vec2(0.0, side * 0.02), egui::Align2::CENTER_CENTER, "♪", bold(side * 0.62), Color32::WHITE);
}

/// ファイルのドロップ先
pub fn drop_zone(ui: &mut Ui, p: &Palette, icon: &str, title: &str, subtitle: &str, highlight: bool, height: f32) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click());
    let hot = highlight || resp.hovered();
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), if hot { p.accent_soft } else { p.fill });
    // 点線の枠
    let inset = rect.shrink(1.0);
    let col = if hot { p.accent } else { p.label3 };
    let s = Stroke::new(1.2, col);
    let rr = 12.0;
    let pts = [
        (pos2(inset.left() + rr, inset.top()), pos2(inset.right() - rr, inset.top())),
        (pos2(inset.right(), inset.top() + rr), pos2(inset.right(), inset.bottom() - rr)),
        (pos2(inset.right() - rr, inset.bottom()), pos2(inset.left() + rr, inset.bottom())),
        (pos2(inset.left(), inset.bottom() - rr), pos2(inset.left(), inset.top() + rr)),
    ];
    for (a, b) in pts {
        painter.extend(Shape::dashed_line(&[a, b], s, 5.0, 4.0));
    }
    // アイコン
    let c = pos2(rect.left() + 34.0, rect.center().y);
    painter.circle_filled(c, 18.0, if hot { p.accent_fill } else { p.accent_soft });
    painter.text(c, egui::Align2::CENTER_CENTER, icon, bold(17.0), if hot { Color32::WHITE } else { p.accent_text });
    let x = rect.left() + 62.0;
    let max_w = rect.right() - x - 10.0;
    let tg = painter.layout(title.to_string(), bold(size::HEADLINE), p.label, max_w);
    let sg = painter.layout(subtitle.to_string(), regular(size::CAPTION), p.label2, max_w);
    let total = tg.size().y + 3.0 + sg.size().y;
    let y0 = rect.center().y - total / 2.0;
    painter.galley(pos2(x, y0), tg.clone(), p.label);
    painter.galley(pos2(x, y0 + tg.size().y + 3.0), sg, p.label2);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    resp
}

/// 長い文字列の中央を省略
pub fn middle_ellipsis(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max {
        return s.to_string();
    }
    let head = max * 2 / 5;
    let tail = max - head - 1;
    let a: String = s.chars().take(head).collect();
    let b: String = s.chars().skip(n - tail).collect();
    format!("{a}…{b}")
}

/// 数値入力（DragValue）
pub fn stepper(ui: &mut Ui, v: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64, decimals: usize, suffix: &str) -> bool {
    ui.add_sized(
        vec2(78.0, 24.0),
        egui::DragValue::new(v).range(range).speed(speed).fixed_decimals(decimals).suffix(suffix),
    )
    .changed()
}
