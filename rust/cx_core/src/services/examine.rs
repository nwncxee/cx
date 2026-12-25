//! Examine windows: which part of the panel's text a line is, how two items' lines compare, and which window an
//! examine takes (`rust/cx_host/src/services/hud/examine.rs`, `managed/Services/Examine/`).
//!
//! The comparison reads the lines as the player sees them, in whatever language they are: it knows `key: value` and
//! numbers, and no property by name.

use alloc::vec::Vec;

use crate::ui::chrome::raw_inline_token_len_u16;

/// What an examine shows.
pub const KIND_ITEM: u8 = 0;
pub const KIND_CREATURE: u8 = 1;
pub const KIND_PLACEABLE: u8 = 2;
pub const KIND_TRAP: u8 = 3;
pub const KIND_DOOR: u8 = 4;
pub const KIND_SPELL: u8 = 5;
pub const KIND_FEAT: u8 = 6;

/// The kind a server examine message (`GuiInfoPopup` minor) describes, or `None` for another minor.
pub const fn kind_of_minor(minor: u8) -> Option<u8> {
    match minor {
        2 => Some(KIND_ITEM),
        3 => Some(KIND_CREATURE),
        4 => Some(KIND_PLACEABLE),
        5 => Some(KIND_TRAP),
        6 => Some(KIND_DOOR),
        _ => None,
    }
}

/// The server's own description text.
pub const SECTION_BODY: u8 = 0;
/// An item's base statistics, as the client writes them under the description.
pub const SECTION_STAT: u8 = 1;
/// One item property.
pub const SECTION_PROPERTY: u8 = 2;
/// One effect on a creature.
pub const SECTION_EFFECT: u8 = 3;

/// The section of an item panel's line `line`: the first is the description, those from `properties_at` on are the
/// properties, and what lies between are the statistics.
pub const fn item_section(line: usize, properties_at: usize) -> u8 {
    if line == 0 {
        SECTION_BODY
    } else if line >= properties_at {
        SECTION_PROPERTY
    } else {
        SECTION_STAT
    }
}

/// Nothing to compare the line with.
pub const MARK_NONE: u8 = 0;
/// The other item has the same line.
pub const MARK_SAME: u8 = 1;
/// The other item lacks the property.
pub const MARK_ONLY: u8 = 2;
/// The other item has it with another value.
pub const MARK_CHANGED: u8 = 3;

/// One line's comparison with the other item.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExamineMark {
    pub state: u8,
    /// `1` when `delta` holds this line's number minus the other's.
    pub has_delta: u8,
    /// `1` when both numbers are percentages.
    pub percent: u8,
    /// Decimals in `delta`: it counts in units of `10^-decimals`.
    pub decimals: u8,
    /// `1` better, `-1` worse, `0` for a number whose better direction the text does not say.
    pub tone: i8,
    pub _pad: [u8; 3],
    pub delta: i32,
    /// The matching line of the other item, or `-1`.
    pub other: i32,
}

const fn is_space(c: u16) -> bool {
    matches!(c, 0x09 | 0x0A | 0x0D | 0x20 | 0xA0)
}

const fn is_digit(c: u16) -> bool {
    c >= b'0' as u16 && c <= b'9' as u16
}

/// The line without colour tokens, its runs of white space made one space and its ends trimmed.
fn plain(line: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        let token = raw_inline_token_len_u16(line, i);
        if token > 0 {
            i += token;
            continue;
        }
        if !is_space(line[i]) {
            out.push(line[i]);
        } else if out.last().is_some_and(|&c| c != b' ' as u16) {
            out.push(b' ' as u16);
        }
        i += 1;
    }
    if out.last() == Some(&(b' ' as u16)) {
        out.pop();
    }
    out
}

fn words(text: &[u16]) -> impl Iterator<Item = &[u16]> {
    text.split(|&c| c == b' ' as u16).filter(|w| !w.is_empty())
}

fn has_digit(word: &[u16]) -> bool {
    word.iter().any(|&c| is_digit(c))
}

/// Same words in the same places, but for the ones that hold a number.
fn same_but_numbers(a: &[u16], b: &[u16]) -> bool {
    let (mut x, mut y) = (words(a), words(b));
    let mut numbers = false;
    loop {
        match (x.next(), y.next()) {
            (None, None) => return numbers,
            (Some(p), Some(q)) if has_digit(p) && has_digit(q) => numbers = true,
            (Some(p), Some(q)) if p == q => {}
            _ => return false,
        }
    }
}

#[derive(Copy, Clone)]
struct Number {
    value: i64,
    decimals: u8,
    signed: bool,
    percent: bool,
}

/// A word that is one plain number: a sign, digits, at most three decimals, a percent sign.
fn number(word: &[u16]) -> Option<Number> {
    let (signed, negative, mut rest) = match word.first() {
        Some(&c) if c == b'+' as u16 => (true, false, &word[1..]),
        Some(&c) if c == b'-' as u16 => (true, true, &word[1..]),
        _ => (false, false, word),
    };
    let percent = rest.last() == Some(&(b'%' as u16));
    if percent {
        rest = &rest[..rest.len() - 1];
    }
    let (mut value, mut digits, mut decimals, mut point) = (0i64, 0u8, 0u8, false);
    for &c in rest {
        if is_digit(c) {
            digits += 1;
            decimals += u8::from(point);
            if digits > 9 || decimals > 3 {
                return None;
            }
            value = value * 10 + i64::from(c - b'0' as u16);
        } else if c == b'.' as u16 && !point && digits > 0 {
            point = true;
        } else {
            return None;
        }
    }
    if digits == 0 || (point && decimals == 0) {
        return None;
    }
    Some(Number { value: if negative { -value } else { value }, decimals, signed, percent })
}

/// `a` minus `b` when the one word they differ in is a plain number on both sides.
fn number_delta(a: &[u16], b: &[u16], mark: &mut ExamineMark) {
    if words(a).count() != words(b).count() {
        return;
    }
    let mut differ = words(a).zip(words(b)).filter(|(p, q)| p != q);
    let (Some((p, q)), None) = (differ.next(), differ.next()) else {
        return;
    };
    let (Some(x), Some(y)) = (number(p), number(q)) else {
        return;
    };
    if x.percent != y.percent {
        return;
    }
    let decimals = x.decimals.max(y.decimals);
    let scaled = |n: Number| n.value * 10i64.pow(u32::from(decimals - n.decimals));
    let Ok(delta) = i32::try_from(scaled(x) - scaled(y)) else {
        return;
    };
    if delta == 0 {
        return;
    }
    mark.has_delta = 1;
    mark.percent = u8::from(x.percent);
    mark.decimals = decimals;
    mark.delta = delta;
    // Only a signed number says which way is better: a bonus or a penalty, never a price, a weight or dice.
    if x.signed && y.signed {
        mark.tone = if delta > 0 { 1 } else { -1 };
    }
}

/// A statistic's name and value, split at its first colon; `None` for a heading or running text.
fn key_value(text: &[u16]) -> Option<(&[u16], &[u16])> {
    let at = text.iter().position(|&c| c == b':' as u16)?;
    let value = text[at + 1..].strip_prefix(&[b' ' as u16]).unwrap_or(&text[at + 1..]);
    (at > 0 && !value.is_empty()).then_some((&text[..at], value))
}

/// Running text.
pub const SHAPE_TEXT: u8 = 0;
/// A line with nothing in it.
pub const SHAPE_BLANK: u8 = 1;
/// A line that names what follows it.
pub const SHAPE_HEADING: u8 = 2;
/// One line of a table: a name and its value, or a single text.
pub const SHAPE_ENTRY: u8 = 3;

/// How a window lays one line out. The line itself is shown as it is; this only says where its parts stand.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExamineShape {
    pub shape: u8,
    pub _pad: [u8; 3],
    /// Where the name ends, its colon included; 0 for a line without one.
    pub label: u32,
    /// Where the value starts.
    pub value: u32,
}

/// Longest name a `name: value` line starts with, in characters and in words.
const LABEL_CHARS: usize = 40;
const LABEL_WORDS: usize = 6;

/// Where the name of a `name: value` line ends and its value starts, or `None` for a sentence, a time or an address.
fn label(line: &[u16]) -> Option<(usize, usize)> {
    let start = line.iter().position(|&c| !is_space(c))?;
    let at = line.iter().position(|&c| c == b':' as u16)?;
    let name = line.get(start..at)?;
    let sentence = |c: &u16| b".,;!?\"<>".iter().any(|&p| u16::from(p) == *c);
    if name.is_empty() || name.len() > LABEL_CHARS || words(name).count() > LABEL_WORDS || name.iter().any(sentence) {
        return None;
    }
    let next = line.get(at + 1).copied().unwrap_or(0);
    if next == b'/' as u16 || (is_digit(next) && name.iter().all(|&c| is_digit(c))) {
        return None;
    }
    let value = line[at + 1..].iter().position(|&c| !is_space(c)).map_or(line.len(), |n| at + 1 + n);
    Some((at + 1, value))
}

/// How each line, its section and its text without colour tokens, is laid out. Statistics, properties and effects are
/// tables. The server's own text is one only where two or more `name: value` lines follow each other.
pub fn shapes(lines: &[(u8, &[u16])], out: &mut [ExamineShape]) {
    let blank = |i: usize| lines[i].1.iter().all(|&c| is_space(c));
    let split = |i: usize| label(lines[i].1);
    for i in 0..lines.len().min(out.len()) {
        let (section, text) = lines[i];
        let named = split(i);
        let body = section == SECTION_BODY;
        let near = |j: usize| j < lines.len() && lines[j].0 == section && split(j).is_some();
        let next_is_text = i + 1 < lines.len() && !blank(i + 1) && (split(i + 1).is_none() || lines[i + 1].0 != section);
        let shape = match (section, named) {
            _ if blank(i) => SHAPE_BLANK,
            (SECTION_PROPERTY | SECTION_EFFECT, _) => SHAPE_ENTRY,
            (_, Some((_, value))) if value == text.len() && next_is_text => SHAPE_HEADING,
            (_, Some(_)) if !body || near(i + 1) || (i > 0 && near(i - 1)) => SHAPE_ENTRY,
            _ => SHAPE_TEXT,
        };
        let (label, value) = named.filter(|_| shape == SHAPE_ENTRY).unwrap_or((0, 0));
        out[i] = ExamineShape { shape, _pad: [0; 3], label: label as u32, value: value as u32 };
    }
}

/// Compare the lines of one item with another's. Each line is its section and its text; `out[i]` answers `mine[i]`.
/// A line of the other item answers at most one of these. The description is never compared, and a statistic only
/// where both items have it.
pub fn compare(mine: &[(u8, &[u16])], other: &[(u8, &[u16])], out: &mut [ExamineMark]) {
    let a: Vec<Vec<u16>> = mine.iter().map(|&(_, t)| plain(t)).collect();
    let b: Vec<Vec<u16>> = other.iter().map(|&(_, t)| plain(t)).collect();
    let mut taken = alloc::vec![false; b.len()];
    for m in out.iter_mut() {
        *m = ExamineMark { other: -1, ..ExamineMark::default() };
    }
    let n = mine.len().min(out.len());
    let comparable = |section: u8| matches!(section, SECTION_STAT | SECTION_PROPERTY);

    // Equal lines pair first, so a changed one cannot take a line another matches exactly.
    for i in 0..n {
        if !comparable(mine[i].0) || a[i].is_empty() || (mine[i].0 == SECTION_STAT && key_value(&a[i]).is_none()) {
            continue;
        }
        if let Some(j) = (0..b.len()).find(|&j| !taken[j] && other[j].0 == mine[i].0 && b[j] == a[i]) {
            taken[j] = true;
            out[i].state = MARK_SAME;
            out[i].other = j as i32;
        }
    }
    for i in 0..n {
        if out[i].state != MARK_NONE || !comparable(mine[i].0) || a[i].is_empty() {
            continue;
        }
        let property = mine[i].0 == SECTION_PROPERTY;
        let key = key_value(&a[i]).map(|(k, _)| k);
        let found = (0..b.len()).find(|&j| {
            !taken[j]
                && other[j].0 == mine[i].0
                && if property {
                    same_but_numbers(&a[i], &b[j])
                } else {
                    key.is_some() && key == key_value(&b[j]).map(|(k, _)| k)
                }
        });
        if let Some(j) = found {
            taken[j] = true;
            out[i].state = MARK_CHANGED;
            out[i].other = j as i32;
            number_delta(&a[i], &b[j], &mut out[i]);
        } else if property {
            out[i].state = MARK_ONLY;
        }
    }
}

/// The words of `other` where it differs from `mine`, without the words the two begin and end with alike: what a
/// changed line held on the other item.
pub fn difference(mine: &[u16], other: &[u16]) -> Vec<u16> {
    let (mine, other) = (plain(mine), plain(other));
    let a: Vec<&[u16]> = words(&mine).collect();
    let b: Vec<&[u16]> = words(&other).collect();
    let head = a.iter().zip(&b).take_while(|(p, q)| p == q).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(p, q)| p == q).count();
    let mut out = Vec::new();
    for word in &b[head..b.len() - tail] {
        if !out.is_empty() {
            out.push(b' ' as u16);
        }
        out.extend_from_slice(word);
    }
    out
}

/// Length of the colour token at byte `i` of engine text, or 0.
fn token_len(s: &[u8], i: usize) -> usize {
    let rest = &s[i..];
    if rest.starts_with(b"</c>") {
        4
    } else if rest.len() >= 6 && rest.starts_with(b"<c") && rest[5] == b'>' {
        6
    } else {
        0
    }
}

/// Bytes `from..to` of a stock text box as plain text to copy. `lines` are the box's own, which it joins without a
/// break: one the box wrapped ends in the space it broke at, and any other gets the newline it shows as.
pub fn copy_text(lines: &[&[u8]], from: usize, to: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    for line in lines {
        let end = at + line.len();
        let mut i = 0;
        while i < line.len() {
            let token = token_len(line, i);
            if token > 0 {
                i += token;
                continue;
            }
            if (from..to).contains(&(at + i)) {
                out.push(line[i]);
            }
            i += 1;
        }
        if from <= end && to > end && !line.ends_with(b" ") && !line.ends_with(b"\n") {
            out.push(b'\n');
        }
        at = end;
    }
    out
}

/// Windows for items: two, side by side, to compare.
pub const ITEM_WINDOWS: usize = 2;
/// Windows for everything else.
pub const OTHER_WINDOWS: usize = 6;
pub const WINDOWS: usize = ITEM_WINDOWS + OTHER_WINDOWS;

/// One examine window as `place` sees it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExamineSlot {
    /// What it shows.
    pub subject: u64,
    /// When it was last given a subject; greater is later.
    pub stamp: u64,
    pub open: u8,
    pub pinned: u8,
    pub _pad: [u8; 6],
}

/// The window that shows `subject`. One that shows it already keeps it. Items share the first two windows: the third
/// item replaces the one filled last, so the first stays to be compared with, unless a pin says otherwise. Everything
/// else opens up to `others` windows and then replaces the oldest that is not pinned.
pub fn place(slots: &[ExamineSlot; WINDOWS], item: bool, subject: u64, multiple: bool, others: usize) -> usize {
    let (first, count) = if item {
        (0, if multiple { ITEM_WINDOWS } else { 1 })
    } else {
        (ITEM_WINDOWS, if multiple { others.clamp(1, OTHER_WINDOWS) } else { 1 })
    };
    let group = if item { 0..ITEM_WINDOWS } else { ITEM_WINDOWS..WINDOWS };
    if let Some(i) = group.clone().find(|&i| slots[i].open != 0 && slots[i].subject == subject) {
        return i;
    }
    let mine = first..first + count;
    if let Some(i) = mine.clone().find(|&i| slots[i].open == 0) {
        return i;
    }
    let pick = |pinned_too: bool| {
        let free = mine.clone().filter(|&i| pinned_too || slots[i].pinned == 0);
        if item { free.max_by_key(|&i| slots[i].stamp) } else { free.min_by_key(|&i| slots[i].stamp) }
    };
    pick(false).or_else(|| pick(true)).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn marks(mine: &[(u8, &str)], other: &[(u8, &str)]) -> Vec<ExamineMark> {
        let a: Vec<(u8, Vec<u16>)> = mine.iter().map(|&(s, t)| (s, wide(t))).collect();
        let b: Vec<(u8, Vec<u16>)> = other.iter().map(|&(s, t)| (s, wide(t))).collect();
        let a: Vec<(u8, &[u16])> = a.iter().map(|(s, t)| (*s, t.as_slice())).collect();
        let b: Vec<(u8, &[u16])> = b.iter().map(|(s, t)| (*s, t.as_slice())).collect();
        let mut out = alloc::vec![ExamineMark::default(); a.len()];
        compare(&a, &b, &mut out);
        out
    }

    fn one(a: &str, b: &str) -> ExamineMark {
        marks(&[(SECTION_PROPERTY, a)], &[(SECTION_PROPERTY, b)])[0]
    }

    #[test]
    fn an_item_panel_is_description_then_statistics_then_properties() {
        let got: Vec<u8> = (0..6).map(|i| item_section(i, 4)).collect();
        assert_eq!(got, [SECTION_BODY, SECTION_STAT, SECTION_STAT, SECTION_STAT, SECTION_PROPERTY, SECTION_PROPERTY]);
        assert_eq!(item_section(5, 6), SECTION_STAT, "no properties: the last line is a statistic");
        assert_eq!(item_section(0, 0), SECTION_BODY, "the description is never a property");
    }

    #[test]
    fn a_signed_number_has_a_better_direction_and_the_two_sides_mirror() {
        let m = one("Enhancement Bonus: +5", "Enhancement Bonus: +3");
        assert_eq!((m.state, m.has_delta, m.delta, m.tone, m.other), (MARK_CHANGED, 1, 2, 1, 0));
        let m = one("Enhancement Bonus: +3", "Enhancement Bonus: +5");
        assert_eq!((m.delta, m.tone), (-2, -1));
        let m = one("Decreased Ability: Strength -1", "Decreased Ability: Strength -4");
        assert_eq!((m.delta, m.tone), (3, 1), "a smaller penalty is better");
    }

    #[test]
    fn a_number_without_a_sign_shows_its_difference_and_no_judgement() {
        let m = one("Weight Reduction: 80%", "Weight Reduction: 60%");
        assert_eq!((m.state, m.delta, m.percent, m.tone), (MARK_CHANGED, 20, 1, 0));
    }

    #[test]
    fn dice_differ_without_a_number() {
        let m = one("Damage Bonus: Fire 1d6", "Damage Bonus: Fire 2d6");
        assert_eq!((m.state, m.has_delta, m.other), (MARK_CHANGED, 0, 0));
        let m = one("On Hit: Stun DC=14 5%/5 rounds", "On Hit: Stun DC=16 5%/5 rounds");
        assert_eq!((m.state, m.has_delta), (MARK_CHANGED, 0));
    }

    #[test]
    fn a_property_of_another_subtype_is_another_property() {
        assert_eq!(one("Damage Bonus: Fire +2", "Damage Bonus: Cold +2").state, MARK_ONLY);
        assert_eq!(one("Darkvision", "Keen").state, MARK_ONLY);
    }

    #[test]
    fn colour_and_spacing_do_not_make_a_line_differ() {
        let m = one("<c\u{ff}\u{1}\u{1}>Keen</c>  Edge ", "Keen Edge");
        assert_eq!(m.state, MARK_SAME);
    }

    #[test]
    fn an_equal_line_is_not_taken_by_a_changed_one() {
        let mine = [(SECTION_PROPERTY, "Bonus: +1"), (SECTION_PROPERTY, "Bonus: +2")];
        let other = [(SECTION_PROPERTY, "Bonus: +2")];
        let m = marks(&mine, &other);
        assert_eq!((m[0].state, m[1].state), (MARK_ONLY, MARK_SAME));
    }

    #[test]
    fn statistics_compare_where_they_overlap_only() {
        let mine = [
            (SECTION_BODY, "Weight: 1"),
            (SECTION_STAT, "Weight: 4.5"),
            (SECTION_STAT, "Base Damage: 1d8"),
            (SECTION_STAT, "Item Properties:"),
        ];
        let other = [(SECTION_BODY, "Weight: 2"), (SECTION_STAT, "Weight: 3.0"), (SECTION_STAT, "Item Properties:")];
        let m = marks(&mine, &other);
        assert_eq!(m[0].state, MARK_NONE, "the description is not compared");
        assert_eq!((m[1].state, m[1].delta, m[1].decimals, m[1].tone, m[1].other), (MARK_CHANGED, 15, 1, 0, 1));
        assert_eq!(m[2].state, MARK_NONE, "only one item has a damage line");
        assert_eq!(m[3].state, MARK_NONE, "a heading is not a statistic");
    }

    #[test]
    fn a_long_or_odd_number_has_no_difference_but_still_changed() {
        for (a, b) in [("Cost: 12345678901", "Cost: 1"), ("Cost: 1,200", "Cost: 900"), ("Cost: 5%", "Cost: 5"), ("Cost: +", "Cost: 5")] {
            let m = marks(&[(SECTION_STAT, a)], &[(SECTION_STAT, b)])[0];
            assert_eq!((m.state, m.has_delta), (MARK_CHANGED, 0), "{a}");
        }
        let m = marks(&[(SECTION_STAT, "Cost: 2.50")], &[(SECTION_STAT, "Cost: 2.5")])[0];
        assert_eq!((m.state, m.has_delta), (MARK_CHANGED, 0), "the same amount written another way");
    }

    #[test]
    fn compare_takes_any_text() {
        // Not a panic, whatever the server sends: cut tokens, lone surrogates, empty lines, a short output.
        let odd: Vec<Vec<u16>> = [&[][..], &[0x3C, 0x63], &[0xD800, 0x3A, 0x20], &[0x3A], &[0x2B], &[0x25], &[0x2E, 0x31]]
            .iter()
            .map(|s| s.to_vec())
            .collect();
        for section in 0..5u8 {
            let lines: Vec<(u8, &[u16])> = odd.iter().map(|t| (section, t.as_slice())).collect();
            let mut out = [ExamineMark::default(); 3];
            compare(&lines, &lines, &mut out);
            compare(&lines, &[], &mut out);
            compare(&[], &lines, &mut out);
        }
    }

    #[test]
    fn a_changed_line_names_what_the_other_held() {
        let diff = |a: &str, b: &str| alloc::string::String::from_utf16(&difference(&wide(a), &wide(b))).unwrap();
        assert_eq!(diff("Damage Bonus: Fire 1d6", "Damage Bonus: Fire 2d6"), "2d6");
        assert_eq!(diff("On Hit: Stun DC=14 5% each", "On Hit: Stun DC=16 9% each"), "DC=16 9%");
        assert_eq!(diff("a", "a"), "");
        assert_eq!(diff("a a", "a"), "", "a shorter line shares words from one end only once");
        assert_eq!(diff("", "x y"), "x y");
    }

    #[test]
    fn stock_text_copies_as_it_reads() {
        let lines: [&[u8]; 4] = [b"A <c\xff\x01\x01>long</c> ", b"story", b"Weight: 1\n", b"Cost: 5"];
        let total = lines.iter().map(|l| l.len()).sum();
        assert_eq!(copy_text(&lines, 0, total), b"A long story\nWeight: 1\nCost: 5");
        let story = lines[0].len();
        assert_eq!(copy_text(&lines, story, story + 5), b"story", "no newline past the end of the selection");
        assert_eq!(copy_text(&lines, story + 1, story + 7), b"tory\nWe");
        assert_eq!(copy_text(&lines, 3, 3), b"");
        assert_eq!(copy_text(&[b"<c", b"<c12"], 0, 99), b"<c\n<c12\n", "a token cut short is text");
    }

    fn shaped(lines: &[(u8, &str)]) -> Vec<(u8, u32, u32)> {
        let wide: Vec<(u8, Vec<u16>)> = lines.iter().map(|&(s, t)| (s, wide(t))).collect();
        let refs: Vec<(u8, &[u16])> = wide.iter().map(|(s, t)| (*s, t.as_slice())).collect();
        let mut out = alloc::vec![ExamineShape::default(); refs.len()];
        shapes(&refs, &mut out);
        out.iter().map(|s| (s.shape, s.label, s.value)).collect()
    }

    #[test]
    fn an_item_is_text_then_a_table_a_heading_and_a_table() {
        let got = shaped(&[
            (SECTION_BODY, "Note: a plain blade."),
            (SECTION_STAT, ""),
            (SECTION_STAT, "Base Damage: 1d8"),
            (SECTION_STAT, "Base Critical Threat:19-20/x2"),
            (SECTION_STAT, "Special Properties:"),
            (SECTION_PROPERTY, "Attack Bonus: +1"),
            (SECTION_PROPERTY, "Keen"),
        ]);
        let want = [
            (SHAPE_TEXT, 0, 0),
            (SHAPE_BLANK, 0, 0),
            (SHAPE_ENTRY, 12, 13),
            (SHAPE_ENTRY, 21, 21),
            (SHAPE_HEADING, 0, 0),
            (SHAPE_ENTRY, 13, 14),
            (SHAPE_ENTRY, 0, 0),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn a_spell_is_a_table_and_then_text() {
        let body = |t| (SECTION_BODY, t);
        let got = shaped(&[
            body("Innate Level: 1"),
            body("Descriptor(s):"),
            body("Area of Effect / Target: Point"),
            body(""),
            body("The caster summons a badger: a loyal one."),
        ]);
        let shapes: Vec<u8> = got.iter().map(|g| g.0).collect();
        assert_eq!(shapes, [SHAPE_ENTRY, SHAPE_ENTRY, SHAPE_ENTRY, SHAPE_BLANK, SHAPE_TEXT]);
        assert_eq!(got[1], (SHAPE_ENTRY, 14, 14), "a name without a value keeps its row");
        assert_eq!(shaped(&[body("History:"), body("Long ago.")])[0].0, SHAPE_HEADING);
        assert_eq!(shaped(&[body("History:")])[0].0, SHAPE_TEXT, "nothing follows it");
    }

    #[test]
    fn a_sentence_a_time_and_an_address_have_no_name() {
        for t in ["Take care, friend: run", "12:30", "https://example.com", ": x", "one two three four five six seven: x", ""] {
            assert_eq!(label(&wide(t)), None, "{t}");
        }
        assert_eq!(label(&wide("  Cost: 5")), Some((7, 8)));
        for odd in [&[0xD800u16, 0x3A][..], &[0x3A], &[0x20, 0x3A], &[0x3A, 0x20]] {
            let mut out = [ExamineShape::default(); 1];
            shapes(&[(SECTION_BODY, odd), (9, odd)], &mut out);
        }
    }

    fn slots(open: &[(usize, u64, u64, bool)]) -> [ExamineSlot; WINDOWS] {
        let mut s = [ExamineSlot::default(); WINDOWS];
        for &(i, subject, stamp, pinned) in open {
            s[i] = ExamineSlot { subject, stamp, open: 1, pinned: u8::from(pinned), _pad: [0; 6] };
        }
        s
    }

    #[test]
    fn a_third_item_leaves_the_first_to_compare_with() {
        assert_eq!(place(&slots(&[]), true, 1, true, 6), 0);
        assert_eq!(place(&slots(&[(0, 1, 1, false)]), true, 2, true, 6), 1);
        let two = [(0, 1, 1, false), (1, 2, 2, false)];
        assert_eq!(place(&slots(&two), true, 3, true, 6), 1);
        assert_eq!(place(&slots(&two), true, 1, true, 6), 0, "an item on show keeps its window");
        assert_eq!(place(&slots(&[(0, 1, 1, false), (1, 2, 2, true)]), true, 3, true, 6), 0, "a pin holds");
        assert_eq!(place(&slots(&[(0, 1, 1, true), (1, 2, 2, true)]), true, 3, true, 6), 1, "two pins: the later goes");
        assert_eq!(place(&slots(&[(0, 1, 1, false)]), true, 2, false, 6), 0, "one window only");
    }

    #[test]
    fn everything_else_fills_its_windows_then_replaces_the_oldest() {
        assert_eq!(place(&slots(&[(0, 9, 1, false)]), false, 9, true, 2), 2, "an item's window is not reused");
        let full = [(2, 1, 5, false), (3, 2, 4, false)];
        assert_eq!(place(&slots(&full), false, 3, true, 2), 3);
        assert_eq!(place(&slots(&full), false, 3, true, 3), 4);
        assert_eq!(place(&slots(&[(2, 1, 5, false), (3, 2, 4, true)]), false, 3, true, 2), 2);
        assert_eq!(place(&slots(&full), false, 3, true, 0), 2, "at least one window");
    }

    #[test]
    fn every_examine_message_has_a_kind() {
        let got: Vec<Option<u8>> = (0..8).map(kind_of_minor).collect();
        let want = [None, None, Some(KIND_ITEM), Some(KIND_CREATURE), Some(KIND_PLACEABLE), Some(KIND_TRAP), Some(KIND_DOOR), None];
        assert_eq!(got, want);
    }
}
