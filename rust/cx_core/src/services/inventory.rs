//! Verus-verified inventory grid packing, wire-row flipping, worn-slot resolution,
//! silent worn-slot warm-up state machine, label dirty tracking, loot page stepping,
//! gold prompt arithmetic, and world drop/take-all rules
//! (`managed/Services/Inventory/InventoryModel.cs`, `WornWarmup.cs`,
//! `InventoryLabelState.cs`, `GoldPrompt.cs`, `InventoryWindow.Loot.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Engine's `OBJECT_INVALID`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INVALID_OID: u32 = 0x7f00_0000;

/// Backpack grid dimensions (`InventoryModel.Cols/Rows/Pages/MaxItems`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAG_COLS: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAG_ROWS: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAG_PAGES: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAG_MAX_ITEMS: usize = 512;

/// Open-container loot grid dimensions (`LootModel.Cols/Rows/MaxPages/MaxItems`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOT_COLS: i32 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOT_ROWS: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOT_MAX_PAGES: i32 = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOOT_MAX_ITEMS: usize = 2048;

/// Maximum backpack item ids remembered in one session (`InventoryNative.MaxSeen`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SEEN: usize = BAG_MAX_ITEMS * 4;

/// Paper-doll equip slot count (`InventoryModel.Slots.Length`) and creature equipped array count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_COUNT: usize = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EQUIPPED_ITEMS_COUNT: usize = 18;

/// `INVENTORY_SLOT_*` bitmasks in `CPanelInvEquip::pEquipNames` (`InventoryModel.Slots`) order.
pub const SLOT_MASKS: [u32; SLOT_COUNT] = [
    0x1000, // bullets
    0x2000, // bolts
    0x0800, // arrows
    0x0080, // leftring
    0x0010, // righthand
    0x0400, // belt
    0x0001, // head
    0x0002, // chest
    0x0004, // boots
    0x0100, // rightring
    0x0020, // lefthand
    0x0008, // arms
    0x0040, // cloak
    0x0200, // neck
];

/// The head's slot mask; its bit is index 0 of `CNWCCreature::EquippedItems`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEAD_SLOT_MASK: u32 = 0x0001;

/// The head's place in `SLOT_MASKS` order.
pub const HEAD_SLOT_INDEX: usize = 6;

/// Bit positions `log2(SLOT_MASKS[i])` indexing `CNWCCreature::EquippedItems[18]`.
pub const SLOT_BITS: [usize; SLOT_COUNT] = [12, 13, 11, 7, 4, 10, 0, 1, 2, 8, 5, 3, 6, 9];

/// Wire cell sentinel when the server picks a free cell (`InventoryWindow.AutoCell`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AUTO_CELL: i32 = 0xff;

/// `CGuiBarterInvBox::GetGuiObjType` tag (`'Bart'`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BARTER_BOX_TAG: i32 = 0x4261_7274;

/// `CGuiStoreInvBox::GetGuiObjType` tag (`'Stor'`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_BOX_TAG: i32 = 0x5374_6f72;

/// `CCustomCreaturePortrait::GetGuiObjType`'s tag (`'CrPt'`): a creature portrait on the party bar.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PORTRAIT_TAG: i32 = 0x4372_5074;

/// `ITEM_PROPERTY_CAST_SPELL` (`itempropdef.2da` row 15).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAST_SPELL_PROPERTY: u16 = 15;

/// `SetButtonItem` "no property" word (`InventoryNative.QuickItemProp`).
pub const QUICK_ITEM_PROP: i32 = 0x00ff_00ff;

/// `Input_UseItem` "no item property" wire sentinel (`InventoryNative.NoProperty`).
pub const NO_PROPERTY: u8 = 0xff;

/// `CGameObject` type bytes (`InventoryNative.TypeCreature / TypeItem`).
pub const TYPE_CREATURE: u8 = 5;
pub const TYPE_ITEM: u8 = 6;

/// `GetGameobjectHit` object types (`InventoryNative.HitCreature / HitItem / HitPlaceable`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_CREATURE: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_ITEM: i32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_PLACEABLE: i32 = 9;

/// Potion base item ids (`InventoryNative.BasePotion / BaseCraftedPotion`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BASE_POTION: i32 = 49;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BASE_CRAFTED_POTION: i32 = 104;

/// `CNWCItem::ActivateRadialMenu` flags.
pub const RADIAL_GROUND: i32 = 0;
pub const RADIAL_POSSESSED: i32 = 1;
pub const RADIAL_EQUIPPED: i32 = 3;

/// `ALL_ASSOCIATES_CAN_INTERACT` FNV-1a-64 ruleset key.
pub const ALL_ASSOCIATES_CAN_INTERACT: u64 = 0x6545_0e9d_b61e_0246;

/// `CHitInfo::Reset` pick mask (`InventoryNative.HitMask`).
pub const HIT_MASK: i64 = -0x4000_0001;

/// `EngineLayout.SizeOfHitInfo` (128 bytes).
pub const SIZEOF_HIT_INFO: usize = 0x80;

/// `EngineLayout.QuickbarButtonCount` (36 inline quick buttons).
pub const QUICKBAR_BUTTON_COUNT: i32 = 36;

/// Maximum label lines read from `CAurString`.
pub const MAX_LABEL_LINES: i32 = 4;

/// `InvItemData.flags` bitmask constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_GHOST: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_STACKABLE: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_CONTAINER: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_CAST_SPELL: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_UNUSABLE: u32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ITEM_FLAG_UNIDENTIFIED: u32 = 32;

/// `WorldHit.kind` discriminants matching C# `WorldKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WORLD_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WORLD_GROUND: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WORLD_OBJECT: u8 = 2;

/// Drop verb codes returned by `drop_verb_code`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERB_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERB_DROP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERB_USE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERB_BARTER: u8 = 3;

/// `WornWarmupState.phase` discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_PHASE_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_PHASE_IN_FLIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_PHASE_DONE: u8 = 2;

/// `WarmupAction` discriminants matching C# `WarmupAction`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_ACT_START: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_ACT_FINISH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_ACT_CANCEL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WARMUP_ACT_CANCEL_AND_CLOSE: u8 = 4;

/// `InvGrabState.phase` discriminants for inventory item drag / one-click grab gestures.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PHASE_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PHASE_PRESSED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PHASE_DRAGGING: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PHASE_STICKY: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PHASE_EAT_UP: u8 = 4;

/// Transition outcomes returned by `grab_*` functions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_ARMED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_CLICK: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_PICK_UP: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_DROP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_DOUBLE_CLICK: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_CANCEL: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_ACT_EAT: u8 = 7;

/// Maximum 9-digit gold amount (`GoldPrompt.MaxDigits == 9`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GOLD_MAX_TYPED: i64 = 999_999_999;

/// SDL modifier masks matching `SdlKeymod.Shift` and `SdlKeymod.Ctrl`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_KMOD_SHIFT: i32 = 0x0003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_KMOD_CTRL: i32 = 0x00C0;

/// Gold prompt chip count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GOLD_CHIP_COUNT: usize = 6;

/// Inbound server-to-player packet frame marker (`CNWCMessage::HandleServerToPlayerMessage`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_FRAME_MARKER: u8 = b'P';

/// Inbound server-to-player major message types that can mutate non-streamed backpack pages
/// or change the server's streamed backpack panel (`CNWCMessage::HandleServerToPlayerMessage`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_STORE: u8 = 0x07;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_GUI_INVENTORY: u8 = 0x0d;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_DIALOG: u8 = 0x14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_BARTER: u8 = 0x23;

/// Minor opcodes verified against `CNWCMessage::HandleServerToPlayer*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_STORE_CONFIRM: u8 = 0x03;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_STORE_CLOSE: u8 = 0x06;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_GUI_INV_SELECT_PANEL: u8 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_DIALOG_ENTRY: u8 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_DIALOG_CLOSE: u8 = 0x05;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_BARTER_CLOSE: u8 = 0x04;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_BARTER_ACCEPT: u8 = 0x0a;

/// Offset of a `CNWMessage` frame's byte stream: after the marker, major, minor and the `u32` stream end
/// (`CNWMessage::CreateWriteMessage` starts writing at 7).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_BYTE_STREAM_START: usize = 7;

/// Classification discriminants returned by `classify_inbound_inv_packet`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_INV_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_INV_SELECT_PANEL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_INV_EXTERNAL_CHANGE: u8 = 2;

/// Flat C-ABI item snapshot written by `cx_host` into caller-supplied buffers.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct InvItemData {
    pub oid: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub stack: i32,
    pub base_id: i32,
    pub slot_mask: u32,
    pub flags: u32,
}

impl Default for InvItemData {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::empty()
    }
}

impl InvItemData {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn empty() -> Self {
        Self {
            oid: INVALID_OID,
            x: -1,
            y: -1,
            w: 1,
            h: 1,
            stack: 0,
            base_id: 0,
            slot_mask: 0,
            flags: 0,
        }
    }
}

/// Minimal item footprint rectangle used for grid packing and reading-order scans.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct InvRect {
    pub oid: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Snapshot of creature fields that drive `CPanelInventory::SetCharacterData` labels.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LabelKey {
    pub creature_id: u32,
    pub has_stats: u8,
    pub strength: u8,
    pub armor_class: i16,
    pub expertise: u8,
    pub improved_expertise: u8,
    pub _pad: u16,
}

/// Dirty-tracking state for cached AC / max-weight labels (`InventoryLabelState`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct LabelState {
    pub last: LabelKey,
    pub has_last: u8,
    pub stale: u8,
    pub _pad: u16,
}

impl Default for LabelState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl LabelState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            last: LabelKey {
                creature_id: 0,
                has_stats: 0,
                strength: 0,
                armor_class: 0,
                expertise: 0,
                improved_expertise: 0,
                _pad: 0,
            },
            has_last: 0,
            stale: 1,
            _pad: 0,
        }
    }
}

/// State of the one-shot silent worn-slot warm-up (`WornWarmup`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WornWarmupState {
    pub phase: u8,
    pub _pad: [u8; 7],
    pub started_at: i64,
    pub equip_seq_at: i32,
    pub bag_seq_at: i32,
}

/// Numeric core of `GoldPrompt` (`max`, `amount`, and `replace`-on-first-digit).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GoldPromptCore {
    pub max: i32,
    pub amount: i32,
    pub replace: u8,
    pub _pad: [u8; 3],
}

/// Pure state of an inventory item drag / one-click-grab gesture (`InventoryWindow`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct InvGrabState {
    pub phase: u8,
    pub _pad: [u8; 3],
}

/// World hit result matching `WorldHit`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WorldHitData {
    pub kind: u8,
    pub _pad: [u8; 3],
    pub oid: u32,
    pub obj_type: i32,
    pub px: f32,
    pub py: f32,
    pub pz: f32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExInvRect(InvRect);

#[verifier::external_type_specification]
pub struct ExLabelKey(LabelKey);

#[verifier::external_type_specification]
pub struct ExLabelState(LabelState);

#[verifier::external_type_specification]
pub struct ExWornWarmupState(WornWarmupState);

#[verifier::external_type_specification]
pub struct ExGoldPromptCore(GoldPromptCore);

#[verifier::external_type_specification]
pub struct ExInvGrabState(InvGrabState);

/// Spec view of `SLOT_BITS[i]` for `0 <= i < 14`.
pub open spec fn slot_bit_spec(i: usize) -> usize {
    if i == 0 { 12 }
    else if i == 1 { 13 }
    else if i == 2 { 11 }
    else if i == 3 { 7 }
    else if i == 4 { 4 }
    else if i == 5 { 10 }
    else if i == 6 { 0 }
    else if i == 7 { 1 }
    else if i == 8 { 2 }
    else if i == 9 { 8 }
    else if i == 10 { 5 }
    else if i == 11 { 3 }
    else if i == 12 { 6 }
    else { 9 }
}

/// Spec view of axis-aligned rectangle overlap on integer grid cells.
pub open spec fn rects_overlap_spec(
    ax: int, ay: int, aw: int, ah: int,
    bx: int, by: int, bw: int, bh: int,
) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

/// Spec view of `LabelKey` equality (ignoring padding).
pub open spec fn label_key_eq_spec(a: LabelKey, b: LabelKey) -> bool {
    a.creature_id == b.creature_id
        && a.has_stats == b.has_stats
        && a.strength == b.strength
        && a.armor_class == b.armor_class
        && a.expertise == b.expertise
        && a.improved_expertise == b.improved_expertise
}

} // verus!

/// Map paper-doll slot index `0..14` to its `CNWCCreature::EquippedItems[18]` index.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        i < SLOT_COUNT,
    ensures
        r < EQUIPPED_ITEMS_COUNT,
        r == slot_bit_spec(i),
))]
pub const fn slot_bit_of_index(i: usize) -> usize {
    match i {
        0 => 12,
        1 => 13,
        2 => 11,
        3 => 7,
        4 => 4,
        5 => 10,
        6 => 0,
        7 => 1,
        8 => 2,
        9 => 8,
        10 => 5,
        11 => 3,
        12 => 6,
        _ => 9,
    }
}

#[cfg(verus_keep_ghost)]
verus! {

/// Helper lemma for nonlinear quotient/remainder of `page * rows + local`.
pub proof fn lemma_pack_div_mod(page: int, local: int, rows: int)
    requires
        rows > 0,
        page >= 0,
        0 <= local < rows,
    ensures
        (page * rows + local) / rows == page,
        (page * rows + local) % rows == local,
{
    vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(
        page * rows + local,
        rows,
        page,
        local,
    );
}

/// Helper lemma for modular wrap-around stepping in `loot_step_plan`.
pub proof fn lemma_wrap_step(a: int, b: int, m: int)
    requires
        m >= 2,
        0 <= a < m,
        0 <= b < m,
        a != b,
    ensures
        ({
            let fwd = if b >= a { b - a } else { b - a + m };
            let back = m - fwd;
            (1 <= fwd < m && 1 <= back < m)
            && (fwd <= back ==> (1 <= fwd <= m / 2 && (a + fwd) % m == b))
            && (fwd > back ==> (1 <= back <= m / 2 && (a + m - back) % m == b))
        }),
{
    let fwd = if b >= a { b - a } else { b - a + m };
    let back = m - fwd;
    if b >= a {
        assert(a + fwd == b);
        assert(0 <= b < m);
        assert((a + fwd) % m == b) by (nonlinear_arith)
            requires m >= 2, 0 <= b < m, a + fwd == b;
        assert(a + m - back == b);
        assert((a + m - back) % m == b) by (nonlinear_arith)
            requires m >= 2, 0 <= b < m, a + m - back == b;
    } else {
        assert(a + fwd == b + m);
        assert((a + fwd) % m == b) by (nonlinear_arith)
            requires m >= 2, 0 <= b < m, a + fwd == b + m;
        assert(a + m - back == b + m);
        assert((a + m - back) % m == b) by (nonlinear_arith)
            requires m >= 2, 0 <= b < m, a + m - back == b + m;
    }
}

/// Proof that `flip_row` is an involution on every valid footprint row.
pub proof fn lemma_flip_row_involution(y: i32, h: i32, rows: i32)
    requires
        0 <= y <= 100_000,
        1 <= rows <= 64,
        1 <= h <= rows,
        (y % rows) + h <= rows,
    ensures
        ({
            let page = y / rows;
            let local = y % rows;
            let f1 = page * rows + (rows - local - h);
            let f2 = (f1 / (rows as int)) * rows + (rows - (f1 % (rows as int)) - h);
            f2 == y
        }),
{
    let page = y / rows;
    let local = y % rows;
    let fl = rows - local - h;
    assert(0 <= fl && fl < rows);
    assert((page as int) * (rows as int) + (local as int) == (y as int)) by (nonlinear_arith)
        requires 0 <= y, rows > 0, page == y / rows, local == y % rows;
    lemma_pack_div_mod(page as int, fl as int, rows as int);
    assert(rows - fl - h == local);
}

} // verus!

/// Convert a wire row `y` (row 0 at page bottom) to a display row (row 0 at page top), and back.
///
/// Involution within any `rows`-tall page for a footprint of height `h`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= y <= 100_000,
        1 <= rows <= 64,
        1 <= h <= rows,
        (y % rows) + h <= rows,
    ensures
        0 <= r <= 100_064,
        r / rows == y / rows,
        0 <= r % rows,
        (r % rows) + h <= rows,
        (r % rows) == rows - (y % rows) - h,
))]
pub fn flip_row(y: i32, h: i32, rows: i32) -> i32 {
    let page = ((y as u32) / (rows as u32)) as i32;
    let local = ((y as u32) % (rows as u32)) as i32;
    let flipped_local = rows - local - h;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (page as int) * (rows as int) <= (y as int)) by (nonlinear_arith)
            requires 0 <= y, rows > 0, page == (y as int) / (rows as int);
    }
    let res = page * rows + flipped_local;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_div_mod(page as int, flipped_local as int, rows as int);
        assert((res as int) == (page as int) * (rows as int) + (flipped_local as int));
        assert((res % rows) as int == (flipped_local as int));
    }
    res
}

/// Clamp a dragged `w`x`h` footprint over cell `(hx, hy)` onto `hy`'s page,
/// matching `InventoryWindow.Footprint`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        0 <= hx <= 1000,
        0 <= hy <= 100_000,
        -1000 <= grab_cx <= 1000,
        -1000 <= grab_cy <= 1000,
        1 <= cols <= 64,
        1 <= rows <= 64,
        1 <= w <= 64,
        1 <= h <= 64,
    ensures
        res.0 >= 0,
        w <= cols ==> res.0 + w <= cols,
        w > cols ==> res.0 == 0,
        res.1 / rows == hy / rows,
        res.1 % rows >= 0,
        h <= rows ==> (res.1 % rows) + h <= rows,
        h > rows ==> res.1 % rows == 0,
))]
pub fn footprint_clamp(
    hx: i32,
    hy: i32,
    grab_cx: i32,
    grab_cy: i32,
    w: i32,
    h: i32,
    cols: i32,
    rows: i32,
) -> (i32, i32) {
    let page = hy / rows;
    let max_x = if cols > w { cols - w } else { 0 };
    let raw_x = hx - grab_cx;
    let out_x = if raw_x < 0 {
        0
    } else if raw_x > max_x {
        max_x
    } else {
        raw_x
    };

    let max_ly = if rows > h { rows - h } else { 0 };
    let raw_ly = (hy % rows) - grab_cy;
    let out_ly = if raw_ly < 0 {
        0
    } else if raw_ly > max_ly {
        max_ly
    } else {
        raw_ly
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (page as int) * (rows as int) <= (hy as int)) by (nonlinear_arith)
            requires 0 <= hy, rows > 0, page == hy / rows;
        lemma_pack_div_mod(page as int, out_ly as int, rows as int);
    }
    (out_x, page * rows + out_ly)
}

/// True when two integer cell rectangles overlap.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        -100_000 <= ax <= 100_000,
        -100_000 <= ay <= 100_000,
        0 <= aw <= 1000,
        0 <= ah <= 1000,
        -100_000 <= bx <= 100_000,
        -100_000 <= by <= 100_000,
        0 <= bw <= 1000,
        0 <= bh <= 1000,
    ensures
        r == rects_overlap_spec(ax as int, ay as int, aw as int, ah as int, bx as int, by as int, bw as int, bh as int),
))]
pub const fn rects_overlap(
    ax: i32,
    ay: i32,
    aw: i32,
    ah: i32,
    bx: i32,
    by: i32,
    bw: i32,
    bh: i32,
) -> bool {
    ax < bx + bw && ax + aw > bx && ay < by + bh && ay + ah > by
}

/// Check whether a `w`x`h` footprint at `(x, y)` fits within `[0, cols)` x `[0, pages * rows)`
/// without crossing a page boundary and without overlapping any item in `items` other than `ignore`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        1 <= cols <= 64,
        1 <= rows <= 64,
        0 <= pages <= 255,
        1 <= w <= 64,
        1 <= h <= 64,
        -100_000 <= x <= 100_000,
        -100_000 <= y <= 100_000,
        forall|k: int| 0 <= k < items.len() ==>
            -100_000 <= (#[trigger] items[k]).x <= 100_000
            && -100_000 <= items[k].y <= 100_000
            && 0 <= items[k].w <= 1000
            && 0 <= items[k].h <= 1000,
    ensures
        ok <==> (
            x >= 0 && y >= 0
            && x + w <= cols
            && (y % rows) + h <= rows
            && y / rows < pages
            && forall|k: int| 0 <= k < items.len() && items[k].oid != ignore ==>
                !rects_overlap_spec(
                    x as int, y as int, w as int, h as int,
                    (#[trigger] items[k]).x as int, items[k].y as int, items[k].w as int, items[k].h as int
                )
        ),
))]
pub fn fits_grid(
    items: &[InvRect],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    ignore: u32,
    cols: i32,
    rows: i32,
    pages: i32,
) -> bool {
    if x < 0 || y < 0 {
        return false;
    }
    let local = y % rows;
    if x + w > cols || local + h > rows || y / rows >= pages {
        return false;
    }
    let mut i: usize = 0;
    while i < items.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= items.len(),
                0 <= x <= 100_000,
                0 <= y <= 100_000,
                1 <= w <= 64,
                1 <= h <= 64,
                1 <= cols <= 64,
                1 <= rows <= 64,
                0 <= pages <= 255,
                x + w <= cols,
                (y % rows) + h <= rows,
                y / rows < pages,
                forall|k: int| 0 <= k < items.len() ==>
                    -100_000 <= (#[trigger] items@[k]).x <= 100_000
                    && -100_000 <= items@[k].y <= 100_000
                    && 0 <= items@[k].w <= 1000
                    && 0 <= items@[k].h <= 1000,
                forall|k: int| 0 <= k < i && items@[k].oid != ignore ==>
                    !rects_overlap_spec(
                        x as int, y as int, w as int, h as int,
                        (#[trigger] items@[k]).x as int, items@[k].y as int, items@[k].w as int, items@[k].h as int
                    ),
            ]);
            verus_builtin::decreases(items.len() - i);
        });
        let it = items[i];
        if it.oid != ignore && rects_overlap(x, y, w, h, it.x, it.y, it.w, it.h) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(items@[i as int].oid != ignore && rects_overlap_spec(
                    x as int, y as int, w as int, h as int,
                    items@[i as int].x as int, items@[i as int].y as int,
                    items@[i as int].w as int, items@[i as int].h as int,
                ));
            }
            return false;
        }
        i += 1;
    }
    true
}

/// Find the first free cell for a `w`x`h` footprint across `pages`, starting at `from_page`
/// and skipping pages where `blank_pages[page] != 0`.
/// Walks column by column, bottom row up (`CGuiMultiInvbox::FindEmptyIconPosition`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        1 <= cols <= 64,
        1 <= rows <= 64,
        1 <= pages <= 255,
        0 <= from_page < pages,
        1 <= w <= 64,
        1 <= h <= 64,
        blank_pages.len() >= pages as usize,
        forall|k: int| 0 <= k < items.len() ==>
            -100_000 <= (#[trigger] items[k]).x <= 100_000
            && -100_000 <= items[k].y <= 100_000
            && 0 <= items[k].w <= 1000
            && 0 <= items[k].h <= 1000,
    ensures
        res.0 ==> (
            0 <= res.1 && res.1 + w <= cols
            && 0 <= res.2 && res.2 / rows < pages
            && (res.2 % rows) + h <= rows
            && blank_pages[(res.2 / rows) as int] == 0
            && forall|k: int| 0 <= k < items.len() && items[k].oid != INVALID_OID ==>
                !rects_overlap_spec(
                    res.1 as int, res.2 as int, w as int, h as int,
                    (#[trigger] items[k]).x as int, items[k].y as int, items[k].w as int, items[k].h as int
                )
        ),
        !res.0 ==> (res.1 == -1 && res.2 == -1),
))]
pub fn first_free_cell(
    items: &[InvRect],
    blank_pages: &[u8],
    w: i32,
    h: i32,
    from_page: i32,
    cols: i32,
    rows: i32,
    pages: i32,
) -> (bool, i32, i32) {
    if w > cols || h > rows {
        return (false, -1, -1);
    }
    let mut p: i32 = 0;
    while p < pages {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= p <= pages,
                1 <= cols <= 64,
                1 <= rows <= 64,
                1 <= pages <= 255,
                0 <= from_page < pages,
                1 <= w <= cols,
                1 <= h <= rows,
                blank_pages.len() >= pages as usize,
                forall|k: int| 0 <= k < items.len() ==>
                    -100_000 <= (#[trigger] items@[k]).x <= 100_000
                    && -100_000 <= items@[k].y <= 100_000
                    && 0 <= items@[k].w <= 1000
                    && 0 <= items@[k].h <= 1000,
            ]);
            verus_builtin::decreases(pages - p);
        });
        let page = (from_page + p) % pages;
        if blank_pages[page as usize] == 0 {
            let mut cx: i32 = 0;
            while cx + w <= cols {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        0 <= cx <= cols,
                        0 <= page < pages,
                        blank_pages.len() >= pages as usize,
                        blank_pages@[page as int] == 0,
                        1 <= cols <= 64,
                        1 <= rows <= 64,
                        1 <= pages <= 255,
                        1 <= w <= cols,
                        1 <= h <= rows,
                        forall|k: int| 0 <= k < items.len() ==>
                            -100_000 <= (#[trigger] items@[k]).x <= 100_000
                            && -100_000 <= items@[k].y <= 100_000
                            && 0 <= items@[k].w <= 1000
                            && 0 <= items@[k].h <= 1000,
                    ]);
                    verus_builtin::decreases(cols - cx);
                });
                let mut ly: i32 = rows - h;
                while ly >= 0 {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            -1 <= ly <= rows - h,
                            0 <= cx && cx + w <= cols,
                            0 <= page < pages,
                            blank_pages.len() >= pages as usize,
                            blank_pages@[page as int] == 0,
                            1 <= cols <= 64,
                            1 <= rows <= 64,
                            1 <= pages <= 255,
                            1 <= w <= cols,
                            1 <= h <= rows,
                            forall|k: int| 0 <= k < items.len() ==>
                                -100_000 <= (#[trigger] items@[k]).x <= 100_000
                                && -100_000 <= items@[k].y <= 100_000
                                && 0 <= items@[k].w <= 1000
                                && 0 <= items@[k].h <= 1000,
                        ]);
                        verus_builtin::decreases(ly + 1);
                    });
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(0 <= (page as int) * (rows as int) <= 255 * 64) by (nonlinear_arith)
                            requires 0 <= page < pages, 1 <= pages <= 255, 1 <= rows <= 64;
                        lemma_pack_div_mod(page as int, ly as int, rows as int);
                    }
                    let gy = page * rows + ly;
                    if fits_grid(items, cx, gy, w, h, INVALID_OID, cols, rows, pages) {
                        return (true, cx, gy);
                    }
                    ly -= 1;
                }
                cx += 1;
            }
        }
        p += 1;
    }
    (false, -1, -1)
}

/// The creature's worn ids without a helmet that was taken off. A confirmed unequip empties every creature slot but
/// the head, which waits for an appearance update; the server sends none for a helmet hidden when equipped, so the id
/// would stay for good. The item's own slot field (`head_item_slot`) is reset either way, so it decides.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        forall|k: int| 0 <= k < EQUIPPED_ITEMS_COUNT ==>
            out[k] == (if k == 0 && head_item_slot != HEAD_SLOT_MASK {
                INVALID_OID
            } else {
                worn[k]
            }),
))]
pub fn settle_worn_head(
    worn: [u32; EQUIPPED_ITEMS_COUNT],
    head_item_slot: u32,
) -> [u32; EQUIPPED_ITEMS_COUNT] {
    let mut out = worn;
    if head_item_slot != HEAD_SLOT_MASK {
        out[0] = INVALID_OID;
    }
    out
}

/// Resolve each paper-doll slot's displayed item id (`InventoryNative.WornIds`):
/// prefer the stock panel's equip-slot box (`boxes[i]`) when filled, else fall back to
/// `worn[SLOT_BITS[i]]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        forall|k: int| 0 <= k < SLOT_COUNT ==>
            out[k] == (if boxes[k] != INVALID_OID {
                boxes[k]
            } else {
                worn[slot_bit_spec(k as usize) as int]
            }),
))]
pub fn resolve_worn_ids(
    boxes: &[u32; SLOT_COUNT],
    worn: &[u32; EQUIPPED_ITEMS_COUNT],
) -> [u32; SLOT_COUNT] {
    let mut out = [INVALID_OID; SLOT_COUNT];
    let mut i: usize = 0;
    while i < SLOT_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= i <= SLOT_COUNT,
                forall|k: int| 0 <= k < i ==>
                    out@[k] == (if boxes@[k] != INVALID_OID {
                        boxes@[k]
                    } else {
                        worn@[slot_bit_spec(k as usize) as int]
                    }),
            ]);
            verus_builtin::decreases(SLOT_COUNT - i);
        });
        let b = boxes[i];
        out[i] = if b != INVALID_OID {
            b
        } else {
            worn[slot_bit_of_index(i)]
        };
        i += 1;
    }
    out
}

#[cfg(verus_keep_ghost)]
verus! {

/// Bit-vector proof that disjoint power-of-two flag terms round-trip cleanly under bitwise OR/AND.
pub proof fn lemma_pack_flags_bits(a: u32, b: u32, c: u32, d: u32, e: u32, g: u32)
    requires
        a == 0u32 || a == 1u32,
        b == 0u32 || b == 2u32,
        c == 0u32 || c == 4u32,
        d == 0u32 || d == 8u32,
        e == 0u32 || e == 16u32,
        g == 0u32 || g == 32u32,
    ensures
        ((a | b | c | d | e | g) & 1u32) == a,
        ((a | b | c | d | e | g) & 2u32) == b,
        ((a | b | c | d | e | g) & 4u32) == c,
        ((a | b | c | d | e | g) & 8u32) == d,
        ((a | b | c | d | e | g) & 16u32) == e,
        ((a | b | c | d | e | g) & 32u32) == g,
{
    assert(
        ((a | b | c | d | e | g) & 1u32) == a
        && ((a | b | c | d | e | g) & 2u32) == b
        && ((a | b | c | d | e | g) & 4u32) == c
        && ((a | b | c | d | e | g) & 8u32) == d
        && ((a | b | c | d | e | g) & 16u32) == e
        && ((a | b | c | d | e | g) & 32u32) == g
    ) by (bit_vector)
        requires
            a == 0u32 || a == 1u32,
            b == 0u32 || b == 2u32,
            c == 0u32 || c == 4u32,
            d == 0u32 || d == 8u32,
            e == 0u32 || e == 16u32,
            g == 0u32 || g == 32u32;
}

} // verus!

/// Pack boolean item attributes into `InvItemData.flags`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(f =>
    ensures
        ((f & ITEM_FLAG_GHOST) != 0) == ghost,
        ((f & ITEM_FLAG_STACKABLE) != 0) == stackable,
        ((f & ITEM_FLAG_CONTAINER) != 0) == container,
        ((f & ITEM_FLAG_CAST_SPELL) != 0) == cast_spell,
        ((f & ITEM_FLAG_UNUSABLE) != 0) == unusable,
        ((f & ITEM_FLAG_UNIDENTIFIED) != 0) == unidentified,
))]
pub fn pack_item_flags(
    ghost: bool,
    stackable: bool,
    container: bool,
    cast_spell: bool,
    unusable: bool,
    unidentified: bool,
) -> u32 {
    let a: u32 = if ghost { ITEM_FLAG_GHOST } else { 0 };
    let b: u32 = if stackable { ITEM_FLAG_STACKABLE } else { 0 };
    let c: u32 = if container { ITEM_FLAG_CONTAINER } else { 0 };
    let d: u32 = if cast_spell { ITEM_FLAG_CAST_SPELL } else { 0 };
    let e: u32 = if unusable { ITEM_FLAG_UNUSABLE } else { 0 };
    let g: u32 = if unidentified { ITEM_FLAG_UNIDENTIFIED } else { 0 };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_pack_flags_bits(a, b, c, d, e, g);
    }
    a | b | c | d | e | g
}

/// Order-independent per-item contribution to backpack/loot digest (`InventoryNative.Mix`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn mix_item(oid: u32, x: i32, y: i32, stack: i32) -> u64 {
    let packed = (x | (y << 8) | (stack << 16)) as u32;
    let mut h = ((oid as u64) << 32) ^ (packed as u64);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd_u64);
    h ^= h >> 33;
    h
}

/// Advance the one-shot silent worn-slot warm-up state machine (`WornWarmup.Step`).
///
/// Crucially, when `container_open` is true, this NEVER emits `WARMUP_ACT_CANCEL_AND_CLOSE`
/// (sending `GuiInventory_Status(0)` would close the open container!) and never starts a new warmup.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    requires
        state.phase <= WARMUP_PHASE_DONE,
    ensures
        final(state).phase <= WARMUP_PHASE_DONE,
        container_open ==> (act != WARMUP_ACT_START && act != WARMUP_ACT_CANCEL_AND_CLOSE),
        worn_sent ==> final(state).phase == WARMUP_PHASE_DONE,
        (!worn_sent && old(state).phase == WARMUP_PHASE_DONE) ==> (act == WARMUP_ACT_NONE && final(state).phase == WARMUP_PHASE_DONE),
        act == WARMUP_ACT_START ==> (
            !worn_sent && old(state).phase == WARMUP_PHASE_IDLE
            && can_start && in_game && !inv_open && !container_open
            && final(state).phase == WARMUP_PHASE_IN_FLIGHT
        ),
        act == WARMUP_ACT_FINISH ==> (
            !worn_sent && old(state).phase == WARMUP_PHASE_IN_FLIGHT
            && final(state).phase == WARMUP_PHASE_DONE
        ),
))]
pub fn warmup_step(
    state: &mut WornWarmupState,
    can_start: bool,
    in_game: bool,
    inv_open: bool,
    container_open: bool,
    worn_sent: bool,
    arrived: bool,
    now: i64,
    timeout_ticks: i64,
) -> u8 {
    if worn_sent {
        let was_in_flight = state.phase == WARMUP_PHASE_IN_FLIGHT;
        state.phase = WARMUP_PHASE_DONE;
        return if was_in_flight && in_game && !inv_open && !container_open {
            WARMUP_ACT_CANCEL_AND_CLOSE
        } else {
            WARMUP_ACT_NONE
        };
    }
    if state.phase == WARMUP_PHASE_DONE {
        return WARMUP_ACT_NONE;
    }
    if state.phase == WARMUP_PHASE_IDLE {
        if !can_start || !in_game || inv_open || container_open {
            return WARMUP_ACT_NONE;
        }
        state.phase = WARMUP_PHASE_IN_FLIGHT;
        state.started_at = now;
        return WARMUP_ACT_START;
    }
    if inv_open || container_open || !in_game {
        state.phase = WARMUP_PHASE_IDLE;
        return WARMUP_ACT_CANCEL;
    }
    if !can_start {
        state.phase = WARMUP_PHASE_IDLE;
        return WARMUP_ACT_CANCEL_AND_CLOSE;
    }
    if arrived || (now as i128) - (state.started_at as i128) >= (timeout_ticks as i128) {
        state.phase = WARMUP_PHASE_DONE;
        return WARMUP_ACT_FINISH;
    }
    WARMUP_ACT_NONE
}

/// Reset warm-up state on module unload or server transition (`WornWarmup.Reset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).phase == WARMUP_PHASE_IDLE,
        final(state).started_at == 0,
))]
pub fn warmup_reset(state: &mut WornWarmupState) {
    state.phase = WARMUP_PHASE_IDLE;
    state.started_at = 0;
}

/// Abort an in-flight warm-up when the player opens the inventory (`WornWarmup.Abort`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        old(state).phase == WARMUP_PHASE_IN_FLIGHT ==> final(state).phase == WARMUP_PHASE_IDLE,
        old(state).phase != WARMUP_PHASE_IN_FLIGHT ==> final(state).phase == old(state).phase,
))]
pub fn warmup_abort(state: &mut WornWarmupState) {
    if state.phase == WARMUP_PHASE_IN_FLIGHT {
        state.phase = WARMUP_PHASE_IDLE;
    }
}

/// Compare two `LabelKey` snapshots field-by-field (ignoring struct padding).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq == label_key_eq_spec(a, b),
))]
pub const fn label_key_eq(a: LabelKey, b: LabelKey) -> bool {
    a.creature_id == b.creature_id
        && a.has_stats == b.has_stats
        && a.strength == b.strength
        && a.armor_class == b.armor_class
        && a.expertise == b.expertise
        && a.improved_expertise == b.improved_expertise
}

/// Observe current label inputs (`InventoryLabelState.Observe`).
/// Returns `true` when any input changed (marking `stale = 1`); leaves `stale` intact when unchanged.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
    ensures
        changed ==> (final(state).stale == 1 && final(state).has_last == 1 && label_key_eq_spec(final(state).last, key)),
        !changed ==> (old(state).has_last != 0 && label_key_eq_spec(old(state).last, key) && final(state).stale == old(state).stale),
))]
pub fn label_observe(state: &mut LabelState, key: LabelKey) -> bool {
    if state.has_last != 0 && label_key_eq(state.last, key) {
        return false;
    }
    state.last = key;
    state.has_last = 1;
    state.stale = 1;
    true
}

/// Mark cached labels stale (`InventoryLabelState.Invalidate`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).stale == 1,
))]
pub fn label_invalidate(state: &mut LabelState) {
    state.stale = 1;
}

/// Record that labels were synced for `key` (`InventoryLabelState.Synced`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).stale == 0,
        final(state).has_last == 1,
        label_key_eq_spec(final(state).last, key),
))]
pub fn label_synced(state: &mut LabelState, key: LabelKey) {
    state.last = key;
    state.has_last = 1;
    state.stale = 0;
}

/// Reset remembered label inputs (`InventoryLabelState.Reset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(state).has_last == 0,
        final(state).stale == 1,
))]
pub fn label_reset(state: &mut LabelState) {
    state.last = LabelKey {
        creature_id: 0,
        has_stats: 0,
        strength: 0,
        armor_class: 0,
        expertise: 0,
        improved_expertise: 0,
        _pad: 0,
    };
    state.has_last = 0;
    state.stale = 1;
}

/// Plan the shortest wrap-around container page turn from `engine_page` to `want` across `pages`.
///
/// Returns `(bounce, forward, steps)`:
/// - When `want == engine_page`, returns `(true, true, 0)` (caller steps forward then backward once
///   to force a server resend).
/// - Otherwise returns `(false, forward, steps)` with `1 <= steps <= pages / 2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        2 <= pages <= LOOT_MAX_PAGES,
        0 <= engine_page < pages,
        0 <= want < pages,
    ensures
        (want == engine_page) ==> (res.0 && res.2 == 0),
        (want != engine_page) ==> (
            !res.0
            && 1 <= res.2 <= pages / 2
            && (res.1 ==> (engine_page + res.2) % (pages as int) == want)
            && (!res.1 ==> (engine_page + pages - res.2) % (pages as int) == want)
        ),
))]
pub fn loot_step_plan(engine_page: i32, want: i32, pages: i32) -> (bool, bool, i32) {
    let diff = want - engine_page;
    let fwd = if diff >= 0 { diff } else { diff + pages };
    if fwd == 0 {
        return (true, true, 0);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_wrap_step(engine_page as int, want as int, pages as int);
    }
    let back = pages - fwd;
    if fwd <= back {
        (false, true, fwd)
    } else {
        (false, false, back)
    }
}

/// Resolve preset gold chip index `0..6` (`1, 10, 100, 1000, Half, All`) against `max`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    requires
        chip_idx < GOLD_CHIP_COUNT,
        0 <= max <= 1_000_000_000,
    ensures
        v >= 0,
        chip_idx == 5 ==> v == max,
        chip_idx == 4 ==> v == (if max / 2 >= 1 { max / 2 } else { 1 }),
))]
pub const fn gold_chip_amount(chip_idx: usize, max: i32) -> i32 {
    match chip_idx {
        0 => 1,
        1 => 10,
        2 => 100,
        3 => 1000,
        4 => {
            let half = max / 2;
            if half >= 1 { half } else { 1 }
        }
        _ => max,
    }
}

/// Clamp a gold prompt amount to `[if max > 0 { 1 } else { 0 }, max]` (`GoldPrompt.Set`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max >= 0,
    ensures
        0 <= r <= max,
        max > 0 ==> r >= 1,
        max == 0 ==> r == 0,
))]
pub const fn gold_clamp_set(max: i32, v: i32) -> i32 {
    let lo = if max > 0 { 1 } else { 0 };
    if v < lo {
        lo
    } else if v > max {
        max
    } else {
        v
    }
}

/// Step increment for gold prompt +/- buttons and Up/Down keys (`GoldPrompt.Step`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s == 1 || s == 10 || s == 100,
))]
pub const fn gold_step_mods(mods: i32) -> i32 {
    if (mods & SDL_KMOD_CTRL) != 0 {
        100
    } else if (mods & SDL_KMOD_SHIFT) != 0 {
        10
    } else {
        1
    }
}

/// Apply one typed decimal digit `0..=9` to `GoldPromptCore`, enforcing replace-on-first-digit,
/// the 9-digit limit, and clamping to `state.max`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        0 <= digit <= 9,
        0 <= old(state).max <= 1_000_000_000,
        0 <= old(state).amount <= old(state).max,
    ensures
        final(state).max == old(state).max,
        final(state).replace == 0,
        0 <= final(state).amount <= final(state).max,
))]
pub fn gold_apply_digit(state: &mut GoldPromptCore, digit: i32) {
    let v: i64 = if state.replace != 0 {
        digit as i64
    } else {
        (state.amount as i64) * 10 + (digit as i64)
    };
    state.replace = 0;
    if v <= GOLD_MAX_TYPED {
        let m = state.max as i64;
        state.amount = if v < m { v as i32 } else { state.max };
    }
}

/// Apply Backspace to `GoldPromptCore`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        0 <= old(state).max,
        0 <= old(state).amount <= old(state).max,
    ensures
        final(state).max == old(state).max,
        final(state).replace == 0,
        0 <= final(state).amount <= final(state).max,
        old(state).replace != 0 ==> final(state).amount == 0,
        old(state).replace == 0 ==> final(state).amount == old(state).amount / 10,
))]
pub fn gold_apply_backspace(state: &mut GoldPromptCore) {
    state.amount = if state.replace != 0 { 0 } else { state.amount / 10 };
    state.replace = 0;
}

/// Classify a world item drop verb (`InventoryNative.DropVerb`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        world_kind == WORLD_GROUND ==> v == VERB_DROP,
        (world_kind != WORLD_GROUND && (world_kind != WORLD_OBJECT || hit_type != HIT_CREATURE)) ==> v == VERB_NONE,
        (v == VERB_BARTER) ==> (!is_self && !not_backpack),
        (v == VERB_USE) ==> (is_mine && (base_item == BASE_POTION || base_item == BASE_CRAFTED_POTION)),
))]
pub const fn drop_verb_code(
    world_kind: u8,
    hit_type: i32,
    is_mine: bool,
    is_self: bool,
    not_backpack: bool,
    base_item: i32,
) -> u8 {
    if world_kind == WORLD_GROUND {
        return VERB_DROP;
    }
    if world_kind != WORLD_OBJECT || hit_type != HIT_CREATURE {
        return VERB_NONE;
    }
    if is_mine && (base_item == BASE_POTION || base_item == BASE_CRAFTED_POTION) {
        return VERB_USE;
    }
    if !is_self && !not_backpack {
        VERB_BARTER
    } else {
        VERB_NONE
    }
}

/// Classify an item dropped on a party-bar portrait: `VERB_USE` for a potion on the player's own portrait or on that of
/// one of their associates, else `VERB_NONE` (a portrait never starts a trade).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        v != VERB_BARTER,
        (v == VERB_USE) ==> (base_item == BASE_POTION || base_item == BASE_CRAFTED_POTION),
        (v == VERB_USE) ==> (creature == player || (associate_type != 0 && master == player)),
))]
pub const fn portrait_verb_code(
    creature: u32,
    player: u32,
    associate_type: i32,
    master: u32,
    base_item: i32,
) -> u8 {
    let is_self = creature == player;
    let is_mine = is_self || (associate_type != 0 && master == player);
    drop_verb_code(WORLD_OBJECT, HIT_CREATURE, is_mine, is_self, true, base_item)
}

/// Classify whether a world hit accepts a gold drop (`InventoryNative.GoldTarget`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        world_kind == WORLD_GROUND ==> ok,
        world_kind == WORLD_NONE ==> !ok,
        (world_kind == WORLD_OBJECT && (hit_type == HIT_CREATURE || hit_type == HIT_PLACEABLE)) ==> ok,
        (world_kind == WORLD_OBJECT && hit_type == HIT_ITEM) ==> ok == is_container_item,
))]
pub const fn gold_target_allowed(world_kind: u8, hit_type: i32, is_container_item: bool) -> bool {
    if world_kind == WORLD_GROUND {
        return true;
    }
    if world_kind != WORLD_OBJECT {
        return false;
    }
    if hit_type == HIT_CREATURE || hit_type == HIT_PLACEABLE {
        return true;
    }
    hit_type == HIT_ITEM && is_container_item
}

/// Pick the reading-order first item `(min y, then min x)` in a container for Take All.
/// Returns `-1` when `items` is empty.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        items.len() <= LOOT_MAX_ITEMS,
    ensures
        items.len() == 0 ==> idx == -1,
        items.len() > 0 ==> (
            0 <= idx < items.len() as i32
            && forall|k: int| 0 <= k < items.len() ==>
                items[idx as int].y < items[k].y
                || (items[idx as int].y == items[k].y && items[idx as int].x <= items[k].x)
        ),
))]
pub fn pick_reading_order_item(items: &[InvRect]) -> i32 {
    if items.is_empty() {
        return -1;
    }
    let mut best: usize = 0;
    let mut i: usize = 1;
    while i < items.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i <= items.len(),
                best < i,
                forall|k: int| 0 <= k < i ==>
                    items@[best as int].y < items@[k].y
                    || (items@[best as int].y == items@[k].y && items@[best as int].x <= items@[k].x),
            ]);
            verus_builtin::decreases(items.len() - i);
        });
        let cur = items[i];
        let b = items[best];
        if cur.y < b.y || (cur.y == b.y && cur.x < b.x) {
            best = i;
        }
        i += 1;
    }
    best as i32
}

/// Classify an inbound server-to-player engine packet for inventory synchronization.
///
/// Recognizes:
/// - `GuiInventory / SelectPanel` with `page < BAG_PAGES`: the server switched
///   `CNWSPlayerInventoryGUI::m_nSelectedPanel` on its own (e.g. during `AIActionRepositoryMove`,
///   `AIActionPickUpItem`, or `RunUnequip`). The frame is `CNWMessage`'s: `[b'P', 0x0d, 0x02]`, a
///   little-endian `u32` end offset of the byte stream (it starts at `MSG_BYTE_STREAM_START`), the byte
///   stream, then the bit fragments. `SendServerToPlayerInventory_SelectPanel` writes one typed BYTE, so
///   the stream is the page alone (end 8) or a `WriteType` tag then the page (end 9), or in single player,
///   where every value has its tag, three tags then the page (end 11). The page is its last byte each time.
/// - `Store` (`ConfirmTransaction` `0x03`, `Close` `0x06`), `Dialog` (`Entry` `0x01`,
///   `Close` `0x05`), and `Barter` (`CloseBarter` `0x04`, `AcceptTrade` `0x0a`): server-side
///   transactions or scripted conversation actions (such as dialog containers) that may create,
///   destroy, or move items on non-streamed backpack pages with zero weight/gold delta.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 == INBOUND_INV_NONE || res.0 == INBOUND_INV_SELECT_PANEL || res.0 == INBOUND_INV_EXTERNAL_CHANGE,
        res.0 == INBOUND_INV_SELECT_PANEL ==> (0 <= res.1 < BAG_PAGES && bytes.len() > bytes[3] as int && (bytes[3] as int == MSG_BYTE_STREAM_START + 1 || bytes[3] as int == MSG_BYTE_STREAM_START + 2 || bytes[3] as int == MSG_BYTE_STREAM_START + 4) && bytes[0] == MSG_FRAME_MARKER && bytes[1] == MSG_MAJOR_GUI_INVENTORY && bytes[2] == MSG_GUI_INV_SELECT_PANEL && bytes[bytes[3] as int - 1] as i32 == res.1),
        res.0 != INBOUND_INV_SELECT_PANEL ==> res.1 == -1,
))]
pub fn classify_inbound_inv_packet(bytes: &[u8]) -> (u8, i32) {
    if bytes.len() < 3 || bytes[0] != MSG_FRAME_MARKER {
        return (INBOUND_INV_NONE, -1);
    }
    let major = bytes[1];
    let minor = bytes[2];
    if major == MSG_MAJOR_GUI_INVENTORY && minor == MSG_GUI_INV_SELECT_PANEL {
        if bytes.len() > MSG_BYTE_STREAM_START && bytes[4] == 0 && bytes[5] == 0 && bytes[6] == 0 {
            let end = bytes[3] as usize;
            let single = end == MSG_BYTE_STREAM_START + 4;
            if (end == MSG_BYTE_STREAM_START + 1 || end == MSG_BYTE_STREAM_START + 2 || single)
                && bytes.len() > end
                && (!single || bytes[7] == 3 && bytes[8] == 1 && bytes[9] == 3)
            {
                let page = bytes[end - 1] as i32;
                if page < BAG_PAGES {
                    return (INBOUND_INV_SELECT_PANEL, page);
                }
            }
        }
        return (INBOUND_INV_NONE, -1);
    }
    if (major == MSG_MAJOR_STORE && (minor == MSG_STORE_CONFIRM || minor == MSG_STORE_CLOSE))
        || (major == MSG_MAJOR_DIALOG && (minor == MSG_DIALOG_ENTRY || minor == MSG_DIALOG_CLOSE))
        || (major == MSG_MAJOR_BARTER && (minor == MSG_BARTER_CLOSE || minor == MSG_BARTER_ACCEPT))
    {
        return (INBOUND_INV_EXTERNAL_CHANGE, -1);
    }
    (INBOUND_INV_NONE, -1)
}

/// Single-precision drop cell calculation matching `CGuiMultiInvbox::CalculateDropPosition`
/// (`InventoryWindow.CentredCell`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn centred_cell(px: f32, size: i32, count: i32) -> i32 {
    let max = (count - size).max(0);
    let raw = ((px - (size * 16) as f32) / 33.0f32 + 0.5f32) as i32;
    raw.clamp(0, max)
}

/// Convert a `CGuiMan` GUI-unit hit axis into a grid cell (`InventoryWindow.DropCell`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn drop_cell(hit: f32, origin: f32, size: i32, count: i32) -> i32 {
    centred_cell((hit - origin) / 0.01f32, size, count)
}

/// True when the item grab state machine is currently carrying an item (hold-drag or sticky click-grab).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (phase == GRAB_PHASE_DRAGGING || phase == GRAB_PHASE_STICKY),
))]
pub const fn grab_is_carrying(phase: u8) -> bool {
    phase == GRAB_PHASE_DRAGGING || phase == GRAB_PHASE_STICKY
}

/// True when the item grab state machine is carrying an item via one-click grab (mouse button up).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (phase == GRAB_PHASE_STICKY),
))]
pub const fn grab_is_sticky(phase: u8) -> bool {
    phase == GRAB_PHASE_STICKY
}

/// Handle a left mouse button press in the inventory item grab state machine.
///
/// - While sticky-carrying: a double-click (`clicks >= 2`) on the same item returns
///   `GRAB_ACT_DOUBLE_CLICK` (cancelling the carry so a bag opens or a cast-spell item aims);
///   any other click returns `GRAB_ACT_DROP`. Both move to `GRAB_PHASE_EAT_UP` so the matching
///   button release is swallowed cleanly.
/// - Otherwise: pressing on an item arms `GRAB_PHASE_PRESSED` (`GRAB_ACT_ARMED`); pressing
///   elsewhere resets to `GRAB_PHASE_IDLE` (`GRAB_ACT_NONE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(state).phase <= GRAB_PHASE_EAT_UP,
    ensures
        final(state).phase <= GRAB_PHASE_EAT_UP,
        old(state).phase == GRAB_PHASE_STICKY ==> (
            final(state).phase == GRAB_PHASE_EAT_UP
            && r == if same_item && clicks >= 2 { GRAB_ACT_DOUBLE_CLICK } else { GRAB_ACT_DROP }
        ),
        (old(state).phase != GRAB_PHASE_STICKY && on_item) ==> (
            final(state).phase == GRAB_PHASE_PRESSED && r == GRAB_ACT_ARMED
        ),
        (old(state).phase != GRAB_PHASE_STICKY && !on_item) ==> (
            final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_NONE
        ),
))]
pub fn grab_press_left(
    state: &mut InvGrabState,
    on_item: bool,
    same_item: bool,
    clicks: i32,
) -> u8 {
    if state.phase == GRAB_PHASE_STICKY {
        state.phase = GRAB_PHASE_EAT_UP;
        if same_item && clicks >= 2 {
            GRAB_ACT_DOUBLE_CLICK
        } else {
            GRAB_ACT_DROP
        }
    } else if on_item {
        state.phase = GRAB_PHASE_PRESSED;
        GRAB_ACT_ARMED
    } else {
        state.phase = GRAB_PHASE_IDLE;
        GRAB_ACT_NONE
    }
}

/// Handle pointer motion in the inventory item grab state machine.
///
/// Returns `true` when an item is actively being carried (`GRAB_PHASE_DRAGGING` or `GRAB_PHASE_STICKY`).
/// A pressed item that crosses drag slop transitions to `GRAB_PHASE_DRAGGING` unless it is ghosted
/// (in-flight), in which case the press is dropped back to `GRAB_PHASE_IDLE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(state).phase <= GRAB_PHASE_EAT_UP,
    ensures
        final(state).phase <= GRAB_PHASE_EAT_UP,
        r == (final(state).phase == GRAB_PHASE_DRAGGING || final(state).phase == GRAB_PHASE_STICKY),
        (old(state).phase == GRAB_PHASE_PRESSED && crossed_slop && is_ghost) ==> (
            final(state).phase == GRAB_PHASE_IDLE && !r
        ),
        (old(state).phase == GRAB_PHASE_PRESSED && crossed_slop && !is_ghost) ==> (
            final(state).phase == GRAB_PHASE_DRAGGING && r
        ),
        (old(state).phase == GRAB_PHASE_PRESSED && !crossed_slop) ==> (
            final(state).phase == GRAB_PHASE_PRESSED && !r
        ),
        old(state).phase == GRAB_PHASE_STICKY ==> (final(state).phase == GRAB_PHASE_STICKY && r),
        old(state).phase == GRAB_PHASE_DRAGGING ==> (final(state).phase == GRAB_PHASE_DRAGGING && r),
))]
pub fn grab_motion(state: &mut InvGrabState, crossed_slop: bool, is_ghost: bool) -> bool {
    if state.phase == GRAB_PHASE_PRESSED {
        if crossed_slop {
            if is_ghost {
                state.phase = GRAB_PHASE_IDLE;
                return false;
            }
            state.phase = GRAB_PHASE_DRAGGING;
            return true;
        }
        return false;
    }
    grab_is_carrying(state.phase)
}

/// Handle a left mouse button release in the inventory item grab state machine.
///
/// - `GRAB_PHASE_EAT_UP` -> `GRAB_PHASE_IDLE` (`GRAB_ACT_EAT`): swallows release after sticky drop/double-click.
/// - `GRAB_PHASE_DRAGGING` -> `GRAB_PHASE_IDLE` (`GRAB_ACT_DROP`): finishes a hold-and-drag drop.
/// - `GRAB_PHASE_PRESSED` -> if `click_grab && can_sticky && !quick_sell_handled`, enters `GRAB_PHASE_STICKY`
///   (`GRAB_ACT_PICK_UP`); otherwise returns to `GRAB_PHASE_IDLE` (`GRAB_ACT_CLICK`).
/// - `GRAB_PHASE_STICKY` / `GRAB_PHASE_IDLE` -> unchanged (`GRAB_ACT_NONE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(state).phase <= GRAB_PHASE_EAT_UP,
    ensures
        final(state).phase <= GRAB_PHASE_EAT_UP,
        (!click_grab && old(state).phase != GRAB_PHASE_STICKY) ==> final(state).phase != GRAB_PHASE_STICKY,
        old(state).phase == GRAB_PHASE_EAT_UP ==> (final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_EAT),
        old(state).phase == GRAB_PHASE_DRAGGING ==> (final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_DROP),
        (old(state).phase == GRAB_PHASE_PRESSED && !quick_sell_handled && click_grab && can_sticky) ==> (
            final(state).phase == GRAB_PHASE_STICKY && r == GRAB_ACT_PICK_UP
        ),
        (old(state).phase == GRAB_PHASE_PRESSED && (quick_sell_handled || !click_grab || !can_sticky)) ==> (
            final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_CLICK
        ),
        old(state).phase == GRAB_PHASE_STICKY ==> (final(state).phase == GRAB_PHASE_STICKY && r == GRAB_ACT_NONE),
        old(state).phase == GRAB_PHASE_IDLE ==> (final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_NONE),
))]
pub fn grab_release_left(
    state: &mut InvGrabState,
    click_grab: bool,
    can_sticky: bool,
    quick_sell_handled: bool,
) -> u8 {
    if state.phase == GRAB_PHASE_EAT_UP {
        state.phase = GRAB_PHASE_IDLE;
        GRAB_ACT_EAT
    } else if state.phase == GRAB_PHASE_DRAGGING {
        state.phase = GRAB_PHASE_IDLE;
        GRAB_ACT_DROP
    } else if state.phase == GRAB_PHASE_PRESSED {
        if !quick_sell_handled && click_grab && can_sticky {
            state.phase = GRAB_PHASE_STICKY;
            GRAB_ACT_PICK_UP
        } else {
            state.phase = GRAB_PHASE_IDLE;
            GRAB_ACT_CLICK
        }
    } else {
        GRAB_ACT_NONE
    }
}

/// Handle a non-left mouse button press (right/middle click): cancels any active press, hold-drag,
/// or sticky carry (`GRAB_ACT_CANCEL`) and leaves idle / eat-up states untouched (`GRAB_ACT_NONE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(state).phase <= GRAB_PHASE_EAT_UP,
    ensures
        final(state).phase <= GRAB_PHASE_EAT_UP,
        (old(state).phase == GRAB_PHASE_PRESSED
            || old(state).phase == GRAB_PHASE_DRAGGING
            || old(state).phase == GRAB_PHASE_STICKY) ==> (
            final(state).phase == GRAB_PHASE_IDLE && r == GRAB_ACT_CANCEL
        ),
        (old(state).phase == GRAB_PHASE_IDLE || old(state).phase == GRAB_PHASE_EAT_UP) ==> (
            final(state).phase == old(state).phase && r == GRAB_ACT_NONE
        ),
))]
pub fn grab_press_other(state: &mut InvGrabState) -> u8 {
    if state.phase == GRAB_PHASE_PRESSED
        || state.phase == GRAB_PHASE_DRAGGING
        || state.phase == GRAB_PHASE_STICKY
    {
        state.phase = GRAB_PHASE_IDLE;
        GRAB_ACT_CANCEL
    } else {
        GRAB_ACT_NONE
    }
}

/// Cancel any active gesture (Escape, Hide, focus loss, ReadOnly, ClickGrab disabled, item vanished).
/// Returns `true` iff a press, hold-drag, or sticky carry was active.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(state).phase <= GRAB_PHASE_EAT_UP,
    ensures
        final(state).phase == GRAB_PHASE_IDLE,
        r == (old(state).phase == GRAB_PHASE_PRESSED
            || old(state).phase == GRAB_PHASE_DRAGGING
            || old(state).phase == GRAB_PHASE_STICKY),
))]
pub fn grab_cancel(state: &mut InvGrabState) -> bool {
    let active = state.phase == GRAB_PHASE_PRESSED
        || state.phase == GRAB_PHASE_DRAGGING
        || state.phase == GRAB_PHASE_STICKY;
    state.phase = GRAB_PHASE_IDLE;
    active
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flip_row_involution_and_pages() {
        for rows in [5, 6] {
            for h in 1..=rows {
                for page in 0..4 {
                    for local in 0..=(rows - h) {
                        let y = page * rows + local;
                        let f = flip_row(y, h, rows);
                        assert_eq!(f / rows, page);
                        assert_eq!(flip_row(f, h, rows), y);
                    }
                }
            }
        }
    }

    #[test]
    fn footprint_clamp_keeps_page_and_bounds() {
        assert_eq!(footprint_clamp(0, 6, 1, 1, 2, 3, 10, 6), (0, 6));
        assert_eq!(footprint_clamp(9, 11, 0, 0, 2, 3, 10, 6), (8, 9));
        assert_eq!(footprint_clamp(5, 8, 1, 1, 2, 2, 10, 6), (4, 7));
    }

    #[test]
    fn fits_and_first_free_respect_blanks_and_order() {
        let items = [InvRect {
            oid: 10,
            x: 0,
            y: 5,
            w: 1,
            h: 1,
        }];
        let blanks = [0u8; 6];
        assert!(!fits_grid(&items, 0, 5, 1, 1, INVALID_OID, 10, 6, 6));
        assert!(fits_grid(&items, 0, 5, 1, 1, 10, 10, 6, 6));
        // Bottom row up, col 0 first: (0,5) occupied -> (0,4)
        assert_eq!(first_free_cell(&items, &blanks, 1, 1, 0, 10, 6, 6), (true, 0, 4));
        // Blank page 0 skips to page 1 bottom-left (0, 11)
        let mut blanks1 = [0u8; 6];
        blanks1[0] = 1;
        assert_eq!(first_free_cell(&items, &blanks1, 1, 1, 0, 10, 6, 6), (true, 0, 11));
        // All blank -> none
        let all_blank = [1u8; 6];
        assert_eq!(first_free_cell(&items, &all_blank, 1, 1, 0, 10, 6, 6), (false, -1, -1));
    }

    #[test]
    fn resolve_worn_ids_prefers_box_over_creature() {
        let mut boxes = [INVALID_OID; SLOT_COUNT];
        let mut worn = [INVALID_OID; EQUIPPED_ITEMS_COUNT];
        boxes[7] = 0x100; // chest box filled
        worn[1] = 0x200; // chest creature slot (bit 1)
        worn[4] = 0x300; // righthand creature slot (bit 4 -> slot index 4)
        let out = resolve_worn_ids(&boxes, &worn);
        assert_eq!(out[7], 0x100);
        assert_eq!(out[4], 0x300);
        assert_eq!(out[0], INVALID_OID);
    }

    #[test]
    fn a_helmet_taken_off_leaves_the_doll_while_the_creature_still_names_it() {
        const HELMET: u32 = 0x501;
        const RING: u32 = 0x502;
        const TAKEN_OFF: u32 = 0xffff_ffff;
        let head = HEAD_SLOT_INDEX;
        let ring = 3;
        assert_eq!(SLOT_MASKS[head], HEAD_SLOT_MASK);
        let boxes = [INVALID_OID; SLOT_COUNT];
        let mut worn = [INVALID_OID; EQUIPPED_ITEMS_COUNT];
        worn[0] = HELMET;
        worn[7] = RING;

        let off = resolve_worn_ids(&boxes, &settle_worn_head(worn, TAKEN_OFF));
        assert_eq!(off[head], INVALID_OID);
        assert_eq!(off[ring], RING);

        // A container opened first: no box is filled, and the worn helmet still shows.
        let on = resolve_worn_ids(&boxes, &settle_worn_head(worn, 0x1));
        assert_eq!(on[head], HELMET);
        assert_eq!(on[ring], RING);

        // An appearance change took the slot, and the box keeps the helmet.
        let mut boxed = boxes;
        boxed[head] = HELMET;
        assert_eq!(resolve_worn_ids(&boxed, &settle_worn_head(worn, TAKEN_OFF))[head], HELMET);
    }

    #[test]
    fn warmup_never_closes_container() {
        let mut st = WornWarmupState::default();
        assert_eq!(warmup_step(&mut st, true, true, false, false, false, false, 100, 1000), WARMUP_ACT_START);
        assert_eq!(warmup_step(&mut st, false, true, false, true, false, false, 200, 1000), WARMUP_ACT_CANCEL);
        assert_eq!(st.phase, WARMUP_PHASE_IDLE);
        assert_eq!(warmup_step(&mut st, true, true, false, false, false, false, 300, 1000), WARMUP_ACT_START);
        assert_eq!(warmup_step(&mut st, true, true, false, false, false, true, 400, 1000), WARMUP_ACT_FINISH);
        assert_eq!(st.phase, WARMUP_PHASE_DONE);
        assert_eq!(warmup_step(&mut st, true, true, false, false, true, false, 500, 1000), WARMUP_ACT_NONE);
    }

    #[test]
    fn label_state_tracks_dirty_and_invalidate() {
        let mut st = LabelState::new();
        let k = LabelKey {
            creature_id: 0x100,
            has_stats: 1,
            strength: 14,
            armor_class: 18,
            expertise: 0,
            improved_expertise: 0,
            _pad: 0,
        };
        assert_eq!(st.stale, 1);
        label_synced(&mut st, k);
        assert_eq!(st.stale, 0);
        assert!(!label_observe(&mut st, k));
        assert_eq!(st.stale, 0);
        label_invalidate(&mut st);
        assert!(!label_observe(&mut st, k));
        assert_eq!(st.stale, 1);
        let mut k2 = k;
        k2.armor_class = 22;
        assert!(label_observe(&mut st, k2));
        assert_eq!(st.stale, 1);
        label_reset(&mut st);
        assert_eq!(st.has_last, 0);
        assert_eq!(st.stale, 1);
    }

    #[test]
    fn loot_step_plan_picks_shortest_wrap() {
        assert_eq!(loot_step_plan(0, 0, 5), (true, true, 0));
        assert_eq!(loot_step_plan(0, 2, 5), (false, true, 2));
        assert_eq!(loot_step_plan(0, 4, 5), (false, false, 1));
        assert_eq!(loot_step_plan(4, 0, 5), (false, true, 1));
        assert_eq!(loot_step_plan(1, 4, 6), (false, true, 3));
    }

    #[test]
    fn gold_prompt_arithmetic() {
        let mut g = GoldPromptCore {
            max: 1234,
            amount: 1234,
            replace: 1,
            _pad: [0; 3],
        };
        gold_apply_digit(&mut g, 5);
        assert_eq!((g.amount, g.replace), (5, 0));
        gold_apply_digit(&mut g, 0);
        assert_eq!(g.amount, 50);
        gold_apply_digit(&mut g, 9);
        gold_apply_digit(&mut g, 9);
        assert_eq!(g.amount, 1234);
        gold_apply_backspace(&mut g);
        assert_eq!(g.amount, 123);
        assert_eq!(gold_chip_amount(4, 1234), 617);
        assert_eq!(gold_chip_amount(5, 1234), 1234);
        assert_eq!(gold_clamp_set(1234, 0), 1);
        assert_eq!(gold_clamp_set(0, 5), 0);
        assert_eq!(gold_step_mods(0), 1);
        assert_eq!(gold_step_mods(SDL_KMOD_SHIFT), 10);
        assert_eq!(gold_step_mods(SDL_KMOD_CTRL), 100);
    }

    #[test]
    fn portrait_takes_potions_for_the_player_and_their_associates() {
        const ME: u32 = 0x100;
        const PET: u32 = 0x200;
        const OTHER: u32 = 0x300;
        // The player's own portrait has no member panel, so no associate type or master.
        assert_eq!(portrait_verb_code(ME, ME, 0, INVALID_OID, BASE_POTION), VERB_USE);
        assert_eq!(portrait_verb_code(PET, ME, 1, ME, BASE_POTION), VERB_USE);
        assert_eq!(portrait_verb_code(PET, ME, 1, ME, BASE_CRAFTED_POTION), VERB_USE);
        // Another player, their associate, and a member whose associate type was cleared.
        assert_eq!(portrait_verb_code(OTHER, ME, 0, INVALID_OID, BASE_POTION), VERB_NONE);
        assert_eq!(portrait_verb_code(PET, ME, 1, OTHER, BASE_POTION), VERB_NONE);
        assert_eq!(portrait_verb_code(PET, ME, 0, ME, BASE_POTION), VERB_NONE);
        // Nothing but a potion, and never a trade.
        assert_eq!(portrait_verb_code(PET, ME, 1, ME, 1), VERB_NONE);
        assert_eq!(portrait_verb_code(OTHER, ME, 0, INVALID_OID, 1), VERB_NONE);
    }

    #[test]
    fn drop_verb_and_reading_order() {
        assert_eq!(drop_verb_code(WORLD_GROUND, 0, false, false, false, 0), VERB_DROP);
        assert_eq!(drop_verb_code(WORLD_OBJECT, HIT_CREATURE, true, true, false, BASE_POTION), VERB_USE);
        assert_eq!(drop_verb_code(WORLD_OBJECT, HIT_CREATURE, false, false, false, 1), VERB_BARTER);
        assert_eq!(drop_verb_code(WORLD_OBJECT, HIT_CREATURE, false, false, true, 1), VERB_NONE);
        assert!(gold_target_allowed(WORLD_GROUND, 0, false));
        assert!(gold_target_allowed(WORLD_OBJECT, HIT_ITEM, true));
        assert!(!gold_target_allowed(WORLD_OBJECT, HIT_ITEM, false));

        let rects = [
            InvRect { oid: 1, x: 3, y: 2, w: 1, h: 1 },
            InvRect { oid: 2, x: 4, y: 1, w: 1, h: 1 },
            InvRect { oid: 3, x: 1, y: 1, w: 1, h: 1 },
        ];
        assert_eq!(pick_reading_order_item(&rects), 2);
        assert_eq!(pick_reading_order_item(&[]), -1);
    }

    #[test]
    fn classify_inbound_inv_packet_recognizes_panel_store_dialog_barter() {
        assert_eq!(classify_inbound_inv_packet(&[]), (INBOUND_INV_NONE, -1));
        assert_eq!(classify_inbound_inv_packet(b"P\x0d"), (INBOUND_INV_NONE, -1));
        assert_eq!(classify_inbound_inv_packet(b"X\x0d\x02\x01"), (INBOUND_INV_NONE, -1));

        // Server-forced SelectPanel as CNWMessage frames it: header, u32 stream end, the page, a fragment byte.
        let panel = |tail: &[u8]| {
            let mut v = vec![MSG_FRAME_MARKER, MSG_MAJOR_GUI_INVENTORY, MSG_GUI_INV_SELECT_PANEL];
            v.extend_from_slice(tail);
            classify_inbound_inv_packet(&v)
        };
        for page in 0..BAG_PAGES as u8 {
            assert_eq!(panel(&[8, 0, 0, 0, page, 0x60]), (INBOUND_INV_SELECT_PANEL, page as i32));
            // ...and with the engine's type tag ahead of the page.
            assert_eq!(panel(&[9, 0, 0, 0, 3, page, 0x60]), (INBOUND_INV_SELECT_PANEL, page as i32));
            // The frame as a single-player game sent it.
            assert_eq!(panel(&[11, 0, 0, 0, 3, 1, 3, page, 0x73]), (INBOUND_INV_SELECT_PANEL, page as i32));
        }
        assert_eq!(panel(&[8, 0, 0, 0, BAG_PAGES as u8, 0x60]), (INBOUND_INV_NONE, -1));
        // A header alone, the page without its header, a stream end past the frame or off the two shapes.
        assert_eq!(panel(&[]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[1]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[8, 0, 0, 0]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[8, 0, 0, 0, 1]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[9, 0, 0, 0, 1, 0x60]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[7, 0, 0, 0, 1, 0x60]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[10, 0, 0, 0, 3, 3, 1, 0x60]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[8, 1, 0, 0, 1, 0x60]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[11, 0, 0, 0, 3, 1, 4, 1, 0x73]), (INBOUND_INV_NONE, -1));
        assert_eq!(panel(&[11, 0, 0, 0, 3, 1, 3, 1]), (INBOUND_INV_NONE, -1));

        // External mutations: store confirm/close, dialog entry/close, barter accept/close.
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_STORE, MSG_STORE_CONFIRM, 0, 1]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_STORE, MSG_STORE_CLOSE]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_STORE, 0x04]),
            (INBOUND_INV_NONE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_DIALOG, MSG_DIALOG_ENTRY, 1]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_DIALOG, MSG_DIALOG_CLOSE]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_DIALOG, 0x02]),
            (INBOUND_INV_NONE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_BARTER, MSG_BARTER_CLOSE]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_BARTER, MSG_BARTER_ACCEPT]),
            (INBOUND_INV_EXTERNAL_CHANGE, -1)
        );
        assert_eq!(
            classify_inbound_inv_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_BARTER, 0x02]),
            (INBOUND_INV_NONE, -1)
        );
    }

    #[test]
    fn grab_state_machine_supports_hold_drag_and_click_grab() {
        // ClickGrab off: press + release stays a plain click; press + slop + release drops.
        let mut st = InvGrabState::default();
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(st.phase, GRAB_PHASE_PRESSED);
        assert!(!grab_motion(&mut st, false, false));
        assert_eq!(grab_release_left(&mut st, false, true, false), GRAB_ACT_CLICK);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // Hold-and-drag with ClickGrab on still drops immediately on release.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert!(grab_motion(&mut st, true, false));
        assert_eq!(st.phase, GRAB_PHASE_DRAGGING);
        assert!(grab_is_carrying(st.phase) && !grab_is_sticky(st.phase));
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_DROP);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // One-click grab -> move -> second click drops -> release eaten.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_PICK_UP);
        assert_eq!(st.phase, GRAB_PHASE_STICKY);
        assert!(grab_is_carrying(st.phase) && grab_is_sticky(st.phase));
        assert!(grab_motion(&mut st, false, false));
        assert_eq!(grab_press_left(&mut st, false, false, 1), GRAB_ACT_DROP);
        assert_eq!(st.phase, GRAB_PHASE_EAT_UP);
        assert!(!grab_motion(&mut st, true, false));
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_EAT);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // Double-click with ClickGrab on: click 1 picks up, click 2 on same item with clicks=2 double-clicks.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_PICK_UP);
        assert_eq!(grab_press_left(&mut st, true, true, 2), GRAB_ACT_DOUBLE_CLICK);
        assert_eq!(st.phase, GRAB_PHASE_EAT_UP);
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_EAT);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // Quick-sell click suppresses sticky pick-up; ghost/unsticky items do too.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, true, true), GRAB_ACT_CLICK);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, false, false), GRAB_ACT_CLICK);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // Ghosted item crossing slop drops back to idle.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert!(!grab_motion(&mut st, true, true));
        assert_eq!(st.phase, GRAB_PHASE_IDLE);

        // Right-click or cancel ends sticky carry.
        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_PICK_UP);
        assert_eq!(grab_press_other(&mut st), GRAB_ACT_CANCEL);
        assert_eq!(st.phase, GRAB_PHASE_IDLE);
        assert_eq!(grab_press_other(&mut st), GRAB_ACT_NONE);

        assert_eq!(grab_press_left(&mut st, true, false, 1), GRAB_ACT_ARMED);
        assert_eq!(grab_release_left(&mut st, true, true, false), GRAB_ACT_PICK_UP);
        assert!(grab_cancel(&mut st));
        assert_eq!(st.phase, GRAB_PHASE_IDLE);
        assert!(!grab_cancel(&mut st));
    }
}
