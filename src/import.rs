//! Takes over the person's own key layouts from the deck program they used before, either from
//! its saved layouts on this computer or from a file exported there. Only ever reads them.
//!
//! The layout format is known from general knowledge, not from looking at anyone's files, so
//! everything here tolerates missing and unexpected fields and reports what it can't take over.

use crate::model::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_TOTAL: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 50_000;

#[derive(Default, Debug)]
pub struct Report {
    pub profiles: Vec<Profile>,
    pub keys: usize,
    /// Names of actions that only work in the old program; their keys keep title and picture.
    pub unsupported: BTreeMap<String, usize>,
    /// Actions whose setting had to be estimated.
    pub check: BTreeSet<&'static str>,
    pub notes: BTreeSet<&'static str>,
}

/// Where the old program keeps its layouts, newest format first.
pub fn old_places() -> Vec<PathBuf> {
    let base = if cfg!(windows) {
        let data = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home);
        data.join("Elgato/StreamDeck")
    } else {
        home().join("Library/Application Support/com.elgato.StreamDeck")
    };
    vec![base.join("ProfilesV3"), base.join("ProfilesV2")]
}

// ---------------------------------------------------------------- files

/// Files by their path inside the folder or archive. Only listed files can ever be read, so a
/// path in a layout can't reach anything outside.
enum Files {
    Folder(PathBuf, HashSet<String>),
    Archive(HashMap<String, Vec<u8>>),
}

impl Files {
    fn folder(root: &Path) -> Result<Files, String> {
        let mut found = HashSet::new();
        let mut open = vec![(root.to_path_buf(), 0)];
        while let Some((dir, depth)) = open.pop() {
            let list = match std::fs::read_dir(&dir) {
                Ok(l) => l,
                Err(e) if depth == 0 => return Err(format!("Der Ordner lässt sich nicht lesen: {e}")),
                Err(_) => continue,
            };
            for e in list.flatten() {
                let Ok(kind) = e.file_type() else { continue };
                // Links are not followed: they could lead anywhere.
                if kind.is_dir() && depth < 8 {
                    open.push((e.path(), depth + 1));
                } else if kind.is_file() && found.len() < MAX_FILES {
                    if let Ok(p) = e.path().strip_prefix(root) {
                        found.insert(p.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
        Ok(Files::Folder(root.into(), found))
    }

    fn archive(file: &Path) -> Result<Files, String> {
        let f = std::fs::File::open(file).map_err(|e| format!("Die Datei lässt sich nicht öffnen: {e}"))?;
        let mut zip =
            zip::ZipArchive::new(f).map_err(|_| "Diese Datei ist kein lesbares Profil.".to_string())?;
        let (mut all, mut total) = (HashMap::new(), 0);
        for i in 0..zip.len().min(MAX_FILES) {
            let Ok(entry) = zip.by_index(i) else { continue };
            if !entry.is_file() {
                continue;
            }
            let Ok(name) = entry.name().map(|n| n.replace('\\', "/")) else { continue };
            let mut data = Vec::new();
            if entry.take(MAX_FILE + 1).read_to_end(&mut data).is_err() || data.len() as u64 > MAX_FILE {
                continue;
            }
            total += data.len() as u64;
            if total > MAX_TOTAL {
                return Err("Diese Datei ist zu groß.".into());
            }
            all.insert(name, data);
        }
        Ok(Files::Archive(all))
    }

    fn names(&self) -> Vec<&String> {
        match self {
            Files::Folder(_, n) => n.iter().collect(),
            Files::Archive(m) => m.keys().collect(),
        }
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        match self {
            Files::Folder(root, names) => {
                let p = root.join(names.get(name)?);
                (std::fs::metadata(&p).ok()?.len() <= MAX_FILE).then(|| std::fs::read(p).ok())?
            }
            Files::Archive(m) => m.get(name).cloned(),
        }
    }

    fn json(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&self.read(name)?).ok()
    }
}

// ---------------------------------------------------------------- reading values

fn text<'a>(v: &'a Value, names: &[&str]) -> &'a str {
    names.iter().find_map(|n| v[*n].as_str().filter(|s| !s.is_empty())).unwrap_or("")
}

/// Numbers are sometimes saved as text.
fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())
}

fn color(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#').filter(|h| h.is_ascii())?;
    let h = if h.len() == 8 { &h[2..] } else { h };
    let n = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6)?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn same_id(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.chars().filter(|c| *c != '-').collect::<String>().to_lowercase();
    !a.is_empty() && plain(a) == plain(b)
}

/// The short folder name some versions use for a page id: base 32 with two letters moved.
fn short_id(id: &str) -> Option<String> {
    let hex: String = id.chars().filter(|c| *c != '-').collect();
    let n = u128::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 32)?;
    let letters = b"0123456789ABCDEFGHIJKLMNOPQRSTVW";
    let mut s: String = (0..26)
        .map(|i| {
            // 26 letters hold 130 bits; the last two are empty.
            let part = if i == 25 { n << 2 } else { n >> (123 - i * 5) };
            letters[(part & 31) as usize] as char
        })
        .collect();
    s.push('Z');
    Some(s)
}

// ---------------------------------------------------------------- one profile

struct Reader<'a> {
    files: &'a Files,
    /// Page folder name to its path, for the profile being read.
    pages: Vec<(String, String)>,
    pictures: &'a Path,
    out: &'a mut Report,
    /// Keys that switch to a profile, by the profile's old id.
    targets: Vec<(u64, String)>,
    open: Vec<String>,
}

impl Reader<'_> {
    fn page_path(&self, id: &str) -> Option<String> {
        let short = short_id(id);
        self.pages
            .iter()
            .find(|(name, _)| same_id(name, id) || short.as_ref().is_some_and(|s| s.eq_ignore_ascii_case(name)))
            .map(|p| p.1.clone())
    }

    fn page(&mut self, dir: &str, in_folder: bool) -> Page {
        let mut page = Page::default();
        // A folder that contains itself would never end.
        if self.open.iter().any(|d| d == dir) || self.open.len() > 12 {
            return page;
        }
        let Some(m) = self.files.json(&format!("{dir}/manifest.json")) else { return page };
        self.open.push(dir.into());
        let mut lists = Vec::new();
        for c in m["Controllers"].as_array().into_iter().flatten() {
            if c["Type"].as_str() == Some("Encoder") {
                if c["Actions"].as_object().is_some_and(|a| !a.is_empty()) {
                    self.out.notes.insert("Drehregler musst du neu belegen.");
                }
            } else if let Some(a) = c["Actions"].as_object() {
                lists.push(a);
            }
        }
        lists.extend(m["Actions"].as_object());
        let mut displaced = None;
        for (at, a) in lists.into_iter().flatten() {
            let mut n = at.split(',').map(|n| n.trim().parse::<u8>());
            let (Some(Ok(col)), Some(Ok(row))) = (n.next(), n.next()) else { continue };
            if col > 15 || row > 14 || text(a, &["UUID"]).ends_with(".backtoparent") {
                continue;
            }
            let key = self.key(dir, a);
            self.out.keys += 1;
            if in_folder && slot(col, row) == BACK_SLOT {
                displaced = Some(key);
            } else {
                page.keys.insert(slot(col, row), key);
            }
        }
        // In Flinkdeck the way back always has the first place, so its key moves.
        if let Some(k) = displaced {
            if let Some(s) = Model::Keys32.slots().find(|s| *s != BACK_SLOT && !page.keys.contains_key(s)) {
                page.keys.insert(s, k);
            }
        }
        self.open.pop();
        page
    }

    fn key(&mut self, dir: &str, a: &Value) -> Key {
        let mut k = Key::new(Action::Nothing);
        k.action = self.action(a, k.id, true);
        let states = a["States"].as_array().map_or(&[][..], |s| s.as_slice());
        let now = a["State"].as_u64().unwrap_or(0) as usize;
        let state = states.get(now).or(states.first()).unwrap_or(&Value::Null);
        k.look.title = text(state, &["Title"]).replace('\r', "");
        k.look.show_title = match &state["ShowTitle"] {
            Value::Bool(b) => *b,
            _ => text(state, &["TitleShow"]) != "hide",
        };
        k.look.title_pos = match text(state, &["TitleAlignment"]) {
            "top" => TitlePos::Top,
            "middle" => TitlePos::Middle,
            _ => TitlePos::Bottom,
        };
        if let Some(c) = color(text(state, &["TitleColor"])) {
            k.look.title_color = c;
        }
        if let Some(size) = number(&state["FontSize"]).or_else(|| number(&state["FSize"])) {
            // Sizes there count on a key 72 points high.
            k.look.title_size = (size / 72.0 * 100.0).clamp(10.0, 40.0) as u8;
        }
        let image = text(state, &["Image"]);
        if !image.is_empty() {
            match self.picture(&format!("{dir}/{image}")) {
                Some(p) => {
                    k.look.icon = Icon::Image(p);
                    k.look.back = [0, 0, 0];
                }
                None => {
                    self.out.notes.insert("Einige Bilder fehlten oder haben ein unbekanntes Format.");
                }
            }
        }
        if k.action == Action::Nothing && k.look.title.is_empty() && image.is_empty() {
            // Without this, nobody could tell what the key used to be.
            k.look.title = text(a, &["Name"]).into();
        }
        k
    }

    /// Copies a key's picture, so it stays when the old program goes.
    fn picture(&self, name: &str) -> Option<String> {
        let data = self.files.read(name)?;
        let ext = match image::guess_format(&data).ok()? {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpg",
            image::ImageFormat::Gif => "gif",
            image::ImageFormat::Bmp => "bmp",
            image::ImageFormat::WebP => "webp",
            _ => return None,
        };
        std::fs::create_dir_all(self.pictures).ok()?;
        let to = self.pictures.join(format!("{}.{ext}", new_id()));
        std::fs::write(&to, data).ok()?;
        Some(to.to_string_lossy().into_owned())
    }

    fn unsupported(&mut self, a: &Value) -> Action {
        let name = text(a, &["Name", "UUID"]);
        let name = if name.is_empty() { "Unbekannte Aktion" } else { name };
        *self.out.unsupported.entry(name.chars().take(60).collect()).or_default() += 1;
        Action::Nothing
    }

    fn action(&mut self, a: &Value, id: u64, top: bool) -> Action {
        let s = &a["Settings"];
        let uuid = text(a, &["UUID"]);
        let Some(kind) = uuid.strip_prefix("com.elgato.streamdeck.") else { return self.unsupported(a) };
        let path = || {
            let p = text(s, &["path", "bundle_path", "exec", "file"]);
            p.trim().trim_matches('"').trim_end_matches('/').to_string()
        };
        match kind {
            "system.open" | "system.openapp" if !path().is_empty() => Action::Open { path: path() },
            "system.close" if !path().is_empty() => Action::CloseApp { path: path() },
            "system.website" => Action::Website { url: text(s, &["path", "url"]).into() },
            "system.text" => Action::Text {
                text: text(s, &["pastedText", "text"]).replace("\r\n", "\n"),
                enter: s["isSendingEnter"].as_bool().unwrap_or(false),
            },
            "system.hotkey" => match combos(s).into_iter().next() {
                Some(combo) => Action::Hotkey { combo },
                None => self.unsupported(a),
            },
            "system.hotkeyswitch" if top => {
                let mut c = combos(s).into_iter();
                match (c.next(), c.next()) {
                    (Some(a), Some(b)) => Action::HotkeySwitch { a, b },
                    _ => self.unsupported(a),
                }
            }
            "system.multimedia" => {
                let op = match number(&s["actionIdx"]).map(|n| n as i64) {
                    Some(0) => MediaOp::Previous,
                    Some(1) => MediaOp::PlayPause,
                    Some(2) => MediaOp::Next,
                    Some(4) => MediaOp::Mute,
                    Some(5) => MediaOp::VolumeDown,
                    Some(6) => MediaOp::VolumeUp,
                    _ => return self.unsupported(a),
                };
                self.out.check.insert("Mediensteuerung");
                Action::Media { op }
            }
            "soundboard.playaudio" if !path().is_empty() => Action::Sound {
                path: path(),
                volume: number(&s["volume"]).map_or(80, |v| v.clamp(0.0, 100.0) as u8),
            },
            "page.next" => Action::PageNext,
            "page.previous" => Action::PagePrev,
            "page.goto" => match number(&s["PageIndex"]) {
                Some(n) => {
                    self.out.check.insert("Zu Seite");
                    Action::PageGo { page: (n + 1.0).clamp(1.0, 99.0) as u8 }
                }
                None => self.unsupported(a),
            },
            "profile.openchild" if top => match self.page_path(text(s, &["ProfileUUID"])) {
                Some(dir) => Action::Folder { page: Box::new(self.page(&dir, true)) },
                None => self.unsupported(a),
            },
            "profile.rotate" if top => {
                self.targets.push((id, text(s, &["ProfileUUID"]).into()));
                Action::Profile { target: 0 }
            }
            "multiactions.routine" if top => Action::Multi { steps: self.steps(a, 0) },
            "multiactions.random" if top => Action::Random { steps: self.steps(a, 0) },
            "multiactions.routine2" if top => {
                Action::MultiSwitch { a: self.steps(a, 0), b: self.steps(a, 1) }
            }
            _ => self.unsupported(a),
        }
    }

    /// The steps of list `n`. Pauses there are steps of their own; here they belong to the next one.
    fn steps(&mut self, a: &Value, n: usize) -> Vec<Step> {
        let group = [&a["Actions"], &a["Settings"]["Routine"]].into_iter().find_map(|v| v.as_array());
        let Some(group) = group else { return Vec::new() };
        let list = match group.get(n) {
            Some(g) if g["Actions"].is_array() => g["Actions"].as_array().unwrap_or(group),
            _ if n == 0 => group,
            _ => return Vec::new(),
        };
        let mut steps = Vec::new();
        let mut delay_ms = 0;
        for x in list {
            if text(x, &["UUID"]).ends_with(".delay") {
                let ms = x["Settings"].as_object().and_then(|o| {
                    o.iter()
                        .filter(|(k, _)| {
                            let k = k.to_lowercase();
                            k.contains("delay") || k.contains("value")
                        })
                        .find_map(|(_, v)| number(v))
                });
                delay_ms += ms.unwrap_or(0.0).clamp(0.0, 600_000.0) as u32;
                continue;
            }
            let action = self.action(x, 0, false);
            if action != Action::Nothing {
                steps.push(Step { action, delay_ms: delay_ms.min(600_000) });
                delay_ms = 0;
            }
        }
        steps
    }
}

/// Every filled shortcut of a hotkey action.
fn combos(s: &Value) -> Vec<Combo> {
    let list = s["Hotkeys"].as_array().map_or(&[][..], |l| l.as_slice());
    list.iter()
        .filter_map(|h| {
            let on = |n: &str| h[n].as_bool().unwrap_or(false);
            Some(Combo {
                cmd: on("KeyCmd"),
                shift: on("KeyShift"),
                alt: on("KeyOption"),
                ctrl: on("KeyCtrl"),
                key: key_name(h["QTKeyCode"].as_i64().unwrap_or(-1), h["NativeCode"].as_i64().unwrap_or(-1))?,
            })
        })
        .collect()
}

/// The character is preferred over the key's position, so Z stays Z on a German keyboard.
fn key_name(qt: i64, native: i64) -> Option<String> {
    const NAMED: [(i64, &str); 15] = [
        (0x20, "Leertaste"),
        (0x0100_0000, "Esc"),
        (0x0100_0001, "Tab"),
        (0x0100_0003, "Rücktaste"),
        (0x0100_0004, "Enter"),
        (0x0100_0005, "Enter"),
        (0x0100_0007, "Entfernen"),
        (0x0100_0010, "Pos1"),
        (0x0100_0011, "Ende"),
        (0x0100_0012, "Links"),
        (0x0100_0013, "Hoch"),
        (0x0100_0014, "Rechts"),
        (0x0100_0015, "Runter"),
        (0x0100_0016, "Bild hoch"),
        (0x0100_0017, "Bild runter"),
    ];
    if qt == 0x01ff_ffff || (qt <= 0 && native <= 0) {
        return None;
    }
    if let Some((_, n)) = NAMED.iter().find(|n| n.0 == qt) {
        return Some(n.to_string());
    }
    match qt {
        0x0100_0030..=0x0100_0043 => return Some(format!("F{}", qt - 0x0100_0030 + 1)),
        0x21..=0xff => return char::from_u32(qt as u32).map(|c| c.to_string()),
        _ => {}
    }
    crate::keys::KEYS.iter().find(|k| k.2 as i64 == native).map(|k| k.0.to_string())
}

// ---------------------------------------------------------------- all profiles

/// Takes over what the old program saved on this computer.
pub fn from_old_program(places: &[PathBuf], pictures: &Path) -> Result<Report, String> {
    let mut problem = None;
    for p in places.iter().filter(|p| p.is_dir()) {
        match Files::folder(p).and_then(|f| read(&f, pictures)) {
            Ok(r) => return Ok(r),
            Err(e) => drop(problem.get_or_insert(e)),
        }
    }
    Err(problem.unwrap_or_else(|| {
        "Hier wurden keine bisherigen Profile gefunden. Exportiere sie dort und importiere dann die Datei."
            .into()
    }))
}

/// Takes over a profile or a backup exported from the old program.
pub fn from_export(file: &Path, pictures: &Path) -> Result<Report, String> {
    read(&Files::archive(file)?, pictures)
}

fn read(files: &Files, pictures: &Path) -> Result<Report, String> {
    const END: &str = ".sdProfile/manifest.json";
    // Profiles lie inside "<id>.sdProfile"; pages of old versions have the same ending deeper down.
    let mut roots: Vec<&str> = files
        .names()
        .into_iter()
        .filter(|n| n.ends_with(END) && n.matches(".sdProfile/").count() == 1)
        .map(|n| n.trim_end_matches("/manifest.json"))
        .collect();
    roots.sort();
    let mut out = Report::default();
    let mut ids: HashMap<String, u64> = HashMap::new();
    let mut targets = Vec::new();
    for root in roots {
        let Some(m) = files.json(&format!("{root}/manifest.json")) else {
            out.notes.insert("Mindestens ein Profil war nicht lesbar.");
            continue;
        };
        let inside = format!("{root}/Profiles/");
        let pages = files
            .names()
            .into_iter()
            .filter_map(|n| {
                let dir = n.strip_suffix("/manifest.json")?;
                let name = dir.strip_prefix(&inside)?.rsplit('/').next()?;
                Some((name.trim_end_matches(".sdProfile").to_string(), dir.to_string()))
            })
            .collect();
        let mut r = Reader { files, pages, pictures, out: &mut out, targets: Vec::new(), open: Vec::new() };
        let name = text(&m, &["Name"]);
        let mut p = Profile::new(if name.is_empty() { "Übernommen" } else { name });
        p.pages.clear();
        if m["Actions"].is_object() || m["Controllers"].is_array() {
            p.pages.push(r.page(root, false));
        }
        for id in m["Pages"]["Pages"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            match r.page_path(id) {
                Some(dir) => {
                    let page = r.page(&dir, false);
                    p.pages.push(page);
                }
                None => {
                    r.out.notes.insert("Mindestens eine Seite wurde nicht gefunden.");
                }
            }
        }
        targets.append(&mut r.targets);
        if p.pages.is_empty() {
            p.pages.push(Page::default());
        }
        let app = text(&m, &["AppIdentifier"]).trim_end_matches('/');
        if app.contains(['/', '\\']) && !out.profiles.iter().any(|q| q.app.as_deref() == Some(app)) {
            p.app = Some(app.into());
        }
        let old = root.rsplit('/').next().unwrap_or(root).trim_end_matches(".sdProfile");
        ids.insert(old.to_lowercase(), p.id);
        out.profiles.push(p);
    }
    if out.keys == 0 {
        return Err("Darin sind keine Tasten, die sich übernehmen lassen.".into());
    }
    for (key, old) in targets {
        let Some(new) = ids.get(&old.to_lowercase()) else {
            out.check.insert("Profil wechseln");
            continue;
        };
        let mut pages = out.profiles.iter_mut().flat_map(|p| &mut p.pages);
        if let Some(k) = pages.find_map(|p| p.find_mut(key)) {
            k.action = Action::Profile { target: *new };
        }
    }
    Ok(out)
}

impl Report {
    /// What happened, in lines for the person.
    pub fn lines(&self) -> Vec<String> {
        let mut l = Vec::new();
        let profiles = match self.profiles.len() {
            1 => "1 Profil".to_string(),
            n => format!("{n} Profile"),
        };
        let keys = if self.keys == 1 { "1 Taste".into() } else { format!("{} Tasten", self.keys) };
        l.push(format!("{profiles} mit {keys} übernommen. Cmd + Z macht es rückgängig."));
        if !self.unsupported.is_empty() {
            l.push("Diese Aktionen kann Flinkdeck nicht ausführen. Ihre Tasten behalten Titel und Bild:".into());
            for (name, n) in &self.unsupported {
                l.push(format!("   {name} ({n}×)"));
            }
        }
        if !self.check.is_empty() {
            let names: Vec<_> = self.check.iter().copied().collect();
            l.push(format!("Bitte kurz prüfen, hier ist die Zuordnung geschätzt: {}.", names.join(", ")));
        }
        l.extend(self.notes.iter().map(|n| n.to_string()));
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    const PAGE: &str = "0a1b2c3d-4e5f-4071-8293-a4b5c6d7e8f9";
    const FOLDER: &str = "11111111-2222-4333-8444-555555555555";
    const OTHER: &str = "AAAAAAAA-0000-4000-8000-000000000001";
    const MAIN: &str = "AAAAAAAA-0000-4000-8000-000000000000";

    fn act(uuid: &str, settings: Value) -> Value {
        json!({"UUID": format!("com.elgato.streamdeck.{uuid}"), "Name": uuid, "Settings": settings,
               "State": 0, "States": [{"Title": "T"}]})
    }
    fn keypad(actions: Value) -> Value {
        json!({"Controllers": [{"Type": "Keypad", "Actions": actions}]})
    }
    fn png() -> Vec<u8> {
        let mut v = std::io::Cursor::new(Vec::new());
        image::RgbImage::new(4, 4).write_to(&mut v, image::ImageFormat::Png).unwrap();
        v.into_inner()
    }

    /// An invented layout with one of everything.
    fn example(short: bool) -> Vec<(String, Vec<u8>)> {
        let name = |id: &str| if short { short_id(id).unwrap() } else { id.to_uppercase() };
        let hot = |qt: i64, native: i64, cmd: bool| {
            json!({"KeyCmd": cmd, "KeyShift": false, "KeyOption": false, "KeyCtrl": false,
                   "QTKeyCode": qt, "NativeCode": native})
        };
        let mut web = act("system.website", json!({"path": "https://example.org"}));
        web["States"] = json!([{"Title": "Web", "Image": "Images/a.png", "TitleAlignment": "top",
                                "TitleColor": "#ff8000", "FSize": "18"}]);
        let mut multi = act("multiactions.routine", json!({}));
        multi["Actions"] = json!([{"Actions": [
            act("system.website", json!({"path": "https://example.org"})),
            act("multiactions.delay", json!({"NumericValue": 700})),
            act("system.text", json!({"pastedText": "Hallo", "isSendingEnter": true})),
        ]}]);
        let mut plugin = act("x", json!({}));
        plugin["UUID"] = json!("org.example.lampen");
        plugin["Name"] = json!("Lampe");
        let main = format!("{MAIN}.sdProfile");
        let file = |p: String, v: Value| (p, v.to_string().into_bytes());
        vec![
            file(
                format!("{main}/manifest.json"),
                json!({"Name": "Arbeit", "AppIdentifier": "*", "Pages": {"Current": PAGE, "Pages": [PAGE]}}),
            ),
            file(
                format!("{main}/Profiles/{}/manifest.json", name(PAGE)),
                keypad(json!({
                    "0,0": web,
                    "1,0": act("system.hotkey", json!({"Hotkeys": [hot(90, 16, true), hot(0x1ffffff, 146, false)]})),
                    "2,0": act("system.open", json!({"path": "\"/Beispiel/Notiz.txt\""})),
                    "3,0": multi,
                    "4,0": plugin,
                    "7,3": act("profile.openchild", json!({"ProfileUUID": FOLDER})),
                    "5,0": act("profile.rotate", json!({"ProfileUUID": OTHER})),
                })),
            ),
            (format!("{main}/Profiles/{}/Images/a.png", name(PAGE)), png()),
            file(
                format!("{main}/Profiles/{}/manifest.json", name(FOLDER)),
                keypad(json!({
                    "0,0": act("profile.backtoparent", json!({})),
                    "1,0": act("page.next", json!({})),
                    "2,0": act("profile.openchild", json!({"ProfileUUID": FOLDER})),
                })),
            ),
            file(
                format!("{OTHER}.sdProfile/manifest.json"),
                json!({"Name": "Alt", "AppIdentifier": "/Beispiel/Musik.app",
                       "Actions": {"1,1": act("system.text", json!({"pastedText": "alt"}))}}),
            ),
        ]
    }

    fn temp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("flinkdeck-import-{}", new_id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn check(r: &Report) {
        assert_eq!(r.profiles.len(), 2);
        let p = &r.profiles[0];
        assert_eq!((p.name.as_str(), p.pages.len(), &p.app), ("Arbeit", 1, &None));
        let k = &p.pages[0].keys;
        let web = &k[&slot(0, 0)];
        assert_eq!(web.action, Action::Website { url: "https://example.org".into() });
        assert_eq!((web.look.title.as_str(), web.look.title_pos), ("Web", TitlePos::Top));
        assert_eq!((web.look.title_color, web.look.title_size), ([255, 128, 0], 25));
        let Icon::Image(pic) = &web.look.icon else { panic!() };
        assert!(Path::new(pic).exists());
        let Action::Hotkey { combo } = &k[&slot(1, 0)].action else { panic!() };
        assert_eq!(combo.label(), "Cmd + Z");
        assert_eq!(k[&slot(2, 0)].action, Action::Open { path: "/Beispiel/Notiz.txt".into() });
        let Action::Multi { steps } = &k[&slot(3, 0)].action else { panic!() };
        assert_eq!((steps.len(), steps[1].delay_ms), (2, 700));
        assert_eq!(k[&slot(4, 0)].action, Action::Nothing);
        assert_eq!(r.unsupported["Lampe"], 1);
        assert_eq!(k[&slot(5, 0)].action, Action::Profile { target: r.profiles[1].id });
        let Action::Folder { page } = &k[&slot(7, 3)].action else { panic!() };
        assert!(!page.keys.contains_key(&BACK_SLOT));
        assert_eq!(page.keys[&slot(1, 0)].action, Action::PageNext);
        assert_eq!(r.profiles[1].app.as_deref(), Some("/Beispiel/Musik.app"));
        assert_eq!(r.profiles[1].pages[0].keys.len(), 1);
    }

    #[test]
    fn takes_over_saved_layouts_with_both_kinds_of_page_names() {
        for short in [false, true] {
            let d = temp();
            let root = d.join("ProfilesV2");
            for (name, data) in example(short) {
                let f = root.join(name);
                std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                std::fs::write(f, data).unwrap();
            }
            check(&from_old_program(&[d.join("fehlt"), root], &d.join("Bilder")).unwrap());
            std::fs::remove_dir_all(d).unwrap();
        }
    }

    #[test]
    fn takes_over_an_exported_file() {
        let d = temp();
        let file = d.join("Beispiel.streamDeckProfile");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        for (name, data) in example(false) {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(&data).unwrap();
        }
        z.finish().unwrap();
        check(&from_export(&file, &d.join("Bilder")).unwrap());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn says_so_when_there_is_nothing() {
        let d = temp();
        assert!(from_old_program(&[d.join("fehlt")], &d).is_err());
        std::fs::write(d.join("x"), "kein Archiv").unwrap();
        assert!(from_export(&d.join("x"), &d).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_picture_path_cannot_leave_the_folder() {
        let d = temp();
        std::fs::write(d.join("geheim.png"), png()).unwrap();
        std::fs::create_dir_all(d.join("in")).unwrap();
        let f = Files::folder(&d.join("in")).unwrap();
        assert!(f.read("../geheim.png").is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}
