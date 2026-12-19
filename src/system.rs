//! Talks to the operating system: key strokes, media keys, programs.

use crate::model::{Combo, MediaOp};
use std::path::Path;
use std::process::{Child, Command, Stdio};

pub type Res = Result<(), String>;

fn quiet(cmd: &mut Command) -> &mut Command {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

/// Opens a program, file, folder or address with whatever the system uses for it.
pub fn open(target: &str) -> Res {
    let status = if cfg!(target_os = "macos") {
        quiet(Command::new("/usr/bin/open").arg(target)).status()
    } else if cfg!(windows) {
        quiet(Command::new("explorer").arg(target)).status().map(|_| Default::default())
    } else {
        quiet(Command::new("xdg-open").arg(target)).status()
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        _ => Err(format!("„{}“ konnte nicht geöffnet werden.", short(target))),
    }
}

pub fn open_website(url: &str) -> Res {
    let url = url.trim();
    if url.is_empty() {
        return Err("Für diese Taste fehlt noch die Adresse.".into());
    }
    if url.contains("://") || url.starts_with("mailto:") {
        open(url)
    } else {
        open(&format!("https://{url}"))
    }
}

pub fn short(path: &str) -> String {
    if path.contains("://") {
        return path.into();
    }
    let p = Path::new(path);
    let name = if p.extension().is_some_and(|e| e == "app") { p.file_stem() } else { p.file_name() };
    name.map_or_else(|| path.into(), |n| n.to_string_lossy().into_owned())
}

pub fn run_command(cmd: &str) -> Res {
    if cmd.trim().is_empty() {
        return Err("Für diese Taste fehlt noch der Befehl.".into());
    }
    let mut c = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C");
        c
    } else {
        let mut c = Command::new("/bin/sh");
        c.arg("-c");
        c
    };
    let out = c
        .arg(cmd)
        .current_dir(crate::model::home())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Der Befehl konnte nicht starten: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    let why = why.lines().last().unwrap_or("").chars().take(120).collect::<String>();
    Err(format!("Der Befehl meldet einen Fehler. {why}").trim().into())
}

pub fn play_sound(path: &str, volume: u8) -> Result<Child, String> {
    if path.is_empty() {
        return Err("Für diese Taste fehlt noch die Klangdatei.".into());
    }
    if !Path::new(path).exists() {
        return Err(format!("„{}“ wurde nicht gefunden.", short(path)));
    }
    let vol = format!("{:.2}", volume.min(100) as f32 / 100.0);
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/afplay");
        c.args(["-v", &vol, path]);
        c
    } else {
        let mut c = Command::new("ffplay");
        c.args(["-nodisp", "-autoexit", "-loglevel", "quiet", "-af", &format!("volume={vol}"), path]);
        c
    };
    quiet(&mut c).spawn().map_err(|e| format!("Der Klang konnte nicht starten: {e}"))
}

pub fn timer_sound() {
    if cfg!(target_os = "macos") {
        if let Ok(mut c) = play_sound("/System/Library/Sounds/Glass.aiff", 100) {
            std::thread::spawn(move || c.wait());
        }
    }
}

/// True while another deck program is running; both would fight over the device.
pub fn other_deck_program_runs() -> bool {
    cfg!(target_os = "macos")
        && quiet(Command::new("/usr/bin/pgrep").args(["-x", "Stream Deck"]))
            .status()
            .is_ok_and(|s| s.success())
}

fn xml(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Points the start at login to the installed program, in case it was set up by an earlier copy.
pub fn renew_autostart() {
    let installed = std::env::current_exe()
        .is_ok_and(|e| e.to_string_lossy().contains(".app/Contents/MacOS/"));
    if installed {
        let _ = set_autostart(true);
    }
}

/// Starts the program at login, or stops doing so.
pub fn set_autostart(on: bool) -> Res {
    if !cfg!(target_os = "macos") {
        return Err("Der Autostart geht in dieser Version nur auf dem Mac.".into());
    }
    let file = crate::model::home().join("Library/LaunchAgents/local.flinkdeck.plist");
    let done = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let text = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>local.flinkdeck</string>
<key>ProgramArguments</key><array><string>{}</string></array>
<key>RunAtLoad</key><true/>
</dict></plist>
"#,
            xml(&exe.to_string_lossy())
        );
        file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&file, text))
    } else if file.exists() {
        std::fs::remove_file(&file)
    } else {
        Ok(())
    };
    done.map_err(|e| format!("Der Autostart konnte nicht geändert werden: {e}"))
}

/// Installed programs as (name, path), sorted by name. Only folder names are looked at.
pub fn programs() -> Vec<(String, String)> {
    let mut dirs: Vec<std::path::PathBuf> =
        ["/Applications", "/System/Applications", "/System/Applications/Utilities"].map(Into::into).into();
    dirs.push(crate::model::home().join("Applications"));
    let mut all: Vec<(String, String)> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .map(|p| (short(&p.to_string_lossy()), p.to_string_lossy().into_owned()))
        .collect();
    all.sort_by_key(|a| a.0.to_lowercase());
    all
}

pub use platform::*;

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use objc2::rc::autoreleasepool;
    use objc2::AnyThread;
    use objc2_app_kit::*;
    use objc2_core_graphics::*;
    use objc2_foundation::*;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::Mutex;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
        fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
        static kTISPropertyUnicodeKeyLayoutData: *const c_void;
        fn LMGetKbdType() -> u8;
        fn UCKeyTranslate(
            layout: *const c_void, code: u16, action: u16, mods: u32, kbd: u32, options: u32,
            dead: *mut u32, max: usize, len: *mut usize, out: *mut u16,
        ) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFDataGetBytePtr(data: *const c_void) -> *const c_void;
        fn CFRelease(obj: *const c_void);
    }

    static LAYOUT: Mutex<Option<HashMap<char, u16>>> = Mutex::new(None);

    /// Learns which key types which character. Does nothing off the main thread, where the
    /// system would end the program for asking.
    pub fn refresh_layout() {
        if objc2::MainThreadMarker::new().is_none() {
            return;
        }
        let mut map = HashMap::new();
        // SAFETY: the calls follow Apple's documented ownership rules; the layout data stays
        // valid while `source` is held, and the output buffer's size is passed along.
        unsafe {
            let source = TISCopyCurrentKeyboardLayoutInputSource();
            if source.is_null() {
                return;
            }
            let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
            if !data.is_null() {
                let layout = CFDataGetBytePtr(data);
                for code in 0..51u16 {
                    let (mut dead, mut len, mut out) = (0u32, 0usize, [0u16; 4]);
                    // action 3 = display, option 1 = no dead keys
                    let err = UCKeyTranslate(
                        layout, code, 3, 0, LMGetKbdType() as u32, 1, &mut dead, 4, &mut len,
                        out.as_mut_ptr(),
                    );
                    if err == 0 && len == 1 {
                        if let Some(c) = char::from_u32(out[0] as u32) {
                            map.entry(c.to_ascii_uppercase()).or_insert(code);
                        }
                    }
                }
            }
            CFRelease(source);
        }
        *LAYOUT.lock().unwrap() = Some(map);
    }

    fn key_code(name: &str) -> Option<u16> {
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            if let Some(code) = LAYOUT.lock().unwrap().as_ref().and_then(|m| m.get(&c).copied()) {
                return Some(code);
            }
        }
        crate::keys::ansi_code(name)
    }

    /// True when the system lets this program press keys in others.
    pub fn may_press_keys() -> bool {
        // SAFETY: takes no arguments and only reads the permission.
        unsafe { AXIsProcessTrusted() }
    }

    pub fn open_permission_settings() {
        let _ = open("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility");
    }

    fn need_permission() -> Res {
        if may_press_keys() {
            return Ok(());
        }
        Err("Tasten drücken ist noch nicht erlaubt. Öffne dazu die Einstellungen (Zahnrad).".into())
    }

    pub fn press(combo: &Combo, down: bool) -> Res {
        if combo.key.is_empty() {
            return if down { Err("Für diese Taste fehlt noch das Kürzel.".into()) } else { Ok(()) };
        }
        need_permission()?;
        let code = key_code(&combo.key).ok_or("Diese Taste gibt es hier nicht.")?;
        let mut flags = CGEventFlags(0);
        for (on, f) in [
            (combo.cmd, CGEventFlags::MaskCommand),
            (combo.shift, CGEventFlags::MaskShift),
            (combo.alt, CGEventFlags::MaskAlternate),
            (combo.ctrl, CGEventFlags::MaskControl),
        ] {
            if on {
                flags |= f;
            }
        }
        let e = CGEvent::new_keyboard_event(None, code, down).ok_or("Das Kürzel ging nicht.")?;
        CGEvent::set_flags(Some(&e), flags);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
        Ok(())
    }

    pub fn type_text(text: &str, enter: bool) -> Res {
        need_permission()?;
        for c in text.chars() {
            if c == '\n' {
                tap_code("Enter")?;
                continue;
            }
            let mut buf = [0u16; 2];
            let units = c.encode_utf16(&mut buf);
            for down in [true, false] {
                let e = CGEvent::new_keyboard_event(None, 0, down).ok_or("Der Text ging nicht.")?;
                CGEvent::set_flags(Some(&e), CGEventFlags(0));
                // SAFETY: pointer and length describe the live buffer above.
                unsafe {
                    CGEvent::keyboard_set_unicode_string(Some(&e), units.len() as _, units.as_ptr());
                }
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
            }
            // Some programs lose characters that arrive faster.
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if enter {
            tap_code("Enter")?;
        }
        Ok(())
    }

    fn tap_code(key: &str) -> Res {
        let c = Combo { key: key.into(), ..Default::default() };
        press(&c, true)?;
        press(&c, false)
    }

    pub fn media(op: MediaOp) -> Res {
        need_permission()?;
        // Key numbers from the system's public ev_keymap.h.
        let key = match op {
            MediaOp::VolumeUp => 0,
            MediaOp::VolumeDown => 1,
            MediaOp::Mute => 7,
            MediaOp::PlayPause => 16,
            MediaOp::Next => 17,
            MediaOp::Previous => 18,
        };
        autoreleasepool(|_| {
            for state in [0xA, 0xB] {
                let event = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                    NSEventType::SystemDefined,
                    NSPoint::new(0.0, 0.0),
                    NSEventModifierFlags(state << 8),
                    0.0,
                    0,
                    None,
                    8,
                    (key << 16) | ((state as isize) << 8),
                    -1,
                );
                let Some(e) = event.and_then(|e| e.CGEvent()) else {
                    return Err("Die Mediensteuerung ging nicht.".into());
                };
                CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
            }
            Ok(())
        })
    }

    /// Path of the program in front; None while it is this one.
    pub fn front_app() -> Option<String> {
        autoreleasepool(|_| {
            let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            if app.processIdentifier() == std::process::id() as i32 {
                return None;
            }
            Some(app.bundleURL()?.path()?.to_string())
        })
    }

    pub fn close_app(path: &str) -> Res {
        if path.is_empty() {
            return Err("Für diese Taste fehlt noch das Programm.".into());
        }
        autoreleasepool(|_| {
            for app in NSWorkspace::sharedWorkspace().runningApplications().iter() {
                let this = app.bundleURL().and_then(|u| u.path()).map(|p| p.to_string());
                if this.as_deref() == Some(path.trim_end_matches('/')) {
                    app.terminate();
                }
            }
        });
        Ok(())
    }

    /// Brings an already running copy of this program to the front.
    pub fn show_process(pid: i32) {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
            app.unhide();
            app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        }
    }

    /// Runs `f` on the main thread, after whatever is happening there now.
    fn on_main(f: impl FnOnce(&NSApplication, Option<&NSWindow>) + Send + 'static) {
        dispatch2::DispatchQueue::main().exec_async(move || {
            let Some(mtm) = objc2::MainThreadMarker::new() else { return };
            let app = NSApplication::sharedApplication(mtm);
            // The menu bar sign has a window too, so ours is found by its title.
            let window = app.windows().iter().find(|w| w.title().to_string() == crate::TITLE);
            f(&app, window.as_deref());
        });
    }

    pub fn show_window() {
        on_main(|app, window| {
            if let Some(w) = window {
                w.setAlphaValue(1.0);
                w.makeKeyAndOrderFront(None);
            }
            #[allow(deprecated)] // The newer call may be ignored by the system.
            app.activateIgnoringOtherApps(true);
        });
    }

    /// Takes the window away; the program goes on in the menu bar.
    pub fn hide_window() {
        on_main(|_, window| {
            if let Some(w) = window {
                w.orderOut(None);
            }
        });
    }

    /// Makes the window see-through until `show_window`. The window library always shows it
    /// once at the start, which would be a flash otherwise.
    pub fn veil_window() {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            for w in NSApplication::sharedApplication(mtm).windows().iter() {
                if w.title().to_string() == crate::TITLE {
                    w.setAlphaValue(0.0);
                }
            }
        }
    }

    /// Keeps the system from slowing the program down while it has no window; keys on the
    /// device would react late. The computer may still go to sleep.
    pub fn stay_quick() {
        let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
            NSActivityOptions::UserInitiatedAllowingIdleSystemSleep | NSActivityOptions::LatencyCritical,
            &NSString::from_str("Reacts to key presses"),
        );
        std::mem::forget(token); // holds for as long as the program runs
    }

    pub struct MenuBar(#[allow(dead_code)] tray_icon::TrayIcon);

    /// Puts the program's sign into the menu bar.
    pub fn menu_bar(open: impl Fn() + Send + Sync + 'static, quit: impl Fn() + Send + Sync + 'static) -> Option<MenuBar> {
        use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
        let first = MenuItem::new("Flinkdeck öffnen", true, None);
        let last = MenuItem::new("Beenden", true, None);
        let menu = Menu::new();
        menu.append_items(&[&first, &PredefinedMenuItem::separator(), &last]).ok()?;
        let (first, last) = (first.id().clone(), last.id().clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if e.id == first {
                open();
            } else if e.id == last {
                quit();
            }
        })));
        let pm = crate::icons::menu_bar_icon(44);
        let rgba = pm.pixels().iter().flat_map(|p| [0, 0, 0, p.alpha()]).collect();
        let icon = tray_icon::Icon::from_rgba(rgba, 44, 44).ok()?;
        let built = tray_icon::TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Flinkdeck")
            .with_icon_templated(icon)
            .build();
        built.ok().map(MenuBar)
    }

    pub fn file_icon_png(path: &str) -> Option<Vec<u8>> {
        if !Path::new(path).exists() {
            return None;
        }
        autoreleasepool(|_| {
            let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
            let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(256.0, 256.0));
            // SAFETY: `rect` outlives the call; no context and no hints are passed.
            let cg = unsafe { icon.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
            let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
            // SAFETY: an empty property list is valid for PNG.
            let data = unsafe {
                rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
            }?;
            Some(data.to_vec())
        })
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use super::*;

    const LATER: &str = "Das geht in dieser Version nur auf dem Mac.";

    pub fn refresh_layout() {}
    pub fn may_press_keys() -> bool {
        false
    }
    pub fn open_permission_settings() {}
    pub fn press(_: &Combo, down: bool) -> Res {
        if down { Err(LATER.into()) } else { Ok(()) }
    }
    pub fn type_text(_: &str, _: bool) -> Res {
        Err(LATER.into())
    }
    pub fn media(_: MediaOp) -> Res {
        Err(LATER.into())
    }
    pub fn front_app() -> Option<String> {
        None
    }
    pub fn close_app(_: &str) -> Res {
        Err(LATER.into())
    }
    pub fn show_process(_: i32) {}
    pub fn show_window() {}
    pub fn hide_window() {}
    pub fn veil_window() {}
    pub fn stay_quick() {}
    pub struct MenuBar;
    pub fn menu_bar(_: impl Fn() + Send + Sync + 'static, _: impl Fn() + Send + Sync + 'static) -> Option<MenuBar> {
        None
    }
    pub fn file_icon_png(_: &str) -> Option<Vec<u8>> {
        None
    }
}
