using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_panels_init(nint hooks, nint frames, nuint cxRectsCb, nuint savePosCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_set_runtime(byte inModule, byte inGame, byte alloyActive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_set_enabled(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_load_positions(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_reset_positions();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_panels_placing();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_panels_has_offsets();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_native_panels_rects(NuiSnapRect* outRects, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_panels_apply_upscale(
        nint camFacade, nint sceneFacade, float* vp, float* camVp, byte origValid, float* out10,
        float* outAppliedDx, float* outAppliedDyGl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_scene_bounds_begin();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_scene_bounds_add(nint scenePtr, float x, float y, float w, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_native_panels_scene_bounds_commit();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_panels_project_box(
        float* mvp16, float* lo3, float* hi3,
        float vx, float vy, float vw, float vh,
        float appliedDx, float appliedDyGl,
        float baseVx, float baseVy, float baseVw, float baseVh,
        float screenW, float screenH, NuiSnapRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_native_panels_debug_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_native_panels_debug_entry(
        nuint index, byte* keyOut, nuint keyCap, NuiSnapRect* rectOut);

    /// <summary>Arms moving and snapping of built-in native game panels.</summary>
    internal static bool NativePanelsInit(HookService hooks, nuint cxRectsCb, nuint savePosCb)
        => cxrs_native_panels_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, cxRectsCb, savePosCb) != 0;

    /// <summary>Updates runtime flags once per frame so offsets hold across ESC/Options while in-module and stand down at main menu.</summary>
    internal static void NativePanelsSetRuntime(bool inModule, bool inGame, bool alloyActive)
        => cxrs_native_panels_set_runtime(inModule ? (byte)1 : (byte)0, inGame ? (byte)1 : (byte)0, alloyActive ? (byte)1 : (byte)0);

    /// <summary>Syncs <c>ui.nativemove</c> enable state; turning off cancels drags and returns panels to their default spots.</summary>
    internal static void NativePanelsSetEnabled(bool on) => cxrs_native_panels_set_enabled(on ? (byte)1 : (byte)0);

    /// <summary>Loads serialized panel positions from <c>ui.nativepos</c> into Rust.</summary>
    internal static void NativePanelsLoadPositions(string? text)
    {
        if (string.IsNullOrEmpty(text))
        {
            cxrs_native_panels_load_positions(null, 0);
            return;
        }
        int maxBytes = Encoding.UTF8.GetMaxByteCount(text.Length);
        if (maxBytes <= 1024)
        {
            byte* buf = stackalloc byte[maxBytes];
            int n = Encoding.UTF8.GetBytes(text, new Span<byte>(buf, maxBytes));
            cxrs_native_panels_load_positions(buf, (nuint)n);
        }
        else
        {
            byte[] bytes = Encoding.UTF8.GetBytes(text);
            fixed (byte* p = bytes)
                cxrs_native_panels_load_positions(p, (nuint)bytes.Length);
        }
    }

    /// <summary>Clears all saved native panel positions and restores default placement.</summary>
    internal static void NativePanelsResetPositions() => cxrs_native_panels_reset_positions();

    /// <summary>True while the player is dragging a native panel or a native height handle.</summary>
    internal static bool NativePanelsPlacing => cxrs_native_panels_placing() != 0;

    /// <summary>True while any native panel has a non-zero offset (fast check for <c>GuiUpscale.Ask</c>).</summary>
    internal static bool NativePanelsHasOffsets => cxrs_native_panels_has_offsets() != 0;

    /// <summary>Writes open native panels' viewport-clipped screen rectangles into <paramref name="rects"/>.</summary>
    internal static int NativePanelsRects(Span<NuiSnapRect> rects)
    {
        fixed (NuiSnapRect* p = rects)
            return (int)Math.Min(cxrs_native_panels_rects(p, (nuint)rects.Length), (nuint)rects.Length);
    }

    /// <summary>Applies a moved native panel's screen offset to <c>Camera::UpscaleViewport</c>'s 10-float output under Alloy.</summary>
    internal static bool NativePanelsApplyUpscale(
        nint camFacade, nint sceneFacade, float* vp, float* camVp, bool origValid, float* out10,
        out float appliedDx, out float appliedDyGl)
    {
        float dx = 0f, dy = 0f;
        byte ok = cxrs_native_panels_apply_upscale(
            camFacade, sceneFacade, vp, camVp, origValid ? (byte)1 : (byte)0, out10, &dx, &dy);
        appliedDx = dx;
        appliedDyGl = dy;
        return ok != 0;
    }

    /// <summary>Begins a new frame's Alloy GUI scene bounds staging buffer.</summary>
    internal static void NativePanelsSceneBoundsBegin() => cxrs_native_panels_scene_bounds_begin();

    /// <summary>Records one drawn Alloy GUI scene's clipped screen rectangle.</summary>
    internal static void NativePanelsSceneBoundsAdd(nint scenePtr, float x, float y, float w, float h)
        => cxrs_native_panels_scene_bounds_add(scenePtr, x, y, w, h);

    /// <summary>Publishes the completed frame's Alloy GUI scene bounds.</summary>
    internal static void NativePanelsSceneBoundsCommit() => cxrs_native_panels_scene_bounds_commit();

    /// <summary>Projects a local AABB through <paramref name="mvp"/> into unshifted screen pixels and clips it to the base camera viewport and screen.</summary>
    internal static bool NativePanelsProjectBox(
        in Matrix4x4 mvp, Vector3 lo, Vector3 hi,
        float vx, float vy, float vw, float vh,
        float appliedDx, float appliedDyGl,
        float baseVx, float baseVy, float baseVw, float baseVh,
        float screenW, float screenH, out NuiSnapRect rect)
    {
        float* lo3 = stackalloc float[3] { lo.X, lo.Y, lo.Z };
        float* hi3 = stackalloc float[3] { hi.X, hi.Y, hi.Z };
        NuiSnapRect tmp = default;
        fixed (Matrix4x4* mp = &mvp)
        {
            byte ok = cxrs_native_panels_project_box(
                (float*)mp, lo3, hi3, vx, vy, vw, vh,
                appliedDx, appliedDyGl, baseVx, baseVy, baseVw, baseVh,
                screenW, screenH, &tmp);
            rect = tmp;
            return ok != 0;
        }
    }

    /// <summary>Number of currently tracked live native panels (diagnostic).</summary>
    internal static int NativePanelsDebugCount() => (int)cxrs_native_panels_debug_count();

    /// <summary>Reads one live native panel's key and clipped screen rect (diagnostic).</summary>
    internal static bool NativePanelsDebugEntry(int index, out string key, out NuiSnapRect rect)
    {
        byte* buf = stackalloc byte[64];
        NuiSnapRect tmp = default;
        nuint n = cxrs_native_panels_debug_entry((nuint)index, buf, 64, &tmp);
        rect = tmp;
        if (n == 0) { key = ""; return false; }
        key = Encoding.UTF8.GetString(buf, (int)n);
        return true;
    }
}
