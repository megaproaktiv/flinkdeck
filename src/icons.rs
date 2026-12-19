//! The app's own icon set, drawn as paths on a 100 x 100 grid.
//!
//! Each shape starts with S (line) or F (filled), then:
//! M x y, L x y, Q x y x y, C x y x y x y, Z, O x y r (circle),
//! R x y w h r (rounded box), A x y r from to (arc in degrees, clockwise from the right).

use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

pub const ICONS: &[(&str, &[&str])] = &[
    ("window", &["S R 14 20 72 60 10", "S M 14 39 L 86 39", "F O 26 29.5 3.5", "F O 37 29.5 3.5"]),
    ("power", &["S M 50 14 L 50 46", "S A 50 54 32 -52 232"]),
    ("globe", &["S O 50 50 36", "S M 14 50 L 86 50", "S M 50 14 C 28 34 28 66 50 86 C 72 66 72 34 50 14"]),
    ("keyboard", &["S R 10 26 80 48 10", "F O 27 42 4", "F O 42 42 4", "F O 58 42 4", "F O 73 42 4", "S M 34 59 L 66 59"]),
    ("swap", &["S M 18 36 L 80 36", "S M 64 20 L 80 36 L 64 52", "S M 82 66 L 20 66", "S M 36 50 L 20 66 L 36 82"]),
    ("text", &["S M 22 30 L 22 20 L 78 20 L 78 30", "S M 50 20 L 50 80", "S M 38 80 L 62 80"]),
    ("terminal", &["S R 12 18 76 64 10", "S M 29 38 L 43 50 L 29 62", "S M 52 63 L 70 63"]),
    ("play", &["F M 30 17 Q 30 12 35 15 L 81 46 Q 86 50 81 54 L 35 85 Q 30 88 30 83 Z"]),
    ("pause", &["F R 26 18 17 64 5", "F R 57 18 17 64 5"]),
    ("stop", &["F R 22 22 56 56 8"]),
    ("next", &["F M 20 22 Q 20 17 25 20 L 64 47 Q 68 50 64 53 L 25 80 Q 20 83 20 78 Z", "F R 71 18 11 64 4"]),
    ("previous", &["F M 80 22 Q 80 17 75 20 L 36 47 Q 32 50 36 53 L 75 80 Q 80 83 80 78 Z", "F R 18 18 11 64 4"]),
    ("volume-up", &["F M 12 38 L 27 38 L 46 22 L 46 78 L 27 62 L 12 62 Z", "S A 46 50 18 -42 42", "S A 46 50 36 -42 42"]),
    ("volume-down", &["F M 20 38 L 35 38 L 54 22 L 54 78 L 35 62 L 20 62 Z", "S A 54 50 20 -42 42"]),
    ("mute", &["F M 12 38 L 27 38 L 46 22 L 46 78 L 27 62 L 12 62 Z", "S M 62 38 L 86 62", "S M 86 38 L 62 62"]),
    ("note", &["S M 38 72 L 38 24 L 80 16 L 80 64", "F O 27 73 12", "F O 69 65 12"]),
    ("timer", &["S O 50 57 30", "S M 50 57 L 50 40", "S M 40 13 L 60 13", "S M 75 27 L 81 33"]),
    ("layers", &["S M 50 14 L 86 33 L 50 52 L 14 33 Z", "S M 14 51 L 50 70 L 86 51", "S M 14 68 L 50 87 L 86 68"]),
    ("toggle", &["S R 10 29 80 42 21", "F O 69 50 12"]),
    ("dice", &["S R 17 17 66 66 13", "F O 35 35 6", "F O 65 35 6", "F O 50 50 6", "F O 35 65 6", "F O 65 65 6"]),
    ("folder", &["S M 12 74 L 12 28 Q 12 21 19 21 L 37 21 L 47 33 L 81 33 Q 88 33 88 40 L 88 74 Q 88 81 81 81 L 19 81 Q 12 81 12 74 Z"]),
    ("back", &["S M 40 20 L 14 46 L 40 72", "S M 16 46 L 62 46 Q 86 46 86 66 L 86 80"]),
    ("cards", &["S R 12 34 58 50 9", "S M 30 18 L 78 18 Q 88 18 88 28 L 88 66"]),
    ("page", &["S R 22 13 56 74 9", "S M 37 36 L 63 36", "S M 37 52 L 63 52"]),
    ("page-next", &["S R 12 17 42 66 9", "S M 70 32 L 88 50 L 70 68"]),
    ("page-previous", &["S R 46 17 42 66 9", "S M 30 32 L 12 50 L 30 68"]),
    ("sun", &["S O 50 50 16", "S M 50 12 L 50 20", "S M 50 80 L 50 88", "S M 12 50 L 20 50", "S M 80 50 L 88 50", "S M 23 23 L 29 29", "S M 71 71 L 77 77", "S M 77 23 L 71 29", "S M 29 71 L 23 77"]),
    ("moon", &["F M 46 14 C 26 34 40 70 80 64 C 70 86 40 92 23 72 C 6 50 18 20 46 14 Z"]),
    ("tag", &["S M 14 20 Q 14 14 20 14 L 48 14 L 86 52 L 52 86 L 14 48 Z", "F O 32 32 6"]),
    ("star", &["F M 50 12 L 61 38 L 89 40 L 67 58 L 75 86 L 50 70 L 25 86 L 33 58 L 11 40 L 39 38 Z"]),
    ("heart", &["F M 50 86 C 4 54 10 18 32 18 C 42 18 48 25 50 31 C 52 25 58 18 68 18 C 90 18 96 54 50 86 Z"]),
    ("home", &["S M 14 48 L 50 16 L 86 48", "S M 25 42 L 25 84 L 75 84 L 75 42"]),
    ("mail", &["S R 12 22 76 56 9", "S M 16 29 L 50 55 L 84 29"]),
    ("chat", &["S M 24 18 L 76 18 Q 88 18 88 30 L 88 56 Q 88 68 76 68 L 48 68 L 28 86 L 28 68 L 24 68 Q 12 68 12 56 L 12 30 Q 12 18 24 18 Z"]),
    ("calendar", &["S R 14 20 72 66 10", "S M 14 41 L 86 41", "S M 33 12 L 33 26", "S M 67 12 L 67 26"]),
    ("camera", &["S R 10 28 80 54 11", "S O 50 55 15", "S M 34 28 L 40 17 L 60 17 L 66 28"]),
    ("mic", &["F R 37 12 26 46 13", "S A 50 46 29 0 180", "S M 50 75 L 50 88"]),
    ("video", &["S R 10 27 54 46 10", "F M 70 45 L 90 31 L 90 69 L 70 55 Z"]),
    ("bulb", &["S M 37 68 C 37 56 22 54 22 38 C 22 4 78 4 78 38 C 78 54 63 56 63 68 Z", "S M 40 83 L 60 83"]),
    ("bolt", &["F M 58 10 L 20 56 L 46 56 L 40 90 L 80 42 L 53 42 Z"]),
    ("lock", &["S R 20 44 60 42 9", "S M 32 44 L 32 32 C 32 8 68 8 68 32 L 68 44"]),
    ("gear", &["S O 50 50 13", "S O 50 50 29", "S M 50 12 L 50 20", "S M 50 80 L 50 88", "S M 12 50 L 20 50", "S M 80 50 L 88 50", "S M 23 23 L 28.5 28.5", "S M 71.5 71.5 L 77 77", "S M 77 23 L 71.5 28.5", "S M 28.5 71.5 L 23 77"]),
    ("search", &["S O 43 43 27", "S M 63 63 L 86 86"]),
    ("plus", &["S M 50 18 L 50 82", "S M 18 50 L 82 50"]),
    ("minus", &["S M 18 50 L 82 50"]),
    ("check", &["S M 16 54 L 40 78 L 84 24"]),
    ("cross", &["S M 22 22 L 78 78", "S M 78 22 L 22 78"]),
    ("trash", &["S M 14 26 L 86 26", "S M 38 26 L 38 14 L 62 14 L 62 26", "S M 24 26 L 29 86 L 71 86 L 76 26"]),
    ("image", &["S R 12 18 76 64 10", "F O 34 38 7", "S M 14 74 L 40 54 L 54 66 L 68 50 L 86 68"]),
    ("undo", &["S M 34 16 L 14 36 L 34 56", "S M 16 36 L 58 36 C 94 36 94 82 58 82 L 36 82"]),
    ("redo", &["S M 66 16 L 86 36 L 66 56", "S M 84 36 L 42 36 C 6 36 6 82 42 82 L 64 82"]),
    ("up", &["S M 20 64 L 50 34 L 80 64"]),
    ("down", &["S M 20 36 L 50 66 L 80 36"]),
    ("usb", &["S R 30 46 40 40 8", "S M 38 46 L 38 16 L 62 16 L 62 46", "F O 46 28 3", "F O 54 28 3"]),
];

/// Icons offered for keys; the rest belongs to the window.
pub const FOR_KEYS: usize = 41;

fn shape(spec: &str) -> Option<Path> {
    let mut b = PathBuilder::new();
    let mut it = spec.split_ascii_whitespace().skip(1);
    while let Some(op) = it.next() {
        let mut n = || it.next().and_then(|t| t.parse::<f32>().ok()).expect("icon number");
        match op {
            "M" => b.move_to(n(), n()),
            "L" => b.line_to(n(), n()),
            "Q" => b.quad_to(n(), n(), n(), n()),
            "C" => b.cubic_to(n(), n(), n(), n(), n(), n()),
            "Z" => b.close(),
            "O" => b.push_circle(n(), n(), n()),
            "R" => rounded(&mut b, n(), n(), n(), n(), n()),
            "A" => {
                let (x, y, r, from, to) = (n(), n(), n(), n(), n());
                arc(&mut b, x, y, r, from, to);
            }
            _ => panic!("unknown icon command {op}"),
        }
    }
    b.finish()
}

pub fn rounded(b: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let k = r * 0.448; // distance of the control points that makes a round corner
    let (x2, y2) = (x + w, y + h);
    b.move_to(x + r, y);
    b.line_to(x2 - r, y);
    b.cubic_to(x2 - k, y, x2, y + k, x2, y + r);
    b.line_to(x2, y2 - r);
    b.cubic_to(x2, y2 - k, x2 - k, y2, x2 - r, y2);
    b.line_to(x + r, y2);
    b.cubic_to(x + k, y2, x, y2 - k, x, y2 - r);
    b.line_to(x, y + r);
    b.cubic_to(x, y + k, x + k, y, x + r, y);
    b.close();
}

pub fn arc(b: &mut PathBuilder, x: f32, y: f32, r: f32, from: f32, to: f32) {
    let steps = ((to - from).abs() / 6.0).ceil().max(1.0) as i32;
    for i in 0..=steps {
        let a = (from + (to - from) * i as f32 / steps as f32).to_radians();
        let (px, py) = (x + r * a.cos(), y + r * a.sin());
        if i == 0 { b.move_to(px, py) } else { b.line_to(px, py) }
    }
}

/// What an icon really covers on its grid, lines included: left, top, width, height.
pub fn extent(name: &str, weight: f32) -> Option<(f32, f32, f32, f32)> {
    let (_, shapes) = ICONS.iter().find(|i| i.0 == name)?;
    let mut all: Option<(f32, f32, f32, f32)> = None;
    for s in *shapes {
        let path = shape(s)?;
        let pad = if s.starts_with('F') { 0.0 } else { weight / 2.0 };
        let b = path.compute_tight_bounds()?;
        let (l, t, r, d) = (b.left() - pad, b.top() - pad, b.right() + pad, b.bottom() + pad);
        all = Some(match all {
            None => (l, t, r, d),
            Some(a) => (a.0.min(l), a.1.min(t), a.2.max(r), a.3.max(d)),
        });
    }
    all.map(|(l, t, r, d)| (l, t, r - l, d - t))
}

pub fn draw(pm: &mut Pixmap, name: &str, x: f32, y: f32, size: f32, color: [u8; 3], weight: f32) {
    let Some((_, shapes)) = ICONS.iter().find(|i| i.0 == name) else { return };
    let mut paint = Paint::default();
    paint.set_color(Color::from_rgba8(color[0], color[1], color[2], 255));
    paint.anti_alias = true;
    let t = Transform::from_row(size / 100.0, 0.0, 0.0, size / 100.0, x, y);
    let stroke = Stroke {
        width: weight,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Default::default()
    };
    for s in *shapes {
        let Some(path) = shape(s) else { continue };
        if s.starts_with('F') {
            pm.fill_path(&path, &paint, FillRule::Winding, t, None);
        } else {
            pm.stroke_path(&path, &paint, &stroke, t, None);
        }
    }
}

/// The program's own icon: a slab with four keys, one of them lit.
pub fn app_icon(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 100.0;
    let mut fill = |x: f32, y: f32, w: f32, r: f32, c: [u8; 3]| {
        let mut b = PathBuilder::new();
        rounded(&mut b, x, y, w, w, r);
        let mut p = Paint::default();
        p.set_color(Color::from_rgba8(c[0], c[1], c[2], 255));
        if let Some(path) = b.finish() {
            pm.fill_path(&path, &p, FillRule::Winding, Transform::from_scale(s, s), None);
        }
    };
    fill(6.0, 6.0, 88.0, 22.0, [28, 38, 41]);
    fill(19.0, 19.0, 28.0, 8.0, [74, 92, 96]);
    fill(53.0, 19.0, 28.0, 8.0, [255, 138, 61]);
    fill(19.0, 53.0, 28.0, 8.0, [74, 92, 96]);
    fill(53.0, 53.0, 28.0, 8.0, [74, 92, 96]);
    pm
}

/// The sign in the menu bar: four keys, one of them pressed. Only its shape counts; the
/// system colours it to suit the bar.
pub fn menu_bar_icon(size: u32) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let t = Transform::from_scale(size as f32 / 100.0, size as f32 / 100.0);
    let paint = Paint { anti_alias: true, ..Default::default() };
    let line = Stroke { width: 8.0, ..Default::default() };
    for (x, y, full) in [(12.0, 12.0, false), (54.0, 12.0, true), (12.0, 54.0, false), (54.0, 54.0, false)] {
        let mut b = PathBuilder::new();
        rounded(&mut b, x, y, 34.0, 34.0, 8.0);
        let Some(path) = b.finish() else { continue };
        if full {
            pm.fill_path(&path, &paint, FillRule::Winding, t, None);
        }
        pm.stroke_path(&path, &paint, &line, t, None);
    }
    pm
}

pub fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, c: Color) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut p = Paint::default();
        p.set_color(c);
        pm.fill_rect(r, &p, Transform::identity(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    #[test]
    fn every_icon_parses() {
        for (name, shapes) in ICONS {
            for s in *shapes {
                assert!(shape(s).is_some(), "{name}: {s}");
            }
        }
    }

    #[test]
    fn every_action_has_an_icon() {
        for a in crate::app::all_actions() {
            assert!(ICONS.iter().any(|i| i.0 == a.icon()), "{}", a.name());
        }
        for (op, _) in MediaOp::ALL {
            assert!(ICONS.iter().any(|i| i.0 == Action::Media { op }.icon()));
        }
        assert_eq!(ICONS[FOR_KEYS - 1].0, "lock");
    }
}
