use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedTheme {
    Dynamic,
    Blue,
    Violet,
    Sage,
    Terracotta,
    Rose,
}

impl SeedTheme {
    pub const ALL: [SeedTheme; 6] = [
        SeedTheme::Dynamic,
        SeedTheme::Blue,
        SeedTheme::Violet,
        SeedTheme::Sage,
        SeedTheme::Terracotta,
        SeedTheme::Rose,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::Dynamic => Self::Blue,
            Self::Blue => Self::Violet,
            Self::Violet => Self::Sage,
            Self::Sage => Self::Terracotta,
            Self::Terracotta => Self::Rose,
            Self::Rose => Self::Dynamic,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Dynamic => "Wallpaper",
            Self::Blue => "Sky Blue",
            Self::Violet => "Lavender",
            Self::Sage => "Sage",
            Self::Terracotta => "Terracotta",
            Self::Rose => "Rose",
        }
    }

    pub fn swatch(self, dynamic_rgb: Option<[u8; 3]>) -> Color32 {
        match self {
            Self::Dynamic => {
                let [r, g, b] = dynamic_rgb.unwrap_or([186, 166, 255]);
                Color32::from_rgb(r, g, b)
            }
            Self::Blue => Color32::from_rgb(168, 199, 250),
            Self::Violet => Color32::from_rgb(208, 188, 255),
            Self::Sage => Color32::from_rgb(166, 211, 160),
            Self::Terracotta => Color32::from_rgb(255, 181, 153),
            Self::Rose => Color32::from_rgb(255, 177, 200),
        }
    }
}

/// Extracted Material You seed from the active desktop wallpaper.
#[derive(Debug, Clone)]
pub struct WallpaperSeed {
    pub rgb: [u8; 3],
    pub name: String,
}

/// Reads the active Noctalia wallpaper path from `~/.local/state/noctalia/settings.toml`.
pub fn detect_wallpaper_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let settings = PathBuf::from(home).join(".local/state/noctalia/settings.toml");
    let text = std::fs::read_to_string(settings).ok()?;
    let mut in_wallpaper = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_wallpaper = trimmed.contains("wallpaper");
            continue;
        }
        if in_wallpaper && let Some(rest) = trimmed.strip_prefix("path") {
            let rest = rest.trim_start().strip_prefix('=')?.trim();
            let unquoted = rest.trim_matches('"').trim_matches('\'');
            let p = PathBuf::from(unquoted);
            if p.exists() {
                return Some(p);
            }
        }
    }
    None
}

/// Extracts a vibrant Material You seed color from the user's active wallpaper (~1ms on 32x32 thumbnail).
pub fn extract_wallpaper_seed() -> Option<WallpaperSeed> {
    let path = detect_wallpaper_path()?;
    let img = image::open(&path).ok()?;
    let small = img.thumbnail(32, 32).to_rgb8();

    // 36 hue buckets (10 degrees each), weighted by chroma & mid-tone suitability (Material You HCT heuristic).
    let mut bucket_weight = [0.0_f32; 36];
    let mut bucket_r = [0.0_f32; 36];
    let mut bucket_g = [0.0_f32; 36];
    let mut bucket_b = [0.0_f32; 36];

    for px in small.pixels() {
        let [r, g, b] = px.0;
        let (h, s, l) = rgb_to_hsl(r, g, b);
        if s < 0.14 || l < 0.10 || l > 0.90 {
            continue;
        }
        let mid_score = 1.0 - ((l - 0.50).abs() * 1.6).min(0.85);
        let w = (s * s) * mid_score;
        let idx = ((h / 10.0).floor() as usize) % 36;
        bucket_weight[idx] += w;
        bucket_r[idx] += r as f32 * w;
        bucket_g[idx] += g as f32 * w;
        bucket_b[idx] += b as f32 * w;
    }

    let (best_idx, &best_w) = bucket_weight
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))?;

    let rgb = if best_w > 0.01 {
        [
            (bucket_r[best_idx] / best_w).round().clamp(0.0, 255.0) as u8,
            (bucket_g[best_idx] / best_w).round().clamp(0.0, 255.0) as u8,
            (bucket_b[best_idx] / best_w).round().clamp(0.0, 255.0) as u8,
        ]
    } else {
        // Monochrome wallpaper fallback: average luminance tinted lavender
        [176, 162, 232]
    };

    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("wallpaper")
        .to_string();

    Some(WallpaperSeed { rgb, name })
}

/// Material You (Material 3 Expressive) semantic tonal color scheme.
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
    pub fn from_seed(seed: SeedTheme, dark: bool, dynamic_rgb: Option<[u8; 3]>) -> Self {
        if seed == SeedTheme::Dynamic {
            let rgb = dynamic_rgb.unwrap_or([168, 152, 245]);
            return Self::from_rgb_seed(rgb, dark);
        }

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
                outline,
            ) = match seed {
                SeedTheme::Dynamic => unreachable!(),
                SeedTheme::Blue => (
                    Color32::from_rgb(15, 19, 27),
                    Color32::from_rgb(22, 27, 38),
                    Color32::from_rgb(27, 33, 46),
                    Color32::from_rgb(36, 44, 60),
                    Color32::from_rgb(47, 56, 74),
                    Color32::from_rgb(168, 199, 250),
                    Color32::from_rgb(6, 46, 111),
                    Color32::from_rgb(33, 66, 118),
                    Color32::from_rgb(218, 232, 255),
                    Color32::from_rgb(44, 58, 82),
                    Color32::from_rgb(216, 228, 248),
                    Color32::from_rgb(222, 189, 235),
                    Color32::from_rgb(76, 56, 88),
                    Color32::from_rgb(246, 221, 255),
                    Color32::from_rgb(64, 74, 92),
                ),
                SeedTheme::Violet => (
                    Color32::from_rgb(20, 17, 27),
                    Color32::from_rgb(29, 25, 38),
                    Color32::from_rgb(35, 30, 46),
                    Color32::from_rgb(46, 40, 60),
                    Color32::from_rgb(58, 51, 74),
                    Color32::from_rgb(208, 188, 255),
                    Color32::from_rgb(56, 30, 114),
                    Color32::from_rgb(79, 55, 139),
                    Color32::from_rgb(234, 221, 255),
                    Color32::from_rgb(63, 54, 84),
                    Color32::from_rgb(234, 224, 250),
                    Color32::from_rgb(242, 184, 204),
                    Color32::from_rgb(104, 60, 76),
                    Color32::from_rgb(255, 218, 230),
                    Color32::from_rgb(76, 68, 92),
                ),
                SeedTheme::Sage => (
                    Color32::from_rgb(16, 21, 17),
                    Color32::from_rgb(23, 30, 24),
                    Color32::from_rgb(28, 36, 30),
                    Color32::from_rgb(38, 48, 40),
                    Color32::from_rgb(49, 60, 51),
                    Color32::from_rgb(166, 215, 160),
                    Color32::from_rgb(14, 56, 16),
                    Color32::from_rgb(40, 82, 42),
                    Color32::from_rgb(214, 248, 208),
                    Color32::from_rgb(48, 64, 50),
                    Color32::from_rgb(214, 235, 214),
                    Color32::from_rgb(161, 210, 218),
                    Color32::from_rgb(30, 79, 86),
                    Color32::from_rgb(192, 238, 245),
                    Color32::from_rgb(66, 80, 68),
                ),
                SeedTheme::Terracotta => (
                    Color32::from_rgb(24, 18, 16),
                    Color32::from_rgb(34, 26, 23),
                    Color32::from_rgb(40, 31, 27),
                    Color32::from_rgb(52, 41, 36),
                    Color32::from_rgb(65, 52, 46),
                    Color32::from_rgb(255, 181, 153),
                    Color32::from_rgb(86, 31, 10),
                    Color32::from_rgb(118, 54, 30),
                    Color32::from_rgb(255, 220, 206),
                    Color32::from_rgb(78, 57, 48),
                    Color32::from_rgb(248, 222, 212),
                    Color32::from_rgb(220, 200, 142),
                    Color32::from_rgb(86, 72, 26),
                    Color32::from_rgb(248, 228, 168),
                    Color32::from_rgb(88, 72, 65),
                ),
                SeedTheme::Rose => (
                    Color32::from_rgb(24, 17, 21),
                    Color32::from_rgb(34, 25, 30),
                    Color32::from_rgb(41, 30, 36),
                    Color32::from_rgb(53, 40, 47),
                    Color32::from_rgb(66, 50, 58),
                    Color32::from_rgb(255, 177, 200),
                    Color32::from_rgb(94, 17, 51),
                    Color32::from_rgb(126, 42, 76),
                    Color32::from_rgb(255, 218, 228),
                    Color32::from_rgb(78, 54, 64),
                    Color32::from_rgb(250, 220, 230),
                    Color32::from_rgb(242, 190, 152),
                    Color32::from_rgb(98, 63, 35),
                    Color32::from_rgb(255, 222, 198),
                    Color32::from_rgb(88, 68, 78),
                ),
            };

            Self {
                dark: true,
                surface,
                surface_container_low: low,
                surface_container: cont,
                surface_container_high: high,
                surface_container_highest: highest,
                on_surface: Color32::from_rgb(234, 230, 238),
                on_surface_variant: Color32::from_rgb(176, 174, 188),
                outline_variant: outline,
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
                outline,
            ) = match seed {
                SeedTheme::Dynamic => unreachable!(),
                SeedTheme::Blue => (
                    Color32::from_rgb(247, 249, 255),
                    Color32::from_rgb(239, 243, 253),
                    Color32::from_rgb(232, 238, 250),
                    Color32::from_rgb(222, 230, 246),
                    Color32::from_rgb(212, 222, 241),
                    Color32::from_rgb(37, 99, 235),
                    Color32::WHITE,
                    Color32::from_rgb(214, 227, 255),
                    Color32::from_rgb(12, 39, 92),
                    Color32::from_rgb(218, 227, 246),
                    Color32::from_rgb(24, 35, 58),
                    Color32::from_rgb(112, 85, 117),
                    Color32::from_rgb(245, 217, 250),
                    Color32::from_rgb(45, 22, 50),
                    Color32::from_rgb(196, 204, 222),
                ),
                SeedTheme::Violet => (
                    Color32::from_rgb(253, 247, 255),
                    Color32::from_rgb(246, 240, 252),
                    Color32::from_rgb(240, 234, 248),
                    Color32::from_rgb(233, 226, 242),
                    Color32::from_rgb(225, 218, 236),
                    Color32::from_rgb(103, 80, 164),
                    Color32::WHITE,
                    Color32::from_rgb(234, 221, 255),
                    Color32::from_rgb(33, 0, 93),
                    Color32::from_rgb(231, 220, 249),
                    Color32::from_rgb(29, 25, 43),
                    Color32::from_rgb(125, 82, 96),
                    Color32::from_rgb(255, 216, 228),
                    Color32::from_rgb(49, 17, 29),
                    Color32::from_rgb(204, 196, 216),
                ),
                SeedTheme::Sage => (
                    Color32::from_rgb(246, 251, 244),
                    Color32::from_rgb(238, 245, 235),
                    Color32::from_rgb(231, 240, 228),
                    Color32::from_rgb(222, 233, 219),
                    Color32::from_rgb(213, 226, 210),
                    Color32::from_rgb(52, 106, 56),
                    Color32::WHITE,
                    Color32::from_rgb(198, 240, 196),
                    Color32::from_rgb(12, 46, 14),
                    Color32::from_rgb(212, 232, 211),
                    Color32::from_rgb(22, 39, 23),
                    Color32::from_rgb(57, 101, 107),
                    Color32::from_rgb(189, 235, 242),
                    Color32::from_rgb(0, 32, 35),
                    Color32::from_rgb(194, 208, 192),
                ),
                SeedTheme::Terracotta => (
                    Color32::from_rgb(255, 248, 245),
                    Color32::from_rgb(252, 240, 235),
                    Color32::from_rgb(247, 234, 227),
                    Color32::from_rgb(240, 224, 216),
                    Color32::from_rgb(233, 215, 206),
                    Color32::from_rgb(154, 70, 39),
                    Color32::WHITE,
                    Color32::from_rgb(255, 219, 206),
                    Color32::from_rgb(58, 17, 2),
                    Color32::from_rgb(245, 220, 210),
                    Color32::from_rgb(44, 22, 14),
                    Color32::from_rgb(110, 93, 46),
                    Color32::from_rgb(248, 226, 166),
                    Color32::from_rgb(36, 26, 0),
                    Color32::from_rgb(216, 198, 190),
                ),
                SeedTheme::Rose => (
                    Color32::from_rgb(255, 248, 249),
                    Color32::from_rgb(252, 239, 242),
                    Color32::from_rgb(247, 232, 236),
                    Color32::from_rgb(240, 222, 228),
                    Color32::from_rgb(233, 213, 220),
                    Color32::from_rgb(152, 64, 97),
                    Color32::WHITE,
                    Color32::from_rgb(255, 217, 226),
                    Color32::from_rgb(62, 0, 29),
                    Color32::from_rgb(247, 217, 227),
                    Color32::from_rgb(45, 21, 30),
                    Color32::from_rgb(124, 86, 53),
                    Color32::from_rgb(255, 220, 195),
                    Color32::from_rgb(46, 21, 0),
                    Color32::from_rgb(216, 195, 204),
                ),
            };

            Self {
                dark: false,
                surface,
                surface_container_low: low,
                surface_container: cont,
                surface_container_high: high,
                surface_container_highest: highest,
                on_surface: Color32::from_rgb(26, 27, 32),
                on_surface_variant: Color32::from_rgb(76, 80, 92),
                outline_variant: outline,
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

    /// Generates a full Material 3 Expressive tonal palette from any arbitrary RGB seed color.
    pub fn from_rgb_seed(rgb: [u8; 3], dark: bool) -> Self {
        let (h, s, _l) = rgb_to_hsl(rgb[0], rgb[1], rgb[2]);
        let primary_s = s.clamp(0.42, 0.82);
        let neutral_s = (s * 0.24).clamp(0.11, 0.20);
        let secondary_s = (s * 0.42).clamp(0.20, 0.36);
        let tert_h = (h + 58.0) % 360.0;
        let tert_s = (s * 0.65).clamp(0.32, 0.64);

        if dark {
            Self {
                dark: true,
                surface: hsl_to_color(h, neutral_s, 0.085),
                surface_container_low: hsl_to_color(h, neutral_s, 0.125),
                surface_container: hsl_to_color(h, neutral_s, 0.155),
                surface_container_high: hsl_to_color(h, neutral_s, 0.200),
                surface_container_highest: hsl_to_color(h, neutral_s, 0.250),
                on_surface: hsl_to_color(h, neutral_s * 0.6, 0.92),
                on_surface_variant: hsl_to_color(h, neutral_s * 0.9, 0.72),
                outline_variant: hsl_to_color(h, neutral_s * 1.1, 0.33),
                primary: hsl_to_color(h, primary_s, 0.80),
                on_primary: hsl_to_color(h, primary_s, 0.19),
                primary_container: hsl_to_color(h, primary_s * 0.82, 0.31),
                on_primary_container: hsl_to_color(h, primary_s * 0.95, 0.92),
                secondary_container: hsl_to_color(h, secondary_s, 0.26),
                on_secondary_container: hsl_to_color(h, secondary_s, 0.90),
                tertiary: hsl_to_color(tert_h, tert_s, 0.80),
                tertiary_container: hsl_to_color(tert_h, tert_s * 0.78, 0.30),
                on_tertiary_container: hsl_to_color(tert_h, tert_s * 0.92, 0.92),
                error: Color32::from_rgb(242, 139, 130),
                online: Color32::from_rgb(129, 201, 149),
            }
        } else {
            Self {
                dark: false,
                surface: hsl_to_color(h, neutral_s * 1.1, 0.975),
                surface_container_low: hsl_to_color(h, neutral_s * 1.1, 0.950),
                surface_container: hsl_to_color(h, neutral_s * 1.15, 0.925),
                surface_container_high: hsl_to_color(h, neutral_s * 1.2, 0.895),
                surface_container_highest: hsl_to_color(h, neutral_s * 1.2, 0.860),
                on_surface: hsl_to_color(h, neutral_s * 0.9, 0.12),
                on_surface_variant: hsl_to_color(h, neutral_s * 0.9, 0.34),
                outline_variant: hsl_to_color(h, neutral_s * 1.0, 0.78),
                primary: hsl_to_color(h, primary_s * 0.95, 0.40),
                on_primary: Color32::WHITE,
                primary_container: hsl_to_color(h, primary_s * 0.88, 0.89),
                on_primary_container: hsl_to_color(h, primary_s * 0.95, 0.16),
                secondary_container: hsl_to_color(h, secondary_s * 1.1, 0.88),
                on_secondary_container: hsl_to_color(h, secondary_s * 1.1, 0.18),
                tertiary: hsl_to_color(tert_h, tert_s * 0.9, 0.40),
                tertiary_container: hsl_to_color(tert_h, tert_s * 0.88, 0.89),
                on_tertiary_container: hsl_to_color(tert_h, tert_s * 0.95, 0.17),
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
        visuals.widgets.inactive.corner_radius = CornerRadius::same(16);

        visuals.widgets.hovered.bg_fill = state_layer(self.surface_container_high, self.on_surface, 0.08);
        visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.on_surface);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(16);

        visuals.widgets.active.bg_fill = self.primary_container;
        visuals.widgets.active.bg_stroke = Stroke::NONE;
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.on_primary_container);
        visuals.widgets.active.corner_radius = CornerRadius::same(16);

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

/// Real `NotoSans-Bold` FontId for M3 Expressive titles, headers & badges.
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Bold".into()))
}

/// Material 3 Emphasized Decelerate easing curve (`cubic-bezier(0.2, 0, 0, 1)` approximation).
pub fn emphasized_ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Material 3 standard state-layer overlay (e.g. 8% hover / 12% press of `on_color` over `base`).
pub fn state_layer(base: Color32, on_color: Color32, opacity: f32) -> Color32 {
    lerp_color(base, on_color, opacity.clamp(0.0, 1.0))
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

/// Soft Material 3 ambient elevation shadow for floating pill chrome (header, composer, cards).
pub fn floating_shadow(dark: bool) -> egui::Shadow {
    egui::Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: if dark {
            Color32::from_black_alpha(90)
        } else {
            Color32::from_black_alpha(26)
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
    let strength_a = if dark { 0.16 } else { 0.12 };
    let strength_b = if dark { 0.11 } else { 0.09 };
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

fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let r = r as f32 / 255.0;
    let g = g as f32 / 255.0;
    let b = b as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let mut h = if (max - r).abs() < 1e-5 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h.rem_euclid(360.0), s, l)
}

fn hsl_to_color(h: f32, s: f32, l: f32) -> Color32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = match h {
        h if h < 60.0 => (c, x, 0.0),
        h if h < 120.0 => (x, c, 0.0),
        h if h < 180.0 => (0.0, c, x),
        h if h < 240.0 => (0.0, x, c),
        h if h < 300.0 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let to_u8 = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(to_u8(r1), to_u8(g1), to_u8(b1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_all_six_material_you_seeds() {
        let mut s = SeedTheme::Dynamic;
        for _ in 0..6 {
            s = s.next();
        }
        assert_eq!(s, SeedTheme::Dynamic);
    }

    #[test]
    fn dark_and_light_schemes_preserve_contrast_polarity() {
        let dark = M3Scheme::from_seed(SeedTheme::Violet, true, None);
        let light = M3Scheme::from_seed(SeedTheme::Violet, false, None);
        assert!(dark.on_surface.r() > dark.surface.r());
        assert!(light.surface.r() > light.on_surface.r());
    }

    #[test]
    fn dynamic_rgb_seed_generates_distinct_tinted_surfaces() {
        let dark = M3Scheme::from_rgb_seed([230, 110, 80], true);
        let light = M3Scheme::from_rgb_seed([230, 110, 80], false);
        assert!(dark.surface_container_highest.r() > dark.surface.r());
        assert!(dark.on_surface.r() > dark.surface.r());
        assert!(light.surface.r() > light.on_surface.r());
    }

    #[test]
    fn emphasized_ease_is_monotonic_and_bounded() {
        assert_eq!(emphasized_ease(0.0), 0.0);
        assert_eq!(emphasized_ease(1.0), 1.0);
        assert!(emphasized_ease(0.5) > 0.5);
    }
}
