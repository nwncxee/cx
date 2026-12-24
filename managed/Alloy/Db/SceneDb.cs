using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>A generation-checked handle into one <see cref="SceneDb"/> table (ADR 0028). Low 20 bits index, high
/// 12 bits generation; 0 is null. A handle to a dead record resolves to nothing, which is why no table keyed on
/// a handle needs a death notice to stay correct -- the recycled-address class of bug cannot be expressed.</summary>
public readonly record struct DbId(uint Value)
{
    public const int IndexBits = 20;
    public const uint IndexMask = (1u << IndexBits) - 1;
    public int Index => (int)(Value & IndexMask);
    public uint Gen => Value >> IndexBits;
    public bool IsNull => Value == 0;
    public static DbId Make(int index, uint gen) => new(((gen & 0xFFF) << IndexBits) | (uint)index);
}

/// <summary>What changed on a record since the renderer last looked (ADR 0028: change-driven build). A seam
/// setter ORs its bit in and appends the record to its table's dirty list once.</summary>
[Flags]
public enum Dirty : uint
{
    None = 0,
    Xform = 1 << 0,
    Material = 1 << 1,
    Visible = 1 << 2,
    Anim = 1 << 3,
    Tree = 1 << 4,
    Texture = 1 << 5,
    Text = 1 << 6,
    Created = 1 << 7,
    Destroyed = 1 << 8,
    /// <summary>GPU dynamic-vertex or bone-palette update that leaves local TRS transforms and <c>PartWorld</c> unchanged.</summary>
    Deform = 1 << 9,
}

/// <summary>What an object record is, which decides which interface its facade carries.</summary>
public enum ObjKind : byte { Free, Model, Text, Light, Empty }

/// <summary>The boolean state a <c>Gob</c> kept as bits, as one word per object
/// (<see cref="SceneDb.ObjSeamFlags"/>). Owner: the seam-obj stream.</summary>
[Flags]
public enum SeamFlag : uint
{
    None = 0,
    /// <summary>`TurnOnShadows` / `TurnOffShadows`.</summary>
    Shadows = 1 << 0,
    /// <summary>`EnableFog` / `DisableFog`.</summary>
    Fog = 1 << 1,
    /// <summary>`SetWind(true, strength)`.</summary>
    Wind = 1 << 2,
    /// <summary>`SetAsCharacter` -- the engine's "this is a creature" marker.</summary>
    Character = 1 << 3,
    /// <summary>`SetRenderPersonalSpace`.</summary>
    PersonalSpace = 1 << 4,
    /// <summary>`SetPropagateHighlightEffects`.</summary>
    PropagateHighlight = 1 << 5,
    /// <summary>`EnableInViewVolume` -- the object asked to be view-volume tested.</summary>
    InViewTest = 1 << 6,
    /// <summary>The last test's answer, which `IsInViewVolume` reports.</summary>
    InView = 1 << 7,
    /// <summary>`SetOverrideTextureFilter`.</summary>
    TexFilterOverride = 1 << 8,
    /// <summary>The model has a skinned mesh (`ContainsSkinnedMeshes`).</summary>
    Skinned = 1 << 9,
    /// <summary>A colour shift is active (`SetColorShifting` with a non-zero amount).</summary>
    ColourShift = 1 << 10,
    /// <summary>Self-illumination was set (`SetIllumination`).</summary>
    Illuminated = 1 << 11,
    /// <summary>Animations enabled (`EnableAnimations` / `DisableAnimations`), set at creation.</summary>
    Animate = 1 << 12,
    /// <summary>Animations forced even off screen (`EnableForceAnimations`).</summary>
    ForceAnimate = 1 << 13,
    /// <summary>`SetSynchronizeAnimations`.</summary>
    SyncAnimate = 1 << 14,
    /// <summary>The object draws last in its scene (`GobRenderLast` / `Scene::RenderGobLast`).</summary>
    RenderLast = 1 << 15,
    /// <summary>The object has been attached to a valid scene at least once. Not state the game can see --
    /// it exists so a sceneless `GetScene` can say whether the object was never attached (a missing attach
    /// path) or was attached and detached (an ordering difference), which are different bugs.</summary>
    EverAttached = 1 << 16,
    /// <summary>This object is a PIECE of its attach parent's one part tree -- what `Gob::Append` grafted on,
    /// or a reference node's sub-model -- rather than a separate gob riding a node. The engine had one part
    /// range and so needed no such mark; CX makes each piece its own record, and the walks that have to see
    /// the composition as one tree read this.</summary>
    Composed = 1 << 17,
    /// <summary>The object's colour shift is the highlight's own tint, written by <c>CNWCAnimBase::RefreshHilite</c>.</summary>
    HighlightShift = 1 << 18,
    /// <summary>The object's illumination is the highlight's own, written by <c>CNWCAnimBase::RefreshHilite</c>.</summary>
    HighlightIllum = 1 << 19,
}

/// <summary>The generation/free-list core every <see cref="SceneDb"/> table shares (backed by Verus-verified
/// <c>cxrs</c>). Index 0 is reserved so a zero handle is null; generations advance on free, and single slots share
/// the high-water cursor with power-of-two ranges so neither can overlap the other.</summary>
public sealed unsafe partial class DbTable : IDisposable
{
    [DllImport("cxrs")]
    private static extern IntPtr cxrs_db_table_new(int cap);
    [DllImport("cxrs")]
    private static extern void cxrs_db_table_free(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_high(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_live(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_range_held(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_db_table_gen_at(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_db_table_alloc(IntPtr t, uint* genOut);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_free_id(IntPtr t, uint id, uint* genOut);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_alloc_range(IntPtr t, int count, int* firstOut, uint* gensOut);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_free_range(IntPtr t, int first, uint* gensOut, int gensCap);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_db_table_trim_ranges(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_db_table_mark(IntPtr t, int i, uint d);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_db_table_dirty_at(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_dirty_count(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_dirty_index(IntPtr t, int k);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_db_table_dirty_takes(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_db_table_take_dirty(IntPtr t);

    public enum StaticTrackKind : byte { None = 0, Objects = 1, Parts = 2 }

    /// <summary>Ring capacity for recent static-object / static-part marks; overflow falls back to a full watch scan.</summary>
    public const int StaticDirtyRingCap = 256;
    private const int StaticDirtyRingMask = StaticDirtyRingCap - 1;

    private readonly uint[] _gen;
    private readonly long[] _markAt;
    private readonly long[]? _poseClock;
    private readonly StaticTrackKind _staticKind;
    private readonly int[]? _staticDirtyRing;
    private long _markClock;
    private long _staticMarkClock;
    private long _reMarkClock;
    private long _takeMarkClock;
    private long _poseSeq;
    private IntPtr _tbl;

    public DbTable(int capacity, long[]? poseClock = null, StaticTrackKind staticKind = StaticTrackKind.None)
    {
        _gen = new uint[capacity];
        _markAt = new long[capacity];
        _poseClock = poseClock;
        _staticKind = staticKind;
        _staticDirtyRing = staticKind != StaticTrackKind.None ? new int[StaticDirtyRingCap] : null;
        _tbl = cxrs_db_table_new(capacity);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private void RecordStaticTouch(int i)
    {
        if (_staticDirtyRing == null) return;
        if (_staticKind == StaticTrackKind.Objects)
        {
            if ((uint)i < (uint)SceneDb.ObjFlags.Length && (SceneDb.ObjFlags[i] & ObjFlag.Static) != 0)
            {
                long seq = unchecked(++_staticMarkClock);
                _staticDirtyRing[(int)(seq & StaticDirtyRingMask)] = i;
            }
        }
        else if ((uint)i < (uint)SceneDb.PartObj.Length)
        {
            int oi = SceneDb.PartObj[i].Index;
            if ((uint)oi < (uint)SceneDb.ObjFlags.Length && (SceneDb.ObjFlags[oi] & ObjFlag.Static) != 0)
            {
                long seq = unchecked(++_staticMarkClock);
                _staticDirtyRing[(int)(seq & StaticDirtyRingMask)] = i;
            }
        }
    }

    ~DbTable() => Dispose();

    /// <summary>Release the native table backing this instance.</summary>
    public void Dispose()
    {
        IntPtr p = _tbl;
        if (p == IntPtr.Zero) return;
        _tbl = IntPtr.Zero;
        cxrs_db_table_free(p);
        GC.SuppressFinalize(this);
    }

    public int Capacity => _gen.Length;
    /// <summary>One past the highest index ever handed out: a dense walk's bound.</summary>
    public int High => cxrs_db_table_high(_tbl);
    public int Live => cxrs_db_table_live(_tbl);

    /// <summary>Allocate a slot, or null when the table is full (the caller logs and refuses; never a quiet drop).</summary>
    public DbId Alloc()
    {
        uint g;
        uint id = cxrs_db_table_alloc(_tbl, &g);
        if (id == 0) return default;
        int idx = (int)(id & DbId.IndexMask);
        _gen[idx] = g;
        _markAt[idx] = unchecked(++_markClock);
        if (_poseClock != null) _poseClock[idx] = 0;
        return new DbId(id);
    }

    /// <summary>Free a live slot: the generation moves on now, so every outstanding handle to it is dead.</summary>
    public void Free(DbId id)
    {
        uint g;
        if (cxrs_db_table_free_id(_tbl, id.Value, &g) != 0)
        {
            int idx = id.Index;
            _gen[idx] = g;
            _markAt[idx] = unchecked(++_markClock);
            _reMarkClock = unchecked(_reMarkClock + 1);
            RecordStaticTouch(idx);
            if (_poseClock != null) _poseClock[idx] = 0;
        }
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public bool Valid(DbId id)
    {
        int i = id.Index;
        uint g = (uint)i < (uint)_gen.Length ? _gen[i] : 0;
        return i != 0 && (g & (1u << 31)) != 0 && (g & 0xFFF) == id.Gen;
    }

    /// <summary>Allocate <paramref name="count"/> contiguous live slots from a power-of-two chunk sharing the
    /// single-slot cursor. False when the table is full or the run is past the biggest size class.</summary>
    public bool AllocRange(int count, out int first)
    {
        first = 0;
        if (count <= 0) return false;
        int f;
        if (cxrs_db_table_alloc_range(_tbl, count, &f, null) == 0) return false;
        first = f;
        for (int i = f; i < f + count; i++)
        {
            _gen[i] = cxrs_db_table_gen_at(_tbl, i);
            _markAt[i] = unchecked(++_markClock);
            if (_poseClock != null) _poseClock[i] = 0;
        }
        return true;
    }

    /// <summary>Release a run from <see cref="AllocRange"/>: every slot's generation advances now, each is marked
    /// destroyed, and the chunk returns to <see cref="High"/> or its size-class bin.</summary>
    public void FreeRange(int first, int count)
    {
        int cap = cxrs_db_table_free_range(_tbl, first, null, 0);
        if (cap <= 0) return;
        for (int i = first; i < first + cap; i++)
        {
            if (LiveAt(i))
            {
                _markAt[i] = unchecked(++_markClock);
                RecordStaticTouch(i);
            }
            _gen[i] = cxrs_db_table_gen_at(_tbl, i);
            if (_poseClock != null) _poseClock[i] = 0;
        }
    }

    /// <summary>Give every free chunk that touches the top back to the cursor, repeatedly. The area edge;
    /// it moves nothing.</summary>
    public void TrimRanges() => cxrs_db_table_trim_ranges(_tbl);

    /// <summary>Slots held by live chunks, including each chunk's rounding waste.</summary>
    public int RangeHeld => cxrs_db_table_range_held(_tbl);

    /// <summary>True for an allocated slot (a dense walk's test).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public bool LiveAt(int i) => (_gen[i] & (1u << 31)) != 0;

    public DbId IdAt(int i) => DbId.Make(i, _gen[i] & 0xFFF);

    /// <summary>OR <paramref name="d"/> into slot <paramref name="i"/>'s dirty set; the first bit since the last
    /// <see cref="TakeDirty"/> appends it to the dirty list.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public void Mark(int i, Dirty d)
    {
        cxrs_db_table_mark(_tbl, i, (uint)d);
        if ((uint)i < (uint)_markAt.Length)
        {
            if (_markAt[i] > _takeMarkClock) _reMarkClock = unchecked(_reMarkClock + 1);
            _markAt[i] = unchecked(++_markClock);
            RecordStaticTouch(i);
        }
        if (_poseClock != null && (d & (Dirty.Anim | Dirty.Xform | Dirty.Tree)) != 0 && (uint)i < (uint)_poseClock.Length)
            _poseClock[i] = unchecked(++_poseSeq);
    }

    /// <summary>Monotonic clock bumped whenever a slot is re-marked within the current dirty epoch or freed,
    /// so incremental dirty-tail readers know to revisit earlier dirty-list entries.</summary>
    public long ReMarkClock => _reMarkClock;

    /// <summary>Monotonic clock bumped only on pose/xform/tree marks when backed by a pose-clock array.</summary>
    public long PoseSeq => _poseSeq;

    /// <summary>A monotonic stamp per mark on the game thread so readers can test change with one compare.</summary>
    public long MarkClock => _markClock;
    /// <summary>Monotonic stamp bumped only when a static (<see cref="ObjFlag.Static"/>) record is marked or freed.</summary>
    public long StaticMarkClock => _staticMarkClock;
    /// <summary>Record index recorded at static-mark sequence <paramref name="seq"/> inside the 256-entry dirty ring.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public int StaticDirtyAt(long seq) => _staticDirtyRing![(int)(seq & StaticDirtyRingMask)];
    /// <inheritdoc cref="MarkClock"/>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public long MarkAt(int i) => (uint)i < (uint)_markAt.Length ? _markAt[i] : 0;

    public Dirty DirtyAt(int i) => (Dirty)cxrs_db_table_dirty_at(_tbl, i);
    public int DirtyCount => cxrs_db_table_dirty_count(_tbl);
    public int DirtyIndex(int k) => cxrs_db_table_dirty_index(_tbl, k);
    /// <summary>How many times <see cref="TakeDirty"/> has run: a reader's cursor is valid while unchanged.</summary>
    public int DirtyTakes => cxrs_db_table_dirty_takes(_tbl);
    /// <summary>The list's position as one value (takes, length): equal means nothing was marked since.</summary>
    public long DirtyMark => ((long)DirtyTakes << 32) | (uint)DirtyCount;

    /// <summary>Close the frame's dirty set: the consumer has visited <see cref="DirtyIndex"/>(0..<see cref="DirtyCount"/>).</summary>
    public void TakeDirty()
    {
        _takeMarkClock = _markClock;
        cxrs_db_table_take_dirty(_tbl);
    }
}

/// <summary>ADR 0028: <b>CX's scene database</b> -- struct-of-arrays tables indexed by <see cref="DbId"/>,
/// driven by the game layer through the Aurora seam and read by the renderer, in place of the engine's
/// <c>Scene</c>/<c>Gob</c>/<c>Part</c> objects. The GAME thread is the only writer and the renderer reads a
/// per-frame <c>RenderSnapshot</c> of the dirty lists, so neither waits. A stream adds columns here, appended.</summary>
public static partial class SceneDb
{
    /// <summary>Records held at once. Objects: every creature, placeable, item, door, VFX, GUI control and text
    /// across every live scene (the heaviest measured area ~3k gobs, GUI ~2k). Parts: the instance trees.</summary>
    public const int MaxScenes = 256, MaxObjects = 1 << 16, MaxParts = 1 << 19, MaxCameras = 512;

    /// <summary>Per-part monotonic stamp updated only on <c>Dirty.Anim | Dirty.Xform | Dirty.Tree</c> so
    /// <c>Dirty.Deform</c>/<c>Dirty.Material</c> marks behind a dirty cursor do not force a recompose.</summary>
    internal static readonly long[] PartPoseClock = new long[MaxParts];
    internal static long PartPoseSeq => Parts.PoseSeq;

    public static readonly DbTable Scenes = new(MaxScenes);
    public static readonly DbTable Objects = new(MaxObjects, staticKind: DbTable.StaticTrackKind.Objects);
    public static readonly DbTable Parts = new(MaxParts, PartPoseClock, DbTable.StaticTrackKind.Parts);
    public static readonly DbTable Cameras = new(MaxCameras);

    /// <summary>The column of this name, which Rust makes and shapes (<c>scene_columns.rs</c>): a new one is a line there
    /// and a field here. Columns of references stay arrays.</summary>
    private static Col<T> Bind<T>(string name, int length) where T : unmanaged => SceneColumnBook.Bind<T>(name, length);

    // ---- objects (the CAurObject records) ----
    public static readonly Col<ObjKind> ObjKindOf = Bind<ObjKind>(nameof(ObjKindOf), MaxObjects);
    /// <summary>The model the object was created from (null for an empty/text object); its LOD siblings in <see cref="ObjLod"/>.</summary>
    public static readonly ModelDef?[] ObjModel = new ModelDef?[MaxObjects];
    public static readonly Col<DbId> ObjScene = Bind<DbId>(nameof(ObjScene), MaxObjects);
    /// <summary>The last scene the object joined: what <c>CAurBehaviorCrossSceneAttach::SetScene(old,new)</c>
    /// @0x68c250 keeps at +0x70, so a control the game moved into a viewport scene goes back there.</summary>
    public static readonly Col<DbId> ObjCrossScene = Bind<DbId>(nameof(ObjCrossScene), MaxObjects);
    /// <summary>The kinds of scene the object has joined in its life (<c>SeamShell.InGui</c> | <c>InWorld</c>); its
    /// part shells are reused at death only when this is world alone.</summary>
    public static readonly Col<byte> ObjSceneKinds = Bind<byte>(nameof(ObjSceneKinds), MaxObjects);
    /// <summary>The game call chain that first put the object in a world scene (null: never, or a tile).</summary>
    public static readonly string?[] ObjWorldJoinBy = new string?[MaxObjects];
    /// <summary>The object's part range in <see cref="Parts"/>: first part index and count (pre-order, [0] the root).</summary>
    public static readonly Col<int> ObjPartFirst = Bind<int>(nameof(ObjPartFirst), MaxObjects), ObjPartCount = Bind<int>(nameof(ObjPartCount), MaxObjects);
    /// <summary>Attachment: the object this one rides on and the part (index into <see cref="Parts"/>) it hangs from.</summary>
    public static readonly Col<DbId> ObjAttachTo = Bind<DbId>(nameof(ObjAttachTo), MaxObjects);
    public static readonly Col<int> ObjAttachPart = Bind<int>(nameof(ObjAttachPart), MaxObjects);
    /// <summary>The NODE NAME of the part <see cref="ObjAttachPart"/> names, so a ride survives its parent's
    /// part range being rebuilt. The index is absolute into one shared table: once the parent's range is
    /// freed and allocated again, that index is either another object's part -- the ride then stops, and the
    /// rider keeps the world matrix it last had -- or the WRONG node of the same creature.</summary>
    public static readonly string?[] ObjAttachNode = new string?[MaxObjects];

    /// <summary>Every rider of an object, as slot links (index + 1, 0 = none): a seam attach
    /// (<see cref="ObjAttachTo"/>) or an attach BEHAVIOUR the game built itself. The shell's own attach list
    /// (+0x4a8) is NOT that set -- <c>Gob::AddAttachment</c> @0x5424a0 keeps 17 and overwrites past that. A
    /// reader keeps a rider only while <see cref="RiderParent"/> is the parent's live handle.</summary>
    private static readonly Col<int> _kidHead = Bind<int>(nameof(_kidHead), MaxObjects), _kidTail = Bind<int>(nameof(_kidTail), MaxObjects),
                                  _kidNext = Bind<int>(nameof(_kidNext), MaxObjects), _kidPrev = Bind<int>(nameof(_kidPrev), MaxObjects),
                                  _kidOf = Bind<int>(nameof(_kidOf), MaxObjects);
    private static readonly Col<DbId> _kidParent = Bind<DbId>(nameof(_kidParent), MaxObjects);

    /// <summary>The one writer of <see cref="ObjAttachTo"/>; files the rider link with it and re-roots the rider
    /// and everything riding it (<see cref="ObjRunRoot"/>).</summary>
    public static void SetAttachTo(int child, DbId parent)
    {
        ObjAttachTo[child] = parent;
        LinkRider(child, parent);
        DbId root = !Objects.Valid(parent) ? Objects.IdAt(child)
                  : Objects.Valid(ObjRunRoot[parent.Index]) ? ObjRunRoot[parent.Index] : parent;
        Reroot(child, root, 0);
    }

    /// <summary>How deep <see cref="Reroot"/> follows riders: an attach cycle stops here rather than recursing for ever.
    /// DbAnim's attach snap already names such a cycle, so the cut needs no line of its own.</summary>
    private const int MaxRerootDepth = 64;

    private static void Reroot(int o, DbId root, int depth)
    {
        ObjRunRoot[o] = root;
        if (depth >= MaxRerootDepth) return;
        uint self = Objects.IdAt(o).Value;
        for (int k = FirstRider(o); k != 0; k = NextRider(k - 1))
            if (ObjAttachTo[k - 1].Value == self) Reroot(k - 1, root, depth + 1);
    }

    /// <summary>Re-file <paramref name="child"/> under <paramref name="parent"/>'s rider list (appended, so
    /// attach order is kept); null unlinks.</summary>
    public static void LinkRider(int child, DbId parent)
    {
        _kidParent[child] = parent;
        int was = _kidOf[child] - 1, now = parent.IsNull ? -1 : parent.Index;
        if (was == now) return;
        if (was >= 0)
        {
            int p = _kidPrev[child], n = _kidNext[child];
            if (p != 0) _kidNext[p - 1] = n; else _kidHead[was] = n;
            if (n != 0) _kidPrev[n - 1] = p; else _kidTail[was] = p;
        }
        _kidPrev[child] = _kidNext[child] = 0;
        _kidOf[child] = now + 1;
        if (now < 0) return;
        _kidPrev[child] = _kidTail[now];
        if (_kidTail[now] != 0) _kidNext[_kidTail[now] - 1] = child + 1; else _kidHead[now] = child + 1;
        _kidTail[now] = child + 1;
    }

    /// <summary>The parent a rider is filed under (null = none).</summary>
    public static DbId RiderParent(int child) => _kidParent[child];

    /// <summary>The first rider link of <paramref name="parent"/> (slot + 1, 0 = none); walk with
    /// <see cref="NextRider"/> and keep a slot only while <see cref="RiderParent"/> names the parent.</summary>
    public static int FirstRider(int parent) => _kidHead[parent];

    /// <inheritdoc cref="FirstRider"/>
    public static int NextRider(int child) => _kidNext[child];

    /// <summary>Attach <paramref name="child"/> to parent part <paramref name="part"/>, remembering the
    /// node's name with it. The one writer of <see cref="ObjAttachPart"/> that is not a detach.</summary>
    public static void SetAttachPart(int child, int part)
    {
        ObjAttachPart[child] = part;
        ObjAttachNode[child] = NodeNameOf(part);
    }

    /// <summary>The name of the node <paramref name="part"/> instances, or null.</summary>
    public static string? NodeNameOf(int part)
    {
        if ((uint)part >= MaxParts || !Parts.LiveAt(part)) return null;
        CX.Alloy.Mdl.ModelDef? m = PartModel[part];
        int node = PartNode[part];
        return m != null && (uint)node < (uint)m.Nodes.Length ? m.Nodes[node].Name : null;
    }
    /// <summary>Which <c>CAurBehaviorAttach*</c> subclass the game's attach asked for -- the <c>mode</c>
    /// argument of <c>Gob::AttachToObject</c> @0x43e0e0 / <c>Gob::AttachToPart</c> @0x43e2a0, whose switch is
    /// 0 plain, 1 translate, 2 rotate, 3 no-orientation, 4 GUI-scale. CX constructs no behaviour object, so
    /// the variant lives here; <c>StringGob::SetPositionOffset</c> is the first reader.</summary>
    public static readonly Col<byte> ObjAttachMode = Bind<byte>(nameof(ObjAttachMode), MaxObjects);
    /// <summary><see cref="ObjAttachMode"/>'s translate variant, the one a GUI label is attached with.</summary>
    public const byte AttachTranslate = 1;
    /// <summary><see cref="ObjAttachMode"/>'s no-orientation variant: the position rides the part, the
    /// orientation stays the object's own. Every effect model on a creature is attached with it.</summary>
    public const byte AttachNoOrientation = 3;
    /// <summary><see cref="ObjAttachMode"/>'s GUI-scale variant: rides the part with X and Y divided by the live GUI scale.</summary>
    public const byte AttachGuiScale = 4;
    /// <summary><see cref="ObjAttachMode"/> for an attach the engine installed no behaviour for (its switch's
    /// default arm).</summary>
    public const byte AttachNone = 255;
    public static readonly Col<Vector3> ObjPos = Bind<Vector3>(nameof(ObjPos), MaxObjects);
    public static readonly Col<Quaternion> ObjRot = Bind<Quaternion>(nameof(ObjRot), MaxObjects);
    public static readonly Col<float> ObjScale = Bind<float>(nameof(ObjScale), MaxObjects);
    /// <summary>Composed object-to-world, written by the transform step from the columns above.</summary>
    public static readonly Col<Matrix4x4> ObjWorld = Bind<Matrix4x4>(nameof(ObjWorld), MaxObjects);
    /// <summary>Gob colour folds: diffuse multiplier (rgb) + alpha (w), emissive add.</summary>
    public static readonly Col<Vector4> ObjTint = Bind<Vector4>(nameof(ObjTint), MaxObjects);
    public static readonly Col<Vector3> ObjEmissive = Bind<Vector3>(nameof(ObjEmissive), MaxObjects);
    /// <summary>How far a creature is into the silhouette of one heard but not seen, on its own record only; <see cref="Unseen.Amount"/> answers for its pieces and riders.</summary>
    internal static readonly Col<Unseen.Dim> ObjUnseen = Bind<Unseen.Dim>(nameof(ObjUnseen), MaxObjects);
    public static readonly Col<bool> ObjVisible = Bind<bool>(nameof(ObjVisible), MaxObjects);
    /// <summary>The native block the game layer holds for this object (its <c>CAurObject*</c>), 0 until the seam mints one.</summary>
    public static readonly Col<nint> ObjFacade = Bind<nint>(nameof(ObjFacade), MaxObjects);

    // ---- parts (instance nodes) ----
    public static readonly Col<DbId> PartObj = Bind<DbId>(nameof(PartObj), MaxParts);
    public static readonly ModelDef?[] PartModel = new ModelDef?[MaxParts];
    /// <summary>The node this part instances, as an index into <see cref="PartModel"/>'s nodes.</summary>
    public static readonly Col<int> PartNode = Bind<int>(nameof(PartNode), MaxParts);
    /// <summary>Parent part index (absolute, into <see cref="Parts"/>), -1 for an object root.</summary>
    public static readonly Col<int> PartParent = Bind<int>(nameof(PartParent), MaxParts);
    /// <summary>The <see cref="Lights"/> record a tile light part reads. Keyed by part, so the link outlives the
    /// part being filed again; it holds only while that record's <see cref="LitPart"/> names the part back.</summary>
    public static readonly Col<int> PartLit = Bind<int>(nameof(PartLit), MaxParts);
    /// <summary>Animated local pose (parent-relative); the rest pose until an animation writes it.</summary>
    public static readonly Col<Vector3> PartPos = Bind<Vector3>(nameof(PartPos), MaxParts);
    public static readonly Col<Quaternion> PartRot = Bind<Quaternion>(nameof(PartRot), MaxParts);
    public static readonly Col<float> PartScale = Bind<float>(nameof(PartScale), MaxParts);
    /// <summary>Part-to-world, written by the transform step.</summary>
    public static readonly Col<Matrix4x4> PartWorld = Bind<Matrix4x4>(nameof(PartWorld), MaxParts);
    /// <summary>The subtree draw gate (<c>SetSubtreeEnabled</c>) and the <c>CombineParts</c> merged-away marker.</summary>
    public static readonly Col<bool> PartEnabled = Bind<bool>(nameof(PartEnabled), MaxParts), PartMerged = Bind<bool>(nameof(PartMerged), MaxParts);
    /// <summary>Animated per-part alpha and self-illumination (controllers), 1 / 0 at rest.</summary>
    public static readonly Col<float> PartAlpha = Bind<float>(nameof(PartAlpha), MaxParts);
    public static readonly Col<Vector3> PartSelfIllum = Bind<Vector3>(nameof(PartSelfIllum), MaxParts);
    /// <summary>The mesh-arena range this part draws, -1 for a part with no geometry.</summary>
    public static readonly Col<int> PartMesh = Bind<int>(nameof(PartMesh), MaxParts);
    /// <summary>A reference part's instanced object -- the engine's <c>PartReference+0x68</c>, which
    /// <c>CreateReferenceObjects</c> @0x4421e0 fills and <c>Gob::ReattachReference</c> @0x43fc50 re-points.
    /// Null for every other part kind. It is the p2p edge: <c>SetEmitterTarget</c> @0x4aa7d0 takes the first
    /// reference CHILD of an emitter part and makes its object that emitter's target.</summary>
    public static readonly Col<DbId> PartRefObj = Bind<DbId>(nameof(PartRefObj), MaxParts);
    /// <summary>An Explosion emitter's burst REQUEST, the byte <c>Detonate</c> @0x4aa770 sets on the emitter it
    /// was registered for: set by a "Detonate" event at its object, cleared by its next explosion step.</summary>
    public static readonly Col<byte> PartDetonate = Bind<byte>(nameof(PartDetonate), MaxParts);

    // ---- scenes ----
    /// <summary>A scene with a tile grid is a world scene; one without is a GUI panel's (the engine's <c>Scene+0x188</c> test).</summary>
    public static readonly Col<bool> SceneIsWorld = Bind<bool>(nameof(SceneIsWorld), MaxScenes);
    public static readonly Col<nint> SceneFacade = Bind<nint>(nameof(SceneFacade), MaxScenes);
    /// <summary>The scene's name as <c>NewCAurScene</c> was given it
    /// (<c>sceneGUI_&lt;panel&gt;</c>, <c>sceneArea</c>, ...). The GUI depth convention and the engine's two
    /// lit-GUI-scene tests are name rules, so the name has to survive the seam; seam-obj writes it.</summary>
    public static readonly string[] SceneName = new string[MaxScenes];

    /// <summary>Scene <paramref name="scene"/>'s name as the single-byte bytes the depth-range table compares,
    /// into <paramref name="dst"/>; returns the length written (never past <paramref name="dst"/>'s last byte,
    /// so the caller can always terminate). Allocation-free.</summary>
    public static int SceneNameBytes(DbId scene, Span<byte> dst)
    {
        string? n = (uint)scene.Index < MaxScenes ? SceneName[scene.Index] : null;
        if (n == null) return 0;
        int k = 0;
        for (; k < n.Length && k < dst.Length - 1; k++) dst[k] = (byte)n[k];
        return k;
    }

    // ---- cameras ----
    public static readonly Col<DbId> CamScene = Bind<DbId>(nameof(CamScene), MaxCameras);
    public static readonly Col<nint> CamFacade = Bind<nint>(nameof(CamFacade), MaxCameras);
    /// <summary>The camera's name after <see cref="DbScene.UniqueName"/>, the one its shell's Gob half carries.</summary>
    public static readonly string?[] CamName = new string?[MaxCameras];


    // ---- CX-120 seam-obj: the columns the CAurObject slots drive. Append-only; names prefixed ObjSeam* so
    // they cannot collide with another stream's block. ----

    /// <summary>The object's boolean state the engine kept as bits on the Gob. One word so a slot's setter is
    /// one OR and the renderer's read is one load.</summary>
    public static readonly Col<uint> ObjSeamFlags = Bind<uint>(nameof(ObjSeamFlags), MaxObjects);
    /// <summary><c>Gob::SetWind(bool, float)</c>'s strength; the flag says whether wind applies at all.</summary>
    public static readonly Col<float> ObjSeamWind = Bind<float>(nameof(ObjSeamWind), MaxObjects);
    /// <summary><c>Gob::SetLightPriority(int)</c>.</summary>
    public static readonly Col<int> ObjSeamLightPri = Bind<int>(nameof(ObjSeamLightPri), MaxObjects);
    /// <summary><c>Gob::ScaleObject</c>'s <c>AUR_OBJECTSCALE_TYPE</c>.</summary>
    public static readonly Col<byte> ObjSeamScaleMode = Bind<byte>(nameof(ObjSeamScaleMode), MaxObjects);
    /// <summary>The LOD block <c>NewCAurObject</c> fills: the level in use and the two switch distances
    /// (99999 when the object has no <c>.lod</c> resource), with the models the other two levels use.</summary>
    public static readonly Col<int> ObjSeamLod = Bind<int>(nameof(ObjSeamLod), MaxObjects);
    public static readonly Col<float> ObjSeamLodDist1 = Bind<float>(nameof(ObjSeamLodDist1), MaxObjects), ObjSeamLodDist2 = Bind<float>(nameof(ObjSeamLodDist2), MaxObjects);
    public static readonly ModelDef?[] ObjSeamLodModel1 = new ModelDef?[MaxObjects], ObjSeamLodModel2 = new ModelDef?[MaxObjects];
    /// <summary>Last frame's position, for <c>Gob::GetPreviousPosition</c> and the motion vectors;
    /// <see cref="NoPrevPos"/> until the animate step has stamped one.</summary>
    public static readonly Col<Vector3> ObjSeamPrevPos = Bind<Vector3>(nameof(ObjSeamPrevPos), MaxObjects);
    /// <summary>Where a creature stood at its last animate step, for the ground mist it parts; <see cref="NoPrevPos"/> before one.</summary>
    public static readonly Col<Vector3> ObjMistPrev = Bind<Vector3>(nameof(ObjMistPrev), MaxObjects);
    /// <summary>The "never stepped" value <c>Gob::Gob</c> seeds <c>Gob+0xc4</c> with and
    /// <c>Gob::Animate</c>'s gust test compares against.</summary>
    public const float NoPrevPos = -1e7f;
    /// <summary>Head of the object's intrusive list of Part shells (the <c>CAurPart*</c> values handed to the
    /// game), freed when the object retires.</summary>
    public static readonly Col<nint> ObjSeamPartShells = Bind<nint>(nameof(ObjSeamPartShells), MaxObjects);
    /// <summary>The engine's model name is the MODEL's, not the object's (<c>Gob::GetModelName</c> is
    /// <c>model + 0x10</c>), so a text or empty object has none; this is the resref the object was asked for,
    /// which is what every caller actually wants.</summary>
    public static readonly string?[] ObjSeamModelName = new string?[MaxObjects];

    // ---- CX-119 (text): the text position offset ----

    /// <summary>A text object's position offset, in the attached frame. <c>StringGob::SetPositionOffset</c>
    /// @0x492420 writes it onto the installed behaviour, and only a <c>CAurBehaviorAttachTranslate</c> (type
    /// <c>0x3ea</c>), whose <c>Control</c> @0x4a2960 applies it after the base attach has snapped the object
    /// onto its parent part. Hence a column of its own: <see cref="ObjPos"/> is overwritten every compose.</summary>
    public static readonly Col<Vector3> TextPosOffset = Bind<Vector3>(nameof(TextPosOffset), MaxObjects);

    /// <summary>The behaviour <see cref="TextPosOffset"/> was set for, 0 for none. In the engine the offset
    /// lives ON the behaviour, so replacing the behaviour drops it; keeping the pointer reproduces that
    /// lifetime without a vtable call per compose.</summary>
    public static readonly Col<nint> TextOffsetBehavior = Bind<nint>(nameof(TextOffsetBehavior), MaxObjects);

    /// <summary>Mark object <paramref name="o"/> dirty; the seam's setters call this and nothing else.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static void Touch(DbId o, Dirty d) { if (Objects.Valid(o)) Objects.Mark(o.Index, d); }

    // ---- CX-120 seam-scene: scene and camera columns (append-only; owner: DbScene / DbCamera) ----

    /// <summary>Planes a camera's view volume carries: <c>Camera::RenderScene</c> fills six (near, far and the
    /// four side planes) into the list at <c>Camera+0x4e8</c>, and <c>GetViewVolume(i)</c> indexes it.</summary>
    public const int ViewPlanes = 6;

    /// <summary>Scene ambient (<c>CAurScene::SetAmbient</c>, engine <c>Scene+0x168</c>), mirrored into the
    /// facade shell at that offset because the game reads it there without a getter.</summary>
    public static readonly Col<Vector3> SceneAmbient = Bind<Vector3>(nameof(SceneAmbient), MaxScenes);
    /// <summary>Fog as the four fog slots hold it: range, colour, and whether it is on.</summary>
    public static readonly Col<float> SceneFogNear = Bind<float>(nameof(SceneFogNear), MaxScenes), SceneFogFar = Bind<float>(nameof(SceneFogFar), MaxScenes);
    public static readonly Col<Vector3> SceneFogColor = Bind<Vector3>(nameof(SceneFogColor), MaxScenes);
    public static readonly Col<bool> SceneFogOn = Bind<bool>(nameof(SceneFogOn), MaxScenes);
    /// <summary>The point the engine's static-lighting and tile-fade steps measure from
    /// (<c>Scene::SetSceneFocus</c>): the player's gob position, written once per frame by the game.</summary>
    public static readonly Col<Vector3> SceneFocus = Bind<Vector3>(nameof(SceneFocus), MaxScenes);
    /// <summary><c>Scene::SetGeomFadeProperties</c>'s integer. GLOBAL, not per scene:
    /// <c>Scene::SetGeomFadeProperties</c> @0x55e1d0 writes the <c>geomFadeEnabled</c> global and
    /// <c>Scene::IsGeomFadeEnabled</c> @0x5778b0 is a STATIC that reads it back -- neither takes a
    /// <c>this</c> that matters. One int for the session, therefore.</summary>
    public static int GeomFade;
    /// <summary><c>Scene::EnableAnimations</c>/<c>DisableAnimations</c>: the <c>Animate</c> slot's gate.</summary>
    public static readonly Col<bool> SceneAnimOn = Bind<bool>(nameof(SceneAnimOn), MaxScenes);
    /// <summary><c>Scene::IsAnimating</c>'s answer. The engine caches it in a byte at <c>Scene+0xb9</c> and
    /// the getter is one load; so is this. Written by the animation step, which is the only thing that knows.</summary>
    public static readonly Col<bool> SceneAnimating = Bind<bool>(nameof(SceneAnimating), MaxScenes);
    /// <summary>The fade object (<c>Scene::SetSkyFade</c>, engine <c>Scene+0x38</c>) -- separate from the four
    /// skybox objects, which live in <see cref="SceneSky0"/>..<see cref="SceneSky3"/>.</summary>
    public static readonly Col<DbId> SceneSkyFade = Bind<DbId>(nameof(SceneSkyFade), MaxScenes);
    /// <summary><c>Scene::ClearSkyBox</c>'s off byte (engine <c>Scene+0x4c</c>). Note it is OFF, not on:
    /// <c>SetSkyBox</c> clears it and <c>ClearSkyBox</c> sets it, and neither forgets the objects.</summary>
    public static readonly Col<bool> SceneSkyOff = Bind<bool>(nameof(SceneSkyOff), MaxScenes);
    /// <summary>Skybox objects a scene holds.</summary>
    public const int SkyBoxSlots = 4;
    /// <summary><c>LightManager::m_pOnlyGob</c>, which <c>Scene::SetBlindLights</c> writes: the one object whose lights
    /// alone light every scene while a blackout is up. One for the session, as the engine's is, and only that call
    /// changes it -- the object leaving a scene's member list (attached to the creature) does not.</summary>
    private sealed class BlindState { public DbId Only; }

    private static BlindState _blind = new();

    /// <inheritdoc cref="BlindState"/>
    public static DbId BlindLights { get => _blind.Only; set => _blind.Only = value; }
    /// <summary><c>Scene::SetShadowGob</c>/<c>GetShadowGob</c>: the one object the engine's single-caster
    /// shadow path casts from.</summary>
    public static readonly Col<DbId> SceneShadowGob = Bind<DbId>(nameof(SceneShadowGob), MaxScenes);
    /// <summary><c>Scene::SetHighlightGobTexture</c>: the scrolling texture the highlight pass modulates by.</summary>
    public static readonly string[] SceneHighlightTex = new string[MaxScenes];
    /// <summary><c>Scene::SetRenderAABB</c>: the engine's AABB-tree debug draw.</summary>
    public static readonly Col<bool> SceneRenderAabb = Bind<bool>(nameof(SceneRenderAabb), MaxScenes);
    /// <summary>The scene's member list, in DRAW ORDER: <c>AddObject</c>/<c>ChildAdd</c> append, the four
    /// <c>RenderGob*</c> slots move, and the facade shell's <c>+0x130</c>/<c>+0x138</c> mirror it so
    /// <c>GetAurSceneObjectCount</c>'s direct read answers. Null until the scene has a member.</summary>
    public static readonly DbList?[] SceneObjects = new DbList?[MaxScenes];
    /// <summary>The scene's highlighted objects and their colours (<c>AddHighlightGob</c>), parallel lists.</summary>
    public static readonly DbList?[] SceneHighlights = new DbList?[MaxScenes];
    /// <summary>The scene's debug line set (<c>AddLinesToRender</c>): points, packed RGBA colours and the
    /// per-strip point counts, exactly the three lists the slot is handed.</summary>
    public static readonly DbLines?[] SceneLines = new DbLines?[MaxScenes];
    // ---- cameras ----
    public static readonly Col<Vector3> CamPos = Bind<Vector3>(nameof(CamPos), MaxCameras), CamPrevPos = Bind<Vector3>(nameof(CamPrevPos), MaxCameras);
    public static readonly Col<Quaternion> CamRot = Bind<Quaternion>(nameof(CamRot), MaxCameras);
    /// <summary>The camera's own viewport rect (<c>Camera+0x4d4..+0x4e0</c>). Both extents zero means "the
    /// whole GL viewport", which is how the WORLD camera is recognised -- <c>Camera::SetViewPort</c> clamps a
    /// non-positive extent to 1, so a camera that ever set one cannot read as the world camera.</summary>
    public static readonly Col<float> CamViewX = Bind<float>(nameof(CamViewX), MaxCameras), CamViewY = Bind<float>(nameof(CamViewY), MaxCameras),
                                   CamViewW = Bind<float>(nameof(CamViewW), MaxCameras), CamViewH = Bind<float>(nameof(CamViewH), MaxCameras);
    /// <summary>Near/far clip (<c>Camera+0x4cc/+0x4d0</c>) and the vertical view angle in DEGREES
    /// (<c>Camera+0x4c4</c>); an angle of 0 or less is the ORTHO branch, which is every GUI camera.</summary>
    public static readonly Col<float> CamNear = Bind<float>(nameof(CamNear), MaxCameras), CamFar = Bind<float>(nameof(CamFar), MaxCameras),
                                   CamViewAngle = Bind<float>(nameof(CamViewAngle), MaxCameras);
    /// <summary>Effective far clip the last published world view rendered with after
    /// <c>RenderSnapshot.ReachFog</c> pushed past <see cref="CamFar"/>; 0 when no world view has
    /// extended this camera. Kept separate from <see cref="CamFar"/> so <c>Camera::GetClipDist</c>
    /// still hands the engine back the clip it set while <c>DbCamera.PickSegment</c> reaches every
    /// object rendered on screen.</summary>
    public static readonly Col<float> CamRenderFar = Bind<float>(nameof(CamRenderFar), MaxCameras);
    /// <summary>The object the camera rides (<c>SetFollow</c>/<c>AttachToObject</c>/<c>AttachToPart</c>) and
    /// the part index it hangs from, -1 for the object's root.</summary>
    public static readonly Col<DbId> CamFollow = Bind<DbId>(nameof(CamFollow), MaxCameras), CamAttachTo = Bind<DbId>(nameof(CamAttachTo), MaxCameras);
    public static readonly Col<int> CamAttachPart = Bind<int>(nameof(CamAttachPart), MaxCameras);
    /// <summary>The game's own <c>CAurBehavior*</c> for this camera (<c>SetBehavior</c>). An engine-layout
    /// object the game constructs and subclasses, so CX holds the pointer and calls its vtable -- never a
    /// record of ours (ADR 0028 section 2).</summary>
    public static readonly Col<nint> CamBehavior = Bind<nint>(nameof(CamBehavior), MaxCameras);
    /// <summary>The camera's world-space view volume, <see cref="ViewPlanes"/> per camera (camera-major), and
    /// whether this frame's view filled it (<c>Camera+0x4e4</c>).</summary>
    public static readonly Col<Plane> CamVolume = Bind<Plane>(nameof(CamVolume), MaxCameras * ViewPlanes);
    public static readonly Col<bool> CamVolumeSet = Bind<bool>(nameof(CamVolumeSet), MaxCameras);
    /// <summary>The two geometry-fade planes <c>Camera::SetFadePlanes</c> hands the renderer.</summary>
    public static readonly Col<Plane> CamFadeA = Bind<Plane>(nameof(CamFadeA), MaxCameras), CamFadeB = Bind<Plane>(nameof(CamFadeB), MaxCameras);
    /// <summary>The <c>CAurObject</c> sub-object a <c>Camera</c> IS: the game reaches it as
    /// <c>(CAurObject*)(camera + 8)</c> by a literal offset (<c>GuiAttachViewport</c>), and every
    /// <c>CAurObject</c> slot reached through it works on THIS record. Minted with the camera.</summary>
    public static readonly Col<DbId> CamObj = Bind<DbId>(nameof(CamObj), MaxCameras);

    /// <summary>Mark scene <paramref name="s"/> dirty.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static void TouchScene(DbId s, Dirty d) { if (Scenes.Valid(s)) Scenes.Mark(s.Index, d); }

    /// <summary>Mark camera <paramref name="c"/> dirty.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static void TouchCam(DbId c, Dirty d) { if (Cameras.Valid(c)) Cameras.Mark(c.Index, d); }

    // ---- CX-114 part columns (append-only; owner: the part-tree builder) ----

    /// <summary>What the part instances, from its node's kind. The draw path's first discriminator: a mesh
    /// kind has an arena range, a light is the light registry's, an emitter the particle pass's, and a
    /// <see cref="PartKind.Dummy"/> exists only to carry a transform and a name.</summary>
    public static readonly Col<PartKind> PartKindOf = Bind<PartKind>(nameof(PartKindOf), MaxParts);
    /// <summary>The geometry this part draws -- the node's own <see cref="MeshDef"/>, or the NEW one
    /// <c>CombineParts</c> produced when the engine merged several tile meshes into this one. Null for a part
    /// with no geometry. <see cref="PartMesh"/> is this mesh's <see cref="MeshArena"/> range.</summary>
    public static readonly MeshDef?[] PartMeshDef = new MeshDef?[MaxParts];
    /// <summary>The part's material terms, as <c>PartInitMaterial</c> and the <c>.mtr</c> leave them.</summary>
    public static readonly Col<PartMaterial> PartMtl = Bind<PartMaterial>(nameof(PartMtl), MaxParts);
    /// <summary>The resolved <c>.mtr</c> for this part, shared by every part whose mesh names the same
    /// material; null when the mesh names none or it could not be read. Its texture names win over the
    /// mesh's.</summary>
    public static readonly MtrDef?[] PartMtr = new MtrDef?[MaxParts];
    /// <summary>True when <see cref="PartMtr"/> carries a runtime override from <c>Gob::ReplaceTexture</c> or
    /// <c>Gob::RestoreTexture</c> rather than the mesh's own <see cref="MtrDef.Of"/> -- distinguishing an
    /// explicit null material (dropped separate-name <c>materialname</c>) from an un-overridden part.</summary>
    public static readonly Col<bool> PartMtrOverride = Bind<bool>(nameof(PartMtrOverride), MaxParts);
    /// <summary>Four texture ids per part (stride 4, slot 0 the diffuse one), for the texture registry
    /// to fill; 0 is "not resolved yet". The NAMES are not copied per part -- they live in the shared
    /// <see cref="PartMtr"/> or <see cref="PartMeshDef"/>, and <see cref="PartTexName"/> reads them.</summary>
    public static readonly Col<int> PartTexId = Bind<int>(nameof(PartTexId), MaxParts * 4);
    /// <summary>The part's bounds in its PARENT space (<see cref="PartPos"/>/<see cref="PartRot"/> already
    /// applied), from <c>ComputePartBBox</c> over the part's geometry. Do not transform these by
    /// <see cref="PartWorld"/> (which also applies <see cref="PartPos"/>/<see cref="PartRot"/> and would
    /// double-transform uncollapsed subtrees); for part-local bounds to transform by <see cref="PartWorld"/>,
    /// use <see cref="DrawRecipe.Centre"/> and <see cref="DrawRecipe.Radius"/>.</summary>
    public static readonly Col<Vector3> PartBMin = Bind<Vector3>(nameof(PartBMin), MaxParts), PartBMax = Bind<Vector3>(nameof(PartBMax), MaxParts);
    public static readonly Col<Vector3> PartCenter = Bind<Vector3>(nameof(PartCenter), MaxParts);
    public static readonly Col<float> PartRadius = Bind<float>(nameof(PartRadius), MaxParts);

    /// <summary>Texture slot <paramref name="slot"/> of part <paramref name="part"/> as the draw resolves it:
    /// the part's OVERRIDE when it has one, else its recipe's own. The ONE selection the stage, the sampler
    /// path and the <c>.txi</c> path share -- an environment map is not one of these slots, it is
    /// <see cref="ObjEnvMap"/>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static TexId PartTex(int part, int recipe, int slot)
    {
        if ((uint)slot < 4)
        {
            int ov = PartTexId[part * 4 + slot];
            if (ov != 0) return new TexId((uint)ov);
        }
        return recipe >= 0 && slot < DrawRecipe.TexSlots ? DrawRecipe.Tex(recipe, slot) : default;
    }

    /// <inheritdoc cref="PartTex(int,int,int)"/>
    internal static TexId PartTex(int part, int slot) => PartTex(part, PartRecipe[part], slot);

    /// <summary>Did the game name an environment map for the object this part belongs to
    /// (<c>Gob::SetEnvironmentMap</c> @0x43f530, which kept ONE texture per gob at <c>gob+0x480</c>)? The
    /// instance half of the draw's env-map bit; the other half is the diffuse's own <c>.txi</c>.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static bool PartEnvMapped(int part)
    {
        int o = PartObj[part].Index;
        return (uint)o < MaxObjects && ObjEnvMap[o] != null;
    }

    /// <summary>Texture slot <paramref name="slot"/> of part <paramref name="part"/>: the <c>.mtr</c>'s name
    /// when it states one, else the mesh's own. Empty for none.</summary>
    public static string PartTexName(int part, int slot)
    {
        if ((uint)slot >= 4) return "";
        MtrDef? m = PartMtr[part];
        if (m != null && m.Textures[slot].Length > 0
            && !m.Textures[slot].Equals("null", StringComparison.OrdinalIgnoreCase))
            return m.Textures[slot];
        MeshDef? mesh = PartMeshDef[part];
        return mesh != null ? mesh.Textures[slot] : "";
    }

    // ---- CX-118 (hit testing): the columns a cast reads. Append-only, owned by the CX-118 stream. ----

    /// <summary>The object's world AABB, the union of its enabled parts' world boxes. Written by
    /// <see cref="HitBounds.Refresh"/> on the object's <see cref="Dirty.Xform"/> / <see cref="Dirty.Tree"/>
    /// mark; read by <see cref="AreaGrid"/> and the cast's broad phase. A degenerate box (min &gt; max) means
    /// "no geometry": never filed, never hit.</summary>
    public static readonly Col<Vector3> HitObjBMin = Bind<Vector3>(nameof(HitObjBMin), MaxObjects), HitObjBMax = Bind<Vector3>(nameof(HitObjBMax), MaxObjects);
    /// <summary>The object's world bounding sphere -- vanilla's own first reject (<c>Gob::HitCheck</c>'s
    /// <c>SphereIntersect</c> against <c>Gob+0x17c</c> / <c>+0x178</c> scaled by <c>GetAdjustedScale</c>).</summary>
    public static readonly Col<Vector3> HitObjSphereC = Bind<Vector3>(nameof(HitObjSphereC), MaxObjects);
    /// <inheritdoc cref="HitObjSphereC"/>
    public static readonly Col<float> HitObjSphereR = Bind<float>(nameof(HitObjSphereR), MaxObjects);
    /// <summary>The object's own alpha (<c>Gob+0x108</c>): <c>Scene::HitCheckGob</c> skips an object at or
    /// below zero, so a fully transparent object is not pickable.</summary>
    public static readonly Col<float> HitObjAlpha = Bind<float>(nameof(HitObjAlpha), MaxObjects);
    /// <summary>The door fade's output (<c>Gob+0x10c</c>) -- the DB column that replaces the engine field
    /// <c>DoorFade</c> writes when Alloy is off. A door at or below <c>mindooralpha</c> is not hit-tested.</summary>
    public static readonly Col<float> HitObjFadeAlpha = Bind<float>(nameof(HitObjFadeAlpha), MaxObjects);
    /// <summary>The model's classification byte (<c>Model+0x8e</c>), copied per object so the cast's gates
    /// cost no model deref: 1 effect, 2 tile, 4 character, 8 door, 0 anything else.</summary>
    public static readonly Col<byte> HitObjClass = Bind<byte>(nameof(HitObjClass), MaxObjects);
    /// <summary>The object belongs to the area's static set (a tile's parts, a static placeable), which a cast
    /// tests only when it asks for statics -- the engine's <c>hitcheck_static_trimesh_parts</c> gate.</summary>
    public static readonly Col<bool> HitObjStatic = Bind<bool>(nameof(HitObjStatic), MaxObjects);
    /// <summary>Part-space bounds of the part's own geometry, from its <c>MeshDef</c> (degenerate for a part
    /// with none): the cast's per-part reject, and the whole test in box-only mode.</summary>
    public static readonly Col<Vector3> HitPartBMin = Bind<Vector3>(nameof(HitPartBMin), MaxParts), HitPartBMax = Bind<Vector3>(nameof(HitPartBMax), MaxParts);
    /// <summary>The trigger payload <c>PartTrigger::HitCheckGeom</c> copies into <c>CHitInfo+0x70</c>
    /// (from <c>PartTrigger+0xd0</c>) -- an area transition's identity, for the parts that are triggers.</summary>
    public static readonly Col<long> HitPartTrigger = Bind<long>(nameof(HitPartTrigger), MaxParts);


    // ---- CX-116 tiles: one record per tile PLACEMENT, written by TileBuild ----

    /// <summary>Tile placements held at once. The engine's largest grid is 32x32 and <c>alloy.border</c>
    /// tops out at 40 tiles of ring on each side, so the worst case is <c>(32 + 80)^2 = 12544</c>; 16384
    /// covers it with the occupancy on the period line.</summary>
    public const int MaxTiles = 1 << 14;
    public static readonly DbTable Tiles = new(MaxTiles);

    public static readonly Col<DbId> TileScene = Bind<DbId>(nameof(TileScene), MaxTiles);
    /// <summary>The object record the tile's geometry hangs on (one object per placement).</summary>
    public static readonly Col<DbId> TileObj = Bind<DbId>(nameof(TileObj), MaxTiles);
    /// <summary>The tile model, shared by every placement of this tile kind.</summary>
    public static readonly ModelDef?[] TileModel = new ModelDef?[MaxTiles];
    /// <summary>Grid cell and height step as the area message states them (<c>CNWTile::SetPosition</c>
    /// @0x732560 stores x at +0x1c, y at +0x20, the height index at +0x18).</summary>
    public static readonly Col<int> TileGridX = Bind<int>(nameof(TileGridX), MaxTiles), TileGridY = Bind<int>(nameof(TileGridY), MaxTiles), TileHeight = Bind<int>(nameof(TileHeight), MaxTiles);
    /// <summary>Quarter turns about +Z (<c>CNWCTile::SetOrientation</c> @0x90c9b0: <c>orient * 90</c> degrees).</summary>
    public static readonly Col<int> TileOrient = Bind<int>(nameof(TileOrient), MaxTiles);
    /// <summary>World placement: <c>(gx*10+5, gy*10+5, heightTransition*height)</c>.</summary>
    public static readonly Col<Vector3> TilePos = Bind<Vector3>(nameof(TilePos), MaxTiles);
    /// <summary>World bounds of the placement, the model-space merged bounds placed by the transform --
    /// the engine's <c>TileData+0x58</c>/<c>+0x64</c> union over its trimesh parts' world boxes.</summary>
    public static readonly Col<Vector3> TileBmin = Bind<Vector3>(nameof(TileBmin), MaxTiles), TileBmax = Bind<Vector3>(nameof(TileBmax), MaxTiles);
    /// <summary>The texture the swap put in place of <c>replace_tex</c>, or null.</summary>
    public static readonly string?[] TileReplaceTex = new string?[MaxTiles];
    /// <summary>A ring tile (the engine's <c>border</c> argument to <c>SpawnTile</c> was non-zero).</summary>
    public static readonly Col<bool> TileIsBorder = Bind<bool>(nameof(TileIsBorder), MaxTiles);
    /// <summary>Fog of war: set while the area calls the tile unexplored (<c>AuroraSetTileFoggedByWar</c>).</summary>
    public static readonly Col<bool> TileFogged = Bind<bool>(nameof(TileFogged), MaxTiles);
    /// <summary>The tile is solid filler (<c>TileBuild.Blank</c>): its walkmesh is nothing but solid faces.</summary>
    public static readonly Col<bool> TileBlank = Bind<bool>(nameof(TileBlank), MaxTiles);
    /// <summary>The two per-tile ramps <c>TileFadeRamp</c> drives, and the camera-fade hysteresis accumulator.</summary>
    public static readonly Col<float> TileFade = Bind<float>(nameof(TileFade), MaxTiles), TileFadeAcc = Bind<float>(nameof(TileFadeAcc), MaxTiles), TileReveal = Bind<float>(nameof(TileReveal), MaxTiles);
    /// <summary>The tile's lights in <see cref="Lights"/>: <see cref="TileLightStride"/> slots per tile,
    /// each a raw index or -1. NOT a contiguous run -- <see cref="DbTable"/>'s free list is LIFO, so after the
    /// first area change two lights allocated together land out of order.</summary>
    public const int TileLightStride = 8;
    public static readonly Col<int> TileLightIds = Bind<int>(nameof(TileLightIds), MaxTiles * TileLightStride);
    public static readonly Col<int> TileLightCount = Bind<int>(nameof(TileLightCount), MaxTiles);
    /// <summary>World bounds of the tile's <c>tilefade 1</c> geometry together: the UNION, used to ask
    /// whether any of it is in view. NOT the occlusion test -- see <see cref="TileFadeBoxLo"/>.</summary>
    public static readonly Col<Vector3> TileFadeBmin = Bind<Vector3>(nameof(TileFadeBmin), MaxTiles), TileFadeBmax = Bind<Vector3>(nameof(TileFadeBmax), MaxTiles);
    /// <summary>World bounds of each <c>tilefade 1</c> PART of the tile, up to
    /// <see cref="TileFadeBoxStride"/>. <c>CheckFadePlane</c> @0x47bf30 tests the parts one at a time and
    /// fades the tile when ANY is not entirely beyond the plane -- not the union's question, whose empty
    /// corners straddle planes every real part is clear of (the stock inn: 3 roof tiles faded, not 1).</summary>
    public const int TileFadeBoxStride = 32;
    public static readonly Col<Vector3> TileFadeBoxLo = Bind<Vector3>(nameof(TileFadeBoxLo), MaxTiles * TileFadeBoxStride);
    /// <inheritdoc cref="TileFadeBoxLo"/>
    public static readonly Col<Vector3> TileFadeBoxHi = Bind<Vector3>(nameof(TileFadeBoxHi), MaxTiles * TileFadeBoxStride);
    /// <inheritdoc cref="TileFadeBoxLo"/>
    public static readonly Col<byte> TileFadeBoxN = Bind<byte>(nameof(TileFadeBoxN), MaxTiles);
    /// <summary>The two <c>fx_flame01</c> "sourcelight" objects the source-light rows asked for.</summary>
    public static readonly Col<DbId> TileFlame1 = Bind<DbId>(nameof(TileFlame1), MaxTiles), TileFlame2 = Bind<DbId>(nameof(TileFlame2), MaxTiles);

    // ---- CX-116 lights: the DB light set, opened for tile lights; gob lights join it the same way ----

    /// <summary>Light records held at once. Sized from the deleted <c>LightRegistry</c>'s capacity, which was itself sized
    /// from a 32x32 area at the 2,4 lights per tile a lamp-lit city tileset measures.</summary>
    public const int MaxLights = 1 << 14;
    public static readonly DbTable Lights = new(MaxLights);

    /// <summary>The object the light belongs to (a tile light's object is its placement's) and the part that
    /// instances its node, -1 while the part tree is a stub.</summary>
    public static readonly Col<DbId> LitObj = Bind<DbId>(nameof(LitObj), MaxLights);
    public static readonly Col<int> LitPart = Bind<int>(nameof(LitPart), MaxLights);
    /// <summary>The tile placement a tile light was registered with, null for a gob light.</summary>
    public static readonly Col<DbId> LitTile = Bind<DbId>(nameof(LitTile), MaxLights);
    /// <summary>World position, written with the record and again whenever its part's world matrix moves.</summary>
    public static readonly Col<Vector3> LitPos = Bind<Vector3>(nameof(LitPos), MaxLights);
    public static readonly Col<Vector3> LitColour = Bind<Vector3>(nameof(LitColour), MaxLights);
    /// <summary>The engine's two radii (<c>PartLight</c> <c>range</c> +0x70 and <c>rangeAlt</c> +0x78).</summary>
    public static readonly Col<float> LitRange = Bind<float>(nameof(LitRange), MaxLights), LitRangeAlt = Bind<float>(nameof(LitRangeAlt), MaxLights);
    public static readonly Col<float> LitMultiplier = Bind<float>(nameof(LitMultiplier), MaxLights);
    /// <summary><c>PartLight</c> <c>priority</c> (+0x8c): 4 for a tileset main light.</summary>
    public static readonly Col<int> LitPriority = Bind<int>(nameof(LitPriority), MaxLights);
    public static readonly Col<bool> LitShadow = Bind<bool>(nameof(LitShadow), MaxLights), LitAmbientOnly = Bind<bool>(nameof(LitAmbientOnly), MaxLights), LitDynamic = Bind<bool>(nameof(LitDynamic), MaxLights);
    /// <summary>A tileset MAIN light: the one the area's palette rows re-colour through
    /// <c>Scene::SetTileLights</c>. Slot 0 is main light 1, slot 1 main light 2.</summary>
    public static readonly Col<int> LitMainSlot = Bind<int>(nameof(LitMainSlot), MaxLights);
    /// <summary>The light node's own definition (flags, flares): a tile light that never became a part has no
    /// other way back to it.</summary>
    public static readonly LightDef?[] LitDef = new LightDef?[MaxLights];

    // ---- CX-117: PLT colours (owner: TexRegistry / PltColors) ----

    /// <summary>PLT layers a pixel may name, one palette each: the engine's layered-texture count.</summary>
    public const int PltLayers = 10;
    /// <summary>Per object, one master-palette ROW per PLT layer (<see cref="PltLayers"/> entries,
    /// layer-major). The value is the engine's own scheme integer -- a global row into the 256x1792 master
    /// palette, <c>paletteSlot*256 + colour</c>. Alloy resolves <c>colour = master[row[layer]][intensity]</c>
    /// in the shader, so a colour change is one entry here plus <see cref="Dirty.Material"/>.</summary>
    public static readonly Col<ushort> ObjPltRow = Bind<ushort>(nameof(ObjPltRow), MaxObjects * PltLayers);
    /// <summary>Per object, the environment map <c>Gob::SetEnvironmentMap</c> last named (null = none). The
    /// engine kept it on the gob (<c>gob+0x480</c>), so a body piece appended AFTER the call still drew
    /// env-mapped: <c>CNWCCreatureAppearance::CreateBodyParts</c> @0x834440 sets appearance.2da's ENVMAP before
    /// it grafts a single part. A graft takes it from here (<c>ObjectSlots.Append</c>).</summary>
    public static readonly string?[] ObjEnvMap = new string?[MaxObjects];
    /// <summary>Per part, the PLT rows a <c>ReplaceTexture</c> that swapped THIS part's texture carried (same
    /// layout as <see cref="ObjPltRow"/>). The engine's colour lives on the layered texture, so one creature
    /// wears a different scheme per body part; a part with <see cref="PartPltOwn"/> clear reads its object's
    /// rows instead. Written only through <c>PltColors</c>.</summary>
    public static readonly Col<ushort> PartPltRow = Bind<ushort>(nameof(PartPltRow), MaxParts * PltLayers);
    /// <summary>Does <see cref="PartPltRow"/> hold this part's rows? Cleared when the part record is reused.</summary>
    public static readonly Col<bool> PartPltOwn = Bind<bool>(nameof(PartPltOwn), MaxParts);

    // ---- seam-feed (CX-120) ----
    // The columns the renderer's record feed reads in place of the per-frame engine dereferences
    // the engine-scene renderer made. Everything here is per-INSTANCE: the stable half of a draw
    // (class, blend, textures, material terms, local bounds, arena range) depends only on the (ModelDef, node)
    // pair and is interned once in <see cref="DrawRecipe"/>, which is why a part needs one int for all of it.

    /// <summary>What an object is, for the questions the draw used to answer by chasing <c>Gob</c> pointers.</summary>
    public static readonly Col<ObjFlag> ObjFlags = Bind<ObjFlag>(nameof(ObjFlags), MaxObjects);
    /// <summary>Quarter turns of TEXTURE rotation this placement's parts carry, NWN's tile anti-repetition
    /// scheme: <c>SpawnPartsForTile</c> @0x563450 ends with <c>SetPartTextureRotate(parts, orient)</c>
    /// @0x561670, <c>orient * 90</c> degrees on every eligible mesh (<c>PartTriMesh+0xb0</c>). Per OBJECT, not
    /// per recipe: one <see cref="DrawRecipe"/> serves every placement; a static placeable gets orient 0.</summary>
    public static readonly Col<byte> ObjTexRotate = Bind<byte>(nameof(ObjTexRotate), MaxObjects);
    /// <summary>The object a blended run composites WITH: the root of the attachment chain, the object itself
    /// when it rides nothing. Seeded at allocation and kept by <see cref="SetAttachTo"/>, never climbed per frame
    /// (the engine path climbed <c>Gob+0x68</c> up to eight hops per blended part, per pass).</summary>
    public static readonly Col<DbId> ObjRunRoot = Bind<DbId>(nameof(ObjRunRoot), MaxObjects);
    /// <summary>Which part-tree alternate this object shows (the engine's <c>GobPartTree</c> pick). A part of
    /// another alternate is skipped; <see cref="PartLodTree"/> is the part's side of the same test.</summary>
    public static readonly Col<byte> ObjLodShown = Bind<byte>(nameof(ObjLodShown), MaxObjects);
    /// <summary>World cull sphere, centre + radius, written by the transform step beside <see cref="ObjWorld"/>.</summary>
    public static readonly Col<Vector4> ObjSphere = Bind<Vector4>(nameof(ObjSphere), MaxObjects);

    /// <summary>The interned stable half of this part's draw (<see cref="DrawRecipe"/>), -1 for a part that
    /// draws nothing. Replaces the per-frame pointer chase: the part's material node and its ambient and
    /// diffuse, <c>Material::GetTexture</c> and the VDO index range.</summary>
    public static readonly Col<int> PartRecipe = Bind<int>(nameof(PartRecipe), MaxParts);
    /// <summary>The part-tree alternate this part belongs to: 0 = in every alternate, else LOD level + 1 (the
    /// level-0 tree of an object that HAS alternates is 1, so it can hide). Read through <see cref="LodHidden"/>.</summary>
    public static readonly Col<byte> PartLodTree = Bind<byte>(nameof(PartLodTree), MaxParts);
    /// <summary>A part of tree <paramref name="tree"/> is skipped while its object shows LOD level <paramref name="shown"/>.
    /// Asked per routed slot per pass, so it is a compare here and no call into Rust.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static bool LodHidden(byte tree, byte shown) => tree != 0 && tree != shown + 1;
    /// <summary>The fade multiplier the tile this part stands on, or the door it belongs to, currently applies
    /// (1 = no fade). Written by the tiles stream's tile-fade ramp and by the hit stream's door fade; the feed
    /// only multiplies it in, so neither costs the draw a tile dereference.</summary>
    public static readonly Col<float> PartFade = Bind<float>(nameof(PartFade), MaxParts);
    /// <summary>The fog-of-war REVEAL this part's tile is at (1 = fully revealed). The engine's fog of war is a
    /// FOG term, not an alpha: below 1 the draw enables fog, the colour being the scene's fog colour times
    /// <c>reveal^2</c>, the start <c>reveal * Scene+0x144</c> and the end <c>reveal * Scene+0x148 + 0.1</c>.
    /// Folding it into <see cref="PartFade"/> would make an unexplored tile transparent instead of fogged.</summary>
    public static readonly Col<float> PartReveal = Bind<float>(nameof(PartReveal), MaxParts);

    /// <summary>The keyhole dissolve this part is under (1 = solid), written by the dissolve step.</summary>
    public static readonly Col<float> PartDissolve = Bind<float>(nameof(PartDissolve), MaxParts);
    /// <summary>The skin palette's base bone slot for this part this frame, -1 for a rigid part. Written by
    /// seam-anim's pose step; the feed uploads the palette it names.</summary>
    public static readonly Col<int> PartBoneBase = Bind<int>(nameof(PartBoneBase), MaxParts);
    /// <summary>The renderer's ownership slot holding this part's record, -1 for a part with none. The join the
    /// change-driven build needs, so a dirty part is rewritten without a table scan.</summary>
    public static readonly Col<int> PartSlot = Bind<int>(nameof(PartSlot), MaxParts);

    // ---- seam-anim (CX-120): the light terms an animation drives ----

    /// <summary>A light part's ANIMATED colour, radius and multiplier, written by the pose step from the node's
    /// <c>LightColor</c>/<c>LightRadius</c>/<c>LightMultiplier</c> controllers (file ids 76 / 88 / 140) and
    /// meaningless until <see cref="PartLitAnim"/> says so. A blend target, not a sample -- a controller writes
    /// <c>lerp(column, key, weight)</c> -- seeded from the node's rest keys on its first write.</summary>
    public static readonly Col<Vector3> PartLitColour = Bind<Vector3>(nameof(PartLitColour), MaxParts);
    /// <inheritdoc cref="PartLitColour"/>
    public static readonly Col<float> PartLitRadius = Bind<float>(nameof(PartLitRadius), MaxParts);
    /// <inheritdoc cref="PartLitColour"/>
    public static readonly Col<float> PartLitMul = Bind<float>(nameof(PartLitMul), MaxParts);
    /// <summary>Which of <see cref="PartLitColour"/> / <see cref="PartLitRadius"/> / <see cref="PartLitMul"/>
    /// an animation has written: bit 0 colour, bit 1 radius, bit 2 multiplier. Zero means "read the node's
    /// rest keys", which is every light in a model that animates none of them.</summary>
    public static readonly Col<byte> PartLitAnim = Bind<byte>(nameof(PartLitAnim), MaxParts);

    /// <summary>The scene's three SKY objects, in the engine's own draw order (current,
    /// the one fading in over it, the cross-fade). They hang off the SCENE rather than off any part tree --
    /// the engine kept them at <c>Scene+0x18</c>/<c>+0x38</c> and only <c>RenderSkyBoxes</c> ever walked them.
    /// seam-scene's <c>SetSkyBox</c> slot writes them.</summary>
    public static readonly Col<DbId> SceneSky0 = Bind<DbId>(nameof(SceneSky0), MaxScenes),
                                  SceneSky1 = Bind<DbId>(nameof(SceneSky1), MaxScenes),
                                  SceneSky2 = Bind<DbId>(nameof(SceneSky2), MaxScenes),
                                  SceneSky3 = Bind<DbId>(nameof(SceneSky3), MaxScenes);

    /// <summary>The sky cross-fade, as the engine's own three fields hold it (<c>Scene+0x40/+0x44/+0x48</c>,
    /// read off <c>Scene::SetSkyAlpha</c> @0x55f100): <see cref="SceneSkyT"/> is the blend 0..1,
    /// <see cref="SceneSkyCur"/> the mode being shown and <see cref="SceneSkyDesired"/> the one being faded
    /// to. Written by seam-scene's sky slots, read by the sky pass.</summary>
    public static readonly Col<float> SceneSkyT = Bind<float>(nameof(SceneSkyT), MaxScenes);
    /// <inheritdoc cref="SceneSkyT"/>
    public static readonly Col<int> SceneSkyCur = Bind<int>(nameof(SceneSkyCur), MaxScenes);
    /// <inheritdoc cref="SceneSkyT"/>
    public static readonly Col<int> SceneSkyDesired = Bind<int>(nameof(SceneSkyDesired), MaxScenes);

    /// <summary>Skybox object <paramref name="slot"/> of <paramref name="scene"/> (0..3).</summary>
    public static DbId SceneSky(DbId scene, int slot)
    {
        int i = scene.Index;
        if ((uint)i >= MaxScenes) return default;
        return slot switch { 0 => SceneSky0[i], 1 => SceneSky1[i], 2 => SceneSky2[i], 3 => SceneSky3[i], _ => default };
    }

    /// <summary>Write skybox object <paramref name="slot"/> of <paramref name="scene"/>.</summary>
    public static void SetSceneSky(DbId scene, int slot, DbId o)
    {
        int i = scene.Index;
        if ((uint)i >= MaxScenes) return;
        switch (slot)
        {
            case 0: SceneSky0[i] = o; break;
            case 1: SceneSky1[i] = o; break;
            case 2: SceneSky2[i] = o; break;
            case 3: SceneSky3[i] = o; break;
        }
    }

    /// <summary>Mark part <paramref name="p"/> (an absolute index into <see cref="Parts"/>) dirty.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void MarkPart(int p, uint d)
    {
        if ((uint)p < MaxParts) Parts.Mark(p, (Dirty)d);
    }

    /// <summary>Mark part <paramref name="p"/> (an absolute index into <see cref="Parts"/>) dirty.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static void TouchPart(int p, Dirty d) { if ((uint)p < MaxParts && Parts.LiveAt(p)) MarkPart(p, (uint)d); }
}
/// <summary>A scene-sided ordered list of handles -- the member list, the highlight list. Grown on the game
/// thread at a cold edge (an object joins or leaves a scene, the game reorders a draw), never per frame, so a
/// plain array with a count is the whole structure. Not a <see cref="DbTable"/>: there is no handle TO a list.</summary>
public sealed class DbList
{
    private DbId[] _a = new DbId[16];
    private Vector4[]? _aux;
    public int Count { get; private set; }

    public DbId this[int i] => _a[i];
    /// <summary>The per-entry extra a highlight carries (its colour); zero-length when the list has none.</summary>
    public Vector4 Aux(int i) => _aux != null ? _aux[i] : default;

    /// <summary>Replace entry <paramref name="i"/>'s extra in place without reordering the list.</summary>
    public void SetAux(int i, Vector4 aux) { _aux ??= new Vector4[_a.Length]; _aux[i] = aux; }

    public int IndexOf(DbId id)
    {
        for (int i = 0; i < Count; i++) if (_a[i] == id) return i;
        return -1;
    }

    public void Add(DbId id, Vector4 aux = default, bool withAux = false)
    {
        if (Count == _a.Length)
        {
            Array.Resize(ref _a, _a.Length * 2);
            if (_aux != null) Array.Resize(ref _aux, _a.Length);
        }
        if (withAux) { _aux ??= new Vector4[_a.Length]; _aux[Count] = aux; }
        _a[Count++] = id;
    }

    public bool Remove(DbId id)
    {
        int at = IndexOf(id);
        if (at < 0) return false;
        RemoveAt(at);
        return true;
    }

    public void RemoveAt(int at)
    {
        if (!RustHost.P18DbSceneDbListRemoveInBounds(at, Count)) return;
        for (int i = at; i < Count - 1; i++)
        {
            _a[i] = _a[i + 1];
            if (_aux != null) _aux[i] = _aux[i + 1];
        }
        Count--;
    }

    /// <summary>Move <paramref name="id"/> to position <paramref name="to"/> (clamped), keeping every other
    /// entry's relative order: what the four <c>RenderGob*</c> slots do to the draw order.
    /// <paramref name="to"/> is an index in the list AS IT IS NOW -- taking the element out shifts everything
    /// after it down one, so a target past its current position is corrected here, once.</summary>
    public void MoveTo(DbId id, int to)
    {
        int at = IndexOf(id);
        if (at < 0) return;
        RustDbListMovePlan plan = RustHost.P18DbSceneDbListMovePlan(at, to, Count);
        if (plan.Valid == 0) return;
        to = plan.To;
        Vector4 aux = _aux != null ? _aux[at] : default;
        RemoveAt(at);
        if (Count == _a.Length)
        {
            Array.Resize(ref _a, _a.Length * 2);
            if (_aux != null) Array.Resize(ref _aux, _a.Length);
        }
        for (int i = Count; i > to; i--)
        {
            _a[i] = _a[i - 1];
            if (_aux != null) _aux[i] = _aux[i - 1];
        }
        _a[to] = id;
        if (_aux != null) _aux[to] = aux;
        Count++;
    }

    public void Clear() => Count = 0;
}

/// <summary>One scene's debug line set, exactly as <c>Scene::AddLinesToRender(List&lt;Vector&gt;,
/// List&lt;unsigned int&gt;, List&lt;int&gt;)</c> hands it over: the points, one packed colour per point, and
/// the point count of each strip. Cleared by <c>ClearLinesToRender</c>.</summary>
public sealed unsafe class DbLines
{
    public Vector3[] Points = new Vector3[0];
    public uint[] Colors = new uint[0];
    public int[] Strips = new int[0];
    public int PointCount, StripCount;

    public void Clear() { PointCount = 0; StripCount = 0; }

    public void Set(Vector3* pts, uint* cols, int* strips, int nPts, int nStrips)
    {
        if (pts == null || nPts < 0) nPts = 0;
        if (strips == null || nStrips < 0) nStrips = 0;
        if (Points.Length < nPts) { Points = new Vector3[nPts]; Colors = new uint[nPts]; }
        if (Strips.Length < nStrips) Strips = new int[nStrips];
        for (int i = 0; i < nPts; i++) { Points[i] = pts[i]; Colors[i] = cols != null ? cols[i] : 0xFFFFFFFFu; }
        for (int i = 0; i < nStrips; i++) Strips[i] = strips[i];
        PointCount = nPts; StripCount = nStrips;
    }
}

/// <summary>What a part instances. One per <see cref="NodeKind"/> the renderer treats differently, plus
/// <see cref="Merged"/> for a tile mesh <c>CombineParts</c> folded into another part's geometry.</summary>
public enum PartKind : byte
{
    Dummy, Mesh, Skin, Dangly, AnimMesh, Emitter, Light, Reference, Aabb, Camera, Trigger, Merged,
}

/// <summary>A part's material terms: what <c>PartInitMaterial</c> hands the draw, folded with the
/// <c>.mtr</c>. A value record in a column, not an object per part.</summary>
public struct PartMaterial
{
    public Vector3 Diffuse, Ambient, Specular;
    public float Shininess;
    /// <summary>The file's <c>transparencyhint</c> and <c>tilefade</c> integers, kept verbatim.</summary>
    public int TransparencyHint, TileFade;
    /// <summary>The EE <c>renderhint</c> the engine's <c>SharedMaterial::ExtractRenderHint</c> maps to; 0 is
    /// none.</summary>
    public int RenderHint;
    public bool Render, Shadow, Beaming, Lightmapped, RotateTexture;
}

/// <summary>The object facts the draw answers without dereferencing a <c>Gob</c>.</summary>
[Flags]
public enum ObjFlag : ushort
{
    None = 0,
    /// <summary>A creature, or a part of one (a head, a held weapon, a hat). The receiver class the record's
    /// <c>emi.w</c> carries, and what the engine path answered by climbing the attachment chain per part.</summary>
    Creature = 1 << 0,
    /// <summary>Tile geometry: receiver class 1, and the population the automatic mesh LOD skips.</summary>
    Tile = 1 << 1,
    /// <summary>Never moves once placed, so its records are filed in the visible-set index rather than routed
    /// every frame.</summary>
    Static = 1 << 2,
    /// <summary><c>GobRenderLast</c>: draws after the rest of its class.
    /// <para>ponytail: DECLARED, not honoured. Alloy sorts each class by (texture, feature, VAO) and a
    /// per-object "last" would be a fifth radix digit; the vanilla uses are a handful of VFX. The upgrade is
    /// that digit, above the texture one, not a second draw list.</para></summary>
    RenderLast = 1 << 3,
    /// <summary><c>AurDisableShadowing</c>: casts nothing. Read by the caster admission.</summary>
    NoShadow = 1 << 4,
    /// <summary>In the scene's highlight set (the glow/outline pass's object set).</summary>
    Highlight = 1 << 5,
    /// <summary>A GUI control's model object: in a GUI panel's scene rather than the world.</summary>
    Gui = 1 << 6,
    /// <summary>One of the scene's four skybox objects. The engine marks the gob itself (<c>obj+0x18 = 1</c>,
    /// set by <c>Scene::SetSkyBox</c> @0x55e260), because the sky is drawn by the sky pass and must not also
    /// be drawn as ordinary geometry. seam-scene's <c>SetSkyBox</c> slot sets it.</summary>
    Sky = 1 << 7,
    /// <summary>Painted in the scene's FOG COLOUR at full alpha rather than in its own texture's colour --
    /// the engine's <c>obj+0x19</c>, which <c>Scene::SetSkyFade</c> @0x55e2b0 sets on the object it is handed
    /// and <c>PartTriMesh::Mat</c> @0x450960 reads. It is what makes vanilla's horizon band darken at
    /// night.</summary>
    FogTint = 1 << 8,
    /// <summary>Area border ring tile (<c>TileData+0x54 != 0</c>, spawned by <c>CNWCArea::LoadBorder</c> from
    /// <c>_Edge.2da</c> or replayed outward by <see cref="AreaBorder"/>). Playable tiles and static placeables
    /// leave this clear.</summary>
    Border = 1 << 9,
    /// <summary>A placeable object (static placement from <c>TileBuild.PlaceStatic</c> or a dynamic gob whose
    /// <c>SetExternalDataType</c> is <c>GobKindPlaceable</c>). Used by fluid wave buoyancy so tilesets never bob.</summary>
    Placeable = 1 << 10,
}
