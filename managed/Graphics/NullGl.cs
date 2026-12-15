using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Graphics;

/// <summary>
/// A Vulkan session runs the engine with no GL context. Decided once at <c>SDL_CreateWindow</c>: the window becomes a
/// Vulkan window, <c>SDL_GL_CreateContext</c> answers with a token, and every GL entry nwmain imports or GLEW resolves
/// is a native Rust stub (<see cref="Patch"/>). All 7 SDL/engine hooks, the PrePresent snapshot participant, and stub
/// runtime state live in <c>NullGlRustService</c> (<c>rust/cx_host/src/services/null_gl.rs</c>).
/// </summary>
public sealed unsafe partial class NullGl : IExtenderService
{
    /// <summary>Managed lifetime owner holding the session log for callbacks invoked by <c>NullGlRustService</c>.</summary>
    private sealed class NullGlState
    {
        public ExtenderLog? Log;
    }

    private static readonly NullGlState _s = new();

    /// <summary>This session has no GL context: nothing may issue GL, and the engine's GL is CX's stubs.</summary>
    internal static bool Active => RustHost.P16NullGlActive;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        var cbs = new NullGlManagedCallbacks
        {
            DecideAndPatch = (nuint)(delegate* unmanaged[Cdecl]<int>)&OnDecideAndPatch,
            ReadPixelsVk = (nuint)(delegate* unmanaged[Cdecl]<int, int, int, int, int, byte*, void>)&OnReadPixelsVk,
            HasVkScreen = (nuint)(delegate* unmanaged[Cdecl]<byte>)&HasVkScreen,
            DrawableSizeVk = (nuint)(delegate* unmanaged[Cdecl]<IntPtr, int*, int*, void>)&OnDrawableSizeVk,
            ForgetEngineTex = (nuint)(delegate* unmanaged[Cdecl]<uint, void>)&OnForgetEngineTex,
        };
        _ = RustHost.P16NullGlInit(hooks, in cbs);
        SelfCheckGuard.Run("NullGl.SelfCheck", log, () => SelfCheck(log));
    }

    /// <summary>Why Alloy cannot own Vulkan presentation for this session, or null when it can. Checked before
    /// stripping the engine's GL context so an early stand-down in AlloyRenderer/GuiPass/ScreenOwner never leaves
    /// a Vulkan window with no presenter.</summary>
    internal static string? AlloyPresentRefusal(bool rendererOn, bool alloyArmed, bool guiArmed, bool screenArmed)
        => RustHost.P16NullGlRefusalCode(rendererOn, alloyArmed, guiArmed, screenArmed) switch
        {
            1 => "Alloy is off this session (alloy.enabled=0, Vulkan refused, or the scene seam did not install)",
            2 => "the Alloy renderer never armed (its hooks did not install)",
            3 => "the Alloy GUI pass never armed (screen size did not resolve or the RenderSinglePass shim stood down)",
            4 => "ScreenOwner did not arm (Vulkan cannot take the present from SDL_GL_SwapWindow)",
            _ => null,
        };

    /// <summary>The one decision invoked by <c>NullGlRustService</c> at <c>SDL_CreateWindow</c>: Vulkan with Alloy
    /// armed to present and a device that passed the probe takes the engine's GL away. Returns the patched import
    /// count (&gt; 0) when active, or 0 to keep the engine's GL context.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int OnDecideAndPatch()
    {
        ExtenderLog? log = _s.Log;
        if (log == null) return 0;
        if (CX.Alloy.ModelCompile.HeadlessActive)
        {
            string? hErr = Patch(out int hPatched);
            if (hErr != null)
            {
                log.Always($"NullGl: headless model-compile GL stub patch failed ({hErr})");
                return 0;
            }
            RustHost.P16NullGlArmStrings("NWNCX:EE", "Headless Model Compiler");
            log.Info($"NullGl: headless model-compile mode -- {hPatched} GL import(s) stubbed, no GPU/GL context");
            return hPatched;
        }
        if (AlloyPresentRefusal(CX.Alloy.Renderer.On, CX.Alloy.AlloyRenderer.ArmedForFrame,
                                CX.Alloy.GuiPass.Armed, CX.Alloy.ScreenOwner.Armed) is string whyOff)
        {
            log.Always($"NullGl: {whyOff} -- the engine keeps its GL context");
            return 0;
        }
        if (VkBackend.Refusal(log) is string why)
        {
            log.Always($"NullGl: the Vulkan probe refused ({why}) -- the engine keeps its GL context this session");
            return 0;
        }
        string? patchedErr = Patch(out int patched);
        if (patchedErr != null)
        {
            log.Always($"NullGl: the engine's GL imports could not be redirected ({patchedErr}) -- it keeps its GL context this session");
            return 0;
        }
        RustHost.P16NullGlArmStrings(VkBackend.ProbedVendor, VkBackend.ProbedDevice);
        log.Always($"NullGl: NO GL CONTEXT this session -- the window is a Vulkan window, {patched} GL import(s) of nwmain and "
                 + $"every GLEW entry answer from CX's stubs (vendor '{VkBackend.ProbedVendor}', '{VkBackend.ProbedDevice}')");
        return patched;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnDrawableSizeVk(IntPtr window, int* w, int* h)
    {
        SdlVulkanGetDrawableSizeFn vk = EngineFn.SdlVulkanGetDrawableSize;
        if (vk != null) vk(window, w, h);
        else { if (w != null) *w = 0; if (h != null) *h = 0; }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnForgetEngineTex(uint name) => CX.Alloy.GuiPassVk.ForgetEngine(name);

    /// <summary>First time for <paramref name="key"/>: each non-trivial stub says its first answer, and only that.</summary>
    private static bool Fresh(long key) => RustHost.P16NullGlFresh(key);

    private static void Say(string msg) => _s.Log?.Always("NullGl: " + msg);

    /// <summary>The <c>/alloy</c> line: whether the session has a GL context and what the stubs have held.</summary>
    internal static string Status()
    {
        RustNullGlStatus s = RustHost.P16NullGlStatus();
        return Describe(s.Decided != 0, s.Active != 0, s.Patched, (int)s.Textures, (int)s.Buffers);
    }

    /// <summary><see cref="Status"/>'s text, over the numbers it reads.</summary>
    internal static string Describe(bool decided, bool active, int patched, int textures, int buffers)
        => !decided ? "NullGl: undecided (no window yet)"
         : !active ? "NullGl: the engine has its GL context"
         : $"NullGl: no GL context; {patched} import(s) redirected, {textures} engine texture(s) held, "
         + $"{buffers} engine buffer(s) in host memory";
}
