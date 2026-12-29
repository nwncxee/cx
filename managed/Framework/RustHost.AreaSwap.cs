using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The area-change effect between frames, matching <c>cx_core::ui::area_swap::AreaSwapState</c> (64 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAreaSwapState
{
    public long Left, Arrived, World, Alive, Last;
    public ulong Panel, Done;
    public float Progress;
    public byte Phase;
    private byte _p0, _p1, _p2;
}

/// <summary>What a frame saw, matching <c>cx_core::ui::area_swap::AreaSwapIn</c> (40 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAreaSwapIn
{
    public long Now, Freq;
    public ulong Panel;
    public float Progress;
    public byte Enabled, World, Waiting, Style, Own, Owed;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

/// <summary>What the frame draws, matching <c>cx_core::ui::area_swap::AreaSwapOut</c> (32 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAreaSwapOut
{
    public float Time, Leave, Arrive, Progress, Seed, Veil;
    public byte Keep, Promote, Event, Shown, Hide, Style;
    private byte _p0, _p1;
}

/// <summary>The area-change effect's exports (<c>rust/cx_ffi/src/ui/area_swap.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_core::ui::area_swap::STYLE_STILL</c>: the style that moves nothing.</summary>
    internal const int AreaSwapStill = 6;

    /// <summary><c>cx_core::ui::area_swap</c>'s events.</summary>
    internal const byte AreaSwapNone = 0, AreaSwapLeft = 1, AreaSwapArrived = 2, AreaSwapDone = 3, AreaSwapLost = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_ui_area_swap_step(RustAreaSwapState* st, RustAreaSwapIn* input, RustAreaSwapOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_ui_area_swap_abi_size(byte which);

    /// <summary>One frame of the effect: true while it covers the screen.</summary>
    internal static bool AreaSwapStep(ref RustAreaSwapState st, in RustAreaSwapIn input, out RustAreaSwapOut output)
    {
        fixed (RustAreaSwapState* s = &st)
        fixed (RustAreaSwapIn* i = &input)
        fixed (RustAreaSwapOut* o = &output)
            return cxrs_ui_area_swap_step(s, i, o) != 0;
    }

    /// <summary>The mirrors above are Rust's size.</summary>
    internal static string? AreaSwapAbiMismatch()
    {
        nuint[] here = [(nuint)sizeof(RustAreaSwapState), (nuint)sizeof(RustAreaSwapIn), (nuint)sizeof(RustAreaSwapOut)];
        for (byte i = 0; i < here.Length; i++)
            if (cxrs_ui_area_swap_abi_size(i) != here[i]) return $"record {i} is {here[i]} bytes here and {cxrs_ui_area_swap_abi_size(i)} in Rust";
        return null;
    }
}
