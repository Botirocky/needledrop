use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(20, 20, 21);
pub const PANEL: Color32 = Color32::from_rgb(27, 27, 28);
pub const RAISED: Color32 = Color32::from_rgb(38, 38, 40);
pub const HOVER: Color32 = Color32::from_rgb(48, 48, 50);
pub const TEXT: Color32 = Color32::from_rgb(236, 232, 225);
pub const SECOND: Color32 = Color32::from_rgb(172, 167, 158);
pub const MUTED: Color32 = Color32::from_rgb(134, 129, 121);
pub const AMBER: Color32 = Color32::from_rgb(236, 164, 62);
pub const FACE: Color32 = Color32::from_rgb(232, 221, 196);
pub const FACE_EDGE: Color32 = Color32::from_rgb(206, 192, 162);
pub const INK: Color32 = Color32::from_rgb(40, 35, 30);
pub const RED: Color32 = Color32::from_rgb(178, 58, 40);
pub const ERROR: Color32 = Color32::from_rgb(226, 130, 108);

pub const SWATCHES: [(Color32, &str); 6] = [
    (AMBER, "Amber"),
    (Color32::from_rgb(232, 128, 104), "Coral"),
    (Color32::from_rgb(222, 140, 176), "Rose"),
    (Color32::from_rgb(150, 190, 120), "Sage"),
    (Color32::from_rgb(112, 176, 220), "Sky"),
    (Color32::from_rgb(172, 156, 226), "Lavender"),
];

static ACCENT: AtomicU32 = AtomicU32::new(0);

pub fn accent() -> Color32 {
    match ACCENT.load(Ordering::Relaxed) {
        0 => AMBER,
        v => {
            let [_, r, g, b] = v.to_be_bytes();
            Color32::from_rgb(r, g, b)
        }
    }
}

pub fn set_accent(c: Color32) {
    ACCENT.store(u32::from_be_bytes([255, c.r(), c.g(), c.b()]), Ordering::Relaxed);
}

pub fn hairline() -> Stroke {
    Stroke::new(1.0, Color32::from_rgba_unmultiplied(236, 232, 225, 22))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("barlow", include_bytes!("../assets/fonts/Barlow-Regular.ttf"));
    add("barlow-medium", include_bytes!("../assets/fonts/Barlow-Medium.ttf"));
    add("jetbrains", include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"));
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    fonts.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "barlow".into());
    fonts.families.get_mut(&FontFamily::Monospace).unwrap().insert(0, "jetbrains".into());
    let mut medium = vec!["barlow-medium".to_string()];
    medium.extend(fallback);
    fonts.families.insert(FontFamily::Name("medium".into()), medium);
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.interaction.selectable_labels = false;
        s.visuals.panel_fill = BG;
        s.visuals.window_fill = RAISED;
        s.visuals.extreme_bg_color = BG;
        s.visuals.override_text_color = Some(TEXT);
        s.visuals.selection.bg_fill = HOVER;
        s.visuals.selection.stroke = Stroke::new(1.0, TEXT);
        s.visuals.widgets.inactive.bg_fill = HOVER;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active, &mut s.visuals.widgets.open] {
            w.corner_radius = 8.into();
        }
        s.visuals.menu_corner_radius = 10.into();
        s.text_styles.insert(egui::TextStyle::Button, body(14.0));
        s.text_styles.insert(egui::TextStyle::Body, body(14.0));
    });
}
