using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>Each cut kind's dither, as <c>CasterPass.DitherFor</c> answers it.</summary>
[InlineArray(4)]
internal struct RustAlloyCasterDithers { private int _e; }

/// <summary>The cut blocks' inputs, matching <c>cx_alloy::caster::layers::CasterCuts</c> (32 bytes; checked against
/// <c>cxrs_alloy_caster_layers_abi_size</c> by <c>SkyStage.SelfCheck</c>): the device's copy and its stride, where the
/// masked program's loose block holds its dither and <c>uEnvAlpha</c> (-1: not declared), and each kind's dither.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterCuts
{
    public BufferId Cuts;
    public int Stride, AtDither, AtEnv;
    public RustAlloyCasterDithers Dither;
}

/// <summary>What a per-flush caster recording answers, matching <c>cx_alloy::caster::layers::LayersOut</c> (12 bytes):
/// its status, the clears it recorded and the bytes pending for <c>cxrs_alloy_take</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCasterLayersOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Runs, Bytes;
}

/// <summary>The layered caster bake's per-flush recordings (<c>cx_alloy::caster::layers</c>): the cut blocks, a target's
/// stale layers cleared one transfer clear per contiguous run, and the cut blocks' stride.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_caster_cuts(RustAlloyCasterCuts* cuts, RustAlloyCasterLayersOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_caster_clears(uint image, int* layers, int n, float depth, RustAlloyCasterLayersOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern int cxrs_alloy_caster_cut_stride(int plain, int mask, int align);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_caster_layers_abi_size(byte which);
}
