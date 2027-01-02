using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Which bone moves which vertex, whose half in Rust is <c>cx_core::alloy::db::skins</c>: the 64-bone matrices a skinned part is drawn with,
/// where its bones were found, and what a creature wears sewn together. What the engine does instead is <c>RenderSkinned</c> @0x482c70,
/// <c>GatherBones</c> @0x482b10 and the matrix half of <c>ExecuteSkinGPU</c> @0x482800. Buffer layout: <c>Db/DbPose.LAYOUT.md</c>.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Bone slots a palette addresses: the renderer's own stride, not a second copy of it.</summary>
    private const int BoneCount = AlloyRenderer.BoneCount;

    /// <summary>A bone's name: another number for another spelling, and the one all have in common who differ in case alone. Both 0 for none.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SkinName { public uint Spelt, Same; }

    /// <summary>So many of something, where they lie.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SkinMany
    {
        public void* At;
        public int N;

        public readonly ReadOnlySpan<T> Of<T>() where T : unmanaged => new(At, N);

        /// <summary>Values that do not move; whoever is handed this knows how long they are kept.</summary>
        public static SkinMany In<T>(ReadOnlySpan<T> v) where T : unmanaged => new() { At = Unsafe.AsPointer(ref MemoryMarshal.GetReference(v)), N = v.Length };
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinNode { public int Parent; public SkinName Name; public float Scale; public Quaternion Turn; public Vector3 Place; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinFound { public uint Same; public int Node; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinMesh { public SkinMany Places, Normals, Tangents, Weights, Bones; }

    /// <summary>A bind that a file may leave out.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SkinStated { public int There; public Matrix4x4 Bind; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinIn { public int Node, ByNode; public SkinMany Nodes, Names, Turns, Places, Binds; public int Drawn; public SkinMesh Mesh; }

    /// <summary>A model whose bones are to be stated: that of <see cref="Part"/>, or of <see cref="Obj"/> when that is below 0.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SkinNeed { public uint Model; public int Part, Obj; }

    private enum SkinSays { Nothing, Unsewn, Lost, NoSlot, Sewn, ManyParts, ManyVertices, Unread }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinTold { public SkinSays What; public int Part, Obj; public uint Name; public int Healed, Pairs, Gaps, Lines, Edges; public float Angle; }

    /// <summary>A piece that came of sewing, whose numbers are good until it is answered; those it has none of are the model's.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct SkinPiece { public int Part, Held; public SkinMany Normals, Tangents, Weights, Bones, Names, Binds; }

    [StructLayout(LayoutKind.Sequential)]
    private struct SkinView
    {
        /// <summary>By object, how often its tree was made anew.</summary>
        public int* Trees;
        public SkinTold* Told;
        public SkinPiece* Sewn;
        public int ToldN, SewnN;
        /// <summary>How long a frame may sew once it has sewn somebody.</summary>
        public long BudgetNs;
        public int Palettes, NoBind, NoSlot, LostSaid, SewnSaid, NoSlotSaid;
        public long Named, Lost, Creatures, Vertices, Refused, Deferred;
        /// <summary>No stage worker may be reading the palettes.</summary>
        public bool Quiet;
        public byte Pad0, Pad1, Pad2, Pad3, Pad4, Pad5, Pad6;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_skins_new(SkinView** view, int* layout, int n);
    [DllImport("cxrs")] private static extern void cxrs_skins_state(IntPtr s, uint model, SkinMany nodes, SkinMany found, SkinMany skins);
    [DllImport("cxrs")] private static extern void cxrs_skins_forget(IntPtr s, uint model);
    [DllImport("cxrs")] private static extern int cxrs_skins_ask(IntPtr t, int part, BonePalette* to, SkinNeed* need);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_skins_heard(IntPtr s);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_skins_tree(IntPtr s, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_skins_unsew(IntPtr s, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_skins_bare(IntPtr t, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_skins_bone_at(IntPtr s, int part, int slot, Matrix4x4* bind);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_sew_due(IntPtr t, DbId obj);

    private static IntPtr OpenSkins(out SkinView* view)
    {
        SkinName a; SkinNode n; SkinFound f; SkinMany m; SkinMesh h; SkinStated d; SkinIn i; SkinNeed e; SkinTold t; SkinPiece p; SkinView v;
        ReadOnlySpan<int> layout =
        [
            sizeof(SkinName), Lies(&a, &a.Spelt), Lies(&a, &a.Same),
            sizeof(SkinNode), Lies(&n, &n.Parent), Lies(&n, &n.Name), Lies(&n, &n.Scale), Lies(&n, &n.Turn), Lies(&n, &n.Place),
            sizeof(SkinFound), Lies(&f, &f.Same), Lies(&f, &f.Node),
            sizeof(SkinMany), Lies(&m, &m.At), Lies(&m, &m.N),
            sizeof(SkinMesh), Lies(&h, &h.Places), Lies(&h, &h.Normals), Lies(&h, &h.Tangents), Lies(&h, &h.Weights), Lies(&h, &h.Bones),
            sizeof(SkinStated), Lies(&d, &d.There), Lies(&d, &d.Bind),
            sizeof(SkinIn), Lies(&i, &i.Node), Lies(&i, &i.ByNode), Lies(&i, &i.Nodes), Lies(&i, &i.Names), Lies(&i, &i.Turns), Lies(&i, &i.Places), Lies(&i, &i.Binds), Lies(&i, &i.Drawn),
            Lies(&i, &i.Mesh),
            sizeof(SkinNeed), Lies(&e, &e.Model), Lies(&e, &e.Part), Lies(&e, &e.Obj),
            sizeof(SkinTold), Lies(&t, &t.What), Lies(&t, &t.Part), Lies(&t, &t.Obj), Lies(&t, &t.Name), Lies(&t, &t.Healed), Lies(&t, &t.Pairs), Lies(&t, &t.Gaps), Lies(&t, &t.Lines),
            Lies(&t, &t.Edges), Lies(&t, &t.Angle),
            sizeof(SkinPiece), Lies(&p, &p.Part), Lies(&p, &p.Held), Lies(&p, &p.Normals), Lies(&p, &p.Tangents), Lies(&p, &p.Weights), Lies(&p, &p.Bones), Lies(&p, &p.Names), Lies(&p, &p.Binds),
            sizeof(SkinView), Lies(&v, &v.Trees), Lies(&v, &v.Told), Lies(&v, &v.Sewn), Lies(&v, &v.ToldN), Lies(&v, &v.SewnN), Lies(&v, &v.BudgetNs), Lies(&v, &v.Palettes), Lies(&v, &v.NoBind),
            Lies(&v, &v.NoSlot), Lies(&v, &v.LostSaid), Lies(&v, &v.SewnSaid), Lies(&v, &v.NoSlotSaid), Lies(&v, &v.Named), Lies(&v, &v.Lost), Lies(&v, &v.Creatures), Lies(&v, &v.Vertices),
            Lies(&v, &v.Refused), Lies(&v, &v.Deferred), Lies(&v, &v.Quiet), Lies(&v, &v.Pad0),
            sizeof(BonePalette),
        ];
        static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
        SkinView* at = null;
        IntPtr made;
        fixed (int* l = layout) made = cxrs_skins_new(&at, l, layout.Length);
        if (made == IntPtr.Zero) throw new InvalidOperationException("the skins' structs are not Rust's");
        view = at;
        return made;
    }

    // counted there, and said and begun anew by the period's line
    private static ref int _skinned => ref _skinView->Palettes;
    private static ref int _skinNoBind => ref _skinView->NoBind;
    private static ref int _skinNoSlot => ref _skinView->NoSlot;

    // ---- what a model says of its bones ----

    /// <summary>States the bones and the cloth of the model that is asked for, once for as long as it has its row.</summary>
    private static void StateBones(SkinNeed need)
    {
        ModelDef? m = need.Part >= 0 ? SceneDb.PartModel[need.Part] : SceneDb.ObjModel[need.Obj];
        if (m == null || m.EmitterRow != need.Model) return;
        StateCloth(m, need.Model);
        var nodes = new SkinNode[m.Nodes.Length];
        int skinned = 0, names = 0, binds = 0;
        for (int k = 0; k < nodes.Length; k++)
        {
            NodeDef n = m.Nodes[k];
            nodes[k] = new SkinNode { Parent = n.Parent, Name = BoneNameOf(n.Name), Scale = n.Scale, Turn = n.Orientation, Place = n.Position };
            if (n.Skin is not { } s) continue;
            (skinned, names, binds) = (skinned + 1, names + s.BoneNames.Length, binds + s.SlotBind.Length);
        }
        var found = new SkinFound[m.NodeByName.Count];
        int at = 0;
        foreach ((string name, int node) in m.NodeByName) found[at++] = new SkinFound { Same = BoneNameOf(name).Same, Node = node };
        var skins = new SkinIn[skinned];
        var named = new SkinName[names];
        var stated = new SkinStated[binds];
        // these three are read before the call comes back; what the skins themselves name is the model's own, which does not move
        fixed (SkinNode* nodesAt = nodes) fixed (SkinFound* foundAt = found) fixed (SkinIn* skinsAt = skins) fixed (SkinName* namedAt = named) fixed (SkinStated* statedAt = stated)
        {
            (skinned, names, binds) = (0, 0, 0);
            for (int k = 0; k < nodes.Length; k++)
            {
                if (m.Nodes[k].Skin is not { } s) continue;
                ref SkinIn to = ref skins[skinned++];
                (to.Node, to.ByNode) = (k, s.BoneNodesAreMap ? 1 : 0);
                (to.Nodes, to.Turns, to.Places) = (SkinMany.In(s.BoneNodes.Span), SkinMany.In(s.BindRotation.Span), SkinMany.In(s.BindTranslation.Span));
                (to.Names, to.Binds) = (new SkinMany { At = namedAt + names, N = s.BoneNames.Length }, new SkinMany { At = statedAt + binds, N = s.SlotBind.Length });
                foreach (string name in s.BoneNames) named[names++] = BoneNameOf(name);
                foreach (Matrix4x4? bind in s.SlotBind) stated[binds++] = new SkinStated { There = bind.HasValue ? 1 : 0, Bind = bind.GetValueOrDefault() };
                if (m.Nodes[k].Mesh is not { } mesh) continue;
                to.Drawn = 1;
                to.Mesh = new SkinMesh
                {
                    Places = SkinMany.In(mesh.Positions.Span), Normals = SkinMany.In(mesh.Normals.Span), Tangents = SkinMany.In(mesh.Tangents.Span),
                    Weights = SkinMany.In(s.Weights.Span), Bones = SkinMany.In(s.BoneIndices.Span),
                };
            }
            cxrs_skins_state(_skins, need.Model, new SkinMany { At = nodesAt, N = nodes.Length }, new SkinMany { At = foundAt, N = found.Length }, new SkinMany { At = skinsAt, N = skins.Length });
        }
    }

    /// <summary>What a model says of its bones and its cloth is not what it said before: a model never changes once it was read, but for those that a check makes.</summary>
    internal static void BonesForgotten(uint model)
    {
        cxrs_skins_forget(_skins, model);
        cxrs_cloths_forget(_cloths, model);
    }

    // ---- what comes of it ----

    /// <summary>Works off what there is to be said and given back.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void HearSkins()
    {
        for (int k = 0; k < _skinView->ToldN; k++)
        {
            SkinTold t = _skinView->Told[k];
            switch (t.What)
            {
                case SkinSays.Unsewn: StitchGive(t.Part); break;
                case SkinSays.Lost: SayLost(t.Part, t.Name); break;
                case SkinSays.NoSlot:
                    _log?.Always("DbAnim: the renderer's bone stage refused a slot -- this skinmesh draws RIGID (its bind pose). Counted on [dbanim] as skin-noslot.");
                    break;
                case SkinSays.Sewn: SaySewn(in t); break;
                case SkinSays.ManyParts: SayUnsewn($"more than {MaxStitchParts} skinned parts"); break;
                case SkinSays.ManyVertices: SayUnsewn($"more than {MaxStitchVerts} skinned vertices"); break;
                case SkinSays.Unread: SayUnsewn($"part {t.Part} (\"{PartTree.NameOf(t.Part)}\") cannot be read in the rest pose"); break;
            }
        }
        cxrs_skins_heard(_skins);
    }

    /// <summary>Release a part's bone slot when its part record is re-tenanted (<see cref="DbFeed.InitPart"/>).</summary>
    internal static void UnskinPart(int p) => Unskin(p);

    /// <summary>Release a part's bone slot (disabled, merged away, or its object retiring), and with it the
    /// bone table solved for the tree it was seated in -- which a re-tenanted part index no longer has.</summary>
    private static void Unskin(int p) => cxrs_skins_bare(_stepper, p);

    /// <summary>The API's body: one part's palette into a caller's buffer (<c>64 * 16</c> floats). Used by the
    /// self-checks and by any consumer that wants the matrices without the stage. A model is asked for once a call, whether it is stated or not.</summary>
    private static bool SkinSolve(int part, BonePalette* dst)
    {
        SkinNeed need;
        int has;
        while ((has = cxrs_skins_ask(_stepper, part, dst, &need)) < 0) StateBones(need);
        if (_skinView->ToldN != 0) HearSkins();
        return has != 0;
    }

    /// <summary>The session's skin line starts from no palettes, refusals, lost bones or stitches.</summary>
    internal static void SessionBegins()
    {
        SkinView* v = _skinView;
        (v->Palettes, v->NoBind, v->NoSlot, v->NoSlotSaid, v->Named, v->Lost, v->LostSaid) = (0, 0, 0, 0, 0, 0, 0);
        (v->Creatures, v->Vertices, v->Refused, v->SewnSaid) = (0, 0, 0, 0);
    }

    /// <summary>True when every count <see cref="SessionBegins"/> zeroes is zero, the ones the skin line leaves out too.</summary>
    internal static bool SessionCountsClear =>
        (_skinned | _skinNoBind | _skinNoSlot | _skinView->NoSlotSaid | _skinView->LostSaid | _skinView->SewnSaid) == 0
        && (_skinView->Named | _skinView->Lost | _skinView->Creatures | _skinView->Vertices | _skinView->Refused) == 0;

    /// <summary>The skin layer's period numbers.</summary>
    internal static string SkinPeriod()
        => $"{_skinned} palette(s)"
         + SkinNamePeriod()
         + StitchPeriod()
         + (_skinNoBind == 0 ? "" : $", {_skinNoBind} REFUSED (no bind pose)")
         + (_skinNoSlot == 0 ? "" : $", {_skinNoSlot} skin-noslot");
}
