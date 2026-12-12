use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedTheme {
    Blue,
    Violet,
    Sage,
    Terracotta,
    Rose,
}

impl SeedTheme {
    pub fn next(self) -> Self {
        match self {
            Self::Blue => Self::Violet,
            Self::Violet => Self::Sage,
            Self::Sage => Self::Terracotta,
            Self::Terracotta => Self::Rose,
            Self::Rose => Self::Blue,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Blue => "Sky Blue",
            Self::Violet => "Lavender",
            Self::Sage => "Sage",
            Self::Terracotta => "Terracotta",
            Self::Rose => "Rose",
        }
    }

    pub fn swatch(self) -> Color32 {
        match self {
            Self::Blue => Color32::from_rgb(168, 199, 250),
            Self::Violet => Color32::from_rgb(208, 188, 255),
            Self::Sage => Color32::from_rgb(166, 211, 160),
            Self::Terracotta => Color32::from_rgb(255, 181, 153),
            Self::Rose => Color32::from_rgb(255, 177, 200),
        }
    }
}

/// Material You (Material 3) semantic tonal color scheme.
#[derive(Debug, Clone, Copy)]
pub struct M3Scheme {
    pub dark: bool,
    pub surface: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,

    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline_variant: Color32,

    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,

    pub secondary_container: Color32,
    pub on_secondary_container: Color32,

    pub tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,

    pub error: Color32,
    pub online: Color32,
}

impl M3Scheme {
    pub fn from_seed(seed: SeedTheme, dark: bool) -> Self {
        if dark {
            let (
                surface,
                low,
                cont,
                high,
                highest,
                primary,
                on_primary,
                p_cont,
                on_p_cont,
                s_cont,
                on_s_cont,
                tertiary,
                t_cont,
                on_t_cont,
            ) = match seed {
                SeedTheme::Blue => (
                    Color32::from_rgb(17, 19, 24),
                    Color32::from_rgb(25, 28, 34),
                    Color32::from_rgb(29, 32, 39),
                    Color32::from_rgb(39, 43, 52),
                    Color32::from_rgb(50, 55, 66),
                    Color32::from_rgb(168, 199, 250),
                    Color32::from_rgb(6, 46, 111),
                    Color32::from_rgb(31, 61, 107),
                    Color32::from_rgb(218, 232, 255),
                    Color32::from_rgb(44, 54, 70),
                    Color32::from_rgb(216, 226, 244),
                    Color32::from_rgb(217, 189, 227),
                    Color32::from_rgb(68, 52, 77),
                    Color32::from_rgb(244, 217, 255),
                ),
                SeedTheme::Violet => (
                    Color32::from_rgb(20, 18, 24),
                    Color32::from_rgb(29, 27, 32),
                    Color32::from_rgb(33, 31, 38),
                    Color32::from_rgb(43, 41, 48),
                    Color32::from_rgb(54, 52, 59),
                    Color32::from_rgb(208, 188, 255),
                    Color32::from_rgb(56, 30, 114),
                    Color32::from_rgb(79, 55, 139),
                    Color32::from_rgb(234, 221, 255),
                    Color32::from_rgb(59, 53, 72),
                    Color32::from_rgb(232, 222, 248),
                    Color32::from_rgb(239, 184, 200),
                    Color32::from_rgb(99, 59, 72),
                    Color32::from_rgb(255, 216, 228),
                ),
                SeedTheme::Sage => (
                    Color32::from_rgb(17, 20, 17),
                    Color32::from_rgb(25, 29, 25),
                    Color32::from_rgb(29, 34, 29),
                    Color32::from_rgb(39, 45, 39),
                    Color32::from_rgb(50, 57, 50),
                    Color32::from_rgb(166, 211, 160),
                    Color32::from_rgb(16, 56, 17),
                    Color32::from_rgb(41, 79, 42),
                    Color32::from_rgb(213, 246, 207),
                    Color32::from_rgb(47, 59, 48),
                    Color32::from_rgb(214, 232, 213),
                    Color32::from_rgb(161, 207, 213),
                    Color32::from_rgb(31, 77, 83),
                    Color32::from_rgb(189, 235, 242),
                ),
                SeedTheme::Terracotta => (
                    Color32::from_rgb(22, 18, 16),
                    Color32::from_rgb(31, 26, 24),
                    Color32::from_rgb(36, 30, 27),
                    Color32::from_rgb(47, 40, 37),
                    Color32::from_rgb(58, 50, 46),
                    Color32::from_rgb(255, 181, 153),
                    Color32::from_rgb(86, 31, 10),
                    Color32::from_rgb(114, 52, 29),
                    Color32::from_rgb(255, 219, 206),
                    Color32::from_rgb(72, 55, 48),
                    Color32::from_rgb(245, 221, 212),
                    Color32::from_rgb(216, 197, 141),
                    Color32::from_rgb(82, 70, 26),
                    Color32::from_rgb(245, 225, 167),
                ),
                SeedTheme::Rose => (
                    Color32::from_rgb(22, 18, 20),
                    Color32::from_rgb(31, 25, 28),
                    Color32::from_rgb(36, 30, 33),
                    Color32::from_rgb(47, 39, 43),
                    Color32::from_rgb(58, 49, 53),
                    Color32::from_rgb(255, 177, 200),
                    Color32::from_rgb(94, 17, 51),
                    Color32::from_rgb(122, 41, 73),
                    Color32::from_rgb(255, 217, 226),
                    Color32::from_rgb(73, 53, 60),
                    Color32::from_rgb(247, 218, 227),
                    Color32::from_rgb(240, 189, 151),
                    Color32::from_rgb(96, 62, 34),
                    Color32::from_rgb(255, 220, 195),
                ),
            };

            Self {
                dark: true,
                surface,
                surface_container_low: low,
                surface_container: cont,
                surface_container_high: high,
                surface_container_highest: highest,
                on_surface: Color32::from_rgb(230, 228, 234),
                on_surface_variant: Color32::from_rgb(166, 170, 182),
                outline_variant: Color32::from_rgb(60, 64, 74),
                primary,
                on_primary,
                primary_container: p_cont,
                on_primary_container: on_p_cont,
                secondary_container: s_cont,
                on_secondary_container: on_s_cont,
                tertiary,
                tertiary_container: t_cont,
                on_tertiary_container: on_t_cont,
                error: Color32::from_rgb(242, 139, 130),
                online: Color32::from_rgb(129, 201, 149),
            }
        } else {
            let (
                surface,
                low,
                cont,
                high,
                highest,
                primary,
                on_primary,
                p_cont,
                on_p_cont,
                s_cont,
                on_s_cont,
                tertiary,
                t_cont,
                on_t_cont,
            ) = match seed {
                SeedTheme::Blue => (
                    Color32::from_rgb(248, 249, 255),
                    Color32::from_rgb(241, 244, 252),
                    Color32::from_rgb(235, 239, 249),
                    Color32::from_rgb(226, 232, 244),
                    Color32::from_rgb(217, 224, 238),
                    Color32::from_rgb(37, 99, 235),
                    Color32::WHITE,
                    Color32::from_rgb(214, 227, 255),
                    Color32::from_rgb(12, 39, 92),
                    Color32::from_rgb(219, 227, 244),
                    Color32::from_rgb(26, 36, 56),
                    Color32::from_rgb(112, 85, 117),
                    Color32::from_rgb(245, 217, 250),
                    Color32::from_rgb(45, 22, 50),
                ),
                SeedTheme::Violet => (
                    Color32::from_rgb(254, 247, 255),
                    Color32::from_rgb(247, 242, 250),
                    Color32::from_rgb(243, 237, 247),
                    Color32::from_rgb(236, 230, 240),
                    Color32::from_rgb(230, 224, 233),
                    Color32::from_rgb(103, 80, 164),
                    Color32::WHITE,
                    Color32::from_rgb(234, 221, 255),
                    Color32::from_rgb(33, 0, 93),
                    Color32::from_rgb(232, 222, 248),
                    Color32::from_rgb(29, 25, 43),
                    Color32::from_rgb(125, 82, 96),
                    Color32::from_rgb(255, 216, 228),
                    Color32::from_rgb(49, 17, 29),
                ),
                SeedTheme::Sage => (
                    Color32::from_rgb(247, 251, 244),
                    Color32::from_rgb(240, 245, 237),
                    Color32::from_rgb(234, 240, 231),
                    Color32::from_rgb(226, 233, 222),
                    Color32::from_rgb(218, 226, 214),
                    Color32::from_rgb(56, 106, 59),
                    Color32::WHITE,
                    Color32::from_rgb(198, 240, 196),
                    Color32::from_rgb(12, 46, 14),
                    Color32::from_rgb(214, 231, 213),
                    Color32::from_rgb(22, 39, 23),
                    Color32::from_rgb(57, 101, 107),
                    Color32::from_rgb(189, 235, 242),
                    Color32::from_rgb(0, 32, 35),
                ),
                SeedTheme::Terracotta => (
                    Color32::from_rgb(255, 248, 245),
                    Color32::from_rgb(252, 241, 236),
                    Color32::from_rgb(247, 235, 229),
                    Color32::from_rgb(240, 226, 219),
                    Color32::from_rgb(234, 218, 210),
                    Color32::from_rgb(154, 70, 39),
                    Color32::WHITE,
                    Color32::from_rgb(255, 219, 206),
                    Color32::from_rgb(58, 17, 2),
                    Color32::from_rgb(245, 221, 212),
                    Color32::from_rgb(44, 22, 14),
                    Color32::from_rgb(110, 93, 46),
                    Color32::from_rgb(248, 226, 166),
                    Color32::from_rgb(36, 26, 0),
                ),
                SeedTheme::Rose => (
                    Color32::from_rgb(255, 248, 249),
                    Color32::from_rgb(252, 240, 243),
                    Color32::from_rgb(247, 233, 237),
                    Color32::from_rgb(240, 224, 229),
                    Color32::from_rgb(234, 216, 222),
                    Color32::from_rgb(152, 64, 97),
                    Color32::WHITE,
                    Color32::from_rgb(255, 217, 226),
                    Color32::from_rgb(62, 0, 29),
                    Color32::from_rgb(247, 218, 227),
                    Color32::from_rgb(45, 21, 30),
                    Color32::from_rgb(124, 86, 53),
                    Color32::from_rgb(255, 220, 195),
                    Color32::from_rgb(46, 21, 0),
                ),
            };

            Self {
                dark: false,
                surface,
                surface_container_low: low,
                surface_container: cont,
                surface_container_high: high,
                surface_container_highest: highest,
                on_surface: Color32::from_rgb(26, 28, 33),
                on_surface_variant: Color32::from_rgb(76, 82, 95),
                outline_variant: Color32::from_rgb(203, 208, 220),
                primary,
                on_primary,
                primary_container: p_cont,
                on_primary_container: on_p_cont,
                secondary_container: s_cont,
                on_secondary_container: on_s_cont,
                tertiary,
                tertiary_container: t_cont,
                on_tertiary_container: on_t_cont,
                error: Color32::from_rgb(186, 26, 26),
                online: Color32::from_rgb(24, 128, 56),
            }
        }
    }

    pub fn avatar_colors(&self, seed: u64) -> (Color32, Color32) {
        const DARK_AVATARS: [(Color32, Color32); 8] = [
            (Color32::from_rgb(42, 74, 122), Color32::from_rgb(212, 230, 255)),
            (Color32::from_rgb(78, 56, 128), Color32::from_rgb(234, 221, 255)),
            (Color32::from_rgb(41, 84, 58), Color32::from_rgb(207, 245, 220)),
            (Color32::from_rgb(112, 62, 42), Color32::from_rgb(255, 221, 206)),
            (Color32::from_rgb(112, 46, 76), Color32::from_rgb(255, 217, 230)),
            (Color32::from_rgb(34, 82, 94), Color32::from_rgb(196, 240, 250)),
            (Color32::from_rgb(92, 76, 36), Color32::from_rgb(249, 232, 178)),
            (Color32::from_rgb(66, 74, 96), Color32::from_rgb(220, 228, 246)),
        ];
        const LIGHT_AVATARS: [(Color32, Color32); 8] = [
            (Color32::from_rgb(209, 228, 255), Color32::from_rgb(12, 42, 94)),
            (Color32::from_rgb(234, 221, 255), Color32::from_rgb(46, 17, 102)),
            (Color32::from_rgb(198, 240, 206), Color32::from_rgb(12, 54, 24)),
            (Color32::from_rgb(255, 219, 204), Color32::from_rgb(86, 28, 8)),
            (Color32::from_rgb(255, 216, 229), Color32::from_rgb(92, 16, 48)),
            (Color32::from_rgb(192, 237, 247), Color32::from_rgb(6, 52, 64)),
            (Color32::from_rgb(248, 228, 172), Color32::from_rgb(66, 48, 4)),
            (Color32::from_rgb(218, 226, 242), Color32::from_rgb(28, 38, 58)),
        ];
        let idx = (seed as usize) % 8;
        if self.dark {
            DARK_AVATARS[idx]
        } else {
            LIGHT_AVATARS[idx]
        }
    }

    pub fn sender_color(&self, seed: u64) -> Color32 {
        const DARK_SENDERS: [Color32; 6] = [
            Color32::from_rgb(168, 199, 250),
            Color32::from_rgb(166, 218, 168),
            Color32::from_rgb(244, 204, 134),
            Color32::from_rgb(216, 184, 255),
            Color32::from_rgb(255, 180, 158),
            Color32::from_rgb(154, 216, 226),
        ];
        const LIGHT_SENDERS: [Color32; 6] = [
            Color32::from_rgb(26, 86, 204),
            Color32::from_rgb(36, 114, 52),
            Color32::from_rgb(148, 86, 12),
            Color32::from_rgb(106, 58, 178),
            Color32::from_rgb(166, 62, 34),
            Color32::from_rgb(18, 108, 122),
        ];
        let idx = (seed as usize) % 6;
        if self.dark {
            DARK_SENDERS[idx]
        } else {
            LIGHT_SENDERS[idx]
        }
    }

    pub fn apply_to_egui(&self, ctx: &egui::Context) {
        let mut visuals = if self.dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.panel_fill = self.surface_container_low;
        visuals.window_fill = self.surface_container;
        visuals.extreme_bg_color = self.surface_container_high;
        visuals.faint_bg_color = self.surface_container;
        visuals.hyperlink_color = self.primary;
        visuals.selection.bg_fill = self.primary_container;
        visuals.selection.stroke = Stroke::new(1.0, self.primary);
        visuals.override_text_color = Some(self.on_surface);

        visuals.widgets.noninteractive.bg_fill = self.surface_container;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.outline_variant);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.on_surface);

        visuals.widgets.inactive.bg_fill = self.surface_container_high;
        visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.on_surface);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(12);

        visuals.widgets.hovered.bg_fill = self.surface_container_highest;
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.on_surface);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(12);

        visuals.widgets.active.bg_fill = self.primary_container;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.on_primary_container);
        visuals.widgets.active.corner_radius = CornerRadius::same(12);

        ctx.set_visuals(visuals);
    }
}

pub fn load_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSans-Regular.ttf") {
        fonts
            .font_data
            .insert("noto_regular".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "noto_regular".to_owned());
    }
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSansSymbols-Bold.ttf") {
        fonts
            .font_data
            .insert("noto_symbols".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("noto_symbols".to_owned());
    }
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSans-Bold.ttf") {
        fonts
            .font_data
            .insert("noto_bold".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .insert(FontFamily::Name("Bold".into()), vec!["noto_bold".to_owned()]);
    }
    if let Ok(bytes) = std::fs::read("/usr/share/fonts/noto/NotoSansMono-Regular.ttf") {
        fonts
            .font_data
            .insert("noto_mono".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "noto_mono".to_owned());
    }

    ctx.set_fonts(fonts);
}

/// Linearly interpolates two colors in sRGB space for smooth 180-300ms M3 transitions.
pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        lerp(a.r(), b.r()),
        lerp(a.g(), b.g()),
        lerp(a.b(), b.b()),
        lerp(a.a(), b.a()),
    )
}

/// Soft Material 3 elevation shadow for floating pill chrome (header, composer, cards).
pub fn floating_shadow(dark: bool) -> egui::Shadow {
    egui::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: if dark {
            Color32::from_black_alpha(95)
        } else {
            Color32::from_black_alpha(28)
        },
    }
}

/// Mochy-style subtle GPU ambient mesh gradient behind the chat canvas (zero CPU cost).
pub fn draw_ambient_glow(
    painter: &egui::Painter,
    rect: egui::Rect,
    base: Color32,
    accent: Color32,
    secondary: Color32,
    dark: bool,
) {
    let strength_a = if dark { 0.14 } else { 0.11 };
    let strength_b = if dark { 0.10 } else { 0.08 };
    let tl = lerp_color(base, secondary, strength_b);
    let tr = lerp_color(base, accent, strength_a);
    let bl = lerp_color(base, accent, strength_b * 0.75);
    let br = base;

    let mut mesh = egui::Mesh::default();
    let uv = egui::Pos2::ZERO;
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.left_top(), uv, color: tl });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.right_top(), uv, color: tr });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.right_bottom(), uv, color: br });
    mesh.vertices.push(egui::epaint::Vertex { pos: rect.left_bottom(), uv, color: bl });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_all_five_material_you_seeds() {
        let mut s = SeedTheme::Blue;
        for _ in 0..5 {
            s = s.next();
        }
        assert_eq!(s, SeedTheme::Blue);
    }

    #[test]
    fn dark_and_light_schemes_preserve_contrast_polarity() {
        let dark = M3Scheme::from_seed(SeedTheme::Violet, true);
        let light = M3Scheme::from_seed(SeedTheme::Violet, false);
        assert!(dark.on_surface.r() > dark.surface.r());
        assert!(light.surface.r() > light.on_surface.r());
    }
}
