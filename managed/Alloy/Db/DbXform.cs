using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

/// <summary><b>The transform step.</b> <c>ObjWorld</c> from the placement columns plus the attach chain and
/// <c>PartWorld</c> down each part tree, visiting only what moved (ADR 0028 section 4). A leaf is
/// <c>S_leaf T_leaf ... S_obj T_obj</c>, row-vector, translation in the fourth row; every scale is uniform, so
/// a part's matrix is its local times its parent's world -- a flat pre-order walk. GAME thread only.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>The compose generation: a per-object stamp says "already composed under this generation"
    /// without clearing an array. Nothing in a live frame bumps it -- staleness is the authority
    /// (<see cref="Stale"/> for the object's placement, <see cref="_partClock"/> for a part pose). It stays as
    /// the one way to force a whole pass, and a recycled slot's zero stamp still reads as never composed.</summary>
    private static int _poseGen = 1;
    /// <summary>Verus-verified dirty-tail cursors and per-object part mark clocks.</summary>
    private static readonly IntPtr _dirtyCursor = cxrs_dirty_cursor_new(SceneDb.MaxObjects);
    private sealed class ComposeIdleState
    {
        public long ObjMark = -1, PartMark = -1;
        public long ObjClock = -1, PartPoseSeq = -1;
        public long FullObjMark = -1, FullObjClock = -1, FullPartPoseSeq = -1;
        public long TotalComposes;
        public int ObjTakes = -1, PartTakes = -1, ObjCount = -1, PartCount = -1, PoseGen = -1;
        public int FullObjTakes = -1, FullPartTakes = -1;
        public bool Dirty = true;
    }
    private static readonly ComposeIdleState _composeIdle = new();

    /// <summary>Monotonic count of completed object matrix composes, including on-demand composes that do not
    /// bump <see cref="SceneDb.Objects"/>'s mark clock.</summary>
    internal static long TotalComposes => _composeIdle.TotalComposes;
    /// <summary>Per object: value of <see cref="SceneDb.PartPoseSeq"/> at the end of its last compose.</summary>
    private static readonly long[] _partPoseComposed = new long[SceneDb.MaxObjects];
    private static int _dirtyUpTo { set { cxrs_dirty_cursor_set_obj(_dirtyCursor, value); _composeIdle.Dirty = true; } }
    private static int _partDirtyUpTo { set { cxrs_dirty_cursor_set_part(_dirtyCursor, value); _composeIdle.Dirty = true; } }
    /// <summary>Per-part world-matrix change stamps and per-child last-snapped anchor keys so
    /// <see cref="ComposeChild"/> and <see cref="SnapAttached"/> skip unchanged children in O(1), plus a per-root
    /// compose counter so <see cref="DanglyBodyOf"/> skips rebuilding body capsules on rate-skipped frames.</summary>
    private sealed class AnchorChangeState
    {
        public readonly uint[] PartGen = new uint[SceneDb.MaxParts];
        public readonly int[] ChildPart = NewChildPart();
        public readonly uint[] ChildGen = new uint[SceneDb.MaxObjects];
        public readonly uint[] ChildScaleGen = new uint[SceneDb.MaxObjects];
        public readonly uint[] ChildAttachTo = new uint[SceneDb.MaxObjects];
        public readonly byte[] ChildMode = new byte[SceneDb.MaxObjects];
        public readonly uint[] RootComposeGen = new uint[SceneDb.MaxObjects];
        public uint Seq = 1;
        public uint VisScaleSeq = 1;

        private static int[] NewChildPart()
        {
            var a = new int[SceneDb.MaxObjects];
            Array.Fill(a, -1);
            return a;
        }
    }

    private static readonly AnchorChangeState _anchor = new();

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void AnchorForget(int i)
    {
        _anchor.ChildPart[i] = -1;
        _anchor.ChildAttachTo[i] = 0;
    }

    private static void AnchorBumpParts(int first, int n)
    {
        if (n <= 0) return;
        uint seq = ++_anchor.Seq;
        int end = Math.Min(SceneDb.MaxParts, first + n);
        for (int p = first; p < end; p++) _anchor.PartGen[p] = seq;
    }

    private static int _composed, _composedParts;
    /// <summary>Per object: how many times it has been composed. <see cref="HitFeed"/> refreshes a hit box only
    /// when this moved since its last fold.</summary>
    internal static readonly int[] ComposeCount = new int[SceneDb.MaxObjects];

    /// <summary>True when neither objects nor part pose/tree clocks moved since the last completed compose.</summary>
    private static bool ComposeIsSettled()
    {
        ComposeIdleState idle = _composeIdle;
        DbTable t = SceneDb.Objects;
        DbTable pt = SceneDb.Parts;
        return !idle.Dirty
            && GuiScaleNow() == _guiScaleFollow.LastScale
            && _poseGen == idle.PoseGen
            && t.DirtyTakes == idle.FullObjTakes
            && t.DirtyMark == idle.FullObjMark
            && t.MarkClock == idle.FullObjClock
            && pt.DirtyTakes == idle.FullPartTakes
            && SceneDb.PartPoseSeq == idle.FullPartPoseSeq;
    }

    /// <summary>Compose everything that has changed since the last pass. Idempotent and cheap to repeat: a
    /// still frame walks an empty tail and composes nothing.</summary>
    private static void ComposePending()
    {
        DbTable t = SceneDb.Objects;
        DbTable pt = SceneDb.Parts;
        ComposeIdleState idle = _composeIdle;
        if (!idle.Dirty && GuiScaleNow() == _guiScaleFollow.LastScale && _poseGen == idle.PoseGen
            && t.DirtyMark == idle.ObjMark && pt.DirtyMark == idle.PartMark
            && t.DirtyTakes == idle.ObjTakes && pt.DirtyTakes == idle.PartTakes
            && t.DirtyCount == idle.ObjCount && pt.DirtyCount == idle.PartCount
            && t.MarkClock == idle.ObjClock && SceneDb.PartPoseSeq == idle.PartPoseSeq)
            return;

        FollowAttachGuiScale();
        int n = t.DirtyCount;
        // seam-feed took the list at the last present, so the tail restarted -- by the take count, not the length:
        // a list refilled past the old cursor before this compose (a panel rebuilt) skipped its first entries.
        int from = cxrs_dirty_cursor_begin_obj(_dirtyCursor, t.DirtyTakes);
        for (int k = from; k < n; k++)
        {
            int i = t.DirtyIndex(k);
            if (!t.LiveAt(i)) continue;
            if ((t.DirtyAt(i) & (Dirty.Xform | Dirty.Tree | Dirty.Anim | Dirty.Created)) == 0) continue;
            ComposeAs(ComposeCause.DirtyList, i);
        }
        cxrs_dirty_cursor_set_obj(_dirtyCursor, n);

        // ...and the PARTS list, because a part-only setter (a pose written by something other than this
        // runtime, a subtree enable, a merged-away bit) marks the part and not its object -- so the object's
        // own dirty entry may never appear and its part matrices would stay as they were.
        int pn = pt.DirtyCount;
        int pfrom = cxrs_dirty_cursor_begin_part(_dirtyCursor, pt.DirtyTakes);
        for (int k = pfrom; k < pn; k++)
        {
            int p = pt.DirtyIndex(k);
            if (!pt.LiveAt(p)) continue;
            if ((pt.DirtyAt(p) & (Dirty.Xform | Dirty.Anim | Dirty.Tree)) == 0) continue;
            DbId o = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(o)) continue;
            // CX-188: the mark has to be NEWER than the object's last compose, keyed on PartPoseClock (bumped
            // only by Anim/Xform/Tree) so Dirty.Deform/Material marks behind the cursor never force a recompose.
            if (SceneDb.PartPoseClock[p] <= _partPoseComposed[o.Index]) continue;
            // The mark is the signal ComposeIndex's own staleness test cannot read, so say it in the one
            // language that test speaks. Exactly one compose per object: it re-stamps _partPoseComposed, and
            // this object's other newly marked parts are then older than the stamp.
            _flags[o.Index] |= ObjAnim.Moved;
            ComposeAs(ComposeCause.PartMark, o.Index);
        }
        cxrs_dirty_cursor_set_part(_dirtyCursor, pn);
        if (t.DirtyCount == n && pt.DirtyCount == pn)
        {
            idle.ObjMark = t.DirtyMark; idle.PartMark = pt.DirtyMark;
            idle.ObjClock = t.MarkClock; idle.PartPoseSeq = SceneDb.PartPoseSeq;
            idle.ObjTakes = t.DirtyTakes; idle.PartTakes = pt.DirtyTakes;
            idle.ObjCount = n; idle.PartCount = pn;
            idle.PoseGen = _poseGen;
            if (from == 0)
            {
                idle.FullObjMark = t.DirtyMark;
                idle.FullObjClock = t.MarkClock;
                idle.FullObjTakes = t.DirtyTakes;
            }
            if (pfrom == 0)
            {
                idle.FullPartPoseSeq = SceneDb.PartPoseSeq;
                idle.FullPartTakes = pt.DirtyTakes;
            }
            idle.Dirty = false;
        }
        else idle.Dirty = true;
    }

    /// <summary>A getter's compose: everything pending, then THIS object even when the dirty tail no longer
    /// holds it. An object moved twice in one pass is on the dirty list once, behind the tail cursor after the
    /// first compose, so <see cref="Compose"/> alone would answer its old matrix.</summary>
    public static void ComposeFor(DbId obj)
    {
        ComposePending();
        ComposeObject(obj);
    }

    /// <summary>Compose one object now (the end of its animate step, and what a getter asks for).</summary>
    private static void ComposeObject(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ComposeIndex(obj.Index);
    }

    /// <summary>The placement the last compose was taken from, so "is this matrix still current" is three
    /// compares and needs no cooperation from whoever wrote the columns. The seam's own setters mark
    /// <c>Dirty.Xform</c> and nothing else -- they have no reason to know about this file -- so a bit of our
    /// own would miss them.</summary>
    private static readonly Vector3[] _fromPos = new Vector3[SceneDb.MaxObjects];
    private static readonly Quaternion[] _fromRot = new Quaternion[SceneDb.MaxObjects];
    private static readonly float[] _fromScale = new float[SceneDb.MaxObjects];

    /// <summary>The attach-chain scale the last compose folded in, so an ANCESTOR's visual scale changing is
    /// staleness too -- <c>Ramp</c> marks the ancestor, and nothing marks its descendants.</summary>
    private static readonly float[] _fromAttach = new float[SceneDb.MaxObjects];

    /// <summary>Is <paramref name="i"/>'s composed matrix still the one its columns imply?</summary>
    private static bool Stale(int i)
        => (_flags[i] & ObjAnim.Moved) != 0
        || SceneDb.ObjPos[i] != _fromPos[i]
        || SceneDb.ObjRot[i] != _fromRot[i]
        || SceneDb.ObjScale[i] != _fromScale[i]
        || AttachScale(i) != _fromAttach[i];

    /// <summary>Compose <paramref name="i"/> under <paramref name="cause"/> without placing attached children yet
    /// (used by the pose layer's intermediate step so <see cref="PlaceChildren"/> runs once in the tail).</summary>
    private static void ComposeAsNoChildren(ComposeCause cause, int i)
    {
        ComposeCause outer = _census.Cause;
        _census.Cause = cause;
        ComposeIndex(i, placeChildren: false);
        _census.Cause = outer;
    }

    private static void ComposeIndex(int i) => ComposeIndex(i, placeChildren: true);

    private static void ComposeIndex(int i, bool placeChildren)
    {
        // CX-120 (gui): an attached object with no behaviour is placed by its parent's part, and that write has
        // to land BEFORE the staleness test or a moving parent would never recompose the child. DbXform.Attach.cs.
        SnapAttached(i);
        ComposeIndexCore(i, placeChildren);
    }

    private static bool ComposeIndexCore(int i, bool placeChildren)
    {
        // The generation dedups within one pass; staleness is the authority, so a setter that ran after this
        // object was composed -- anybody's setter -- is still honoured.
        if (_composeAt[i] == _poseGen && !Stale(i))
        {
            if (placeChildren && (_flags[i] & ObjAnim.ChildrenDue) != 0)
            {
                _flags[i] &= ~ObjAnim.ChildrenDue;
                PlaceChildren(i);
            }
            return false;
        }
        _composeAt[i] = _poseGen;
        // The attach link, noted wherever it is read: the death edge sweeps only the parents something is
        // actually attached to, and this is the one place every attached object passes through.
        DbId attachedTo = SceneDb.ObjAttachTo[i];
        if (!attachedTo.IsNull) NoteAttached(attachedTo);
        float attach = AttachScale(i);
        _fromPos[i] = SceneDb.ObjPos[i];
        _fromRot[i] = SceneDb.ObjRot[i];
        _fromScale[i] = SceneDb.ObjScale[i];
        _fromAttach[i] = attach;
        _flags[i] &= ~ObjAnim.Moved;
        _composed++;
        _composeIdle.TotalComposes++;
        _census.Composes[(int)_census.Cause]++;
        ComposeCount[i]++;
        DbId runRoot = SceneDb.ObjRunRoot[i];
        _anchor.RootComposeGen[SceneDb.Objects.Valid(runRoot) ? runRoot.Index : i]++;

        Vector3 pos = SceneDb.ObjPos[i];
        Quaternion rot = SceneDb.ObjRot[i];
        float scale = SceneDb.ObjScale[i];
        bool lerping = false;
        if (_vt[i]) ObjectBridge.ObjectVisualAdjust?.Invoke(SceneDb.Objects.IdAt(i), ref pos, ref rot, ref scale, out lerping);
        _vtLerp[i] = lerping;
        SceneDb.ObjWorld[i] = Build(scale * attach, rot, pos);
        if (lerping || ((SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0 && !Grafted(i))
            || (SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Wind) != 0)
            ActiveAdd(i);
        if (!(attach > 1e-3f) && Grafted(i)) VanishedGraft(i, attach);
        Sphere(i);
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        if (n > 0)
        {
            Matrix4x4 root = SceneDb.ObjWorld[i];
            // a static object's fold does not fan an anim mark out to every part: only a part this moved is restaged;
            // a parent carrying attached children also tracks per-part world change stamps so unchanged riders skip snap/compose.
            bool still = (SceneDb.ObjFlags[i] & ObjFlag.Static) != 0;
            bool hasKids = _kidHead[i] != 0;
            for (int k = 0; k < n; k++)
            {
                int p = first + k;
                int parent = SceneDb.PartParent[p];
                Matrix4x4 up = parent >= 0 ? SceneDb.PartWorld[parent] : root;
                Matrix4x4 world = Build(SceneDb.PartScale[p], SceneDb.PartRot[p], SceneDb.PartPos[p]) * up;
                if (still || hasKids)
                {
                    if (!NearMatrix(in world, in SceneDb.PartWorld[p]))
                    {
                        if (still) SceneDb.Parts.Mark(p, Dirty.Anim);
                        if (hasKids) _anchor.PartGen[p] = ++_anchor.Seq;
                        SceneDb.PartWorld[p] = world;
                    }
                }
                else
                {
                    SceneDb.PartWorld[p] = world;
                }
            }
            _composedParts += n;
        }
        // AFTER the part walk, so the restage marks it just made (and any other mark taken during this
        // compose) count as folded in rather than as a reason to compose again next pass.
        cxrs_dirty_cursor_set_part_clock(_dirtyCursor, i, SceneDb.Parts.MarkClock);
        _partPoseComposed[i] = SceneDb.PartPoseSeq;
        // LAST, with this object's parts current: the attached children ride them, and the compose visits only
        // what changed -- a child is not marked by its parent's move. DbXform.Attach.cs.
        if (placeChildren)
        {
            _flags[i] &= ~ObjAnim.ChildrenDue;
            PlaceChildren(i);
        }
        else if (_kidHead[i] != 0)
        {
            _flags[i] |= ObjAnim.ChildrenDue;
        }
        return true;
    }

    /// <summary>The object's world cull sphere (<see cref="SceneDb.ObjSphere"/>), which the feed's visible-set
    /// index files objects by -- an object without one is never drawn. Centre is the world origin, radius the
    /// model's stated bound about that origin times the composed scale: the exporter writes those bounds from
    /// the ANIMATED geometry, so the sphere over-reports and can never cull something that should draw.</summary>
    private static void Sphere(int i)
    {
        Matrix4x4 w = SceneDb.ObjWorld[i];
        var centre = new Vector3(w.M41, w.M42, w.M43);
        ModelDef? m = SceneDb.ObjModel[i];
        float r = m == null ? 0f : Bound(m);
        SceneDb.ObjSphere[i] = new Vector4(centre, r * ScaleOf(w));
    }

    /// <summary>The model's bounding radius ABOUT ITS ORIGIN: the furthest of the eight bound corners, because
    /// a part tree is placed at the object's origin and not at the bound's centre. <see cref="ModelDef.Radius"/>
    /// is used when the bounds are empty.</summary>
    private static float Bound(ModelDef m)
    {
        Vector3 a = m.BMin, b = m.BMax;
        float x = MathF.Max(MathF.Abs(a.X), MathF.Abs(b.X));
        float y = MathF.Max(MathF.Abs(a.Y), MathF.Abs(b.Y));
        float z = MathF.Max(MathF.Abs(a.Z), MathF.Abs(b.Z));
        float r = MathF.Sqrt(x * x + y * y + z * z);
        return r > 0f ? r : m.Radius;
    }

    /// <summary>The one placement term <c>Part::GetWorld</c> does not carry: the engine's gob loop in
    /// <c>Scene::AddPartsToDrawBuckets</c> @0x4751d0 climbs the attach chain and multiplies each ancestor's
    /// visual-transform SCALE -- not its adjusted scale -- into the pushed scale. 1.0 without an attachment; a
    /// grafted piece (<see cref="Grafted"/>) is in its creature's ONE tree, so it takes the anchor's world scale.</summary>
    private static float AttachScale(int i)
    {
        if (Grafted(i))
        {
            int a = SceneDb.ObjAttachPart[i];
            return (uint)a < (uint)SceneDb.MaxParts && SceneDb.Parts.LiveAt(a) ? ScaleOf(SceneDb.PartWorld[a]) : 1f;
        }
        float s = 1f;
        DbId up = SceneDb.ObjAttachTo[i];
        for (int hop = 0; hop < MaxAttach && SceneDb.Objects.Valid(up); hop++)
        {
            s *= _visScale[up.Index] * (ObjectBridge.ObjectVisualScale?.Invoke(up) ?? 1f);
            up = SceneDb.ObjAttachTo[up.Index];
        }
        return s;
    }

    /// <summary>A grafted body piece whose anchor's world scale is zero or not a number draws nothing -- the shape
    /// of a creature missing a forearm and hand while its bicep stands. Said once an object, budgeted, with the
    /// anchor's own animated scale and rotation, so the next report names its cause.</summary>
    private static void VanishedGraft(int i, float attach)
    {
        if (_vanishedSaid >= 16 || _vanishedSeen[i] == SceneDb.Objects.IdAt(i).Value) return;
        _vanishedSeen[i] = SceneDb.Objects.IdAt(i).Value;
        _vanishedSaid++;
        int a = SceneDb.ObjAttachPart[i];
        DbId up = SceneDb.ObjAttachTo[i];
        bool validPart = (uint)a < (uint)SceneDb.MaxParts && SceneDb.Parts.LiveAt(a);
        bool validUp = SceneDb.Objects.Valid(up);
        _log?.Always($"DbAnim: grafted piece \"{SceneDb.ObjModel[i]?.Name}\" on \"{(validPart ? SceneDb.NodeNameOf(a) : "-")}\" of "
            + $"\"{(validUp ? SceneDb.ObjModel[up.Index]?.Name : "-")}\" composes at scale {attach} -- it draws "
            + $"NOTHING (anchor part scale {(validPart ? SceneDb.PartScale[a] : 0f)}, rot {(validPart ? SceneDb.PartRot[a] : default)}, creature scale {(validUp ? SceneDb.ObjScale[up.Index] : 0f)})");
    }
    private static int _vanishedSaid;
    private static readonly uint[] _vanishedSeen = new uint[SceneDb.MaxObjects];

    /// <summary>Is <paramref name="o"/> a <c>Gob::Append</c>ed piece -- part of its parent's one tree in the engine,
    /// a child object here? A reference node's model is composed the same way but is its own gob in the engine
    /// (<c>PartReference</c>), so it is not one.</summary>
    internal static bool Grafted(int o)
    {
        if ((SceneDb.ObjSeamFlags[o] & (uint)SeamFlag.Composed) == 0) return false;
        int a = SceneDb.ObjAttachPart[o];
        return (uint)a >= (uint)SceneDb.MaxParts || SceneDb.PartRefObj[a].Value != SceneDb.Objects.IdAt(o).Value;
    }

    /// <summary>The object a grafted piece belongs to in the engine's terms: its parent chain climbed while
    /// <see cref="Grafted"/>. Itself for everything else.</summary>
    internal static int GraftRoot(int o)
    {
        for (int hop = 0; hop < MaxAttach && Grafted(o); hop++)
        {
            DbId up = SceneDb.ObjAttachTo[o];
            if (!SceneDb.Objects.Valid(up)) break;
            o = up.Index;
        }
        return o;
    }

    /// <summary>A similarity transform as a matrix, in the engine's own convention: row-vector, translation in
    /// the fourth row (<c>MakeMatrix4x4</c> @0x6b8ce0, which matches Numerics term for term).</summary>
    private const float StaticMatrixEps = 1e-5f;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool NearMatrix(in Matrix4x4 a, in Matrix4x4 b)
        => MathF.Abs(a.M11 - b.M11) <= StaticMatrixEps && MathF.Abs(a.M12 - b.M12) <= StaticMatrixEps
        && MathF.Abs(a.M13 - b.M13) <= StaticMatrixEps && MathF.Abs(a.M14 - b.M14) <= StaticMatrixEps
        && MathF.Abs(a.M21 - b.M21) <= StaticMatrixEps && MathF.Abs(a.M22 - b.M22) <= StaticMatrixEps
        && MathF.Abs(a.M23 - b.M23) <= StaticMatrixEps && MathF.Abs(a.M24 - b.M24) <= StaticMatrixEps
        && MathF.Abs(a.M31 - b.M31) <= StaticMatrixEps && MathF.Abs(a.M32 - b.M32) <= StaticMatrixEps
        && MathF.Abs(a.M33 - b.M33) <= StaticMatrixEps && MathF.Abs(a.M34 - b.M34) <= StaticMatrixEps
        && MathF.Abs(a.M41 - b.M41) <= StaticMatrixEps && MathF.Abs(a.M42 - b.M42) <= StaticMatrixEps
        && MathF.Abs(a.M43 - b.M43) <= StaticMatrixEps && MathF.Abs(a.M44 - b.M44) <= StaticMatrixEps;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Matrix4x4 Build(float s, Quaternion q, Vector3 p)
    {
        float x2 = q.X + q.X, y2 = q.Y + q.Y, z2 = q.Z + q.Z;
        float xx = q.X * x2, yy = q.Y * y2, zz = q.Z * z2;
        float xy = q.X * y2, xz = q.X * z2, yz = q.Y * z2;
        float wx = q.W * x2, wy = q.W * y2, wz = q.W * z2;
        return new Matrix4x4(
            s * (1f - (yy + zz)), s * (xy + wz),        s * (xz - wy),        0f,
            s * (xy - wz),        s * (1f - (xx + zz)), s * (yz + wx),        0f,
            s * (xz + wy),        s * (yz - wx),        s * (1f - (xx + yy)), 0f,
            p.X,                  p.Y,                  p.Z,                  1f);
    }

    /// <summary>The uniform scale a composed matrix carries: its first row's length. What a local radius is
    /// multiplied by to bound the part the matrix actually draws.</summary>
    public static float ScaleOf(in Matrix4x4 m) => new Vector3(m.M11, m.M12, m.M13).Length();

    // ---- the on-demand getters the seam's by-value slots answer from ----

    /// <summary>The object's composed world matrix, composing first if a setter has run since the last pass.
    /// This is what makes <c>GetPosition</c> after <c>SetPosition</c> answer the new value without waiting for
    /// a frame.</summary>
    public static Matrix4x4 ObjectWorld(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return Matrix4x4.Identity;
        int i = obj.Index;
        ComposeIndex(i);
        return SceneDb.ObjWorld[i];
    }

    /// <summary>Part <paramref name="part"/>'s composed world matrix (an absolute index into
    /// <see cref="SceneDb.Parts"/>), composing its object first if anything moved.</summary>
    public static Matrix4x4 PartWorld(int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(part)) return Matrix4x4.Identity;
        DbId obj = SceneDb.PartObj[part];
        if (SceneDb.Objects.Valid(obj)) ComposeIndex(obj.Index);
        return SceneDb.PartWorld[part];
    }

    /// <summary><c>Part::GetWorld(Vector&amp;, Quaternion&amp;)</c> (Part vtbl +0x20), the one Part member the
    /// game layer calls -- from <c>GuiAurAttachToObject</c>, <c>GuiAttachViewport</c> and the two cross-scene
    /// attach solvers. Decomposed from the composed matrix, so it answers exactly what the renderer draws.</summary>
    public static void PartGetWorld(int part, out Vector3 pos, out Quaternion rot)
    {
        Matrix4x4 m = PartWorld(part);
        pos = new Vector3(m.M41, m.M42, m.M43);
        rot = RotOf(m);
    }

    /// <summary>The rotation a composed matrix carries, as a UNIT quaternion. The matrix is a similarity
    /// transform, so its basis rows are <c>s</c> times a rotation's and
    /// <see cref="Quaternion.CreateFromRotationMatrix"/> would answer norm <c>sqrt(s)</c>; the attach solver
    /// writes this into <c>ObjRot</c>, where a non-unit one scales the attached piece a second time.</summary>
    internal static Quaternion RotOf(in Matrix4x4 m)
    {
        float s = ScaleOf(m);
        if (!(s > 1e-12f)) return Quaternion.Identity;
        float k = 1f / s;
        var b = new Matrix4x4(m.M11 * k, m.M12 * k, m.M13 * k, 0f,
                              m.M21 * k, m.M22 * k, m.M23 * k, 0f,
                              m.M31 * k, m.M32 * k, m.M33 * k, 0f,
                              0f, 0f, 0f, 1f);
        return Quaternion.Normalize(Quaternion.CreateFromRotationMatrix(b));
    }

    /// <summary>The parent-relative rotation that composes to <paramref name="world"/> under
    /// <paramref name="parentWorld"/>: a part's world is its local times its parent's, which is
    /// <c>parent * local</c> in quaternion terms, so the local is <c>parent⁻¹ * world</c>.</summary>
    internal static Quaternion LocalRot(Quaternion world, in Matrix4x4 parentWorld)
        => Quaternion.Normalize(Quaternion.Inverse(RotOf(parentWorld)) * world);

    /// <summary>The part of <paramref name="obj"/> whose node is named <paramref name="name"/>, as an absolute
    /// part index, or -1 (<c>Gob::GetPart(char const*)</c>, Gob vtbl +0x238). Case-insensitive, and scoped to
    /// the parts instanced from the object's own model so a reference sub-tree cannot shadow a name.</summary>
    public static int PartByName(DbId obj, string? name)
    {
        if (!SceneDb.Objects.Valid(obj) || string.IsNullOrEmpty(name)) return -1;
        int i = obj.Index;
        ModelDef? model = SceneDb.ObjModel[i];
        return model == null ? -1 : PartForModelNode(i, model, model.Find(name));
    }

    /// <summary>Zero-allocation <c>byte*</c> twin of <see cref="PartByName(DbId, string?)"/> over at most
    /// <paramref name="maxLen"/> bytes, stopping at the first NUL byte.</summary>
    public static int PartByName(DbId obj, byte* name, int maxLen)
    {
        if (!SceneDb.Objects.Valid(obj) || name == null || maxLen <= 0) return -1;
        int len = 0;
        while (len < maxLen && name[len] != 0) len++;
        if (len == 0) return -1;
        int i = obj.Index;
        ModelDef? model = SceneDb.ObjModel[i];
        if (model == null) return -1;
        NodeDef[] nodes = model.Nodes;
        for (int k = 0; k < nodes.Length; k++)
            if (AsciiEqBytes(name, len, nodes[k].Name)) return PartForModelNode(i, model, k);
        return -1;
    }

    private static int PartForModelNode(int objIdx, ModelDef model, int node)
    {
        if (node < 0) return -1;
        int first = SceneDb.ObjPartFirst[objIdx], n = SceneDb.ObjPartCount[objIdx];
        for (int k = 0; k < n; k++)
        {
            int p = first + k;
            if (SceneDb.PartNode[p] == node && ReferenceEquals(SceneDb.PartModel[p], model)) return p;
        }
        return -1;
    }

    private static bool AsciiEqBytes(byte* a, int len, string b)
    {
        if (b.Length != len) return false;
        for (int i = 0; i < len; i++)
        {
            byte x = a[i];
            if (x >= 'A' && x <= 'Z') x += 32;
            char y = b[i];
            if (y >= 'A' && y <= 'Z') y = (char)(y + 32);
            if (x != y) return false;
        }
        return true;
    }

    /// <summary>The transform step's period numbers: how many objects and parts a frame actually recomposed.
    /// In a still scene both read 0, which makes the change-driven claim checkable.</summary>
    internal static (int Objects, int Parts) TakeComposeCounts()
    {
        var r = (_composed, _composedParts);
        _composed = 0; _composedParts = 0;
        return r;
    }
}
