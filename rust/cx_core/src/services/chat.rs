//! Pure-Rust core logic for CX Chat (`managed/Services/Chat/Core/`):
//! - `InboundChannel` (`filed_channel`)
//! - `SpeechNotify` (`should_notify`, `truncate_notify_u16`)
//! - `TypingSignal` (`TypingLatch`, `chat_mode_of`)
//! - `TellRouter` (`route_tell`, `tell_tab_unread`)
//! - `TellTarget` (`TellEchoLedger`, `resolve_tell_target_kind`)
//! - `ChatStore` (`StoreRingState`, `ring_slot_back`, `choose_next_store_source`, `line_matches_filter`)
//! - `ColorRunParser` (`ColorStack`, `parse_color_runs_u16`)
//! - `ChatAnim` (`ChatAnimState`, `fade_alpha`)
//! - `ChatCommands` (`parse_chat_command_u16`)
//! - `InputMarkup` (`classify_markup_u16`)
//! - `Snippets` (`parse_snippet_u16`, `lookup_snippet_u16`)
//! - `NameCompleter` (`completer_step_index`, `clean_name_u16`, `find_completion_token_u16`, `match_candidates_u16`)
//! - `TextWrapper` (`wrap_runes`)
//! - `EditBuffer` (`RustEditBuffer`)

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ============================================================================
// Constants
// ============================================================================

/// Server chat minor for the DM channel (player and DM senders).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DM_CHANNEL_MINOR: i32 = 0x0e;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DM_CHANNEL_FROM_DM_MINOR: i32 = 0x1e;
/// Server chat minor for a tell sent by a DM.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_FROM_DM_MINOR: i32 = 0x14;
/// No chat minor latched: the line did not come through the server chat handler.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_MINOR: i32 = -1;
/// The server chat handler is not hooked, so nothing says which lines came through it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNKNOWN_MINOR: i32 = -2;

/// Engine message channel bit flags.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_TALK: u32 = 0x001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_TELL: u32 = 0x002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_SHOUT: u32 = 0x004;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_WHISPER: u32 = 0x008;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_PARTY: u32 = 0x040;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_DM: u32 = 0x400;
/// Console echo channel (`CGuiInGame::GUIINGAME_MESSAGE_CONSOLE`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_FLAG_CONSOLE: u32 = 0x1000_0000;

/// Maximum bytes forwarded to `FuncInterp(char*)` (strictly below its 16 KiB stack copy buffer).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CONSOLE_CMD_BYTES: usize = 4096;
/// Maximum reply bytes read back from `FuncInterp`'s static return buffer (`returnvalue`, 1 KiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CONSOLE_REPLY_BYTES: usize = 4096;
/// Exact prefix vanilla `CGuiInGameChatPrompt::ParseChatString` prepends to `FuncInterp` output.
pub const CONSOLE_REPLY_PREFIX: &[u8] = b"**Console**: ";

/// Speech channels eligible for desktop notifications.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPEECH_CHANNEL_MASK: u32 =
    CH_FLAG_TALK | CH_FLAG_TELL | CH_FLAG_SHOUT | CH_FLAG_WHISPER | CH_FLAG_PARTY | CH_FLAG_DM;

/// Engine player-id sentinel when no player controls the speaker (NPC/object/script).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_PLAYER_ID: u32 = 0xffff_fffe;

/// Desktop notification character limit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NOTIFY_MAX_CHARS: usize = 200;

/// Canonical channel enum tags shared across FFI (`ChatCommands`, `TypingSignal`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_NONE: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_TALK: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_WHISPER: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_SHOUT: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_PARTY: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_DM: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CH_TAG_TELL: i32 = 5;
/// `/d`: vanilla's console command for a DM or a client in debug mode. Not a channel; the rest is the command.
pub const CH_TAG_CONSOLE: i32 = 6;
/// `/invite`: a party invitation to the character the rest names. Not a channel.
pub const CH_TAG_INVITE: i32 = 7;
/// `/accept`: accept the pending party invitation. Not a channel.
pub const CH_TAG_ACCEPT: i32 = 8;

/// `CGuiInGame::NotifyServerAboutGuiEvent` event ids and invalid object id.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPING_EVENT_FOCUS: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPING_EVENT_UNFOCUS: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_INVALID: u32 = 0x7f00_0000;

/// Tell auto-open modes and routing actions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_OPEN_OFF: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_OPEN_NEW_TAB: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_OPEN_NEW_WINDOW: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_ROUTE_NONE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_ROUTE_EXISTS: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_ROUTE_NEW_TAB: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TELL_ROUTE_NEW_WINDOW: i32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CHAT_WINDOWS: i32 = 4;

/// ChatStore ring capacity.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_CAPACITY: usize = 2048;

/// Aurora color stack maximum nesting depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLOR_MAX_DEPTH: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COLOR_DEFAULT_RGB: u32 = 0x00ff_ffff;

/// Input markup classes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MARKUP_PLAIN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MARKUP_EMOTE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MARKUP_SPEECH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MARKUP_OOC: u8 = 3;

/// Tell echo pending queue cap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PENDING_TELLS: usize = 8;

/// ChatAnim thresholds.
pub const ANIM_SNAP_PX: f32 = 0.5;
pub const ANIM_MAX_RESIDUAL_PX: f32 = 160.0;

/// EditBuffer limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_MAX_LENGTH: usize = 4000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_HISTORY_CAP: usize = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDIT_UNDO_CAP: usize = 200;

// ============================================================================
// Verus-verified core types & pure state machines
// ============================================================================

/// Typing bar focus/unfocus latch (`TypingSignal`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TypingLatch {
    pub focused: bool,
}

/// Pure tell routing decision (`TellRouter.Decision`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TellDecision {
    pub action: i32,
    pub window_index: i32,
    pub tab_index: i32,
}

/// ChatStore ring indices & version counters (`ChatStore`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StoreRingState {
    pub next: usize,
    pub size: usize,
    pub written: i64,
    pub tell_count: usize,
    pub version: i32,
}

/// Fixed-depth Aurora color tag stack (`ColorRunParser`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ColorStack {
    pub entries: [u32; COLOR_MAX_DEPTH],
    pub depth: usize,
}

impl Default for ColorStack {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTypingLatch(TypingLatch);

    #[verifier::external_type_specification]
    pub struct ExTellDecision(TellDecision);

    #[verifier::external_type_specification]
    pub struct ExStoreRingState(StoreRingState);

    #[verifier::external_type_specification]
    pub struct ExColorStack(ColorStack);
}

/// Map the engine's channel flag + latched server chat minor to the CX channel flag (`InboundChannel.Filed`).
///
/// A tell always arrives through the server chat handler. The engine flags one other kind of line Tell: a voice command
/// (`HandleServerToPlayerQuickChat`), which the server sends to everyone within talking distance, so it is filed as Talk.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (flag == CH_FLAG_SHOUT && (minor == DM_CHANNEL_MINOR || minor == DM_CHANNEL_FROM_DM_MINOR)) ==> r == CH_FLAG_DM,
        (flag == CH_FLAG_DM && minor == TELL_FROM_DM_MINOR) ==> r == (CH_FLAG_DM | CH_FLAG_TELL),
        (flag == CH_FLAG_TELL && minor == NO_MINOR) ==> r == CH_FLAG_TALK,
        (!(flag == CH_FLAG_SHOUT && (minor == DM_CHANNEL_MINOR || minor == DM_CHANNEL_FROM_DM_MINOR))
            && !(flag == CH_FLAG_DM && minor == TELL_FROM_DM_MINOR)
            && !(flag == CH_FLAG_TELL && minor == NO_MINOR)) ==> r == flag,
))]
pub const fn filed_channel(flag: u32, minor: i32) -> u32 {
    if flag == CH_FLAG_SHOUT && (minor == DM_CHANNEL_MINOR || minor == DM_CHANNEL_FROM_DM_MINOR) {
        CH_FLAG_DM
    } else if flag == CH_FLAG_DM && minor == TELL_FROM_DM_MINOR {
        CH_FLAG_DM | CH_FLAG_TELL
    } else if flag == CH_FLAG_TELL && minor == NO_MINOR {
        CH_FLAG_TALK
    } else {
        flag
    }
}

/// Decide whether an inbound line raises a desktop notification (`SpeechNotify.ShouldNotify`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !background ==> !r,
        player_id == NO_PLAYER_ID ==> !r,
        (has_local && player_id == local_id) ==> !r,
        ((channel & SPEECH_CHANNEL_MASK) == 0) ==> !r,
        r <==> (background && (channel & SPEECH_CHANNEL_MASK) != 0 && player_id != NO_PLAYER_ID && (!has_local || player_id != local_id)),
))]
pub const fn should_notify(
    channel: u32,
    player_id: u32,
    has_local: bool,
    local_id: u32,
    background: bool,
) -> bool {
    background
        && (channel & SPEECH_CHANNEL_MASK) != 0
        && player_id != NO_PLAYER_ID
        && (!has_local || player_id != local_id)
}

/// Vanilla chat-prompt mode for a channel (`TypingSignal.ModeOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        channel_tag == CH_TAG_WHISPER ==> r == 1,
        channel_tag == CH_TAG_SHOUT ==> r == 2,
        channel_tag == CH_TAG_PARTY ==> r == 3,
        channel_tag == CH_TAG_DM ==> r == 4,
        (channel_tag != CH_TAG_WHISPER && channel_tag != CH_TAG_SHOUT
            && channel_tag != CH_TAG_PARTY && channel_tag != CH_TAG_DM) ==> r == 0,
        0 <= r <= 4,
))]
pub const fn chat_mode_of(channel_tag: i32) -> i32 {
    if channel_tag == CH_TAG_WHISPER {
        1
    } else if channel_tag == CH_TAG_SHOUT {
        2
    } else if channel_tag == CH_TAG_PARTY {
        3
    } else if channel_tag == CH_TAG_DM {
        4
    } else {
        0
    }
}

/// Whether the CX chatbox is the chat from now on. The stock chat window and prompt live from a module's load to its
/// end, so the chat changes hands only at the main menu, where the engine has neither.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        at_main_menu ==> r == wanted,
        !at_main_menu ==> r == active,
))]
pub const fn chat_active_next(active: bool, wanted: bool, at_main_menu: bool) -> bool {
    if at_main_menu { wanted } else { active }
}

impl TypingLatch {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { focused: false }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).focused == true,
            r == !old(self).focused,
    ))]
    pub fn focus(&mut self) -> bool {
        if self.focused {
            false
        } else {
            self.focused = true;
            true
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).focused == false,
            r == old(self).focused,
    ))]
    pub fn unfocus(&mut self) -> bool {
        if !self.focused {
            false
        } else {
            self.focused = false;
            true
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).focused == false,
    ))]
    pub fn reset(&mut self) {
        self.focused = false;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.focused,
    ))]
    pub const fn is_focused(&self) -> bool {
        self.focused
    }
}

/// Pure tell routing decision (`TellRouter.Route`).
/// `existing_win >= 0` means an existing pinned tab was found at `(existing_win, existing_tab)`.
/// `first_tells_here >= 0` is the first window with `TellsHere`, else `-1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        mode == TELL_OPEN_OFF ==> d.action == TELL_ROUTE_NONE,
        (mode != TELL_OPEN_OFF && existing_win >= 0) ==> (d.action == TELL_ROUTE_EXISTS && d.window_index == existing_win && d.tab_index == existing_tab),
        (mode == TELL_OPEN_NEW_TAB && existing_win < 0) ==> (d.action == TELL_ROUTE_NEW_TAB && d.window_index == (if first_tells_here >= 0 { first_tells_here } else { focused_index })),
        (mode != TELL_OPEN_OFF && mode != TELL_OPEN_NEW_TAB && existing_win < 0 && window_count >= MAX_CHAT_WINDOWS) ==> d.action == TELL_ROUTE_NEW_TAB,
        (mode != TELL_OPEN_OFF && mode != TELL_OPEN_NEW_TAB && existing_win < 0 && window_count < MAX_CHAT_WINDOWS) ==> d.action == TELL_ROUTE_NEW_WINDOW,
))]
pub const fn route_tell(
    mode: i32,
    focused_index: i32,
    window_count: i32,
    first_tells_here: i32,
    existing_win: i32,
    existing_tab: i32,
) -> TellDecision {
    if mode == TELL_OPEN_OFF {
        return TellDecision {
            action: TELL_ROUTE_NONE,
            window_index: 0,
            tab_index: 0,
        };
    }
    if existing_win >= 0 {
        return TellDecision {
            action: TELL_ROUTE_EXISTS,
            window_index: existing_win,
            tab_index: existing_tab,
        };
    }
    let target = if first_tells_here >= 0 {
        first_tells_here
    } else {
        focused_index
    };
    if mode == TELL_OPEN_NEW_TAB || window_count >= MAX_CHAT_WINDOWS {
        TellDecision {
            action: TELL_ROUTE_NEW_TAB,
            window_index: target,
            tab_index: 0,
        }
    } else {
        TellDecision {
            action: TELL_ROUTE_NEW_WINDOW,
            window_index: target,
            tab_index: 0,
        }
    }
}

/// Whether a tab starts flashing as unread when a tell lands (`TellRouter.MarkUnread`).
/// `incoming_tell`: the line is a tell someone else sent (not the player's own echo);
/// `is_active`: the tab is its window's showing tab; `tell_tab`: a Tell tab (Tell-only or player-pinned);
/// `matches`: the tab's filter shows the line; `shown_on_active`: some window's showing tab already shows it.
/// A Tell tab flashes for every tell it holds while hidden; any other tab flashes only for a tell no window shows.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (incoming_tell && !is_active && matches && (tell_tab || !shown_on_active)),
        !incoming_tell ==> !r,
        is_active ==> !r,
        !matches ==> !r,
        (incoming_tell && !is_active && matches && tell_tab) ==> r,
        (incoming_tell && !is_active && matches && !shown_on_active) ==> r,
))]
pub const fn tell_tab_unread(
    incoming_tell: bool,
    is_active: bool,
    tell_tab: bool,
    matches: bool,
    shown_on_active: bool,
) -> bool {
    incoming_tell && !is_active && matches && (tell_tab || !shown_on_active)
}

/// Tell target resolution precedence (`TellTarget.Resolve` / `ResolveName`):
/// `1` = typed target, `2` = tab pin, `0` = none.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        has_typed ==> r == 1,
        (!has_typed && has_pin) ==> r == 2,
        (!has_typed && !has_pin) ==> r == 0,
))]
pub const fn resolve_tell_target_kind(has_typed: bool, has_pin: bool) -> i32 {
    if has_typed {
        1
    } else if has_pin {
        2
    } else {
        0
    }
}

/// Compute the ring slot `seen` positions behind `next` in a ring of size `STORE_CAPACITY`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        next < STORE_CAPACITY,
        seen < STORE_CAPACITY,
    ensures
        r < STORE_CAPACITY,
))]
pub const fn ring_slot_back(next: usize, seen: usize) -> usize {
    let dist = seen + 1;
    if next >= dist {
        next - dist
    } else {
        next + STORE_CAPACITY - dist
    }
}

impl StoreRingState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            next: 0,
            size: 0,
            written: 0,
            tell_count: 0,
            version: 0,
        }
    }

    /// Reserve the next ring slot for a non-tell line and advance indices.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
        requires
            old(self).next < STORE_CAPACITY,
            old(self).size <= STORE_CAPACITY,
            old(self).written < i64::MAX,
        ensures
            slot == old(self).next,
            slot < STORE_CAPACITY,
            final(self).next < STORE_CAPACITY,
            final(self).size <= STORE_CAPACITY,
            final(self).written == old(self).written + 1,
    ))]
    pub fn advance_ring(&mut self) -> usize {
        let slot = self.next;
        self.next = if self.next + 1 < STORE_CAPACITY {
            self.next + 1
        } else {
            0
        };
        if self.size < STORE_CAPACITY {
            self.size += 1;
        }
        self.written += 1;
        self.version = if self.version == i32::MAX {
            i32::MIN
        } else {
            self.version + 1
        };
        slot
    }

    /// Record a tell append and return its ring ordering mark.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mark =>
        requires
            old(self).tell_count < usize::MAX,
        ensures
            mark == old(self).written,
            final(self).tell_count == old(self).tell_count + 1,
            final(self).next == old(self).next,
            final(self).size == old(self).size,
            final(self).written == old(self).written,
    ))]
    pub fn add_tell_mark(&mut self) -> i64 {
        let mark = self.written;
        self.tell_count += 1;
        self.version = if self.version == i32::MAX {
            i32::MIN
        } else {
            self.version + 1
        };
        mark
    }

    /// Reset ring and tell counts on session boundary while bumping version.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).next == 0,
            final(self).size == 0,
            final(self).tell_count == 0,
    ))]
    pub fn clear(&mut self) {
        self.next = 0;
        self.size = 0;
        self.tell_count = 0;
        self.version = if self.version == i32::MAX {
            i32::MIN
        } else {
            self.version + 1
        };
    }

    /// Total retained lines (ring + tells).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.size <= STORE_CAPACITY,
            self.tell_count <= usize::MAX - STORE_CAPACITY,
        ensures
            r == self.size + self.tell_count,
    ))]
    pub const fn total_count(&self) -> usize {
        self.size + self.tell_count
    }
}

/// Choose the next line source in `ChatStore.View`'s newest-first merge walk:
/// `1` = take tell at `t_idx`, `2` = take ring at `seen`, `0` = exhausted.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        seen <= STORE_CAPACITY,
        written >= seen as i64,
    ensures
        r == 0 || r == 1 || r == 2,
        (t_idx < 0 && seen >= size) ==> r == 0,
        (t_idx >= 0 && seen >= size) ==> r == 1,
        (t_idx < 0 && seen < size) ==> r == 2,
))]
pub const fn choose_next_store_source(
    t_idx: isize,
    tell_mark: i64,
    seen: usize,
    size: usize,
    written: i64,
) -> i32 {
    let ring = seen < size;
    if t_idx >= 0 && (!ring || tell_mark > written - 1 - (seen as i64)) {
        1
    } else if ring {
        2
    } else {
        0
    }
}

/// Tab receive filter match (`ChatStore.View` & `Tab.Matches`).
///
/// - When `(channel_mask & line_channel) == 0`, never matches.
/// - When unpinned (`!has_pin`) and no player filter (`!has_player_id`), matches every line on the channel.
/// - When unpinned (`!has_pin`) with a player filter (`has_player_id`), matches iff `line_pid == filter_pid`.
/// - When pinned (`has_pin`):
///   - Outbound Tell echoes (`has_recip`) match strictly by recipient name (`recip_matches`), never sender or PID.
///   - Named incoming lines (`!has_recip && has_sender`) match strictly by sender name (`sender_matches`), so a
///     recycled session `PlayerId` never leaks another player's Tells.
///   - Unnamed lines (`!has_recip && !has_sender`) fall back to `has_player_id && line_pid == filter_pid`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((channel_mask & line_channel) == 0) ==> !r,
        ((channel_mask & line_channel) != 0 && !has_player_id && !has_pin) ==> r,
        ((channel_mask & line_channel) != 0 && !has_pin && has_player_id) ==> r == (line_pid == filter_pid),
        ((channel_mask & line_channel) != 0 && has_pin && has_recip) ==> r == recip_matches,
        ((channel_mask & line_channel) != 0 && has_pin && !has_recip && has_sender) ==> r == sender_matches,
        ((channel_mask & line_channel) != 0 && has_pin && !has_recip && !has_sender)
            ==> r == (has_player_id && line_pid == filter_pid),
        r <==> ((channel_mask & line_channel) != 0
            && ((!has_player_id && !has_pin)
                || (!has_pin && has_player_id && line_pid == filter_pid)
                || (has_pin
                    && ((has_recip && recip_matches)
                        || (!has_recip && has_sender && sender_matches)
                        || (!has_recip && !has_sender && has_player_id && line_pid == filter_pid))))),
))]
pub const fn line_matches_filter(
    channel_mask: u32,
    line_channel: u32,
    has_player_id: bool,
    filter_pid: u32,
    line_pid: u32,
    has_pin: bool,
    has_recip: bool,
    recip_matches: bool,
    has_sender: bool,
    sender_matches: bool,
) -> bool {
    if (channel_mask & line_channel) == 0 {
        return false;
    }
    if !has_player_id && !has_pin {
        return true;
    }
    if has_pin {
        if has_recip {
            return recip_matches;
        }
        if has_sender {
            return sender_matches;
        }
        return has_player_id && line_pid == filter_pid;
    }
    has_player_id && line_pid == filter_pid
}

impl ColorStack {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            entries: [COLOR_DEFAULT_RGB; COLOR_MAX_DEPTH],
            depth: 0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).depth <= COLOR_MAX_DEPTH,
        ensures
            final(self).depth <= COLOR_MAX_DEPTH,
            old(self).depth < COLOR_MAX_DEPTH ==> (final(self).depth == old(self).depth + 1 && final(self).entries[old(self).depth as int] == rgb),
            old(self).depth == COLOR_MAX_DEPTH ==> final(self).depth == COLOR_MAX_DEPTH,
    ))]
    pub fn push(&mut self, rgb: u32) {
        if self.depth < COLOR_MAX_DEPTH {
            self.entries[self.depth] = rgb;
            self.depth += 1;
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).depth <= COLOR_MAX_DEPTH,
        ensures
            final(self).depth <= COLOR_MAX_DEPTH,
            old(self).depth > 0 ==> final(self).depth == old(self).depth - 1,
            old(self).depth == 0 ==> final(self).depth == 0,
    ))]
    pub fn pop(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.depth <= COLOR_MAX_DEPTH,
        ensures
            self.depth == 0 ==> r == COLOR_DEFAULT_RGB,
            self.depth > 0 ==> r == self.entries[(self.depth - 1) as int],
    ))]
    pub const fn current(&self) -> u32 {
        if self.depth > 0 {
            self.entries[self.depth - 1]
        } else {
            COLOR_DEFAULT_RGB
        }
    }
}

/// Cyclic next/previous match index for `NameCompleter.Step`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        len > 0,
        idx < len,
    ensures
        r < len,
        (!back && idx + 1 < len) ==> r == idx + 1,
        (!back && idx + 1 == len) ==> r == 0,
        (back && idx > 0) ==> r == idx - 1,
        (back && idx == 0) ==> r == len - 1,
))]
pub const fn completer_step_index(idx: usize, len: usize, back: bool) -> usize {
    if back {
        if idx == 0 { len - 1 } else { idx - 1 }
    } else if idx + 1 < len {
        idx + 1
    } else {
        0
    }
}

/// Whether a chat line begins with vanilla's `##` console prefix (`CGuiInGameChatPrompt::ParseChatString`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (len >= 2 && c0 == 0x23u16 && c1 == 0x23u16),
))]
pub const fn has_console_prefix(len: usize, c0: u16, c1: u16) -> bool {
    len >= 2 && c0 == 0x23 && c1 == 0x23
}

/// Clamp a console command payload length to `MAX_CONSOLE_CMD_BYTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= MAX_CONSOLE_CMD_BYTES,
        r <= raw_len,
        raw_len <= MAX_CONSOLE_CMD_BYTES ==> r == raw_len,
        raw_len > MAX_CONSOLE_CMD_BYTES ==> r == MAX_CONSOLE_CMD_BYTES,
))]
pub const fn clamp_console_cmd_len(raw_len: usize) -> usize {
    if raw_len > MAX_CONSOLE_CMD_BYTES {
        MAX_CONSOLE_CMD_BYTES
    } else {
        raw_len
    }
}

/// Clamp a console reply payload length to `MAX_CONSOLE_REPLY_BYTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= MAX_CONSOLE_REPLY_BYTES,
        r <= raw_len,
        raw_len <= MAX_CONSOLE_REPLY_BYTES ==> r == raw_len,
        raw_len > MAX_CONSOLE_REPLY_BYTES ==> r == MAX_CONSOLE_REPLY_BYTES,
))]
pub const fn clamp_console_reply_len(raw_len: usize) -> usize {
    if raw_len > MAX_CONSOLE_REPLY_BYTES {
        MAX_CONSOLE_REPLY_BYTES
    } else {
        raw_len
    }
}

// ============================================================================
// UTF-16 & no_std math helpers (external to Verus)
// ============================================================================

/// Exact BMP match for .NET `char.IsWhiteSpace(char)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn is_ws_u16(c: u16) -> bool {
    matches!(
        c,
        0x0009..=0x000D
            | 0x0020
            | 0x0085
            | 0x00A0
            | 0x1680
            | 0x2000..=0x200A
            | 0x2028
            | 0x2029
            | 0x202F
            | 0x205F
            | 0x3000
    )
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_high_surrogate(c: u16) -> bool {
    (0xD800..=0xDBFF).contains(&c)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_low_surrogate(c: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&c)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn fold_upper_u16(c: u16) -> u16 {
    if (b'a' as u16..=b'z' as u16).contains(&c) {
        return c - 32;
    }
    if c < 0x80 {
        return c;
    }
    if let Some(ch) = char::from_u32(c as u32) {
        let mut up = ch.to_uppercase();
        if let Some(first) = up.next()
            && up.next().is_none()
            && (first as u32) <= 0xFFFF
        {
            return first as u16;
        }
    }
    c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn eq_ignore_case_u16(a: &[u16], b: &[u16]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for i in 0..a.len() {
        if fold_upper_u16(a[i]) != fold_upper_u16(b[i]) {
            return false;
        }
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn starts_with_ignore_case_u16(hay: &[u16], needle: &[u16]) -> bool {
    hay.len() >= needle.len() && eq_ignore_case_u16(&hay[..needle.len()], needle)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn contains_exact_u16(hay: &[u16], needle: &[u16]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if needle.len() > hay.len() {
        return false;
    }
    let last = hay.len() - needle.len();
    for i in 0..=last {
        if hay[i..i + needle.len()] == *needle {
            return true;
        }
    }
    false
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn contains_space_prefix_ignore_case_u16(hay: &[u16], prefix: &[u16]) -> bool {
    let need = prefix.len() + 1;
    if need > hay.len() {
        return false;
    }
    let last = hay.len() - need;
    for i in 0..=last {
        if hay[i] == b' ' as u16 && eq_ignore_case_u16(&hay[i + 1..i + need], prefix) {
            return true;
        }
    }
    false
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn trim_range_u16(s: &[u16]) -> (usize, usize) {
    let mut a = 0usize;
    let mut b = s.len();
    while a < b && is_ws_u16(s[a]) {
        a += 1;
    }
    while b > a && is_ws_u16(s[b - 1]) {
        b -= 1;
    }
    (a, b)
}

/// Pure `#![no_std]` double-precision `exp(x)` accurate to ~1e-14 across the full finite range.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x < -708.0 {
        return 0.0;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    const LN2: f64 = core::f64::consts::LN_2;
    const INV_LN2: f64 = core::f64::consts::LOG2_E;
    let kf = x * INV_LN2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = x - (k as f64) * LN2;
    // Degree-9 Taylor polynomial on |r| <= ln(2)/2 ≈ 0.3466 (error < 1e-14).
    let mut p = 1.0 / 362880.0;
    p = p * r + 1.0 / 40320.0;
    p = p * r + 1.0 / 5040.0;
    p = p * r + 1.0 / 720.0;
    p = p * r + 1.0 / 120.0;
    p = p * r + 1.0 / 24.0;
    p = p * r + 1.0 / 6.0;
    p = p * r + 0.5;
    p = p * r + 1.0;
    p = p * r + 1.0;
    let exp_bits = ((1023i64 + k as i64) as u64) << 52;
    p * f64::from_bits(exp_bits)
}

// ============================================================================
// SpeechNotify text truncation
// ============================================================================

/// Trim UTF-16 text and cap to `NOTIFY_MAX_CHARS` code units with trailing `'…'` (`0x2026`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn truncate_notify_u16(input: &[u16]) -> Vec<u16> {
    let (a, b) = trim_range_u16(input);
    let trimmed = &input[a..b];
    if trimmed.len() <= NOTIFY_MAX_CHARS {
        return trimmed.to_vec();
    }
    let mut out = Vec::with_capacity(NOTIFY_MAX_CHARS);
    out.extend_from_slice(&trimmed[..NOTIFY_MAX_CHARS - 1]);
    out.push(0x2026);
    out
}

// ============================================================================
// ColorRunParser
// ============================================================================

/// One parsed color run slice `[start, start + len)` with active `0x00RRGGBB` color.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ColorRunSpan {
    pub start: u32,
    pub len: u32,
    pub rgb: u32,
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn color_byte_of(c: u16, cp_table: Option<&[u16; 128]>) -> Option<u8> {
    if c <= 0xff {
        return Some(c as u8);
    }
    if let Some(tbl) = cp_table {
        for (idx, &cp) in tbl.iter().enumerate() {
            if cp == c {
                return Some((0x80 + idx) as u8);
            }
        }
    }
    None
}

/// Match `ColorTokens.At(s, i, out open, out rgb)` over UTF-16 code units.
/// Returns `(token_len, is_open, rgb)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn color_token_at_u16(s: &[u16], i: usize, cp_table: Option<&[u16; 128]>) -> (usize, bool, u32) {
    if i + 3 >= s.len() || s[i] != b'<' as u16 {
        return (0, false, 0);
    }
    if s[i + 1] == b'/' as u16 && s[i + 2] == b'c' as u16 && s[i + 3] == b'>' as u16 {
        return (4, false, 0);
    }
    if i + 5 >= s.len() || s[i + 1] != b'c' as u16 || s[i + 5] != b'>' as u16 {
        return (0, false, 0);
    }
    let (Some(r), Some(g), Some(b)) = (
        color_byte_of(s[i + 2], cp_table),
        color_byte_of(s[i + 3], cp_table),
        color_byte_of(s[i + 4], cp_table),
    ) else {
        return (0, false, 0);
    };
    let rgb = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
    (6, true, rgb)
}

/// Parse Aurora `<cRGB>` / `</c>` tags in `s` into contiguous `(start, len, rgb)` runs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_color_runs_u16(s: &[u16], cp_table: Option<&[u16; 128]>) -> Vec<ColorRunSpan> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut runs = Vec::with_capacity(4);
    let mut stack = ColorStack::new();
    let mut cur_rgb = COLOR_DEFAULT_RGB;
    let mut seg_start = 0usize;
    let mut i = 0usize;
    while i < s.len() {
        let (tok, open, rgb) = color_token_at_u16(s, i, cp_table);
        if tok == 0 {
            i += 1;
            continue;
        }
        if i > seg_start {
            runs.push(ColorRunSpan {
                start: seg_start as u32,
                len: (i - seg_start) as u32,
                rgb: cur_rgb,
            });
        }
        if open {
            if stack.depth < COLOR_MAX_DEPTH {
                stack.push(rgb);
                cur_rgb = rgb;
            }
        } else {
            stack.pop();
            cur_rgb = stack.current();
        }
        i += tok;
        seg_start = i;
    }
    if s.len() > seg_start {
        runs.push(ColorRunSpan {
            start: seg_start as u32,
            len: (s.len() - seg_start) as u32,
            rgb: cur_rgb,
        });
    }
    runs
}

// ============================================================================
// ChatAnim
// ============================================================================

/// Shared chat body residual animation state (`ChatAnim`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ChatAnimState {
    pub residual: f32,
    pub last_tick_ms: i64,
    pub primed: bool,
}

impl ChatAnimState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            residual: 0.0,
            last_tick_ms: 0,
            primed: false,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn add_residual(&mut self, px: f32) {
        let r = self.residual + px;
        self.residual = if r > ANIM_MAX_RESIDUAL_PX {
            ANIM_MAX_RESIDUAL_PX
        } else if r < -ANIM_MAX_RESIDUAL_PX {
            -ANIM_MAX_RESIDUAL_PX
        } else {
            r
        };
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn tick(&mut self, now_ms: i64, tau_ms: f32) -> f32 {
        let tau_s = (tau_ms as f64) / 1000.0;
        let tau = if tau_s <= 0.0 { 0.001 } else { tau_s };
        if !self.primed {
            self.primed = true;
            self.last_tick_ms = now_ms;
            return self.residual;
        }
        let dt = (now_ms.wrapping_sub(self.last_tick_ms) as f64) / 1000.0;
        self.last_tick_ms = now_ms;
        if self.residual != 0.0 {
            self.residual *= exp_f64(-dt / tau) as f32;
            if self.residual < ANIM_SNAP_PX && self.residual > -ANIM_SNAP_PX {
                self.residual = 0.0;
            }
        }
        self.residual
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn reset(&mut self, residual: f32) {
        self.residual = residual;
        self.last_tick_ms = 0;
        self.primed = false;
    }
}

/// Line fade alpha from .NET `DateTime.Ticks` (100 ns units, 10_000_000 ticks/sec).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn chat_fade_alpha(
    now_ticks: i64,
    ts_ticks: i64,
    last_scroll_ticks: i64,
    enabled: bool,
    hold_sec: f64,
    fade_sec: f64,
) -> f32 {
    if !enabled {
        return 1.0;
    }
    let from = if ts_ticks > last_scroll_ticks {
        ts_ticks
    } else {
        last_scroll_ticks
    };
    let age = (now_ticks.saturating_sub(from) as f64) / 10_000_000.0;
    if age <= hold_sec {
        return 1.0;
    }
    if age >= hold_sec + fade_sec {
        return 0.0;
    }
    (1.0 - (age - hold_sec) / fade_sec) as f32
}

// ============================================================================
// TellTarget echo ledger
// ============================================================================

/// FIFO queue of outbound tells awaiting their server echo (`TellTarget.Sent` / `TakeEcho`).
#[derive(Clone, Debug, Default)]
pub struct TellEchoLedger {
    entries: Vec<(Vec<u16>, Vec<u16>)>,
}

impl TellEchoLedger {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn sent(&mut self, recipient: &[u16], wire: &[u16]) {
        self.entries.push((recipient.to_vec(), wire.to_vec()));
        while self.entries.len() > MAX_PENDING_TELLS {
            self.entries.remove(0);
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn peek_echo(&self, raw: &[u16]) -> Option<Vec<u16>> {
        for (recip, wire) in &self.entries {
            if contains_exact_u16(raw, wire) {
                return Some(recip.clone());
            }
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn take_echo(&mut self, raw: &[u16]) -> Option<Vec<u16>> {
        let mut found = None;
        for (idx, (_, wire)) in self.entries.iter().enumerate() {
            if contains_exact_u16(raw, wire) {
                found = Some(idx);
                break;
            }
        }
        let idx = found?;
        let name = self.entries[idx].0.clone();
        self.entries.drain(0..=idx);
        Some(name)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

// ============================================================================
// ChatCommands
// ============================================================================

/// Parsed leading slash-command result (`ChatCommands.Parse`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ParsedCommand {
    pub channel: i32,
    pub has_target: u8,
    /// The target names a player (account), not a character: the token was `/tp` or `/tellplayer`, which
    /// `CGuiInGameChatPrompt::ParseChatString` resolves through `GetPlayerByPlayerName` where `/t` and
    /// `/tell` go through `GetPlayerByCreatureName`. Set with or without a target.
    pub target_by_player: u8,
    /// The target is looked up by the server, not on the client roster: the token was `/o`, which
    /// `ParseChatString` always sends in the by-name form.
    pub target_by_server: u8,
    pub target_start: u32,
    pub target_len: u32,
    pub rest_start: u32,
    pub rest_len: u32,
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eq_ascii_ci_u16(slice: &[u16], ascii_lower: &[u8]) -> bool {
    if slice.len() != ascii_lower.len() {
        return false;
    }
    for i in 0..slice.len() {
        let c = slice[i];
        let b = if (b'A' as u16..=b'Z' as u16).contains(&c) {
            (c + 32) as u8
        } else if c <= 0x7f {
            c as u8
        } else {
            return false;
        };
        if b != ascii_lower[i] {
            return false;
        }
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_cmd_ws(s: &[u16], start: usize) -> Option<usize> {
    for (offset, &c) in s[start..].iter().enumerate() {
        if c == b' ' as u16 || c == b'\t' as u16 {
            return Some(start + offset);
        }
    }
    None
}

/// Parse a leading `##` console command prefix over UTF-16 code units, returning the command
/// payload after `##` (which may be empty for bare `##`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_console_command_u16(text: &[u16]) -> Option<&[u16]> {
    if text.len() >= 2 && has_console_prefix(text.len(), text[0], text[1]) {
        Some(&text[2..])
    } else {
        None
    }
}

/// Prepare a mutable, NUL-terminated, bounded engine-byte command buffer for `FuncInterp(char*)`.
/// Stops at any interior NUL, caps at `MAX_CONSOLE_CMD_BYTES`, and always returns at least `[0]`
/// so bare `##` never passes a null pointer into `FuncInterp`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn prepare_console_cmd_bytes(raw: &[u8]) -> Vec<u8> {
    let nul_pos = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let take = clamp_console_cmd_len(nul_pos);
    let mut out = Vec::with_capacity(take + 1);
    out.extend_from_slice(&raw[..take]);
    out.push(0);
    out
}

/// Format raw engine-codepage reply bytes from `FuncInterp` as `"**Console**: <reply>"`,
/// matching vanilla `CGuiInGameChatPrompt::ParseChatString`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn format_console_reply_bytes(reply: &[u8]) -> Vec<u8> {
    let nul_pos = reply.iter().position(|&b| b == 0).unwrap_or(reply.len());
    let take = clamp_console_reply_len(nul_pos);
    let mut out = Vec::with_capacity(CONSOLE_REPLY_PREFIX.len() + take);
    out.extend_from_slice(CONSOLE_REPLY_PREFIX);
    out.extend_from_slice(&reply[..take]);
    out
}

/// Parse a leading channel slash-command over UTF-16 code units (`ChatCommands.Parse`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_chat_command_u16(text: &[u16]) -> ParsedCommand {
    let passthrough = ParsedCommand {
        channel: CH_TAG_NONE,
        has_target: 0,
        target_by_player: 0,
        target_by_server: 0,
        target_start: 0,
        target_len: 0,
        rest_start: 0,
        rest_len: text.len() as u32,
    };
    if text.is_empty() || text[0] != b'/' as u16 {
        return passthrough;
    }
    // The command word ends at the first space and nothing else, as vanilla's `Find(' ')` has it.
    let sp = text.iter().position(|&c| c == b' ' as u16);
    let tok = match sp {
        Some(pos) => &text[1..pos],
        None => &text[1..],
    };
    // The words vanilla knows, and no others: an unknown one goes out whole on the current channel.
    let is_o = eq_ascii_ci_u16(tok, b"o");
    let by_player = u8::from(eq_ascii_ci_u16(tok, b"tp") || eq_ascii_ci_u16(tok, b"tellplayer"));
    let ch = if eq_ascii_ci_u16(tok, b"d") {
        CH_TAG_CONSOLE
    } else if eq_ascii_ci_u16(tok, b"p") {
        CH_TAG_PARTY
    } else if eq_ascii_ci_u16(tok, b"s") {
        CH_TAG_SHOUT
    } else if eq_ascii_ci_u16(tok, b"w") {
        CH_TAG_WHISPER
    } else if eq_ascii_ci_u16(tok, b"dm") {
        CH_TAG_DM
    } else if is_o || by_player != 0 || eq_ascii_ci_u16(tok, b"t") || eq_ascii_ci_u16(tok, b"tell") {
        CH_TAG_TELL
    } else if eq_ascii_ci_u16(tok, b"invite") {
        CH_TAG_INVITE
    } else if eq_ascii_ci_u16(tok, b"accept") {
        CH_TAG_ACCEPT
    } else if eq_ascii_ci_u16(tok, b"tk") || eq_ascii_ci_u16(tok, b"talk") {
        CH_TAG_TALK
    } else {
        return passthrough;
    };

    // What follows the one space goes out untrimmed. With no space vanilla takes its substring from index 0,
    // so a bare command's message is the whole line, slash included.
    let rest_start = match sp {
        None => 0,
        Some(pos) => pos + 1,
    };
    if ch == CH_TAG_TELL {
        return parse_tell_target(text, rest_start, by_player, u8::from(is_o));
    }
    ParsedCommand {
        channel: ch,
        // `/invite` reports a miss only when a space followed the word; this byte carries that.
        has_target: u8::from(ch == CH_TAG_INVITE && sp.is_some()),
        target_by_player: 0,
        target_by_server: 0,
        target_start: 0,
        target_len: 0,
        rest_start: rest_start as u32,
        rest_len: (text.len() - rest_start) as u32,
    }
}

/// Split what follows a tell command's one space into target and message, as
/// `CGuiInGameChatPrompt::ParseChatString` does. A target opening with `"` runs to the next `"`, and the
/// message starts after it, past one space when one follows; any other target runs to the first space, and
/// the message starts after that space. Nothing is trimmed. With no closing quote or space, `/t` and `/tp`
/// send nothing (no target, no message), while `/o` sends the whole remainder to an empty name.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_tell_target(text: &[u16], rest: usize, by_player: u8, by_server: u8) -> ParsedCommand {
    let len = text.len();
    let quoted = rest < len && text[rest] == b'"' as u16;
    let name_start = if quoted { rest + 1 } else { rest };
    let delim = if quoted { b'"' as u16 } else { b' ' as u16 };
    let end = text[name_start..]
        .iter()
        .position(|&c| c == delim)
        .map(|off| name_start + off);
    let Some(end) = end else {
        let (has_target, msg) = if by_server != 0 { (1, rest) } else { (0, len) };
        return ParsedCommand {
            channel: CH_TAG_TELL,
            has_target,
            target_by_player: by_player,
            target_by_server: by_server,
            target_start: rest as u32,
            target_len: 0,
            rest_start: msg as u32,
            rest_len: (len - msg) as u32,
        };
    };
    let skip = if quoted && end + 1 < len && text[end + 1] == b' ' as u16 {
        2
    } else {
        1
    };
    let msg = if end + skip < len { end + skip } else { len };
    ParsedCommand {
        channel: CH_TAG_TELL,
        has_target: 1,
        target_by_player: by_player,
        target_by_server: by_server,
        target_start: name_start as u32,
        target_len: (end - name_start) as u32,
        rest_start: msg as u32,
        rest_len: (len - msg) as u32,
    }
}

// ============================================================================
// InputMarkup
// ============================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_tell_cmd_u16(tok: &[u16]) -> bool {
    eq_ascii_ci_u16(tok, b"t")
        || eq_ascii_ci_u16(tok, b"tell")
        || eq_ascii_ci_u16(tok, b"tp")
        || eq_ascii_ci_u16(tok, b"tellplayer")
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn markup_command_prefix(text: &[u16]) -> usize {
    let Some(sp) = find_cmd_ws(text, 0) else {
        return text.len();
    };
    if !is_tell_cmd_u16(&text[1..sp]) {
        return sp;
    }
    let mut j = sp;
    while j < text.len() && (text[j] == b' ' as u16 || text[j] == b'\t' as u16) {
        j += 1;
    }
    if j >= text.len() || text[j] != b'"' as u16 {
        return sp;
    }
    for (off, &c) in text[j + 1..].iter().enumerate() {
        if c == b'"' as u16 {
            let close = j + 1 + off;
            return if close > j + 1 { close + 1 } else { sp };
        }
    }
    sp
}

/// Classify each UTF-16 code unit of `text` into `Plain / Emote / Speech / Ooc` (`InputMarkup.Classify`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn classify_markup_u16(text: &[u16], out: &mut [u8]) {
    let n = text.len().min(out.len());
    for slot in &mut out[..n] {
        *slot = MARKUP_PLAIN;
    }
    if n >= 2 && has_console_prefix(n, text[0], text[1]) {
        return;
    }
    let mut state = MARKUP_PLAIN;
    let mut i = if n > 0 && text[0] == b'/' as u16 {
        markup_command_prefix(&text[..n])
    } else {
        0
    };
    while i < n {
        let c = text[i];
        if state == MARKUP_PLAIN {
            if c == b'(' as u16 && i + 1 < n && text[i + 1] == b'(' as u16 {
                out[i] = MARKUP_OOC;
                out[i + 1] = MARKUP_OOC;
                state = MARKUP_OOC;
                i += 2;
                continue;
            } else if c == b'*' as u16 {
                out[i] = MARKUP_EMOTE;
                state = MARKUP_EMOTE;
            } else if c == b'"' as u16 {
                out[i] = MARKUP_SPEECH;
                state = MARKUP_SPEECH;
            }
            i += 1;
            continue;
        }
        out[i] = state;
        if state == MARKUP_OOC {
            if c == b')' as u16 && i + 1 < n && text[i + 1] == b')' as u16 {
                out[i + 1] = MARKUP_OOC;
                state = MARKUP_PLAIN;
                i += 2;
                continue;
            }
        } else {
            let closer = if state == MARKUP_EMOTE {
                b'*' as u16
            } else {
                b'"' as u16
            };
            if c == closer {
                state = MARKUP_PLAIN;
            }
        }
        i += 1;
    }
}

// ============================================================================
// Snippets
// ============================================================================

/// Parsed snippet entry slices into the original UTF-16 slot (`Snippets.Parse`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SnippetSpan {
    pub abbr_start: u32,
    pub abbr_len: u32,
    pub exp_start: u32,
    pub exp_len: u32,
}

/// Split one snippet entry into `(abbr, expansion)` indices into `slot`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_snippet_u16(slot: &[u16]) -> Option<SnippetSpan> {
    let (a, b) = trim_range_u16(slot);
    if a >= b {
        return None;
    }
    let mut sp = None;
    for i in a..b {
        if slot[i] == b' ' as u16 {
            sp = Some(i);
            break;
        }
    }
    let sp = sp?;
    if sp <= a {
        return None;
    }
    let mut exp_a = sp + 1;
    while exp_a < b && is_ws_u16(slot[exp_a]) {
        exp_a += 1;
    }
    if exp_a >= b {
        return None;
    }
    Some(SnippetSpan {
        abbr_start: a as u32,
        abbr_len: (sp - a) as u32,
        exp_start: exp_a as u32,
        exp_len: (b - exp_a) as u32,
    })
}

/// Find the first slot whose abbreviation matches `token` case-insensitively.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookup_snippet_u16(token: &[u16], slots: &[&[u16]]) -> Option<(usize, SnippetSpan)> {
    if token.is_empty() {
        return None;
    }
    for (idx, slot) in slots.iter().enumerate() {
        if let Some(span) = parse_snippet_u16(slot) {
            let abbr = &slot[span.abbr_start as usize..(span.abbr_start + span.abbr_len) as usize];
            if eq_ignore_case_u16(abbr, token) {
                return Some((idx, span));
            }
        }
    }
    None
}

// ============================================================================
// NameCompleter
// ============================================================================

/// Token bounds returned by `find_completion_token_u16`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CompletionToken {
    pub found: u8,
    pub is_tell_quote: u8,
    pub start: i32,
    pub end: i32,
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_completer_stop(c: u16) -> bool {
    is_ws_u16(c)
        || c == b'*' as u16
        || c == b'"' as u16
        || c == b'(' as u16
        || c == b'[' as u16
        || c == b'/' as u16
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn tell_quote_index_u16(text: &[u16]) -> Option<usize> {
    if text.len() < 4 || text[0] != b'/' as u16 {
        return None;
    }
    let sp = text.iter().position(|&c| c == b' ' as u16)?;
    if sp + 1 >= text.len() || text[sp + 1] != b'"' as u16 {
        return None;
    }
    if is_tell_cmd_u16(&text[1..sp]) {
        Some(sp + 1)
    } else {
        None
    }
}

/// Locate the partial name ending at `caret` (`NameCompleter.Token`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn find_completion_token_u16(text: &[u16], caret: i32) -> CompletionToken {
    let mut out = CompletionToken {
        found: 0,
        is_tell_quote: 0,
        start: caret,
        end: caret,
    };
    if caret < 0 || (caret as usize) > text.len() {
        return out;
    }
    let c = caret as usize;
    if let Some(q) = tell_quote_index_u16(text) {
        let close = text[q + 1..]
            .iter()
            .position(|&ch| ch == b'"' as u16)
            .map(|off| q + 1 + off);
        if c > q && (close.is_none() || close.unwrap() >= c) {
            let start = q + 1;
            let end = if close == Some(c) { c + 1 } else { c };
            out.start = start as i32;
            out.end = end as i32;
            out.is_tell_quote = 1;
            out.found = u8::from(c > start);
            return out;
        }
    }
    let mut start = c;
    while start > 0 && !is_completer_stop(text[start - 1]) {
        start -= 1;
    }
    out.start = start as i32;
    out.end = c as i32;
    out.found = u8::from(start < c);
    out
}

/// Strip `<cRGB>` / `</c>` color tags and trim whitespace (`NameCompleter.Clean`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clean_name_u16(name: &[u16]) -> Vec<u16> {
    if !name.contains(&(b'<' as u16)) {
        let (a, b) = trim_range_u16(name);
        return name[a..b].to_vec();
    }
    let mut buf = Vec::with_capacity(name.len());
    let mut i = 0usize;
    while i < name.len() {
        if name[i] == b'<' as u16
            && i + 5 < name.len()
            && name[i + 1] == b'c' as u16
            && name[i + 5] == b'>' as u16
        {
            i += 6;
            continue;
        }
        if name[i] == b'<' as u16
            && i + 3 < name.len()
            && name[i + 1] == b'/' as u16
            && name[i + 2] == b'c' as u16
            && name[i + 3] == b'>' as u16
        {
            i += 4;
            continue;
        }
        buf.push(name[i]);
        i += 1;
    }
    let (a, b) = trim_range_u16(&buf);
    buf[a..b].to_vec()
}

/// Filter and rank completion candidates (`NameCompleter.Matches`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn match_candidates_u16(prefix: &[u16], candidates: &[&[u16]]) -> Vec<Vec<u16>> {
    let mut whole: Vec<Vec<u16>> = Vec::new();
    let mut word: Vec<Vec<u16>> = Vec::new();
    let mut seen: Vec<Vec<u16>> = Vec::new();
    for cand in candidates {
        let cleaned = clean_name_u16(cand);
        if cleaned.is_empty() {
            continue;
        }
        if seen.iter().any(|s| eq_ignore_case_u16(s, &cleaned)) {
            continue;
        }
        seen.push(cleaned.clone());
        if starts_with_ignore_case_u16(&cleaned, prefix) {
            whole.push(cleaned);
        } else if contains_space_prefix_ignore_case_u16(&cleaned, prefix) {
            word.push(cleaned);
        }
    }
    whole.extend(word);
    whole
}

// ============================================================================
// TextWrapper
// ============================================================================

/// Half-open rune-index range `[start, end)` of one wrapped line (`TextWrapper.LineSpan`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LineSpan {
    pub start: i32,
    pub end: i32,
}

/// Greedy word-wrap over pre-measured rune codepoints and advances (`TextWrapper.WrapRunes`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wrap_runes(codepoints: &[u32], advances: &[f32], max_width: f32) -> Vec<LineSpan> {
    let n = codepoints.len().min(advances.len());
    let mut spans = Vec::new();
    let mut line_start = 0usize;
    let mut last_space: isize = -1;
    let mut cur_w = 0.0f32;
    let mut i = 0usize;
    while i < n {
        let cp = codepoints[i];
        if cp == '\n' as u32 {
            spans.push(LineSpan {
                start: line_start as i32,
                end: i as i32,
            });
            line_start = i + 1;
            last_space = -1;
            cur_w = 0.0;
            i += 1;
            continue;
        }
        let aw = advances[i];
        if cur_w + aw > max_width && i > line_start {
            if last_space > line_start as isize {
                let ls = last_space as usize;
                spans.push(LineSpan {
                    start: line_start as i32,
                    end: ls as i32,
                });
                line_start = ls + 1;
            } else {
                spans.push(LineSpan {
                    start: line_start as i32,
                    end: i as i32,
                });
                line_start = i;
            }
            last_space = -1;
            cur_w = 0.0;
            i = line_start;
            continue;
        }
        cur_w += aw;
        if cp == ' ' as u32 {
            last_space = i as isize;
        }
        i += 1;
    }
    spans.push(LineSpan {
        start: line_start as i32,
        end: n as i32,
    });
    spans
}

// ============================================================================
// EditBuffer
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct AutoPair {
    open: usize,
    close: usize,
}

#[derive(Clone, Debug)]
struct EditSnapshot {
    text: Vec<u16>,
    cursor: usize,
    anchor: isize,
    pairs: Vec<AutoPair>,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum EditGroup {
    None,
    Type,
    Back,
    Del,
    Expand,
}

/// Complete UTF-16 chat edit buffer (`managed/Services/Chat/Core/Input/EditBuffer.cs`).
#[derive(Clone, Debug)]
pub struct RustEditBuffer {
    text: Vec<u16>,
    cursor: usize,
    anchor: isize,
    pairs: Vec<AutoPair>,
    history: Vec<Vec<u16>>,
    hist_idx: usize,
    /// The in-progress line a history browse left, caret and auto-pairs included, so Down past the newest
    /// entry puts it back exactly as it was.
    draft: Option<EditSnapshot>,
    prefix: Vec<u16>,
    undo: Vec<EditSnapshot>,
    redo: Vec<EditSnapshot>,
    group: EditGroup,
    group_caret: isize,
}

impl Default for RustEditBuffer {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl RustEditBuffer {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            text: Vec::new(),
            cursor: 0,
            anchor: -1,
            pairs: Vec::new(),
            history: Vec::new(),
            hist_idx: 0,
            draft: None,
            prefix: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            group: EditGroup::None,
            group_caret: -1,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn length(&self) -> usize {
        self.text.len()
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn text(&self) -> &[u16] {
        &self.text
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn has_selection(&self) -> bool {
        self.anchor >= 0 && self.anchor as usize != self.cursor
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn selection(&self) -> Option<(usize, usize)> {
        if !self.has_selection() {
            return None;
        }
        let a = self.anchor as usize;
        Some((a.min(self.cursor), a.max(self.cursor)))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn selected_text(&self) -> &[u16] {
        match self.selection() {
            Some((a, b)) => &self.text[a..b],
            None => &[],
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn history(&self) -> &[Vec<u16>] {
        &self.history
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert(&mut self, s: &[u16]) {
        if s.is_empty() {
            return;
        }
        self.begin(EditGroup::None, false);
        self.put(s);
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn type_text(&mut self, s: &[u16], pairs: bool) {
        if s.is_empty() {
            return;
        }
        if pairs && s.len() == 1 && self.type_pair(s[0]) {
            return;
        }
        self.type_plain(s);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn backspace(&mut self) {
        if self.has_selection() {
            self.begin(EditGroup::None, false);
            self.delete_selection();
            self.group_caret = self.cursor as isize;
            return;
        }
        if self.has_empty_auto_pair_at_caret() {
            self.begin(EditGroup::Back, false);
            self.text_remove(self.cursor - 1, 2);
            self.cursor -= 1;
            self.group_caret = self.cursor as isize;
            return;
        }
        if self.cursor == 0 {
            return;
        }
        self.begin(EditGroup::Back, false);
        self.cursor -= 1;
        self.text_remove(self.cursor, 1);
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn delete(&mut self) {
        if self.has_selection() {
            self.begin(EditGroup::None, false);
            self.delete_selection();
            self.group_caret = self.cursor as isize;
            return;
        }
        if self.cursor >= self.text.len() {
            return;
        }
        self.begin(EditGroup::Del, false);
        self.text_remove(self.cursor, 1);
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn delete_word_left(&mut self) {
        let to = self.word_left(self.cursor);
        self.delete_to(to);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn delete_word_right(&mut self) {
        let to = self.word_right(self.cursor);
        self.delete_to(to);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_left(&mut self, extend: bool) {
        self.move_to(self.cursor as isize - 1, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_right(&mut self, extend: bool) {
        self.move_to(self.cursor as isize + 1, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_word_left(&mut self, extend: bool) {
        let to = self.word_left(self.cursor) as isize;
        self.move_to(to, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_word_right(&mut self, extend: bool) {
        let to = self.word_right(self.cursor) as isize;
        self.move_to(to, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_caret(&mut self, pos: i32, extend: bool) {
        let mut p = pos.clamp(0, self.text.len() as i32) as usize;
        if p > 0 && p < self.text.len() && is_low_surrogate(self.text[p]) {
            p -= 1;
        }
        self.move_to(p as isize, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn select_word_at(&mut self, index: i32) {
        self.end_group();
        if self.text.is_empty() {
            self.anchor = -1;
            self.cursor = 0;
            return;
        }
        let i = index.clamp(0, (self.text.len() - 1) as i32) as usize;
        let ws = is_ws_u16(self.text[i]);
        let mut a = i;
        let mut b = i + 1;
        while a > 0 && is_ws_u16(self.text[a - 1]) == ws {
            a -= 1;
        }
        while b < self.text.len() && is_ws_u16(self.text[b]) == ws {
            b += 1;
        }
        self.anchor = a as isize;
        self.cursor = b;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
        self.end_group();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn home(&mut self, extend: bool) {
        self.move_to(0, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end(&mut self, extend: bool) {
        self.move_to(self.text.len() as isize, extend);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn replace_range(&mut self, start: i32, end: i32, with: &[u16]) {
        let s = start.clamp(0, self.text.len() as i32) as usize;
        let e = end.clamp(s as i32, self.text.len() as i32) as usize;
        self.begin(EditGroup::None, false);
        self.text_remove(s, e - s);
        self.cursor = s;
        self.anchor = -1;
        self.put(with);
        self.group_caret = self.cursor as isize;
    }

    /// Find the maximal non-whitespace run ending exactly at the caret, if eligible for shortcut expansion.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn expand_candidate_range(&self) -> Option<(usize, usize)> {
        if self.has_selection() {
            return None;
        }
        if self.cursor < self.text.len() && !is_ws_u16(self.text[self.cursor]) {
            return None;
        }
        let mut a = self.cursor;
        while a > 0 && !is_ws_u16(self.text[a - 1]) {
            a -= 1;
        }
        if a == self.cursor {
            return None;
        }
        Some((a, self.cursor))
    }

    /// Apply a shortcut expansion over `[a, cursor)` in an `Expand` undo group.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn commit_expand(&mut self, a: usize, exp: &[u16]) -> bool {
        if a > self.cursor || self.cursor > self.text.len() {
            return false;
        }
        self.begin(EditGroup::Expand, true);
        self.text_remove(a, self.cursor - a);
        self.cursor = a;
        self.put(exp);
        self.group_caret = self.cursor as isize;
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo.pop() else {
            return false;
        };
        let cur = self.snapshot();
        push_bounded(&mut self.redo, cur);
        self.restore(snap);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo.pop() else {
            return false;
        };
        let cur = self.snapshot();
        push_bounded(&mut self.undo, cur);
        self.restore(snap);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn history_prev(&mut self, prefix_search: bool) {
        if self.hist_idx >= self.history.len() {
            self.prefix = if prefix_search {
                self.typed_prefix().to_vec()
            } else {
                Vec::new()
            };
            self.draft = Some(self.snapshot());
        }
        let shown = self.text.clone();
        let mut i = self.hist_idx;
        while i > 0 {
            i -= 1;
            let entry = &self.history[i];
            if !self.matches_prefix(entry) || *entry == shown {
                continue;
            }
            self.hist_idx = i;
            let recalled = entry.clone();
            self.recall(&recalled);
            return;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn history_next(&mut self) {
        if self.hist_idx >= self.history.len() {
            return;
        }
        for i in (self.hist_idx + 1)..self.history.len() {
            if !self.matches_prefix(&self.history[i]) {
                continue;
            }
            self.hist_idx = i;
            let recalled = self.history[i].clone();
            self.recall(&recalled);
            return;
        }
        self.hist_idx = self.history.len();
        match self.draft.take() {
            Some(draft) => self.restore(draft),
            None => self.set(&[]),
        }
        self.undo.clear();
        self.redo.clear();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn load_history(&mut self, lines: &[&[u16]]) {
        self.history.clear();
        for &line in lines {
            if line.is_empty() {
                continue;
            }
            self.history.push(line.to_vec());
            if self.history.len() > EDIT_HISTORY_CAP {
                self.history.remove(0);
            }
        }
        self.hist_idx = self.history.len();
        self.draft = None;
        self.prefix.clear();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn submit(&mut self) -> Vec<u16> {
        let s = self.text.clone();
        if !s.is_empty() && self.history.last().is_none_or(|last| *last != s) {
            self.history.push(s.clone());
            if self.history.len() > EDIT_HISTORY_CAP {
                self.history.remove(0);
            }
        }
        self.clear();
        s
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn load(&mut self, text: &[u16]) {
        self.set(text);
        self.undo.clear();
        self.redo.clear();
        self.end_group();
        self.hist_idx = self.history.len();
        self.draft = None;
        self.prefix.clear();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.load(&[]);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn word_left(&self, mut p: usize) -> usize {
        while p > 0 && is_ws_u16(self.text[p - 1]) {
            p -= 1;
        }
        while p > 0 && !is_ws_u16(self.text[p - 1]) {
            p -= 1;
        }
        p
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn word_right(&self, mut p: usize) -> usize {
        while p < self.text.len() && is_ws_u16(self.text[p]) {
            p += 1;
        }
        while p < self.text.len() && !is_ws_u16(self.text[p]) {
            p += 1;
        }
        p
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn closer(c: u16) -> u16 {
        match c {
            0x28 => 0x29, // '(' -> ')'
            0x5B => 0x5D, // '[' -> ']'
            0x22 => 0x22, // '"' -> '"'
            0x2A => 0x2A, // '*' -> '*'
            _ => 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn is_closer(c: u16) -> bool {
        matches!(c, 0x29 | 0x5D | 0x22 | 0x2A)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn type_pair(&mut self, c: u16) -> bool {
        let close = Self::closer(c);
        if self.has_selection() {
            if close == 0 {
                return false;
            }
            self.wrap_selection(c, close);
            return true;
        }
        if Self::is_closer(c)
            && self.cursor < self.text.len()
            && self.text[self.cursor] == c
            && self.try_step_over_closer(c)
        {
            self.drop_empty_selection();
            self.cursor += 1;
            self.end_group();
            return true;
        }
        if close == 0 {
            return false;
        }
        if self.cursor < self.text.len()
            && !is_ws_u16(self.text[self.cursor])
            && !Self::is_closer(self.text[self.cursor])
        {
            return false;
        }
        if c == close && !self.opens_here(c) {
            return false;
        }
        if self.text.len() + 2 > EDIT_MAX_LENGTH {
            return false;
        }
        self.begin(EditGroup::None, false);
        let open = self.cursor;
        self.text_insert_one(self.cursor, close);
        self.text_insert_one(self.cursor, c);
        self.pairs.push(AutoPair {
            open,
            close: open + 1,
        });
        self.cursor += 1;
        self.group_caret = self.cursor as isize;
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn opens_here(&self, c: u16) -> bool {
        if self.cursor == 0 {
            return true;
        }
        let p = self.text[self.cursor - 1];
        let other = if c == b'"' as u16 {
            b'*' as u16
        } else {
            b'"' as u16
        };
        is_ws_u16(p) || p == b'(' as u16 || p == b'[' as u16 || p == other
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn wrap_selection(&mut self, open: u16, close: u16) {
        if self.text.len() + 2 > EDIT_MAX_LENGTH {
            return;
        }
        let a = (self.anchor as usize).min(self.cursor);
        let b = (self.anchor as usize).max(self.cursor);
        self.begin(EditGroup::None, false);
        self.text_insert_one(b, close);
        self.text_insert_one(a, open);
        self.pairs.push(AutoPair {
            open: a,
            close: b + 1,
        });
        self.anchor = (a + 1) as isize;
        self.cursor = b + 1;
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn has_empty_auto_pair_at_caret(&self) -> bool {
        if self.cursor == 0 || self.cursor >= self.text.len() {
            return false;
        }
        if Self::closer(self.text[self.cursor - 1]) != self.text[self.cursor] {
            return false;
        }
        self.pairs
            .iter()
            .any(|p| p.open == self.cursor - 1 && p.close == self.cursor)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn try_step_over_closer(&mut self, c: u16) -> bool {
        for i in (0..self.pairs.len()).rev() {
            if self.pairs[i].close == self.cursor {
                self.pairs.remove(i);
                return true;
            }
        }
        self.can_skip_closer(c)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn can_skip_closer(&self, c: u16) -> bool {
        if c == b'"' as u16 || c == b'*' as u16 {
            let mut before = 0usize;
            let mut total = 0usize;
            for (i, &ch) in self.text.iter().enumerate() {
                if ch != c {
                    continue;
                }
                if i < self.cursor {
                    before += 1;
                }
                total += 1;
            }
            return (before & 1) == 1 && (total & 1) == 0;
        }
        let open = match c {
            0x29 => 0x28,
            0x5D => 0x5B,
            _ => return false,
        };
        let mut depth = 0usize;
        for &ch in &self.text[..self.cursor] {
            if ch == open {
                depth += 1;
            } else if ch == c && depth > 0 {
                depth -= 1;
            }
        }
        if depth == 0 {
            return false;
        }
        for &ch in &self.text[self.cursor..] {
            if ch == open {
                depth += 1;
            } else if ch == c {
                depth -= 1;
                if depth == 0 {
                    return true;
                }
            }
        }
        false
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn text_insert(&mut self, pos: usize, s: &[u16]) {
        self.text.splice(pos..pos, s.iter().copied());
        self.shift_pairs_insert(pos, s.len());
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn text_insert_one(&mut self, pos: usize, c: u16) {
        self.text.insert(pos, c);
        self.shift_pairs_insert(pos, 1);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn shift_pairs_insert(&mut self, pos: usize, count: usize) {
        for p in &mut self.pairs {
            if p.open >= pos {
                p.open += count;
            }
            if p.close >= pos {
                p.close += count;
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn text_remove(&mut self, pos: usize, count: usize) {
        self.text.drain(pos..pos + count);
        let end = pos + count;
        let mut i = self.pairs.len();
        while i > 0 {
            i -= 1;
            let p = self.pairs[i];
            if (p.open >= pos && p.open < end) || (p.close >= pos && p.close < end) {
                self.pairs.remove(i);
                continue;
            }
            if p.open >= end {
                self.pairs[i].open -= count;
            }
            if p.close >= end {
                self.pairs[i].close -= count;
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn type_plain(&mut self, s: &[u16]) {
        let selection = self.has_selection();
        let breaks_word =
            is_ws_u16(s[0]) && self.cursor > 0 && !is_ws_u16(self.text[self.cursor - 1]);
        if !selection
            && breaks_word
            && self.group == EditGroup::Expand
            && self.group_caret == self.cursor as isize
        {
            self.begin(EditGroup::Expand, false);
        } else {
            self.begin(EditGroup::Type, selection || breaks_word);
        }
        self.put(s);
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn delete_to(&mut self, to: usize) {
        if self.has_selection() {
            self.begin(EditGroup::None, false);
            self.delete_selection();
        } else {
            let a = to.min(self.cursor);
            let b = to.max(self.cursor);
            if a == b {
                return;
            }
            self.begin(EditGroup::None, false);
            self.text_remove(a, b - a);
            self.cursor = a;
        }
        self.group_caret = self.cursor as isize;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn put(&mut self, s: &[u16]) {
        self.delete_selection();
        if s.is_empty() {
            return;
        }
        let mut room = EDIT_MAX_LENGTH.saturating_sub(self.text.len());
        if room == 0 {
            return;
        }
        let slice = if s.len() > room {
            if is_high_surrogate(s[room - 1]) {
                room -= 1;
            }
            if room == 0 {
                return;
            }
            &s[..room]
        } else {
            s
        };
        self.text_insert(self.cursor, slice);
        self.cursor += slice.len();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn begin(&mut self, kind: EditGroup, fresh: bool) {
        self.drop_empty_selection();
        if fresh
            || kind == EditGroup::None
            || kind != self.group
            || self.group_caret != self.cursor as isize
        {
            let snap = self.snapshot();
            push_bounded(&mut self.undo, snap);
            self.redo.clear();
        }
        self.group = kind;
    }

    /// A selection of nothing ends where an edit starts: the caret moves with the edit and its anchor does not, so the
    /// two would select text nobody selected, or text past the end of the line.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn drop_empty_selection(&mut self) {
        if !self.has_selection() {
            self.anchor = -1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn end_group(&mut self) {
        self.group = EditGroup::None;
        self.group_caret = -1;
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            text: self.text.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
            pairs: self.pairs.clone(),
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn restore(&mut self, snap: EditSnapshot) {
        self.text = snap.text;
        self.cursor = snap.cursor;
        self.anchor = snap.anchor;
        self.pairs = snap.pairs;
        self.end_group();
    }

    /// What the player typed, for the history prefix search: the line without the closing marks auto-pairing
    /// put after the caret, which no sent line that starts the same way would have there.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn typed_prefix(&self) -> &[u16] {
        let auto_tail = self.cursor < self.text.len()
            && (self.cursor..self.text.len()).all(|i| self.pairs.iter().any(|p| p.close == i));
        if auto_tail {
            &self.text[..self.cursor]
        } else {
            &self.text
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn matches_prefix(&self, entry: &[u16]) -> bool {
        self.prefix.is_empty() || starts_with_ignore_case_u16(entry, &self.prefix)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn recall(&mut self, s: &[u16]) {
        self.set(s);
        self.undo.clear();
        self.redo.clear();
        self.end_group();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn set(&mut self, s: &[u16]) {
        self.text.clear();
        self.text.extend_from_slice(s);
        self.cursor = self.text.len();
        self.anchor = -1;
        self.pairs.clear();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn move_to(&mut self, pos: isize, extend: bool) {
        let clamped = pos.clamp(0, self.text.len() as isize) as usize;
        if extend {
            if self.anchor < 0 {
                self.anchor = self.cursor as isize;
            }
        } else {
            self.anchor = -1;
        }
        self.cursor = clamped;
        self.end_group();
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else {
            return false;
        };
        self.text_remove(a, b - a);
        self.cursor = a;
        self.anchor = -1;
        true
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn push_bounded(stack: &mut Vec<EditSnapshot>, snap: EditSnapshot) {
    stack.push(snap);
    if stack.len() > EDIT_UNDO_CAP {
        stack.remove(0);
    }
}

// ============================================================================
// Unit tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;

    fn u16s(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn from_u16(s: &[u16]) -> String {
        String::from_utf16_lossy(s)
    }

    fn type_each(e: &mut RustEditBuffer, s: &str, pairs: bool) {
        for u in u16s(s) {
            e.type_text(&[u], pairs);
        }
    }

    #[test]
    fn inbound_channel_cases() {
        assert_eq!(filed_channel(0x004, 0x0e), 0x400);
        assert_eq!(filed_channel(0x004, 0x1e), 0x400);
        assert_eq!(filed_channel(0x004, 0x02), 0x004);
        assert_eq!(filed_channel(0x004, -1), 0x004);
        assert_eq!(filed_channel(0x400, 0x14), 0x402);
        assert_eq!(filed_channel(0x080, 0x14), 0x080);
        // A tell comes through the chat handler; a voice command is flagged Tell outside it.
        assert_eq!(filed_channel(0x002, 0x04), 0x002);
        assert_eq!(filed_channel(0x002, NO_MINOR), 0x001);
        assert_eq!(filed_channel(0x002, UNKNOWN_MINOR), 0x002);
    }

    #[test]
    fn speech_notify_cases() {
        assert!(should_notify(0x1, 12, true, 5, true));
        assert!(!should_notify(0x1, 12, true, 5, false));
        assert!(should_notify(0x1, 12, false, 0, true));
        assert!(!should_notify(0x1, NO_PLAYER_ID, true, 5, true));
        assert!(!should_notify(0x2, 5, true, 5, true));
        assert!(!should_notify(0x80, 12, true, 5, true));

        let long = u16s(&"a".repeat(300));
        let cut = truncate_notify_u16(&long);
        assert_eq!(cut.len(), 200);
        assert_eq!(cut[199], 0x2026);
        assert_eq!(cut[198], b'a' as u16);
    }

    #[test]
    fn typing_signal_cases() {
        let mut l = TypingLatch::new();
        assert!(!l.unfocus());
        assert!(l.focus());
        assert!(!l.focus());
        assert!(l.unfocus());
        assert!(!l.unfocus());
        assert!(l.focus());
        l.reset();
        assert!(!l.is_focused());
        assert!(l.focus());

        assert_eq!(chat_mode_of(CH_TAG_TALK), 0);
        assert_eq!(chat_mode_of(CH_TAG_TELL), 0);
        assert_eq!(chat_mode_of(CH_TAG_WHISPER), 1);
        assert_eq!(chat_mode_of(CH_TAG_SHOUT), 2);
        assert_eq!(chat_mode_of(CH_TAG_PARTY), 3);
        assert_eq!(chat_mode_of(CH_TAG_DM), 4);
    }

    #[test]
    fn tell_router_and_echo_cases() {
        assert_eq!(route_tell(TELL_OPEN_OFF, 0, 1, -1, -1, 0).action, TELL_ROUTE_NONE);
        let d = route_tell(TELL_OPEN_NEW_TAB, 0, 2, -1, 1, 0);
        assert_eq!(d.action, TELL_ROUTE_EXISTS);
        assert_eq!(d.window_index, 1);
        let d = route_tell(TELL_OPEN_NEW_TAB, 1, 2, 0, -1, 0);
        assert_eq!(d.action, TELL_ROUTE_NEW_TAB);
        assert_eq!(d.window_index, 0);
        assert_eq!(
            route_tell(TELL_OPEN_NEW_WINDOW, 0, MAX_CHAT_WINDOWS, -1, -1, 0).action,
            TELL_ROUTE_NEW_TAB
        );

        // tell_tab_unread(incoming, active, tell_tab, matches, shown_on_active)
        assert!(tell_tab_unread(true, false, true, true, true), "hidden tell tab flashes even when shown elsewhere");
        assert!(tell_tab_unread(true, false, false, true, false), "hidden All tab flashes for an unseen tell");
        assert!(!tell_tab_unread(true, false, false, true, true), "hidden All tab stays quiet when a window shows it");
        assert!(!tell_tab_unread(true, true, true, true, false), "the showing tab never flashes");
        assert!(!tell_tab_unread(false, false, true, true, false), "the player's own echo never flashes");
        assert!(!tell_tab_unread(true, false, true, false, false), "a tab that does not show the tell never flashes");

        let mut ledger = TellEchoLedger::new();
        assert!(ledger.take_echo(&u16s("Me: hi")).is_none());
        ledger.sent(&u16s("Alice"), &u16s("hi"));
        ledger.sent(&u16s("Bob"), &u16s("yo"));
        ledger.sent(&u16s("Carol"), &u16s("sup"));
        assert_eq!(from_u16(&ledger.take_echo(&u16s("Me: yo")).unwrap()), "Bob");
        assert!(ledger.take_echo(&u16s("Me: hi")).is_none());
        assert_eq!(from_u16(&ledger.take_echo(&u16s("Me: sup")).unwrap()), "Carol");
        assert!(ledger.take_echo(&u16s("Me: sup")).is_none());
    }

    #[test]
    fn line_matches_filter_cases() {
        // Channel mismatch always rejects, regardless of pin/pid/names.
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TALK, false, 0, 17, false, false, false, false, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TALK, true, 17, 17, true, true, true, true, true));

        // Unpinned Tell tab (no pid, no pin) matches every Tell.
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 17, false, false, false, true, false));
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 99, false, false, false, false, false));

        // Unpinned pid-only filter matches only the exact pid.
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 17, 17, false, false, false, false, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 17, 99, false, true, true, true, true));

        // Pinned Tell tab with unresolved pid (has_player_id=false, has_pin=true):
        // matches incoming from pinned sender and outgoing to pinned recipient; rejects other players and unnamed lines.
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 42, true, false, false, true, true));
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 1, true, true, true, true, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 99, true, false, false, true, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, false, 0, 0, true, false, false, false, false));

        // Pinned Tell tab with resolved pid (has_player_id=true, has_pin=true):
        // - outbound echo (has_recip=true) checks recip_matches alone (never sender="Me" or stale pid);
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 42, 1, true, true, true, true, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 1, 1, true, true, false, true, true));
        // - named incoming line (has_recip=false, has_sender=true) checks sender_matches alone (ignores stale recycled pid);
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 42, 57, true, false, false, true, true));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 17, 17, true, false, false, true, false));
        // - unnamed line (has_recip=false, has_sender=false) falls back to exact pid match.
        assert!(line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 42, 42, true, false, false, false, false));
        assert!(!line_matches_filter(CH_FLAG_TELL, CH_FLAG_TELL, true, 42, 99, true, false, false, false, false));
    }

    #[test]
    fn color_run_parser_cases() {
        let mut s = u16s("pre<c");
        s.extend_from_slice(&[0x8f, 0x7f, 0xff]);
        s.extend_from_slice(&u16s(">hi</c>post"));
        let runs = parse_color_runs_u16(&s, None);
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0].rgb, COLOR_DEFAULT_RGB);
        assert_eq!(runs[1].rgb, 0x8f7fff);
        assert_eq!(from_u16(&s[runs[1].start as usize..(runs[1].start + runs[1].len) as usize]), "hi");
        assert_eq!(runs[2].rgb, COLOR_DEFAULT_RGB);
    }

    #[test]
    fn chat_anim_cases() {
        let mut anim = ChatAnimState::new();
        anim.residual = 100.0;
        assert_eq!(anim.tick(1000, 70.0), 100.0);
        let a = anim.tick(1070, 70.0);
        assert!(a < 100.0 && a > 20.0);
        assert_eq!(anim.tick(2070, 70.0), 0.0);

        let t0: i64 = 1_000_000_000_000;
        let sec: i64 = 10_000_000;
        assert_eq!(chat_fade_alpha(t0, t0, 0, true, 60.0, 6.0), 1.0);
        let mid = chat_fade_alpha(t0 + 63 * sec, t0, 0, true, 60.0, 6.0);
        assert!((mid - 0.5).abs() < 1e-4);
        assert_eq!(chat_fade_alpha(t0 + 67 * sec, t0, 0, true, 60.0, 6.0), 0.0);
    }

    #[test]
    fn chat_commands_and_markup_cases() {
        let s = u16s("/t \"Alice\" hi");
        let p = parse_chat_command_u16(&s);
        assert_eq!(p.channel, CH_TAG_TELL);
        assert_eq!(p.has_target, 1);
        assert_eq!(from_u16(&s[p.target_start as usize..(p.target_start + p.target_len) as usize]), "Alice");
        assert_eq!(from_u16(&s[p.rest_start as usize..(p.rest_start + p.rest_len) as usize]), "hi");

        assert_eq!(p.target_by_player, 0, "/t names a character");
        for (line, by_player) in [
            ("/tp \"Acct\" hi", 1),
            ("/TellPlayer \"Acct\" hi", 1),
            ("/tell \"Alice\" hi", 0),
            ("/o Alice hi", 0),
            ("/tp hi", 1),
            ("/s hi", 0),
            ("hi", 0),
        ] {
            assert_eq!(parse_chat_command_u16(&u16s(line)).target_by_player, by_player, "{line}");
        }
        // Vanilla's tell grammar, each case read off ParseChatString: (line, has target, target, message, by server).
        for (line, has_target, target, msg, by_server) in [
            ("/t Bob hi there", 1, "Bob", "hi there", 0),
            ("/t \"Jane Bond\" hi", 1, "Jane Bond", "hi", 0),
            ("/t \"Bob\"hi", 1, "Bob", "hi", 0),
            ("/t \"Bob\"  hi", 1, "Bob", " hi", 0),
            ("/t \"Bob\"", 1, "Bob", "", 0),
            ("/t \"\" hi", 1, "", "hi", 0),
            ("/t  Bob hi", 1, "", "Bob hi", 0),
            ("/t hi", 0, "", "", 0),
            ("/tp \"Bob hi", 0, "", "", 0),
            ("/t ", 0, "", "", 0),
            ("/t", 0, "", "", 0),
            ("/o Bob hi there", 1, "Bob", "hi there", 1),
            ("/o \"A B\" hey", 1, "A B", "hey", 1),
            ("/o Bob", 1, "", "Bob", 1),
            ("/o", 1, "", "/o", 1),
            ("/tell", 0, "", "", 0),
        ] {
            let s = u16s(line);
            let p = parse_chat_command_u16(&s);
            assert_eq!(p.channel, CH_TAG_TELL, "{line}");
            assert_eq!(p.has_target, has_target, "{line}");
            assert_eq!(p.target_by_server, by_server, "{line}");
            assert_eq!(from_u16(&s[p.target_start as usize..(p.target_start + p.target_len) as usize]), target, "{line}");
            assert_eq!(from_u16(&s[p.rest_start as usize..(p.rest_start + p.rest_len) as usize]), msg, "{line}");
        }
        // The rest of vanilla's words: (line, channel, message, had a space).
        for (line, channel, msg, spaced) in [
            ("/s hi", CH_TAG_SHOUT, "hi", 0),
            ("/S  hi", CH_TAG_SHOUT, " hi", 0),
            ("/s ", CH_TAG_SHOUT, "", 0),
            ("/s", CH_TAG_SHOUT, "/s", 0),
            ("/w", CH_TAG_WHISPER, "/w", 0),
            ("/p x", CH_TAG_PARTY, "x", 0),
            ("/tk x", CH_TAG_TALK, "x", 0),
            ("/talk", CH_TAG_TALK, "/talk", 0),
            ("/dm", CH_TAG_DM, "/dm", 0),
            ("/dm ", CH_TAG_DM, "", 0),
            ("/dm secret", CH_TAG_DM, "secret", 0),
            ("/d dm_god", CH_TAG_CONSOLE, "dm_god", 0),
            ("/D", CH_TAG_CONSOLE, "/D", 0),
            ("/invite Jane Bond", CH_TAG_INVITE, "Jane Bond", 1),
            ("/invite", CH_TAG_INVITE, "/invite", 0),
            ("/accept", CH_TAG_ACCEPT, "/accept", 0),
            ("/accept now", CH_TAG_ACCEPT, "now", 0),
            ("/shout hi", CH_TAG_NONE, "/shout hi", 0),
            ("/whisper hi", CH_TAG_NONE, "/whisper hi", 0),
            ("/party hi", CH_TAG_NONE, "/party hi", 0),
            ("/s\thi", CH_TAG_NONE, "/s\thi", 0),
            ("/ hi", CH_TAG_NONE, "/ hi", 0),
        ] {
            let s = u16s(line);
            let p = parse_chat_command_u16(&s);
            assert_eq!(p.channel, channel, "{line}");
            assert_eq!(p.has_target, spaced, "{line}");
            assert_eq!(from_u16(&s[p.rest_start as usize..(p.rest_start + p.rest_len) as usize]), msg, "{line}");
        }

        let m_in = u16s("/t \"Bob\" *waves*");
        let mut cls = vec![0u8; m_in.len()];
        classify_markup_u16(&m_in, &mut cls);
        assert_eq!(cls, vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1]);

        let con_in = u16s("##SetVar \"foo\" *bar* ((baz))");
        let mut con_cls = vec![9u8; con_in.len()];
        classify_markup_u16(&con_in, &mut con_cls);
        assert!(con_cls.iter().all(|&c| c == MARKUP_PLAIN));

        let single_hash = u16s("#*nods*");
        let mut sh_cls = vec![0u8; single_hash.len()];
        classify_markup_u16(&single_hash, &mut sh_cls);
        assert_eq!(sh_cls, vec![0, 1, 1, 1, 1, 1, 1]);
    }

    #[test]
    fn console_prefix_and_buffer_cases() {
        assert_eq!(
            from_u16(parse_console_command_u16(&u16s("##DebugMode 1")).unwrap()),
            "DebugMode 1"
        );
        assert_eq!(
            from_u16(parse_console_command_u16(&u16s("## DebugMode 1")).unwrap()),
            " DebugMode 1"
        );
        assert_eq!(
            from_u16(parse_console_command_u16(&u16s("##")).unwrap()),
            ""
        );
        assert_eq!(
            from_u16(parse_console_command_u16(&u16s("###foo")).unwrap()),
            "#foo"
        );
        assert!(parse_console_command_u16(&u16s("#DebugMode 1")).is_none());
        assert!(parse_console_command_u16(&u16s(" ##DebugMode 1")).is_none());
        assert!(parse_console_command_u16(&u16s("/s ##DebugMode 1")).is_none());
        assert!(parse_console_command_u16(&u16s("")).is_none());

        assert_eq!(prepare_console_cmd_bytes(b""), b"\0");
        assert_eq!(prepare_console_cmd_bytes(b"dm_god"), b"dm_god\0");
        assert_eq!(prepare_console_cmd_bytes(b"dm_god\0ignored"), b"dm_god\0");
        let huge = vec![b'x'; MAX_CONSOLE_CMD_BYTES + 250];
        let clamped = prepare_console_cmd_bytes(&huge);
        assert_eq!(clamped.len(), MAX_CONSOLE_CMD_BYTES + 1);
        assert_eq!(clamped[MAX_CONSOLE_CMD_BYTES], 0);
        assert!(clamped[..MAX_CONSOLE_CMD_BYTES].iter().all(|&b| b == b'x'));

        assert_eq!(format_console_reply_bytes(b""), b"**Console**: ");
        assert_eq!(
            format_console_reply_bytes(b"Entered Debug Mode"),
            b"**Console**: Entered Debug Mode"
        );
        assert_eq!(
            format_console_reply_bytes(b"ok\0tail"),
            b"**Console**: ok"
        );
        let huge_reply = vec![b'r'; MAX_CONSOLE_REPLY_BYTES + 100];
        let clamped_reply = format_console_reply_bytes(&huge_reply);
        assert_eq!(
            clamped_reply.len(),
            CONSOLE_REPLY_PREFIX.len() + MAX_CONSOLE_REPLY_BYTES
        );
    }

    #[test]
    fn snippets_and_completer_cases() {
        let s0 = u16s(";bow *bows deeply*");
        let s1 = u16s(";BOW shadowed");
        let slots: [&[u16]; 2] = [&s0, &s1];
        let (idx, span) = lookup_snippet_u16(&u16s(";Bow"), &slots).unwrap();
        assert_eq!(idx, 0);
        assert_eq!(
            from_u16(&s0[span.exp_start as usize..(span.exp_start + span.exp_len) as usize]),
            "*bows deeply*"
        );

        let c0 = u16s("Aelar Galanodel");
        let c1 = u16s("Aeris");
        let c2 = u16s("<c\u{00fe}  >Borin</c>");
        let c3 = u16s("aeris");
        let c4 = u16s("Guard Captain");
        let cands: [&[u16]; 5] = [&c0, &c1, &c2, &c3, &c4];
        let matches = match_candidates_u16(&u16s("Ae"), &cands);
        assert_eq!(matches.len(), 2);
        assert_eq!(from_u16(&matches[0]), "Aelar Galanodel");
        assert_eq!(from_u16(&matches[1]), "Aeris");

        let tok = find_completion_token_u16(&u16s("/t \"Bor\""), 7);
        assert_eq!((tok.found, tok.is_tell_quote, tok.start, tok.end), (1, 1, 4, 8));
    }

    #[test]
    fn text_wrapper_cases() {
        let text = "hello world foo";
        let cps: Vec<u32> = text.chars().map(|c| c as u32).collect();
        let adv = vec![10.0f32; cps.len()];
        let spans = wrap_runes(&cps, &adv, 60.0);
        assert_eq!(
            spans,
            vec![
                LineSpan { start: 0, end: 5 },
                LineSpan { start: 6, end: 11 },
                LineSpan { start: 12, end: 15 },
            ]
        );
    }

    #[test]
    fn history_recall_keeps_quotes_as_typed() {
        let sent = [u16s("\"hello there\""), u16s("*waves*")];
        let lines: Vec<&[u16]> = sent.iter().map(|l| l.as_slice()).collect();

        // A recalled quoted line is the sent line, and sending it again records nothing new.
        let mut e = RustEditBuffer::new();
        e.load_history(&lines);
        e.history_prev(true);
        e.history_prev(true);
        assert_eq!(from_u16(e.text()), "\"hello there\"");
        assert_eq!(from_u16(&e.submit()), "\"hello there\"");

        // The auto-closed quote after the caret is not part of what the prefix search looks for.
        let mut e = RustEditBuffer::new();
        e.load_history(&lines);
        type_each(&mut e, "\"he", true);
        assert_eq!((from_u16(e.text()).as_str(), e.cursor()), ("\"he\"", 3));
        e.history_prev(true);
        assert_eq!(from_u16(e.text()), "\"hello there\"");

        // Down past the newest entry puts the draft back with its caret inside the quotes, so the line
        // goes on where it stopped and the closing quote is stepped over, not typed a second time.
        e.history_next();
        assert_eq!((from_u16(e.text()).as_str(), e.cursor()), ("\"he\"", 3));
        type_each(&mut e, "y\"", true);
        assert_eq!((from_u16(e.text()).as_str(), e.cursor()), ("\"hey\"", 5));

        // A closing mark the player typed themselves still counts as typed text.
        let mut e = RustEditBuffer::new();
        e.load_history(&lines);
        type_each(&mut e, "\"he\"", false);
        e.set_caret(3, false);
        e.history_prev(true);
        assert_eq!(from_u16(e.text()), "\"he\"");
    }

    /// A click whose mouse moves while the button is down selects nothing, and so does Shift+End at the end of the line.
    /// Every edit after it is the edit without it; Backspace twice at the end of the line used to panic.
    #[test]
    fn a_selection_of_nothing_changes_no_edit() {
        type Edit = fn(&mut RustEditBuffer);
        let edits: [(&str, Edit); 9] = [
            ("Backspace", |e| e.backspace()),
            ("Delete", |e| e.delete()),
            ("Ctrl+Backspace", |e| e.delete_word_left()),
            ("Ctrl+Delete", |e| e.delete_word_right()),
            ("a letter", |e| type_each(e, "a", true)),
            ("a closing mark", |e| type_each(e, ")", true)),
            ("a paste", |e| e.insert(&u16s("xy"))),
            ("a shortcut", |e| {
                if let Some((a, _)) = e.expand_candidate_range() {
                    e.commit_expand(a, &u16s("hi"));
                }
            }),
            ("undo", |e| {
                e.undo();
            }),
        ];
        let line = |caret: i32| {
            let mut e = RustEditBuffer::new();
            type_each(&mut e, "one (two", true);
            e.set_caret(caret, false);
            e
        };
        let state = |e: &RustEditBuffer| (from_u16(e.text()), e.cursor(), e.selection());
        for caret in 0..=line(0).length() as i32 {
            for (first, one) in &edits {
                for (second, two) in &edits {
                    let (mut plain, mut clicked) = (line(caret), line(caret));
                    clicked.set_caret(caret, true);
                    for edit in [one, two, two] {
                        edit(&mut plain);
                        edit(&mut clicked);
                        assert_eq!(state(&clicked), state(&plain), "{first}, then {second}, caret at {caret}");
                    }
                }
            }
        }
    }

    #[test]
    fn edit_buffer_core_cases() {
        let mut e = RustEditBuffer::new();
        e.type_text(&u16s("("), true);
        e.type_text(&u16s("\""), true);
        type_each(&mut e, "type someting", true);
        for _ in 0..4 {
            e.backspace();
        }
        type_each(&mut e, "thing in quotes", true);
        e.type_text(&u16s("\""), true);
        type_each(&mut e, " then outside of quotes.", true);
        e.type_text(&u16s(")"), true);
        assert_eq!(
            from_u16(e.text()),
            "(\"type something in quotes\" then outside of quotes.)"
        );
        assert_eq!(e.cursor(), e.length());

        e.clear();
        type_each(&mut e, ";bow", true);
        let (a, b) = e.expand_candidate_range().unwrap();
        assert_eq!(from_u16(&e.text()[a..b]), ";bow");
        assert!(e.commit_expand(a, &u16s("*bows*")));
        e.type_text(&u16s(" "), true);
        assert_eq!(from_u16(e.text()), "*bows* ");
        assert!(e.undo());
        assert_eq!(from_u16(e.text()), ";bow");
        assert_eq!(e.cursor(), 4);
    }
}
