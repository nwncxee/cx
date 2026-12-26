//! Live filters over NUI elements (`filter.<input id>=<JSON>`, `docs/ui-policy-contract.md`): the elements a text field
//! fades out as the player types, by the search words the server sent for each.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::overlay::{object, ranged};
use crate::nui::cx_windows::JsonKind;

/// The most elements one filter holds words for, and the most bytes its value takes.
pub const MAX_ENTRIES: usize = 512;
pub const MAX_BYTES: usize = 48_000;
/// The most typed text compared; what is typed past it does not narrow the filter further.
pub const MAX_TYPED: usize = 256;
const DEFAULT_FADE: f64 = 0.15;

#[derive(Clone, Debug)]
struct Entry {
    /// The element's id in ASCII lower case; the list is sorted by it.
    id: Vec<u8>,
    words: String,
    shown: bool,
}

/// One filter and what is typed in its field.
#[derive(Clone, Debug)]
pub struct Filter {
    /// The ids it covers, without the closing `*`.
    target: Vec<u8>,
    entries: Vec<Entry>,
    fade: f32,
    typed: String,
}

impl Filter {
    pub fn parse(src: &str) -> Result<Self, String> {
        if src.len() > MAX_BYTES {
            return Err(format!("over {MAX_BYTES} bytes"));
        }
        let n = object(src)?;
        let target = match n.get_prop("target").map(|v| &v.kind) {
            Some(JsonKind::Str(s)) if s.len() > 1 && s.ends_with('*') => s.as_bytes()[..s.len() - 1].to_vec(),
            _ => return Err(String::from("target is an id prefix ending in *")),
        };
        let Some(JsonKind::Obj(list)) = n.get_prop("text").map(|v| &v.kind) else {
            return Err(String::from("text is an object of element ids and their words"));
        };
        if list.len() > MAX_ENTRIES {
            return Err(format!("more than {MAX_ENTRIES} entries"));
        }
        let mut entries = Vec::with_capacity(list.len());
        for (id, v) in list {
            let JsonKind::Str(words) = &v.kind else {
                return Err(String::from("text is an object of element ids and their words"));
            };
            entries.push(Entry { id: id.as_bytes().to_ascii_lowercase(), words: words.clone(), shown: true });
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Self {
            target,
            entries,
            fade: ranged(src, &n, "fade", 0.0, 1.0)?.unwrap_or(DEFAULT_FADE) as f32,
            typed: String::new(),
        })
    }

    pub fn fade(&self) -> f32 {
        self.fade
    }

    /// What is typed, as compared: lower case, at most [`MAX_TYPED`] bytes.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The field holds `text` now. The same text again does no work and allocates nothing.
    pub fn type_text(&mut self, text: &str) {
        let mut end = text.len().min(MAX_TYPED);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let text = &text[..end];
        if text.chars().flat_map(char::to_lowercase).eq(self.typed.chars()) {
            return;
        }
        self.typed.clear();
        self.typed.extend(text.chars().flat_map(char::to_lowercase));
        for e in &mut self.entries {
            e.shown = self.typed.split_whitespace().all(|w| e.words.contains(w));
        }
    }

    /// Does the filter cover the element `id`?
    pub fn covers(&self, id: &[u8]) -> bool {
        id.len() >= self.target.len() && id[..self.target.len()].eq_ignore_ascii_case(&self.target)
    }

    /// Where the element's words are, for [`Self::fades`]; `None` when the server sent none.
    pub fn entry(&self, id: &[u8]) -> Option<usize> {
        self.entries
            .binary_search_by(|e| e.id.iter().copied().cmp(id.iter().map(u8::to_ascii_lowercase)))
            .ok()
    }

    /// Does what is typed fade out a covered element with this [`Self::entry`]? One without words matches nothing typed.
    pub fn fades(&self, entry: Option<usize>) -> bool {
        if self.typed.split_whitespace().next().is_none() {
            return false;
        }
        !entry.and_then(|i| self.entries.get(i)).is_some_and(|e| e.shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEMS: &str = r#"{"target":"slot_*","text":{"slot_2":"long sword fire","slot_1":"short sword","Slot_10":"épée"}}"#;

    fn fades(f: &Filter, id: &str) -> bool {
        f.covers(id.as_bytes()) && f.fades(f.entry(id.as_bytes()))
    }

    #[test]
    fn every_typed_word_must_be_there() {
        let mut f = Filter::parse(ITEMS).unwrap();
        f.type_text("SWO fi");
        assert!(!fades(&f, "slot_2"));
        assert!(fades(&f, "slot_1"));
        f.type_text("sword");
        assert!(!fades(&f, "slot_1") && !fades(&f, "slot_2"));
        assert_eq!(f.fade(), 0.15);
    }

    #[test]
    fn empty_text_and_spaces_show_all() {
        let mut f = Filter::parse(ITEMS).unwrap();
        assert!(!fades(&f, "slot_1"));
        f.type_text("zzz");
        assert!(fades(&f, "slot_1"));
        f.type_text("  ");
        assert!(!fades(&f, "slot_1"));
        f.type_text("");
        assert!(!fades(&f, "slot_1"));
    }

    #[test]
    fn a_covered_element_without_words_fades_and_an_uncovered_one_never_does() {
        let mut f = Filter::parse(ITEMS).unwrap();
        f.type_text("sword");
        assert!(fades(&f, "slot_99"));
        assert!(!fades(&f, "close"));
    }

    #[test]
    fn ids_and_accented_letters_ignore_case() {
        let mut f = Filter::parse(ITEMS).unwrap();
        f.type_text("ÉP");
        assert_eq!(f.typed(), "ép");
        assert!(!fades(&f, "SLOT_10"));
        assert!(fades(&f, "slot_1"));
    }

    #[test]
    fn typed_text_is_cut_between_letters() {
        let mut f = Filter::parse(ITEMS).unwrap();
        f.type_text(&"é".repeat(200));
        assert_eq!(f.typed().len(), MAX_TYPED);
        f.type_text(&format!("a{}", "é".repeat(200)));
        assert_eq!(f.typed().len(), MAX_TYPED - 1);
    }

    #[test]
    fn a_value_too_large_or_without_its_fields_is_refused() {
        let entries: Vec<String> = (0..=MAX_ENTRIES).map(|i| format!("\"s{i}\":\"\"")).collect();
        let src = format!(r#"{{"target":"s*","text":{{{}}}}}"#, entries.join(","));
        assert_eq!(Filter::parse(&src).unwrap_err(), "more than 512 entries");
        let long = format!(r#"{{"target":"s*","text":{{"s":"{}"}}}}"#, "x".repeat(MAX_BYTES));
        assert_eq!(Filter::parse(&long).unwrap_err(), "over 48000 bytes");
        assert_eq!(Filter::parse(r#"{"target":"s","text":{}}"#).unwrap_err(), "target is an id prefix ending in *");
        assert!(Filter::parse(r#"{"target":"s*"}"#).unwrap_err().starts_with("text is an object"));
        assert!(Filter::parse(r#"{"target":"s*","text":{},"fade":2}"#).unwrap_err().starts_with("fade is a number"));
    }
}
