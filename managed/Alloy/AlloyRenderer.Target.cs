using System;
using CX.Alloy.Db;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>Target plumbing: the viewport, sRGB state and clear values the engine wants this frame's result
/// in, latched for the Vulkan scene target Alloy draws into.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Where the engine wants this frame's result, latched per generation rather than re-read per
    /// frame.</summary>
    internal struct Target
    {
        internal int Vp0, Vp1, Vp2, Vp3;
        internal bool Srgb;
        internal float Clear0, Clear1, Clear2, Clear3;
    }

    /// <summary>The target latch and the generation it belongs to: the camera's own viewport
    /// (<c>+0x4dc</c>/<c>+0x4e0</c>) and the GUI scale -- what the engine's own viewport is BUILT from,
    /// <c>Camera::UpscaleViewport</c>'s output scaled by <c>CAurora::GetGUIScale()</c> -- plus the enrolled Scene,
    /// for the area transition that rebuilds the engine's render targets.</summary>
    private sealed class TargetState
    {
        public Target Frame;
        public float VpW = -1f, VpH = -1f, UiScale = -1f;
        public IntPtr Scene = IntPtr.Zero;
        public bool Valid;
        /// <summary>The block the colour pass was ENTERED with, copied at the top of the pass. A second
        /// <see cref="ThisFrameTarget"/> call mid-pass is not the same answer: on a self-check frame it re-reads
        /// the engine, which mid-pass says whatever Alloy last bound.</summary>
        public Target Pass;
    }

    private static TargetState _tgt = new();

    /// <summary>Drop the latch: the next frame re-reads it. Called wherever the target behind it stops meaning
    /// anything (device loss / disarm), where a stale answer would be a draw into a dead target.</summary>
    internal static void ForgetTarget()
    {
        RustHost.P19RendererTargetForget();
        _tgt = new TargetState();
    }

    /// <summary>Read the frame's target block from the engine's own state, ahead of the colour bracket. The
    /// colour pass reads the latch this leaves, which is what lets a whole view share one recording.</summary>
    internal static void LatchFrameTarget() => ThisFrameTarget();

    /// <summary>This frame's target block. One int compare in the common case; a re-read on a generation
    /// change, and a re-read-and-compare once every <see cref="LogEvery"/> frames -- the self-check that
    /// keeps the latch honest, since every value in it is ultimately the engine's to change.</summary>
    private static ref Target ThisFrameTarget()
    {
        TargetState t = _tgt;
        bool hasScreen = GuiPass.Screen(out int sw, out int sh);
        byte status = RustHost.P19RendererTargetLatchStep(
            FrameInputs.CamViewW, FrameInputs.CamViewH, CX.Ui.Metrics.GameUiScale,
            _enrollScene, sw, sh, hasScreen, out RustRendererTargetExtentOut ext);
        if (status == RustHost.P19TargetLatchRelatched)
        {
            t.VpW = RustHost.P19RendererSanitizeF32(FrameInputs.CamViewW, 0f);
            t.VpH = RustHost.P19RendererSanitizeF32(FrameInputs.CamViewH, 0f);
            t.UiScale = RustHost.P19RendererSanitizeF32(CX.Ui.Metrics.GameUiScale, 1f);
            t.Scene = _enrollScene;
            t.Frame = default;
            t.Frame.Vp2 = ext.Width;
            t.Frame.Vp3 = ext.Height;
            t.Valid = true;
        }
        else if (status == RustHost.P19TargetLatchDrift)
        {
            _log?.Info($"AlloyRenderer: target self-check DRIFT -- latched vp " +
                       $"{t.Frame.Vp2}x{t.Frame.Vp3} srgb {t.Frame.Srgb}, GL says vp " +
                       $"{ext.Width}x{ext.Height} srgb False; adopting the live answer. The latch " +
                       "generation key is missing an edge.");
            t.Frame.Vp0 = 0; t.Frame.Vp1 = 0; t.Frame.Vp2 = ext.Width; t.Frame.Vp3 = ext.Height; t.Frame.Srgb = false;
        }
        // The clear colour is live area state (the fog colour this frame), not frame topology, so it is read
        // per frame rather than latched with the rest of the block.
        ReadClear(ref t.Frame);
        return ref t.Frame;
    }

    internal static bool Same(in Target a, in Target b)
        => a.Vp0 == b.Vp0 && a.Vp1 == b.Vp1 && a.Vp2 == b.Vp2 && a.Vp3 == b.Vp3 && a.Srgb == b.Srgb;

    /// <summary>Where the engine wants the result: viewport and the sRGB encode state. Alloy draws on Vulkan,
    /// so it cannot desync GLRender's state and has nothing to restore -- it still has to be TOLD this much.</summary>
    private static void ReadTarget(out Target t)
    {
        t = default;
        // the camera's own view size, which is the world viewport the engine sets (origin 0), linear
        float cw = RustHost.P19RendererSanitizeF32(FrameInputs.CamViewW, 0f);
        float ch = RustHost.P19RendererSanitizeF32(FrameInputs.CamViewH, 0f);
        t.Vp2 = cw > 0f && cw <= 32768f ? (int)cw : 0;
        t.Vp3 = ch > 0f && ch <= 32768f ? (int)ch : 0;
        if ((t.Vp2 <= 0 || t.Vp3 <= 0) && GuiPass.Screen(out int sw, out int sh)) { t.Vp2 = sw; t.Vp3 = sh; }
        ReadClear(ref t);
    }

    /// <summary>The target's clear COLOUR -- the area's fog colour, caught at the <c>SetFog</c> hook. The owned
    /// target starts from it. Read per frame, never latched: live area state, not frame topology.</summary>
    private static void ReadClear(ref Target t)
    {
        // GL's own clear colour is whatever last touched it (the GUI's), so the value the world wants is the
        // one the game layer hands CNWCArea::SetFog -- the area's fog COLOUR whatever the fog AMOUNT is, caught
        // at the hook as ScreenOwner.ClearRgba. Display-space, NOT linearised, and alpha 0: the post stack and
        // the GUI composite read the world target's alpha, so a 1 here is not cosmetic.
        float[] eng = ScreenOwner.ClearRgba;
        t.Clear0 = RustHost.P19RendererSanitizeF32(eng[0], 0f);
        t.Clear1 = RustHost.P19RendererSanitizeF32(eng[1], 0f);
        t.Clear2 = RustHost.P19RendererSanitizeF32(eng[2], 0f);
        t.Clear3 = 0f;
    }

    /// <summary>Snapshot the pass's target block. Once, at the top of the colour pass, after the one
    /// <see cref="ThisFrameTarget"/> read.</summary>
    private static void HoldPassTarget(in Target t) => _tgt.Pass = t;
}
