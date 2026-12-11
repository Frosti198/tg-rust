use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Vec2};

use crate::theme::M3Scheme;

/// Extracts 1–2 uppercase initials (works cleanly with Cyrillic & Latin).
pub fn initials(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    let mut out = String::new();
    for w in words.iter().take(2) {
        if let Some(ch) = w.chars().find(|c| c.is_alphanumeric()) {
            for up in ch.to_uppercase() {
                out.push(up);
            }
        }
    }
    if out.is_empty() {
        "?".to_string()
    } else {
        out
    }
}

/// Draws a circular Material 3 tonal avatar with centered initials.
pub fn draw_avatar(ui: &mut egui::Ui, size: f32, title: &str, seed: u64, scheme: &M3Scheme) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let (bg, fg) = scheme.avatar_colors(seed);
    let painter = ui.painter();
    painter.circle_filled(rect.center(), size * 0.5, bg);
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initials(title),
        FontId::proportional(size * 0.38),
        fg,
    );
}

/// Generic M3 tonal icon button (zero layout shift on hover/press).
pub fn icon_button(
    ui: &mut egui::Ui,
    size: f32,
    radius: u8,
    tooltip: &str,
    bg: Color32,
    hover_bg: Color32,
    fg: Color32,
    draw_icon: impl FnOnce(&egui::Painter, Rect, Color32),
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let fill = if resp.hovered() { hover_bg } else { bg };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(radius), fill);
    }
    draw_icon(ui.painter(), rect, fg);
    resp.on_hover_text(tooltip)
}

pub fn draw_search(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center() + Vec2::new(-1.5, -1.5);
    let r = rect.width().min(rect.height()) * 0.24;
    let st = Stroke::new(1.75, color);
    p.circle_stroke(c, r, st);
    let handle_start = c + Vec2::splat(r * 0.72);
    let handle_end = c + Vec2::splat(r * 1.45);
    p.line_segment([handle_start, handle_end], st);
}

pub fn draw_send(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.26;
    let tip = Pos2::new(c.x + s * 1.05, c.y);
    let top_left = Pos2::new(c.x - s * 0.85, c.y - s * 0.85);
    let bot_left = Pos2::new(c.x - s * 0.85, c.y + s * 0.85);
    let mid = Pos2::new(c.x - s * 0.35, c.y);
    p.add(egui::Shape::convex_polygon(
        vec![top_left, tip, mid],
        color,
        Stroke::NONE,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![mid, tip, bot_left],
        color.gamma_multiply(0.85),
        Stroke::NONE,
    ));
}

pub fn draw_refresh(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.27;
    let st = Stroke::new(1.75, color);
    let mut pts = Vec::with_capacity(18);
    for i in 0..17 {
        let a = -0.4 + (i as f32 / 16.0) * std::f32::consts::TAU * 0.80;
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    p.add(egui::Shape::line(pts, st));
    // Arrow head at start
    let tip = Pos2::new(c.x + r * (-0.4_f32).cos(), c.y + r * (-0.4_f32).sin());
    p.line_segment([tip, tip + Vec2::new(-3.5, -2.0)], st);
    p.line_segment([tip, tip + Vec2::new(-0.5, -4.2)], st);
}

pub fn draw_sun(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.17;
    let st = Stroke::new(1.6, color);
    p.circle_stroke(c, r, st);
    for i in 0..8 {
        let a = (i as f32) * std::f32::consts::FRAC_PI_4;
        let p1 = Pos2::new(c.x + (r + 2.5) * a.cos(), c.y + (r + 2.5) * a.sin());
        let p2 = Pos2::new(c.x + (r + 5.0) * a.cos(), c.y + (r + 5.0) * a.sin());
        p.line_segment([p1, p2], st);
    }
}

pub fn draw_moon(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.25;
    let st = Stroke::new(1.75, color);
    let mut pts = Vec::with_capacity(14);
    for i in 0..14 {
        let a = 0.7 + (i as f32 / 13.0) * std::f32::consts::TAU * 0.68;
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    p.add(egui::Shape::line(pts, st));
}

pub fn draw_palette_dot(p: &egui::Painter, rect: Rect, color: Color32) {
    p.circle_filled(rect.center(), rect.width().min(rect.height()) * 0.26, color);
}

pub fn draw_close(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.22;
    let st = Stroke::new(1.75, color);
    p.line_segment([c + Vec2::new(-s, -s), c + Vec2::new(s, s)], st);
    p.line_segment([c + Vec2::new(-s, s), c + Vec2::new(s, -s)], st);
}

pub fn draw_clip(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let st = Stroke::new(1.6, color);
    p.line_segment([c + Vec2::new(-3.0, 4.0), c + Vec2::new(3.0, -4.0)], st);
    p.circle_stroke(c + Vec2::new(1.5, -2.0), 3.0, st);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_cyrillic_and_latin_initials() {
        assert_eq!(initials("АИТУ Чат"), "АЧ");
        assert_eq!(initials("Saved Messages"), "SM");
        assert_eq!(initials("Alex"), "A");
        assert_eq!(initials("   "), "?");
    }
}
