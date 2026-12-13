using System;
using CX.Framework;

namespace CX.Graphics;

/// <summary>The game's SDL window, as the engine's swap names it, and its native handles for a Vulkan surface --
/// asked of SDL, so no GL context is needed to find the window.</summary>
internal static class SdlWindow
{
    /// <summary>The engine's swap names its window: the one every present goes to.</summary>
    internal static void Note(IntPtr window) => RustHost.P16SdlNoteWindow(window);

    /// <summary>The X display and window (Windows: no display, the HWND), or why not.</summary>
    internal static string? Native(out IntPtr display, out IntPtr window)
    {
        display = window = IntPtr.Zero;
        byte err = RustHost.P16SdlNativeHandles(out RustSdlWmResult res);
        return err switch
        {
            RustHost.SdlWmOk => SetHandles(res, out display, out window),
            RustHost.SdlWmErrNoWindow => "the engine has presented no window yet",
            RustHost.SdlWmErrUnresolved => "SDL_GetVersion/SDL_GetWindowWMInfo did not resolve",
            RustHost.SdlWmErrRefused => "SDL_GetWindowWMInfo refused the window",
            RustHost.SdlWmErrWrongSubsystem =>
                $"the window is on SDL subsystem {res.Subsystem}, not {(OperatingSystem.IsWindows() ? "Windows" : "X11")}",
            RustHost.SdlWmErrNullHandle => "SDL named a null window handle",
            _ => "SDL_GetWindowWMInfo refused the window",
        };
    }

    private static string? SetHandles(in RustSdlWmResult res, out IntPtr display, out IntPtr window)
    {
        display = unchecked((nint)res.Display);
        window = unchecked((nint)res.Window);
        return null;
    }
}
