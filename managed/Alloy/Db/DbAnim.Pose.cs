using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>A controller the part-pose columns do not carry (a light's colour or radius, an emitter's rate):
/// the sampled value, its track type and the run's weight, for the stream that owns that record's columns.
/// <paramref name="part"/> is an index into <see cref="SceneDb.Parts"/>.</summary>
public delegate void DbChannelWrite(int part, int type, Vector4 value, float weight);

/// <summary>The pose pass: one run applied to one object's part range. This is <c>AnimateHierarchy</c> @0x499990
/// plus the seven <c>InternalControl</c> bodies, with the tree recursion and the per-node sibling probe deleted --
/// the part range is pre-order and contiguous (<see cref="SceneDb.ObjPartFirst"/>) and the cached binding already
/// says which animation node drives which model node, so the pass is one linear walk over three columns.</summary>
public static unsafe partial class DbAnim
{
    /// <summary><see cref="SceneDb.PartLitAnim"/>'s three column bits, and <see cref="LitKeyed"/>: a light track
    /// that changes has driven the part, so its value never settles -- the bake's
    /// <see cref="CX.Alloy.LightmapBake.AnimationDrives"/> test.</summary>
    internal const byte LitColour = 1, LitRadius = 2, LitMul = 4, LitKeyed = 8;

    /// <summary>The light terms the feed reads for part <paramref name="p"/>: the animated column once an
    /// animation has written it, the node's rest key until then. These are the three entries
    /// <c>DbInputs.Light</c> calls in place of its own <c>Rest3</c>/<c>Rest1</c> -- see
    /// <c>cx-wt/notes/seam-anim-light-columns.md</c>.</summary>
    public static Vector3 LitColour3(int p, Vector3 rest)
        => (uint)p < (uint)SceneDb.MaxParts && (SceneDb.PartLitAnim[p] & LitColour) != 0
            ? SceneDb.PartLitColour[p] : rest;

    /// <inheritdoc cref="LitColour3"/>
    public static float LitRadius1(int p, float rest)
        => (uint)p < (uint)SceneDb.MaxParts && (SceneDb.PartLitAnim[p] & LitRadius) != 0
            ? SceneDb.PartLitRadius[p] : rest;

    /// <inheritdoc cref="LitColour3"/>
    public static float LitMul1(int p, float rest)
        => (uint)p < (uint)SceneDb.MaxParts && (SceneDb.PartLitAnim[p] & LitMul) != 0
            ? SceneDb.PartLitMul[p] : rest;

    /// <summary>Does light part <paramref name="p"/> keep moving: a colour, radius or multiplier track that changes,
    /// on its model node or on an animation that has posed it. A track of one key, or of equal ones, is not motion. The
    /// model-node half is <see cref="NodeDef.LitKeyed"/>, memoised on the node, because this is asked per light per
    /// <c>DbLights.Walk</c> and again per <c>Halos.EnrollDb</c> -- O(lights in the area), every frame.</summary>
    public static bool LitMoving(int p)
    {
        if ((uint)p >= (uint)SceneDb.MaxParts) return false;
        if ((SceneDb.PartLitAnim[p] & LitKeyed) != 0) return true;
        ModelDef? m = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (m == null || (uint)node >= (uint)m.Nodes.Length) return false;
        return m.Nodes[node].LitKeyed;
    }

    /// <summary>Install a colour on a light part the way <c>Gob::ControlPartLightColor</c> @0x4436d0 does, which
    /// is NOT a poke of the colour field: the engine parses <c>"color %f %f %f"</c> into a temporary
    /// <c>MdlNode</c> and applies that node's controller, so the value behaves as a single-key CONTROLLER and
    /// overrides both the node's rest key and a tile light's area-palette colour from then on.</summary>
    public static void ControlLightColour(int p, Vector3 colour)
    {
        if ((uint)p >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) return;
        SceneDb.PartLitAnim[p] |= LitColour;
        SceneDb.PartLitColour[p] = colour;
        SceneDb.Parts.Mark(p, Dirty.Material);
        _litWrites++;
    }

    /// <summary>Where a controller the pose columns do not carry goes. seam-feed installs this for light and
    /// emitter parts; null means such a track is sampled by nobody and is counted, not silently applied.</summary>
    public static DbChannelWrite? ChannelSink;
}
