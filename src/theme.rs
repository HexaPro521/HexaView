//! Colours and fonts. Neutral greys so that pictures are judged fairly, with one teal accent.
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, vec2};

pub fn accent(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(64, 190, 172) } else { Color32::from_rgb(10, 116, 104) }
}
/// Backdrop behind pictures, pages and video.
pub fn stage(dark: bool) -> Color32 {
    if dark { Color32::from_rgb(24, 25, 26) } else { Color32::from_rgb(222, 224, 226) }
}
pub fn dim(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(148, 151, 155) } else { Color32::from_rgb(96, 100, 105) }
}

pub fn fonts(ctx: &egui::Context) {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut f = FontDefinitions::default();
    let mut add = |file: &str, name: &str, first: &[FontFamily], last: &[FontFamily]| {
        let Ok(bytes) = std::fs::read(format!("{dir}\\Fonts\\{file}")) else { return };
        f.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        for fam in first { f.families.entry(fam.clone()).or_default().insert(0, name.into()) }
        for fam in last { f.families.entry(fam.clone()).or_default().push(name.into()) }
    };
    let (p, m) = (FontFamily::Proportional, FontFamily::Monospace);
    add("segoeui.ttf", "segoe", &[p.clone()], &[m.clone()]);
    add("consola.ttf", "consolas", &[m.clone()], &[]);
    // Symbols and scripts that the two fonts above do not cover.
    add("seguisym.ttf", "symbols", &[], &[p.clone(), m.clone()]);
    add("msyh.ttc", "yahei", &[], &[p.clone(), m.clone()]);
    add("malgun.ttf", "malgun", &[], &[p, m]);
    // Icons: Windows 11 first, then Windows 10. Without either, buttons still have tooltips.
    let icons = ["SegoeIcons.ttf", "segmdl2.ttf"].iter().find_map(|n| std::fs::read(format!("{dir}\\Fonts\\{n}")).ok());
    let mut names = f.families[&FontFamily::Proportional].clone();
    if let Some(b) = icons { f.font_data.insert("icons".into(), std::sync::Arc::new(FontData::from_owned(b))); names.insert(0, "icons".into()) }
    f.families.insert(FontFamily::Name("icons".into()), names);
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let g = Color32::from_gray;
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_rgb(36, 37, 39);
        v.window_fill = Color32::from_rgb(42, 43, 46);
        v.extreme_bg_color = Color32::from_rgb(28, 29, 31);
        v.faint_bg_color = Color32::from_rgb(41, 42, 45);
        v.selection.bg_fill = Color32::from_rgb(24, 92, 84);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(214, 246, 240));
        v.hyperlink_color = accent(true);
        v.widgets.noninteractive.fg_stroke.color = g(218);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, g(58));
        v.widgets.inactive.fg_stroke.color = g(218);
    });
    ctx.style_mut_of(egui::Theme::Light, |s| {
        let v = &mut s.visuals;
        v.panel_fill = Color32::from_rgb(244, 245, 246);
        v.window_fill = Color32::from_rgb(250, 250, 251);
        v.extreme_bg_color = Color32::WHITE;
        v.faint_bg_color = Color32::from_rgb(238, 240, 241);
        v.selection.bg_fill = Color32::from_rgb(178, 226, 218);
        v.selection.stroke = Stroke::new(1.0, Color32::from_rgb(4, 62, 55));
        v.hyperlink_color = accent(false);
        v.widgets.noninteractive.fg_stroke.color = g(32);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, g(208));
        v.widgets.inactive.fg_stroke.color = g(32);
    });
    ctx.all_styles_mut(|s| {
        let w = &mut s.visuals.widgets;
        for x in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            x.corner_radius = CornerRadius::same(4);
            x.expansion = 0.0;
        }
        s.spacing.item_spacing = vec2(7.0, 5.0);
        s.spacing.button_padding = vec2(8.0, 4.0);
        s.url_in_tooltip = true;
    });
}
