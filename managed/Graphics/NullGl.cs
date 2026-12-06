using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Graphics;

/// <summary>
/// A Vulkan session runs the engine with no GL context. Decided once at <c>SDL_CreateWindow</c>: the window becomes a
/// Vulkan window, <c>SDL_GL_CreateContext</c> answers with a token, and every GL entry nwmain imports or GLEW resolves
/// is a CX stub (<see cref="Patch"/>). The engine keeps running its GL-shaped code against nothing.
/// </summary>
public sealed unsafe partial class NullGl : IExtenderService
{
    /// <summary>The session's decision, the SDL originals, and what the stubs remember.</summary>
    private sealed class NullGlState
    {
        public ExtenderLog? Log;
        public bool Decided, Active;
        public SdlCreateWindowFn OrigWindow;
        public SdlGlCreateContextFn OrigContext;
        public SdlGlSetSwapIntervalFn OrigSetInterval;
        public SdlGlGetSwapIntervalFn OrigGetInterval;
        public SdlGlGetDrawableSizeFn OrigDrawable;
        public RiReadPixelsFromBufferFn OrigReadPixels;
        public AurSnapshotFn OrigSnapshot;
        public byte[]? SnapshotPath;
        public int SwapInterval;
        public int Patched;
        public readonly StubState Gl = new();
        public readonly HashSet<long> Said = new();
    }

    private static NullGlState _s = new();

    /// <summary>SDL's window flags: the GL one the engine asks for, and the Vulkan one a session with no GL takes instead.</summary>
    private const uint WindowOpenGl = 0x2, WindowVulkan = 0x10000000;
    /// <summary>What <c>SDL_GL_CreateContext</c> hands the engine when there is no context: non-null, never dereferenced.</summary>
    private static readonly IntPtr ContextToken = 0xC0DE;

    /// <summary>This session has no GL context: nothing may issue GL, and the engine's GL is CX's stubs.</summary>
    internal static bool Active => _s.Active;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        NullGlState s = _s;
        s.Log = log;
        s.OrigWindow = hooks.InstallSdlCreateWindow(&OnCreateWindow);
        s.OrigContext = hooks.InstallSdlGlCreateContext(&OnCreateContext);
        s.OrigSetInterval = hooks.InstallSdlGlSetSwapInterval(&OnSetSwapInterval);
        s.OrigGetInterval = hooks.InstallSdlGlGetSwapInterval(&OnGetSwapInterval);
        s.OrigDrawable = hooks.InstallSdlGlGetDrawableSize(&OnGetDrawableSize);
        s.OrigReadPixels = hooks.InstallRiReadPixelsFromBuffer(&OnReadPixels);
        s.OrigSnapshot = hooks.InstallAurSnapshot(&OnSnapshot);
        FrameRegistry.Global.Register(FramePhase.PrePresent, SnapshotPhase, TakeSnapshot, "NullGl.snapshot", log);
        if (s.OrigWindow == null || s.OrigContext == null || s.OrigSetInterval == null || s.OrigGetInterval == null
            || s.OrigDrawable == null)
            log.Always("NullGl: SDL_CreateWindow / SDL_GL_CreateContext / the swap-interval or drawable calls did not hook -- "
                     + "a Vulkan session keeps the engine's GL context");
        SelfCheckGuard.Run("NullGl.SelfCheck", log, () => SelfCheck(log));
    }

    /// <summary>Why Alloy cannot own Vulkan presentation for this session, or null when it can. Checked before
    /// stripping the engine's GL context so an early stand-down in AlloyRenderer/GuiPass/ScreenOwner never leaves
    /// a Vulkan window with no presenter.</summary>
    internal static string? AlloyPresentRefusal(bool rendererOn, bool alloyArmed, bool guiArmed, bool screenArmed)
        => !rendererOn ? "Alloy is off this session (alloy.enabled=0, Vulkan refused, or the scene seam did not install)"
         : !alloyArmed ? "the Alloy renderer never armed (its hooks did not install)"
         : !guiArmed ? "the Alloy GUI pass never armed (screen size did not resolve or the RenderSinglePass shim stood down)"
         : !screenArmed ? "ScreenOwner did not arm (Vulkan cannot take the present from SDL_GL_SwapWindow)"
         : null;

    /// <summary>The one decision: Vulkan with Alloy armed to present and a device that passed the probe takes the
    /// engine's GL away. Anything else keeps the engine's context, and says why.</summary>
    private static bool Decide(NullGlState s)
    {
        ExtenderLog log = s.Log!;
        s.Decided = true;
        if (s.OrigContext == null || s.OrigSetInterval == null || s.OrigGetInterval == null || s.OrigDrawable == null)
            return false;
        if (AlloyPresentRefusal(CX.Alloy.Renderer.On, CX.Alloy.AlloyRenderer.ArmedForFrame,
                                CX.Alloy.GuiPass.Armed, CX.Alloy.ScreenOwner.Armed) is string whyOff)
        {
            log.Always($"NullGl: {whyOff} -- the engine keeps its GL context");
            return false;
        }
        if (VkBackend.Refusal(log) is string why)
        {
            log.Always($"NullGl: the Vulkan probe refused ({why}) -- the engine keeps its GL context this session");
            return false;
        }
        string? patched = Patch(s);
        if (patched != null)
        {
            log.Always($"NullGl: the engine's GL imports could not be redirected ({patched}) -- it keeps its GL context this session");
            return false;
        }
        s.Gl.Arm(VkBackend.ProbedVendor, VkBackend.ProbedDevice);
        log.Always($"NullGl: NO GL CONTEXT this session -- the window is a Vulkan window, {s.Patched} GL import(s) of nwmain and "
                 + $"every GLEW entry answer from CX's stubs (vendor '{VkBackend.ProbedVendor}', '{VkBackend.ProbedDevice}')");
        return true;
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnCreateWindow(byte* title, int x, int y, int w, int h, uint flags)
    {
        NullGlState s = _s;
        if (!s.Decided) s.Active = Decide(s);
        if (s.Active) flags = (flags & ~WindowOpenGl) | WindowVulkan;
        IntPtr window = s.OrigWindow(title, x, y, w, h, flags);
        if (s.Active && window == IntPtr.Zero)
            s.Log?.Always("NullGl: SDL_CreateWindow refused the Vulkan window -- the client has no window to draw to");
        return window;
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnCreateContext(IntPtr window)
    {
        NullGlState s = _s;
        return s.Active ? ContextToken : s.OrigContext(window);
    }

    [UnmanagedCallersOnly]
    private static int OnSetSwapInterval(int interval)
    {
        NullGlState s = _s;
        if (!s.Active) return s.OrigSetInterval(interval);
        s.SwapInterval = interval;
        return 0;
    }

    [UnmanagedCallersOnly]
    private static int OnGetSwapInterval()
    {
        NullGlState s = _s;
        return s.Active ? s.SwapInterval : s.OrigGetInterval();
    }

    [UnmanagedCallersOnly]
    private static void OnGetDrawableSize(IntPtr window, int* w, int* h)
    {
        NullGlState s = _s;
        if (!s.Active) { s.OrigDrawable(window, w, h); return; }
        SdlVulkanGetDrawableSizeFn vk = EngineFn.SdlVulkanGetDrawableSize;
        if (vk != null) vk(window, w, h);
        else { if (w != null) *w = 0; if (h != null) *h = 0; }
    }

    /// <summary>First time for <paramref name="key"/>: each non-trivial stub says its first answer, and only that.</summary>
    private static bool Fresh(long key)
    {
        NullGlState s = _s;
        lock (s.Said) return s.Said.Add(key);
    }

    private static void Say(string msg) => _s.Log?.Always("NullGl: " + msg);

    /// <summary>The <c>/alloy</c> line: whether the session has a GL context and what the stubs have held.</summary>
    internal static string Status()
    {
        NullGlState s = _s;
        return Describe(s.Decided, s.Active, s.Patched, s.Gl.Textures.Count, s.Gl.Buffers.Count);
    }

    /// <summary><see cref="Status"/>'s text, over the numbers it reads.</summary>
    internal static string Describe(bool decided, bool active, int patched, int textures, int buffers)
        => !decided ? "NullGl: undecided (no window yet)"
         : !active ? "NullGl: the engine has its GL context"
         : $"NullGl: no GL context; {patched} import(s) redirected, {textures} engine texture(s) held, "
         + $"{buffers} engine buffer(s) in host memory";
}
