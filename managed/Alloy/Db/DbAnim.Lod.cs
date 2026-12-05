using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Animation-and-LOD distance work over DB objects: the level each object shows, from the engine's
/// own two thresholds plus CX's hysteresis (<see cref="ChooseLod"/>). Every alternate's parts are already
/// records in ONE part range tagged with <see cref="SceneDb.PartLodTree"/>, so a swap is a byte and both sides
/// are live at the instant it flips. The hysteresis is kept, because popping on a boundary is vanilla's bug.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Per object: the two LOD distances the game set (<c>Gob+0x444</c>/<c>+0x448</c>) and whether its
    /// part range holds more than one alternate.</summary>
    private static readonly float[] _lodNear = new float[SceneDb.MaxObjects];
    private static readonly float[] _lodFar = new float[SceneDb.MaxObjects];
    private static readonly byte[] _lodLevels = new byte[SceneDb.MaxObjects];

    private static float* _lodScale;
    private static bool _lodResolved;

    /// <summary>The LOD layer's period numbers: swaps taken, bands held, frames skipped because nothing moved,
    /// and frames with no measured WORLD view to band against.</summary>
    private sealed class LodPeriodState { internal int Swaps, Held, Settled, NoCamera; }
    private static LodPeriodState _lodPeriod = new();

    /// <summary>Bumped on every LOD swap, monotonically. A swap changes which of an object's two live
    /// alternates the renderer draws, so it can change which seated slot the draw order carries -- and it is
    /// not a slot-set edge (both records stay live), so <c>DbSetGen</c> and the order COUNT can both stand
    /// still across one. A reader keyed on the ordered set needs this in its key, not a period counter.</summary>
    internal static int LodGen;

    /// <summary>How many objects have an alternate at all. Zero means the whole choice is skipped, which is
    /// also what keeps a GUI scene and the self-checks out of it.</summary>
    private static int _lodWanted;

    /// <summary>Compact dense list of object indices that carry <c>.lod</c> alternates so
    /// <see cref="LodChoose"/> iterates only LOD-capable objects instead of scanning <c>1..High</c>.</summary>
    private sealed class LodListState
    {
        public int[] Objects = new int[256];
        public int Count;
        public readonly int[] Pos = new int[SceneDb.MaxObjects]; // 1-based slot in Objects, 0 = absent
    }
    private static readonly LodListState _lodList = new();

    private static void LodTrackAdd(int i)
    {
        LodListState st = _lodList;
        if (st.Pos[i] != 0) return;
        if (st.Count >= st.Objects.Length)
            Array.Resize(ref st.Objects, Math.Min(SceneDb.MaxObjects, st.Objects.Length * 2));
        int idx = st.Count++;
        st.Objects[idx] = i;
        st.Pos[i] = idx + 1;
    }

    private static void LodTrackRemove(int i)
    {
        LodListState st = _lodList;
        int p1 = st.Pos[i];
        if (p1 == 0) return;
        int idx = p1 - 1;
        int last = --st.Count;
        if (idx != last)
        {
            int moved = st.Objects[last];
            st.Objects[idx] = moved;
            st.Pos[moved] = idx + 1;
        }
        st.Pos[i] = 0;
    }

    /// <summary>The object's index is being (re)used: forget its LOD set, or a recycled index inherits
    /// <c>_lodLevels >= 2</c>, the choice writes <see cref="SceneDb.ObjLodShown"/> 1 or 2 for an object whose
    /// parts are all alternate 0, and the feed then refuses every one of them -- an INVISIBLE object with
    /// nothing logged anywhere.</summary>
    private static void LodForget(int i)
    {
        if (_lodLevels[i] >= 2) _lodWanted--;
        LodTrackRemove(i);
        _lodLevels[i] = 0;
        SceneDb.ObjLodShown[i] = 0;
    }

    private static void LodModels(DbId obj, ModelDef? level1, ModelDef? level2)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        byte was = _lodLevels[i];
        byte now = (byte)(level2 != null ? 3 : level1 != null ? 2 : 1);
        _lodLevels[i] = now;
        if (was < 2 && now >= 2) { _lodWanted++; LodTrackAdd(i); }
        else if (was >= 2 && now < 2) { _lodWanted--; LodTrackRemove(i); }
    }

    private static void LodDistances(DbId obj, float near, float far)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        _lodNear[obj.Index] = near;
        _lodFar[obj.Index] = far;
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

    /// <summary>The eye the last choice was taken from, and the object-table dirty count it saw. The bands
    /// only move when the camera moves or an object does, so a settled frame costs the scan nothing -- the
    /// same change-driven rule the rest of the build follows.</summary>
    private static Vector3 _lodEye = new(float.NaN);
    private static long _lodDirtyAt = -1;
    /// <summary>How far the eye may drift before the bands are re-tested. A tenth of a unit is well inside the
    /// hysteresis band, so nothing can pop because of it.</summary>
    private const float LodEyeEpsilon = 0.1f;

    /// <summary>Choose the level for every object of the scene that has one, from the WORLD view's eye and
    /// the last one measured: this is the UPDATE phase, so a per-view camera here would be whichever view drew
    /// last -- with a 3D panel open, the PANEL's. A non-world scene is not banded; its models keep level 0.</summary>
    private static void LodChoose(int sceneIndex)
    {
        if (_lodWanted <= 0) return;
        if ((uint)sceneIndex >= SceneDb.MaxScenes || !SceneDb.SceneIsWorld[sceneIndex]) return;
        ref readonly AlloyView wv = ref AlloyCamera.WorldView;
        // No world view measured yet, or one that does not invert: the bands cannot be measured, so every
        // object holds the level it has and the period line counts the frame.
        if (!wv.Valid || !Matrix4x4.Invert(wv.View, out Matrix4x4 inv)) { _lodPeriod.NoCamera++; return; }
        Vector3 eye = inv.Translation;
        long dirty = SceneDb.Objects.DirtyMark;
        bool eyeMoved = !((_lodEye - eye).LengthSquared() <= LodEyeEpsilon * LodEyeEpsilon);
        if (!eyeMoved && dirty == _lodDirtyAt) { _lodPeriod.Settled++; return; }
        _lodEye = eye;
        _lodDirtyAt = dirty;
        LodResolve();
        bool enabled = LodEnabled;
        // ponytail: the engine's scale-factor setting still sets the distances; unresolved or unset reads as 1
        float scale = _lodScale != null && *_lodScale > 0f ? *_lodScale : 1f;
        float hyst = Renderer.LodHyst.V;
        int count = _lodList.Count;
        int[] objs = _lodList.Objects;
        for (int k = 0; k < count; k++)
        {
            int i = objs[k];
            if (!SceneDb.Objects.LiveAt(i)) continue;
            if (_lodLevels[i] < 2) continue;
            if (SceneDb.ObjScene[i].Index != sceneIndex) continue;
            Vector4 s = SceneDb.ObjSphere[i];
            float d2 = (new Vector3(s.X, s.Y, s.Z) - eye).LengthSquared();
            int cur = SceneDb.ObjLodShown[i];
            int want = ChooseLod(d2, _lodNear[i], _lodFar[i], cur, enabled, scale, hyst,
                                     hasAlternate: true);
            if (want > _lodLevels[i] - 1) want = _lodLevels[i] - 1;
            if (!enabled) want = 0;   // switched off mid-session: back to the authored model, not frozen where it was
            if (want == cur) { _lodPeriod.Held++; continue; }
            SceneDb.ObjLodShown[i] = (byte)want;
            _lodPeriod.Swaps++; LodGen++;
            // Both alternates' records are live, so the only thing the renderer has to learn is which one to
            // draw -- an object edge, which the feed folds into its parts.
            SceneDb.Objects.Mark(i, Dirty.Tree);
        }
    }

    /// <summary>The LOD layer's period numbers. A swap count that tracks camera movement and a held count that
    /// dominates it is the hysteresis working.</summary>
    internal static string LodPeriod()
    {
        LodPeriodState p = _lodPeriod;
        _lodPeriod = new();
        return $"{p.Swaps} LOD swap(s), {p.Held} held, {p.Settled} frame(s) skipped (nothing moved), "
             + $"{_lodWanted} object(s) with .lod alternates"
             + (p.NoCamera == 0 ? "" : $", {p.NoCamera} animate(s) with NO WORLD VIEW measured (every band held)");
    }

    /// <summary>The level CX wants, from the engine's own two thresholds plus hysteresis. Pure.
    /// <para><paramref name="hyst"/> is a fraction of DISTANCE, so it enters squared: rising past a boundary
    /// needs <c>d2 &gt; T (1+h)^2</c>, falling back needs <c>d2 &lt; T / (1+h)^2</c>, and in between the level
    /// holds. At most one level per call, matching the engine's own single-step branches.</para></summary>
    internal static int ChooseLod(float d2, float near, float far, int cur, bool enabled, float scaleFactor,
                                  float hyst, bool hasAlternate)
    {
        // The engine's own stand-downs, in its order: no LOD, no alternate root, no distance yet.
        if (!enabled || !hasAlternate || d2 < 0f || !(scaleFactor > 0f)) return cur;
        if (cur < 0 || cur > 2) return cur;
        float t1 = near * scaleFactor, t2 = far * scaleFactor;
        float t1sq = t1 * t1, t2sq = t2 * t2;
        int plain = d2 > t2sq ? 2 : d2 > t1sq ? 1 : 0;
        if (plain == cur) return cur;
        float up = (1f + hyst) * (1f + hyst);
        if (plain > cur)
        {
            float bound = cur == 0 ? t1sq : t2sq;
            return d2 > bound * up ? cur + 1 : cur;
        }
        float down = cur == 1 ? t1sq : t2sq;
        return d2 * up < down ? cur - 1 : cur;
    }
}
