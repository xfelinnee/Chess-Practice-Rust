//! Colours, fonts, piece artwork and the few widgets every page shares.

use chesscore::board::*;
use chesscore::coach::Grade;
use eframe::egui::{self, *};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x2b, 0x2a, 0x28);
pub const RAIL: Color32 = Color32::from_rgb(0x20, 0x1f, 0x1d);
pub const PANEL: Color32 = Color32::from_rgb(0x24, 0x23, 0x21);
pub const CARD: Color32 = Color32::from_rgb(0x35, 0x33, 0x30);
pub const CARD_HOVER: Color32 = Color32::from_rgb(0x42, 0x40, 0x3c);
pub const TEXT: Color32 = Color32::from_rgb(0xec, 0xea, 0xe6);
pub const MUTED: Color32 = Color32::from_rgb(0xa9, 0xa5, 0x9e);
pub const GREEN: Color32 = Color32::from_rgb(0x7f, 0xb2, 0x4a);
pub const GREEN_DARK: Color32 = Color32::from_rgb(0x57, 0x86, 0x2f);
pub const RED: Color32 = Color32::from_rgb(0xe5, 0x53, 0x42);
pub const AMBER: Color32 = Color32::from_rgb(0xf0, 0xb4, 0x3c);
pub const BLUE: Color32 = Color32::from_rgb(0x6f, 0xa6, 0xd6);

pub const PANEL_W: f32 = 360.0;

/// (name, light, dark)
pub const BOARDS: [(&str, Color32, Color32); 4] = [
    ("Green", Color32::from_rgb(0xeb, 0xec, 0xd0), Color32::from_rgb(0x73, 0x95, 0x52)),
    ("Walnut", Color32::from_rgb(0xf0, 0xd9, 0xb5), Color32::from_rgb(0xb5, 0x88, 0x63)),
    ("Slate", Color32::from_rgb(0xdd, 0xe3, 0xe8), Color32::from_rgb(0x74, 0x8c, 0xa3)),
    ("Plum", Color32::from_rgb(0xe9, 0xe2, 0xee), Color32::from_rgb(0x8d, 0x75, 0xa3)),
];

pub fn grade_color(g: Grade) -> Color32 {
    match g {
        Grade::Brilliant => Color32::from_rgb(0x2b, 0xc0, 0xa4),
        Grade::Great => Color32::from_rgb(0x6f, 0xa6, 0xd6),
        Grade::Best | Grade::Excellent => GREEN,
        Grade::Good => Color32::from_rgb(0x98, 0xb4, 0x7c),
        Grade::Book => Color32::from_rgb(0xc7, 0x9d, 0x77),
        Grade::Forced => Color32::from_rgb(0x9a, 0x97, 0x91),
        Grade::Inaccuracy => AMBER,
        Grade::Miss => Color32::from_rgb(0xf0, 0x8a, 0x7a),
        Grade::Mistake => Color32::from_rgb(0xf2, 0x93, 0x4a),
        Grade::Blunder => RED,
    }
}
pub fn grade_mark(g: Grade) -> &'static str {
    match g {
        Grade::Brilliant => "!!",
        Grade::Great => "!",
        Grade::Best => "★",
        Grade::Excellent | Grade::Good => "✔",
        Grade::Book => "B",
        Grade::Forced => "=",
        Grade::Inaccuracy => "?!",
        Grade::Miss => "×",
        Grade::Mistake => "?",
        Grade::Blunder => "??",
    }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn head(s: impl Into<String>, size: f32) -> RichText {
    RichText::new(s).font(bold(size)).color(TEXT)
}
pub fn muted(s: impl Into<String>) -> RichText {
    RichText::new(s).color(MUTED)
}

pub fn install(ctx: &egui::Context) {
    // Use the fonts Windows already has; fall back to the built-in ones.
    let mut fonts = FontDefinitions::default();
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut bold_family = Vec::new();
    for (name, file) in [("segoe", "segoeui.ttf"), ("segoe-semibold", "seguisb.ttf"), ("symbols", "seguisym.ttf")] {
        if let Ok(data) = std::fs::read(format!("C:\\Windows\\Fonts\\{file}")) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(data)));
            let regular = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
            match name {
                "segoe" => regular.insert(0, name.into()),
                "symbols" => {
                    // Arrows, stars and ticks that the text fonts lack.
                    regular.insert(1.min(regular.len()), name.into());
                    bold_family.push(name.into());
                }
                _ => bold_family.push(name.into()),
            }
        }
    }
    bold_family.extend(fallback);
    fonts.families.insert(FontFamily::Name("bold".into()), bold_family);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);

    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, regular(15.0));
        s.text_styles.insert(TextStyle::Button, regular(15.0));
        s.text_styles.insert(TextStyle::Small, regular(12.5));
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.override_text_color = Some(TEXT);
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = RAIL;
        v.selection.bg_fill = GREEN_DARK;
        for (w, fill) in [
            (&mut v.widgets.inactive, CARD),
            (&mut v.widgets.hovered, CARD_HOVER),
            (&mut v.widgets.active, CARD_HOVER),
            (&mut v.widgets.open, CARD_HOVER),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.corner_radius = CornerRadius::same(7);
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.0;
        }
        // Keyboard focus and hover stay visible.
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_gray(0x70));
        v.widgets.active.bg_stroke = Stroke::new(1.0, GREEN);
    });
}

// ------------------------------------------------------------- buttons

thread_local! {
    /// Where each labelled button was last drawn, for the scripted UI test.
    pub static BUTTONS: std::cell::RefCell<std::collections::HashMap<String, Rect>> = Default::default();
}
pub fn note_button(label: &str, r: &Response) {
    if cfg!(feature = "devtools") {
        BUTTONS.with_borrow_mut(|b| b.insert(label.to_string(), r.rect));
    }
}

pub fn btn(ui: &mut Ui, label: &str) -> bool {
    btn_on(ui, label, true)
}
pub fn btn_on(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    let r = ui.add_enabled(enabled, Button::new(label).min_size(vec2(0.0, 34.0)));
    note_button(label, &r);
    r.clicked()
}
/// The main action of a panel: full width, green.
pub fn primary(ui: &mut Ui, label: &str) -> bool {
    let b = Button::new(RichText::new(label).font(bold(17.0)).color(Color32::WHITE))
        .fill(GREEN_DARK);
    let r = ui.add_sized([ui.available_width(), 44.0], b);
    note_button(label, &r);
    r.clicked()
}
/// Equal-width buttons in a row; returns the index of the one clicked.
pub fn btn_row(ui: &mut Ui, labels: &[(&str, bool)]) -> Option<usize> {
    let mut hit = None;
    let gap = ui.spacing().item_spacing.x;
    let w = (ui.available_width() - gap * (labels.len() as f32 - 1.0)) / labels.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding.x = 4.0;
        for (i, (l, on)) in labels.iter().enumerate() {
            let r = ui.add_enabled(*on, Button::new(*l).min_size(vec2(w, 36.0)));
            note_button(l, &r);
            if r.clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}
/// Row of mutually exclusive choices.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, options: &[(T, &str)]) -> bool {
    let mut changed = false;
    let gap = 4.0;
    let w = (ui.available_width() - gap * (options.len() as f32 - 1.0)) / options.len() as f32;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.spacing_mut().button_padding.x = 4.0;
        for (v, label) in options {
            let on = *value == *v;
            let text = RichText::new(*label).color(if on { Color32::WHITE } else { MUTED });
            let r = ui.add(Button::new(text).fill(if on { GREEN_DARK } else { CARD }).min_size(vec2(w, 34.0)));
            note_button(label, &r);
            if r.clicked() && !on {
                *value = *v;
                changed = true;
            }
        }
    });
    changed
}

/// A checkbox whose box is easy to see.
pub fn check(ui: &mut Ui, value: &mut bool, label: &str) -> bool {
    ui.scope(|ui| {
        ui.spacing_mut().icon_width = 19.0;
        ui.spacing_mut().icon_width_inner = 12.0;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_gray(0x78));
        ui.checkbox(value, label).changed()
    })
    .inner
}
/// Left-aligned text in a fixed-width column.
pub fn cell(ui: &mut Ui, width: f32, text: String) {
    let (r, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, text, regular(15.0), TEXT);
}

pub fn card<R>(ui: &mut Ui, fill: Color32, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(fill)
        .corner_radius(9)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Buttons need to stand out from the card they sit on.
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.weak_bg_fill = CARD_HOVER;
            w.hovered.weak_bg_fill = Color32::from_rgb(0x50, 0x4d, 0x48);
            add(ui)
        })
        .inner
}

/// A round badge with the grade's symbol.
pub fn badge(p: &Painter, center: Pos2, radius: f32, g: Grade) {
    p.circle_filled(center + vec2(0.0, 1.0), radius + 0.5, Color32::from_black_alpha(90));
    p.circle_filled(center, radius, grade_color(g));
    p.text(center, Align2::CENTER_CENTER, grade_mark(g), bold(radius * 1.25), Color32::WHITE);
}

// ------------------------------------------------------------- artwork

const SVG: [&str; 6] = [
    include_str!("../../assets/pieces/pawn.svg"),
    include_str!("../../assets/pieces/knight.svg"),
    include_str!("../../assets/pieces/bishop.svg"),
    include_str!("../../assets/pieces/rook.svg"),
    include_str!("../../assets/pieces/queen.svg"),
    include_str!("../../assets/pieces/king.svg"),
];

fn raster(color: u8, pt: u8, px: u32) -> ColorImage {
    let (fill, line, detail) =
        if color == WHITE { ("#f8f6f1", "#45403a", "#5a544c") } else { ("#55504b", "#1d1b19", "#d9d4cb") };
    let svg = SVG[pt as usize].replace("FILL", fill).replace("LINE", line).replace("DETAIL", detail);
    let tree = resvg::usvg::Tree::from_str(&svg, &Default::default(), &Default::default()).expect("piece artwork");
    let mut map = resvg::tiny_skia::Pixmap::new(px, px).unwrap();
    let k = px as f32 / 100.0;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    ColorImage::from_rgba_premultiplied([px as usize; 2], map.data())
}

pub fn window_icon() -> IconData {
    let img = raster(WHITE, KNIGHT, 64);
    let rgba = img.pixels().iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    IconData { rgba, width: 64, height: 64 }
}

/// Piece images, redrawn from vectors at exactly the size on screen.
#[derive(Default)]
pub struct Art {
    px: u32,
    tex: Vec<TextureHandle>,
}
impl Art {
    pub fn prepare(&mut self, ctx: &egui::Context, square: f32) {
        let px = ((square * ctx.pixels_per_point()).round() as u32).clamp(24, 400);
        if px == self.px {
            return;
        }
        self.px = px;
        self.tex = (0..12)
            .map(|i| ctx.load_texture(format!("p{i}"), raster(i / 6, i % 6, px), TextureOptions::LINEAR))
            .collect();
    }
    pub fn piece(&self, p: &Painter, rect: Rect, color: u8, pt: u8, tint: Color32) {
        if let Some(t) = self.tex.get((color * 6 + pt) as usize) {
            p.image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
        }
    }
}
