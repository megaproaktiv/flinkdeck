//! Connection to a real key deck over USB.

use crate::engine::{Engine, Input, Link};
use crate::model::*;
use crate::{render, system};
use elgato_streamdeck::images::{convert_image, ImageRect};
use elgato_streamdeck::info::Kind;
use elgato_streamdeck::{list_devices, new_hidapi, refresh_device_list, DeviceStateUpdate, StreamDeck};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Set when the program ends, so the keys don't keep showing stale pictures.
pub static QUIT: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Waits briefly until the device was handed back.
pub fn release() {
    QUIT.store(true, Ordering::SeqCst);
    let t = Instant::now();
    while RUNNING.load(Ordering::SeqCst) && t.elapsed() < Duration::from_millis(400) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn start(engine: Arc<Engine>) {
    std::thread::spawn(move || {
        let mut api = None;
        while !QUIT.load(Ordering::SeqCst) {
            let link = if !engine.core().lib.settings.use_device {
                Link::Off
            } else {
                search(&engine, &mut api)
            };
            let seen = {
                let mut c = engine.core();
                if c.link != link {
                    c.link = link;
                    engine.repaint();
                }
                c.version
            };
            // Looks again every two seconds, or at once when a setting changes.
            let t = Instant::now();
            let on = engine.core().lib.settings.use_device;
            while t.elapsed() < Duration::from_secs(2) {
                let c = engine.wait_change(seen, Duration::from_secs(2));
                let switched = c.lib.settings.use_device != on;
                drop(c);
                if switched || QUIT.load(Ordering::SeqCst) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
}

/// Looks for a device and serves it until it is unplugged; returns why it stopped.
fn search(engine: &Arc<Engine>, api: &mut Option<hid::HidApi>) -> Link {
    if api.is_none() {
        match new_hidapi() {
            Ok(a) => *api = Some(a),
            Err(e) => return Link::Failed(e.to_string()),
        }
    } else if let Some(a) = api {
        let _ = refresh_device_list(a);
    }
    let Some(a) = api else { return Link::Searching };
    let Some((kind, serial)) = list_devices(a).into_iter().next() else { return Link::Searching };
    if system::other_deck_program_runs() {
        return Link::Busy;
    }
    let deck = match StreamDeck::connect(a, kind, &serial) {
        Ok(d) => Arc::new(d),
        Err(e) => return Link::Failed(e.to_string()),
    };
    RUNNING.store(true, Ordering::SeqCst);
    let result = serve(engine, &deck, kind);
    RUNNING.store(false, Ordering::SeqCst);
    let mut core = engine.core();
    core.pressed.clear();
    core.changed();
    match result {
        Ok(()) => Link::Off,
        Err(_) => Link::Searching,
    }
}

pub fn model_of(kind: Kind) -> Model {
    match (kind.key_count(), kind.encoder_count()) {
        (0..=6, _) => Model::Keys6,
        (_, 1..=4) => Model::Keys8Dials4,
        (7..=8, _) => Model::Keys8,
        (9..=15, _) => Model::Keys15,
        _ => Model::Keys32,
    }
}

/// Device key number to slot, and back.
fn to_slot(kind: Kind, index: u8) -> u8 {
    let cols = kind.column_count().max(1);
    slot(index % cols, index / cols)
}

type DeckResult = Result<(), elgato_streamdeck::StreamDeckError>;

fn serve(engine: &Arc<Engine>, deck: &Arc<StreamDeck>, kind: Kind) -> DeckResult {
    deck.reset()?;
    {
        let mut c = engine.core();
        c.link = Link::Connected(model_of(kind).label().into());
        if c.lib.settings.model != model_of(kind) {
            c.lib.settings.model = model_of(kind);
            c.edited();
        }
    }
    engine.notify();
    let reader = deck.get_reader();
    let px = kind.key_image_format().size.0 as u32;
    let (mut seen, mut brightness) = (0, None);
    let mut shown: HashMap<u8, u64> = HashMap::new();
    let mut strip_shown = 0;
    // Finished pictures by look, so coming back to a page costs no drawing at all.
    let mut ready: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut last_input = Instant::now();
    loop {
        if QUIT.load(Ordering::SeqCst) {
            return deck.reset();
        }
        // Input returns at once; the time limit only bounds how late a change made in the
        // window reaches the device.
        let idle = last_input.elapsed() > Duration::from_secs(20);
        let limit = Duration::from_millis(if idle { 60 } else { 15 });
        let updates = reader.read(Some(limit))?;
        for u in &updates {
            last_input = Instant::now();
            match *u {
                DeviceStateUpdate::ButtonDown(i) => engine.handle(Input::Down(to_slot(kind, i))),
                DeviceStateUpdate::ButtonUp(i) => engine.handle(Input::Up(to_slot(kind, i))),
                DeviceStateUpdate::EncoderTwist(n, by) => engine.handle(Input::Turn(n, by as i32)),
                DeviceStateUpdate::EncoderDown(n) => engine.handle(Input::DialPress(n)),
                DeviceStateUpdate::TouchScreenPress(x, _) => {
                    engine.handle(Input::DialPress((x / 200).min(3) as u8))
                }
                DeviceStateUpdate::TouchPointDown(n) => {
                    let mut c = engine.core();
                    let pages = c.profile().pages.len();
                    let next = (c.page + if n == 0 { pages - 1 } else { 1 }) % pages;
                    c.show_page(next);
                    drop(c);
                    engine.repaint();
                }
                _ => {}
            }
        }
        // Only what is needed is copied out, so the window never waits for USB.
        let core = engine.core();
        if core.version == seen {
            continue;
        }
        seen = core.version;
        if !core.lib.settings.use_device {
            drop(core);
            return deck.reset();
        }
        let light = if core.asleep { 0 } else { core.lib.settings.brightness };
        let in_folder = !core.folders.is_empty();
        let page = core.current();
        let keys: Vec<_> = (0..kind.key_count())
            .map(|i| {
                let s = to_slot(kind, i);
                let key = if in_folder && s == BACK_SLOT {
                    Some(render::back_key())
                } else {
                    page.keys.get(&s).cloned()
                };
                let live = key.as_ref().map(|k| core.live(s, k)).unwrap_or_default();
                (i, key, live)
            })
            .collect();
        let dials: Vec<Option<(&str, String)>> = (0..kind.encoder_count())
            .map(|n| page.dials.get(&n).map(|d| (d.icon(), dial_text(d, &core))))
            .collect();
        drop(core);

        if brightness != Some(light) {
            deck.set_brightness(light)?;
            brightness = Some(light);
        }
        if !kind.is_visual() {
            continue;
        }
        for (i, key, live) in keys {
            let hash = key.as_ref().map_or(0, |k| render::look_hash(k, &live, px));
            if shown.get(&i) == Some(&hash) {
                continue;
            }
            match key {
                None => deck.clear_button_image(i)?,
                Some(k) => {
                    if ready.len() > 600 {
                        ready.clear();
                    }
                    if let std::collections::hash_map::Entry::Vacant(e) = ready.entry(hash) {
                        let img = render::to_rgb(&render::key_picture(&k, &live, px));
                        e.insert(convert_image(kind, img.into())?);
                    }
                    deck.write_image(i, &ready[&hash])?;
                }
            }
            shown.insert(i, hash);
        }
        deck.flush()?;
        if kind == Kind::Plus {
            let mut h = DefaultHasher::new();
            dials.hash(&mut h);
            if h.finish() != strip_shown {
                strip_shown = h.finish();
                let fields: Vec<_> = dials.iter().map(|d| d.as_ref().map(|d| (d.0, d.1.as_str()))).collect();
                let img = render::to_rgb(&render::strip_picture(&fields, 800, 100));
                deck.write_lcd(0, 0, &ImageRect::from_image(img.into())?)?;
            }
        }
    }
}

pub fn dial_text(d: &Dial, core: &crate::engine::Core) -> String {
    match d {
        Dial::Brightness => format!("{} %", core.lib.settings.brightness),
        Dial::Pages => format!("{} von {}", core.page + 1, core.profile().pages.len()),
        _ => d.name().into(),
    }
}

/// The USB library's handle type, named through the function that makes it.
mod hid {
    pub type HidApi = hidapi::HidApi;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_keys_match_the_grid_on_screen() {
        for kind in [Kind::Mini, Kind::Mk2, Kind::Xl, Kind::XlV2, Kind::Neo, Kind::Plus] {
            let device: Vec<u8> = (0..kind.key_count()).map(|i| to_slot(kind, i)).collect();
            let screen: Vec<u8> = model_of(kind).slots().collect();
            assert_eq!(device, screen, "{kind:?}");
        }
    }

    #[test]
    fn pictures_convert_for_every_device() {
        let key = Library::starter().profiles[0].pages[0].keys[&slot(4, 1)].clone();
        for kind in [Kind::Original, Kind::Mini, Kind::Mk2, Kind::Xl, Kind::XlV2, Kind::Neo, Kind::Plus] {
            let px = kind.key_image_format().size.0 as u32;
            let img = render::to_rgb(&render::key_picture(&key, &Default::default(), px));
            let data = convert_image(kind, img.into()).unwrap();
            assert!(data.len() > 500, "{kind:?}");
        }
    }
}
