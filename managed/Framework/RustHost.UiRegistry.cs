using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One registered window as a walk sees it, as <c>cx_core::ui::registry::WindowRow</c>: copied from
/// <c>CX.Ui.Window</c> when an event or a draw starts. Flags are 0 or 1.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUiWindowRow
{
    public uint Id;
    public int Z;
    public byte Band, DrawBand, Faded, Focusable, WantsKeyboard, SuppressChords, CapturesPointer, AllowsActionCamera;
    public byte Hit, EscArea;
    private byte _pad0, _pad1;
}

public static unsafe partial class RustHost
{
    // ---- Window registry walks (cx_core::ui::registry) ----

    internal const byte UiPlanLive = 0, UiPlanModal = 1, UiPlanNonModal = 2, UiPlanKeyboardOwner = 3;
    internal const byte UiPlanBelowNui = 4, UiPlanBelowNuiOwner = 5, UiPlanBandOwner = 6, UiPlanBandSelective = 7;
    internal const byte UiPlanCapture = 8, UiPlanRoute = 9, UiPlanBlocksActionCamera = 10, UiPlanEscArea = 11;
    internal const byte UiPlanHit = 12, UiPlanFocusableHit = 13, UiPlanOverGui = 14, UiPlanDraw = 15, UiPlanDrawOver = 16;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_registry_plan(RustUiWindowRow* rows, int n, byte kind, byte band, uint* order, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_registry_pick(RustUiWindowRow* rows, int n, byte kind, byte band);

    /// <summary>Writes the indices of the rows a walk of <paramref name="kind"/> visits, in visiting order, to
    /// <paramref name="order"/> (one slot per row) and returns how many; 0 when the spans are unusable.</summary>
    internal static int UiRegistryPlan(ReadOnlySpan<RustUiWindowRow> rows, byte kind, byte band, Span<uint> order)
    {
        if (rows.IsEmpty) return 0;
        fixed (RustUiWindowRow* rp = rows)
        fixed (uint* op = order)
        {
            int n = cxrs_ui_registry_plan(rp, rows.Length, kind, band, op, order.Length);
            return n < 0 ? 0 : n;
        }
    }

    /// <summary>The index of the row a walk of <paramref name="kind"/> visits first, or -1 when it visits none.</summary>
    internal static int UiRegistryPick(ReadOnlySpan<RustUiWindowRow> rows, byte kind, byte band)
    {
        if (rows.IsEmpty) return -1;
        fixed (RustUiWindowRow* rp = rows)
            return cxrs_ui_registry_pick(rp, rows.Length, kind, band);
    }
}
