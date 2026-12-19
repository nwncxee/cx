using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The area-transition highlight, owned. Vanilla (<c>Scene::DoHighlightTriggers</c> @0x462310)
/// stencils the trigger's extruded outline as a shadow volume and alpha-blends a frustum hull through it,
/// which needs a STENCIL buffer -- and a missing one paints the whole screen. This asks the same question in
/// one fullscreen pass with no stencil: the world point under each pixel against the prism, in DISPLAY space.</summary>
internal static unsafe partial class TriggerHighlight
{
    /// <summary>Highlighted triggers per frame, and outline points across all of them. In play the count is
    /// one -- the trigger under the cursor -- because every other trigger in the bucket carries alpha 0.
    /// ponytail: past either cap the rest of the triggers go unhighlighted for the frame; a census would be
    /// the reason to raise them, not a guess.</summary>
    private const int MaxTriggers = 8, MaxPoints = 512;

    /// <summary>The SSBO layout the fragment stage reads: <c>MaxTriggers</c> headers, then
    /// <c>MaxTriggers</c> colours, then the points. Mirrors <c>CX_TRIG_MAX</c> in
    /// <c>cx_hilitetrig_f.glsl</c>; <see cref="SelfCheck"/> is what keeps the two from drifting.</summary>
    private const int PointBase = 2 * MaxTriggers;
    private const int Vec4s = PointBase + MaxPoints;
    private const uint BindTrig = SsboSlots.Trig;

    private static readonly Vector4[] _stage = new Vector4[Vec4s];
    private static int _count, _points;
    /// <summary>Enrolments that took at least one trigger (a non-zero highlight alpha), and draws that drew one,
    /// for the DB period line.</summary>
    internal static long Enrolled, Drawn;

    /// <summary>Once per world frame, on the game thread and BEFORE the frame anchor: snapshot the highlighted
    /// triggers from <see cref="Db.DbTriggers"/>' copies, never the engine objects. No in-view test: an unseen prism
    /// adds nothing. The filter is the ALPHA, 0.0 for every trigger nobody points at.</summary>
    internal static void Enroll()
    {
        _count = 0; _points = 0;
        int n = Db.DbTriggers.Count;
        for (int i = 0; i < n && _count < MaxTriggers; i++)
        {
            Db.DbTriggers.Entry t = Db.DbTriggers.At(i);
            if (!t.Highlighted || !t.Half) continue;
            float alpha = t.Colour.W;
            if (!(alpha > 0f)) continue;
            Vector3[] pts = t.Outline;
            int np = pts.Length;
            if (np < 3 || _points + np > MaxPoints) continue;
            float zmin = float.MaxValue, zmax = float.MinValue;
            for (int p = 0; p < np; p++)
            {
                Vector3 w = pts[p];
                _stage[PointBase + _points + p].X = w.X;
                _stage[PointBase + _points + p].Y = w.Y;
                zmin = MathF.Min(zmin, w.Z); zmax = MathF.Max(zmax, w.Z);
            }
            float h = t.Height;
            _stage[_count] = new Vector4(_points, np, zmin - h, zmax + h);
            _stage[MaxTriggers + _count] = t.Colour;
            _points += np;
            _count++;
        }
        if (_count > 0) Enrolled++;
    }

    /// <summary>The fragment stage, over the full-screen vertex stage.</summary>
    internal const string Fs = "cx_hilitetrig_f.glsl";

    /// <summary>The pass on Vulkan, over the screen after the post stack (Rust's record, <c>cx_alloy::highlight</c>): the
    /// staged outlines uploaded, then the frame's jittered depth read back at the unjittered pixel and placed through the
    /// unjittered <paramref name="vpClean"/>, so a decal edge stays put.</summary>
    internal static void DrawVk(VkBackend vk, CommandList cl, ImageId screen, ImageId depth, in Matrix4x4 vpClean, int* display,
                                ExtenderLog log)
    {
        if (_count == 0 || depth.IsNull) return;
        RustAlloyHlFrame f = AlloyRenderer.VkHlFrame(RustHost.HlTrigger, depth, in vpClean, display);
        f.Screen = screen.Value;
        f.ScreenFmt = (byte)PostChainVk.FormatOf(screen);
        f.TrigCount = _count;
        f.TrigPoints = _points;
        ReadOnlySpan<byte> staged = MemoryMarshal.AsBytes(new ReadOnlySpan<Vector4>(_stage, 0, PointBase + _points));
        RustAlloyHlOut o = AlloyRenderer.VkHlRun(vk, cl, ref f, staged, log);
        if (o.Status == RustHost.PassRecorded && o.Skipped == 0) Drawn++;
    }

    /// <summary>The SSBO layout is written twice -- here and in the GLSL -- and a silent disagreement reads
    /// every trigger's outline at its neighbour's offset. Asserted, not commented.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        string src = ShaderSource.Get(Fs);
        bool ok = src.Contains($"CX_TRIG_MAX = {MaxTriggers};")
               && src.Contains($"binding = {BindTrig})");
        log.Info(ok ? $"TriggerHighlight.SelfCheck: passed (CX_TRIG_MAX {MaxTriggers}, binding {BindTrig})"
                    : "TriggerHighlight.SelfCheck: FAILED -- cx_hilitetrig_f.glsl disagrees with the staged "
                    + "SSBO layout; the trigger highlight would read an outline at the wrong offset");
        return ok;
    }
}
