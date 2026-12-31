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

    // ---- 1. ContentStage / Split / Text ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_parse_build_version(byte* ptr, nuint len, RustP17AcBuildVersion* outVer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_stock_shaped(byte* ptr, nuint len, byte fragment);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_ac_map_slot_bits(byte* ptr, nuint len);

    internal static (int Version, int Revision) P17AcParseBuildVersion(string name)
    {
        if (string.IsNullOrEmpty(name)) return (0, 0);
        byte[] bytes = Encoding.UTF8.GetBytes(name);
        RustP17AcBuildVersion bv = default;
        fixed (byte* p = bytes)
            if (cxrs_p17_ac_parse_build_version(p, (nuint)bytes.Length, &bv) == 0) return (0, 0);
        return (bv.Version, bv.Revision);
    }

    internal static bool P17AcStockShaped(string text, bool fragment)
    {
        if (string.IsNullOrEmpty(text)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_stock_shaped(p, (nuint)bytes.Length, fragment ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>The maps a fragment half turns on with its own <c>#define</c>s: 1 normal, 2 specular, 4 roughness, 8 height, 16 glow.</summary>
    internal static uint P17AcMapSlotBits(string text)
    {
        if (string.IsNullOrEmpty(text)) return 0;
        byte[] bytes = Encoding.UTF8.GetBytes(text);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_map_slot_bits(p, (nuint)bytes.Length);
    }

    // ---- 2. VanillaShader ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_has_splice(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_ac_gl_depth(byte* ptr, nuint len, RustP17AcBuf* outBuf);

    internal static bool P17AcHasSplice(string src)
    {
        if (string.IsNullOrEmpty(src)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(src);
        fixed (byte* p = bytes)
            return cxrs_p17_ac_has_splice(p, (nuint)bytes.Length) != 0;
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

    // ---- 3. ContentPrograms ----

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
    private static extern byte cxrs_p17_ac_is_stock_pair(
        byte hasNatVs, byte hasNatFs, byte hasVs, byte* vsPtr, nuint vsLen, byte hasFs, byte* fsPtr, nuint fsLen);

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
