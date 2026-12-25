//! Colours and fonts. The shared ones of all Hexa apps, whose greys are neutral so that pictures are judged fairly.
use eframe::egui::{self, Color32, FontData, FontFamily};
use hexa_ui::{Palette, VIEW};

pub fn accent(dark: bool) -> Color32 {
    Palette::new(&VIEW, dark).accent
}
/// Backdrop behind pictures, pages and video.
pub fn stage(dark: bool) -> Color32 {
    Color32::from_gray(if dark { 0x1B } else { 0xDF })
}
pub fn dim(ui: &egui::Ui) -> Color32 {
    Palette::new(&VIEW, ui.visuals().dark_mode).dim
}

#[cfg(windows)]
pub fn fonts(ctx: &egui::Context) {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut f = hexa_ui::fonts();
    let mut add = |file: &str, name: &str| {
        let Ok(bytes) = std::fs::read(format!("{dir}\\Fonts\\{file}")) else { return };
        f.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(bytes)));
        for fam in [FontFamily::Proportional, FontFamily::Monospace] { f.families.entry(fam).or_default().push(name.into()) }
    };
    // Scripts that the shared fonts do not cover.
    add("msyh.ttc", "yahei");
    add("malgun.ttf", "malgun");
    ctx.set_fonts(f);
}

#[cfg(not(windows))]
pub fn fonts(ctx: &egui::Context) {
    let mut f = hexa_ui::fonts();
    let (p, m) = (FontFamily::Proportional, FontFamily::Monospace);
    // For each line, the first font that exists is used.
    #[cfg(unix)]
    let first = |list: &[&str]| list.iter().find_map(|n| std::fs::read(n).ok());
    let mut add = |name: &str, bytes: Option<Vec<u8>>, front: Option<&FontFamily>| {
        let Some(b) = bytes else { return };
        f.font_data.insert(name.into(), std::sync::Arc::new(FontData::from_owned(b)));
        for fam in [&p, &m] { let v = f.families.get_mut(fam).unwrap(); if front == Some(fam) { v.insert(0, name.into()) } else { v.push(name.into()) } }
    };
    #[cfg(target_os = "macos")]
    {
        add("code", first(&["/System/Library/Fonts/Menlo.ttc", "/System/Library/Fonts/Monaco.ttf"]), Some(&m));
        add("symbols", first(&["/System/Library/Fonts/Apple Symbols.ttf"]), None);
        add("chinese", first(&["/System/Library/Fonts/Hiragino Sans GB.ttc", "/System/Library/Fonts/STHeiti Light.ttc"]), None);
        add("korean", first(&["/System/Library/Fonts/AppleSDGothicNeo.ttc"]), None);
        add("arial", first(&["/System/Library/Fonts/Supplemental/Arial Unicode.ttf"]), None);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        add("text", first(&["/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/google-noto/NotoSans-Regular.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf"]), None);
        add("symbols", first(&["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf"]), None);
        add("cjk", first(&["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/google-noto-sans-cjk-fonts/NotoSansCJK-Regular.ttc", "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf"]), None);
    }
    // The "copy" symbol on code blocks, which most systems have no font for.
    add("pages", Some(include_bytes!("../assets/symbols.ttf").to_vec()), None);
    egui_phosphor::add_font_bytes_as_family(&mut f, "icons", egui_phosphor::Variant::Regular.font_bytes());
    // Icons first here; text is never drawn with this family.
    f.families.insert(FontFamily::Name("icons".into()), vec!["icons".into()]);
    ctx.set_fonts(f);
}

/// Writes a shortcut the way the keyboard of this computer has it.
pub fn keys(s: &str) -> std::borrow::Cow<'_, str> {
    if !cfg!(target_os = "macos") { return s.into() }
    s.replace("Ctrl+H", "Cmd+Shift+H").replace("Ctrl", "Cmd").replace("Alt+", "Option+").into()
}

/// Turns all movement on or off. egui's own panels, popups and scrolling follow it too.
pub fn set_motion(ctx: &egui::Context, on: bool) { hexa_ui::motion(ctx, on) }
/// Seconds that a movement takes, 0 without animations.
pub fn motion(ctx: &egui::Context) -> f32 { ctx.global_style().animation_time }
/// Time since the last frame. A slow frame, such as the first of a large picture, must not swallow a movement.
fn tick(ctx: &egui::Context) -> f32 { ctx.input(|i| i.stable_dt).min(0.05) }
/// The part of the way to its goal that something moves in this frame: fast at first, then slower.
pub fn ease(ctx: &egui::Context) -> f32 { if motion(ctx) == 0.0 { 1.0 } else { 1.0 - (-18.0 * tick(ctx)).exp() } }
/// Something new that appears: 0 in its first frame, then up to 1. `age` starts below 0.
pub fn appear(ctx: &egui::Context, age: &mut f32) -> f32 {
    let time = motion(ctx);
    if time == 0.0 { *age = f32::MAX }
    if *age >= time { return 1.0 }
    *age = if *age < 0.0 { 0.0 } else { *age + tick(ctx) };
    ctx.request_repaint();
    egui::emath::easing::cubic_out((*age / time).min(1.0))
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    // Switching themes must not switch the animations on or off.
    let on = motion(ctx) > 0.0;
    hexa_ui::install(ctx, &VIEW);
    set_motion(ctx, on);
    ctx.all_styles_mut(|s| s.url_in_tooltip = true);
}
