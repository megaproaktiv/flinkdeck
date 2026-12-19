//! Draws a key's picture, once for the screen and once for the device.

use crate::icons;
use crate::model::*;
use ab_glyph::{Font, FontVec, GlyphId, PxScale, ScaleFont};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use tiny_skia::{Color, FilterQuality, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};

/// What changes on a key while it runs.
#[derive(Clone, Default, Hash)]
pub struct Live {
    /// Second state of a two-state key.
    pub second: bool,
    /// Seconds left and seconds in total.
    pub timer: Option<(u32, u32)>,
    pub pressed: bool,
}

// ---------------------------------------------------------------- pictures

#[derive(Clone)]
enum Picture {
    Loading,
    Missing,
    Ready(Arc<Art>),
}

/// A picture without the empty border many files have.
struct Art {
    pm: Pixmap,
    /// Colour of the border that was cut off, to be continued over the whole key.
    border: Option<Rgb>,
    trimmed: bool,
}

/// Cuts off transparent or single-coloured borders, so the drawing itself can fill the key.
fn trim(img: image::RgbaImage) -> (image::RgbaImage, Option<Rgb>, bool) {
    let (w, h) = img.dimensions();
    if w < 2 || h < 2 {
        return (img, None, false);
    }
    let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| img.get_pixel(x, y).0);
    let first = corners[0];
    let far = |a: [u8; 4], b: [u8; 4]| (0..3).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    let solid = corners.iter().all(|c| c[3] > 250 && far(*c, first) < 12);
    // Soft shadows around program icons count as border too.
    let drawn = |p: [u8; 4]| if solid { p[3] <= 250 || far(p, first) > 24 } else { p[3] > 100 };
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if drawn(p.0) {
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
        }
    }
    // Nothing found, or next to nothing: rather show the file as it is.
    if r <= l || b <= t || (r - l).max(b - t) * 10 < w.max(h) || (r - l, b - t) == (w, h) {
        return (img, None, false);
    }
    let border = solid.then_some([first[0], first[1], first[2]]);
    (image::imageops::crop_imm(&img, l, t, r - l, b - t).to_image(), border, true)
}

fn to_art(bytes: &[u8]) -> Option<Art> {
    let (img, border, trimmed) = trim(image::load_from_memory(bytes).ok()?.into_rgba8());
    let img = image::DynamicImage::from(img);
    let img = if img.width().max(img.height()) > 288 { img.thumbnail(288, 288) } else { img };
    Some(Art { pm: to_pixmap(&img.into_rgba8())?, border, trimmed })
}

/// Pictures are loaded in the background, so the window never waits for a file.
#[derive(Default)]
struct Pictures {
    map: Mutex<HashMap<String, Picture>>,
    on_ready: OnceLock<Box<dyn Fn() + Send + Sync>>,
}

static PICTURES: OnceLock<Pictures> = OnceLock::new();

fn pictures() -> &'static Pictures {
    PICTURES.get_or_init(Pictures::default)
}

pub fn on_picture_ready(f: impl Fn() + Send + Sync + 'static) {
    let _ = pictures().on_ready.set(Box::new(f));
}

const APP_PREFIX: &str = "app:";

fn picture(name: &str) -> Picture {
    let mut map = pictures().map.lock().unwrap();
    if let Some(p) = map.get(name) {
        return p.clone();
    }
    map.insert(name.into(), Picture::Loading);
    let name = name.to_string();
    std::thread::spawn(move || {
        let bytes = match name.strip_prefix(APP_PREFIX) {
            Some(app) => crate::system::file_icon_png(app),
            None => std::fs::read(&name).ok(),
        };
        let loaded = bytes.and_then(|b| to_art(&b));
        let state = loaded.map_or(Picture::Missing, |p| Picture::Ready(Arc::new(p)));
        pictures().map.lock().unwrap().insert(name, state);
        if let Some(f) = pictures().on_ready.get() {
            f();
        }
    });
    Picture::Loading
}

fn to_pixmap(img: &image::RgbaImage) -> Option<Pixmap> {
    let mut pm = Pixmap::new(img.width(), img.height())?;
    for (dst, src) in pm.pixels_mut().iter_mut().zip(img.pixels()) {
        let [r, g, b, a] = src.0;
        *dst = tiny_skia::ColorU8::from_rgba(r, g, b, a).premultiply();
    }
    Some(pm)
}

/// The picture a key wants to show, if it is one that has to be loaded.
fn picture_name(key: &Key) -> Option<String> {
    match (&key.look.icon, &key.action) {
        (Icon::Image(path), _) => Some(path.clone()),
        (Icon::Auto, Action::Open { path } | Action::CloseApp { path }) if !path.is_empty() => {
            Some(format!("{APP_PREFIX}{path}"))
        }
        _ => None,
    }
}

/// Equal for two keys that look the same, so each picture is drawn only once.
pub fn look_hash(key: &Key, live: &Live, size: u32) -> u64 {
    let mut h = DefaultHasher::new();
    (&key.look, key.action.icon(), key.action.has_two_states(), live, size).hash(&mut h);
    matches!(key.action, Action::Folder { .. }).hash(&mut h);
    if let Some(name) = picture_name(key) {
        let state = match picture(&name) {
            Picture::Loading => 0u8,
            Picture::Missing => 1,
            Picture::Ready(_) => 2,
        };
        (name, state).hash(&mut h);
    }
    h.finish()
}

// ---------------------------------------------------------------- text

const TITLE_FONTS: &[(&str, u32)] = &[
    ("/System/Library/Fonts/Avenir Next.ttc", 2),
    ("/System/Library/Fonts/HelveticaNeue.ttc", 1),
    ("C:\\Windows\\Fonts\\seguisb.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
];
const SPARE_FONTS: &[(&str, u32)] = &[
    ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
    ("C:\\Windows\\Fonts\\seguisym.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
];

fn open_font(list: &[(&str, u32)]) -> FontVec {
    list.iter()
        .find_map(|(p, i)| FontVec::try_from_vec_and_index(std::fs::read(p).ok()?, *i).ok())
        .unwrap_or_else(|| {
            let spare = eframe::egui::FontDefinitions::default();
            let data = spare.font_data.get("Ubuntu-Light").expect("built-in font");
            FontVec::try_from_vec((*data.font).as_ref().to_vec()).expect("built-in font")
        })
}

fn title_font() -> &'static FontVec {
    static F: OnceLock<FontVec> = OnceLock::new();
    F.get_or_init(|| open_font(TITLE_FONTS))
}

/// Only opened when a title has a character the title font lacks.
fn spare_font() -> &'static FontVec {
    static F: OnceLock<FontVec> = OnceLock::new();
    F.get_or_init(|| open_font(SPARE_FONTS))
}

fn glyph(c: char) -> (&'static FontVec, GlyphId) {
    let id = title_font().glyph_id(c);
    if id.0 != 0 {
        return (title_font(), id);
    }
    (spare_font(), spare_font().glyph_id(c))
}

fn text_width(s: &str, px: f32) -> f32 {
    s.chars()
        .map(|c| {
            let (f, id) = glyph(c);
            f.as_scaled(PxScale::from(px)).h_advance(id)
        })
        .sum()
}

fn draw_text(pm: &mut Pixmap, s: &str, mut x: f32, baseline: f32, px: f32, color: Rgb) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    for c in s.chars() {
        let (font, id) = glyph(c);
        let g = id.with_scale_and_position(px, ab_glyph::point(x, baseline));
        x += font.as_scaled(PxScale::from(px)).h_advance(id);
        let Some(outline) = font.outline_glyph(g) else { continue };
        let b = outline.px_bounds();
        let pixels = pm.pixels_mut();
        outline.draw(|gx, gy, cover| {
            let (px, py) = (b.min.x as i32 + gx as i32, b.min.y as i32 + gy as i32);
            if px < 0 || py < 0 || px >= w || py >= h {
                return;
            }
            let p = &mut pixels[(py * w + px) as usize];
            let cover = cover.clamp(0.0, 1.0);
            let mix = |old: u8, new: u8| (old as f32 * (1.0 - cover) + new as f32 * cover).round() as u8;
            let a = mix(p.alpha(), 255);
            *p = PremultipliedColorU8::from_rgba(
                mix(p.red(), color[0]).min(a),
                mix(p.green(), color[1]).min(a),
                mix(p.blue(), color[2]).min(a),
                a,
            )
            .unwrap_or(*p);
        });
    }
}

/// Breaks a title into lines that fit, at most `max`; the last one ends in "…" when text is left.
fn wrap(text: &str, px: f32, width: f32, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if line.is_empty() || text_width(&longer, px) <= width {
                line = longer;
            } else {
                lines.push(std::mem::replace(&mut line, word.to_string()));
            }
        }
        lines.push(line);
    }
    let cut = lines.len() > max;
    lines.truncate(max);
    let last = lines.len().saturating_sub(1);
    for (i, l) in lines.iter_mut().enumerate() {
        let mut dots = cut && i == last;
        while !l.is_empty() && text_width(l, px) + if dots { text_width("…", px) } else { 0.0 } > width {
            l.pop();
            dots = true;
        }
        if dots {
            l.push('…');
        }
    }
    lines
}

// ---------------------------------------------------------------- keys

pub fn key_picture(key: &Key, live: &Live, size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("key size");
    let s = size as f32;
    let look = &key.look;
    let [r, g, b] = look.back;
    pm.fill(Color::from_rgba8(r, g, b, 255));

    let timer = live.timer.map(|(left, _)| {
        if left >= 3600 {
            format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
        } else {
            format!("{}:{:02}", left / 60, left % 60)
        }
    });
    let title = look.title.trim();
    let show_title = look.show_title && !title.is_empty();

    // Titles get smaller until their longest word fits.
    let room = s * 0.9;
    let mut px = s * look.title_size as f32 / 100.0 * 1.25;
    let widest = title.split_whitespace().map(|w| text_width(w, px)).fold(0.0, f32::max);
    if widest > room {
        px = (px * room / widest).max(s * 0.13);
    }
    let lines = if show_title { wrap(title, px, room, 3) } else { Vec::new() };
    let line_h = px * 1.02;
    let text_h = line_h * lines.len() as f32;
    let edge = s * 0.06;

    // The picture gets all the room the title leaves. A title in the middle lies on it.
    let margin = s * 0.05;
    let gap = s * 0.035;
    let over = lines.is_empty() || look.title_pos == TitlePos::Middle;
    let (top, bottom) = match look.title_pos {
        _ if over => (margin, s - margin),
        TitlePos::Top => (edge + text_h + gap, s - margin),
        _ => (margin, s - edge - text_h - gap),
    };
    if let Some(t) = &timer {
        let (left, total) = live.timer.unwrap_or((0, 1));
        let mut tpx = s * 0.36;
        tpx = tpx.min(tpx * s * 0.84 / text_width(t, tpx));
        let mid = (top + bottom) / 2.0;
        draw_text(&mut pm, t, (s - text_width(t, tpx)) / 2.0, mid + tpx * 0.27, tpx, look.icon_color);
        let share = left as f32 / total.max(1) as f32;
        let [r, g, b] = look.icon_color;
        icons::fill_rect(&mut pm, 0.0, 0.0, s, s * 0.05, Color::from_rgba8(0, 0, 0, 90));
        icons::fill_rect(&mut pm, 0.0, 0.0, s * share, s * 0.05, Color::from_rgba8(r, g, b, 255));
    } else {
        let own = matches!(look.icon, Icon::Image(_));
        let (wide, high) = (s - margin * 2.0, bottom - top);
        let mid = (top + bottom) / 2.0;
        // As large as fits, whatever the shape.
        let sign = |pm: &mut Pixmap, name: &str| {
            const WEIGHT: f32 = 6.0;
            let Some((l, t, w, h)) = icons::extent(name, WEIGHT) else { return };
            let scale = (wide / w).min(high / h);
            let (x, y) = (s / 2.0 - (l + w / 2.0) * scale, mid - (t + h / 2.0) * scale);
            icons::draw(pm, name, x, y, scale * 100.0, look.icon_color, WEIGHT);
        };
        match picture_name(key).map(|n| picture(&n)) {
            Some(Picture::Ready(art)) => {
                let (pw, ph) = (art.pm.width() as f32, art.pm.height() as f32);
                if let (Some([r, g, b]), true) = (art.border, own) {
                    pm.fill(Color::from_rgba8(r, g, b, 255));
                }
                let (scale, cy) = if own && over && !art.trimmed {
                    // A picture without any border may cover the key to its edges.
                    (s / pw.min(ph), s / 2.0)
                } else {
                    ((wide / pw).min(high / ph), mid)
                };
                let (x, y) = (s / 2.0 - pw * scale / 2.0, cy - ph * scale / 2.0);
                let t = Transform::from_row(scale, 0.0, 0.0, scale, x, y);
                let paint = PixmapPaint { quality: FilterQuality::Bicubic, ..Default::default() };
                pm.draw_pixmap(0, 0, art.pm.as_ref(), &paint, t, None);
            }
            Some(Picture::Loading) => {}
            Some(Picture::Missing) if own => sign(&mut pm, "image"),
            _ => match &look.icon {
                Icon::None => {}
                Icon::Builtin(n) => sign(&mut pm, n),
                _ => sign(&mut pm, key.action.icon()),
            },
        }
    }

    let first = match look.title_pos {
        TitlePos::Top => edge,
        TitlePos::Middle => (s - text_h) / 2.0,
        TitlePos::Bottom => s - edge - text_h,
    };
    for (i, l) in lines.iter().enumerate() {
        let x = (s - text_width(l, px)) / 2.0;
        draw_text(&mut pm, l, x, first + line_h * i as f32 + px * 0.78, px, look.title_color);
    }

    if key.action.has_two_states() {
        // Two dots show which half of the pair is next.
        let r = s * 0.035;
        for (i, x) in [s * 0.86, s * 0.94].into_iter().enumerate() {
            let on = (i == 1) == live.second;
            let mut b = tiny_skia::PathBuilder::new();
            b.push_circle(x - s * 0.02, s * 0.08, r);
            let mut p = tiny_skia::Paint { anti_alias: true, ..Default::default() };
            let [cr, cg, cb] = look.icon_color;
            p.set_color(Color::from_rgba8(cr, cg, cb, if on { 255 } else { 80 }));
            if let Some(path) = b.finish() {
                pm.fill_path(&path, &p, tiny_skia::FillRule::Winding, Transform::identity(), None);
            }
        }
    }
    if live.pressed {
        icons::fill_rect(&mut pm, 0.0, 0.0, s, s, Color::from_rgba8(0, 0, 0, 80));
    }
    pm
}

/// The key that leads out of a folder.
pub fn back_key() -> Key {
    let look = Look {
        icon: Icon::Builtin("back".into()),
        back: [28, 34, 37],
        ..Default::default()
    };
    Key { id: 0, action: Action::Nothing, look }
}

pub fn to_rgb(pm: &Pixmap) -> image::RgbImage {
    let data = pm.pixels().iter().flat_map(|p| [p.red(), p.green(), p.blue()]).collect();
    image::RgbImage::from_raw(pm.width(), pm.height(), data).expect("picture size")
}

/// The strip above the dials: one field per dial.
pub fn strip_picture(fields: &[Option<(&str, &str)>], w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("strip size");
    pm.fill(Color::from_rgba8(20, 26, 28, 255));
    let step = w as f32 / fields.len().max(1) as f32;
    let h = h as f32;
    for (i, f) in fields.iter().enumerate() {
        let Some((icon, text)) = f else { continue };
        let x = step * i as f32;
        icons::draw(&mut pm, icon, x + h * 0.16, h * 0.28, h * 0.44, [255, 138, 61], 7.0);
        let px = h * 0.25;
        let line = wrap(text, px, step - h * 0.8, 1).pop().unwrap_or_default();
        draw_text(&mut pm, &line, x + h * 0.7, h * 0.59, px, [245, 247, 246]);
    }
    pm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_stay_inside() {
        let px = 20.0;
        for t in ["Donaudampfschifffahrtsgesellschaft", "eins zwei drei vier fünf sechs sieben", "a\nb\nc\nd\ne"] {
            let lines = wrap(t, px, 80.0, 3);
            assert!(lines.len() <= 3);
            for l in lines {
                assert!(text_width(&l, px) <= 80.0, "{l}");
            }
        }
    }

    /// A white disc of `d` in the middle of a 200 pixel picture.
    fn disc(d: i32, back: [u8; 4]) -> image::RgbaImage {
        image::RgbaImage::from_fn(200, 200, |x, y| {
            let (x, y) = (x as i32 - 100, y as i32 - 100);
            image::Rgba(if x * x + y * y < d * d / 4 { [255; 4] } else { back })
        })
    }

    #[test]
    fn empty_borders_are_cut_off() {
        for (back, border) in [([0, 0, 0, 0], None), ([10, 20, 30, 255], Some([10, 20, 30]))] {
            let (img, b, trimmed) = trim(disc(80, back));
            assert!(trimmed && (78..=80).contains(&img.width()), "{}", img.width());
            assert_eq!(b, border);
        }
        assert!(!trim(image::RgbaImage::from_pixel(50, 50, image::Rgba([9, 9, 9, 255]))).2);
    }

    /// Rows of the key that show something in the icon's colour.
    fn rows(k: &Key, size: u32) -> (u32, u32) {
        let img = to_rgb(&key_picture(k, &Live::default(), size));
        let lit = |y: &u32| (0..size).any(|x| img.get_pixel(x, *y).0[0] > 200);
        ((0..size).find(lit).unwrap(), (0..size).rev().find(lit).unwrap())
    }

    #[test]
    fn pictures_fill_the_room_and_stay_off_the_title() {
        let file = std::env::temp_dir().join(format!("flinkdeck-{}.png", new_id()));
        disc(80, [0, 0, 0, 0]).save(&file).unwrap();
        let mut k = Key::new(Action::Nothing);
        k.look.back = [0, 0, 0];
        k.look.title_color = [0, 0, 0]; // invisible, so only the picture is measured
        k.look.title = "PowerPoint".into();
        for icon in [Icon::Image(file.to_string_lossy().into()), Icon::Builtin("dice".into())] {
            k.look.icon = icon;
            for _ in 0..200 {
                if !picture_name(&k).is_some_and(|n| matches!(picture(&n), Picture::Loading)) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let (top, bottom) = rows(&k, 200);
            assert!((8..=13).contains(&top), "{top}");
            // The title takes the last 26 % or so.
            assert!((128..=148).contains(&bottom), "{bottom}");
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn draws_in_under_three_milliseconds() {
        let mut k = Key::new(Action::Timer { seconds: 60 });
        k.look.title = "Pause".into();
        key_picture(&k, &Live::default(), 96);
        let t = std::time::Instant::now();
        for _ in 0..32 {
            key_picture(&k, &Live::default(), 96);
        }
        let each = t.elapsed() / 32;
        eprintln!("eine Taste: {each:?}");
        assert!(each.as_micros() < 3000);
    }
}
