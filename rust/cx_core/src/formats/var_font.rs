//! Verus-verified SFNT directory parser, `gvar` packed point/delta decoders,
//! `glyf` simple/composite outline decoders, and SFNT checksum/header helpers
//! (`managed/Ui/VarFont.cs`, `managed/Ui/FontCatalog.cs` `Sfnt`).
//!
//! Guarantees zero panics, zero OOB reads, and termination on arbitrary untrusted
//! TrueType/variable-font byte streams.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TRUETYPE: u32 = 0x0001_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_OTTO: u32 = 0x4F54_544F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TRUEMAC: u32 = 0x7472_7565;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_TTCF: u32 = 0x7474_6366;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TTC_FONTS: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_COMPONENTS: usize = 4096;
/// Largest font file read: the player's own installed fonts, whose CJK collections run to tens of MiB.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FONT_BYTES: usize = 96 * 1024 * 1024;
/// Largest font a server, hak, module or override may supply: `sfnt_validate_untrusted_font` refuses more.
pub const MAX_UNTRUSTED_FONT_BYTES: usize = 16 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SFNT_TABLES: usize = 256;
/// Deepest compound-glyph nesting accepted: `stb_truetype` recurses once per level with no limit of its own.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_COMPOSITE_DEPTH: usize = 8;
/// Most component visits one glyph may expand to, counted through every nesting level.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_EXPANDED_PARTS: u32 = 4096;
/// Most `cmap` encoding records accepted; each one is checked in full.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CMAP_RECORDS: usize = 64;
/// Most `cmap` segments, groups and glyph-id entries examined across one font's records.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CMAP_WORK: usize = 1 << 20;
/// Marks a compound glyph whose nesting level is not known yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LEVEL_OPEN: u8 = 255;

/// The steps `sfnt_stb_refusal` names, in the order it takes them; `sfnt_refusal_text` says each in words.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIZE: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_COLLECTION: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_OFFSET: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_KIND: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_TABLE_DIR: u32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HEAD: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HEAD_UNITS: u32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HEAD_BOX: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HEAD_LOCA: u32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HHEA: u32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HHEA_METRICS: u32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_MAXP: u32 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_MAXP_GLYPHS: u32 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_HMTX: u32 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CMAP: u32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CMAP_NONE: u32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CMAP_SUB: u32 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CMAP_GLYPHS: u32 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CFF_GLYF: u32 = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_CFF: u32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_LOCA: u32 = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_GLYPH_RANGE: u32 = 22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_GLYPH_SHORT: u32 = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_GLYPH_BOX: u32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_GLYPH_CONTOURS: u32 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_COMPOUND_PARTS: u32 = 26;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIMPLE_ENDS: u32 = 27;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIMPLE_INSTR: u32 = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIMPLE_FLAGS: u32 = 29;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIMPLE_LONE: u32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_SIMPLE_COORDS: u32 = 31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REFUSED_COMPOUND_NEST: u32 = 32;
/// The first and last step that is about one glyph, whose index `sfnt_stb_refusal` adds as 256 times it.
pub const REFUSED_GLYPH_FIRST: u32 = REFUSED_GLYPH_RANGE;
pub const REFUSED_GLYPH_LAST: u32 = REFUSED_SIMPLE_COORDS;

/// What `sfnt_stb_refusal` refused the font for, in words fixed here: nothing of the font is in them.
pub fn sfnt_refusal_text(code: u32) -> &'static str {
    match code % 256 {
        REFUSED_SIZE => "the file is under 12 bytes or over 96 MiB",
        REFUSED_COLLECTION => "the collection header is not version 1 or 2, or holds no font at that index",
        REFUSED_OFFSET => "the font starts outside the file",
        REFUSED_KIND => "it is neither a TrueType nor an OpenType/CFF font",
        REFUSED_TABLE_DIR => "the table directory is unreadable, empty, or lists over 256 tables",
        REFUSED_HEAD => "the head table is missing or short",
        REFUSED_HEAD_UNITS => "head gives units per em outside 16..16384",
        REFUSED_HEAD_BOX => "head's bounding box is inside out",
        REFUSED_HEAD_LOCA => "head names a loca format that is neither short nor long",
        REFUSED_HHEA => "the hhea table is missing or short",
        REFUSED_HHEA_METRICS => "hhea puts the ascent at or below the descent, or counts no horizontal metrics",
        REFUSED_MAXP => "the maxp table is missing or short",
        REFUSED_MAXP_GLYPHS => "maxp counts no glyphs, or fewer glyphs than horizontal metrics",
        REFUSED_HMTX => "the hmtx table is missing or shorter than its metrics",
        REFUSED_CMAP => "the cmap table is missing, short, or lists over 64 encodings",
        REFUSED_CMAP_NONE => "cmap has no Unicode encoding",
        REFUSED_CMAP_SUB => "the cmap subtable in use lies outside the table or is shorter than its format",
        REFUSED_CMAP_GLYPHS => "the cmap subtable in use maps to a glyph the font has not got, or is too large to check",
        REFUSED_CFF_GLYF => "an OpenType/CFF font also carries a glyf table",
        REFUSED_CFF => "the CFF table is missing, short, or not version 1 (a CFF2 variable font is not supported)",
        REFUSED_LOCA => "loca or glyf is missing, or loca is shorter than the glyph count",
        REFUSED_GLYPH_RANGE => "its loca offsets run backwards or past the glyf table",
        REFUSED_GLYPH_SHORT => "its record is shorter than a glyph header",
        REFUSED_GLYPH_BOX => "its bounding box is inside out",
        REFUSED_GLYPH_CONTOURS => "its contour count is below -1",
        REFUSED_COMPOUND_PARTS => "its component list is cut short, over 4096 long, or names a glyph the font has not got",
        REFUSED_SIMPLE_ENDS => "its contour end points do not fit the record or do not increase",
        REFUSED_SIMPLE_INSTR => "its instructions run past the record",
        REFUSED_SIMPLE_FLAGS => "its point flags run past the record or repeat past its points",
        REFUSED_SIMPLE_LONE => "its last contour is a single off-curve point",
        REFUSED_SIMPLE_COORDS => "its coordinates run past the record",
        REFUSED_COMPOUND_NEST => "compound glyphs loop, nest over 8 deep, expand past 4096 parts, or build on a blank single-point glyph",
        _ => "",
    }
}

/// The glyph a `sfnt_stb_refusal` code is about, or -1 for a step that is about the whole font.
pub fn sfnt_refusal_glyph(code: u32) -> i32 {
    let step = code % 256;
    if step >= REFUSED_GLYPH_FIRST && step <= REFUSED_GLYPH_LAST { (code / 256) as i32 } else { -1 }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_HEAD: u32 = 0x6865_6164;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_HHEA: u32 = 0x6868_6561;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_MAXP: u32 = 0x6D61_7870;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_HMTX: u32 = 0x686D_7478;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_CMAP: u32 = 0x636D_6170;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_LOCA: u32 = 0x6C6F_6361;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_GLYF: u32 = 0x676C_7966;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_CFF: u32 = 0x4346_4620;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARG_WORDS: u16 = 0x0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARGS_XY: u16 = 0x0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCALE: u16 = 0x0008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MORE: u16 = 0x0020;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XY_SCALE: u16 = 0x0040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TWO_BY_TWO: u16 = 0x0080;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SfntTableRec {
    pub tag: u32,
    pub off: i32,
    pub len: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CompositePart {
    pub flags: i32,
    pub glyph: i32,
    pub a1: i32,
    pub a2: i32,
    pub transform_off: i32,
    pub transform_len: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SfntHeaderParams {
    pub num_tables: u16,
    pub search_range: u16,
    pub entry_selector: u16,
    pub range_shift: u16,
}

pub struct SimpleGlyphOut {
    pub ends: Vec<i32>,
    pub xs: Vec<i32>,
    pub ys: Vec<i32>,
    pub on_curve: Vec<u8>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSfntTableRec(SfntTableRec);

    #[verifier::external_type_specification]
    pub struct ExCompositePart(CompositePart);

    #[verifier::external_type_specification]
    pub struct ExSfntHeaderParams(SfntHeaderParams);

    #[verifier::external_type_specification]
    pub struct ExSimpleGlyphOut(SimpleGlyphOut);
}

#[cfg(verus_keep_ghost)]
verus! {
    /// The big-endian 16-bit value at `off`.
    pub open spec fn spec_u16(b: Seq<u8>, off: int) -> u16 {
        ((b[off] as u16) << 8) | (b[off + 1] as u16)
    }

    /// The big-endian 32-bit value at `off`.
    pub open spec fn spec_u32(b: Seq<u8>, off: int) -> u32 {
        ((b[off] as u32) << 24) | ((b[off + 1] as u32) << 16) | ((b[off + 2] as u32) << 8) | (b[off + 3] as u32)
    }

    /// Where font `index` of the file starts: a collection's listed offset, else 0.
    pub open spec fn spec_font_at(b: Seq<u8>, index: int) -> int {
        if spec_u32(b, 0) == TAG_TTCF { spec_u32(b, 12 + index * 4) as int } else { 0 }
    }

    /// Table record `k` of the font at `at`: its tag, offset and length.
    pub open spec fn spec_dir_tag(b: Seq<u8>, at: int, k: int) -> u32 {
        spec_u32(b, at + 12 + k * 16)
    }

    pub open spec fn spec_dir_off(b: Seq<u8>, at: int, k: int) -> int {
        spec_u32(b, at + 12 + k * 16 + 8) as int
    }

    pub open spec fn spec_dir_len(b: Seq<u8>, at: int, k: int) -> int {
        spec_u32(b, at + 12 + k * 16 + 12) as int
    }

    /// The first table record at or after `k` tagged `tag`, of `n` records; `n` when there is none. This is
    /// the record stb_truetype's own lookup takes.
    pub open spec fn spec_dir_find(b: Seq<u8>, at: int, n: int, tag: u32, k: int) -> int
        decreases n - k,
    {
        if k >= n { n } else if spec_dir_tag(b, at, k) == tag { k } else { spec_dir_find(b, at, n, tag, k + 1) }
    }

    /// Where the table tagged `tag` of the font at `at` starts.
    pub open spec fn spec_table_off(b: Seq<u8>, at: int, tag: u32) -> int {
        spec_dir_off(b, at, spec_dir_find(b, at, spec_u16(b, at + 4) as int, tag, 0))
    }

    /// The same first-match lookup over a parsed directory.
    pub open spec fn spec_tables_find(tables: Seq<SfntTableRec>, tag: u32, k: int) -> int
        decreases tables.len() - k,
    {
        if k >= tables.len() { tables.len() as int } else if tables[k].tag == tag { k } else { spec_tables_find(tables, tag, k + 1) }
    }

    /// A parsed directory whose tags are the file's finds the same record the byte-level lookup does.
    pub proof fn lemma_tables_find_dir(tables: Seq<SfntTableRec>, b: Seq<u8>, at: int, tag: u32, k: int)
        requires
            0 <= k <= tables.len(),
            forall|j: int| 0 <= j < tables.len() ==> (#[trigger] tables[j]).tag == spec_dir_tag(b, at, j),
        ensures
            spec_tables_find(tables, tag, k) == spec_dir_find(b, at, tables.len() as int, tag, k),
            k <= spec_tables_find(tables, tag, k) <= tables.len(),
        decreases tables.len() - k,
    {
        if k < tables.len() && tables[k].tag != tag {
            lemma_tables_find_dir(tables, b, at, tag, k + 1);
        }
    }

    /// `cmap` format 0: the glyph for code point `c` is one the font has.
    pub open spec fn spec_cmap0_glyph_ok(b: Seq<u8>, sub_at: int, c: int, num_glyphs: int) -> bool {
        (b[sub_at + 6 + c] as int) < num_glyphs
    }

    /// `cmap` format 0: every code point stb_truetype answers (those below `length - 6`) maps to a glyph the font has.
    pub open spec fn spec_cmap0_ok(b: Seq<u8>, sub_at: int, num_glyphs: int) -> bool {
        forall|c: int| 0 <= c < (spec_u16(b, sub_at + 2) as int) - 6
            ==> #[trigger] spec_cmap0_glyph_ok(b, sub_at, c, num_glyphs)
    }

    /// `cmap` format 6: entry `k` is a glyph the font has.
    pub open spec fn spec_cmap6_glyph_ok(b: Seq<u8>, sub_at: int, k: int, num_glyphs: int) -> bool {
        (spec_u16(b, sub_at + 10 + k * 2) as int) < num_glyphs
    }

    /// `cmap` format 6: every entry is a glyph the font has.
    pub open spec fn spec_cmap6_ok(b: Seq<u8>, sub_at: int, num_glyphs: int) -> bool {
        forall|k: int| 0 <= k < (spec_u16(b, sub_at + 8) as int)
            ==> #[trigger] spec_cmap6_glyph_ok(b, sub_at, k, num_glyphs)
    }

    /// `cmap` format 12/13: group `k`, when it can match, maps onto glyphs the font has.
    pub open spec fn spec_cmap12_group_ok(b: Seq<u8>, sub_at: int, k: int, num_glyphs: int, many_to_one: bool) -> bool {
        let rec = sub_at + 16 + k * 12;
        let first = spec_u32(b, rec) as int;
        let last = spec_u32(b, rec + 4) as int;
        let glyph = spec_u32(b, rec + 8) as int;
        first <= last ==> (if many_to_one { glyph } else { glyph + (last - first) }) < num_glyphs
    }

    /// `cmap` format 12/13: every group maps onto glyphs the font has.
    pub open spec fn spec_cmap12_ok(b: Seq<u8>, sub_at: int, num_glyphs: int, many_to_one: bool) -> bool {
        forall|k: int| 0 <= k < (spec_u32(b, sub_at + 12) as int)
            ==> #[trigger] spec_cmap12_group_ok(b, sub_at, k, num_glyphs, many_to_one)
    }

    /// `cmap` format 4: the glyph-id read `k` entries past `base` is inside the file and is a glyph the font has.
    pub open spec fn spec_cmap4_glyph_ok(b: Seq<u8>, base: int, k: int, num_glyphs: int) -> bool {
        base + k * 2 + 2 <= b.len() && (spec_u16(b, base + k * 2) as int) < num_glyphs
    }

    /// `cmap` format 4: segment `i`, when it can match, yields only glyphs the font has, and every glyph-id
    /// read stb_truetype makes for it is inside the file.
    pub open spec fn spec_cmap4_segment_ok(b: Seq<u8>, sub_at: int, seg_x2: int, i: int, num_glyphs: int) -> bool {
        let end = spec_u16(b, sub_at + 14 + i * 2) as int;
        let start = spec_u16(b, sub_at + 16 + seg_x2 + i * 2) as int;
        let delta = spec_u16(b, sub_at + 16 + seg_x2 * 2 + i * 2) as int;
        let range_offset = spec_u16(b, sub_at + 16 + seg_x2 * 3 + i * 2) as int;
        start <= end ==> (if range_offset == 0 {
            (start + delta) % 65536 + (end - start) < num_glyphs
        } else {
            forall|k: int| 0 <= k <= end - start
                ==> #[trigger] spec_cmap4_glyph_ok(b, sub_at + 16 + seg_x2 * 3 + i * 2 + range_offset, k, num_glyphs)
        })
    }

    /// Maximum byte advance `stb_truetype`'s format 4 binary search can add over `steps` halvings of `sr`.
    pub open spec fn spec_cmap4_search_adv(sr: int, steps: nat) -> int
        decreases steps,
    {
        if steps == 0 || sr <= 1 {
            0
        } else {
            let next_sr = sr / 2;
            next_sr * 2 + spec_cmap4_search_adv(next_sr, (steps - 1) as nat)
        }
    }

    /// `cmap` format 4: the search fields keep stb_truetype's binary search on the segment arrays (it ends at
    /// most `(rangeShift + search_adv) / 2` segments in), and every segment is `spec_cmap4_segment_ok`.
    pub open spec fn spec_cmap4_ok(b: Seq<u8>, sub_at: int, num_glyphs: int) -> bool {
        let seg_x2 = spec_u16(b, sub_at + 6) as int;
        let sr0 = (spec_u16(b, sub_at + 8) as int) / 2;
        let entry_sel = spec_u16(b, sub_at + 10) as int;
        let range_shift = (spec_u16(b, sub_at + 12) as int) / 2 * 2;
        seg_x2 >= 2 && seg_x2 % 2 == 0
            && entry_sel <= 32
            && range_shift + spec_cmap4_search_adv(sr0, entry_sel as nat) + 2 <= seg_x2
            && forall|i: int| 0 <= i < seg_x2 / 2
                ==> #[trigger] spec_cmap4_segment_ok(b, sub_at, seg_x2, i, num_glyphs)
    }

    /// Where the compound-glyph component after the one at `p` starts.
    pub open spec fn spec_part_next(b: Seq<u8>, p: int) -> int {
        let flags = spec_u16(b, p);
        p + 4 + (if (flags & ARG_WORDS) != 0 { 4int } else { 2int })
            + (if (flags & SCALE) != 0 { 2int } else if (flags & XY_SCALE) != 0 { 4int } else if (flags & TWO_BY_TWO) != 0 { 8int } else { 0int })
    }

    /// The component list from `p` ends within `fuel` components, stays inside `[p, end)`, and names only
    /// glyphs below `num_glyphs`.
    pub open spec fn spec_parts_ok(b: Seq<u8>, p: int, end: int, num_glyphs: int, fuel: nat) -> bool
        decreases fuel,
    {
        fuel > 0 && p + 4 <= end
            && (spec_u16(b, p + 2) as int) < num_glyphs
            && spec_part_next(b, p) <= end
            && ((spec_u16(b, p) & MORE) == 0 || spec_parts_ok(b, spec_part_next(b, p), end, num_glyphs, (fuel - 1) as nat))
    }

    /// As `spec_parts_ok`, and every named glyph has a known nesting level in `levels` strictly below `bound`.
    pub open spec fn spec_parts_ranked(b: Seq<u8>, p: int, end: int, levels: Seq<u8>, bound: int, fuel: nat) -> bool
        decreases fuel,
    {
        fuel > 0 && p + 4 <= end
            && (spec_u16(b, p + 2) as int) < levels.len()
            && levels[spec_u16(b, p + 2) as int] != LEVEL_OPEN
            && (levels[spec_u16(b, p + 2) as int] as int) < bound
            && spec_part_next(b, p) <= end
            && ((spec_u16(b, p) & MORE) == 0 || spec_parts_ranked(b, spec_part_next(b, p), end, levels, bound, (fuel - 1) as nat))
    }

    /// Compound glyph `g` has a level from 1 to `MAX_COMPOSITE_DEPTH`, and every glyph it lists has a lower one.
    pub open spec fn spec_composite_ranked(b: Seq<u8>, starts: Seq<usize>, ends: Seq<usize>, lv: Seq<u8>, g: int) -> bool {
        1 <= lv[g] && (lv[g] as int) <= MAX_COMPOSITE_DEPTH
            && spec_parts_ranked(b, starts[g] as int, ends[g] as int, lv, lv[g] as int, MAX_COMPONENTS as nat)
    }

    /// `lv` ranks every compound glyph (those `LEVEL_OPEN` in `levels`): each sits strictly above every glyph
    /// it lists and no higher than `MAX_COMPOSITE_DEPTH`. Such a ranking exists only when no glyph reaches
    /// itself and no chain of compound glyphs is longer than `MAX_COMPOSITE_DEPTH`.
    pub open spec fn spec_levels_rank(b: Seq<u8>, starts: Seq<usize>, ends: Seq<usize>, levels: Seq<u8>, lv: Seq<u8>) -> bool {
        lv.len() == levels.len()
            && forall|g: int| 0 <= g < levels.len() && levels[g] == LEVEL_OPEN
                ==> #[trigger] spec_composite_ranked(b, starts, ends, lv, g)
    }

    /// The glyph count `maxp` gives for the font at `at`.
    pub open spec fn spec_num_glyphs(b: Seq<u8>, at: int) -> int {
        spec_u16(b, spec_table_off(b, at, TAG_MAXP) + 4) as int
    }

    /// `cmap` encoding record `ci` of the font at `at` points at a subtable that, in each format stb_truetype
    /// reads, yields only glyphs the font has.
    pub open spec fn spec_cmap_record_ok(b: Seq<u8>, at: int, ci: int) -> bool {
        let cmap = spec_table_off(b, at, TAG_CMAP);
        let num_glyphs = spec_num_glyphs(b, at);
        let sub_at = cmap + spec_u32(b, cmap + 4 + ci * 8 + 4) as int;
        let fmt = spec_u16(b, sub_at);
        (fmt == 0 ==> spec_cmap0_ok(b, sub_at, num_glyphs))
            && (fmt == 4 ==> spec_cmap4_ok(b, sub_at, num_glyphs))
            && (fmt == 6 ==> spec_cmap6_ok(b, sub_at, num_glyphs))
            && (fmt == 12 || fmt == 13 ==> spec_cmap12_ok(b, sub_at, num_glyphs, fmt == 13))
    }

    /// `cmap` encoding record `ci` is one stb_truetype picks: Unicode platform, or Windows with a Unicode encoding.
    pub open spec fn spec_cmap_record_usable(b: Seq<u8>, at: int, ci: int) -> bool {
        let rec = spec_table_off(b, at, TAG_CMAP) + 4 + ci * 8;
        spec_u16(b, rec) == 0 || (spec_u16(b, rec) == 3 && (spec_u16(b, rec + 2) == 1 || spec_u16(b, rec + 2) == 10))
    }

    /// The last `cmap` encoding record below `n` that `stb_truetype` picks, or `-1` when none matches.
    pub open spec fn spec_cmap_selected_below(b: Seq<u8>, at: int, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            -1
        } else if spec_cmap_record_usable(b, at, n - 1) {
            n - 1
        } else {
            spec_cmap_selected_below(b, at, n - 1)
        }
    }

    /// The `cmap` encoding record `stb_truetype` picks for the font at `at`, or `-1` when there is none.
    pub open spec fn spec_cmap_selected(b: Seq<u8>, at: int) -> int {
        spec_cmap_selected_below(b, at, spec_u16(b, spec_table_off(b, at, TAG_CMAP) + 2) as int)
    }

    /// Where glyph `g` starts inside `glyf`, as `loca` gives it in the format `head` names.
    pub open spec fn spec_glyph_off(b: Seq<u8>, at: int, g: int) -> int {
        let loca = spec_table_off(b, at, TAG_LOCA);
        if spec_u16(b, spec_table_off(b, at, TAG_HEAD) + 50) == 1 {
            spec_u32(b, loca + g * 4) as int
        } else {
            (spec_u16(b, loca + g * 2) as int) * 2
        }
    }

    /// Glyph `g` has outline bytes and a contour count of -1: a compound glyph.
    pub open spec fn spec_glyph_compound(b: Seq<u8>, at: int, g: int) -> bool {
        spec_glyph_off(b, at, g) < spec_glyph_off(b, at, g + 1)
            && spec_u16(b, spec_table_off(b, at, TAG_GLYF) + spec_glyph_off(b, at, g)) == 0xFFFF
    }

    /// Compound glyph `g` has a level from 1 to `MAX_COMPOSITE_DEPTH` in `lv`, its component list ends
    /// within `MAX_COMPONENTS` entries inside the glyph, and every glyph it lists has a lower level.
    pub open spec fn spec_glyph_ranked(b: Seq<u8>, at: int, lv: Seq<u8>, g: int) -> bool {
        let glyf = spec_table_off(b, at, TAG_GLYF);
        1 <= lv[g] && (lv[g] as int) <= MAX_COMPOSITE_DEPTH
            && spec_parts_ranked(b, glyf + spec_glyph_off(b, at, g) + 10, glyf + spec_glyph_off(b, at, g + 1),
                lv, lv[g] as int, MAX_COMPONENTS as nat)
    }

    /// `lv` ranks every compound glyph of the font at `at`.
    pub open spec fn spec_levels_fit(b: Seq<u8>, at: int, lv: Seq<u8>) -> bool {
        lv.len() == spec_num_glyphs(b, at)
            && forall|g: int| 0 <= g < spec_num_glyphs(b, at) && #[trigger] spec_glyph_compound(b, at, g)
                ==> spec_glyph_ranked(b, at, lv, g)
    }

    /// What `sfnt_validate_for_stb` accepting font `index` of `b` means:
    /// - a collection has a version stb_truetype takes and holds font `index`, so stb's own offset lookup
    ///   answers `spec_font_at`;
    /// - the tables stb_truetype's font setup needs are not recorded at offset 0, which it reads as absent,
    ///   and `cmap` holds a record it picks, so its setup succeeds;
    /// - every glyph id stb_truetype can read out of `cmap` is below the glyph count, and its format 4
    ///   search and glyph-id reads stay inside the file;
    /// - with TrueType outlines, the compound glyphs can be ranked: no glyph reaches itself, and no chain of
    ///   compound glyphs is deeper than `MAX_COMPOSITE_DEPTH`, which bounds stb_truetype's recursion.
    pub open spec fn spec_font_ok(b: Seq<u8>, index: int) -> bool {
        let at = spec_font_at(b, index);
        let sel = spec_cmap_selected(b, at);
        (spec_u32(b, 0) == TAG_TTCF ==> (
            (spec_u32(b, 4) == 0x0001_0000u32 || spec_u32(b, 4) == 0x0002_0000u32)
            && 0 <= index < (spec_u32(b, 8) as int)
            && (spec_u32(b, 8) as int) <= i32::MAX
        ))
            && spec_table_off(b, at, TAG_HEAD) >= 12
            && spec_table_off(b, at, TAG_HHEA) >= 12
            && spec_table_off(b, at, TAG_HMTX) >= 12
            && spec_table_off(b, at, TAG_MAXP) >= 12
            && spec_table_off(b, at, TAG_CMAP) >= 12
            && 0 <= sel
            && sel < (spec_u16(b, spec_table_off(b, at, TAG_CMAP) + 2) as int)
            && spec_cmap_record_ok(b, at, sel)
            && (spec_u32(b, at) != TAG_OTTO ==> (
                spec_table_off(b, at, TAG_LOCA) >= 12
                && spec_table_off(b, at, TAG_GLYF) >= 12
                && exists|lv: Seq<u8>| #[trigger] spec_levels_fit(b, at, lv)
            ))
            && (spec_u32(b, at) == TAG_OTTO ==> (
                spec_table_off(b, at, TAG_CFF) >= 12
                && spec_dir_find(b, at, spec_u16(b, at + 4) as int, TAG_GLYF, 0) == spec_u16(b, at + 4) as int
            ))
    }

    /// A ranking stays one when more glyphs get a level and none already ranked changes.
    pub proof fn lemma_parts_ranked_extend(b: Seq<u8>, p: int, end: int, l1: Seq<u8>, l2: Seq<u8>, bound: int, fuel: nat)
        requires
            l1.len() == l2.len(),
            forall|k: int| 0 <= k < l1.len() && l1[k] != LEVEL_OPEN ==> l2[k] == l1[k],
            spec_parts_ranked(b, p, end, l1, bound, fuel),
        ensures
            spec_parts_ranked(b, p, end, l2, bound, fuel),
        decreases fuel,
    {
        if fuel > 0 && (spec_u16(b, p) & MORE) != 0 {
            lemma_parts_ranked_extend(b, spec_part_next(b, p), end, l1, l2, bound, (fuel - 1) as nat);
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        r == spec_u16(b@, off as int),
))]
fn read_u16_be(b: &[u8], off: usize) -> u16 {
    ((b[off] as u16) << 8) | (b[off + 1] as u16)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        r == spec_u16(b@, off as int) as i16,
))]
fn read_i16_be(b: &[u8], off: usize) -> i16 {
    read_u16_be(b, off) as i16
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        r == spec_u32(b@, off as int),
))]
fn read_u32_be(b: &[u8], off: usize) -> u32 {
    ((b[off] as u32) << 24)
        | ((b[off + 1] as u32) << 16)
        | ((b[off + 2] as u32) << 8)
        | (b[off + 3] as u32)
}

/// Number of fonts in an sfnt or TTC file (`0..=256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= MAX_TTC_FONTS as i32,
))]
pub fn sfnt_count(b: &[u8]) -> i32 {
    if b.len() < 12 {
        return 0;
    }
    let tag = read_u32_be(b, 0);
    if tag == TAG_TTCF {
        let n = read_u32_be(b, 8);
        if n > MAX_TTC_FONTS as u32 {
            MAX_TTC_FONTS as i32
        } else {
            n as i32
        }
    } else if tag == TAG_TRUETYPE || tag == TAG_OTTO || tag == TAG_TRUEMAC {
        1
    } else {
        0
    }
}

/// Byte offset of font `index`'s offset table inside `b`, validated so `at + 12 <= b.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() + 12 <= b.len(),
        r.is_some() ==> index >= 0 && r.unwrap() as int == spec_font_at(b@, index as int),
))]
pub fn sfnt_font_offset(b: &[u8], index: i32) -> Option<usize> {
    if b.len() < 12 || index < 0 {
        return None;
    }
    let tag = read_u32_be(b, 0);
    let at: usize = if tag == TAG_TTCF {
        let idx = index as usize;
        if idx > (b.len() - 12) / 4 {
            return None;
        }
        let rec_off = 12 + idx * 4;
        if 4 > b.len() - rec_off {
            return None;
        }
        read_u32_be(b, rec_off) as usize
    } else if index == 0 {
        0
    } else {
        return None;
    };
    if at > b.len() - 12 {
        return None;
    }
    Some(at)
}

/// Parse font `index`'s table directory, verifying every entry's `[off..off+len)` lies inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        b.len() <= i32::MAX as usize,
    ensures
        out.is_some() ==> (
            forall|k: int| 0 <= k < out.unwrap().len() as int ==> (
                0 <= out.unwrap()[k].off
                && 0 <= out.unwrap()[k].len
                && (out.unwrap()[k].off as usize) + (out.unwrap()[k].len as usize) <= b.len()
            )
        ),
        out.is_some() ==> index >= 0
            && spec_font_at(b@, index as int) + 12 <= b.len()
            && out.unwrap().len() == spec_u16(b@, spec_font_at(b@, index as int) + 4) as int
            && (forall|k: int| 0 <= k < out.unwrap().len() ==> (
                (#[trigger] out.unwrap()[k]).tag == spec_dir_tag(b@, spec_font_at(b@, index as int), k)
                && out.unwrap()[k].off as int == spec_dir_off(b@, spec_font_at(b@, index as int), k)
                && out.unwrap()[k].len as int == spec_dir_len(b@, spec_font_at(b@, index as int), k)
            )),
))]
pub fn sfnt_table_dir(b: &[u8], index: i32) -> Option<Vec<SfntTableRec>> {
    let at = match sfnt_font_offset(b, index) {
        Some(v) => v,
        None => return None,
    };
    let n = read_u16_be(b, at + 4) as usize;
    let dir_start = at + 12;
    if n > (b.len() - dir_start) / 16 {
        return None;
    }
    let mut out: Vec<SfntTableRec> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                dir_start + n * 16 <= b.len(),
                b.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    0 <= out[k].off
                    && 0 <= out[k].len
                    && (out[k].off as usize) + (out[k].len as usize) <= b.len()
                ),
                out.len() == i,
                dir_start == at + 12,
                forall|k: int| 0 <= k < out.len() as int ==> (
                    (#[trigger] out[k]).tag == spec_dir_tag(b@, at as int, k)
                    && out[k].off as int == spec_dir_off(b@, at as int, k)
                    && out[k].len as int == spec_dir_len(b@, at as int, k)
                ),
            ]);
            verus_builtin::decreases(n - i);
        });
        let rec = dir_start + i * 16;
        let tag = read_u32_be(b, rec);
        let off = read_u32_be(b, rec + 8) as usize;
        let len = read_u32_be(b, rec + 12) as usize;
        if off > b.len() || len > b.len() - off {
            return None;
        }
        out.push(SfntTableRec {
            tag,
            off: off as i32,
            len: len as i32,
        });
        i = i + 1;
    }
    Some(out)
}

/// Decode `gvar` packed point numbers starting at `start_p` inside `b`.
/// Returns `Some((true, next_p, empty))` when count == 0 ("all points"),
/// `Some((false, next_p, pts))` on explicit point list, or `None` on truncated input.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap().1 <= b.len(),
))]
pub fn decode_gvar_points(b: &[u8], start_p: usize) -> Option<(bool, usize, Vec<i32>)> {
    if start_p >= b.len() {
        return None;
    }
    let mut p = start_p;
    let first = b[p] as usize;
    p = p + 1;
    if first == 0 {
        return Some((true, p, Vec::new()));
    }
    let count: usize = if (first & 0x80) != 0 {
        if p >= b.len() {
            return None;
        }
        let low = b[p] as usize;
        p = p + 1;
        ((first & 0x7F) << 8) | low
    } else {
        first
    };
    let mut pts: Vec<i32> = Vec::new();
    let mut v: i32 = 0;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= b.len(),
                pts.len() == i,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= b.len() {
            return None;
        }
        let control = b[p];
        p = p + 1;
        let words = (control & 0x80) != 0;
        let run_raw = ((control & 0x7F) as usize) + 1;
        let remain = count - i;
        let take = if run_raw < remain { run_raw } else { remain };
        let mut r: usize = 0;
        while r < take {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    r <= take,
                    take >= 1,
                    i + take <= count,
                    p <= b.len(),
                    pts.len() == i + r,
                ]);
                verus_builtin::decreases(take - r);
            });
            let step: i32 = if words {
                if b.len() - p < 2 {
                    return None;
                }
                let u = read_u16_be(b, p) as i32;
                p = p + 2;
                u
            } else {
                if p >= b.len() {
                    return None;
                }
                let u = b[p] as i32;
                p = p + 1;
                u
            };
            v = v.wrapping_add(step);
            pts.push(v);
            r = r + 1;
        }
        i = i + take;
    }
    Some((false, p, pts))
}

/// Decode `n` `gvar` packed deltas starting at `start_p` inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (r.unwrap().0 <= b.len() && r.unwrap().1.len() == n),
))]
pub fn decode_gvar_deltas(b: &[u8], start_p: usize, n: usize) -> Option<(usize, Vec<i32>)> {
    if start_p > b.len() {
        return None;
    }
    let mut p = start_p;
    let mut out: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                p <= b.len(),
                out.len() == i,
            ]);
            verus_builtin::decreases(n - i);
        });
        if p >= b.len() {
            return None;
        }
        let control = b[p];
        p = p + 1;
        let run_raw = ((control & 0x3F) as usize) + 1;
        let remain = n - i;
        let take = if run_raw < remain { run_raw } else { remain };
        let is_zero = (control & 0x80) != 0;
        let is_word = (control & 0x40) != 0;
        let mut r: usize = 0;
        while r < take {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    r <= take,
                    take >= 1,
                    i + take <= n,
                    p <= b.len(),
                    out.len() == i + r,
                ]);
                verus_builtin::decreases(take - r);
            });
            let d: i32 = if is_zero {
                0
            } else if is_word {
                if b.len() - p < 2 {
                    return None;
                }
                let s = read_i16_be(b, p) as i32;
                p = p + 2;
                s
            } else {
                if p >= b.len() {
                    return None;
                }
                let s = (b[p] as i8) as i32;
                p = p + 1;
                s
            };
            out.push(d);
            r = r + 1;
        }
        i = i + take;
    }
    Some((p, out))
}

/// Decode a TrueType simple glyph at `at` (starting at its 10-byte glyph header) inside `b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            r.unwrap().xs.len() == r.unwrap().ys.len()
            && r.unwrap().xs.len() == r.unwrap().on_curve.len()
        ),
))]
pub fn decode_simple_glyph(b: &[u8], at: usize, contours: i32) -> Option<SimpleGlyphOut> {
    if contours < 0 || at > b.len() || b.len() - at < 10 {
        return None;
    }
    let c_u = contours as usize;
    let ends_start = at + 10;
    if c_u > (b.len() - ends_start) / 2 {
        return None;
    }
    let mut ends: Vec<i32> = Vec::new();
    let mut ci: usize = 0;
    let mut prev_end: i32 = -1;
    while ci < c_u {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= c_u,
                ends_start + c_u * 2 <= b.len(),
                ends.len() == ci,
            ]);
            verus_builtin::decreases(c_u - ci);
        });
        let e = read_u16_be(b, ends_start + ci * 2) as i32;
        if ci > 0 && e <= prev_end {
            return None;
        }
        prev_end = e;
        ends.push(e);
        ci = ci + 1;
    }
    let count: usize = if c_u == 0 {
        0
    } else {
        let last = ends[c_u - 1];
        if last < 0 {
            return None;
        }
        (last as usize) + 1
    };

    let mut p = ends_start + c_u * 2;
    if b.len() - p < 2 {
        return None;
    }
    let instr_len = read_u16_be(b, p) as usize;
    p = p + 2;
    if instr_len > b.len() - p {
        return None;
    }
    p = p + instr_len;

    let mut flags: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= b.len(),
                flags.len() == i,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= b.len() {
            return None;
        }
        let fb = b[p];
        p = p + 1;
        flags.push(fb);
        i = i + 1;
        if (fb & 8) != 0 {
            if p >= b.len() {
                return None;
            }
            let rep = b[p] as usize;
            p = p + 1;
            let remain = count - i;
            let take = if rep < remain { rep } else { remain };
            let mut r: usize = 0;
            while r < take {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        r <= take,
                        i + take <= count,
                        flags.len() == i + r,
                    ]);
                    verus_builtin::decreases(take - r);
                });
                flags.push(fb);
                r = r + 1;
            }
            i = i + take;
        }
    }

    let mut xs: Vec<i32> = Vec::new();
    let mut vx: i32 = 0;
    let mut ix: usize = 0;
    while ix < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ix <= count,
                flags.len() == count,
                xs.len() == ix,
                p <= b.len(),
            ]);
            verus_builtin::decreases(count - ix);
        });
        let f = flags[ix];
        if (f & 2) != 0 {
            if p >= b.len() {
                return None;
            }
            let d = b[p] as i32;
            p = p + 1;
            vx = if (f & 16) != 0 { vx.wrapping_add(d) } else { vx.wrapping_sub(d) };
        } else if (f & 16) == 0 {
            if b.len() - p < 2 {
                return None;
            }
            let d = read_i16_be(b, p) as i32;
            p = p + 2;
            vx = vx.wrapping_add(d);
        }
        xs.push(vx);
        ix = ix + 1;
    }

    let mut ys: Vec<i32> = Vec::new();
    let mut vy: i32 = 0;
    let mut iy: usize = 0;
    while iy < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iy <= count,
                flags.len() == count,
                ys.len() == iy,
                p <= b.len(),
            ]);
            verus_builtin::decreases(count - iy);
        });
        let f = flags[iy];
        if (f & 4) != 0 {
            if p >= b.len() {
                return None;
            }
            let d = b[p] as i32;
            p = p + 1;
            vy = if (f & 32) != 0 { vy.wrapping_add(d) } else { vy.wrapping_sub(d) };
        } else if (f & 32) == 0 {
            if b.len() - p < 2 {
                return None;
            }
            let d = read_i16_be(b, p) as i32;
            p = p + 2;
            vy = vy.wrapping_add(d);
        }
        ys.push(vy);
        iy = iy + 1;
    }

    let mut on_curve: Vec<u8> = Vec::new();
    let mut io: usize = 0;
    while io < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                io <= count,
                flags.len() == count,
                on_curve.len() == io,
            ]);
            verus_builtin::decreases(count - io);
        });
        on_curve.push(flags[io] & 1);
        io = io + 1;
    }

    Some(SimpleGlyphOut { ends, xs, ys, on_curve })
}

/// Decode a TrueType composite glyph's component records starting at `start_p` (`at + 10`).
/// Capped at `MAX_COMPONENTS` to guarantee termination even on cyclic/corrupt `MORE` flags.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        b.len() <= i32::MAX as usize,
    ensures
        r.is_some() ==> (
            forall|k: int| 0 <= k < r.unwrap().len() as int ==> (
                0 <= r.unwrap()[k].transform_off
                && 0 <= r.unwrap()[k].transform_len
                && (r.unwrap()[k].transform_off as usize) + (r.unwrap()[k].transform_len as usize) <= b.len()
            )
        ),
))]
pub fn decode_composite_glyph(b: &[u8], start_p: usize) -> Option<Vec<CompositePart>> {
    if start_p > b.len() {
        return None;
    }
    let mut p = start_p;
    let mut parts: Vec<CompositePart> = Vec::new();
    let mut iter: usize = 0;
    while iter < MAX_COMPONENTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_COMPONENTS,
                p <= b.len(),
                b.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < parts.len() as int ==> (
                    0 <= parts[k].transform_off
                    && 0 <= parts[k].transform_len
                    && (parts[k].transform_off as usize) + (parts[k].transform_len as usize) <= b.len()
                ),
            ]);
            verus_builtin::decreases(MAX_COMPONENTS - iter);
        });
        if b.len() - p < 4 {
            return None;
        }
        let flags = read_u16_be(b, p);
        let glyph = read_u16_be(b, p + 2) as i32;
        p = p + 4;

        let signed = (flags & ARGS_XY) != 0;
        let a1: i32;
        let a2: i32;
        if (flags & ARG_WORDS) != 0 {
            if b.len() - p < 4 {
                return None;
            }
            if signed {
                a1 = read_i16_be(b, p) as i32;
                a2 = read_i16_be(b, p + 2) as i32;
            } else {
                a1 = read_u16_be(b, p) as i32;
                a2 = read_u16_be(b, p + 2) as i32;
            }
            p = p + 4;
        } else {
            if b.len() - p < 2 {
                return None;
            }
            if signed {
                a1 = (b[p] as i8) as i32;
                a2 = (b[p + 1] as i8) as i32;
            } else {
                a1 = b[p] as i32;
                a2 = b[p + 1] as i32;
            }
            p = p + 2;
        }

        let tlen: usize = if (flags & SCALE) != 0 {
            2
        } else if (flags & XY_SCALE) != 0 {
            4
        } else if (flags & TWO_BY_TWO) != 0 {
            8
        } else {
            0
        };
        if tlen > b.len() - p {
            return None;
        }
        let toff = p;
        p = p + tlen;
        parts.push(CompositePart {
            flags: flags as i32,
            glyph,
            a1,
            a2,
            transform_off: toff as i32,
            transform_len: tlen as i32,
        });
        iter = iter + 1;
        if (flags & MORE) == 0 {
            return Some(parts);
        }
    }
    None
}

/// TrueType big-endian 4-byte-padded table checksum (`VarFont.Pack`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn sfnt_table_checksum(table: &[u8]) -> u32 {
    let mut sum: u32 = 0;
    let mut i: usize = 0;
    while i < table.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= table.len(),
            ]);
            verus_builtin::decreases(table.len() - i);
        });
        let rem = table.len() - i;
        let b0 = table[i] as u32;
        let b1 = if rem > 1 { table[i + 1] as u32 } else { 0 };
        let b2 = if rem > 2 { table[i + 2] as u32 } else { 0 };
        let b3 = if rem > 3 { table[i + 3] as u32 } else { 0 };
        let word = (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
        sum = sum.wrapping_add(word);
        if rem <= 4 {
            break;
        }
        i = i + 4;
    }
    sum
}

/// Compute TrueType sfnt directory search parameters for `num_tables` (capped to valid u16 range).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= num_tables && num_tables <= 4095,
    ensures
        r.num_tables == num_tables,
        r.search_range <= num_tables * 16,
        r.range_shift == num_tables * 16 - r.search_range,
))]
pub fn sfnt_header_params(num_tables: u16) -> SfntHeaderParams {
    let mut entry: u16 = 1;
    let mut log: u16 = 0;
    while entry <= num_tables / 2 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= entry && entry <= num_tables,
                num_tables <= 4095,
                log < entry,
            ]);
            verus_builtin::decreases(num_tables - entry);
        });
        entry = entry * 2;
        log = log + 1;
    }
    let search_range = entry * 16;
    let range_shift = num_tables * 16 - search_range;
    SfntHeaderParams {
        num_tables,
        search_range,
        entry_selector: log,
        range_shift,
    }
}

#[allow(unused_variables)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|k: int| 0 <= k < tables.len() as int ==> (
            0 <= tables[k].off
            && 0 <= tables[k].len
            && (tables[k].off as usize) + (tables[k].len as usize) <= b_len
        ),
    ensures
        r.is_some() ==> (r.unwrap().0 + r.unwrap().1 <= b_len),
        r.is_some() ==> spec_tables_find(tables@, tag, 0) < tables.len()
            && r.unwrap().0 as int == tables[spec_tables_find(tables@, tag, 0)].off as int
            && r.unwrap().1 as int == tables[spec_tables_find(tables@, tag, 0)].len as int,
        r.is_none() ==> spec_tables_find(tables@, tag, 0) == tables.len(),
))]
fn find_sfnt_table(tables: &[SfntTableRec], tag: u32, b_len: usize) -> Option<(usize, usize)> {
    let mut i: usize = 0;
    while i < tables.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= tables.len(),
                forall|k: int| 0 <= k < tables.len() as int ==> (
                    0 <= tables[k].off
                    && 0 <= tables[k].len
                    && (tables[k].off as usize) + (tables[k].len as usize) <= b_len
                ),
                spec_tables_find(tables@, tag, i as int) == spec_tables_find(tables@, tag, 0),
            ]);
            verus_builtin::decreases(tables.len() - i);
        });
        if tables[i].tag == tag {
            return Some((tables[i].off as usize, tables[i].len as usize));
        }
        i = i + 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= b.len(),
    ensures
        r < 256,
))]
fn validate_simple_glyph_bounds(b: &[u8], start: usize, end: usize, contours: usize) -> u32 {
    if end - start < 10 {
        return REFUSED_GLYPH_SHORT;
    }
    if contours == 0 {
        return 0;
    }
    let ends_start = start + 10;
    if contours > (end - ends_start) / 2 {
        return REFUSED_SIMPLE_ENDS;
    }
    let mut ci: usize = 0;
    let mut prev_end: i32 = -1;
    let mut last_start: i32 = 0;
    while ci < contours {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= contours,
                ends_start + contours * 2 <= end,
                end <= b.len(),
                prev_end <= 65535,
            ]);
            verus_builtin::decreases(contours - ci);
        });
        let e = read_u16_be(b, ends_start + ci * 2) as i32;
        if ci > 0 && e <= prev_end {
            return REFUSED_SIMPLE_ENDS;
        }
        last_start = prev_end + 1;
        prev_end = e;
        ci = ci + 1;
    }
    if prev_end < 0 {
        return REFUSED_SIMPLE_ENDS;
    }
    let count = (prev_end as usize) + 1;
    let mut p = ends_start + contours * 2;
    if end - p < 2 {
        return REFUSED_SIMPLE_INSTR;
    }
    let instr_len = read_u16_be(b, p) as usize;
    p = p + 2;
    if instr_len > end - p {
        return REFUSED_SIMPLE_INSTR;
    }
    p = p + instr_len;

    let mut x_bytes: usize = 0;
    let mut y_bytes: usize = 0;
    let mut last_flags: u8 = 1;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                p <= end,
                end <= b.len(),
                x_bytes <= i * 2,
                y_bytes <= i * 2,
                count <= 65536,
            ]);
            verus_builtin::decreases(count - i);
        });
        if p >= end {
            return REFUSED_SIMPLE_FLAGS;
        }
        let fb = b[p];
        p = p + 1;
        last_flags = fb;
        let x_step: usize = if (fb & 2) != 0 { 1 } else if (fb & 16) == 0 { 2 } else { 0 };
        let y_step: usize = if (fb & 4) != 0 { 1 } else if (fb & 32) == 0 { 2 } else { 0 };
        let mut run: usize = 1;
        if (fb & 8) != 0 {
            if p >= end {
                return REFUSED_SIMPLE_FLAGS;
            }
            let rep = b[p] as usize;
            p = p + 1;
            if rep > count - i - 1 {
                return REFUSED_SIMPLE_FLAGS;
            }
            run = run + rep;
        }
        x_bytes = x_bytes + run * x_step;
        y_bytes = y_bytes + run * y_step;
        i = i + run;
    }
    // A contour that opens on an off-curve point makes stb_truetype look at the point after it, so the
    // glyph's last point cannot be such a contour on its own.
    // Reported last, so a glyph refused for it is sound in every other respect.
    if x_bytes > end - p || y_bytes > (end - p) - x_bytes {
        return REFUSED_SIMPLE_COORDS;
    }
    if last_start == prev_end && (last_flags & 1) == 0 { REFUSED_SIMPLE_LONE } else { 0 }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= b.len(),
    ensures
        r ==> spec_parts_ok(b@, start as int, end as int, num_glyphs as int, MAX_COMPONENTS as nat),
))]
fn validate_composite_glyph_bounds(b: &[u8], start: usize, end: usize, num_glyphs: usize) -> bool {
    let mut p = start;
    let mut iter: usize = 0;
    while iter < MAX_COMPONENTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_COMPONENTS,
                p <= end,
                end <= b.len(),
                spec_parts_ok(b@, p as int, end as int, num_glyphs as int, (MAX_COMPONENTS - iter) as nat)
                    ==> spec_parts_ok(b@, start as int, end as int, num_glyphs as int, MAX_COMPONENTS as nat),
            ]);
            verus_builtin::decreases(MAX_COMPONENTS - iter);
        });
        if end - p < 4 {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        let part_at = p;
        let flags = read_u16_be(b, p);
        let glyph = read_u16_be(b, p + 2) as usize;
        p = p + 4;
        if glyph >= num_glyphs {
            return false;
        }
        let arg_bytes: usize = if (flags & ARG_WORDS) != 0 { 4 } else { 2 };
        if arg_bytes > end - p {
            return false;
        }
        p = p + arg_bytes;
        let tlen: usize = if (flags & SCALE) != 0 {
            2
        } else if (flags & XY_SCALE) != 0 {
            4
        } else if (flags & TWO_BY_TWO) != 0 {
            8
        } else {
            0
        };
        if tlen > end - p {
            return false;
        }
        p = p + tlen;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(p as int == spec_part_next(b@, part_at as int));
            assert(((flags & MORE) == 0 || spec_parts_ok(b@, p as int, end as int, num_glyphs as int, (MAX_COMPONENTS - iter - 1) as nat))
                ==> spec_parts_ok(b@, part_at as int, end as int, num_glyphs as int, (MAX_COMPONENTS - iter) as nat));
        }
        iter = iter + 1;
        if (flags & MORE) == 0 {
            return true;
        }
    }
    false
}

/// Check one `cmap` format 0 subtable: every byte `stb_truetype` can return is a glyph the font has.
/// Returns the work budget left, or `None` to refuse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_at + sub_rem <= b.len(),
        b.len() <= MAX_FONT_BYTES,
        sub_rem >= 262,
    ensures
        r.is_some() ==> r.unwrap() <= budget,
        r.is_some() ==> spec_cmap0_ok(b@, sub_at as int, num_glyphs as int),
))]
fn cmap_format0_ok(b: &[u8], sub_at: usize, sub_rem: usize, num_glyphs: usize, budget: usize) -> Option<usize> {
    // stb answers any code point below `length - 6` from the byte at `6 + code point`.
    let length = read_u16_be(b, sub_at + 2) as usize;
    if length <= 6 {
        return Some(budget);
    }
    let n = length - 6;
    if n > sub_rem - 6 || n > budget {
        return None;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= sub_rem - 6,
                sub_at + sub_rem <= b.len(),
                n as int == (spec_u16(b@, sub_at + 2) as int) - 6,
                forall|c: int| 0 <= c < i ==> #[trigger] spec_cmap0_glyph_ok(b@, sub_at as int, c, num_glyphs as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        if (b[sub_at + 6 + i] as usize) >= num_glyphs {
            return None;
        }
        i = i + 1;
    }
    Some(budget - n)
}

/// Check one `cmap` format 4 subtable: the binary-search fields keep `stb_truetype`'s search inside the
/// segment arrays, every glyph-id read lands inside the file, and every glyph id is one the font has.
/// Returns the work budget left, or `None` to refuse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_at + sub_rem <= b.len(),
        b.len() <= MAX_FONT_BYTES,
        sub_rem >= 16,
    ensures
        r.is_some() ==> r.unwrap() <= budget,
        r.is_some() ==> spec_cmap4_ok(b@, sub_at as int, num_glyphs as int),
))]
fn cmap_format4_ok(b: &[u8], sub_at: usize, sub_rem: usize, num_glyphs: usize, budget: usize) -> Option<usize> {
    let seg_x2 = read_u16_be(b, sub_at + 6) as usize;
    if seg_x2 < 2 || seg_x2 % 2 != 0 || seg_x2 > (sub_rem - 16) / 4 {
        return None;
    }
    // stb halves searchRange once before the loop, then `entrySelector` times inside the loop, adding
    // `sr * 2` on each right branch: the search advances at most `spec_cmap4_search_adv(sr0, entry_sel)` bytes.
    let sr0 = (read_u16_be(b, sub_at + 8) as usize) / 2;
    let entry_sel = read_u16_be(b, sub_at + 10) as usize;
    if entry_sel > 32 {
        return None;
    }
    let mut sr = sr0;
    let mut adv: usize = 0;
    let mut rem: usize = entry_sel;
    while rem > 0 && sr > 1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                sr <= sr0,
                sr0 <= 32767,
                adv + sr * 2 <= sr0 * 2,
                adv as int + spec_cmap4_search_adv(sr as int, rem as nat)
                    == spec_cmap4_search_adv(sr0 as int, entry_sel as nat),
            ]);
            verus_builtin::decreases(rem);
        });
        sr = sr / 2;
        adv = adv + sr * 2;
        rem = rem - 1;
    }
    let range_shift = (read_u16_be(b, sub_at + 12) as usize) / 2 * 2;
    if range_shift + adv + 2 > seg_x2 {
        return None;
    }
    let seg = seg_x2 / 2;
    let end_rel: usize = 14;
    let start_rel: usize = 16 + seg_x2;
    let delta_rel: usize = 16 + seg_x2 * 2;
    let offset_rel: usize = 16 + seg_x2 * 3;
    let mut left = budget;
    let mut i: usize = 0;
    while i < seg {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= seg,
                seg * 2 == seg_x2,
                16 + seg_x2 * 4 <= sub_rem,
                sub_at + sub_rem <= b.len(),
                b.len() <= MAX_FONT_BYTES,
                end_rel == 14,
                start_rel == 16 + seg_x2,
                delta_rel == 16 + seg_x2 * 2,
                offset_rel == 16 + seg_x2 * 3,
                left <= budget,
                seg_x2 as int == spec_u16(b@, sub_at + 6) as int,
                sr0 as int == (spec_u16(b@, sub_at + 8) as int) / 2,
                entry_sel as int == spec_u16(b@, sub_at + 10) as int,
                entry_sel <= 32,
                range_shift as int == (spec_u16(b@, sub_at + 12) as int) / 2 * 2,
                adv as int == spec_cmap4_search_adv(sr0 as int, entry_sel as nat),
                range_shift + adv + 2 <= seg_x2,
                forall|j: int| 0 <= j < i ==> #[trigger] spec_cmap4_segment_ok(b@, sub_at as int, seg_x2 as int, j, num_glyphs as int),
            ]);
            verus_builtin::decreases(seg - i);
        });
        if left == 0 {
            return None;
        }
        left = left - 1;
        let end = read_u16_be(b, sub_at + end_rel + i * 2) as usize;
        let start = read_u16_be(b, sub_at + start_rel + i * 2) as usize;
        let delta = read_u16_be(b, sub_at + delta_rel + i * 2) as usize;
        let range_offset = read_u16_be(b, sub_at + offset_rel + i * 2) as usize;
        // A segment with start above end never matches in stb.
        if start <= end {
            let span = end - start;
            if range_offset == 0 {
                // glyph = (code point + delta) mod 65536; a run that wraps holds 65535, which no font has.
                let first = (start + delta) % 65536;
                if first + span >= num_glyphs {
                    return None;
                }
            } else {
                // stb reads the glyph id at this segment's offset slot + its value + 2 per code point. Old
                // fonts point the closing U+FFFF segment past the subtable, so the bound is the file: what
                // matters is that the read is inside the buffer and yields a glyph the font has.
                let file_rem = b.len() - sub_at;
                let base = offset_rel + i * 2 + range_offset;
                if base > file_rem || span >= (file_rem - base) / 2 {
                    return None;
                }
                if span >= left {
                    return None;
                }
                left = left - span - 1;
                let mut k: usize = 0;
                while k <= span {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            k <= span + 1,
                            sub_at <= b.len(),
                            file_rem == b.len() - sub_at,
                            base <= file_rem,
                            span < (file_rem - base) / 2,
                            b.len() <= MAX_FONT_BYTES,
                            forall|q: int| 0 <= q < k ==> #[trigger] spec_cmap4_glyph_ok(b@, sub_at + base, q, num_glyphs as int),
                        ]);
                        verus_builtin::decreases(span + 1 - k);
                    });
                    if (read_u16_be(b, sub_at + base + k * 2) as usize) >= num_glyphs {
                        return None;
                    }
                    k = k + 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(sub_at + base == sub_at + 16 + seg_x2 * 3 + i * 2 + range_offset);
                    assert(forall|q: int| 0 <= q <= end - start
                        ==> #[trigger] spec_cmap4_glyph_ok(b@, sub_at + 16 + seg_x2 * 3 + i * 2 + range_offset, q, num_glyphs as int));
                }
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_cmap4_segment_ok(b@, sub_at as int, seg_x2 as int, i as int, num_glyphs as int));
        }
        i = i + 1;
    }
    Some(left)
}

/// Check one `cmap` format 6 subtable: every listed glyph id is one the font has.
/// Returns the work budget left, or `None` to refuse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_at + sub_rem <= b.len(),
        b.len() <= MAX_FONT_BYTES,
        sub_rem >= 10,
    ensures
        r.is_some() ==> r.unwrap() <= budget,
        r.is_some() ==> spec_cmap6_ok(b@, sub_at as int, num_glyphs as int),
))]
fn cmap_format6_ok(b: &[u8], sub_at: usize, sub_rem: usize, num_glyphs: usize, budget: usize) -> Option<usize> {
    let n = read_u16_be(b, sub_at + 8) as usize;
    if n > (sub_rem - 10) / 2 || n > budget {
        return None;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= (sub_rem - 10) / 2,
                sub_at + sub_rem <= b.len(),
                b.len() <= MAX_FONT_BYTES,
                n as int == spec_u16(b@, sub_at + 8) as int,
                forall|k: int| 0 <= k < i ==> #[trigger] spec_cmap6_glyph_ok(b@, sub_at as int, k, num_glyphs as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        if (read_u16_be(b, sub_at + 10 + i * 2) as usize) >= num_glyphs {
            return None;
        }
        i = i + 1;
    }
    Some(budget - n)
}

/// Check one `cmap` format 12 or 13 subtable: every group maps onto glyphs the font has.
/// Returns the work budget left, or `None` to refuse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sub_at + sub_rem <= b.len(),
        b.len() <= MAX_FONT_BYTES,
        sub_rem >= 16,
    ensures
        r.is_some() ==> r.unwrap() <= budget,
        r.is_some() ==> spec_cmap12_ok(b@, sub_at as int, num_glyphs as int, many_to_one),
))]
fn cmap_format12_ok(b: &[u8], sub_at: usize, sub_rem: usize, num_glyphs: usize, many_to_one: bool, budget: usize) -> Option<usize> {
    let n = read_u32_be(b, sub_at + 12) as usize;
    if n > (sub_rem - 16) / 12 || n > budget {
        return None;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= (sub_rem - 16) / 12,
                sub_at + sub_rem <= b.len(),
                b.len() <= MAX_FONT_BYTES,
                n as int == spec_u32(b@, sub_at + 12) as int,
                forall|k: int| 0 <= k < i ==> #[trigger] spec_cmap12_group_ok(b@, sub_at as int, k, num_glyphs as int, many_to_one),
            ]);
            verus_builtin::decreases(n - i);
        });
        let rec = sub_at + 16 + i * 12;
        let first = read_u32_be(b, rec) as u64;
        let last = read_u32_be(b, rec + 4) as u64;
        let glyph = read_u32_be(b, rec + 8) as u64;
        // A group with first above last never matches in stb.
        if first <= last {
            let top: u64 = if many_to_one { glyph } else { glyph + (last - first) };
            if top >= num_glyphs as u64 {
                return None;
            }
        }
        i = i + 1;
    }
    Some(budget - n)
}

/// Work out one compound glyph's nesting level and expanded size from its components' already-known ones.
/// `None` refuses the font; `Some((LEVEL_OPEN, 0))` means a component is itself not resolved yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= b.len(),
    ensures
        r.is_some() ==> (r.unwrap().0 == LEVEL_OPEN || (
            1 <= r.unwrap().0
            && (r.unwrap().0 as usize) <= MAX_COMPOSITE_DEPTH
            && spec_parts_ranked(b@, start as int, end as int, levels@, r.unwrap().0 as int, MAX_COMPONENTS as nat)
        )),
))]
fn composite_level(b: &[u8], start: usize, end: usize, levels: &[u8], costs: &[u32]) -> Option<(u8, u32)> {
    let mut p = start;
    let mut iter: usize = 0;
    let mut deepest: u8 = 0;
    let mut total: u32 = 1;
    let mut open = false;
    while iter < MAX_COMPONENTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_COMPONENTS,
                p <= end,
                end <= b.len(),
                total <= MAX_EXPANDED_PARTS,
                !open ==> forall|bound: int| bound > deepest ==> (
                    #[trigger] spec_parts_ranked(b@, p as int, end as int, levels@, bound, (MAX_COMPONENTS - iter) as nat)
                    ==> spec_parts_ranked(b@, start as int, end as int, levels@, bound, MAX_COMPONENTS as nat)
                ),
            ]);
            verus_builtin::decreases(MAX_COMPONENTS - iter);
        });
        if end - p < 4 {
            return None;
        }
        #[cfg(verus_keep_ghost)]
        let part_at = p;
        let flags = read_u16_be(b, p);
        let glyph = read_u16_be(b, p + 2) as usize;
        p = p + 4;
        if glyph >= levels.len() || glyph >= costs.len() {
            return None;
        }
        let level = levels[glyph];
        if level == LEVEL_OPEN {
            open = true;
        } else {
            if level > deepest {
                deepest = level;
            }
            let cost = costs[glyph];
            if cost > MAX_EXPANDED_PARTS - total {
                return None;
            }
            total = total + cost;
        }
        let arg_bytes: usize = if (flags & ARG_WORDS) != 0 { 4 } else { 2 };
        if arg_bytes > end - p {
            return None;
        }
        p = p + arg_bytes;
        let tlen: usize = if (flags & SCALE) != 0 {
            2
        } else if (flags & XY_SCALE) != 0 {
            4
        } else if (flags & TWO_BY_TWO) != 0 {
            8
        } else {
            0
        };
        if tlen > end - p {
            return None;
        }
        p = p + tlen;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(p as int == spec_part_next(b@, part_at as int));
            if !open {
                assert forall|bound: int| bound > deepest && ((flags & MORE) == 0
                    || spec_parts_ranked(b@, p as int, end as int, levels@, bound, (MAX_COMPONENTS - iter - 1) as nat))
                    implies #[trigger] spec_parts_ranked(b@, start as int, end as int, levels@, bound, MAX_COMPONENTS as nat) by {
                    assert(spec_parts_ranked(b@, part_at as int, end as int, levels@, bound, (MAX_COMPONENTS - iter) as nat));
                }
            }
        }
        iter = iter + 1;
        if (flags & MORE) == 0 {
            if open {
                return Some((LEVEL_OPEN, 0));
            }
            if (deepest as usize) >= MAX_COMPOSITE_DEPTH {
                return None;
            }
            return Some((deepest + 1, total));
        }
    }
    None
}

/// Whether every compound glyph resolves to simple glyphs within `MAX_COMPOSITE_DEPTH` levels and
/// `MAX_EXPANDED_PARTS` component visits. A glyph that reaches itself never resolves. `levels` holds 0 for a
/// simple or empty glyph and `LEVEL_OPEN` for a compound one, whose component list is `starts[g]..ends[g]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> exists|lv: Seq<u8>| #[trigger] spec_levels_rank(b@, starts@, ends@, levels@, lv),
))]
fn composites_resolve(b: &[u8], starts: &[usize], ends: &[usize], levels: &[u8], costs: &[u32]) -> bool {
    let n = levels.len();
    if starts.len() != n || ends.len() != n || costs.len() != n {
        return false;
    }
    let mut cur: Vec<u8> = Vec::new();
    let mut cur_costs: Vec<u32> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                levels.len() == n,
                costs.len() == n,
                cur.len() == i,
                cur_costs.len() == i,
                forall|k: int| 0 <= k < i ==> #[trigger] cur@[k] == levels@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        cur.push(levels[i]);
        cur_costs.push(costs[i]);
        i = i + 1;
    }
    let mut pass: usize = 0;
    while pass < MAX_COMPOSITE_DEPTH {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pass <= MAX_COMPOSITE_DEPTH,
                levels.len() == n,
                cur.len() == n,
                cur_costs.len() == n,
                starts.len() == n,
                ends.len() == n,
                forall|g: int| 0 <= g < n && levels@[g] == LEVEL_OPEN && cur@[g] != LEVEL_OPEN
                    ==> #[trigger] spec_composite_ranked(b@, starts@, ends@, cur@, g),
            ]);
            verus_builtin::decreases(MAX_COMPOSITE_DEPTH - pass);
        });
        let mut next_levels: Vec<u8> = Vec::new();
        let mut next_costs: Vec<u32> = Vec::new();
        let mut open = false;
        let mut g: usize = 0;
        while g < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    g <= n,
                    levels.len() == n,
                    cur.len() == n,
                    cur_costs.len() == n,
                    starts.len() == n,
                    ends.len() == n,
                    next_levels.len() == g,
                    next_costs.len() == g,
                    forall|j: int| 0 <= j < g && cur@[j] != LEVEL_OPEN ==> #[trigger] next_levels@[j] == cur@[j],
                    forall|j: int| 0 <= j < g && cur@[j] == LEVEL_OPEN && #[trigger] next_levels@[j] != LEVEL_OPEN ==> (
                        1 <= next_levels@[j]
                        && (next_levels@[j] as int) <= MAX_COMPOSITE_DEPTH
                        && spec_parts_ranked(b@, starts@[j] as int, ends@[j] as int, cur@, next_levels@[j] as int, MAX_COMPONENTS as nat)
                    ),
                    !open ==> forall|j: int| 0 <= j < g ==> #[trigger] next_levels@[j] != LEVEL_OPEN,
                ]);
                verus_builtin::decreases(n - g);
            });
            let mut level = cur[g];
            let mut cost = cur_costs[g];
            if level == LEVEL_OPEN {
                let start = starts[g];
                let end = ends[g];
                if start > end || end > b.len() {
                    return false;
                }
                match composite_level(b, start, end, &cur, &cur_costs) {
                    Some(v) => {
                        level = v.0;
                        cost = v.1;
                    }
                    None => return false,
                }
                if level == LEVEL_OPEN {
                    open = true;
                }
            }
            next_levels.push(level);
            next_costs.push(cost);
            g = g + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            // A level, once given, is kept, so what ranked a glyph against `cur` ranks it against `next_levels`.
            assert forall|g: int| 0 <= g < n && levels@[g] == LEVEL_OPEN && next_levels@[g] != LEVEL_OPEN
                implies #[trigger] spec_composite_ranked(b@, starts@, ends@, next_levels@, g) by {
                if cur@[g] != LEVEL_OPEN {
                    assert(spec_composite_ranked(b@, starts@, ends@, cur@, g));
                    assert(next_levels@[g] == cur@[g]);
                }
                lemma_parts_ranked_extend(b@, starts@[g] as int, ends@[g] as int, cur@, next_levels@,
                    next_levels@[g] as int, MAX_COMPONENTS as nat);
            }
        }
        if !open {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(spec_levels_rank(b@, starts@, ends@, levels@, next_levels@));
            }
            return true;
        }
        cur = next_levels;
        cur_costs = next_costs;
        pass = pass + 1;
    }
    false
}

/// Validate an SFNT/TTF/TTC font buffer before passing it to `stb_truetype` (which takes no length
/// parameter and performs unchecked pointer reads and 32-bit `w * h` allocations). The caller must start
/// `stb_truetype` at `sfnt_font_offset(b, index)`. CFF outlines are only checked for a header, so bytes a
/// server supplies go through `sfnt_validate_untrusted_for_stb` instead.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
        r ==> index >= 0 && spec_font_ok(b@, index as int),
))]
pub fn sfnt_validate_for_stb(b: &[u8], index: i32) -> bool {
    sfnt_stb_refusal(b, index) == 0
}

/// `sfnt_validate_for_stb` saying which step refused the font: 0 when the font passes, else one of the
/// `REFUSED_*` steps, plus 256 times the glyph's index for a step that is about one glyph (`sfnt_refusal_glyph`).
/// For a caller that may hand `stb_truetype` any glyph of the font, as the engine's own font pack does.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
        r == 0 ==> index >= 0 && spec_font_ok(b@, index as int),
))]
pub fn sfnt_stb_refusal(b: &[u8], index: i32) -> u32 {
    stb_refusal(b, index, false)
}

/// `sfnt_stb_refusal` for the UI atlas bake, which asks `stb_truetype` for the outline of no glyph whose scaled box
/// is empty. It passes a blank glyph made the way Microsoft's fonts make their spaces: one off-curve point, an
/// all-zero header box, and no compound glyph built on it. Calibri, Consolas, SimSun, Malgun Gothic and Yu Gothic
/// all carry such glyphs. Any other glyph ending on a lone off-curve point is refused as before.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
        r == 0 ==> index >= 0 && spec_font_ok(b@, index as int),
))]
pub fn sfnt_local_stb_refusal(b: &[u8], index: i32) -> u32 {
    stb_refusal(b, index, true)
}

/// The check behind `sfnt_stb_refusal` and `sfnt_local_stb_refusal`; `blank_lone_ok` is the latter's allowance.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
        r == 0 ==> index >= 0 && spec_font_ok(b@, index as int),
))]
fn stb_refusal(b: &[u8], index: i32, blank_lone_ok: bool) -> u32 {
    if b.len() < 12 || b.len() > MAX_FONT_BYTES {
        return REFUSED_SIZE;
    }
    if read_u32_be(b, 0) == TAG_TTCF {
        // stb_truetype's own offset lookup fails for any other version or an index at or past the font count.
        let version = read_u32_be(b, 4);
        if version != 0x0001_0000 && version != 0x0002_0000 {
            return REFUSED_COLLECTION;
        }
        let count = read_u32_be(b, 8);
        if index < 0 || count > i32::MAX as u32 || (index as u32) >= count {
            return REFUSED_COLLECTION;
        }
    }
    let at = match sfnt_font_offset(b, index) {
        Some(v) => v,
        None => return REFUSED_OFFSET,
    };
    let sfnt_tag = read_u32_be(b, at);
    if sfnt_tag != TAG_TRUETYPE && sfnt_tag != TAG_TRUEMAC && sfnt_tag != TAG_OTTO {
        return REFUSED_KIND;
    }
    let tables = match sfnt_table_dir(b, index) {
        Some(v) => v,
        None => return REFUSED_TABLE_DIR,
    };
    if tables.is_empty() || tables.len() > MAX_SFNT_TABLES {
        return REFUSED_TABLE_DIR;
    }

    let (head_off, head_len) = match find_sfnt_table(&tables, TAG_HEAD, b.len()) {
        Some(v) => v,
        None => return REFUSED_HEAD,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_HEAD, 0);
        let i = spec_tables_find(tables@, TAG_HEAD, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(head_off as int == spec_table_off(b@, at as int, TAG_HEAD));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if head_off < 12 {
        return REFUSED_HEAD;
    }
    if head_len < 54 {
        return REFUSED_HEAD;
    }
    let units_per_em = read_u16_be(b, head_off + 18);
    if units_per_em < 16 || units_per_em > 16384 {
        return REFUSED_HEAD_UNITS;
    }
    let hx0 = read_i16_be(b, head_off + 36);
    let hy0 = read_i16_be(b, head_off + 38);
    let hx1 = read_i16_be(b, head_off + 40);
    let hy1 = read_i16_be(b, head_off + 42);
    if hx0 > hx1 || hy0 > hy1 {
        return REFUSED_HEAD_BOX;
    }
    let loca_fmt = read_i16_be(b, head_off + 50);
    if loca_fmt != 0 && loca_fmt != 1 {
        return REFUSED_HEAD_LOCA;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let x = spec_u16(b@, head_off + 50);
        assert((x as i16 == 1i16) == (x == 1u16)) by (bit_vector);
    }

    let (hhea_off, hhea_len) = match find_sfnt_table(&tables, TAG_HHEA, b.len()) {
        Some(v) => v,
        None => return REFUSED_HHEA,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_HHEA, 0);
        let i = spec_tables_find(tables@, TAG_HHEA, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(hhea_off as int == spec_table_off(b@, at as int, TAG_HHEA));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if hhea_off < 12 {
        return REFUSED_HHEA;
    }
    if hhea_len < 36 {
        return REFUSED_HHEA;
    }
    let ascent = read_i16_be(b, hhea_off + 4) as i32;
    let descent = read_i16_be(b, hhea_off + 6) as i32;
    if ascent - descent <= 0 {
        return REFUSED_HHEA_METRICS;
    }
    let num_hmetrics = read_u16_be(b, hhea_off + 34) as usize;
    if num_hmetrics == 0 {
        return REFUSED_HHEA_METRICS;
    }

    let (maxp_off, maxp_len) = match find_sfnt_table(&tables, TAG_MAXP, b.len()) {
        Some(v) => v,
        None => return REFUSED_MAXP,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_MAXP, 0);
        let i = spec_tables_find(tables@, TAG_MAXP, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(maxp_off as int == spec_table_off(b@, at as int, TAG_MAXP));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if maxp_off < 12 {
        return REFUSED_MAXP;
    }
    if maxp_len < 6 {
        return REFUSED_MAXP;
    }
    let num_glyphs = read_u16_be(b, maxp_off + 4) as usize;
    if num_glyphs == 0 || num_hmetrics > num_glyphs {
        return REFUSED_MAXP_GLYPHS;
    }

    let (hmtx_off, hmtx_len) = match find_sfnt_table(&tables, TAG_HMTX, b.len()) {
        Some(v) => v,
        None => return REFUSED_HMTX,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_HMTX, 0);
        let i = spec_tables_find(tables@, TAG_HMTX, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(hmtx_off as int == spec_table_off(b@, at as int, TAG_HMTX));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if hmtx_off < 12 {
        return REFUSED_HMTX;
    }
    let need_hmtx = num_hmetrics * 4 + (num_glyphs - num_hmetrics) * 2;
    if hmtx_len < need_hmtx {
        return REFUSED_HMTX;
    }

    let (cmap_off, cmap_len) = match find_sfnt_table(&tables, TAG_CMAP, b.len()) {
        Some(v) => v,
        None => return REFUSED_CMAP,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_CMAP, 0);
        let i = spec_tables_find(tables@, TAG_CMAP, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(cmap_off as int == spec_table_off(b@, at as int, TAG_CMAP));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if cmap_off < 12 {
        return REFUSED_CMAP;
    }
    if cmap_len < 4 {
        return REFUSED_CMAP;
    }
    let cmap_tables = read_u16_be(b, cmap_off + 2) as usize;
    if cmap_tables > (cmap_len - 4) / 8 || cmap_tables > MAX_CMAP_RECORDS {
        return REFUSED_CMAP;
    }
    // stb_truetype picks the LAST encoding record with Unicode platform (0) or Windows Unicode (3/1 or 3/10)
    // and never reads any other record. Select that exact record, then validate its subtable.
    let mut selected: Option<usize> = None;
    let mut ci: usize = 0;
    while ci < cmap_tables {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ci <= cmap_tables,
                cmap_off + cmap_len <= b.len(),
                cmap_len >= 4,
                cmap_tables <= (cmap_len - 4) / 8,
                b.len() <= MAX_FONT_BYTES,
                cmap_off as int == spec_table_off(b@, at as int, TAG_CMAP),
                match selected {
                    None => spec_cmap_selected_below(b@, at as int, ci as int) == -1,
                    Some(v) => v < ci && (v as int) == spec_cmap_selected_below(b@, at as int, ci as int),
                },
            ]);
            verus_builtin::decreases(cmap_tables - ci);
        });
        let rec = cmap_off + 4 + ci * 8;
        let platform = read_u16_be(b, rec);
        let encoding = read_u16_be(b, rec + 2);
        if platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10)) {
            selected = Some(ci);
        }
        ci = ci + 1;
    }
    let sel = match selected {
        Some(v) => v,
        None => return REFUSED_CMAP_NONE,
    };
    let sel_rec = cmap_off + 4 + sel * 8;
    let sub_rel = read_u32_be(b, sel_rec + 4) as usize;
    if sub_rel > cmap_len || cmap_len - sub_rel < 2 {
        return REFUSED_CMAP_SUB;
    }
    let sub_rem = cmap_len - sub_rel;
    let sub_at = cmap_off + sub_rel;
    let fmt = read_u16_be(b, sub_at);
    // Any other format maps every code point to glyph 0 in stb_truetype.
    let checked: Option<usize> = if fmt == 0 {
        if sub_rem < 262 {
            return REFUSED_CMAP_SUB;
        }
        cmap_format0_ok(b, sub_at, sub_rem, num_glyphs, MAX_CMAP_WORK)
    } else if fmt == 4 {
        if sub_rem < 16 {
            return REFUSED_CMAP_SUB;
        }
        cmap_format4_ok(b, sub_at, sub_rem, num_glyphs, MAX_CMAP_WORK)
    } else if fmt == 6 {
        if sub_rem < 10 {
            return REFUSED_CMAP_SUB;
        }
        cmap_format6_ok(b, sub_at, sub_rem, num_glyphs, MAX_CMAP_WORK)
    } else if fmt == 12 || fmt == 13 {
        if sub_rem < 16 {
            return REFUSED_CMAP_SUB;
        }
        cmap_format12_ok(b, sub_at, sub_rem, num_glyphs, fmt == 13, MAX_CMAP_WORK)
    } else {
        Some(MAX_CMAP_WORK)
    };
    if checked.is_none() {
        return REFUSED_CMAP_GLYPHS;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(sel as int == spec_cmap_selected(b@, at as int));
        assert(spec_cmap_record_ok(b@, at as int, sel as int));
    }

    if sfnt_tag == TAG_OTTO {
        // stb_truetype checks for a `glyf` table before checking for `CFF `, regardless of the sfnt tag.
        if find_sfnt_table(&tables, TAG_GLYF, b.len()).is_some() {
            return REFUSED_CFF_GLYF;
        }
        let (cff_off, cff_len) = match find_sfnt_table(&tables, TAG_CFF, b.len()) {
            Some(v) => v,
            None => return REFUSED_CFF,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_tables_find_dir(tables@, b@, at as int, TAG_GLYF, 0);
            lemma_tables_find_dir(tables@, b@, at as int, TAG_CFF, 0);
            let i = spec_tables_find(tables@, TAG_CFF, 0);
            assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
            assert(cff_off as int == spec_table_off(b@, at as int, TAG_CFF));
        }
        if cff_off < 12 || cff_len < 4 {
            return REFUSED_CFF;
        }
        // Only CFF version 1 is supported by stb_truetype.
        if b[cff_off] != 1 {
            return REFUSED_CFF;
        }
        let hdr_size = b[cff_off + 2] as usize;
        return if hdr_size >= 4 && hdr_size <= cff_len { 0 } else { REFUSED_CFF };
    }

    let (loca_off, loca_len) = match find_sfnt_table(&tables, TAG_LOCA, b.len()) {
        Some(v) => v,
        None => return REFUSED_LOCA,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_LOCA, 0);
        let i = spec_tables_find(tables@, TAG_LOCA, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(loca_off as int == spec_table_off(b@, at as int, TAG_LOCA));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if loca_off < 12 {
        return REFUSED_LOCA;
    }
    let (glyf_off, glyf_len) = match find_sfnt_table(&tables, TAG_GLYF, b.len()) {
        Some(v) => v,
        None => return REFUSED_LOCA,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_tables_find_dir(tables@, b@, at as int, TAG_GLYF, 0);
        let i = spec_tables_find(tables@, TAG_GLYF, 0);
        assert(tables@[i].off as int == spec_dir_off(b@, at as int, i));
        assert(glyf_off as int == spec_table_off(b@, at as int, TAG_GLYF));
    }
    // stb_truetype reads a table offset of 0 as "no such table"; nothing real sits inside the 12-byte header.
    if glyf_off < 12 {
        return REFUSED_LOCA;
    }
    let entry_size: usize = if loca_fmt == 1 { 4 } else { 2 };
    let loca_entries = num_glyphs + 1;
    if loca_entries > loca_len / entry_size {
        return REFUSED_LOCA;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        if loca_fmt == 1 {
            assert((num_glyphs + 1) * 4 <= loca_len);
        } else {
            assert((num_glyphs + 1) * 2 <= loca_len);
        }
    }
    // Per glyph: nesting level (0, or LEVEL_OPEN for a compound glyph), expanded size, component list span.
    let mut levels: Vec<u8> = Vec::new();
    let mut costs: Vec<u32> = Vec::new();
    let mut part_starts: Vec<usize> = Vec::new();
    let mut part_ends: Vec<usize> = Vec::new();
    let mut any_compound = false;
    let mut g: usize = 0;
    while g < num_glyphs {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                g <= num_glyphs,
                loca_off + loca_len <= b.len(),
                glyf_off + glyf_len <= b.len(),
                loca_fmt == 1 ==> entry_size == 4,
                loca_fmt != 1 ==> entry_size == 2,
                (num_glyphs + 1) * entry_size <= loca_len,
                num_glyphs <= 65535,
                levels.len() == g,
                costs.len() == g,
                part_starts.len() == g,
                part_ends.len() == g,
                loca_off as int == spec_table_off(b@, at as int, TAG_LOCA),
                glyf_off as int == spec_table_off(b@, at as int, TAG_GLYF),
                (loca_fmt == 1) == (spec_u16(b@, spec_table_off(b@, at as int, TAG_HEAD) + 50) == 1),
                forall|j: int| 0 <= j < g && #[trigger] spec_glyph_compound(b@, at as int, j) ==> (
                    levels@[j] == LEVEL_OPEN
                    && part_starts@[j] as int == glyf_off + spec_glyph_off(b@, at as int, j) + 10
                    && part_ends@[j] as int == glyf_off + spec_glyph_off(b@, at as int, j + 1)
                ),
                !any_compound ==> forall|j: int| 0 <= j < g ==> !#[trigger] spec_glyph_compound(b@, at as int, j),
            ]);
            verus_builtin::decreases(num_glyphs - g);
        });
        let off0: usize = if loca_fmt == 1 {
            read_u32_be(b, loca_off + g * 4) as usize
        } else {
            (read_u16_be(b, loca_off + g * 2) as usize) * 2
        };
        let off1: usize = if loca_fmt == 1 {
            read_u32_be(b, loca_off + (g + 1) * 4) as usize
        } else {
            (read_u16_be(b, loca_off + (g + 1) * 2) as usize) * 2
        };
        if off0 > off1 || off1 > glyf_len {
            return REFUSED_GLYPH_RANGE + (g as u32) * 256;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(off0 as int == spec_glyph_off(b@, at as int, g as int));
            assert(off1 as int == spec_glyph_off(b@, at as int, g + 1));
        }
        let mut level: u8 = 0;
        let mut cost: u32 = 1;
        let mut part_start: usize = 0;
        let mut part_end: usize = 0;
        if off1 > off0 {
            let g_start = glyf_off + off0;
            let g_end = glyf_off + off1;
            if g_end - g_start < 10 {
                return REFUSED_GLYPH_SHORT + (g as u32) * 256;
            }
            let contours = read_i16_be(b, g_start);
            #[cfg(verus_keep_ghost)]
            proof! {
                let x = spec_u16(b@, g_start as int);
                assert((x as i16 == -1i16) == (x == 0xFFFFu16)) by (bit_vector);
            }
            let gx0 = read_i16_be(b, g_start + 2);
            let gy0 = read_i16_be(b, g_start + 4);
            let gx1 = read_i16_be(b, g_start + 6);
            let gy1 = read_i16_be(b, g_start + 8);
            if gx0 > gx1 || gy0 > gy1 {
                return REFUSED_GLYPH_BOX + (g as u32) * 256;
            }
            if contours >= 0 {
                let simple = validate_simple_glyph_bounds(b, g_start, g_end, contours as usize);
                if simple == REFUSED_SIMPLE_LONE && blank_lone_ok && gx0 == 0 && gx1 == 0 && gy0 == 0 && gy1 == 0 {
                    // The engine's stb_truetype reads one vertex past its buffer shaping this glyph. The bake never
                    // shapes a glyph with an empty box, and a compound glyph would: at this cost none can hold it.
                    cost = MAX_EXPANDED_PARTS;
                } else if simple != 0 {
                    return simple + (g as u32) * 256;
                }
            } else if contours == -1 {
                if !validate_composite_glyph_bounds(b, g_start + 10, g_end, num_glyphs) {
                    return REFUSED_COMPOUND_PARTS + (g as u32) * 256;
                }
                level = LEVEL_OPEN;
                part_start = g_start + 10;
                part_end = g_end;
                any_compound = true;
            } else {
                return REFUSED_GLYPH_CONTOURS + (g as u32) * 256;
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_glyph_compound(b@, at as int, g as int) == (level == LEVEL_OPEN));
            assert(level == LEVEL_OPEN ==> part_start == glyf_off + off0 + 10 && part_end == glyf_off + off1);
        }
        levels.push(level);
        costs.push(cost);
        part_starts.push(part_start);
        part_ends.push(part_end);
        g = g + 1;
    }
    let ok = !any_compound || composites_resolve(b, &part_starts, &part_ends, &levels, &costs);
    #[cfg(verus_keep_ghost)]
    proof! {
        if ok {
            if !any_compound {
                assert(spec_levels_fit(b@, at as int, levels@));
            } else {
                let lv = choose|lv: Seq<u8>| spec_levels_rank(b@, part_starts@, part_ends@, levels@, lv);
                assert forall|j: int| 0 <= j < num_glyphs && #[trigger] spec_glyph_compound(b@, at as int, j)
                    implies spec_glyph_ranked(b@, at as int, lv, j) by {
                    assert(spec_composite_ranked(b@, part_starts@, part_ends@, lv, j));
                }
                assert(spec_levels_fit(b@, at as int, lv));
            }
        }
    }
    if ok { 0 } else { REFUSED_COMPOUND_NEST }
}

/// The check for TrueType font bytes a server can supply (a hak, the module, NWSync): a single TrueType-outline
/// font at offset 0 whose entire outline structure is verified by Verus via `sfnt_validate_for_stb`.
/// Collections and CFF (`OTTO`) fonts are refused here because Verus does not verify CFF tables; callers accepting
/// both TrueType and OpenType/CFF v1 untrusted fonts must use `sfnt_validate_untrusted_font`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (b.len() >= 12 && b.len() <= MAX_FONT_BYTES),
        r ==> (spec_u32(b@, 0) == TAG_TRUETYPE || spec_u32(b@, 0) == TAG_TRUEMAC) && spec_font_ok(b@, 0),
))]
pub fn sfnt_validate_untrusted_for_stb(b: &[u8]) -> bool {
    if b.len() < 12 {
        return false;
    }
    let tag = read_u32_be(b, 0);
    if tag != TAG_TRUETYPE && tag != TAG_TRUEMAC {
        return false;
    }
    sfnt_validate_for_stb(b, 0)
}

/// Expanded outline points one glyph of a server's font may have, a composite counting every part's points:
/// stb_truetype's distance field costs pixels × points per glyph. The heaviest local font (a Nerd Font icon) has 2,636.
pub const MAX_UNTRUSTED_GLYPH_POINTS: u32 = 8192;
/// Expanded points across a whole server font: the heaviest local font has about 706,000.
pub const MAX_UNTRUSTED_FONT_POINTS: u64 = 1 << 25;
/// The widest or tallest glyph box a server's font may have, in line heights (`hhea` ascent − descent, the unit
/// `stbtt_ScaleForPixelHeight` scales by): the largest local glyph spans 7.25.
pub const MAX_UNTRUSTED_GLYPH_LINES: i64 = 32;

/// `glyf` and `loca` of one font, located through its table directory.
#[cfg_attr(verus_keep_ghost, verifier::external)]
struct GlyfIndex<'a> {
    b: &'a [u8],
    loca: usize,
    long_loca: bool,
    glyf: usize,
    glyf_len: usize,
    num_glyphs: usize,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn be_u16(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*b.get(at)?, *b.get(at.checked_add(1)?)?]))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn be_u32(b: &[u8], at: usize) -> Option<u32> {
    Some(((be_u16(b, at)? as u32) << 16) | be_u16(b, at.checked_add(2)?)? as u32)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl<'a> GlyfIndex<'a> {
    fn new(b: &'a [u8], index: i32) -> Option<Self> {
        let tables = sfnt_table_dir(b, index)?;
        let find = |tag: u32| tables.iter().find(|t| t.tag == tag).map(|t| (t.off as usize, t.len as usize));
        let (head, _) = find(TAG_HEAD)?;
        let (maxp, _) = find(TAG_MAXP)?;
        let (loca, _) = find(TAG_LOCA)?;
        let (glyf, glyf_len) = find(TAG_GLYF)?;
        Some(GlyfIndex {
            b,
            loca,
            long_loca: be_u16(b, head + 50)? != 0,
            glyf,
            glyf_len,
            num_glyphs: be_u16(b, maxp + 4)? as usize,
        })
    }

    /// Glyph `g`'s record as `(start, end)` in the file; `start == end` for an empty glyph.
    fn span(&self, g: usize) -> Option<(usize, usize)> {
        if g >= self.num_glyphs {
            return None;
        }
        let at = |k: usize| -> Option<usize> {
            if self.long_loca {
                Some(be_u32(self.b, self.loca + k * 4)? as usize)
            } else {
                Some(be_u16(self.b, self.loca + k * 2)? as usize * 2)
            }
        };
        let (s, e) = (at(g)?, at(g + 1)?);
        if s > e || e > self.glyf_len {
            return None;
        }
        Some((self.glyf + s, self.glyf + e))
    }

    /// Glyph `g`'s points with each composite's parts expanded, as stb_truetype flattens them; None past
    /// `MAX_COMPOSITE_DEPTH`, past `cap`, or on a record it cannot read. `memo` holds each glyph's count once known.
    fn points(&self, g: usize, depth: usize, cap: u32, memo: &mut [Option<u32>]) -> Option<u32> {
        if let Some(Some(n)) = memo.get(g) {
            return Some(*n);
        }
        if depth > MAX_COMPOSITE_DEPTH {
            return None;
        }
        let (s, e) = self.span(g)?;
        let n = if s == e {
            0
        } else {
            let contours = be_u16(self.b, s)? as i16;
            if contours > 0 {
                be_u16(self.b, s + 10 + (contours as usize - 1) * 2)? as u32 + 1
            } else if contours == 0 {
                0
            } else {
                let mut sum: u32 = 0;
                for part in decode_composite_glyph(self.b, s + 10)? {
                    sum = sum.checked_add(self.points(part.glyph as usize, depth + 1, cap, memo)?)?;
                    if sum > cap {
                        return None;
                    }
                }
                sum
            }
        };
        if n > cap {
            return None;
        }
        if let Some(slot) = memo.get_mut(g) {
            *slot = Some(n);
        }
        Some(n)
    }
}

/// Most Type 2 CharString bytecode tokens evaluated for one CFF glyph.
pub const MAX_CFF_GLYPH_OPS: u32 = 32768;
/// Most Type 2 CharString bytecode tokens evaluated across all glyphs of one untrusted CFF font.
pub const MAX_CFF_FONT_OPS: u64 = 1 << 25;
/// Most CFF DICT bytes scanned across Top, Private, and FDArray DICTs of one CFF font.
pub const MAX_CFF_DICT_BYTES: usize = 1 << 20;
/// Most CFF INDEX offset entries scanned across all INDEX tables of one CFF font.
pub const MAX_CFF_INDEX_ENTRIES: usize = 1 << 20;
/// Deepest CFF Type 2 subroutine call stack accepted (`stb_truetype`'s own limit is 10).
pub const MAX_CFF_SUBR_DEPTH: usize = 10;
/// Most Font DICTs accepted in a CID-keyed CFF `FDArray` (FDSelect indices are 1 byte).
pub const MAX_CFF_FDS: usize = 256;

/// One parsed CFF `INDEX` structure, validated so every entry lies strictly inside its `CFF ` slice.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone)]
struct CffIndex {
    end: usize,
    count: usize,
    off_size: usize,
    offs_start: usize,
    data_start: usize,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn read_cff_off(cff: &[u8], at: usize, off_size: usize) -> Option<usize> {
    let mut v: usize = 0;
    for k in 0..off_size {
        v = (v << 8) | (*cff.get(at.checked_add(k)?)? as usize);
    }
    Some(v)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl CffIndex {
    fn parse(cff: &[u8], pos: usize, entry_budget: &mut usize) -> Option<Self> {
        let count = be_u16(cff, pos)? as usize;
        if count > *entry_budget {
            return None;
        }
        *entry_budget -= count;
        if count == 0 {
            let end = pos.checked_add(2)?;
            if end > cff.len() {
                return None;
            }
            return Some(CffIndex {
                end,
                count: 0,
                off_size: 0,
                offs_start: end,
                data_start: end,
            });
        }
        let off_size = *cff.get(pos.checked_add(2)?)? as usize;
        if off_size == 0 || off_size > 4 {
            return None;
        }
        let offs_start = pos.checked_add(3)?;
        let offs_bytes = count.checked_add(1)?.checked_mul(off_size)?;
        let data_start = offs_start.checked_add(offs_bytes)?;
        if data_start > cff.len() {
            return None;
        }
        let mut prev = read_cff_off(cff, offs_start, off_size)?;
        if prev < 1 {
            return None;
        }
        for k in 1..=count {
            let cur = read_cff_off(cff, offs_start + k * off_size, off_size)?;
            if cur < prev {
                return None;
            }
            prev = cur;
        }
        let data_len = prev - 1;
        let end = data_start.checked_add(data_len)?;
        if end > cff.len() {
            return None;
        }
        Some(CffIndex {
            end,
            count,
            off_size,
            offs_start,
            data_start,
        })
    }

    fn get<'a>(&self, cff: &'a [u8], idx: usize) -> Option<&'a [u8]> {
        if idx >= self.count {
            return None;
        }
        let o0 = read_cff_off(cff, self.offs_start + idx * self.off_size, self.off_size)?;
        let o1 = read_cff_off(cff, self.offs_start + (idx + 1) * self.off_size, self.off_size)?;
        if o0 < 1 || o1 < o0 {
            return None;
        }
        let s = self.data_start.checked_add(o0 - 1)?;
        let e = self.data_start.checked_add(o1 - 1)?;
        cff.get(s..e)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Default)]
struct CffDictValues {
    charstrings: Option<i32>,
    cs_type: Option<i32>,
    private: Option<(i32, i32)>,
    subrs: Option<i32>,
    fdarray: Option<i32>,
    fdselect: Option<i32>,
}

/// Decode one CFF DICT integer starting at `*p` inside `d`, matching `stbtt__cff_int`
/// (which zero-extends the 2-byte `0x1c` operand as unsigned `u16`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn cff_dict_int(d: &[u8], p: &mut usize) -> Option<i32> {
    let b0 = *d.get(*p)?;
    *p += 1;
    if (32..=246).contains(&b0) {
        Some(b0 as i32 - 139)
    } else if (247..=250).contains(&b0) {
        let b1 = *d.get(*p)? as i32;
        *p += 1;
        Some((b0 as i32 - 247) * 256 + b1 + 108)
    } else if (251..=254).contains(&b0) {
        let b1 = *d.get(*p)? as i32;
        *p += 1;
        Some(-((b0 as i32 - 251) * 256) - b1 - 108)
    } else if b0 == 28 {
        let v = be_u16(d, *p)? as i32;
        *p += 2;
        Some(v)
    } else if b0 == 29 {
        let v = be_u32(d, *p)? as i32;
        *p += 4;
        Some(v)
    } else {
        None
    }
}

/// Parse a CFF DICT, validating operand encoding and extracting the operators `stb_truetype` reads.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_cff_dict(d: &[u8], dict_budget: &mut usize) -> Option<CffDictValues> {
    if d.len() > *dict_budget {
        return None;
    }
    *dict_budget -= d.len();
    let mut vals = CffDictValues::default();
    let mut ops_buf = [0i32; 48];
    let mut n_ops: usize = 0;
    let mut saw_real = false;
    let mut p: usize = 0;
    while p < d.len() {
        let b = d[p];
        if b < 28 {
            p += 1;
            let op: u16 = if b == 12 {
                let b2 = *d.get(p)? as u16;
                p += 1;
                0x100 | b2
            } else {
                b as u16
            };
            // Operators stbtt__dict_get_ints reads: reject BCD reals or missing operands so our parsed values
            // cannot diverge from stb_truetype's raw byte-slice reader.
            match op {
                0x11 => {
                    if vals.charstrings.is_none() {
                        if saw_real || n_ops < 1 {
                            return None;
                        }
                        vals.charstrings = Some(ops_buf[0]);
                    }
                }
                0x106 => {
                    if vals.cs_type.is_none() {
                        if saw_real || n_ops < 1 {
                            return None;
                        }
                        vals.cs_type = Some(ops_buf[0]);
                    }
                }
                0x12 => {
                    if vals.private.is_none() {
                        if saw_real || n_ops < 2 {
                            return None;
                        }
                        vals.private = Some((ops_buf[0], ops_buf[1]));
                    }
                }
                0x13 => {
                    if vals.subrs.is_none() {
                        if saw_real || n_ops < 1 {
                            return None;
                        }
                        vals.subrs = Some(ops_buf[0]);
                    }
                }
                0x124 => {
                    if vals.fdarray.is_none() {
                        if saw_real || n_ops < 1 {
                            return None;
                        }
                        vals.fdarray = Some(ops_buf[0]);
                    }
                }
                0x125 => {
                    if vals.fdselect.is_none() {
                        if saw_real || n_ops < 1 {
                            return None;
                        }
                        vals.fdselect = Some(ops_buf[0]);
                    }
                }
                _ => {}
            }
            n_ops = 0;
            saw_real = false;
        } else if b == 30 {
            // BCD real number: consume bytes until a 0xF nibble terminates it.
            p += 1;
            loop {
                let nb = *d.get(p)?;
                p += 1;
                if (nb & 0x0f) == 0x0f || (nb >> 4) == 0x0f {
                    break;
                }
            }
            saw_real = true;
            if n_ops < ops_buf.len() {
                ops_buf[n_ops] = 0;
                n_ops += 1;
            }
        } else {
            let v = cff_dict_int(d, &mut p)?;
            if n_ops < ops_buf.len() {
                ops_buf[n_ops] = v;
                n_ops += 1;
            }
        }
    }
    Some(vals)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
enum CffFdSelect<'a> {
    Format0(&'a [u8]),
    Format3 { data: &'a [u8], n_ranges: usize },
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl<'a> CffFdSelect<'a> {
    fn parse(data: &'a [u8], num_glyphs: usize, fd_count: usize) -> Option<Self> {
        let fmt = *data.first()?;
        match fmt {
            0 => {
                if data.len() < 1usize.checked_add(num_glyphs)? {
                    return None;
                }
                for g in 0..num_glyphs {
                    if (data[1 + g] as usize) >= fd_count {
                        return None;
                    }
                }
                Some(CffFdSelect::Format0(data))
            }
            3 => {
                let n_ranges = be_u16(data, 1)? as usize;
                let need = 3usize.checked_add(n_ranges.checked_mul(3)?)?.checked_add(2)?;
                if n_ranges == 0 || data.len() < need {
                    return None;
                }
                if be_u16(data, 3)? != 0 {
                    return None;
                }
                let mut prev = 0usize;
                for r in 0..n_ranges {
                    let first = be_u16(data, 3 + r * 3)? as usize;
                    let fd = data[3 + r * 3 + 2] as usize;
                    let next = be_u16(data, 3 + (r + 1) * 3)? as usize;
                    if first != prev || next <= first || fd >= fd_count {
                        return None;
                    }
                    prev = next;
                }
                if prev < num_glyphs {
                    return None;
                }
                Some(CffFdSelect::Format3 { data, n_ranges })
            }
            _ => None,
        }
    }

    fn fd_for(&self, glyph: usize) -> Option<usize> {
        match *self {
            CffFdSelect::Format0(d) => Some(*d.get(1 + glyph)? as usize),
            CffFdSelect::Format3 { data, n_ranges } => {
                let mut lo = 0usize;
                let mut hi = n_ranges;
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    let first = be_u16(data, 3 + mid * 3)? as usize;
                    let next = be_u16(data, 3 + (mid + 1) * 3)? as usize;
                    if glyph < first {
                        hi = mid;
                    } else if glyph >= next {
                        lo = mid + 1;
                    } else {
                        return Some(data[3 + mid * 3 + 2] as usize);
                    }
                }
                None
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_cff_private_subrs(
    cff: &[u8],
    private: Option<(i32, i32)>,
    dict_budget: &mut usize,
    entry_budget: &mut usize,
) -> Option<Option<CffIndex>> {
    let Some((size, off)) = private else {
        return Some(None);
    };
    if size == 0 || off == 0 {
        return Some(None);
    }
    if size < 0 || off < 0 {
        return None;
    }
    let off_u = off as usize;
    let size_u = size as usize;
    let end = off_u.checked_add(size_u)?;
    let priv_slice = cff.get(off_u..end)?;
    let pv = parse_cff_dict(priv_slice, dict_budget)?;
    let Some(subrs_rel) = pv.subrs else {
        return Some(None);
    };
    if subrs_rel == 0 {
        return Some(None);
    }
    if subrs_rel < 0 {
        return None;
    }
    let subrs_off = off_u.checked_add(subrs_rel as usize)?;
    Some(Some(CffIndex::parse(cff, subrs_off, entry_budget)?))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn cff_subr_bias(count: usize) -> i32 {
    if count < 1240 {
        107
    } else if count < 33900 {
        1131
    } else {
        32768
    }
}

/// Parsed, structurally validated CFF v1 (`CFF `) table inside an `OTTO` font.
#[cfg_attr(verus_keep_ghost, verifier::external)]
struct CffFont<'a> {
    cff: &'a [u8],
    num_glyphs: usize,
    gsubrs: CffIndex,
    charstrings: CffIndex,
    top_subrs: Option<CffIndex>,
    fd_subrs: Vec<Option<CffIndex>>,
    fdselect: Option<CffFdSelect<'a>>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
struct CffGlyphEval {
    points: u32,
    ops: u32,
    has_point: bool,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl<'a> CffFont<'a> {
    fn new(b: &'a [u8], index: i32) -> Option<Self> {
        let tables = sfnt_table_dir(b, index)?;
        let find = |tag: u32| tables.iter().find(|t| t.tag == tag).map(|t| (t.off as usize, t.len as usize));
        let (maxp, _) = find(TAG_MAXP)?;
        let (cff_off, cff_len) = find(TAG_CFF)?;
        if cff_off < 12 || cff_len < 4 {
            return None;
        }
        let cff = b.get(cff_off..cff_off.checked_add(cff_len)?)?;
        if cff[0] != 1 {
            return None;
        }
        let hdr_size = cff[2] as usize;
        if hdr_size < 4 || hdr_size > cff.len() {
            return None;
        }
        let num_glyphs = be_u16(b, maxp + 4)? as usize;
        if num_glyphs == 0 {
            return None;
        }

        let mut dict_budget = MAX_CFF_DICT_BYTES;
        let mut entry_budget = MAX_CFF_INDEX_ENTRIES;

        let name_idx = CffIndex::parse(cff, hdr_size, &mut entry_budget)?;
        let topdict_idx = CffIndex::parse(cff, name_idx.end, &mut entry_budget)?;
        if topdict_idx.count == 0 {
            return None;
        }
        let topdict = topdict_idx.get(cff, 0)?;
        let string_idx = CffIndex::parse(cff, topdict_idx.end, &mut entry_budget)?;
        let gsubrs = CffIndex::parse(cff, string_idx.end, &mut entry_budget)?;

        let top = parse_cff_dict(topdict, &mut dict_budget)?;
        if top.cs_type.unwrap_or(2) != 2 {
            return None;
        }
        let cs_off = top.charstrings?;
        if cs_off <= 0 {
            return None;
        }
        let charstrings = CffIndex::parse(cff, cs_off as usize, &mut entry_budget)?;
        if charstrings.count < num_glyphs {
            return None;
        }

        let top_subrs = parse_cff_private_subrs(cff, top.private, &mut dict_budget, &mut entry_budget)?;
        let mut fd_subrs = Vec::new();
        let mut fdselect = None;
        if let Some(fda_off) = top.fdarray {
            if fda_off != 0 {
                let fds_off = top.fdselect?;
                if fda_off < 0 || fds_off <= 0 || (fds_off as usize) >= cff.len() {
                    return None;
                }
                let fdarray = CffIndex::parse(cff, fda_off as usize, &mut entry_budget)?;
                if fdarray.count == 0 || fdarray.count > MAX_CFF_FDS {
                    return None;
                }
                fd_subrs.reserve(fdarray.count);
                for fi in 0..fdarray.count {
                    let fdict = parse_cff_dict(fdarray.get(cff, fi)?, &mut dict_budget)?;
                    fd_subrs.push(parse_cff_private_subrs(
                        cff,
                        fdict.private,
                        &mut dict_budget,
                        &mut entry_budget,
                    )?);
                }
                fdselect = Some(CffFdSelect::parse(&cff[fds_off as usize..], num_glyphs, fdarray.count)?);
            }
        }

        Some(CffFont {
            cff,
            num_glyphs,
            gsubrs,
            charstrings,
            top_subrs,
            fd_subrs,
            fdselect,
        })
    }

    /// Evaluate glyph `g`'s Type 2 CharString, matching `stbtt__run_charstring`, verifying all subroutine calls,
    /// stack bounds, op budget, and point cap while tracking its bounding box.
    fn eval_glyph(&self, g: usize, point_cap: u32) -> Option<CffGlyphEval> {
        let mut slice = self.charstrings.get(self.cff, g)?;
        let mut cur: usize = 0;
        let lsubrs = if let Some(ref fds) = self.fdselect {
            let fd = fds.fd_for(g)?;
            *self.fd_subrs.get(fd)?
        } else {
            self.top_subrs
        };

        let mut stack = [0.0f32; 48];
        let mut sp: usize = 0;
        let mut call_stack: [(&[u8], usize); MAX_CFF_SUBR_DEPTH] = [(&[], 0); MAX_CFF_SUBR_DEPTH];
        let mut call_depth: usize = 0;
        let mut n_stems: usize = 0;
        let mut has_header = true;
        let mut ops: u32 = 0;

        let mut x: f32 = 0.0;
        let mut y: f32 = 0.0;
        let mut sx: f32 = 0.0;
        let mut sy: f32 = 0.0;
        let mut ev = CffGlyphEval {
            points: 0,
            ops: 0,
            has_point: false,
            min_x: 0.0,
            min_y: 0.0,
            max_x: 0.0,
            max_y: 0.0,
        };

        let touch = |ev: &mut CffGlyphEval, px: f32, py: f32| -> bool {
            if !px.is_finite() || !py.is_finite() {
                return false;
            }
            if !ev.has_point {
                ev.min_x = px;
                ev.max_x = px;
                ev.min_y = py;
                ev.max_y = py;
                ev.has_point = true;
            } else {
                if px < ev.min_x { ev.min_x = px; }
                if px > ev.max_x { ev.max_x = px; }
                if py < ev.min_y { ev.min_y = py; }
                if py > ev.max_y { ev.max_y = py; }
            }
            true
        };

        let add_pts = |ev: &mut CffGlyphEval, delta: u32| -> bool {
            let next = ev.points.saturating_add(delta);
            if next > point_cap {
                return false;
            }
            ev.points = next;
            true
        };

        loop {
            if cur >= slice.len() {
                return None;
            }
            ops += 1;
            if ops > MAX_CFF_GLYPH_OPS {
                return None;
            }
            let b0 = slice[cur];
            cur += 1;
            match b0 {
                1 | 3 | 18 | 23 => {
                    n_stems = n_stems.saturating_add(sp / 2);
                    sp = 0;
                }
                19 | 20 => {
                    if has_header {
                        n_stems = n_stems.saturating_add(sp / 2);
                        has_header = false;
                    }
                    let mask_bytes = n_stems.div_ceil(8);
                    cur = cur.checked_add(mask_bytes)?;
                    if cur > slice.len() {
                        return None;
                    }
                    sp = 0;
                }
                4 | 21 | 22 => {
                    let (dx, dy) = if b0 == 21 {
                        if sp < 2 { return None; }
                        (stack[sp - 2], stack[sp - 1])
                    } else if b0 == 22 {
                        if sp < 1 { return None; }
                        (stack[sp - 1], 0.0)
                    } else {
                        if sp < 1 { return None; }
                        (0.0, stack[sp - 1])
                    };
                    if ev.has_point && (x != sx || y != sy) && !add_pts(&mut ev, 1) {
                        return None;
                    }
                    x += dx;
                    y += dy;
                    sx = x;
                    sy = y;
                    if !touch(&mut ev, x, y) || !add_pts(&mut ev, 1) {
                        return None;
                    }
                    has_header = false;
                    sp = 0;
                }
                5 => {
                    if sp < 2 { return None; }
                    let mut i = 0;
                    while i + 1 < sp {
                        x += stack[i];
                        y += stack[i + 1];
                        if !touch(&mut ev, x, y) || !add_pts(&mut ev, 1) { return None; }
                        i += 2;
                    }
                    sp = 0;
                }
                6 | 7 => {
                    if sp < 1 { return None; }
                    let mut horiz = b0 == 6;
                    for &v in &stack[..sp] {
                        if horiz { x += v; } else { y += v; }
                        if !touch(&mut ev, x, y) || !add_pts(&mut ev, 1) { return None; }
                        horiz = !horiz;
                    }
                    sp = 0;
                }
                8 => {
                    if sp < 6 { return None; }
                    let mut i = 0;
                    while i + 5 < sp {
                        let cx1 = x + stack[i];
                        let cy1 = y + stack[i + 1];
                        let cx2 = cx1 + stack[i + 2];
                        let cy2 = cy1 + stack[i + 3];
                        x = cx2 + stack[i + 4];
                        y = cy2 + stack[i + 5];
                        if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                            return None;
                        }
                        i += 6;
                    }
                    sp = 0;
                }
                10 | 29 => {
                    if sp == 0 || call_depth >= MAX_CFF_SUBR_DEPTH {
                        return None;
                    }
                    sp -= 1;
                    let idx_f = stack[sp];
                    if !idx_f.is_finite() {
                        return None;
                    }
                    let idx_i = idx_f as i32;
                    let subrs = if b0 == 10 { lsubrs? } else { self.gsubrs };
                    let biased = idx_i.checked_add(cff_subr_bias(subrs.count))?;
                    if biased < 0 || (biased as usize) >= subrs.count {
                        return None;
                    }
                    let target = subrs.get(self.cff, biased as usize)?;
                    if target.is_empty() {
                        return None;
                    }
                    call_stack[call_depth] = (slice, cur);
                    call_depth += 1;
                    slice = target;
                    cur = 0;
                }
                11 => {
                    if call_depth == 0 {
                        return None;
                    }
                    call_depth -= 1;
                    (slice, cur) = call_stack[call_depth];
                }
                12 => {
                    let esc = *slice.get(cur)?;
                    cur += 1;
                    let (c1, c2) = match esc {
                        34 => {
                            if sp < 7 { return None; }
                            (
                                (stack[0], 0.0, stack[1], stack[2], stack[3], 0.0),
                                (stack[4], 0.0, stack[5], -stack[2], stack[6], 0.0),
                            )
                        }
                        35 => {
                            if sp < 13 { return None; }
                            (
                                (stack[0], stack[1], stack[2], stack[3], stack[4], stack[5]),
                                (stack[6], stack[7], stack[8], stack[9], stack[10], stack[11]),
                            )
                        }
                        36 => {
                            if sp < 9 { return None; }
                            (
                                (stack[0], stack[1], stack[2], stack[3], stack[4], 0.0),
                                (stack[5], 0.0, stack[6], stack[7], stack[8], -(stack[1] + stack[3] + stack[7])),
                            )
                        }
                        37 => {
                            if sp < 11 { return None; }
                            let dx = stack[0] + stack[2] + stack[4] + stack[6] + stack[8];
                            let dy = stack[1] + stack[3] + stack[5] + stack[7] + stack[9];
                            let (dx6, dy6) = if dx.abs() > dy.abs() {
                                (stack[10], -dy)
                            } else {
                                (-dx, stack[10])
                            };
                            (
                                (stack[0], stack[1], stack[2], stack[3], stack[4], stack[5]),
                                (stack[6], stack[7], stack[8], stack[9], dx6, dy6),
                            )
                        }
                        _ => return None,
                    };
                    for (dx1, dy1, dx2, dy2, dx3, dy3) in [c1, c2] {
                        let cx1 = x + dx1;
                        let cy1 = y + dy1;
                        let cx2 = cx1 + dx2;
                        let cy2 = cy1 + dy2;
                        x = cx2 + dx3;
                        y = cy2 + dy3;
                        if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                            return None;
                        }
                    }
                    sp = 0;
                }
                14 => {
                    if ev.has_point && (x != sx || y != sy) && !add_pts(&mut ev, 1) {
                        return None;
                    }
                    ev.ops = ops;
                    return Some(ev);
                }
                24 => {
                    if sp < 8 { return None; }
                    let mut i = 0;
                    while i + 5 < sp - 2 {
                        let cx1 = x + stack[i];
                        let cy1 = y + stack[i + 1];
                        let cx2 = cx1 + stack[i + 2];
                        let cy2 = cy1 + stack[i + 3];
                        x = cx2 + stack[i + 4];
                        y = cy2 + stack[i + 5];
                        if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                            return None;
                        }
                        i += 6;
                    }
                    if i + 2 > sp { return None; }
                    x += stack[i];
                    y += stack[i + 1];
                    if !touch(&mut ev, x, y) || !add_pts(&mut ev, 1) { return None; }
                    sp = 0;
                }
                25 => {
                    if sp < 8 { return None; }
                    let mut i = 0;
                    while i + 1 < sp - 6 {
                        x += stack[i];
                        y += stack[i + 1];
                        if !touch(&mut ev, x, y) || !add_pts(&mut ev, 1) { return None; }
                        i += 2;
                    }
                    if i + 6 > sp { return None; }
                    let cx1 = x + stack[i];
                    let cy1 = y + stack[i + 1];
                    let cx2 = cx1 + stack[i + 2];
                    let cy2 = cy1 + stack[i + 3];
                    x = cx2 + stack[i + 4];
                    y = cy2 + stack[i + 5];
                    if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                        return None;
                    }
                    sp = 0;
                }
                26 | 27 => {
                    if sp < 4 { return None; }
                    let mut i = 0;
                    let mut f = 0.0f32;
                    if (sp & 1) != 0 {
                        f = stack[0];
                        i = 1;
                    }
                    while i + 3 < sp {
                        let (dx1, dy1, dx2, dy2, dx3, dy3) = if b0 == 27 {
                            (stack[i], f, stack[i + 1], stack[i + 2], stack[i + 3], 0.0)
                        } else {
                            (f, stack[i], stack[i + 1], stack[i + 2], 0.0, stack[i + 3])
                        };
                        f = 0.0;
                        let cx1 = x + dx1;
                        let cy1 = y + dy1;
                        let cx2 = cx1 + dx2;
                        let cy2 = cy1 + dy2;
                        x = cx2 + dx3;
                        y = cy2 + dy3;
                        if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                            return None;
                        }
                        i += 4;
                    }
                    sp = 0;
                }
                30 | 31 => {
                    if sp < 4 { return None; }
                    let mut i = 0;
                    let mut vertical = b0 == 30;
                    while i + 3 < sp {
                        let extra = if sp - i == 5 { stack[i + 4] } else { 0.0 };
                        let (dx1, dy1, dx2, dy2, dx3, dy3) = if vertical {
                            (0.0, stack[i], stack[i + 1], stack[i + 2], stack[i + 3], extra)
                        } else {
                            (stack[i], 0.0, stack[i + 1], stack[i + 2], extra, stack[i + 3])
                        };
                        let cx1 = x + dx1;
                        let cy1 = y + dy1;
                        let cx2 = cx1 + dx2;
                        let cy2 = cy1 + dy2;
                        x = cx2 + dx3;
                        y = cy2 + dy3;
                        if !touch(&mut ev, cx1, cy1) || !touch(&mut ev, cx2, cy2) || !touch(&mut ev, x, y) || !add_pts(&mut ev, 3) {
                            return None;
                        }
                        i += if sp - i == 5 { 5 } else { 4 };
                        vertical = !vertical;
                    }
                    sp = 0;
                }
                28 => {
                    let v = be_u16(slice, cur)? as i16 as f32;
                    cur += 2;
                    if sp >= stack.len() { return None; }
                    stack[sp] = v;
                    sp += 1;
                }
                32..=246 => {
                    if sp >= stack.len() { return None; }
                    stack[sp] = (b0 as i32 - 139) as f32;
                    sp += 1;
                }
                247..=250 => {
                    let b1 = *slice.get(cur)? as i32;
                    cur += 1;
                    if sp >= stack.len() { return None; }
                    stack[sp] = ((b0 as i32 - 247) * 256 + b1 + 108) as f32;
                    sp += 1;
                }
                251..=254 => {
                    let b1 = *slice.get(cur)? as i32;
                    cur += 1;
                    if sp >= stack.len() { return None; }
                    stack[sp] = (-((b0 as i32 - 251) * 256) - b1 - 108) as f32;
                    sp += 1;
                }
                255 => {
                    let v = be_u32(slice, cur)? as i32;
                    cur += 4;
                    if sp >= stack.len() { return None; }
                    stack[sp] = (v as f32) / 65536.0;
                    sp += 1;
                }
                _ => return None,
            }
        }
    }
}

/// Glyph `glyph` of font `index` in `b`, its points as stb_truetype's distance field walks them (composites
/// expanded for TrueType, CharStrings evaluated for CFF); `u32::MAX` when it cannot be read.
/// For a font that passed `sfnt_validate_for_stb`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sfnt_glyph_points(b: &[u8], index: i32, glyph: u32) -> u32 {
    if let Some(ix) = GlyfIndex::new(b, index) {
        if glyph as usize >= ix.num_glyphs {
            return u32::MAX;
        }
        let mut memo = alloc::vec![None; ix.num_glyphs];
        return ix.points(glyph as usize, 0, u32::MAX - 1, &mut memo).unwrap_or(u32::MAX);
    }
    if let Some(cff) = CffFont::new(b, index) {
        if glyph as usize >= cff.num_glyphs {
            return u32::MAX;
        }
        return cff
            .eval_glyph(glyph as usize, u32::MAX - 1)
            .map(|e| e.points)
            .unwrap_or(u32::MAX);
    }
    u32::MAX
}

/// Structural and glyph-budget validation for an OpenType/CFF (`OTTO`) font: validates every CFF INDEX,
/// Top/Private/FDArray DICT, FDSelect, and Type 2 CharString (including subroutine calls) within
/// `MAX_UNTRUSTED_GLYPH_POINTS`, `MAX_UNTRUSTED_FONT_POINTS`, and `MAX_UNTRUSTED_GLYPH_LINES`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sfnt_untrusted_cff_ok(b: &[u8]) -> bool {
    let Some(cff) = CffFont::new(b, 0) else { return false };
    let Some(tables) = sfnt_table_dir(b, 0) else { return false };
    let Some(hhea) = tables.iter().find(|t| t.tag == TAG_HHEA).map(|t| t.off as usize) else { return false };
    let (Some(asc), Some(desc)) = (be_u16(b, hhea + 4), be_u16(b, hhea + 6)) else { return false };
    let line = asc as i16 as i64 - desc as i16 as i64;
    if line <= 0 {
        return false;
    }
    let reach = (line * MAX_UNTRUSTED_GLYPH_LINES) as f32;
    let mut total_pts: u64 = 0;
    let mut total_ops: u64 = 0;
    for g in 0..cff.num_glyphs {
        let Some(ev) = cff.eval_glyph(g, MAX_UNTRUSTED_GLYPH_POINTS) else { return false };
        total_pts += ev.points as u64;
        total_ops += ev.ops as u64;
        if total_pts > MAX_UNTRUSTED_FONT_POINTS || total_ops > MAX_CFF_FONT_OPS {
            return false;
        }
        if ev.has_point
            && ((ev.max_x - ev.min_x) > reach
                || (ev.max_y - ev.min_y) > reach
                || ev.min_x.abs() > reach
                || ev.max_x.abs() > reach
                || ev.min_y.abs() > reach
                || ev.max_y.abs() > reach)
        {
            return false;
        }
    }
    true
}

/// The glyph budget for a server's font, on top of its structure: every glyph within
/// `MAX_UNTRUSTED_GLYPH_POINTS` and `MAX_UNTRUSTED_GLYPH_LINES`, and the font within `MAX_UNTRUSTED_FONT_POINTS`.
/// A local system font is not held to it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sfnt_untrusted_glyphs_ok(b: &[u8]) -> bool {
    let Some(ix) = GlyfIndex::new(b, 0) else { return false };
    let Some(tables) = sfnt_table_dir(b, 0) else { return false };
    let Some(hhea) = tables.iter().find(|t| t.tag == TAG_HHEA).map(|t| t.off as usize) else { return false };
    let (Some(asc), Some(desc)) = (be_u16(b, hhea + 4), be_u16(b, hhea + 6)) else { return false };
    let line = asc as i16 as i64 - desc as i16 as i64;
    if line <= 0 {
        return false;
    }
    let reach = line * MAX_UNTRUSTED_GLYPH_LINES;
    let mut memo = alloc::vec![None; ix.num_glyphs];
    let mut total: u64 = 0;
    for g in 0..ix.num_glyphs {
        let Some(n) = ix.points(g, 0, MAX_UNTRUSTED_GLYPH_POINTS, &mut memo) else { return false };
        total += n as u64;
        if total > MAX_UNTRUSTED_FONT_POINTS {
            return false;
        }
        let Some((s, e)) = ix.span(g) else { return false };
        if s == e {
            continue;
        }
        let rd = |k: usize| be_u16(b, s + k).map(|v| v as i16 as i64);
        let (Some(x0), Some(y0), Some(x1), Some(y1)) = (rd(2), rd(4), rd(6), rd(8)) else { return false };
        if x1 - x0 > reach || y1 - y0 > reach {
            return false;
        }
    }
    true
}

/// What server-supplied or override font bytes must pass before any of them reach `stb_truetype`:
/// - TrueType (`0x00010000` / `true`): Verus-verified `sfnt_validate_untrusted_for_stb`, then `sfnt_untrusted_glyphs_ok`.
/// - OpenType/CFF v1 (`OTTO`): Verus-verified `sfnt_validate_for_stb`, then full CFF structural, Type 2 CharString,
///   and glyph/op budget validation via `sfnt_untrusted_cff_ok`.
/// Collections (`ttcf`), CFF2 and anything over `MAX_UNTRUSTED_FONT_BYTES` are refused.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sfnt_validate_untrusted_font(b: &[u8]) -> bool {
    if b.len() < 12 || b.len() > MAX_UNTRUSTED_FONT_BYTES {
        return false;
    }
    match be_u32(b, 0) {
        Some(TAG_TRUETYPE) | Some(TAG_TRUEMAC) => {
            sfnt_validate_untrusted_for_stb(b) && sfnt_untrusted_glyphs_ok(b)
        }
        Some(TAG_OTTO) => sfnt_validate_for_stb(b, 0) && sfnt_untrusted_cff_ok(b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// A one-contour glyph of `n` points, each on the curve and none moving, whose header box is `w` × `h` units.
    fn outline_glyph(n: usize, w: i16, h: i16) -> Vec<u8> {
        let mut g = vec![0u8; 10];
        g[0..2].copy_from_slice(&1i16.to_be_bytes());
        g[6..8].copy_from_slice(&w.to_be_bytes());
        g[8..10].copy_from_slice(&h.to_be_bytes());
        g.extend_from_slice(&((n - 1) as u16).to_be_bytes());
        g.extend_from_slice(&[0, 0]);
        let mut left = n;
        while left > 0 {
            let run = left.min(256);
            g.push(0x01 | 0x10 | 0x20 | if run > 1 { 0x08 } else { 0 });
            if run > 1 {
                g.push((run - 1) as u8);
            }
            left -= run;
        }
        g
    }

    #[test]
    fn sfnt_untrusted_glyph_budget() {
        let font = |glyphs: &[Vec<u8>]| build_ttf(glyphs, &empty_cmap());
        let cap = MAX_UNTRUSTED_GLYPH_POINTS as usize;
        let ok = font(&[outline_glyph(cap, 1000, 1000)]);
        assert!(sfnt_validate_for_stb(&ok, 0) && sfnt_validate_untrusted_font(&ok));
        assert_eq!(sfnt_glyph_points(&ok, 0, 0), MAX_UNTRUSTED_GLYPH_POINTS);
        assert_eq!(sfnt_glyph_points(&ok, 0, 5), u32::MAX);
        // one point over: the structure passes, the budget does not, and a local font keeps the looser check
        let heavy = font(&[outline_glyph(cap + 1, 1000, 1000)]);
        assert!(sfnt_validate_untrusted_for_stb(&heavy) && !sfnt_validate_untrusted_font(&heavy));
        assert!(sfnt_validate_for_stb(&heavy, 0));
        // a composite whose parts fit alone but not together
        let parts = font(&[outline_glyph(5000, 1000, 1000), compound_glyph(&[0, 0])]);
        assert!(sfnt_validate_untrusted_for_stb(&parts) && !sfnt_validate_untrusted_font(&parts));
        assert_eq!(sfnt_glyph_points(&parts, 0, 1), 10000);
        // a box past MAX_UNTRUSTED_GLYPH_LINES line heights (build_ttf's line is 1000 units), wide or tall
        let reach = (1000 * MAX_UNTRUSTED_GLYPH_LINES) as i16;
        assert!(sfnt_validate_untrusted_font(&font(&[outline_glyph(4, reach, reach)])));
        for (w, h) in [(reach + 1, 100), (100, reach + 1)] {
            let big = font(&[outline_glyph(4, w, h)]);
            assert!(sfnt_validate_untrusted_for_stb(&big) && !sfnt_validate_untrusted_font(&big));
        }
        // the whole font: every glyph at the cap, one glyph past MAX_UNTRUSTED_FONT_POINTS
        let n = (MAX_UNTRUSTED_FONT_POINTS / MAX_UNTRUSTED_GLYPH_POINTS as u64) as usize;
        let glyph = outline_glyph(cap, 1000, 1000);
        assert!(sfnt_validate_untrusted_font(&font(&vec![glyph.clone(); n])));
        assert!(!sfnt_validate_untrusted_font(&font(&vec![glyph; n + 1])));
    }

    #[test]
    fn gvar_points_and_deltas_roundtrip() {
        // Count = 0 -> all points
        let (all, next, pts) = decode_gvar_points(&[0], 0).unwrap();
        assert!(all);
        assert_eq!(next, 1);
        assert!(pts.is_empty());

        // Count = 3, byte run of 3 deltas: +2, +3, +5 -> [2, 5, 10]
        let (all, next, pts) = decode_gvar_points(&[3, 2, 2, 3, 5], 0).unwrap();
        assert!(!all);
        assert_eq!(next, 5);
        assert_eq!(pts, vec![2, 5, 10]);

        // Deltas: 2 zeros (0x81), 1 i8 (-5 = 0xFB), 1 i16 (300 = 0x012C)
        let (next, ds) = decode_gvar_deltas(&[0x81, 0x00, 0xFB, 0x40, 0x01, 0x2C], 0, 4).unwrap();
        assert_eq!(next, 6);
        assert_eq!(ds, vec![0, 0, -5, 300]);

        // Truncated rejected cleanly
        assert!(decode_gvar_points(&[0x80], 0).is_none());
        assert!(decode_gvar_deltas(&[0x40, 0x01], 0, 1).is_none());
    }

    #[test]
    fn sfnt_checksum_and_header() {
        assert_eq!(sfnt_table_checksum(&[0x01, 0x02, 0x03, 0x04, 0x05]), 0x0602_0304);
        let p = sfnt_header_params(12);
        assert_eq!(p.search_range, 8 * 16);
        assert_eq!(p.entry_selector, 3);
        assert_eq!(p.range_shift, 4 * 16);
    }

    #[test]
    fn decode_simple_glyph_rejects_non_monotonic_ends() {
        // 10-byte glyph header + 2 contours with ends [5, 2] (non-monotonic)
        let mut g = vec![0u8; 20];
        g[10..12].copy_from_slice(&5u16.to_be_bytes());
        g[12..14].copy_from_slice(&2u16.to_be_bytes());
        assert!(decode_simple_glyph(&g, 0, 2).is_none());
    }

    #[test]
    fn sfnt_validate_for_stb_accepts_minimal_valid_and_rejects_corrupt() {
        fn build_minimal_ttf(units_per_em: u16, ascent: i16, descent: i16, loca_end_override: Option<u32>) -> Vec<u8> {
            let mut head = vec![0u8; 54];
            head[18..20].copy_from_slice(&units_per_em.to_be_bytes());
            head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long loca
            let mut hhea = vec![0u8; 36];
            hhea[4..6].copy_from_slice(&ascent.to_be_bytes());
            hhea[6..8].copy_from_slice(&descent.to_be_bytes());
            hhea[34..36].copy_from_slice(&1u16.to_be_bytes()); // 1 hmetric
            let mut maxp = vec![0u8; 6];
            maxp[4..6].copy_from_slice(&1u16.to_be_bytes()); // 1 glyph
            let hmtx = vec![0u8; 4];
            let cmap = empty_cmap();
            let glyf = vec![0u8; 16];
            let mut loca = vec![0u8; 8];
            let end = loca_end_override.unwrap_or(0);
            loca[4..8].copy_from_slice(&end.to_be_bytes());
            let tables: &[(u32, &[u8])] = &[
                (TAG_CMAP, &cmap),
                (TAG_GLYF, &glyf),
                (TAG_HEAD, &head),
                (TAG_HHEA, &hhea),
                (TAG_HMTX, &hmtx),
                (TAG_LOCA, &loca),
                (TAG_MAXP, &maxp),
            ];
            let n = tables.len();
            let mut out = vec![0u8; 12 + n * 16];
            out[0..4].copy_from_slice(&TAG_TRUETYPE.to_be_bytes());
            out[4..6].copy_from_slice(&(n as u16).to_be_bytes());
            for (i, &(tag, data)) in tables.iter().enumerate() {
                let off = out.len() as u32;
                let rec = 12 + i * 16;
                out[rec..rec + 4].copy_from_slice(&tag.to_be_bytes());
                out[rec + 8..rec + 12].copy_from_slice(&off.to_be_bytes());
                out[rec + 12..rec + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
                out.extend_from_slice(data);
            }
            out
        }

        assert!(sfnt_validate_for_stb(&build_minimal_ttf(1000, 800, -200, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(0, 800, -200, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(1000, 100, 100, None), 0));
        assert!(!sfnt_validate_for_stb(&build_minimal_ttf(1000, 800, -200, Some(999)), 0));
        assert!(!sfnt_validate_for_stb(&[], 0));
        // the step that refused is named, and only a glyph step names a glyph
        assert_eq!(sfnt_stb_refusal(&build_minimal_ttf(1000, 800, -200, None), 0), 0);
        assert_eq!(sfnt_stb_refusal(&[], 0), REFUSED_SIZE);
        // a server's font keeps the smaller ceiling: a file between the two is past its size step, yet never untrusted-valid
        let big = vec![0u8; MAX_UNTRUSTED_FONT_BYTES + 1];
        assert!(sfnt_stb_refusal(&big, 0) != REFUSED_SIZE && !sfnt_validate_untrusted_font(&big));
        assert_eq!(sfnt_stb_refusal(&vec![0u8; MAX_FONT_BYTES + 1], 0), REFUSED_SIZE);
        assert_eq!(sfnt_stb_refusal(&build_minimal_ttf(0, 800, -200, None), 0), REFUSED_HEAD_UNITS);
        assert_eq!(sfnt_stb_refusal(&build_minimal_ttf(1000, 100, 100, None), 0), REFUSED_HHEA_METRICS);
        let range = sfnt_stb_refusal(&build_minimal_ttf(1000, 800, -200, Some(999)), 0);
        assert_eq!((range, sfnt_refusal_glyph(range)), (REFUSED_GLYPH_RANGE, 0));
        assert_eq!(sfnt_refusal_glyph(REFUSED_HEAD_UNITS), -1);
        assert_eq!(sfnt_refusal_glyph(REFUSED_COMPOUND_NEST), -1);
        assert_eq!(sfnt_refusal_text(REFUSED_SIMPLE_LONE + 7 * 256), sfnt_refusal_text(REFUSED_SIMPLE_LONE));
        for step in 1..=REFUSED_COMPOUND_NEST {
            assert!(!sfnt_refusal_text(step).is_empty(), "step {step} has words");
        }
        assert!(sfnt_refusal_text(0).is_empty() && sfnt_refusal_text(REFUSED_COMPOUND_NEST + 1).is_empty());
    }
    /// A TrueType font of `glyphs` (each one's `glyf` bytes) with `cmap` as its character map.
    fn build_ttf(glyphs: &[Vec<u8>], cmap: &[u8]) -> Vec<u8> {
        let n = glyphs.len();
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&1i16.to_be_bytes()); // long loca
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&(n as u16).to_be_bytes());
        let hmtx = vec![0u8; 4 + (n - 1) * 2];
        let mut glyf = Vec::new();
        let mut loca = Vec::new();
        for g in glyphs {
            loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
            glyf.extend_from_slice(g);
        }
        loca.extend_from_slice(&(glyf.len() as u32).to_be_bytes());
        let tables: &[(u32, &[u8])] = &[
            (TAG_CMAP, cmap),
            (TAG_GLYF, &glyf),
            (TAG_HEAD, &head),
            (TAG_HHEA, &hhea),
            (TAG_HMTX, &hmtx),
            (TAG_LOCA, &loca),
            (TAG_MAXP, &maxp),
        ];
        let mut out = vec![0u8; 12 + tables.len() * 16];
        out[0..4].copy_from_slice(&TAG_TRUETYPE.to_be_bytes());
        out[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
        for (i, &(tag, data)) in tables.iter().enumerate() {
            let off = out.len() as u32;
            let rec = 12 + i * 16;
            out[rec..rec + 4].copy_from_slice(&tag.to_be_bytes());
            out[rec + 8..rec + 12].copy_from_slice(&off.to_be_bytes());
            out[rec + 12..rec + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    /// A glyph with no contours: the 10-byte header alone.
    fn simple_glyph() -> Vec<u8> {
        vec![0u8; 10]
    }

    /// A compound glyph listing `parts`, each with two one-byte offsets.
    fn compound_glyph(parts: &[u16]) -> Vec<u8> {
        let mut g = vec![0u8; 10];
        g[0..2].copy_from_slice(&(-1i16).to_be_bytes());
        for (i, &p) in parts.iter().enumerate() {
            let flags = ARGS_XY | if i + 1 < parts.len() { MORE } else { 0 };
            g.extend_from_slice(&flags.to_be_bytes());
            g.extend_from_slice(&p.to_be_bytes());
            g.extend_from_slice(&[0, 0]);
        }
        g
    }

    /// A `cmap` holding the one subtable `sub`, as a Windows Unicode BMP record.
    fn cmap_with(sub: &[u8]) -> Vec<u8> {
        let mut c = vec![0u8, 0, 0, 1, 0, 3, 0, 1, 0, 0, 0, 12];
        c.extend_from_slice(sub);
        c
    }

    /// A format 4 subtable of one segment `start..=end` and the closing U+FFFF one.
    fn cmap_format4(start: u16, end: u16, delta: u16, search_range: u16, range_shift: u16) -> Vec<u8> {
        let mut s = Vec::new();
        for v in [4u16, 32, 0, 4, search_range, 1, range_shift] {
            s.extend_from_slice(&v.to_be_bytes());
        }
        for v in [end, 0xFFFF, 0, start, 0xFFFF, delta, 1, 0, 0] {
            s.extend_from_slice(&v.to_be_bytes());
        }
        s
    }

    /// A `cmap` stb_truetype accepts that maps nothing: one format 6 subtable with no entries.
    fn empty_cmap() -> Vec<u8> {
        cmap_with(&[0, 6, 0, 10, 0, 0, 0, 0, 0, 0])
    }

    #[test]
    fn sfnt_validate_refuses_fonts_stb_setup_fails_on() {
        // a table recorded at offset 0, which stb_truetype reads as absent
        let good = build_ttf(&[simple_glyph()], &empty_cmap());
        assert!(sfnt_validate_for_stb(&good, 0));
        let tables = u16::from_be_bytes([good[4], good[5]]) as usize;
        for i in 0..tables {
            let mut bad = good.clone();
            bad[12 + i * 16 + 8..12 + i * 16 + 12].copy_from_slice(&0u32.to_be_bytes());
            bad[12 + i * 16 + 12..12 + i * 16 + 16].copy_from_slice(&4u32.to_be_bytes());
            assert!(!sfnt_validate_for_stb(&bad, 0), "table {i} at offset 0");
        }
        // no cmap record, and only a Windows Symbol one: stb_truetype picks neither
        assert!(!sfnt_validate_for_stb(&build_ttf(&[simple_glyph()], &[0, 0, 0, 0]), 0));
        let mut symbol = empty_cmap();
        symbol[7] = 0;
        assert!(!sfnt_validate_for_stb(&build_ttf(&[simple_glyph()], &symbol), 0));
        // a Unicode-platform record and a Windows full-Unicode one are both picked
        let mut unicode = empty_cmap();
        unicode[5] = 0;
        unicode[7] = 3;
        assert!(sfnt_validate_for_stb(&build_ttf(&[simple_glyph()], &unicode), 0));
        let mut full = empty_cmap();
        full[7] = 10;
        assert!(sfnt_validate_for_stb(&build_ttf(&[simple_glyph()], &full), 0));
    }

    #[test]
    fn sfnt_validate_refuses_compound_glyph_cycles_and_deep_nesting() {
        // glyph 1 lists glyph 0: fine
        assert!(sfnt_validate_for_stb(&build_ttf(&[simple_glyph(), compound_glyph(&[0, 0])], &empty_cmap()), 0));
        // a glyph that lists itself, and two that list each other
        assert!(!sfnt_validate_for_stb(&build_ttf(&[compound_glyph(&[0])], &empty_cmap()), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&[compound_glyph(&[1]), compound_glyph(&[0])], &empty_cmap()), 0));
        // a chain: glyph k lists glyph k - 1. MAX_COMPOSITE_DEPTH levels pass, one more does not; the order
        // of the glyphs in the file does not matter.
        let chain = |levels: usize, reversed: bool| {
            let mut glyphs = vec![simple_glyph()];
            for k in 1..=levels {
                glyphs.push(compound_glyph(&[(k - 1) as u16]));
            }
            if reversed {
                let n = glyphs.len();
                glyphs = (0..n).map(|k| if k + 1 == n { simple_glyph() } else { compound_glyph(&[(k + 1) as u16]) }).collect();
            }
            build_ttf(&glyphs, &empty_cmap())
        };
        assert!(sfnt_validate_for_stb(&chain(MAX_COMPOSITE_DEPTH, false), 0));
        assert!(sfnt_validate_for_stb(&chain(MAX_COMPOSITE_DEPTH, true), 0));
        assert!(!sfnt_validate_for_stb(&chain(MAX_COMPOSITE_DEPTH + 1, false), 0));
        assert!(!sfnt_validate_for_stb(&chain(MAX_COMPOSITE_DEPTH + 1, true), 0));
        // fan-out: each level lists the one below 64 times, so three levels expand past MAX_EXPANDED_PARTS
        let wide = |levels: usize| {
            let mut glyphs = vec![simple_glyph()];
            for k in 1..=levels {
                glyphs.push(compound_glyph(&[(k - 1) as u16; 64]));
            }
            build_ttf(&glyphs, &empty_cmap())
        };
        assert!(sfnt_validate_for_stb(&wide(1), 0));
        assert!(!sfnt_validate_for_stb(&wide(3), 0));
    }

    #[test]
    fn sfnt_validate_refuses_cmap_glyphs_the_font_lacks() {
        let two = [simple_glyph(), simple_glyph()];
        // format 4: 'A' -> glyph 1, canonical search fields for two segments
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&cmap_format4(65, 65, 1u16.wrapping_sub(65), 4, 0))), 0));
        // 'A' -> glyph 2 of a two-glyph font
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&cmap_format4(65, 65, 2u16.wrapping_sub(65), 4, 0))), 0));
        // a run that wraps past glyph 65535
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&cmap_format4(65, 66, 0xFFFFu16.wrapping_sub(65), 4, 0))), 0));
        // search fields that walk the binary search past the two segments
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&cmap_format4(65, 65, 1u16.wrapping_sub(65), 0xFFFE, 0xFFFE))), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&cmap_format4(65, 65, 1u16.wrapping_sub(65), 4, 2))), 0));
        // a glyph-id array read that leaves the file
        let mut far = cmap_format4(65, 65, 0, 4, 0);
        far[28..30].copy_from_slice(&0xFFF0u16.to_be_bytes()); // first segment's idRangeOffset
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&far)), 0));
        // format 6: first code 65, one entry
        let format6 = |glyph: u16| {
            let mut s = Vec::new();
            for v in [6u16, 12, 0, 65, 1, glyph] {
                s.extend_from_slice(&v.to_be_bytes());
            }
            s
        };
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format6(1))), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format6(2))), 0));
        // format 12: one group 65..=66 from `glyph`
        let format12 = |glyph: u32| {
            let mut s = vec![0u8, 12, 0, 0];
            for v in [28u32, 0, 1, 65, 66, glyph] {
                s.extend_from_slice(&v.to_be_bytes());
            }
            s
        };
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format12(0))), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format12(1))), 0));
        // format 0: 256 glyph bytes
        let format0 = |glyph: u8| {
            let mut s = vec![0u8, 0, 1, 6, 0, 0];
            s.extend_from_slice(&[0u8; 256]);
            s[6 + 65] = glyph;
            s
        };
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format0(1))), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&format0(2))), 0));
        // more encoding records than MAX_CMAP_RECORDS
        let mut many = vec![0u8; 4 + (MAX_CMAP_RECORDS + 1) * 8 + 2];
        many[2..4].copy_from_slice(&((MAX_CMAP_RECORDS + 1) as u16).to_be_bytes());
        for r in 0..=MAX_CMAP_RECORDS {
            let at = (many.len() - 2) as u32;
            many[4 + r * 8 + 4..4 + r * 8 + 8].copy_from_slice(&at.to_be_bytes());
        }
        many[4 + (MAX_CMAP_RECORDS + 1) * 8 + 1] = 99; // an unknown format
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &many), 0));
    }

    #[test]
    fn sfnt_validate_refuses_a_closing_lone_off_curve_point() {
        // one contour of one point: header, end point 0, no instructions, the flag byte, x and y words
        let lone = |flags: u8| {
            let mut g = vec![0u8; 10];
            g[1] = 1;
            g.extend_from_slice(&[0, 0, 0, 0, flags, 0, 0, 0, 0]);
            g
        };
        assert!(sfnt_validate_for_stb(&build_ttf(&[lone(1)], &empty_cmap()), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&[lone(0)], &empty_cmap()), 0));
        let second = sfnt_stb_refusal(&build_ttf(&[lone(1), lone(0)], &empty_cmap()), 0);
        assert_eq!((second % 256, sfnt_refusal_glyph(second)), (REFUSED_SIMPLE_LONE, 1));
        // The UI bake's check passes that glyph while its box is all zero, as Microsoft's fonts make their spaces
        // (Calibri glyph 1408, SimSun's space), and nothing else: not with a box, not under a compound glyph.
        let blank = build_ttf(&[lone(1), lone(0)], &empty_cmap());
        assert_eq!(sfnt_local_stb_refusal(&blank, 0), 0);
        assert!(!sfnt_validate_for_stb(&blank, 0));
        let mut boxed = lone(0);
        boxed[7] = 1;
        let boxed = sfnt_local_stb_refusal(&build_ttf(&[lone(1), boxed], &empty_cmap()), 0);
        assert_eq!((boxed % 256, sfnt_refusal_glyph(boxed)), (REFUSED_SIMPLE_LONE, 1));
        let built_on = build_ttf(&[lone(0), compound_glyph(&[0])], &empty_cmap());
        assert_eq!(sfnt_local_stb_refusal(&built_on, 0), REFUSED_COMPOUND_NEST);
        assert_eq!(sfnt_local_stb_refusal(&build_ttf(&[lone(1), compound_glyph(&[0])], &empty_cmap()), 0), 0);
        // two contours, the second the lone last point: on-curve passes, off-curve does not
        let pair = |flags: u8| {
            let mut g = vec![0u8; 10];
            g[1] = 2;
            g.extend_from_slice(&[0, 0, 0, 1, 0, 0, 1, flags, 0, 0, 0, 0, 0, 0, 0, 0]);
            g
        };
        assert!(sfnt_validate_for_stb(&build_ttf(&[pair(1)], &empty_cmap()), 0));
        assert!(!sfnt_validate_for_stb(&build_ttf(&[pair(0)], &empty_cmap()), 0));
    }

    #[test]
    fn sfnt_validate_collections_and_untrusted_bytes() {
        let font = build_ttf(&[simple_glyph()], &empty_cmap());
        // The font inside a collection: its table offsets move by the collection header's 16 bytes.
        let collection = |version: u32, count: u32| {
            let mut inner = font.clone();
            let tables = u16::from_be_bytes([inner[4], inner[5]]) as usize;
            for i in 0..tables {
                let at = 12 + i * 16 + 8;
                let off = u32::from_be_bytes([inner[at], inner[at + 1], inner[at + 2], inner[at + 3]]) + 16;
                inner[at..at + 4].copy_from_slice(&off.to_be_bytes());
            }
            let mut out = Vec::new();
            for v in [TAG_TTCF, version, count, 16] {
                out.extend_from_slice(&v.to_be_bytes());
            }
            out.extend_from_slice(&inner);
            out
        };
        assert!(sfnt_validate_for_stb(&collection(0x0001_0000, 1), 0));
        assert!(sfnt_validate_for_stb(&collection(0x0002_0000, 1), 0));
        assert!(!sfnt_validate_for_stb(&collection(0x0003_0000, 1), 0));
        assert!(!sfnt_validate_for_stb(&collection(0x0001_0000, 0), 0));
        assert!(!sfnt_validate_for_stb(&collection(0x0001_0000, 0x8000_0000), 0));
        assert!(!sfnt_validate_for_stb(&collection(0x0001_0000, 1), 1));

        assert!(sfnt_validate_untrusted_for_stb(&font));
        assert!(!sfnt_validate_untrusted_for_stb(&collection(0x0001_0000, 1)));
        let mut otto = font.clone();
        otto[0..4].copy_from_slice(&TAG_OTTO.to_be_bytes());
        assert!(!sfnt_validate_untrusted_for_stb(&otto));
        assert!(!sfnt_validate_untrusted_for_stb(&[]));
    }

    fn cff_encode_index(items: &[&[u8]]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&(items.len() as u16).to_be_bytes());
        if items.is_empty() {
            return out;
        }
        out.push(4); // offSize = 4
        let mut off: u32 = 1;
        out.extend_from_slice(&off.to_be_bytes());
        for it in items {
            off += it.len() as u32;
            out.extend_from_slice(&off.to_be_bytes());
        }
        for it in items {
            out.extend_from_slice(it);
        }
        out
    }

    fn cff_dict_int_bytes(v: i32) -> Vec<u8> {
        let mut out = vec![29u8];
        out.extend_from_slice(&v.to_be_bytes());
        out
    }

    fn build_otto_with_cff(num_glyphs: usize, cff: &[u8], extra_glyf: Option<&[u8]>) -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        head[50..52].copy_from_slice(&1i16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
        hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
        hhea[34..36].copy_from_slice(&1u16.to_be_bytes());
        let mut maxp = vec![0u8; 6];
        maxp[4..6].copy_from_slice(&(num_glyphs as u16).to_be_bytes());
        let hmtx = vec![0u8; 4 + (num_glyphs - 1) * 2];
        let cmap = empty_cmap();
        let mut tables: Vec<(u32, &[u8])> = vec![
            (TAG_CFF, cff),
            (TAG_CMAP, &cmap),
            (TAG_HEAD, &head),
            (TAG_HHEA, &hhea),
            (TAG_HMTX, &hmtx),
            (TAG_MAXP, &maxp),
        ];
        if let Some(g) = extra_glyf {
            tables.push((TAG_GLYF, g));
        }
        let mut out = vec![0u8; 12 + tables.len() * 16];
        out[0..4].copy_from_slice(&TAG_OTTO.to_be_bytes());
        out[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
        for (i, &(tag, data)) in tables.iter().enumerate() {
            let off = out.len() as u32;
            let rec = 12 + i * 16;
            out[rec..rec + 4].copy_from_slice(&tag.to_be_bytes());
            out[rec + 8..rec + 12].copy_from_slice(&off.to_be_bytes());
            out[rec + 12..rec + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    fn build_simple_cff(charstrings: &[&[u8]], gsubrs: &[&[u8]], lsubrs: &[&[u8]]) -> Vec<u8> {
        let header = [1u8, 0, 4, 4];
        let name_idx = cff_encode_index(&[b"TestOTF"]);
        let str_idx = cff_encode_index(&[]);
        let gsubr_idx = cff_encode_index(gsubrs);
        let cs_idx = cff_encode_index(charstrings);

        // Private DICT + optional Local Subrs
        let lsubr_idx = cff_encode_index(lsubrs);
        let mut priv_dict = Vec::new();
        if !lsubrs.is_empty() {
            // subrs offset relative to start of Private DICT = priv_dict.len() (6 bytes: 5-byte int + 1-byte op 19)
            priv_dict.extend_from_slice(&cff_dict_int_bytes(6));
            priv_dict.push(19);
        }

        // Fixed-size Top DICT: charstrings (5+1) + private (5+5+1) = 17 bytes
        let top_dict_len = if !priv_dict.is_empty() { 17 } else { 6 };
        let top_idx_len = 2 + 1 + 2 * 4 + top_dict_len;
        let cs_off = header.len() + name_idx.len() + top_idx_len + str_idx.len() + gsubr_idx.len();
        let priv_off = cs_off + cs_idx.len();

        let mut top_dict = Vec::new();
        top_dict.extend_from_slice(&cff_dict_int_bytes(cs_off as i32));
        top_dict.push(17);
        if !priv_dict.is_empty() {
            top_dict.extend_from_slice(&cff_dict_int_bytes(priv_dict.len() as i32));
            top_dict.extend_from_slice(&cff_dict_int_bytes(priv_off as i32));
            top_dict.push(18);
        }
        assert_eq!(top_dict.len(), top_dict_len);
        let top_idx = cff_encode_index(&[&top_dict]);
        assert_eq!(top_idx.len(), top_idx_len);

        let mut cff = Vec::new();
        cff.extend_from_slice(&header);
        cff.extend_from_slice(&name_idx);
        cff.extend_from_slice(&top_idx);
        cff.extend_from_slice(&str_idx);
        cff.extend_from_slice(&gsubr_idx);
        assert_eq!(cff.len(), cs_off);
        cff.extend_from_slice(&cs_idx);
        assert_eq!(cff.len(), priv_off);
        cff.extend_from_slice(&priv_dict);
        if !lsubrs.is_empty() {
            cff.extend_from_slice(&lsubr_idx);
        }
        cff
    }

    #[test]
    fn sfnt_validate_accepts_valid_otto_cff_and_rejects_malformed_cff() {
        // Simple rectangle glyph: rmoveto(0,0), hlineto(100), vlineto(100), hlineto(-100), endchar
        let rect: Vec<u8> = vec![
            139, 139, 21, // rmoveto(0, 0)
            239, 6,       // hlineto(100)
            239, 7,       // vlineto(100)
            39, 6,        // hlineto(-100)
            14,           // endchar
        ];
        // Glyph calling global subr 0 (-107 biased) which calls local subr 0 (-107 biased)
        let call_glyph: Vec<u8> = vec![32, 29, 14]; // push -107, callgsubr, endchar
        let gsubr0: Vec<u8> = vec![32, 10, 11];     // push -107, callsubr, return
        let lsubr0: Vec<u8> = vec![139, 139, 21, 239, 6, 11]; // rmoveto(0,0), hlineto(100), return

        let cff = build_simple_cff(&[&[14], &rect, &call_glyph], &[&gsubr0], &[&lsubr0]);
        let otto = build_otto_with_cff(3, &cff, None);
        assert!(sfnt_validate_for_stb(&otto, 0));
        // Verus-only TrueType helper refuses OTTO; full untrusted validator accepts validated OTTO/CFF v1.
        assert!(!sfnt_validate_untrusted_for_stb(&otto));
        assert!(sfnt_validate_untrusted_font(&otto));
        assert_eq!(sfnt_glyph_points(&otto, 0, 0), 0);
        assert_eq!(sfnt_glyph_points(&otto, 0, 1), 5); // moveto + 3 linetos + closing edge
        assert_eq!(sfnt_glyph_points(&otto, 0, 2), 3); // moveto + hlineto + closing edge

        // Smuggled glyf table inside an OTTO font must be refused so stb_truetype cannot take the glyf path.
        let smuggled = build_otto_with_cff(3, &cff, Some(&[0u8; 16]));
        assert!(!sfnt_validate_for_stb(&smuggled, 0));
        assert!(!sfnt_validate_untrusted_font(&smuggled));

        // CFF version 2 header must be refused.
        let mut cff2 = cff.clone();
        cff2[0] = 2;
        let otto_cff2 = build_otto_with_cff(3, &cff2, None);
        assert!(!sfnt_validate_for_stb(&otto_cff2, 0));
        assert!(!sfnt_validate_untrusted_font(&otto_cff2));

        // Truncated CFF table must be refused by sfnt_validate_untrusted_font.
        let trunc_cff = &cff[..cff.len() - 4];
        let otto_trunc = build_otto_with_cff(3, trunc_cff, None);
        assert!(!sfnt_validate_untrusted_font(&otto_trunc));

        // Cyclic global subroutine (calls itself forever) must be refused (exceeds MAX_CFF_SUBR_DEPTH).
        let self_subr: Vec<u8> = vec![32, 29, 11];
        let cyclic_cff = build_simple_cff(&[&[32, 29, 14]], &[&self_subr], &[]);
        let otto_cyclic = build_otto_with_cff(1, &cyclic_cff, None);
        assert!(!sfnt_validate_untrusted_font(&otto_cyclic));

        // CharString missing endchar must be refused.
        let no_end_cff = build_simple_cff(&[&[139, 139, 21]], &[], &[]);
        let otto_no_end = build_otto_with_cff(1, &no_end_cff, None);
        assert!(!sfnt_validate_untrusted_font(&otto_no_end));

        // Glyph bounding box exceeding MAX_UNTRUSTED_GLYPH_LINES (32 * 1000 = 32000) must be refused.
        let huge_cs: Vec<u8> = vec![
            139, 139, 21,       // rmoveto(0, 0)
            28, 0x7F, 0xFF, 6,  // hlineto(32767) > 32000
            14,                 // endchar
        ];
        let huge_cff = build_simple_cff(&[&huge_cs], &[], &[]);
        let otto_huge = build_otto_with_cff(1, &huge_cff, None);
        assert!(sfnt_validate_for_stb(&otto_huge, 0));
        assert!(!sfnt_validate_untrusted_font(&otto_huge));

        // Absolute coordinate shift past reach via a single huge rmoveto must also be refused.
        let shifted_cs: Vec<u8> = vec![
            28, 0x7F, 0xFF, 139, 21, // rmoveto(32767, 0)
            239, 6,                  // hlineto(100)
            14,
        ];
        let shifted_cff = build_simple_cff(&[&shifted_cs], &[], &[]);
        assert!(!sfnt_validate_untrusted_font(&build_otto_with_cff(1, &shifted_cff, None)));

        // Security audit: DICT parser differentials and FDSelect/FDArray hardening.
        let mut dict_budget = MAX_CFF_DICT_BYTES;
        // 0x1c with high bit set (0x8000) must decode as unsigned +32768 (matching stbtt__cff_int), not -32768.
        let d_u16 = [28u8, 0x80, 0x00, 17];
        assert_eq!(parse_cff_dict(&d_u16, &mut dict_budget).unwrap().charstrings, Some(32768));
        // BCD real operand before Private (0x12) or CharStrings (0x11) must be refused.
        assert!(parse_cff_dict(&[30, 0x1f, 17], &mut dict_budget).is_none());
        assert!(parse_cff_dict(&[139, 30, 0x1f, 18], &mut dict_budget).is_none());
        // Missing operand on first CharStrings / Private operator followed by a duplicate must be refused.
        assert!(parse_cff_dict(&[17, 150, 17], &mut dict_budget).is_none());
        assert!(parse_cff_dict(&[150, 18, 150, 150, 18], &mut dict_budget).is_none());

        // FDSelect Format 3: valid single range [0..2) -> FD 0 passes; empty range [0..0) refused; OOB FD refused.
        let fds_ok = [3u8, 0, 1, 0, 0, 0, 0, 2];
        assert!(CffFdSelect::parse(&fds_ok, 2, 1).is_some());
        let fds_empty = [3u8, 0, 2, 0, 0, 0, 0, 0, 0, 0, 2];
        assert!(CffFdSelect::parse(&fds_empty, 2, 1).is_none());
        let fds_bad_fd = [3u8, 0, 1, 0, 0, 1, 0, 2];
        assert!(CffFdSelect::parse(&fds_bad_fd, 2, 1).is_none());

        // Overlapping DICT budget exhaustion refused.
        let mut tiny_budget = 4usize;
        assert!(parse_cff_dict(&[139, 139, 139, 139, 139], &mut tiny_budget).is_none());
    }

    #[test]
    fn sfnt_validate_ignores_unused_cmap_records_and_matches_format4_search() {
        let two = [simple_glyph(), simple_glyph()];

        // Legacy Mac Roman (platform 1, encoding 0) format 0 subtable mapping byte 0x80 -> glyph 200 (>= 2),
        // followed by a valid Windows Unicode BMP (platform 3, encoding 1) format 6 subtable.
        // stb_truetype only selects the Windows Unicode record and never reads platform 1.
        let mut mac_bad = vec![0u8, 0, 1, 6, 0, 0];
        mac_bad.extend_from_slice(&[0u8; 256]);
        mac_bad[6 + 0x80] = 200; // out of range for 2-glyph font
        let win_good: [u8; 12] = [0, 6, 0, 12, 0, 0, 0, 65, 0, 1, 0, 1];
        let mut cmap = vec![0u8, 0, 0, 2]; // version 0, 2 records
        // Record 0: platform 1, encoding 0 -> offset 20
        cmap.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 20]);
        // Record 1: platform 3, encoding 1 -> offset 20 + 262 = 282
        let win_off = (20 + mac_bad.len()) as u32;
        cmap.extend_from_slice(&[0, 3, 0, 1]);
        cmap.extend_from_slice(&win_off.to_be_bytes());
        cmap.extend_from_slice(&mac_bad);
        cmap.extend_from_slice(&win_good);
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap), 0));

        // Non-canonical format 4 with segCount = 3 (seg_x2 = 6), searchRange = 8, entrySelector = 1, rangeShift = 0:
        // stb_truetype halves sr once before the loop (sr0=4) and once in the 1 iteration (sr=2 -> +4 bytes),
        // ending at offset 4 < 6 (strictly inside the 3-segment array).
        let mut f4_3seg = Vec::new();
        for v in [4u16, 40, 0, 6, 8, 1, 0] {
            f4_3seg.extend_from_slice(&v.to_be_bytes());
        }
        // endCount[3], reservedPad, startCount[3], idDelta[3], idRangeOffset[3]
        for v in [
            65u16, 66, 0xFFFF, 0,
            65, 66, 0xFFFF,
            1u16.wrapping_sub(65), 1u16.wrapping_sub(66), 1,
            0, 0, 0,
        ] {
            f4_3seg.extend_from_slice(&v.to_be_bytes());
        }
        assert!(sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&f4_3seg)), 0));

        // Excessive entrySelector (> 32) is refused to bound stbtt_FindGlyphIndex loop work.
        let mut bad_sel = f4_3seg.clone();
        bad_sel[10..12].copy_from_slice(&100u16.to_be_bytes());
        assert!(!sfnt_validate_for_stb(&build_ttf(&two, &cmap_with(&bad_sel)), 0));
    }
}
