//! The server windows the player locked in place: a short list of window ids, and the one line of text the
//! `nui.lockedwindows` setting keeps them as.

use alloc::string::String;
use alloc::vec::Vec;

/// The most windows remembered; locking one more forgets the one locked first.
pub const MAX_LOCKED: usize = 128;
/// The longest id compared: what a nuklear window name has room for after `JsonWindow::`.
pub const LOCK_ID_BYTES: usize = 51;

const SEPARATOR: u8 = b';';
const ESCAPE: u8 = b'%';

#[inline]
fn cut(id: &[u8]) -> &[u8] {
    &id[..id.len().min(LOCK_ID_BYTES)]
}

/// What a settings line could not carry as it is: the list's own signs, blanks, quotes, comment signs, and any
/// byte outside printable ASCII.
#[inline]
fn needs_escape(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'/'))
}

#[inline]
fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|d| d as u8)
}

fn unescape(part: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(part.len());
    let mut i = 0;
    while i < part.len() {
        if part[i] == ESCAPE
            && i + 2 < part.len()
            && let (Some(hi), Some(lo)) = (hex(part[i + 1]), hex(part[i + 2]))
        {
            out.push(hi << 4 | lo);
            i += 3;
        } else {
            out.push(part[i]);
            i += 1;
        }
    }
    out
}

/// The locked windows' ids, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LockList {
    ids: Vec<Vec<u8>>,
}

impl LockList {
    pub const fn new() -> Self {
        Self { ids: Vec::new() }
    }

    /// Reads the setting's text; empty and repeated ids are dropped.
    pub fn parse(text: &[u8]) -> Self {
        let mut list = Self::new();
        for part in text.split(|&b| b == SEPARATOR) {
            let id = unescape(part.trim_ascii());
            if !id.is_empty() && !list.contains(&id) && list.ids.len() < MAX_LOCKED {
                list.ids.push(cut(&id).to_vec());
            }
        }
        list
    }

    /// The setting's text, which [`LockList::parse`] reads back.
    pub fn to_text(&self) -> String {
        const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        let mut out = String::new();
        for id in &self.ids {
            if !out.is_empty() {
                out.push(SEPARATOR as char);
            }
            for &b in id {
                if needs_escape(b) {
                    out.push(ESCAPE as char);
                    out.push(DIGITS[(b >> 4) as usize] as char);
                    out.push(DIGITS[(b & 15) as usize] as char);
                } else {
                    out.push(b as char);
                }
            }
        }
        out
    }

    /// Allocation-free: asked for every server window on every frame.
    #[inline]
    pub fn contains(&self, id: &[u8]) -> bool {
        !id.is_empty() && self.ids.iter().any(|x| x.as_slice() == cut(id))
    }

    /// Locks an unlocked window and unlocks a locked one; true when it is locked now. A window without an id
    /// cannot be told from another, so it stays unlocked.
    pub fn toggle(&mut self, id: &[u8]) -> bool {
        let id = cut(id);
        if id.is_empty() {
            return false;
        }
        if let Some(at) = self.ids.iter().position(|x| x.as_slice() == id) {
            self.ids.remove(at);
            return false;
        }
        if self.ids.len() >= MAX_LOCKED {
            self.ids.remove(0);
        }
        self.ids.push(id.to_vec());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_reads_back_what_it_wrote() {
        let mut l = LockList::new();
        assert!(l.toggle(b"party_bar"));
        assert!(l.toggle(b"a;b%3B c=\"#\n"));
        assert!(l.toggle("sk\u{e4}rm".as_bytes()));
        let text = l.to_text();
        assert!(text.is_ascii() && !text.contains([' ', '"', '#', '\n', '=']));
        assert_eq!(text.matches(';').count(), 2);
        assert_eq!(LockList::parse(text.as_bytes()), l);
    }

    #[test]
    fn toggling_twice_unlocks() {
        let mut l = LockList::parse(b"one;two");
        assert!(l.contains(b"one") && !l.contains(b"three"));
        assert!(!l.toggle(b"one"));
        assert!(!l.contains(b"one") && l.contains(b"two"));
        assert_eq!(l.to_text(), "two");
    }

    #[test]
    fn a_window_without_an_id_is_never_locked() {
        let mut l = LockList::new();
        assert!(!l.toggle(b""));
        assert!(!l.contains(b""));
        assert_eq!(l.to_text(), "");
        assert_eq!(LockList::parse(b" ;; one ;one"), LockList::parse(b"one"));
    }

    #[test]
    fn a_long_id_is_known_by_what_nuklear_keeps_of_it() {
        let long = [b'x'; 80];
        let mut l = LockList::new();
        assert!(l.toggle(&long));
        assert!(l.contains(&long[..LOCK_ID_BYTES]) && l.contains(&long));
        assert!(!l.contains(&long[..LOCK_ID_BYTES - 1]));
    }

    #[test]
    fn a_full_list_forgets_the_oldest() {
        let mut l = LockList::new();
        for i in 0..=MAX_LOCKED {
            assert!(l.toggle(alloc::format!("w{i}").as_bytes()));
        }
        assert!(!l.contains(b"w0") && l.contains(b"w1") && l.contains(b"w128"));
    }

    #[test]
    fn a_broken_escape_is_text() {
        assert!(LockList::parse(b"a%zz;b%4").contains(b"a%zz"));
        assert!(LockList::parse(b"a%zz;b%4").contains(b"b%4"));
    }
}
