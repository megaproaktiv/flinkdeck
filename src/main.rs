#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod device;
mod engine;
mod icons;
mod import;
mod keys;
mod model;
mod render;
mod system;
mod theme;

use eframe::egui;
use std::path::PathBuf;
use std::time::Instant;

/// Title of the window, which is also how it is found again.
pub const TITLE: &str = "Flinkdeck";

#[derive(Default)]
pub struct Args {
    /// Save a picture of the window to this file, then exit.
    pub screenshot: Option<PathBuf>,
    /// Use another data folder, for trying things out.
    pub data: Option<PathBuf>,
    /// Open this part of the window first, for pictures: settings, folder, dials, light, live.
    pub view: String,
    /// Print how long the start took.
    pub timing: bool,
}

/// Saves the program's icon as a picture and ends; used when the Mac package is built.
fn write_icon(file: Option<std::ffi::OsString>, size: Option<std::ffi::OsString>) -> ! {
    let size = size.and_then(|s| s.to_str()?.parse().ok()).filter(|s| (8..=2048).contains(s));
    let done = file.zip(size).is_some_and(|(f, s)| icons::app_icon(s).save_png(f).is_ok());
    std::process::exit(if done { 0 } else { 1 })
}

fn args() -> Args {
    let mut a = Args::default();
    let mut it = std::env::args_os().skip(1);
    while let Some(x) = it.next() {
        match x.to_string_lossy().as_ref() {
            "--screenshot" => a.screenshot = it.next().map(Into::into),
            "--data" => a.data = it.next().map(Into::into),
            "--view" => a.view = it.next().map(|v| v.to_string_lossy().into_owned()).unwrap_or_default(),
            "--timing" => a.timing = true,
            "--write-icon" => write_icon(it.next(), it.next()),
            _ => {}
        }
    }
    a
}

/// Makes sure only one copy runs and writes the file; a second start shows the first one.
fn only_copy(dir: &std::path::Path) -> Option<std::fs::File> {
    use std::io::{Read, Seek, Write};
    let _ = std::fs::create_dir_all(dir);
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("running"))
        .ok()?;
    if let Err(std::fs::TryLockError::WouldBlock) = f.try_lock() {
        #[cfg(unix)]
        if std::os::unix::net::UnixStream::connect(dir.join("open")).is_ok() {
            std::process::exit(0);
        }
        let mut pid = String::new();
        let _ = f.read_to_string(&mut pid);
        if let Ok(pid) = pid.trim().parse() {
            system::show_process(pid);
        }
        std::process::exit(0);
    }
    let _ = f.set_len(0);
    let _ = f.rewind();
    let _ = write!(f, "{}", std::process::id());
    Some(f)
}

/// Shows the window when the program is started a second time.
#[cfg(unix)]
fn listen(dir: &std::path::Path) {
    let at = dir.join("open");
    let _ = std::fs::remove_file(&at); // left over from last time
    if let Ok(l) = std::os::unix::net::UnixListener::bind(at) {
        std::thread::spawn(move || l.incoming().for_each(|_| system::show_window()));
    }
}

fn main() -> eframe::Result {
    let began = Instant::now();
    let args = args();
    let checking = args.screenshot.is_some();
    let dir = args.data.clone().unwrap_or_else(model::default_dir);
    let _lock = if checking { None } else { only_copy(&dir) };

    #[cfg(unix)]
    if !checking {
        listen(&dir);
    }

    let (lib, warning) = model::load(&dir);
    system::refresh_layout();
    if !checking && args.data.is_none() && lib.settings.autostart {
        system::renew_autostart();
    }
    let engine = engine::Engine::start(lib, dir, !checking);
    if let Some(w) = warning {
        engine.core().say(w, true);
    }

    let pm = icons::app_icon(256);
    let rgba = pm.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([1240.0, 800.0])
        .with_min_inner_size([1160.0, 680.0])
        .with_icon(egui::IconData { rgba: rgba.collect(), width: 256, height: 256 });
    if checking {
        viewport = viewport.with_active(false);
        if cfg!(windows) {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    #[allow(unused_mut)]
    let mut options = eframe::NativeOptions { viewport, ..Default::default() };
    #[cfg(target_os = "macos")]
    {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            b.with_activate_ignoring_other_apps(false);
            // Lives in the menu bar only: no Dock icon.
            b.with_activation_policy(ActivationPolicy::Accessory);
        }));
    }
    eframe::run_native(
        "Flinkdeck",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, engine, args, began)))),
    )
}
