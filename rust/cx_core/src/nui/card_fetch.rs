//! Cards the server sends only when a player looks (`{"fetch":1, ...}` stand-ins, `managed/Services/Cards`).
//!
//! Two bounded tables. [`CardFetchState::ask`] remembers which elements were asked for, so each is asked once. A card line that
//! answers one of them, or whose key a stand-in [`covers`], is held in a pool of its own of [`MAX_FETCHED`] slots, apart
//! from the keys the server declared: a full pool drops the card unused the longest, and forgets that its element was
//! asked, so the next hover asks again. The owner files each card under the slot this hands out.

use alloc::vec::Vec;

use super::element_key::{WINDOW_MARK, rank, released};

/// The most fetched cards held at once.
pub const MAX_FETCHED: usize = 256;
/// The most asked elements remembered; past it the oldest is forgotten and may be asked for again.
pub const MAX_ASKS: usize = 1024;

/// One element the server was asked about.
#[derive(Clone, Debug)]
struct Ask {
    window: Vec<u8>,
    id: Vec<u8>,
    row: i32,
    /// The card key of the image it drew (`@item:1f`), empty when it drew none: a server may answer with that key.
    image: Vec<u8>,
}

impl Ask {
    fn is(&self, window: &[u8], id: &[u8], row: i32) -> bool {
        self.row == row && self.window.eq_ignore_ascii_case(window) && self.id.eq_ignore_ascii_case(id)
    }

    /// Is `key` this element's own key: `<id>` or `<id>#<row>`, either with the window in front, or its image?
    fn answered_by(&self, key: &[u8]) -> bool {
        if !self.image.is_empty() && self.image.eq_ignore_ascii_case(key) {
            return true;
        }
        let rest = match key.iter().position(|&b| b == WINDOW_MARK) {
            Some(at) if key[..at].eq_ignore_ascii_case(&self.window) => &key[at + 1..],
            Some(_) => return false,
            None => key,
        };
        let n = self.id.len();
        if rest.len() < n || !rest[..n].eq_ignore_ascii_case(&self.id) {
            return false;
        }
        let tail = &rest[n..];
        tail.is_empty() || (tail[0] == b'#' && self.row >= 0 && row_of(&tail[1..]) == Some(self.row))
    }

    /// Does `key`, exact or `<prefix>*`, name this element or its image?
    fn named_by(&self, key: &[u8]) -> bool {
        self.answered_by(key) || rank(key, &self.window, &self.id) > 0 || rank(key, &[], &self.image) > 0
    }

    /// Is this element under the wildcard release `prefix` of `family`?
    fn released_by(&self, family: &[u8], prefix: &[u8]) -> bool {
        if released(family, &self.id, prefix) || (!self.image.is_empty() && released(family, &self.image, prefix)) {
            return true;
        }
        let mut scoped = self.window.clone();
        scoped.push(WINDOW_MARK);
        scoped.extend_from_slice(&self.id);
        released(family, &scoped, prefix)
    }
}

fn row_of(digits: &[u8]) -> Option<i32> {
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    core::str::from_utf8(digits).ok()?.parse().ok()
}

/// Is `key` one whose card the stand-in `stand` stands in for? A line without a window id may be meant for any window, so
/// the stand-in's own window counts only against a line that names one. A prefix key is no element's own card.
pub fn covers(stand: &[u8], key: &[u8]) -> bool {
    if key.last() == Some(&b'*') {
        return false;
    }
    let mark = |k: &[u8]| k.iter().position(|&b| b == WINDOW_MARK);
    let (window, id, stand) = match mark(key) {
        Some(at) => (&key[..at], &key[at + 1..], stand),
        None => (&key[..0], key, mark(stand).map_or(stand, |at| &stand[at + 1..])),
    };
    let without_row = match id.iter().rposition(|&b| b == b'#') {
        Some(at) if row_of(&id[at + 1..]).is_some() => &id[..at],
        _ => id,
    };
    rank(stand, window, id) > 0 || rank(stand, window, without_row) > 0
}

#[derive(Clone, Debug)]
struct Fetched {
    key: Vec<u8>,
    /// The element it answered; `None` for a card sent unasked under a stand-in.
    ask: Option<Ask>,
    used: u64,
}

/// The asked elements and the pool of cards that answered them.
#[derive(Clone, Debug, Default)]
pub struct CardFetchState {
    asks: Vec<Ask>,
    slots: Vec<Option<Fetched>>,
    clock: u64,
}

impl CardFetchState {
    pub const fn new() -> Self {
        Self { asks: Vec::new(), slots: Vec::new(), clock: 0 }
    }

    /// True the first time the element is asked for; from then on false until it is forgotten.
    pub fn ask(&mut self, window: &[u8], id: &[u8], row: i32, image: &[u8]) -> bool {
        if id.is_empty() || self.asks.iter().any(|a| a.is(window, id, row)) {
            return false;
        }
        if self.asks.len() >= MAX_ASKS {
            self.asks.remove(0);
        }
        self.asks.push(Ask { window: window.to_vec(), id: id.to_vec(), row, image: image.to_vec() });
        true
    }

    /// Would a card line for `key` go in the pool: it answers an element asked for, or replaces a card held there?
    pub fn answers(&self, key: &[u8]) -> bool {
        self.slot_of(key).is_some() || self.asks.iter().any(|a| a.answered_by(key))
    }

    /// The slot for the card of `key`, which [`Self::answers`] or a stand-in that [`covers`] it sent here: the one it has, a
    /// free one, or that of the card unused the longest.
    pub fn put(&mut self, key: &[u8]) -> Option<usize> {
        if let Some(i) = self.find(key) {
            return Some(i);
        }
        let ask = self.asks.iter().find(|a| a.answered_by(key)).cloned();
        let slot = match self.slots.iter().position(Option::is_none) {
            Some(free) => free,
            None if self.slots.len() < MAX_FETCHED => {
                self.slots.push(None);
                self.slots.len() - 1
            }
            None => self.evict(key)?,
        };
        self.clock += 1;
        self.slots[slot] = Some(Fetched { key: key.to_vec(), ask, used: self.clock });
        Some(slot)
    }

    /// The slot of the card held under `key`, which counts as a use of it.
    pub fn find(&mut self, key: &[u8]) -> Option<usize> {
        let i = self.slot_of(key)?;
        self.clock += 1;
        if let Some(f) = &mut self.slots[i] {
            f.used = self.clock;
        }
        Some(i)
    }

    /// Drops the card unused the longest, other than `keep`'s, and forgets what it answered. Its slot, or `None` when
    /// there is no other.
    pub fn evict(&mut self, keep: &[u8]) -> Option<usize> {
        let oldest = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|f| (i, f)))
            .filter(|(_, f)| !f.key.eq_ignore_ascii_case(keep))
            .min_by_key(|(_, f)| f.used)
            .map(|(i, _)| i)?;
        let gone = self.slots[oldest].take()?;
        self.asks.retain(|a| !a.answered_by(&gone.key));
        Some(oldest)
    }

    /// Drops the card of `key` alone, its element still counted as asked: a refused answer is not asked for again.
    pub fn drop_key(&mut self, key: &[u8]) -> Option<usize> {
        let i = self.slot_of(key)?;
        self.slots[i] = None;
        Some(i)
    }

    /// The server released `key`, or sent a stand-in for it: every element it names is forgotten, and `freed` hears the
    /// slot of each card held for one.
    pub fn release_key(&mut self, key: &[u8], freed: impl FnMut(usize)) {
        self.release_where(
            |a| a.named_by(key),
            |f| f.key.eq_ignore_ascii_case(key) || (f.ask.is_none() && covers(key, &f.key)),
            freed,
        );
    }

    /// A wildcard release (`card.*=`, a login): the same for every element under `prefix`.
    pub fn release_prefix(&mut self, family: &[u8], prefix: &[u8], freed: impl FnMut(usize)) {
        self.release_where(|a| a.released_by(family, prefix), |f| released(family, &f.key, prefix), freed);
    }

    fn release_where(
        &mut self,
        ask: impl Fn(&Ask) -> bool,
        card: impl Fn(&Fetched) -> bool,
        mut freed: impl FnMut(usize),
    ) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if s.as_ref().is_some_and(|f| card(f) || f.ask.as_ref().is_some_and(&ask)) {
                *s = None;
                freed(i);
            }
        }
        self.asks.retain(|a| !ask(a));
    }

    fn slot_of(&self, key: &[u8]) -> Option<usize> {
        self.slots.iter().position(|s| s.as_ref().is_some_and(|f| f.key.eq_ignore_ascii_case(key)))
    }
}

const TIMER_OPEN: &str = "{timer.";

/// The id of the first `{timer.<id>}` in `text` at or after byte `from`, as its byte range; `None` when there is none.
pub fn next_timer(text: &str, from: usize) -> Option<(usize, usize)> {
    let mut at = from;
    loop {
        let start = at + text.get(at..)?.find(TIMER_OPEN)? + TIMER_OPEN.len();
        let end = start + text[start..].find(['}', '{', '"'])?;
        if end > start && text.as_bytes()[end] == b'}' {
            return Some((start, end));
        }
        at = start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn freed(f: impl FnOnce(&mut dyn FnMut(usize))) -> Vec<usize> {
        let mut v = Vec::new();
        f(&mut |i| v.push(i));
        v
    }

    #[test]
    fn an_element_is_asked_for_once_per_window_and_row() {
        let mut c = CardFetchState::new();
        assert!(c.ask(b"inv", b"cell_1", -1, b""));
        assert!(!c.ask(b"INV", b"Cell_1", -1, b""));
        assert!(c.ask(b"shop", b"cell_1", -1, b""), "another window's element of the same id");
        assert!(c.ask(b"inv", b"cell_1", 2, b""), "another row");
        assert!(!c.ask(b"inv", b"", -1, b""), "an element without an id cannot be answered");
    }

    #[test]
    fn only_an_asked_elements_own_key_is_an_answer() {
        let mut c = CardFetchState::new();
        c.ask(b"inv", b"cell", 3, b"@item:1f");
        for key in ["cell", "CELL#3", "inv!cell", "inv!cell#3", "@item:1f"] {
            assert!(c.answers(key.as_bytes()), "{key}");
        }
        for key in ["cell#4", "cell#", "cell#+3", "cell_2", "shop!cell", "cel*", "@item:20", ""] {
            assert!(!c.answers(key.as_bytes()), "{key}");
        }
    }

    #[test]
    fn a_stand_in_covers_the_own_keys_of_the_elements_it_names() {
        for key in ["cell_1", "CELL_1#3", "inv!cell_1", "shop!cell_1#0"] {
            assert!(covers(b"cell_*", key.as_bytes()), "{key}");
        }
        assert!(covers(b"inv!cell_*", b"inv!cell_1") && covers(b"inv!*", b"inv!cell_1#2"));
        assert!(covers(b"inv!cell_*", b"cell_1"), "a line without a window may be meant for this one");
        assert!(covers(b"cell", b"cell#2") && covers(b"@item:*", b"@item:1f"));
        assert!(!covers(b"inv!cell_*", b"shop!cell_1"), "another window");
        assert!(!covers(b"inv!*", b"cell_1"), "a whole window's stand-in does not take every line without a window");
        assert!(!covers(b"cell_*", b"cell_1*"), "a prefix key is a declared one");
        assert!(!covers(b"cell_*", b"bag_1") && !covers(b"cell_1", b"cell_10"));
    }

    #[test]
    fn a_card_sent_unasked_under_a_stand_in_goes_with_it() {
        let mut c = CardFetchState::new();
        assert_eq!(c.put(b"inv!cell_1"), Some(0));
        assert_eq!(c.put(b"slot"), Some(1));
        assert!(c.answers(b"INV!cell_1"), "a second line replaces it in place");
        assert_eq!(freed(|f| c.release_key(b"inv!cell_*", f)), [0]);
        assert_eq!(c.find(b"slot"), Some(1));
        assert_eq!(freed(|f| c.release_prefix(b"card.", b"card.", f)), [1]);
    }

    #[test]
    fn a_stand_in_sent_again_asks_again() {
        let mut c = CardFetchState::new();
        for id in [&b"cell_1"[..], b"cell_2", b"slot"] {
            c.ask(b"inv", id, -1, b"");
        }
        c.put(b"cell_1");
        assert_eq!(freed(|f| c.release_key(b"inv!cell_*", f)), [0], "the answer it held goes");
        assert!(c.ask(b"inv", b"cell_1", -1, b"") && c.ask(b"inv", b"cell_2", -1, b""), "answered or not");
        assert!(!c.ask(b"inv", b"slot", -1, b""), "an element it does not cover is left alone");
    }

    #[test]
    fn a_full_pool_drops_the_card_unused_the_longest_and_asks_for_it_again() {
        let mut c = CardFetchState::new();
        for i in 0..MAX_FETCHED {
            let id = format!("c{i}");
            assert!(c.ask(b"w", id.as_bytes(), -1, b""));
            assert_eq!(c.put(id.as_bytes()), Some(i));
        }
        assert_eq!(c.find(b"c0"), Some(0), "looking at the first makes the second the oldest");
        c.ask(b"w", b"new", -1, b"");
        assert_eq!(c.put(b"w!new"), Some(1));
        assert_eq!(c.find(b"c1"), None);
        assert!(c.ask(b"w", b"c1", -1, b""), "the dropped card is asked for again");
        assert!(!c.ask(b"w", b"c0", -1, b""));
    }

    #[test]
    fn evicting_for_a_card_never_takes_that_card() {
        let mut c = CardFetchState::new();
        c.ask(b"w", b"a", -1, b"");
        c.put(b"a");
        assert_eq!(c.evict(b"A"), None);
        assert_eq!(c.evict(b"b"), Some(0));
    }

    #[test]
    fn a_refused_answer_is_not_asked_for_again() {
        let mut c = CardFetchState::new();
        c.ask(b"w", b"a", -1, b"");
        c.put(b"a");
        assert_eq!(c.drop_key(b"a"), Some(0));
        assert_eq!(c.find(b"a"), None);
        assert!(!c.ask(b"w", b"a", -1, b""));
    }

    #[test]
    fn releasing_a_key_forgets_the_elements_it_names() {
        let mut c = CardFetchState::new();
        for id in [&b"cell_1"[..], b"cell_2", b"slot"] {
            c.ask(b"inv", id, -1, b"");
            c.put(id);
        }
        assert_eq!(freed(|f| c.release_key(b"cell_1", f)), [0]);
        assert!(c.ask(b"inv", b"cell_1", -1, b""));
        assert!(freed(|f| c.release_key(b"shop!*", f)).is_empty());
        assert_eq!(freed(|f| c.release_key(b"inv!cell_*", f)), [1]);
        assert_eq!(freed(|f| c.release_prefix(b"card.", b"card.", f)), [2]);
        assert!(c.ask(b"inv", b"slot", -1, b""));
    }

    #[test]
    fn a_timer_placeholder_is_found_wherever_it_stands() {
        assert_eq!(next_timer("a{timer.w!b}", 0), Some((8, 11)));
        assert_eq!(next_timer("{timer.a}{timer.b}", 8), Some((16, 17)), "the next one from where the last ended");
        assert_eq!(next_timer("{timer.} {timer.cd {timer.cd}", 0), Some((26, 28)), "a broken one is passed over");
        assert_eq!(next_timer("{item.name}", 0), None);
        assert_eq!(next_timer("\u{e9}{timer.a", 0), None);
    }
}
