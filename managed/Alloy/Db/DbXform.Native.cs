using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The transform step's half in Rust (<c>cx_core::alloy::db::transforms</c>): what it keeps of each object, the calls, and what it
/// asks and tells on the way. A call comes back with a question whenever only the engine's memory has the answer.</summary>
public static unsafe partial class DbAnim
{
    [Flags]
    private enum XformMark : byte
    {
        /// <summary>It has a script visual transform (the compose folds the adjusted getters in), and one of that's lerps is still travelling
        /// (recompose every frame until it lands).</summary>
        Adjusted = 1, Travels = 1 << 1,
        /// <summary>Its behaviour has run at least once and places it.</summary>
        Placing = 1 << 2,
        Waits = 1 << 3, Told = 1 << 4,
    }

    /// <summary>What <see cref="XformRow.Model"/> says of an object's model.</summary>
    private enum XformModel : byte { None, Some, Effect }

    /// <summary>What an object was composed from, and whom it hangs with.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct XformRow
    {
        public ObjAnim Flags;
        /// <summary><see cref="XformHead.PoseGen"/> at the last compose, 0 for never.</summary>
        public int ComposedAt;
        public Vector3 FromPos;
        public Quaternion FromRot;
        public float FromScale, FromAttach;
        /// <summary>The visual-transform scale an ATTACHED child multiplies in (<c>Gob+0x1c0</c>).</summary>
        public float VisScale;
        /// <summary>The first it carries, the next the same one carries, and who carries it: the attachment list vanilla keeps on the gob
        /// (<c>Gob::AddAttachment</c> @0x4424a0). 0 is nobody.</summary>
        public int KidHead, KidNext, KidOf;
        public XformMark Marks;
        public byte SnapMode;
        /// <summary>Something was attached to it at some time, so its death edge has to look who.</summary>
        public byte Carried;
        public XformModel Model;
        public long PartsAt;
        public int SnapPart;
        public uint SnapGen, SnapScales, SnapTo;
        /// <summary>How often anything of its tree was composed.</summary>
        public uint TreeGen;
        public float Bound;
        public Vector3 ToldPos;
        public Quaternion ToldRot;
        public uint Pad;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformAsk
    {
        public nint Word;
        public int Obj;
        public uint Id;
        public int Part, Travels;
        public Vector3 Pos;
        public Quaternion Rot;
        public float Scale;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformEvent
    {
        public Told What;
        public int Obj;
        public uint On;
        public float Value;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformHead
    {
        public XformEvent* Events;
        public int EventsN;
        /// <summary>The compose generation. Nothing in a live frame bumps it: it is the one way to force a whole pass.</summary>
        public int PoseGen;
        public long Total;
        public long Snaps, TooDeep, NoPart, Rings, ByBehaviour, Foreign, Beside, Placed, DeepKids, Unchanged, OnPiece;
        public fixed long ByMode[8];
        public fixed int ByCause[(int)ComposeCause.Count];
        public int Composed, Parts, LodGen, LodN, LodSwaps, LodHeld, LodSettled;
        /// <summary>One more for every visual scale that changes, which what is carried follows.</summary>
        public uint Scales;
        /// <summary>How far the dirty lists were composed, and whether that is no longer to be relied on.</summary>
        public int ObjectsTo, PartsTo, Unsettled;
        public float Interface;
        public Vector3 LodEye;
        public long LodMark;
        public XformAsk Ask;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformLevel
    {
        /// <summary>The two LOD distances the game set (<c>Gob+0x444</c>/<c>+0x448</c>).</summary>
        public float Near, Far;
        public int Levels, At;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformGate
    {
        public CullPlane Near, Far, Side0, Side1, Side2, Side3;
        public Vector3 Sun;
        public float Longest;
        public int On, LampsN;
        /// <summary>Where the first lamp is and how far it reaches; the others lie behind it.</summary>
        public Vector4 Lamp0;
        private fixed float _others[4 * (CasterPass.MaxCubes - 1)];
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformLooks
    {
        public Vector3 Pos, Fwd;
        public float Fovy, Aspect, Near, Far;
        public Vector3 Sun;
        public float Longest;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformLit
    {
        public Vector3* Pos;
        public float* Reach;
        public int N;
        public float Far;
        public Vector3 Focus;
    }

    /// <summary>Where a shell has what the game reads there itself.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct XformShell
    {
        public int Behaviour, Pos, Rot;
        public uint Piece;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct XformView
    {
        public XformHead* Head;
        public XformRow* Rows;
        public int* Counts;
        public XformLevel* Levels;
        public int* LodList;
        public XformGate* Gate;
    }

    /// <summary>How an object is composed: with what it carries, with that owed, only what it carries, or only if something of it changed.</summary>
    private enum How : byte { Whole, Alone, Carried, IfStale }

    private enum Asked { Nothing, Behaviour, Visual, VisualScale, Interface }

    private enum Told { Moved = 1, Active, Skin, Carried, Lost, Rooted, Ring, Deep, Vanished }

    /// <summary>What <see cref="Asked.Behaviour"/> is answered when there is no part.</summary>
    private const int NoPart = -1, ForeignBehaviour = -2;

    [DllImport("cxrs")] private static extern IntPtr cxrs_xforms_new(XformShell* shell, XformView* view, int* layout, int n);
    [DllImport("cxrs")] private static extern Asked cxrs_xforms_one(IntPtr t, int i, ComposeCause why, How way);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_xforms_rests(IntPtr t, int i);
    [DllImport("cxrs")] private static extern Asked cxrs_xforms_pending(IntPtr t, float gui, uint then);
    [DllImport("cxrs")] private static extern Asked cxrs_xforms_settle(IntPtr t, float gui);
    [DllImport("cxrs")] private static extern Asked cxrs_xforms_answered(IntPtr t);
    [DllImport("cxrs")] private static extern void cxrs_xforms_audit(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_xforms_audited(IntPtr t, int k, byte** name, int* len);
    [DllImport("cxrs")] private static extern byte cxrs_xforms_settled(IntPtr t, float gui);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_xforms_seat(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_xforms_let_go(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_xforms_new_tree(IntPtr t, int i, int first, int n);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_xforms_set_levels(IntPtr t, int i, int levels);
    [DllImport("cxrs")] private static extern void cxrs_xforms_choose_levels(IntPtr t, int scene, float x, float y, float z, byte enabled, float reach, float band);
    [DllImport("cxrs")] private static extern void cxrs_xforms_look(IntPtr t, XformLooks* looks, XformLit* lit);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_xforms_out_of_view(IntPtr t, int i);

    private static readonly IntPtr _xforms = OpenXforms(out _place);
    private static readonly XformView _place;
    private static XformHead* _head => _place.Head;
    // the pose step marks the rows of this one, so it is opened after it: fields begin in the order they stand in, file by file
    private static readonly IntPtr _poser = OpenPosing(out _posing);
    private static readonly PoseHead* _posing;
    private static readonly Col<XformRow> _rows = new(_place.Rows, SceneDb.MaxObjects);
    private static readonly Col<XformLevel> _levels = new(_place.Levels, SceneDb.MaxObjects);

    private static IntPtr OpenXforms(out XformView view)
    {
        XformRow r; XformHead h; XformAsk a; XformEvent e; XformLevel l; XformGate g; XformLooks o; XformLit t; XformShell s; XformView v; CullPlane p;
        ReadOnlySpan<int> layout =
        [
            sizeof(XformRow), Lies(&r, &r.Flags), Lies(&r, &r.ComposedAt), Lies(&r, &r.FromPos), Lies(&r, &r.FromRot), Lies(&r, &r.FromScale), Lies(&r, &r.FromAttach), Lies(&r, &r.VisScale),
            Lies(&r, &r.KidHead), Lies(&r, &r.KidNext), Lies(&r, &r.KidOf), Lies(&r, &r.Marks), Lies(&r, &r.SnapMode), Lies(&r, &r.Carried), Lies(&r, &r.Model), Lies(&r, &r.PartsAt),
            Lies(&r, &r.SnapPart), Lies(&r, &r.SnapGen), Lies(&r, &r.SnapScales), Lies(&r, &r.SnapTo), Lies(&r, &r.TreeGen), Lies(&r, &r.Bound), Lies(&r, &r.ToldPos), Lies(&r, &r.ToldRot), Lies(&r, &r.Pad),
            sizeof(XformHead), Lies(&h, &h.Events), Lies(&h, &h.EventsN), Lies(&h, &h.PoseGen), Lies(&h, &h.Total), Lies(&h, &h.Snaps), Lies(&h, &h.TooDeep), Lies(&h, &h.NoPart), Lies(&h, &h.Rings),
            Lies(&h, &h.ByBehaviour), Lies(&h, &h.Foreign), Lies(&h, &h.Beside), Lies(&h, &h.Placed), Lies(&h, &h.DeepKids), Lies(&h, &h.Unchanged), Lies(&h, &h.OnPiece), Lies(&h, h.ByMode),
            Lies(&h, h.ByCause), Lies(&h, &h.Composed), Lies(&h, &h.Parts), Lies(&h, &h.LodGen), Lies(&h, &h.LodN), Lies(&h, &h.LodSwaps), Lies(&h, &h.LodHeld), Lies(&h, &h.LodSettled), Lies(&h, &h.Scales),
            Lies(&h, &h.ObjectsTo), Lies(&h, &h.PartsTo), Lies(&h, &h.Unsettled), Lies(&h, &h.Interface), Lies(&h, &h.LodEye), Lies(&h, &h.LodMark), Lies(&h, &h.Ask),
            sizeof(XformAsk), Lies(&a, &a.Word), Lies(&a, &a.Obj), Lies(&a, &a.Id), Lies(&a, &a.Part), Lies(&a, &a.Travels), Lies(&a, &a.Pos), Lies(&a, &a.Rot), Lies(&a, &a.Scale),
            sizeof(XformEvent), Lies(&e, &e.What), Lies(&e, &e.Obj), Lies(&e, &e.On), Lies(&e, &e.Value),
            sizeof(XformLevel), Lies(&l, &l.Near), Lies(&l, &l.Far), Lies(&l, &l.Levels), Lies(&l, &l.At),
            sizeof(XformGate), Lies(&g, &g.Near), Lies(&g, &g.Sun), Lies(&g, &g.Longest), Lies(&g, &g.On), Lies(&g, &g.LampsN), Lies(&g, &g.Lamp0),
            sizeof(CullPlane), Lies(&p, &p), Lies(&p, (float*)&p + 1), Lies(&p, (float*)&p + 2), Lies(&p, (float*)&p + 3),
            sizeof(XformLooks), Lies(&o, &o.Pos), Lies(&o, &o.Fwd), Lies(&o, &o.Fovy), Lies(&o, &o.Aspect), Lies(&o, &o.Near), Lies(&o, &o.Far), Lies(&o, &o.Sun), Lies(&o, &o.Longest),
            sizeof(XformLit), Lies(&t, &t.Pos), Lies(&t, &t.Reach), Lies(&t, &t.N), Lies(&t, &t.Far), Lies(&t, &t.Focus),
            sizeof(XformShell), Lies(&s, &s.Behaviour), Lies(&s, &s.Pos), Lies(&s, &s.Rot), Lies(&s, &s.Piece),
            sizeof(XformView), Lies(&v, &v.Head), Lies(&v, &v.Rows), Lies(&v, &v.Counts), Lies(&v, &v.Levels), Lies(&v, &v.LodList), Lies(&v, &v.Gate),
        ];
        static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
        s = new() { Behaviour = EngineLayout.GobAttach, Pos = EngineLayout.GobPosition, Rot = EngineLayout.GobRot, Piece = (uint)SeamFlag.Composed };
        IntPtr made;
        fixed (XformView* to = &view) fixed (int* at = layout) made = cxrs_xforms_new(&s, to, at, layout.Length);
        if (made == IntPtr.Zero) throw new InvalidOperationException("the transform step's structs are not Rust's");
        return made;
    }

    // ---- what the rest of the step reads and writes of it by name ----

    private readonly struct FlagColumn { public ref ObjAnim this[int i] => ref _rows[i].Flags; }
    private static readonly FlagColumn _flags = default;
    private readonly struct VisScaleColumn { public ref float this[int i] => ref _rows[i].VisScale; }
    private static readonly VisScaleColumn _visScale = default;
    private static ref int _poseGen => ref _head->PoseGen;
    /// <summary>How far the dirty lists were composed: 0 says the whole of them is looked at again.</summary>
    private static int _dirtyUpTo { set => (_head->ObjectsTo, _head->Unsettled) = (value, 1); }
    private static int _partDirtyUpTo { set => (_head->PartsTo, _head->Unsettled) = (value, 1); }

    private static bool Marked(int i, XformMark m) => (_rows[i].Marks & m) != 0;
    private static void Mark(int i, XformMark m, bool on) { if (on) _rows[i].Marks |= m; else _rows[i].Marks &= ~m; }

    /// <summary>Monotonic count of completed object matrix composes, including on-demand composes that do not
    /// bump <see cref="SceneDb.Objects"/>'s mark clock.</summary>
    internal static long TotalComposes => _head->Total;

    /// <summary>Per object: how many times it has been composed. <see cref="HitFeed"/> refreshes a hit box only
    /// when this moved since its last fold.</summary>
    internal static readonly Lent<int> ComposeCount = new(_place.Counts, SceneDb.MaxObjects);
    internal static int* ComposeCounts => _place.Counts;

    /// <summary>What the last whole walk through the objects found that is drawn where it is not any more, or hangs on somebody who is gone, by
    /// kind; the kinds it found none of are left out. Every eighth frame's end looks at a share of them, and 4096 frames at all of them.</summary>
    internal static string XformsAudited()
    {
        var said = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_xforms_audited(_xforms, k, &name, &len)) >= 0; k++)
            if (found != 0) said.Append(said.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return said.ToString();
    }

    /// <summary>As <see cref="XformsAudited"/>, of all of them as they are now, for a check.</summary>
    internal static string XformsAuditedNow() { cxrs_xforms_audit(_xforms); return XformsAudited(); }

    // ---- a call, its questions, and what is to be done after it ----

    /// <summary>Composes object <paramref name="i"/> for <paramref name="why"/>, unless nothing of it changed.</summary>
    private static void Compose(int i, ComposeCause why = ComposeCause.Other, How way = How.Whole) => Heard(cxrs_xforms_one(_xforms, i, why, way));

    /// <summary>For a getter: most of what is asked about stands as it was composed, which a call that asks nothing and says nothing tells.</summary>
    private static void ComposeAsked(int i) { if (cxrs_xforms_rests(_xforms, i) == 0) Compose(i); }

    /// <summary>Answers what the call asks until it is done, then does what it said. Neither may compose anything itself.</summary>
    private static void Heard(Asked what)
    {
        while (what != Asked.Nothing)
        {
            Answer(what, ref _head->Ask);
            what = cxrs_xforms_answered(_xforms);
        }
        for (int k = 0; k < _head->EventsN; k++) Do(in _head->Events[k]);
    }

    private static void Answer(Asked what, ref XformAsk a)
    {
        switch (what)
        {
            case Asked.Behaviour:
                (a.Part, a.Pos) = (BehaviourPart(a.Obj, a.Word, out Vector3 beside), beside);
                break;
            case Asked.Visual:
                bool travels = false;
                ObjectBridge.ObjectVisualAdjust?.Invoke(new DbId(a.Id), ref a.Pos, ref a.Rot, ref a.Scale, out travels);
                a.Travels = travels ? 1 : 0;
                break;
            case Asked.VisualScale:
                a.Scale = ObjectBridge.ObjectVisualScale?.Invoke(new DbId(a.Id)) ?? 1f;
                break;
            default:
                a.Scale = GuiScaleNow();
                break;
        }
    }

    private static void Do(in XformEvent e)
    {
        int i = e.Obj;
        switch (e.What)
        {
            case Told.Moved: if (e.Value != 0f || HasWork(i) || _hasSkin[i]) ActiveAdd(i); break;
            case Told.Active: ActiveAdd(i); break;
            case Told.Skin: SkinMoved(i); break;
            case Told.Carried: if (HitFeed.Armed) HitFeed.RefreshCarried(i); break;
            case Told.Lost: ReportLostAnchor(i, new DbId(e.On)); break;
            case Told.Rooted: ReportRooted(i, new DbId(e.On)); break;
            case Told.Ring: ReportDeep(i, "closes a CYCLE"); break;
            case Told.Deep: ReportDeep(i, $"is deeper than {MaxAttachSnap} hops"); break;
            case Told.Vanished: VanishedGraft(i, e.Value); break;
        }
    }
}
