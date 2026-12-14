//! Verus-verified NUI Kiwi unsatisfiable-layout classification, zero-pin elimination,
//! and human-readable contradiction formatting (`managed/Services/Nui/NuiLayoutErrors.cs`).

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Kiwi nearZero tolerance.
pub const NEAR_ZERO: f64 = 1e-8;

/// Kiwi dummy symbol type.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DUMMY_TYPE: i32 = 4;

/// Kiwi required strength (`kiwi::strength::create(1000, 1000, 1000)`).
pub const REQUIRED_STRENGTH: f64 = 1001001000.0;

/// Exact text `UnsatisfiableConstraint::what()` passes to `HandleError`.
pub const UNSATISFIABLE: &str = "The constraint can not be satisfied.";

/// Safety limits on layout walk and output.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ELEMENTS: usize = 100_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEPTH: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SHOWN: usize = 40;

/// Variable field slots past the 12 per-Layoutable fields: the LayoutGroup edit vars.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GIVEN_WIDTH: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GIVEN_HEIGHT: usize = 13;

pub const FIELD_NAMES: [&str; 14] = [
    "x",
    "y",
    "width",
    "height",
    "padding.left",
    "padding.top",
    "padding.right",
    "padding.bottom",
    "margin.left",
    "margin.top",
    "margin.right",
    "margin.bottom",
    "width",
    "height",
];

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ElemKind {
    Group,
    Row,
    Col,
    Widget,
}

impl ElemKind {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn as_str(self) -> &'static str {
        match self {
            ElemKind::Group => "group",
            ElemKind::Row => "row",
            ElemKind::Col => "col",
            ElemKind::Widget => "widget",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Elem {
    pub ptr: isize,
    pub parent: i32,
    pub index: i32,
    pub kind: ElemKind,
}

/// Term in a Kiwi constraint rule (`elem == -1`: UI scale, `elem == -2`: unknown engine var #`field`).
#[derive(Copy, Clone, Debug)]
pub struct Term {
    pub elem: i32,
    pub field: usize,
    pub coef: f64,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub terms: Vec<Term>,
    pub constant: f64,
    pub strength: f64,
    pub op: i32,
    pub added: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Capture {
    pub elems: Vec<Elem>,
    pub rules: Vec<Rule>,
}

/// Map a Kiwi relational operator (`0 => <=`, `1 => >=`, `_ => ==`) to canonical category `0..=2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        op == 0 ==> r == 0,
        op == 1 ==> r == 1,
        (op != 0 && op != 1) ==> r == 2,
        r <= 2,
))]
pub const fn classify_op(op: i32) -> u8 {
    if op == 0 {
        0
    } else if op == 1 {
        1
    } else {
        2
    }
}

/// Clamp a variable field index to valid `FIELD_NAMES` bounds (`0..14`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 14,
        field < 14 ==> r == field,
))]
pub const fn field_name_index(field: usize) -> usize {
    if field < 14 { field } else { 0 }
}

/// True when `(elem, field)` identifies a padding or margin pin (`fields 4..12`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (elem >= 0 && field >= 4 && field < 12),
))]
pub const fn is_pin_field(elem: i32, field: usize) -> bool {
    elem >= 0 && field >= 4 && field < 12
}

/// True when a single-term rule represents NUI's own non-negative x/y/w/h bound.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (elem >= 0 && field < 4 && op == 1),
))]
pub const fn is_elem_nonneg_bound(elem: i32, field: usize, op: i32) -> bool {
    elem >= 0 && field < 4 && op == 1
}

/// True when a single-term rule constrains the outer group's given width/height edit variable.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (elem == 0 && (field == GIVEN_WIDTH || field == GIVEN_HEIGHT)),
))]
pub const fn is_given_space_term(elem: i32, field: usize) -> bool {
    elem == 0 && (field == GIVEN_WIDTH || field == GIVEN_HEIGHT)
}

/// Whether descending into a tree child during `Walk` should stop (element cap or depth limit or nested group).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (ptr == 0 || elem_count >= MAX_ELEMENTS),
))]
pub const fn walk_skip_node(ptr: isize, elem_count: usize) -> bool {
    ptr == 0 || elem_count >= MAX_ELEMENTS
}

/// Whether children of the current element are traversed (skip nested groups & depth cap).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((is_group && parent >= 0) || depth >= MAX_DEPTH),
))]
pub const fn walk_skip_children(is_group: bool, parent: i32, depth: usize) -> bool {
    (is_group && parent >= 0) || depth >= MAX_DEPTH
}

/// Pure step check for `Explain` line display limits (`shown`, `hidden`, `pins`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        shown <= MAX_SHOWN,
        hidden < usize::MAX,
        pins < usize::MAX,
    ensures
        empty_eq ==> (r.0 == shown && r.1 == hidden && r.2 == pins + 1 && !r.3),
        (!empty_eq && shown == MAX_SHOWN) ==> (r.0 == shown && r.1 == hidden + 1 && r.2 == pins && !r.3),
        (!empty_eq && shown < MAX_SHOWN) ==> (r.0 == shown + 1 && r.1 == hidden && r.2 == pins && r.3),
))]
pub const fn step_explain_counts(
    shown: usize,
    hidden: usize,
    pins: usize,
    empty_eq: bool,
) -> (usize, usize, usize, bool) {
    if empty_eq {
        (shown, hidden, pins + 1, false)
    } else if shown == MAX_SHOWN {
        (shown, hidden + 1, pins, false)
    } else {
        (shown + 1, hidden, pins, true)
    }
}

/// Format a `f64` matching `.NET`'s `v.ToString("0.####", CultureInfo.InvariantCulture)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fmt_num_4dp(v: f64) -> String {
    if !v.is_finite() {
        return format!("{v}");
    }
    let abs = v.abs();
    if abs < 0.00005 {
        return String::from("0");
    }
    if abs >= 1e15 {
        return format!("{v}");
    }
    // Round to 4 decimal places matching C# "0.####"
    let scaled = abs * 10_000.0;
    let floor_s = scaled - (scaled % 1.0);
    let frac = scaled - floor_s;
    let rounded = if frac > 0.5 || (frac == 0.5 && ((floor_s as u64) & 1) == 1) {
        floor_s as u64 + 1
    } else {
        floor_s as u64
    };
    let int_part = rounded / 10_000;
    let dec_part = rounded % 10_000;
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    out.push_str(&format!("{int_part}"));
    if dec_part != 0 {
        out.push('.');
        let d4 = format!("{dec_part:04}");
        out.push_str(d4.trim_end_matches('0'));
    }
    out
}

/// Identify padding/margin fields pinned to 0 by equality rules in `cap`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn zero_pins(cap: &Capture) -> Vec<(i32, usize)> {
    let mut zero = Vec::new();
    for rule in &cap.rules {
        if rule.op != 2 || rule.constant.abs() >= NEAR_ZERO {
            continue;
        }
        let mut live_count = 0usize;
        let mut first = None;
        for t in &rule.terms {
            if t.coef.abs() >= NEAR_ZERO {
                live_count += 1;
                if live_count == 1 {
                    first = Some(*t);
                }
            }
        }
        if live_count == 1
            && let Some(pin) = first
            && is_pin_field(pin.elem, pin.field)
            && !zero.contains(&(pin.elem, pin.field))
        {
            zero.push((pin.elem, pin.field));
        }
    }
    zero
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn join_why(a: &str, b: &str) -> String {
    if b.is_empty() {
        String::from(a)
    } else {
        format!("{a}; {b}")
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn why_rule(rule: &Rule) -> String {
    let strength = if (rule.strength - REQUIRED_STRENGTH).abs() < 1.0 {
        String::new()
    } else {
        format!("strength {}", fmt_num_4dp(rule.strength))
    };
    let mut live: Vec<Term> = Vec::new();
    for t in &rule.terms {
        if t.coef.abs() >= NEAR_ZERO {
            live.push(*t);
        }
    }
    let flat = rule.constant.abs() < NEAR_ZERO;
    if live.len() == 1 && is_elem_nonneg_bound(live[0].elem, live[0].field, rule.op) && flat {
        return join_why(
            "NUI's own: an element's position and size are never negative",
            &strength,
        );
    }
    if live.len() == 1 && is_given_space_term(live[0].elem, live[0].field) {
        return join_why("the space the group is given", &strength);
    }
    if live.len() == 1 && live[0].elem == -1 {
        return join_why("the UI scale", &strength);
    }
    if live.len() == 2 && rule.op == 2 && flat {
        if let Some(si) = live.iter().position(|t| t.elem == -1) {
            let other = live[1 - si];
            if other.elem >= 0
                && (other.field == 2 || other.field == 3)
                && other.coef.signum() != live[si].coef.signum()
            {
                let key = if other.field == 2 { "width" } else { "height" };
                let ratio = (live[si].coef / other.coef).abs();
                return join_why(
                    &format!("\"{key}\": {} in the JSON", fmt_num_4dp(ratio)),
                    &strength,
                );
            }
        }
        if live[0].elem >= 0
            && live[0].elem == live[1].elem
            && let Some(w) = live.iter().find(|t| t.field == 2)
            && let Some(h) = live.iter().find(|t| t.field == 3)
            && live[0].coef.signum() != live[1].coef.signum()
        {
            let ratio = (h.coef / w.coef).abs();
            return join_why(
                &format!("\"aspect\": {} in the JSON", fmt_num_4dp(ratio)),
                &strength,
            );
        }
    }
    strength
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn render_rule(
    rule: &Rule,
    elem_name: &dyn Fn(usize) -> String,
    zero: &[(i32, usize)],
) -> String {
    let mut left: Vec<String> = Vec::new();
    let mut right: Vec<String> = Vec::new();
    for t in &rule.terms {
        if t.coef.abs() < NEAR_ZERO || zero.contains(&(t.elem, t.field)) {
            continue;
        }
        let v = if t.elem == -1 {
            String::from("UI scale")
        } else if t.elem == -2 {
            format!("engine variable #{}", t.field)
        } else {
            let fidx = field_name_index(t.field);
            format!("{}.{}", elem_name(t.elem as usize), FIELD_NAMES[fidx])
        };
        let a = t.coef.abs();
        let s = if (a - 1.0).abs() < NEAR_ZERO {
            v
        } else {
            format!("{} * {v}", fmt_num_4dp(a))
        };
        if t.coef > 0.0 {
            left.push(s);
        } else {
            right.push(s);
        }
    }
    if left.is_empty() && right.is_empty() {
        return String::new();
    }
    if rule.constant > NEAR_ZERO {
        left.push(fmt_num_4dp(rule.constant));
    } else if rule.constant < -NEAR_ZERO {
        right.push(fmt_num_4dp(-rule.constant));
    }
    let op = match classify_op(rule.op) {
        0 => "<=",
        1 => ">=",
        _ => "==",
    };
    let lhs = if left.is_empty() {
        String::from("0")
    } else {
        left.join(" + ")
    };
    let rhs = if right.is_empty() {
        String::from("0")
    } else {
        right.join(" + ")
    };
    format!("{lhs} {op} {rhs}")
}

/// Resolve element display name cleanly, caching in `names` and guarding against parent cycles.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn resolve_elem_name<'a>(
    cap: &Capture,
    id_lookup: &dyn Fn(isize) -> Option<&'a str>,
    names: &mut [Option<String>],
    idx: usize,
    depth: usize,
) -> String {
    if idx >= cap.elems.len() {
        return String::from("(unknown)");
    }
    if let Some(ref cached) = names[idx] {
        return cached.clone();
    }
    let el = &cap.elems[idx];
    let computed = if let Some(id) = id_lookup(el.ptr) {
        format!("\"{id}\"")
    } else if el.parent < 0 || (el.parent as usize) >= cap.elems.len() || depth >= cap.elems.len()
    {
        format!("({})", el.kind.as_str())
    } else {
        let p = resolve_elem_name(cap, id_lookup, names, el.parent as usize, depth + 1);
        format!("{p} > {}[{}]", el.kind.as_str(), el.index)
    };
    names[idx] = Some(computed.clone());
    computed
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn explain<'a>(
    vanilla: &str,
    cap: &Capture,
    id_lookup: &dyn Fn(isize) -> Option<&'a str>,
) -> String {
    // Names resolve lazily, only for elements in the rules shown: a server window may hold
    // up to MAX_ELEMENTS elements, most of which no shown rule names.
    let names: RefCell<Vec<Option<String>>> = RefCell::new(alloc::vec![None; cap.elems.len()]);
    let name_at = |i: usize| -> String {
        resolve_elem_name(cap, id_lookup, &mut names.borrow_mut(), i, 0)
    };
    // Past MAX_SHOWN a rule is rendered only to tell a zero-pin from a hidden rule, which
    // does not depend on names.
    let unnamed = |_: usize| -> String { String::new() };
    let zero = zero_pins(cap);
    let mut out = String::from(vanilla);
    out.push_str("\n\nThese rules cannot all hold at once:\n");
    let mut shown = 0usize;
    let mut hidden = 0usize;
    let mut pins = 0usize;
    for rule in &cap.rules {
        let namer: &dyn Fn(usize) -> String = if shown < MAX_SHOWN { &name_at } else { &unnamed };
        let eq = render_rule(rule, namer, &zero);
        let (ns, nh, np, show) = step_explain_counts(shown, hidden, pins, eq.is_empty());
        shown = ns;
        hidden = nh;
        pins = np;
        if !show {
            continue;
        }
        out.push_str(&format!("  {shown}. {eq}"));
        let why = why_rule(rule);
        if !why.is_empty() {
            out.push_str(&format!("   ({why})"));
        }
        if rule.added {
            out.push_str("   <- the rule being added when the layout gave up");
        }
        out.push('\n');
    }
    if hidden > 0 {
        out.push_str(&format!("  ... and {hidden} more.\n"));
    }
    if pins > 0 {
        out.push_str(&format!(
            "  (and {pins} padding/margin = 0 rules, left out of the lines above)\n"
        ));
    }
    out.push_str(
        "\nChange or remove one of the rules that names a JSON key, or make them agree. Names are the elements' JSON ids; an element without one is given by its path from the nearest one (children counted from 0). UI scale is the player's UI scale setting, which every \"width\" and \"height\" is multiplied by.",
    );
    out
}
