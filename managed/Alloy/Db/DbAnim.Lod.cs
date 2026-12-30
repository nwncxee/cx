using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Animation-and-LOD distance work over DB objects: the level each object shows, from the engine's
/// own two thresholds plus CX's hysteresis (<c>cx_core::alloy::db::transforms::levels</c>). Every alternate's parts are already
/// records in ONE part range tagged with <see cref="SceneDb.PartLodTree"/>, so a swap is a byte and both sides
/// are live at the instant it flips. The hysteresis is kept, because popping on a boundary is vanilla's bug.</summary>
public static unsafe partial class DbAnim
{
    private static float* _lodScale;
    private static bool _lodResolved;

    /// <summary>Bumped on every LOD swap, monotonically. A swap changes which of an object's two live
    /// alternates the renderer draws, so it can change which seated slot the draw order carries -- and it is
    /// not a slot-set edge (both records stay live), so <c>DbSetGen</c> and the order COUNT can both stand
    /// still across one. A reader keyed on the ordered set needs this in its key, not a period counter.</summary>
    internal static ref int LodGen => ref _head->LodGen;

    /// <summary>Animates with no measured WORLD view to band against, this period.</summary>
    private sealed class LodPeriodState { internal int NoCamera; }
    private static LodPeriodState _lodPeriod = new();

    private static void LodModels(DbId obj, ModelDef? level1, ModelDef? level2)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        cxrs_xforms_set_levels(_xforms, obj.Index, RustHost.P18DbAnimLodLevels(level1 != null, level2 != null));
    }

    private static void LodDistances(DbId obj, float near, float far)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ref XformLevel l = ref _levels[obj.Index];
        (l.Near, l.Far) = (near, far);
    }

    /// <summary>The engine's two LOD globals, resolved once. They are plain <c>.bss</c> values the config
    /// writes, and they exist in DB mode too -- the engine is loaded, it just owns no scene. Without them the
    /// choice stands down to "always level 0", which is said once.</summary>
    private static void LodResolve()
    {
        if (_lodResolved) return;
        _lodResolved = true;
        _lodScale = (float*)Native.Sym(SymbolMap.LodScaleFactor);
        if (_lodScale == null)
            _log?.Always("DbAnim: " + SymbolMap.LodScaleFactor + " did not resolve -- .lod distances are taken at "
                       + "scale 1, not the player's LOD scale setting");
    }

    /// <summary>Load and switch <c>.lod</c> alternates. CX's own knob, not <c>g_bEnableLOD</c>: the engine's
    /// option is a player toggle for a feature nobody wants off, so only <c>alloy.authoredlod</c> in cx.cfg stands it down.</summary>
    internal static bool LodEnabled => Renderer.AuthoredLod.V;

    /// <summary>Choose the level for every object of the scene that has one, from the WORLD view's eye and
    /// the last one measured: this is the UPDATE phase, so a per-view camera here would be whichever view drew
    /// last -- with a 3D panel open, the PANEL's. A non-world scene is not banded; its models keep level 0.</summary>
    private static void LodChoose(int sceneIndex)
    {
        if (_head->LodN <= 0) return;
        if ((uint)sceneIndex >= SceneDb.MaxScenes || !SceneDb.SceneIsWorld[sceneIndex]) return;
        ref readonly AlloyView wv = ref AlloyCamera.WorldView;
        // No world view measured yet, or one that does not invert: the bands cannot be measured, so every
        // object holds the level it has and the period line counts the frame.
        if (!wv.Valid || !Matrix4x4.Invert(wv.View, out Matrix4x4 inv)) { _lodPeriod.NoCamera++; return; }
        Vector3 eye = inv.Translation;
        LodResolve();
        // ponytail: the engine's scale-factor setting still sets the distances; unresolved or unset reads as 1
        float scale = _lodScale != null && *_lodScale > 0f ? *_lodScale : 1f;
        cxrs_xforms_choose_levels(_xforms, sceneIndex, eye.X, eye.Y, eye.Z, LodEnabled ? (byte)1 : (byte)0, scale, Renderer.LodHyst.V);
    }

    /// <summary>The LOD layer's period numbers. A swap count that tracks camera movement and a held count that
    /// dominates it is the hysteresis working.</summary>
    internal static string LodPeriod()
    {
        LodPeriodState p = _lodPeriod;
        _lodPeriod = new();
        string s = $"{_head->LodSwaps} LOD swap(s), {_head->LodHeld} held, {_head->LodSettled} frame(s) skipped (nothing moved), "
             + $"{_head->LodN} object(s) with .lod alternates"
             + (p.NoCamera == 0 ? "" : $", {p.NoCamera} animate(s) with NO WORLD VIEW measured (every band held)");
        (_head->LodSwaps, _head->LodHeld, _head->LodSettled) = (0, 0, 0);
        return s;
    }
}
