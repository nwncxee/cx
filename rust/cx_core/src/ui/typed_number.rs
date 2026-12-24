//! A number a player types into a slider's value box.

/// What was typed, as a number in the slider's range.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Typed {
    /// No number.
    Not,
    As(f64),
    /// Past an end of the range, and brought to it.
    Cut(f64),
}

/// `text` as a number from `lo` to `hi`. A comma is a decimal point too, and `18:30` is eighteen and a half, as an hour is
/// written; a unit after the number (`45 m`, `50%`) is passed over.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn typed_number(text: &str, lo: f64, hi: f64) -> Typed {
    let text = text.trim().trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c == '\u{b0}' || c.is_whitespace());
    let read = match text.split_once(':') {
        Some((h, m)) => clock(h, m),
        None => decimal(text),
    };
    match read {
        Some(v) if v < lo => Typed::Cut(lo),
        Some(v) if v > hi => Typed::Cut(hi),
        Some(v) => Typed::As(v),
        None => Typed::Not,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn decimal(text: &str) -> Option<f64> {
    if !text.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+')) {
        return None;
    }
    text.replace(',', ".").parse().ok()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn clock(h: &str, m: &str) -> Option<f64> {
    let whole = |s: &str| if s.chars().all(|c| c.is_ascii_digit()) { s.parse::<u32>().ok() } else { None };
    let (h, m) = (whole(h)?, whole(m)?);
    (m < 60).then(|| f64::from(h) + f64::from(m) / 60.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_as_people_write_it() {
        assert_eq!(typed_number("12.5", 0.0, 20.0), Typed::As(12.5));
        assert_eq!(typed_number(" 12,5 ", 0.0, 20.0), Typed::As(12.5));
        assert_eq!(typed_number("-3", -10.0, 20.0), Typed::As(-3.0));
        assert_eq!(typed_number(".5", 0.0, 1.0), Typed::As(0.5));
        assert_eq!(typed_number("45 m", 0.0, 90.0), Typed::As(45.0));
        assert_eq!(typed_number("50%", 0.0, 100.0), Typed::As(50.0));
        assert_eq!(typed_number("18:30", 0.0, 24.0), Typed::As(18.5));
    }

    #[test]
    fn past_the_range_it_stops_at_the_end() {
        assert_eq!(typed_number("99", 0.0, 24.0), Typed::Cut(24.0));
        assert_eq!(typed_number("-1", 0.0, 24.0), Typed::Cut(0.0));
        assert_eq!(typed_number("24", 0.0, 24.0), Typed::As(24.0));
    }

    #[test]
    fn what_is_no_number_is_refused() {
        for bad in ["", " ", "x", "1.2.3", "1,000.5", "--1", "inf", "nan", "12:75", ":", "-1:30", "m"] {
            assert_eq!(typed_number(bad, -1e9, 1e9), Typed::Not, "{bad:?}");
        }
    }
}
