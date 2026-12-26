//! The number a server's hotkey goes by (`docs/hotkeys-server-contract.md`): the SDL key code, or [`MOUSE_BASE`] plus the
//! mouse button, with a bit for each modifier. A key capture and the hotkey match both read a press through here, so what
//! was captured is what fires.

pub const MOD_CTRL: i32 = 1 << 25;
pub const MOD_SHIFT: i32 = 1 << 26;
pub const MOD_ALT: i32 = 1 << 27;
pub const MOD_MASK: i32 = MOD_CTRL | MOD_SHIFT | MOD_ALT;
/// Mouse button N is `MOUSE_BASE + N`, by SDL's numbers.
pub const MOUSE_BASE: i32 = 1 << 28;

pub const KEY_ENTER: u32 = 0x0D;
pub const KEY_KP_ENTER: u32 = 0x4000_0058;

/// SDL's modifier bits. A layout may report its AltGr as the mode key.
const SDL_SHIFT: i32 = 0x0003;
const SDL_LCTRL: i32 = 0x0040;
const SDL_RCTRL: i32 = 0x0080;
const SDL_LALT: i32 = 0x0100;
const SDL_RALT: i32 = 0x0200;
const SDL_MODE: i32 = 0x4000;

/// The modifier bits of an SDL modifier state. Right Alt is Alt. Windows reports AltGr as left Ctrl and right Alt, so a
/// left Ctrl held with right Alt does not count.
pub const fn mods_of(sdl_mods: i32) -> i32 {
    let alt_gr = sdl_mods & (SDL_RALT | SDL_MODE) != 0;
    let ctrl = if alt_gr { SDL_RCTRL } else { SDL_LCTRL | SDL_RCTRL };
    let mut bits = 0;
    if sdl_mods & ctrl != 0 {
        bits |= MOD_CTRL;
    }
    if sdl_mods & SDL_SHIFT != 0 {
        bits |= MOD_SHIFT;
    }
    if alt_gr || sdl_mods & SDL_LALT != 0 {
        bits |= MOD_ALT;
    }
    bits
}

/// The key a press counts as: the engine turns the keypad's Enter into Enter before anything after it sees the press.
pub const fn key_of(sym: u32) -> u32 {
    if sym == KEY_KP_ENTER { KEY_ENTER } else { sym }
}

/// The code of a press: an SDL key code, or a mouse button as its negative.
pub const fn code_of(press: i32, sdl_mods: i32) -> i32 {
    let base = if press < 0 { MOUSE_BASE.wrapping_sub(press) } else { key_of(press as u32) as i32 };
    base | mods_of(sdl_mods)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_the_key_with_its_modifiers() {
        assert_eq!(code_of(b'f' as i32, 0), 102);
        assert_eq!(code_of(b'f' as i32, SDL_RCTRL), MOD_CTRL | 102);
        assert_eq!(code_of(0x4000_003A, 0x0002 | SDL_LALT), MOD_SHIFT | MOD_ALT | 0x4000_003A);
        assert_eq!(code_of(b'1' as i32, 0x1000 | 0x2000 | 0x8000), 49, "the three locks are no modifiers");
    }

    #[test]
    fn right_alt_is_alt() {
        assert_eq!(mods_of(SDL_RALT), MOD_ALT);
        assert_eq!(mods_of(SDL_MODE), MOD_ALT);
        assert_eq!(mods_of(SDL_LCTRL | SDL_RALT), MOD_ALT, "AltGr as Windows reports it");
        assert_eq!(mods_of(SDL_RCTRL | SDL_RALT | SDL_SHIFT), MOD_MASK);
    }

    #[test]
    fn a_mouse_button_is_past_the_mouse_base() {
        assert_eq!(code_of(-4, 0), MOUSE_BASE + 4);
        assert_eq!(code_of(-2, SDL_LCTRL), MOD_CTRL | (MOUSE_BASE + 2));
    }

    #[test]
    fn the_keypad_enter_is_enter() {
        assert_eq!(code_of(KEY_KP_ENTER as i32, 0), 13);
        assert_eq!(code_of(0x4000_0059, 0), 0x4000_0059, "the other keypad keys keep their own codes");
    }
}
