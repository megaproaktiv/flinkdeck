//! The window.

use crate::engine::{Core, Engine, Input, Link};
use crate::model::*;
use crate::render::Live;
use crate::theme::{self, strong, Theme};
use crate::{device, icons, import, keys, render, system, Args};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, ComboBox, CursorIcon, DragValue, FontId,
    Frame, Id, Key as K, Layout, Margin, Modifiers, Panel, Pos2, Rect, Response, RichText, Role,
    ScrollArea, Sense, Shape, Slider, Stroke, StrokeKind, TextEdit, TextureHandle, TextureId,
    TextureOptions, Ui, WidgetInfo,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- what can be put on a key

pub fn catalog() -> Vec<(&'static str, Vec<Action>)> {
    let combo = Combo::default;
    vec![
        (
            "Öffnen",
            vec![
                Action::Open { path: String::new() },
                Action::Website { url: String::new() },
                Action::CloseApp { path: String::new() },
                Action::Command { cmd: String::new() },
            ],
        ),
        (
            "Tastatur",
            vec![
                Action::Hotkey { combo: combo() },
                Action::HotkeySwitch { a: combo(), b: combo() },
                Action::Text { text: String::new(), enter: false },
            ],
        ),
        (
            "Ton und Zeit",
            vec![
                Action::Media { op: MediaOp::PlayPause },
                Action::Sound { path: String::new(), volume: 80 },
                Action::Timer { seconds: 300 },
            ],
        ),
        (
            "Mehrere Schritte",
            vec![
                Action::Multi { steps: vec![] },
                Action::MultiSwitch { a: vec![], b: vec![] },
                Action::Random { steps: vec![] },
            ],
        ),
        (
            "Ordnung",
            vec![
                Action::Folder { page: Box::default() },
                Action::Profile { target: 0 },
                Action::PageNext,
                Action::PagePrev,
                Action::PageGo { page: 1 },
            ],
        ),
        (
            "Gerät",
            vec![Action::Brightness { op: BrightOp::Up }, Action::Sleep, Action::Nothing],
        ),
    ]
}

pub fn all_actions() -> Vec<Action> {
    catalog().into_iter().flat_map(|c| c.1).collect()
}

/// Actions that may be a step of a multi action.
fn step_actions() -> Vec<Action> {
    all_actions()
        .into_iter()
        .filter(|a| {
            !matches!(
                a,
                Action::Nothing
                    | Action::Folder { .. }
                    | Action::Multi { .. }
                    | Action::MultiSwitch { .. }
                    | Action::Random { .. }
                    | Action::HotkeySwitch { .. }
                    | Action::Timer { .. }
            )
        })
        .collect()
}

#[derive(Clone)]
enum Drag {
    New(Action),
    Key(u8),
}

#[derive(Clone, Copy, PartialEq)]
enum Selected {
    Nothing,
    Key(u8),
    Dial(u8),
}

/// Which part of a key's action a file belongs to: the action itself or a step in list 0 or 1.
type At = Option<(usize, usize)>;

enum Want {
    Path { key: u64, at: At, folder: bool, sound: bool },
    Picture { key: u64 },
    Import,
    Export,
    /// The layouts of the deck program used before.
    FromOld,
}

enum Dialog {
    Settings,
    Rename(String),
    Link(String),
    Imported(Vec<String>),
    Help,
    News,
}

// ---------------------------------------------------------------- pictures on the graphics card

#[derive(Default)]
struct Pics {
    icons: RefCell<HashMap<(String, u32), TextureHandle>>,
    keys: RefCell<HashMap<u64, TextureHandle>>,
}

fn upload(ctx: &egui::Context, pm: &tiny_skia::Pixmap) -> TextureHandle {
    let size = [pm.width() as usize, pm.height() as usize];
    let img = egui::ColorImage::from_rgba_premultiplied(size, pm.data());
    ctx.load_texture("picture", img, TextureOptions::LINEAR)
}

const FULL: Rect = Rect { min: Pos2::ZERO, max: pos2(1.0, 1.0) };

impl Pics {
    fn icon(&self, p: &egui::Painter, name: &str, center: Pos2, size: f32, color: Color32) {
        let ppp = p.pixels_per_point();
        let px = (size * ppp).round().max(1.0) as u32;
        let mut map = self.icons.borrow_mut();
        let tex = map.entry((name.into(), px)).or_insert_with(|| {
            let mut pm = tiny_skia::Pixmap::new(px, px).expect("icon size");
            let weight = if size < 22.0 { 9.0 } else { 7.0 };
            icons::draw(&mut pm, name, 0.0, 0.0, px as f32, [255; 3], weight);
            upload(p.ctx(), &pm)
        });
        let min = (center - vec2(size, size) / 2.0).to_vec2() * ppp;
        let min = (min.round() / ppp).to_pos2();
        p.image(tex.id(), Rect::from_min_size(min, vec2(size, size)), FULL, color);
    }

    fn key(&self, ctx: &egui::Context, key: &Key, live: &Live, size: f32) -> TextureId {
        let px = (size * ctx.pixels_per_point()).round().clamp(16.0, 600.0) as u32;
        let hash = render::look_hash(key, live, px);
        let mut map = self.keys.borrow_mut();
        if map.len() > 400 && !map.contains_key(&hash) {
            map.clear();
        }
        map.entry(hash).or_insert_with(|| upload(ctx, &render::key_picture(key, live, px))).id()
    }
}

fn paint_key(p: &egui::Painter, rect: Rect, tex: TextureId, tint: Color32) {
    let r = rect.width() * 0.14;
    p.add(Shape::Rect(egui::epaint::RectShape::filled(rect, r, tint).with_texture(tex, FULL)));
}

// ---------------------------------------------------------------- small building blocks

fn icon_button(ui: &mut Ui, pics: &Pics, t: Theme, icon: &str, tip: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), sense);
    r.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, tip));
    if enabled && (r.hovered() || r.has_focus()) {
        ui.painter().rect_filled(rect, 7.0, t.hover);
    }
    if r.has_focus() {
        ui.painter().rect_stroke(rect, 7.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
    }
    let color = if enabled { t.ink } else { t.soft.gamma_multiply(0.45) };
    pics.icon(ui.painter(), icon, rect.center(), 18.0, color);
    r.on_hover_text(tip)
}

/// A row of choices of which exactly one is on.
fn choices<T: PartialEq + Copy>(ui: &mut Ui, t: Theme, value: &mut T, all: &[(T, &str)]) -> bool {
    let mut changed = false;
    Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(8).inner_margin(2).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (v, name) in all {
                let on = value == v;
                let text = RichText::new(*name).color(if on { t.ink } else { t.soft });
                let b = Button::new(text)
                    .fill(if on { t.hover } else { Color32::TRANSPARENT })
                    .stroke(Stroke::NONE)
                    .min_size(vec2(0.0, 24.0));
                if ui.add(b).clicked() && !on {
                    *value = *v;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Gives a control without visible text a name for screen readers.
fn named(r: Response, name: &str) -> Response {
    r.ctx.accesskit_node_builder(r.id, |n| n.set_label(name));
    r
}

fn field<R>(ui: &mut Ui, t: Theme, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(80.0, 26.0), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), t.soft);
        add(ui)
    })
    .inner
}

const SWATCHES: [Rgb; 9] = [
    [46, 56, 60],
    [12, 16, 18],
    [178, 64, 36],
    [150, 108, 28],
    [16, 98, 82],
    [24, 88, 138],
    [104, 58, 122],
    [164, 48, 92],
    [226, 232, 230],
];

/// Shows one of the program's own texts; false once the person is done reading.
fn document(ui: &mut Ui, t: Theme, text: &str) -> bool {
    ui.set_width(560.0);
    let mut lines = text.lines();
    ui.heading(lines.next().unwrap_or("").trim_start_matches("# "));
    // A fixed height, so the dialog stands still from the first moment.
    let high = (ui.ctx().content_rect().height() - 240.0).clamp(200.0, 460.0);
    ScrollArea::vertical().min_scrolled_height(high).max_height(high).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 5.0;
        for l in lines.filter(|l| !l.is_empty()) {
            if let Some(h) = l.strip_prefix("## ") {
                ui.add_space(8.0);
                ui.label(RichText::new(h).font(strong(15.0)));
            } else if let Some(point) = l.strip_prefix("- ") {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 2.5, t.accent);
                    ui.add(egui::Label::new(point).wrap());
                });
            } else {
                ui.add(egui::Label::new(l).wrap());
            }
        }
    });
    ui.add_space(4.0);
    !ui.button("Fertig").clicked()
}

// ---------------------------------------------------------------- editing an action

struct Edit<'a> {
    t: Theme,
    pics: &'a Pics,
    want: &'a mut Option<Want>,
    recording: &'a mut Option<Id>,
    search: &'a mut String,
    programs: &'a [(String, String)],
    profiles: &'a [(u64, String)],
    pages: usize,
    key: u64,
}

fn program_list(ui: &mut Ui, search: &mut String, programs: &[(String, String)]) -> Option<String> {
    let mut chosen = None;
    ui.set_width(270.0);
    ui.add(TextEdit::singleline(search).hint_text("Programm suchen").desired_width(f32::INFINITY));
    let find = search.to_lowercase();
    ScrollArea::vertical().max_height(280.0).auto_shrink([false, true]).show(ui, |ui| {
        let mut any = false;
        for (name, path) in programs.iter().filter(|p| p.0.to_lowercase().contains(&find)) {
            any = true;
            let b = Button::new(name.as_str()).fill(Color32::TRANSPARENT).stroke(Stroke::NONE);
            if ui.add_sized([250.0, 26.0], b).clicked() {
                chosen = Some(path.clone());
            }
        }
        if !any {
            ui.weak("Kein Programm mit diesem Namen.");
        }
    });
    chosen
}

fn combo_editor(ui: &mut Ui, e: &mut Edit, c: &mut Combo, salt: impl std::hash::Hash + std::fmt::Debug) -> bool {
    let id = Id::unique(("combo", e.key, salt));
    let mut changed = false;
    let recording = *e.recording == Some(id);
    ui.horizontal(|ui| {
        let text = if recording {
            "Jetzt die Tasten drücken …".to_string()
        } else if c.key.is_empty() {
            "Kürzel aufnehmen".to_string()
        } else {
            c.label()
        };
        let mut b = Button::new(RichText::new(text).font(strong(14.0))).min_size(vec2(190.0, 30.0));
        if recording {
            b = b.stroke(Stroke::new(1.5, e.t.accent));
        }
        if ui.add(b).clicked() {
            *e.recording = if recording { None } else { Some(id) };
        } else if recording {
            let got = ui.input(|i| keys::recorded(&i.events, i.modifiers));
            if let Some(got) = got {
                *c = got;
                *e.recording = None;
                changed = true;
            }
        }
        ui.menu_button("Von Hand", |ui| {
            ui.set_width(230.0);
            ui.horizontal(|ui| {
                changed |= ui.toggle_value(&mut c.cmd, "Cmd").changed();
                changed |= ui.toggle_value(&mut c.shift, "Shift").changed();
                changed |= ui.toggle_value(&mut c.alt, "Option").changed();
                changed |= ui.toggle_value(&mut c.ctrl, "Ctrl").changed();
            });
            ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (name, ..) in keys::KEYS {
                        if ui.selectable_label(c.key == *name, *name).clicked() {
                            c.key = name.to_string();
                            changed = true;
                        }
                    }
                });
            });
        });
    });
    changed
}

fn edit_action(ui: &mut Ui, e: &mut Edit, a: &mut Action, at: At) -> bool {
    let t = e.t;
    let mut changed = false;
    let wide = (ui.available_width() - 24.0).clamp(120.0, 300.0);
    match a {
        Action::Open { path } | Action::CloseApp { path } => {
            ui.horizontal(|ui| {
                let name = if path.is_empty() { "Programm wählen".into() } else { system::short(path) };
                ui.menu_button(name, |ui| {
                    if let Some(p) = program_list(ui, e.search, e.programs) {
                        *path = p;
                        changed = true;
                        e.search.clear();
                        ui.close();
                    }
                });
            });
        }
        Action::Website { url } => {
            let edit = TextEdit::singleline(url).hint_text("www.beispiel.de").desired_width(wide);
            changed |= ui.add(edit).changed();
        }
        Action::Hotkey { combo } => changed |= combo_editor(ui, e, combo, at),
        Action::HotkeySwitch { a, b } => {
            field(ui, t, "Erster Druck", |ui| changed |= combo_editor(ui, e, a, "a"));
            field(ui, t, "Zweiter", |ui| changed |= combo_editor(ui, e, b, "b"));
        }
        Action::Text { text, enter } => {
            let rows = if at.is_some() { 1 } else { 4 };
            let edit = TextEdit::multiline(text)
                .hint_text("Dieser Text wird geschrieben")
                .desired_rows(rows)
                .desired_width(wide);
            changed |= ui.add(edit).changed();
            changed |= ui.checkbox(enter, "Danach Enter drücken").changed();
        }
        Action::Command { cmd } => {
            let edit = TextEdit::singleline(cmd)
                .hint_text("z. B. open ~/Downloads")
                .font(egui::TextStyle::Monospace)
                .desired_width(wide);
            changed |= ui.add(edit).changed();
        }
        Action::Media { op } => {
            let now = MediaOp::ALL.iter().find(|m| m.0 == *op).map_or("", |m| m.1);
            ComboBox::from_id_salt(("media", at)).selected_text(now).width(190.0).show_ui(ui, |ui| {
                for (v, name) in MediaOp::ALL {
                    changed |= ui.selectable_value(op, v, name).changed();
                }
            });
        }
        Action::Sound { path, volume } => {
            let name = if path.is_empty() { "Klangdatei wählen".into() } else { system::short(path) };
            if ui.button(name).clicked() {
                *e.want = Some(Want::Path { key: e.key, at, folder: false, sound: true });
            }
            let s = Slider::new(volume, 0..=100).suffix(" %");
            changed |= named(ui.add(s), "Lautstärke").on_hover_text("Lautstärke").changed();
        }
        Action::Timer { seconds } => {
            ui.horizontal(|ui| {
                let (mut m, mut s) = (*seconds / 60, *seconds % 60);
                let a = ui.add(DragValue::new(&mut m).range(0..=599).suffix(" Min."));
                let b = ui.add(DragValue::new(&mut s).range(0..=59).suffix(" Sek."));
                if a.changed() || b.changed() {
                    *seconds = (m * 60 + s).max(1);
                    changed = true;
                }
            });
            ui.horizontal(|ui| {
                for m in [5, 10, 25] {
                    if ui.selectable_label(*seconds == m * 60, format!("{m} Min.")).clicked() {
                        *seconds = m * 60;
                        changed = true;
                    }
                }
            });
            ui.weak("Noch einmal drücken bricht den Timer ab.");
        }
        Action::Multi { steps } => changed |= edit_steps(ui, e, steps, 0, true),
        Action::Random { steps } => {
            ui.weak("Jeder Druck führt einen dieser Schritte aus.");
            changed |= edit_steps(ui, e, steps, 0, false);
        }
        Action::MultiSwitch { a, b } => {
            ui.label(RichText::new("Erster Druck").font(strong(13.0)));
            changed |= edit_steps(ui, e, a, 0, true);
            ui.add_space(6.0);
            ui.label(RichText::new("Zweiter Druck").font(strong(13.0)));
            changed |= edit_steps(ui, e, b, 1, true);
        }
        Action::Profile { target } => {
            let now = e.profiles.iter().find(|p| p.0 == *target).map_or("Profil wählen", |p| &p.1);
            ComboBox::from_id_salt(("profile", at)).selected_text(now).width(190.0).show_ui(ui, |ui| {
                for (id, name) in e.profiles {
                    changed |= ui.selectable_value(target, *id, name).changed();
                }
            });
        }
        Action::PageGo { page } => {
            let max = e.pages.max(*page as usize).min(255) as u8;
            changed |= ui.add(DragValue::new(page).range(1..=max).prefix("Seite ")).changed();
        }
        Action::Brightness { op } => {
            let mut kind = match op {
                BrightOp::Up => 0,
                BrightOp::Down => 1,
                BrightOp::Set(_) => 2,
            };
            if choices(ui, t, &mut kind, &[(0, "Heller"), (1, "Dunkler"), (2, "Fester Wert")]) {
                *op = [BrightOp::Up, BrightOp::Down, BrightOp::Set(50)][kind];
                changed = true;
            }
            if let BrightOp::Set(v) = op {
                changed |= named(ui.add(Slider::new(v, 5..=100).suffix(" %")), "Helligkeit").changed();
            }
        }
        Action::Folder { page } => {
            let n = page.keys.len();
            ui.label(match n {
                0 => "Dieser Ordner ist noch leer.".into(),
                1 => "Darin liegt 1 Taste.".to_string(),
                n => format!("Darin liegen {n} Tasten."),
            });
            ui.weak("Ein Doppelklick auf die Taste öffnet ihn.");
        }
        Action::PageNext | Action::PagePrev => {
            ui.weak("Blättert durch die Seiten dieses Profils.");
        }
        Action::Sleep => {
            ui.weak("Macht die Tasten dunkel. Jeder Druck weckt sie wieder.");
        }
        Action::Nothing => {
            ui.weak("Zeigt nur Titel und Symbol.");
        }
    }
    if let Action::Open { .. } = a {
        ui.horizontal(|ui| {
            for (name, folder) in [("Datei wählen", false), ("Ordner wählen", true)] {
                if ui.button(name).clicked() {
                    *e.want = Some(Want::Path { key: e.key, at, folder, sound: false });
                }
            }
        });
    }
    changed
}

fn edit_steps(ui: &mut Ui, e: &mut Edit, steps: &mut Vec<Step>, list: usize, delays: bool) -> bool {
    let t = e.t;
    let mut changed = false;
    let (mut remove, mut swap) = (None, None);
    let n = steps.len();
    for (i, s) in steps.iter_mut().enumerate() {
        ui.push_id((list, i), |ui| {
            Frame::new().fill(t.raised).corner_radius(8).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::hover());
                    e.pics.icon(ui.painter(), s.action.icon(), r.center(), 17.0, t.accent);
                    ui.label(RichText::new(s.action.name()).font(strong(13.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if icon_button(ui, e.pics, t, "cross", "Schritt entfernen", true).clicked() {
                            remove = Some(i);
                        }
                        if icon_button(ui, e.pics, t, "down", "Nach unten", i + 1 < n).clicked() {
                            swap = Some(i);
                        }
                        if icon_button(ui, e.pics, t, "up", "Nach oben", i > 0).clicked() {
                            swap = Some(i - 1);
                        }
                        if delays {
                            let d = DragValue::new(&mut s.delay_ms)
                                .range(0..=600_000)
                                .speed(10)
                                .suffix(" ms");
                            changed |= ui.add(d).on_hover_text("Pause vor diesem Schritt").changed();
                        }
                    });
                });
                changed |= edit_action(ui, e, &mut s.action, Some((list, i)));
            });
        });
    }
    if let Some(i) = remove {
        steps.remove(i);
        changed = true;
    }
    if let Some(i) = swap {
        steps.swap(i, i + 1);
        changed = true;
    }
    ui.push_id(("add", list), |ui| {
        ui.menu_button("Schritt hinzufügen", |ui| {
            for a in step_actions() {
                if ui.button(a.name()).clicked() {
                    let delay_ms = if steps.is_empty() { 0 } else { 100 };
                    steps.push(Step { action: a, delay_ms });
                    changed = true;
                    ui.close();
                }
            }
        });
    });
    changed
}

fn set_path(a: &mut Action, at: At, new: String) {
    match (a, at) {
        (Action::Multi { steps } | Action::Random { steps }, Some((_, i)))
        | (Action::MultiSwitch { a: steps, .. }, Some((0, i)))
        | (Action::MultiSwitch { b: steps, .. }, Some((_, i))) => {
            if let Some(s) = steps.get_mut(i) {
                set_path(&mut s.action, None, new);
            }
        }
        (Action::Open { path } | Action::CloseApp { path } | Action::Sound { path, .. }, _) => *path = new,
        _ => {}
    }
}

// ---------------------------------------------------------------- the window

pub struct App {
    engine: Arc<Engine>,
    args: Args,
    began: Instant,
    frames: u32,
    t: Theme,
    dark: Option<bool>,
    pics: Rc<Pics>,
    selected: Selected,
    /// Clicks run keys instead of selecting them.
    running: bool,
    held: Option<u8>,
    search: String,
    program_search: String,
    clip: Option<Key>,
    undo: Vec<Vec<Profile>>,
    redo: Vec<Vec<Profile>>,
    committed: Vec<Profile>,
    last_edit: (String, Instant),
    want: Option<Want>,
    dialog: Option<Dialog>,
    recording: Option<Id>,
    programs: Arc<OnceLock<Vec<(String, String)>>>,
    may_press: bool,
    focused: bool,
    shot: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    shot_asked: bool,
    /// Still to be taken off the screen after the start.
    hide_first: u8,
    _menu_bar: Option<system::MenuBar>,
}

impl App {
    pub fn new(ctx: &egui::Context, engine: Arc<Engine>, args: Args, began: Instant) -> App {
        theme::fonts(ctx);
        let _ = engine.ctx.set(ctx.clone());
        let e = engine.clone();
        render::on_picture_ready(move || {
            e.core().changed();
            e.notify();
        });
        if args.screenshot.is_none() && !cfg!(test) {
            device::start(engine.clone());
        }
        let mut menu_bar = None;
        if args.screenshot.is_none() && !cfg!(test) {
            system::stay_quick();
            let (c, e) = (ctx.clone(), engine.clone());
            let open = move || {
                system::show_window();
                c.request_repaint();
            };
            let quit = move || {
                e.save_now();
                device::release();
                std::process::exit(0);
            };
            menu_bar = system::menu_bar(open, quit);
        }
        // Without a sign in the menu bar there would be no way to the window, so it stays.
        let hide_first = if menu_bar.is_some() { 3 } else { 0 };
        if hide_first > 0 {
            system::veil_window();
        }
        let programs = Arc::new(OnceLock::new());
        let p = programs.clone();
        std::thread::spawn(move || p.set(system::programs()));

        let mut core = engine.core();
        let mut app = App {
            engine: engine.clone(),
            began,
            frames: 0,
            t: theme::DARK,
            dark: None,
            pics: Rc::default(),
            selected: core.current().keys.keys().next().map_or(Selected::Nothing, |k| Selected::Key(*k)),
            running: false,
            held: None,
            search: String::new(),
            program_search: String::new(),
            clip: None,
            undo: Vec::new(),
            redo: Vec::new(),
            committed: core.lib.profiles.clone(),
            last_edit: (String::new(), began),
            want: None,
            dialog: None,
            recording: None,
            programs,
            may_press: system::may_press_keys(),
            focused: false,
            shot: Arc::default(),
            shot_asked: false,
            hide_first,
            _menu_bar: menu_bar,
            args,
        };
        match app.args.view.as_str() {
            "settings" => app.dialog = Some(Dialog::Settings),
            "help" => app.dialog = Some(Dialog::Help),
            "news" => app.dialog = Some(Dialog::News),
            "folder" => core.folders = vec![slot(4, 2)],
            "dials" => {
                core.lib.settings.model = Model::Keys8Dials4;
                app.selected = Selected::Dial(0);
            }
            "light" => core.lib.settings.dark = false,
            "live" => app.running = true,
            "steps" => {
                let step = |action, delay_ms| Step { action, delay_ms };
                let mut k = Key::new(Action::Multi {
                    steps: vec![
                        step(Action::Website { url: "www.beispiel.de".into() }, 0),
                        step(Action::Text { text: "Guten Morgen".into(), enter: true }, 800),
                    ],
                });
                k.look.title = "Arbeitsstart am Morgen".into();
                core.current_mut().keys.insert(slot(5, 0), k);
                app.selected = Selected::Key(slot(5, 0));
            }
            "timer" => {
                drop(core);
                engine.handle(Input::Down(slot(4, 1)));
                engine.handle(Input::Up(slot(4, 1)));
                app.selected = Selected::Key(slot(4, 1));
                return app;
            }
            _ => {}
        }
        core.fix_place();
        drop(core);
        app
    }

    // ------------------------------------------------ changes and undo

    /// Records a change. Repeated changes with the same `tag` count as one undo step.
    fn touched(&mut self, core: &mut Core, tag: &str) {
        core.fix_place();
        core.edited();
        let now = Instant::now();
        let same = !tag.is_empty() && self.last_edit.0 == tag && now - self.last_edit.1 < Duration::from_millis(1500);
        let before = std::mem::replace(&mut self.committed, core.lib.profiles.clone());
        if !same {
            self.undo.push(before);
            if self.undo.len() > 100 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last_edit = (tag.into(), now);
    }

    fn step_back(&mut self, core: &mut Core, forward: bool) {
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(state) = from.pop() else { return };
        to.push(std::mem::replace(&mut core.lib.profiles, state));
        self.committed = core.lib.profiles.clone();
        self.last_edit.0.clear();
        core.fix_place();
        core.edited();
    }

    /// In a folder the first place belongs to the way back.
    fn is_back(core: &Core, s: u8) -> bool {
        s == BACK_SLOT && !core.folders.is_empty()
    }

    fn free_slot(core: &Core) -> Option<u8> {
        let page = core.current();
        core.lib.settings.model.slots().find(|s| !page.keys.contains_key(s) && !Self::is_back(core, *s))
    }

    fn put(&mut self, core: &mut Core, s: u8, key: Key) {
        if Self::is_back(core, s) {
            return;
        }
        core.current_mut().keys.insert(s, key);
        self.selected = Selected::Key(s);
        self.touched(core, "");
    }

    fn new_key(&mut self, core: &mut Core, s: u8, action: Action) {
        // An action dropped on a key replaces what it does and keeps how it looks.
        let mut key = Key::new(action);
        if let Some(old) = core.current().keys.get(&s) {
            key.look = old.look.clone();
        } else {
            key.look.title = match &key.action {
                Action::Folder { .. } => "Ordner".into(),
                Action::Timer { .. } | Action::PageNext | Action::PagePrev | Action::Media { .. } => String::new(),
                a => a.name().into(),
            };
        }
        self.put(core, s, key);
    }

    fn remove(&mut self, core: &mut Core, s: u8) {
        if core.current_mut().keys.remove(&s).is_some() {
            self.touched(core, "");
        }
    }

    fn copy(&mut self, ctx: &egui::Context, core: &Core, s: u8) {
        if let Some(k) = core.current().keys.get(&s) {
            self.clip = Some(k.clone());
            // Also as text, so copying works between folders, profiles and program starts.
            if let Ok(t) = serde_json::to_string(k) {
                ctx.copy_text(t);
            }
        }
    }

    fn paste(&mut self, core: &mut Core, s: u8, key: Option<Key>) {
        if let Some(mut k) = key.or_else(|| self.clip.clone()) {
            k.renew_ids();
            self.put(core, s, k);
        }
    }

    fn swap(&mut self, core: &mut Core, a: u8, b: u8) {
        if a == b || Self::is_back(core, a) || Self::is_back(core, b) {
            return;
        }
        let keys = &mut core.current_mut().keys;
        let (ka, kb) = (keys.remove(&a), keys.remove(&b));
        if let Some(k) = ka {
            keys.insert(b, k);
        }
        if let Some(k) = kb {
            keys.insert(a, k);
        }
        self.selected = Selected::Key(b);
        self.touched(core, "");
    }

    fn keyboard(&mut self, ctx: &egui::Context, core: &mut Core) {
        if self.recording.is_some() || self.dialog.is_some() || ctx.egui_wants_keyboard_input() {
            return;
        }
        let press = |m: Modifiers, k: K| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Modifiers::COMMAND | Modifiers::SHIFT, K::Z) {
            self.step_back(core, true);
        } else if press(Modifiers::COMMAND, K::Z) {
            self.step_back(core, false);
        }
        if press(Modifiers::COMMAND, K::F) {
            ctx.memory_mut(|m| m.request_focus(Id::unique("search")));
        }
        if press(Modifiers::COMMAND, K::Comma) {
            self.dialog = Some(Dialog::Settings);
        }
        if press(Modifiers::NONE, K::Escape) && !core.folders.is_empty() {
            core.folders.pop();
            core.changed();
        }
        let Selected::Key(s) = self.selected else { return };
        if press(Modifiers::NONE, K::Delete) || press(Modifiers::NONE, K::Backspace) {
            self.remove(core, s);
        }
        let (cols, rows) = core.lib.settings.model.grid();
        let (mut c, mut r) = (s % 16, s / 16);
        for (key, dc, dr) in [(K::ArrowLeft, -1, 0), (K::ArrowRight, 1, 0), (K::ArrowUp, 0, -1), (K::ArrowDown, 0, 1)] {
            if press(Modifiers::NONE, key) {
                c = (c as i32 + dc).clamp(0, cols as i32 - 1) as u8;
                r = (r as i32 + dr).clamp(0, rows as i32 - 1) as u8;
                self.selected = Selected::Key(slot(c, r));
            }
        }
        for ev in ctx.input(|i| i.events.clone()) {
            match ev {
                egui::Event::Copy => self.copy(ctx, core, s),
                egui::Event::Cut => {
                    self.copy(ctx, core, s);
                    self.remove(core, s);
                }
                egui::Event::Paste(text) => {
                    if let Ok(k) = serde_json::from_str::<Key>(&text) {
                        self.paste(core, s, Some(k));
                    }
                }
                _ => {}
            }
        }
    }

    // ------------------------------------------------ top bar

    fn top(&mut self, ui: &mut Ui, core: &mut Core) {
        let (t, pics) = (self.t, self.pics.clone());
        ui.horizontal_centered(|ui| {
            let name = core.profile().name.clone();
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 30.0), Sense::hover());
            pics.icon(ui.painter(), "cards", r.center(), 20.0, t.accent);
            let b = Button::new((RichText::new(name.as_str()).font(strong(16.0)), egui::Atom::grow()))
                .right_text("      ")
                .min_size(vec2(170.0, 34.0));
            let (button, _) = egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| {
                ui.set_min_width(220.0);
                let list: Vec<_> = core
                    .lib
                    .profiles
                    .iter()
                    .map(|p| (p.id, p.name.clone(), p.app.as_ref().map(|a| system::short(a))))
                    .collect();
                for (id, name, app) in &list {
                    let text = match app {
                        Some(a) => format!("{name}  (bei {a})"),
                        None => name.clone(),
                    };
                    if ui.selectable_label(*id == core.lib.active, text).clicked() {
                        core.show_profile(*id);
                        ui.close();
                    }
                }
                ui.separator();
                if ui.button("Neues Profil").clicked() {
                    let p = Profile::new(&format!("Profil {}", list.len() + 1));
                    let id = p.id;
                    core.lib.profiles.push(p);
                    self.touched(core, "");
                    core.show_profile(id);
                    self.dialog = Some(Dialog::Rename(core.profile().name.clone()));
                }
                if ui.button("Duplizieren").clicked() {
                    let p = core.profile().copy(format!("{name} Kopie"));
                    let id = p.id;
                    core.lib.profiles.push(p);
                    self.touched(core, "");
                    core.show_profile(id);
                }
                if ui.button("Umbenennen").clicked() {
                    self.dialog = Some(Dialog::Rename(name.clone()));
                }
                if ui.button("Mit Programm verknüpfen").clicked() {
                    self.dialog = Some(Dialog::Link(String::new()));
                }
                ui.separator();
                if ui.button("Exportieren").clicked() {
                    self.want = Some(Want::Export);
                }
                if ui.button("Datei importieren").clicked() {
                    self.want = Some(Want::Import);
                }
                if ui.button("Bisherige Tasten übernehmen").clicked() {
                    self.want = Some(Want::FromOld);
                }
                ui.separator();
                if ui.add_enabled(list.len() > 1, Button::new("Profil löschen")).clicked() {
                    let id = core.lib.active;
                    core.lib.profiles.retain(|p| p.id != id);
                    self.touched(core, "");
                    core.say(format!("Profil „{name}“ gelöscht. Cmd + Z holt es zurück."), false);
                }
            });
            pics.icon(ui.painter(), "down", button.rect.right_center() - vec2(17.0, 0.0), 14.0, t.soft);
            ui.add_space(8.0);
            choices(ui, t, &mut self.running, &[(false, "Bearbeiten"), (true, "Benutzen")]);

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, &pics, t, "gear", "Einstellungen", true).clicked() {
                    self.dialog = Some(Dialog::Settings);
                }
                if icon_button(ui, &pics, t, "redo", "Wiederholen", !self.redo.is_empty()).clicked() {
                    self.step_back(core, true);
                }
                if icon_button(ui, &pics, t, "undo", "Rückgängig", !self.undo.is_empty()).clicked() {
                    self.step_back(core, false);
                }
                ui.add_space(6.0);
                let (color, text, tip) = match &core.link {
                    Link::Off => (t.soft, "Ohne Gerät".to_string(), "Die Verbindung zum Gerät ist ausgeschaltet."),
                    Link::Searching => (t.soft, "Kein Gerät gefunden".into(), "Stecke dein Gerät ein, dann verbindet es sich von selbst."),
                    Link::Busy => (t.accent, "Gerät belegt".into(), "Ein anderes Deck-Programm benutzt das Gerät. Beende es, dann verbindet sich Flinkdeck von selbst."),
                    Link::Connected(m) => (t.good, format!("Verbunden, {m}"), "Änderungen erscheinen sofort auf dem Gerät."),
                    Link::Failed(_) => (t.bad, "Gerät antwortet nicht".into(), "Ziehe das Gerät kurz ab und stecke es wieder ein."),
                };
                ui.label(RichText::new(text).color(t.soft)).on_hover_text(tip);
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 20.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, color);
            });
        });
    }

    // ------------------------------------------------ actions on the right

    fn library(&mut self, ui: &mut Ui, core: &mut Core) {
        let (t, pics) = (self.t, self.pics.clone());
        ui.label(RichText::new("Aktionen").font(strong(16.0)));
        ui.add(
            TextEdit::singleline(&mut self.search)
                .id(Id::unique("search"))
                .hint_text("Aktion suchen")
                .margin(Margin::symmetric(10, 7))
                .desired_width(f32::INFINITY),
        );
        let find = self.search.to_lowercase();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let mut any = false;
            for (group, actions) in catalog() {
                let hits: Vec<_> = actions
                    .into_iter()
                    .filter(|a| a.name().to_lowercase().contains(&find) || group.to_lowercase().contains(&find))
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                any = true;
                ui.add_space(8.0);
                ui.label(RichText::new(group).size(12.5).color(t.soft));
                ui.add_space(2.0);
                for a in hits {
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click_and_drag());
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, a.name()));
                    if r.hovered() || r.dragged() || r.has_focus() {
                        ui.painter().rect_filled(rect, 7.0, t.raised);
                    }
                    pics.icon(ui.painter(), a.icon(), rect.left_center() + vec2(18.0, 0.0), 19.0, t.accent);
                    ui.painter().text(
                        rect.left_center() + vec2(38.0, 0.0),
                        Align2::LEFT_CENTER,
                        a.name(),
                        FontId::proportional(14.0),
                        t.ink,
                    );
                    r.dnd_set_drag_payload(Drag::New(a.clone()));
                    let enter = r.has_focus() && ui.input(|i| i.key_pressed(K::Enter));
                    if r.double_clicked() || enter {
                        let here = match self.selected {
                            Selected::Key(s) if !core.current().keys.contains_key(&s) && !Self::is_back(core, s) => Some(s),
                            _ => Self::free_slot(core),
                        };
                        match here {
                            Some(s) => self.new_key(core, s, a),
                            None => core.say("Auf dieser Seite ist kein Platz mehr frei.", true),
                        }
                    } else {
                        r.on_hover_cursor(CursorIcon::Grab)
                            .on_hover_text("Auf eine Taste ziehen oder doppelklicken");
                    }
                }
            }
            if !any {
                ui.add_space(12.0);
                ui.weak("Keine Aktion mit diesem Namen.");
            }
        });
    }

    // ------------------------------------------------ the deck in the middle

    fn deck(&mut self, ui: &mut Ui, core: &mut Core) {
        let t = self.t;
        let model = core.lib.settings.model;
        let (cols, rows) = model.grid();
        let dials = model.dials();
        let all = ui.available_rect_before_wrap();
        let crumbs = Rect::from_min_size(all.min, vec2(all.width(), 30.0));
        let tabs = Rect::from_min_max(pos2(all.min.x, all.max.y - 36.0), all.max);
        let area = Rect::from_min_max(crumbs.left_bottom(), tabs.right_top()).shrink2(vec2(0.0, 10.0));

        self.crumbs(ui, core, crumbs);

        const GAP: f32 = 0.15;
        const PAD: f32 = 0.32;
        let wide = cols as f32 + (cols - 1) as f32 * GAP + PAD * 2.0;
        let high = rows as f32 + (rows - 1) as f32 * GAP + PAD * 2.0 + if dials > 0 { 1.15 } else { 0.0 };
        let unit = (area.width() / wide).min(area.height() / high).clamp(36.0, 120.0).floor();
        let slab = Rect::from_center_size(area.center(), vec2(wide, high) * unit);
        ui.painter().rect(slab, unit * 0.3, t.slab, Stroke::new(1.5, t.slab_edge), StrokeKind::Inside);

        let origin = slab.min + vec2(PAD, PAD) * unit;
        let step = unit * (1.0 + GAP);
        for s in model.slots() {
            let at = origin + vec2((s % 16) as f32, (s / 16) as f32) * step;
            self.key(ui, core, s, Rect::from_min_size(at, vec2(unit, unit)));
        }
        for n in 0..dials {
            let at = origin + vec2(n as f32 * step, rows as f32 * step);
            self.dial(ui, core, n, Rect::from_min_size(at, vec2(unit, unit)));
        }
        self.page_tabs(ui, core, tabs);
        self.ghost(ui.ctx(), core, unit);
    }

    fn crumbs(&mut self, ui: &mut Ui, core: &mut Core, rect: Rect) {
        let t = self.t;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
            if core.folders.is_empty() {
                let hint = if self.running {
                    "Ein Klick löst die Taste aus, genau wie auf dem Gerät."
                } else if core.current().keys.is_empty() {
                    "Ziehe eine Aktion von rechts auf eine Taste."
                } else {
                    return;
                };
                ui.label(RichText::new(hint).color(t.soft));
                return;
            }
            let mut names = vec![format!("Seite {}", core.page + 1)];
            let mut p = &core.profile().pages[core.page];
            for f in &core.folders {
                let Some(k) = p.keys.get(f) else { break };
                let title = k.look.title.trim();
                names.push(if title.is_empty() { "Ordner".into() } else { title.to_string() });
                if let Action::Folder { page } = &k.action {
                    p = page;
                }
            }
            let last = names.len() - 1;
            for (i, n) in names.into_iter().enumerate() {
                if i == last {
                    ui.label(RichText::new(n).font(strong(14.0)));
                } else {
                    if ui.link(n).clicked() {
                        core.folders.truncate(i);
                        core.changed();
                    }
                    ui.label(RichText::new("›").color(t.soft));
                }
            }
        });
    }

    fn key(&mut self, ui: &mut Ui, core: &mut Core, s: u8, rect: Rect) {
        let (t, pics) = (self.t, self.pics.clone());
        let back = Self::is_back(core, s);
        let key = if back { Some(render::back_key()) } else { core.current().keys.get(&s).cloned() };
        let sense = if self.running || back { Sense::click() } else { Sense::click_and_drag() };
        let r = ui.interact(rect, Id::unique(("key", s)), sense);
        r.widget_info(|| {
            let name = match &key {
                _ if back => "Zurück".into(),
                Some(k) if !k.look.title.is_empty() => k.look.title.clone(),
                Some(k) => k.action.name().into(),
                None => format!("Leere Taste, Reihe {}, Spalte {}", s / 16 + 1, s % 16 + 1),
            };
            WidgetInfo::selected(Role::Button, true, self.selected == Selected::Key(s), name)
        });

        let target = r.dnd_hover_payload::<Drag>().is_some() && !back;
        let round = rect.width() * 0.14;
        let p = ui.painter();
        match &key {
            Some(k) => {
                let tex = pics.key(ui.ctx(), k, &core.live(s, k), rect.width());
                let dim = if core.asleep {
                    0.12
                } else if r.dragged() {
                    0.35
                } else {
                    1.0
                };
                paint_key(p, rect, tex, Color32::WHITE.gamma_multiply(dim));
            }
            None => {
                p.rect_filled(rect, round, t.well);
                if r.hovered() && !self.running {
                    pics.icon(p, "plus", rect.center(), rect.width() * 0.24, t.soft);
                }
            }
        }
        let edge = if target {
            Some(Stroke::new(3.0, t.accent))
        } else if !self.running && self.selected == Selected::Key(s) && !back {
            Some(Stroke::new(2.5, theme::DARK.accent))
        } else if r.hovered() {
            Some(Stroke::new(1.5, Color32::from_white_alpha(90)))
        } else {
            None
        };
        if let Some(e) = edge {
            p.rect_stroke(rect.expand(3.0), round + 3.0, e, StrokeKind::Outside);
        }

        if self.running {
            let down = r.is_pointer_button_down_on();
            if down && self.held.is_none() {
                self.held = Some(s);
                self.engine.input(Input::Down(s));
            } else if !down && self.held == Some(s) {
                self.held = None;
                self.engine.input(Input::Up(s));
            }
            return;
        }
        if back {
            if r.clicked() {
                core.folders.pop();
                core.changed();
                self.selected = Selected::Nothing;
            }
            r.on_hover_text("Ordner verlassen");
            return;
        }
        if r.clicked() || r.secondary_clicked() {
            self.selected = Selected::Key(s);
            self.recording = None;
        }
        if key.is_some() {
            r.dnd_set_drag_payload(Drag::Key(s));
        }
        if let Some(d) = r.dnd_release_payload::<Drag>() {
            match &*d {
                Drag::New(a) => self.new_key(core, s, a.clone()),
                Drag::Key(from) => self.swap(core, *from, s),
            }
        }
        if r.double_clicked() && matches!(key.as_ref().map(|k| &k.action), Some(Action::Folder { .. })) {
            core.folders.push(s);
            core.changed();
            self.selected = Selected::Nothing;
        }
        r.context_menu(|ui| {
            if key.is_some() {
                if ui.button("Auslösen").clicked() {
                    self.engine.input(Input::Down(s));
                    self.engine.input(Input::Up(s));
                }
                ui.separator();
                if ui.button("Kopieren").clicked() {
                    self.copy(ui.ctx(), core, s);
                }
                if ui.button("Ausschneiden").clicked() {
                    self.copy(ui.ctx(), core, s);
                    self.remove(core, s);
                }
            }
            if ui.add_enabled(self.clip.is_some(), Button::new("Einfügen")).clicked() {
                self.paste(core, s, None);
            }
            if key.is_some() {
                ui.separator();
                if ui.button("Löschen").clicked() {
                    self.remove(core, s);
                }
            }
        });
    }

    fn dial(&mut self, ui: &mut Ui, core: &mut Core, n: u8, rect: Rect) {
        let pics = self.pics.clone();
        let r = ui.interact(rect, Id::unique(("dial", n)), Sense::click());
        let dial = core.current().dials.get(&n).cloned();
        let text = dial.as_ref().map_or("Frei".into(), |d| device::dial_text(d, core));
        r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Regler {}: {text}", n + 1)));
        let p = ui.painter();
        let radius = rect.width() * 0.34;
        let c = pos2(rect.center().x, rect.top() + radius + 4.0);
        p.circle(c, radius, Color32::from_rgb(46, 60, 65), Stroke::new(1.5, Color32::from_rgb(76, 95, 101)));
        match &dial {
            Some(d) => pics.icon(p, d.icon(), c, radius * 0.95, Color32::WHITE),
            None => pics.icon(p, "plus", c, radius * 0.6, theme::DARK.soft),
        }
        p.text(
            pos2(rect.center().x, c.y + radius + 16.0),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(12.0),
            theme::DARK.soft,
        );
        if !self.running && self.selected == Selected::Dial(n) {
            p.circle_stroke(c, radius + 4.0, Stroke::new(2.5, theme::DARK.accent));
        } else if r.hovered() {
            p.circle_stroke(c, radius + 4.0, Stroke::new(1.5, Color32::from_white_alpha(90)));
        }
        if self.running {
            if r.clicked() {
                self.engine.input(Input::DialPress(n));
            }
            if r.hovered() {
                let y = ui.input(|i| i.smooth_scroll_delta().y);
                if y.abs() > 0.5 {
                    self.engine.input(Input::Turn(n, if y > 0.0 { 1 } else { -1 }));
                }
            }
            r.on_hover_text("Scrollen dreht, Klicken drückt");
        } else if r.clicked() {
            self.selected = Selected::Dial(n);
        }
    }

    fn page_tabs(&mut self, ui: &mut Ui, core: &mut Core, rect: Rect) {
        let (t, pics) = (self.t, self.pics.clone());
        if !core.folders.is_empty() {
            return;
        }
        let pages = core.profile().pages.len();
        let width = pages as f32 * 36.0 + 36.0 + if pages > 1 { 36.0 } else { 0.0 };
        let rect = Rect::from_center_size(rect.center(), vec2(width.min(rect.width()), 30.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for n in 0..pages {
                let (rect, r) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Seite {}", n + 1)));
                let on = n == core.page;
                let drop_here = r.dnd_hover_payload::<Drag>().is_some();
                let fill = if on {
                    t.accent
                } else if r.hovered() || drop_here {
                    t.hover
                } else {
                    t.raised
                };
                ui.painter().rect_filled(rect, 8.0, fill);
                let ink = if on { t.on_accent } else { t.ink };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, (n + 1).to_string(), strong(14.0), ink);
                if r.clicked() {
                    core.show_page(n);
                }
                if let Some(d) = r.dnd_release_payload::<Drag>() {
                    if let Drag::Key(s) = *d {
                        self.move_to_page(core, s, n);
                    }
                }
                r.on_hover_text("Tasten lassen sich auch hierher ziehen");
            }
            if icon_button(ui, &pics, t, "plus", "Neue Seite", pages < 20).clicked() {
                core.profile_mut().pages.push(Page::default());
                self.touched(core, "");
                core.show_page(pages);
            }
            if pages > 1 && icon_button(ui, &pics, t, "trash", "Diese Seite löschen", true).clicked() {
                let n = core.page;
                core.profile_mut().pages.remove(n);
                self.touched(core, "");
                core.say(format!("Seite {} gelöscht. Cmd + Z holt sie zurück.", n + 1), false);
            }
        });
    }

    fn move_to_page(&mut self, core: &mut Core, s: u8, page: usize) {
        if page == core.page {
            return;
        }
        let model = core.lib.settings.model;
        let target = &core.profile().pages[page];
        let place = std::iter::once(s).chain(model.slots()).find(|x| !target.keys.contains_key(x));
        let Some(place) = place else {
            core.say("Auf dieser Seite ist kein Platz mehr frei.", true);
            return;
        };
        if let Some(k) = core.current_mut().keys.remove(&s) {
            core.profile_mut().pages[page].keys.insert(place, k);
            self.touched(core, "");
        }
    }

    /// The picture that follows the pointer while dragging.
    fn ghost(&self, ctx: &egui::Context, core: &Core, unit: f32) {
        let Some(d) = egui::DragAndDrop::payload::<Drag>(ctx) else { return };
        let Some(pos) = ctx.pointer_latest_pos() else { return };
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let key = match &*d {
            Drag::New(a) => Key { id: 0, action: a.clone(), look: Look::default() },
            Drag::Key(s) => match core.current().keys.get(s) {
                Some(k) => k.clone(),
                None => return,
            },
        };
        let tex = self.pics.key(ctx, &key, &Live::default(), unit);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("ghost")));
        paint_key(&p, Rect::from_center_size(pos, vec2(unit, unit)), tex, Color32::WHITE.gamma_multiply(0.85));
    }

    // ------------------------------------------------ details at the bottom

    fn details(&mut self, ui: &mut Ui, core: &mut Core) {
        let t = self.t;
        match self.selected {
            Selected::Key(s) if !Self::is_back(core, s) => {
                if let Some(k) = core.current().keys.get(&s).cloned() {
                    return self.key_details(ui, core, s, k);
                }
            }
            Selected::Dial(n) if n < core.lib.settings.model.dials() => {
                return self.dial_details(ui, core, n);
            }
            _ => {}
        }
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("Wähle eine Taste, um sie zu ändern, oder ziehe eine Aktion auf ein freies Feld.")
                    .color(t.soft),
            );
        });
    }

    fn key_details(&mut self, ui: &mut Ui, core: &mut Core, s: u8, mut k: Key) {
        let (t, pics) = (self.t, self.pics.clone());
        let mut look_changed = false;
        let mut action_changed = false;
        let mut delete = false;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(124.0);
                let (r, _) = ui.allocate_exact_size(vec2(124.0, 124.0), Sense::hover());
                let tex = pics.key(ui.ctx(), &k, &core.live(s, &k), 124.0);
                paint_key(ui.painter(), r, tex, Color32::WHITE);
                ui.horizontal(|ui| {
                    if ui.button("Testen").on_hover_text("Löst die Taste einmal aus").clicked() {
                        self.engine.input(Input::Down(s));
                        self.engine.input(Input::Up(s));
                    }
                    delete = icon_button(ui, &pics, t, "trash", "Taste löschen", true).clicked();
                });
            });
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.set_width(390.0);
                look_changed = self.look(ui, &mut k);
            });
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(k.action.name()).font(strong(16.0)));
                ScrollArea::vertical().id_salt(("action", k.id)).auto_shrink([false, false]).show(ui, |ui| {
                    let profiles: Vec<_> = core.lib.profiles.iter().map(|p| (p.id, p.name.clone())).collect();
                    let mut e = Edit {
                        t,
                        pics: &pics,
                        want: &mut self.want,
                        recording: &mut self.recording,
                        search: &mut self.program_search,
                        programs: self.programs.get().map_or(&[], |p| p.as_slice()),
                        profiles: &profiles,
                        pages: core.profile().pages.len(),
                        key: k.id,
                    };
                    action_changed = edit_action(ui, &mut e, &mut k.action, None);
                    let presses = matches!(
                        k.action,
                        Action::Hotkey { .. } | Action::HotkeySwitch { .. } | Action::Text { .. } | Action::Media { .. }
                    );
                    if presses && !self.may_press && cfg!(target_os = "macos") {
                        ui.add_space(4.0);
                        ui.label(RichText::new("Dein Mac muss das Drücken von Tasten erst erlauben.").color(t.accent));
                        if ui.button("Erlaubnis öffnen").clicked() {
                            system::open_permission_settings();
                        }
                    }
                });
            });
        });
        if delete {
            self.remove(core, s);
        } else if look_changed || action_changed {
            let tag = format!("{}-{look_changed}", k.id);
            core.current_mut().keys.insert(s, k);
            self.touched(core, &tag);
        }
    }

    fn look(&mut self, ui: &mut Ui, k: &mut Key) -> bool {
        let (t, pics) = (self.t, self.pics.clone());
        let look = &mut k.look;
        let mut changed = false;
        field(ui, t, "Titel", |ui| {
            let edit = TextEdit::multiline(&mut look.title)
                .id(Id::unique(("title", k.id)))
                .hint_text("Ohne Titel")
                .desired_rows(2)
                .desired_width(280.0);
            changed |= ui.add(edit).changed();
        });
        field(ui, t, "Lage", |ui| {
            let mut pos = if look.show_title { look.title_pos as u8 } else { 3 };
            if choices(ui, t, &mut pos, &[(0, "Oben"), (1, "Mitte"), (2, "Unten"), (3, "Aus")]) {
                look.show_title = pos < 3;
                if pos < 3 {
                    look.title_pos = [TitlePos::Top, TitlePos::Middle, TitlePos::Bottom][pos as usize];
                }
                changed = true;
            }
        });
        field(ui, t, "Größe", |ui| {
            changed |= named(ui.add(Slider::new(&mut look.title_size, 10..=40).show_value(false)), "Titelgröße").changed();
            ui.label(RichText::new("Farbe").color(t.soft));
            changed |= named(ui.color_edit_button_srgb(&mut look.title_color), "Farbe des Titels").changed();
        });
        field(ui, t, "Hintergrund", |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for c in SWATCHES {
                let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Farbe"));
                let on = look.back == c;
                let edge = if on { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.soft.gamma_multiply(0.5)) };
                ui.painter().rect(r, 6.0, Color32::from_rgb(c[0], c[1], c[2]), edge, StrokeKind::Inside);
                if resp.clicked() && !on {
                    look.back = c;
                    // Keeps icon and title readable on light and dark colours.
                    let light = c[0] as u32 * 3 + c[1] as u32 * 6 + c[2] as u32 > 1500;
                    let ink = if light { [24, 32, 34] } else { [245, 247, 246] };
                    look.icon_color = ink;
                    look.title_color = ink;
                    changed = true;
                }
            }
            changed |= named(ui.color_edit_button_srgb(&mut look.back), "Eigene Farbe").on_hover_text("Eigene Farbe").changed();
        });
        field(ui, t, "Symbol", |ui| {
            ui.menu_button("Auswählen", |ui| {
                ui.set_width(304.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (name, _) in &icons::ICONS[..icons::FOR_KEYS] {
                        let on = look.icon == Icon::Builtin(name.to_string());
                        let (r, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, *name));
                        if on || resp.hovered() {
                            ui.painter().rect_filled(r, 7.0, t.hover);
                        }
                        pics.icon(ui.painter(), name, r.center(), 22.0, if on { t.accent } else { t.ink });
                        if resp.clicked() {
                            look.icon = Icon::Builtin(name.to_string());
                            changed = true;
                            ui.close();
                        }
                    }
                });
            });
            if ui.button("Eigenes Bild").clicked() {
                self.want = Some(Want::Picture { key: k.id });
            }
            if ui.selectable_label(look.icon == Icon::Auto, "Auto").clicked() {
                look.icon = Icon::Auto;
                changed = true;
            }
            if ui.selectable_label(look.icon == Icon::None, "Keins").clicked() {
                look.icon = Icon::None;
                changed = true;
            }
            changed |= named(ui.color_edit_button_srgb(&mut look.icon_color), "Farbe des Symbols").on_hover_text("Farbe des Symbols").changed();
        });
        changed
    }

    fn dial_details(&mut self, ui: &mut Ui, core: &mut Core, n: u8) {
        let (t, pics) = (self.t, self.pics.clone());
        let mut dial = core.current().dials.get(&n).cloned();
        let mut kind = match &dial {
            None => 0,
            Some(Dial::Volume) => 1,
            Some(Dial::Brightness) => 2,
            Some(Dial::Pages) => 3,
            Some(Dial::Hotkeys { .. }) => 4,
        };
        let mut changed = false;
        ui.label(RichText::new(format!("Regler {}", n + 1)).font(strong(16.0)));
        let names = [(0, "Frei"), (1, "Lautstärke"), (2, "Helligkeit"), (3, "Seiten"), (4, "Kürzel")];
        if choices(ui, t, &mut kind, &names) {
            let c = Combo::default;
            dial = match kind {
                1 => Some(Dial::Volume),
                2 => Some(Dial::Brightness),
                3 => Some(Dial::Pages),
                4 => Some(Dial::Hotkeys { left: c(), right: c(), press: c() }),
                _ => None,
            };
            changed = true;
        }
        match &mut dial {
            None => drop(ui.weak("Wähle, was dieser Regler tun soll.")),
            Some(Dial::Volume) => drop(ui.weak("Drehen ändert die Lautstärke, Drücken schaltet stumm.")),
            Some(Dial::Brightness) => drop(ui.weak("Drehen ändert die Helligkeit der Tasten, Drücken setzt sie auf 70 %.")),
            Some(Dial::Pages) => drop(ui.weak("Drehen blättert durch die Seiten, Drücken führt zur ersten.")),
            Some(Dial::Hotkeys { left, right, press }) => {
                let mut e = Edit {
                    t,
                    pics: &pics,
                    want: &mut self.want,
                    recording: &mut self.recording,
                    search: &mut self.program_search,
                    programs: &[],
                    profiles: &[],
                    pages: 1,
                    key: n as u64,
                };
                for (name, c) in [("Links", left), ("Rechts", right), ("Drücken", press)] {
                    field(ui, t, name, |ui| changed |= combo_editor(ui, &mut e, c, name));
                }
            }
        }
        if changed {
            let dials = &mut core.current_mut().dials;
            match dial {
                Some(d) => drop(dials.insert(n, d)),
                None => drop(dials.remove(&n)),
            }
            self.touched(core, "");
        }
    }

    // ------------------------------------------------ dialogs

    fn dialogs(&mut self, ctx: &egui::Context, core: &mut Core) {
        let Some(mut dialog) = self.dialog.take() else { return };
        let t = self.t;
        let mut keep = true;
        // One id per dialog: each has its own size, and a shared one would jump when switching.
        let modal = egui::Modal::new(Id::unique(("dialog", format!("{:?}", std::mem::discriminant(&dialog)))))
            .frame(Frame::window(&ctx.global_style()).inner_margin(24))
            .show(ctx, |ui| match &mut dialog {
            Dialog::Settings => {
                ui.set_width(470.0);
                keep = self.settings(ui, core);
            }
            Dialog::Rename(name) => {
                ui.set_width(320.0);
                ui.heading("Profil benennen");
                let r = ui.add(TextEdit::singleline(name).desired_width(f32::INFINITY).char_limit(60));
                if !r.lost_focus() {
                    r.request_focus();
                }
                let enter = ui.input(|i| i.key_pressed(K::Enter));
                ui.horizontal(|ui| {
                    let ok = !name.trim().is_empty();
                    if ui.add_enabled(ok, Button::new("Speichern")).clicked() || (enter && ok) {
                        core.profile_mut().name = name.trim().into();
                        self.touched(core, "");
                        keep = false;
                    }
                    if ui.button("Abbrechen").clicked() {
                        keep = false;
                    }
                });
            }
            Dialog::Imported(lines) => {
                ui.set_width(440.0);
                ui.heading("Tasten übernommen");
                ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for l in lines {
                        ui.add(egui::Label::new(l.as_str()).wrap());
                    }
                });
                if ui.button("Fertig").clicked() {
                    keep = false;
                }
            }
            Dialog::Help => keep = document(ui, t, include_str!("../README.md")),
            Dialog::News => keep = document(ui, t, include_str!("../CHANGELOG.md")),
            Dialog::Link(search) => {
                ui.set_width(320.0);
                ui.heading("Mit Programm verknüpfen");
                ui.label("Kommt dieses Programm nach vorn, zeigt Flinkdeck von selbst dieses Profil.");
                if let Some(app) = core.profile().app.clone() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(system::short(&app)).font(strong(14.0)));
                        if ui.button("Verknüpfung lösen").clicked() {
                            core.profile_mut().app = None;
                            self.touched(core, "");
                            keep = false;
                        }
                    });
                }
                let list = self.programs.get().map_or(&[][..], |p| p.as_slice());
                if let Some(p) = program_list(ui, search, list) {
                    let id = core.lib.active;
                    // One program leads to one profile only.
                    for q in core.lib.profiles.iter_mut().filter(|q| q.app.as_ref() == Some(&p)) {
                        q.app = None;
                    }
                    if let Some(q) = core.lib.profiles.iter_mut().find(|q| q.id == id) {
                        q.app = Some(p);
                    }
                    self.touched(core, "");
                    keep = false;
                }
                if ui.button(RichText::new("Schließen").color(t.ink)).clicked() {
                    keep = false;
                }
            }
        });
        if keep && !modal.should_close() && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    fn settings(&mut self, ui: &mut Ui, core: &mut Core) -> bool {
        let t = self.t;
        let mut s = core.lib.settings.clone();
        let mut keep = true;
        ui.heading("Einstellungen");
        ui.add_space(4.0);
        field(ui, t, "Tasten", |ui| {
            ComboBox::from_id_salt("model").selected_text(s.model.label()).width(200.0).show_ui(ui, |ui| {
                for m in Model::ALL {
                    ui.selectable_value(&mut s.model, m, m.label());
                }
            });
        });
        field(ui, t, "Helligkeit", |ui| named(ui.add(Slider::new(&mut s.brightness, 5..=100).suffix(" %")), "Helligkeit"));
        field(ui, t, "Ruhe nach", |ui| {
            let name = |m: u32| match m {
                0 => "nie".to_string(),
                60 => "1 Stunde".into(),
                m => format!("{m} Minuten"),
            };
            ComboBox::from_id_salt("sleep").selected_text(name(s.sleep_after)).width(200.0).show_ui(ui, |ui| {
                for m in [0, 5, 15, 30, 60] {
                    ui.selectable_value(&mut s.sleep_after, m, name(m));
                }
            });
        });
        field(ui, t, "Farben", |ui| choices(ui, t, &mut s.dark, &[(true, "Dunkel"), (false, "Hell")]));
        ui.add_space(4.0);
        ui.checkbox(&mut s.use_device, "Mit dem Gerät verbinden");
        ui.checkbox(&mut s.keep_running, "In der Menüleiste bleiben, wenn das Fenster zugeht");
        if ui.checkbox(&mut s.autostart, "Beim Anmelden starten").changed() {
            if let Err(e) = system::set_autostart(s.autostart) {
                core.say(e, true);
                s.autostart = !s.autostart;
            }
        }
        if cfg!(target_os = "macos") {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.may_press {
                    ui.label(RichText::new("Flinkdeck darf Tasten für dich drücken.").color(t.good));
                } else {
                    ui.label("Für Kürzel, Text und Medien braucht Flinkdeck deine Erlaubnis.");
                    if ui.button("Öffnen").clicked() {
                        system::open_permission_settings();
                    }
                }
            });
        }
        ui.add_space(4.0);
        field(ui, t, "Umzug", |ui| {
            let b = ui.button("Bisherige Tasten übernehmen");
            if b.on_hover_text("Liest die Profile deiner bisherigen Deck-App. Dort ändert sich nichts.").clicked() {
                self.want = Some(Want::FromOld);
                keep = false;
            }
        });
        field(ui, t, "Hilfe", |ui| {
            for (name, dialog) in [("Anleitung", Dialog::Help), ("Neuerungen", Dialog::News)] {
                if ui.button(name).clicked() {
                    self.dialog = Some(dialog);
                    keep = false;
                }
            }
            ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).color(t.soft));
        });
        ui.add_space(8.0);
        if ui.button("Fertig").clicked() {
            keep = false;
        }
        if s != core.lib.settings {
            core.lib.settings = s;
            core.edited();
        }
        keep
    }

    fn notices(&mut self, ctx: &egui::Context, core: &mut Core) {
        let t = self.t;
        let life = |error: bool| Duration::from_secs(if error { 8 } else { 5 });
        core.notices.retain(|n| n.since.elapsed() < life(n.error));
        if core.notices.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        egui::Area::new(Id::unique("notices"))
            .anchor(Align2::CENTER_BOTTOM, vec2(-130.0, -290.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let mut close = None;
                for (i, n) in core.notices.iter().enumerate() {
                    let edge = if n.error { t.bad } else { t.good };
                    let f = Frame::new()
                        .fill(t.panel)
                        .stroke(Stroke::new(1.5, edge))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(14, 6));
                    f.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(&n.text);
                            if icon_button(ui, &self.pics, t, "cross", "Schließen", true).clicked() {
                                close = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = close {
                    core.notices.remove(i);
                }
            });
    }

    // ------------------------------------------------ files

    /// File windows wait for the person, so they open while nothing else is held up.
    fn files(&mut self) {
        let Some(want) = self.want.take() else { return };
        let engine = self.engine.clone();
        let text = |p: std::path::PathBuf| p.to_string_lossy().into_owned();
        match want {
            Want::Path { key, at, folder, sound } => {
                let mut d = rfd::FileDialog::new();
                if sound {
                    d = d.add_filter("Klänge", &["mp3", "wav", "aiff", "aif", "m4a", "aac", "flac", "caf"]);
                }
                let Some(p) = (if folder { d.pick_folder() } else { d.pick_file() }) else { return };
                let mut core = engine.core();
                let found = core.profile_mut().pages.iter_mut().find_map(|pg| pg.find_mut(key));
                if let Some(k) = found {
                    set_path(&mut k.action, at, text(p));
                    self.touched(&mut core, "");
                }
            }
            Want::Picture { key } => {
                let d = rfd::FileDialog::new().add_filter("Bilder", &["png", "jpg", "jpeg", "gif", "bmp", "webp"]);
                let Some(p) = d.pick_file() else { return };
                // A copy of its own, so the key keeps its picture when the file moves away.
                let ext = p.extension().map_or("png".into(), |e| e.to_string_lossy().into_owned());
                let dir = engine.dir().join("Bilder");
                let copy = dir.join(format!("{}.{ext}", new_id()));
                let done = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&p, &copy));
                let mut core = engine.core();
                if let Err(e) = done {
                    core.say(format!("Das Bild konnte nicht übernommen werden: {e}"), true);
                    return;
                }
                let found = core.profile_mut().pages.iter_mut().find_map(|pg| pg.find_mut(key));
                if let Some(k) = found {
                    k.look.icon = Icon::Image(text(copy));
                    self.touched(&mut core, "");
                }
            }
            Want::Export => {
                let profile = engine.core().profile().clone();
                let d = rfd::FileDialog::new()
                    .add_filter("Flinkdeck-Profil", &["json"])
                    .set_file_name(format!("{}.json", profile.name.replace(['/', ':'], "-")));
                let Some(p) = d.save_file() else { return };
                let done = serde_json::to_vec_pretty(&profile)
                    .map_err(std::io::Error::from)
                    .and_then(|v| std::fs::write(p, v));
                let mut core = engine.core();
                match done {
                    Ok(()) => core.say(format!("Profil „{}“ exportiert.", profile.name), false),
                    Err(e) => core.say(format!("Exportieren ging nicht: {e}"), true),
                }
            }
            Want::FromOld => {
                let found = import::from_old_program(&import::old_places(), &engine.dir().join("Bilder"));
                self.take_over(found);
            }
            Want::Import => {
                let d = rfd::FileDialog::new()
                    .add_filter("Profile", &["json", "streamDeckProfile", "streamDeckProfilesBackup"]);
                let Some(p) = d.pick_file() else { return };
                if p.extension().is_none_or(|e| !e.eq_ignore_ascii_case("json")) {
                    return self.take_over(import::from_export(&p, &engine.dir().join("Bilder")));
                }
                let read = std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Profile>(&b).ok());
                let mut core = engine.core();
                let Some(p) = read else {
                    core.say("Diese Datei ist kein Flinkdeck-Profil.", true);
                    return;
                };
                let p = p.copy(p.name.clone());
                let (id, name) = (p.id, p.name.clone());
                let commands: usize = p.pages.iter().map(Page::count_commands).sum();
                core.lib.profiles.push(p);
                self.touched(&mut core, "");
                core.show_profile(id);
                if commands > 0 {
                    // Commands from someone else's file can do anything, so say that they are there.
                    core.say(
                        format!("„{name}“ enthält {commands} Befehl(e). Prüfe sie, bevor du die Tasten drückst."),
                        true,
                    );
                } else {
                    core.say(format!("Profil „{name}“ importiert."), false);
                }
            }
        }
        engine.notify();
    }

    /// Adds imported profiles to the existing ones as one step that can be undone.
    fn take_over(&mut self, found: Result<import::Report, String>) {
        let engine = self.engine.clone();
        let mut core = engine.core();
        match found {
            Ok(mut r) => {
                let lines = r.lines();
                let first = r.profiles.iter().max_by_key(|p| p.pages.iter().map(|g| g.keys.len()).sum::<usize>());
                let first = first.map(|p| p.id);
                // One program leads to one profile only; links the person already made stay.
                for p in &mut r.profiles {
                    if p.app.is_some() && core.lib.profiles.iter().any(|q| q.app == p.app) {
                        p.app = None;
                    }
                }
                core.lib.profiles.append(&mut r.profiles);
                self.touched(&mut core, "");
                if let Some(id) = first {
                    core.show_profile(id);
                }
                self.selected = Selected::Nothing;
                self.dialog = Some(Dialog::Imported(lines));
            }
            Err(e) => core.say(e, true),
        }
        drop(core);
        engine.notify();
    }

    /// Saves the picture of the window for a check, then ends.
    fn picture(&mut self, ctx: &egui::Context) {
        let Some(file) = self.args.screenshot.clone() else { return };
        ctx.request_repaint();
        if self.frames >= 120 && !self.shot_asked {
            self.shot_asked = true;
            let shot = self.shot.clone();
            ctx.request_screenshot(move |img| *shot.lock().unwrap() = Some(img));
        }
        let Some(img) = self.shot.lock().unwrap().take() else { return };
        let data: Vec<u8> = img.pixels().iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let saved = image::RgbImage::from_raw(img.resolution()[0] as u32, img.resolution()[1] as u32, data)
            .map(|i| i.save_with_format(&file, image::ImageFormat::Png));
        match saved {
            Some(Ok(())) => std::process::exit(0),
            other => {
                eprintln!("Das Bild konnte nicht gespeichert werden: {other:?}");
                std::process::exit(1)
            }
        }
    }
}

impl App {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.frames += 1;
        if self.args.timing && self.frames == 2 {
            eprintln!("Fenster nach {} ms gezeichnet", self.began.elapsed().as_millis());
        }
        self.picture(&ctx);

        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            // The person may have changed the keyboard layout or the permission meanwhile.
            system::refresh_layout();
            self.may_press = system::may_press_keys();
        }
        self.focused = focused;

        let engine = self.engine.clone();
        let mut core = engine.core();
        if ctx.input(|i| i.viewport().close_requested())
            && core.lib.settings.keep_running
            && cfg!(target_os = "macos")
            && self.args.screenshot.is_none()
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            system::hide_window();
        }
        if self.dark != Some(core.lib.settings.dark) {
            self.dark = Some(core.lib.settings.dark);
            self.t = theme::of(core.lib.settings.dark);
            theme::apply(&ctx, core.lib.settings.dark);
        }
        if self.held.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            // Never leave a key held down, even if its page is gone.
            engine.input(Input::Up(self.held.take().unwrap_or_default()));
        }
        core.fix_place();
        let before = core.version;
        self.keyboard(&ctx, &mut core);

        let t = self.t;
        let panel = Frame::new().fill(t.panel);
        Panel::top("top")
            .exact_size(56.0)
            .show_separator_line(false)
            .frame(panel.inner_margin(Margin::symmetric(16, 8)))
            .show(ui, |ui| self.top(ui, &mut core));
        Panel::right("library")
            .exact_size(256.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(panel.inner_margin(Margin { left: 14, right: 8, top: 8, bottom: 8 }))
            .show(ui, |ui| self.library(ui, &mut core));
        if !self.running {
            Panel::bottom("details")
                .exact_size(250.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(panel.inner_margin(Margin { left: 20, right: 12, top: 16, bottom: 10 }))
                .show(ui, |ui| self.details(ui, &mut core));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(t.back).inner_margin(Margin::symmetric(24, 10)))
            .show(ui, |ui| self.deck(ui, &mut core));
        self.dialogs(&ctx, &mut core);
        self.notices(&ctx, &mut core);

        let changed = core.version != before;
        drop(core);
        if changed {
            engine.wake_threads();
            ctx.request_repaint();
        }
        self.files();
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.hide_first > 0 {
            self.hide_first -= 1;
            ctx.request_repaint();
            if self.hide_first == 0 {
                system::hide_window();
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.engine.save_now();
        device::release();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::{kittest::Queryable, Harness};

    fn window() -> Harness<'static, Option<App>> {
        let engine = Engine::start(Library::starter(), std::env::temp_dir(), false);
        let mut h = Harness::builder().with_size(vec2(1240.0, 800.0)).build_ui_state(
            move |ui, app: &mut Option<App>| {
                app.get_or_insert_with(|| {
                    App::new(ui.ctx(), engine.clone(), Args::default(), Instant::now())
                })
                .draw(ui)
            },
            None,
        );
        h.run_steps(4);
        h
    }
    fn app<'a>(h: &'a Harness<'static, Option<App>>) -> &'a App {
        h.state().as_ref().unwrap()
    }
    fn keys(h: &Harness<'static, Option<App>>) -> std::collections::BTreeMap<u8, Key> {
        app(h).engine.core().current().keys.clone()
    }
    fn click(h: &mut Harness<'static, Option<App>>, name: &str) {
        h.get_by_label(name).click();
        h.run_steps(3);
    }
    fn drag(h: &mut Harness<'static, Option<App>>, from: &str, to: &str) {
        let a = h.get_all_by_label(from).next().unwrap().rect().center();
        let b = h.get_by_label(to).rect().center();
        h.drag_at(a);
        h.run_steps(2);
        h.hover_at(a + (b - a) / 2.0);
        h.run_steps(2);
        h.hover_at(b);
        h.run_steps(2);
        h.drop_at(b);
        h.run_steps(3);
    }

    #[test]
    fn dragging_an_action_makes_a_key_and_undo_removes_it() {
        let mut h = window();
        let place = slot(6, 3);
        assert!(!keys(&h).contains_key(&place));
        drag(&mut h, "Website", "Leere Taste, Reihe 4, Spalte 7");
        assert!(matches!(keys(&h)[&place].action, Action::Website { .. }));
        h.key_press_modifiers(Modifiers::COMMAND, K::Z);
        h.run_steps(3);
        assert!(!keys(&h).contains_key(&place));
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, K::Z);
        h.run_steps(3);
        assert!(keys(&h).contains_key(&place));
    }

    #[test]
    fn dragging_a_key_swaps_two_keys() {
        let mut h = window();
        let before = keys(&h);
        drag(&mut h, "Notizen", "Stumm");
        let after = keys(&h);
        assert_eq!(after[&slot(3, 2)], before[&slot(1, 0)]);
        assert_eq!(after[&slot(1, 0)], before[&slot(3, 2)]);
    }

    #[test]
    fn using_a_key_opens_the_folder_and_back_leaves_it() {
        let mut h = window();
        click(&mut h, "Benutzen");
        click(&mut h, "Werkzeuge");
        std::thread::sleep(Duration::from_millis(50));
        h.run_steps(3);
        assert_eq!(app(&h).engine.core().folders, vec![slot(4, 2)]);
        click(&mut h, "Zurück");
        std::thread::sleep(Duration::from_millis(50));
        assert!(app(&h).engine.core().folders.is_empty());
    }

    #[test]
    fn delete_key_removes_and_arrows_move() {
        let mut h = window();
        click(&mut h, "Kalender");
        h.key_press(K::ArrowRight);
        h.run_steps(2);
        assert!(app(&h).selected == Selected::Key(slot(3, 0)));
        h.key_press(K::Delete);
        h.run_steps(2);
        assert!(!keys(&h).contains_key(&slot(3, 0)));
        assert!(keys(&h).contains_key(&slot(2, 0)));
    }

    #[test]
    fn a_shortcut_can_be_recorded() {
        let mut h = window();
        click(&mut h, "Kopieren");
        click(&mut h, "Cmd + C");
        h.key_press_modifiers(Modifiers::ALT | Modifiers::SHIFT, K::K);
        h.run_steps(3);
        let Action::Hotkey { combo } = &keys(&h)[&slot(0, 1)].action else { panic!() };
        assert_eq!(combo.label(), "Option + Shift + K");
    }

    #[test]
    fn pages_can_be_added_and_deleted() {
        let mut h = window();
        click(&mut h, "Neue Seite");
        assert_eq!(app(&h).engine.core().page, 1);
        click(&mut h, "Diese Seite löschen");
        assert_eq!(app(&h).engine.core().profile().pages.len(), 1);
        assert_eq!(app(&h).engine.core().page, 0);
    }

    #[test]
    fn imported_profiles_are_added_and_undo_removes_them() {
        let mut h = window();
        let mut p = Profile::new("Arbeit");
        p.pages[0].keys.insert(slot(2, 2), Key::new(Action::PageNext));
        let r = import::Report { profiles: vec![p], keys: 1, ..Default::default() };
        h.state_mut().as_mut().unwrap().take_over(Ok(r));
        h.run_steps(4);
        assert_eq!(app(&h).engine.core().profile().name, "Arbeit");
        click(&mut h, "Fertig");
        h.key_press_modifiers(Modifiers::COMMAND, K::Z);
        h.run_steps(3);
        assert_eq!(app(&h).engine.core().lib.profiles.len(), 1);
        assert_eq!(app(&h).engine.core().profile().name, "Standard");
    }

    #[test]
    fn settings_lead_to_guide_and_news() {
        assert!(include_str!("../CHANGELOG.md").contains(concat!("## ", env!("CARGO_PKG_VERSION"))));
        for (button, heading) in [("Anleitung", "Beim ersten Mal"), ("Neuerungen", "0.3.0, 2026-12-17")] {
            let mut h = window();
            click(&mut h, "Einstellungen");
            click(&mut h, button);
            h.get_by_label(heading);
            h.run_steps(6); // until the dialog has found its place
            click(&mut h, "Fertig");
            assert!(app(&h).dialog.is_none());
        }
    }

    #[test]
    fn a_frame_stays_under_four_milliseconds() {
        let mut h = window();
        h.run_steps(20);
        let t = Instant::now();
        h.run_steps(100);
        let each = t.elapsed() / 100;
        eprintln!("ein Bild des Fensters: {each:?}");
        assert!(each < Duration::from_millis(4));
    }
}
