// SPDX-License-Identifier: MIT
//! Keyboard and mouse to Magic's `keywstate` codes, exactly as Magic's Tk/Cairo driver
//! builds them (`graphics/grTCairo1.c`, key/button handler): `(modifiers << 16) |
//! keysym-or-character`, X11 modifier bits, X11 keysym values (patches/0008 lets Magic
//! parse the same names without X11). The macro bound to the code then runs in Magic.

use eframe::egui::{Key, Modifiers, PointerButton};

/// X11 modifier masks.
pub const SHIFT: i32 = 1;
/// Caps lock
pub const LOCK: i32 = 2;
/// Control
pub const CONTROL: i32 = 4;
/// Mod1 (Meta/Alt; on Apple every extra modifier, as in Magic's Cairo driver)
pub const MOD1: i32 = 8;

fn mods(m: Modifiers) -> i32 {
    let mut k = 0;
    if m.shift {
        k |= SHIFT;
    }
    if m.ctrl {
        k |= CONTROL;
    }
    if m.alt || m.mac_cmd {
        k |= MOD1;
    }
    k
}

/// A mouse button press (buttons 1..5; 4/5 = wheel up/down).
pub fn button(b: PointerButton, m: Modifiers) -> Option<i32> {
    let ks = match b {
        PointerButton::Primary => 0xfee9,
        PointerButton::Middle => 0xfeea,
        PointerButton::Secondary => 0xfeeb,
        _ => return None,
    };
    Some((mods(m) << 16) | ks)
}

/// A wheel notch: up = Button4, down = Button5.
pub fn wheel(up: bool, m: Modifiers) -> i32 {
    (mods(m) << 16) | if up { 0xfeec } else { 0xfeed }
}

/// One wheel or trackpad tick in a layout window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tick {
    /// vertical: up (content moves down, revealing what is above) or down
    Vertical(bool),
    /// horizontal: left (content moves right, revealing what is left) or right
    Horizontal(bool),
}

/// Add a wheel event to the running sum (`acc`, in lines) and return the whole ticks it
/// completes: a mouse notch is one line, a trackpad sends many small point deltas (one
/// tick per ~50 points, so a swipe does not flood Magic with events). Shift turns vertical
/// wheel motion into horizontal (mice without a horizontal wheel).
pub fn wheel_ticks(
    acc: &mut (f32, f32),
    delta: eframe::egui::Vec2,
    unit: eframe::egui::MouseWheelUnit,
    shift: bool,
) -> Vec<Tick> {
    use eframe::egui::MouseWheelUnit as U;
    let k = match unit {
        U::Line => 1.0,
        U::Point => 1.0 / 50.0,
        U::Page => 10.0,
    };
    let (mut dx, mut dy) = (delta.x * k, delta.y * k);
    if shift && dx == 0.0 {
        (dx, dy) = (dy, 0.0);
    }
    acc.0 += dx;
    acc.1 += dy;
    let mut out = Vec::new();
    while acc.1 >= 1.0 {
        acc.1 -= 1.0;
        out.push(Tick::Vertical(true));
    }
    while acc.1 <= -1.0 {
        acc.1 += 1.0;
        out.push(Tick::Vertical(false));
    }
    while acc.0 >= 1.0 {
        acc.0 -= 1.0;
        out.push(Tick::Horizontal(true));
    }
    while acc.0 <= -1.0 {
        acc.0 += 1.0;
        out.push(Tick::Horizontal(false));
    }
    out
}

/// The command for a tick that no macro handles: scroll the view by 5 % of the window
/// (as tools.tcl's pick and netlist tools bind the wheel), or zoom with Cmd/Ctrl.
pub fn tick_command(t: Tick, zoom: bool) -> &'static str {
    match (t, zoom) {
        (Tick::Vertical(true), true) => "zoom 1.1",
        (Tick::Vertical(false), true) => "zoom 0.909",
        (Tick::Vertical(true), false) => "scroll u .05 w",
        (Tick::Vertical(false), false) => "scroll d .05 w",
        (Tick::Horizontal(true), _) => "scroll l .05 w",
        (Tick::Horizontal(false), _) => "scroll r .05 w",
    }
}

/// An ASCII character typed without Control/Mod1 (from a text event): Magic drops Shift
/// for plain characters (the case is in the character).
pub fn text_char(c: char) -> Option<i32> {
    (c.is_ascii() && !c.is_ascii_control()).then_some(c as i32)
}

/// The character an X11 keyboard would report for `key` (None for non-character keys).
fn key_char(key: Key, shift: bool) -> Option<u8> {
    let name = key.name();
    if name.len() == 1 {
        let c = name.as_bytes()[0];
        if c.is_ascii_alphabetic() {
            return Some(if shift {
                c.to_ascii_uppercase()
            } else {
                c.to_ascii_lowercase()
            });
        }
        if c.is_ascii_graphic() {
            return Some(c);
        }
    }
    Some(match key {
        Key::Space => b' ',
        Key::Enter => 13,
        Key::Tab => 9,
        Key::Backspace => 8,
        Key::Escape => 27,
        Key::Delete => 127,
        Key::Colon => b':',
        Key::Comma => b',',
        Key::Minus => b'-',
        Key::Period => b'.',
        Key::Plus => b'+',
        Key::Equals => b'=',
        Key::Semicolon => b';',
        Key::Slash => b'/',
        Key::Backslash => b'\\',
        Key::OpenBracket => b'[',
        Key::CloseBracket => b']',
        Key::Backtick => b'`',
        Key::Quote => b'\'',
        _ => return None,
    })
}

/// Non-character keys: their X11 keysym.
fn key_sym(key: Key) -> Option<i32> {
    Some(match key {
        Key::ArrowLeft => 0xff51,
        Key::ArrowUp => 0xff52,
        Key::ArrowRight => 0xff53,
        Key::ArrowDown => 0xff54,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::Insert => 0xff63,
        Key::F1 => 0xffbe,
        Key::F2 => 0xffbf,
        Key::F3 => 0xffc0,
        Key::F4 => 0xffc1,
        Key::F5 => 0xffc2,
        Key::F6 => 0xffc3,
        Key::F7 => 0xffc4,
        Key::F8 => 0xffc5,
        Key::F9 => 0xffc6,
        Key::F10 => 0xffc7,
        Key::F11 => 0xffc8,
        Key::F12 => 0xffc9,
        _ => return None,
    })
}

/// A key press that does not arrive as a text event: non-character keys, Enter/Tab/...,
/// and characters with Control or Mod1. Plain characters return None (they come as text).
pub fn key(key: Key, m: Modifiers) -> Option<i32> {
    let keymod = mods(m);
    if let Some(ks) = key_sym(key) {
        return Some((keymod << 16) | ks);
    }
    let c = key_char(key, m.shift)?;
    let control_chars = matches!(c, 8 | 9 | 13 | 27 | 127);
    if keymod & (CONTROL | MOD1) == 0 && !control_chars {
        return None; // plain character: handled from the text event
    }
    // grTCairo1.c: for ASCII, without Lock/Mod1: no Control -> drop Shift; Control
    // without Shift -> drop Control (the character is the control code)
    let mut km = keymod;
    let mut ch = i32::from(c);
    if km & CONTROL != 0 && c.is_ascii_alphabetic() {
        ch = i32::from(c.to_ascii_uppercase()) - i32::from(b'A') + 1; // Ctrl-letter code
    }
    if km & (LOCK | MOD1) == 0 {
        if km & CONTROL == 0 {
            km &= !SHIFT;
        } else if km & SHIFT == 0 {
            km &= !CONTROL;
        }
    }
    if km & CONTROL != 0 && ch < 32 {
        ch += i32::from(b'A') - 1;
    }
    Some((km << 16) | ch)
}

/// Control (macOS: Cmd) with x, c or v, which egui reports as cut, copy and paste instead of
/// key presses (paste only when the clipboard holds text).
pub fn clipboard(e: &eframe::egui::Event, m: Modifiers) -> Option<i32> {
    use eframe::egui::Event;
    let k = match e {
        Event::Cut => Key::X,
        Event::Copy => Key::C,
        Event::Paste(_) => Key::V,
        _ => return None,
    };
    // not Shift+Delete, Ctrl+Insert... or a clipboard key
    ((m.ctrl && !m.shift) || m.mac_cmd).then(|| key(k, m))?
}

/// The system pointer closest to Magic's cursor glyph `n` (`utils/styles.h` STYLE_CURS_*;
/// egui cannot show Magic's own cursor bitmaps).
pub fn cursor_icon(n: i32) -> eframe::egui::CursorIcon {
    use eframe::egui::CursorIcon as C;
    match n {
        2 | 6 | 10 | 14 => C::ResizeSouthWest, // lower-left corner / box / window
        3 | 7 | 11 | 15 => C::ResizeSouthEast,
        4 | 8 | 12 | 16 => C::ResizeNorthWest,
        5 | 9 | 13 | 17 => C::ResizeNorthEast,
        18 => C::PointingHand, // netlist tool
        19 => C::Default,      // wiring tool: arrow
        20 => C::Cell,         // interactive router
        21 => C::Grabbing,     // a selection or wire follows the pointer
        22 => C::Grab,         // pick tool
        _ => C::Crosshair,     // 0 normal (box tool), 1 star
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackpad_deltas_become_ticks() {
        use eframe::egui::{vec2, MouseWheelUnit as U};
        let mut acc = (0.0, 0.0);
        // a mouse notch: one tick
        assert_eq!(
            wheel_ticks(&mut acc, vec2(0.0, 1.0), U::Line, false),
            [Tick::Vertical(true)]
        );
        // trackpad: 30 points do nothing yet, 30 more complete one tick
        assert!(wheel_ticks(&mut acc, vec2(0.0, -30.0), U::Point, false).is_empty());
        assert_eq!(
            wheel_ticks(&mut acc, vec2(0.0, -30.0), U::Point, false),
            [Tick::Vertical(false)]
        );
        // Shift + wheel scrolls sideways
        let mut acc = (0.0, 0.0);
        assert_eq!(
            wheel_ticks(&mut acc, vec2(0.0, 1.0), U::Line, true),
            [Tick::Horizontal(true)]
        );
        assert_eq!(tick_command(Tick::Vertical(true), false), "scroll u .05 w");
        assert_eq!(tick_command(Tick::Vertical(true), true), "zoom 1.1");
    }

    #[test]
    fn tool_cursors() {
        use eframe::egui::CursorIcon as C;
        // tools.tcl: box 0, wiring 19, netlist 18, pick 22, dragging 21
        assert_eq!(cursor_icon(0), C::Crosshair);
        assert_eq!(cursor_icon(19), C::Default);
        assert_eq!(cursor_icon(18), C::PointingHand);
        assert_eq!(cursor_icon(22), C::Grab);
        assert_eq!(cursor_icon(21), C::Grabbing);
        assert_eq!(cursor_icon(2), C::ResizeSouthWest);
    }

    fn m(shift: bool, ctrl: bool, alt: bool) -> Modifiers {
        Modifiers {
            shift,
            ctrl,
            alt,
            ..Modifiers::default()
        }
    }

    #[test]
    fn buttons_match_magic_macros() {
        // macro Button1 / Shift_Button3 / Control_Button2 in the system .magicrc
        assert_eq!(
            button(PointerButton::Primary, m(false, false, false)),
            Some(0xfee9)
        );
        assert_eq!(
            button(PointerButton::Secondary, m(true, false, false)),
            Some((SHIFT << 16) | 0xfeeb)
        );
        assert_eq!(
            button(PointerButton::Middle, m(false, true, false)),
            Some((CONTROL << 16) | 0xfeea)
        );
        assert_eq!(wheel(true, Modifiers::default()), 0xfeec);
    }

    #[test]
    fn control_x_is_not_lost_as_cut() {
        use eframe::egui::Event;
        // Magic's ^X (expand toggle)
        assert_eq!(clipboard(&Event::Cut, m(false, true, false)), Some(24));
        assert_eq!(clipboard(&Event::Cut, m(true, false, false)), None);
        assert_eq!(clipboard(&Event::Copy, Modifiers::default()), None);
    }

    #[test]
    fn characters_and_control_codes() {
        assert_eq!(text_char('b'), Some(i32::from(b'b')));
        assert_eq!(text_char('A'), Some(i32::from(b'A')));
        assert_eq!(
            key(Key::B, m(false, false, false)),
            None,
            "plain letters come as text"
        );
        // Ctrl-D -> code 4 without modifiers (macro ^D "erase $")
        assert_eq!(key(Key::D, m(false, true, false)), Some(4));
        // Ctrl-Shift-D keeps both modifiers with the upper-case letter
        assert_eq!(
            key(Key::D, m(true, true, false)),
            Some(((SHIFT | CONTROL) << 16) | i32::from(b'D'))
        );
        // Meta-x keeps Mod1
        assert_eq!(
            key(Key::X, m(false, false, true)),
            Some((MOD1 << 16) | i32::from(b'x'))
        );
        assert_eq!(key(Key::Enter, Modifiers::default()), Some(13));
        assert_eq!(key(Key::ArrowUp, Modifiers::default()), Some(0xff52));
    }
}
