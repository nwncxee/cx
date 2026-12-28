//! The settings text a player copies to share or back up a setup, and what a pasted one may change
//! (`managed/Framework/SettingsShare.cs`). The text is `cx.cfg`'s own `key=value` format between two marker
//! lines, so a paste that lost its start or end is told apart from a whole one.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::framework::cmd_registry::ascii_lower;
use crate::framework::config_text::scan_cfg_pairs;
use crate::framework::knob_file::{self, eq_ascii_ignore_case, is_bag_owned, is_declared, starts_with_ascii_ignore_case};

/// The first and last line. Neither holds a `=`, so neither reads back as a setting.
const OPEN_LINE: &[u8] = b"# CX settings -- copy everything down to the last line, then paste it under General in /settings";
const CLOSE_LINE: &[u8] = b"# end of CX settings";
/// What a line must start with, past its `#`, to count as a marker: the rest is prose.
const OPEN: &[u8] = b"CX settings";
const CLOSE: &[u8] = b"end of CX settings";

/// Longest text read, far past any real setup: the clipboard may hold anything.
pub const MAX_BYTES: usize = 256 * 1024;

type Pair = (Vec<u8>, Vec<u8>);

#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Verdict {
    /// The text may be applied.
    Whole = 0,
    /// Nothing in it is a setting that can be shared.
    Foreign = 1,
    /// One marker line is there and its partner is not: applying it would reset what went missing.
    Cut = 2,
    /// Longer than [`MAX_BYTES`].
    TooLong = 3,
}

pub struct Taken {
    pub verdict: Verdict,
    /// The settings to apply, one per key; empty unless [`Verdict::Whole`].
    pub pairs: Vec<Pair>,
    /// Distinct keys the text names that are not shared settings.
    pub unused: usize,
}

impl Taken {
    const fn refused(verdict: Verdict) -> Self {
        Self { verdict, pairs: Vec::new(), unused: 0 }
    }
}

/// The text for `off_default` settings and `bag_pairs`, and how many lines it holds.
pub fn compose(off_default: &[Pair], bag_pairs: &[Pair]) -> (Vec<u8>, usize) {
    let (mut out, count) = knob_file::compose(OPEN_LINE, &[], off_default, &[], bag_pairs, &[]);
    out.extend_from_slice(CLOSE_LINE);
    out.push(b'\n');
    (out, count)
}

/// Read a pasted text: keep the keys in `shared` or under a `bag_prefixes` prefix, the last line winning. A key
/// `renames` lists carries on under its new name unless the text also sets that one. Text without marker lines (a
/// whole `cx.cfg`, a few lines typed by hand) is taken when it names at least one shared setting.
pub fn take(text: &[u8], shared: &[Vec<u8>], bag_prefixes: &[Vec<u8>], renames: &[Pair]) -> Taken {
    if text.len() > MAX_BYTES {
        return Taken::refused(Verdict::TooLong);
    }
    let text = text.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(text);
    let Some(marked) = markers_pair_up(text) else {
        return Taken::refused(Verdict::Cut);
    };

    let mut live: BTreeMap<Vec<u8>, Pair> = BTreeMap::new();
    let mut carried: BTreeMap<Vec<u8>, Pair> = BTreeMap::new();
    for s in scan_cfg_pairs(text) {
        let key = &text[s.key_start as usize..(s.key_start + s.key_len) as usize];
        if key[0] == b'#' {
            continue;
        }
        let val = text[s.val_start as usize..(s.val_start + s.val_len) as usize].to_vec();
        match renames.iter().find(|(from, _)| eq_ascii_ignore_case(key, from)) {
            Some((_, to)) => carried.insert(folded(to), (to.clone(), val)),
            None => live.insert(folded(key), (key.to_vec(), val)),
        };
    }
    for (k, pair) in carried {
        live.entry(k).or_insert(pair);
    }

    let named = live.len();
    let pairs: Vec<Pair> =
        live.into_values().filter(|(k, _)| is_declared(k, shared) || is_bag_owned(k, bag_prefixes)).collect();
    let unused = named - pairs.len();
    // A marked text with no line at all is a setup left at its defaults.
    if pairs.is_empty() && !(marked && unused == 0) {
        return Taken { verdict: Verdict::Foreign, pairs, unused };
    }
    Taken { verdict: Verdict::Whole, pairs, unused }
}

fn folded(key: &[u8]) -> Vec<u8> {
    key.iter().map(|&b| ascii_lower(b)).collect()
}

/// Whether the text holds marker lines, or `None` when one is missing its partner.
fn markers_pair_up(text: &[u8]) -> Option<bool> {
    let (mut open, mut seen) = (false, false);
    for line in text.split(|&b| b == b'\n') {
        let line = line.trim_ascii();
        let Some(prose) = line.strip_prefix(b"#") else { continue };
        let prose = prose.trim_ascii_start();
        if starts_with_ascii_ignore_case(prose, OPEN) {
            if open {
                return None;
            }
            (open, seen) = (true, true);
        } else if starts_with_ascii_ignore_case(prose, CLOSE) {
            if !open {
                return None;
            }
            open = false;
        }
    }
    if open { None } else { Some(seen) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    fn b(s: &str) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    fn p(k: &str, v: &str) -> Pair {
        (b(k), b(v))
    }

    /// `ui.font` and `photo.fov` are shared, `chat.w*` is a shared bag, `free.fov` is `photo.fov`'s old name.
    fn read(text: &str) -> (Verdict, Vec<(String, String)>, usize) {
        let t = take(text.as_bytes(), &[b("ui.font"), b("photo.fov")], &[b("chat.w")], &[p("free.fov", "photo.fov")]);
        let s = |v: &[u8]| String::from_utf8(v.to_vec()).unwrap();
        (t.verdict, t.pairs.iter().map(|(k, v)| (s(k), s(v))).collect(), t.unused)
    }

    fn kv(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|&(k, v)| (k.into(), v.into())).collect()
    }

    #[test]
    fn a_composed_text_reads_back_whole() {
        let (text, count) = compose(&[p("ui.font", "20")], &[p("chat.w0.t0.label", "All = every one")]);
        assert_eq!(count, 2);
        let text = String::from_utf8(text).unwrap();
        assert!(text.starts_with("# CX settings") && text.ends_with("\n# end of CX settings\n"));
        assert_eq!(read(&text), (Verdict::Whole, kv(&[("chat.w0.t0.label", "All = every one"), ("ui.font", "20")]), 0));
    }

    #[test]
    fn a_text_that_lost_an_end_is_cut() {
        assert_eq!(read("# CX settings\nui.font=20\n").0, Verdict::Cut);
        assert_eq!(read("ui.font=20\n# end of CX settings\n").0, Verdict::Cut);
        assert_eq!(read("# CX settings\nui.font=2\n# CX settings\nui.font=20\n# end of CX settings\n").0, Verdict::Cut);
        assert!(read("# CX settings\nui.font=20\n").1.is_empty());
    }

    #[test]
    fn what_a_chat_or_an_editor_adds_around_it_is_ignored() {
        let want = (Verdict::Whole, kv(&[("ui.font", "20")]), 0);
        assert_eq!(read("my setup:\r\n```\r\n  # CX settings\r\n ui.font = 20\r\n#end of cx settings\r\n```"), want);
        assert_eq!(read("\u{FEFF}# CX settings\nui.font=20\n# end of CX settings"), want);
    }

    #[test]
    fn a_plain_cx_cfg_is_taken_for_its_shared_keys() {
        let cfg = "# cx.cfg -- written by CX\nchatlog.dir=/logs\nUI.Font=20\nchat.w0.x=5\n#ui.font=9\n";
        assert_eq!(read(cfg), (Verdict::Whole, kv(&[("chat.w0.x", "5"), ("UI.Font", "20")]), 1));
    }

    #[test]
    fn text_with_no_shared_setting_is_foreign() {
        for t in ["", "hello", "a=1\nb=2", "# CX settings\nchatlog.dir=/logs\n# end of CX settings"] {
            assert_eq!(read(t).0, Verdict::Foreign, "{t}");
        }
        // An all-default setup is a real one: it resets everything.
        assert_eq!(read("# CX settings\n# end of CX settings"), (Verdict::Whole, vec![], 0));
    }

    #[test]
    fn the_last_line_wins_and_a_live_key_beats_its_old_name() {
        assert_eq!(read("ui.font=1\nUI.FONT=2").1, kv(&[("UI.FONT", "2")]));
        assert_eq!(read("Free.Fov=70").1, kv(&[("photo.fov", "70")]));
        assert_eq!(read("photo.fov=50\nfree.fov=70").1, kv(&[("photo.fov", "50")]));
    }

    #[test]
    fn length_is_bounded() {
        let mut t = b("ui.font=20\n");
        t.resize(MAX_BYTES, b'x');
        assert_eq!(take(&t, &[b("ui.font")], &[], &[]).verdict, Verdict::Whole);
        t.push(b'x');
        assert_eq!(take(&t, &[b("ui.font")], &[], &[]).verdict, Verdict::TooLong);
    }
}
