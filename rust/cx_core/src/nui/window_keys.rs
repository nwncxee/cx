//! Keys of a server's NUI window (`nui.<window id>.key.<chord>=<element id>`, `docs/ui-policy-contract.md`): which chords a line
//! may name, which chord a key press is, and what pressing an element of each kind sends.

use crate::services::hotkey_code::{KEY_ENTER, MOD_ALT, MOD_CTRL, MOD_SHIFT, MOUSE_BASE, key_of, mods_of};

const KEY_ESCAPE: u32 = 0x1B;
/// An SDL key without a character is its scancode with this bit.
const SCANCODE: u32 = 1 << 30;
const LAST_SCANCODE: u32 = SCANCODE + 511;
const LAST_CHARACTER: u32 = 0x10_FFFF;
const KEY_F1: u32 = SCANCODE | 0x3A;
const KEY_F12: u32 = SCANCODE | 0x45;
const KEY_F13: u32 = SCANCODE | 0x68;
const KEY_F24: u32 = SCANCODE | 0x73;
const KEY_KP_1: u32 = SCANCODE | 0x59;
const KEY_KP_0: u32 = SCANCODE | 0x62;
/// Left control to right GUI, and the mode key: keys that only modify another.
const KEY_FIRST_MOD: u32 = SCANCODE | 0xE0;
const KEY_LAST_MOD: u32 = SCANCODE | 0xE7;
const KEY_MODE: u32 = SCANCODE | 0x101;

/// SDL's numbers of the buttons that click.
const BUTTON_LEFT: u8 = 1;
const BUTTON_MIDDLE: u8 = 2;
const BUTTON_RIGHT: u8 = 3;

/// Room for any chord's name.
pub const NAME_BYTES: usize = 32;

const NAMED: [(&[u8], u32); 26] = [
    (b"enter", KEY_ENTER),
    (b"escape", KEY_ESCAPE),
    (b"space", b' ' as u32),
    (b"tab", 0x09),
    (b"backspace", 0x08),
    (b"delete", 0x7F),
    (b"plus", b'+' as u32),
    (b"capslock", SCANCODE | 0x39),
    (b"printscreen", SCANCODE | 0x46),
    (b"scrolllock", SCANCODE | 0x47),
    (b"pause", SCANCODE | 0x48),
    (b"insert", SCANCODE | 0x49),
    (b"home", SCANCODE | 0x4A),
    (b"pageup", SCANCODE | 0x4B),
    (b"end", SCANCODE | 0x4D),
    (b"pagedown", SCANCODE | 0x4E),
    (b"right", SCANCODE | 0x4F),
    (b"left", SCANCODE | 0x50),
    (b"down", SCANCODE | 0x51),
    (b"up", SCANCODE | 0x52),
    (b"numlock", SCANCODE | 0x53),
    (b"kpdivide", SCANCODE | 0x54),
    (b"kpmultiply", SCANCODE | 0x55),
    (b"kpminus", SCANCODE | 0x56),
    (b"kpplus", SCANCODE | 0x57),
    (b"kpperiod", SCANCODE | 0x63),
];
/// In the order a chord's name lists them.
const MODS: [(&[u8], i32); 3] = [(b"ctrl", MOD_CTRL), (b"shift", MOD_SHIFT), (b"alt", MOD_ALT)];

/// A key or a mouse button with the modifiers held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    key: u32,
    mods: i32,
}

impl Chord {
    /// A chord as a policy line writes it, in any case and with the modifiers in any order. `None` for any other text, a
    /// mouse button's name included.
    pub fn parse(text: &[u8]) -> Option<Self> {
        let mut mods = 0;
        let mut parts = text.split(|&b| b == b'+').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                return Some(Self { key: key_named(part)?, mods });
            }
            let (_, bit) = MODS.iter().find(|(name, _)| part.eq_ignore_ascii_case(name))?;
            if mods & bit != 0 {
                return None;
            }
            mods |= bit;
        }
        None
    }

    /// The chord of an SDL key press, or `None` for a key that only modifies another and for one SDL has no code for.
    pub fn from_sdl(sym: u32, sdl_mods: i32) -> Option<Self> {
        is_key(sym).then(|| Self { key: key_of(sym), mods: mods_of(sdl_mods) })
    }

    /// The chord of a mouse button, by SDL's number, or `None` for the two that click.
    pub fn from_button(button: u8, sdl_mods: i32) -> Option<Self> {
        (!matches!(button, 0 | BUTTON_LEFT | BUTTON_RIGHT))
            .then(|| Self { key: MOUSE_BASE as u32 + u32::from(button), mods: mods_of(sdl_mods) })
    }

    /// The number a hotkey on this chord is armed by (`services::hotkey_code`).
    pub fn code(self) -> i32 {
        self.key as i32 | self.mods
    }

    /// Writes the chord's name, `ctrl+shift+alt+key`, and answers its length. `;` parts the arguments of an event, so
    /// that key goes by its number.
    pub fn write(self, out: &mut [u8; NAME_BYTES]) -> usize {
        let mut n = 0;
        let mut put = |bytes: &[u8]| {
            out[n..n + bytes.len()].copy_from_slice(bytes);
            n += bytes.len();
        };
        for (name, bit) in MODS {
            if self.mods & bit != 0 {
                put(name);
                put(b"+");
            }
        }
        let mut digits = [0; 10];
        if let Some((name, _)) = NAMED.iter().find(|(_, key)| *key == self.key) {
            put(name);
            return n;
        }
        match self.key {
            k @ KEY_F1..=KEY_F12 => {
                put(b"f");
                put(decimal(k - KEY_F1 + 1, &mut digits));
            }
            k @ KEY_F13..=KEY_F24 => {
                put(b"f");
                put(decimal(k - KEY_F13 + 13, &mut digits));
            }
            k @ KEY_KP_1..=KEY_KP_0 => {
                put(b"kp");
                put(decimal((k - KEY_KP_1 + 1) % 10, &mut digits));
            }
            k if is_mouse(k) => {
                let button = k - MOUSE_BASE as u32;
                put(b"mouse");
                // the middle button is the third by the names players know
                put(decimal(if button == u32::from(BUTTON_MIDDLE) { 3 } else { button }, &mut digits));
            }
            k if k != u32::from(b';') && u8::try_from(k).is_ok_and(|b| b.is_ascii_graphic() && !b.is_ascii_uppercase()) => {
                put(&[k as u8]);
            }
            k => {
                put(b"sdl");
                put(decimal(k, &mut digits));
            }
        }
        n
    }

    /// Escape with nothing held beside it.
    pub fn is_escape(self) -> bool {
        self.mods == 0 && self.key == KEY_ESCAPE
    }

    /// May the chord press an element while the player types in a single-line field? Plain enter and escape alone.
    pub fn in_field(self) -> bool {
        self.mods == 0 && matches!(self.key, KEY_ENTER | KEY_ESCAPE)
    }
}

/// Is the key one that only modifies another?
pub fn is_modifier(sym: u32) -> bool {
    (KEY_FIRST_MOD..=KEY_LAST_MOD).contains(&sym) || sym == KEY_MODE
}

/// Is the SDL code one a chord can be on: a character or a scancode, and no modifier?
fn is_key(sym: u32) -> bool {
    matches!(sym, 1..=LAST_CHARACTER | SCANCODE..=LAST_SCANCODE) && !is_modifier(sym)
}

fn is_mouse(key: u32) -> bool {
    (MOUSE_BASE as u32..=MOUSE_BASE as u32 + 0xFF).contains(&key)
}

fn decimal(mut v: u32, out: &mut [u8; 10]) -> &[u8] {
    let mut at = out.len();
    loop {
        at -= 1;
        out[at] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            return &out[at..];
        }
    }
}

/// A number without a sign or a leading zero.
fn number(digits: &[u8]) -> Option<u32> {
    if digits.is_empty() || (digits.len() > 1 && digits[0] == b'0') {
        return None;
    }
    digits.iter().try_fold(0u32, |v, d| {
        let d = d.is_ascii_digit().then(|| u32::from(d - b'0'))?;
        v.checked_mul(10)?.checked_add(d)
    })
}

/// What follows `head` in `name`, in any case.
fn after<'a>(name: &'a [u8], head: &[u8]) -> Option<&'a [u8]> {
    let (start, rest) = name.split_at_checked(head.len())?;
    start.eq_ignore_ascii_case(head).then_some(rest)
}

fn key_named(name: &[u8]) -> Option<u32> {
    if let Some((_, key)) = NAMED.iter().find(|(n, _)| name.eq_ignore_ascii_case(n)) {
        return Some(*key);
    }
    if let [b] = name {
        return b.is_ascii_graphic().then(|| u32::from(b.to_ascii_lowercase()));
    }
    if let Some(v) = after(name, b"sdl").and_then(number) {
        return is_key(v).then(|| key_of(v));
    }
    if let Some(v) = after(name, b"kp").and_then(number) {
        return (v <= 9).then(|| if v == 0 { KEY_KP_0 } else { KEY_KP_1 + v - 1 });
    }
    match after(name, b"f").and_then(number)? {
        v @ 1..=12 => Some(KEY_F1 + v - 1),
        v @ 13..=24 => Some(KEY_F13 + v - 13),
        _ => None,
    }
}

/// The window id and the chord's text of a `nui.<window id>.key.<chord>` key, or `None` for any other key.
pub fn split(key: &[u8]) -> Option<(&[u8], &[u8])> {
    const FAMILY: &[u8] = b"nui.";
    const MARK: &[u8] = b".key.";
    if key.len() < FAMILY.len() || !key[..FAMILY.len()].eq_ignore_ascii_case(FAMILY) {
        return None;
    }
    let rest = &key[FAMILY.len()..];
    let at = rest.windows(MARK.len()).rposition(|w| w.eq_ignore_ascii_case(MARK))?;
    (at > 0).then(|| (&rest[..at], &rest[at + MARK.len()..]))
}

/// Does a left click on an element of this JSON `type` send `click` beside `mousedown` and `mouseup`? The buttons do. So
/// does an element whose type is not known, as one of a layout sent after the window opened.
pub fn clicks(kind: Option<&[u8]>) -> bool {
    kind.is_none_or(|k| k.starts_with(b"button"))
}

/// Does a nuklear window's id, cut to what its name has room for, belong to the window `id`? Policy keys carry no case.
pub fn same_window(shown: &[u8], id: &[u8], room: usize) -> bool {
    shown.eq_ignore_ascii_case(&id[..id.len().min(room)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::hotkey_code::{KEY_KP_ENTER, code_of};

    fn name(c: Chord) -> alloc::string::String {
        let mut out = [0; NAME_BYTES];
        let n = c.write(&mut out);
        alloc::string::String::from_utf8(out[..n].to_vec()).unwrap()
    }

    #[test]
    fn every_listed_chord_reads_and_writes_back() {
        for text in [
            "enter", "escape", "space", "tab", "0", "9", "a", "z", "f1", "f9", "f10", "f12", "f13", "f20", "f24", "ctrl+shift+alt+escape",
            "insert", "delete", "home", "end", "pageup", "pagedown", "left", "right", "up", "down", "backspace", "capslock", "pause",
            "printscreen", "scrolllock", "numlock", "kp0", "kp1", "kp9", "kpdivide", "kpmultiply", "kpminus", "kpplus", "kpperiod", "plus",
            "ctrl+plus", "-", "[", "`", "*", "=", ".", "shift+/", "sdl59", "sdl233", "ctrl+shift+alt+sdl1073742084",
        ] {
            assert_eq!(name(Chord::parse(text.as_bytes()).unwrap()), text);
        }
        assert_eq!(name(Chord::parse(b"Shift+CTRL+F11").unwrap()), "ctrl+shift+f11");
        assert_eq!(name(Chord::parse(b"PageUp").unwrap()), "pageup");
    }

    #[test]
    fn a_number_names_the_same_key() {
        assert_eq!(Chord::parse(b"sdl113"), Chord::parse(b"q"));
        assert_eq!(Chord::parse(b"sdl61"), Chord::parse(b"="), "a line cannot write the key as its character");
        assert_eq!(Chord::parse(b";"), Chord::parse(b"sdl59"));
        assert_eq!(Chord::parse(b"sdl1073741912"), Chord::parse(b"enter"), "the keypad's");
    }

    #[test]
    fn other_text_is_refused() {
        for text in [
            "", "+", "ctrl", "ctrl+", "ctrl++", "+a", "ctrl+ctrl+a", "f0", "f25", "f01", "aa", "a+ctrl", "super+a", "return", "kp10", "kp",
            "mouse3", "mouse4", "sdl", "sdl0", "sdl01", "sdl-1", "sdl1073742048", "sdl268435460", "sdl99999999999",
        ] {
            assert_eq!(Chord::parse(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn a_key_press_is_the_chord_a_line_names() {
        assert_eq!(Chord::from_sdl(0x0D, 0), Chord::parse(b"enter"));
        assert_eq!(Chord::from_sdl(KEY_KP_ENTER, 0), Chord::parse(b"enter"));
        assert_eq!(Chord::from_sdl(b'q' as u32, 0x0040), Chord::parse(b"ctrl+q"));
        assert_eq!(Chord::from_sdl(KEY_F12, 0x0002 | 0x0100), Chord::parse(b"shift+alt+f12"));
        assert_eq!(Chord::from_sdl(b'1' as u32, 0x1000 | 0x2000), Chord::parse(b"1"), "Num and Caps Lock are no modifiers");
        assert_eq!(Chord::from_sdl(0x4000_0052, 0), Chord::parse(b"up"));
        assert_eq!(Chord::from_sdl(b'q' as u32, 0x0040 | 0x0200), Chord::parse(b"alt+q"), "AltGr as Windows reports it");
    }

    #[test]
    fn a_modifier_and_an_unknown_key_have_no_chord() {
        for sym in [0, 0x4000_00E0, 0x4000_00E7, KEY_MODE, 0x4000_0200, 0x11_0000] {
            assert_eq!(Chord::from_sdl(sym, 0), None, "{sym:#x}");
        }
        assert!(is_modifier(0x4000_00E1) && !is_modifier(KEY_F1));
    }

    #[test]
    fn a_mouse_button_that_does_not_click_has_a_chord() {
        assert_eq!((Chord::from_button(1, 0), Chord::from_button(3, 0)), (None, None));
        let named = |button, mods| name(Chord::from_button(button, mods).unwrap());
        assert_eq!((named(2, 0), named(4, 0x0001), named(5, 0)), ("mouse3".into(), "shift+mouse4".into(), "mouse5".into()));
    }

    /// Whatever is captured fires when it is armed and pressed again.
    #[test]
    fn a_chord_carries_the_code_its_press_is_matched_by() {
        for mods in [0, 0x0040, 0x0080, 0x0001, 0x0100, 0x0200, 0x0240, 0x1000, 0x4000, 0x0142] {
            for sym in [b'q' as u32, b'1' as u32, b';' as u32, 0x0D, KEY_KP_ENTER, 0x09, 0x20, 0x7F, 0xE9, KEY_F1, KEY_F24, KEY_KP_1, 0x4000_0052] {
                assert_eq!(Chord::from_sdl(sym, mods).unwrap().code(), code_of(sym as i32, mods), "{sym:#x} with {mods:#x}");
            }
            for button in [2u8, 4, 5, 20] {
                assert_eq!(Chord::from_button(button, mods).unwrap().code(), code_of(-i32::from(button), mods));
            }
        }
    }

    #[test]
    fn only_plain_enter_and_escape_work_in_a_field() {
        assert!(Chord::parse(b"enter").unwrap().in_field() && Chord::parse(b"escape").unwrap().in_field());
        assert!(!Chord::parse(b"ctrl+enter").unwrap().in_field() && !Chord::parse(b"a").unwrap().in_field());
    }

    #[test]
    fn a_line_splits_at_its_last_key_mark() {
        assert_eq!(split(b"nui.shop.key.enter"), Some((&b"shop"[..], &b"enter"[..])));
        assert_eq!(split(b"NUI.a.key.b.KEY.f1"), Some((&b"a.key.b"[..], &b"f1"[..])));
        assert_eq!(split(b"nui.shop.key.."), Some((&b"shop"[..], &b"."[..])));
        assert_eq!(split(b"nui.shop.opacity"), None);
        assert_eq!(split(b"nui..key.enter"), None);
        assert_eq!(split(b"nui"), None);
    }

    #[test]
    fn only_buttons_click() {
        assert!(clicks(Some(b"button")) && clicks(Some(b"button_image")) && clicks(None));
        assert!(!clicks(Some(b"image")) && !clicks(Some(b"group")));
    }

    #[test]
    fn a_long_window_id_is_known_by_the_part_its_name_holds() {
        assert!(same_window(b"Shop", b"shop", 51));
        assert!(same_window(b"abc", b"abcdef", 3));
        assert!(!same_window(b"abc", b"abcdef", 51));
    }
}
