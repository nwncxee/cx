using System;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The rungs Alloy gives way by as VRAM fills, in the order it takes them.</summary>
internal enum VramRung { None, Textures, Scratch, Pool, Shadows }

/// <summary>P/Invoke bindings for the Verus-verified VRAM pressure ladder state machine in <c>cxrs</c>.</summary>
internal static class VramLadderNative
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct PeriodOutcome
    {
        public byte Rung, EvictIdle, LogTextures, FreeIdleScratch, LowerShadows, Pad0, Pad1, Pad2;
        public int DrawCube, DrawDyn;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct AreaOutcome
    {
        public byte TookBack, RestoreShadows, LogTakenBack, LogPool;
        public int RestoreCube, RestoreDyn, Pages;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ResetOutcome
    {
        public byte RestoreShadows, Pad0, Pad1, Pad2;
        public int RestoreCube, RestoreDyn;
    }

    [DllImport("cxrs")] internal static extern IntPtr cxrs_vram_ladder_new(int cubeSize, int dynSize);
    [DllImport("cxrs")] internal static extern void cxrs_vram_ladder_free(IntPtr s);
    [DllImport("cxrs")] internal static extern void cxrs_vram_ladder_reset(IntPtr s, int cubeSize, int dynSize, out ResetOutcome r);
    [DllImport("cxrs")] internal static extern byte cxrs_vram_ladder_period(IntPtr s, long useMib, long budgetMib, out PeriodOutcome r);
    [DllImport("cxrs")] internal static extern void cxrs_vram_ladder_area_changed(IntPtr s, long useMib, long budgetMib, long poolMib, out AreaOutcome r);
    [DllImport("cxrs")] internal static extern void cxrs_vram_ladder_get(IntPtr s, out byte given, out byte lowered, out byte half, out int pages, out int eased, out int cubeSize, out int dynSize);
    [DllImport("cxrs")] internal static extern int cxrs_vram_ladder_draws(IntPtr s, int named);
    [DllImport("cxrs")] internal static extern int cxrs_vram_ladder_cap_pages(IntPtr s, int fullPages);
}

/// <summary>The pressure ladder: past 90% of the budget a period gives the next rung -- idle textures, the bake's
/// scratch, the lightmap pool at an area change, shadow resolution -- and under 80% an area change takes it back.
/// Transitions are backed by the Verus-verified Rust state machine in <c>cxrs</c>.</summary>
internal static class VramLadder
{
    /// <summary>The marker of the line a period that evicted idle textures gives, once per area.</summary>
    internal const string TexturesTag = "[vram] rung textures";

    /// <summary>The key the textures line gives what the eviction freed under, as <c>freed N MiB</c>.</summary>
    internal const string FreedKey = "freed";

    /// <summary>The marker of the line that says shadow quality was lowered to fit VRAM, once per lowering.</summary>
    internal const string ShadowsTag = "[vram] rung shadows";

    /// <summary>What a shadow size row in <c>/settings</c> says while the ladder draws it below its value.</summary>
    internal const string LoweredNote = "lowered to fit VRAM";

    /// <summary>The smallest cube size the shadow rung halves: at or under it the rung is passed over.</summary>
    internal const int SmallestLowered = 256;

    /// <summary>What the ladder has given this session, and the shadow sizes it was armed with.</summary>
    private sealed class LadderState
    {
        public ExtenderLog? Log;
        public IntPtr Rs = VramLadderNative.cxrs_vram_ladder_new(0, 0);
        ~LadderState()
        {
            IntPtr p = Rs;
            if (p != IntPtr.Zero) { Rs = IntPtr.Zero; VramLadderNative.cxrs_vram_ladder_free(p); }
        }
    }

    private static LadderState _s = new();

    /// <summary>Arm the ladder afresh with nothing given: a new device, with the cube and moving-caster sizes
    /// <c>shadow.cubesize</c> and <c>shadow.dynsize</c> named at boot. A lowering still held is taken back first.</summary>
    internal static void Reset(ExtenderLog? log, int cubeSize, int dynSize)
    {
        VramLadderNative.cxrs_vram_ladder_reset(_s.Rs, cubeSize, dynSize, out var r);
        if (r.RestoreShadows != 0) CasterPass.DrawCubesAt(r.RestoreCube, r.RestoreDyn);
        _s.Log = log;
    }

    /// <summary>A period's device figures, MiB: the rung this period gave, or <see cref="VramRung.None"/>.</summary>
    internal static VramRung Period(long useMib, long budgetMib)
    {
        LadderState s = _s;
        byte rung = VramLadderNative.cxrs_vram_ladder_period(s.Rs, useMib, budgetMib, out var r);
        if (r.EvictIdle != 0)
        {
            long freed = TexRegistry.EvictIdle();
            if (r.LogTextures != 0)
                s.Log?.Info($"{TexturesTag}: VRAM use {useMib} of {budgetMib} MiB is past 90%, idle textures evicted, {FreedKey} {freed >> 20} MiB");
        }
        if (r.FreeIdleScratch != 0)
        {
            LightmapBake.FreeIdleScratch();
            s.Log?.Info($"[vram] rung scratch: VRAM use {useMib} of {budgetMib} MiB is still past 90%, the lightmap bake takes half its scratch");
        }
        if (r.LowerShadows != 0)
        {
            VramLadderNative.cxrs_vram_ladder_get(s.Rs, out _, out _, out _, out _, out _, out int cube, out int dyn);
            CasterPass.DrawCubesAt(r.DrawCube, r.DrawDyn);
            s.Log?.Info($"{ShadowsTag}: VRAM use {useMib} of {budgetMib} MiB is still past 90%, shadow quality was lowered to fit VRAM -- "
                        + $"light cubes {cube} to {r.DrawCube}, moving-object cubes {dyn} to {r.DrawDyn}");
        }
        return (VramRung)rung;
    }

    /// <summary>The player changed area, with the device's figures at the change and the pool's share of the use, MiB.</summary>
    internal static void AreaChanged(long useMib, long budgetMib, long poolMib)
    {
        LadderState s = _s;
        VramLadderNative.cxrs_vram_ladder_area_changed(s.Rs, useMib, budgetMib, poolMib, out var r);
        if (r.TookBack != 0)
        {
            if (r.RestoreShadows != 0) CasterPass.DrawCubesAt(r.RestoreCube, r.RestoreDyn);
            if (r.LogTakenBack != 0) s.Log?.Info("[vram] taken back: VRAM use is under 80% at an area change, nothing gives way now");
            return;
        }
        if (r.LogPool != 0)
            s.Log?.Info($"[vram] rung pool: VRAM use {useMib} of {budgetMib} MiB is past 90% at an area change, the lightmap pool takes at most {r.Pages} pages");
    }

    /// <summary>The furthest rung given and not yet taken back.</summary>
    internal static VramRung Given { get { VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out byte g, out _, out _, out _, out _, out _, out _); return (VramRung)g; } }

    /// <summary>The shadow arrays draw below the sizes their settings name.</summary>
    internal static bool ShadowsLowered { get { VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out _, out byte l, out _, out _, out _, out _, out _); return l != 0; } }

    /// <summary>The light cube size <c>shadow.cubesize</c> names, which the arrays draw at unless lowered.</summary>
    internal static int CubeNamed
    {
        get
        {
            VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out _, out byte l, out _, out _, out _, out int cube, out _);
            return l != 0 ? cube : CasterPass.CubeFaceSize;
        }
    }

    /// <summary>The size a shadow array its setting names at <paramref name="named"/> draws at now.</summary>
    internal static int Draws(int named) => VramLadderNative.cxrs_vram_ladder_draws(_s.Rs, named);

    /// <summary>Periods since the ladder was armed whose use was not past 90%: a waiter that sees it move tries again.</summary>
    internal static int Eased { get { VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out _, out _, out _, out _, out int e, out _, out _); return e; } }

    /// <summary>The bake's next scratch is the half one.</summary>
    internal static bool HalfScratch { get { VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out _, out _, out byte h, out _, out _, out _, out _); return h != 0; } }

    /// <summary>The most pages the pool step leaves the lightmap pool; -1 while the pool is not given.</summary>
    internal static int PoolCap { get { VramLadderNative.cxrs_vram_ladder_get(_s.Rs, out _, out _, out _, out int p, out _, out _, out _); return p; } }

    /// <summary>Pages the lightmap pool takes now for a <c>lightmap.vram</c> of <paramref name="vramMib"/>.</summary>
    internal static int PoolPages(int vramMib)
    {
        int full = LightmapBake.PoolPages(vramMib, AlloyRenderer.VramTotalMib, AlloyRenderer.VramFreeMib);
        return VramLadderNative.cxrs_vram_ladder_cap_pages(_s.Rs, full);
    }
}
