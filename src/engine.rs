//! Runs actions, independent of the window: keys on the device work even while it is hidden.

use crate::model::*;
use crate::render::Live;
use crate::system;
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Child;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug)]
pub enum Input {
    Down(u8),
    Up(u8),
    Turn(u8, i32),
    DialPress(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Off,
    Searching,
    /// Another deck program holds the device.
    Busy,
    Connected(String),
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Timer {
    pub end: Instant,
    pub total: u32,
    pub rang: bool,
}

pub struct Notice {
    pub text: String,
    pub error: bool,
    pub since: Instant,
}

pub struct Core {
    pub lib: Library,
    /// Page of the active profile, and the folders opened on it.
    pub page: usize,
    pub folders: Vec<u8>,
    pub second: HashSet<u64>,
    pub timers: HashMap<u64, Timer>,
    pub pressed: HashSet<u8>,
    pub asleep: bool,
    pub last_press: Instant,
    pub link: Link,
    pub notices: Vec<Notice>,
    /// Goes up with every visible change; the device redraws when it does.
    pub version: u64,
    unsaved: Option<Instant>,
    held: HashMap<u8, Combo>,
    sounds: HashMap<u64, Child>,
    back_to: Option<u64>,
    front: Option<String>,
}

impl Core {
    pub fn new(lib: Library) -> Core {
        Core {
            lib,
            page: 0,
            folders: Vec::new(),
            second: HashSet::new(),
            timers: HashMap::new(),
            pressed: HashSet::new(),
            asleep: false,
            last_press: Instant::now(),
            link: Link::Off,
            notices: Vec::new(),
            version: 1,
            unsaved: None,
            held: HashMap::new(),
            sounds: HashMap::new(),
            back_to: None,
            front: None,
        }
    }

    pub fn profile(&self) -> &Profile {
        let a = self.lib.active;
        self.lib.profiles.iter().find(|p| p.id == a).unwrap_or(&self.lib.profiles[0])
    }
    pub fn profile_mut(&mut self) -> &mut Profile {
        let a = self.lib.active;
        let i = self.lib.profiles.iter().position(|p| p.id == a).unwrap_or(0);
        &mut self.lib.profiles[i]
    }

    /// The page or folder that is showing.
    pub fn current(&self) -> &Page {
        let mut p = &self.profile().pages[self.page];
        for f in &self.folders {
            match p.keys.get(f).map(|k| &k.action) {
                Some(Action::Folder { page }) => p = page,
                _ => break,
            }
        }
        p
    }
    pub fn current_mut(&mut self) -> &mut Page {
        let (n, folders) = (self.page, self.folders.clone());
        let mut p = &mut self.profile_mut().pages[n];
        for f in folders {
            // Checked before by `fix_place`, so every folder on the way exists.
            match p.keys.get_mut(&f).map(|k| &mut k.action) {
                Some(Action::Folder { page }) => p = page,
                _ => unreachable!("folder path"),
            }
        }
        p
    }

    /// Keeps page and folder valid after anything was removed.
    pub fn fix_place(&mut self) {
        self.lib.sanitize();
        self.page = self.page.min(self.profile().pages.len() - 1);
        let mut p = &self.profile().pages[self.page];
        let mut ok = 0;
        for f in &self.folders {
            match p.keys.get(f).map(|k| &k.action) {
                Some(Action::Folder { page }) => p = page,
                _ => break,
            }
            ok += 1;
        }
        self.folders.truncate(ok);
    }

    pub fn changed(&mut self) {
        self.version += 1;
    }
    pub fn edited(&mut self) {
        self.version += 1;
        self.unsaved.get_or_insert_with(Instant::now);
    }
    pub fn say(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.notices.retain(|n| n.text != text);
        self.notices.push(Notice { text, error, since: Instant::now() });
        if self.notices.len() > 3 {
            self.notices.remove(0);
        }
    }

    pub fn show_profile(&mut self, id: u64) {
        if self.lib.active != id && self.lib.profiles.iter().any(|p| p.id == id) {
            self.lib.active = id;
            self.page = 0;
            self.folders.clear();
            self.edited();
        }
    }
    pub fn show_page(&mut self, n: usize) {
        if n < self.profile().pages.len() {
            self.page = n;
            self.folders.clear();
            self.changed();
        }
    }
    fn turn_page(&mut self, by: i32) {
        let n = self.profile().pages.len() as i32;
        self.show_page((self.page as i32 + by).rem_euclid(n) as usize);
    }
    pub fn set_brightness(&mut self, v: i32) {
        self.lib.settings.brightness = v.clamp(5, 100) as u8;
        self.edited();
    }

    pub fn live(&self, slot: u8, key: &Key) -> Live {
        Live {
            second: self.second.contains(&key.id),
            timer: self.timers.get(&key.id).map(|t| {
                let left = t.end.saturating_duration_since(Instant::now());
                ((left.as_millis() as u64).div_ceil(1000) as u32, t.total)
            }),
            pressed: self.pressed.contains(&slot),
        }
    }
}

pub struct Engine {
    core: Mutex<Core>,
    wake: Condvar,
    send: Mutex<Sender<Input>>,
    pub ctx: OnceLock<egui::Context>,
    dir: PathBuf,
    /// Off for check pictures, which must not change what the person saved.
    saves: bool,
}

impl Engine {
    pub fn start(lib: Library, dir: PathBuf, saves: bool) -> Arc<Engine> {
        let (tx, rx) = channel();
        let e = Arc::new(Engine {
            core: Mutex::new(Core::new(lib)),
            wake: Condvar::new(),
            send: Mutex::new(tx),
            ctx: OnceLock::new(),
            dir,
            saves,
        });
        let a = e.clone();
        std::thread::spawn(move || a.work(rx));
        let b = e.clone();
        std::thread::spawn(move || b.tick());
        e
    }

    pub fn core(&self) -> MutexGuard<'_, Core> {
        // A panic elsewhere must not take the keys down with it.
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }
    pub fn input(&self, i: Input) {
        let _ = self.send.lock().unwrap().send(i);
    }
    /// Tells the device, the clock and the window that something changed.
    pub fn notify(&self) {
        self.wake.notify_all();
        self.repaint();
    }
    /// Tells only the background threads; for changes the window itself made.
    pub fn wake_threads(&self) {
        self.wake.notify_all();
    }
    pub fn repaint(&self) {
        if let Some(c) = self.ctx.get() {
            c.request_repaint();
        }
    }
    /// Waits until the version differs from `seen`, or the time is up.
    pub fn wait_change(&self, seen: u64, time: Duration) -> MutexGuard<'_, Core> {
        let g = self.core();
        self.wake
            .wait_timeout_while(g, time, |c| c.version == seen)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    pub fn save_now(&self) {
        if !self.saves {
            return;
        }
        let mut core = self.core();
        if core.unsaved.take().is_none() {
            return;
        }
        let lib = core.lib.clone();
        drop(core);
        if let Err(e) = save(&self.dir, &lib) {
            let mut core = self.core();
            core.say(format!("Speichern ging nicht: {e}"), true);
            core.unsaved = Some(Instant::now() + Duration::from_secs(5));
        }
    }

    /// Saving, timers, sleep, and switching profiles with the program in front.
    fn tick(self: Arc<Self>) {
        loop {
            let core = self.core();
            let now = Instant::now();
            let mut wait = Duration::from_secs(3600);
            if let Some(t) = core.unsaved {
                wait = wait.min((t + Duration::from_millis(500)).saturating_duration_since(now));
            }
            if let Some(t) = core.timers.values().map(|t| t.end.saturating_duration_since(now)).min() {
                // Wake when the shown second changes.
                let part = Duration::from_millis(t.as_millis() as u64 % 1000 + 2);
                wait = wait.min(if t.is_zero() { Duration::from_millis(500) } else { part });
            }
            if core.lib.profiles.iter().any(|p| p.app.is_some()) {
                wait = wait.min(Duration::from_millis(400));
            }
            let sleep_after = core.lib.settings.sleep_after;
            if sleep_after > 0 && !core.asleep {
                let at = core.last_press + Duration::from_secs(sleep_after as u64 * 60);
                wait = wait.min(at.saturating_duration_since(now) + Duration::from_millis(5));
            }
            let (mut core, _) =
                self.wake.wait_timeout(core, wait).unwrap_or_else(|e| e.into_inner());

            let now = Instant::now();
            let mut show = false;
            let mut ring = false;
            if !core.timers.is_empty() {
                for t in core.timers.values_mut() {
                    if !t.rang && t.end <= now {
                        t.rang = true;
                        ring = true;
                    }
                }
                core.timers.retain(|_, t| now < t.end + Duration::from_secs(4));
                show = true;
            }
            if sleep_after > 0
                && !core.asleep
                && core.last_press.elapsed() >= Duration::from_secs(sleep_after as u64 * 60)
            {
                core.asleep = true;
                show = true;
            }
            if core.lib.profiles.iter().any(|p| p.app.is_some()) {
                drop(core);
                let front = system::front_app();
                core = self.core();
                show |= follow_front(&mut core, front);
            }
            let save = core.unsaved.is_some_and(|t| now >= t + Duration::from_millis(500));
            if show {
                core.version += 1;
            }
            drop(core);
            if ring {
                system::timer_sound();
            }
            if show {
                self.repaint();
            }
            if save {
                self.save_now();
            }
        }
    }

    fn work(self: Arc<Self>, rx: Receiver<Input>) {
        for i in rx {
            self.handle(i);
        }
    }

    pub fn handle(self: &Arc<Self>, input: Input) {
        let mut core = self.core();
        // Letting go must not wake the keys, or the sleep key would undo itself.
        let woke = !matches!(input, Input::Up(_)) && std::mem::replace(&mut core.asleep, false);
        core.last_press = Instant::now();
        match input {
            Input::Turn(..) | Input::DialPress(_) if woke => {
                core.changed();
                drop(core);
            }
            Input::Down(slot) => {
                core.pressed.insert(slot);
                core.changed();
                if woke {
                    // The first press only wakes the keys up.
                } else if slot == BACK_SLOT && !core.folders.is_empty() {
                    core.folders.pop();
                } else if let Some(key) = core.current().keys.get(&slot).cloned() {
                    drop(core);
                    self.press(slot, &key);
                }
            }
            Input::Up(slot) => {
                core.pressed.remove(&slot);
                core.changed();
                let held = core.held.remove(&slot);
                drop(core);
                if let Some(c) = held {
                    let _ = system::press(&c, false);
                }
            }
            Input::Turn(n, by) => {
                let dial = core.current().dials.get(&n).cloned();
                drop(core);
                let Some(dial) = dial else { return };
                for _ in 0..by.unsigned_abs().min(10) {
                    let up = by > 0;
                    let done = match &dial {
                        Dial::Volume => {
                            system::media(if up { MediaOp::VolumeUp } else { MediaOp::VolumeDown })
                        }
                        Dial::Brightness => {
                            let mut c = self.core();
                            let v = c.lib.settings.brightness as i32 + if up { 5 } else { -5 };
                            c.set_brightness(v);
                            Ok(())
                        }
                        Dial::Pages => {
                            self.core().turn_page(if up { 1 } else { -1 });
                            Ok(())
                        }
                        Dial::Hotkeys { left, right, .. } => tap(if up { right } else { left }),
                    };
                    if self.report(done) {
                        break;
                    }
                }
            }
            Input::DialPress(n) => {
                let dial = core.current().dials.get(&n).cloned();
                drop(core);
                let done = match dial {
                    Some(Dial::Volume) => system::media(MediaOp::Mute),
                    Some(Dial::Brightness) => {
                        self.core().set_brightness(70);
                        Ok(())
                    }
                    Some(Dial::Pages) => {
                        self.core().show_page(0);
                        Ok(())
                    }
                    Some(Dial::Hotkeys { press, .. }) => tap(&press),
                    None => Ok(()),
                };
                self.report(done);
            }
        }
        self.notify();
    }

    /// Shows an error to the person; true if there was one.
    fn report(&self, r: system::Res) -> bool {
        match r {
            Ok(()) => false,
            Err(e) => {
                self.core().say(e, true);
                self.notify();
                true
            }
        }
    }

    fn press(self: &Arc<Self>, slot: u8, key: &Key) {
        let id = key.id;
        match &key.action {
            Action::Folder { .. } => {
                let mut c = self.core();
                c.folders.push(slot);
                c.changed();
            }
            // Held down for as long as the key is, for push-to-talk.
            Action::Hotkey { combo } => {
                if !self.report(system::press(combo, true)) {
                    self.core().held.insert(slot, combo.clone());
                }
            }
            Action::HotkeySwitch { a, b } => {
                let second = self.core().second.contains(&id);
                if !self.report(tap(if second { b } else { a })) {
                    self.flip(id);
                }
            }
            Action::Timer { seconds } => {
                let mut c = self.core();
                if c.timers.remove(&id).is_none() && *seconds > 0 {
                    let end = Instant::now() + Duration::from_secs(*seconds as u64);
                    c.timers.insert(id, Timer { end, total: *seconds, rang: false });
                }
                c.changed();
            }
            Action::Multi { steps } => self.run_steps(steps.clone()),
            Action::MultiSwitch { a, b } => {
                let second = self.core().second.contains(&id);
                self.flip(id);
                self.run_steps(if second { b.clone() } else { a.clone() });
            }
            Action::Random { steps } if !steps.is_empty() => {
                let n = (new_id() / 7) as usize % steps.len();
                self.run_steps(vec![Step { delay_ms: 0, ..steps[n].clone() }]);
            }
            // Quick changes of view happen right here; anything that may wait gets its own thread.
            a @ (Action::PageNext | Action::PagePrev | Action::PageGo { .. } | Action::Profile { .. }
            | Action::Brightness { .. } | Action::Sleep | Action::Media { .. }) => {
                let done = self.simple(id, a);
                self.report(done);
            }
            a => {
                let (me, a) = (self.clone(), a.clone());
                std::thread::spawn(move || {
                    let done = me.simple(id, &a);
                    me.report(done);
                });
            }
        }
    }

    fn flip(&self, id: u64) {
        let mut c = self.core();
        if !c.second.remove(&id) {
            c.second.insert(id);
        }
        c.changed();
    }

    fn run_steps(self: &Arc<Self>, steps: Vec<Step>) {
        let me = self.clone();
        std::thread::spawn(move || {
            for s in steps {
                std::thread::sleep(Duration::from_millis(s.delay_ms as u64));
                let done = me.simple(0, &s.action);
                me.notify();
                if me.report(done) {
                    break;
                }
            }
        });
    }

    /// Everything that is a single step.
    fn simple(&self, id: u64, action: &Action) -> system::Res {
        match action {
            Action::Open { path } if path.is_empty() => {
                return Err("Für diese Taste fehlt noch, was sich öffnen soll.".into())
            }
            Action::Open { path } => return system::open(path),
            Action::CloseApp { path } => return system::close_app(path),
            Action::Website { url } => return system::open_website(url),
            Action::Hotkey { combo } => return tap(combo),
            Action::Text { text, enter } => return system::type_text(text, *enter),
            Action::Command { cmd } => return system::run_command(cmd),
            Action::Media { op } => return system::media(*op),
            Action::Sound { path, volume } => {
                // A second press stops the sound.
                let mut c = self.core();
                let playing = c.sounds.remove(&id).is_some_and(|mut s| {
                    let runs = matches!(s.try_wait(), Ok(None));
                    let _ = s.kill();
                    let _ = s.wait();
                    runs
                });
                if !playing {
                    let child = system::play_sound(path, *volume)?;
                    if let Some(mut old) = c.sounds.insert(id, child) {
                        let _ = old.wait();
                    }
                }
            }
            Action::PageNext => self.core().turn_page(1),
            Action::PagePrev => self.core().turn_page(-1),
            Action::PageGo { page } => self.core().show_page(page.saturating_sub(1) as usize),
            Action::Profile { target } => {
                let mut c = self.core();
                if !c.lib.profiles.iter().any(|p| p.id == *target) {
                    return Err("Wähle für diese Taste zuerst ein Profil.".into());
                }
                c.show_profile(*target);
            }
            Action::Brightness { op } => {
                let mut c = self.core();
                let now = c.lib.settings.brightness as i32;
                c.set_brightness(match op {
                    BrightOp::Up => now + 10,
                    BrightOp::Down => now - 10,
                    BrightOp::Set(v) => *v as i32,
                });
            }
            Action::Sleep => {
                let mut c = self.core();
                c.asleep = true;
                c.changed();
            }
            _ => {}
        }
        Ok(())
    }
}

fn tap(c: &Combo) -> system::Res {
    system::press(c, true)?;
    system::press(c, false)
}

/// Switches to the profile linked to the program in front, and back when it leaves.
fn follow_front(core: &mut Core, front: Option<String>) -> bool {
    let Some(front) = front else { return false };
    if core.front.as_ref() == Some(&front) {
        return false;
    }
    core.front = Some(front.clone());
    let linked = core.lib.profiles.iter().find(|p| p.app.as_ref() == Some(&front)).map(|p| p.id);
    let before = core.lib.active;
    match linked {
        Some(id) if id != before => {
            core.back_to.get_or_insert(before);
            core.show_profile(id);
        }
        Some(_) => {}
        None => {
            if let Some(id) = core.back_to.take() {
                core.show_profile(id);
            }
        }
    }
    core.lib.active != before
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(lib: Library) -> Arc<Engine> {
        Engine::start(lib, std::env::temp_dir(), false)
    }
    fn tap_key(e: &Arc<Engine>, s: u8) {
        e.handle(Input::Down(s));
        e.handle(Input::Up(s));
    }
    fn wait(mut ok: impl FnMut() -> bool) -> bool {
        (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            ok()
        })
    }
    fn with(keys: Vec<(u8, Action)>) -> Arc<Engine> {
        let mut lib = Library::starter();
        let p = &mut lib.profiles[0];
        p.pages = vec![Page::default(), Page::default(), Page::default()];
        for (s, a) in keys {
            p.pages[0].keys.insert(s, Key::new(a));
        }
        engine(lib)
    }

    #[test]
    fn folder_opens_and_back_key_leaves() {
        let e = engine(Library::starter());
        tap_key(&e, slot(4, 2));
        assert_eq!(e.core().folders, vec![slot(4, 2)]);
        assert_eq!(e.core().current().keys.len(), 3);
        tap_key(&e, BACK_SLOT);
        assert!(e.core().folders.is_empty());
    }

    #[test]
    fn pages_wrap_around() {
        let e = with(vec![(1, Action::PagePrev)]);
        tap_key(&e, 1);
        assert_eq!(e.core().page, 2);
        e.core().turn_page(1);
        assert_eq!(e.core().page, 0);
    }

    #[test]
    fn timer_starts_and_stops() {
        let e = with(vec![(1, Action::Timer { seconds: 60 })]);
        tap_key(&e, 1);
        let c = e.core();
        let left = c.live(1, &c.current().keys[&1]).timer.unwrap().0;
        assert!((59..=60).contains(&left));
        drop(c);
        tap_key(&e, 1);
        assert!(e.core().timers.is_empty());
    }

    #[test]
    fn sleeping_keys_only_wake_on_the_first_press() {
        let e = with(vec![(1, Action::Sleep), (2, Action::PageNext)]);
        tap_key(&e, 1);
        assert!(e.core().asleep);
        tap_key(&e, 2);
        assert!(!e.core().asleep);
        assert_eq!(e.core().page, 0);
        tap_key(&e, 2);
        assert_eq!(e.core().page, 1);
    }

    #[cfg(unix)]
    #[test]
    fn multi_action_runs_its_steps_in_order() {
        let f = std::env::temp_dir().join(format!("flinkdeck-{}", new_id()));
        let cmd = |t: &str| Step {
            action: Action::Command { cmd: format!("printf {t} >> '{}'", f.display()) },
            delay_ms: 5,
        };
        let e = with(vec![(1, Action::Multi { steps: vec![cmd("a"), cmd("b"), cmd("c")] })]);
        tap_key(&e, 1);
        assert!(wait(|| std::fs::read_to_string(&f).is_ok_and(|t| t == "abc")));
        std::fs::remove_file(f).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn failing_command_tells_the_person() {
        let e = with(vec![(1, Action::Command { cmd: "exit 3".into() })]);
        tap_key(&e, 1);
        assert!(wait(|| e.core().notices.iter().any(|n| n.error)));
    }

    #[test]
    fn linked_program_switches_there_and_back() {
        let mut lib = Library::starter();
        let mut p = Profile::new("Musik");
        p.app = Some("/Musik.app".into());
        let (home, music) = (lib.active, p.id);
        lib.profiles.push(p);
        let mut c = Core::new(lib);
        assert!(follow_front(&mut c, Some("/Musik.app".into())));
        assert_eq!(c.lib.active, music);
        assert!(!follow_front(&mut c, None));
        assert!(follow_front(&mut c, Some("/Andere.app".into())));
        assert_eq!(c.lib.active, home);
    }

    #[test]
    fn changes_are_saved_without_being_asked() {
        let dir = std::env::temp_dir().join(format!("flinkdeck-test-{}", new_id()));
        let e = Engine::start(Library::starter(), dir.clone(), true);
        e.core().profile_mut().name = "Geändert".into();
        e.core().edited();
        e.notify();
        assert!(wait(|| dir.join("deck.json").exists()));
        assert_eq!(load(&dir).0.profiles[0].name, "Geändert");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reacts_within_a_millisecond() {
        let e = with(vec![(1, Action::PageNext)]);
        let t = Instant::now();
        for _ in 0..1000 {
            tap_key(&e, 1);
        }
        let each = t.elapsed() / 1000;
        eprintln!("ein Tastendruck: {each:?}");
        assert!(each < Duration::from_millis(1));
    }
}
