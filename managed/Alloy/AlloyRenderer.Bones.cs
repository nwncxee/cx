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


    /// <summary>Bone slots are STICKY -- a part keeps its slot in the bone block across frames, mirroring the
    /// ownership table's stable-slot scheme. Load-bearing for the shadow-bracket pose: the bake pairs the LAST
    /// colour build's records (whose feat.y bone bases name last frame's layout) with THIS frame's block, so a
    /// slot that shifted under a survivor would bake it with another creature's bones.</summary>
    private sealed class BoneState
    {
        public ulong[] FreeBits = new ulong[MaxBoneSlots >> 6];
        public ulong[] DirtyCurr = new ulong[MaxBoneSlots >> 6];
        public ulong[] DirtyPrev = new ulong[MaxBoneSlots >> 6];
        public ulong[] Fresh = new ulong[MaxBoneSlots >> 6];
        public ulong[] CpuSecondHalf = new ulong[MaxBoneSlots >> 6];
        public ulong[] DbDirty = new ulong[MaxBoneSlots >> 6];
        public ulong[] DbPrevSeed = new ulong[MaxBoneSlots >> 6];
        /// <summary>Per-slot 64-bone bitmasks tracking the exact matrices modified in each slot so GPU uploads and
        /// CPU second-half catch-ups skip unchanged identity tails and idle dangly cells.</summary>
        public ulong[] DirtyCurrMask = new ulong[MaxBoneSlots];
        public ulong[] DirtyPrevMask = new ulong[MaxBoneSlots];
        public ulong[] FreshMask = new ulong[MaxBoneSlots];
        public ulong[] CpuSecondHalfMask = new ulong[MaxBoneSlots];
        public ulong[] DbPrevSeedMask = new ulong[MaxBoneSlots];
    }

    private static readonly BoneState _bs = new();
    private static int _boneTop;
    private static int[] _boneOwner = new int[MaxBoneSlots];   // ownership slot holding each bone slot, -1 free

    private static int AllocBoneSlot(int owner)
    {
        BoneState b = _bs;
        int words = Math.Min((_boneTop + 63) >> 6, b.FreeBits.Length);
        for (int w = 0; w < words; w++)
        {
            ulong mask = b.FreeBits[w];
            if (mask == 0) continue;
            int s = (w << 6) + BitOperations.TrailingZeroCount(mask);
            if (s >= _boneTop) break;
            b.FreeBits[w] = mask & (mask - 1);
            _boneOwner[s] = owner;
            return s;
        }
        if (!EnsureBoneSlots(_boneTop + 1)) return -1;
        int slot = _boneTop++;
        if (slot >= _boneOwner.Length) Array.Resize(ref _boneOwner, _boneStage.Length);
        _boneOwner[slot] = owner;
        return slot;
    }

    private static void FreeBoneSlot(int s)
    {
        if (s < 0 || s >= _boneTop || _boneOwner[s] < 0) return;
        ReleaseBoneSlot(s);
    }

    private static void ClearBoneSlotMasks(BoneState b, int s)
    {
        if ((uint)s < (uint)b.DirtyCurrMask.Length) b.DirtyCurrMask[s] = 0;
        if ((uint)s < (uint)b.DirtyPrevMask.Length) b.DirtyPrevMask[s] = 0;
        if ((uint)s < (uint)b.FreshMask.Length) b.FreshMask[s] = 0;
        if ((uint)s < (uint)b.CpuSecondHalfMask.Length) b.CpuSecondHalfMask[s] = 0;
        if ((uint)s < (uint)b.DbPrevSeedMask.Length) b.DbPrevSeedMask[s] = 0;
    }

    private static void SetBoneSlotMask(ref ulong[] slotBits, ref ulong[] boneMasks, int slot, ulong boneMask)
    {
        if (slot < 0 || boneMask == 0) return;
        SetBoneBit(ref slotBits, slot);
        if (slot >= boneMasks.Length) Array.Resize(ref boneMasks, Math.Max(slot + 1, boneMasks.Length * 2));
        boneMasks[slot] |= boneMask;
    }

    private static void CopyBoneMask(Span<Matrix4x4> dst, ReadOnlySpan<Matrix4x4> src, ulong mask)
    {
        if (mask == ulong.MaxValue) { src.CopyTo(dst); return; }
        while (mask != 0)
        {
            int lo = BitOperations.TrailingZeroCount(mask);
            ulong inv = ~(mask >> lo);
            int len = inv == 0 ? BoneCount - lo : BitOperations.TrailingZeroCount(inv);
            src.Slice(lo, len).CopyTo(dst.Slice(lo, len));
            mask &= lo + len >= BoneCount ? 0UL : (ulong.MaxValue << (lo + len));
        }
    }

    private static void ReleaseBoneSlot(int s)
    {
        BoneState b = _bs;
        _boneOwner[s] = -1;
        SetBoneBit(ref b.FreeBits, s);
        ClearBoneBit(b.DirtyCurr, s);
        ClearBoneBit(b.DirtyPrev, s);
        ClearBoneBit(b.Fresh, s);
        ClearBoneBit(b.CpuSecondHalf, s);
        ClearBoneBit(b.DbDirty, s);
        ClearBoneBit(b.DbPrevSeed, s);
        ClearBoneSlotMasks(b, s);
        if (s == _boneTop - 1) TrimBoneTop();
    }

    private static void TrimBoneTop()
    {
        BoneState b = _bs;
        while (_boneTop > 0 && _boneOwner[_boneTop - 1] == -1)
        {
            int top = --_boneTop;
            ClearBoneBit(b.FreeBits, top);
            ClearBoneBit(b.DirtyCurr, top);
            ClearBoneBit(b.DirtyPrev, top);
            ClearBoneBit(b.Fresh, top);
            ClearBoneBit(b.CpuSecondHalf, top);
            ClearBoneBit(b.DbDirty, top);
            ClearBoneBit(b.DbPrevSeed, top);
            ClearBoneSlotMasks(b, top);
        }
    }

    private static void SetBoneBit(ref ulong[] mask, int slot)
    {
        if (slot < 0) return;
        int w = slot >> 6;
        if (w >= mask.Length) Array.Resize(ref mask, Math.Max(w + 1, mask.Length * 2));
        mask[w] |= 1UL << (slot & 63);
    }

    private static void ClearBoneBit(ulong[] mask, int slot)
    {
        if (slot < 0) return;
        int w = slot >> 6;
        if ((uint)w < (uint)mask.Length) mask[w] &= ~(1UL << (slot & 63));
    }

    private static void EnsureBoneBitWords(int words, int cap)
    {
        BoneState b = _bs;
        if (b.FreeBits.Length < words) Array.Resize(ref b.FreeBits, words);
        if (b.DirtyCurr.Length < words) Array.Resize(ref b.DirtyCurr, words);
        if (b.DirtyPrev.Length < words) Array.Resize(ref b.DirtyPrev, words);
        if (b.Fresh.Length < words) Array.Resize(ref b.Fresh, words);
        if (b.CpuSecondHalf.Length < words) Array.Resize(ref b.CpuSecondHalf, words);
        if (b.DbDirty.Length < words) Array.Resize(ref b.DbDirty, words);
        if (b.DbPrevSeed.Length < words) Array.Resize(ref b.DbPrevSeed, words);
        if (b.DirtyCurrMask.Length < cap) Array.Resize(ref b.DirtyCurrMask, cap);
        if (b.DirtyPrevMask.Length < cap) Array.Resize(ref b.DirtyPrevMask, cap);
        if (b.FreshMask.Length < cap) Array.Resize(ref b.FreshMask, cap);
        if (b.CpuSecondHalfMask.Length < cap) Array.Resize(ref b.CpuSecondHalfMask, cap);
        if (b.DbPrevSeedMask.Length < cap) Array.Resize(ref b.DbPrevSeedMask, cap);
    }

    /// <summary>Slots whose current pose was published on the previous pose frame still carry the two-frame-old
    /// pose in the half that just rolled into <c>_boneStage</c>; copy forward only the modified bones of any slot
    /// not rewritten again this frame.</summary>
    private static void SyncBoneSecondHalf()
    {
        BoneState b = _bs;
        int words = Math.Min((_boneTop + 63) >> 6, b.CpuSecondHalf.Length);
        for (int w = 0; w < words; w++)
        {
            ulong orig = b.CpuSecondHalf[w];
            if (orig == 0) continue;
            ulong db = w < b.DbDirty.Length ? b.DbDirty[w] : 0;
            ulong mask = orig & ~db;
            b.CpuSecondHalf[w] = orig & db;
            while (mask != 0)
            {
                int bit = BitOperations.TrailingZeroCount(mask);
                mask &= mask - 1;
                int slot = (w << 6) + bit;
                if (slot < _boneTop && slot < _boneStage.Length && slot < _bonePrevStage.Length && _boneOwner[slot] != -1)
                {
                    ulong boneMask = slot < b.CpuSecondHalfMask.Length ? b.CpuSecondHalfMask[slot] : ulong.MaxValue;
                    if (slot < b.CpuSecondHalfMask.Length) b.CpuSecondHalfMask[slot] = 0;
                    if (boneMask != 0) CopyBoneMask(_boneStage.Span[slot], _bonePrevStage.Span[slot], boneMask);
                }
            }
        }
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
        if (roll)
        {
            _poseRollSeq = _frameSeq;
            (_boneStage, _bonePrevStage) = (_bonePrevStage, _boneStage);
            SyncBoneSecondHalf();
        }
        // CX-120 seam-anim: a DB palette is solved on the game thread, before this swap, so it lives in the
        // DB stage and is copied into whichever buffer THIS frame uploads -- here, the one moment both
        // buffers mean what their names say (Scene/AlloyRenderer.DbBones.cs).
        DbBonePublish(catchup: false, rolled: roll);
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
        // points back. _boneTop is the peak skinned population -- tiny -- so the sweep is a few compares.
        for (int s = 0; s < _boneTop; s++)
            if (_boneOwner[s] >= 0 && (_oBone[_boneOwner[s]] < 0 || _oBone[_boneOwner[s]] / BoneCount != s))
                FreeBoneSlot(s);
        // The block uploads the whole (holey) high water: stale floats in freed slots are never indexed,
        // and a contiguous re-pack is exactly the layout shift stickiness exists to prevent.
        _boneSlots = _boneTop;
        if (_boneTop > Counters._boneHigh) Counters._boneHigh = _boneTop;
    }

    /// <summary>Room for <paramref name="want"/> slots in EACH half of the pose pair, doubling rather than
    /// dropping a creature past a fixed budget. Native memory on purpose: the growth is rare but happens on
    /// the render thread, where a managed array of this size would hand the collector a gen-2 allocation --
    /// and a grow KEEPS the palettes already staged, which sticky slots depend on.</summary>
    private static bool EnsureBoneSlots(int want)
    {
        // BOTH, not just the stage: the pair swaps once a frame, so a grow that met one and not the other
        // would hand the next frame's stage a length its history cannot answer for.
        if (want <= _boneStage.Length && want <= _bonePrevStage.Length) return true;
        int cap = Math.Max(_boneStage.Length, _bonePrevStage.Length);
        if (cap == 0) cap = MaxBoneSlots;
        while (cap < want) cap *= 2;
        if (!_bonePrevStage.Grow(cap) || !_boneStage.Grow(cap)) return false;
        EnsureBoneBitWords((cap + 63) >> 6, cap);
        if (_boneOwner.Length < cap) Array.Resize(ref _boneOwner, cap);
        return true;
    }
}
