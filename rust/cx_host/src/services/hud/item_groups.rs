//! The player's own groups of items (`managed/Services/Inventory/ItemGroupsPanel.cs`): each has a name and the texts that an
//! item's name is matched with. A backpack page can be for a group as it can be for a kind of item, and a sort puts the
//! group's items there (`cx_core::services::arrange`).
//!
//! The name matched is the one the player reads: the caller has taken its color tokens out.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::services::arrange::{GROUP_MAX, ROLE_GROUP_BIT};

use super::chat_filter::{FilterError, FilterKind, LineFilter};

/// The most texts a group holds, and the most letters of one and of a group's name.
pub const RULE_MAX: usize = 100;
pub const RULE_LEN: usize = 240;
pub const NAME_LEN: usize = 40;

/// The ways a text is matched, as `cx.cfg` names them.
const KINDS: [(FilterKind, &str); 5] = [
    (FilterKind::Contains, "contains"),
    (FilterKind::Exact, "is"),
    (FilterKind::StartsWith, "starts"),
    (FilterKind::EndsWith, "ends"),
    (FilterKind::Regex, "regex"),
];

struct Rule {
    kind: FilterKind,
    text: String,
    /// What tests a name, or why the text is not a regular expression.
    filter: Result<LineFilter, String>,
}

struct Group {
    name: String,
    rules: Vec<Rule>,
}

/// The groups. One keeps its number while others come and go, since the pages' roles name it by that.
#[derive(Default)]
pub struct ItemGroups([Option<Group>; GROUP_MAX]);

/// One line of text without its ends' spaces, at most `max` letters.
fn clean(text: &str, max: usize) -> String {
    let line: String = text.chars().filter(|c| !c.is_control()).collect();
    let cut: String = line.trim().chars().take(max).collect();
    String::from(cut.trim_end())
}

impl Rule {
    fn new(kind: FilterKind, text: String) -> Self {
        let mut reason = String::new();
        let filter = LineFilter::compile_text(kind, &text, &mut reason).map_err(|e| match e {
            FilterError::Syntax if !reason.is_empty() => reason,
            _ => String::from("too complex"),
        });
        Self { kind, text, filter }
    }
}

impl Group {
    fn takes(&self, name: &str) -> bool {
        self.rules.iter().any(|r| r.filter.as_ref().is_ok_and(|f| f.is_match(name)))
    }

    /// Where the `nth` text of `kind` is among all of them.
    fn at(&self, kind: FilterKind, nth: usize) -> Option<usize> {
        self.rules.iter().enumerate().filter(|(_, r)| r.kind == kind).nth(nth).map(|(i, _)| i)
    }
}

impl ItemGroups {
    fn group(&self, n: usize) -> Option<&Group> {
        self.0.get(n)?.as_ref()
    }

    /// A new group with no texts: its number, or None when there are `GROUP_MAX`.
    pub fn add(&mut self) -> Option<usize> {
        let n = self.0.iter().position(Option::is_none)?;
        self.0[n] = Some(Group { name: format!("Group {}", n + 1), rules: Vec::new() });
        Some(n)
    }

    pub fn remove(&mut self, n: usize) {
        if let Some(slot) = self.0.get_mut(n) {
            *slot = None;
        }
    }

    /// The group's name, empty when there is no such group.
    pub fn name(&self, n: usize) -> &str {
        self.group(n).map_or("", |g| &g.name)
    }

    /// Name the group; a name with nothing in it changes nothing.
    pub fn rename(&mut self, n: usize, name: &str) {
        let name = clean(name, NAME_LEN);
        if let Some(Some(g)) = self.0.get_mut(n)
            && !name.is_empty()
        {
            g.name = name;
        }
    }

    /// The group's `nth` text of `kind`, and what is wrong with it, empty when nothing is. None past the last.
    pub fn rule(&self, n: usize, kind: FilterKind, nth: usize) -> Option<(&str, &str)> {
        let g = self.group(n)?;
        let r = &g.rules[g.at(kind, nth)?];
        Some((&r.text, r.filter.as_ref().err().map_or("", |e| e)))
    }

    /// Change the group's `nth` text of `kind`: past the last it is a new one, and an empty one goes. One the group has already
    /// is not taken twice.
    pub fn set_rule(&mut self, n: usize, kind: FilterKind, nth: usize, text: &str) {
        let Some(Some(g)) = self.0.get_mut(n) else {
            return;
        };
        let (at, text) = (g.at(kind, nth), clean(text, RULE_LEN));
        let known = g.rules.iter().position(|r| r.kind == kind && r.text == text);
        match at {
            Some(i) if text.is_empty() || known.is_some_and(|k| k != i) => drop(g.rules.remove(i)),
            Some(i) => g.rules[i] = Rule::new(kind, text),
            None if text.is_empty() || known.is_some() || g.rules.len() >= RULE_MAX => {}
            None => g.rules.push(Rule::new(kind, text)),
        }
    }

    /// The groups an item called `name` is in, as the bits a page's role has for them.
    pub fn bits(&self, name: &str) -> u32 {
        let name = name.trim();
        let takes = |n: &usize| self.group(*n).is_some_and(|g| g.takes(name));
        (0..GROUP_MAX).filter(takes).fold(0, |bits, n| bits | 1 << (ROLE_GROUP_BIT + n as u32))
    }

    /// The groups as `cx.cfg` holds them, a line each: `<group>.name=<name>` and `<group>.<n>=<how>:<text>`.
    pub fn save(&self) -> String {
        let mut out = String::new();
        for (n, g) in self.0.iter().enumerate().filter_map(|(n, g)| Some((n, g.as_ref()?))) {
            out += &format!("{n}.name={}\n", g.name);
            for (i, r) in g.rules.iter().enumerate() {
                let how = KINDS.iter().find(|(kind, _)| *kind == r.kind).map_or("", |(_, how)| how);
                out += &format!("{n}.{i}={how}:{}\n", r.text);
            }
        }
        out
    }

    /// The groups of a saved text, its lines in any order. A line that does not parse is left out, and so are the texts of a
    /// group with no name.
    pub fn load(saved: &str) -> Self {
        let mut groups = Self::default();
        let mut rules: Vec<(usize, usize, FilterKind, &str)> = Vec::new();
        for line in saved.lines() {
            let Some((n, field, value)) = line.split_once('=').and_then(|(key, value)| {
                let (n, field) = key.trim().split_once('.')?;
                Some((n.parse::<usize>().ok().filter(|n| *n < GROUP_MAX)?, field, value.trim()))
            }) else {
                continue;
            };
            if field == "name" {
                let name = clean(value, NAME_LEN);
                groups.0[n] = (!name.is_empty()).then(|| Group { name, rules: Vec::new() });
            } else if let (Ok(i), Some((how, text))) = (field.parse(), value.split_once(':'))
                && let Some((kind, _)) = KINDS.iter().find(|(_, word)| *word == how)
            {
                rules.push((n, i, *kind, text));
            }
        }
        rules.sort_by_key(|&(n, i, ..)| (n, i));
        for (n, _, kind, text) in rules {
            groups.set_rule(n, kind, usize::MAX, text);
        }
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEALS: u32 = 1 << ROLE_GROUP_BIT;

    fn healing(kind: FilterKind, text: &str) -> ItemGroups {
        let mut all = ItemGroups::default();
        assert_eq!(all.add(), Some(0));
        all.set_rule(0, kind, 0, text);
        all
    }

    #[test]
    fn a_name_is_matched_each_way() {
        for (kind, text, yes, no) in [
            (FilterKind::Exact, "healing kit", " Healing Kit ", "Healing Kit +1"),
            (FilterKind::Contains, "cure", "Potion of Cure Light Wounds", "Potion of Speed"),
            (FilterKind::StartsWith, "potion of", "Potion of Speed", "Spilled Potion of Speed"),
            (FilterKind::EndsWith, "+1", "Healing Kit +1", "Healing Kit +10"),
            (FilterKind::Regex, r"\+[3-9]$", "Healing Kit +6", "Healing Kit +1"),
            (FilterKind::Exact, "żółty (x) +1", "ŻÓŁTY (X) +1", "ŻÓŁTY X +1"),
        ] {
            let all = healing(kind, text);
            assert_eq!((all.bits(yes), all.bits(no)), (HEALS, 0), "{kind:?} {text}");
        }
        assert_eq!(healing(FilterKind::Regex, "cure").bits("Cure"), 0, "a regular expression says itself whether capitals count");
    }

    #[test]
    fn an_item_is_in_every_group_that_takes_it() {
        let mut all = healing(FilterKind::Contains, "heal");
        assert_eq!(all.bits("Healing Kit"), HEALS);
        assert_eq!((all.add(), all.add()), (Some(1), Some(2)));
        all.set_rule(2, FilterKind::EndsWith, 0, "kit");
        all.set_rule(2, FilterKind::Exact, 0, "rope");
        assert_eq!((all.bits("Healing Kit"), all.bits("Rope"), all.bits("Torch")), (HEALS | HEALS << 2, HEALS << 2, 0));
        all.remove(0);
        assert_eq!((all.bits("Healing Kit"), all.name(0), all.name(2)), (HEALS << 2, "", "Group 3"), "the others keep their numbers");
        assert_eq!(all.add(), Some(0));
        assert_eq!(all.bits("Healing Kit"), HEALS << 2, "a new group has none of the old one's texts");
    }

    #[test]
    fn texts_are_added_changed_and_removed() {
        let mut all = healing(FilterKind::Contains, "a");
        let texts = |all: &ItemGroups, kind| (0..).map_while(|i| all.rule(0, kind, i).map(|(t, _)| String::from(t))).collect::<Vec<_>>().join(",");
        all.set_rule(0, FilterKind::Exact, 0, "x");
        all.set_rule(0, FilterKind::Contains, 1, " b\n ");
        all.set_rule(0, FilterKind::Contains, 9, "c");
        assert_eq!((texts(&all, FilterKind::Contains), texts(&all, FilterKind::Exact)), ("a,b,c".into(), "x".into()));
        all.set_rule(0, FilterKind::Contains, 1, "d");
        all.set_rule(0, FilterKind::Contains, 0, "  ");
        all.set_rule(0, FilterKind::Contains, 2, "");
        assert_eq!(texts(&all, FilterKind::Contains), "d,c");
        all.set_rule(0, FilterKind::Contains, 2, "c");
        assert_eq!(texts(&all, FilterKind::Contains), "d,c", "none twice");
        all.set_rule(0, FilterKind::Contains, 0, "c");
        assert_eq!(texts(&all, FilterKind::Contains), "c");
        all.rename(0, "  Healing\t ");
        all.rename(0, " ");
        assert_eq!(all.name(0), "Healing");
        for i in 0..2 * RULE_MAX {
            all.set_rule(0, FilterKind::EndsWith, i, &format!("{i}"));
        }
        assert_eq!(all.0[0].as_ref().unwrap().rules.len(), RULE_MAX);
        all.set_rule(0, FilterKind::Contains, 0, &"é".repeat(RULE_LEN + 5));
        assert_eq!(all.rule(0, FilterKind::Contains, 0).unwrap().0.chars().count(), RULE_LEN);
        all.set_rule(5, FilterKind::Exact, 0, "no such group");
        all.set_rule(99, FilterKind::Exact, 0, "no such group");
        all.rename(99, "x");
        all.remove(99);
        assert_eq!((all.rule(5, FilterKind::Exact, 0), all.name(99)), (None, ""));
        assert_eq!((0..GROUP_MAX).filter_map(|_| all.add()).count(), GROUP_MAX - 1);
    }

    #[test]
    fn a_text_that_is_no_regular_expression_is_kept_and_takes_nothing() {
        let mut all = healing(FilterKind::Regex, "(cure");
        let (text, wrong) = all.rule(0, FilterKind::Regex, 0).unwrap();
        assert_eq!((text, wrong), ("(cure", "unclosed group"));
        all.set_rule(0, FilterKind::Regex, 1, r"\w{1000}{1000}");
        assert_eq!(all.rule(0, FilterKind::Regex, 1).unwrap().1, "too complex");
        assert_eq!(all.bits("(cure"), 0);
        all.set_rule(0, FilterKind::Contains, 0, "(cure");
        assert_eq!((all.bits("(cure"), all.rule(0, FilterKind::Contains, 0).unwrap().1), (HEALS, ""));
    }

    #[test]
    fn saved_groups_are_read_back() {
        let mut all = healing(FilterKind::Contains, "a=b:c");
        all.rename(0, "Healing = good");
        for i in 0..12 {
            all.set_rule(0, FilterKind::Exact, i, &format!("n{i}"));
        }
        all.set_rule(0, FilterKind::Regex, 0, r"^\d+ (x|y)$");
        all.add();
        let saved = all.save();
        assert!(saved.starts_with("0.name=Healing = good\n0.0=contains:a=b:c\n0.1=is:n0\n"), "{saved}");
        assert!(saved.ends_with("0.13=regex:^\\d+ (x|y)$\n1.name=Group 2\n"), "{saved}");
        assert_eq!(ItemGroups::load(&saved).save(), saved);
        let mut mixed: Vec<&str> = saved.lines().collect();
        mixed.sort_unstable();
        assert_eq!(ItemGroups::load(&mixed.join("\n")).save(), saved, "the lines may come in any order");
    }

    #[test]
    fn a_line_that_does_not_parse_is_left_out() {
        let read = ItemGroups::load("0.name=A\n0.0=contains:x\n0.1=near:x\n0.2=x\n0.z=is:x\n0.3=is:\n1.0=is:x\n16.name=B\n-1.name=C\n2.name= \n=\nx\n");
        assert_eq!(read.save(), "0.name=A\n0.0=contains:x\n");
        assert_eq!(ItemGroups::load("").save(), "");
    }
}
