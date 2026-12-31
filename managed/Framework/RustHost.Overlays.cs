using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustPlateMetrics
{
    public float W, H, PortraitX, PortraitY, PortraitSize, NameX, NameY, BandX, BandY, TextW, PreY, PostY;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCardMetrics
{
    public float W, H, PortraitW, PortraitH, ColX, BodyY;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCardPartsResult
{
    public byte IsCard, Name, Portrait, Pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustOverridePlacement
{
    public byte Splice, ShowName, ShowBand, Pad;
    public int SpliceIdx, PreFrom, PreTo, PostFrom, PostTo;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustChannelStyleSpec
{
    public uint Rgb;
    public float Alpha, Shear;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNameplatePaintVal
{
    public uint V;
    public ushort Role;
    public ushort Pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNameplateStyleSpec
{
    public byte Look, HasLook, BgDir, HasBgTo, BubbleBgDir, HasBubbleBg, HasBubbleBgTo, SidesMask;
    public byte HasSides, HasBorderW, Bevel, HasBevel, Shadow, HasShadow, PortraitFrame, HasPortraitFrame;
    public byte HasPad, HasBubblePad, HasPortraitGap, HasTailH, HasTailW, HasDividerThick, HasOlderTextAlpha, Pad0;

    public RustNameplatePaintVal BgFrom, BgTo, BubbleBgFrom, BubbleBgTo;
    public RustNameplatePaintVal Border, Corners, PortraitBorder, HeaderBg, Divider, Text;

    public float DiagMix, BorderW, ShadowSpread, CornerLen, CornerW;
    public float Pad, BubblePad, PortraitGap, TailH, TailW, DividerThick, OlderTextAlpha;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNameplateKnobStyle
{
    public byte KnobLook, PaddingPreset, Shadow, PortraitFrame;
    public float BgOpacity;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustResolvedNameplateStyle
{
    public byte EffectiveLook, PlateBgDir, PlateBgGrad, BubbleBgDir, BubbleBgGrad, SidesMask, Bevel, Shadow, PortraitFrame;
    public byte Pad0, Pad1, Pad2;

    public uint PlateBgFrom, PlateBgTo, BubbleBgFrom, BubbleBgTo;
    public uint BorderRgba, CornersRgba, PortraitBorderRgba, HeaderBgRgba, DividerRgba, TextRgb;

    public float DiagMix, BorderW, ShadowSpread, CornerLen, CornerW;
    public float Pad, BubblePad, PortraitGap, TailH, TailW, DividerThick, OlderTextAlpha, BgOpacity;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFloatyAdmitDecision
{
    public byte Accepted, Evicted, Pad0, Pad1;
    public uint SlotIndex;
    public int Stack;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDialogCallbacks
{
    public nuint OnConvOpened;
    public nuint HasAtlas;
    public nuint IsVisible;
    public nuint OnSoftClose;
    public nuint OnEntry;
    public nuint OnReplies;
    public nuint OnLeave;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDialogEscapeAction
{
    public byte Send, IsAbort, Pad0, Pad1;
    public uint ReplyIndex;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDialogKeyAction
{
    public byte Kind, Pad0, Pad1, Pad2;
    public int ReplyDisplayIndex;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDialogAnimState
{
    public long AnimClockMs;
    public float WindowAlpha, ContentAlpha, BodyH;
    public int LastOpenGen, LastContentGen;
    public byte AnimPrimed, Pad0, Pad1, Pad2;
}

public static unsafe partial class RustHost
{
    // ---- BandWords ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_bandwords_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_bandwords_stale();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_bandwords_generation();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_bandwords_read_strrefs(int* outBuf, nuint cap);

    internal static bool BandWordsInit(HookService hooks)
        => cxrs_bandwords_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void BandWordsStale() => cxrs_bandwords_stale();
    internal static int BandWordsGeneration() => cxrs_bandwords_generation();

    internal static int BandWordsReadStrrefs(Span<int> into)
    {
        fixed (int* p = into)
            return cxrs_bandwords_read_strrefs(p, (nuint)into.Length);
    }

    // ---- NameplateService + NameplateNative ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_init(nint hooks, nint frames, nuint notePlateCb, nuint noteBubbleCb, nuint dismissBubblesCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_suppressing();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_chat_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nameplate_engine_mode();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_set_engine_mode(int mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_apply_master(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_draw_gate(byte inGame, byte inWorld, byte optionsOpen, byte freeCam);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_channel_style(byte chatHooked, byte enabled, int channel, RustChannelStyleSpec* outStyle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_ready();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nameplate_game_object(uint id);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nameplate_id_of(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_type_of(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_retired(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nameplate_bubble(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_anchor_raw(nint obj, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_clear_live_text_latch(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_unfreeze_anchor(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_plated(nint obj, byte objType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nameplate_override_mode(nint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_override_text_is(nint obj, char* utf16, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_override_text(nint obj, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_position(nint obj, float* outX, float* outY, float* outZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_camera_position(float* outX, float* outY, float* outZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_camera_forward(float* outX, float* outY, float* outZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_viewport_rect(float* outX, float* outY, float* outW, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_camera_viewport_rect(float* outX, float* outY, float* outW, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_gl_viewport_rect(float* outX, float* outY, float* outW, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nameplate_player_area_id();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_nameplate_creature_area_id(nint obj, byte objType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nameplate_feedback_word();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nameplate_damage_level(nint obj, byte objType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_reaction(nint obj, byte objType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_creature_name(nint obj, byte objType, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_placeable_name(nint obj, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_portrait(nint obj, byte size, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_nameplate_decay(int textLen, float perChar, float fixedSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_channel_bubbles(int channel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_speaker_prefixed(byte objType);

    internal static bool NameplateInit(HookService hooks, nuint notePlateCb, nuint noteBubbleCb, nuint dismissBubblesCb)
        => cxrs_nameplate_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, notePlateCb, noteBubbleCb, dismissBubblesCb) != 0;

    internal static bool NameplateArmed() => cxrs_nameplate_armed() != 0;
    internal static bool NameplateSuppressing() => cxrs_nameplate_suppressing() != 0;
    internal static bool NameplateChatHooked() => cxrs_nameplate_chat_hooked() != 0;
    internal static int NameplateEngineMode() => cxrs_nameplate_engine_mode();
    internal static void NameplateSetEngineMode(int mode) => cxrs_nameplate_set_engine_mode(mode);
    internal static void NameplateApplyMaster(bool on) => cxrs_nameplate_apply_master(on ? (byte)1 : (byte)0);

    internal static bool NameplateDrawGate(bool inGame, bool inWorld, bool optionsOpen, bool freeCam)
        => cxrs_nameplate_draw_gate(
            inGame ? (byte)1 : (byte)0,
            inWorld ? (byte)1 : (byte)0,
            optionsOpen ? (byte)1 : (byte)0,
            freeCam ? (byte)1 : (byte)0) != 0;

    internal static RustChannelStyleSpec NameplateChannelStyle(bool chatHooked, bool enabled, int channel)
    {
        RustChannelStyleSpec st = default;
        cxrs_nameplate_channel_style(chatHooked ? (byte)1 : (byte)0, enabled ? (byte)1 : (byte)0, channel, &st);
        return st;
    }

    internal static bool NameplateReady() => cxrs_nameplate_ready() != 0;
    internal static nint NameplateGameObject(uint id) => cxrs_nameplate_game_object(id);
    internal static uint NameplateIdOf(nint obj) => cxrs_nameplate_id_of(obj);
    internal static byte NameplateTypeOf(nint obj) => cxrs_nameplate_type_of(obj);
    internal static bool NameplateRetired(nint obj) => cxrs_nameplate_retired(obj) != 0;
    internal static nint NameplateBubble(nint obj) => cxrs_nameplate_bubble(obj);

    internal static bool NameplateAnchorRaw(nint obj, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        byte ok = cxrs_nameplate_anchor_raw(obj, &lx, &ly);
        x = lx; y = ly;
        return ok != 0;
    }

    internal static void NameplateClearLiveTextLatch(nint obj) => cxrs_nameplate_clear_live_text_latch(obj);
    internal static void NameplateUnfreezeAnchor(nint obj) => cxrs_nameplate_unfreeze_anchor(obj);
    internal static bool NameplatePlated(nint obj, byte type) => cxrs_nameplate_plated(obj, type) != 0;
    internal static int NameplateOverrideMode(nint obj) => cxrs_nameplate_override_mode(obj);

    internal static bool NameplateOverrideTextIs(nint obj, string cached)
    {
        fixed (char* p = cached)
            return cxrs_nameplate_override_text_is(obj, p, (nuint)cached.Length) != 0;
    }

    internal static string NameplateOverrideText(nint obj)
    {
        byte* buf = stackalloc byte[1024];
        nuint n = cxrs_nameplate_override_text(obj, buf, 1024);
        return n == 0 ? "" : Encoding.Latin1.GetString(buf, (int)n);
    }

    internal static void NameplatePosition(nint obj, out float x, out float y, out float z)
    {
        float lx = 0f, ly = 0f, lz = 0f;
        cxrs_nameplate_position(obj, &lx, &ly, &lz);
        x = lx; y = ly; z = lz;
    }

    internal static bool NameplateCameraPosition(out float x, out float y, out float z)
    {
        float lx = 0f, ly = 0f, lz = 0f;
        byte ok = cxrs_nameplate_camera_position(&lx, &ly, &lz);
        x = lx; y = ly; z = lz;
        return ok != 0;
    }

    internal static bool NameplateCameraForward(out float x, out float y, out float z)
    {
        float lx = 0f, ly = 0f, lz = 0f;
        byte ok = cxrs_nameplate_camera_forward(&lx, &ly, &lz);
        x = lx; y = ly; z = lz;
        return ok != 0;
    }

    internal static bool NameplateViewportRect(out float x, out float y, out float w, out float h)
    {
        float lx = 0f, ly = 0f, lw = 0f, lh = 0f;
        byte ok = cxrs_nameplate_viewport_rect(&lx, &ly, &lw, &lh);
        x = lx; y = ly; w = lw; h = lh;
        return ok != 0;
    }

    internal static bool NameplateCameraViewportRect(out float x, out float y, out float w, out float h)
    {
        float lx = 0f, ly = 0f, lw = 0f, lh = 0f;
        byte ok = cxrs_nameplate_camera_viewport_rect(&lx, &ly, &lw, &lh);
        x = lx; y = ly; w = lw; h = lh;
        return ok != 0;
    }

    internal static bool NameplateGlViewportRect(out float x, out float y, out float w, out float h)
    {
        float lx = 0f, ly = 0f, lw = 0f, lh = 0f;
        byte ok = cxrs_nameplate_gl_viewport_rect(&lx, &ly, &lw, &lh);
        x = lx; y = ly; w = lw; h = lh;
        return ok != 0;
    }

    internal static uint NameplatePlayerAreaId() => cxrs_nameplate_player_area_id();
    internal static uint NameplateCreatureAreaId(nint obj, byte type) => cxrs_nameplate_creature_area_id(obj, type);
    internal static int NameplateFeedbackWord() => cxrs_nameplate_feedback_word();
    internal static int NameplateDamageLevel(nint obj, byte type) => cxrs_nameplate_damage_level(obj, type);
    internal static byte NameplateReaction(nint obj, byte type) => cxrs_nameplate_reaction(obj, type);

    internal static string NameplateCreatureName(nint obj, byte type)
    {
        byte* buf = stackalloc byte[520];
        nuint n = cxrs_nameplate_creature_name(obj, type, buf, 520);
        return n == 0 ? "" : Encoding.Latin1.GetString(buf, (int)n);
    }

    internal static string NameplatePlaceableName(nint obj)
    {
        byte* buf = stackalloc byte[256];
        nuint n = cxrs_nameplate_placeable_name(obj, buf, 256);
        return n == 0 ? "" : Encoding.Latin1.GetString(buf, (int)n);
    }

    internal static string NameplatePortrait(nint obj, byte size = 3)
    {
        byte* buf = stackalloc byte[32];
        nuint n = cxrs_nameplate_portrait(obj, size, buf, 32);
        return n == 0 ? "" : Encoding.ASCII.GetString(buf, (int)n);
    }

    internal static float NameplateDecay(int textLen, float perChar, float fixedSec)
        => cxrs_nameplate_decay(textLen, perChar, fixedSec);

    internal static bool NameplateChannelBubbles(int channel) => cxrs_nameplate_channel_bubbles(channel) != 0;
    internal static bool NameplateSpeakerPrefixed(byte type) => cxrs_nameplate_speaker_prefixed(type) != 0;

    internal static string DecodeLatin1Bytes(byte* ptr, nuint len)
        => ptr == null || len == 0 ? "" : Encoding.Latin1.GetString(ptr, (int)len);

    // ---- PlateLayout pure math ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_to_draw_space(
        float ex, float ey, float vpX, float vpY, float vpW, float vpH,
        float guiScale, float drawW, float drawH, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_fade_step(long dtMs, float animMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_move_toward(float v, float target, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_settle_offset(float v, long dtMs, float animMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_place(
        float anchorX, float anchorY, float w, float h, float vpW, float vpH, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_plate_reaches_viewport(
        float anchorX, float anchorY, float w, float h, float vpW, float vpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_measure(
        float nameW, int nameLines, float bandW, byte portrait, byte band,
        float lineH, float scale, int preLines, int postLines, float extraW, RustPlateMetrics* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_measure_styled(
        float nameW, int nameLines, float bandW, byte portrait, byte band,
        float lineH, float scale, int preLines, int postLines, float extraW,
        float padPx, float portraitGapPx, RustPlateMetrics* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_measure_card(
        float textW, float bodyH, int nameLines, int portraitLines,
        float lineH, float pad, float scale, RustCardMetrics* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_measure_card_styled(
        float textW, float bodyH, int nameLines, int portraitLines,
        float lineH, float pad, float scale, float portraitGapPx, float nameGapPx, RustCardMetrics* outM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_style_default(RustNameplateStyleSpec* outSpec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nameplate_style_parse(
        byte* src, nuint srcLen, RustNameplateStyleSpec* outSpec,
        byte* errBuf, nuint errCap, nuint* outErrLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nameplate_style_resolve(
        RustNameplateStyleSpec* spec, RustNameplateKnobStyle* knobs,
        uint* palette, nuint paletteLen, byte playerNative, byte skinArmed,
        RustResolvedNameplateStyle* outStyle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nameplate_effective_anim(int animMs, byte motionMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_border_with_tail(
        float x0, float y0, float x1, float y1, float borderW, float scale,
        byte sidesMask, byte hasTail, float baseL, float baseR,
        float* outRects, nuint outCapRects);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_corner_rects(
        float x0, float y0, float x1, float y1, float len, float thick, float scale,
        float* outRects, nuint outCapRects);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nameplate_tail_border_quads(
        float baseL, float baseR, float bottom, float tipX, float tailH, float thick,
        float* outQuads, nuint outCapQuads);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_card_parts(
        int speaker, byte stacked, byte platePortrait, byte hasName, byte hasPortrait, RustCardPartsResult* outR);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_portrait_top(float pad, float contentH, float portraitSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_line_x(float colX, float textW, float lineW);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_plate_has_content(byte name, byte band, int overrideMode, int paraCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_plate_band_line_visible(
        byte showBand, byte hasBandText, byte splice, byte spliceHasText);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_place_override(
        int mode, int paraCount, int nameLines, byte band, RustOverridePlacement* outP);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_distance_fade(float dist, float maxDist, float fadeDist);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_plate_bubble_alpha(long nowMs, long postedMs, float holdSec, float fadeSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_tail_points(
        float anchorX, float boxX, float boxW, float tailW, float inset,
        float* outL, float* outR, float* outTip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_separate(
        float* x, float* y, float* w, float* h, nuint boxLen,
        int* order, nuint count, float gap, float vpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_plate_takes_part(byte fadingOut, byte bubble, byte apart);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_plate_portrait_end(int* plateOf, nuint count, nuint from, int span);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_plate_order_by_recency(
        int* order, long* postedMs, uint* ids, byte* include, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_plate_split_lines(char* chars, nuint len, int* start, int* outLen, nuint max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_plate_split_override(char* chars, nuint len, int* start, int* outLen, nuint max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_plate_speaker_prefix_len(uint* runes, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_band_color(int band, float* outR, float* outG, float* outB);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_plate_reaction_color(byte reaction, float* outR, float* outG, float* outB);

    internal static void PlateToDrawSpace(
        float ex, float ey, float vpX, float vpY, float vpW, float vpH,
        float guiScale, float drawW, float drawH, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_plate_to_draw_space(ex, ey, vpX, vpY, vpW, vpH, guiScale, drawW, drawH, &lx, &ly);
        x = lx; y = ly;
    }

    internal static float PlateFadeStep(long dtMs, float animMs) => cxrs_plate_fade_step(dtMs, animMs);
    internal static float PlateMoveToward(float v, float target, float step) => cxrs_plate_move_toward(v, target, step);
    internal static float PlateSettleOffset(float v, long dtMs, float animMs) => cxrs_plate_settle_offset(v, dtMs, animMs);

    internal static void PlatePlace(
        float anchorX, float anchorY, float w, float h, float vpW, float vpH, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_plate_place(anchorX, anchorY, w, h, vpW, vpH, &lx, &ly);
        x = lx; y = ly;
    }

    internal static bool PlateReachesViewport(float anchorX, float anchorY, float w, float h, float vpW, float vpH)
        => cxrs_plate_reaches_viewport(anchorX, anchorY, w, h, vpW, vpH) != 0;

    internal static RustPlateMetrics PlateMeasure(
        float nameW, int nameLines, float bandW, bool portrait, bool band,
        float lineH, float scale, int preLines, int postLines, float extraW)
    {
        RustPlateMetrics m = default;
        cxrs_plate_measure(
            nameW, nameLines, bandW, portrait ? (byte)1 : (byte)0, band ? (byte)1 : (byte)0,
            lineH, scale, preLines, postLines, extraW, &m);
        return m;
    }

    internal static RustPlateMetrics PlateMeasureStyled(
        float nameW, int nameLines, float bandW, bool portrait, bool band,
        float lineH, float scale, int preLines, int postLines, float extraW,
        float padPx, float portraitGapPx)
    {
        RustPlateMetrics m = default;
        cxrs_plate_measure_styled(
            nameW, nameLines, bandW, portrait ? (byte)1 : (byte)0, band ? (byte)1 : (byte)0,
            lineH, scale, preLines, postLines, extraW, padPx, portraitGapPx, &m);
        return m;
    }

    internal static RustCardMetrics PlateMeasureCard(
        float textW, float bodyH, int nameLines, int portraitLines, float lineH, float pad, float scale)
    {
        RustCardMetrics m = default;
        cxrs_plate_measure_card(textW, bodyH, nameLines, portraitLines, lineH, pad, scale, &m);
        return m;
    }

    internal static RustCardMetrics PlateMeasureCardStyled(
        float textW, float bodyH, int nameLines, int portraitLines, float lineH, float pad, float scale,
        float portraitGapPx, float nameGapPx)
    {
        RustCardMetrics m = default;
        cxrs_plate_measure_card_styled(textW, bodyH, nameLines, portraitLines, lineH, pad, scale, portraitGapPx, nameGapPx, &m);
        return m;
    }

    internal static RustNameplateStyleSpec NameplateStyleDefault()
    {
        RustNameplateStyleSpec spec = default;
        cxrs_nameplate_style_default(&spec);
        return spec;
    }

    internal static bool NameplateStyleParse(string json, out RustNameplateStyleSpec spec, out string why)
    {
        spec = default;
        byte[] bytes = Encoding.UTF8.GetBytes(json);
        byte* errBuf = stackalloc byte[256];
        nuint errLen = 0;
        byte ok;
        fixed (byte* src = bytes)
        fixed (RustNameplateStyleSpec* outSpec = &spec)
            ok = cxrs_nameplate_style_parse(src, (nuint)bytes.Length, outSpec, errBuf, 256, &errLen);
        if (ok != 0)
        {
            why = "";
            return true;
        }
        why = errLen == 0 ? "invalid style" : Encoding.UTF8.GetString(errBuf, (int)errLen);
        return false;
    }

    internal static RustResolvedNameplateStyle NameplateStyleResolve(
        in RustNameplateStyleSpec spec, in RustNameplateKnobStyle knobs,
        ReadOnlySpan<uint> palette, bool playerNative, bool skinArmed)
    {
        RustNameplateStyleSpec s = spec;
        RustNameplateKnobStyle k = knobs;
        RustResolvedNameplateStyle res = default;
        fixed (uint* p = palette)
            cxrs_nameplate_style_resolve(&s, &k, p, (nuint)palette.Length, playerNative ? (byte)1 : (byte)0, skinArmed ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static int NameplateEffectiveAnim(int animMs, byte motionMode)
        => cxrs_nameplate_effective_anim(animMs, motionMode);

    internal static int NameplateBorderWithTail(
        float x0, float y0, float x1, float y1, float borderW, float scale,
        byte sidesMask, bool hasTail, float baseL, float baseR, Span<float> outRects)
    {
        int capRects = outRects.Length / 4;
        if (capRects <= 0) return 0;
        fixed (float* p = outRects)
            return (int)cxrs_nameplate_border_with_tail(
                x0, y0, x1, y1, borderW, scale, sidesMask, hasTail ? (byte)1 : (byte)0,
                baseL, baseR, p, (nuint)capRects);
    }

    internal static int NameplateCornerRects(
        float x0, float y0, float x1, float y1, float len, float thick, float scale, Span<float> outRects)
    {
        int capRects = outRects.Length / 4;
        if (capRects <= 0) return 0;
        fixed (float* p = outRects)
            return (int)cxrs_nameplate_corner_rects(x0, y0, x1, y1, len, thick, scale, p, (nuint)capRects);
    }

    internal static int NameplateTailBorderQuads(
        float baseL, float baseR, float bottom, float tipX, float tailH, float thick, Span<float> outQuads)
    {
        int capQuads = outQuads.Length / 8;
        if (capQuads <= 0) return 0;
        fixed (float* p = outQuads)
            return (int)cxrs_nameplate_tail_border_quads(baseL, baseR, bottom, tipX, tailH, thick, p, (nuint)capQuads);
    }

    internal static RustCardPartsResult PlateCardParts(
        int speaker, bool stacked, bool platePortrait, bool hasName, bool hasPortrait)
    {
        RustCardPartsResult r = default;
        cxrs_plate_card_parts(
            speaker,
            stacked ? (byte)1 : (byte)0,
            platePortrait ? (byte)1 : (byte)0,
            hasName ? (byte)1 : (byte)0,
            hasPortrait ? (byte)1 : (byte)0,
            &r);
        return r;
    }

    internal static float PlatePortraitTop(float pad, float contentH, float portraitSize)
        => cxrs_plate_portrait_top(pad, contentH, portraitSize);

    internal static float PlateLineX(float colX, float textW, float lineW)
        => cxrs_plate_line_x(colX, textW, lineW);

    internal static bool PlateHasContent(bool name, bool band, int overrideMode, int paraCount)
        => cxrs_plate_has_content(name ? (byte)1 : (byte)0, band ? (byte)1 : (byte)0, overrideMode, paraCount) != 0;

    internal static bool PlateBandLineVisible(bool showBand, bool hasBandText, byte splice, bool spliceHasText)
        => cxrs_plate_band_line_visible(
               showBand ? (byte)1 : (byte)0,
               hasBandText ? (byte)1 : (byte)0,
               splice,
               spliceHasText ? (byte)1 : (byte)0) != 0;

    internal static RustOverridePlacement PlatePlaceOverride(int mode, int paraCount, int nameLines, bool band)
    {
        RustOverridePlacement p = default;
        cxrs_plate_place_override(mode, paraCount, nameLines, band ? (byte)1 : (byte)0, &p);
        return p;
    }

    internal static float PlateDistanceFade(float dist, float maxDist, float fadeDist)
        => cxrs_plate_distance_fade(dist, maxDist, fadeDist);

    internal static float PlateBubbleAlpha(long nowMs, long postedMs, float holdSec, float fadeSec)
        => cxrs_plate_bubble_alpha(nowMs, postedMs, holdSec, fadeSec);

    internal static void PlateTailPoints(
        float anchorX, float boxX, float boxW, float tailW, float inset,
        out float baseL, out float baseR, out float tipX)
    {
        float l = 0f, r = 0f, t = 0f;
        cxrs_plate_tail_points(anchorX, boxX, boxW, tailW, inset, &l, &r, &t);
        baseL = l; baseR = r; tipX = t;
    }

    internal static void PlateSeparate(
        float[] x, float[] y, float[] w, float[] h, int[]? order, int count, float gap, float vpH)
    {
        if (order != null) count = Math.Min(count, order.Length);
        if (count < 2) return;
        int boxLen = Math.Min(Math.Min(x.Length, y.Length), Math.Min(w.Length, h.Length));
        if (boxLen == 0) return;
        fixed (float* px = x, py = y, pw = w, ph = h)
        fixed (int* po = order)
            cxrs_plate_separate(px, py, pw, ph, (nuint)boxLen, po, (nuint)count, gap, vpH);
    }

    internal static bool PlateTakesPart(bool fadingOut, bool bubble, bool apart)
        => cxrs_plate_takes_part(fadingOut ? (byte)1 : (byte)0, bubble ? (byte)1 : (byte)0, apart ? (byte)1 : (byte)0) != 0;

    internal static int PlatePortraitEnd(int[] plateOf, int count, int from, int span)
    {
        if (count <= 0 || from >= count) return from;
        fixed (int* p = plateOf)
            return (int)cxrs_plate_portrait_end(p, (nuint)Math.Min(count, plateOf.Length), (nuint)Math.Max(0, from), span);
    }

    internal static int PlateOrderByRecency(int[] order, long[] postedMs, uint[] ids, bool[] include, int count)
    {
        if (count <= 0) return 0;
        int n = Math.Min(Math.Min(count, order.Length), Math.Min(postedMs.Length, Math.Min(ids.Length, include.Length)));
        byte[]? heap = n > 256 ? new byte[n] : null;
        Span<byte> inc = heap != null ? heap : stackalloc byte[n];
        for (int i = 0; i < n; i++) inc[i] = include[i] ? (byte)1 : (byte)0;
        fixed (int* po = order)
        fixed (long* pp = postedMs)
        fixed (uint* pi = ids)
        fixed (byte* pinc = inc)
            return (int)cxrs_plate_order_by_recency(po, pp, pi, pinc, (nuint)n);
    }

    internal static int PlateSplitLines(string s, int[] start, int[] len, int max)
    {
        if (s.Length == 0 || max < 1) return 0;
        int cap = Math.Min(max, Math.Min(start.Length, len.Length));
        if (cap < 1) return 0;
        fixed (char* pc = s)
        fixed (int* ps = start, pl = len)
            return (int)cxrs_plate_split_lines(pc, (nuint)s.Length, ps, pl, (nuint)cap);
    }

    internal static int PlateSplitOverride(string s, int[] start, int[] len, int max)
    {
        if (s.Length == 0 || max < 1) return 0;
        int cap = Math.Min(max, Math.Min(start.Length, len.Length));
        if (cap < 1) return 0;
        fixed (char* pc = s)
        fixed (int* ps = start, pl = len)
            return (int)cxrs_plate_split_override(pc, (nuint)s.Length, ps, pl, (nuint)cap);
    }

    internal static int PlateSpeakerPrefixLen(ReadOnlySpan<uint> runes)
    {
        if (runes.IsEmpty) return 0;
        fixed (uint* p = runes)
            return (int)cxrs_plate_speaker_prefix_len(p, (nuint)runes.Length);
    }

    internal static (float r, float g, float b) PlateBandColor(int band)
    {
        float r = 0f, g = 0f, b = 0f;
        cxrs_plate_band_color(band, &r, &g, &b);
        return (r, g, b);
    }

    internal static (float r, float g, float b) PlateReactionColor(byte reaction)
    {
        float r = 0f, g = 0f, b = 0f;
        cxrs_plate_reaction_color(reaction, &r, &g, &b);
        return (r, g, b);
    }

    // ---- CombatTextService + CombatTextNative + FloatyAnim + FloatyTable ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_combat_text_init(nint hooks, nint frames, nuint noteCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_combat_text_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_combat_text_is_damage_font(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_floaty_anim_t(long ageMs, float lifeMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_floaty_anim_ease_out(float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_floaty_anim_fade(float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_floaty_anim_pop(long ageMs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_floaty_choose_admit_slot(
        byte* used, uint* ids, byte* kinds, long* seqs, int* stacks, nuint len,
        uint targetId, byte kind, int maxPerTarget, RustFloatyAdmitDecision* outDec);

    internal static bool CombatTextInit(HookService hooks, nuint noteCb)
        => cxrs_combat_text_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noteCb) != 0;

    internal static bool CombatTextArmed() => cxrs_combat_text_armed() != 0;

    internal static bool CombatTextIsDamageFont(string font)
    {
        if (string.IsNullOrEmpty(font) || font.Length != 15) return false;
        byte* ascii = stackalloc byte[15];
        for (int i = 0; i < 15; i++)
        {
            char c = font[i];
            if (c > 127) return false;
            ascii[i] = (byte)c;
        }
        return cxrs_combat_text_is_damage_font(ascii, 15) != 0;
    }

    internal static float FloatyAnimT(long ageMs, float lifeMs) => cxrs_floaty_anim_t(ageMs, lifeMs);
    internal static float FloatyAnimEaseOut(float t) => cxrs_floaty_anim_ease_out(t);
    internal static float FloatyAnimFade(float t) => cxrs_floaty_anim_fade(t);
    internal static float FloatyAnimPop(long ageMs) => cxrs_floaty_anim_pop(ageMs);

    internal static RustFloatyAdmitDecision FloatyChooseAdmitSlot(
        ReadOnlySpan<byte> used, ReadOnlySpan<uint> ids, ReadOnlySpan<byte> kinds,
        ReadOnlySpan<long> seqs, ReadOnlySpan<int> stacks,
        uint targetId, byte kind, int maxPerTarget)
    {
        int len = Math.Min(used.Length, Math.Min(ids.Length, Math.Min(kinds.Length, Math.Min(seqs.Length, stacks.Length))));
        RustFloatyAdmitDecision dec = default;
        fixed (byte* pu = used, pk = kinds)
        fixed (uint* pid = ids)
        fixed (long* psq = seqs)
        fixed (int* pst = stacks)
            cxrs_floaty_choose_admit_slot(pu, pid, pk, psq, pst, (nuint)len, targetId, kind, maxPerTarget, &dec);
        return dec;
    }

    // ---- DialogService ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_dialog_init(nint hooks, nint frames, RustDialogCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_dialog_paint_blocked(nint guiPtr, byte hasAtlas);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_dialog_resolve_portrait(uint speakerId, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_dialog_send_reply(uint dialogId, uint replyIndex, byte isAbort, uint pageId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_read_reply(
        nint replies, nint indices, nuint idx, byte** outPtr, nuint* outLen, uint* outServerIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_register_callbacks(RustDialogCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_dialog_engine_owns();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_set_engine_owns(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_dialog_dispatch_show_entry(nint self, nint text, uint dialogId, uint speakerId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_dispatch_store_opening(nint store);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_dialog_dispatch_show_replies(
        nint self, int numReplies, nint replies, nint indices, int numOldReplies, uint pageId, int continueFlag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_dialog_classify_node(int numReplies, int continueFlag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_dialog_selectable_reply_count(int numReplies, int numOld);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_escape_action(
        byte node, byte hasFirstReply, uint firstReplyIdx, RustDialogEscapeAction* outAct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_classify_key(
        byte visible, byte open, uint sdlKey, byte ctrlHeld, RustDialogKeyAction* outAct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_dialog_advance_anim(
        RustDialogAnimState* state, long nowMs, float bodyTarget,
        int openGen, int contentGen, float winTarget, float contentTarget,
        byte animEnabled, float fadeInMs, float fadeOutMs);

    internal static bool DialogInit(HookService hooks, in RustDialogCallbacks cbs)
    {
        RustDialogCallbacks copy = cbs;
        return cxrs_dialog_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, &copy) != 0;
    }

    internal static void DialogRegisterCallbacks(in RustDialogCallbacks cbs)
    {
        RustDialogCallbacks copy = cbs;
        cxrs_dialog_register_callbacks(&copy);
    }

    internal static bool DialogEngineOwns() => cxrs_dialog_engine_owns() != 0;
    internal static void DialogSetEngineOwns(bool v) => cxrs_dialog_set_engine_owns(v ? (byte)1 : (byte)0);

    internal static long DialogDispatchShowEntry(nint self, nint text, uint dialogId, uint speakerId)
        => cxrs_dialog_dispatch_show_entry(self, text, dialogId, speakerId);

    internal static void DialogDispatchStoreOpening(nint store) => cxrs_dialog_dispatch_store_opening(store);

    internal static long DialogDispatchShowReplies(
        nint self, int numReplies, nint replies, nint indices, int numOldReplies, uint pageId, int continueFlag)
        => cxrs_dialog_dispatch_show_replies(self, numReplies, replies, indices, numOldReplies, pageId, continueFlag);

    internal static byte DialogPaintBlocked(nint guiPtr, bool hasAtlas)
        => cxrs_dialog_paint_blocked(guiPtr, hasAtlas ? (byte)1 : (byte)0);

    internal static string DialogResolvePortrait(uint speakerId)
    {
        byte* buf = stackalloc byte[32];
        nuint n = cxrs_dialog_resolve_portrait(speakerId, buf, 32);
        return n == 0 ? "" : Encoding.ASCII.GetString(buf, (int)n);
    }

    internal static int DialogSendReply(uint dialogId, uint replyIndex, byte isAbort, uint pageId)
        => cxrs_dialog_send_reply(dialogId, replyIndex, isAbort, pageId);

    internal static void DialogReadReply(nint replies, nint indices, int index, out string text, out uint serverIndex)
    {
        byte* ptr = null;
        nuint len = 0;
        uint sid = uint.MaxValue;
        cxrs_dialog_read_reply(replies, indices, (nuint)Math.Max(0, index), &ptr, &len, &sid);
        text = DecodeLatin1Bytes(ptr, len);
        serverIndex = sid;
    }

    internal static byte DialogClassifyNode(int numReplies, int continueFlag)
        => cxrs_dialog_classify_node(numReplies, continueFlag);

    internal static int DialogSelectableReplyCount(int numReplies, int numOld)
        => cxrs_dialog_selectable_reply_count(numReplies, numOld);

    internal static RustDialogEscapeAction DialogEscapeAction(byte node, bool hasFirstReply, uint firstReplyIdx)
    {
        RustDialogEscapeAction act = default;
        cxrs_dialog_escape_action(node, hasFirstReply ? (byte)1 : (byte)0, firstReplyIdx, &act);
        return act;
    }

    internal static RustDialogKeyAction DialogClassifyKey(bool visible, bool open, uint sdlKey, bool ctrlHeld)
    {
        RustDialogKeyAction act = default;
        cxrs_dialog_classify_key(
            visible ? (byte)1 : (byte)0,
            open ? (byte)1 : (byte)0,
            sdlKey,
            ctrlHeld ? (byte)1 : (byte)0,
            &act);
        return act;
    }

    internal static void DialogAdvanceAnim(
        ref RustDialogAnimState state, long nowMs, float bodyTarget,
        int openGen, int contentGen, float winTarget, float contentTarget,
        bool animEnabled, float fadeInMs, float fadeOutMs)
    {
        fixed (RustDialogAnimState* sp = &state)
            cxrs_dialog_advance_anim(
                sp, nowMs, bodyTarget, openGen, contentGen, winTarget, contentTarget,
                animEnabled ? (byte)1 : (byte)0, fadeInMs, fadeOutMs);
    }
}
