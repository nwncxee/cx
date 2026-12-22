using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Owned Rust byte buffer returned by Phase 17 Slice 2 FFI entry points.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP17AcBuf
{
    public byte* Ptr;
    public nuint Len;
    public nuint Cap;
}

/// <summary>Parsed `(BUILD_VERSION, BUILD_REVISION)` matching `cx_core::alloy_core_stages::BuildVersion`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcBuildVersion
{
    public int Version;
    public int Revision;
}

/// <summary>Extracted stage facts matching `cx_core::alloy_core_stages::StageFacts`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcStageFacts
{
    public byte HasMain;
    public byte PassBuiltins;
    public byte ReadsPlt;
    public byte ReadsLights;
    public byte Cuts;
    public byte NoKeyhole;
    public byte SelfIllum;
    public byte WritesDepth;
    public byte EnvStage;
    private byte _p0, _p1, _p2;
    public uint MapSlotBits;
}

/// <summary>Metadata from `cxrs_p17_ac_split_main` matching `P17AcSplitMeta`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcSplitMeta
{
    public byte Post;
    public byte AlphaPost;
    public byte UnlitPost;
    public byte SetsAlpha;
    public byte Cuts;
    public byte HasRefused;
    public byte SelfIllum;
    private byte _p0;
    public uint NoteCount;
}

/// <summary>Decoded result of `RustHost.P17AcSplitMain`.</summary>
internal sealed class RustP17AcSplitResult
{
    public string Text = "";
    public bool Post, AlphaPost, UnlitPost, SetsAlpha, Cuts, SelfIllum;
    public string? Refused;
    public readonly List<string> Notes = new();
}

/// <summary>`#include` span matching `cx_core::alloy_core_stages::IncludeSpan`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcIncludeSpan
{
    public byte Found;
    private byte _p0, _p1, _p2;
    public uint NameStart;
    public uint NameLen;
}

/// <summary>Splice marker span matching `cx_core::alloy_core_stages::SpliceMarkerSpan`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcSpliceMarker
{
    public byte Kind;
    public byte HasEnd;
    private byte _p0, _p1;
    public uint MarkerAt;
    public uint NameAt;
    public uint Eol;
    public uint EndAt;
    public uint ResrefStart;
    public uint ResrefLen;
    public uint PartnerStart;
    public uint PartnerLen;
}

/// <summary>Library region span matching `cx_core::alloy_core_stages::LibRegionSpan`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcLibRegion
{
    public byte Found;
    private byte _p0, _p1, _p2;
    public uint OpenStart;
    public uint CloseEnd;
}

/// <summary>Content pair flags snapshot matching `cx_core::alloy_core_stages::ContentPairFlags`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcPairFlags
{
    public byte Exists;
    public byte Failed;
    public byte Plain;
    public byte VsStock;
    public byte Cuts;
    public byte SetsAlpha;
    public byte Moves;
    public byte WritesDepth;
    public byte WaterWanted;
    public byte BlendWanted;
    public byte ReadsPlt;
    public byte NoKeyhole;
    public byte FactsRead;
    public byte CoverWanted;
    public byte SurfaceOnly;
    private byte _p2;
    public uint Fwd;
    public uint Def;
}

/// <summary>Content pair routing verdict matching `cx_core::alloy_core_stages::ContentPairVerdict`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcPairVerdict
{
    public byte Settled;
    public byte IsPlain;
    public byte OwnDepth;
    public byte MayMove;
    public byte MayAlterAlpha;
    public byte IsForwardWanted;
    public byte HasDeferred;
    public byte IsForwardOnly;
    public byte WritesDecal;
}

/// <summary>`ContentPrograms.SelfCheckSettle` plan matching `cx_core::alloy_core_stages::ContentSettlePlan`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcSettlePlan
{
    public byte NoDef;
    public byte OwnDepth;
    public byte Moves;
    private byte _p0;
    public uint Fwd;
    public uint Def;
    public uint Depth;
    public uint Cast;
    public uint CastLayer;
}

/// <summary>Shockwave envelope matching `cx_core::alloy_core_stages::WaveEnvelopeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcWaveEnvelope
{
    public float RFront;
    public float Cavity;
    public float Crest;
    public float Glow;
}

/// <summary>Blast outcome matching `cx_core::alloy_core_stages::BlastOutcome`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcBlastOutcome
{
    public byte Action;
    public byte Slot;
    private byte _p0, _p1;
    public float CenterX;
    public float CenterY;
    public float CenterZ;
    public float ReachMaxDist;
}

/// <summary>Heavy combat wave request matching `cx_core::alloy_core_stages::HeavyWaveReq`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcHeavyWaveReq
{
    public byte EmitWave;
    private byte _p0, _p1, _p2;
    public float Radius;
    public float Strength;
}

/// <summary>Pass order validation result matching `cx_core::alloy_core_stages::PassOrderResult`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AcPassOrderResult
{
    public byte Code;
    public byte BadPassId;
    private byte _p0, _p1;
    public uint BadIndex;
}

/// <summary>Fixed-size POD state matching `cx_core::alloy_core_stages::WorldImpulsesCore` byte-for-byte (1448 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP17AcImpCore
{
    public uint Scene;
    public int Seq;
    public uint Births;
    public int PrevWaveCount;
    public byte FrameManaged;
    public byte AnyWaves;
    public byte AnyWakes;
    private byte _pad0;
    private uint _pad1;
    public long TotalBlasts;
    public long TotalWakes;
    public long TotalCombat;

    public fixed float Center[24];
    public fixed float TargetR[8];
    public fixed float Elapsed[8];
    public fixed float Phase[8];
    public fixed float GlowScale[8];
    public fixed float Strength[8];
    public fixed float Tint[24];
    public fixed float ReachA[32];
    public fixed float ReachB[32];
    public fixed uint SourceObj[8];
    public fixed uint SourceModel[8];
    public fixed byte Live[8];

    public fixed float PrevWavePos[32];
    public fixed float PrevWaveParam[32];

    public fixed float WakeStart[24];
    public fixed float WakeEnd[24];
    public fixed float WakeRadius[8];
    public fixed float WakeAge[8];
    public fixed float WakeLife[8];
    public fixed float WakeCrest[8];
    public fixed float WakeStrength[8];
    public fixed float WakeTint[24];
    public fixed byte WakeKind[8];
    public fixed byte WakeLive[8];
}

public static unsafe partial class RustHost
{
    // ---- Shared constants ----
    internal const uint P17AcCxDefAlloy = 1;
    internal const uint P17AcCxDefSelfIllum = 2;

    internal const byte P17AcSpliceNone = 0;
    internal const byte P17AcSpliceBegin = 1;
    internal const byte P17AcSpliceOverride = 2;
    internal const byte P17AcSpliceMain = 3;
    internal const byte P17AcSpliceContent = 4;
    internal const byte P17AcSpliceContentVs = 5;
    internal const byte P17AcSpliceSky = 6;
    internal const byte P17AcSpliceSkyVs = 7;
    internal const byte P17AcSpliceSkip = 8;

    internal const byte P17AcTwinDeferred = 1;
    internal const byte P17AcTwinDepth = 2;
    internal const byte P17AcTwinCaster = 4;
    internal const byte P17AcTwinCasterLayer = 8;

    internal const byte P17AcBlastIgnored = 0;
    internal const byte P17AcBlastCoalesced = 1;
    internal const byte P17AcBlastCoalescedExpanded = 2;
    internal const byte P17AcBlastInserted = 3;

    internal const byte P17AcPassRevokeNone = 0;
    internal const byte P17AcPassRevokeExplicit = 1;
    internal const byte P17AcPassRevokeAreaScoped = 2;
    internal const byte P17AcPassRevokeNoRevoke = 3;

    internal const byte P17AcPassOrderOk = 0;

    // ---- Buffer free ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_ac_buf_free(byte* ptr, nuint len, nuint cap);

    private static string TakeP17AcString(RustP17AcBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0 || buf.Len > (nuint)int.MaxValue) return "";
            return Encoding.UTF8.GetString(buf.Ptr, (int)buf.Len);
        }
        finally
        {
            cxrs_p17_ac_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    private static byte[] TakeP17AcBytes(RustP17AcBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0 || buf.Len > (nuint)int.MaxValue) return [];
            var dst = new byte[(int)buf.Len];
            new ReadOnlySpan<byte>(buf.Ptr, (int)buf.Len).CopyTo(dst);
            return dst;
        }
        finally
        {
            cxrs_p17_ac_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    // ---- 1. ContentStage / Split / Text ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_parse_build_version(byte* ptr, nuint len, RustP17AcBuildVersion* outVer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_blank_comments(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_strip_comments_to_space(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_strip_directives(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_strip_line_comments(byte* ptr, nuint len, byte* inBlock, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_ac_brace_delta(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_ac_keyholing_value(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_ac_map_slot_bits(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_ac_defined_cx_mask(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_keeps_alpha(byte* ptr, nuint len, nuint at);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_writes_alpha(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_stage_facts(
        byte* textPtr, nuint textLen, byte* flatPtr, nuint flatLen, byte fragment, byte sky, RustP17AcStageFacts* outFacts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_stage_branch(byte* ptr, nuint len, byte fragment, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_alloy_branch(byte* ptr, nuint len, uint cxMask, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_stock_shaped(byte* ptr, nuint len, byte fragment);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_unshadow(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_to_working_colour(
        byte* ptr, nuint len, byte* targetPtr, nuint targetLen, byte hasTarget, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_indexed_rewrite(
        byte* textPtr, nuint textLen, byte* identPtr, nuint identLen, byte* callPtr, nuint callLen, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_own_copies(
        byte* textPtr, nuint textLen, byte* aheadPtr, nuint aheadLen, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_split_main(
        byte* ptr, nuint len, byte readsLights, byte writesDepth, RustP17AcSplitMeta* outMeta, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_include_allowed(
        nuint depth, nuint count, byte isCycle, nuint maxDepth, nuint maxIncludes);

    internal static (int Version, int Revision) P17AcParseBuildVersion(string name)
    {
        if (string.IsNullOrEmpty(name)) return (0, 0);
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        RustP17AcBuildVersion bv = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_parse_build_version(p, (nuint)bytes.Length, &bv) == 0) return (0, 0);
        return (bv.Version, bv.Revision);
    }

    internal static string P17AcBlankComments(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_blank_comments(p, (nuint)bytes.Length, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcStripCommentsToSpace(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_strip_comments_to_space(p, (nuint)bytes.Length, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcStripDirectives(string text)
    {
        if (string.IsNullOrEmpty(text)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_strip_directives(p, (nuint)bytes.Length, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcStripLineComments(string line, ref bool inBlock)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(line);
        byte blk = inBlock ? (byte)1 : (byte)0;
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_strip_line_comments(p, (nuint)bytes.Length, &blk, &buf) == 0) return line;
        inBlock = blk != 0;
        return TakeP17AcString(buf);
    }

    internal static int P17AcBraceDelta(string code)
    {
        if (string.IsNullOrEmpty(code)) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(code);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_brace_delta(p, (nuint)bytes.Length);
    }

    internal static int P17AcKeyholingValue(string flat)
    {
        if (string.IsNullOrEmpty(flat)) return -1;
        byte[] bytes = Encoding.UTF8.GetBytes(flat);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_keyholing_value(p, (nuint)bytes.Length);
    }

    internal static int P17AcMapSlotBits(string flat)
    {
        if (string.IsNullOrEmpty(flat)) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(flat);
        fixed (byte* p = bytes)
            return (int)cxrs_p17_ac_map_slot_bits(p, (nuint)bytes.Length);
    }

    internal static uint P17AcDefinedCxMask(string defs)
    {
        if (string.IsNullOrEmpty(defs)) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(defs);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_defined_cx_mask(p, (nuint)bytes.Length);
    }

    internal static bool P17AcKeepsAlpha(string flat, int at)
    {
        if (string.IsNullOrEmpty(flat) || at < 0 || at >= flat.Length) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(flat);
        int byteAt = Encoding.UTF8.GetByteCount(flat.AsSpan(0, at));
        fixed (byte* p = bytes)
            return cxrs_p17_ac_keeps_alpha(p, (nuint)bytes.Length, (nuint)byteAt) != 0;
    }

    internal static bool P17AcWritesAlpha(string flat)
    {
        if (string.IsNullOrEmpty(flat)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(flat);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_writes_alpha(p, (nuint)bytes.Length) != 0;
    }

    internal static RustP17AcStageFacts P17AcStageFacts(string text, string flat, bool fragment, bool sky)
    {
        byte[] tb = Encoding.UTF8.GetBytes(text);
        byte[] fb = Encoding.UTF8.GetBytes(flat);
        RustP17AcStageFacts f = default;
        fixed (byte* tp = tb)
        fixed (byte* fp = fb)
            cxrs_p17_ac_stage_facts(tp, (nuint)tb.Length, fp, (nuint)fb.Length,
                fragment ? (byte)1 : (byte)0, sky ? (byte)1 : (byte)0, &f);
        return f;
    }

    internal static string P17AcStageBranch(string text, bool fragment)
    {
        if (string.IsNullOrEmpty(text)) return text;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_stage_branch(p, (nuint)bytes.Length, fragment ? (byte)1 : (byte)0, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcAlloyBranch(string text, uint cxMask)
    {
        if (string.IsNullOrEmpty(text)) return text;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_alloy_branch(p, (nuint)bytes.Length, cxMask, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static bool P17AcStockShaped(string text, bool fragment)
    {
        if (string.IsNullOrEmpty(text)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_stock_shaped(p, (nuint)bytes.Length, fragment ? (byte)1 : (byte)0) != 0;
    }

    internal static string P17AcUnshadow(string text)
    {
        if (string.IsNullOrEmpty(text)) return text;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_unshadow(p, (nuint)bytes.Length, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcToWorkingColour(string text, string? target)
    {
        if (string.IsNullOrEmpty(text)) return text;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        byte[] tbytes = target != null ? Encoding.UTF8.GetBytes(target) : [];
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
        fixed (byte* tp = tbytes)
            if (cxrs_p17_ac_to_working_colour(
                    p, (nuint)bytes.Length, tp, (nuint)tbytes.Length, target != null ? (byte)1 : (byte)0, &buf) == 0)
                return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcIndexedRewrite(string text, string ident, string callPrefix)
    {
        if (string.IsNullOrEmpty(text) || string.IsNullOrEmpty(ident)) return text;
        byte[] tb = Encoding.UTF8.GetBytes(text);
        byte[] ib = Encoding.UTF8.GetBytes(ident);
        byte[] cb = Encoding.UTF8.GetBytes(callPrefix);
        RustP17AcBuf buf = default;
        fixed (byte* tp = tb)
        fixed (byte* ip = ib)
        fixed (byte* cp = cb)
            if (cxrs_p17_ac_indexed_rewrite(
                    tp, (nuint)tb.Length, ip, (nuint)ib.Length, cp, (nuint)cb.Length, &buf) == 0)
                return text;
        return TakeP17AcString(buf);
    }

    internal static string P17AcOwnCopies(string text, string ahead)
    {
        if (string.IsNullOrEmpty(text) || string.IsNullOrEmpty(ahead)) return text;
        byte[] tb = Encoding.UTF8.GetBytes(text);
        byte[] ab = Encoding.UTF8.GetBytes(ahead);
        RustP17AcBuf buf = default;
        fixed (byte* tp = tb)
        fixed (byte* ap = ab)
            if (cxrs_p17_ac_own_copies(tp, (nuint)tb.Length, ap, (nuint)ab.Length, &buf) == 0)
                return text;
        return TakeP17AcString(buf);
    }

    internal static RustP17AcSplitResult P17AcSplitMain(string text, bool readsLights, bool writesDepth)
    {
        var r = new RustP17AcSplitResult { Text = text };
        byte[] tb = Encoding.UTF8.GetBytes(text);
        RustP17AcSplitMeta meta = default;
        RustP17AcBuf buf = default;
        fixed (byte* tp = tb)
            if (cxrs_p17_ac_split_main(
                    tp, (nuint)tb.Length, readsLights ? (byte)1 : (byte)0, writesDepth ? (byte)1 : (byte)0, &meta, &buf) == 0)
                return r;
        byte[] payload = TakeP17AcBytes(buf);
        int off = 0;
        static string ReadStr(byte[] src, ref int pos)
        {
            if (pos < 0 || pos > src.Length - 4) return "";
            int n = (int)BinaryPrimitives.ReadUInt32LittleEndian(src.AsSpan(pos, 4));
            pos += 4;
            if (n < 0 || n > src.Length - pos) { pos = src.Length; return ""; }
            string s = Encoding.UTF8.GetString(src, pos, n);
            pos += n;
            return s;
        }
        r.Text = ReadStr(payload, ref off);
        r.Post = meta.Post != 0;
        r.AlphaPost = meta.AlphaPost != 0;
        r.UnlitPost = meta.UnlitPost != 0;
        r.SetsAlpha = meta.SetsAlpha != 0;
        r.Cuts = meta.Cuts != 0;
        r.SelfIllum = meta.SelfIllum != 0;
        if (meta.HasRefused != 0) r.Refused = ReadStr(payload, ref off);
        for (uint i = 0; i < meta.NoteCount; i++) r.Notes.Add(ReadStr(payload, ref off));
        return r;
    }

    internal static bool P17AcIncludeAllowed(int depth, int count, bool isCycle, int maxDepth, int maxIncludes)
        => depth >= 0 && count >= 0 && maxDepth > 0 && maxIncludes > 0
        && cxrs_p17_ac_include_allowed((nuint)depth, (nuint)count, isCycle ? (byte)1 : (byte)0, (nuint)maxDepth, (nuint)maxIncludes) != 0;

    // ---- 2. VanillaShader ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_has_splice(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_has_main_out(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_parse_include_line(byte* ptr, nuint len, RustP17AcIncludeSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_parse_splice_marker(byte* ptr, nuint len, nuint from, RustP17AcSpliceMarker* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_gl_depth(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_validate_stub(
        byte* textPtr, nuint textLen, byte* stubPtr, nuint stubLen, RustP17AcBuf* outMissing);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_main_text_transform(
        byte* textPtr, nuint textLen, byte* stockPtr, nuint stockLen, byte* envPtr, nuint envLen, RustP17AcBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_edge_cache_should_clear(long curEdge, long reqEdge);

    internal static bool P17AcHasSplice(string src)
    {
        if (string.IsNullOrEmpty(src)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(src);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_has_splice(p, (nuint)bytes.Length) != 0;
    }

    internal static bool P17AcHasMainOut(string ahead)
    {
        if (string.IsNullOrEmpty(ahead)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(ahead);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_has_main_out(p, (nuint)bytes.Length) != 0;
    }

    internal static string? P17AcParseIncludeLine(string line)
    {
        if (string.IsNullOrEmpty(line)) return null;
        byte[] bytes = Encoding.UTF8.GetBytes(line);
        RustP17AcIncludeSpan sp = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_parse_include_line(p, (nuint)bytes.Length, &sp) == 0 || sp.Found == 0)
                return null;
        return Encoding.UTF8.GetString(bytes, (int)sp.NameStart, (int)sp.NameLen);
    }

    internal static bool P17AcParseSpliceMarkerBytes(byte[] utf8, int from, out RustP17AcSpliceMarker marker)
    {
        marker = default;
        if (from < 0 || from > utf8.Length) return false;
        RustP17AcSpliceMarker local = default;
        fixed (byte* p = utf8)
            if (cxrs_p17_ac_parse_splice_marker(p, (nuint)utf8.Length, (nuint)from, &local) == 0)
                return false;
        marker = local;
        return local.Kind != P17AcSpliceNone;
    }

    internal static string P17AcGlDepth(string text)
    {
        if (string.IsNullOrEmpty(text)) return text;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        RustP17AcBuf buf = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_gl_depth(p, (nuint)bytes.Length, &buf) == 0) return text;
        return TakeP17AcString(buf);
    }

    /// <summary>Returns null when valid, else the missing stub function name.</summary>
    internal static string? P17AcValidateStub(string text, string stub)
    {
        byte[] tb = Encoding.UTF8.GetBytes(text);
        byte[] sb = Encoding.UTF8.GetBytes(stub);
        RustP17AcBuf missing = default;
        byte rc;
        fixed (byte* tp = tb)
        fixed (byte* sp = sb)
            rc = cxrs_p17_ac_validate_stub(tp, (nuint)tb.Length, sp, (nuint)sb.Length, &missing);
        if (rc == 1)
        {
            cxrs_p17_ac_buf_free(missing.Ptr, missing.Len, missing.Cap);
            return null;
        }
        if (rc == 0)
            return TakeP17AcString(missing);
        cxrs_p17_ac_buf_free(missing.Ptr, missing.Len, missing.Cap);
        return "<invalid-stub-input>";
    }

    internal static string? P17AcMainTextTransform(string text, string stock, string env)
    {
        byte[] tb = Encoding.UTF8.GetBytes(text);
        byte[] sb = Encoding.UTF8.GetBytes(stock);
        byte[] eb = Encoding.UTF8.GetBytes(env);
        RustP17AcBuf outBuf = default;
        byte rc;
        fixed (byte* tp = tb)
        fixed (byte* sp = sb)
        fixed (byte* ep = eb)
            rc = cxrs_p17_ac_main_text_transform(
                tp, (nuint)tb.Length, sp, (nuint)sb.Length, ep, (nuint)eb.Length, &outBuf);
        if (rc != 1)
        {
            cxrs_p17_ac_buf_free(outBuf.Ptr, outBuf.Len, outBuf.Cap);
            return null;
        }
        return TakeP17AcString(outBuf);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P17AcEdgeCacheShouldClear(long curEdge, long reqEdge)
        => cxrs_p17_ac_edge_cache_should_clear(curEdge, reqEdge) != 0;

    // ---- 3. ContentPrograms ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_ac_content_pair_hash(byte* vsPtr, nuint vsLen, byte* fsPtr, nuint fsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p17_ac_content_grow_cap(nuint curCap, nuint maxContent);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_content_slot_of_feat(int feat, int content0, nuint maxContent, nuint count, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_epoch_bump(int epoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_content_pair_verdict(RustP17AcPairFlags* flags, RustP17AcPairVerdict* outVerdict);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_content_twin_mask(byte forwardOnly, byte ownDepth, byte litDeferred);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_content_settle_plan(
        byte vsStock, byte cuts, byte setsAlpha, byte plain, byte failed, byte writesDepth, byte forwardOnly,
        RustP17AcSettlePlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_find_lib_region(
        byte* litPtr, nuint litLen, byte* openPtr, nuint openLen, byte* closePtr, nuint closeLen, RustP17AcLibRegion* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_is_stock_pair(
        byte hasNatVs, byte hasNatFs, byte hasVs, byte* vsPtr, nuint vsLen, byte hasFs, byte* fsPtr, nuint fsLen);

    internal static ulong P17AcContentPairHash(string vs, string fs)
    {
        byte[] vb = Encoding.UTF8.GetBytes(vs);
        byte[] fb = Encoding.UTF8.GetBytes(fs);
        fixed (byte* vp = vb)
        fixed (byte* fp = fb)
            return cxrs_p17_ac_content_pair_hash(vp, (nuint)vb.Length, fp, (nuint)fb.Length);
    }

    internal static int P17AcContentGrowCap(int curCap, int maxContent)
        => curCap < 0 || maxContent <= 0 ? 0 : (int)cxrs_p17_ac_content_grow_cap((nuint)curCap, (nuint)maxContent);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P17AcContentSlotOfFeat(int feat, int content0, int maxContent, int count, int cap)
        => maxContent <= 0 || count <= 0 || cap <= 0
            ? -1
            : cxrs_p17_ac_content_slot_of_feat(feat, content0, (nuint)maxContent, (nuint)count, (nuint)cap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P17AcEpochBump(int epoch) => cxrs_p17_ac_epoch_bump(epoch);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustP17AcPairVerdict P17AcContentPairVerdict(in RustP17AcPairFlags flags)
    {
        RustP17AcPairFlags copy = flags;
        RustP17AcPairVerdict v = default;
        cxrs_p17_ac_content_pair_verdict(&copy, &v);
        return v;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static byte P17AcContentTwinMask(bool forwardOnly, bool ownDepth, bool litDeferred)
        => cxrs_p17_ac_content_twin_mask(
            forwardOnly ? (byte)1 : (byte)0, ownDepth ? (byte)1 : (byte)0, litDeferred ? (byte)1 : (byte)0);

    internal static RustP17AcSettlePlan P17AcContentSettlePlan(
        bool vsStock, bool cuts, bool setsAlpha, bool plain, bool failed, bool writesDepth, bool forwardOnly)
    {
        RustP17AcSettlePlan p = default;
        cxrs_p17_ac_content_settle_plan(
            vsStock ? (byte)1 : (byte)0, cuts ? (byte)1 : (byte)0, setsAlpha ? (byte)1 : (byte)0,
            plain ? (byte)1 : (byte)0, failed ? (byte)1 : (byte)0, writesDepth ? (byte)1 : (byte)0,
            forwardOnly ? (byte)1 : (byte)0, &p);
        return p;
    }

    internal static bool P17AcFindLibRegion(string lit, string openMark, string closeMark, out int openCharStart, out int closeCharEnd)
    {
        openCharStart = 0;
        closeCharEnd = 0;
        byte[] lb = Encoding.UTF8.GetBytes(lit);
        byte[] ob = Encoding.UTF8.GetBytes(openMark);
        byte[] cb = Encoding.UTF8.GetBytes(closeMark);
        RustP17AcLibRegion sp = default;
        fixed (byte* lp = lb)
        fixed (byte* op = ob)
        fixed (byte* cp = cb)
            if (cxrs_p17_ac_find_lib_region(lp, (nuint)lb.Length, op, (nuint)ob.Length, cp, (nuint)cb.Length, &sp) == 0 || sp.Found == 0)
                return false;
        openCharStart = Encoding.UTF8.GetCharCount(lb, 0, (int)sp.OpenStart);
        closeCharEnd = Encoding.UTF8.GetCharCount(lb, 0, (int)sp.CloseEnd);
        return true;
    }

    internal static bool P17AcIsStockPair(bool hasNatVs, bool hasNatFs, string? vsText, string? fsText)
    {
        byte[] vb = vsText != null ? Encoding.UTF8.GetBytes(vsText) : [];
        byte[] fb = fsText != null ? Encoding.UTF8.GetBytes(fsText) : [];
        fixed (byte* vp = vb)
        fixed (byte* fp = fb)
            return cxrs_p17_ac_is_stock_pair(
                hasNatVs ? (byte)1 : (byte)0,
                hasNatFs ? (byte)1 : (byte)0,
                vsText != null ? (byte)1 : (byte)0, vp, (nuint)vb.Length,
                fsText != null ? (byte)1 : (byte)0, fp, (nuint)fb.Length) != 0;
    }

    // ---- 4. WorldImpulses (hot-path zero-alloc) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_init(RustP17AcImpCore* core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_clear_active(RustP17AcImpCore* core);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_frame_step(RustP17AcImpCore* core, byte enabled, uint scene, int frame, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_step(RustP17AcImpCore* core, byte enabled, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_blast(
        RustP17AcImpCore* core, byte enabled, float ax, float ay, float az, float floorZ, float radius,
        float tr, float tg, float tb, float glowScale, float strength, uint sourceObj, uint sourceModel,
        RustP17AcBlastOutcome* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_set_wave_reach(
        RustP17AcImpCore* core, nuint slot, Vector4* reachA, Vector4* reachB);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_add_wake(
        RustP17AcImpCore* core, byte enabled, float wx, float wy, float wz, float nx, float ny, float nz,
        float radius, float life, float tr, float tg, float tb, float crestBoost, float strength, byte kind, float maxJump);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_combat_hit(
        RustP17AcImpCore* core, byte enabled, byte combatOn, float ax, float ay, float az, float px, float py,
        float mag, float maxJump, RustP17AcHeavyWaveReq* outHeavy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_weapon_swing(
        RustP17AcImpCore* core, byte enabled, byte combatOn, float ox, float oy, float oz, float fx, float fy,
        float reach, float maxJump);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_wave_envelope(float elapsed, float targetR, RustP17AcWaveEnvelope* outEnv);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_ac_imp_model_hash(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_imp_count_live(RustP17AcImpCore* core, byte wakes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_pack_block(
        RustP17AcImpCore* core, byte enabled, float master, float grass, float water, float weather,
        byte airWavesOn, void* outBlock);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_imp_pack_waves(
        RustP17AcImpCore* core, byte enabled, nuint cap,
        Vector4* pos, Vector4* param, Vector4* tint, Vector4* reachA, Vector4* reachB);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_imp_pack_wakes(
        RustP17AcImpCore* core, byte enabled, nuint cap,
        Vector4* start, Vector4* end, Vector4* tint);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p17_ac_imp_sample_field(
        RustP17AcImpCore* core, float ax, float ay, float az, float waveSpeed, float wakeSpeed,
        byte includeWalkers, uint excludeObj, uint excludeModel, Vector3* outVel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p17_ac_imp_gust_mask_at(
        RustP17AcImpCore* core, byte enabled, float master, float x, float y);

    internal static void P17AcImpInit(ref RustP17AcImpCore core)
    {
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_init(p);
    }

    internal static void P17AcImpClearActive(ref RustP17AcImpCore core)
    {
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_clear_active(p);
    }

    internal static void P17AcImpFrameStep(ref RustP17AcImpCore core, bool enabled, uint scene, int frame, float dt)
    {
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_frame_step(p, enabled ? (byte)1 : (byte)0, scene, frame, dt);
    }

    internal static void P17AcImpStep(ref RustP17AcImpCore core, bool enabled, float dt)
    {
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_step(p, enabled ? (byte)1 : (byte)0, dt);
    }

    internal static RustP17AcBlastOutcome P17AcImpBlast(
        ref RustP17AcImpCore core, bool enabled, Vector3 at, float floorZ, float radius, Vector3 tintSrgb,
        float glowScale, float strength, uint sourceObj, uint sourceModel)
    {
        RustP17AcBlastOutcome res = default;
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_blast(p, enabled ? (byte)1 : (byte)0, at.X, at.Y, at.Z, floorZ, radius,
                tintSrgb.X, tintSrgb.Y, tintSrgb.Z, glowScale, strength, sourceObj, sourceModel, &res);
        return res;
    }

    internal static void P17AcImpSetWaveReach(ref RustP17AcImpCore core, int slot, Vector4 reachA, Vector4 reachB)
    {
        if (slot < 0) return;
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_set_wave_reach(p, (nuint)slot, &reachA, &reachB);
    }

    internal static bool P17AcImpAddWake(
        ref RustP17AcImpCore core, bool enabled, Vector3 was, Vector3 now, float radius, float life,
        Vector3 tintSrgb, float crestBoost, float strength, byte kind, float maxJump)
    {
        fixed (RustP17AcImpCore* p = &core)
            return cxrs_p17_ac_imp_add_wake(p, enabled ? (byte)1 : (byte)0, was.X, was.Y, was.Z,
                now.X, now.Y, now.Z, radius, life, tintSrgb.X, tintSrgb.Y, tintSrgb.Z, crestBoost, strength, kind, maxJump) != 0;
    }

    internal static RustP17AcHeavyWaveReq P17AcImpCombatHit(
        ref RustP17AcImpCore core, bool enabled, bool combatOn, Vector3 at, Vector2 pushDir, float mag, float maxJump)
    {
        RustP17AcHeavyWaveReq req = default;
        fixed (RustP17AcImpCore* p = &core)
            cxrs_p17_ac_imp_combat_hit(p, enabled ? (byte)1 : (byte)0, combatOn ? (byte)1 : (byte)0,
                at.X, at.Y, at.Z, pushDir.X, pushDir.Y, mag, maxJump, &req);
        return req;
    }

    internal static bool P17AcImpWeaponSwing(
        ref RustP17AcImpCore core, bool enabled, bool combatOn, Vector3 origin, Vector2 fwd, float reach, float maxJump)
    {
        fixed (RustP17AcImpCore* p = &core)
            return cxrs_p17_ac_imp_weapon_swing(p, enabled ? (byte)1 : (byte)0, combatOn ? (byte)1 : (byte)0,
                origin.X, origin.Y, origin.Z, fwd.X, fwd.Y, reach, maxJump) != 0;
    }

    internal static RustP17AcWaveEnvelope P17AcImpWaveEnvelope(float elapsed, float targetR)
    {
        RustP17AcWaveEnvelope env = default;
        cxrs_p17_ac_imp_wave_envelope(elapsed, targetR, &env);
        return env;
    }

    internal static uint P17AcImpModelHash(string? name)
    {
        if (string.IsNullOrEmpty(name)) return 0u;
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_imp_model_hash(p, (nuint)bytes.Length);
    }

    internal static int P17AcImpCountLive(ref RustP17AcImpCore core, bool wakes)
    {
        fixed (RustP17AcImpCore* p = &core)
            return cxrs_p17_ac_imp_count_live(p, wakes ? (byte)1 : (byte)0);
    }

    internal static void P17AcImpPackBlock<TBlock>(
        ref RustP17AcImpCore core, bool enabled, float master, float grass, float water, float weather,
        bool airWavesOn, out TBlock block) where TBlock : unmanaged
    {
        block = default;
        if (Unsafe.SizeOf<TBlock>() < 1312) return;
        fixed (RustP17AcImpCore* p = &core)
        fixed (TBlock* bp = &block)
            cxrs_p17_ac_imp_pack_block(p, enabled ? (byte)1 : (byte)0, master, grass, water, weather,
                airWavesOn ? (byte)1 : (byte)0, bp);
    }

    internal static int P17AcImpPackWaves(
        ref RustP17AcImpCore core, bool enabled, Span<Vector4> pos, Span<Vector4> param,
        Span<Vector4> tint, Span<Vector4> reachA, Span<Vector4> reachB)
    {
        int cap = Math.Min(pos.Length, Math.Min(param.Length, Math.Min(tint.Length, Math.Min(reachA.Length, reachB.Length))));
        if (cap <= 0) return 0;
        fixed (RustP17AcImpCore* cp = &core)
        fixed (Vector4* p0 = pos)
        fixed (Vector4* p1 = param)
        fixed (Vector4* p2 = tint)
        fixed (Vector4* p3 = reachA)
        fixed (Vector4* p4 = reachB)
            return cxrs_p17_ac_imp_pack_waves(cp, enabled ? (byte)1 : (byte)0, (nuint)cap, p0, p1, p2, p3, p4);
    }

    internal static int P17AcImpPackWakes(
        ref RustP17AcImpCore core, bool enabled, Span<Vector4> start, Span<Vector4> end, Span<Vector4> tint)
    {
        int cap = Math.Min(start.Length, Math.Min(end.Length, tint.Length));
        if (cap <= 0) return 0;
        fixed (RustP17AcImpCore* cp = &core)
        fixed (Vector4* p0 = start)
        fixed (Vector4* p1 = end)
        fixed (Vector4* p2 = tint)
            return cxrs_p17_ac_imp_pack_wakes(cp, enabled ? (byte)1 : (byte)0, (nuint)cap, p0, p1, p2);
    }

    internal static Vector3 P17AcImpSampleField(
        ref RustP17AcImpCore core, Vector3 at, float waveSpeed, float wakeSpeed,
        bool includeWalkers, uint excludeObj, uint excludeModel)
    {
        Vector3 v = default;
        fixed (RustP17AcImpCore* cp = &core)
            cxrs_p17_ac_imp_sample_field(cp, at.X, at.Y, at.Z, waveSpeed, wakeSpeed,
                includeWalkers ? (byte)1 : (byte)0, excludeObj, excludeModel, &v);
        return v;
    }

    internal static float P17AcImpGustMaskAt(ref RustP17AcImpCore core, bool enabled, float master, Vector2 xy)
    {
        fixed (RustP17AcImpCore* cp = &core)
            return cxrs_p17_ac_imp_gust_mask_at(cp, enabled ? (byte)1 : (byte)0, master, xy.X, xy.Y);
    }

    // ---- 5. RendererContract & RenderPasses ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_depth_safe(byte* vsPtr, nuint vsLen, byte* clipPtr, nuint clipLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_record_safe(byte* srcPtr, nuint srcLen, byte* namePtr, nuint nameLen, int expectedFloats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_slot_safe(byte* fsPtr, nuint fsLen, byte* packedPtr, nuint packedLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_flare_safe(byte* vsPtr, nuint vsLen, byte* fsPtr, nuint fsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_pass_safe(byte* srcPtr, nuint srcLen, byte* refPtr, nuint refLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_block_safe(
        byte* embPtr, nuint embLen, byte* srcPtr, nuint srcLen, byte* blkPtr, nuint blkLen, byte* refPtr, nuint refLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p17_ac_pinned_end_step(int curEnd, int offset, int size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_ac_pass_id_of_name(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_validate_pass_order(
        byte* idsPtr, byte* revPtr, nuint len, ulong areaEpoch, RustP17AcPassOrderResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_join_clauses(
        byte* aPtr, nuint aLen, byte* bPtr, nuint bLen, RustP17AcBuf* outBuf);

    internal static bool P17AcDepthSafe(string vs, string clipExpr)
    {
        byte[] vb = Encoding.UTF8.GetBytes(vs);
        byte[] cb = Encoding.UTF8.GetBytes(clipExpr);
        fixed (byte* vp = vb)
        fixed (byte* cp = cb)
            return cxrs_p17_ac_depth_safe(vp, (nuint)vb.Length, cp, (nuint)cb.Length) != 0;
    }

    internal static bool P17AcRecordSafe(string src, string structName, int expectedFloats)
    {
        byte[] sb = Encoding.UTF8.GetBytes(src);
        byte[] nb = Encoding.UTF8.GetBytes(structName);
        fixed (byte* sp = sb)
        fixed (byte* np = nb)
            return cxrs_p17_ac_record_safe(sp, (nuint)sb.Length, np, (nuint)nb.Length, expectedFloats) != 0;
    }

    internal static bool P17AcSlotSafe(string fs, string[] samplers)
    {
        if (samplers.Length == 0) return true;
        byte[] fb = Encoding.UTF8.GetBytes(fs);
        byte[] pb = Encoding.UTF8.GetBytes(string.Join('\n', samplers));
        fixed (byte* fp = fb)
        fixed (byte* pp = pb)
            return cxrs_p17_ac_slot_safe(fp, (nuint)fb.Length, pp, (nuint)pb.Length) != 0;
    }

    internal static bool P17AcFlareSafe(string vs, string fs)
    {
        byte[] vb = Encoding.UTF8.GetBytes(vs);
        byte[] fb = Encoding.UTF8.GetBytes(fs);
        fixed (byte* vp = vb)
        fixed (byte* fp = fb)
            return cxrs_p17_ac_flare_safe(vp, (nuint)vb.Length, fp, (nuint)fb.Length) != 0;
    }

    internal static bool P17AcPassSafe(string src, string refCxPass)
    {
        byte[] sb = Encoding.UTF8.GetBytes(src);
        byte[] rb = Encoding.UTF8.GetBytes(refCxPass);
        fixed (byte* sp = sb)
        fixed (byte* rp = rb)
            return cxrs_p17_ac_pass_safe(sp, (nuint)sb.Length, rp, (nuint)rb.Length) != 0;
    }

    internal static bool P17AcBlockSafe(string embedded, string src, string block, string refLib)
    {
        byte[] eb = Encoding.UTF8.GetBytes(embedded);
        byte[] sb = Encoding.UTF8.GetBytes(src);
        byte[] bb = Encoding.UTF8.GetBytes(block);
        byte[] rb = Encoding.UTF8.GetBytes(refLib);
        fixed (byte* ep = eb)
        fixed (byte* sp = sb)
        fixed (byte* bp = bb)
        fixed (byte* rp = rb)
            return cxrs_p17_ac_block_safe(
                ep, (nuint)eb.Length, sp, (nuint)sb.Length, bp, (nuint)bb.Length, rp, (nuint)rb.Length) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P17AcPinnedEndStep(int curEnd, int offset, int size)
        => cxrs_p17_ac_pinned_end_step(curEnd, offset, size);

    internal static int P17AcPassIdOfName(string name)
    {
        if (string.IsNullOrEmpty(name)) return -1;
        byte[] nb = Encoding.UTF8.GetBytes(name);
        fixed (byte* np = nb)
            return cxrs_p17_ac_pass_id_of_name(np, (nuint)nb.Length);
    }

    internal static RustP17AcPassOrderResult P17AcValidatePassOrder(
        ReadOnlySpan<byte> passIds, ReadOnlySpan<byte> revokeKinds, ulong areaEpoch)
    {
        RustP17AcPassOrderResult res = default;
        if (passIds.Length != revokeKinds.Length)
        {
            res.Code = 7;
            return res;
        }
        fixed (byte* ip = passIds)
        fixed (byte* rp = revokeKinds)
            cxrs_p17_ac_validate_pass_order(ip, rp, (nuint)passIds.Length, areaEpoch, &res);
        return res;
    }

    internal static string P17AcJoinClauses(string a, string b)
    {
        if (a.Length == 0) return b;
        if (b.Length == 0) return a;
        byte[] ab = Encoding.UTF8.GetBytes(a);
        byte[] bb = Encoding.UTF8.GetBytes(b);
        RustP17AcBuf buf = default;
        fixed (byte* ap = ab)
        fixed (byte* bp = bb)
            if (cxrs_p17_ac_join_clauses(ap, (nuint)ab.Length, bp, (nuint)bb.Length, &buf) == 0)
                return a + ", " + b;
        return TakeP17AcString(buf);
    }
}
