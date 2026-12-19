//! Chat tab text filters (`managed/Services/Chat/Core/Model/TabFilters.cs`): the per-channel "only matching"
//! pattern of a chat tab, compiled once and asked of each line.
//!
//! The pattern is a `regex` crate regular expression, so its syntax is the one that crate documents and a
//! match costs time linear in the line whatever the pattern: a server cannot stall the client with a line
//! built against a player's filter. A match anywhere in the line counts unless the pattern anchors it.

use alloc::string::String;

use regex::{Error, Regex, RegexBuilder};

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
    /// Compile `pattern` (UTF-16). On a syntax error `message` holds the parser's one-line reason.
    pub fn compile(pattern: &[u16], message: &mut String) -> Result<Self, FilterError> {
        message.clear();
        if pattern.len() > MAX_PATTERN_UNITS {
            return Err(FilterError::TooBig);
        }
        let Ok(pattern) = String::from_utf16(pattern) else {
            return Err(FilterError::NotText);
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

    /// Whether the pattern matches anywhere in `text` (UTF-16; an unpaired surrogate reads as U+FFFD).
    pub fn matches(&self, text: &[u16]) -> bool {
        let mut utf8 = String::with_capacity(text.len());
        utf8.extend(char::decode_utf16(text.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
        self.regex.is_match(&utf8)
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

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn hit(pattern: &str, text: &str) -> bool {
        let mut message = String::new();
        let filter = LineFilter::compile(&u16s(pattern), &mut message).unwrap_or_else(|e| panic!("{pattern}: {e:?} {message}"));
        filter.matches(&u16s(text))
    }

    fn refused(pattern: &[u16]) -> (FilterError, String) {
        let mut message = String::new();
        match LineFilter::compile(pattern, &mut message) {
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
    }

    #[test]
    fn text_past_ascii_matches_by_character() {
        assert!(hit("^.t.$", "\u{e9}t\u{e9}"));
        assert!(hit("(?i)\u{e9}T\u{c9}", "\u{c9}t\u{e9}"));
        assert!(hit(r"^\w+$", "na\u{ef}ve"));
        // A lone surrogate is not text; the line still reads, with U+FFFD in its place.
        let filter = LineFilter::compile(&u16s("^a.b$"), &mut String::new()).expect("compiles");
        assert!(filter.matches(&[0x61, 0xd800, 0x62]));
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
