//! Colours, fonts and spacing of the window.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, TextStyle,
};

#[derive(Clone, Copy)]
pub struct Theme {
    pub back: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub good: Color32,
    pub bad: Color32,
    pub slab: Color32,
    pub slab_edge: Color32,
    pub well: Color32,
}

const fn c(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const DARK: Theme = Theme {
    back: c(0x172023),
    panel: c(0x1e292c),
    raised: c(0x2a373b),
    hover: c(0x35454a),
    line: c(0x2c3a3e),
    ink: c(0xe9efee),
    soft: c(0x9db0b1),
    accent: c(0xff8a3d),
    on_accent: c(0x24120a),
    good: c(0x5fcf9a),
    bad: c(0xff7a66),
    slab: c(0x0c1214),
    slab_edge: c(0x2b383c),
    well: c(0x182124),
};

pub const LIGHT: Theme = Theme {
    back: c(0xdfe5e5),
    panel: c(0xf1f4f4),
    raised: c(0xffffff),
    hover: c(0xe3eae9),
    line: c(0xced8d8),
    ink: c(0x17211f),
    soft: c(0x52646a),
    accent: c(0xc9500f),
    on_accent: c(0xffffff),
    good: c(0x117a50),
    bad: c(0xb3301c),
    slab: c(0x1b2427),
    slab_edge: c(0x36454a),
    well: c(0x28343800 >> 8),
};

pub fn of(dark: bool) -> Theme {
    if dark { DARK } else { LIGHT }
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

pub fn fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let plain = f.families[&FontFamily::Proportional].clone();
    let mut strong = plain.clone();
    let file = ["/System/Library/Fonts/Avenir Next.ttc", "/System/Library/Fonts/HelveticaNeue.ttc"];
    if let Some((i, bytes)) = file.iter().enumerate().find_map(|(i, p)| Some((i, std::fs::read(p).ok()?))) {
        let (regular, bold) = [(5, 2), (0, 1)][i];
        for (name, index, family) in
            [("ui", regular, None), ("ui-strong", bold, Some(&mut strong))]
        {
            let mut d = FontData::from_owned(bytes.clone());
            d.index = index;
            f.font_data.insert(name.into(), d.into());
            match family {
                Some(list) => list.insert(0, name.into()),
                None => f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, name.into()),
            }
        }
    }
    f.families.insert(FontFamily::Name("strong".into()), strong);
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let t = of(dark);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, strong(18.0)),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size = egui::vec2(32.0, 28.0);
        s.spacing.window_margin = Margin::same(20);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.slider_width = 130.0;
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = t.back;
        v.window_fill = t.panel;
        v.window_stroke = Stroke::new(1.0, t.line);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: Color32::from_black_alpha(90) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(70) };
        v.extreme_bg_color = if dark { t.back } else { t.raised };
        v.text_edit_bg_color = Some(v.extreme_bg_color);
        v.selection.bg_fill = t.accent.gamma_multiply(if dark { 0.45 } else { 0.3 });
        v.selection.stroke = Stroke::new(1.5, t.accent);
        v.hyperlink_color = t.accent;
        v.weak_text_color = Some(t.soft);
        let r = CornerRadius::same(7);
        let w = &mut v.widgets;
        for (state, fill, line, ink) in [
            (&mut w.noninteractive, t.panel, t.line, t.ink),
            (&mut w.inactive, t.raised, t.line, t.ink),
            (&mut w.hovered, t.hover, t.soft, t.ink),
            (&mut w.active, t.hover, t.accent, t.ink),
            (&mut w.open, t.hover, t.line, t.ink),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, ink);
            state.corner_radius = r;
            state.expansion = 0.0;
        }
    });
}
