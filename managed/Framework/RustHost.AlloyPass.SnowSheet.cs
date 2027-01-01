using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What a frame asks the near snow surface with, matching <c>cx_core::alloy::pass::snow_sheet::SheetAsk</c> (40
/// bytes): what the camera looks at, how much of the ground the snow covers and how deep it lies at full cover, the area's far
/// corner; the setting is on, the frame is the player's own view of a lit world, the cover maps hold this frame's.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySheetAsk
{
    public Vector3 Focus;
    public float Cover, FullM;
    public Vector2 Extent;
    public byte On, View, Maps;
    private byte _p0;
    private uint _p1, _p2;
}

/// <summary>The world box of a thing that can move, or of a part that is water, matching
/// <c>cx_core::alloy::pass::snow_sheet::SheetBox</c> (28 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySheetBox
{
    public Vector3 Min, Max;
    /// <summary>1 for a door.</summary>
    public uint Door;
}

/// <summary>Where the surface lies, matching <c>cx_core::alloy::pass::snow_sheet::SheetPlan</c> (536 bytes): the two grids'
/// corners and cells, the focus and the deepest the snow stands, the area, the boxes water lies in and its height in each, what
/// is to stay clear of snow, and how many of both there are.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySheetPlan
{
    public Grids Grid;
    public Vector4 Focus, Area;
    public Waters Water;
    public Vector4 WaterZ;
    public Things Item;
    public int NItems, NWaters;

    [InlineArray(2)]
    internal struct Grids { private Vector4 _grid; }

    [InlineArray(4)]
    internal struct Waters { private Vector4 _box; }

    [InlineArray(24)]
    internal struct Things { private Vector4 _item; }
}

/// <summary>What the surface's record answers, matching <c>cx_alloy::snow_sheet::SheetOut</c> (8 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySheetOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Bytes;
}

/// <summary>Bridge to the near snow surface (<c>rust/cx_alloy/src/snow_sheet</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_snow_sheet.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_SNOW_SHEET</c>, and its one program slot.</summary>
    internal const byte PassSnowSheet = 59, SheetSlotVertices = 0;
    /// <summary><c>cx_core::alloy::pass::snow_sheet</c>'s <c>IMAGE_W</c> and <c>IMAGE_H</c>, the image the vertices are worked out
    /// into, and <c>VERTICES</c>, what one draw of the surface runs over.</summary>
    internal const int SheetImageW = 254, SheetImageH = 128, SheetVertices = 265776;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_snow_sheet_draws(RustAlloySheetAsk* ask);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_snow_sheet_plan(RustAlloySheetAsk* ask, RustAlloySheetBox* things, uint nThings,
                                                           RustAlloySheetBox* waters, uint nWaters, RustAlloySheetPlan* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_snow_sheet_begin(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_snow_sheet_stand_down(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_snow_sheet_record(RustAlloyFogBindSet* set, uint image, RustAlloySheetOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_snow_sheet_abi_size(byte which);
}
