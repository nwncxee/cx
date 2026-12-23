using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpKeyCaptureState
{
    public byte Phase, AllowChords, KeysOnly, _pad;
    public int HeldModMask, LastHeldModKey;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpKeyCaptureStep
{
    public RustKpKeyCaptureState Next;
    public byte Outcome, WasWarned, _pad0, _pad1;
    public int EffMods;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpEditCursorState
{
    public uint Len, Caret, Anchor, MaxLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpEditInsertPlan
{
    public RustKpEditCursorState Next;
    public uint SpliceStart, SpliceDelLen, InsertLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpAnimStepOut
{
    public float Dt, ContentAlpha, ContentSlideY, CatBarY, SubBarY, AlloyToggleT;
    public byte ContentDone, SmoothActive, _pad0, _pad1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpWindowMeasureOut
{
    public float W, H;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpFacePxOut
{
    public float BodyPx, SmallPx;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKpClipRect
{
    public int X, Y, W, H;
}

internal static class KpEditAct
{
    public const byte None = 0;
    public const byte KeyWait = 1;
    public const byte FocusSearch = 2;
    public const byte KeySearch = 3;
    public const byte CancelEditOrDrop = 4;
    public const byte ClearSearch = 5;
    public const byte ClosePanel = 6;
    public const byte Commit = 7;
    public const byte DropBackspace = 8;
    public const byte SelectAll = 9;
    public const byte Copy = 10;
    public const byte Cut = 11;
    public const byte Paste = 12;
    public const byte Backspace = 13;
    public const byte Delete = 14;
    public const byte Left = 15;
    public const byte Right = 16;
    public const byte Home = 17;
    public const byte End = 18;
    public const byte FKeyInsert = 19;
}

internal static class KpKeyPhase
{
    public const byte Idle = 0;
    public const byte Listening = 1;
    public const byte Warning = 2;
}

internal static class KpKeyOut
{
    public const byte Ignored = 0;
    public const byte Cancelled = 1;
    public const byte ConfirmPending = 2;
    public const byte Unbind = 3;
    public const byte HoldMod = 4;
    public const byte BindChord = 5;
    public const byte BindBare = 6;
}

internal static class KpChooseAct
{
    public const byte None = 0;
    public const byte Commit = 1;
    public const byte Warn = 2;
}

public static unsafe partial class RustHost
{
    // ---- Domain 1: Category / Alloy / Submenu routing ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_alloy_ui_state(byte hasKnob, byte liveOn, byte bootOn, byte rtActive, byte rtIncapable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_alloy_ui_state_live(byte hasRt, byte rtActive, byte rtIncapable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_alloy_disabled_for_rows(byte hasKnob, byte liveOn, byte uiState);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_alloy_banner_clickable(byte uiState);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_alloy_row_badge(byte alloyDep, byte inAlloyCat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_has_alloy_divider(byte hasSource, int alloyCatIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_clamp_sub_index(int sub, int subLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_resolve_show_sub(int primaryIdx, int fallbackIdx, int subLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_route_category_click(int clicked, int current, int catLen, byte hasCallback);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_cat_content_y(int i, float em, float navH, byte hasDivider, int alloyIdx, float dividerH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_cat_hit(float cy, float em, float navH, int catLen, byte hasDivider, int alloyIdx, float dividerH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_nav_hit(float cy, float em, float navH, int count);

    // ---- Domain 2: Search matching & scoring ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_query_matches_fields(byte* query, int queryLen, byte* fieldsBlob, int fieldsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_fuzzy_score(byte* needle, int needleLen, byte* haystack, int haystackLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_first_matching_index(int* counts, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_search_clear_should_restore(byte interacted, int matchCount, int savedCat, int catLen);

    // ---- Domain 3: ShowIf / restart / greying / off-default dot / confirm windows ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_show_if_allows(byte hasShowIf, byte predOk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_knob_shown_in_panel(byte tier, byte hasShowIf, byte predOk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_group_shown(byte ownSurface, byte hasStatus, byte hasUserOrAdv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_row_has_restart_badge(byte effect, byte kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_knob_needs_restart(byte effect, byte bootMoved, byte tier);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_knob_is_resettable(byte kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_row_is_greyed(
        byte kind, byte rowKind, byte hasKnob, byte isMaster, byte disabled, byte enforced,
        byte alloyDep, byte alloyDisabled, byte buttonEnabled, byte slotOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_can_reset_dot(byte rowKind, byte hasKnob, byte isDefault, byte greyed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_is_window_active(byte armed, long nowTicks, long armedAtTicks, long windowTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_show_sig_byte(byte hasShowIf, byte predOk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_build_show_sig(byte* flags, int flagsLen, byte* outBuf, int outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_strips_stale(byte* liveFlags, byte* wasOffFlags, int len);

    // ---- Domain 4: Slider / RGBA / Inline edit state machine ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_unpack_rgba_channel(uint rgba, int channel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_kp_pack_rgba_channel(uint rgba, int channel, int value);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_slider_norm_f32(float val, float min, float max, byte tapered);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_slider_norm_i32(int val, int min, int max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_slider_x_to_norm(float mx, float x0, float x1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_slider_snap_f32(float norm, float min, float max, float step, byte tapered);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_slider_snap_i32(float norm, int min, int max, int step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_lerp_f32(float a, float b, float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_begin(uint seedLen, uint maxLen, RustKpEditCursorState* outState);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_clear(RustKpEditCursorState* outState);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_delete_selection(RustKpEditCursorState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_select_all(RustKpEditCursorState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_move_home(RustKpEditCursorState* state, byte shift);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_move_end(RustKpEditCursorState* state, byte shift);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_move_left(RustKpEditCursorState* state, byte shift, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_move_right(RustKpEditCursorState* state, byte shift, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_insert_plan(RustKpEditCursorState* state, uint cleanLen, RustKpEditInsertPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_edit_key_dispatch(
        byte panelOpen, byte hasKeyWait, byte hasSearchBox, byte searchFocused,
        byte hasEditRow, byte dropOpen, byte dropSearching, byte searchActive,
        byte isKeyBindRow, uint sdlKey, int sdlMods);

    // ---- Domain 5: KeyRow capture state machine ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_begin(byte allowChords, byte keysOnly, RustKpKeyCaptureState* outState);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_stop(RustKpKeyCaptureState* state, RustKpKeyCaptureStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_on_key(RustKpKeyCaptureState* state, uint sdlKey, int sdlMods, RustKpKeyCaptureStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_on_mouse_button(RustKpKeyCaptureState* state, int code, int sdlMods, RustKpKeyCaptureStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_key_capture_poll_held_mod(RustKpKeyCaptureState* state, int liveSdlMods);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_on_choose(RustKpKeyCaptureState* state, byte hasClash);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_confirm(RustKpKeyCaptureState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_key_capture_dismiss_click(RustKpKeyCaptureState* state);

    // ---- Domain 6: Accordion / Animation / Layout / Host service ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_accordion_toggle(byte wasOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_kp_keep_adding_scroll_units(int rowTop, int rowH, int curOffset, int viewH, int contentH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_row_height(int labelLines, int helpLines, byte adv, byte master, float em, float bodyLh, float smallLh);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_label_width(float listInnerW, byte ctlKind, float ctlW, float controlColW, float gap, float extraW, byte master, byte inAccordion, float em);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_window_fit_face_px(float vpW, float vpH, float scale, float wFrac, float hFrac, float catFrac, float subFrac, float minPx, float maxPx, RustKpFacePxOut* outPx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_window_measure(float vpW, float vpH, float em, float wFrac, float hFrac, float catFrac, float subFrac, RustKpWindowMeasureOut* outSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_panel_shown_h(byte collapsed, float headerH, float fullH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_panel_contains(byte open, float mx, float my, float x, float y, float w, float shownH, byte dropContains);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_rect_contains(float mx, float my, float x0, float x1, float y0, float y1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_anim_toggle_step(byte seeded, float current, byte on, float dt, float rate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_peek_starts(byte open, byte shown, byte collapsed, byte typing, byte peeking, int boundKey, uint sdlKey, byte modsMatch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_peek_holds(byte peeking, byte open, byte shown, byte collapsed, int sdlKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_peek_eats(byte peeking, byte open, int boundKey, uint sdlKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_see_through_step(float current, byte on, float dt, float sec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_anim_step(
        long nowTicks, long lastTick, long freq, byte smoothScrollEnabled, long contentStart,
        float fadeSec, float em, float navRate, byte hasCat, float targetCat, float curCatY,
        byte hasSub, float targetSub, float curSubY, byte hasAlloyDock, byte alloyOn,
        float curAlloyT, float toggleRate, RustKpAnimStepOut* outAnim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_native_column_scale(float em);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_row_art_clip_rect(float x, float y, float w, float h, RustKpClipRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_service_visible(byte inGame, byte atMainMenu, byte optionsOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_service_step_surface(byte inModule, byte atMainMenu);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_kp_service_record_faces(float bodyPx, float smallPx, int atlasEpoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_service_needs_refit(int vpW, int vpH, float panelVpW, float panelVpH, float wantBody, float wantSmall, byte* outFace, byte* outVp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_kp_service_epoch_stale(int atlasEpoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_kp_service_set_epoch(int atlasEpoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_settings_scale_live(float fallback);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_kp_settings_opacity_live(float fallback);

    // -----------------------------------------------------------------------
    // Safe managed wrappers (zero-alloc on all hot draw/input paths)
    // -----------------------------------------------------------------------

    internal static byte KpAlloyUiState(bool hasKnob, bool liveOn, bool bootOn, bool rtActive, bool rtIncapable)
        => cxrs_kp_alloy_ui_state(
            hasKnob ? (byte)1 : (byte)0,
            liveOn ? (byte)1 : (byte)0,
            bootOn ? (byte)1 : (byte)0,
            rtActive ? (byte)1 : (byte)0,
            rtIncapable ? (byte)1 : (byte)0);

    internal static byte KpAlloyUiStateLive(bool hasRt, bool rtActive, bool rtIncapable)
        => cxrs_kp_alloy_ui_state_live(
            hasRt ? (byte)1 : (byte)0,
            rtActive ? (byte)1 : (byte)0,
            rtIncapable ? (byte)1 : (byte)0);

    internal static bool KpAlloyDisabledForRows(bool hasKnob, bool liveOn, byte uiState)
        => cxrs_kp_alloy_disabled_for_rows(hasKnob ? (byte)1 : (byte)0, liveOn ? (byte)1 : (byte)0, uiState) != 0;

    internal static bool KpAlloyBannerClickable(byte uiState)
        => cxrs_kp_alloy_banner_clickable(uiState) != 0;

    internal static byte KpAlloyRowBadge(byte alloyDep, bool inAlloyCat)
        => cxrs_kp_alloy_row_badge(alloyDep, inAlloyCat ? (byte)1 : (byte)0);

    internal static bool KpHasAlloyDivider(bool hasSource, int alloyCatIdx)
        => cxrs_kp_has_alloy_divider(hasSource ? (byte)1 : (byte)0, alloyCatIdx) != 0;

    internal static int KpClampSubIndex(int sub, int subLen) => cxrs_kp_clamp_sub_index(sub, subLen);

    internal static int KpResolveShowSub(int primaryIdx, int fallbackIdx, int subLen)
        => cxrs_kp_resolve_show_sub(primaryIdx, fallbackIdx, subLen);

    internal static int KpRouteCategoryClick(int clicked, int current, int catLen, bool hasCallback)
        => cxrs_kp_route_category_click(clicked, current, catLen, hasCallback ? (byte)1 : (byte)0);

    internal static float KpCatContentY(int i, float em, float navH, bool hasDivider, int alloyIdx, float dividerH)
        => cxrs_kp_cat_content_y(i, em, navH, hasDivider ? (byte)1 : (byte)0, alloyIdx, dividerH);

    internal static int KpCatHit(float cy, float em, float navH, int catLen, bool hasDivider, int alloyIdx, float dividerH)
        => cxrs_kp_cat_hit(cy, em, navH, catLen, hasDivider ? (byte)1 : (byte)0, alloyIdx, dividerH);

    internal static int KpNavHit(float cy, float em, float navH, int count)
        => cxrs_kp_nav_hit(cy, em, navH, count);

    internal static bool KpQueryMatchesFields(string query, string fieldsBlob)
    {
        if (string.IsNullOrEmpty(query)) return true;
        if (string.IsNullOrEmpty(fieldsBlob)) return false;
        int qMax = Encoding.UTF8.GetMaxByteCount(query.Length);
        int fMax = Encoding.UTF8.GetMaxByteCount(fieldsBlob.Length);
        byte[]? qHeap = qMax > 256 ? new byte[qMax] : null;
        byte[]? fHeap = fMax > 1024 ? new byte[fMax] : null;
        Span<byte> qBuf = qHeap != null ? qHeap : stackalloc byte[qMax];
        Span<byte> fBuf = fHeap != null ? fHeap : stackalloc byte[fMax];
        int qLen = Encoding.UTF8.GetBytes(query, qBuf);
        int fLen = Encoding.UTF8.GetBytes(fieldsBlob, fBuf);
        fixed (byte* qp = qBuf)
        fixed (byte* fp = fBuf)
            return cxrs_kp_query_matches_fields(qp, qLen, fp, fLen) != 0;
    }

    internal static int KpFuzzyScore(string needle, string haystack)
    {
        if (string.IsNullOrEmpty(needle) || string.IsNullOrEmpty(haystack)) return 0;
        byte[] nBytes = Encoding.UTF8.GetBytes(needle);
        byte[] hBytes = Encoding.UTF8.GetBytes(haystack);
        fixed (byte* np = nBytes)
        fixed (byte* hp = hBytes)
            return cxrs_kp_fuzzy_score(np, nBytes.Length, hp, hBytes.Length);
    }

    internal static int KpFirstMatchingIndex(ReadOnlySpan<int> counts)
    {
        if (counts.IsEmpty) return -1;
        fixed (int* p = counts)
            return cxrs_kp_first_matching_index(p, counts.Length);
    }

    internal static bool KpSearchClearShouldRestore(bool interacted, int matchCount, int savedCat, int catLen)
        => cxrs_kp_search_clear_should_restore(interacted ? (byte)1 : (byte)0, matchCount, savedCat, catLen) != 0;

    internal static bool KpShowIfAllows(bool hasShowIf, bool predOk)
        => cxrs_kp_show_if_allows(hasShowIf ? (byte)1 : (byte)0, predOk ? (byte)1 : (byte)0) != 0;

    internal static bool KpKnobShownInPanel(byte tier, bool hasShowIf, bool predOk)
        => cxrs_kp_knob_shown_in_panel(tier, hasShowIf ? (byte)1 : (byte)0, predOk ? (byte)1 : (byte)0) != 0;

    internal static bool KpGroupShown(bool ownSurface, bool hasStatus, bool hasUserOrAdv)
        => cxrs_kp_group_shown(ownSurface ? (byte)1 : (byte)0, hasStatus ? (byte)1 : (byte)0, hasUserOrAdv ? (byte)1 : (byte)0) != 0;

    internal static bool KpRowHasRestartBadge(byte effect, byte kind)
        => cxrs_kp_row_has_restart_badge(effect, kind) != 0;

    internal static bool KpKnobNeedsRestart(byte effect, bool bootMoved, byte tier)
        => cxrs_kp_knob_needs_restart(effect, bootMoved ? (byte)1 : (byte)0, tier) != 0;

    internal static bool KpKnobIsResettable(byte kind)
        => cxrs_kp_knob_is_resettable(kind) != 0;

    internal static bool KpRowIsGreyed(
        byte kind, byte rowKind, bool hasKnob, bool isMaster, bool disabled, bool enforced,
        byte alloyDep, bool alloyDisabled, bool buttonEnabled, bool slotOff)
        => cxrs_kp_row_is_greyed(
            kind, rowKind,
            hasKnob ? (byte)1 : (byte)0,
            isMaster ? (byte)1 : (byte)0,
            disabled ? (byte)1 : (byte)0,
            enforced ? (byte)1 : (byte)0,
            alloyDep,
            alloyDisabled ? (byte)1 : (byte)0,
            buttonEnabled ? (byte)1 : (byte)0,
            slotOff ? (byte)1 : (byte)0) != 0;

    internal static bool KpCanResetDot(byte rowKind, bool hasKnob, bool isDefault, bool greyed)
        => cxrs_kp_can_reset_dot(rowKind, hasKnob ? (byte)1 : (byte)0, isDefault ? (byte)1 : (byte)0, greyed ? (byte)1 : (byte)0) != 0;

    internal static bool KpIsWindowActive(bool armed, long nowTicks, long armedAtTicks, long windowTicks)
        => cxrs_kp_is_window_active(armed ? (byte)1 : (byte)0, nowTicks, armedAtTicks, windowTicks) != 0;

    internal static byte KpShowSigByte(bool hasShowIf, bool predOk)
        => cxrs_kp_show_sig_byte(hasShowIf ? (byte)1 : (byte)0, predOk ? (byte)1 : (byte)0);

    internal static int KpBuildShowSig(ReadOnlySpan<byte> flags, Span<byte> outBuf)
    {
        if (flags.IsEmpty || outBuf.IsEmpty) return 0;
        fixed (byte* fp = flags)
        fixed (byte* op = outBuf)
            return cxrs_kp_build_show_sig(fp, flags.Length, op, outBuf.Length);
    }

    internal static bool KpStripsStale(ReadOnlySpan<byte> liveFlags, ReadOnlySpan<byte> wasOffFlags)
    {
        int n = Math.Min(liveFlags.Length, wasOffFlags.Length);
        if (n <= 0) return false;
        fixed (byte* lp = liveFlags)
        fixed (byte* wp = wasOffFlags)
            return cxrs_kp_strips_stale(lp, wp, n) != 0;
    }

    internal static byte KpUnpackRgbaChannel(uint rgba, int channel)
        => cxrs_kp_unpack_rgba_channel(rgba, channel);

    internal static uint KpPackRgbaChannel(uint rgba, int channel, int value)
        => cxrs_kp_pack_rgba_channel(rgba, channel, value);

    internal static float KpSliderNormF32(float val, float min, float max, bool tapered)
        => cxrs_kp_slider_norm_f32(val, min, max, tapered ? (byte)1 : (byte)0);

    internal static float KpSliderNormI32(int val, int min, int max)
        => cxrs_kp_slider_norm_i32(val, min, max);

    internal static float KpSliderXToNorm(float mx, float x0, float x1)
        => cxrs_kp_slider_x_to_norm(mx, x0, x1);

    internal static float KpSliderSnapF32(float norm, float min, float max, float step, bool tapered)
        => cxrs_kp_slider_snap_f32(norm, min, max, step, tapered ? (byte)1 : (byte)0);

    internal static int KpSliderSnapI32(float norm, int min, int max, int step)
        => cxrs_kp_slider_snap_i32(norm, min, max, step);

    internal static float KpLerpF32(float a, float b, float t)
        => cxrs_kp_lerp_f32(a, b, t);

    internal static RustKpEditCursorState KpEditBegin(uint seedLen, uint maxLen)
    {
        RustKpEditCursorState s = default;
        cxrs_kp_edit_begin(seedLen, maxLen, &s);
        return s;
    }

    internal static RustKpEditCursorState KpEditClear()
    {
        RustKpEditCursorState s = default;
        cxrs_kp_edit_clear(&s);
        return s;
    }

    internal static bool KpEditDeleteSelection(ref RustKpEditCursorState state)
    {
        RustKpEditCursorState s = state;
        bool del = cxrs_kp_edit_delete_selection(&s) != 0;
        state = s;
        return del;
    }

    internal static void KpEditSelectAll(ref RustKpEditCursorState state)
    {
        RustKpEditCursorState s = state;
        cxrs_kp_edit_select_all(&s);
        state = s;
    }

    internal static void KpEditMoveHome(ref RustKpEditCursorState state, bool shift)
    {
        RustKpEditCursorState s = state;
        cxrs_kp_edit_move_home(&s, shift ? (byte)1 : (byte)0);
        state = s;
    }

    internal static void KpEditMoveEnd(ref RustKpEditCursorState state, bool shift)
    {
        RustKpEditCursorState s = state;
        cxrs_kp_edit_move_end(&s, shift ? (byte)1 : (byte)0);
        state = s;
    }

    internal static void KpEditMoveLeft(ref RustKpEditCursorState state, bool shift, uint target)
    {
        RustKpEditCursorState s = state;
        cxrs_kp_edit_move_left(&s, shift ? (byte)1 : (byte)0, target);
        state = s;
    }

    internal static void KpEditMoveRight(ref RustKpEditCursorState state, bool shift, uint target)
    {
        RustKpEditCursorState s = state;
        cxrs_kp_edit_move_right(&s, shift ? (byte)1 : (byte)0, target);
        state = s;
    }

    internal static RustKpEditInsertPlan KpEditInsertPlan(in RustKpEditCursorState state, uint cleanLen)
    {
        RustKpEditCursorState s = state;
        RustKpEditInsertPlan p = default;
        cxrs_kp_edit_insert_plan(&s, cleanLen, &p);
        return p;
    }

    internal static byte KpEditKeyDispatch(
        bool panelOpen, bool hasKeyWait, bool hasSearchBox, bool searchFocused,
        bool hasEditRow, bool dropOpen, bool dropSearching, bool searchActive,
        bool isKeyBindRow, uint sdlKey, int sdlMods)
        => cxrs_kp_edit_key_dispatch(
            panelOpen ? (byte)1 : (byte)0,
            hasKeyWait ? (byte)1 : (byte)0,
            hasSearchBox ? (byte)1 : (byte)0,
            searchFocused ? (byte)1 : (byte)0,
            hasEditRow ? (byte)1 : (byte)0,
            dropOpen ? (byte)1 : (byte)0,
            dropSearching ? (byte)1 : (byte)0,
            searchActive ? (byte)1 : (byte)0,
            isKeyBindRow ? (byte)1 : (byte)0,
            sdlKey,
            sdlMods);

    internal static RustKpKeyCaptureState KpKeyCaptureBegin(bool allowChords, bool keysOnly)
    {
        RustKpKeyCaptureState s = default;
        cxrs_kp_key_capture_begin(allowChords ? (byte)1 : (byte)0, keysOnly ? (byte)1 : (byte)0, &s);
        return s;
    }

    internal static RustKpKeyCaptureStep KpKeyCaptureStop(in RustKpKeyCaptureState state)
    {
        RustKpKeyCaptureState s = state;
        RustKpKeyCaptureStep r = default;
        cxrs_kp_key_capture_stop(&s, &r);
        return r;
    }

    internal static RustKpKeyCaptureStep KpKeyCaptureOnKey(in RustKpKeyCaptureState state, uint sdlKey, int sdlMods)
    {
        RustKpKeyCaptureState s = state;
        RustKpKeyCaptureStep r = default;
        cxrs_kp_key_capture_on_key(&s, sdlKey, sdlMods, &r);
        return r;
    }

    internal static RustKpKeyCaptureStep KpKeyCaptureOnMouseButton(in RustKpKeyCaptureState state, int code, int sdlMods)
    {
        RustKpKeyCaptureState s = state;
        RustKpKeyCaptureStep r = default;
        cxrs_kp_key_capture_on_mouse_button(&s, code, sdlMods, &r);
        return r;
    }

    internal static int KpKeyCapturePollHeldMod(ref RustKpKeyCaptureState state, int liveSdlMods)
    {
        RustKpKeyCaptureState s = state;
        int bare = cxrs_kp_key_capture_poll_held_mod(&s, liveSdlMods);
        state = s;
        return bare;
    }

    internal static byte KpKeyCaptureOnChoose(ref RustKpKeyCaptureState state, bool hasClash)
    {
        RustKpKeyCaptureState s = state;
        byte act = cxrs_kp_key_capture_on_choose(&s, hasClash ? (byte)1 : (byte)0);
        state = s;
        return act;
    }

    internal static bool KpKeyCaptureConfirm(ref RustKpKeyCaptureState state)
    {
        RustKpKeyCaptureState s = state;
        bool commit = cxrs_kp_key_capture_confirm(&s) != 0;
        state = s;
        return commit;
    }

    internal static bool KpKeyCaptureDismissClick(ref RustKpKeyCaptureState state)
    {
        RustKpKeyCaptureState s = state;
        bool warned = cxrs_kp_key_capture_dismiss_click(&s) != 0;
        state = s;
        return warned;
    }

    internal static bool KpAccordionToggle(bool wasOpen)
        => cxrs_kp_accordion_toggle(wasOpen ? (byte)1 : (byte)0) != 0;

    internal static int KpKeepAddingScrollUnits(int rowTop, int rowH, int curOffset, int viewH, int contentH)
        => cxrs_kp_keep_adding_scroll_units(rowTop, rowH, curOffset, viewH, contentH);

    internal static float KpRowHeight(int labelLines, int helpLines, bool adv, bool master, float em, float bodyLh, float smallLh)
        => cxrs_kp_row_height(labelLines, helpLines, adv ? (byte)1 : (byte)0, master ? (byte)1 : (byte)0, em, bodyLh, smallLh);

    internal static float KpLabelWidth(float listInnerW, byte ctlKind, float ctlW, float controlColW, float gap, float extraW, bool master, bool inAccordion, float em)
        => cxrs_kp_label_width(listInnerW, ctlKind, ctlW, controlColW, gap, extraW, master ? (byte)1 : (byte)0, inAccordion ? (byte)1 : (byte)0, em);

    internal static void KpWindowFitFacePx(float vpW, float vpH, float scale, float wFrac, float hFrac, float catFrac, float subFrac, float minPx, float maxPx, out float bodyPx, out float smallPx)
    {
        RustKpFacePxOut r = default;
        cxrs_kp_window_fit_face_px(vpW, vpH, scale, wFrac, hFrac, catFrac, subFrac, minPx, maxPx, &r);
        bodyPx = r.BodyPx;
        smallPx = r.SmallPx;
    }

    internal static void KpWindowMeasure(float vpW, float vpH, float em, float wFrac, float hFrac, float catFrac, float subFrac, out float w, out float h)
    {
        RustKpWindowMeasureOut r = default;
        cxrs_kp_window_measure(vpW, vpH, em, wFrac, hFrac, catFrac, subFrac, &r);
        w = r.W;
        h = r.H;
    }

    internal static float KpPanelShownH(bool collapsed, float headerH, float fullH)
        => cxrs_kp_panel_shown_h(collapsed ? (byte)1 : (byte)0, headerH, fullH);

    internal static bool KpPanelContains(bool open, float mx, float my, float x, float y, float w, float shownH, bool dropContains)
        => cxrs_kp_panel_contains(open ? (byte)1 : (byte)0, mx, my, x, y, w, shownH, dropContains ? (byte)1 : (byte)0) != 0;

    internal static bool KpRectContains(float mx, float my, float x0, float x1, float y0, float y1)
        => cxrs_kp_rect_contains(mx, my, x0, x1, y0, y1) != 0;

    internal static float KpAnimToggleStep(bool seeded, float current, bool on, float dt, float rate)
        => cxrs_kp_anim_toggle_step(seeded ? (byte)1 : (byte)0, current, on ? (byte)1 : (byte)0, dt, rate);

    /// <summary>Whether key <paramref name="sdlKey"/> starts the settings panel's hold-to-peek
    /// (<c>cx_core::ui::knob_panel::peek_starts</c>).</summary>
    internal static bool KpPeekStarts(bool open, bool shown, bool collapsed, bool typing, bool peeking, int boundKey, uint sdlKey, bool modsMatch)
        => cxrs_kp_peek_starts(KpByte(open), KpByte(shown), KpByte(collapsed), KpByte(typing), KpByte(peeking), boundKey, sdlKey, KpByte(modsMatch)) != 0;

    /// <summary>Whether a running peek still holds: the bound key reads down in SDL's live keyboard state with the game
    /// focused, and the panel is still open, shown and unfolded. Hot, allocation-free.</summary>
    internal static bool KpPeekHolds(bool peeking, bool open, bool shown, bool collapsed, int sdlKey)
        => cxrs_kp_peek_holds(KpByte(peeking), KpByte(open), KpByte(shown), KpByte(collapsed), sdlKey) != 0;

    /// <summary>Whether a running peek eats key <paramref name="sdlKey"/>: only the bound key's own repeats
    /// (<c>cx_core::ui::knob_panel::peek_eats</c>).</summary>
    internal static bool KpPeekEats(bool peeking, bool open, int boundKey, uint sdlKey)
        => cxrs_kp_peek_eats(KpByte(peeking), KpByte(open), boundKey, sdlKey) != 0;

    /// <summary>The settings panel's see-through amount after one frame (<c>cx_core::ui::knob_panel::see_through_step</c>).</summary>
    internal static float KpSeeThroughStep(float current, bool on, float dt, float sec)
        => cxrs_kp_see_through_step(current, KpByte(on), dt, sec);

    private static byte KpByte(bool v) => v ? (byte)1 : (byte)0;

    internal static RustKpAnimStepOut KpAnimStep(
        long nowTicks, long lastTick, long freq, bool smoothScrollEnabled, long contentStart,
        float fadeSec, float em, float navRate, bool hasCat, float targetCat, float curCatY,
        bool hasSub, float targetSub, float curSubY, bool hasAlloyDock, bool alloyOn,
        float curAlloyT, float toggleRate)
    {
        RustKpAnimStepOut r = default;
        cxrs_kp_anim_step(
            nowTicks, lastTick, freq, smoothScrollEnabled ? (byte)1 : (byte)0, contentStart,
            fadeSec, em, navRate, hasCat ? (byte)1 : (byte)0, targetCat, curCatY,
            hasSub ? (byte)1 : (byte)0, targetSub, curSubY, hasAlloyDock ? (byte)1 : (byte)0,
            alloyOn ? (byte)1 : (byte)0, curAlloyT, toggleRate, &r);
        return r;
    }

    internal static float KpNativeColumnScale(float em) => cxrs_kp_native_column_scale(em);

    internal static RustKpClipRect KpRowArtClipRect(float x, float y, float w, float h)
    {
        RustKpClipRect r = default;
        cxrs_kp_row_art_clip_rect(x, y, w, h, &r);
        return r;
    }

    internal static bool KpServiceVisible(bool inGame, bool atMainMenu, bool optionsOpen)
        => cxrs_kp_service_visible(inGame ? (byte)1 : (byte)0, atMainMenu ? (byte)1 : (byte)0, optionsOpen ? (byte)1 : (byte)0) != 0;

    internal static bool KpServiceStepSurface(bool inModule, bool atMainMenu)
        => cxrs_kp_service_step_surface(inModule ? (byte)1 : (byte)0, atMainMenu ? (byte)1 : (byte)0) != 0;

    internal static void KpServiceRecordFaces(float bodyPx, float smallPx, int atlasEpoch)
        => cxrs_kp_service_record_faces(bodyPx, smallPx, atlasEpoch);

    internal static bool KpServiceNeedsRefit(int vpW, int vpH, float panelVpW, float panelVpH, float wantBody, float wantSmall, out bool faceChanged, out bool vpChanged)
    {
        byte f = 0, v = 0;
        bool any = cxrs_kp_service_needs_refit(vpW, vpH, panelVpW, panelVpH, wantBody, wantSmall, &f, &v) != 0;
        faceChanged = f != 0;
        vpChanged = v != 0;
        return any;
    }

    internal static bool KpServiceEpochStale(int atlasEpoch) => cxrs_kp_service_epoch_stale(atlasEpoch) != 0;

    internal static void KpServiceSetEpoch(int atlasEpoch) => cxrs_kp_service_set_epoch(atlasEpoch);

    internal static float KpSettingsScaleLive(float fallback) => cxrs_kp_settings_scale_live(fallback);

    internal static float KpSettingsOpacityLive(float fallback) => cxrs_kp_settings_opacity_live(fallback);
}
