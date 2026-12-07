using CX.Alloy.Db;
using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The ownership slot table's plumbing: the stable slot allocator the database seat and release use,
/// the world edge's GL-side teardown, and the radix order the batch cut walks. Cold: each runs on an edge.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Retire a slot WITHOUT touching its entry's OwnFlag or the revoke counter. The enrollment
    /// sweeps need this variant: a PartTable entry can change hands between enrollments, so by sweep time
    /// <c>_oEntry[i]</c> may name an entry a DIFFERENT slot claimed this scan, and clearing its flag would
    /// un-suppress a part Alloy is about to draw.</summary>
    private static void FreeSlot(int i)
    {
        // a vacated slot carries no scene-database tenant either, whichever mode freed it.
        UnlinkSlotRecipe(i);
        _pltSlots.Set(i, false);
        ClearStageDepMask(i);
        _oDbPart[i] = -1; _oDbRecipe[i] = -1;
        _oTri[i] = IntPtr.Zero;
        // PoseSkinned only walks the skinned list, which drops this slot at the next rebuild
        int b = _oBone[i];
        if ((uint)b < (uint)_boneTop && _boneOwner[b] == i) FreeBoneSlot(b);
        _oBone[i] = -1;
        SetCastOk(i, false);   // #328: a vacated slot casts nothing, and the shadow side re-collects on it
        LightmapBake.Vacate(i);   // #674: its bake record reads unbaked
        _ownLive--;
        _freeSlots[_freeCount++] = i;
    }

    /// <summary>Stable ownership slots: a part KEEPS its slot while it lives, because the slot index is the
    /// identity every persistent slot-keyed table hangs off (per-draw records, sphere tables, shadow tenancy
    /// stamps, cull buffers).</summary>
    private static readonly int[] _freeSlots = new int[MaxOwned];
    private static int _freeCount, _ownLive;

    /// <summary>A newcomer's slot: a vacated one if any sweep left one, the next high-water slot otherwise.
    /// Never overflows past MaxOwned -- the capacity gate refuses on the LIVE count, and every slot below the
    /// high-water mark is either live or on the free list. Only slots below <see cref="_freeAvail"/> are
    /// offered, so a slot freed mid-walk is not re-tenanted by the same walk; the hole is filled from the top.</summary>
    private static int AllocSlot()
    {
        if (_freeAvail == 0) return _ownCount++;
        int s = _freeSlots[--_freeAvail];
        _freeSlots[_freeAvail] = _freeSlots[--_freeCount];
        return s;
    }

    /// <summary>The free-list floor a walk snapshots at its begin -- see <see cref="AllocSlot"/>.</summary>
    private static int _freeAvail;

    /// <summary>The free-list floor, checked once at Initialize on the empty table: a walk begins over two
    /// vacated slots, a death mid-walk frees a third, and only the first two may be handed out.</summary>
    internal static void EnrollSelfCheck(ExtenderLog log)
    {
        _freeSlots[0] = 7; _freeSlots[1] = 8; _freeCount = 2; _freeAvail = 2;
        _freeSlots[_freeCount++] = 9;
        bool ok = AllocSlot() == 8 && AllocSlot() == 7 && AllocSlot() == _ownCount - 1
                  && _freeCount == 1 && _freeSlots[0] == 9 && _freeAvail == 0;
        log.Info(ok ? "AlloyRenderer.EnrollSelfCheck: passed" : "AlloyRenderer.EnrollSelfCheck: FAILED -- a mid-walk vacated slot was re-offered inside the walk");
        _freeCount = 0; _freeAvail = 0; _ownCount = 0;

    }

    private static void RevokeAll(string why)
    {
        // above the empty-table guard, because the ownership count says what ALLOY took and nothing
        // about what the passes captured -- and for beams, particles and grass this walk is the only
        // teardown there is. See docs/owned-resource-lifetimes.md.
        Issue.WipeHandles();
        // above the guard for the same reason the registry walk is. The registry's Revoke deletes the
        // owned buffer copies, and the VAOs built over them are only invalidated here -- an enrollment that
        // took nothing (_ownCount == 0) with slots left from an earlier one would otherwise keep binding a
        // VAO whose buffers were just freed, permanently, with the map empty so no upload can re-copy them.
        PassRegistry.Global.Revoke();
        // The slot space belongs to the FEED: every slot is joined to a live part through SceneDb.PartSlot and is
        // released when the game destroys the part, never here. The device-side teardown above is all a revoke is.
        if (_ownCount > 0) _dbRevokeAll++;
    }

    private enum OrderIndexMode : byte { RankOnly, DynOnly, FullGrid }

    /// <summary>Contiguous packed-key ping-pong buffers for cache-local radix sorting in <see cref="RebuildOrder"/>.</summary>
    private sealed class OrderSortState
    {
        public readonly ulong[] KeysA = new ulong[MaxOwned];
        public readonly ulong[] KeysB = new ulong[MaxOwned];
    }
    private static readonly OrderSortState _orderSort = new();

    private const int OrderSlotBits = 18;
    private const ulong OrderSlotMask = (1ul << OrderSlotBits) - 1;
    private const int OrderTexShift = 18, OrderFeatShift = 32, OrderSortShift = 45, OrderWashShift = 59, OrderClsShift = 61;
    private const int OrderMaxFeatPrim = 1 << 13;

    /// <summary>Pack all five order radix digits and the slot index (tie-breaker, matching ascending scan stability)
    /// into one 64-bit word: cls(3) | wash(2) | sortKey(14) | featPrim(13) | texKey(14) | slot(18).</summary>
    private static ulong PackOrderKey(int slot, byte cls, int wash, int sortKey, int featPrim, int texKey)
        => ((ulong)cls << OrderClsShift) | ((ulong)wash << OrderWashShift) | ((ulong)sortKey << OrderSortShift)
           | ((ulong)featPrim << OrderFeatShift) | ((ulong)texKey << OrderTexShift) | (uint)slot;

    private static void RadixPassOrderKeys(ref ulong[] src, ref ulong[] dst, int live, ulong diff,
                                           int shift, int bits, Span<int> scratch)
    {
        ulong mask = (1ul << bits) - 1;
        if (((diff >> shift) & mask) == 0) return;
        int buckets = 1 << bits;
        Span<int> c = scratch[..buckets];
        c.Clear();
        for (int k = 0; k < live; k++) c[(int)((src[k] >> shift) & mask)]++;
        int at = 0;
        for (int b = 0; b < buckets; b++) { int n = c[b]; c[b] = at; at += n; }
        for (int k = 0; k < live; k++)
        {
            ulong v = src[k];
            dst[c[(int)((v >> shift) & mask)]++] = v;
        }
        (src, dst) = (dst, src);
    }

    /// <summary>Sort packed 64-bit order keys over bits 18..63 in contiguous L2-cache passes, skipping slices whose
    /// bits do not vary (such as high VAO bits in DB mode, where arena format is 0..2).</summary>
    private static ulong[] RadixSortOrderKeys(ulong[] a, ulong[] b, int live, ulong diff)
    {
        Span<int> scratch = stackalloc int[2048];
        ulong[] src = a, dst = b;
        RadixPassOrderKeys(ref src, ref dst, live, diff, 18, 9, scratch);
        RadixPassOrderKeys(ref src, ref dst, live, diff, 27, 9, scratch);
        RadixPassOrderKeys(ref src, ref dst, live, diff, 36, 11, scratch);
        RadixPassOrderKeys(ref src, ref dst, live, diff, 47, 10, scratch);
        RadixPassOrderKeys(ref src, ref dst, live, diff, 57, 7, scratch);
        return src;
    }

    /// <summary>The five-digit radix over every live slot: texture key, feature/primitive, VAO sort key, wash mode, class.
    /// Packs all keys in a single sequential pass over the ownership table and sorts contiguous 64-bit words in L2 cache.</summary>
    private static void RebuildOrder(OrderIndexMode mode = OrderIndexMode.FullGrid)
    {
        int featCount = Math.Max((int)ShaderFeature.Content0, ContentPrograms.FeatureCount);
        int featCeiling = featCount - 1;
        int featPrimKeys = featCount * PrimTypes;
        _litCount = 0; _skinCount = 0;
        Array.Clear(_clsCount); Array.Clear(_clsStart); Array.Clear(_clsEnd);

        if (featPrimKeys <= OrderMaxFeatPrim)
        {
            ulong[] keysA = _orderSort.KeysA;
            int live = 0;
            ulong first = 0, diff = 0;
            bool collectDyn = mode == OrderIndexMode.DynOnly;
            if (collectDyn) _dynN = 0;
            for (int i = 0; i < _ownCount; i++)
            {
                if (_oTri[i] == IntPtr.Zero) continue;
                byte cls = _oCls[i];
                int wash = Math.Min((int)_oWash[i], 3);
                int sortKey = SortKey(i);
                int featPrim = FeatPrimKey(i, featCeiling);
                int texKey = _oTexKey[i];
                ulong key = PackOrderKey(i, cls, wash, sortKey, featPrim, texKey);
                if (live == 0) first = key;
                else diff |= key ^ first;
                keysA[live++] = key;
                _clsCount[cls]++;
                if (_oLit[i]) _litCount++;
                if (_oDbPart[i] >= 0 && (DrawRecipe.Flags(_oDbRecipe[i]) & RecipeFlag.Skinned) != 0)
                    _skinOrder[_skinCount++] = i;
                if (collectDyn && IsMover(i)) _dynList[_dynN++] = i;
            }
            if (live > 0)
            {
                ulong[] sorted = RadixSortOrderKeys(keysA, _orderSort.KeysB, live, diff);
                for (int k = 0; k < live; k++)
                {
                    int slot = (int)(sorted[k] & OrderSlotMask);
                    _order[k] = slot;
                    _orderRank[slot] = k;
                }
            }
            int at = 0;
            for (int c = 0; c < AlloyClasses.Count; c++) { _clsStart[c] = at; at += _clsCount[c]; _clsEnd[c] = at; }
            _orderCount = live;
            long tIdx = FrameZones.Now;
            if (mode == OrderIndexMode.FullGrid) BuildIndex();
            else if (mode == OrderIndexMode.DynOnly) MarkDynOrderMoved();
            else MarkOrderRankMoved();
            _churn.IndexTicks += FrameZones.Now - tIdx;
            return;
        }

        if (_featSort.Count.Length < featPrimKeys)
            _featSort.Count = new int[Math.Max(featPrimKeys, _featSort.Count.Length * 2)];
        int[] featPrimCount = _featSort.Count;
        Span<int> washCount = stackalloc int[4];
        washCount.Clear();
        Array.Clear(_sortCount, 0, MaxVdos * 4);
        Array.Clear(_texSortCount, 0, MaxMats);
        Array.Clear(featPrimCount, 0, featPrimKeys);
        for (int i = 0; i < _ownCount; i++)
        {
            if (_oTri[i] == IntPtr.Zero) continue;
            _sortCount[SortKey(i)]++;
            _texSortCount[_oTexKey[i]]++;
            featPrimCount[FeatPrimKey(i, featCeiling)]++;
            washCount[Math.Min((int)_oWash[i], 3)]++;
            _clsCount[_oCls[i]]++;
            if (_oLit[i]) _litCount++;
            if (DbSlot(i) && (DrawRecipe.Flags(_oDbRecipe[i]) & RecipeFlag.Skinned) != 0)
                _skinOrder[_skinCount++] = i;
        }
        int at2 = 0;
        for (int k = 0; k < MaxMats; k++) { int n = _texSortCount[k]; _texSortCount[k] = at2; at2 += n; }
        for (int i = 0; i < _ownCount; i++) if (_oTri[i] != IntPtr.Zero) _order[_texSortCount[_oTexKey[i]]++] = i;
        int live2 = at2;
        at2 = 0;
        for (int k = 0; k < featPrimKeys; k++) { int n = featPrimCount[k]; featPrimCount[k] = at2; at2 += n; }
        for (int k = 0; k < live2; k++) { int i = _order[k]; _orderTmp[featPrimCount[FeatPrimKey(i, featCeiling)]++] = i; }
        at2 = 0;
        for (int k = 0; k < MaxVdos * 4; k++) { int n = _sortCount[k]; _sortCount[k] = at2; at2 += n; }
        for (int k = 0; k < live2; k++) { int i = _orderTmp[k]; _order[_sortCount[SortKey(i)]++] = i; }
        at2 = 0;
        for (int k = 0; k < 4; k++) { int n = washCount[k]; washCount[k] = at2; at2 += n; }
        for (int k = 0; k < live2; k++) { int i = _order[k]; _orderTmp[washCount[Math.Min((int)_oWash[i], 3)]++] = i; }
        at2 = 0;
        for (int k = 0; k < AlloyClasses.Count; k++) { int n = _clsCount[k]; _clsStart[k] = at2; _clsCount[k] = at2; at2 += n; }
        for (int k = 0; k < live2; k++) { int i = _orderTmp[k]; _order[_clsCount[_oCls[i]]++] = i; }
        for (int k = 0; k < AlloyClasses.Count; k++) _clsEnd[k] = _clsCount[k];
        _orderCount = live2;
        long tIdx2 = FrameZones.Now;
        if (mode == OrderIndexMode.FullGrid) BuildIndex();
        else if (mode == OrderIndexMode.DynOnly) RefreshOrderAndDyn();
        else RefreshOrderRank();
        _churn.IndexTicks += FrameZones.Now - tIdx2;
    }

    /// <summary>The middle radix digit: (lit, no-cull, VDO). The cull bit sits UNDER the lit one -- see
    /// <see cref="SortKeyOf"/> -- so inside a class the two-sided parts of each lighting mode run contiguously
    /// and <c>BuildBatches</c>' cut flips face culling at most twice without splitting a program's run.</summary>
    private static int SortKey(int i)
        => SortKeyOf(_oNoCull[i], _oLit[i], _oDbPart[i] >= 0 ? DbVaoKey(i) : _oVao[i]);

    /// <summary>The (feature, primitive) radix digit, under the same pose override the record takes
    /// (<see cref="ShaderFeatures.WithPose"/>). A fresh tenant is unposed at enrollment (its bone slot lands
    /// on the first pose after), so a skinmesh sorts under its content feature until the next enrollment --
    /// one extra cut, briefly.</summary>
    private static int FeatPrimKey(int i, int featCeiling)
        => FeatPrimKeyOf(ShaderFeatures.WithPose((int)_oFeat[i * 4], _oBone[i] >= 0), _oPrim[i], featCeiling);

    /// <summary>Mask bit of map slot <paramref name="s"/>: its index, except for the AO slot -- see
    /// <see cref="AoBit"/> for why that one is out of line.</summary>
    internal static int SlotBit(int s) => s == AoSlot ? AoBit : 1 << s;

    /// <summary>Case-insensitive ASCII compare of a MaterialParameter's name field against a literal, over the
    /// 0x40 bytes the engine's own <c>strncasecmp</c> compares. Allocation-free, and cold anyway. Internal
    /// because <see cref="Particles"/> reads its own <c>.mtr</c> parameter off the same record layout, and two
    /// spellings of "compare a material parameter name" is two answers to a case-folding question.</summary>
    internal static bool NameIs(byte* rec, string name)
    {
        for (int i = 0; i < name.Length; i++)
        {
            byte a = rec[i], b = (byte)name[i];
            if (a >= 'A' && a <= 'Z') a += 32;
            if (b >= 'A' && b <= 'Z') b += 32;
            if (a != b) return false;
        }
        return rec[name.Length] == 0;
    }


}
