using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><c>Gob::Animate</c> @0x59d8c0's gate: past the behaviour solve, an object out of view with a model not
/// effect-classified advances no clock and fires no event. Alloy's view is the frustum, not the engine's BSP flag,
/// widened by the shadows and moving lights it carries in. Off with <c>alloy.animdist</c> 0. The test itself is Rust's
/// (<c>cx_core::alloy::db::transforms::view</c>). ponytail: <c>Gob+0xf0</c>
/// also exempts an object and has no writer but the constructor in the dump, so nothing here reads it.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>The view a world walk holds objects against, and the tree fact only C# knows.</summary>
    private sealed class ViewGateState
    {
        public bool On { get => _place.Gate->On != 0; set => _place.Gate->On = value ? 1 : 0; }
        /// <summary>The lamps whose lit sphere reaches the view.</summary>
        public int LampCount => _place.Gate->LampsN;
    }
    private static readonly ViewGateState _view = new();

    /// <summary>One walk over the objects of <paramref name="scene"/>: who is stepped and how, with what is in view of the world, is Rust's; here is what
    /// that goes by. The view is the WORLD's by name -- <c>FrameInputs</c> holds whichever view drew last, a panel's with a 3D panel open -- and
    /// without one, or with one that does not invert, everybody is stepped at full rate and keeps the level it has. One that is not a perspective
    /// one stands the view gate down. The period line counts all of it.</summary>
    private static void Walk(DbId scene, bool world, float dt)
    {
        var by = new StepInput { Scene = scene, Dt = dt, Interface = GuiScaleNow() };
        Span<Vector3> at = default;
        if (world)
        {
            ref readonly AlloyView wv = ref AlloyCamera.WorldView;
            (by.Dist, by.Player) = (Renderer.AnimDist.V, ResolvePlayerRoot(scene.Index));
            if (wv.Valid && Matrix4x4.Invert(wv.View, out Matrix4x4 inv))
            {
                (by.EyeKnown, by.Eye) = (true, inv.Translation);
                (by.Levels, by.LevelReach, by.LevelBand) = (LodEnabled, LodReach(), Renderer.LodHyst.V);
                if (by.Dist > 0f) by.LooksKnown = Looks(in wv, in inv, out by.Looks);
                if (by.LooksKnown)
                {
                    at = FrameInputs.LocalLightPos.AsSpan();
                    (by.LitN, by.LitFocus, by.LitFar) = (Math.Min(FrameInputs.LocalLightCount, at.Length), FrameInputs.HasFocus ? FrameInputs.Focus : by.Eye, Shadows.CubeDist.V);
                }
            }
        }
        int depth = _steps.Head->Depth;
        SayMoment();
        StepAsks what;
        fixed (Vector3* pos = at) fixed (float* reach = FrameInputs.LocalLightRange.AsSpan())
        {
            by.LitPos = pos;
            by.LitReach = reach;
            what = cxrs_steps_animate(_stepper, &by);
        }
        Heard(what, depth);
        if (world && !by.EyeKnown && _head->LodN > 0) _lodPeriod.NoCamera++;
    }

    /// <summary>What the world's view <paramref name="wv"/> with the camera <paramref name="inv"/> has in it; false, and counted, when there is no
    /// telling.</summary>
    private static bool Looks(in AlloyView wv, in Matrix4x4 inv, out XformLooks looks)
    {
        looks = default;
        if (!wv.Perspective) { _census.UngatedWalks++; return false; }
        looks = Looks(inv.Translation, Vector3.TransformNormal(-Vector3.UnitZ, inv), wv.Fovy, wv.Aspect, wv.Near, wv.Far,
                      FrameInputs.SunDir, FrameInputs.HasSun && !FrameInputs.Interior, Shadows.Dist.V);
        return true;
    }

    /// <summary>A camera at <paramref name="pos"/> (angles in degrees) and a sun travelling
    /// <paramref name="sun"/>, whose shadows run <paramref name="longestShadow"/> at most.</summary>
    private static XformLooks Looks(Vector3 pos, Vector3 fwd, float fovy, float aspect, float near, float far,
                                    Vector3 sun, bool hasSun, float longestShadow)
        => new() { Pos = pos, Fwd = fwd, Fovy = fovy, Aspect = aspect, Near = near, Far = far, Sun = sun, Longest = hasSun ? longestShadow : 0f };
}
