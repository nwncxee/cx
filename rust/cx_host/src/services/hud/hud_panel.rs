//! Shared live plumbing of the CX HUD panels ([`super::action_queue`], [`super::effects`]): engine text through
//! a fixed cache (2DA cells, TLK strrefs, object names, res refs) transcoded to UTF-8 without allocating, and
//! hiding a stock panel while a CX panel stands in for it.

use cx_core::services::hud_panel::TextSpan;

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns;
use crate::engine::engine_gen::views::{CClientExoApp, CGuiPanel, CNWRules, CTlkTable, CTwoDimArrays};
use crate::engine::symbols;
use crate::platform::native::{OwnedExoString, fixed_text_bytes, read_exo_bytes};

/// Bytes one cached text holds (UTF-8, cut at a character boundary).
pub const TEXT_BYTES: usize = 64;

/// `CGuiPanel::state` bit `CGuiPanel::Hide` sets and `CGuiPanel::UnHide` clears (Linux `+0xb8`, Windows `+0xb0`).
pub const PANEL_HIDDEN: u32 = 0x2;

/// Longest engine string read before transcoding; panel text is a name or a res ref.
const EXO_READ_MAX: usize = 256;

#[repr(C, align(8))]
struct AlignedExo([u8; 32]);

/// The live object behind a global symbol that holds a pointer (`g_pRules`, `g_pTlkTable`), or 0.
fn global_ptr(sym: SymId) -> isize {
    let at = symbols::resolve_sym(sym);
    if at <= 0 {
        return 0;
    }
    // SAFETY: the symbol resolved to the address of a pointer-sized global.
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(at as usize)) }
}

/// `CNWRules`, or 0 before the rules load.
pub fn rules() -> isize {
    global_ptr(SymId::Rules)
}

/// The rules' 2DA set (null before the rules load).
pub fn two_dim_arrays() -> CTwoDimArrays {
    let r = rules();
    if r == 0 {
        return CTwoDimArrays::new(0);
    }
    // SAFETY: live rules object.
    CTwoDimArrays::new(unsafe { CNWRules::new(r).two_dim_arrays() })
}

/// The cached 2DA `name` of `arrays`, for reading at once, since the cache may let it go later: 0 when there is none by that
/// name, None before the rules load.
pub fn cached_2da(arrays: &CTwoDimArrays, name: &[u8]) -> Option<isize> {
    let get = fns::two_dim_get_cached2_da().filter(|_| arrays.ptr != 0)?;
    let name = OwnedExoString::new(name);
    // SAFETY: a live table set, and a name that outlives the call.
    let table = unsafe { get(arrays.ptr, name.as_isize(), 0) };
    if cfg!(target_os = "windows") {
        // Win64 TwoDimGetCached2DA destroys its by-value CExoString copy.
        name.drop_shell_only();
    } else {
        drop(name);
    }
    Some(table)
}

/// `CTlkTable`, or 0 before it loads.
pub fn tlk() -> isize {
    global_ptr(SymId::TlkTable)
}

/// Length of the longest prefix of `s` no longer than `max` that ends on a UTF-8 character boundary.
pub fn utf8_cut(s: &[u8], max: usize) -> usize {
    if s.len() <= max {
        return s.len();
    }
    let mut n = max;
    while n > 0 && (s[n] & 0xC0) == 0x80 {
        n -= 1;
    }
    n
}

/// Transcode engine codepage bytes into `out` as UTF-8, cut at a character boundary; returns the bytes written.
///
/// Mirrors `decode_engine_bytes_to_utf8` without allocating: ASCII, and on POSIX valid UTF-8, copy through;
/// a byte at or above 0x80 goes through `Encoding::SingleCharToUTF8` when it resolves, else reads as Latin-1.
pub fn engine_to_utf8(raw: &[u8], out: &mut [u8]) -> usize {
    if raw.is_ascii() || (!cfg!(target_os = "windows") && core::str::from_utf8(raw).is_ok()) {
        let n = utf8_cut(raw, out.len());
        out[..n].copy_from_slice(&raw[..n]);
        return n;
    }
    let to_cp = fns::encoding_single_char_to_utf8();
    let mut n = 0usize;
    for &b in raw {
        let cp = if b < 0x80 {
            u32::from(b)
        } else if let Some(f) = to_cp {
            // SAFETY: resolved engine helper mapping one codepage byte to a code point.
            (unsafe { f(b, 0) }) as u32
        } else {
            u32::from(b)
        };
        let ch = char::from_u32(cp).unwrap_or(char::REPLACEMENT_CHARACTER);
        let w = ch.len_utf8();
        if n + w > out.len() {
            break;
        }
        ch.encode_utf8(&mut out[n..n + w]);
        n += w;
    }
    n
}

/// Turn a 2DA label into words: `_` becomes a space, an all-caps label keeps only each word's first capital,
/// and a lower-to-upper step in CamelCase opens a new word (`MoveToPoint` -> "Move To Point", `AC_INCREASE` ->
/// "Ac Increase"). Returns the bytes written to `out`.
pub fn prettify_label(label: &[u8], out: &mut [u8]) -> usize {
    let mut n = 0usize;
    let mut word_start = true;
    let mut prev_lower = false;
    let all_caps = !label.iter().any(u8::is_ascii_lowercase);
    for &b in label {
        if n >= out.len() {
            break;
        }
        if b == b'_' || b == b' ' {
            if n > 0 && out[n - 1] != b' ' {
                out[n] = b' ';
                n += 1;
            }
            word_start = true;
            prev_lower = false;
            continue;
        }
        if !all_caps && b.is_ascii_uppercase() && prev_lower && n > 0 {
            out[n] = b' ';
            n += 1;
            word_start = true;
            if n >= out.len() {
                break;
            }
        }
        let c = if all_caps && !word_start { b.to_ascii_lowercase() } else { b };
        out[n] = c;
        n += 1;
        prev_lower = c.is_ascii_lowercase();
        word_start = false;
    }
    while n > 0 && out[n - 1] == b' ' {
        n -= 1;
    }
    n
}

/// Copy a fixed 16-byte engine `CResRef` field into `out` (trailing NULs dropped); returns the bytes written.
///
/// # Safety
/// `field` is null or readable for 16 bytes.
pub unsafe fn resref_text(field: *const u8, out: &mut [u8]) -> usize {
    if field.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees 16 readable bytes.
    let raw = unsafe { core::slice::from_raw_parts(field, 16) };
    engine_to_utf8(fixed_text_bytes(raw), out)
}

/// Read one 2DA string cell as UTF-8 into `out` (0 when the cell is `****`, absent, or the helpers are
/// unresolved). `col` is the column name; 2DA column lookups ignore case.
pub fn two_da_string(table: isize, row: i32, col: &[u8], out: &mut [u8]) -> usize {
    if table == 0 || row < 0 || col.is_empty() || col.len() >= 32 {
        return 0;
    }
    let (Some(get_str), Some(exo_init), Some(exo_dtor)) =
        (fns::c2_da_get_c_exo_string_entry(), fns::exo_string_init(), fns::exo_string_dtor())
    else {
        return 0;
    };
    let mut name = [0u8; 32];
    name[..col.len()].copy_from_slice(col);
    let mut col_buf = AlignedExo([0u8; 32]);
    let mut cell_buf = AlignedExo([0u8; 32]);
    let col_ptr = col_buf.0.as_mut_ptr() as usize as isize;
    let cell_ptr = cell_buf.0.as_mut_ptr() as usize as isize;
    let mut n = 0usize;
    // SAFETY: zeroed, aligned CExoString storage on the stack; both are destroyed before returning.
    unsafe {
        exo_init(col_ptr, name.as_mut_ptr(), u32::MAX);
        if get_str(table, row, col_ptr, cell_ptr) != 0 {
            let (raw, _) = read_exo_bytes(cell_buf.0.as_ptr(), EXO_READ_MAX);
            n = engine_to_utf8(raw, out);
        }
        exo_dtor(cell_ptr);
        exo_dtor(col_ptr);
    }
    n
}

/// Read one 2DA integer cell (`None` for `****`, an absent row, or unresolved helpers).
pub fn two_da_int(table: isize, row: i32, col: &[u8]) -> Option<i32> {
    if table == 0 || row < 0 || col.is_empty() || col.len() >= 32 {
        return None;
    }
    let (Some(get_int), Some(exo_init), Some(exo_dtor)) =
        (fns::c2_da_get_int_entry(), fns::exo_string_init(), fns::exo_string_dtor())
    else {
        return None;
    };
    let mut name = [0u8; 32];
    name[..col.len()].copy_from_slice(col);
    let mut col_buf = AlignedExo([0u8; 32]);
    let col_ptr = col_buf.0.as_mut_ptr() as usize as isize;
    let mut v = 0i32;
    // SAFETY: zeroed, aligned CExoString storage on the stack, destroyed before returning.
    let ok = unsafe {
        exo_init(col_ptr, name.as_mut_ptr(), u32::MAX);
        let ok = get_int(table, row, col_ptr, &mut v) != 0;
        exo_dtor(col_ptr);
        ok
    };
    ok.then_some(v)
}

/// Resolve a TLK strref (through the server's overrides and the module's custom TLK) into `out` as UTF-8.
pub fn tlk_text(strref: u32, out: &mut [u8]) -> usize {
    let table = tlk();
    if table == 0 {
        return 0;
    }
    let Some(exo_dtor) = fns::exo_string_dtor() else {
        return 0;
    };
    let mut ret = AlignedExo([0u8; 32]);
    let ret_ptr = ret.0.as_mut_ptr();
    // SAFETY: `GetSimpleString` writes a caller-owned CExoString into the zeroed storage; freed below.
    unsafe {
        CTlkTable::new(table).tlk_get_simple_string(ret_ptr.cast(), strref);
        let (raw, _) = read_exo_bytes(ret.0.as_ptr(), EXO_READ_MAX);
        let n = engine_to_utf8(raw, out);
        exo_dtor(ret_ptr as usize as isize);
        n
    }
}

/// The display name the client knows for an object (creature name, door or placeable strref) into `out`.
pub fn object_name(app: isize, id: u32, out: &mut [u8]) -> usize {
    if app == 0 {
        return 0;
    }
    let Some(exo_dtor) = fns::exo_string_dtor() else {
        return 0;
    };
    if fns::get_object_name().is_none() {
        return 0;
    }
    let mut ret = AlignedExo([0u8; 32]);
    let ret_ptr = ret.0.as_mut_ptr();
    // SAFETY: `GetObjectName` fills the zeroed caller-owned CExoString; freed below.
    unsafe {
        CClientExoApp::new(app).get_object_name(id, ret_ptr as usize as isize);
        let (raw, _) = read_exo_bytes(ret.0.as_ptr(), EXO_READ_MAX);
        let n = engine_to_utf8(raw, out);
        exo_dtor(ret_ptr as usize as isize);
        n
    }
}

/// `CNWRules` spell count (0 before the rules load).
pub fn spell_count() -> u32 {
    let r = rules();
    if r == 0 {
        return 0;
    }
    // SAFETY: live rules object.
    let arr = unsafe { CNWRules::new(r).spell_array() };
    if arr.is_null() {
        return 0;
    }
    let n = unsafe { arr.count() };
    if n > 0 { n as u32 } else { 0 }
}

#[derive(Copy, Clone)]
struct TextSlot {
    used: bool,
    /// Resolved to nothing; retried after the caller's retry window.
    missing: bool,
    len: u8,
    key: u64,
    at_ms: u64,
    bytes: [u8; TEXT_BYTES],
}

const EMPTY_SLOT: TextSlot =
    TextSlot { used: false, missing: false, len: 0, key: 0, at_ms: 0, bytes: [0; TEXT_BYTES] };

/// A fixed-size key -> UTF-8 text cache with round-robin replacement and timed negative entries.
pub struct TextCache<const N: usize> {
    slots: [TextSlot; N],
    next: usize,
}

impl<const N: usize> Default for TextCache<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> TextCache<N> {
    pub const fn new() -> Self {
        Self { slots: [EMPTY_SLOT; N], next: 0 }
    }

    pub fn clear(&mut self) {
        self.slots = [EMPTY_SLOT; N];
        self.next = 0;
    }

    fn find(&self, key: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.used && s.key == key)
    }

    /// The cached text for `key`, resolving it through `resolve` on a miss, or on a negative entry older than
    /// `retry_ms` (0 = a negative entry never expires). `resolve` writes UTF-8 and returns its length.
    pub fn get_or<F: FnOnce(&mut [u8; TEXT_BYTES]) -> usize>(
        &mut self,
        key: u64,
        now_ms: u64,
        retry_ms: u64,
        resolve: F,
    ) -> &[u8] {
        let at = match self.find(key) {
            Some(i)
                if !self.slots[i].missing
                    || retry_ms == 0
                    || now_ms.saturating_sub(self.slots[i].at_ms) < retry_ms =>
            {
                i
            }
            found => {
                let i = found.unwrap_or_else(|| {
                    let i = self.next % N.max(1);
                    self.next = (i + 1) % N.max(1);
                    i
                });
                let mut buf = [0u8; TEXT_BYTES];
                let n = resolve(&mut buf).min(TEXT_BYTES);
                self.slots[i] =
                    TextSlot { used: true, missing: n == 0, len: n as u8, key, at_ms: now_ms, bytes: buf };
                i
            }
        };
        let s = &self.slots[at];
        &s.bytes[..usize::from(s.len)]
    }

    /// Store `text` for `key` as if a resolve had returned it (cut to `TEXT_BYTES` on a UTF-8 boundary); an empty
    /// text stores a negative entry. For self-checks that need texts without an engine.
    pub fn put(&mut self, key: u64, now_ms: u64, text: &[u8]) {
        let i = self.find(key).unwrap_or_else(|| {
            let i = self.next % N.max(1);
            self.next = (i + 1) % N.max(1);
            i
        });
        let n = utf8_cut(text, TEXT_BYTES);
        let mut bytes = [0u8; TEXT_BYTES];
        bytes[..n].copy_from_slice(&text[..n]);
        self.slots[i] = TextSlot { used: true, missing: n == 0, len: n as u8, key, at_ms: now_ms, bytes };
    }
}

/// Appends texts to a caller's string buffer and hands back their spans; counts what did not fit.
pub struct StrSink<'a> {
    buf: &'a mut [u8],
    used: usize,
    need: usize,
}

impl<'a> StrSink<'a> {
    pub fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, used: 0, need: 0 }
    }

    /// Append `text`; a text that does not fit whole gets an empty span and still counts toward [`Self::need`].
    pub fn push(&mut self, text: &[u8]) -> TextSpan {
        if text.is_empty() {
            return TextSpan::default();
        }
        self.need += text.len();
        if self.used + text.len() > self.buf.len() {
            return TextSpan::default();
        }
        let off = self.used;
        self.buf[off..off + text.len()].copy_from_slice(text);
        self.used += text.len();
        TextSpan { off: off as u32, len: text.len() as u32 }
    }

    /// Bytes every pushed text needed together.
    pub fn need(&self) -> usize {
        self.need
    }
}

/// Hides one stock panel while a CX panel stands in for it, and shows it again only if this is what hid it.
///
/// Engine facts (8193.37-17): `CGuiPanel::Hide` sets [`PANEL_HIDDEN`] in the panel's state and `UnHide` clears
/// it; the bit survives Deactivate / Activate, and `CGuiInGame::Initialize` builds new panels, so a changed
/// pointer means the old panel is gone and must not be touched.
#[derive(Copy, Clone, Debug, Default)]
pub struct StockHide {
    panel: isize,
    we_hid: bool,
}

impl StockHide {
    pub const fn new() -> Self {
        Self { panel: 0, we_hid: false }
    }

    /// Whether this hid the current panel.
    pub fn hiding(&self) -> bool {
        self.we_hid
    }

    /// Drop the tracked panel without touching it (the GUI is gone or being rebuilt).
    pub fn forget(&mut self) {
        *self = Self::new();
    }

    /// Bring `panel` (0 = none) to `want_hidden`: hide it when it shows, hide it again if something showed it,
    /// and show it again only when this hid it.
    pub fn apply(&mut self, panel: isize, want_hidden: bool) {
        if panel != self.panel {
            self.panel = panel;
            self.we_hid = false;
        }
        if panel == 0 || fns::gui_panel_hide().is_none() || fns::gui_panel_un_hide().is_none() {
            return;
        }
        let p = CGuiPanel::new(panel);
        // SAFETY: `panel` is the live stock panel the in-game GUI holds this frame.
        let hidden = unsafe { p.state() } & PANEL_HIDDEN != 0;
        if want_hidden {
            if !hidden {
                unsafe { p.gui_panel_hide() };
                self.we_hid = true;
            }
        } else if self.we_hid {
            if hidden {
                unsafe { p.gui_panel_un_hide() };
            }
            self.we_hid = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_text_is_what_get_or_returns_and_replaces_a_negative_entry() {
        let mut c: TextCache<4> = TextCache::new();
        assert_eq!(c.get_or(7, 0, 0, |_| 0), b"");
        c.put(7, 5, b"Attack");
        assert_eq!(c.get_or(7, 6, 0, |_| panic!("cached text is not resolved again")), b"Attack");
        c.put(7, 6, "é".repeat(40).as_bytes());
        assert_eq!(c.get_or(7, 7, 0, |_| 0).len(), 64, "cut to TEXT_BYTES on a character boundary");
    }

    #[test]
    fn labels_read_as_words() {
        let mut out = [0u8; 32];
        let n = prettify_label(b"MoveToPoint", &mut out);
        assert_eq!(&out[..n], b"Move To Point");
        let n = prettify_label(b"AC_INCREASE", &mut out);
        assert_eq!(&out[..n], b"Ac Increase");
        let n = prettify_label(b"ABILITY_DECREASE_STR", &mut out);
        assert_eq!(&out[..n], b"Ability Decrease Str");
        let n = prettify_label(b"Lock", &mut out);
        assert_eq!(&out[..n], b"Lock");
    }

    #[test]
    fn codepage_bytes_become_utf8_and_cut_on_a_boundary() {
        let mut out = [0u8; 8];
        let n = engine_to_utf8(b"abc", &mut out);
        assert_eq!(&out[..n], b"abc");
        // 0xE9 alone is not UTF-8: it reads as Latin-1 when the engine helper is unresolved.
        let n = engine_to_utf8(&[b'c', b'a', b'f', 0xE9], &mut out);
        assert_eq!(&out[..n], "café".as_bytes());
        let mut tiny = [0u8; 4];
        let n = engine_to_utf8(&[b'c', b'a', b'f', 0xE9], &mut tiny);
        assert_eq!(&tiny[..n], b"caf");
        assert_eq!(utf8_cut("aé".as_bytes(), 2), 1);
    }

    #[test]
    fn cache_resolves_once_and_retries_misses_after_the_window() {
        let mut c: TextCache<2> = TextCache::new();
        let mut calls = 0;
        let t = c.get_or(1, 0, 1000, |b| {
            calls += 1;
            b[..2].copy_from_slice(b"hi");
            2
        });
        assert_eq!(t, b"hi");
        let t = c.get_or(1, 5, 1000, |_| unreachable!());
        assert_eq!(t, b"hi");
        assert_eq!(calls, 1);
        assert!(c.get_or(2, 0, 1000, |_| 0).is_empty());
        assert!(c.get_or(2, 500, 1000, |_| unreachable!()).is_empty());
        assert_eq!(
            c.get_or(2, 1500, 1000, |b| {
                b[0] = b'x';
                1
            }),
            b"x"
        );
        assert_eq!(
            c.get_or(3, 0, 0, |b| {
                b[0] = b'y';
                1
            }),
            b"y"
        );
    }

    #[test]
    fn sink_spans_what_fits_and_counts_the_rest() {
        let mut buf = [0u8; 5];
        let mut s = StrSink::new(&mut buf);
        assert_eq!(s.push(b"abc"), TextSpan { off: 0, len: 3 });
        assert_eq!(s.push(b"defg"), TextSpan::default());
        assert_eq!(s.push(b"de"), TextSpan { off: 3, len: 2 });
        assert_eq!(s.need(), 9);
    }
}
