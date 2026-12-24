using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One resource row in `OwnedTextures._res` matching `OwnedResEntryPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedResEntryPod
{
    public ulong Key;
    public long Bytes;
    public uint Owned;
    public uint Gen;
    public int Idle;
    private int _pad0;
}

/// <summary>One index row in `OwnedTextures._index` matching `OwnedIndexEntryPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedIndexEntryPod
{
    public ulong Key;
    public int Etid;
    private int _pad0;
}

/// <summary>Result of `OwnedTextures.Draw` matching `OwnedDrawOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedDrawOut
{
    public int TexId;
    public byte BorrowedNew;
    public byte BorrowKind;
    private byte _pad0, _pad1;
}

/// <summary>Result of `OwnedTextures.Replace` matching `OwnedReplaceOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedReplaceOut
{
    public uint OldOwned;
    public uint NewGen;
    public int NewIdle;
    public byte HadOld;
    public byte Swapped;
    private byte _pad0, _pad1;
}

/// <summary>Counts returned by `OwnedTextures.FilterRetire` matching `OwnedFilterRetireOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedFilterRetireOut
{
    public uint Kept;
    public uint PassCount;
}

/// <summary>Counts returned by `OwnedTextures.Drain` matching `OwnedDrainCountsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedDrainCountsOut
{
    public uint DueCount;
    public uint DueVkCount;
    public uint EvictedCount;
    public byte HadWork;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>Counts returned by `OwnedTextures.DropDeadHandles` matching `OwnedDropHandlesCountsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedDropHandlesCountsOut
{
    public uint PendingCount;
    public uint HandlesCount;
    public uint ForgetCount;
    public byte Any;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>Post-build warm metadata matching `OwnedTexMetaPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedTexMetaPod
{
    public int W, H, Bpp, Compressed, NumX, NumY;
    public float Alpha;
    public uint R0, R1, R2, R3;
    public ushort ResType;
    private ushort _pad0;
}

/// <summary>Cutout hole/graded-alpha fractions matching `OwnedTexStatPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedTexStatPod
{
    public float Holes;
    public float Graded;
}

/// <summary>Area upload census snapshot matching `OwnedCensusSnap`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedCensusSnap
{
    public long RawBytes, BcnBytes, SavedBytes, GridBytes;
    public int Raw, Bcn, Trans, Grid, GridCells, LastUpload;
    public byte Reported;
    private byte _pad0, _pad1, _pad2;
    private int _pad3;
}

/// <summary>Transcode pipeline snapshot matching `OwnedTransSnap`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedTransSnap
{
    public long Done, Dropped, Stale, Failed, PixelBytes;
    public int InFlight, Ctx, BcnFails, Budget;
    public byte BcnActive, BcnWanted;
    private byte _pad0, _pad1;
    private int _pad2;
}

/// <summary>Full telemetry snapshot matching `OwnedStatsSnap`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedStatsSnap
{
    public long TotalBytes, PeakBytes, IdleBytes, Retired;
    public long CacheHits, CacheMisses, CacheEvicted, CacheKept, CacheFlushes;
    public long IndexStale, SingleUploads, DdsFmtUploads, DdsFmtFailed;
    public long PltForced, EmptyCount, CutoutChains;
    public int Uploads, Reuploads, PeakCount, ResCount;
    public int BorrowedCount, MetaCount, DripFrame, PreCtx;
}

/// <summary>Engine sampler tokens matching `OwnedSamplerPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustOwnedSamplerPod
{
    public int Min, Mag, WrapS, WrapT, WrapR;
    public byte Aniso;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>Translated Vulkan sampler matching `VkSamplerDescPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustVkSamplerDescPod
{
    public float Aniso;
    public byte Min, Mag, Mip, WrapS, WrapT;
    private byte _pad0, _pad1, _pad2;
}

/// <summary>Parsed DDS info stored in `DdsReader._answers` matching `DdsInfoPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustDdsInfoPod
{
    public long ChainBytes, FaceStride;
    public int Container, W, H, Channels, Level0, DataOffset, Levels, Present, Faces;
    public float AlphaMean;
    public byte Format, EngineReads, Srgb;
    private byte _pad0;
    private int _pad1;
}

/// <summary>CPU residency entry for `VkTextures` matching `VkTexEntryMetaPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustVkTexEntryMetaPod
{
    public long Bytes, Drawn, RetryAt;
    public uint Gl, ImageId, Handle, SamplerId;
    public int W, H, Mips;
    public float Aniso;
    public byte Fmt, Grey, GenMips, Wanted, Min, Mag, Mip, WrapS, WrapT;
    private byte _pad0, _pad1, _pad2;
    private int _pad3;
}

/// <summary>Snapshot of `VkTextures` residency statistics matching `VkTexStatsSnap`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustVkTexStatsSnap
{
    public long Mirrored, Refused, Evictions, Gen, MutateGen, WorldMutateGen;
    public int ByNameCount, ParkedCount;
}

/// <summary>Eviction victim selected by `VkTextures.EvictIdle` matching `VkEvictCandidatePod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustVkEvictCandidatePod
{
    public long Bytes, ReadbackOff;
    public uint Gl, ImageId, Handle;
    public int W, H, Mips;
    public byte Fmt, Grey;
    private byte _pad0, _pad1;
    private int _pad2;
}

/// <summary>Verified raw-cell upload check matching `UploadCellCheckOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUploadCellCheckOut
{
    public int Cw, Ch, Cx, Cy, Levels;
    public byte Ok, Decline;
    private byte _pad0, _pad1;
}

/// <summary>Verified cell-packer bounds check matching `PackCheckOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustPackCheckOut
{
    public int DstBytes, SrcMinBytes;
    public byte Ok, OutPx, VkFmt;
    private byte _pad0;
}

/// <summary>Verified forced-uncompressed DDS unpack check matching `RasterForcedCheckOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRasterForcedCheckOut
{
    public int FaceBytes, TotalBytes, Level0Bytes, SrcSpanBytes;
    public byte Ok, Faces, Px, Reason;
}

/// <summary>Verified per-step transcode drip verdict matching `TranscodeDripStepOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustTranscodeDripStepOut
{
    public byte ShouldContinue, ChargeUpload;
    private byte _pad0, _pad1;
    public int NewSpent, NewStale;
}

public static unsafe partial class RustHost
{
    // ---- Stable ABI codes shared between Rust and C# ----

    internal const byte P19TexVkFmtUnknown = 0, P19TexVkFmtR8 = 1, P19TexVkFmtRg8 = 2, P19TexVkFmtRgba8 = 3,
                        P19TexVkFmtBc1 = 4, P19TexVkFmtBc1A = 5, P19TexVkFmtBc2 = 6, P19TexVkFmtBc3 = 7,
                        P19TexVkFmtBc4 = 8, P19TexVkFmtBc4S = 9, P19TexVkFmtBc5 = 10, P19TexVkFmtBc5S = 11,
                        P19TexVkFmtBc6U = 12, P19TexVkFmtBc6S = 13, P19TexVkFmtBc7 = 14;

    internal const byte P19TexDdsUploadOk = 0, P19TexDdsUploadNoOwn = 1,
                        P19TexDdsUploadNotProbed = 2, P19TexDdsUploadNotAdmitted = 3;

    internal const byte P19TexForcedOk = 0, P19TexForcedBadContainer = 1,
                        P19TexForcedBadFormat = 2, P19TexForcedBadSize = 3, P19TexForcedBadStride = 4;

    // =======================================================================
    // 1. OwnedTextures Host P/Invokes
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_configure_boot(
        byte armed, byte bcnWanted, int transBudget, int budgetCfgMb, byte single, int texDelete, byte handleDrop);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_set_armed(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_is_single();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_is_owned(int name);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_draw(int engineTid, RustOwnedDrawOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_replace(
        ulong key, int etid, uint owned, long bytes, byte preserveIdle, RustOwnedReplaceOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_fresh_name(uint name);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_forget(uint name);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_mark_single_adopt(uint oldEtid, uint newDst, byte onVulkan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_is_engine_held(uint name);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_set_stat(uint owned, byte hasStat, float holes, float graded);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_try_stat(int tid, RustOwnedTexStatPod* outStat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_filter_retire(
        uint* names, nuint n, byte onVulkan, uint* passOut, nuint passCap, uint* scrubOut, nuint scrubCap, RustOwnedFilterRetireOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_retire(uint* names, nuint n, byte onVulkan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_evict(long externalBudget);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_evict_if_due(long externalBudget);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_prepare_drop_handles(RustOwnedDropHandlesCountsOut* outCounts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_copy_drop_handles(
        uint* pendingOut, nuint pendingCap, uint* handlesOut, nuint handlesCap, uint* forgetOut, nuint forgetCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_drain_advance(RustOwnedDrainCountsOut* outCounts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_copy_drain_due(
        uint* dueOut, nuint dueCap, uint* dueVkOut, nuint dueVkCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_module_unloaded();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_context_lost();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_drip_tick();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_get_drip_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_set_drip_frame(int frame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_get_retired();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_set_retired(long val);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_high_water_check();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_get_stats_snap(RustOwnedStatsSnap* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_get_budget_override();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_set_budget_override(long bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_get_budget_cfg_mb();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_set_budget_cfg_mb(int mb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_get_tex_delete();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_note_delete_disabled();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_note_dds_fmt_result(byte ok, long* outUploads, long* outFailed);

    // ---- Warm Metadata, Borrow, StandIn, PLT, Transcode, Census ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_meta_set(ulong k0, RustOwnedTexMetaPod* meta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_meta_remove(ulong k0);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_meta_clear();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_meta_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_meta_check_warm(
        ulong k0, ushort nowRt, uint nowR0, uint nowR1, uint nowR2, uint nowR3, RustOwnedTexMetaPod* outMeta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_capture_check_cells(uint* cells, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_warm_resolve_cells(ulong k0, int nx, int ny, uint* outNames, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_warm_commit_cells(ulong k0, uint* names, nuint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_record_cache_miss();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrow_declined(int etid, byte why);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrow_forget(int tid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_borrow_add(int tid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_borrow_count(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_borrow_has_why(int etid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_borrow_pre_ctx();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_borrow_refreshed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrow_set_refreshed(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_borrow_max_tex();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrow_set_max_tex(int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_borrow_inc_empty();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_borrow_inc_cutout_chains();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrow_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_borrow_snapshot(
        long* countsOut, long* scalarsOut, int* whyTidsOut, byte* whyKindsOut, nuint whyCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_borrow_restore(
        long* counts, long* scalars, int* whyTids, byte* whyKinds, nuint whyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_stand_in_get(uint* outWhite, uint* outBlack);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_stand_in_set_white(uint t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_stand_in_set_black(uint t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_plt_on_reclear(long* outForced);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_plt_get(long* outForced, int* outDiag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_plt_set(long forced, int diagLeft);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_trans_snap(RustOwnedTransSnap* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_trans_enqueue(ulong key, int w, int h, long pixelLen, int* outCtx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_trans_release(ulong key, int jobCtx, long pixelLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_trans_check_live(ulong key, int jobCtx, uint srcOwned);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_trans_note_stale();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_trans_note_fail(int* outFails);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_trans_note_done(long rawBytes, long compressedBytes, byte chained);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_trans_drip_step(
        int spent, int budget, int stale, byte isLive, RustTranscodeDripStepOut* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_census_tally(byte bcn, long bytes, long transSaved, int gridN, int cell);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_census_settle_check(RustOwnedCensusSnap* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_census_get(RustOwnedCensusSnap* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_census_set(RustOwnedCensusSnap* snap);

    // ---- Table Adapter P/Invokes ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_res_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_res_clear();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_res_contains(ulong key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_res_get(ulong key, RustOwnedResEntryPod* outEntry);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_res_set(RustOwnedResEntryPod* entry);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_res_copy_all(RustOwnedResEntryPod* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_index_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_index_clear();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_index_contains(int etid);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_index_get(int etid, ulong* outKey);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_index_set(int etid, ulong key);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_index_copy_all(RustOwnedIndexEntryPod* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_owned_set_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_owned_set_clear();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_owned_set_add(uint name);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_owned_set_copy_all(uint* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_borrowed_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_borrowed_clear();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_borrowed_copy_all(int* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_pending_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_pending_at(nuint idx);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_pending_remove_range(nuint start, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_pending_handles_len();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_pending_handles_contains(uint name);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_pending_handles_remove(uint name);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_bytes_state_get(long* outTotal, long* outIdle, byte* outEvictDue, byte* outFlushAll);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_bytes_state_set(long total, long idle, byte evictDue, byte flushAll);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_meta_copy_all(ulong* keysOut, RustOwnedTexMetaPod* metasOut, nuint cap);

    // =======================================================================
    // 2. Pure Core P/Invokes (Content Key, DDS, Upload, TexLoad, Raster)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_tex_content_key(byte* name, nuint nameLen, int* schemes, nuint schemeLen, uint cell);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_validate_grid_cell(int nx, int ny, int cell);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_dds_engine_format(int fi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_uploadable(byte fmt, byte ownsUploads, int probedMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_dds_level_size(int w, int h, int channels);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_dds_chain_bytes(int w, int h, int levels, int channels);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_dds_prepare_alloc_size(long chainBytes, int prefixBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_dds_beyond_copy_bytes(
        byte forUnpack, int faces, long chainBytes, long faceStride, int level0, int dataOffset, nuint rawLen, int prefixBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_engine_sampler(int clamp, byte linear, byte mip, RustOwnedSamplerPod* outSampler);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_engine_levels(int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_raw_bpp_valid(int bpp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_validate_upload_raw_cell(
        int w, int h, int nx, int ny, int cell, int bpp, int maxTex, byte mip, RustUploadCellCheckOut* outCheck);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_validate_raster_chain(int w, int h, int levels, nuint level0Len, long chainBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_validate_solid_bytes(int w, int h, int maxTex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_load_pick_format(int k0, int k1, int k2, int k3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_png_beats_winner(ushort winRt, int winKind, uint winR2, int pngKind, uint pngR2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_load_map_reservation(int stored, int budget);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_map_fits_dds(int faces, long chainBytes, int limit, int prefixBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_map_fits_tga(int w, int h, int px, int limit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_preview_eligible(byte kind, byte compressed, int storedSize, int side);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_load_validate_read_window(long fileLen, long offset, int storedSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_load_raster_tag_offset(int w, int h, int bpp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_load_publish_bytes(byte isTga, long tgaBytes, int prefixBytes, long chainBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_should_sweep(long held, int count, long drip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_load_entry_expired(byte overBudget, long drip, long entryDrip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_raster_validate_forced_unpack(
        int container, byte fmt, int dw, int dh, byte parsed, byte cube, int parsedFaces,
        long faceStride, int level0Hdr, int engSz, RustRasterForcedCheckOut* outCheck);

    // =======================================================================
    // 3. DdsReader.Formats & VkTextures Host P/Invokes
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_answers_put(nuint ptr, RustDdsInfoPod* info);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_answers_lookup(nuint ptr, RustDdsInfoPod* outInfo);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_dds_answers_remove(nuint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_probe_once(int* outMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_dds_probed_mask();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_note_beyond(byte accepted, long* outBeyond, long* outRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_dds_beyond_counts(long* outBeyond, long* outRefused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p19_tex_vk_attach_device();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_vk_alloc_name();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_tex_vk_handle_of(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_vk_gl_of_handle(ulong handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_vk_align_level(long n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_compressed_format(uint glFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_translate_sampler(
        int min, int mag, int wrapS, int wrapT, float aniso, RustVkSamplerDescPod* outSampler);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_tex_vk_pack_stride(int channels, byte nibbles, byte* outFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_validate_pack(
        int rowPixels, int x0, int y0, int w, int h, int channels, byte nibbles, byte hasSrc,
        nuint srcLen, nuint dstLen, RustPackCheckOut* outCheck);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_pack_cell(
        byte* src, nuint srcLen, int rowPixels, int x0, int y0, int w, int h, int channels,
        byte nibbles, byte* dst, nuint dstLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_seat(RustVkTexEntryMetaPod* entry, byte mutated, byte countMirrored);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_park(RustVkTexEntryMetaPod* entry, byte countRefusal, byte* label, nuint labelLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_keep_level(uint gl, int level, byte* texels, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_p19_tex_vk_evict_level(uint gl, int mips, int level, long bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte* cxrs_p19_tex_vk_kept_level(uint gl, int level, nuint* len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p19_tex_vk_kept_label(uint gl, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p19_tex_vk_kept_sums(int* names);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_vk_park_synthetic(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_vk_seat_synthetic(uint gl, uint imageId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_vk_unpark_synthetic(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_forget(uint gl, uint* outUnbindHandle, uint* outDestroyImage);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_has(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_resident(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_vk_bytes(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_get_meta(uint gl, RustVkTexEntryMetaPod* outMeta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_mark_drawn(uint gl, byte hasDev, long frame, uint* outImageId, uint* outHandle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_vk_mark_held(uint gl, long frame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_vk_resident_image(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_tex_vk_sampler_id_of(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_is_wanted(uint gl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_set_gen_mips_parked(uint gl, uint* outImageId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_clone_entry(
        uint srcGl, uint dstGl, uint handle, uint samplerId, RustVkSamplerDescPod* sampler,
        uint* outOldHandle, uint* outOldImage);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p19_tex_vk_note_refusal();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p19_tex_vk_select_evict(long bytesNeeded, long idleBefore);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_vk_copy_evict_candidates(RustVkEvictCandidatePod* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_commit_evict(uint* gls, nuint n, long frame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_vk_parked_len();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p19_tex_vk_copy_due_restores(long frame, RustVkTexEntryMetaPod* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_tex_vk_commit_restore(uint gl, uint imageId, uint handle, long frame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p19_tex_vk_defer_restore(uint gl, long nextRetryAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_tex_vk_stats_snap(RustVkTexStatsSnap* outSnap);

    // =======================================================================
    // 4. Managed Wrappers — OwnedTextures
    // =======================================================================

    internal static void P19TexConfigureBoot(
        bool armed, bool bcnWanted, int transBudget, int budgetCfgMb, bool single, int texDelete, bool handleDrop)
        => cxrs_p19_tex_configure_boot(
            armed ? (byte)1 : (byte)0, bcnWanted ? (byte)1 : (byte)0, transBudget, budgetCfgMb,
            single ? (byte)1 : (byte)0, texDelete, handleDrop ? (byte)1 : (byte)0);

    internal static bool P19TexIsArmed() => cxrs_p19_tex_is_armed() != 0;
    internal static bool P19TexSetArmed(bool on) => cxrs_p19_tex_set_armed(on ? (byte)1 : (byte)0) != 0;
    internal static bool P19TexIsSingle() => cxrs_p19_tex_is_single() != 0;
    internal static bool P19TexIsOwned(int name) => cxrs_p19_tex_is_owned(name) != 0;

    internal static RustOwnedDrawOut P19TexDraw(int engineTid)
    {
        RustOwnedDrawOut o = default;
        cxrs_p19_tex_draw(engineTid, &o);
        return o;
    }

    internal static RustOwnedReplaceOut P19TexReplace(ulong key, int etid, uint owned, long bytes, bool preserveIdle)
    {
        RustOwnedReplaceOut o = default;
        cxrs_p19_tex_replace(key, etid, owned, bytes, preserveIdle ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static bool P19TexFreshName(uint name) => cxrs_p19_tex_fresh_name(name) != 0;
    internal static void P19TexForget(uint name) => cxrs_p19_tex_forget(name);
    internal static void P19TexMarkSingleAdopt(uint oldEtid, uint newDst, bool onVulkan)
        => cxrs_p19_tex_mark_single_adopt(oldEtid, newDst, onVulkan ? (byte)1 : (byte)0);
    internal static bool P19TexIsEngineHeld(uint name) => cxrs_p19_tex_is_engine_held(name) != 0;
    internal static void P19TexSetStat(uint owned, bool hasStat, float holes, float graded)
        => cxrs_p19_tex_set_stat(owned, hasStat ? (byte)1 : (byte)0, holes, graded);

    internal static bool P19TexTryStat(int tid, out RustOwnedTexStatPod stat)
    {
        RustOwnedTexStatPod s = default;
        bool ok = cxrs_p19_tex_try_stat(tid, &s) != 0;
        stat = s;
        return ok;
    }

    internal static RustOwnedFilterRetireOut P19TexFilterRetire(
        uint* names, uint n, bool onVulkan, uint* passOut, uint passCap, uint* scrubOut, uint scrubCap)
    {
        RustOwnedFilterRetireOut o = default;
        cxrs_p19_tex_filter_retire(names, n, onVulkan ? (byte)1 : (byte)0, passOut, passCap, scrubOut, scrubCap, &o);
        return o;
    }

    internal static void P19TexRetire(uint* names, uint n, bool onVulkan)
        => cxrs_p19_tex_retire(names, n, onVulkan ? (byte)1 : (byte)0);

    internal static uint P19TexEvict(long externalBudget) => cxrs_p19_tex_evict(externalBudget);
    internal static uint P19TexEvictIfDue(long externalBudget) => cxrs_p19_tex_evict_if_due(externalBudget);

    internal static RustOwnedDropHandlesCountsOut P19TexPrepareDropHandles()
    {
        RustOwnedDropHandlesCountsOut o = default;
        cxrs_p19_tex_prepare_drop_handles(&o);
        return o;
    }

    internal static void P19TexCopyDropHandles(Span<uint> pendingOut, Span<uint> handlesOut, Span<uint> forgetOut)
    {
        fixed (uint* p = pendingOut)
        fixed (uint* h = handlesOut)
        fixed (uint* f = forgetOut)
            cxrs_p19_tex_copy_drop_handles(p, (nuint)pendingOut.Length, h, (nuint)handlesOut.Length, f, (nuint)forgetOut.Length);
    }

    internal static RustOwnedDrainCountsOut P19TexDrainAdvance()
    {
        RustOwnedDrainCountsOut o = default;
        cxrs_p19_tex_drain_advance(&o);
        return o;
    }

    internal static void P19TexCopyDrainDue(Span<uint> dueOut, Span<uint> dueVkOut)
    {
        fixed (uint* d = dueOut)
        fixed (uint* v = dueVkOut)
            cxrs_p19_tex_copy_drain_due(d, (nuint)dueOut.Length, v, (nuint)dueVkOut.Length);
    }

    internal static void P19TexModuleUnloaded() => cxrs_p19_tex_module_unloaded();
    internal static void P19TexContextLost() => cxrs_p19_tex_context_lost();
    internal static int P19TexDripTick() => cxrs_p19_tex_drip_tick();
    internal static int P19TexGetDripFrame() => cxrs_p19_tex_get_drip_frame();
    internal static void P19TexSetDripFrame(int frame) => cxrs_p19_tex_set_drip_frame(frame);
    internal static long P19TexGetRetired() => cxrs_p19_tex_get_retired();
    internal static void P19TexSetRetired(long val) => cxrs_p19_tex_set_retired(val);
    internal static bool P19TexHighWaterCheck() => cxrs_p19_tex_high_water_check() != 0;

    internal static RustOwnedStatsSnap P19TexGetStatsSnap()
    {
        RustOwnedStatsSnap s = default;
        cxrs_p19_tex_get_stats_snap(&s);
        return s;
    }

    internal static long P19TexGetBudgetOverride() => cxrs_p19_tex_get_budget_override();
    internal static void P19TexSetBudgetOverride(long bytes) => cxrs_p19_tex_set_budget_override(bytes);
    internal static int P19TexGetBudgetCfgMb() => cxrs_p19_tex_get_budget_cfg_mb();
    internal static void P19TexSetBudgetCfgMb(int mb) => cxrs_p19_tex_set_budget_cfg_mb(mb);
    internal static int P19TexGetTexDelete() => cxrs_p19_tex_get_tex_delete();
    internal static bool P19TexNoteDeleteDisabled() => cxrs_p19_tex_note_delete_disabled() != 0;

    internal static void P19TexNoteDdsFmtResult(bool ok, out long uploads, out long failed)
    {
        long u = 0, f = 0;
        cxrs_p19_tex_note_dds_fmt_result(ok ? (byte)1 : (byte)0, &u, &f);
        uploads = u; failed = f;
    }

    // ---- Warm Metadata, Borrow, StandIn, PLT, Transcode, Census ----

    internal static void P19TexMetaSet(ulong k0, in RustOwnedTexMetaPod meta)
    {
        RustOwnedTexMetaPod m = meta;
        cxrs_p19_tex_meta_set(k0, &m);
    }

    internal static void P19TexMetaRemove(ulong k0) => cxrs_p19_tex_meta_remove(k0);
    internal static void P19TexMetaClear() => cxrs_p19_tex_meta_clear();
    internal static int P19TexMetaCount() => cxrs_p19_tex_meta_count();

    internal static bool P19TexMetaCheckWarm(
        ulong k0, ushort nowRt, uint nowR0, uint nowR1, uint nowR2, uint nowR3, out RustOwnedTexMetaPod meta)
    {
        RustOwnedTexMetaPod m = default;
        bool ok = cxrs_p19_tex_meta_check_warm(k0, nowRt, nowR0, nowR1, nowR2, nowR3, &m) != 0;
        meta = m;
        return ok;
    }

    internal static bool P19TexCaptureCheckCells(uint* cells, int n)
        => n > 0 && cxrs_p19_tex_capture_check_cells(cells, (nuint)n) != 0;

    internal static int P19TexWarmResolveCells(ulong k0, int nx, int ny, Span<uint> outNames)
    {
        fixed (uint* p = outNames)
            return cxrs_p19_tex_warm_resolve_cells(k0, nx, ny, p, (nuint)outNames.Length);
    }

    internal static void P19TexWarmCommitCells(ulong k0, ReadOnlySpan<uint> names)
    {
        fixed (uint* p = names)
            cxrs_p19_tex_warm_commit_cells(k0, p, (nuint)names.Length);
    }

    internal static void P19TexRecordCacheMiss() => cxrs_p19_tex_record_cache_miss();
    internal static void P19TexBorrowDeclined(int etid, byte why) => cxrs_p19_tex_borrow_declined(etid, why);
    internal static void P19TexBorrowForget(int tid) => cxrs_p19_tex_borrow_forget(tid);
    internal static bool P19TexBorrowAdd(int tid) => cxrs_p19_tex_borrow_add(tid) != 0;
    internal static long P19TexBorrowCount(int kind) => cxrs_p19_tex_borrow_count(kind);
    internal static bool P19TexBorrowHasWhy(int etid) => cxrs_p19_tex_borrow_has_why(etid) != 0;
    internal static int P19TexBorrowPreCtx() => cxrs_p19_tex_borrow_pre_ctx();
    internal static bool P19TexBorrowRefreshed() => cxrs_p19_tex_borrow_refreshed() != 0;
    internal static void P19TexBorrowSetRefreshed(bool v) => cxrs_p19_tex_borrow_set_refreshed(v ? (byte)1 : (byte)0);
    internal static int P19TexBorrowMaxTex() => cxrs_p19_tex_borrow_max_tex();
    internal static void P19TexBorrowSetMaxTex(int v) => cxrs_p19_tex_borrow_set_max_tex(v);
    internal static long P19TexBorrowIncEmpty() => cxrs_p19_tex_borrow_inc_empty();
    internal static long P19TexBorrowIncCutoutChains() => cxrs_p19_tex_borrow_inc_cutout_chains();
    internal static void P19TexBorrowReset() => cxrs_p19_tex_borrow_reset();

    internal static int P19TexBorrowSnapshot(Span<long> counts, Span<long> scalars, Span<int> whyTids, Span<byte> whyKinds)
    {
        fixed (long* c = counts)
        fixed (long* s = scalars)
        fixed (int* t = whyTids)
        fixed (byte* k = whyKinds)
            return (int)cxrs_p19_tex_borrow_snapshot(c, s, t, k, (nuint)Math.Min(whyTids.Length, whyKinds.Length));
    }

    internal static void P19TexBorrowRestore(ReadOnlySpan<long> counts, ReadOnlySpan<long> scalars, ReadOnlySpan<int> whyTids, ReadOnlySpan<byte> whyKinds)
    {
        fixed (long* c = counts)
        fixed (long* s = scalars)
        fixed (int* t = whyTids)
        fixed (byte* k = whyKinds)
            cxrs_p19_tex_borrow_restore(c, s, t, k, (nuint)Math.Min(whyTids.Length, whyKinds.Length));
    }

    internal static void P19TexStandInGet(out uint white, out uint black)
    {
        uint w = 0, b = 0;
        cxrs_p19_tex_stand_in_get(&w, &b);
        white = w; black = b;
    }

    internal static void P19TexStandInSetWhite(uint t) => cxrs_p19_tex_stand_in_set_white(t);
    internal static void P19TexStandInSetBlack(uint t) => cxrs_p19_tex_stand_in_set_black(t);

    internal static bool P19TexPltOnReclear(out long forced)
    {
        long f = 0;
        bool log = cxrs_p19_tex_plt_on_reclear(&f) != 0;
        forced = f;
        return log;
    }

    internal static void P19TexPltGet(out long forced, out int diagLeft)
    {
        long f = 0; int d = 0;
        cxrs_p19_tex_plt_get(&f, &d);
        forced = f; diagLeft = d;
    }

    internal static void P19TexPltSet(long forced, int diagLeft) => cxrs_p19_tex_plt_set(forced, diagLeft);

    internal static RustOwnedTransSnap P19TexTransSnap()
    {
        RustOwnedTransSnap s = default;
        cxrs_p19_tex_trans_snap(&s);
        return s;
    }

    internal static bool P19TexTransEnqueue(ulong key, int w, int h, long pixelLen, out int ctx)
    {
        int c = 0;
        bool ok = cxrs_p19_tex_trans_enqueue(key, w, h, pixelLen, &c) != 0;
        ctx = c;
        return ok;
    }

    internal static void P19TexTransRelease(ulong key, int jobCtx, long pixelLen)
        => cxrs_p19_tex_trans_release(key, jobCtx, pixelLen);

    internal static bool P19TexTransCheckLive(ulong key, int jobCtx, uint srcOwned)
        => cxrs_p19_tex_trans_check_live(key, jobCtx, srcOwned) != 0;

    internal static void P19TexTransNoteStale() => cxrs_p19_tex_trans_note_stale();

    internal static bool P19TexTransNoteFail(out int fails)
    {
        int f = 0;
        bool disabled = cxrs_p19_tex_trans_note_fail(&f) != 0;
        fails = f;
        return disabled;
    }

    internal static void P19TexTransNoteDone(long rawBytes, long compressedBytes, bool chained)
        => cxrs_p19_tex_trans_note_done(rawBytes, compressedBytes, chained ? (byte)1 : (byte)0);

    internal static RustTranscodeDripStepOut P19TexTransDripStep(int spent, int budget, int stale, bool isLive)
    {
        RustTranscodeDripStepOut o = default;
        cxrs_p19_tex_trans_drip_step(spent, budget, stale, isLive ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static void P19TexCensusTally(bool bcn, long bytes, long transSaved, int gridN, int cell)
        => cxrs_p19_tex_census_tally(bcn ? (byte)1 : (byte)0, bytes, transSaved, gridN, cell);

    internal static bool P19TexCensusSettleCheck(out RustOwnedCensusSnap snap)
    {
        RustOwnedCensusSnap s = default;
        bool settled = cxrs_p19_tex_census_settle_check(&s) != 0;
        snap = s;
        return settled;
    }

    internal static RustOwnedCensusSnap P19TexCensusGet()
    {
        RustOwnedCensusSnap s = default;
        cxrs_p19_tex_census_get(&s);
        return s;
    }

    internal static void P19TexCensusSet(in RustOwnedCensusSnap snap)
    {
        RustOwnedCensusSnap s = snap;
        cxrs_p19_tex_census_set(&s);
    }

    // ---- Table Adapter Wrappers ----

    internal static int P19TexResLen() => (int)cxrs_p19_tex_res_len();
    internal static void P19TexResClear() => cxrs_p19_tex_res_clear();
    internal static bool P19TexResContains(ulong key) => cxrs_p19_tex_res_contains(key) != 0;
    internal static bool P19TexResGet(ulong key, out RustOwnedResEntryPod entry)
    {
        RustOwnedResEntryPod e = default;
        bool ok = cxrs_p19_tex_res_get(key, &e) != 0;
        entry = e;
        return ok;
    }
    internal static void P19TexResSet(in RustOwnedResEntryPod entry)
    {
        RustOwnedResEntryPod e = entry;
        cxrs_p19_tex_res_set(&e);
    }
    internal static int P19TexResCopyAll(Span<RustOwnedResEntryPod> dst)
    {
        fixed (RustOwnedResEntryPod* p = dst) return (int)cxrs_p19_tex_res_copy_all(p, (nuint)dst.Length);
    }

    internal static int P19TexIndexLen() => (int)cxrs_p19_tex_index_len();
    internal static void P19TexIndexClear() => cxrs_p19_tex_index_clear();
    internal static bool P19TexIndexContains(int etid) => cxrs_p19_tex_index_contains(etid) != 0;
    internal static bool P19TexIndexGet(int etid, out ulong key)
    {
        ulong k = 0;
        bool ok = cxrs_p19_tex_index_get(etid, &k) != 0;
        key = k;
        return ok;
    }
    internal static void P19TexIndexSet(int etid, ulong key) => cxrs_p19_tex_index_set(etid, key);
    internal static int P19TexIndexCopyAll(Span<RustOwnedIndexEntryPod> dst)
    {
        fixed (RustOwnedIndexEntryPod* p = dst) return (int)cxrs_p19_tex_index_copy_all(p, (nuint)dst.Length);
    }

    internal static int P19TexOwnedSetLen() => (int)cxrs_p19_tex_owned_set_len();
    internal static void P19TexOwnedSetClear() => cxrs_p19_tex_owned_set_clear();
    internal static bool P19TexOwnedSetAdd(uint name) => cxrs_p19_tex_owned_set_add(name) != 0;
    internal static int P19TexOwnedSetCopyAll(Span<uint> dst)
    {
        fixed (uint* p = dst) return (int)cxrs_p19_tex_owned_set_copy_all(p, (nuint)dst.Length);
    }

    internal static int P19TexBorrowedLen() => (int)cxrs_p19_tex_borrowed_len();
    internal static void P19TexBorrowedClear() => cxrs_p19_tex_borrowed_clear();
    internal static int P19TexBorrowedCopyAll(Span<int> dst)
    {
        fixed (int* p = dst) return (int)cxrs_p19_tex_borrowed_copy_all(p, (nuint)dst.Length);
    }

    internal static int P19TexPendingLen() => (int)cxrs_p19_tex_pending_len();
    internal static uint P19TexPendingAt(int idx) => idx < 0 ? 0 : cxrs_p19_tex_pending_at((nuint)idx);
    internal static void P19TexPendingRemoveRange(int start, int count)
    {
        if (start >= 0 && count > 0) cxrs_p19_tex_pending_remove_range((nuint)start, (nuint)count);
    }

    internal static int P19TexPendingHandlesLen() => (int)cxrs_p19_tex_pending_handles_len();
    internal static bool P19TexPendingHandlesContains(uint name) => cxrs_p19_tex_pending_handles_contains(name) != 0;
    internal static void P19TexPendingHandlesRemove(uint name) => cxrs_p19_tex_pending_handles_remove(name);

    internal static void P19TexBytesStateGet(out long total, out long idle, out bool evictDue, out bool flushAll)
    {
        long t = 0, i = 0; byte ev = 0, fl = 0;
        cxrs_p19_tex_bytes_state_get(&t, &i, &ev, &fl);
        total = t; idle = i; evictDue = ev != 0; flushAll = fl != 0;
    }

    internal static void P19TexBytesStateSet(long total, long idle, bool evictDue, bool flushAll)
        => cxrs_p19_tex_bytes_state_set(total, idle, evictDue ? (byte)1 : (byte)0, flushAll ? (byte)1 : (byte)0);

    internal static int P19TexMetaCopyAll(Span<ulong> keysOut, Span<RustOwnedTexMetaPod> metasOut)
    {
        fixed (ulong* kp = keysOut)
        fixed (RustOwnedTexMetaPod* mp = metasOut)
            return (int)cxrs_p19_tex_meta_copy_all(kp, mp, (nuint)Math.Min(keysOut.Length, metasOut.Length));
    }

    // =======================================================================
    // 5. Managed Wrappers — Pure Core, DDS, TexLoad, Raster, VkTextures
    // =======================================================================

    internal static ulong P19TexContentKey(byte* name, int nameLen, int* schemes, int schemeLen, uint cell)
        => cxrs_p19_tex_content_key(name, (nuint)Math.Max(0, nameLen), schemes, (nuint)Math.Max(0, schemeLen), cell);

    internal static ulong P19TexPlainKey(string resref)
    {
        if (string.IsNullOrEmpty(resref))
            return cxrs_p19_tex_content_key(null, 0, null, 0, 0);
        int n = resref.Length;
        Span<byte> buf = n <= 64 ? stackalloc byte[n] : new byte[n];
        for (int i = 0; i < n; i++) buf[i] = (byte)resref[i];
        fixed (byte* p = buf)
            return cxrs_p19_tex_content_key(p, (nuint)n, null, 0, 0);
    }

    internal static bool P19TexValidateGridCell(int nx, int ny, int cell) => cxrs_p19_tex_validate_grid_cell(nx, ny, cell) != 0;
    internal static uint P19TexDdsEngineFormat(int fi) => cxrs_p19_tex_dds_engine_format(fi);
    internal static byte P19TexDdsUploadable(byte fmt, bool ownsUploads, int probedMask)
        => cxrs_p19_tex_dds_uploadable(fmt, ownsUploads ? (byte)1 : (byte)0, probedMask);
    internal static long P19TexDdsLevelSize(int w, int h, int channels) => cxrs_p19_tex_dds_level_size(w, h, channels);
    internal static long P19TexDdsChainBytes(int w, int h, int levels, int channels) => cxrs_p19_tex_dds_chain_bytes(w, h, levels, channels);
    internal static long P19TexDdsPrepareAllocSize(long chainBytes, int prefixBytes) => cxrs_p19_tex_dds_prepare_alloc_size(chainBytes, prefixBytes);
    internal static long P19TexDdsBeyondCopyBytes(
        bool forUnpack, int faces, long chainBytes, long faceStride, int level0, int dataOffset, int rawLen, int prefixBytes)
        => rawLen < 0 ? 0 : cxrs_p19_tex_dds_beyond_copy_bytes(
            forUnpack ? (byte)1 : (byte)0, faces, chainBytes, faceStride, level0, dataOffset, (nuint)rawLen, prefixBytes);

    internal static RustOwnedSamplerPod P19TexEngineSampler(int clamp, bool linear, bool mip)
    {
        RustOwnedSamplerPod s = default;
        cxrs_p19_tex_engine_sampler(clamp, linear ? (byte)1 : (byte)0, mip ? (byte)1 : (byte)0, &s);
        return s;
    }

    internal static int P19TexEngineLevels(int w, int h) => cxrs_p19_tex_engine_levels(w, h);
    internal static bool P19TexRawBppValid(int bpp) => cxrs_p19_tex_raw_bpp_valid(bpp) != 0;

    internal static RustUploadCellCheckOut P19TexValidateUploadRawCell(
        int w, int h, int nx, int ny, int cell, int bpp, int maxTex, bool mip)
    {
        RustUploadCellCheckOut o = default;
        cxrs_p19_tex_validate_upload_raw_cell(w, h, nx, ny, cell, bpp, maxTex, mip ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static long P19TexValidateRasterChain(int w, int h, int levels, int level0Len, long chainBytes)
        => level0Len < 0 ? 0 : cxrs_p19_tex_validate_raster_chain(w, h, levels, (nuint)level0Len, chainBytes);

    internal static int P19TexValidateSolidBytes(int w, int h, int maxTex)
        => cxrs_p19_tex_validate_solid_bytes(w, h, maxTex);

    internal static int P19TexLoadPickFormat(int k0, int k1, int k2, int k3) => cxrs_p19_tex_load_pick_format(k0, k1, k2, k3);
    internal static bool P19TexLoadPngBeatsWinner(ushort winRt, int winKind, uint winR2, int pngKind, uint pngR2)
        => cxrs_p19_tex_load_png_beats_winner(winRt, winKind, winR2, pngKind, pngR2) != 0;
    internal static int P19TexLoadMapReservation(int stored, int budget) => cxrs_p19_tex_load_map_reservation(stored, budget);
    internal static bool P19TexLoadMapFitsDds(int faces, long chainBytes, int limit, int prefixBytes)
        => cxrs_p19_tex_load_map_fits_dds(faces, chainBytes, limit, prefixBytes) != 0;
    internal static bool P19TexLoadMapFitsTga(int w, int h, int px, int limit)
        => cxrs_p19_tex_load_map_fits_tga(w, h, px, limit) != 0;
    internal static bool P19TexLoadPreviewEligible(byte kind, bool compressed, int storedSize, int side)
        => cxrs_p19_tex_load_preview_eligible(kind, compressed ? (byte)1 : (byte)0, storedSize, side) != 0;
    internal static int P19TexLoadValidateReadWindow(long fileLen, long offset, int storedSize)
        => cxrs_p19_tex_load_validate_read_window(fileLen, offset, storedSize);
    internal static int P19TexLoadRasterTagOffset(int w, int h, int bpp)
        => cxrs_p19_tex_load_raster_tag_offset(w, h, bpp);
    internal static long P19TexLoadPublishBytes(bool isTga, long tgaBytes, int prefixBytes, long chainBytes)
        => cxrs_p19_tex_load_publish_bytes(isTga ? (byte)1 : (byte)0, tgaBytes, prefixBytes, chainBytes);
    internal static byte P19TexLoadShouldSweep(long held, int count, long drip)
        => cxrs_p19_tex_load_should_sweep(held, count, drip);
    internal static bool P19TexLoadEntryExpired(bool overBudget, long drip, long entryDrip)
        => cxrs_p19_tex_load_entry_expired(overBudget ? (byte)1 : (byte)0, drip, entryDrip) != 0;

    internal static RustRasterForcedCheckOut P19TexRasterValidateForcedUnpack(
        int container, byte fmt, int dw, int dh, bool parsed, bool cube, int parsedFaces,
        long faceStride, int level0Hdr, int engSz)
    {
        RustRasterForcedCheckOut o = default;
        cxrs_p19_tex_raster_validate_forced_unpack(
            container, fmt, dw, dh, parsed ? (byte)1 : (byte)0, cube ? (byte)1 : (byte)0,
            parsedFaces, faceStride, level0Hdr, engSz, &o);
        return o;
    }

    // ---- DdsReader.Formats Host Wrappers ----

    internal static void P19TexDdsAnswersPut(nint ptr, in RustDdsInfoPod info)
    {
        RustDdsInfoPod i = info;
        cxrs_p19_tex_dds_answers_put((nuint)ptr, &i);
    }

    internal static bool P19TexDdsAnswersLookup(nint ptr, out RustDdsInfoPod info)
    {
        RustDdsInfoPod i = default;
        bool ok = cxrs_p19_tex_dds_answers_lookup((nuint)ptr, &i) != 0;
        info = i;
        return ok;
    }

    internal static void P19TexDdsAnswersRemove(nint ptr) => cxrs_p19_tex_dds_answers_remove((nuint)ptr);

    internal static bool P19TexDdsProbeOnce(out int mask)
    {
        int m = 0;
        bool probedNow = cxrs_p19_tex_dds_probe_once(&m) != 0;
        mask = m;
        return probedNow;
    }

    internal static int P19TexDdsProbedMask() => cxrs_p19_tex_dds_probed_mask();

    internal static void P19TexDdsNoteBeyond(bool accepted, out long beyond, out long refused)
    {
        long b = 0, r = 0;
        cxrs_p19_tex_dds_note_beyond(accepted ? (byte)1 : (byte)0, &b, &r);
        beyond = b; refused = r;
    }

    internal static void P19TexDdsBeyondCounts(out long beyond, out long refused)
    {
        long b = 0, r = 0;
        cxrs_p19_tex_dds_beyond_counts(&b, &r);
        beyond = b; refused = r;
    }

    // ---- VkTextures Host & Pure Core Wrappers ----

    internal static void P19TexVkAttachDevice() => cxrs_p19_tex_vk_attach_device();
    internal static uint P19TexVkAllocName() => cxrs_p19_tex_vk_alloc_name();
    internal static ulong P19TexVkHandleOf(uint gl) => cxrs_p19_tex_vk_handle_of(gl);
    internal static uint P19TexVkGlOfHandle(ulong handle) => cxrs_p19_tex_vk_gl_of_handle(handle);
    internal static long P19TexVkAlignLevel(long n) => cxrs_p19_tex_vk_align_level(n);
    internal static byte P19TexVkCompressedFormat(uint glFmt) => cxrs_p19_tex_vk_compressed_format(glFmt);

    internal static RustVkSamplerDescPod P19TexVkTranslateSampler(int min, int mag, int wrapS, int wrapT, float aniso)
    {
        RustVkSamplerDescPod s = default;
        cxrs_p19_tex_vk_translate_sampler(min, mag, wrapS, wrapT, aniso, &s);
        return s;
    }

    internal static int P19TexVkPackStride(int channels, bool nibbles, out byte vkFmt)
    {
        byte f = 0;
        int px = cxrs_p19_tex_vk_pack_stride(channels, nibbles ? (byte)1 : (byte)0, &f);
        vkFmt = f;
        return px;
    }

    internal static RustPackCheckOut P19TexVkValidatePack(
        int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, bool hasSrc, int srcLen, int dstLen)
    {
        RustPackCheckOut o = default;
        if (srcLen < 0 || dstLen < 0) return o;
        cxrs_p19_tex_vk_validate_pack(
            rowPixels, x0, y0, w, h, channels, nibbles ? (byte)1 : (byte)0,
            hasSrc ? (byte)1 : (byte)0, (nuint)srcLen, (nuint)dstLen, &o);
        return o;
    }

    internal static byte P19TexVkPackCell(
        ReadOnlySpan<byte> src, int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, Span<byte> dst)
    {
        fixed (byte* sp = src)
        fixed (byte* dp = dst)
            return cxrs_p19_tex_vk_pack_cell(
                sp, (nuint)src.Length, rowPixels, x0, y0, w, h, channels,
                nibbles ? (byte)1 : (byte)0, dp, (nuint)dst.Length);
    }

    internal static void P19TexVkSeat(in RustVkTexEntryMetaPod entry, bool mutated, bool countMirrored)
    {
        RustVkTexEntryMetaPod e = entry;
        cxrs_p19_tex_vk_seat(&e, mutated ? (byte)1 : (byte)0, countMirrored ? (byte)1 : (byte)0);
    }

    /// <summary>The entry waits for room under what the log calls it; <see cref="P19TexVkKeepLevel"/> gives its texels.</summary>
    internal static void P19TexVkPark(in RustVkTexEntryMetaPod entry, bool countRefusal, string label)
    {
        RustVkTexEntryMetaPod e = entry;
        byte[] utf8 = System.Text.Encoding.UTF8.GetBytes(label);
        fixed (byte* l = utf8) cxrs_p19_tex_vk_park(&e, countRefusal ? (byte)1 : (byte)0, l, (nuint)utf8.Length);
    }

    /// <summary>A copy of one level is kept until <paramref name="gl"/> has room; false when it does not wait or there is no memory.</summary>
    internal static bool P19TexVkKeepLevel(uint gl, int level, ReadOnlySpan<byte> texels)
    {
        fixed (byte* p = texels) return cxrs_p19_tex_vk_keep_level(gl, level, p, (nuint)texels.Length) != 0;
    }

    /// <summary>Where an eviction reads one level of a victim into, good until <see cref="P19TexVkCommitEvict"/>; 0 without memory for it.</summary>
    internal static nint P19TexVkEvictLevel(uint gl, int mips, int level, long bytes)
        => (nint)cxrs_p19_tex_vk_evict_level(gl, mips, level, bytes);

    /// <summary>One level kept for <paramref name="gl"/>, good until it goes back or its name dies; empty when it never came.</summary>
    internal static ReadOnlySpan<byte> P19TexVkKeptLevel(uint gl, int level)
    {
        nuint n;
        byte* p = cxrs_p19_tex_vk_kept_level(gl, level, &n);
        return Native.Bytes((nint)p, checked((int)n));
    }

    /// <summary>What the log calls a texture that waits; null when no texels are kept for it.</summary>
    internal static string? P19TexVkKeptLabel(uint gl)
    {
        byte* b = stackalloc byte[256];
        int n = cxrs_p19_tex_vk_kept_label(gl, b, 256);
        return n < 0 ? null : n == 0 ? $"owned {gl}" : System.Text.Encoding.UTF8.GetString(b, n);
    }

    /// <summary>The bytes kept for all that wait, and under how many names.</summary>
    internal static (long Bytes, int Names) P19TexVkKeptSums()
    {
        int names;
        long bytes = cxrs_p19_tex_vk_kept_sums(&names);
        return (bytes, names);
    }

    internal static void P19TexVkParkSynthetic(uint gl) => cxrs_p19_tex_vk_park_synthetic(gl);
    internal static void P19TexVkSeatSynthetic(uint gl, uint imageId) => cxrs_p19_tex_vk_seat_synthetic(gl, imageId);
    internal static void P19TexVkUnparkSynthetic(uint gl) => cxrs_p19_tex_vk_unpark_synthetic(gl);

    internal static bool P19TexVkForget(uint gl, out uint unbindHandle, out uint destroyImage)
    {
        uint h = 0, img = 0;
        bool found = cxrs_p19_tex_vk_forget(gl, &h, &img) != 0;
        unbindHandle = h; destroyImage = img;
        return found;
    }

    internal static bool P19TexVkHas(uint gl) => cxrs_p19_tex_vk_has(gl) != 0;
    internal static bool P19TexVkResident(uint gl) => cxrs_p19_tex_vk_resident(gl) != 0;
    internal static long P19TexVkBytes(uint gl) => cxrs_p19_tex_vk_bytes(gl);

    internal static bool P19TexVkGetMeta(uint gl, out RustVkTexEntryMetaPod meta)
    {
        RustVkTexEntryMetaPod m = default;
        bool ok = cxrs_p19_tex_vk_get_meta(gl, &m) != 0;
        meta = m;
        return ok;
    }

    internal static bool P19TexVkMarkDrawn(uint gl, bool hasDev, long frame, out uint imageId, out uint handle)
    {
        uint img = 0, h = 0;
        bool found = cxrs_p19_tex_vk_mark_drawn(gl, hasDev ? (byte)1 : (byte)0, frame, &img, &h) != 0;
        imageId = img; handle = h;
        return found;
    }

    internal static void P19TexVkMarkHeld(uint gl, long frame) => cxrs_p19_tex_vk_mark_held(gl, frame);
    internal static uint P19TexVkResidentImage(uint gl) => cxrs_p19_tex_vk_resident_image(gl);
    internal static uint P19TexVkSamplerIdOf(uint gl) => cxrs_p19_tex_vk_sampler_id_of(gl);
    internal static bool P19TexVkIsWanted(uint gl) => cxrs_p19_tex_vk_is_wanted(gl) != 0;

    internal static bool P19TexVkSetGenMipsParked(uint gl, out uint imageId)
    {
        uint img = 0;
        bool ok = cxrs_p19_tex_vk_set_gen_mips_parked(gl, &img) != 0;
        imageId = img;
        return ok;
    }

    internal static bool P19TexVkCloneEntry(
        uint srcGl, uint dstGl, uint handle, uint samplerId, in RustVkSamplerDescPod sampler,
        out uint oldHandle, out uint oldImage)
    {
        RustVkSamplerDescPod s = sampler;
        uint oh = 0, oi = 0;
        bool ok = cxrs_p19_tex_vk_clone_entry(srcGl, dstGl, handle, samplerId, &s, &oh, &oi) != 0;
        oldHandle = oh; oldImage = oi;
        return ok;
    }

    internal static long P19TexVkNoteRefusal() => cxrs_p19_tex_vk_note_refusal();
    internal static int P19TexVkSelectEvict(long bytesNeeded, long idleBefore)
        => (int)cxrs_p19_tex_vk_select_evict(bytesNeeded, idleBefore);

    internal static int P19TexVkCopyEvictCandidates(Span<RustVkEvictCandidatePod> dst)
    {
        fixed (RustVkEvictCandidatePod* p = dst)
            return (int)cxrs_p19_tex_vk_copy_evict_candidates(p, (nuint)dst.Length);
    }

    /// <summary>The eviction is over: the texels read of <paramref name="gls"/> are kept, any other victim's go.</summary>
    internal static void P19TexVkCommitEvict(ReadOnlySpan<uint> gls, long frame)
    {
        fixed (uint* p = gls)
            cxrs_p19_tex_vk_commit_evict(p, (nuint)gls.Length, frame);
    }

    internal static int P19TexVkParkedLen() => (int)cxrs_p19_tex_vk_parked_len();

    internal static int P19TexVkCopyDueRestores(long frame, Span<RustVkTexEntryMetaPod> dst)
    {
        fixed (RustVkTexEntryMetaPod* p = dst)
            return (int)cxrs_p19_tex_vk_copy_due_restores(frame, p, (nuint)dst.Length);
    }

    internal static bool P19TexVkCommitRestore(uint gl, uint imageId, uint handle, long frame)
        => cxrs_p19_tex_vk_commit_restore(gl, imageId, handle, frame) != 0;

    internal static void P19TexVkDeferRestore(uint gl, long nextRetryAt)
        => cxrs_p19_tex_vk_defer_restore(gl, nextRetryAt);

    internal static RustVkTexStatsSnap P19TexVkStatsSnap()
    {
        RustVkTexStatsSnap s = default;
        cxrs_p19_tex_vk_stats_snap(&s);
        return s;
    }
}
