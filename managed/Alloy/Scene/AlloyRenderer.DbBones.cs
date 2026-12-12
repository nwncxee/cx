using CX.Engine;
using CX.Framework;
using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>The bone-slot claim for database parts: the palette lives in the renderer's own bone stage, the
/// block <c>Issue.UploadBones</c> sends and <c>feat.y</c> indexes, with <c>SceneDb.PartBoneBase</c> carrying the
/// slot number. The owner is <see cref="DbBoneOwner"/>, below zero, so <c>FreeBoneSlot</c> and
/// <c>PoseSkinned</c>'s orphan sweep both skip it: sticky while the part holds it, as the shadow bake needs.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The owner marker a database bone slot carries.</summary>
    private const int DbBoneOwner = -2;

    /// <summary>Slots the database stage starts at before it doubles.</summary>
    private const int FirstDbSlots = 16;

    /// <summary>Claim a bone slot for a database part, or -1 when the stage cannot grow (the caller counts it
    /// and the part draws rigid, which is its rest pose).</summary>
    internal static int DbAllocBone()
    {
        int s = AllocBoneSlot(DbBoneOwner);
        if (s < 0) return -1;
        if (!EnsureDbStage(s + 1)) { DbFreeBone(s); return -1; }
        _dbLive.Add(s);
        _dbFresh.Add(s);
        SetBoneBit(ref _bs.DbDirty, s);
        return s;
    }

    /// <summary>
    /// Where slot <paramref name="slot"/>'s 64 matrices live: a stage of this file's OWN, not the pair
    /// <c>PoseSkinned</c> ping-pongs, because the two run on different clocks -- a palette is solved on the
    /// GAME thread at the end of the animate step, and <c>PoseSkinned</c> swaps the pair once per frame after
    /// that. <see cref="DbBonePublish"/> copies from here into whichever buffer the frame is about to upload.
    /// </summary>
    internal static ref BonePalette DbBoneStage(int slot)
    {
        // A DbAllocBone slot already has its room; this is the belt, the bounds-checked index the brace.
        EnsureDbStage(slot + 1);
        SetBoneBit(ref _bs.DbDirty, slot);
        return ref _dbStage.Span[slot];
    }

    /// <summary>The <paramref name="count"/> matrices at ABSOLUTE bone index <paramref name="at"/> in the DB
    /// stage, empty when the stage will not grow that far. A rigged dangly part's cell is one run inside a
    /// slot; a whole skin's base is its slot's bone 0.</summary>
    internal static Span<Matrix4x4> DbBoneCell(int at, int count)
    {
        if (at < 0 || count <= 0 || !EnsureDbStage(at / BoneCount + 1)) return default;
        SetBoneBit(ref _bs.DbDirty, at / BoneCount);
        return Cell(_dbStage.Span, at, count);
    }

    /// <summary>Make the <paramref name="count"/> bones at <paramref name="at"/> their own history. The first
    /// frame a part publishes into a slot already in use must not smear from whatever that cell last held, and
    /// <see cref="_dbFresh"/> can only say that about a whole slot.</summary>
    internal static void DbBoneSeedPrev(int at, int count)
    {
        Span<Matrix4x4> now = DbBoneCell(at, count);
        Span<Matrix4x4> prev = Cell(_dbPrev.Span, at, count);
        if (!now.IsEmpty && prev.Length == now.Length)
        {
            now.CopyTo(prev);
            int slot = at / BoneCount;
            int off = at % BoneCount;
            int n = now.Length;
            ulong cellMask = n >= BoneCount ? ulong.MaxValue : (((1UL << n) - 1UL) << off);
            SetBoneSlotMask(ref _bs.DbPrevSeed, ref _bs.DbPrevSeedMask, slot, cellMask);
        }
    }

    /// <summary>One run of matrices inside <paramref name="stage"/>, bounded by the slot it starts in.</summary>
    private static Span<Matrix4x4> Cell(Span<BonePalette> stage, int at, int count)
    {
        if (at < 0 || count <= 0 || at / BoneCount >= stage.Length) return default;
        ref BonePalette p = ref stage[at / BoneCount];
        Span<Matrix4x4> all = p;
        int off = at % BoneCount;
        return all.Slice(off, Math.Min(count, BoneCount - off));
    }

    private static NativeBuffer<BonePalette> _dbStage, _dbPrev;
    private static readonly System.Collections.Generic.HashSet<int> _dbLive = new();
    /// <summary>Slots claimed but not yet published, whose motion-vector history is their own first pose.</summary>
    private static readonly System.Collections.Generic.HashSet<int> _dbFresh = new();

    /// <summary>Room for <paramref name="want"/> slots in the DB stage and its history, doubling as the engine
    /// path's does. False, and neither stage offering the slot, when the allocation cannot be met.</summary>
    private static bool EnsureDbStage(int want)
    {
        if (want <= _dbStage.Length) return true;
        int cap = _dbStage.Length == 0 ? FirstDbSlots : _dbStage.Length;
        while (cap < want) cap *= 2;
        // History first: a stage longer than its history would offer a slot the history cannot answer for.
        return _dbPrev.Grow(cap) && _dbStage.Grow(cap);
    }

    /// <summary>
    /// Copy every modified palette into the frame's upload buffer, and last frame's into the history one.
    /// Called from <c>PoseSkinned</c> immediately after its swap, which is the one moment both buffers mean
    /// what their names say.
    /// </summary>
    internal static void DbBonePublish(bool catchup = true, bool rolled = true)
    {
        if (_dbStage.Length == 0 || _dbLive.Count == 0) return;
        BoneState b = _bs;
        if (catchup)
        {
            int cwords = Math.Min((_boneTop + 63) >> 6, b.CpuSecondHalf.Length);
            for (int w = 0; w < cwords; w++)
            {
                ulong stale = b.CpuSecondHalf[w] & ~(w < b.DbDirty.Length ? b.DbDirty[w] : 0UL);
                if (stale == 0) continue;
                b.CpuSecondHalf[w] &= ~stale;
                while (stale != 0)
                {
                    int bit = BitOperations.TrailingZeroCount(stale);
                    stale &= stale - 1;
                    int slot = (w << 6) + bit;
                    if (slot < _boneTop && slot < _boneStage.Length && slot < _bonePrevStage.Length && _boneOwner[slot] == DbBoneOwner)
                    {
                        ulong boneMask = slot < b.CpuSecondHalfMask.Length ? b.CpuSecondHalfMask[slot] : ulong.MaxValue;
                        if (slot < b.CpuSecondHalfMask.Length) b.CpuSecondHalfMask[slot] = 0;
                        if (boneMask != 0) CopyBoneMask(_bonePrevStage.Span[slot], _boneStage.Span[slot], boneMask);
                    }
                }
            }
        }
        int words = Math.Min((_boneTop + 63) >> 6, b.DbDirty.Length);
        for (int w = 0; w < words; w++)
        {
            ulong mask = b.DbDirty[w];
            if (mask == 0) continue;
            b.DbDirty[w] = 0;
            ulong prevSeedMask = w < b.DbPrevSeed.Length ? b.DbPrevSeed[w] : 0;
            if (prevSeedMask != 0) b.DbPrevSeed[w] = 0;
            ulong secondMask = rolled && w < b.CpuSecondHalf.Length ? b.CpuSecondHalf[w] : 0;
            if ((secondMask & mask) != 0) b.CpuSecondHalf[w] = secondMask & ~mask;
            while (mask != 0)
            {
                int bit = BitOperations.TrailingZeroCount(mask);
                mask &= mask - 1;
                int slot = (w << 6) + bit;
                ulong pendingSecond = (secondMask & (1UL << bit)) != 0 && slot < b.CpuSecondHalfMask.Length
                    ? b.CpuSecondHalfMask[slot] : 0UL;
                if (rolled && slot < b.CpuSecondHalfMask.Length) b.CpuSecondHalfMask[slot] = 0;
                ulong seedMask = (prevSeedMask & (1UL << bit)) != 0 && slot < b.DbPrevSeedMask.Length
                    ? b.DbPrevSeedMask[slot] : 0UL;
                if (slot < b.DbPrevSeedMask.Length) b.DbPrevSeedMask[slot] = 0;
                if (slot >= _boneTop || slot >= _dbStage.Length || _boneOwner[slot] != DbBoneOwner || !EnsureBoneSlots(slot + 1))
                    continue;
                ref BonePalette now = ref _dbStage.Span[slot];
                ref BonePalette prev = ref _dbPrev.Span[slot];
                // A FRESH slot's history is its own pose, or a creature's first frame smears from whatever the
                // slot held before it.
                if (_dbFresh.Remove(slot))
                {
                    prev = now;
                    _bonePrevStage.Span[slot] = now;
                    _boneStage.Span[slot] = now;
                    SetBoneSlotMask(ref b.DirtyCurr, ref b.DirtyCurrMask, slot, ulong.MaxValue);
                    SetBoneSlotMask(ref b.Fresh, ref b.FreshMask, slot, ulong.MaxValue);
                    continue;
                }
                // Idle or rate-skipped slots whose matrices are bit-for-bit unchanged skip all staging copies and
                // GPU uploads; only any deferred second-half catch-up from last frame still settles in place.
                if (seedMask == 0 && !PaletteMoved(in now, in prev))
                {
                    if (pendingSecond != 0)
                    {
                        if (catchup) CopyBoneMask(_bonePrevStage.Span[slot], prev, pendingSecond);
                        else CopyBoneMask(_boneStage.Span[slot], prev, pendingSecond);
                    }
                    continue;
                }
                ReadOnlySpan<Matrix4x4> nowS = now;
                Span<Matrix4x4> prevS = prev;
                Span<Matrix4x4> dstPrevS = _bonePrevStage.Span[slot];
                Span<Matrix4x4> dstS = _boneStage.Span[slot];
                ulong diff = 0;
                for (int k = 0; k < BoneCount; k++)
                {
                    if (MemoryMarshal.AsBytes(nowS.Slice(k, 1)).SequenceEqual(MemoryMarshal.AsBytes(prevS.Slice(k, 1))))
                        continue;
                    diff |= 1UL << k;
                    if (rolled) dstPrevS[k] = prevS[k];
                    dstS[k] = nowS[k];
                    prevS[k] = nowS[k];
                }
                if (seedMask != 0)
                {
                    CopyBoneMask(dstPrevS, nowS, seedMask);
                    CopyBoneMask(dstS, nowS, seedMask);
                    CopyBoneMask(prevS, nowS, seedMask);
                    SetBoneSlotMask(ref b.Fresh, ref b.FreshMask, slot, seedMask);
                }
                ulong changed = diff | seedMask;
                ulong carry = pendingSecond & ~changed;
                if (carry != 0) CopyBoneMask(catchup ? dstPrevS : dstS, prevS, carry);
                if (changed != 0) SetBoneSlotMask(ref b.DirtyCurr, ref b.DirtyCurrMask, slot, changed);
                ulong needSecond = diff & ~seedMask;
                if (needSecond != 0) SetBoneSlotMask(ref b.CpuSecondHalf, ref b.CpuSecondHalfMask, slot, needSecond);
            }
        }
    }

    /// <summary>Give a database bone slot back. Does what <c>FreeBoneSlot</c> does, which refuses a negative
    /// owner on purpose: such a slot is only ever released from here.</summary>
    internal static void DbFreeBone(int slot)
    {
        if (slot < 0 || slot >= _boneTop || _boneOwner[slot] != DbBoneOwner) return;
        _dbLive.Remove(slot);
        _dbFresh.Remove(slot);
        ReleaseBoneSlot(slot);
    }
}
