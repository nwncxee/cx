using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Cloaks, hair, tails and banners that swing, and meshes that change their form, whose half in Rust is <c>cx_core::alloy::db::cloths</c>
/// (docs/spec/dangly-motions.md). Here is what a model says of its cloth, what the player has set, and what only C# has to give: a place in the mesh
/// arena and a recipe for a part whose vertices are its own.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>What there is of the air and the scene that only C# made.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct ClothAround { public IntPtr Grid; public AlloyWind.Blows* Wind; public RustP17AcImpCore* Impulses; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ClothNode { public Quaternion Turn; public Vector3 Place; public bool Swings, Drawn; public SkinMany Places, Uv; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ClothRig
    {
        public DanglyClass Class;
        public bool Shear, Strand, Skinned;
        public int Columns, Segments;
        public float Omega, Zeta, Air, Cone, Arm;
        public Vector3 RestDown, Hang;
        public SkinMany Rest, Parent, Cap, DragDiag, DragOff, BoneJoint, Weights, Bones, Sheet;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct ClothHang { public int Node; public float Displacement, Tightness, Period; public SkinMany Constraints; public int Rigged; public ClothRig Rig; }

    internal enum ClothSays { Nothing, Take, Drop }

    /// <summary>A place in the arena, below 0 for none, and the recipe that draws it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct ClothGot { public int Range, Recipe; public uint RecipeGen; }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ClothTold { public ClothSays What; public int Part; public uint Form; public int Lives; public ClothGot Got; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ClothCell { public int At, N; }

    /// <summary>What is known of a part, good until the next call that changes anything.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct ClothSeen
    {
        public ClothCell Cell;
        public float Reach;
        public int Held;
        public float RestFor;
        public int Joints, JointsSeeded;
        public float JointsMoved;
        public Vector3 JointsPos;
        public Quaternion JointsTurn;
        public float JointsScale;
        public SkinMany JointsX, JointsV, JointsDrawn;
        public int Stock, StockSeeded;
        public float StockAcc;
        public Vector3 StockPos;
        public Quaternion StockTurn;
        public SkinMany StockNow, StockWas, StockV;
        public float FadeLeft;
        public SkinMany FadePast;
        public int Wall, WallReady;
        public long WallDue;
        public SkinMany Plane, Edge0, Edge1, Edge2, First, Count, PairFace, PairClear;
        public int Body, BodyDropped;
        public SkinMany BodyA, BodyB, BodyR;
        public int Form;
        public ClothGot Got;
        public SkinMany FormNow, FormUv;
    }

    /// <summary>The ranges that wait for somebody, by their length.</summary>
    [InlineArray(7)]
    private struct ClothFree { private int _0; }

    [StructLayout(LayoutKind.Sequential)]
    private struct ClothStore { public SkinMany Pages; public ClothFree Free; public SkinMany Forms; }

    /// <summary>What is said to Rust of the moment and what it says of all cloth: <c>cloths::View</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct ClothView
    {
        public float Dt;
        public bool Enabled, Auto, Sway, Jiggle, Swing, Collide, Skinning, Interior, WindOwned, Blasts, Wakes, Armed;
        public float WindGain, Tilt, Cage, Strand, Still, Breeze, ClothGain;
        public int Frame;
        /// <summary>The air clock a check holds, seconds, so that its breeze blows the same way in every run; NaN reads the wall clock.</summary>
        public float Pinned;
        public int AirFrame;
        /// <summary>The wall clock a recorded script holds, in ten-millionths of a second, and what each look at it takes; below zero the machine's is read.</summary>
        public long HeldAt, HeldEach;
        /// <summary>The renderer's, by the slot a part is seated in.</summary>
        public int* Seats, WasAt, WasFirst, WasCount;
        public float* MovedBy;
        public int* MovedAt;
        public Box* Boxes;
        public int SeatsN, BoxesN;
        /// <summary>The vertices cloth was drawn with in the last frame, and in which they were kept.</summary>
        public float* Was;
        public int WasN, WasFrame;
        public ClothTold* Told;
        public int ToldN;
        public int Stirred;
        // counted there, and said and begun anew by the period's line
        public int Parts, Verts, Swaying, Jiggling, Swinging, Stocked, Resting, Settled, Posed, NoSkinRange, NoBoneRange, WallParts, Gathers, Gathered, WallDropped, WallTruncated;
        public int Strands, Capsules, CapsulesDropped, BodiesKept, Morphs, UvMorphs, Produced, Cells, CellsHigh, Forms;
        public long Ticks, GatherTicks;
        public long WindowAt, WindowSpent;
        /// <summary>By part how far from its rest its rig may take it, which its shadow's sphere leaves room for; 0 without one.</summary>
        public float* Reaches;
    }

    /// <summary>Where that lies, for the renderer.</summary>
    internal static ClothView* ClothSaysAt => _clothView;

    [DllImport("cxrs")] private static extern IntPtr cxrs_cloths_new(ClothAround* around, ClothView** view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_cloths_state(IntPtr c, uint model, SkinMany nodes, SkinMany hangs);
    [DllImport("cxrs")] private static extern void cxrs_cloths_forget(IntPtr c, uint model);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_cloths_heard(IntPtr c);
    [DllImport("cxrs")] private static extern byte cxrs_cloths_ranged(IntPtr c, int part, uint form, int range, int recipe, uint gen);
    [DllImport("cxrs")] private static extern void cxrs_cloths_gone(IntPtr t, int first, int n);
    [DllImport("cxrs")] private static extern void cxrs_cloths_recycled(IntPtr t, int part);
    [DllImport("cxrs")] private static extern void cxrs_cloths_lose(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_cloths_form(IntPtr c, int part, Vector3** at);
    [DllImport("cxrs")] private static extern void cxrs_cloths_seen(IntPtr c, int part, ClothSeen* to);
    [DllImport("cxrs")] private static extern void cxrs_cloths_store(IntPtr c, ClothStore* to);
    [DllImport("cxrs")] private static extern int cxrs_cloths_walk(IntPtr t, int obj, int pass, SkinNeed* need);
    [DllImport("cxrs")] private static extern void cxrs_cloths_note_was(IntPtr t, int part, SkinMany was);
    [DllImport("cxrs")] private static extern byte cxrs_cloths_note_moved(IntPtr t, int part, float far);

    private static IntPtr OpenCloths(out ClothView* view)
    {
        ClothAround a; AlloyWind.Blows w; RustP18WindSourceRec g; RustP17AcImpCore i; MeshShape s; FaceDef f; ClothNode n; ClothHang h; ClothRig r; ClothGot o; ClothTold t; ClothCell c; ClothSeen e; ClothStore m;
        ClothView v;
        ReadOnlySpan<int> layout =
        [
            sizeof(ClothAround), Lies(&a, &a.Grid), Lies(&a, &a.Wind), Lies(&a, &a.Impulses),
            sizeof(AlloyWind.Blows), Lies(&w, &w.Field0), Lies(&w, &w.Gusts), Lies(&w, &w.First), Lies(&w, &w.Count), Lies(&w, &w.T), Lies(&w, &w.MaxYaw), Lies(&w, &w.MaxPitch), Lies(&w, &w.Base),
            Lies(&w, &w.Added), Lies(&w, &w.Dropped),
            sizeof(RustP18WindSourceRec), Lies(&g, &g.Pos), Lies(&g, &g.Radius), Lies(&g, &g.Life), Lies(&g, &g.Strength), Lies(&g, &g.Duration),
            sizeof(RustP17AcImpCore), Lies(&i, &i.AnyWaves), Lies(&i, &i.AnyWakes), Lies(&i, i.Center),
            sizeof(MeshShape), Lies(&s, &s.Faces), Lies(&s, &s.Places), Lies(&s, &s.Lo), Lies(&s, &s.Hi), Lies(&s, &s.Drawn), Lies(&s, &s.Stamp),
            sizeof(FaceDef), Lies(&f, &f.V0), Lies(&f, &f.SmoothGroup),
            sizeof(ClothNode), Lies(&n, &n.Turn), Lies(&n, &n.Place), Lies(&n, &n.Swings), Lies(&n, &n.Drawn), Lies(&n, &n.Places), Lies(&n, &n.Uv),
            sizeof(ClothHang), Lies(&h, &h.Node), Lies(&h, &h.Displacement), Lies(&h, &h.Tightness), Lies(&h, &h.Period), Lies(&h, &h.Constraints), Lies(&h, &h.Rigged), Lies(&h, &h.Rig),
            sizeof(ClothRig), Lies(&r, &r.Class), Lies(&r, &r.Shear), Lies(&r, &r.Strand), Lies(&r, &r.Skinned), Lies(&r, &r.Columns), Lies(&r, &r.Segments), Lies(&r, &r.Omega), Lies(&r, &r.Zeta),
            Lies(&r, &r.Air), Lies(&r, &r.Cone), Lies(&r, &r.Arm), Lies(&r, &r.RestDown), Lies(&r, &r.Hang), Lies(&r, &r.Rest), Lies(&r, &r.Parent), Lies(&r, &r.Cap), Lies(&r, &r.DragDiag),
            Lies(&r, &r.DragOff), Lies(&r, &r.BoneJoint), Lies(&r, &r.Weights), Lies(&r, &r.Bones), Lies(&r, &r.Sheet),
            sizeof(ClothGot), Lies(&o, &o.Range), Lies(&o, &o.Recipe), Lies(&o, &o.RecipeGen),
            sizeof(ClothTold), Lies(&t, &t.What), Lies(&t, &t.Part), Lies(&t, &t.Form), Lies(&t, &t.Lives), Lies(&t, &t.Got),
            sizeof(ClothCell), Lies(&c, &c.At), Lies(&c, &c.N),
            sizeof(ClothSeen), Lies(&e, &e.Cell), Lies(&e, &e.Reach), Lies(&e, &e.Held), Lies(&e, &e.RestFor), Lies(&e, &e.Joints), Lies(&e, &e.JointsSeeded), Lies(&e, &e.JointsMoved), Lies(&e, &e.JointsPos),
            Lies(&e, &e.JointsTurn), Lies(&e, &e.JointsScale), Lies(&e, &e.JointsX), Lies(&e, &e.JointsV), Lies(&e, &e.JointsDrawn), Lies(&e, &e.Stock), Lies(&e, &e.StockSeeded), Lies(&e, &e.StockAcc),
            Lies(&e, &e.StockPos), Lies(&e, &e.StockTurn), Lies(&e, &e.StockNow), Lies(&e, &e.StockWas), Lies(&e, &e.StockV), Lies(&e, &e.FadeLeft), Lies(&e, &e.FadePast), Lies(&e, &e.Wall),
            Lies(&e, &e.WallReady), Lies(&e, &e.WallDue), Lies(&e, &e.Plane), Lies(&e, &e.Edge0), Lies(&e, &e.First), Lies(&e, &e.Count), Lies(&e, &e.PairFace), Lies(&e, &e.PairClear), Lies(&e, &e.Body),
            Lies(&e, &e.BodyDropped), Lies(&e, &e.BodyA), Lies(&e, &e.BodyB), Lies(&e, &e.BodyR), Lies(&e, &e.Form), Lies(&e, &e.Got), Lies(&e, &e.FormNow), Lies(&e, &e.FormUv),
            sizeof(ClothStore), Lies(&m, &m.Pages), Lies(&m, &m.Free), Lies(&m, &m.Forms),
            sizeof(ClothView), Lies(&v, &v.Dt), Lies(&v, &v.Enabled), Lies(&v, &v.Auto), Lies(&v, &v.Sway), Lies(&v, &v.Jiggle), Lies(&v, &v.Swing), Lies(&v, &v.Collide), Lies(&v, &v.Skinning),
            Lies(&v, &v.Interior), Lies(&v, &v.WindOwned), Lies(&v, &v.Blasts), Lies(&v, &v.Wakes), Lies(&v, &v.Armed), Lies(&v, &v.WindGain), Lies(&v, &v.Tilt), Lies(&v, &v.Cage), Lies(&v, &v.Strand),
            Lies(&v, &v.Still), Lies(&v, &v.Breeze), Lies(&v, &v.ClothGain), Lies(&v, &v.Frame), Lies(&v, &v.Pinned), Lies(&v, &v.AirFrame), Lies(&v, &v.HeldAt), Lies(&v, &v.HeldEach), Lies(&v, &v.Seats),
            Lies(&v, &v.WasAt), Lies(&v, &v.WasFirst), Lies(&v, &v.WasCount), Lies(&v, &v.MovedBy), Lies(&v, &v.MovedAt), Lies(&v, &v.Boxes), Lies(&v, &v.SeatsN), Lies(&v, &v.BoxesN), Lies(&v, &v.Was),
            Lies(&v, &v.WasN), Lies(&v, &v.WasFrame), Lies(&v, &v.Told), Lies(&v, &v.ToldN), Lies(&v, &v.Stirred), Lies(&v, &v.Parts), Lies(&v, &v.Verts), Lies(&v, &v.Swaying), Lies(&v, &v.Jiggling),
            Lies(&v, &v.Swinging), Lies(&v, &v.Stocked), Lies(&v, &v.Resting), Lies(&v, &v.Settled), Lies(&v, &v.Posed), Lies(&v, &v.NoSkinRange), Lies(&v, &v.NoBoneRange), Lies(&v, &v.WallParts),
            Lies(&v, &v.Gathers), Lies(&v, &v.Gathered), Lies(&v, &v.WallDropped), Lies(&v, &v.WallTruncated), Lies(&v, &v.Strands), Lies(&v, &v.Capsules), Lies(&v, &v.CapsulesDropped),
            Lies(&v, &v.BodiesKept), Lies(&v, &v.Morphs), Lies(&v, &v.UvMorphs), Lies(&v, &v.Produced), Lies(&v, &v.Cells), Lies(&v, &v.CellsHigh), Lies(&v, &v.Forms), Lies(&v, &v.Ticks),
            Lies(&v, &v.GatherTicks), Lies(&v, &v.WindowAt), Lies(&v, &v.WindowSpent), Lies(&v, &v.Reaches),
        ];
        static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
        var around = new ClothAround { Grid = DbGrid.Index.Handle, Wind = AlloyWind.Air, Impulses = WorldImpulses.At };
        ClothView* at = null;
        IntPtr made;
        fixed (int* l = layout) made = cxrs_cloths_new(&around, &at, l, layout.Length);
        if (made == IntPtr.Zero) throw new InvalidOperationException("the cloth's structs are not Rust's");
        AlloyRenderer.ClothSeats(at);
        at->Boxes = DrawRecipe.Boxes;
        at->BoxesN = DrawRecipe.Max;
        view = at;
        return made;
    }

    /// <summary>What cloth goes by and only C# knows, as it is now.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void SayAir()
    {
        ClothView* v = _clothView;
        v->Enabled = Dangly.Enabled.V;
        v->Auto = Dangly.Motion.V == Dangly.MotionAuto;
        (v->Sway, v->Jiggle, v->Swing, v->Collide) = (Dangly.Sway.V, Dangly.Jiggle.V, Dangly.Swing.V, Dangly.Collide.V);
        (v->WindGain, v->Tilt, v->Cage, v->Strand, v->Still, v->Breeze) = (Dangly.WindGain.V, Dangly.Tilt.V, Dangly.Cage.V, Dangly.Strand.V, Dangly.Still.V, Dangly.Breeze.V);
        (v->Interior, v->WindOwned) = (FrameInputs.Interior, AlloyWind.Owned);
        WorldImpulses.SayTo(v);
        AlloyRenderer.ClothMoment(v);
    }

    // ---- what a model says of its cloth ----

    /// <summary>States the cloth of <paramref name="m"/>, and the meshes an animation may give other forms.</summary>
    private static void StateCloth(ModelDef m, uint model)
    {
        ClothWords w = _clothWords;
        if (w.Nodes.Length < m.Nodes.Length) w.Nodes = new ClothNode[Math.Max(m.Nodes.Length, 2 * w.Nodes.Length)];
        Span<ClothNode> nodes = w.Nodes.AsSpan(0, m.Nodes.Length);
        (List<ClothHang> hangs, List<GCHandle> held) = (w.Hangs, w.Held);
        nodes.Clear(); hangs.Clear();
        try
        {
            for (int k = 0; k < nodes.Length; k++)
            {
                NodeDef n = m.Nodes[k];
                ref ClothNode to = ref nodes[k];
                (to.Turn, to.Place, to.Swings) = (n.Orientation, n.Position, n.Kind == NodeKind.Dangly);
                if (n.Mesh is not { } mesh) continue;
                to.Drawn = mesh.Render && mesh.Indices.Length != 0;   // (what DrawRecipe.InternDynamic asks)
                (to.Places, to.Uv) = (SkinMany.In(mesh.Positions.Span), SkinMany.In(mesh.Uv[0].Span));
                if (n.Dangly is not { } d) continue;
                var hang = new ClothHang { Node = k, Displacement = d.Displacement, Tightness = d.Tightness, Period = d.Period, Constraints = SkinMany.In(d.Constraints.Span) };
                if (n.Rig is { } rig) (hang.Rigged, hang.Rig) = (1, RigOf(rig, held));
                hangs.Add(hang);
            }
            fixed (ClothNode* nodesAt = nodes) fixed (ClothHang* hangsAt = CollectionsMarshal.AsSpan(hangs))
                cxrs_cloths_state(_cloths, model, new SkinMany { At = nodesAt, N = nodes.Length }, new SkinMany { At = hangsAt, N = hangs.Count });
        }
        finally { foreach (GCHandle h in held) h.Free(); held.Clear(); }
    }

    /// <summary>What a model is stated with, kept for the next. A rig's numbers are held only until the call comes back; the rest is the model's own,
    /// which does not move.</summary>
    private sealed class ClothWords { internal ClothNode[] Nodes = new ClothNode[64]; internal readonly List<ClothHang> Hangs = []; internal readonly List<GCHandle> Held = []; }
    private static readonly ClothWords _clothWords = new();

    private static ClothRig RigOf(DanglyRig r, List<GCHandle> held)
    {
        var to = new ClothRig
        {
            Class = r.Class, Shear = r.Shear, Strand = r.Strand, Skinned = r.Skin != null, Columns = r.Columns, Segments = r.Segments, Omega = r.Omega, Zeta = r.Zeta, Air = r.Air, Cone = r.Cone, Arm = r.Arm,
            RestDown = r.RestDown, Hang = r.Hang, Rest = Hold(r.JointRest), Parent = Hold(r.JointParent), Cap = Hold(r.JointCap), DragDiag = Hold(r.DragDiag), DragOff = Hold(r.DragOff), BoneJoint = Hold(r.BoneJoint), Sheet = Hold(r.Sheet),
        };
        if (r.Skin is { } s) (to.Weights, to.Bones) = (SkinMany.In(s.Weights.Span), SkinMany.In(s.BoneIndices.Span));
        return to;

        SkinMany Hold<T>(T[] of) where T : unmanaged
        {
            var h = GCHandle.Alloc(of, GCHandleType.Pinned);
            held.Add(h);
            return new SkinMany { At = (void*)h.AddrOfPinnedObject(), N = of.Length };
        }
    }

    // ---- what comes of it ----

    private sealed class ClothSaidState { internal bool NoSkinRange, NoBoneRange, NoRange, RangeTaken, Audited; internal int Refused, SkinRanges, BoneRanges; internal volatile bool Lost; }
    private static readonly ClothSaidState _clothSaid = new();

    /// <summary>Takes and gives back what a part with vertices of its own is drawn from, in the order it was asked for.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void HearCloths()
    {
        for (int k = 0; k < _clothView->ToldN; k++)
        {
            ClothTold t = _clothView->Told[k];
            if (t.What == ClothSays.Take) TakeRange(t.Part, t.Form);
            else if (t.What == ClothSays.Drop) DropRange(in t);
        }
        cxrs_cloths_heard(_cloths);
    }

    /// <summary>Give a part its own arena range and its own recipe, so that the record feed draws the vertices that are its own. The key is the part's
    /// index through splitmix, which cannot be another mesh's content key in practice and, if it ever were, would share a static range: visible, never
    /// corrupt.</summary>
    private static void TakeRange(int part, uint form)
    {
        ModelDef? m = SceneDb.PartModel[part];
        int node = SceneDb.PartNode[part], range = -1, recipe = -1;
        bool meant = m != null && (uint)node < (uint)m.Nodes.Length && m.Nodes[node].Mesh != null;
        if (meant)
        {
            range = MeshArena.AcquireDynamic(m!.Nodes[node].Mesh!, RustHost.P18DbAnimDynSplitMix64(0x44594e41_00000000UL | (uint)part));
            if (range >= 0) recipe = DrawRecipe.InternDynamic(m, node, range, SceneDb.PartMtrOverride[part], SceneDb.PartMtr[part]);
            if (range >= 0 && recipe < 0) MeshArena.Release(range);
            if (recipe < 0) SayNoRange(range < 0);
        }
        RecipeId id = recipe < 0 ? default : DrawRecipe.IdOf(recipe);
        bool taken = recipe < 0 ? cxrs_cloths_ranged(_cloths, part, form, -1, -1, 0) != 0 : cxrs_cloths_ranged(_cloths, part, form, range, id.Slot, id.Gen) != 0;
        if (recipe < 0) return;
        if (!taken) { DrawRecipe.RetireDynamic(id); return; }   // (the part let go of it before anybody heard that it wanted one)
        _clothSaid.RangeTaken = true;
        DrawRecipe.Assign(part, recipe);
    }

    private static void SayNoRange(bool arena)
    {
        if (_clothSaid.Refused++ != 0) return;
        _log?.Always($"DbAnim: the {(arena ? "mesh arena refused a per-instance range" : "draw-recipe table refused a per-instance recipe")} -- this dangly/animmesh part "
                   + "draws its REST frame (it will not move). Counted on [dbanim].");
    }

    /// <summary>A part's range and recipe go back. The recipe pins a <see cref="ModelDef"/>, and the table is a bump allocator, so leaking one per cloak
    /// swap ends with every dangly part on rest geometry. Rust marked a part that lives on and still named it.</summary>
    private static void DropRange(in ClothTold t)
    {
        var id = new RecipeId(t.Got.Recipe, t.Got.RecipeGen);
        if (DrawRecipe.Draws(t.Part, id)) DrawRecipe.Assign(t.Part, -1);
        DrawRecipe.RetireDynamic(id);
    }

    /// <summary>Says once what a part could not have.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void SayStock()
    {
        if (Rose(_clothView->NoSkinRange, ref _clothSaid.SkinRanges) && !_clothSaid.NoSkinRange)
        {
            _clothSaid.NoSkinRange = true;
            _log?.Always("DbAnim: a rigged dangly node's mesh holds no SKINNED arena range, so its bones "
                       + "cannot reach the vertex stage -- those parts move the STOCK way instead. Counted "
                       + "on [dbanim] as dangly-noskinrange.");
        }
        if (Rose(_clothView->NoBoneRange, ref _clothSaid.BoneRanges) && !_clothSaid.NoBoneRange)
        {
            _clothSaid.NoBoneRange = true;
            _log?.Always("DbAnim: the renderer's bone stage refused a range for a rigged dangly part -- "
                       + "those parts move the STOCK way instead. Counted on [dbanim] as "
                       + "dangly-nobonerange.");
        }
    }

    /// <summary>Is there more of it than there was when this was last asked? A count that began anew did not rise.</summary>
    private static bool Rose(int n, ref int was)
    {
        bool rose = n > was;
        was = n;
        return rose;
    }

    /// <summary>Lets go of what every part of <paramref name="obj"/> swings by (object retirement, a tree change, an LOD swap): the part records are
    /// about to be re-tenanted or freed.</summary>
    private static void DanglyForget(DbId obj)
    {
        if (obj.IsNull) return;
        int i = obj.Index;
        if (SceneDb.ObjPartCount[i] <= 0) return;
        cxrs_cloths_gone(_stepper, SceneDb.ObjPartFirst[i], SceneDb.ObjPartCount[i]);
        if (_clothView->ToldN != 0) HearCloths();
    }

    /// <summary>A part record is being re-tenanted (<c>DbFeed.InitPart</c>), possibly while still seated: what it swung by was the old tenant's.</summary>
    internal static void DanglyPartRecycled(int p)
    {
        cxrs_cloths_recycled(_stepper, p);
        if (_clothView->ToldN != 0) HearCloths();
    }

    /// <summary>The renderer's context-loss slot: every bone range is to go back. Nothing is done here: this runs on the render thread, and they are the
    /// game thread's.</summary>
    internal static void DanglyBonesContextLost() => _clothSaid.Lost = true;

    /// <summary>End of the scene walk: what the walk had to say is said, and a lost device's bone ranges go back.</summary>
    private static void DanglyDrain()
    {
        if (_clothView->NoSkinRange != _clothSaid.SkinRanges || _clothView->NoBoneRange != _clothSaid.BoneRanges) SayStock();
        DynAudit();
        if (_clothSaid.Lost) CellsLost();
    }

    private static void CellsLost()
    {
        _clothSaid.Lost = false;
        cxrs_cloths_lose(_stepper);
    }

    /// <summary>Said once, at the end of the first period that produced dynamic vertices no part ever drew: the buffers are computed and the parts draw
    /// their rest geometry, which is a visible difference and not an error this code can fix on its own.</summary>
    private static void DynAudit()
    {
        if (_clothView->Produced == 0 || _clothSaid.RangeTaken || _clothSaid.Audited) return;
        _clothSaid.Audited = true;
        _log?.Always("DbAnim: dynamic vertex buffers (dangly/animmesh) are being produced but no part ever took "
                   + "a private arena range for them -- those parts are drawing their REST geometry "
                   + "(Db/DbPose.LAYOUT.md).");
    }

    // ---- what others ask of it ----

    /// <summary>The pose slack a rigged dangly part's caster sphere needs: its rig's reach, which is how far
    /// from the rest pose the solver may take it. 0 for a part with no bone range.</summary>
    internal static float DanglyCasterSlack(int part) => (uint)part < (uint)SceneDb.MaxParts ? _clothView->Reaches[part] : 0f;

    /// <summary>The engine's <c>AnimMeshHitCheck</c>: every face of <paramref name="part"/> against its MORPHED
    /// positions (rest until a morph runs), the plane re-derived per face, <paramref name="to"/> shortened to the
    /// nearest hit. A GUI scrollbar's thumb is a morph-stretched sliver, so its rest faces are not its shape.</summary>
    public static bool CastMorphed(int part, MeshDef mesh, Vector3 from, ref Vector3 to)
    {
        Vector3* at;
        int n = cxrs_cloths_form(_cloths, part, &at);
        Lent<Vector3> now = new(at, n);
        bool own = n != 0 && n == mesh.Positions.Length, hit = false;
        foreach (FaceDef f in mesh.Faces)
            hit |= own ? HitTest.PolyHit(now[f.V0], now[f.V1], now[f.V2], from, ref to)
                       : HitTest.PolyHit(mesh.Positions[f.V0], mesh.Positions[f.V1], mesh.Positions[f.V2], from, ref to);
        return hit;
    }

    /// <summary>The period's dangly clause: the dispatch's own CPU time, what moved by motion, and what was
    /// refused.</summary>
    private static string DanglyPeriod(int frames)
    {
        ClothView* v = _clothView;
        float ms = frames > 0 ? (float)(v->Ticks * 1000.0 / System.Diagnostics.Stopwatch.Frequency / frames) : 0f;
        string s = $"dangly {ms:F2} ms/frame, {v->Parts} part(s): sway {v->Swaying}, jiggle {v->Jiggling}, "
                 + $"swing {v->Swinging}, stock {v->Stocked}/{v->Verts} vert(s), rest {v->Resting}, "
                 + $"settled {v->Settled}, posed {v->Posed} | {v->Cells} bone range(s), {v->CellsHigh} peak";
        if (v->NoSkinRange != 0) s += $", {v->NoSkinRange} dangly-noskinrange (moving the STOCK way)";
        if (v->NoBoneRange != 0) s += $", {v->NoBoneRange} dangly-nobonerange (moving the STOCK way)";
        if (v->Gathers != 0 || v->WallParts != 0)
        {
            double gather = v->GatherTicks * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
            s += $" | walls: {(frames > 0 ? v->WallParts / frames : 0)} part(s)/frame held clear, {v->Gathers} "
               + $"gather(s) {gather:F2} ms, {(v->Gathers > 0 ? v->Gathered / v->Gathers : 0)} face(s) each";
            if (v->WallDropped != 0) s += $", {v->WallDropped} face(s) or pair(s) past a cap";
            if (v->WallTruncated != 0) s += $", {v->WallTruncated} mesh query(s) TRUNCATED";
        }
        if (v->Strands != 0)
        {
            s += $" | strands: {(frames > 0 ? v->Strands / frames : 0)} part(s)/frame, {v->Capsules / v->Strands} body capsule(s) each"
               + (v->BodiesKept > 0 ? $" ({v->BodiesKept} cached)" : "");
            if (v->CapsulesDropped != 0) s += $", {v->CapsulesDropped} body part(s) past the {DanglyRig.MaxCapsules} cap";
        }
        if (_steps.Head->CloaksSwung != 0) s += $" | {(frames > 0 ? (float)_steps.Head->CloaksSwung / frames : 0f):F1} cloak(s)/frame swing";
        _steps.Head->CloaksSwung = 0;
        (v->Parts, v->Verts, v->Swaying, v->Jiggling, v->Swinging, v->Stocked, v->Resting, v->Settled, v->Posed) = (0, 0, 0, 0, 0, 0, 0, 0, 0);
        (v->NoSkinRange, v->NoBoneRange, v->WallParts, v->Gathers, v->Gathered, v->WallDropped, v->WallTruncated) = (0, 0, 0, 0, 0, 0, 0);
        (v->Strands, v->Capsules, v->CapsulesDropped, v->BodiesKept, v->Ticks, v->GatherTicks) = (0, 0, 0, 0, 0, 0);
        return s;
    }

    // ---- what the renderer is told of a part's vertices, for its checks ----

    /// <summary>The vertices a part is still drawn with are <paramref name="was"/>.</summary>
    internal static void NoteDanglyPrev(int part, ReadOnlySpan<Vector3> was)
    {
        AlloyRenderer.ClothMoment(_clothView);
        fixed (Vector3* at = was) cxrs_cloths_note_was(_stepper, part, new SkinMany { At = at, N = was.Length });
    }

    /// <summary>...and moved by <paramref name="far"/> at most, where more than <paramref name="still"/> counts.</summary>
    internal static bool NoteDanglyMoved(int part, float far, float still)
    {
        AlloyRenderer.ClothMoment(_clothView);
        _clothView->Still = still;
        return cxrs_cloths_note_moved(_stepper, part, far) != 0;
    }
}
