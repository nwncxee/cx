//! Which policy key names a NUI element: the one resolver every element-keyed family uses (`timer.`, `flip.`,
//! `filter.`, `press.`, `card.`, `drag.`, `held.pick.`).
//!
//! A key is written against an element's JSON `id` in one of four ways, listed from the one that wins to the one that
//! loses: `<window id>!<id>`, `<window id>!<prefix>*`, `<id>`, `<prefix>*`. Of two prefixes the longer wins. Letters
//! compare without regard to ASCII case, as every policy key does. `!` never occurs in an element id, so the first one
//! ends the window id. `<window id>!*` names every element of a window; a lone `*` names nothing, because a policy line
//! spells "release" that way.

use alloc::vec::Vec;

/// Splits a window's id from the rest of a key.
pub const WINDOW_MARK: u8 = b'!';

const SCOPED: u32 = 1 << 31;
const EXACT: u32 = 1 << 30;

/// How well `key` names the element `id` of the window `window`: `0` not at all, and of two keys that do, the higher
/// rank wins. An empty `id` is an element without one, which nothing names.
pub fn rank(key: &[u8], window: &[u8], id: &[u8]) -> u32 {
    if id.is_empty() {
        return 0;
    }
    match key.iter().position(|&b| b == WINDOW_MARK) {
        Some(at) => {
            if at == 0 || !key[..at].eq_ignore_ascii_case(window) {
                return 0;
            }
            match rank_id(&key[at + 1..], id, true) {
                0 => 0,
                r => r | SCOPED,
            }
        }
        None => rank_id(key, id, false),
    }
}

fn rank_id(pattern: &[u8], id: &[u8], star_alone: bool) -> u32 {
    if let Some((b'*', prefix)) = pattern.split_last().map(|(l, p)| (*l, p)) {
        let named = id.len() >= prefix.len() && id[..prefix.len()].eq_ignore_ascii_case(prefix);
        if !named || (prefix.is_empty() && !star_alone) {
            return 0;
        }
        return prefix.len() as u32 + 1;
    }
    if pattern.eq_ignore_ascii_case(id) { EXACT } else { 0 }
}

/// The best of `keys` for an element: its place in the sequence, or `None`. Of two equal ranks the first wins.
pub fn best<'a>(keys: impl Iterator<Item = &'a [u8]>, window: &[u8], id: &[u8]) -> Option<usize> {
    let mut found = None;
    let mut top = 0;
    for (i, k) in keys.enumerate() {
        let r = rank(k, window, id);
        if r > top {
            top = r;
            found = Some(i);
        }
    }
    found
}

/// A family's keys, each with the slot its owner filed the value under. Lookups allocate nothing.
#[derive(Clone, Debug, Default)]
pub struct ElementKeys {
    keys: Vec<(Vec<u8>, u32)>,
}

impl ElementKeys {
    pub const fn new() -> Self {
        Self { keys: Vec::new() }
    }

    pub fn add(&mut self, key: &[u8], slot: u32) {
        self.keys.push((key.to_vec(), slot));
    }

    /// The slot of the key that names the element, or `None`.
    pub fn find(&self, window: &[u8], id: &[u8]) -> Option<u32> {
        best(self.keys.iter().map(|(k, _)| k.as_slice()), window, id).map(|i| self.keys[i].1)
    }
}

/// The key an `element.*`-style release drops: does the full policy key `family` + `key` start with `prefix`, without
/// regard to case? An empty prefix drops everything.
pub fn released(family: &[u8], key: &[u8], prefix: &[u8]) -> bool {
    let n = family.len().min(prefix.len());
    family[..n].eq_ignore_ascii_case(&prefix[..n])
        && key.len() >= prefix.len() - n
        && key[..prefix.len() - n].eq_ignore_ascii_case(&prefix[n..])
}

/// Does an empty value for `line` drop `key`? `line` itself, and when it ends in `*` every key that starts with what
/// stands before the star, without regard to case.
pub fn emptied(line: &[u8], key: &[u8]) -> bool {
    match line.split_last() {
        Some((b'*', prefix)) => key.len() >= prefix.len() && key[..prefix.len()].eq_ignore_ascii_case(prefix),
        _ => key.eq_ignore_ascii_case(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_beats_unscoped_and_exact_beats_prefix() {
        let id = b"slot_head";
        let order: [&[u8]; 5] = [b"inv!slot_head", b"inv!slot_*", b"inv!*", b"slot_head", b"slot_*"];
        for pair in order.windows(2) {
            assert!(rank(pair[0], b"inv", id) > rank(pair[1], b"inv", id), "{pair:?}");
        }
        assert_eq!(rank(b"slot_hands", b"inv", id), 0);
        assert_eq!(rank(b"shop!slot_head", b"inv", id), 0, "another window's key");
        assert_eq!(rank(b"slot_head", b"", id), EXACT, "an unscoped key needs no window");
        assert_eq!(rank(b"!slot_head", b"", id), 0, "a key with an empty window id names nothing");
    }

    #[test]
    fn a_window_id_is_never_matched_as_an_element_prefix() {
        assert_eq!(rank(b"inv*", b"inventory", b"slot"), 0);
        assert_eq!(rank(b"inv*", b"other", b"inventory"), 4);
    }

    #[test]
    fn a_lone_star_names_nothing_and_an_element_without_an_id_is_never_named() {
        assert_eq!(rank(b"*", b"inv", b"slot"), 0);
        assert_eq!(rank(b"inv!*", b"inv", b"slot"), SCOPED | 1);
        assert_eq!(rank(b"inv!*", b"inv", b""), 0);
    }

    #[test]
    fn case_does_not_matter() {
        assert_eq!(rank(b"INV!Slot_*", b"inv", b"slot_head"), SCOPED | 6);
    }

    #[test]
    fn the_longest_prefix_wins_whatever_the_order() {
        let mut k = ElementKeys::new();
        k.add(b"sl*", 7);
        k.add(b"slot_*", 8);
        k.add(b"slot*", 9);
        assert_eq!(k.find(b"w", b"slot_head"), Some(8));
        assert_eq!(k.find(b"w", b"slots"), Some(9));
        assert_eq!(k.find(b"w", b"bag"), None);
    }

    #[test]
    fn a_release_covers_the_family_and_the_keys_under_a_prefix() {
        assert!(released(b"timer.", b"a", b""));
        assert!(released(b"timer.", b"a", b"timer."));
        assert!(released(b"timer.", b"win!a", b"timer.WIN!"));
        assert!(!released(b"timer.", b"a", b"timer.b"));
        assert!(!released(b"timer.", b"a", b"flip."));
        assert!(!released(b"timer.", b"a", b"timer.abc"));
    }

    #[test]
    fn an_empty_value_drops_the_key_and_under_a_star_all_that_start_so() {
        assert!(emptied(b"slot_1", b"SLOT_1"));
        assert!(!emptied(b"slot_1", b"slot_10"));
        assert!(!emptied(b"slot_1", b"slot_*"));
        for key in [&b"slot_*"[..], b"Slot_1", b"slot_", b"slot_1*"] {
            assert!(emptied(b"slot_*", key), "{key:?}");
        }
        for key in [&b"slot"[..], b"bag_1", b"inv!slot_1"] {
            assert!(!emptied(b"slot_*", key), "{key:?}");
        }
        assert!(emptied(b"INV!*", b"inv!slot_1"));
    }
}
