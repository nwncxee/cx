//! `cx_materials.2da`: which material CX lays over the one a mesh has, told by the model, the part and the texture it is on.
//! The columns are `Model`, `Part`, `Texture` and `Material`, in any order.
//!
//! The bytes are untrusted, a server sends them: [`MAX_ROWS`] and [`MAX_MATERIALS`] bound what is kept and the work a row takes.

use alloc::vec::Vec;

use crate::alloy::sims::fluid_water::next_2da_token;

/// Rows kept of one file; those past it are left out and counted.
pub const MAX_ROWS: usize = 1 << 14;

/// Different materials one file can name, each of which is read when the table is: a row that names another is left out.
pub const MAX_MATERIALS: usize = 1 << 10;

/// The columns, in the order [`Row`] has its cells.
const COLUMNS: [&[u8]; 4] = [b"model", b"part", b"texture", b"material"];

/// The whole of a cell that says nothing.
const BLANK: &[u8] = b"****";

/// Which names a selector takes, case aside.
#[derive(Debug, PartialEq, Eq)]
enum Names {
    Any,
    One(Vec<u8>),
    /// Those that start so.
    Prefix(Vec<u8>),
}

impl Names {
    fn of(cell: &[u8]) -> Names {
        match cell {
            [] | b"*" => Names::Any,
            c if c == BLANK => Names::Any,
            [start @ .., b'*'] => Names::Prefix(start.to_vec()),
            c => Names::One(c.to_vec()),
        }
    }

    fn takes(&self, name: &[u16]) -> bool {
        match self {
            Names::Any => true,
            Names::One(n) => n.len() == name.len() && starts(name, n),
            Names::Prefix(n) => starts(name, n),
        }
    }
}

/// Does `name`, UTF-16 as C# keeps it, start with `with`, whose bytes are characters of their own?
fn starts(name: &[u16], with: &[u8]) -> bool {
    let lower = |c: u16| if (0x41..=0x5a).contains(&c) { c + 32 } else { c };
    name.len() >= with.len() && name.iter().zip(with).all(|(&a, &b)| lower(a) == lower(b as u16))
}

#[derive(Debug)]
struct Row {
    model: Names,
    part: Names,
    texture: Names,
    /// Its place among [`Rows::materials`], from 1; [`Laid::Without`] is 0.
    material: u32,
}

/// What the table says of a mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Laid {
    /// No row is about it.
    Not,
    /// It draws by its own material without the words of glass.
    Without,
    /// This one of [`Rows::material`] lies over its own.
    Over(u32),
}

impl Laid {
    /// As C# has it: -1, 0, and the material's place from 1.
    pub fn number(self) -> i32 {
        match self {
            Laid::Not => -1,
            Laid::Without => 0,
            Laid::Over(k) => k as i32 + 1,
        }
    }
}

/// A parsed table.
#[derive(Default, Debug)]
pub struct Rows {
    rows: Vec<Row>,
    /// Each material once, as first written.
    materials: Vec<Vec<u8>>,
    /// Rows left out: no model and no texture, no material cell, or past [`MAX_ROWS`].
    pub dropped: u32,
    /// The line of the file the first of them is on, from 1.
    pub first_dropped: u32,
    /// The file has no `Material` column, or neither `Model` nor `Texture`: no row of it counts.
    pub no_columns: bool,
}

impl Rows {
    pub fn parse(file: &[u8]) -> Rows {
        let mut t = Rows::default();
        let file = file.strip_prefix(b"\xef\xbb\xbf").unwrap_or(file);
        let mut lines = file.split(|&b| b == b'\n').enumerate().filter(|(_, l)| next_2da_token(l, &mut 0).is_some()).skip(1).peekable();
        lines.next_if(|(_, l)| next_2da_token(l, &mut 0).is_some_and(|w| w.len() >= 8 && w[..8].eq_ignore_ascii_case(b"default:")));
        let mut at = [None; 4];
        if let Some((_, names)) = lines.next() {
            for (col, name) in words(names).enumerate() {
                if let Some(k) = COLUMNS.iter().position(|c| name.eq_ignore_ascii_case(c)) {
                    at[k] = Some(col);
                }
            }
        }
        if at[3].is_none() || (at[0].is_none() && at[2].is_none()) {
            t.no_columns = true;
            return t;
        }
        for (line, text) in lines {
            // a column the file has not got is one that says nothing
            let cell = |k: usize| match at[k] {
                Some(col) => words(text).nth(col + 1), // behind the row's number
                None => Some(BLANK),
            };
            if !t.row([cell(0), cell(1), cell(2), cell(3)]) {
                t.first_dropped = if t.dropped == 0 { line as u32 + 1 } else { t.first_dropped };
                t.dropped += 1;
            }
        }
        t
    }

    /// False for a row that does not count.
    fn row(&mut self, cells: [Option<&[u8]>; 4]) -> bool {
        // a row that ends early has said nothing in the cells it lacks, but a material must be said: `****` means something there
        let [model, part, texture] = [0, 1, 2].map(|k| Names::of(cells[k].unwrap_or(BLANK)));
        let Some(material @ [_, ..]) = cells[3] else { return false };
        if self.rows.len() == MAX_ROWS || (model == Names::Any && texture == Names::Any) {
            return false;
        }
        let material = if material == BLANK {
            0
        } else {
            let known = self.materials.iter().position(|m| m.eq_ignore_ascii_case(material));
            if known.is_none() {
                if self.materials.len() == MAX_MATERIALS {
                    return false;
                }
                self.materials.push(material.to_vec());
            }
            known.unwrap_or(self.materials.len() - 1) as u32 + 1
        };
        self.rows.push(Row { model, part, texture, material });
        true
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// The name of material `k`, from 0.
    pub fn material(&self, k: usize) -> Option<&[u8]> {
        self.materials.get(k).map(Vec::as_slice)
    }

    /// What the last row about it says of part `part` of `model`, whose own material goes by `texture`.
    pub fn find(&self, model: &[u16], part: &[u16], texture: &[u16]) -> Laid {
        match self.rows.iter().rfind(|r| r.model.takes(model) && r.texture.takes(texture) && r.part.takes(part)) {
            None => Laid::Not,
            Some(Row { material: 0, .. }) => Laid::Without,
            Some(r) => Laid::Over(r.material - 1),
        }
    }
}

fn words(line: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    core::iter::from_fn(move || next_2da_token(line, &mut at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;
    use alloc::string::String;

    fn find(t: &Rows, model: &str, part: &str, texture: &str) -> String {
        let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        match t.find(&wide(model), &wide(part), &wide(texture)) {
            Laid::Not => "-".into(),
            Laid::Without => "own".into(),
            Laid::Over(k) => String::from_utf8(t.material(k as usize).unwrap().to_vec()).unwrap(),
        }
    }

    const HEAD: &str = "2DA V2.0\r\n\r\n   Model Part Texture Material\r\n";

    #[test]
    fn a_table_as_an_author_writes_one() {
        let t = Rows::parse(
            format!(
                "{HEAD}0 tno01_* **** Tno01_Glass01 cx_pane\r\n1 plc_lamp globe **** cx_lantern\r\n\
                 2 **** **** tno01_glass01b ****\r\n3 tno01_c07 pane2 **** \"cx_ice\"\r\n"
            )
            .as_bytes(),
        );
        assert_eq!((t.len(), t.dropped, t.no_columns), (4, 0, false));
        for (model, part, texture, said) in [
            ("TNO01_A01", "window", "tno01_glass01", "cx_pane"),
            ("tno01_a01", "window", "tno01_glass01b", "own"),
            ("tno01_a01", "window", "tno01_glass0", "-"),
            ("tno0", "window", "tno01_glass01", "-"),
            ("plc_lamp", "Globe", "whatever", "cx_lantern"),
            ("plc_lamp", "globe2", "whatever", "-"),
            ("tno01_c07", "pane2", "tno01_glass01", "cx_ice"),
            ("", "", "", "-"),
        ] {
            assert_eq!(find(&t, model, part, texture), said, "{model} {part} {texture}");
        }
    }

    #[test]
    fn a_later_row_wins_and_a_material_is_kept_once() {
        let t = Rows::parse(format!("{HEAD}0 a **** **** one\n1 a **** **** TWO\n2 b **** **** two\n").as_bytes());
        assert_eq!((find(&t, "a", "", ""), find(&t, "b", "", ""), t.material(2)), ("TWO".into(), "TWO".into(), None));
        assert_eq!(t.find(&[0x61], &[], &[]).number(), 2);
        assert_eq!((Laid::Not.number(), Laid::Without.number()), (-1, 0));
    }

    #[test]
    fn a_row_about_everything_or_about_nothing_is_left_out() {
        let t = Rows::parse(format!("{HEAD}0 **** pane **** cx_a\n1 * **** \"\" cx_a\n2 a\n3 a b c\n4 a b c \"\"\n5 a **** **** cx_b\n").as_bytes());
        assert_eq!((t.len(), t.dropped, t.first_dropped), (1, 5, 4));
        assert_eq!(find(&t, "a", "b", "c"), "cx_b");
    }

    #[test]
    fn the_columns_go_by_name_and_a_selector_may_have_none() {
        let t = Rows::parse(b"\xef\xbb\xbf2DA V2.0\nDEFAULT: x\n material Note TEXTURE\n0 cx_a hello win*\n");
        assert_eq!((find(&t, "m", "p", "window"), find(&t, "m", "p", "wall")), ("cx_a".into(), "-".into()));
        for bad in ["", "2DA V2.0\n", "2DA V2.0\n\nPart Material\n0 a b\n", "2DA V2.0\n\nModel Texture\n0 a b\n"] {
            let t = Rows::parse(bad.as_bytes());
            assert!(t.no_columns && t.is_empty(), "{bad}");
        }
    }

    #[test]
    fn rows_past_the_most_there_are_do_not_count() {
        let mut file = String::from(HEAD);
        for k in 0..MAX_ROWS + 3 {
            file += &format!("{k} m{k} **** **** cx_a\n");
        }
        let t = Rows::parse(file.as_bytes());
        assert_eq!((t.len(), t.dropped, find(&t, &format!("m{MAX_ROWS}"), "", "")), (MAX_ROWS, 3, "-".into()));
    }

    #[test]
    fn a_material_past_the_most_there_are_is_not_kept() {
        let mut file = String::from(HEAD);
        for k in 0..=MAX_MATERIALS {
            file += &format!("{k} m{k} **** **** cx_{k}\n");
        }
        file += "0 again **** **** CX_0\n";
        let t = Rows::parse(file.as_bytes());
        assert_eq!((t.len(), t.dropped, t.material(MAX_MATERIALS)), (MAX_MATERIALS + 1, 1, None));
        assert_ne!(find(&t, "again", "", ""), "-", "a name it has is no new one");
    }
}
