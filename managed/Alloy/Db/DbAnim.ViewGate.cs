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
        /// <summary>The object holds a light part, scanned once per part range.</summary>
        public readonly bool[] HasLight = new bool[SceneDb.MaxObjects];
    }
    private static readonly ViewGateState _view = new();

    /// <summary>Latch the world view for this walk. A view that is not a perspective one stands the gate down, and
    /// the period line counts it. It is the world's by name: <c>FrameInputs</c> holds whichever view drew last.</summary>
    private static void ViewBegin(in AlloyView wv)
    {
        _view.On = false;
        if (!wv.Perspective || !Matrix4x4.Invert(wv.View, out Matrix4x4 inv))
        {
            _census.UngatedWalks++;
            return;
        }
        Vector3 eye = inv.Translation;
        XformLooks looks = Looks(eye, Vector3.TransformNormal(-Vector3.UnitZ, inv), wv.Fovy, wv.Aspect, wv.Near, wv.Far,
                                 FrameInputs.SunDir, FrameInputs.HasSun && !FrameInputs.Interior, Shadows.Dist.V);
        ViewLook(&looks, FrameInputs.HasFocus ? FrameInputs.Focus : eye, Shadows.CubeDist.V);
    }

    /// <summary>A camera at <paramref name="pos"/> (angles in degrees) and a sun travelling
    /// <paramref name="sun"/>, whose shadows run <paramref name="longestShadow"/> at most.</summary>
    private static XformLooks Looks(Vector3 pos, Vector3 fwd, float fovy, float aspect, float near, float far,
                                    Vector3 sun, bool hasSun, float longestShadow)
        => new() { Pos = pos, Fwd = fwd, Fovy = fovy, Aspect = aspect, Near = near, Far = far, Sun = sun, Longest = hasSun ? longestShadow : 0f };

    /// <summary>Holds objects against <paramref name="looks"/> from now on, when there are any, and takes the lamps that can shade it within
    /// <paramref name="cubeDist"/> of <paramref name="focus"/>, by the tests the cube pass claims a slot with. ponytail:
    /// the first ones past the cap and not the nearest; ranking them as the cube pass does is the upgrade if an
    /// area holds more lit lamps in view than it has cube slots.</summary>
    private static void ViewLook(XformLooks* looks, Vector3 focus, float cubeDist)
    {
        Span<Vector3> at = FrameInputs.LocalLightPos.AsSpan();
        fixed (Vector3* pos = at) fixed (float* reach = FrameInputs.LocalLightRange.AsSpan())
        {
            var lit = new XformLit { Pos = pos, Reach = reach, N = Math.Min(FrameInputs.LocalLightCount, at.Length), Far = cubeDist, Focus = focus };
            cxrs_xforms_look(_xforms, looks, &lit);
        }
    }

    /// <summary>Does object <paramref name="i"/> sit this step out? Attached objects ask their run root, so a
    /// weapon stays on its body's frame. An object owing its first pose of a run, or carrying a moving light,
    /// always steps. Hot, once per stepped member.</summary>
    private static bool OffView(int i)
    {
        ViewGateState g = _view;
        if (!g.On) return false;
        if (g.HasLight[i] && (LightMoves(i) || (LightmapBake.SettlingClose && !SettledIndex(i)))) return false;
        return cxrs_xforms_out_of_view(_xforms, i) != 0;
    }

    /// <summary>Does a part of object <paramref name="i"/> keep its light moving? ponytail: asks no reach, so a
    /// flickering lamp steps wherever it stands; its light's radius is the upgrade if lamps hold the saving down.</summary>
    private static bool LightMoves(int i)
    {
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++)
            if (DbInputs.IsLight(first + k) && LitMoving(first + k)) return true;
        return false;
    }
}
