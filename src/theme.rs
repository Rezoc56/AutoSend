//! Color palette (the same as the Python version), egui style setup and the
//! window icon generated at runtime (no binary assets needed).

use egui::epaint::Shadow;
use egui::{
    Color32, Context, CornerRadius, FontFamily, FontId, IconData, Stroke, TextStyle, Theme, Visuals,
};

pub const BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x1e);
pub const BG2: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2a);
pub const BG3: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
pub const BG_HOVER: Color32 = Color32::from_rgb(0x40, 0x40, 0x40);
pub const BORDER: Color32 = Color32::from_rgb(0x4d, 0x4d, 0x4d);
pub const ACCENT: Color32 = Color32::from_rgb(0x4a, 0x9e, 0xff);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(0x2f, 0x6f, 0xb8);
pub const FG: Color32 = Color32::from_rgb(0xe0, 0xe0, 0xe0);
pub const FG_DIM: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);
pub const FG_FAINT: Color32 = Color32::from_rgb(0x66, 0x66, 0x66);
pub const GREEN: Color32 = Color32::from_rgb(0x4c, 0xaf, 0x50);
pub const GREEN_HOVER: Color32 = Color32::from_rgb(0x45, 0xa0, 0x49);
pub const RED: Color32 = Color32::from_rgb(0xf4, 0x43, 0x36);
pub const RED_HOVER: Color32 = Color32::from_rgb(0xd3, 0x2f, 0x2f);
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x98, 0x00);
pub const ORANGE_HOVER: Color32 = Color32::from_rgb(0xe6, 0x89, 0x00);
pub const WHITE: Color32 = Color32::WHITE;

pub fn apply(ctx: &Context) {
    ctx.set_theme(Theme::Dark);
    ctx.global_style_mut(|style| {
        let mut v = Visuals::dark();

        v.panel_fill = BG;
        v.window_fill = BG2;
        v.window_stroke = Stroke::new(1.0, BG3);
        v.window_corner_radius = CornerRadius::same(5);
        v.menu_corner_radius = CornerRadius::same(5);
        v.window_shadow = Shadow::NONE;
        v.popup_shadow = Shadow::NONE;
        v.extreme_bg_color = BG2;
        v.faint_bg_color = BG2;
        v.text_edit_bg_color = Some(BG2);
        v.hyperlink_color = ACCENT;
        v.warn_fg_color = ORANGE;
        v.error_fg_color = RED;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, WHITE);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
        v.disabled_alpha = 0.45;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG;
        w.noninteractive.weak_bg_fill = BG;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BG3);
        w.noninteractive.fg_stroke = Stroke::new(1.0, FG);
        w.noninteractive.corner_radius = CornerRadius::same(3);
        w.noninteractive.expansion = 0.0;

        w.inactive.bg_fill = BG3;
        w.inactive.weak_bg_fill = BG3;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, FG);
        w.inactive.corner_radius = CornerRadius::same(3);
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = BG_HOVER;
        w.hovered.weak_bg_fill = BG_HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, FG_DIM);
        w.hovered.fg_stroke = Stroke::new(1.0, WHITE);
        w.hovered.corner_radius = CornerRadius::same(3);
        w.hovered.expansion = 0.0;

        w.active.bg_fill = ACCENT_DARK;
        w.active.weak_bg_fill = ACCENT_DARK;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, WHITE);
        w.active.corner_radius = CornerRadius::same(3);
        w.active.expansion = 0.0;

        let active = w.active;
        w.open = active;

        style.visuals = v;

        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.interact_size = egui::vec2(40.0, 22.0);
        style.spacing.indent = 16.0;

        style.text_styles = [
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (
                TextStyle::Button,
                FontId::new(14.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Small,
                FontId::new(12.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Heading,
                FontId::new(18.0, FontFamily::Proportional),
            ),
            (
                TextStyle::Monospace,
                FontId::new(13.0, FontFamily::Monospace),
            ),
        ]
        .into();
    });
}

/// 64x64 window icon: accent rounded square with a white "send" triangle.
/// Rendered procedurally with 4x supersampling so no image files are required.
pub fn make_icon() -> IconData {
    const SIZE: u32 = 64;
    const SS: u32 = 4;
    const CORNER: f32 = 14.0;
    const BG_RGB: [f32; 3] = [
        0x4a as f32 / 255.0,
        0x9e as f32 / 255.0,
        0xff as f32 / 255.0,
    ];
    // Triangle vertices (x, y) in icon pixels.
    const A: (f32, f32) = (22.0, 15.0);
    const B: (f32, f32) = (22.0, 49.0);
    const C: (f32, f32) = (51.0, 32.0);

    fn edge(px: f32, py: f32, p1: (f32, f32), p2: (f32, f32)) -> f32 {
        (px - p1.0) * (p2.1 - p1.1) - (py - p1.1) * (p2.0 - p1.0)
    }
    fn in_rounded_square(px: f32, py: f32) -> bool {
        let size = SIZE as f32;
        let r = CORNER;
        let dx = px - px.clamp(r, size - r);
        let dy = py - py.clamp(r, size - r);
        dx * dx + dy * dy <= r * r
    }

    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            // Premultiplied accumulation for correct anti-aliased edges.
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    if !in_rounded_square(px, py) {
                        continue;
                    }
                    let e0 = edge(px, py, A, B);
                    let e1 = edge(px, py, B, C);
                    let e2 = edge(px, py, C, A);
                    let inside = (e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0)
                        || (e0 <= 0.0 && e1 <= 0.0 && e2 <= 0.0);
                    let (cr, cg, cb) = if inside {
                        (1.0, 1.0, 1.0)
                    } else {
                        (BG_RGB[0], BG_RGB[1], BG_RGB[2])
                    };
                    r += cr;
                    g += cg;
                    b += cb;
                    a += 1.0;
                }
            }
            let idx = ((y * SIZE + x) * 4) as usize;
            if a > 0.0 {
                rgba[idx] = ((r / a) * 255.0).round() as u8;
                rgba[idx + 1] = ((g / a) * 255.0).round() as u8;
                rgba[idx + 2] = ((b / a) * 255.0).round() as u8;
                rgba[idx + 3] = ((a / (SS * SS) as f32) * 255.0).round() as u8;
            }
        }
    }

    IconData {
        rgba,
        width: SIZE,
        height: SIZE,
    }
}
