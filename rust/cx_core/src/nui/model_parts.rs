//! A model view's body (`model.<key>.parts` and `model.<key>.colors`, `docs/ui-policy-contract.md`): the `name=number`
//! lists a server lays over the look a doll copies from its target.

use alloc::format;
use alloc::string::String;

/// What a name nobody gave a number holds: the doll follows its target there.
pub const FOLLOW: i32 = -1;

pub const PARTS: usize = 23;
pub const COLORS: usize = 4;

const WINGS: usize = 20;
const TAIL: usize = 21;
const PHENOTYPE: usize = 22;

/// The names `parts` takes, each at its slot: the 19 body parts in the order of `capart.2da`, which is the order of the
/// engine's appearance record, then the four choices the record keeps apart from them.
pub const PART_NAMES: [&str; PARTS] = [
    "rfoot", "lfoot", "rshin", "lshin", "lthigh", "rthigh", "pelvis", "torso", "belt", "neck", "rforearm", "lforearm",
    "rbicep", "lbicep", "rshoulder", "lshoulder", "rhand", "lhand", "robe", "head", "wings", "tail", "phenotype",
];

/// The names `colors` takes, in the order the appearance record holds them.
pub const COLOR_NAMES: [&str; COLORS] = ["skin", "hair", "tattoo1", "tattoo2"];

/// How many rows the client's tables have; below zero for one it cannot read, which refuses nothing.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TableRows {
    pub wings: i32,
    pub tail: i32,
    pub phenotype: i32,
}

/// Reads a `parts` value into `out`, a slot for each of [`PART_NAMES`]. An entry that cannot be used is left out and the
/// rest stand; the answer is the first such entry and why.
pub fn parse_parts(value: &str, rows: TableRows, out: &mut [i32; PARTS]) -> Option<String> {
    parse(value, &PART_NAMES, "part", out, |slot, n| {
        let (table, count) = match slot {
            WINGS => ("wingmodel", rows.wings),
            TAIL => ("tailmodel", rows.tail),
            PHENOTYPE => ("phenotype", rows.phenotype),
            _ => return None,
        };
        (count >= 0 && n >= count).then(|| format!("past the {count} rows of the client's {table}.2da"))
    })
}

/// Reads a `colors` value into `out`, a slot for each of [`COLOR_NAMES`], as [`parse_parts`] does.
pub fn parse_colors(value: &str, out: &mut [i32; COLORS]) -> Option<String> {
    parse(value, &COLOR_NAMES, "colour", out, |_, _| None)
}

/// The largest number a name takes: the record holds a phenotype and a colour in a byte, everything else in a word.
fn ceiling(name: &str) -> i32 {
    if name == PART_NAMES[PHENOTYPE] || COLOR_NAMES.contains(&name) { 255 } else { 65_535 }
}

fn number(text: &str, max: i32) -> Option<i32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<i32>().ok().filter(|n| *n <= max)
}

fn parse(
    value: &str,
    names: &[&str],
    kind: &str,
    out: &mut [i32],
    problem: impl Fn(usize, i32) -> Option<String>,
) -> Option<String> {
    out.fill(FOLLOW);
    let mut first = None;
    for entry in value.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let (name, text) = entry.split_once('=').unwrap_or((entry, ""));
        let why = match names.iter().position(|n| n.eq_ignore_ascii_case(name.trim())) {
            None => format!("no such {kind}"),
            Some(slot) => match number(text.trim(), ceiling(names[slot])) {
                None => format!("needs a number 0-{}", ceiling(names[slot])),
                Some(n) => match problem(slot, n) {
                    None => {
                        out[slot] = n;
                        continue;
                    }
                    Some(why) => why,
                },
            },
        };
        first.get_or_insert_with(|| format!("{entry}: {why}"));
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANY: TableRows = TableRows { wings: -1, tail: -1, phenotype: -1 };

    fn parts(value: &str, rows: TableRows) -> ([i32; PARTS], Option<String>) {
        let mut out = [7; PARTS];
        let why = parse_parts(value, rows, &mut out);
        (out, why)
    }

    #[test]
    fn a_named_part_takes_its_number_and_the_rest_follow() {
        let (got, why) = parts("head=12, Robe = 0,torso=300", ANY);
        assert_eq!(why, None);
        let mut want = [-1; PARTS];
        (want[19], want[18], want[7]) = (12, 0, 300);
        assert_eq!(got, want);
        assert_eq!(parts("", ANY), ([-1; PARTS], None));
        assert_eq!(parts(" , ,", ANY), ([-1; PARTS], None));
    }

    #[test]
    fn the_parts_stand_in_the_order_of_the_games_table() {
        // capart.2da: row 4 is the left leg and row 5 the right, the one pair that goes left first.
        for (name, slot) in [("rfoot", 0), ("lthigh", 4), ("rthigh", 5), ("neck", 9), ("lhand", 17), ("wings", 20), ("tail", 21)] {
            let (got, why) = parts(&format!("{name}=1"), ANY);
            assert_eq!((got[slot], why), (1, None), "{name}");
        }
    }

    #[test]
    fn a_bad_entry_is_left_out_and_the_first_is_named() {
        let (got, why) = parts("ears=2,head=x,neck=4", ANY);
        assert_eq!((got[9], got[19]), (4, -1));
        assert_eq!(why.as_deref(), Some("ears=2: no such part"));
        for bad in ["head", "head=", "head=-1", "head=+1", "head=1.5", "head=65536", "head=99999999999", "head=1=2"] {
            assert_eq!(parts(bad, ANY), ([-1; PARTS], Some(format!("{bad}: needs a number 0-65535"))));
        }
        assert_eq!(parts("phenotype=256", ANY).1.as_deref(), Some("phenotype=256: needs a number 0-255"));
    }

    #[test]
    fn the_last_number_for_a_name_wins() {
        assert_eq!(parts("head=1,head=2", ANY).0[19], 2);
    }

    #[test]
    fn a_row_past_the_clients_table_is_refused() {
        let rows = TableRows { wings: 7, tail: 0, phenotype: 9 };
        let (got, why) = parts("wings=6,phenotype=8", rows);
        assert_eq!((got[20], got[22], why), (6, 8, None));
        assert_eq!(parts("wings=7", rows).1.as_deref(), Some("wings=7: past the 7 rows of the client's wingmodel.2da"));
        assert_eq!(parts("tail=0", rows).1.as_deref(), Some("tail=0: past the 0 rows of the client's tailmodel.2da"));
        assert_eq!(parts("phenotype=9", rows).1.as_deref(), Some("phenotype=9: past the 9 rows of the client's phenotype.2da"));
        assert_eq!(parts("head=900", rows).0[19], 900);
    }

    #[test]
    fn colours_are_bytes_with_names_of_their_own() {
        let mut out = [0; COLORS];
        assert_eq!(parse_colors("hair=40,TATTOO2=255", &mut out), None);
        assert_eq!(out, [-1, 40, -1, 255]);
        assert_eq!(parse_colors("skin=256", &mut out).as_deref(), Some("skin=256: needs a number 0-255"));
        assert_eq!(out, [-1; COLORS]);
        assert_eq!(parse_colors("head=1", &mut out).as_deref(), Some("head=1: no such colour"));
    }
}
