//! Still model views (`model.<key>.still=1`, `managed/Services/Nui/NuiModelView.Still.cs`): which picture each one shows
//! and whose is drawn next.
//!
//! A still names the picture it wants by one number, a hash of everything the picture depends on. The book hands out the
//! work oldest first, keeps finished pictures so that the same wish is met at once, and lets a still keep what it shows
//! until the new picture is there. Pictures are numbers here: the owner holds the images and drops the ones
//! [`StillBook::dropped`] names.

use alloc::vec::Vec;

/// The most stills open at once.
pub const MAX_STILLS: usize = 32;
/// The most pictures kept, and the bytes they may fill, before the one unused the longest goes. A picture a still shows
/// never goes, so what is shown may pass either.
pub const MAX_PICTURES: usize = 96;
pub const MAX_BYTES: usize = 48 << 20;
/// Picture numbers from here up are the owner's own (a stand-in it painted): the book hands out none of them.
pub const FIRST_OWNERS_ID: u32 = 1 << 31;
/// How often one wish is drawn when its picture does not come out whole, and the wait after the first try (doubled
/// after each).
const MAX_TRIES: u8 = 4;
const RETRY_MS: u64 = 400;
/// How long the picture of a closed still can be taken over by one that opens in its place.
const LEFT_MS: u64 = 500;
/// How far apart two rectangles may lie and count as the same place, in display pixels.
const SAME_PLACE: f32 = 1.5;

/// Mixes `bytes` and their length into `hash` (FNV-1a).
pub fn mix(hash: u64, bytes: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    let len = (bytes.len() as u64).to_le_bytes();
    len.iter().chain(bytes).fold(hash, |h, &b| (h ^ u64::from(b)).wrapping_mul(PRIME))
}

/// The seed of a wish built with [`mix`].
pub const SEED: u64 = 0xcbf2_9ce4_8422_2325;

#[derive(Clone, Copy, Debug, Default)]
struct Still {
    open: bool,
    /// The picture asked for (0: none, the still shows nothing), and whether it needs no more work.
    want: u64,
    settled: bool,
    /// The wish being drawn for it now (0: none).
    job: u64,
    /// The picture it shows, 0 for none: the wanted one, or an older one until that is there.
    shows: u32,
    /// Its turn, and what a wish that failed waits for.
    turn: u64,
    tries: u8,
    not_before: u64,
    place: Option<[f32; 4]>,
}

#[derive(Clone, Copy, Debug)]
struct Picture {
    id: u32,
    /// The wish it was drawn for. Only a `whole` one answers it.
    key: u64,
    whole: bool,
    bytes: usize,
    used: u64,
}

/// What a closed still showed, and where.
#[derive(Clone, Copy, Debug)]
struct Left {
    picture: u32,
    place: [f32; 4],
    until: u64,
}

/// The stills and their pictures.
#[derive(Clone, Debug)]
pub struct StillBook {
    stills: [Still; MAX_STILLS],
    pictures: Vec<Picture>,
    left: Vec<Left>,
    clock: u64,
    last_id: u32,
}

impl Default for StillBook {
    fn default() -> Self {
        Self::new()
    }
}

impl StillBook {
    pub const fn new() -> Self {
        const CLOSED: Still = Still {
            open: false,
            want: 0,
            settled: false,
            job: 0,
            shows: 0,
            turn: 0,
            tries: 0,
            not_before: 0,
            place: None,
        };
        Self { stills: [CLOSED; MAX_STILLS], pictures: Vec::new(), left: Vec::new(), clock: 0, last_id: 0 }
    }

    /// A new still's place in the book, or `None` when [`MAX_STILLS`] are open.
    pub fn open(&mut self) -> Option<usize> {
        let i = self.stills.iter().position(|s| !s.open)?;
        self.stills[i] = Still { open: true, settled: true, ..Still::default() };
        Some(i)
    }

    /// The still is gone. What it showed stays for one that opens in the same place.
    pub fn close(&mut self, i: usize, now: u64) {
        let Some(s) = self.get(i).copied() else { return };
        self.stills[i] = Still::default();
        if let (true, Some(place)) = (s.shows != 0, s.place) {
            self.left.push(Left { picture: s.shows, place, until: now + LEFT_MS });
        }
    }

    /// The picture still `i` is to show; 0 for none. A picture kept from before is shown at once. Else the still queues
    /// and keeps what it shows; one that waits already keeps its turn.
    pub fn want(&mut self, i: usize, key: u64) {
        let Some(s) = self.get(i).copied() else { return };
        if s.want == key {
            return;
        }
        let kept = self.find(key);
        self.clock += 1;
        let s = &mut self.stills[i];
        if s.settled {
            s.turn = self.clock;
        }
        s.want = key;
        s.tries = 0;
        s.not_before = 0;
        s.settled = key == 0 || kept.is_some();
        if s.settled {
            s.shows = kept.unwrap_or(0);
        }
    }

    /// The still to draw next and its wish, now counted as being drawn. Two stills with one wish are drawn once.
    pub fn next(&mut self, now: u64) -> Option<(usize, u64)> {
        let i = self
            .stills
            .iter()
            .enumerate()
            .filter(|(_, s)| s.open && !s.settled && s.job == 0 && now >= s.not_before)
            .filter(|(_, s)| !self.stills.iter().any(|o| o.job == s.want))
            .min_by_key(|(_, s)| s.turn)
            .map(|(i, _)| i)?;
        self.stills[i].job = self.stills[i].want;
        Some((i, self.stills[i].want))
    }

    /// The picture being drawn for still `i` is there: its number, or 0 when nothing was being drawn for it. One that is not
    /// `whole` (something it shows had not loaded) is shown, but drawn again later and never kept. A still that shows the
    /// picture of a newer wish already keeps that one.
    pub fn finished(&mut self, i: usize, bytes: usize, whole: bool, now: u64) -> u32 {
        let key = self.take_job(i);
        if key == 0 {
            return 0;
        }
        self.clock += 1;
        self.last_id = self.last_id % (FIRST_OWNERS_ID - 1) + 1;
        let id = self.last_id;
        self.pictures.push(Picture { id, key, whole, bytes, used: self.clock });
        if self.stills[i].want != 0 && !self.stills[i].settled {
            self.stills[i].shows = id;
        }
        if whole {
            for s in self.stills.iter_mut().filter(|s| s.open && s.want == key) {
                s.shows = id;
                s.settled = true;
            }
        } else {
            self.again(i, key, now);
        }
        id
    }

    /// Nothing could be drawn for still `i`: it keeps what it shows and is tried again later. After the last try it shows
    /// nothing, unless an earlier try for the same wish gave it a picture: an older wish's would stay for good.
    pub fn failed(&mut self, i: usize, now: u64) {
        let key = self.take_job(i);
        if key == 0 {
            return;
        }
        self.again(i, key, now);
        let s = self.stills[i];
        if s.want == key && s.settled && !self.pictures.iter().any(|p| p.id == s.shows && p.key == key) {
            self.stills[i].shows = 0;
        }
    }

    /// The picture still `i` shows, 0 for none.
    pub fn shows(&self, i: usize) -> u32 {
        self.get(i).map_or(0, |s| s.shows)
    }

    /// Where still `i` was drawn on screen (x, y, width, height).
    pub fn place(&mut self, i: usize, at: [f32; 4]) {
        if self.get(i).is_some() && at[2] > 0.0 && at[3] > 0.0 {
            self.stills[i].place = Some(at);
        }
    }

    /// A still that shows nothing yet takes over the picture of one that closed in its place a moment ago: a tile whose
    /// image was given another name does not blink. Run after the frame's closings and places.
    pub fn take_over(&mut self, now: u64) {
        self.left.retain(|l| now < l.until);
        if self.left.is_empty() {
            return;
        }
        for s in self.stills.iter_mut().filter(|s| s.open && s.shows == 0 && !s.settled) {
            let Some(at) = s.place else { continue };
            let same = |l: &&Left| l.place.iter().zip(&at).all(|(a, b)| (a - b).abs() <= SAME_PLACE);
            if let Some(l) = self.left.iter().rev().find(same) {
                s.shows = l.picture;
            }
        }
    }

    /// A picture that is no longer kept, for the owner to free; 0 when there is none. Asked until it answers 0.
    pub fn dropped(&mut self) -> u32 {
        let full = self.pictures.len() > MAX_PICTURES || self.pictures.iter().map(|p| p.bytes).sum::<usize>() > MAX_BYTES;
        let shown = |id: u32| self.stills.iter().any(|s| s.shows == id) || self.left.iter().any(|l| l.picture == id);
        let oldest = self
            .pictures
            .iter()
            .enumerate()
            .filter(|(_, p)| (full || !p.whole) && !shown(p.id))
            .min_by_key(|(_, p)| (p.whole, p.used))
            .map(|(at, _)| at);
        oldest.map_or(0, |at| self.pictures.swap_remove(at).id)
    }

    /// Every picture is gone (the device was lost): each still is drawn again.
    pub fn lost(&mut self) {
        self.pictures.clear();
        self.left.clear();
        for s in self.stills.iter_mut().filter(|s| s.open) {
            s.settled = s.want == 0;
            s.job = 0;
            s.shows = 0;
            s.tries = 0;
            s.not_before = 0;
        }
    }

    fn get(&self, i: usize) -> Option<&Still> {
        self.stills.get(i).filter(|s| s.open)
    }

    fn take_job(&mut self, i: usize) -> u64 {
        if self.get(i).is_none() { 0 } else { core::mem::take(&mut self.stills[i].job) }
    }

    /// The kept picture of a wish, which counts as a use of it.
    fn find(&mut self, key: u64) -> Option<u32> {
        if key == 0 {
            return None;
        }
        self.clock += 1;
        let p = self.pictures.iter_mut().find(|p| p.whole && p.key == key)?;
        p.used = self.clock;
        Some(p.id)
    }

    /// The try for `key` did not end the work on still `i`: another after a wait, or, tried often enough, it rests as it is.
    /// A still that wants something else by now goes on with that at once.
    fn again(&mut self, i: usize, key: u64, now: u64) {
        let s = &mut self.stills[i];
        if s.want != key {
            return;
        }
        s.tries += 1;
        s.settled = s.tries >= MAX_TRIES;
        s.not_before = now + (RETRY_MS << (s.tries - 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: [f32; 4] = [10.0, 20.0, 64.0, 96.0];

    fn drawn(b: &mut StillBook, i: usize, key: u64) -> u32 {
        b.want(i, key);
        assert_eq!(b.next(0), Some((i, key)));
        b.finished(i, 100, true, 0)
    }

    #[test]
    fn a_wish_is_the_bytes_and_where_each_part_ends() {
        let of = |parts: &[&[u8]]| parts.iter().fold(SEED, |h, p| mix(h, p));
        assert_eq!(of(&[b"head=1", b"hair=2"]), of(&[b"head=1", b"hair=2"]));
        assert_ne!(of(&[b"head=1", b"hair=2"]), of(&[b"head=1h", b"air=2"]));
        assert_ne!(of(&[b"", b"a"]), of(&[b"a", b""]));
    }

    #[test]
    fn stills_are_drawn_in_the_order_they_asked() {
        let mut b = StillBook::new();
        let ids: Vec<usize> = (0..3).map(|_| b.open().unwrap()).collect();
        b.want(ids[2], 30);
        b.want(ids[0], 10);
        b.want(ids[1], 20);
        assert_eq!(b.next(0), Some((ids[2], 30)));
        assert_eq!(b.next(0), Some((ids[0], 10)));
        assert_eq!(b.next(0), Some((ids[1], 20)));
        assert_eq!(b.next(0), None, "each is being drawn");
    }

    #[test]
    fn the_thirty_third_still_finds_no_place() {
        let mut b = StillBook::new();
        for _ in 0..MAX_STILLS {
            assert!(b.open().is_some());
        }
        assert_eq!(b.open(), None);
        b.close(5, 0);
        assert_eq!(b.open(), Some(5));
    }

    #[test]
    fn a_still_keeps_its_picture_until_the_new_one_is_there() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        assert_eq!(b.shows(i), 0);
        let first = drawn(&mut b, i, 1);
        assert_eq!(b.shows(i), first);
        b.want(i, 2);
        assert_eq!(b.shows(i), first);
        b.next(0);
        assert_eq!(b.shows(i), first);
        let second = b.finished(i, 100, true, 0);
        assert_eq!(b.shows(i), second);
        assert_eq!(b.next(0), None);
    }

    #[test]
    fn the_same_wish_again_is_met_at_once() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        let first = drawn(&mut b, i, 1);
        drawn(&mut b, i, 2);
        b.want(i, 1);
        assert_eq!((b.shows(i), b.next(0)), (first, None));
        b.close(i, 0);
        let j = b.open().unwrap();
        b.want(j, 1);
        assert_eq!((b.shows(j), b.next(0)), (first, None), "another still, a later page");
    }

    #[test]
    fn two_stills_with_one_wish_are_drawn_once() {
        let mut b = StillBook::new();
        let (i, j) = (b.open().unwrap(), b.open().unwrap());
        b.want(i, 1);
        b.want(j, 1);
        assert_eq!(b.next(0), Some((i, 1)));
        assert_eq!(b.next(0), None);
        let p = b.finished(i, 100, true, 0);
        assert_eq!((b.shows(i), b.shows(j), b.next(0)), (p, p, None));
    }

    #[test]
    fn a_wish_that_keeps_changing_still_makes_progress() {
        let mut b = StillBook::new();
        let (i, j) = (b.open().unwrap(), b.open().unwrap());
        b.want(i, 1);
        b.want(j, 50);
        b.want(i, 2);
        assert_eq!(b.next(0), Some((i, 2)), "a change does not lose the turn");
        b.want(i, 3);
        let p = b.finished(i, 100, true, 0);
        assert_eq!(b.shows(i), p, "the picture of a moment ago is shown on the way");
        assert_eq!(b.next(0), Some((i, 3)), "it asked before the other did");
        assert_eq!(b.next(0), Some((j, 50)));
    }

    #[test]
    fn a_picture_that_is_not_whole_is_shown_and_drawn_again() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        b.want(i, 1);
        b.next(0);
        let p = b.finished(i, 100, false, 0);
        assert_eq!(b.shows(i), p);
        assert_eq!(b.next(0), None, "not at once");
        assert_eq!(b.next(RETRY_MS), Some((i, 1)));
        let q = b.finished(i, 100, true, 0);
        assert_eq!((b.shows(i), b.dropped(), b.dropped()), (q, p, 0), "the first one is not kept");
    }

    #[test]
    fn a_wish_nothing_can_draw_is_given_up_until_it_changes() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        b.want(i, 1);
        for n in 0..u64::from(MAX_TRIES) {
            assert_eq!(b.next(n << 20), Some((i, 1)), "try {n}");
            b.failed(i, n << 20);
        }
        assert_eq!(b.next(u64::MAX), None);
        b.want(i, 2);
        assert_eq!(b.next(0), Some((i, 2)));
    }

    #[test]
    fn a_late_picture_does_not_replace_the_one_wanted_by_then() {
        for whole in [true, false] {
            let mut b = StillBook::new();
            let i = b.open().unwrap();
            let first = drawn(&mut b, i, 1);
            b.want(i, 2);
            assert_eq!(b.next(0), Some((i, 2)));
            b.want(i, 1);
            assert_ne!(b.finished(i, 100, whole, 0), 0);
            assert_eq!((b.shows(i), b.next(u64::MAX)), (first, None), "whole: {whole}");
        }
    }

    #[test]
    fn a_wish_given_up_does_not_leave_an_older_picture_up() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        let old = drawn(&mut b, i, 1);
        b.place(i, AT);
        b.want(i, 2);
        for n in 0..u64::from(MAX_TRIES) {
            assert_eq!(b.shows(i), old, "try {n}");
            assert_eq!(b.next(n << 20), Some((i, 2)));
            b.failed(i, n << 20);
        }
        assert_eq!((b.shows(i), b.next(u64::MAX)), (0, None));
        let j = b.open().unwrap();
        b.want(j, 1);
        b.place(j, AT);
        b.close(j, 0);
        b.take_over(0);
        assert_eq!(b.shows(i), 0, "nor does it take one over");
        b.want(i, 1);
        assert_eq!(b.shows(i), old);
    }

    #[test]
    fn a_wish_given_up_keeps_the_picture_an_earlier_try_gave() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        drawn(&mut b, i, 1);
        b.want(i, 2);
        b.next(0);
        let part = b.finished(i, 100, false, 0);
        for n in 1..u64::from(MAX_TRIES) {
            assert_eq!(b.next(n << 20), Some((i, 2)));
            b.failed(i, n << 20);
        }
        assert_eq!((b.shows(i), b.next(u64::MAX), b.dropped()), (part, None, 0));
    }

    #[test]
    fn a_still_with_nothing_to_show_shows_nothing() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        drawn(&mut b, i, 1);
        b.want(i, 0);
        assert_eq!((b.shows(i), b.next(0)), (0, None));
        b.want(i, 9);
        b.next(0);
        b.want(i, 0);
        b.finished(i, 100, true, 0);
        assert_eq!(b.shows(i), 0, "a picture that comes too late is not shown");
    }

    #[test]
    fn a_still_takes_over_the_picture_that_closed_in_its_place() {
        let mut b = StillBook::new();
        let (i, j) = (b.open().unwrap(), b.open().unwrap());
        let p = drawn(&mut b, i, 1);
        b.place(i, AT);
        b.close(i, 1000);
        b.want(j, 2);
        b.take_over(1000);
        assert_eq!(b.shows(j), 0, "not before its place is known");
        b.place(j, [AT[0] + 1.0, AT[1], AT[2], AT[3]]);
        b.take_over(1000);
        assert_eq!(b.shows(j), p);
        assert_eq!(b.next(1000), Some((j, 2)), "and is drawn all the same");
        let k = b.open().unwrap();
        b.want(k, 3);
        b.place(k, [300.0, 20.0, 64.0, 96.0]);
        b.take_over(1000);
        assert_eq!(b.shows(k), 0, "another place");
        b.place(k, AT);
        b.take_over(1000 + LEFT_MS);
        assert_eq!(b.shows(k), 0, "too late");
    }

    #[test]
    fn the_picture_unused_the_longest_goes_and_never_one_that_is_shown() {
        let mut b = StillBook::new();
        let (i, held) = (b.open().unwrap(), b.open().unwrap());
        let shown = drawn(&mut b, held, 1);
        let second = drawn(&mut b, i, 2);
        for key in 3..=MAX_PICTURES as u64 {
            drawn(&mut b, i, key);
        }
        assert_eq!(b.dropped(), 0);
        drawn(&mut b, i, 1000);
        assert_eq!((b.dropped(), b.dropped()), (second, 0));
        assert_eq!(b.shows(held), shown);
    }

    #[test]
    fn large_pictures_go_by_their_bytes() {
        let mut b = StillBook::new();
        let i = b.open().unwrap();
        b.want(i, 1);
        b.next(0);
        let first = b.finished(i, MAX_BYTES, true, 0);
        assert_eq!(b.dropped(), 0);
        b.want(i, 2);
        b.next(0);
        b.finished(i, MAX_BYTES, true, 0);
        assert_eq!((b.dropped(), b.dropped()), (first, 0), "one shown on its own may fill the room");
    }

    #[test]
    fn a_lost_device_has_every_still_drawn_again() {
        let mut b = StillBook::new();
        let (i, j) = (b.open().unwrap(), b.open().unwrap());
        drawn(&mut b, i, 1);
        b.want(j, 2);
        b.next(0);
        b.lost();
        assert_eq!((b.shows(i), b.dropped()), (0, 0));
        assert_eq!(b.finished(j, 100, true, 0), 0, "what was being drawn went with it");
        assert_eq!((b.next(0), b.next(0), b.next(0)), (Some((i, 1)), Some((j, 2)), None));
    }

    #[test]
    fn a_place_out_of_the_book_is_no_still() {
        let mut b = StillBook::new();
        b.want(MAX_STILLS, 1);
        b.place(0, AT);
        b.close(3, 0);
        assert_eq!((b.shows(99), b.finished(0, 1, true, 0), b.next(0)), (0, 0, None));
    }
}
