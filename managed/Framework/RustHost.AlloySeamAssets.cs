using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

// ===========================================================================
// `[StructLayout(LayoutKind.Sequential)]` POD Structs Matching Rust `#[repr(C)]`
// ===========================================================================

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaAttachCapResult
{
    public nuint NewCap;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaScaleChannelResult
{
    public float Ch0;
    public float Ch1;
    public float FinalScale;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaLodParseResult
{
    public nuint M0Start;
    public nuint M0Len;
    public nuint M1Start;
    public nuint M1Len;
    public nuint M2Start;
    public nuint M2Len;
    public float D1;
    public float D2;
    public byte Fields;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaTwinBodyPartResult
{
    public nuint SideIdx;
    public byte RepByte;
    public byte Matched;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCreaturePrefetchFlags
{
    public byte WantBase;
    public byte WantBody;
    public byte WantHead;
    public byte WantTail;
    public byte WantWing;
    public byte WantCloak;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCreaturePartChoice
{
    public ushort ModelId;
    public byte Emit;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaObjectTexReplaceMode
{
    public byte IsPlt;
    public byte UseMtr;
    public byte Valid;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaHotReloadPartMatch
{
    public int SnapIdx;
    public byte ExactLod;
    public byte Matched;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaSkyAlphaStep
{
    public int Cur;
    public int Desired;
    public float T;
    public byte Changed;
    public byte Completed;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCameraPickHit
{
    public float RelX;
    public float RelY;
    public float RelZ;
    public float Depth;
    public byte Found;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCameraViewportCheck
{
    public float X;
    public float Y;
    public float W;
    public float H;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCameraClipCheck
{
    public float Near;
    public float Far;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaTxiSamplerParse
{
    public sbyte Clamp;
    public sbyte Nearest;
    public sbyte Mipmap;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3;
    public nuint UnknownStart;
    public nuint UnknownLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMatParamKind
{
    public byte ParamId;
    public byte IsReset;
    public byte IsContent;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaLineRingSlotPlan
{
    public nuint Slot;
    public nuint Next;
    public nuint AllocCap;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaTxiCycleParse
{
    public int NumX;
    public int NumY;
    public float Fps;
    public byte Blend;
    public byte Decal;
    public byte Cycle;
    public byte Data;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaCycleStepResult
{
    public float NextAcc;
    public int NextFrame;
    public byte Stepped;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaArturoTxiParse
{
    public int GridW;
    public int GridH;
    public int Distort;
    public int Angle;
    public float Amplitude;
    public float Speed;
    public byte On;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaArturoStepResult
{
    public float NextAcc;
    public float NextPhase;
    public int NextSub;
    public byte DoWave;
    public byte DoWarp;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaTexScanCellBounds
{
    public int Cw;
    public int Ch;
    public int X0;
    public int Y0;
    public nuint Stride;
    public nuint ImageBytes;
    public byte Valid;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaResLoosePathResult
{
    public nuint DirCopyLen;
    public nuint ResrefCopyLen;
    public nuint TotalLen;
    public byte NeedSep;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaModelKeySplit
{
    public nuint NameLen;
    public ushort ResType;
    public byte IsWok;
    private byte _p0, _p1, _p2, _p3, _p4;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaPltClampResult
{
    public ushort Row;
    public byte Clamped;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustSaPltRecordPack
{
    public fixed uint Words[6];
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaPltWordIndexCheck
{
    public nuint FlatIdx;
    public byte Valid;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaPltComposePlan
{
    public nuint BaseOff;
    public nuint RowsToCopy;
    public nuint RowSrcBytes;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMtrLineClassification
{
    public byte Kind;
    public byte TexSlot;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
    public nuint RestStart;
    public nuint RestLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaFontNameParse
{
    public nuint ResrefStart;
    public nuint ResrefLen;
    public int PointSize;
    public byte IsTtf;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaAtlasSizeResult
{
    public int Width;
    public int Height;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaGlyphCoordsResult
{
    public float UlU;
    public float UlV;
    public float UlZ;
    public float LrU;
    public float LrV;
    public float LrZ;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaGlyphTrimResult
{
    public float TopTexels;
    public float BotTexels;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaEnhancePixelResult
{
    public byte Lum;
    public byte Alpha;
    public byte Ok;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustSaTextMarkupRing
{
    public fixed float Stack[16 * 4];
    public nuint Index;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMarkupStepResult
{
    public float R;
    public float G;
    public float B;
    public float A;
    public uint Consumed;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaTextQuadAllocPlan
{
    public nuint QuadFloats;
    public nuint RunCap;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaSnapOrthoResult
{
    public float M41;
    public float M42;
    public byte Snapped;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaDebugPlaceResult
{
    public float X;
    public float YTop;
    public float CellH;
    public int ClampedCol;
    public int ClampedRow;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaDebugPostRecord
{
    public int Col;
    public int Row;
    public uint Len;
    public uint Full;
    public float R;
    public float G;
    public float B;
    public float A;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaDebugCaptureOutcome
{
    public uint SlotIdx;
    public uint StoredLen;
    public uint FullLen;
    public byte Status;
    public byte FirstOverflow;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaDebugConsumeResult
{
    public uint Count;
    public byte Overflowed;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaDrawFunnelVerdict
{
    public byte Armed;
    public byte Mode;
    public byte Reason;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMoviePlateFit
{
    public float Sx;
    public float Sy;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMoviePendingFrame
{
    public nuint SelfPtr;
    public int FrameW;
    public int FrameH;
    public int TexW;
    public int TexH;
    public byte Due;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSaMovieDrawDecision
{
    public byte Action;
    public byte WarnKnobIgnored;
    private byte _p0, _p1;
}

public static unsafe partial class RustHost
{
    // ---- Shared constants matching `cx_core::alloy::{seam::slots, assets::tables}` ----

    internal const byte SaDebugCapEmpty = 0;
    internal const byte SaDebugCapAccepted = 1;
    internal const byte SaDebugCapOverflow = 2;

    internal const byte SaDrawModeNone = 0;
    internal const byte SaDrawModeBatch = 1;
    internal const byte SaDrawModeStats = 2;

    internal const byte SaDrawVerdictArmed = 0;
    internal const byte SaDrawVerdictAlloyDisabled = 1;
    internal const byte SaDrawVerdictModeNotBatch = 2;
    internal const byte SaDrawVerdictSymbolsMissing = 3;

    internal const byte SaMovieDecisionSkip = 0;
    internal const byte SaMovieDecisionDrawAlloy = 1;
    internal const byte SaMovieDecisionFallbackEngine = 2;
    internal const byte SaMovieDecisionStandBadDims = 3;
    internal const byte SaMovieDecisionStandNoSyms = 4;
    internal const byte SaMovieDecisionNotYetNoScreen = 5;

    internal const byte SaMtrQueueAlreadyKnown = 0;
    internal const byte SaMtrQueueEnqueue = 1;
    internal const byte SaMtrQueueAlreadyQueued = 2;
    internal const byte SaMtrQueueDroppedFull = 3;

    internal const byte SaFontRemapKeepTtf = 0;
    internal const byte SaFontRemapDefault = 1;
    internal const byte SaFontRemapGalahad = 2;
    internal const byte SaFontRemapDialogLarge = 3;

    // ---- 1. Seam Slots (`cxrs_p18_seam_assets_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_attach_mode(int flags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_attach_grow_cap(nuint count, nuint cap, RustSaAttachCapResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_carry_next_cap(nuint len, nuint top, RustSaAttachCapResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_gather_can_descend(nuint depth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_part_range_valid(int first, int count, nuint maxParts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_apply_scale_channel(
        float ch0, float ch1, float scale, int channel, byte hasModel, RustSaScaleChannelResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_try_twin_body_part(
        byte* resref, nuint len, RustSaTwinBodyPartResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_parse_lod_tokens(
        byte* text, nuint len, RustSaLodParseResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_creature_decode_flags(
        byte flags, byte hideTail, byte hideWing, byte hasHelm, RustSaCreaturePrefetchFlags* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_creature_select_part_var(
        nuint slot, byte armorWorn, ushort armorVar, ushort bodyVar, RustSaCreaturePartChoice* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_tex_classify_replace(
        int slot, nuint toLen, byte hasRows, byte subtree, byte kind, RustSaObjectTexReplaceMode* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_obj_tex_is_clear_env(byte* name, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_hot_reload_match_part_snap(
        byte targetLod, byte* lods, byte* consumed, byte* nameMatches, nuint len, RustSaHotReloadPartMatch* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_scene_geom_fade_valid(int props);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_scene_geom_fade_enabled(int props);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_scene_sky_slot_valid(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_scene_slot_index_valid(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_scene_set_sky_alpha(
        int cur, int desired, float curT, float alpha, int mode, RustSaSkyAlphaStep* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_behavior_valid(int index);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_view_plane_valid(int index);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_slot_valid(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_pick_budget_allow(
        byte world, int camIndex, nuint maxCameras, int worldSaid, int worldMax, int guiSaid, int guiMax);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_validate_viewport(
        float x, float y, float w, float h, RustSaCameraViewportCheck* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_validate_clip(
        float near, float far, RustSaCameraClipCheck* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_camera_hit_view_volume_nearest(
        float* from3, float* to3, float* eye3, float bestFar, float* planes24, RustSaCameraPickHit* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_seam_parse_txi_attrs(
        byte* attrs, nuint len, RustSaTxiSamplerParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_seam_classify_mat_param(
        byte* name, nuint nameLen, byte* value, nuint valueLen, RustSaMatParamKind* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_seam_same_material(
        byte* a, nuint aLen, byte* b, nuint bLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_string_slot_valid(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_string_line_ring_plan(
        nuint next, nuint curCap, nuint srcLen, RustSaLineRingSlotPlan* outRes);

    // ---- 2. Assets Tables: TexRegistry / TexScan / TexStream / ResLocate / Feeds ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_arturo_clamp_grid(int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_arturo_is_pow2(int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_txi_normalize_grid(int numX, int numY, int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_txi_cycle_step(
        float acc, float dt, float fps, int frame, int numX, int numY, RustSaCycleStepResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_arturo_step_clock(
        float acc, float dt, int sub, float phase, float speed, RustSaArturoStepResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_txi_parse_cycle(
        byte* txi, nuint len, RustSaTxiCycleParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_txi_parse_arturo(
        byte* txi, nuint len, RustSaArturoTxiParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_scan_cell_bounds(
        int w, int h, int bpp, int nxRaw, int nyRaw, int cell, RustSaTexScanCellBounds* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_scan_dxt_bytes(
        int hdr, int w, int h, byte dxt5, nuint* outBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_tex_stream_budget_ms(
        byte inLoadArea, byte lightmapHeld, byte transitionActive, long placed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_stream_segment(
        byte inLoadArea, long sent, long placed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_tex_stream_can_hold(int count, nuint holdCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_seam_assets_res_locate_fnv1a_lower(byte* bytes, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_res_locate_loose_path_plan(
        byte* dir, nuint dirLen, byte* resref, nuint resrefLen, RustSaResLoosePathResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_model_feed_split_key(
        byte* key, nuint len, RustSaModelKeySplit* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_mtr_feed_enqueue_decision(
        nuint queuedCount, byte alreadyQueued, byte alreadyKnown);

    // ---- 3. Assets Tables: Plt / Mtr / Text ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_clamp_row(int row, RustSaPltClampResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_pack_record_words(
        ushort* rows10, byte clamp, byte rowsOnly, RustSaPltRecordPack* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ushort cxrs_p18_seam_assets_plt_unpack_row(uint* words6, nuint layer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_word_index(
        int slot, int word, nuint maxRecords, nuint wordsLen, RustSaPltWordIndexCheck* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_compose_plan(
        int slot, int w, int h, nuint masterLen, nuint rgbaLen, RustSaPltComposePlan* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_compose_slot(
        byte* master, nuint masterLen, int slot, byte* rgba, nuint rgbaLen, int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_row_is_graded(byte* rowRgba, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_plt_verify_pixel_bytes(int w, int h, nuint* outBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_mtr_classify_line(
        byte* line, nuint len, RustSaMtrLineClassification* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_mtr_extract_render_hint(byte* word, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_mtr_parse_flag(byte* word, nuint len, byte prev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_seam_assets_mtr_clamp_ext_unit(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_seam_assets_mtr_clamp_emissive(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_mtr_sanitize_int_param(float v, byte round, int fallback);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_text_ttf_slot_source(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_text_next_pow2(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_seam_assets_text_crop_width(int width, int maxX1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_fit_atlas_size(
        float pixelSize, int glyphs, int maxWidth, RustSaAtlasSizeResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_parse_font_name(
        byte* name, nuint len, RustSaFontNameParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_remap_font_name(
        byte* name, nuint len, byte largeDialog);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_glyph_coords(
        ushort x0, ushort y0, ushort x1, ushort y1,
        float xoff, float yoff, float xadvance, float yoff2,
        int width, int height, int baseline, float pixelSize,
        RustSaGlyphCoordsResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_glyph_trim(
        ushort y0, ushort y1, int height, float ulV, float lrV, RustSaGlyphTrimResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_enhance_pixel(
        byte* src, nuint srcLen, nuint width, nuint index,
        float contrast, float outlineBrightness, float outlineOpacity,
        RustSaEnhancePixelResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_seam_assets_text_markup_classify(byte* text, nuint len, nuint at);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_markup_step(
        RustSaTextMarkupRing* ring, byte* text, nuint len, nuint at,
        float r, float g, float b, float a, RustSaMarkupStepResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_quads_alloc_plan(
        int glyphBudget, RustSaTextQuadAllocPlan* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_text_quads_snap_ortho(
        float* mvp16, int viewW, int viewH, RustSaSnapOrthoResult* outRes);

    // ---- 4. Closed Services: DebugString / DrawFunnel / Movie ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_seam_assets_debug_init(nint hooks, nint frames, nuint drawCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_debug_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_place(
        int col, int row, int len, float vw, float vh, float gui, RustSaDebugPlaceResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_seam_assets_debug_face_px(float gui, float atlasMaxPx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_seam_assets_debug_clamp_alpha(float a);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_seam_assets_debug_sanitize_channel(float c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_slice_len(
        byte* raw, nuint rawLen, nuint* outStored, nuint* outFull);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_capture(
        byte* bytes, nuint len, int col, int row, float r, float g, float b, float a,
        RustSaDebugCaptureOutcome* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_seam_assets_debug_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_overflowed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_get_post(uint idx, RustSaDebugPostRecord* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_seam_assets_debug_copy_text(uint idx, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_is_unchanged(int vw, int vh, float gui);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_commit_and_consume(
        int vw, int vh, float gui, RustSaDebugConsumeResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_debug_consume_only(RustSaDebugConsumeResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_debug_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_seam_assets_funnel_init(
        nint hooks, nint frames, byte alloyEnabled, byte* mode, nuint modeLen,
        byte symbolsResolved, RustSaDrawFunnelVerdict* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_funnel_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_funnel_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_funnel_mode();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_seam_assets_movie_init(nint hooks, nint frames, nuint drawCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_plate_fit(
        int frameW, int frameH, int screenW, int screenH, RustSaMoviePlateFit* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_validate_frame_dims(
        int frameW, int frameH, int texW, int texH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_on_screen();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_seam_assets_movie_idle_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_movie_set_idle_count(uint idle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_seam_assets_movie_age_present();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_movie_record_show_frame(
        nuint selfPtr, int frameW, int frameH, int texW, int texH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_take_pending(RustSaMoviePendingFrame* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_is_stood();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_movie_set_stood(byte stood);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_seam_assets_movie_note_drawn();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_seam_assets_movie_evaluate_draw(
        RustSaMoviePendingFrame* pending, byte hasScreenSyms, int screenW, int screenH,
        byte onVulkanNullGl, byte screenOwnerArmed, byte knobMovie, RustSaMovieDrawDecision* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_seam_assets_movie_reset();

    // ===========================================================================
    // Managed Wrapper Helpers (`P18Sa*`)
    // ===========================================================================

    internal static byte P18SaObjAttachMode(int flags) => cxrs_p18_seam_assets_obj_attach_mode(flags);

    internal static bool P18SaObjAttachGrowCap(nuint count, nuint cap, out RustSaAttachCapResult res)
    {
        RustSaAttachCapResult local = default;
        bool ok = cxrs_p18_seam_assets_obj_attach_grow_cap(count, cap, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaObjCarryNextCap(nuint len, nuint top, out RustSaAttachCapResult res)
    {
        RustSaAttachCapResult local = default;
        bool ok = cxrs_p18_seam_assets_obj_carry_next_cap(len, top, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaObjGatherCanDescend(int depth)
        => depth >= 0 && cxrs_p18_seam_assets_obj_gather_can_descend((nuint)depth) != 0;

    internal static bool P18SaObjPartRangeValid(int first, int count, int maxParts)
        => maxParts >= 0 && cxrs_p18_seam_assets_obj_part_range_valid(first, count, (nuint)maxParts) != 0;

    internal static bool P18SaObjApplyScaleChannel(
        float ch0, float ch1, float scale, int channel, bool hasModel, out RustSaScaleChannelResult res)
    {
        RustSaScaleChannelResult local = default;
        bool ok = cxrs_p18_seam_assets_obj_apply_scale_channel(
            ch0, ch1, scale, channel, hasModel ? (byte)1 : (byte)0, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaObjTryTwinBodyPart(ReadOnlySpan<byte> resref, out RustSaTwinBodyPartResult res)
    {
        RustSaTwinBodyPartResult local = default;
        fixed (byte* p = resref)
        {
            bool ok = cxrs_p18_seam_assets_obj_try_twin_body_part(p, (nuint)resref.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaObjParseLodTokens(ReadOnlySpan<byte> text, out RustSaLodParseResult res)
    {
        RustSaLodParseResult local = default;
        fixed (byte* p = text)
        {
            bool ok = cxrs_p18_seam_assets_obj_parse_lod_tokens(p, (nuint)text.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaCreatureDecodeFlags(
        byte flags, bool hideTail, bool hideWing, bool hasHelm, out RustSaCreaturePrefetchFlags res)
    {
        RustSaCreaturePrefetchFlags local = default;
        bool ok = cxrs_p18_seam_assets_creature_decode_flags(
            flags,
            hideTail ? (byte)1 : (byte)0,
            hideWing ? (byte)1 : (byte)0,
            hasHelm ? (byte)1 : (byte)0,
            &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaCreatureSelectPartVar(
        int slot, bool armorWorn, ushort armorVar, ushort bodyVar, out RustSaCreaturePartChoice res)
    {
        RustSaCreaturePartChoice local = default;
        if (slot < 0)
        {
            res = default;
            return false;
        }
        bool ok = cxrs_p18_seam_assets_creature_select_part_var(
            (nuint)slot, armorWorn ? (byte)1 : (byte)0, armorVar, bodyVar, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaObjTexClassifyReplace(
        int slot, int toLen, bool hasRows, bool subtree, byte kind, out RustSaObjectTexReplaceMode res)
    {
        RustSaObjectTexReplaceMode local = default;
        bool ok = cxrs_p18_seam_assets_obj_tex_classify_replace(
            slot,
            toLen < 0 ? 0 : (nuint)toLen,
            hasRows ? (byte)1 : (byte)0,
            subtree ? (byte)1 : (byte)0,
            kind,
            &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaObjTexIsClearEnv(ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name)
            return cxrs_p18_seam_assets_obj_tex_is_clear_env(p, (nuint)name.Length) != 0;
    }

    internal static bool P18SaHotReloadMatchPartSnap(
        byte targetLod, ReadOnlySpan<byte> lods, ReadOnlySpan<byte> consumed, ReadOnlySpan<byte> nameMatches,
        out RustSaHotReloadPartMatch res)
    {
        RustSaHotReloadPartMatch local = default;
        int n = lods.Length;
        if (consumed.Length != n || nameMatches.Length != n)
        {
            res = default;
            return false;
        }
        fixed (byte* pl = lods)
        fixed (byte* pc = consumed)
        fixed (byte* pm = nameMatches)
        {
            bool ok = cxrs_p18_seam_assets_hot_reload_match_part_snap(
                targetLod, pl, pc, pm, (nuint)n, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaSceneGeomFadeValid(int props) => cxrs_p18_seam_assets_scene_geom_fade_valid(props) != 0;

    internal static bool P18SaSceneGeomFadeEnabled(int props) => cxrs_p18_seam_assets_scene_geom_fade_enabled(props) != 0;

    internal static bool P18SaSceneSkySlotValid(int slot) => cxrs_p18_seam_assets_scene_sky_slot_valid(slot) != 0;

    internal static bool P18SaSceneSetSkyAlpha(int cur, int desired, float curT, float alpha, int mode, out RustSaSkyAlphaStep res)
    {
        RustSaSkyAlphaStep local = default;
        bool ok = cxrs_p18_seam_assets_scene_set_sky_alpha(cur, desired, curT, alpha, mode, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaCameraBehaviorValid(int index) => cxrs_p18_seam_assets_camera_behavior_valid(index) != 0;

    internal static bool P18SaCameraViewPlaneValid(int index) => cxrs_p18_seam_assets_camera_view_plane_valid(index) != 0;

    internal static bool P18SaCameraHitViewVolumeNearest(
        float* from3, float* to3, float* eye3, float bestFar, float* planes24, out RustSaCameraPickHit res)
    {
        RustSaCameraPickHit local = default;
        bool ok = cxrs_p18_seam_assets_camera_hit_view_volume_nearest(
            from3, to3, eye3, bestFar, planes24, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTexSeamParseTxiAttrs(ReadOnlySpan<byte> attrs, out RustSaTxiSamplerParse res)
    {
        RustSaTxiSamplerParse local = default;
        fixed (byte* p = attrs)
        {
            bool ok = cxrs_p18_seam_assets_tex_seam_parse_txi_attrs(p, (nuint)attrs.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaTexSeamClassifyMatParam(
        ReadOnlySpan<byte> name, ReadOnlySpan<byte> value, out RustSaMatParamKind res)
    {
        RustSaMatParamKind local = default;
        fixed (byte* pn = name)
        fixed (byte* pv = value)
        {
            bool ok = cxrs_p18_seam_assets_tex_seam_classify_mat_param(
                pn, (nuint)name.Length, pv, (nuint)value.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaTexSeamSameMaterial(ReadOnlySpan<byte> a, ReadOnlySpan<byte> b)
    {
        fixed (byte* pa = a)
        fixed (byte* pb = b)
            return cxrs_p18_seam_assets_tex_seam_same_material(pa, (nuint)a.Length, pb, (nuint)b.Length) != 0;
    }

    internal static bool P18SaStringLineRingPlan(int next, int curCap, int srcLen, out RustSaLineRingSlotPlan res)
    {
        RustSaLineRingSlotPlan local = default;
        if (next < 0 || curCap < 0 || srcLen < 0)
        {
            res = default;
            return false;
        }
        bool ok = cxrs_p18_seam_assets_string_line_ring_plan((nuint)next, (nuint)curCap, (nuint)srcLen, &local) != 0;
        res = local;
        return ok;
    }

    // ---- Assets Tables Wrappers ----

    internal static int P18SaArturoClampGrid(int n) => cxrs_p18_seam_assets_arturo_clamp_grid(n);

    internal static bool P18SaArturoIsPow2(int n) => cxrs_p18_seam_assets_arturo_is_pow2(n) != 0;

    internal static bool P18SaTxiCycleStep(
        float acc, float dt, float fps, int frame, int numX, int numY, out RustSaCycleStepResult res)
    {
        RustSaCycleStepResult local = default;
        bool ok = cxrs_p18_seam_assets_txi_cycle_step(acc, dt, fps, frame, numX, numY, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaArturoStepClock(
        float acc, float dt, int sub, float phase, float speed, out RustSaArturoStepResult res)
    {
        RustSaArturoStepResult local = default;
        bool ok = cxrs_p18_seam_assets_arturo_step_clock(acc, dt, sub, phase, speed, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTxiParseCycle(ReadOnlySpan<byte> txi, out RustSaTxiCycleParse res)
    {
        RustSaTxiCycleParse local = default;
        fixed (byte* p = txi)
        {
            bool ok = cxrs_p18_seam_assets_txi_parse_cycle(p, (nuint)txi.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaTxiParseArturo(ReadOnlySpan<byte> txi, out RustSaArturoTxiParse res)
    {
        RustSaArturoTxiParse local = default;
        fixed (byte* p = txi)
        {
            bool ok = cxrs_p18_seam_assets_txi_parse_arturo(p, (nuint)txi.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaTexScanCellBounds(
        int w, int h, int bpp, int nx, int ny, int cell, out RustSaTexScanCellBounds res)
    {
        RustSaTexScanCellBounds local = default;
        bool ok = cxrs_p18_seam_assets_tex_scan_cell_bounds(w, h, bpp, nx, ny, cell, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTexScanDxtBytes(int hdr, int w, int h, bool dxt5, out nuint bytes)
    {
        nuint local = 0;
        bool ok = cxrs_p18_seam_assets_tex_scan_dxt_bytes(hdr, w, h, dxt5 ? (byte)1 : (byte)0, &local) != 0;
        bytes = local;
        return ok;
    }

    internal static int P18SaTexStreamBudgetMs(bool inLoadArea, bool lightmapHeld, bool transitionActive, long placed)
        => cxrs_p18_seam_assets_tex_stream_budget_ms(
            inLoadArea ? (byte)1 : (byte)0,
            lightmapHeld ? (byte)1 : (byte)0,
            transitionActive ? (byte)1 : (byte)0,
            placed);

    internal static byte P18SaTexStreamSegment(bool inLoadArea, long sent, long placed)
        => cxrs_p18_seam_assets_tex_stream_segment(inLoadArea ? (byte)1 : (byte)0, sent, placed);

    internal static bool P18SaTexStreamCanHold(int count, int cap)
        => cap >= 0 && cxrs_p18_seam_assets_tex_stream_can_hold(count, (nuint)cap) != 0;

    internal static ulong P18SaResLocateFnv1aLower(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes)
            return cxrs_p18_seam_assets_res_locate_fnv1a_lower(p, (nuint)bytes.Length);
    }

    internal static ulong P18SaResLocateFnv1aLower(byte* bytes, int len)
        => cxrs_p18_seam_assets_res_locate_fnv1a_lower(bytes, len > 0 ? (nuint)len : 0);

    internal static bool P18SaResLocateLoosePathPlan(
        ReadOnlySpan<byte> dir, ReadOnlySpan<byte> resref, out RustSaResLoosePathResult res)
    {
        RustSaResLoosePathResult local = default;
        fixed (byte* pd = dir)
        fixed (byte* pr = resref)
        {
            bool ok = cxrs_p18_seam_assets_res_locate_loose_path_plan(
                pd, (nuint)dir.Length, pr, (nuint)resref.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaResLocateLoosePathPlan(
        byte* dir, int dirLen, ReadOnlySpan<byte> resref, out RustSaResLoosePathResult res)
    {
        RustSaResLoosePathResult local = default;
        fixed (byte* pr = resref)
        {
            bool ok = cxrs_p18_seam_assets_res_locate_loose_path_plan(
                dir, dirLen > 0 ? (nuint)dirLen : 0, pr, (nuint)resref.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaModelFeedSplitKey(ReadOnlySpan<byte> key, out RustSaModelKeySplit res)
    {
        RustSaModelKeySplit local = default;
        fixed (byte* p = key)
        {
            bool ok = cxrs_p18_seam_assets_model_feed_split_key(p, (nuint)key.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static byte P18SaMtrFeedEnqueueDecision(int queuedCount, bool alreadyQueued, bool alreadyKnown)
        => cxrs_p18_seam_assets_mtr_feed_enqueue_decision(
            queuedCount < 0 ? 0 : (nuint)queuedCount,
            alreadyQueued ? (byte)1 : (byte)0,
            alreadyKnown ? (byte)1 : (byte)0);

    internal static bool P18SaPltClampRow(int row, out RustSaPltClampResult res)
    {
        RustSaPltClampResult local = default;
        bool ok = cxrs_p18_seam_assets_plt_clamp_row(row, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaPltPackRecordWords(ushort* rows10, bool clamp, bool rowsOnly, out RustSaPltRecordPack res)
    {
        RustSaPltRecordPack local = default;
        bool ok = cxrs_p18_seam_assets_plt_pack_record_words(
            rows10, clamp ? (byte)1 : (byte)0, rowsOnly ? (byte)1 : (byte)0, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaPltWordIndex(int slot, int word, int maxRecords, int wordsLen, out RustSaPltWordIndexCheck res)
    {
        RustSaPltWordIndexCheck local = default;
        if (maxRecords < 0 || wordsLen < 0)
        {
            res = default;
            return false;
        }
        bool ok = cxrs_p18_seam_assets_plt_word_index(slot, word, (nuint)maxRecords, (nuint)wordsLen, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaPltComposeSlot(Span<byte> master, int slot, ReadOnlySpan<byte> rgba, int w, int h)
    {
        fixed (byte* pm = master)
        fixed (byte* pr = rgba)
            return cxrs_p18_seam_assets_plt_compose_slot(
                pm, (nuint)master.Length, slot, pr, (nuint)rgba.Length, w, h) != 0;
    }

    internal static bool P18SaPltRowIsGraded(ReadOnlySpan<byte> rowRgba)
    {
        fixed (byte* p = rowRgba)
            return cxrs_p18_seam_assets_plt_row_is_graded(p, (nuint)rowRgba.Length) != 0;
    }

    internal static bool P18SaPltVerifyPixelBytes(int w, int h, out nuint bytes)
    {
        nuint local = 0;
        bool ok = cxrs_p18_seam_assets_plt_verify_pixel_bytes(w, h, &local) != 0;
        bytes = local;
        return ok;
    }

    internal static bool P18SaMtrClassifyLine(ReadOnlySpan<byte> line, out RustSaMtrLineClassification res)
    {
        RustSaMtrLineClassification local = default;
        fixed (byte* p = line)
        {
            bool ok = cxrs_p18_seam_assets_mtr_classify_line(p, (nuint)line.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static int P18SaMtrExtractRenderHint(ReadOnlySpan<byte> word)
    {
        fixed (byte* p = word)
            return cxrs_p18_seam_assets_mtr_extract_render_hint(p, (nuint)word.Length);
    }

    internal static bool P18SaMtrParseFlag(ReadOnlySpan<byte> word, bool prev)
    {
        fixed (byte* p = word)
            return cxrs_p18_seam_assets_mtr_parse_flag(p, (nuint)word.Length, prev ? (byte)1 : (byte)0) != 0;
    }

    internal static float P18SaMtrClampExtUnit(float v) => cxrs_p18_seam_assets_mtr_clamp_ext_unit(v);

    internal static float P18SaMtrClampEmissive(float v) => cxrs_p18_seam_assets_mtr_clamp_emissive(v);

    internal static int P18SaMtrSanitizeIntParam(float v, bool round, int fallback)
        => cxrs_p18_seam_assets_mtr_sanitize_int_param(v, round ? (byte)1 : (byte)0, fallback);

    internal static int P18SaTextTtfSlotSource(int slot) => cxrs_p18_seam_assets_text_ttf_slot_source(slot);

    internal static int P18SaTextNextPow2(int v) => cxrs_p18_seam_assets_text_next_pow2(v);

    internal static int P18SaTextCropWidth(int width, int maxX1) => cxrs_p18_seam_assets_text_crop_width(width, maxX1);

    internal static bool P18SaTextFitAtlasSize(float pixelSize, int glyphs, int maxWidth, out RustSaAtlasSizeResult res)
    {
        RustSaAtlasSizeResult local = default;
        bool ok = cxrs_p18_seam_assets_text_fit_atlas_size(pixelSize, glyphs, maxWidth, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTextParseFontName(ReadOnlySpan<byte> name, out RustSaFontNameParse res)
    {
        RustSaFontNameParse local = default;
        fixed (byte* p = name)
        {
            bool ok = cxrs_p18_seam_assets_text_parse_font_name(p, (nuint)name.Length, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static byte P18SaTextRemapFontName(ReadOnlySpan<byte> name, bool largeDialog)
    {
        fixed (byte* p = name)
            return cxrs_p18_seam_assets_text_remap_font_name(p, (nuint)name.Length, largeDialog ? (byte)1 : (byte)0);
    }

    internal static bool P18SaTextGlyphCoords(
        ushort x0, ushort y0, ushort x1, ushort y1,
        float xoff, float yoff, float xadvance, float yoff2,
        int width, int height, int baseline, float pixelSize,
        out RustSaGlyphCoordsResult res)
    {
        RustSaGlyphCoordsResult local = default;
        bool ok = cxrs_p18_seam_assets_text_glyph_coords(
            x0, y0, x1, y1, xoff, yoff, xadvance, yoff2, width, height, baseline, pixelSize, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTextGlyphTrim(
        ushort y0, ushort y1, int height, float ulV, float lrV, out RustSaGlyphTrimResult res)
    {
        RustSaGlyphTrimResult local = default;
        bool ok = cxrs_p18_seam_assets_text_glyph_trim(y0, y1, height, ulV, lrV, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTextEnhancePixel(
        ReadOnlySpan<byte> src, int width, int index,
        float contrast, float outlineBrightness, float outlineOpacity,
        out RustSaEnhancePixelResult res)
    {
        RustSaEnhancePixelResult local = default;
        if (width <= 0 || index < 0)
        {
            res = default;
            return false;
        }
        fixed (byte* p = src)
        {
            bool ok = cxrs_p18_seam_assets_text_enhance_pixel(
                p, (nuint)src.Length, (nuint)width, (nuint)index,
                contrast, outlineBrightness, outlineOpacity, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static uint P18SaTextMarkupClassify(ReadOnlySpan<byte> text, int at)
    {
        if (at < 0) return 0;
        fixed (byte* p = text)
            return cxrs_p18_seam_assets_text_markup_classify(p, (nuint)text.Length, (nuint)at);
    }

    internal static bool P18SaTextMarkupStep(
        ref RustSaTextMarkupRing ring, ReadOnlySpan<byte> text, int at,
        float r, float g, float b, float a, out RustSaMarkupStepResult res)
    {
        RustSaMarkupStepResult local = default;
        if (at < 0)
        {
            res = new RustSaMarkupStepResult { R = r, G = g, B = b, A = a, Consumed = 0 };
            return true;
        }
        fixed (RustSaTextMarkupRing* pr = &ring)
        fixed (byte* pt = text)
        {
            bool ok = cxrs_p18_seam_assets_text_markup_step(
                pr, pt, (nuint)text.Length, (nuint)at, r, g, b, a, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaTextQuadsAllocPlan(int glyphBudget, out RustSaTextQuadAllocPlan res)
    {
        RustSaTextQuadAllocPlan local = default;
        bool ok = cxrs_p18_seam_assets_text_quads_alloc_plan(glyphBudget, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaTextQuadsSnapOrtho(float* mvp16, int viewW, int viewH, out RustSaSnapOrthoResult res)
    {
        RustSaSnapOrthoResult local = default;
        bool ok = cxrs_p18_seam_assets_text_quads_snap_ortho(mvp16, viewW, viewH, &local) != 0;
        res = local;
        return ok;
    }

    // ---- Closed Service Wrappers: DebugString / DrawFunnel / Movie ----

    internal static bool P18SaDebugInit(HookService hooks, nint drawCb)
        => cxrs_p18_seam_assets_debug_init(
            hooks.RustHandle, FrameRegistry.Global.RustHandle, unchecked((nuint)drawCb)) != 0;

    internal static bool P18SaDebugIsArmed() => cxrs_p18_seam_assets_debug_is_armed() != 0;

    internal static void P18SaDebugSetArmed(bool armed)
        => cxrs_p18_seam_assets_debug_set_armed(armed ? (byte)1 : (byte)0);

    internal static bool P18SaDebugPlace(
        int col, int row, int len, float vw, float vh, float gui, out RustSaDebugPlaceResult res)
    {
        RustSaDebugPlaceResult local = default;
        bool ok = cxrs_p18_seam_assets_debug_place(col, row, len, vw, vh, gui, &local) != 0;
        res = local;
        return ok;
    }

    internal static float P18SaDebugFacePx(float gui, float atlasMaxPx)
        => cxrs_p18_seam_assets_debug_face_px(gui, atlasMaxPx);

    internal static float P18SaDebugClampAlpha(float a)
        => cxrs_p18_seam_assets_debug_clamp_alpha(a);

    internal static float P18SaDebugSanitizeChannel(float c)
        => cxrs_p18_seam_assets_debug_sanitize_channel(c);

    internal static bool P18SaDebugCapture(
        ReadOnlySpan<byte> bytes, int col, int row, float r, float g, float b, float a,
        out RustSaDebugCaptureOutcome res)
    {
        RustSaDebugCaptureOutcome local = default;
        fixed (byte* p = bytes)
        {
            bool ok = cxrs_p18_seam_assets_debug_capture(
                p, (nuint)bytes.Length, col, row, r, g, b, a, &local) != 0;
            res = local;
            return ok;
        }
    }

    internal static bool P18SaDebugCapture(
        byte* bytes, int len, int col, int row, float r, float g, float b, float a,
        out RustSaDebugCaptureOutcome res)
    {
        RustSaDebugCaptureOutcome local = default;
        bool ok = cxrs_p18_seam_assets_debug_capture(
            bytes, len > 0 ? (nuint)len : 0, col, row, r, g, b, a, &local) != 0;
        res = local;
        return ok;
    }

    internal static uint P18SaDebugCount() => cxrs_p18_seam_assets_debug_count();

    internal static bool P18SaDebugOverflowed() => cxrs_p18_seam_assets_debug_overflowed() != 0;

    internal static bool P18SaDebugGetPost(uint idx, out RustSaDebugPostRecord res)
    {
        RustSaDebugPostRecord local = default;
        bool ok = cxrs_p18_seam_assets_debug_get_post(idx, &local) != 0;
        res = local;
        return ok;
    }

    internal static int P18SaDebugCopyText(uint idx, Span<byte> outBuf)
    {
        fixed (byte* p = outBuf)
            return (int)cxrs_p18_seam_assets_debug_copy_text(idx, p, (nuint)outBuf.Length);
    }

    internal static bool P18SaDebugIsUnchanged(int vw, int vh, float gui)
        => cxrs_p18_seam_assets_debug_is_unchanged(vw, vh, gui) != 0;

    internal static bool P18SaDebugCommitAndConsume(int vw, int vh, float gui, out RustSaDebugConsumeResult res)
    {
        RustSaDebugConsumeResult local = default;
        bool ok = cxrs_p18_seam_assets_debug_commit_and_consume(vw, vh, gui, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaDebugConsumeOnly(out RustSaDebugConsumeResult res)
    {
        RustSaDebugConsumeResult local = default;
        bool ok = cxrs_p18_seam_assets_debug_consume_only(&local) != 0;
        res = local;
        return ok;
    }

    internal static void P18SaDebugReset() => cxrs_p18_seam_assets_debug_reset();

    internal static bool P18SaFunnelInit(
        HookService? hooks, bool alloyEnabled, ReadOnlySpan<byte> mode, bool symbolsResolved,
        out RustSaDrawFunnelVerdict verdict)
    {
        RustSaDrawFunnelVerdict local = default;
        nint h = hooks != null ? hooks.RustHandle : 0;
        nint f = hooks != null ? FrameRegistry.Global.RustHandle : 0;
        fixed (byte* p = mode)
        {
            bool ok = cxrs_p18_seam_assets_funnel_init(
                h, f,
                alloyEnabled ? (byte)1 : (byte)0,
                p, (nuint)mode.Length,
                symbolsResolved ? (byte)1 : (byte)0,
                &local) != 0;
            verdict = local;
            return ok;
        }
    }

    internal static bool P18SaFunnelIsArmed() => cxrs_p18_seam_assets_funnel_is_armed() != 0;

    internal static void P18SaFunnelSetArmed(bool armed)
        => cxrs_p18_seam_assets_funnel_set_armed(armed ? (byte)1 : (byte)0);

    internal static byte P18SaFunnelMode() => cxrs_p18_seam_assets_funnel_mode();

    internal static bool P18SaMovieInit(HookService hooks, nint drawCb)
        => cxrs_p18_seam_assets_movie_init(
            hooks.RustHandle, FrameRegistry.Global.RustHandle, unchecked((nuint)drawCb)) != 0;

    internal static bool P18SaMovieIsArmed() => cxrs_p18_seam_assets_movie_is_armed() != 0;

    internal static bool P18SaMoviePlateFit(
        int frameW, int frameH, int screenW, int screenH, out RustSaMoviePlateFit res)
    {
        RustSaMoviePlateFit local = default;
        bool ok = cxrs_p18_seam_assets_movie_plate_fit(frameW, frameH, screenW, screenH, &local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaMovieValidateFrameDims(int frameW, int frameH, int texW, int texH)
        => cxrs_p18_seam_assets_movie_validate_frame_dims(frameW, frameH, texW, texH) != 0;

    internal static bool P18SaMovieOnScreen() => cxrs_p18_seam_assets_movie_on_screen() != 0;

    internal static uint P18SaMovieIdleCount() => cxrs_p18_seam_assets_movie_idle_count();

    internal static void P18SaMovieSetIdleCount(uint idle)
        => cxrs_p18_seam_assets_movie_set_idle_count(idle);

    internal static uint P18SaMovieAgePresent() => cxrs_p18_seam_assets_movie_age_present();

    internal static void P18SaMovieRecordShowFrame(nuint selfPtr, int frameW, int frameH, int texW, int texH)
        => cxrs_p18_seam_assets_movie_record_show_frame(selfPtr, frameW, frameH, texW, texH);

    internal static bool P18SaMovieTakePending(out RustSaMoviePendingFrame res)
    {
        RustSaMoviePendingFrame local = default;
        bool ok = cxrs_p18_seam_assets_movie_take_pending(&local) != 0;
        res = local;
        return ok;
    }

    internal static bool P18SaMovieIsStood() => cxrs_p18_seam_assets_movie_is_stood() != 0;

    internal static void P18SaMovieSetStood(bool stood)
        => cxrs_p18_seam_assets_movie_set_stood(stood ? (byte)1 : (byte)0);

    internal static ulong P18SaMovieNoteDrawn() => cxrs_p18_seam_assets_movie_note_drawn();

    internal static bool P18SaMovieEvaluateDraw(
        in RustSaMoviePendingFrame pending, bool hasScreenSyms, int screenW, int screenH,
        bool onVulkanNullGl, bool screenOwnerArmed, bool knobMovie, out RustSaMovieDrawDecision res)
    {
        RustSaMoviePendingFrame pLocal = pending;
        RustSaMovieDrawDecision local = default;
        bool ok = cxrs_p18_seam_assets_movie_evaluate_draw(
            &pLocal,
            hasScreenSyms ? (byte)1 : (byte)0,
            screenW,
            screenH,
            onVulkanNullGl ? (byte)1 : (byte)0,
            screenOwnerArmed ? (byte)1 : (byte)0,
            knobMovie ? (byte)1 : (byte)0,
            &local) != 0;
        res = local;
        return ok;
    }

    internal static void P18SaMovieReset() => cxrs_p18_seam_assets_movie_reset();
}
