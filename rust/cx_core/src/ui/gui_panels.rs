//! The server's disabled GUI panels (`SetGuiPanelDisabled`), as the engine keeps them: which panel a CX window
//! stands in for, and whether the engine's own record says the server has turned that panel off.
//!
//! `CGuiInGame` holds one ordered set of object ids per `GUI_PANEL_*` constant. `DisableGuiPanel` inserts the
//! target the server named and `EnableGuiPanel` erases it, and `GetGuiPanelIsDisabled` answers yes when the set
//! holds the asked target or `OBJECT_INVALID`, the target of a disable that names none. CX reads those sets where
//! they are rather than keeping a copy, so nothing CX does can leave it disagreeing with the engine.
//!
//! The sets are `std::set<unsigned int>`, which the two builds lay out differently ([`SetAbi`]). The lookup here
//! only ever descends from the root, a bounded number of steps, and reads memory through [`PanelMem`], so a test
//! builds either shape in a plain buffer.

/// `GUI_PANEL_PLAYER_DEATH`.
pub const PANEL_PLAYER_DEATH: i32 = 0;
/// `GUI_PANEL_MINIMAP`: the area map.
pub const PANEL_MINIMAP: i32 = 2;
/// `GUI_PANEL_COMPASS`.
pub const PANEL_COMPASS: i32 = 3;
/// `GUI_PANEL_INVENTORY`.
pub const PANEL_INVENTORY: i32 = 4;
/// `GUI_PANEL_PLAYERLIST`.
pub const PANEL_PLAYERLIST: i32 = 5;
/// `GUI_PANEL_JOURNAL`.
pub const PANEL_JOURNAL: i32 = 6;
/// `GUI_PANEL_SPELLBOOK`.
pub const PANEL_SPELLBOOK: i32 = 7;
/// `GUI_PANEL_CHARACTERSHEET`.
pub const PANEL_CHARACTERSHEET: i32 = 8;
/// `GUI_PANEL_LEVELUP`.
pub const PANEL_LEVELUP: i32 = 9;
/// `GUI_PANEL_GOLD_INVENTORY`: the inventory's gold button.
pub const PANEL_GOLD_INVENTORY: i32 = 10;
/// `GUI_PANEL_GOLD_BARTER`.
pub const PANEL_GOLD_BARTER: i32 = 11;
/// `GUI_PANEL_EXAMINE_CREATURE`; item, placeable and door follow at 13, 14 and 15.
pub const PANEL_EXAMINE_CREATURE: i32 = 12;
/// `GUI_PANEL_RADIAL_TILE`; trigger, creature, item, placeable, door and quickbar follow at 17 to 22.
pub const PANEL_RADIAL_TILE: i32 = 16;
/// `GUI_PANEL_RADIAL_QUICKBAR`, the last panel.
pub const PANEL_RADIAL_QUICKBAR: i32 = 22;

/// How many panels the engine keeps a set for (`0..=22`); it refuses any other number.
pub const PANEL_COUNT: i32 = 23;

/// The engine's `OBJECT_INVALID`: the target of a disable that names no object, which covers every target.
pub const OBJECT_INVALID: u32 = 0x7F00_0000;

/// `GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN`, the event the engine sends the server when it refuses to open a panel.
pub const GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN: i32 = 14;

/// Most steps one lookup descends. A balanced tree over every 32-bit key is about 64 deep; past this the
/// memory is not a tree and the lookup gives up.
pub const MAX_DEPTH: usize = 96;

/// Which standard library built the `std::set<unsigned int>`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SetAbi {
    /// GCC's libstdc++ (the Linux client). The set is 0x30 bytes: a header node at `+0x8` whose parent link
    /// (`+0x10` in the set) is the root, null when empty. A node keeps left at `+0x10`, right at `+0x18` and
    /// its key at `+0x20`; a missing child is null.
    Libstdcxx,
    /// MSVC's STL (the Windows client). The set is 0x10 bytes: a pointer to the head node, then the size. The
    /// head's parent link (`+0x8`) is the root. A node keeps left at `+0x0`, right at `+0x10`, an is-nil byte at
    /// `+0x19` and its key at `+0x1c`; a missing child is the head, whose is-nil byte is set.
    Msvc,
}

impl SetAbi {
    /// Bytes from one panel's set to the next in `CGuiInGame`.
    #[inline]
    pub const fn stride(self) -> usize {
        match self {
            SetAbi::Libstdcxx => 0x30,
            SetAbi::Msvc => 0x10,
        }
    }
}

/// Reads of engine memory, so the walk is the same over the live client and over a test buffer. Each returns
/// `None` for an address it will not read.
pub trait PanelMem {
    fn ptr(&self, addr: usize) -> Option<usize>;
    fn u32(&self, addr: usize) -> Option<u32>;
    fn u8(&self, addr: usize) -> Option<u8>;
}

/// Whether `panel` is one the engine keeps a set for.
#[inline]
pub const fn valid_panel(panel: i32) -> bool {
    panel >= 0 && panel < PANEL_COUNT
}

/// Address of `panel`'s set, given the address of panel 0's; `None` for a panel the engine has no set for.
#[inline]
pub fn set_addr(abi: SetAbi, sets_base: usize, panel: i32) -> Option<usize> {
    if sets_base == 0 || !valid_panel(panel) {
        return None;
    }
    sets_base.checked_add(abi.stride().checked_mul(panel as usize)?)
}

/// Whether the set at `set` holds `key`. Anything unreadable, or a tree deeper than [`MAX_DEPTH`], is "no".
pub fn set_contains<M: PanelMem>(mem: &M, abi: SetAbi, set: usize, key: u32) -> bool {
    match abi {
        SetAbi::Libstdcxx => {
            let Some(mut node) = set.checked_add(0x10).and_then(|a| mem.ptr(a)) else {
                return false;
            };
            for _ in 0..MAX_DEPTH {
                if node == 0 {
                    return false;
                }
                let Some(k) = node.checked_add(0x20).and_then(|a| mem.u32(a)) else {
                    return false;
                };
                if k == key {
                    return true;
                }
                let link = if key < k { 0x10 } else { 0x18 };
                let Some(next) = node.checked_add(link).and_then(|a| mem.ptr(a)) else {
                    return false;
                };
                node = next;
            }
            false
        }
        SetAbi::Msvc => {
            let Some(head) = mem.ptr(set) else {
                return false;
            };
            if head == 0 {
                return false;
            }
            let Some(mut node) = head.checked_add(0x8).and_then(|a| mem.ptr(a)) else {
                return false;
            };
            for _ in 0..MAX_DEPTH {
                if node == 0 || node == head {
                    return false;
                }
                match node.checked_add(0x19).and_then(|a| mem.u8(a)) {
                    Some(0) => {}
                    _ => return false,
                }
                let Some(k) = node.checked_add(0x1c).and_then(|a| mem.u32(a)) else {
                    return false;
                };
                if k == key {
                    return true;
                }
                let link = if key < k { 0x0 } else { 0x10 };
                let Some(next) = node.checked_add(link).and_then(|a| mem.ptr(a)) else {
                    return false;
                };
                node = next;
            }
            false
        }
    }
}

/// Whether the server has `panel` disabled for `target`: its set holds `target`, or holds `OBJECT_INVALID`
/// (a disable naming no object). This is the lookup `CGuiInGame::GetGuiPanelIsDisabled` makes, without the
/// rest of that function: it does not look at whether the stock panel is open, and it sends the server nothing.
pub fn panel_disabled<M: PanelMem>(mem: &M, abi: SetAbi, sets_base: usize, panel: i32, target: u32) -> bool {
    let Some(set) = set_addr(abi, sets_base, panel) else {
        return false;
    };
    set_contains(mem, abi, set, OBJECT_INVALID) || (target != OBJECT_INVALID && set_contains(mem, abi, set, target))
}

/// Whether a window that stands in for a panel is blocked this frame: the server has the panel disabled, and
/// the window was not opened by the server itself (`PopUpGUIPanel` opens a panel the server has disabled, and
/// the engine leaves it open).
#[inline]
pub const fn window_blocked(disabled: bool, server_opened: bool) -> bool {
    disabled && !server_opened
}

/// Whether an attempt to open a panel is refused: the server has it disabled and is not the one opening it
/// (`server_popup` is the engine's flag for the length of a `PopUpGUIPanel` call).
#[inline]
pub const fn open_refused(disabled: bool, server_popup: bool) -> bool {
    disabled && !server_popup
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A buffer standing at a made-up base address.
    struct Buf {
        base: usize,
        bytes: RefCell<Vec<u8>>,
    }

    impl Buf {
        fn new(base: usize, len: usize) -> Self {
            Self { base, bytes: RefCell::new(vec![0; len]) }
        }
        fn put(&self, addr: usize, v: &[u8]) {
            let o = addr - self.base;
            self.bytes.borrow_mut()[o..o + v.len()].copy_from_slice(v);
        }
        fn put_ptr(&self, addr: usize, v: usize) {
            self.put(addr, &(v as u64).to_le_bytes());
        }
        fn get<const N: usize>(&self, addr: usize) -> Option<[u8; N]> {
            let o = addr.checked_sub(self.base)?;
            let b = self.bytes.borrow();
            b.get(o..o.checked_add(N)?)?.try_into().ok()
        }
    }

    impl PanelMem for Buf {
        fn ptr(&self, addr: usize) -> Option<usize> {
            self.get::<8>(addr).map(|b| u64::from_le_bytes(b) as usize)
        }
        fn u32(&self, addr: usize) -> Option<u32> {
            self.get::<4>(addr).map(u32::from_le_bytes)
        }
        fn u8(&self, addr: usize) -> Option<u8> {
            self.get::<1>(addr).map(|b| b[0])
        }
    }

    const BASE: usize = 0x10_000;
    const SETS: usize = BASE + 0x100;
    const NODES: usize = BASE + 0x1000;
    const NODE: usize = 0x40;

    /// Lays `keys` (sorted) out as a balanced tree of nodes from `*next`, returning the subtree's root or `nil`.
    fn build(buf: &Buf, abi: SetAbi, keys: &[u32], nil: usize, next: &mut usize) -> usize {
        if keys.is_empty() {
            return nil;
        }
        let mid = keys.len() / 2;
        let node = *next;
        *next += NODE;
        let l = build(buf, abi, &keys[..mid], nil, next);
        let r = build(buf, abi, &keys[mid + 1..], nil, next);
        match abi {
            SetAbi::Libstdcxx => {
                buf.put_ptr(node + 0x10, l);
                buf.put_ptr(node + 0x18, r);
                buf.put(node + 0x20, &keys[mid].to_le_bytes());
            }
            SetAbi::Msvc => {
                buf.put_ptr(node, l);
                buf.put_ptr(node + 0x10, r);
                buf.put(node + 0x19, &[0]);
                buf.put(node + 0x1c, &keys[mid].to_le_bytes());
            }
        }
        node
    }

    /// A `CGuiInGame` set array where `panel` holds `keys` and every other panel is empty.
    fn sets(abi: SetAbi, panel: i32, keys: &[u32]) -> Buf {
        let buf = Buf::new(BASE, 0x4000);
        let mut sorted = keys.to_vec();
        sorted.sort_unstable();
        let mut next = NODES;
        for p in 0..PANEL_COUNT {
            let set = set_addr(abi, SETS, p).unwrap();
            let mine: &[u32] = if p == panel { &sorted } else { &[] };
            match abi {
                SetAbi::Libstdcxx => {
                    let root = build(&buf, abi, mine, 0, &mut next);
                    buf.put_ptr(set + 0x10, root);
                }
                SetAbi::Msvc => {
                    let head = next;
                    next += NODE;
                    buf.put(head + 0x19, &[1]);
                    let root = build(&buf, abi, mine, head, &mut next);
                    buf.put_ptr(head + 0x8, root);
                    buf.put_ptr(set, head);
                }
            }
        }
        buf
    }

    #[test]
    fn strides_match_the_two_builds() {
        assert_eq!(set_addr(SetAbi::Libstdcxx, 0x438, PANEL_MINIMAP), Some(0x438 + 0x60));
        assert_eq!(set_addr(SetAbi::Msvc, 0x3d0, PANEL_MINIMAP), Some(0x3d0 + 0x20));
        assert_eq!(set_addr(SetAbi::Msvc, 0x3d0, PANEL_COUNT), None);
        assert_eq!(set_addr(SetAbi::Msvc, 0x3d0, -1), None);
        assert_eq!(set_addr(SetAbi::Libstdcxx, 0, PANEL_MINIMAP), None);
    }

    #[test]
    fn an_empty_set_disables_nothing() {
        for abi in [SetAbi::Libstdcxx, SetAbi::Msvc] {
            let buf = sets(abi, PANEL_MINIMAP, &[]);
            for p in 0..PANEL_COUNT {
                assert!(!panel_disabled(&buf, abi, SETS, p, OBJECT_INVALID), "{abi:?} panel {p}");
                assert!(!panel_disabled(&buf, abi, SETS, p, 0x1234), "{abi:?} panel {p}");
            }
        }
    }

    #[test]
    fn a_disable_with_no_target_covers_every_target() {
        for abi in [SetAbi::Libstdcxx, SetAbi::Msvc] {
            let buf = sets(abi, PANEL_MINIMAP, &[OBJECT_INVALID]);
            assert!(panel_disabled(&buf, abi, SETS, PANEL_MINIMAP, OBJECT_INVALID), "{abi:?}");
            assert!(panel_disabled(&buf, abi, SETS, PANEL_MINIMAP, 0x55), "{abi:?}");
            assert!(!panel_disabled(&buf, abi, SETS, PANEL_INVENTORY, 0x55), "{abi:?} other panel");
            assert!(!panel_disabled(&buf, abi, SETS, PANEL_COMPASS, OBJECT_INVALID), "{abi:?} neighbour");
        }
    }

    #[test]
    fn a_targeted_disable_covers_that_target_only() {
        for abi in [SetAbi::Libstdcxx, SetAbi::Msvc] {
            let keys = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60, 0x70];
            let buf = sets(abi, PANEL_SPELLBOOK, &keys);
            for k in keys {
                assert!(panel_disabled(&buf, abi, SETS, PANEL_SPELLBOOK, k), "{abi:?} {k:#x}");
            }
            for k in [0x0, 0x11, 0x45, 0x71, 0xFFFF_FFFF] {
                assert!(!panel_disabled(&buf, abi, SETS, PANEL_SPELLBOOK, k), "{abi:?} {k:#x}");
            }
            assert!(!panel_disabled(&buf, abi, SETS, PANEL_SPELLBOOK, OBJECT_INVALID), "{abi:?} no blanket");
        }
    }

    #[test]
    fn unreadable_or_looping_memory_is_not_disabled() {
        for abi in [SetAbi::Libstdcxx, SetAbi::Msvc] {
            let buf = sets(abi, PANEL_MINIMAP, &[OBJECT_INVALID]);
            assert!(!panel_disabled(&buf, abi, 0x7000_0000, PANEL_MINIMAP, 1), "{abi:?} outside the buffer");
        }
        // A node whose links point back at itself never ends; the depth bound does.
        let buf = Buf::new(BASE, 0x4000);
        let set = set_addr(SetAbi::Libstdcxx, SETS, PANEL_MINIMAP).unwrap();
        buf.put_ptr(set + 0x10, NODES);
        buf.put_ptr(NODES + 0x10, NODES);
        buf.put_ptr(NODES + 0x18, NODES);
        buf.put(NODES + 0x20, &5u32.to_le_bytes());
        assert!(!panel_disabled(&buf, SetAbi::Libstdcxx, SETS, PANEL_MINIMAP, 9));
        let buf = Buf::new(BASE, 0x4000);
        let set = set_addr(SetAbi::Msvc, SETS, PANEL_MINIMAP).unwrap();
        let head = NODES;
        let node = NODES + NODE;
        buf.put_ptr(set, head);
        buf.put(head + 0x19, &[1]);
        buf.put_ptr(head + 0x8, node);
        buf.put_ptr(node, node);
        buf.put_ptr(node + 0x10, node);
        buf.put(node + 0x1c, &5u32.to_le_bytes());
        assert!(!panel_disabled(&buf, SetAbi::Msvc, SETS, PANEL_MINIMAP, 9));
    }

    #[test]
    fn the_server_may_open_what_it_disabled() {
        assert!(open_refused(true, false));
        assert!(!open_refused(true, true));
        assert!(!open_refused(false, false));
        assert!(window_blocked(true, false));
        assert!(!window_blocked(true, true));
        assert!(!window_blocked(false, false));
    }
}
