using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>Thin C# bridge to <c>cx_host::services::ui::native_panels</c>, which measures viewport-clipped
/// rectangles for open native game panels, moves and persists them, snaps them two-way against CX and server
/// NUI windows, and snaps native height handles.</summary>
internal static unsafe class NativePanelsBridge
{
    private const int MaxRects = 64;

    private sealed class BridgeState
    {
        public bool Saving;
    }

    private static readonly BridgeState _s = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _ = (log, UiKnobs.NativeMove, UiKnobs.NativePos);
        RustHost.NativePanelsInit(
            hooks,
            (nuint)(delegate* unmanaged[Cdecl]<NuiSnapRect*, nuint, nuint>)&OnCxRects,
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnSavePos);
        SyncSavedPositions();
        SyncEnabled();
        WindowSnap.RegisterPlacing(static () => RustHost.NativePanelsPlacing);
    }

    internal static void SyncRuntime(bool inModule, bool inGame, bool alloyActive)
        => RustHost.NativePanelsSetRuntime(inModule, inGame, alloyActive);

    internal static void SyncEnabled()
        => RustHost.NativePanelsSetEnabled(UiKnobs.NativeMove.V);

    internal static void SyncSavedPositions()
    {
        if (_s.Saving) return;
        RustHost.NativePanelsLoadPositions(UiKnobs.NativePos.V);
    }

    internal static void Reset() => RustHost.NativePanelsResetPositions();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint OnCxRects(NuiSnapRect* dst, nuint cap)
        => (nuint)WindowSnap.Fill(RustHost.NuiPlaceBuffer(dst, cap, MaxRects));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnSavePos(byte* ptr, nuint len)
    {
        string value = ptr == null || len == 0 ? "" : Encoding.UTF8.GetString(ptr, (int)len);
        _s.Saving = true;
        try { UiKnobs.NativePos.Set(value); }
        finally { _s.Saving = false; }
    }
}
