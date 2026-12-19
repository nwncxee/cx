using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>What the lit passes bind, matching <c>cx_alloy::light_grid::LightGridView</c> (32 bytes; checked against
/// <c>cxrs_alloy_light_grid_abi_size</c> by <c>AlloyRenderer.VkDeferredSelfCheck</c>): the froxel table, the mover
/// spheres and the build's counters, the volume and its fills, whether the table is this frame's and whether the volume
/// holds its texels. Every light-grid call writes it back, so a lit pass reads the ids without a call.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightGridView
{
    public BufferId Counts, Idx, Movers, Stats;
    public ImageId Volume;
    public int Fills;
    public byte Fresh, Filled;
    private ushort _pad0;
    private uint _pad1;
}

/// <summary>What a light-grid call answers, matching <c>cx_alloy::light_grid::LightGridOut</c> (40 bytes): the status
/// (<c>RustHost.Pass*</c>), the program slots to load, whether the volume's texels are written this frame, the recorded
/// bytes, and the view.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLightGridOut
{
    public byte Status, Need, Fill;
    private byte _pad;
    public int Bytes;
    public RustAlloyLightGridView View;
}

/// <summary>One froxel build's inputs, matching <c>cx_alloy::light_grid::ClusterFrame</c> (48 bytes): the table's
/// froxels, head words, list cap and group, the mover spheres' length, the grid and light count for the LIVE line,
/// whether the rig built this frame, and the last try.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyClusterFrame
{
    public int Clusters, HeadWords, Cap, Group, MoverFloats;
    public int GridX, GridY, GridZ, Lights;
    public byte Ran, LastTry;
    private ushort _pad0;
    private uint _pad1, _pad2;
}

/// <summary>One frame's light volume, matching <c>cx_alloy::light_grid::VolumeFrame</c> (72 bytes): the words of
/// <c>AlloyLights.VolumeKey</c> (compared as bits), the grid, the walked and baked counts, the cell edge's bits and the
/// last try.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyVolumeFrame
{
    public fixed uint Key[10];
    public int W, H, D, Live, Baked;
    public uint CellBits;
    public byte LastTry;
    private byte _pad0;
    private ushort _pad1;
    private uint _pad2;
}

/// <summary>The light grid's exports (<c>rust/cx_ffi/src/alloy/pass_light_grid.rs</c>): the froxel build and the baked
/// tile-light volume. Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_LIGHT_GRID</c>, and its program slots for <c>cxrs_alloy_program_load</c>.</summary>
    internal const byte PassLightGrid = 53;
    internal const byte LightGridSlotCluster = 0, LightGridSlotVolume = 1;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_light_grid_cluster_begin(nint dev, RustAlloyClusterFrame* frame, RustAlloyLightGridOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_light_grid_cluster_record(RustAlloyFogBindSet* set, float* movers, int n, int moversGen,
                                                                     RustAlloyLightGridOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_light_grid_volume(nint dev, RustAlloyVolumeFrame* frame, RustAlloyLightGridOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_light_grid_fill(RustAlloyFogBindSet* set, RustAlloyLightGridOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_light_grid_release(nint dev, RustAlloyLightGridOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_light_grid_abi_size(byte which);
}
