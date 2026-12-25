using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Framework;

namespace CX.Services;

/// <summary>The client quitting (<c>RenderInterface::Shutdown</c>, after the frame loop): the Vulkan swapchain and
/// surface are released there, so the driver's exit handler finds nothing to clean against a display SDL has closed.
/// Hooked and orchestrated in <c>ClientExitRustService</c> via <see cref="RustHost"/>.</summary>
public sealed unsafe class ClientExit : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        nint onQuit = (nint)(delegate* unmanaged[Cdecl]<void>)&OnQuit;
        if (OperatingSystem.IsLinux())
        {
            nint setOrig = (nint)(delegate* unmanaged[Cdecl]<nuint, void>)&SetCrashOrig;
            nint quitting = (nint)(delegate* unmanaged[Cdecl]<void>)&CrashQuitting;
            RustHost.ClientExitInit(hooks, onQuit, cx_crash_handler_thunk(), setOrig, quitting);
        }
        else
        {
            RustHost.ClientExitInit(hooks, onQuit, 0, 0, 0);
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnQuit() => Quit();

    /// <summary>What must be done while the client still has its window. The threads of the extender go on until the process ends:
    /// none is waited for.</summary>
    internal static void Quit()
    {
        KnobFile.Flush();
        KeptBlock.Settle();
        CX.Services.ChatLog.ChatLogService.Quit();
        CX.Services.Anim.LegRecorder.Quit();
        AlloyDevice.VulkanMade?.ReleaseWindow();
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void SetCrashOrig(nuint orig) => cx_crash_handler_set_orig((nint)orig);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CrashQuitting() => cx_crash_quitting();

    [DllImport("cxthunk")] private static extern IntPtr cx_crash_handler_thunk();
    [DllImport("cxthunk")] private static extern void cx_crash_handler_set_orig(nint orig);
    [DllImport("cxthunk")] private static extern void cx_crash_quitting();
}
