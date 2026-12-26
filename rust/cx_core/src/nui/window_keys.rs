//! Keys of a server's NUI window (`nui.<window id>.key.<chord>=<element id>`, `docs/ui-policy-contract.md`): which chords a line
//! may name, which chord a key press is, and what pressing an element of each kind sends.

/// SDL's modifier bits and the keys whose code is not their character.
const SDL_SHIFT: i32 = 0x0003;
const SDL_CTRL: i32 = 0x00C0;
const SDL_LALT: i32 = 0x0100;
const SDL_RALT: i32 = 0x0200;
const KEY_TAB: u32 = 0x09;
const KEY_ENTER: u32 = 0x0D;
const KEY_ESCAPE: u32 = 0x1B;
const KEY_SPACE: u32 = 0x20;
const KEY_KP_ENTER: u32 = 0x4000_0058;
const KEY_F1: u32 = 0x4000_003A;
const KEY_F12: u32 = 0x4000_0045;
/// Left control to right GUI: keys that only modify another.
const KEY_FIRST_MOD: u32 = 0x4000_00E0;
const KEY_LAST_MOD: u32 = 0x4000_00E7;

const CTRL: u8 = 1;
const SHIFT: u8 = 2;
const ALT: u8 = 4;

/// Room for any chord's name.
pub const NAME_BYTES: usize = 32;

const NAMED: [(&[u8], u32); 4] =
    [(b"enter", KEY_ENTER), (b"escape", KEY_ESCAPE), (b"space", KEY_SPACE), (b"tab", KEY_TAB)];
/// In the order a chord's name lists them.
const MODS: [(&[u8], u8); 3] = [(b"ctrl", CTRL), (b"shift", SHIFT), (b"alt", ALT)];

/// A key with the modifiers held: enter, escape, space, tab, a digit, a letter or F1 to F12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    key: u32,
    mods: u8,
}

impl Chord {
    /// A chord as a policy line writes it, in any case and with the modifiers in any order. `None` for any other text.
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

    /// The chord of an SDL key press, or `None` when no line can name it. Right Alt is AltGr, which types characters.
    pub fn from_sdl(sym: u32, sdl_mods: i32) -> Option<Self> {
        if sdl_mods & SDL_RALT != 0 {
            return None;
        }
        let key = match sym {
            KEY_KP_ENTER => KEY_ENTER,
            KEY_ENTER | KEY_ESCAPE | KEY_SPACE | KEY_TAB | KEY_F1..=KEY_F12 => sym,
            _ if u8::try_from(sym).is_ok_and(|b| b.is_ascii_digit() || b.is_ascii_lowercase()) => sym,
            _ => return None,
        };
        let mut mods = 0;
        for (held, bit) in [(SDL_CTRL, CTRL), (SDL_SHIFT, SHIFT), (SDL_LALT, ALT)] {
            if sdl_mods & held != 0 {
                mods |= bit;
            }
        }
        Some(Self { key, mods })
    }

    /// Writes the chord's name, `ctrl+shift+alt+key`, and answers its length.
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
        if let Some((name, _)) = NAMED.iter().find(|(_, key)| *key == self.key) {
            put(name);
        } else if self.key >= KEY_F1 {
            let f = (self.key - KEY_F1) as u8 + 1;
            put(b"f");
            if f >= 10 {
                put(b"1");
            }
            put(&[b'0' + f % 10]);
        } else {
            put(&[self.key as u8]);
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
    (KEY_FIRST_MOD..=KEY_LAST_MOD).contains(&sym)
}

fn key_named(name: &[u8]) -> Option<u32> {
    if let Some((_, key)) = NAMED.iter().find(|(n, _)| name.eq_ignore_ascii_case(n)) {
        return Some(*key);
    }
    match name {
        [b] if b.is_ascii_alphanumeric() => Some(b.to_ascii_lowercase() as u32),
        [b'f' | b'F', d @ b'1'..=b'9'] => Some(KEY_F1 + (d - b'1') as u32),
        [b'f' | b'F', b'1', d @ b'0'..=b'2'] => Some(KEY_F1 + 9 + (d - b'0') as u32),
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

    fn name(c: Chord) -> alloc::string::String {
        let mut out = [0; NAME_BYTES];
        let n = c.write(&mut out);
        alloc::string::String::from_utf8(out[..n].to_vec()).unwrap()
    }

    #[test]
    fn every_listed_chord_reads_and_writes_back() {
        for text in ["enter", "escape", "space", "tab", "0", "9", "a", "z", "f1", "f9", "f10", "f12", "ctrl+shift+alt+escape"] {
            assert_eq!(name(Chord::parse(text.as_bytes()).unwrap()), text);
        }
        assert_eq!(name(Chord::parse(b"Shift+CTRL+F11").unwrap()), "ctrl+shift+f11");
    }

    #[test]
    fn other_text_is_refused() {
        for text in ["", "+", "ctrl", "ctrl+", "+a", "ctrl+ctrl+a", "f0", "f13", "f01", "aa", "-", "a+ctrl", "super+a", "return"] {
            assert_eq!(Chord::parse(text.as_bytes()), None, "{text}");
        }
    }

    #[test]
    fn a_key_press_is_the_chord_a_line_names() {
        assert_eq!(Chord::from_sdl(0x0D, 0), Chord::parse(b"enter"));
        assert_eq!(Chord::from_sdl(KEY_KP_ENTER, 0), Chord::parse(b"enter"));
        assert_eq!(Chord::from_sdl(b'q' as u32, 0x0040), Chord::parse(b"ctrl+q"));
        assert_eq!(Chord::from_sdl(KEY_F12, 0x0002 | SDL_LALT), Chord::parse(b"shift+alt+f12"));
        assert_eq!(Chord::from_sdl(b'1' as u32, 0x1000 | 0x2000), Chord::parse(b"1"), "Num and Caps Lock are no modifiers");
    }

    #[test]
    fn an_unlisted_key_has_no_chord() {
        assert_eq!(Chord::from_sdl(b'-' as u32, 0), None);
        assert_eq!(Chord::from_sdl(0x4000_0052, 0), None, "an arrow key");
        assert_eq!(Chord::from_sdl(b'q' as u32, 0x0040 | SDL_RALT), None, "AltGr types a character");
        assert!(is_modifier(0x4000_00E1) && !is_modifier(KEY_F1));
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
