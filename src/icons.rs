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

/// Crops an arbitrary image into an anti-aliased circular RGBA buffer (size x size).
pub fn circular_avatar_rgba(img: &image::DynamicImage, size: u32) -> (usize, usize, Vec<u8>) {
    let sq = img.resize_to_fill(size, size, image::imageops::FilterType::Triangle);
    let mut rgba = sq.to_rgba8();
    let c = (size as f32 - 1.0) * 0.5;
    let r = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha = (r - dist).clamp(0.0, 1.0);
            let px = rgba.get_pixel_mut(x, y);
            px[3] = ((px[3] as f32) * alpha).round() as u8;
        }
    }
    (size as usize, size as usize, rgba.into_raw())
}

/// Draws a circular Material 3 avatar: real profile photo texture if loaded, otherwise tonal initials.
pub fn draw_avatar(
    ui: &mut egui::Ui,
    size: f32,
    title: &str,
    seed: u64,
    scheme: &M3Scheme,
    texture: Option<&egui::TextureHandle>,
) {
    draw_avatar_with_status(ui, size, title, seed, scheme, texture, false, scheme.surface);
}

/// Draws a circular Material 3 avatar with an optional bottom-right online dot & cutout ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_avatar_with_status(
    ui: &mut egui::Ui,
    size: f32,
    title: &str,
    seed: u64,
    scheme: &M3Scheme,
    texture: Option<&egui::TextureHandle>,
    online: bool,
    cutout_bg: Color32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if let Some(tex) = texture {
        ui.painter().image(
            tex.id(),
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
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
    if online {
        let dot_r = (size * 0.13).clamp(4.0, 7.5);
        let dot_pos = Pos2::new(rect.right() - dot_r * 0.85, rect.bottom() - dot_r * 0.85);
        let p = ui.painter();
        p.circle_filled(dot_pos, dot_r + 2.0, cutout_bg);
        p.circle_filled(dot_pos, dot_r, scheme.online);
    }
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
    let st = Stroke::new(1.75, color);
    p.line_segment([c + Vec2::new(-4.0, 4.5), c + Vec2::new(3.5, -4.5)], st);
    p.line_segment([c + Vec2::new(-1.5, 6.0), c + Vec2::new(5.5, -2.5)], st);
    p.circle_stroke(c + Vec2::new(2.0, -3.5), 3.0, st);
}

pub fn draw_info(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.30;
    let st = Stroke::new(1.75, color);
    p.circle_stroke(c, r, st);
    p.circle_filled(c + Vec2::new(0.0, -r * 0.42), 1.3, color);
    p.line_segment([c + Vec2::new(0.0, -r * 0.08), c + Vec2::new(0.0, r * 0.48)], st);
}

pub fn draw_play(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.25;
    p.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(c.x - s * 0.7, c.y - s),
            Pos2::new(c.x + s * 1.1, c.y),
            Pos2::new(c.x - s * 0.7, c.y + s),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_heart(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.22;
    p.circle_filled(Pos2::new(c.x - s * 0.55, c.y - s * 0.25), s * 0.62, color);
    p.circle_filled(Pos2::new(c.x + s * 0.55, c.y - s * 0.25), s * 0.62, color);
    p.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(c.x - s * 1.12, c.y - s * 0.05),
            Pos2::new(c.x + s * 1.12, c.y - s * 0.05),
            Pos2::new(c.x, c.y + s * 1.15),
        ],
        color,
        Stroke::NONE,
    ));
}

pub fn draw_thumb_up(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.26;
    let st = Stroke::new(1.75, color);
    // Clean stylized checkmark/like glyph
    p.line_segment([Pos2::new(c.x - s * 0.9, c.y + s * 0.1), Pos2::new(c.x - s * 0.2, c.y + s * 0.75)], st);
    p.line_segment([Pos2::new(c.x - s * 0.2, c.y + s * 0.75), Pos2::new(c.x + s * 0.95, c.y - s * 0.65)], st);
}

pub fn draw_star(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.28;
    let st = Stroke::new(1.6, color);
    p.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], st);
    p.line_segment([Pos2::new(c.x - r * 0.85, c.y - r * 0.5), Pos2::new(c.x + r * 0.85, c.y + r * 0.5)], st);
    p.line_segment([Pos2::new(c.x - r * 0.85, c.y + r * 0.5), Pos2::new(c.x + r * 0.85, c.y - r * 0.5)], st);
}

pub fn draw_arrow_down(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.24;
    let st = Stroke::new(2.0, color);
    p.line_segment([Pos2::new(c.x, c.y - s), Pos2::new(c.x, c.y + s)], st);
    p.line_segment([Pos2::new(c.x - s * 0.8, c.y + s * 0.2), Pos2::new(c.x, c.y + s)], st);
    p.line_segment([Pos2::new(c.x + s * 0.8, c.y + s * 0.2), Pos2::new(c.x, c.y + s)], st);
}

pub fn draw_check(p: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.24;
    let st = Stroke::new(2.2, color);
    p.line_segment([Pos2::new(c.x - s * 0.9, c.y + s * 0.05), Pos2::new(c.x - s * 0.2, c.y + s * 0.75)], st);
    p.line_segment([Pos2::new(c.x - s * 0.2, c.y + s * 0.75), Pos2::new(c.x + s * 0.95, c.y - s * 0.65)], st);
}

/// M3 Navigation Rail icon: All Chats (rounded speech bubble).
pub fn draw_rail_chats(p: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    let c = rect.center();
    let b = Rect::from_center_size(c + Vec2::new(0.0, -1.0), Vec2::new(16.0, 12.5));
    if filled {
        p.rect_filled(b, CornerRadius::same(4), color);
    } else {
        p.rect_stroke(b, CornerRadius::same(4), Stroke::new(1.75, color), egui::StrokeKind::Middle);
    }
    let tail = vec![
        Pos2::new(b.left() + 3.0, b.bottom() - 1.0),
        Pos2::new(b.left() + 1.5, b.bottom() + 3.5),
        Pos2::new(b.left() + 7.5, b.bottom() - 1.0),
    ];
    if filled {
        p.add(egui::Shape::convex_polygon(tail, color, Stroke::NONE));
    } else {
        p.line_segment([tail[0], tail[1]], Stroke::new(1.6, color));
        p.line_segment([tail[1], tail[2]], Stroke::new(1.6, color));
    }
}

/// M3 Navigation Rail icon: Unread (speech bubble with notification dot).
pub fn draw_rail_unread(p: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    draw_rail_chats(p, rect, color, filled);
    let dot_pos = rect.center() + Vec2::new(6.8, -5.8);
    p.circle_filled(dot_pos, 3.0, color);
}

/// M3 Navigation Rail icon: Groups (two silhouettes).
pub fn draw_rail_groups(p: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    let c = rect.center();
    let st = Stroke::new(1.7, color);
    let h1 = c + Vec2::new(-3.2, -3.5);
    let h2 = c + Vec2::new(4.2, -2.5);
    if filled {
        p.circle_filled(h1, 3.0, color);
        p.circle_filled(h2, 2.4, color.gamma_multiply(0.85));
        p.rect_filled(
            Rect::from_center_size(c + Vec2::new(-3.2, 4.2), Vec2::new(10.0, 5.5)),
            CornerRadius { nw: 5, ne: 5, sw: 2, se: 2 },
            color,
        );
        p.rect_filled(
            Rect::from_center_size(c + Vec2::new(4.5, 4.6), Vec2::new(7.5, 4.6)),
            CornerRadius { nw: 4, ne: 4, sw: 2, se: 2 },
            color.gamma_multiply(0.85),
        );
    } else {
        p.circle_stroke(h1, 2.8, st);
        p.circle_stroke(h2, 2.2, st);
        p.rect_stroke(
            Rect::from_center_size(c + Vec2::new(-3.2, 4.2), Vec2::new(9.5, 5.0)),
            CornerRadius { nw: 4, ne: 4, sw: 2, se: 2 },
            st,
            egui::StrokeKind::Middle,
        );
        p.line_segment([c + Vec2::new(2.2, 2.6), c + Vec2::new(7.5, 2.6)], st);
        p.line_segment([c + Vec2::new(7.5, 2.6), c + Vec2::new(7.5, 6.2)], st);
    }
}

/// M3 Navigation Rail icon: Channels (broadcast speaker/megaphone).
pub fn draw_rail_channels(p: &egui::Painter, rect: Rect, color: Color32, filled: bool) {
    let c = rect.center();
    let pts = vec![
        Pos2::new(c.x - 6.5, c.y - 2.5),
        Pos2::new(c.x + 2.5, c.y - 6.0),
        Pos2::new(c.x + 2.5, c.y + 6.0),
        Pos2::new(c.x - 6.5, c.y + 2.5),
    ];
    if filled {
        p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
    } else {
        p.add(egui::Shape::closed_line(pts, Stroke::new(1.7, color)));
    }
    let st = Stroke::new(1.6, color);
    p.line_segment([Pos2::new(c.x + 5.2, c.y - 2.5), Pos2::new(c.x + 7.2, c.y - 3.8)], st);
    p.line_segment([Pos2::new(c.x + 5.2, c.y + 2.5), Pos2::new(c.x + 7.2, c.y + 3.8)], st);
}

/// Dual-tone Material You palette icon (concentric primary + tertiary swatch).
pub fn draw_rail_palette(p: &egui::Painter, rect: Rect, primary: Color32, tertiary: Color32, ring: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.34;
    p.circle_filled(c, r, primary);
    p.circle_filled(c + Vec2::new(r * 0.32, r * 0.28), r * 0.48, tertiary);
    p.circle_stroke(c, r + 1.5, Stroke::new(1.5, ring));
}

/// Maps Telegram emoji reactions to crisp symbols guaranteed to render without tofu boxes in NotoSans.
pub fn safe_reaction_label(emoji: &str) -> &'static str {
    match emoji {
        "👍" | "👍🏻" | "👍🏼" | "👍🏽" => "+1",
        "👎" => "-1",
        "❤️" | "❤" | "🩷" | "🧡" | "💛" | "💚" | "💙" | "💜" => "♥",
        "🔥" => "*",
        "😁" | "😂" | "🤣" => ":D",
        "😢" | "😭" => ":'(",
        "😮" | "😱" | "🤯" => ":O",
        "🎉" | "👏" => "!",
        "👌" => "OK",
        "🙏" => "++",
        "⚡" => "~",
        _ => "•",
    }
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
