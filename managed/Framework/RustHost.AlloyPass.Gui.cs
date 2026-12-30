using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Rhi;
using CX.Ui;

namespace CX.Framework;

/// <summary>A resolved image and sampler, matching <c>cx_alloy::gui::GuiBind</c> (8 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiBind
{
    public ImageId Image;
    public SamplerId Sampler;
}

/// <summary>A window command's texture and palette, matching <c>cx_alloy::gui::GuiWinBind</c> (16 bytes); a null image
/// reads the stand-in.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiWinBind
{
    public RustAlloyGuiBind Tex, Pal;
}

/// <summary>One captured GUI layer, matching <c>cx_alloy::gui::GuiLayer</c> (60 bytes): its viewport and scissor, its
/// draws, its depth range, the GL texture it draws into (0: the screen), the model view that stands for it
/// (<see cref="RustHost.GuiViewScreen"/>, <see cref="RustHost.GuiViewReleased"/> or its slot) and whether it clears.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiLayer
{
    public int X, Y, W, H, SX, SY, SW, SH, First, Count;
    public float Near, Far;
    public uint Target;
    public int View;
    public byte Clear;
    private byte _p0, _p1, _p2;
}

/// <summary>One captured GUI draw resolved for the recorder, matching <c>cx_alloy::gui::GuiDraw</c> (120 bytes): its
/// geometry, the programs it runs (<see cref="RustHost.GuiNoProg"/>: Alloy's GUI program), the content row it reads,
/// the textures it samples, its GL state and <c>D_*</c> flags; Rust answers its <c>ROUTE_*</c> bits in
/// <see cref="Route"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiDraw
{
    public VertexLayoutId Layout;
    public BufferId Vtx, Idx;
    public uint Prog, Front, Accum;
    public int Count, First, BaseVertex, ConAt, Row, Slots, TexName, EnvName, MapsAt;
    public uint Prim, Src, Dst, Flags;
    public float ModelZ, Discard;
    public RustAlloyGuiBind Tex, Env;
    public float R, G, B, A;
    public byte Route;
    private byte _p0, _p1, _p2;
}

/// <summary>A model view's targets, matching <c>cx_alloy::gui::GuiView</c> (48 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiView
{
    public ImageId Colour, Depth, Black, White;
    public int W, H;
    public uint Tex;
    public byte Closed;
    private byte _p0, _p1, _p2;
    public float BgR, BgG, BgB, BgA;
}

/// <summary>A GUI flush's frame, matching <c>cx_alloy::gui::GuiFrame</c> (96 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiFrame
{
    public ImageId Screen, Depth;
    public int W, H;
    public BufferId Loose;
    public int LooseCap, UniformAlign;
    public BufferId Recs, ConRows;
    public int ConBytes;
    public ImageId StandIn, MapStandIn, StandInCube, Palette;
    public SamplerId Linear, Nearest;
    public int EngineBytes, BoneStart, TimeOfDay;
    public float CoverCut;
    public int A2c, MaxSamples;
    public byte Gamma, Boot, Armed, OrderFree, ScreenFmt;
    /// <summary>1: the screen's alpha holds how much of the world still shows (<see cref="CX.Alloy.FrameGen.WorldAlpha"/>).</summary>
    public byte WorldAlpha;
    private byte _p0, _p1;
}

/// <summary>A matrix of 16 floats.</summary>
[InlineArray(16)]
internal struct RustAlloyMat4 { private float _e; }

/// <summary>CX's windows over the screen, matching <c>cx_alloy::gui::GuiWin</c> (180 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiWin
{
    public ImageId Screen, Depth;
    public int PresentW, PresentH, ViewW, ViewH;
    public BufferId Vtx;
    public VertexLayoutId Layout;
    public ImageId SceneDepth;
    public byte Scene, Fmt;
    private byte _p0, _p1;
    public float NoSceneTest;
    public RustAlloyMat4 Ortho, Vp;
    public float DepthK0, DepthK1;
}

/// <summary>The theme reveal, matching <c>cx_alloy::gui::GuiTheme</c> (56 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiTheme
{
    public ImageId Target, Depth, Snap;
    public int W, H;
    public float WaveX, WaveY, WaveZ, WaveW, GlowR, GlowG, GlowB, GlowA;
    public byte Fmt;
    private byte _p0, _p1, _p2;
}

/// <summary>The area-change effect's terms, matching <c>cx_alloy::gui::GuiSwap</c> (220 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiSwap
{
    public ImageId Target, Depth, Old, OldDepth, New, NewDepth;
    public int W, H;
    public Matrix4x4 OldInvVp, NewInvVp;
    public Vector4 OldAt, NewAt, When;
    public float Seed, Alpha;
    public byte Fmt, Style, Words;
    private byte _p0;
}

/// <summary>What a GUI step answered, matching <c>cx_alloy::gui::GuiOut</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyGuiOut
{
    public byte Status;
    private byte _p0;
    /// <summary>The model views, a bit each, that drew without something of theirs that is still to come.</summary>
    public ushort Late;
    public int Bytes, Drawn, Skipped, NoLayout, ArenaNeed;
}

/// <summary>A flush's captured lists, matching <c>cx_ffi::alloy::pass_gui::GuiArrays</c> (64 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyGuiArrays
{
    public RustAlloyGuiLayer* Layers;
    public nuint LayerN;
    public RustAlloyGuiDraw* Draws;
    public nuint DrawN;
    public RustAlloyGuiBind* Maps;
    public nuint MapN;
    public float* Recs;
    public nuint RecN;
}

/// <summary>The GUI pass's exports (<c>rust/cx_ffi/src/alloy/pass_gui.rs</c>, pass 70): programs loaded by id, a flush
/// begun once, then its clear, layer runs, CX's windows and the theme reveal recorded each in one call.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_GUI</c>.</summary>
    internal const byte PassGui = 70;
    /// <summary><c>cx_alloy::gui</c>'s program ids: the fixed ones, a window kind's (<see cref="GuiProgWindow"/> + kind),
    /// the first of the content pairs and weighted variants the shim numbers, and none.</summary>
    internal const uint GuiProgGui = 0, GuiProgSolve = 1, GuiProgTheme = 2, GuiProgModelResolve = 3, GuiProgCoverSeed = 4,
                         GuiProgCoverResolve = 5, GuiProgWindow = 6, GuiProgAreaSwap = 11, GuiProgDynamic = 16, GuiNoProg = uint.MaxValue;
    internal const int GuiMaxViews = 14, GuiMaps = 10, GuiViewScreen = -1, GuiViewReleased = -2;
    /// <summary><c>cx_alloy::gui</c>'s draw flags.</summary>
    internal const uint GuiIndexed = 1, GuiBlend = 2, GuiDepthTest = 4, GuiDepthWrite = 8, GuiCull = 16, GuiArena = 32,
                         GuiContent = 64, GuiTwin = 128, GuiBlended = 256, GuiCutout = 512, GuiModelCoverage = 1024,
                         GuiSplit = 2048, GuiAccumOk = 4096, GuiBindlessTex = 8192, GuiBindlessEnv = 16384, GuiWeighted = 32768;
    /// <summary><c>cx_alloy::gui</c>'s route bits, answered per draw.</summary>
    internal const byte GuiRouteFallback = 1, GuiRouteCaptured = 2, GuiRouteSolid = 4, GuiRouteFringe = 8, GuiRouteSorted = 16,
                        GuiRouteWeighted = 32, GuiRouteCoverage = 64;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_gui_drop(nint dev, uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_gui_has(uint id);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_gui_prewarm(nint dev, uint kind, uint layout, byte fmt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_gui_release(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_begin(nint dev, RustAlloyGuiFrame* frame, RustAlloyGuiView* views, nuint viewN,
                                                     EngineBlockPacked* engine);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_clear(nint dev, float* rgba, RustAlloyGuiOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_record(nint dev, RustAlloyGuiArrays* arrays, uint from, uint to, RustAlloyGuiOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_windows(nint dev, RustAlloyGuiWin* win, UiCmd* cmds, nuint cmdN, RustAlloyGuiWinBind* binds,
                                                       nuint bindN, int* rows, nuint rowN, RustAlloyGuiOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_theme(nint dev, RustAlloyGuiTheme* theme, RustAlloyGuiOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_swap(nint dev, RustAlloyGuiSwap* swap, RustAlloyGuiOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_gui_swap_ready(nint dev, byte fmt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_gui_abi_size(byte which);

    /// <summary>The mirrors above, and the UI's command, are Rust's size (in <c>cxrs_alloy_gui_abi_size</c>'s order).</summary>
    internal static string? GuiAbiMismatch()
    {
        nuint[] here =
        [
            (nuint)sizeof(RustAlloyGuiBind), (nuint)sizeof(RustAlloyGuiLayer), (nuint)sizeof(RustAlloyGuiDraw),
            (nuint)sizeof(RustAlloyGuiView), (nuint)sizeof(RustAlloyGuiFrame), (nuint)sizeof(UiCmd), (nuint)sizeof(RustAlloyGuiWin),
            (nuint)sizeof(RustAlloyGuiTheme), (nuint)sizeof(RustAlloyGuiOut), (nuint)sizeof(RustAlloyGuiArrays), (nuint)sizeof(RustAlloyGuiWinBind),
            (nuint)sizeof(RustAlloyGuiSwap),
        ];
        for (byte i = 0; i < here.Length; i++)
            if (cxrs_alloy_gui_abi_size(i) != here[i]) return $"record {i} is {here[i]} bytes here and {cxrs_alloy_gui_abi_size(i)} in Rust";
        return null;
    }
}
