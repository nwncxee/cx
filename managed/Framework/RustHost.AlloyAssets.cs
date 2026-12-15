using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Trimmed MDL line span matching <c>cx_core::alloy_assets_core::MdlLineSpan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMdlLineSpan
{
    public nuint Start;
    public nuint End;
    public nuint NextAt;
    public byte Dropped;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>MDL word span matching <c>cx_core::alloy_assets_core::MdlWordSpan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMdlWordSpan
{
    public nuint Start;
    public nuint End;
    public byte Found;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>MDL integer scan outcome matching <c>cx_core::alloy_assets_core::MdlIntScan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMdlIntScan
{
    public int Value;
    public byte Matched;
    private byte _p0, _p1, _p2;
    public nuint NextAt;
}

/// <summary>MDL array element cap outcome matching <c>cx_core::alloy_assets_core::MdlCapResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMdlCapResult
{
    public int Count;
    public byte Clamped;
    private byte _p0, _p1, _p2;
}

/// <summary>Parsed 160-bit NWSync pack key matching <c>cx_core::alloy_assets_core::NwSyncPackKey</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaNwSyncPackKey
{
    public ulong A;
    public ulong B;
    public uint C;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

/// <summary>Validated NSYC + zstd framing header matching <c>cx_core::alloy_assets_core::NsycFrameInfo</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaNsycFrameInfo
{
    public byte Err;
    private byte _p0, _p1, _p2;
    public uint Magic;
    public uint Version;
    public uint Provider;
    public uint PlainSize;
    public uint ZstdTag;
    public uint ZstdDict;
    public nuint FrameOffset;
    public nuint FrameLen;
}

/// <summary>One step of a SQLite rowid lookup matching <c>cx_core::alloy::assets::SqlitePageStep</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaSqlitePageStep
{
    public uint Kind;
    public uint Page;
    public uint Pages;
}

/// <summary>Parsed <c>.mtr</c> extra texture line matching <c>cx_core::alloy_assets_core::MtrExtraSlotParse</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMtrExtraSlotParse
{
    public byte Matched;
    public byte SlotIdx;
    private byte _p0, _p1;
    public uint SlotNum;
    public nuint NameStart;
    public nuint NameLen;
}

/// <summary>Parsed <c>.mtr</c> CX parameter line matching <c>cx_core::alloy_assets_core::MtrParamParse</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaMtrParamParse
{
    public byte Kind;
    private byte _p0, _p1, _p2;
    public int Value;
}

/// <summary>PLT validation outcome matching <c>cx_core::alloy_assets_core::RasterPltCheck</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaRasterPltCheck
{
    public byte Ok;
    public byte Err;
    private byte _p0, _p1;
    public int PixelCount;
    public int PaletteBytes;
    public int BadLayerIdx;
    public int BadRow;
    private int _pad2;
}

/// <summary>Static-placeable shape match matching <c>cx_core::alloy_assets_core::ObjShapeResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaObjShapeResult
{
    public byte Ok;
    private byte _p0, _p1, _p2;
    public uint Rec0;
    public uint Count;
    private uint _pad2;
}

/// <summary>Static-placeable read-ahead state matching <c>cx_core::alloy_assets_core::ObjBlockState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaObjBlockState
{
    public uint Rec0;
    public uint Count;
    public int Stride;
    public int AppearanceAt;
    public int Seen;
    public byte Peeked;
    public byte BlockOff;
    private byte _p0, _p1;
    public int Stood;
}

/// <summary>Tile walk outcome matching <c>cx_core::alloy_assets_core::TileWalkOutcome</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaTileWalkOutcome
{
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
    public ulong Fold;
}

/// <summary>Tile read-ahead state matching <c>cx_core::alloy_assets_core::TileBlockState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AaTileBlockState
{
    public int Total;
    public int Seen;
    public byte Peeked;
    public byte BlockOff;
    private byte _p0, _p1;
    public int Stood;
}

/// <summary>
/// Phase 17 Slice 1 managed-to-Rust bridge for untrusted Alloy asset parsers, validators,
/// NWSync framing, MaterialExtraSlots table, RasterReader checks, and ModelLoad.{Objects,Tiles}
/// (<c>rust/cx_ffi/src/alloy_assets_p17.rs</c>).
/// </summary>
public static unsafe partial class RustHost
{
    // ---- Constants mirroring cx_core::alloy_assets_core ----

    internal const byte P17AaNwSyncDbNone = 0;
    internal const byte P17AaNwSyncDbMeta = 1;
    internal const byte P17AaNwSyncDbShard = 2;

    internal const byte P17AaNsycErrOk = 0;
    internal const byte P17AaNsycErrShort = 1;
    internal const byte P17AaNsycErrHeader = 2;
    internal const byte P17AaNsycErrProvider = 3;
    internal const byte P17AaNsycErrPlainSize = 4;
    internal const byte P17AaNsycErrZstdSub = 5;
    internal const byte P17AaNsycErrEmptyFrame = 6;

    internal const byte P17AaRasterPostOk = 0;
    internal const byte P17AaRasterPostNoPixels = 1;
    internal const byte P17AaRasterPostIdOverrun = 2;

    internal const byte P17AaRasterPrepOk = 0;
    internal const byte P17AaRasterPrepNotPixels = 1;
    internal const byte P17AaRasterPrepBeyondNotOwned = 2;
    internal const byte P17AaRasterPrepBadPx = 3;
    internal const byte P17AaRasterPrepEmptyOrOverflow = 4;

    internal const byte P17AaRasterPltOk = 0;
    internal const byte P17AaRasterPltBadDims = 1;
    internal const byte P17AaRasterPltBadLayers = 2;
    internal const byte P17AaRasterPltNegRow = 3;
    internal const byte P17AaRasterPltRowOob = 4;

    internal const byte P17AaTrackMismatch = 0;
    internal const byte P17AaTrackContinue = 1;
    internal const byte P17AaTrackComplete = 2;

    // ---- 1. MdlTokens / MdlAscii / MdlPost (`cxrs_p17_aa_mdl_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_is_sep(byte c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_is_space(byte c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_cstr_len(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_next_line(byte* ptr, nuint len, nuint at, RustP17AaMdlLineSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_first_word_end(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_skip_blanks(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_eq_ascii_icase(byte* aPtr, nuint aLen, byte* bPtr, nuint bLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_starts_with_exact(byte* sPtr, nuint sLen, byte* pPtr, nuint pLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_scan_word(byte* ptr, nuint len, nuint at, RustP17AaMdlWordSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_word_at(byte* ptr, nuint len, int idx, RustP17AaMdlWordSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_count_words(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_scan_int(byte* ptr, nuint len, nuint at, int oldVal, RustP17AaMdlIntScan* outScan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_parse_int_or_bool(byte* ptr, nuint len, int oldVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_parse_bool(byte* ptr, nuint len, byte oldVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_float_prefix_end(byte* ptr, nuint len, nuint at);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_node_kind(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_model_type(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_classify_render_hint(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_classify_top_command(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_cap_elements(int declared, nuint remaining, int stride, byte isBlob, RustP17AaMdlCapResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_blob_slice_fits(nuint at, nuint dataLen, int count, int stride, nuint* outBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_track_fits(int ctlType, int columns, byte bezier, nuint keyCount, nuint valueCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mdl_break_parent_cycles(int* parents, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_prune_to_anim_root(
        int* parents, nuint len, int rootIdx, byte* outKeep, byte* outClearCtl, int* outRemap, nuint* outKept);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_reorder_children(
        int* children, nuint childLen, byte* isMesh, int* transHint, nuint nodeCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_build_touch_counts(
        int* v0, int* v1, int* v2, nuint faceCount, nuint verts, int* outAt, nuint outAtLen, nuint* outTotal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_build_touch_fill(
        int* v0, int* v1, int* v2, nuint faceCount, nuint verts, int* at, nuint atLen, int* outList, nuint listLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_purge_degenerate_faces(
        int* v0, int* v1, int* v2, nuint faceCount, int* outKeep, nuint outKeepCap, nuint* outKept);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_skin_bone_slot_index(int vertIdx, int slot, nuint boneIndicesLen, nuint* outIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_normalize_vec3(float x, float y, float z, float* outXyz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_mdl_derive_aabb_plane(float* c0Min, float* c0Max, float* c1Min, float* c1Max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mdl_axis_angle_to_quat(float x, float y, float z, float angle, float* outXyzw);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_aa_mdl_pack_color_rgb(float r, float g, float b);

    internal static bool P17AaMdlIsSep(byte c) => cxrs_p17_aa_mdl_is_sep(c) != 0;
    internal static bool P17AaMdlIsSpace(byte c) => cxrs_p17_aa_mdl_is_space(c) != 0;

    internal static int P17AaMdlCstrLen(ReadOnlySpan<byte> s)
    {
        fixed (byte* p = s) return (int)cxrs_p17_aa_mdl_cstr_len(p, (nuint)s.Length);
    }

    internal static RustP17AaMdlLineSpan P17AaMdlNextLine(ReadOnlySpan<byte> data, int at)
    {
        RustP17AaMdlLineSpan span = default;
        fixed (byte* p = data)
            _ = cxrs_p17_aa_mdl_next_line(p, (nuint)data.Length, at < 0 ? 0 : (nuint)at, &span);
        return span;
    }

    internal static Vector3 P17AaMdlNormalizeVec3(Vector3 v)
    {
        float* o = stackalloc float[3];
        _ = cxrs_p17_aa_mdl_normalize_vec3(v.X, v.Y, v.Z, o);
        return new Vector3(o[0], o[1], o[2]);
    }

    internal static uint P17AaMdlPackColorRgb(Vector3 c)
        => cxrs_p17_aa_mdl_pack_color_rgb(c.X, c.Y, c.Z);

    // ---- 2. NwSyncReader (`cxrs_p17_aa_nwsync_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_is_valid_sha1_hex(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_sha1_prefix_u64(byte* ptr, nuint len, ulong* outKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_parse_pack_key(byte* ptr, nuint len, RustP17AaNwSyncPackKey* outKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_nwsync_normalize_resref(byte* src, nuint srcLen, byte* dst, nuint dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_classify_sqlite_path(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_is_safe_rel_path(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_is_packable_restype(ushort restype, byte background);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_should_enqueue_pack(ushort restype, int blobLen, int maxRecordBytes, byte background);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_validate_nsyc_header(byte* ptr, nuint len, RustP17AaNsycFrameInfo* outInfo);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_aa_nwsync_effective_bg_cap(int overrideCap, byte hold);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_nwsync_is_sqlite_busy(int rc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_sqlite_page_layout(byte* header, nuint len, uint* outPageSize, uint* outUsable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_sqlite_rowid_step(
        byte* page, nuint len, uint pageNo, uint usable, long rowid, RustP17AaSqlitePageStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_aa_sqlite_overflow_run(byte* buf, nuint len, uint pageSize, uint first, uint* outNext);

    internal static bool P17AaNwSyncIsValidSha1Hex(ReadOnlySpan<byte> sha)
    {
        fixed (byte* p = sha) return cxrs_p17_aa_nwsync_is_valid_sha1_hex(p, (nuint)sha.Length) != 0;
    }

    internal static bool P17AaNwSyncIsValidSha1Hex(string? sha)
    {
        if (string.IsNullOrEmpty(sha) || sha.Length != 40) return false;
        Span<byte> buf = stackalloc byte[40];
        if (Encoding.ASCII.GetBytes(sha, buf) != 40) return false;
        return P17AaNwSyncIsValidSha1Hex(buf);
    }

    internal static bool P17AaNwSyncSha1PrefixU64(byte* sha, int len, out ulong key)
    {
        ulong k = 0;
        if (sha == null || len < 16) { key = 0; return false; }
        bool ok = cxrs_p17_aa_nwsync_sha1_prefix_u64(sha, (nuint)len, &k) != 0;
        key = k;
        return ok;
    }

    internal static bool P17AaNwSyncParsePackKey(byte* sha, int len, out RustP17AaNwSyncPackKey key)
    {
        RustP17AaNwSyncPackKey local = default;
        if (sha == null || len < 40) { key = default; return false; }
        bool ok = cxrs_p17_aa_nwsync_parse_pack_key(sha, (nuint)len, &local) != 0;
        key = local;
        return ok;
    }

    internal static int P17AaNwSyncNormalizeResref(ReadOnlySpan<byte> src, byte* dst, int dstCap)
    {
        if (dst == null || dstCap < 16) return 0;
        fixed (byte* sp = src)
            return (int)cxrs_p17_aa_nwsync_normalize_resref(sp, (nuint)src.Length, dst, (nuint)dstCap);
    }

    internal static byte P17AaNwSyncClassifySqlitePath(ReadOnlySpan<byte> path)
    {
        fixed (byte* p = path) return cxrs_p17_aa_nwsync_classify_sqlite_path(p, (nuint)path.Length);
    }

    internal static bool P17AaNwSyncIsSafeRelPath(ReadOnlySpan<byte> path)
    {
        fixed (byte* p = path) return cxrs_p17_aa_nwsync_is_safe_rel_path(p, (nuint)path.Length) != 0;
    }

    internal static bool P17AaNwSyncIsPackableResType(ushort restype, bool background)
        => cxrs_p17_aa_nwsync_is_packable_restype(restype, background ? (byte)1 : (byte)0) != 0;

    internal static bool P17AaNwSyncShouldEnqueuePack(ushort restype, int blobLen, int maxRecordBytes, bool background)
        => cxrs_p17_aa_nwsync_should_enqueue_pack(restype, blobLen, maxRecordBytes, background ? (byte)1 : (byte)0) != 0;

    internal static RustP17AaNsycFrameInfo P17AaNwSyncValidateNsycHeader(byte* blob, int len)
    {
        RustP17AaNsycFrameInfo info = default;
        if (blob == null || len < 0) { info.Err = P17AaNsycErrShort; return info; }
        _ = cxrs_p17_aa_nwsync_validate_nsyc_header(blob, (nuint)len, &info);
        return info;
    }

    internal static int P17AaNwSyncEffectiveBgCap(int overrideCap, bool hold)
        => cxrs_p17_aa_nwsync_effective_bg_cap(overrideCap, hold ? (byte)1 : (byte)0);

    internal static bool P17AaNwSyncIsSqliteBusy(int rc)
        => cxrs_p17_aa_nwsync_is_sqlite_busy(rc) != 0;

    /// <summary>The length of the header <see cref="P17AaSqlitePageLayout"/> reads.</summary>
    internal const int P17AaSqliteHeaderBytes = 100;
    internal const uint P17AaSqliteStepChild = 1, P17AaSqliteStepFound = 2;

    internal static bool P17AaSqlitePageLayout(ReadOnlySpan<byte> header, out uint pageSize, out uint usable)
    {
        uint ps = 0, us = 0;
        fixed (byte* p = header)
        {
            bool ok = cxrs_p17_aa_sqlite_page_layout(p, (nuint)header.Length, &ps, &us) != 0;
            pageSize = ps; usable = us;
            return ok;
        }
    }

    internal static RustP17AaSqlitePageStep P17AaSqliteRowidStep(ReadOnlySpan<byte> page, uint pageNo, uint usable, long rowid)
    {
        RustP17AaSqlitePageStep step = default;
        fixed (byte* p = page) _ = cxrs_p17_aa_sqlite_rowid_step(p, (nuint)page.Length, pageNo, usable, rowid, &step);
        return step;
    }

    internal static uint P17AaSqliteOverflowRun(ReadOnlySpan<byte> pages, uint pageSize, uint first, out uint next)
    {
        uint n = 0;
        fixed (byte* p = pages)
        {
            uint count = cxrs_p17_aa_sqlite_overflow_run(p, (nuint)pages.Length, pageSize, first, &n);
            next = n;
            return count;
        }
    }

    // ---- 3. MaterialExtraSlots (`cxrs_p17_aa_mtr_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_parse_extra_texture_line(byte* ptr, nuint len, RustP17AaMtrExtraSlotParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_parse_cx_parameter_line(byte* ptr, nuint len, RustP17AaMtrParamParse* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_slot_mask_add(ulong mask, uint slotNum, ulong* outMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_slot_mask_valid(ulong mask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_note(nuint shared, byte* linePtr, nuint lineLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mtr_texture(nuint shared, int slotNum);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_mtr_name(nuint shared, int slotNum, byte* outBuf, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_take_names(nuint shared, byte* outBuf, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_store_tex(nuint shared, nuint slotIdx, nuint tex, nuint* outOld);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_mtr_forget(nuint shared, nuint* outTex4, nuint outLen);

    internal static RustP17AaMtrExtraSlotParse P17AaMtrParseExtraTextureLine(ReadOnlySpan<byte> line)
    {
        RustP17AaMtrExtraSlotParse local = default;
        fixed (byte* p = line)
            _ = cxrs_p17_aa_mtr_parse_extra_texture_line(p, (nuint)line.Length, &local);
        return local;
    }

    internal static RustP17AaMtrParamParse P17AaMtrParseCxParameterLine(ReadOnlySpan<byte> line)
    {
        RustP17AaMtrParamParse local = default;
        fixed (byte* p = line)
            _ = cxrs_p17_aa_mtr_parse_cx_parameter_line(p, (nuint)line.Length, &local);
        return local;
    }

    internal static bool P17AaMtrSlotMaskAdd(ulong mask, uint slotNum, out ulong nextMask)
    {
        ulong next = mask;
        bool ok = cxrs_p17_aa_mtr_slot_mask_add(mask, slotNum, &next) != 0;
        nextMask = next;
        return ok;
    }

    internal static bool P17AaMtrSlotMaskValid(ulong mask)
        => cxrs_p17_aa_mtr_slot_mask_valid(mask) != 0;

    internal static bool P17AaMtrNote(IntPtr shared, ReadOnlySpan<byte> line)
    {
        if (shared == IntPtr.Zero) return false;
        fixed (byte* p = line)
            return cxrs_p17_aa_mtr_note(unchecked((nuint)(nint)shared), p, (nuint)line.Length) != 0;
    }

    internal static IntPtr P17AaMtrTexture(IntPtr shared, int slotNum)
    {
        if (shared == IntPtr.Zero) return IntPtr.Zero;
        return unchecked((IntPtr)(nint)cxrs_p17_aa_mtr_texture(unchecked((nuint)(nint)shared), slotNum));
    }

    internal static string P17AaMtrName(IntPtr shared, int slotNum)
    {
        if (shared == IntPtr.Zero) return "";
        byte* buf = stackalloc byte[32];
        int len = (int)cxrs_p17_aa_mtr_name(unchecked((nuint)(nint)shared), slotNum, buf, 32);
        if (len <= 0) return "";
        return Encoding.ASCII.GetString(buf, len > 32 ? 32 : len);
    }

    internal static bool P17AaMtrTakeNames(IntPtr shared, Span<byte> outFlatNames)
    {
        if (shared == IntPtr.Zero || outFlatNames.Length < 4 * 17) return false;
        fixed (byte* p = outFlatNames)
            return cxrs_p17_aa_mtr_take_names(unchecked((nuint)(nint)shared), p, (nuint)outFlatNames.Length) != 0;
    }

    internal static bool P17AaMtrStoreTex(IntPtr shared, int slotIdx, IntPtr tex, out IntPtr oldTex)
    {
        oldTex = IntPtr.Zero;
        if (shared == IntPtr.Zero || slotIdx < 0) return false;
        nuint old = 0;
        bool ok = cxrs_p17_aa_mtr_store_tex(
            unchecked((nuint)(nint)shared),
            (nuint)slotIdx,
            unchecked((nuint)(nint)tex),
            &old) != 0;
        oldTex = unchecked((IntPtr)(nint)old);
        return ok;
    }

    internal static bool P17AaMtrForget(IntPtr shared, Span<IntPtr> outTex4)
    {
        if (shared == IntPtr.Zero || outTex4.Length < 4) return false;
        nuint* tmp = stackalloc nuint[4];
        if (cxrs_p17_aa_mtr_forget(unchecked((nuint)(nint)shared), tmp, 4) == 0) return false;
        for (int i = 0; i < 4; i++) outTex4[i] = unchecked((IntPtr)(nint)tmp[i]);
        return true;
    }

    // ---- 4. RasterReader (`cxrs_p17_aa_raster_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_raster_tga_post_classify(int w, int h, int px, byte idLen, nuint fileLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_raster_tga_fields_agree(
        byte headerEq, long cmapOff, int expectedCmapOff, int parsed, int imgType,
        int tgaSize, int tgaSrcSize, int tgaCompressed, int tgaOwned, int tgaColorMapped,
        long pxOff, int fileLen, int tBytes, int tOffset);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_raster_prepare_tga_eligible(
        byte verdict, byte beyond, byte own, int px, int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_raster_validate_plt_inputs(
        int w, int h, int paletteHeight, int* rows, nuint rowsLen, int layers, RustP17AaRasterPltCheck* outCheck);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_aa_raster_first_diff(byte* a, nuint aLen, byte* b, nuint bLen);

    internal static byte P17AaRasterTgaPostClassify(int w, int h, int px, byte idLen, int fileLen)
        => fileLen < 0 ? P17AaRasterPostIdOverrun : cxrs_p17_aa_raster_tga_post_classify(w, h, px, idLen, (nuint)fileLen);

    internal static bool P17AaRasterTgaFieldsAgree(
        bool headerEq, long cmapOff, int expectedCmapOff, int parsed, int imgType,
        int tgaSize, int tgaSrcSize, int tgaCompressed, int tgaOwned, int tgaColorMapped,
        long pxOff, int fileLen, int tBytes, int tOffset)
        => cxrs_p17_aa_raster_tga_fields_agree(
            headerEq ? (byte)1 : (byte)0, cmapOff, expectedCmapOff, parsed, imgType,
            tgaSize, tgaSrcSize, tgaCompressed, tgaOwned, tgaColorMapped,
            pxOff, fileLen, tBytes, tOffset) != 0;

    internal static byte P17AaRasterPrepareTgaEligible(byte verdict, bool beyond, bool own, int px, int w, int h)
        => cxrs_p17_aa_raster_prepare_tga_eligible(verdict, beyond ? (byte)1 : (byte)0, own ? (byte)1 : (byte)0, px, w, h);

    internal static RustP17AaRasterPltCheck P17AaRasterValidatePltInputs(
        int w, int h, int paletteHeight, int* rows, int layers)
    {
        RustP17AaRasterPltCheck local = default;
        if (layers < 0 || (layers > 0 && rows == null))
        {
            local.Err = P17AaRasterPltBadLayers;
            return local;
        }
        _ = cxrs_p17_aa_raster_validate_plt_inputs(w, h, paletteHeight, rows, (nuint)layers, layers, &local);
        return local;
    }

    internal static int P17AaRasterFirstDiff(byte* a, byte* b, int n)
    {
        if (a == null || b == null || n <= 0) return 0;
        return (int)cxrs_p17_aa_raster_first_diff(a, (nuint)n, b, (nuint)n);
    }

    // ---- 5. ModelLoad.Objects & ModelLoad.Tiles (`cxrs_p17_aa_obj_*`, `cxrs_p17_aa_tile*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_obj_shape_match(
        byte* buf, nuint len, uint cursor, ushort appearance, int stride, int appAt, RustP17AaObjShapeResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_obj_record_appearance(
        byte* buf, nuint len, uint rec0, uint k, int stride, int appAt, ushort* outApp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_obj_track_step(
        RustP17AaObjBlockState* st, byte* buf, nuint len, ushort appearance);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_obj_stand_down(RustP17AaObjBlockState* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_tiles_grid_count(int width, int height, nuint* outCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_tiles_walk(
        byte* buf, nuint len, uint cursor, int firstId, byte typed, int count, int tileCount,
        int* outIds, nuint outIdsLen, RustP17AaTileWalkOutcome* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_tile_track_step(
        RustP17AaTileBlockState* st, int* ids, nuint idsLen, int id);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_aa_tile_stand_down(RustP17AaTileBlockState* st);

    internal static RustP17AaObjShapeResult P17AaObjShapeMatch(
        ReadOnlySpan<byte> buf, uint cursor, ushort appearance, int stride, int appAt)
    {
        RustP17AaObjShapeResult local = default;
        fixed (byte* p = buf)
            _ = cxrs_p17_aa_obj_shape_match(p, (nuint)buf.Length, cursor, appearance, stride, appAt, &local);
        return local;
    }

    internal static bool P17AaObjRecordAppearance(
        ReadOnlySpan<byte> buf, uint rec0, uint k, int stride, int appAt, out ushort appearance)
    {
        ushort v = 0;
        fixed (byte* p = buf)
        {
            bool ok = cxrs_p17_aa_obj_record_appearance(p, (nuint)buf.Length, rec0, k, stride, appAt, &v) != 0;
            appearance = v;
            return ok;
        }
    }

    internal static byte P17AaObjTrackStep(ref RustP17AaObjBlockState st, ReadOnlySpan<byte> buf, ushort appearance)
    {
        RustP17AaObjBlockState local = st;
        fixed (byte* p = buf)
        {
            byte res = cxrs_p17_aa_obj_track_step(&local, p, (nuint)buf.Length, appearance);
            st = local;
            return res;
        }
    }

    internal static bool P17AaObjStandDown(ref RustP17AaObjBlockState st)
    {
        RustP17AaObjBlockState local = st;
        bool shouldLog = cxrs_p17_aa_obj_stand_down(&local) != 0;
        st = local;
        return shouldLog;
    }

    internal static bool P17AaTilesGridCount(int width, int height, out int count)
    {
        nuint n = 0;
        bool ok = cxrs_p17_aa_tiles_grid_count(width, height, &n) != 0;
        count = ok ? (int)n : 0;
        return ok;
    }

    internal static RustP17AaTileWalkOutcome P17AaTilesWalk(
        ReadOnlySpan<byte> buf, uint cursor, int firstId, bool typed, int count, int tileCount, Span<int> outIds)
    {
        RustP17AaTileWalkOutcome local = default;
        fixed (byte* bp = buf)
        fixed (int* ip = outIds)
            _ = cxrs_p17_aa_tiles_walk(
                bp, (nuint)buf.Length, cursor, firstId, typed ? (byte)1 : (byte)0,
                count, tileCount, ip, (nuint)outIds.Length, &local);
        return local;
    }

    internal static byte P17AaTileTrackStep(ref RustP17AaTileBlockState st, ReadOnlySpan<int> ids, int id)
    {
        RustP17AaTileBlockState local = st;
        fixed (int* p = ids)
        {
            byte res = cxrs_p17_aa_tile_track_step(&local, p, (nuint)ids.Length, id);
            st = local;
            return res;
        }
    }

    internal static bool P17AaTileStandDown(ref RustP17AaTileBlockState st)
    {
        RustP17AaTileBlockState local = st;
        bool shouldLog = cxrs_p17_aa_tile_stand_down(&local) != 0;
        st = local;
        return shouldLog;
    }
}
