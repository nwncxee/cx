//! The sky engine's looks: named profiles every client holds without a server sending them, which `sky.look` and
//! `sky.blend` name like a profile that was sent. They are data, read from `cx_skylooks.2da`: CX carries its own copy
//! (`tools/sky/cx_skylooks.2da`, built into the binary), and a file of that name in the game's resources (a module, a
//! hak, the override folder or NWSync) replaces it whole. The look `default` is the schema defaults and is always held.
//!
//! The file is a 2DA V2.0 with one row per look. Its columns are `Label` (the look's id), `Description` (quoted
//! text) and any of the schema's profile fields, in any order. A cell is `****` (the field's default), a number, or a
//! vector's or array's numbers comma-joined with no spaces (`1,0.35,0.08`). A field's values follow the rules a
//! `sky.profile` line's do (the shared helpers here hold them): a known field the engine does not write, the right count
//! of numbers, each finite as an `f32` and inside the field's range.
//!
//! Nothing in a bad file stops the rest from loading. A bad column is ignored (an unknown name, a field the engine
//! writes, a second column for one field); a bad row is refused (the wrong cell count, a malformed, repeated or
//! `default` label, a bad description, any bad cell, a row past [`MAX_LOOKS`]). A file that is not a 2DA, or has no
//! `Label` or `Description` column, leaves only `default`. Each refusal names the file, the row and the column.
//! `tools/sky/gen.py` checks CX's copy with the same rules; the tests hold the two readers to one outcome.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::schema_gen::{FIELDS, SKY_FLOATS};
use super::{Field, Group, field};
use crate::alloy::sims::fluid_water::{next_2da_token, trim_ascii_ws};

/// The file's resref (`cx_skylooks.2da`, resource type 2DA).
pub const LOOKS_RESREF: &str = "cx_skylooks";
/// CX's own looks: `tools/sky/cx_skylooks.2da`, used while the game's resources hold no file of that name.
#[cfg(not(miri))]
pub const SHIPPED_LOOKS: &str = include_str!("../../../../../tools/sky/cx_skylooks.2da");
/// Under Miri one row stands in: the parser is safe code, and the whole file takes it half a minute interpreted.
#[cfg(miri)]
pub const SHIPPED_LOOKS: &str = "2DA V2.0\n\n   Label Description STARS\n0  plain \"A plain sky.\" 0\n";
/// The most looks a set holds, `default` included: `/sky looks` prints them all in chat.
pub const MAX_LOOKS: usize = 24;
/// The longest description, in characters.
pub const MAX_LOOK_DESC: usize = 200;
/// The look that is the schema defaults.
pub const DEFAULT_LOOK: &str = "default";
const DEFAULT_DESC: &str = "The schema defaults: a temperate blue day, a red dusk and a starry night. Any weather.";
/// The longest look id, in bytes: a profile id's limit.
const MAX_ID: usize = super::MAX_PROFILE_ID;

/// Where a set of looks came from.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum LooksFrom {
    /// CX's own file: the game's resources hold none.
    Cx,
    /// A file in the game's resources, which replaced CX's whole.
    Content,
}

impl LooksFrom {
    /// The file as a refusal or the status names it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn file(self) -> &'static str {
        match self {
            LooksFrom::Cx => "CX's cx_skylooks.2da",
            LooksFrom::Content => "the module's cx_skylooks.2da",
        }
    }
}

/// Why part of a looks file was refused. [`LookSet::outcome`] writes each as its word.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Fault {
    /// The file: the first line is not `2DA V2.0`, or there is no column line.
    Header,
    /// The file: no `Label` or no `Description` column.
    Columns,
    /// A column: no field of that name.
    Unknown,
    /// A column: a field the engine writes each frame.
    State,
    /// A column naming one already named, or a row repeating an earlier row's label.
    Twice,
    /// A row: not one cell per column.
    Cells,
    /// A row: its label is not 1..32 of a-z, 0-9 and _.
    Id,
    /// A row labelled `default`, which is the schema defaults.
    Default,
    /// A row: no description, or a longer one than [`MAX_LOOK_DESC`].
    Description,
    /// A cell: the wrong count of numbers for its field.
    Count,
    /// A cell: something that is not a number.
    Number,
    /// A cell: a number no `f32` holds.
    Finite,
    /// A cell: a number outside its field's range.
    Range,
    /// A row past [`MAX_LOOKS`].
    Cap,
}

impl Fault {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn word(self) -> &'static str {
        match self {
            Fault::Header => "header",
            Fault::Columns => "columns",
            Fault::Unknown => "unknown",
            Fault::State => "state",
            Fault::Twice => "twice",
            Fault::Cells => "cells",
            Fault::Id => "id",
            Fault::Default => "default",
            Fault::Description => "description",
            Fault::Count => "count",
            Fault::Number => "number",
            Fault::Finite => "finite",
            Fault::Range => "range",
            Fault::Cap => "cap",
        }
    }
}

/// One refused part of a looks file.
#[derive(Clone, Debug)]
pub struct Refusal {
    pub fault: Fault,
    /// The data row (0 is the first after the column line), for a row's refusal.
    pub row: Option<usize>,
    /// The column as the header writes it, for a column's refusal or a cell's.
    pub column: Option<String>,
    /// The whole reason, naming the file, the row and the column.
    pub reason: String,
}

/// One look: its id, its description, and the whole profile it draws.
pub struct Look {
    pub id: String,
    pub description: String,
    /// Every float of the block's profile fields, the defaults where the row says `****`.
    pub vals: Vec<f32>,
    /// The cells the row set, as (the field, its count of numbers), in column order.
    pub set: Vec<(&'static Field, usize)>,
}

/// The looks a client holds: `default` first, then the file's rows that were taken, in file order.
pub struct LookSet {
    looks: Vec<Look>,
    from: LooksFrom,
    refusals: Vec<Refusal>,
}

/// One column of the file.
#[derive(Copy, Clone)]
enum Column {
    Label,
    Description,
    Field(&'static Field),
    Ignored,
}

/// The schema defaults, packed: the profile `default` draws.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn packed_defaults() -> Vec<f32> {
    let mut defaults = alloc::vec![0.0f32; SKY_FLOATS];
    for f in FIELDS.iter() {
        defaults[f.offset..f.offset + f.width].copy_from_slice(f.defaults);
    }
    defaults
}

/// Whether a profile or a look may set `f`: the engine writes the state fields itself.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn writable(f: &Field) -> bool {
    f.group != Group::State
}

/// Whether `n` numbers are what `f` takes: an array 1..its width, a scalar or vector exactly its width.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn count_fits(f: &Field, n: usize) -> bool {
    if f.array { n >= 1 && n <= f.width } else { n == f.width }
}

/// What `f` takes, as a refusal says it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn takes(f: &Field) -> String {
    if f.array {
        format!("takes an array of 1..{} numbers", f.width)
    } else if f.width == 1 {
        String::from("takes a number")
    } else {
        format!("takes an array of {} numbers", f.width)
    }
}

/// `v` as the `f32` the block holds, or `None` when it is not finite there.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn to_f32(v: f64) -> Option<f32> {
    let x = v as f32;
    (v.is_finite() && x.is_finite()).then_some(x)
}

/// The first of `vals` outside `f`'s range, if any.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn outside(f: &Field, vals: &[f32]) -> Option<f32> {
    let (lo, hi) = f.range?;
    vals.iter().copied().find(|v| *v < lo || *v > hi)
}

/// A look's or a profile's id: 1..32 of a-z, 0-9 and _.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && id.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

/// A cell's number: an optional sign, digits with an optional point (or a point and digits), an optional exponent.
/// Nothing else (no `inf`, `nan`, hex or spaces), so CX's reader and gen.py's read the same numbers.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    i += int;
    let mut frac = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        frac = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        i += frac;
    }
    if int == 0 && frac == 0 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if exp == 0 {
            return None;
        }
        i += exp;
    }
    if i != b.len() {
        return None;
    }
    s.parse::<f64>().ok()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eq_ci(a: &[u8], b: &str) -> bool {
    a.eq_ignore_ascii_case(b.as_bytes())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

impl LookSet {
    /// Only `default`, as from `from`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn defaults_only(from: LooksFrom) -> Self {
        let default = Look {
            id: String::from(DEFAULT_LOOK),
            description: String::from(DEFAULT_DESC),
            vals: packed_defaults(),
            set: Vec::new(),
        };
        Self { looks: alloc::vec![default], from, refusals: Vec::new() }
    }

    /// CX's own looks.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn shipped() -> Self {
        Self::parse(SHIPPED_LOOKS.as_bytes(), LooksFrom::Cx)
    }

    /// The looks a `cx_skylooks.2da` holds, every refusal kept with its reason. Never fails: what cannot be
    /// read is refused and the rest loads.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn parse(bytes: &[u8], from: LooksFrom) -> Self {
        let mut set = Self::defaults_only(from);
        let file = from.file();
        let data = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let mut lines = data.split(|&b| b == b'\n').map(trim_ascii_ws).filter(|l| !l.is_empty());
        let head_ok = lines.next().is_some_and(|l| {
            let mut pos = 0;
            let a = next_2da_token(l, &mut pos);
            let b = next_2da_token(l, &mut pos);
            a == Some(b"2DA") && b == Some(b"V2.0") && next_2da_token(l, &mut pos).is_none()
        });
        let mut header = lines.next();
        if header.is_some_and(|l| l.len() >= 8 && eq_ci(&l[..8], "default:")) {
            header = lines.next();
        }
        let header = match (head_ok, header) {
            (true, Some(h)) => h,
            _ => {
                let why = if head_ok { "has no column line" } else { "does not start with 2DA V2.0" };
                set.refuse(Fault::Header, None, None, format!("{file} {why}; only the look default is held"));
                return set;
            }
        };
        // the columns: one per header token, each a role or ignored
        let mut cols: Vec<Column> = Vec::new();
        let mut pos = 0;
        while let Some(tok) = next_2da_token(header, &mut pos) {
            let name = text(tok);
            let found = field(&name);
            let taken = |c: &Column| match (c, found) {
                (Column::Label, _) => eq_ci(tok, "Label"),
                (Column::Description, _) => eq_ci(tok, "Description"),
                (Column::Field(f), Some(g)) => core::ptr::eq(*f, g),
                _ => false,
            };
            let col = if cols.iter().any(taken) {
                set.refuse(Fault::Twice, None, Some(&name), format!("{file} column {name}: a second {name} column; it is ignored"));
                Column::Ignored
            } else if eq_ci(tok, "Label") {
                Column::Label
            } else if eq_ci(tok, "Description") {
                Column::Description
            } else {
                match found {
                    Some(f) if writable(f) => Column::Field(f),
                    Some(f) => {
                        set.refuse(
                            Fault::State,
                            None,
                            Some(&name),
                            format!("{file} column {name}: the engine writes {} each frame, so a look cannot set it; the column is ignored", f.name),
                        );
                        Column::Ignored
                    }
                    None => {
                        set.refuse(
                            Fault::Unknown,
                            None,
                            Some(&name),
                            format!("{file} column {name}: no such field (the names are the field reference's); the column is ignored"),
                        );
                        Column::Ignored
                    }
                }
            };
            cols.push(col);
        }
        let label_col = cols.iter().position(|c| matches!(c, Column::Label));
        let desc_col = cols.iter().position(|c| matches!(c, Column::Description));
        let (Some(label_col), Some(desc_col)) = (label_col, desc_col) else {
            let missing = if label_col.is_none() { "Label" } else { "Description" };
            set.refuse(Fault::Columns, None, None, format!("{file} has no {missing} column; only the look default is held"));
            return set;
        };
        let mut names: Vec<String> = Vec::new();
        for (n, line) in lines.enumerate() {
            let mut pos = 0;
            // the first token is the row's index, which the game does not read either
            let _ = next_2da_token(line, &mut pos);
            let mut cells: Vec<&[u8]> = Vec::new();
            while let Some(tok) = next_2da_token(line, &mut pos) {
                cells.push(tok);
            }
            if let Err((fault, column, reason)) = set.row(&cols, &cells, label_col, desc_col, &mut names) {
                let column = column.map(|c| text(header_token(header, c)));
                let label = cells.get(label_col).map(|l| text(l)).unwrap_or_default();
                let at = match &column {
                    Some(c) => format!("row {n} ({label}) column {c}"),
                    None if label.is_empty() => format!("row {n}"),
                    None => format!("row {n} ({label})"),
                };
                set.refusals.push(Refusal { fault, row: Some(n), column, reason: format!("{file} {at}: {reason}") });
            }
        }
        set
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn refuse(&mut self, fault: Fault, row: Option<usize>, column: Option<&str>, reason: String) {
        self.refusals.push(Refusal { fault, row, column: column.map(String::from), reason });
    }

    /// One data row: taken into the set, or the fault, the column index it is in, and the reason.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn row(
        &mut self,
        cols: &[Column],
        cells: &[&[u8]],
        label_col: usize,
        desc_col: usize,
        names: &mut Vec<String>,
    ) -> Result<(), (Fault, Option<usize>, String)> {
        if cells.len() != cols.len() {
            return Err((
                Fault::Cells,
                None,
                format!("{} cells where the header has {} columns; the row is refused", cells.len(), cols.len()),
            ));
        }
        let id = text(cells[label_col]);
        if !valid_id(&id) {
            return Err((Fault::Id, None, format!("the label is not 1..{MAX_ID} of a-z, 0-9 and _; the row is refused")));
        }
        if id == DEFAULT_LOOK {
            return Err((
                Fault::Default,
                None,
                String::from("the look default is the schema defaults and cannot be restyled; name the row something else"),
            ));
        }
        if names.contains(&id) {
            return Err((Fault::Twice, None, format!("an earlier row is labelled {id}; the row is refused")));
        }
        names.push(id.clone());
        let desc = text(cells[desc_col]);
        if desc.is_empty() || desc == "****" || desc.chars().count() > MAX_LOOK_DESC {
            return Err((
                Fault::Description,
                Some(desc_col),
                format!("a description is quoted text of 1..{MAX_LOOK_DESC} characters; the row is refused"),
            ));
        }
        let mut vals = self.looks[0].vals.clone();
        let mut set = Vec::new();
        for (c, (col, cell)) in cols.iter().zip(cells.iter()).enumerate() {
            let Column::Field(f) = col else { continue };
            if *cell == b"****" {
                continue;
            }
            let cell = text(cell);
            let parts: Vec<&str> = cell.split(',').collect();
            if !count_fits(f, parts.len()) {
                return Err((
                    Fault::Count,
                    Some(c),
                    format!("{} {}, comma-joined; '{cell}' has {}; the row is refused", f.name, takes(f), parts.len()),
                ));
            }
            for (k, part) in parts.iter().enumerate() {
                let Some(v) = number(part) else {
                    return Err((Fault::Number, Some(c), format!("'{part}' is not a number; the row is refused")));
                };
                let Some(x) = to_f32(v) else {
                    return Err((Fault::Finite, Some(c), format!("{part} is not a finite f32; the row is refused")));
                };
                vals[f.offset + k] = x;
            }
            if let Some(v) = outside(f, &vals[f.offset..f.offset + parts.len()]) {
                let (lo, hi) = f.range.unwrap_or_default();
                return Err((Fault::Range, Some(c), format!("{} {v} is outside {lo}..{hi}; the row is refused", f.name)));
            }
            set.push((*f, parts.len()));
        }
        if self.looks.len() >= MAX_LOOKS {
            return Err((Fault::Cap, None, format!("the looks hold at most {MAX_LOOKS}, default included; the row is refused")));
        }
        self.looks.push(Look { id, description: desc, vals, set });
        Ok(())
    }

    /// Where the set came from.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn from(&self) -> LooksFrom {
        self.from
    }

    /// Every look, `default` first.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn looks(&self) -> &[Look] {
        &self.looks
    }

    /// What was refused, in file order: columns, then rows.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn refusals(&self) -> &[Refusal] {
        &self.refusals
    }

    /// The values look `id` draws (an exact, lowercase id).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get(&self, id: &str) -> Option<&[f32]> {
        self.looks.iter().find(|l| l.id == id).map(|l| &l.vals[..])
    }

    /// The id of the look `name` names, ASCII case ignored (chat lowercases what a player types anyway).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn find(&self, name: &str) -> Option<&str> {
        self.looks.iter().find(|l| l.id.eq_ignore_ascii_case(name)).map(|l| l.id.as_str())
    }

    /// Every id, comma-separated, for a refusal.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn ids(&self) -> String {
        let mut out = String::new();
        for l in self.looks.iter() {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(&l.id);
        }
        out
    }

    /// Where the looks came from and how many rows and columns were refused, for the status and the log.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn summary(&self) -> String {
        format!("{} look(s) from {}, {} refused", self.looks.len(), self.from.file(), self.refusals.len())
    }

    /// `/sky looks`' text: one line per look, its id and its description.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn list(&self) -> String {
        let mut out = String::new();
        for l in self.looks.iter() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&l.id);
            out.push_str(": ");
            out.push_str(&l.description);
        }
        out
    }

    /// The summary, then each refusal's reason, a line each: what the client logs when it reads the file.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn report(&self) -> String {
        let mut out = self.summary();
        for r in self.refusals.iter() {
            out.push('\n');
            out.push_str(&r.reason);
        }
        out
    }

    /// What the reader made of the file, one line per fact, so CX's reader and `tools/sky/gen.py`'s can be compared
    /// word for word: `file <fault>`, `column <name> <fault>`, `row <n> <fault> [<column>]`, then `look <id>`
    /// for each look taken (default aside) with a `cell <id> <FIELD> <bits>` line per cell it set, each `f32` as its bits
    /// in hex. Refusals come first, then the looks, each in file order.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn outcome(&self) -> String {
        let mut out = String::new();
        for r in self.refusals.iter() {
            let line = match (r.row, &r.column) {
                (None, None) => format!("file {}", r.fault.word()),
                (None, Some(c)) => format!("column {c} {}", r.fault.word()),
                (Some(n), None) => format!("row {n} {}", r.fault.word()),
                (Some(n), Some(c)) => format!("row {n} {} {c}", r.fault.word()),
            };
            out.push_str(&line);
            out.push('\n');
        }
        for l in self.looks.iter().skip(1) {
            out.push_str(&format!("look {}\n", l.id));
            for (f, n) in l.set.iter() {
                let mut bits = String::new();
                for (k, v) in l.vals[f.offset..f.offset + n].iter().enumerate() {
                    if k > 0 {
                        bits.push(',');
                    }
                    bits.push_str(&format!("{:08x}", v.to_bits()));
                }
                out.push_str(&format!("cell {} {} {bits}\n", l.id, f.name));
            }
        }
        out
    }
}

/// The header's `c`th token (the column a cell is under), as written.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn header_token(header: &[u8], c: usize) -> &[u8] {
    let mut pos = 0;
    let mut tok: &[u8] = b"";
    for _ in 0..=c {
        tok = next_2da_token(header, &mut pos).unwrap_or(b"");
    }
    tok
}
