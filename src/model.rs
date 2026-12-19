//! Everything that is saved: profiles, pages, folders, keys, dials and settings.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub type Rgb = [u8; 3];

/// Keys are stored by row and column, so a layout survives a change of device size.
pub const fn slot(col: u8, row: u8) -> u8 {
    row * 16 + col
}

/// Inside a folder the first key always leads back.
pub const BACK_SLOT: u8 = slot(0, 0);

static LAST_ID: AtomicU64 = AtomicU64::new(0);

pub fn new_id() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(1);
    // Strictly increasing, even when called twice within one microsecond.
    let mut prev = LAST_ID.load(Ordering::Relaxed);
    loop {
        let id = now.max(prev + 1);
        match LAST_ID.compare_exchange(prev, id, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return id,
            Err(p) => prev = p,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Model {
    Keys6,
    Keys8,
    Keys8Dials4,
    Keys15,
    Keys32,
}

impl Model {
    pub const ALL: [Model; 5] =
        [Model::Keys6, Model::Keys8, Model::Keys8Dials4, Model::Keys15, Model::Keys32];

    pub fn grid(self) -> (u8, u8) {
        match self {
            Model::Keys6 => (3, 2),
            Model::Keys15 => (5, 3),
            Model::Keys32 => (8, 4),
            Model::Keys8 | Model::Keys8Dials4 => (4, 2),
        }
    }
    pub fn dials(self) -> u8 {
        if self == Model::Keys8Dials4 { 4 } else { 0 }
    }
    pub fn label(self) -> &'static str {
        match self {
            Model::Keys6 => "6 Tasten",
            Model::Keys15 => "15 Tasten",
            Model::Keys32 => "32 Tasten",
            Model::Keys8 => "8 Tasten",
            Model::Keys8Dials4 => "8 Tasten, 4 Regler",
        }
    }
    /// The slots of the grid in reading order.
    pub fn slots(self) -> impl Iterator<Item = u8> {
        let (cols, rows) = self.grid();
        (0..rows).flat_map(move |r| (0..cols).map(move |c| slot(c, r)))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Combo {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
    /// Name from `keys::KEYS`; empty while nothing is recorded.
    pub key: String,
}

impl Combo {
    pub fn label(&self) -> String {
        if self.key.is_empty() {
            return String::new();
        }
        let mut s = String::new();
        for (on, name) in
            [(self.ctrl, "Ctrl"), (self.alt, "Option"), (self.shift, "Shift"), (self.cmd, "Cmd")]
        {
            if on {
                s.push_str(name);
                s.push_str(" + ");
            }
        }
        s + &self.key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MediaOp {
    PlayPause,
    Next,
    Previous,
    VolumeUp,
    VolumeDown,
    Mute,
}

impl MediaOp {
    pub const ALL: [(MediaOp, &'static str); 6] = [
        (MediaOp::PlayPause, "Wiedergabe / Pause"),
        (MediaOp::Next, "Nächster Titel"),
        (MediaOp::Previous, "Vorheriger Titel"),
        (MediaOp::VolumeUp, "Lauter"),
        (MediaOp::VolumeDown, "Leiser"),
        (MediaOp::Mute, "Stumm"),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrightOp {
    Up,
    Down,
    Set(u8),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Step {
    pub action: Action,
    /// Pause before this step.
    pub delay_ms: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    Nothing,
    Open { path: String },
    CloseApp { path: String },
    Website { url: String },
    Hotkey { combo: Combo },
    HotkeySwitch { a: Combo, b: Combo },
    Text { text: String, enter: bool },
    Command { cmd: String },
    Media { op: MediaOp },
    Sound { path: String, volume: u8 },
    Timer { seconds: u32 },
    Multi { steps: Vec<Step> },
    MultiSwitch { a: Vec<Step>, b: Vec<Step> },
    Random { steps: Vec<Step> },
    Folder { page: Box<Page> },
    Profile { target: u64 },
    PageNext,
    PagePrev,
    PageGo { page: u8 },
    Brightness { op: BrightOp },
    Sleep,
}

impl Action {
    pub fn name(&self) -> &'static str {
        match self {
            Action::Nothing => "Nur Anzeige",
            Action::Open { .. } => "Öffnen",
            Action::CloseApp { .. } => "Programm beenden",
            Action::Website { .. } => "Website",
            Action::Hotkey { .. } => "Tastenkürzel",
            Action::HotkeySwitch { .. } => "Kürzel-Wechsel",
            Action::Text { .. } => "Text schreiben",
            Action::Command { .. } => "Befehl ausführen",
            Action::Media { .. } => "Mediensteuerung",
            Action::Sound { .. } => "Klang abspielen",
            Action::Timer { .. } => "Timer",
            Action::Multi { .. } => "Mehrfachaktion",
            Action::MultiSwitch { .. } => "Mehrfach-Wechsel",
            Action::Random { .. } => "Zufallsaktion",
            Action::Folder { .. } => "Ordner",
            Action::Profile { .. } => "Profil wechseln",
            Action::PageNext => "Nächste Seite",
            Action::PagePrev => "Vorherige Seite",
            Action::PageGo { .. } => "Zu Seite",
            Action::Brightness { .. } => "Helligkeit",
            Action::Sleep => "Ruhezustand",
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            Action::Nothing => "tag",
            Action::Open { .. } => "window",
            Action::CloseApp { .. } => "power",
            Action::Website { .. } => "globe",
            Action::Hotkey { .. } => "keyboard",
            Action::HotkeySwitch { .. } => "swap",
            Action::Text { .. } => "text",
            Action::Command { .. } => "terminal",
            Action::Media { op } => match op {
                MediaOp::PlayPause => "play",
                MediaOp::Next => "next",
                MediaOp::Previous => "previous",
                MediaOp::VolumeUp => "volume-up",
                MediaOp::VolumeDown => "volume-down",
                MediaOp::Mute => "mute",
            },
            Action::Sound { .. } => "note",
            Action::Timer { .. } => "timer",
            Action::Multi { .. } => "layers",
            Action::MultiSwitch { .. } => "toggle",
            Action::Random { .. } => "dice",
            Action::Folder { .. } => "folder",
            Action::Profile { .. } => "cards",
            Action::PageNext => "page-next",
            Action::PagePrev => "page-previous",
            Action::PageGo { .. } => "page",
            Action::Brightness { .. } => "sun",
            Action::Sleep => "moon",
        }
    }
    pub fn has_two_states(&self) -> bool {
        matches!(self, Action::HotkeySwitch { .. } | Action::MultiSwitch { .. })
    }
    fn steps(&self) -> Vec<&Step> {
        match self {
            Action::Multi { steps } | Action::Random { steps } => steps.iter().collect(),
            Action::MultiSwitch { a, b } => a.iter().chain(b).collect(),
            _ => Vec::new(),
        }
    }
    fn count_commands(&self) -> usize {
        let own = matches!(self, Action::Command { .. }) as usize;
        let steps: usize = self.steps().iter().map(|s| s.action.count_commands()).sum();
        let inner = match self {
            Action::Folder { page } => page.count_commands(),
            _ => 0,
        };
        own + steps + inner
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Icon {
    /// Follows the action, and shows a program's own icon for "Öffnen".
    Auto,
    None,
    Builtin(String),
    Image(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TitlePos {
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub title: String,
    pub show_title: bool,
    pub title_pos: TitlePos,
    /// Percent of the key's height.
    pub title_size: u8,
    pub title_color: Rgb,
    pub icon: Icon,
    pub icon_color: Rgb,
    pub back: Rgb,
}

impl Default for Look {
    fn default() -> Self {
        Look {
            title: String::new(),
            show_title: true,
            title_pos: TitlePos::Bottom,
            title_size: 16,
            title_color: [245, 247, 246],
            icon: Icon::Auto,
            icon_color: [245, 247, 246],
            back: [46, 56, 60],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Key {
    pub id: u64,
    pub action: Action,
    #[serde(default)]
    pub look: Look,
}

impl Key {
    pub fn new(action: Action) -> Key {
        Key { id: new_id(), action, look: Look::default() }
    }
    /// Gives this key and everything inside its folder new ids, for copies.
    pub fn renew_ids(&mut self) {
        self.id = new_id();
        if let Action::Folder { page } = &mut self.action {
            page.renew_ids();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dial {
    Volume,
    Brightness,
    Pages,
    Hotkeys { left: Combo, right: Combo, press: Combo },
}

impl Dial {
    pub fn name(&self) -> &'static str {
        match self {
            Dial::Volume => "Lautstärke",
            Dial::Brightness => "Helligkeit",
            Dial::Pages => "Seiten",
            Dial::Hotkeys { .. } => "Kürzel",
        }
    }
    pub fn icon(&self) -> &'static str {
        match self {
            Dial::Volume => "volume-up",
            Dial::Brightness => "sun",
            Dial::Pages => "page",
            Dial::Hotkeys { .. } => "keyboard",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Page {
    pub keys: BTreeMap<u8, Key>,
    #[serde(default)]
    pub dials: BTreeMap<u8, Dial>,
}

impl Page {
    pub fn renew_ids(&mut self) {
        self.keys.values_mut().for_each(Key::renew_ids);
    }
    pub fn count_commands(&self) -> usize {
        self.keys.values().map(|k| k.action.count_commands()).sum()
    }
    pub fn find_mut(&mut self, id: u64) -> Option<&mut Key> {
        for k in self.keys.values_mut() {
            if k.id == id {
                return Some(k);
            }
            if let Action::Folder { page } = &mut k.action {
                if let Some(found) = page.find_mut(id) {
                    return Some(found);
                }
            }
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    pub pages: Vec<Page>,
    /// Path of the program that switches to this profile when it comes to the front.
    #[serde(default)]
    pub app: Option<String>,
}

impl Profile {
    pub fn new(name: &str) -> Profile {
        Profile { id: new_id(), name: name.into(), pages: vec![Page::default()], app: None }
    }
    pub fn copy(&self, name: String) -> Profile {
        let mut p = self.clone();
        p.id = new_id();
        p.name = name;
        p.app = None;
        p.pages.iter_mut().for_each(Page::renew_ids);
        p
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub model: Model,
    pub brightness: u8,
    /// Minutes without a key press until the keys go dark; 0 = never.
    pub sleep_after: u32,
    pub dark: bool,
    pub keep_running: bool,
    pub autostart: bool,
    pub use_device: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            model: Model::Keys32,
            brightness: 70,
            sleep_after: 0,
            dark: true,
            keep_running: true,
            autostart: false,
            use_device: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub profiles: Vec<Profile>,
    pub active: u64,
    #[serde(default)]
    pub settings: Settings,
}

impl Library {
    /// Repairs what a hand-edited or old file could contain.
    pub fn sanitize(&mut self) {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::new("Standard"));
        }
        for p in &mut self.profiles {
            if p.pages.is_empty() {
                p.pages.push(Page::default());
            }
        }
        if !self.profiles.iter().any(|p| p.id == self.active) {
            self.active = self.profiles[0].id;
        }
        self.settings.brightness = self.settings.brightness.min(100);
    }

    /// What a first start shows: a few useful keys to try and change.
    pub fn starter() -> Library {
        const SLATE: Rgb = [46, 56, 60];
        const PINE: Rgb = [16, 98, 82];
        const BRICK: Rgb = [178, 64, 36];
        const PLUM: Rgb = [104, 58, 122];
        const SEA: Rgb = [24, 88, 138];
        const OCHRE: Rgb = [150, 108, 28];
        let key = |title: &str, back: Rgb, action: Action| {
            let mut k = Key::new(action);
            k.look.title = title.into();
            k.look.back = back;
            k
        };
        let cmd = |key: &str| Combo { cmd: true, key: key.into(), ..Default::default() };
        let app = |p: &str| Action::Open { path: p.into() };

        let mut tools = Page::default();
        let mut downloads =
            key("Downloads", SEA, app(&home().join("Downloads").display().to_string()));
        downloads.look.icon = Icon::Builtin("folder".into());
        for (col, k) in [
            (1, key("Aktivität", SLATE, app("/System/Applications/Utilities/Activity Monitor.app"))),
            (2, key("Terminal", SLATE, app("/System/Applications/Utilities/Terminal.app"))),
            (3, downloads),
        ] {
            tools.keys.insert(slot(col, 0), k);
        }

        let mut page = Page::default();
        for (col, row, k) in [
            (0, 0, key("Dateien", SLATE, app("/System/Library/CoreServices/Finder.app"))),
            (1, 0, key("Notizen", SLATE, app("/System/Applications/Notes.app"))),
            (2, 0, key("Kalender", SLATE, app("/System/Applications/Calendar.app"))),
            (3, 0, key("Rechner", SLATE, app("/System/Applications/Calculator.app"))),
            (4, 0, key("Wetter", SEA, Action::Website { url: "https://www.dwd.de".into() })),
            (0, 1, key("Kopieren", PINE, Action::Hotkey { combo: cmd("C") })),
            (1, 1, key("Einfügen", PINE, Action::Hotkey { combo: cmd("V") })),
            (2, 1, key("Zurück", PINE, Action::Hotkey { combo: cmd("Z") })),
            (3, 1, key("Gruß", PLUM, Action::Text { text: "Viele Grüße".into(), enter: false })),
            (4, 1, key("5 Minuten", OCHRE, Action::Timer { seconds: 300 })),
            (0, 2, key("Davor", BRICK, Action::Media { op: MediaOp::Previous })),
            (1, 2, key("Play", BRICK, Action::Media { op: MediaOp::PlayPause })),
            (2, 2, key("Danach", BRICK, Action::Media { op: MediaOp::Next })),
            (3, 2, key("Stumm", BRICK, Action::Media { op: MediaOp::Mute })),
            (4, 2, key("Werkzeuge", SEA, Action::Folder { page: Box::new(tools) })),
        ] {
            page.keys.insert(slot(col, row), k);
        }
        for (i, d) in [Dial::Volume, Dial::Brightness, Dial::Pages].into_iter().enumerate() {
            page.dials.insert(i as u8, d);
        }
        let mut p = Profile::new("Standard");
        p.pages = vec![page];
        Library { active: p.id, profiles: vec![p], settings: Settings::default() }
    }
}

// ---------------------------------------------------------------- files

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

pub fn default_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support/Flinkdeck")
    } else if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home).join("Flinkdeck")
    } else {
        home().join(".config/flinkdeck")
    }
}

/// Loads the library. An unreadable file is kept aside, never overwritten.
pub fn load(dir: &Path) -> (Library, Option<String>) {
    let file = dir.join("deck.json");
    let aside = || {
        let _ = std::fs::rename(&file, dir.join(format!("deck-alt-{}.json", new_id())));
    };
    let text = match std::fs::read(&file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Library::starter(), None),
        Err(e) => {
            aside();
            return (Library::starter(), Some(format!("Deine Tasten konnten nicht gelesen werden: {e}")));
        }
    };
    match serde_json::from_slice::<Library>(&text) {
        Ok(mut lib) => {
            lib.sanitize();
            (lib, None)
        }
        Err(_) => {
            aside();
            (
                Library::starter(),
                Some("Die gespeicherten Tasten waren beschädigt. Eine Kopie liegt im Datenordner.".into()),
            )
        }
    }
}

/// Writes next to the file first, so a crash never leaves half a file.
pub fn save(dir: &Path, lib: &Library) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("deck.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(lib)?)?;
    std::fs::rename(tmp, dir.join("deck.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp() -> PathBuf {
        std::env::temp_dir().join(format!("flinkdeck-test-{}", new_id()))
    }

    #[test]
    fn saves_and_loads_the_same_library() {
        let dir = temp();
        let lib = Library::starter();
        save(&dir, &lib).unwrap();
        let (back, warn) = load(&dir);
        assert!(warn.is_none());
        assert_eq!(lib, back);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn keeps_a_damaged_file() {
        let dir = temp();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("deck.json"), "{kaputt").unwrap();
        let (_, warn) = load(&dir);
        assert!(warn.is_some());
        let kept = std::fs::read_dir(&dir).unwrap().flatten().next().unwrap();
        assert_eq!(std::fs::read_to_string(kept.path()).unwrap(), "{kaputt");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn copies_get_new_ids_everywhere() {
        let lib = Library::starter();
        let copy = lib.profiles[0].copy("Kopie".into());
        let inner = |p: &Profile| match &p.pages[0].keys[&slot(4, 2)].action {
            Action::Folder { page } => page.keys.values().next().unwrap().id,
            _ => panic!(),
        };
        assert_ne!(lib.profiles[0].id, copy.id);
        assert_ne!(inner(&lib.profiles[0]), inner(&copy));
    }
}
