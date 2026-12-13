using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>Where the scene and camera hit slots meet the cast: three slots take a world-space segment and
/// answer in three shapes -- the <c>CHitInfo</c> KIND, the <c>CAurObject*</c> hit, or that from a pixel -- so
/// the cast, the point write-back and the <c>CHitInfo</c> fill are shared here. The record is passed, never held
/// in a <c>CurrentHitInfo</c> global, so a cast inside a cast's callback cannot clobber its caller's answer.</summary>
internal static unsafe class SeamHit
{
    /// <summary>Cast a world-space segment through <paramref name="scene"/>: write the hit point to
    /// <paramref name="at"/>, fill <paramref name="info"/> byte-identically to the engine's <c>CHitInfo</c>,
    /// and answer the KIND (0 nothing, 1 static, 2 an object) -- which is what <c>Scene::HitCheck</c> returns
    /// and what <c>GetGameobjectHit</c> reads back out of <c>+0x24</c>.</summary>
    internal static HitKind Cast(DbId scene, Vector3 from, Vector3 to, Vec3* at, nint info)
        => Cast(scene, from, to, at, info, out _);

    /// <inheritdoc cref="Cast(DbId, Vector3, Vector3, Vec3*, nint)"/>
    /// <param name="obj">The object hit, for the slot that returns one.</param>
    internal static HitKind Cast(DbId scene, Vector3 from, Vector3 to, Vec3* at, nint info, out DbId obj)
    {
        obj = default;
        // The ignore list comes from a small STACK of buffers, not one shared static: a cast can re-enter (a
        // hit handler that casts again), and a single buffer would hand the inner cast's list to the outer
        // one. HitQuery wants a DbId[], so this cannot be a stackalloc -- it is a depth-indexed pool instead,
        // which allocates nothing and is honest about its ceiling.
        if (!RustHost.P17SmHitRayValid(from, to)) return HitKind.None;
        int depth = _depth;
        if (depth >= MaxDepth)
        {
            RustHost.P17SmNoteHitTooDeep();
            return HitKind.None;
        }
        _depth = depth + 1;
        try
        {
            HitQuery q = HitQuery.Pick(scene, from, to);
            int ignoreCount = 0;
            nint* ignoreList = null;
            if (info != 0)
            {
                var h = new CHitInfo(info);
                q.SurfaceMask = (ulong)h.SurfaceMask;
                q.BoxOnly = h.BoxOnly != 0;
                q.BoxExpand = EngineBoxExpand();
                // CHitInfo+0x00 non-zero is the engine's "statics only": Scene::HitCheck runs the BSP pass and stops.
                q.Objects = h.Mode == 0;
                ignoreCount = h.IgnoreCount;
                ignoreList = (nint*)h.IgnoreList;
                // HitPartOnBSPNode's ground arm is gated on BOTH ignore words being zero, so a record that carries
                // an ignore list (every mouse pick: the followed creature) does not fall through to the plane.
                q.Ground = HitTest.GroundPlane && ignoreCount == 0 && ignoreList == null;
            }

            // Records created since the last fold are not in the index yet, and the engine casts MID-LOAD
            // (see HitFeed.Sync). Outermost cast only: a re-entrant one is inside the same frame's data.
            if (depth == 0) HitFeed.Sync(scene, q.Objects);

            SeamHitState st = _state;
            int effIgnore = q.Objects && ignoreCount > 0 && ignoreList != null ? ignoreCount : 0;
            bool canMemo = RustHost.P17SmHitMemoCanUse(depth, effIgnore);
            WorldStamp stamp = default;
            ulong ignoreHash = 0;
            if (canMemo)
            {
                stamp = CaptureStamp();
                ignoreHash = HashIgnore(ignoreList, effIgnore);
                if (TryMemo(st, in stamp, in q, ignoreList, effIgnore, ignoreHash, out bool memoHit, out HitResult memoRes))
                {
                    st.MemoHits++;
                    if (!memoHit) return HitKind.None;
                    obj = memoRes.Obj;
                    if (at != null) { at->X = memoRes.Point.X; at->Y = memoRes.Point.Y; at->Z = memoRes.Point.Z; }
                    if (info != 0) HitTest.Fill(in memoRes, (byte*)info);
                    return memoRes.Kind;
                }
            }

            int setCount = 0;
            if (effIgnore > 0)
            {
                setCount = SetIgnore(ignoreList, effIgnore, _ignore[depth], ref st.IgnoreSet[depth]);
                if (setCount > 0) q.IgnoreBits = _ignore[depth];
            }

            bool hit;
            HitResult r;
            try { hit = HitTest.Cast(in q, out r); }
            finally { if (setCount > 0) ClearIgnore(_ignore[depth], st.IgnoreSet[depth], setCount); }

            if (canMemo) SaveMemo(st, in stamp, in q, ignoreList, effIgnore, ignoreHash, hit, in r);

            if (!hit) return HitKind.None;
            obj = r.Obj;
            if (at != null) { at->X = r.Point.X; at->Y = r.Point.Y; at->Z = r.Point.Z; }
            if (info != 0) HitTest.Fill(in r, (byte*)info);
            return r.Kind;
        }
        finally { _depth = depth; }
    }

    /// <summary>The query a slot's <c>CHitInfo</c> describes: the caller's surface mask, box-only bit,
    /// statics-only gate and ignore list, all of which the real client fills (it replaces the mask with
    /// <c>CClientExoApp::GetHitCheckMaterialMask</c>'s value and ignores the followed creature). A null record
    /// is a plain pick. <paramref name="boxExpand"/> is the engine's box-pick margin.</summary>
    internal static HitQuery Query(DbId scene, Vector3 from, Vector3 to, nint info, ulong[] ignore, Vector3 boxExpand)
    {
        HitQuery q = HitQuery.Pick(scene, from, to);
        if (info == 0) return q;
        var h = new CHitInfo(info);
        q.SurfaceMask = (ulong)h.SurfaceMask;
        q.BoxOnly = h.BoxOnly != 0;
        q.BoxExpand = boxExpand;
        // CHitInfo+0x00 non-zero is the engine's "statics only": Scene::HitCheck runs the BSP pass and stops.
        q.Objects = h.Mode == 0;
        int n = h.IgnoreCount;
        nint* list = (nint*)h.IgnoreList;
        // HitPartOnBSPNode's ground arm is gated on BOTH ignore words being zero, so a record that carries
        // an ignore list (every mouse pick: the followed creature) does not fall through to the plane.
        q.Ground = HitTest.GroundPlane && n == 0 && list == null;
        if (!q.Objects || n <= 0 || list == null) return q;
        Ignore(info, ignore, true);
        q.IgnoreBits = ignore;
        return q;
    }

    /// <summary>Set (or clear, after the cast) one bit a record for every object on the record's ignore list. The
    /// list is long: <c>CNWCObject::SetUseable</c> @0x7e9450 puts EVERY non-usable object on it (bloodstains, decor),
    /// and <c>SetHitcheckIgnoreList</c> @0x645970 hands the mouse picks the whole of it, so a cap here made the
    /// surplus pickable. Clearing re-walks the same list, so a cast costs O(list) and nothing else.</summary>
    private static void Ignore(nint info, ulong[] bits, bool on)
    {
        if (info == 0) return;
        var h = new CHitInfo(info);
        int n = h.IgnoreCount;
        nint* list = (nint*)h.IgnoreList;
        if (n <= 0 || list == null) return;
        for (int i = 0; i < n; i++)
        {
            DbId o = Facade.ObjectId(list[i]);
            if (!SceneDb.Objects.Valid(o)) continue;
            if (!RustHost.P17SmHitIgnoreBitCoords(o.Index, bits.Length, out RustSmHitIgnoreBitCoords bc)) continue;
            if (on) bits[bc.Word] |= bc.Mask;
            else bits[bc.Word] &= ~bc.Mask;
        }
    }

    /// <summary>Set ignore bits once and record the indices set so teardown clears only those bits without
    /// re-reading native memory or re-resolving <see cref="Facade.ObjectId"/>.</summary>
    private static int SetIgnore(nint* list, int n, ulong[] bits, ref int[] recorded)
    {
        if (n > recorded.Length)
        {
            int cap = RustHost.P17SmHitNextIgnoreCap(recorded.Length, n);
            if (cap <= 0) return 0;
            recorded = new int[cap];
        }
        int count = 0;
        for (int i = 0; i < n; i++)
        {
            DbId o = Facade.ObjectId(list[i]);
            if (!SceneDb.Objects.Valid(o)) continue;
            int idx = o.Index;
            if (!RustHost.P17SmHitIgnoreBitCoords(idx, bits.Length, out RustSmHitIgnoreBitCoords bc)) continue;
            if ((bits[bc.Word] & bc.Mask) != 0) continue;
            bits[bc.Word] |= bc.Mask;
            recorded[count++] = idx;
        }
        return count;
    }

    private static void ClearIgnore(ulong[] bits, int[] recorded, int count)
    {
        for (int i = 0; i < count; i++)
        {
            if (RustHost.P17SmHitIgnoreBitCoords(recorded[i], bits.Length, out RustSmHitIgnoreBitCoords bc))
                bits[bc.Word] &= ~bc.Mask;
        }
    }

    private static ulong HashIgnore(nint* list, int n) => RustHost.P17SmHitIgnoreHash(list, n);

    private struct WorldStamp
    {
        public long ObjClock, PartClock, SceneClock, Folds, Refreshed, GridFiled, GridSkipped;
        public long TotalComposes, TriggerVer, TextBuilds;
        public int DirtyTakes, GridEntries, GridOversize, Triggers;
        public float MinDoorAlpha;
        public bool WalkMeshDefault, GroundPlane;

        public readonly bool Equals(in WorldStamp o)
            => DirtyTakes == o.DirtyTakes
            && ObjClock == o.ObjClock
            && PartClock == o.PartClock
            && SceneClock == o.SceneClock
            && Folds == o.Folds
            && Refreshed == o.Refreshed
            && GridFiled == o.GridFiled
            && GridSkipped == o.GridSkipped
            && TotalComposes == o.TotalComposes
            && TriggerVer == o.TriggerVer
            && TextBuilds == o.TextBuilds
            && GridEntries == o.GridEntries
            && GridOversize == o.GridOversize
            && Triggers == o.Triggers
            && MinDoorAlpha == o.MinDoorAlpha
            && WalkMeshDefault == o.WalkMeshDefault
            && GroundPlane == o.GroundPlane;
    }

    private static WorldStamp CaptureStamp() => new()
    {
        DirtyTakes = SceneDb.Objects.DirtyTakes,
        ObjClock = SceneDb.Objects.MarkClock,
        PartClock = SceneDb.Parts.MarkClock,
        SceneClock = SceneDb.Scenes.MarkClock,
        Folds = HitFeed.Folds,
        Refreshed = HitBounds.Refreshed,
        GridFiled = HitGrid.Filed,
        GridSkipped = HitGrid.RefilesSkipped,
        TotalComposes = DbAnim.TotalComposes,
        TriggerVer = DbTriggers.Version,
        TextBuilds = TextObjects.Builds,
        GridEntries = HitGrid.Entries,
        GridOversize = HitGrid.Oversize,
        Triggers = DbTriggers.Count,
        MinDoorAlpha = HitTest.MinDoorAlpha,
        WalkMeshDefault = HitTest.WalkMeshDefault,
        GroundPlane = HitTest.GroundPlane,
    };

    /// <summary>Invalidates all cached cast memo entries (for check resets or area edges).</summary>
    internal static void ClearMemo()
    {
        MemoSlot[] slots = _state.Memo;
        for (int k = 0; k < MemoSlots; k++) slots[k].Valid = false;
    }

    private static bool TryMemo(SeamHitState st, in WorldStamp stamp, in HitQuery q,
                                nint* ignoreList, int effIgnore, ulong ignoreHash,
                                out bool hit, out HitResult res)
    {
        hit = false;
        res = default;
        MemoSlot[] slots = st.Memo;
        for (int k = 0; k < MemoSlots; k++)
        {
            MemoSlot s = slots[k];
            if (!s.Valid) continue;
            if (!s.Stamp.Equals(in stamp)) continue;
            if (s.Scene != q.Scene || s.From != q.From || s.To != q.To
                || s.SurfaceMask != q.SurfaceMask || s.BoxOnly != q.BoxOnly
                || s.Objects != q.Objects || s.Ground != q.Ground
                || s.BoxExpand != q.BoxExpand
                || s.IgnoreCount != effIgnore || s.IgnoreHash != ignoreHash)
                continue;
            if (effIgnore > 0)
            {
                bool same = true;
                nint[] buf = s.IgnoreBuf;
                for (int i = 0; i < effIgnore; i++)
                    if (buf[i] != ignoreList[i]) { same = false; break; }
                if (!same) continue;
            }
            if (s.Hit && !s.Result.Obj.IsNull && !SceneDb.Objects.Valid(s.Result.Obj)) continue;
            hit = s.Hit;
            res = s.Result;
            return true;
        }
        return false;
    }

    private static void SaveMemo(SeamHitState st, in WorldStamp stamp, in HitQuery q,
                                 nint* ignoreList, int effIgnore, ulong ignoreHash,
                                 bool hit, in HitResult r)
    {
        MemoSlot s = st.Memo[st.MemoNext];
        st.MemoNext = RustHost.P17SmHitMemoNextSlot(st.MemoNext);
        s.Valid = true;
        s.Stamp = stamp;
        s.Scene = q.Scene;
        s.From = q.From;
        s.To = q.To;
        s.BoxExpand = q.BoxExpand;
        s.SurfaceMask = q.SurfaceMask;
        s.BoxOnly = q.BoxOnly;
        s.Objects = q.Objects;
        s.Ground = q.Ground;
        s.IgnoreCount = effIgnore;
        s.IgnoreHash = ignoreHash;
        if (effIgnore > 0)
        {
            if (s.IgnoreBuf.Length < effIgnore)
            {
                int nextCap = RustHost.P17SmHitMemoBufCap(s.IgnoreBuf.Length, effIgnore);
                s.IgnoreBuf = new nint[nextCap];
            }
            for (int i = 0; i < effIgnore; i++) s.IgnoreBuf[i] = ignoreList[i];
        }
        s.Hit = hit;
        s.Result = r;
    }

    private const int MemoSlots = 4, MemoMaxIgnore = 512;

    private sealed class MemoSlot
    {
        public bool Valid, Hit;
        public WorldStamp Stamp;
        public DbId Scene;
        public Vector3 From, To, BoxExpand;
        public ulong SurfaceMask, IgnoreHash;
        public bool BoxOnly, Objects, Ground;
        public int IgnoreCount;
        public nint[] IgnoreBuf = Array.Empty<nint>();
        public HitResult Result;
    }

    private sealed class SeamHitState
    {
        public readonly int[][] IgnoreSet = InitIgnoreSet();
        public readonly MemoSlot[] Memo = InitMemo();
        public int MemoNext;
        public long MemoHits;

        private static int[][] InitIgnoreSet()
        {
            var a = new int[MaxDepth][];
            for (int i = 0; i < MaxDepth; i++) a[i] = new int[64];
            return a;
        }

        private static MemoSlot[] InitMemo()
        {
            var a = new MemoSlot[MemoSlots];
            for (int i = 0; i < MemoSlots; i++) a[i] = new MemoSlot();
            return a;
        }
    }

    private static readonly SeamHitState _state = new();

    /// <summary>Identical same-state casts answered from <see cref="SeamHit"/>'s memo.</summary>
    internal static long MemoHits => _state.MemoHits;

    /// <summary>Nested casts one thread may have in flight. Two is the engine's deepest shape; four is slack.</summary>
    private const int MaxDepth = 4;
    /// <summary><c>g_HitCheckBoxExpansion</c>, the margin <c>CClientExoAppInternal::UpdateCamera</c> @0x63fbb0 sets
    /// each frame from the camera distance and <c>PartTriMesh::HitCheckGeom</c> @0x438570 adds to every box pick.</summary>
    private static readonly nint BoxExpansion = Native.Sym(SymbolMap.HitCheckBoxExpansion);

    /// <summary>The engine's box-pick margin as it stands this frame; zero where the global is not resolved.</summary>
    private static Vector3 EngineBoxExpand() => BoxExpansion == 0 ? default : *(Vector3*)BoxExpansion;

    /// <summary>The engine's box-pick margin as it stands, for the pick diagnostic.</summary>
    internal static Vector3 BoxMargin => EngineBoxExpand();

    [ThreadStatic] private static int _depth;
    /// <summary>One ignore bitset a nesting depth, a bit a record index.</summary>
    private static readonly ulong[][] _ignore = Pool();
    private static ulong[][] Pool()
    {
        var a = new ulong[MaxDepth][];
        for (int i = 0; i < MaxDepth; i++) a[i] = new ulong[(SceneDb.MaxObjects + 63) / 64];
        return a;
    }

    /// <summary>Casts refused past <see cref="MaxDepth"/> -- counted, never silent.</summary>
    internal static string Stats()
    {
        long tooDeep = RustHost.P17SmCensusSnapshot().HitTooDeep;
        return tooDeep == 0 ? "" : $"hit seam: {tooDeep} casts REFUSED (nested past {MaxDepth})";
    }
}
