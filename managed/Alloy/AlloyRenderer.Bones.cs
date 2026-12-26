using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The bone block: one slot per skinmesh, allocated from a free list, with every pose published once at
/// the shadow bracket so the caster bake and the colour pass read the same frame's skin.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Publish every skinmesh's pose for THIS frame once, at the shadow bracket, so the colour frame reuses it
    /// (Vulkan copies the stage itself). A bake sampling the
    /// block the LAST colour build uploaded -- pose N-1 under a pass drawing pose N -- flips the self-shadow
    /// compare's sign every frame on a cloak lit by its own carried torch, which is the flicker.</summary>
    internal static bool PosedByShadow;

    internal static void ShadowPose()
    {
        if (!AlloyGate.Alloy) return;
        long tPose = FrameZones.Now;
        PoseSkinned();
        FrameZones.Add(FrameZones.Zone.Pose, tPose);
        PosedByShadow = true;
    }


    private static void FreeBoneSlot(int s)
    {
        if (PoseTable.OwnerOf(s) >= 0) PoseTable.Give(s);
    }

    internal static void PoseSkinned()
    {
        // Nothing to pose for if the pass cannot draw: DrawOwned bails on this without stamping a single
        // part, so the engine walks every one of them itself -- and would then solve each pose a second
        // time.
        if (!_skinning) { _boneSlots = 0; return; }
        // CX-26: once a FRAME -- a second pose in the same frame (a reflection subframe) re-solves the same
        // animation state and must not make it its own history.
        bool roll = _poseRollSeq != _frameSeq;
        _poseRollSeq = _frameSeq;
        // A palette is solved on the game thread, before the pair turns over, so it is put into whichever half THIS
        // frame uploads here, the one moment both halves mean what their names say.
        PoseTable.Pose(roll ? PoseTable.Turn.Over : PoseTable.Turn.Again);
        for (int k = 0; k < _skinCount; k++)
        {
            int i = _skinOrder[k];
            int prev = _oBone[i];
            _oBone[i] = -1;
            // A slot's palette is a column seam-anim's pose step wrote on the game thread, so there is no part
            // chain to chase -- the slot carries the bone base it was given. A part whose pose step has not run
            // yet draws rigid, which is its rest pose, and `skin-nopose` on the period line says how often.
            int rec = _oDbRecipe[i];
            int given = rec >= 0 && (DrawRecipe.Flags(rec) & RecipeFlag.Skinned) != 0
                        && MeshArena.IsSkinned(MeshArena.PubFormat(DrawRecipe.Range(rec)))
                      ? SceneDb.PartBoneBase[_oDbPart[i]] : -1;
            // Both are ABSOLUTE bone indices: the slot they name is what a reclaim could free, and a DB slot
            // refuses that by owner anyway (it is seam-anim's to release).
            if (given < 0)
            {
                Counters._skinNoPose++;
                if (prev >= 0) { FreeBoneSlot(prev / BoneCount); if (!IsMover(i)) InvalidateStaticOrder(); }
                continue;
            }
            if (prev >= 0 && prev != given) FreeBoneSlot(prev / BoneCount);
            if (prev < 0 && !IsMover(i)) InvalidateStaticOrder();
            _oBone[i] = given;
            Counters._skinDrawn++;
        }
        // Reclaim orphans: a table wipe can re-tenant an ownership slot without a FreeSlot
        // (a fresh tenant starts at _oBone -1), leaving a bone slot whose owner no longer
        // points back. The top is the peak skinned population -- tiny -- so the sweep is a few compares.
        int top = PoseTable.Top;
        for (int s = 0; s < top; s++)
        {
            int owner = PoseTable.OwnerOf(s);
            if (owner >= 0 && (_oBone[owner] < 0 || _oBone[owner] / BoneCount != s)) FreeBoneSlot(s);
        }
        // The block uploads the whole (holey) high water: stale floats in freed slots are never indexed,
        // and a contiguous re-pack is exactly the layout shift stickiness exists to prevent.
        _boneSlots = PoseTable.Top;
        if (_boneSlots > Counters._boneHigh) Counters._boneHigh = _boneSlots;
    }
}
