//! Names and codes of the keyboard keys a shortcut can use.

use crate::model::Combo;
use eframe::egui::{self, Key as K};

/// Name shown and saved, the window library's key, and the key code on an ANSI keyboard.
/// Characters are looked up in the current keyboard layout first (`system::refresh_layout`),
/// so Z and Y are right on a German keyboard too.
pub const KEYS: &[(&str, K, u16)] = &[
    ("A", K::A, 0), ("B", K::B, 11), ("C", K::C, 8), ("D", K::D, 2), ("E", K::E, 14),
    ("F", K::F, 3), ("G", K::G, 5), ("H", K::H, 4), ("I", K::I, 34), ("J", K::J, 38),
    ("K", K::K, 40), ("L", K::L, 37), ("M", K::M, 46), ("N", K::N, 45), ("O", K::O, 31),
    ("P", K::P, 35), ("Q", K::Q, 12), ("R", K::R, 15), ("S", K::S, 1), ("T", K::T, 17),
    ("U", K::U, 32), ("V", K::V, 9), ("W", K::W, 13), ("X", K::X, 7), ("Y", K::Y, 16),
    ("Z", K::Z, 6),
    ("0", K::Num0, 29), ("1", K::Num1, 18), ("2", K::Num2, 19), ("3", K::Num3, 20),
    ("4", K::Num4, 21), ("5", K::Num5, 23), ("6", K::Num6, 22), ("7", K::Num7, 26),
    ("8", K::Num8, 28), ("9", K::Num9, 25),
    (",", K::Comma, 43), (".", K::Period, 47), ("-", K::Minus, 27), ("+", K::Plus, 24),
    ("Leertaste", K::Space, 49), ("Enter", K::Enter, 36), ("Tab", K::Tab, 48),
    ("Esc", K::Escape, 53), ("Rücktaste", K::Backspace, 51), ("Entfernen", K::Delete, 117),
    ("Links", K::ArrowLeft, 123), ("Rechts", K::ArrowRight, 124), ("Runter", K::ArrowDown, 125),
    ("Hoch", K::ArrowUp, 126), ("Pos1", K::Home, 115), ("Ende", K::End, 119),
    ("Bild hoch", K::PageUp, 116), ("Bild runter", K::PageDown, 121),
    ("F1", K::F1, 122), ("F2", K::F2, 120), ("F3", K::F3, 99), ("F4", K::F4, 118),
    ("F5", K::F5, 96), ("F6", K::F6, 97), ("F7", K::F7, 98), ("F8", K::F8, 100),
    ("F9", K::F9, 101), ("F10", K::F10, 109), ("F11", K::F11, 103), ("F12", K::F12, 111),
    ("F13", K::F13, 105), ("F14", K::F14, 107), ("F15", K::F15, 113), ("F16", K::F16, 106),
    ("F17", K::F17, 64), ("F18", K::F18, 79), ("F19", K::F19, 80), ("F20", K::F20, 90),
];

pub fn ansi_code(name: &str) -> Option<u16> {
    KEYS.iter().find(|k| k.0 == name).map(|k| k.2)
}

/// The shortcut pressed this frame, for recording. Copy, cut and paste arrive as their own events.
pub fn recorded(events: &[egui::Event], mods: egui::Modifiers) -> Option<Combo> {
    let make = |m: egui::Modifiers, key: &str| Combo {
        cmd: m.mac_cmd || (m.command && !cfg!(target_os = "macos")),
        shift: m.shift,
        alt: m.alt,
        ctrl: m.ctrl && cfg!(target_os = "macos"),
        key: key.into(),
    };
    events.iter().find_map(|e| {
        let clip = |key| Some(Combo { cmd: true, ..make(mods, key) });
        match e {
            egui::Event::Copy => clip("C"),
            egui::Event::Cut => clip("X"),
            egui::Event::Paste(_) => clip("V"),
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                KEYS.iter().find(|k| k.1 == *key).map(|k| make(*modifiers, k.0))
            }
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let names: std::collections::HashSet<_> = KEYS.iter().map(|k| k.0).collect();
        assert_eq!(names.len(), KEYS.len());
    }
}
