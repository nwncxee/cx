//! What the element overlays (`timers`, `flipbook`, `filter`) share: reading a value's JSON fields, a fixed text
//! buffer, and the part of an element nothing covers.

use alloc::format;
use alloc::string::String;

use crate::nui::cx_windows::{JsonKind, JsonNode, parse_json};
use crate::services::panels::{PaintVal, parse_paint};

/// The most rectangles one element's visible part is cut into; past it the rest is not drawn.
pub const MAX_PIECES: usize = 8;

/// The value of an overlay key: a JSON object, or the reason it is refused.
pub fn object(src: &str) -> Result<JsonNode, String> {
    match parse_json(src) {
        Ok(n) if matches!(n.kind, JsonKind::Obj(_)) => Ok(n),
        Ok(_) => Err(String::from("not a JSON object")),
        Err(()) => Err(String::from("not valid JSON")),
    }
}

/// A number a JSON node holds, or `None` for anything else.
pub fn number(src: &str, v: &JsonNode) -> Option<f64> {
    if !matches!(v.kind, JsonKind::Num) {
        return None;
    }
    v.raw(src).parse::<f64>().ok().filter(|f| f.is_finite())
}

/// The number `name` from `lo` to `hi`; `None` when the field is absent.
pub fn ranged(src: &str, node: &JsonNode, name: &str, lo: f64, hi: f64) -> Result<Option<f64>, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(None);
    };
    match number(src, v) {
        Some(f) if f >= lo && f <= hi => Ok(Some(f)),
        _ => Err(format!("{name} is a number from {lo} to {hi}")),
    }
}

/// The switch `name`: `true`, `false`, `1` or `0`.
pub fn switch(src: &str, node: &JsonNode, name: &str, default: bool) -> Result<bool, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(default);
    };
    match v.kind {
        JsonKind::Bool(b) => Ok(b),
        _ => match number(src, v) {
            Some(f) if f == 0.0 => Ok(false),
            Some(f) if f == 1.0 => Ok(true),
            _ => Err(format!("{name} is true or false")),
        },
    }
}

/// The string `name`, empty when absent, at most `max` bytes.
pub fn text<'a>(node: &'a JsonNode, name: &str, max: usize) -> Result<&'a str, String> {
    match node.get_prop(name).map(|v| &v.kind) {
        None => Ok(""),
        Some(JsonKind::Str(s)) if s.len() <= max => Ok(s.as_str()),
        Some(JsonKind::Str(_)) => Err(format!("{name} is over {max} bytes")),
        Some(_) => Err(format!("{name} is a string")),
    }
}

/// The colour `name`: `#RRGGBB`, `#RRGGBBAA` or a role (`@accent`, `@accent/80`).
pub fn paint(node: &JsonNode, name: &str) -> Result<Option<PaintVal>, String> {
    let Some(v) = node.get_prop(name) else {
        return Ok(None);
    };
    if let JsonKind::Str(s) = &v.kind
        && let Some(p) = parse_paint(s.as_bytes())
    {
        return Ok(Some(p));
    }
    Err(format!("{name} is a colour like #RRGGBB, #RRGGBBAA or @role"))
}

/// A line of text built without allocating. What does not fit is dropped whole, never cut inside a letter.
#[derive(Copy, Clone)]
pub struct TextBuf<const N: usize> {
    pub bytes: [u8; N],
    pub len: usize,
}

impl<const N: usize> TextBuf<N> {
    pub const fn new() -> Self {
        Self { bytes: [0; N], len: 0 }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> Default for TextBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> core::fmt::Write for TextBuf<N> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let end = self.len + s.len();
        if end > N {
            return Err(core::fmt::Error);
        }
        self.bytes[self.len..end].copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

/// Edges `[x0, y0, x1, y1]`.
pub type Edges = [f32; 4];

/// Where two rectangles overlap, or `None`.
pub fn overlap(a: Edges, b: Edges) -> Option<Edges> {
    let r = [
        if a[0] > b[0] { a[0] } else { b[0] },
        if a[1] > b[1] { a[1] } else { b[1] },
        if a[2] < b[2] { a[2] } else { b[2] },
        if a[3] < b[3] { a[3] } else { b[3] },
    ];
    (r[2] > r[0] && r[3] > r[1]).then_some(r)
}

/// The visible part of an element at `rect`, inside `clip` and under the windows `covers`, as separate rectangles in
/// `out`; answers how many. Only a window over the element itself cuts it, however many lie over the rest of `clip`.
pub fn visible(rect: Edges, clip: Edges, covers: impl Iterator<Item = Edges>, out: &mut [Edges; MAX_PIECES]) -> usize {
    overlap(rect, clip).map_or(0, |r| uncovered(r, covers, out))
}

fn uncovered(whole: Edges, covers: impl Iterator<Item = Edges>, out: &mut [Edges; MAX_PIECES]) -> usize {
    out[0] = whole;
    let mut n = 1;
    for c in covers {
        let had = *out;
        let count = n;
        n = 0;
        for r in had.iter().take(count) {
            let Some(o) = overlap(*r, c) else {
                push(out, &mut n, *r);
                continue;
            };
            push(out, &mut n, [r[0], r[1], r[2], o[1]]);
            push(out, &mut n, [r[0], o[3], r[2], r[3]]);
            push(out, &mut n, [r[0], o[1], o[0], o[3]]);
            push(out, &mut n, [o[2], o[1], r[2], o[3]]);
        }
        if n == 0 {
            return 0;
        }
    }
    n
}

fn push(out: &mut [Edges; MAX_PIECES], n: &mut usize, r: Edges) {
    if r[2] > r[0] && r[3] > r[1] && *n < MAX_PIECES {
        out[*n] = r;
        *n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::fmt::Write;

    #[test]
    fn an_element_no_window_covers_is_one_piece() {
        let mut out = [[0.0; 4]; MAX_PIECES];
        let whole = [10.0, 10.0, 50.0, 40.0];
        assert_eq!(uncovered(whole, [[60.0, 0.0, 90.0, 90.0]].into_iter(), &mut out), 1);
        assert_eq!(out[0], whole);
    }

    #[test]
    fn a_window_over_a_corner_leaves_the_rest() {
        let mut out = [[0.0; 4]; MAX_PIECES];
        let n = uncovered([0.0, 0.0, 10.0, 10.0], [[6.0, 6.0, 20.0, 20.0]].into_iter(), &mut out);
        assert_eq!(&out[..n], &[[0.0, 0.0, 10.0, 6.0], [0.0, 6.0, 6.0, 10.0]]);
    }

    #[test]
    fn a_window_over_all_of_it_leaves_nothing() {
        let mut out = [[0.0; 4]; MAX_PIECES];
        let covers = [[0.0, 0.0, 5.0, 10.0], [5.0, 0.0, 10.0, 10.0]];
        assert_eq!(uncovered([0.0, 0.0, 10.0, 10.0], covers.into_iter(), &mut out), 0);
    }

    #[test]
    fn a_window_inside_it_leaves_a_frame() {
        let mut out = [[0.0; 4]; MAX_PIECES];
        let n = uncovered([0.0, 0.0, 10.0, 10.0], [[4.0, 4.0, 6.0, 6.0]].into_iter(), &mut out);
        let area: f32 = out[..n].iter().map(|r| (r[2] - r[0]) * (r[3] - r[1])).sum();
        assert_eq!((n, area), (4, 96.0));
    }

    #[test]
    fn windows_beside_an_element_never_cost_it_a_piece() {
        let mut out = [[0.0; 4]; MAX_PIECES];
        let clip = [0.0, 0.0, 100.0, 100.0];
        let covers = [[10.0, 10.0, 20.0, 20.0], [30.0, 30.0, 40.0, 40.0], [50.0, 50.0, 60.0, 60.0]];
        let element = [80.0, 12.0, 90.0, 18.0];
        assert_eq!(visible(element, clip, covers.into_iter(), &mut out), 1);
        assert_eq!(out[0], element);
        assert_eq!(visible([90.0, 90.0, 110.0, 95.0], clip, covers.into_iter(), &mut out), 1);
        assert_eq!(out[0], [90.0, 90.0, 100.0, 95.0], "cut to the clip");
        assert_eq!(visible([100.0, 0.0, 110.0, 5.0], clip, covers.into_iter(), &mut out), 0, "scrolled out of it");
    }

    #[test]
    fn text_that_does_not_fit_is_left_out_whole() {
        let mut b = TextBuf::<4>::new();
        assert!(b.write_str("abc").is_ok());
        assert!(b.write_str("de").is_err());
        assert_eq!(b.as_bytes(), b"abc");
    }

    #[test]
    fn a_switch_is_a_boolean_or_one_and_zero() {
        let src = r#"{"a":true,"b":0,"c":2}"#;
        let n = object(src).unwrap();
        assert_eq!(switch(src, &n, "a", false), Ok(true));
        assert_eq!(switch(src, &n, "b", true), Ok(false));
        assert_eq!(switch(src, &n, "d", true), Ok(true));
        assert!(switch(src, &n, "c", true).is_err());
    }
}
