//! Chat tab text filters (`managed/Services/Chat/Core/Model/TabFilters.cs`): the per-channel filter of a chat
//! tab, compiled once and asked of each line.
//!
//! A filter is a text the message must start with, contain or end with (capitals ignored), or a regular
//! expression. All four run on the `regex` crate -- the plain texts as an escaped, anchored pattern -- so a
//! regular expression has the syntax that crate documents, and a match costs time linear in the line whatever
//! the pattern: a server cannot stall the client with a line built against a player's filter.
//!
//! A filter reads the message, not who said it: on a speech channel the engine writes a line as
//! `Name: text`, or `Name: [Tell] text` with the channel's tag on one that is not Talk, and what follows the
//! name and that tag is what is matched, unless the filter is told to read the name too. Any other line is
//! matched whole.

use alloc::format;
use alloc::string::String;

use cx_core::services::chat::{CH_FLAG_TALK, SPEECH_CHANNEL_MASK};
use regex::{Error, Regex, RegexBuilder};

/// How a filter's text is read. The values cross the C ABI.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum FilterKind {
    /// A `regex` crate regular expression, matched anywhere in the message unless it anchors itself.
    Regex = 0,
    /// The message starts with the text, capitals ignored.
    StartsWith = 1,
    /// The message contains the text, capitals ignored.
    Contains = 2,
    /// The message ends with the text, capitals ignored.
    EndsWith = 3,
    /// It is the text, capitals ignored. For an item's name (`super::item_groups`): a chat tab does not offer it.
    Exact = 4,
}

impl FilterKind {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Regex),
            1 => Some(Self::StartsWith),
            2 => Some(Self::Contains),
            3 => Some(Self::EndsWith),
            4 => Some(Self::Exact),
            _ => None,
        }
    }
}

/// Longest pattern taken, in UTF-16 units: past the settings panel's own text limit.
pub const MAX_PATTERN_UNITS: usize = 1024;
/// Most memory one compiled pattern may take, in bytes. It bounds what a counted repeat can build, and
/// with it the work one line costs.
pub const MAX_COMPILED_BYTES: usize = 128 * 1024;

/// Why a pattern compiled to no filter.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum FilterError {
    /// Not a regular expression: the message says what is wrong with it.
    Syntax,
    /// Longer than [`MAX_PATTERN_UNITS`], or compiling past [`MAX_COMPILED_BYTES`].
    TooBig,
    /// Not UTF-16 text.
    NotText,
}

/// One compiled pattern.
pub struct LineFilter {
    regex: Regex,
}

impl LineFilter {
    /// Compile `pattern` (UTF-16) read as `kind`. On a syntax error, which only a regular expression can
    /// have, `message` holds the parser's one-line reason.
    pub fn compile(kind: FilterKind, pattern: &[u16], message: &mut String) -> Result<Self, FilterError> {
        message.clear();
        if pattern.len() > MAX_PATTERN_UNITS {
            return Err(FilterError::TooBig);
        }
        match String::from_utf16(pattern) {
            Ok(pattern) => Self::compile_text(kind, &pattern, message),
            Err(_) => Err(FilterError::NotText),
        }
    }

    /// [`LineFilter::compile`] of a text the caller keeps short.
    pub fn compile_text(kind: FilterKind, pattern: &str, message: &mut String) -> Result<Self, FilterError> {
        // (?s): a plain text's ends are the message's, whatever line breaks it holds.
        let pattern = match kind {
            FilterKind::Regex => String::from(pattern),
            FilterKind::StartsWith => format!(r"(?is)\A{}", regex::escape(pattern)),
            FilterKind::Contains => format!("(?is){}", regex::escape(pattern)),
            FilterKind::EndsWith => format!(r"(?is){}\z", regex::escape(pattern)),
            FilterKind::Exact => format!(r"(?is)\A{}\z", regex::escape(pattern)),
        };
        match RegexBuilder::new(&pattern).size_limit(MAX_COMPILED_BYTES).build() {
            Ok(regex) => Ok(Self { regex }),
            Err(Error::Syntax(report)) => {
                message.push_str(syntax_reason(&report));
                Err(FilterError::Syntax)
            }
            Err(_) => Err(FilterError::TooBig),
        }
    }

    /// Whether the filter passes the line `text` (UTF-16; an unpaired surrogate reads as U+FFFD) that arrived
    /// on `channel`: its message, which on a speech channel is what follows the speaker's name, or with
    /// `with_name` the whole line as written, name and channel tag included.
    pub fn matches(&self, text: &[u16], channel: u32, with_name: bool) -> bool {
        let text = if with_name { text } else { message_of(text, channel) };
        let mut utf8 = String::with_capacity(text.len());
        utf8.extend(char::decode_utf16(text.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
        self.is_match(&utf8)
    }

    /// Whether the filter passes `text` as it is.
    pub fn is_match(&self, text: &str) -> bool {
        self.regex.is_match(text)
    }
}

/// Whether a line on `channel` opens with its speaker's name, so that reading the name too is a choice there.
pub const fn names_speaker(channel: u32) -> bool {
    channel & SPEECH_CHANNEL_MASK != 0
}

/// Longest channel tag (`[Tell]`, in the game's language) skipped in front of a message, brackets included.
const MAX_TAG_UNITS: usize = 32;

/// The message of a line: on a speech channel what follows the first `": "`, which ends the speaker's name
/// the engine writes in front, and on one that is not Talk also the bracketed channel tag right after it; the
/// whole line on any other channel, or when there is no such name.
pub fn message_of(text: &[u16], channel: u32) -> &[u16] {
    if channel & SPEECH_CHANNEL_MASK == 0 {
        return text;
    }
    let Some(colon) = text.windows(2).position(|w| w == [0x3a, 0x20]) else {
        return text;
    };
    let said = &text[colon + 2..];
    if channel & SPEECH_CHANNEL_MASK & !CH_FLAG_TALK == 0 || said.first() != Some(&0x5b) {
        return said;
    }
    let head = &said[..said.len().min(MAX_TAG_UNITS)];
    match head.windows(2).position(|w| w == [0x5d, 0x20]) {
        Some(close) => &said[close + 2..],
        None => said,
    }
}

/// The reason out of the parser's report, which draws the pattern with a caret under the fault and ends
/// in an `error: <reason>` line.
fn syntax_reason(report: &str) -> &str {
    let last = report.lines().last().unwrap_or(report).trim();
    last.strip_prefix("error: ").unwrap_or(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use cx_core::services::chat::{CH_FLAG_PARTY, CH_FLAG_TELL, CH_FLAG_WHISPER};

    /// Feedback (`CCMESSAGE`): not a speech channel, so its lines are matched whole.
    const FEEDBACK: u32 = 0x080;

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn filter(kind: FilterKind, pattern: &str) -> LineFilter {
        let mut message = String::new();
        LineFilter::compile(kind, &u16s(pattern), &mut message).unwrap_or_else(|e| panic!("{pattern}: {e:?} {message}"))
    }

    /// A regular expression against a Feedback line.
    fn hit(pattern: &str, text: &str) -> bool {
        filter(FilterKind::Regex, pattern).matches(&u16s(text), FEEDBACK, false)
    }

    fn refused(pattern: &[u16]) -> (FilterError, String) {
        let mut message = String::new();
        match LineFilter::compile(FilterKind::Regex, pattern, &mut message) {
            Ok(_) => panic!("compiled"),
            Err(e) => (e, message),
        }
    }

    #[test]
    fn the_reported_example_keeps_only_experience_lines() {
        let p = "^Experience Gained:";
        assert!(hit(p, "Experience Gained: 25"));
        assert!(!hit(p, "You said Experience Gained: 25"));
        assert!(!hit(p, "Acquired Item: Longsword"));
        assert!(!hit(p, "experience gained: 25"));
        assert!(hit("(?i)^experience GAINED", "Experience Gained: 25"));
    }

    #[test]
    fn a_speech_line_is_matched_on_its_message_not_its_speaker() {
        // The report: [lox] on Talk, "Test" said by a character whose name holds those letters.
        let lox = filter(FilterKind::Regex, "[lox]");
        assert!(!lox.matches(&u16s("Loxley Oxblood: Test"), CH_FLAG_TALK, false));
        assert!(lox.matches(&u16s("Tim: hello"), CH_FLAG_TALK, false));
        assert!(filter(FilterKind::Regex, "^Test$").matches(&u16s("Loxley Oxblood: Test"), CH_FLAG_TALK, false));
        // Only the first ": " ends the name; the message keeps its own.
        assert_eq!(message_of(&u16s("Bob: note: bring rope"), CH_FLAG_TALK), u16s("note: bring rope"));
        // Past Talk the channel's tag follows the name, and is not the message either.
        assert_eq!(message_of(&u16s("Bob: [Tell] hi"), CH_FLAG_TELL), u16s("hi"));
        assert_eq!(message_of(&u16s("Bob: [Whisper] [ooc] brb"), CH_FLAG_WHISPER), u16s("[ooc] brb"));
        assert_eq!(message_of(&u16s("Bob: no tag here"), CH_FLAG_PARTY), u16s("no tag here"));
        assert_eq!(message_of(&u16s("Bob: [unclosed"), CH_FLAG_PARTY), u16s("[unclosed"));
        assert_eq!(message_of(&u16s("Bob: [ooc] on Talk is the player's own"), CH_FLAG_TALK), u16s("[ooc] on Talk is the player's own"));
        let long_tag = alloc::format!("Bob: [{}] x", "t".repeat(MAX_TAG_UNITS));
        assert_eq!(message_of(&u16s(&long_tag), CH_FLAG_TELL), u16s(&long_tag[5..]));
        assert!(filter(FilterKind::StartsWith, "hi").matches(&u16s("Bob: [Tell] Hi there"), CH_FLAG_TELL, false));
        // Told to read the name too, a filter sees the line as written.
        assert!(lox.matches(&u16s("Loxley Oxblood: Test"), CH_FLAG_TALK, true));
        assert!(filter(FilterKind::StartsWith, "bob: [tell]").matches(&u16s("Bob: [Tell] Hi there"), CH_FLAG_TELL, true));
        assert!(!filter(FilterKind::StartsWith, "hi").matches(&u16s("Bob: [Tell] Hi there"), CH_FLAG_TELL, true));
        assert!(names_speaker(CH_FLAG_TELL) && names_speaker(CH_FLAG_TALK) && !names_speaker(FEEDBACK) && !names_speaker(0));
        // No name in front, or not a speech channel: the whole line.
        assert_eq!(message_of(&u16s("The door is locked."), CH_FLAG_TALK), u16s("The door is locked."));
        assert_eq!(message_of(&u16s("Experience Gained: 25"), FEEDBACK), u16s("Experience Gained: 25"));
        assert_eq!(message_of(&u16s("Bob: "), CH_FLAG_TALK), u16s(""));
        assert_eq!(message_of(&[], CH_FLAG_TALK), &[] as &[u16]);
    }

    #[test]
    fn the_plain_kinds_read_their_text_literally_and_ignore_capitals() {
        let line = u16s("Experience Gained: 25 (bonus)");
        assert!(filter(FilterKind::StartsWith, "experience gained").matches(&line, FEEDBACK, false));
        assert!(!filter(FilterKind::StartsWith, "Gained").matches(&line, FEEDBACK, false));
        assert!(filter(FilterKind::Contains, "GAINED: 25").matches(&line, FEEDBACK, false));
        assert!(!filter(FilterKind::Contains, "Gained: 26").matches(&line, FEEDBACK, false));
        assert!(filter(FilterKind::EndsWith, "(BONUS)").matches(&line, FEEDBACK, false));
        assert!(!filter(FilterKind::EndsWith, "25").matches(&line, FEEDBACK, false));
        // What a regular expression would read as syntax is plain text here.
        assert!(filter(FilterKind::Contains, "(bonus)").matches(&line, FEEDBACK, false));
        assert!(!filter(FilterKind::Contains, "2.").matches(&line, FEEDBACK, false));
        assert!(filter(FilterKind::Contains, "[lox]").matches(&u16s("see [lox] there"), FEEDBACK, false));
        assert!(!filter(FilterKind::Contains, "[lox]").matches(&u16s("hello"), FEEDBACK, false));
        assert!(filter(FilterKind::StartsWith, "a(").matches(&u16s("A(b"), FEEDBACK, false));
        // On a speech channel they read the message: it starts after the name.
        assert!(filter(FilterKind::StartsWith, "hello").matches(&u16s("Bob: Hello there"), CH_FLAG_TALK, false));
        assert!(!filter(FilterKind::StartsWith, "bob").matches(&u16s("Bob: Hello there"), CH_FLAG_TALK, false));
        assert!(filter(FilterKind::EndsWith, "there").matches(&u16s("Bob: Hello there"), CH_FLAG_TALK, false));
        // The message's ends, not a line's inside it.
        assert!(!filter(FilterKind::EndsWith, "one").matches(&u16s("one\ntwo"), FEEDBACK, false));
        assert!(filter(FilterKind::EndsWith, "one\ntwo").matches(&u16s("zero one\ntwo"), FEEDBACK, false));
        assert_eq!(FilterKind::from_i32(3), Some(FilterKind::EndsWith));
        assert_eq!(FilterKind::from_i32(4), Some(FilterKind::Exact));
        assert_eq!(FilterKind::from_i32(5), None);
        assert_eq!(FilterKind::from_i32(-1), None);
    }

    #[test]
    fn a_plain_word_matches_anywhere_and_an_empty_pattern_matches_all() {
        assert!(hit("gold", "You lost 5 gold pieces"));
        assert!(!hit("gold", "You lost 5 silver pieces"));
        assert!(hit("", "anything"));
        assert!(hit("", ""));
    }

    #[test]
    fn classes_repeats_and_alternation_read_as_the_regex_crate_documents() {
        assert!(hit(r"^(Acquired|Lost) Item", "Lost Item: Rope"));
        assert!(!hit(r"^(Acquired|Lost) Item", "Found Item: Rope"));
        assert!(hit(r"\d+ gold pieces$", "You lost 15 gold pieces"));
        assert!(!hit(r"\d+ gold pieces$", "You lost some gold pieces"));
        assert!(hit(r"\bcat\b", "a cat sat"));
        assert!(!hit(r"\bcat\b", "concatenate"));
        assert!(hit(r"^a{2,3}$", "aaa"));
        assert!(!hit(r"^a{2,3}$", "aaaa"));
        assert!(hit(r"^[^0-9]*$", "no digits here"));
        assert!(hit("[lox]", "box"));
        assert!(!hit("[lox]", "Test"));
    }

    #[test]
    fn text_past_ascii_matches_by_character() {
        assert!(hit("^.t.$", "\u{e9}t\u{e9}"));
        assert!(hit("(?i)\u{e9}T\u{c9}", "\u{c9}t\u{e9}"));
        assert!(hit(r"^\w+$", "na\u{ef}ve"));
        assert!(filter(FilterKind::Contains, "\u{c9}T\u{c9}").matches(&u16s("l'\u{e9}t\u{e9}"), FEEDBACK, false));
        // A lone surrogate is not text; the line still reads, with U+FFFD in its place.
        assert!(filter(FilterKind::Regex, "^a.b$").matches(&[0x61, 0xd800, 0x62], FEEDBACK, false));
    }

    #[test]
    fn a_bad_pattern_says_why_in_one_line() {
        let (kind, message) = refused(&u16s("ab(cd"));
        assert_eq!(kind, FilterError::Syntax);
        assert_eq!(message, "unclosed group");
        let (kind, message) = refused(&u16s("[a-"));
        assert_eq!(kind, FilterError::Syntax);
        assert_eq!(message, "unclosed character class");
        let (kind, message) = refused(&u16s("*a"));
        assert_eq!(kind, FilterError::Syntax);
        assert_eq!(message, "repetition operator missing expression");
    }

    #[test]
    #[cfg_attr(miri, ignore = "compiling up to the size limit takes minutes interpreted")]
    fn size_and_encoding_limits_refuse_the_pattern() {
        assert_eq!(refused(&u16s(&"a".repeat(MAX_PATTERN_UNITS + 1))).0, FilterError::TooBig);
        assert_eq!(refused(&u16s(r"(\w{100}){100}")).0, FilterError::TooBig);
        assert_eq!(refused(&[0x61, 0xdc00]).0, FilterError::NotText);
        let mut message = String::new();
        let lone = LineFilter::compile(FilterKind::Contains, &[0x61, 0xdc00], &mut message);
        assert_eq!(lone.err(), Some(FilterError::NotText));
    }

    #[test]
    #[cfg_attr(miri, ignore = "8k-character lines take minutes interpreted; the bound is the regex crate's")]
    fn nested_repeats_stay_linear_on_a_hostile_line() {
        // A backtracking matcher takes 2^n steps on these.
        let line = "a".repeat(8192);
        assert!(!hit("^(a*)*b$", &line));
        assert!(!hit("^(a|aa)+$", &(line.clone() + "b")));
        assert!(hit("(a+)+$", &line));
    }
}
