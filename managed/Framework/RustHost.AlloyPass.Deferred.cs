using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The ids the deferred shim's bind plan and the other passes read, matching <c>cx_alloy::deferred::DeferredIds</c>
/// (32 bytes): the light records, the counters, the block, the light record and its 1x1 stand-in, the mover occlusion
/// and the visibility record's two lanes.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredIds
{
    public uint Lights, Stats, Block, LightRec, Unused, MoverOcc, ShVis, ShKey;
}

/// <summary>One deferred answer, matching <c>cx_alloy::deferred::DeferredOut</c> (52 bytes): the status, whether the walk wrote the
/// light record, the slots to load, the slots ready, the bytes for <c>CommandList.AppendRust</c> and the bind
/// sets they hold, the sample to hand back, and the ids.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredOut
{
    public byte Status, Wrote;
    public ushort Need, Ready;
    private ushort _p0;
    public int Bytes, Binds;
    public uint StatsGen;
    public RustAlloyDeferredIds Ids;
}

/// <summary>A frame's inputs to the begin, matching <c>cx_alloy::deferred::DeferredFrame</c> (20 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredFrame
{
    public int UploadGen, CubeCount, MoverMode;
    public byte WaveOps, WaveKnob, Escape, CubesFresh, LastTry;
    /// <summary>The kinds of surface the G-buffer may hold, a bit for each.</summary>
    public byte Kinds;
    private byte _p0, _p1;
}

/// <summary>The light record index of the static light in each cube slot, -1 for none.</summary>
[InlineArray(64)]
internal struct RustAlloyDeferredSlots { private float _e; }

/// <summary>The begin's answer, matching <c>cx_alloy::deferred::DeferredBegin</c> (312 bytes): the walk and film slots,
/// the debt, the sampled frame and the slot table.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredBegin
{
    public RustAlloyDeferredOut Out;
    public byte Walk, Film, Debt, Sample;
    public RustAlloyDeferredSlots SlotLight;
}

/// <summary>The begun frame's sizes and what its stages told the shim, matching
/// <c>cx_alloy::deferred::DeferredTargets</c> (32 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredTargets
{
    public int W, H, Div, Lights, ShadowLights;
    public byte TilesKnob, Table, Vol, Film, Sun, Reader, ExtWalk, ExtFilm, Budget, LastTry;
    private byte _p0, _p1;
}

/// <summary>What the frame dispatches and the terms its loose blocks carry, matching
/// <c>cx_alloy::deferred::DeferredPlan</c> (84 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredPlan
{
    public RustAlloyDeferredOut Out;
    public byte AnyPoint, ShadowOn, Record, Film, Sun;
    private byte _p0, _p1, _p2;
    public int Tiles, ShadowTiles, ShRes, Rw, Rh;
    public uint LightRecord;
}

/// <summary>The view the head writes into the block, matching <c>cx_alloy::deferred::DeferredView</c> (224 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyDeferredView
{
    public Matrix4x4 InvVp, Proj, View;
    public Vector3 Eye;
    /// <summary>The kinds of layer of their own the pixels of the G-buffer may hold, a bit for each; 0 on a frame that wrote none.</summary>
    public int Kinds;
    public int X, Y, W, H;
}

/// <summary>The deferred path's exports (<c>rust/cx_ffi/src/alloy/pass_deferred.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_DEFERRED</c>: its ten stages load through <c>cxrs_prog_load</c>.</summary>
    internal const byte PassDeferred = 51;
    /// <summary><c>cx_core::alloy::pass::deferred</c>'s stage slots.</summary>
    internal const byte DefSlotShadow = 0, DefSlotWalk = 1, DefSlotFilm = 2, DefSlotDebt = 3, DefSlotSun = 4, DefSlotInLoop = 5,
                        DefSlotWave = 6, DefSlotWaveFilm = 7, DefSlotKind = 8, DefSlotKindWave = 9, DefSlots = 10;
    /// <summary>The sun stage's bit in an ensure's <c>want</c> (<c>cx_core::alloy::pass::deferred::SUN_BIT</c>).</summary>
    internal const ushort DefWantSun = 1 << DefSlotSun;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_ensure(nint dev, ushort want, byte waveOps, byte lastTry, RustAlloyDeferredOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_block(nint dev, byte lastTry, RustAlloyDeferredOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_light_rig(nint dev, byte* rig, nuint len, int generation, byte lastTry,
                                                              RustAlloyDeferredOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_begin(nint dev, RustAlloyDeferredFrame* frame, float* rig, nuint nRig,
                                                          float* dynPage, nuint nDyn, RustAlloyDeferredBegin* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_targets(nint dev, RustAlloyDeferredTargets* targets, RustAlloyDeferredPlan* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_head(RustAlloyDeferredView* view, RustAlloyFogBindSet* sun, RustAlloyDeferredOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_tail(RustAlloyFogBindSet* shadow, RustAlloyFogBindSet* debt, RustAlloyFogBindSet* walk,
                                                         RustAlloyFogBindSet* film, RustAlloyDeferredOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_deferred_stats_landed(nint dev, uint generation, byte ran);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_deferred_walked(uint* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern int cxrs_alloy_deferred_tiles(byte knob, byte table, int lights);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_deferred_needs_records(int lights, byte debt, byte film, byte vol, byte sun);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_surfaces(float wet, float snow, float puddles, float view, byte spills);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_deferred_full_record(byte reader, byte extWalk, byte extFilm, int w, int h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_deferred_wave_note(byte waveOps, byte* noted, byte* buf, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_deferred_debt_owed(float* rig, nuint nRig, int cubes, float* dynPage, nuint nDyn,
                                                              int moverMode, byte cubesFresh);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_deferred_abi(byte which);
}
