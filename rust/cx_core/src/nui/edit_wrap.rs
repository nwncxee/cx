//! The rows of a multi-line NUI text field that wraps (`wrap.<id>=1`, `docs/ui-policy-contract.md`), and where its caret goes.
//!
//! A row is a range of the text itself, so nothing is ever added to it. Offsets in bytes are for nuklear's text clamp,
//! glyph numbers for its caret and selection. A caret has one place at a soft break, the start of the next row, so the
//! last place on a wrapped row is before its last glyph.

use alloc::vec::Vec;

/// How many bytes the glyph at the start of `b` takes, as the game's `nk_utf_decode` steps: a stray or cut sequence counts
/// for what it holds, and one the text ends inside is one last glyph.
fn glyph_len(b: &[u8]) -> usize {
    let need = match b.first() {
        None => return 0,
        Some(0xC0..=0xDF) => 2,
        Some(0xE0..=0xEF) => 3,
        Some(_) => return 1,
    };
    (1..need).find(|&i| b.get(i).is_none_or(|c| c & 0xC0 != 0x80)).unwrap_or(need)
}

/// Does nuklear stop counting glyphs here, because the text ends inside a sequence?
fn is_cut(b: &[u8]) -> bool {
    let need = match b.first() {
        Some(0xC0..=0xDF) => 2,
        Some(0xE0..=0xEF) => 3,
        _ => return false,
    };
    b.len() < need && b[1..].iter().all(|c| c & 0xC0 == 0x80)
}

fn is_space(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// The widths of the ASCII glyphs of one font, each asked for once.
struct Advances {
    ascii: [Option<f32>; 128],
}

impl Advances {
    const fn new() -> Self {
        Self { ascii: [None; 128] }
    }

    fn of(&mut self, glyph: &[u8], measure: &mut impl FnMut(&[u8]) -> f32) -> f32 {
        let mut ask = || {
            let w = measure(glyph);
            if w > 0.0 { w } else { 0.0 }
        };
        match glyph {
            [b'\r' | b'\n'] => 0.0,
            [b @ 0..=0x7F] => match self.ascii[usize::from(*b)] {
                Some(w) => w,
                None => *self.ascii[usize::from(*b)].insert(ask()),
            },
            _ => ask(),
        }
    }
}

/// Where a row starts, and whether a soft break ends it. It runs to the start of the next, a newline included.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub start: usize,
    pub first: usize,
    pub soft: bool,
}

/// A key that moves the caret by rows.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Motion {
    Up,
    Down,
    Home,
    End,
}

/// A field's caret and selection as `nk_text_edit` holds them, in glyphs. Nothing is selected when `from` equals `to`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Caret {
    pub at: usize,
    pub from: usize,
    pub to: usize,
}

impl Caret {
    pub const fn new(at: usize) -> Self {
        Self { at, from: at, to: at }
    }
}

/// One field's text laid out in rows.
pub struct EditWrap {
    text: Vec<u8>,
    width: f32,
    /// The font's data and the bits of its height.
    font: (isize, u32),
    rows: Vec<Row>,
    /// How many glyphs nuklear counts in the text.
    glyphs: usize,
    advances: Advances,
}

impl Default for EditWrap {
    fn default() -> Self {
        Self::new()
    }
}

impl EditWrap {
    pub const fn new() -> Self {
        Self {
            text: Vec::new(),
            width: 0.0,
            font: (0, 0),
            rows: Vec::new(),
            glyphs: 0,
            advances: Advances::new(),
        }
    }

    /// The width the rows were last broken at, 0 before the first [`Self::fit`].
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Are these rows for a text this long, this width and this font? It does not compare the text itself.
    pub fn suits(&self, len: usize, width: f32, font: (isize, u32)) -> bool {
        !self.rows.is_empty() && self.text.len() == len && self.width == width && self.font == font
    }

    /// Breaks `text` into rows, unless it, the width and the font are those of last time. Answers whether it did.
    pub fn fit(
        &mut self,
        text: &[u8],
        width: f32,
        font: (isize, u32),
        mut measure: impl FnMut(&[u8]) -> f32,
    ) -> bool {
        if self.suits(text.len(), width, font) && self.text == text {
            return false;
        }
        if self.font != font {
            self.advances = Advances::new();
        }
        self.text.clear();
        self.text.extend_from_slice(text);
        self.width = width;
        self.font = font;
        self.rows.clear();
        let (mut start, mut first) = (0, 0);
        loop {
            let (end, soft) = row_end(text, start, width, &mut self.advances, &mut measure);
            self.rows.push(Row { start, first, soft });
            let begun = start;
            while start < end {
                first += usize::from(!is_cut(&text[start..]));
                start += glyph_len(&text[start..]);
            }
            // A text that ends in a newline has an empty row after it.
            if start == text.len() && !(text.ends_with(b"\n") && begun < start) {
                break;
            }
        }
        self.glyphs = first;
        true
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn glyphs(&self) -> usize {
        self.glyphs
    }

    /// The byte after the row that holds byte `at`.
    pub fn end_of_row_at(&self, at: usize) -> usize {
        let next = self.rows.partition_point(|r| r.start <= at);
        self.rows.get(next).map_or(self.text.len(), |r| r.start)
    }

    /// The row a caret before glyph `at` shows on.
    pub fn row_of(&self, at: usize) -> usize {
        self.rows.partition_point(|r| r.first <= at).saturating_sub(1)
    }

    /// The last place a caret has on a row.
    pub fn last_on(&self, row: usize) -> usize {
        let (Some(this), Some(next)) = (self.rows.get(row), self.rows.get(row + 1)) else {
            return self.glyphs;
        };
        let line = &self.text[this.start..next.start];
        let past = if !this.soft && line.ends_with(b"\r\n") { 2 } else { 1 };
        next.first.saturating_sub(past).max(this.first)
    }

    /// How far into its row the caret before glyph `at` stands.
    pub fn x_of(&mut self, at: usize, mut measure: impl FnMut(&[u8]) -> f32) -> f32 {
        let Some(row) = self.rows.get(self.row_of(at)).copied() else {
            return 0.0;
        };
        let (mut i, mut x) = (row.start, 0.0);
        for _ in row.first..at {
            let n = glyph_len(&self.text[i..]);
            x += self.advances.of(&self.text[i..i + n], &mut measure);
            i += n;
        }
        x
    }

    /// The place on a row nearest to `x`.
    pub fn at_x(&mut self, row: usize, x: f32, mut measure: impl FnMut(&[u8]) -> f32) -> usize {
        let last = self.last_on(row);
        let Some(row) = self.rows.get(row).copied() else {
            return last;
        };
        let (mut i, mut left) = (row.start, 0.0);
        for at in row.first..last {
            let n = glyph_len(&self.text[i..]);
            let w = self.advances.of(&self.text[i..i + n], &mut measure);
            if x < left + w * 0.5 {
                return at;
            }
            left += w;
            i += n;
        }
        last
    }

    /// Moves the caret as a key asks, or the end of the selection when `shift` is held. `goal` is the x that the up and
    /// down presses before this one kept; the one to keep comes back with the caret.
    pub fn step(
        &mut self,
        motion: Motion,
        caret: Caret,
        shift: bool,
        goal: Option<f32>,
        mut measure: impl FnMut(&[u8]) -> f32,
    ) -> (Caret, Option<f32>) {
        let c = Caret {
            at: caret.at.min(self.glyphs),
            from: caret.from.min(self.glyphs),
            to: caret.to.min(self.glyphs),
        };
        let selected = c.from != c.to;
        let start = match motion {
            _ if !selected => c.at,
            _ if shift => c.to,
            Motion::Up | Motion::Home => c.from.min(c.to),
            Motion::Down | Motion::End => c.from.max(c.to),
        };
        let row = self.row_of(start);
        let mut keep = None;
        let to = match motion {
            Motion::Home => self.rows.get(row).map_or(0, |r| r.first),
            Motion::End => self.last_on(row),
            Motion::Up | Motion::Down => {
                let x = goal.unwrap_or_else(|| self.x_of(start, &mut measure));
                keep = Some(x);
                match motion {
                    Motion::Up if row == 0 => start,
                    Motion::Up => self.at_x(row - 1, x, &mut measure),
                    _ if row + 1 >= self.rows.len() => self.glyphs,
                    _ => self.at_x(row + 1, x, &mut measure),
                }
            }
        };
        let next = if shift { Caret { at: to, from: if selected { c.from } else { c.at }, to } } else { Caret::new(to) };
        (next, keep)
    }

    /// Where a click on `row` belongs that nuklear put before glyph `at`: a click past a wrapped row's end is given the
    /// start of the next row, and stays on the row it hit.
    pub fn clicked(&self, row: usize, at: usize) -> usize {
        match (self.rows.get(row), self.rows.get(row + 1)) {
            (Some(this), Some(next)) if this.soft && at == next.first => self.last_on(row),
            _ => at,
        }
    }
}

/// The byte after the row that starts at `start`, and whether a soft break ends it.
///
/// A row breaks after its last space or tab. The space that would cross the edge hangs over it, and a newline after that
/// one still ends the same row. A word wider than the field breaks before the glyph that does not fit. No row ends right
/// after a `\r`: nuklear steps over one without asking whether its row is full.
fn row_end(
    text: &[u8],
    start: usize,
    width: f32,
    advances: &mut Advances,
    measure: &mut impl FnMut(&[u8]) -> f32,
) -> (usize, bool) {
    let (mut i, mut x, mut word) = (start, 0.0, None);
    while i < text.len() {
        let n = glyph_len(&text[i..]);
        if text[i] == b'\n' {
            return (i + n, false);
        }
        let w = advances.of(&text[i..i + n], measure);
        if x + w > width && i > start {
            if is_space(text[i]) {
                let returns = text[i + 1..].iter().take_while(|&&b| b == b'\r').count();
                return match text.get(i + 1 + returns) {
                    Some(b'\n') => (i + 2 + returns, false),
                    None => (text.len(), false),
                    _ => (i + 1, true),
                };
            }
            let before = i - text[start..i].iter().rev().take_while(|&&b| b == b'\r').count();
            if let Some(end) = word {
                return (end, true);
            }
            if before > start {
                return (before, true);
            }
        }
        x += w;
        i += n;
        if is_space(text[i - 1]) {
            word = Some(i);
        }
    }
    (text.len(), false)
}

/// The scroll offset that shows a whole row `height` high in a view of `view`, as near `scroll` as can be.
pub fn follow(row: usize, height: f32, view: f32, scroll: f32) -> f32 {
    let top = row as f32 * height;
    if top < scroll || height > view {
        top
    } else {
        scroll.max(top + height - view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    /// Every glyph is 10 wide.
    fn mono(_: &[u8]) -> f32 {
        10.0
    }

    /// `text` in a field `columns` glyphs wide.
    fn wrap(text: &str, columns: usize) -> EditWrap {
        let mut w = EditWrap::new();
        w.fit(text.as_bytes(), columns as f32 * 10.0, (1, 0), mono);
        w
    }

    fn lines(w: &EditWrap) -> Vec<String> {
        let ends = w.rows.iter().skip(1).map(|r| r.start).chain([w.text.len()]);
        w.rows.iter().zip(ends).map(|(r, end)| String::from_utf8_lossy(&w.text[r.start..end]).into_owned()).collect()
    }

    fn step(w: &mut EditWrap, m: Motion, at: usize) -> usize {
        w.step(m, Caret::new(at), false, None, mono).0.at
    }

    /// The rows nuklear's own loop makes of the clamp's answers: it breaks where a glyph other than a newline or a
    /// `\r` ends at the answer, short of the text's end.
    fn as_nuklear(w: &EditWrap) -> Vec<usize> {
        let mut starts = vec![0];
        let (mut i, mut end) = (0, w.end_of_row_at(0));
        while i < w.text.len() {
            let b = w.text[i];
            i += glyph_len(&w.text[i..]);
            if b == b'\n' || (b != b'\r' && i == end && i < w.text.len()) {
                starts.push(i);
                end = w.end_of_row_at(i);
            }
        }
        starts
    }

    #[test]
    fn an_empty_text_is_one_row() {
        let mut w = wrap("", 10);
        assert_eq!(w.rows(), [Row { start: 0, first: 0, soft: false }]);
        assert_eq!((w.glyphs(), w.last_on(0), w.end_of_row_at(0)), (0, 0, 0));
        for m in [Motion::Up, Motion::Down, Motion::Home, Motion::End] {
            assert_eq!(step(&mut w, m, 0), 0);
        }
    }

    #[test]
    fn breaks_after_the_last_space_that_fits() {
        assert_eq!(lines(&wrap("one two three", 7)), ["one two ", "three"]);
        assert_eq!(lines(&wrap("one two three", 6)), ["one ", "two ", "three"]);
        assert_eq!(lines(&wrap("one\ttwo", 6)), ["one\t", "two"]);
        assert_eq!(lines(&wrap("fits", 4)), ["fits"]);
    }

    #[test]
    fn trailing_spaces_hang_over_the_edge() {
        assert_eq!(lines(&wrap("abcd ", 4)), ["abcd "]);
        assert_eq!(lines(&wrap("abcd   ", 4)), ["abcd ", "  "]);
        assert_eq!(lines(&wrap("abcd \nef", 4)), ["abcd \n", "ef"], "the newline makes no row of its own");
        assert_eq!(lines(&wrap("abcd \r\nef", 4)), ["abcd \r\n", "ef"]);
    }

    #[test]
    fn a_word_wider_than_the_field_breaks_before_the_glyph_that_does_not_fit() {
        assert_eq!(lines(&wrap("ab abcdefghij k", 4)), ["ab ", "abcd", "efgh", "ij k"]);
        assert_eq!(lines(&wrap("a b", 0)), ["a ", "b"], "a row holds one glyph at least");
    }

    #[test]
    fn newlines_end_rows() {
        let w = wrap("a\n\nb\n", 5);
        assert_eq!(lines(&w), ["a\n", "\n", "b\n", ""]);
        assert!(w.rows().iter().all(|r| !r.soft));
        assert_eq!((w.glyphs(), w.last_on(0), w.last_on(1), w.last_on(3)), (5, 1, 2, 5));
        assert_eq!(lines(&wrap("abcd\nef", 4)), ["abcd\n", "ef"]);
        assert_eq!(wrap("ab\r\nc", 5).last_on(0), 2, "the caret stays before the whole line end");
    }

    #[test]
    fn no_row_ends_right_after_a_carriage_return() {
        assert_eq!(lines(&wrap("abcd\rx", 4)), ["abcd", "\rx"]);
    }

    #[test]
    fn counts_glyphs_as_nuklear_does() {
        let w = wrap("zażółć gęślą", 6);
        assert_eq!(lines(&w), ["zażółć ", "gęślą"]);
        assert_eq!(w.rows()[1], Row { start: 11, first: 7, soft: false });
        for (bytes, glyphs) in [
            (&b"ab\xC4"[..], 2),
            (&b"ab\xE2\x82"[..], 2),
            (&b"\x80\x80"[..], 2),
            (&b"\xC4a"[..], 2),
            (&b"\xE2\x82a"[..], 2),
            (&b"\xF0\x9F\x99\x82"[..], 4),
        ] {
            let mut w = EditWrap::new();
            w.fit(bytes, 10.0, (1, 0), mono);
            assert_eq!(w.glyphs(), glyphs, "{bytes:?}");
        }
    }

    #[test]
    fn nuklear_breaks_where_the_rows_do() {
        let texts = [
            "",
            "one two three",
            "a\n\nb\n",
            "abcd   e",
            "abcd \r\nef\r\r\rghijkl",
            "zażółć gęślą jaźń",
            "ab abcdefghij k\nabcdefgh ",
            "\n",
        ];
        for text in texts {
            for columns in 0..12 {
                let w = wrap(text, columns);
                let starts: Vec<usize> = w.rows().iter().map(|r| r.start).collect();
                assert_eq!(as_nuklear(&w), starts, "{text:?} in {columns}");
                assert_eq!(lines(&w).concat(), text);
            }
        }
    }

    #[test]
    fn a_caret_at_a_soft_break_is_on_the_next_row() {
        let mut w = wrap("one two three", 6);
        assert_eq!((w.row_of(3), w.row_of(4), w.row_of(13)), (0, 1, 2));
        assert_eq!(step(&mut w, Motion::End, 0), 3, "End stays on its row");
        assert_eq!(step(&mut w, Motion::End, 3), 3, "and does not walk on");
        assert_eq!(step(&mut w, Motion::Home, 6), 4);
        assert_eq!(step(&mut w, Motion::Home, 4), 4);
        assert_eq!(step(&mut w, Motion::End, 8), 13);
    }

    #[test]
    fn up_and_down_visit_every_row_and_keep_their_x() {
        let mut w = wrap("abcdef\nab\nabcdef", 10);
        let (c, goal) = w.step(Motion::Down, Caret::new(5), false, None, mono);
        assert_eq!((c.at, goal), (9, Some(50.0)));
        let (c, goal) = w.step(Motion::Down, c, false, goal, mono);
        assert_eq!((c.at, goal), (15, Some(50.0)));
        assert_eq!(w.step(Motion::Down, c, false, goal, mono).0.at, 16, "down on the last row goes to the end");
        let (c, goal) = w.step(Motion::Up, c, false, goal, mono);
        let (c, goal) = w.step(Motion::Up, c, false, goal, mono);
        assert_eq!(c.at, 5);
        assert_eq!(w.step(Motion::Up, c, false, goal, mono).0.at, 5);
        assert_eq!(w.step(Motion::Home, c, false, goal, mono).1, None, "Home forgets the x");
    }

    #[test]
    fn shift_selects_across_breaks() {
        let mut w = wrap("one two three", 6);
        let (c, _) = w.step(Motion::Down, Caret::new(1), true, None, mono);
        assert_eq!(c, Caret { at: 5, from: 1, to: 5 });
        let (c, _) = w.step(Motion::End, c, true, None, mono);
        assert_eq!(c, Caret { at: 7, from: 1, to: 7 });
        assert_eq!(w.step(Motion::Down, c, false, None, mono).0, Caret::new(11), "down leaves from the far end");
        assert_eq!(w.step(Motion::Up, c, false, None, mono).0, Caret::new(1), "up from the near one");
        let back = Caret { at: 1, from: 7, to: 1 };
        assert_eq!(w.step(Motion::Down, back, false, None, mono).0, Caret::new(11));
    }

    #[test]
    fn deleting_at_a_soft_break_joins_the_rows() {
        let mut w = wrap("one two three", 6);
        assert!(w.fit(b"one wo three", 60.0, (1, 0), mono));
        assert_eq!(lines(&w), ["one wo ", "three"]);
        assert_eq!(w.row_of(4), 0);
        assert!(w.fit(b"onetwo three", 60.0, (1, 0), mono));
        assert_eq!(lines(&w), ["onetwo ", "three"]);
        assert_eq!(w.step(Motion::End, Caret::new(99), false, None, mono).0.at, 12, "a caret past the text is its end");
    }

    #[test]
    fn a_click_past_a_wrapped_row_stays_on_it() {
        let w = wrap("one two three", 6);
        assert_eq!((w.clicked(0, 4), w.clicked(0, 2), w.clicked(1, 4)), (3, 2, 4));
        assert_eq!(wrap("a\nb", 5).clicked(0, 1), 1);
    }

    #[test]
    fn an_unchanged_text_is_not_measured_again() {
        let text = "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(90);
        let (mut w, mut asked) = (EditWrap::new(), 0);
        let mut measure = |_: &[u8]| {
            asked += 1;
            7.0
        };
        assert!(w.fit(text.as_bytes(), 300.0, (1, 0), &mut measure));
        assert!(!w.fit(text.as_bytes(), 300.0, (1, 0), &mut measure));
        assert!(w.fit(text.as_bytes(), 200.0, (1, 0), &mut measure));
        assert!(asked <= 128, "each ASCII glyph is asked for once ({asked})");
        assert_eq!(lines(&w).concat(), text);
        assert!(w.fit(text.as_bytes(), 200.0, (1, 1), mono), "another font is another layout");
    }

    #[test]
    fn follows_the_caret_no_further_than_needed() {
        assert_eq!(follow(0, 10.0, 30.0, 15.0), 0.0);
        assert_eq!(follow(5, 10.0, 30.0, 0.0), 30.0);
        assert_eq!(follow(2, 10.0, 30.0, 0.0), 0.0);
        assert_eq!(follow(9, 10.0, 5.0, 0.0), 90.0);
    }
}
