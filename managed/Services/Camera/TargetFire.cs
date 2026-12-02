using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>Resolve a live target mode at a chosen object: thin wrapper backed by <c>cx_host::services::mouse_look</c>.</summary>
internal static unsafe partial class TargetFire
{
    internal delegate bool CoverPick(out IntPtr obj);

    private sealed class CoverState { public CoverPick? Cover; }
    private static readonly CoverState State = new();

    private const int PickObject = 2;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CoverTrampoline(nint* outObj)
    {
        if (outObj == null) return 0;
        CoverPick? cover = State.Cover;
        if (cover == null) { *outObj = 0; return 0; }
        bool ok = cover(out IntPtr o);
        *outObj = o;
        return ok ? (byte)1 : (byte)0;
    }

    internal static void SetCover(CoverPick? cover)
    {
        State.Cover = cover;
        nuint fp = cover == null ? 0 : (nuint)(delegate* unmanaged[Cdecl]<nint*, byte>)&CoverTrampoline;
        RustHost.TargetFireSetCover(fp);
    }

    internal static CoverPick? CurrentCover => State.Cover;
    internal static bool Ready => RustHost.TargetFireReady;
    internal static bool InFlight => RustHost.TargetFireInFlight;

    internal static IntPtr Live()
    {
        IntPtr app = CameraService.App();
        if (app == IntPtr.Zero) return IntPtr.Zero;
        CClientExoAppInternal intern = new CClientExoApp(app).Internal;
        return intern.IsNull ? IntPtr.Zero : intern.ActionTarget.Ptr;
    }

    internal static bool Fire(IntPtr mode, IntPtr obj) => RustHost.TargetFireExec(mode, obj);

    internal static bool OverridePick(IntPtr* obj, IntPtr point, out int verdict)
        => RustHost.TargetFireOverridePick((nint*)obj, point, out verdict);
}
