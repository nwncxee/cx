using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary>A recipe as whoever keeps one past the call names it: its slot and which hand-out of the slot. The default is none.
/// A part's own recipe (<see cref="SceneDb.PartRecipe"/>) is the bare slot, because a slot a part names is never handed on.</summary>
internal readonly record struct RecipeId
{
    private readonly int _at;
    private readonly uint _gen;
    internal RecipeId(int slot, uint gen) { _at = slot + 1; _gen = gen; }
    internal int Slot => _at - 1;
    internal uint Gen => _gen;
    internal bool IsNull => _at <= 0;
}

/// <summary>The recipe table as Rust keeps it (<c>cx_core::alloy::db::recipes</c>): its columns, read in place, and the calls that
/// move them. What is left here beside them are the objects a recipe refers to.</summary>
internal static unsafe partial class DrawRecipe
{
    /// <summary>The table's numbers. C# counts in it what it alone sees: <see cref="Reclassified"/> and
    /// <see cref="ContentSerial"/> of a refill.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Head
    {
        public int Count, High, Cap, Spilled, Retired, RetiredInUse, DoubleRetire, Reclassified, ContentSerial, TexWaits, RangeWaits, Refused, Wants,
            Nodes, NodesWithMaterial, MovedNamed, MovedMore;
        /// <summary><see cref="MovedMost"/> of them.</summary>
        public int Moved;
    }

    /// <summary>Recipes a reclassification names.</summary>
    private const int MovedMost = 256;

    /// <summary>Where each column is.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Head* Head;
        public uint* Gen;
        public bool* Held, Awaits;
        public byte* Class, Src, Dst;
        public Said* Said;
        public byte* Faces;
        public RecipeFlag* Flags;
        public int* Node, Feat, Slots, Content, Row, Range;
        public float* Radius;
        /// <summary>Four a recipe.</summary>
        public float* FeatF;
        public TexId* Textures;
        public ParamRow* Params;
        public Vector4* Ambient, Diffuse;
        public Vector3* Centre;
        public Box* Bounds;
    }

    /// <summary>What a recipe's material and mesh say, apart from its diffuse, and whose it is.</summary>
    [Flags]
    private enum Said : byte
    {
        None = 0,
        /// <summary><c>renderhint additive</c>.</summary>
        Additive = 1 << 0,
        /// <summary>The material DECLARES water (<see cref="DeclaredWater"/>): the model's half of the engine's water test.</summary>
        Water = 1 << 1,
        /// <summary><c>NWN_ALPHA_MODE 2</c>: drawn through alpha to coverage instead of blended.</summary>
        Coverage = 1 << 2,
        /// <summary>The engine blends the alpha the material's own stage writes (<see cref="StageBlends"/>).</summary>
        StageBlends = 1 << 3,
        /// <summary><c>transparencyhint</c>.</summary>
        Hinted = 1 << 4,
        /// <summary>It draws a mesh of its model: a merged proxy does not, and its class is never asked again.</summary>
        Meshed = 1 << 5,
        /// <summary>One part's own (<see cref="InternDynamic"/>).</summary>
        Dynamic = 1 << 6,
        /// <summary>Its material is the part's, not the model's.</summary>
        Overridden = 1 << 7,
    }

    /// <summary>One number for each texture slot of a recipe.</summary>
    [System.Runtime.CompilerServices.InlineArray(TexSlots)]
    private struct Textures { private TexId _first; }

    /// <summary>A recipe's material as it is worked out here: what Rust files it by.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Terms
    {
        public Vector4 Ambient, Diffuse, FeatF;
        public ParamRow Params;
        public int Feat, Content, Row, Slots;
        public Textures Textures;
        /// <summary>The texture slots that wait for their image, a bit each.</summary>
        public ushort Waits;
        public RecipeFlag Flags;
        public Said Said;
        public byte Faces;
        /// <summary>The full registry refused one of the textures.</summary>
        public bool Refused;
        public byte Src;
    }

    /// <summary>The terms a material that came late moves.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Late
    {
        public int Content;
        public Said Said;
        public byte Faces;
        public ushort Pad;
    }

    /// <summary>Where a mesh lies in its model.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Place
    {
        public Vector3 Centre;
        public float Radius;
        public Box Box;
    }

    /// <summary>What a recipe that went held: it is given back here.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Gone
    {
        public int Row, Range;
        public Textures Textures;
    }

    /// <summary>The draw seats' columns, for <see cref="Audit"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Seats
    {
        public int* PartOf, RecipeOf;
        public float* Feat;
        public nint Count;
    }

    /// <summary>What a request to go came to.</summary>
    private enum Went { Ignored, NotHeld, Orphaned, Now }

    [DllImport("cxrs")]
    private static extern IntPtr cxrs_recipes_new(View* view, int* layout, int n);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_cap(IntPtr t, int cap);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_reset_counts(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_find(IntPtr t, uint model, int nodeKey, char* text, int len);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_find_overridden(IntPtr t, uint model, int nodeKey);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_take(IntPtr t, uint model, int nodeKey, char* text, int len, int dynamic);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_ask_with(IntPtr t, int r, char* text, int len);
    [DllImport("cxrs")]
    private static extern void cxrs_recipes_fill(IntPtr t, int r, Terms* terms, char* under, int len, int routes);
    [DllImport("cxrs")]
    private static extern void cxrs_recipes_fill_like(IntPtr t, int r, int like, Terms* terms);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_place(IntPtr t, int r, Place* at, int range);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_range(IntPtr t, int r, int range, int wait);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_row(IntPtr t, int r, int row);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_range_waits(IntPtr t, uint* to, int len);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_give(IntPtr t, int r, int s, TexId id, int waits);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_refused_next(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_forget_refusal(IntPtr t, int r);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_look(IntPtr t, int r, Late* late, int routes, int noted);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern StandIn cxrs_recipes_stand_in(int comes, byte cls, RecipeFlag flags, int env);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_landed(IntPtr t, int* slots, int len, int routes);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_moved_none(IntPtr t);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_under(IntPtr t, char* text, int len, int* to, int room);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_want(IntPtr t, int* feat);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_textures_landed(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_strip(IntPtr t, int r, Gone* gone);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern Went cxrs_recipes_retire(IntPtr t, int r, Gone* gone);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern Went cxrs_recipes_retire_dynamic(IntPtr t, int r, uint gen, Gone* gone);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_assign(IntPtr t, int was, int to);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_let_go(IntPtr t, int r, Gone* gone);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_of_model(IntPtr t, uint model, int from);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_recipes_pump(IntPtr t);
    [DllImport("cxrs")]
    private static extern long cxrs_recipes_audit(IntPtr t, IntPtr rows, Seats* seats);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_audited(int k, byte** name, int* len);
    [DllImport("cxrs"), SuppressGCTransition]
    private static extern int cxrs_recipes_users(IntPtr t, int r);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_list(IntPtr t, Listed which, int at, int* to, int len);
    [DllImport("cxrs")]
    private static extern int cxrs_recipes_name(IntPtr t, int at, int ofRecipe, char* to, int len);
    [DllImport("cxrs")]
    private static extern IntPtr cxrs_recipes_set_aside(IntPtr t, IntPtr had);
    [DllImport("cxrs")]
    private static extern void cxrs_recipes_put_for_check(IntPtr t, int r, RecipeFlag flags, int feat, int row);
    [DllImport("cxrs")]
    private static extern void cxrs_recipes_refuse_for_check(IntPtr t, int r, uint gen);

    /// <summary>A list a check reads in its order.</summary>
    private enum Listed { TexWaits, Refused, UnderDiffuse, Orphans }

    /// <summary>The table, there for as long as the process is.</summary>
    private static readonly IntPtr _table = Open(out _view);
    private static readonly View _view;
    /// <summary>The table, for another of Rust's that reads its columns.</summary>
    internal static IntPtr Table => _table;

    private static IntPtr Open(out View view)
    {
        View w; Head h; Terms m; Late l; Place p; Gone g; Seats s;
        ReadOnlySpan<int> layout =
        [
            sizeof(View), At(&w, &w.Gen), At(&w, &w.Held), At(&w, &w.Awaits), At(&w, &w.Class), At(&w, &w.Src), At(&w, &w.Dst), At(&w, &w.Said),
            At(&w, &w.Faces), At(&w, &w.Flags), At(&w, &w.Node), At(&w, &w.Feat), At(&w, &w.Slots), At(&w, &w.Content), At(&w, &w.Row),
            At(&w, &w.Range), At(&w, &w.Radius), At(&w, &w.FeatF), At(&w, &w.Textures), At(&w, &w.Params), At(&w, &w.Ambient), At(&w, &w.Diffuse),
            At(&w, &w.Centre), At(&w, &w.Bounds),
            sizeof(Head) + (MovedMost - 1) * sizeof(int), At(&h, &h.High), At(&h, &h.Cap), At(&h, &h.Spilled), At(&h, &h.Retired),
            At(&h, &h.RetiredInUse), At(&h, &h.DoubleRetire), At(&h, &h.Reclassified), At(&h, &h.ContentSerial), At(&h, &h.TexWaits),
            At(&h, &h.RangeWaits), At(&h, &h.Refused), At(&h, &h.Wants), At(&h, &h.Nodes), At(&h, &h.NodesWithMaterial), At(&h, &h.MovedNamed),
            At(&h, &h.MovedMore), At(&h, &h.Moved),
            sizeof(Terms), At(&m, &m.Diffuse), At(&m, &m.FeatF), At(&m, &m.Params), At(&m, &m.Feat), At(&m, &m.Content), At(&m, &m.Row),
            At(&m, &m.Slots), At(&m, &m.Textures), At(&m, &m.Waits), At(&m, &m.Flags), At(&m, &m.Said), At(&m, &m.Faces), At(&m, &m.Refused),
            At(&m, &m.Src),
            sizeof(Late), At(&l, &l.Said), At(&l, &l.Faces),
            sizeof(Place), At(&p, &p.Radius), At(&p, &p.Box),
            sizeof(Gone), At(&g, &g.Range), At(&g, &g.Textures),
            sizeof(Seats), At(&s, &s.RecipeOf), At(&s, &s.Feat), At(&s, &s.Count),
        ];
        IntPtr t;
        fixed (View* v = &view) fixed (int* at = layout) t = cxrs_recipes_new(v, at, layout.Length);
        return t != IntPtr.Zero ? t : throw new InvalidOperationException("the recipe table's structs are not Rust's");
    }

    private static readonly Head* _head = _view.Head;
    private static readonly Lent<uint> _gen = new(_view.Gen, Max);
    private static readonly Lent<bool> _held = new(_view.Held, Max), _awaits = new(_view.Awaits, Max);
    private static readonly Lent<byte> _cls = new(_view.Class, Max), _src = new(_view.Src, Max), _dst = new(_view.Dst, Max), _faces = new(_view.Faces, Max);
    private static readonly Lent<Said> _said = new(_view.Said, Max);
    private static readonly Lent<RecipeFlag> _flags = new(_view.Flags, Max);
    private static readonly Lent<int> _node = new(_view.Node, Max), _feat = new(_view.Feat, Max), _slots = new(_view.Slots, Max),
        _content = new(_view.Content, Max), _row = new(_view.Row, Max), _range = new(_view.Range, Max);
    private static readonly Lent<float> _radius = new(_view.Radius, Max);
    private static readonly Lent<float> _featF = new(_view.FeatF, Max * 4);
    private static readonly Lent<Vector4> _amb = new(_view.Ambient, Max), _dif = new(_view.Diffuse, Max);
    private static readonly Lent<TexId> _texId = new(_view.Textures, Max * TexSlots);
    private static readonly Lent<ParamRow> _param = new(_view.Params, Max);
    private static readonly Lent<Vector3> _centre = new(_view.Centre, Max);
    private static readonly Lent<Box> _box = new(_view.Bounds, Max);
    /// <summary>By recipe the box of what it draws, where Rust reads it.</summary>
    internal static Box* Boxes => _view.Bounds;
    private static readonly Lent<int> _moved = new(&_view.Head->Moved, MovedMost);

    /// <summary>What a recipe refers to that Rust does not know: written when it is taken, let go of with it.</summary>
    private struct Refs
    {
        public ModelDef? Model;
        public MeshDef? Mesh;
        /// <summary>The material its content row was filled from. A late <c>.mtr</c> does not move it.</summary>
        public MtrDef? Mtr;
        /// <summary>The name of the part's own material, "" for none.</summary>
        public string? Override;
    }
    private static readonly Refs[] _refs = new Refs[Max];
    /// <summary>The resref each texture slot was asked for with.</summary>
    private static readonly string?[] _tex = new string?[Max * TexSlots];

    /// <summary>A model by the number Rust files its recipes under. A number is used once: a model that went and came again has
    /// another, so nothing left of the first is taken for the second's.</summary>
    private sealed class ModelNumbers
    {
        /// <summary>A model as itself: a key of value type, which a dictionary asks without a call through a comparer.</summary>
        private readonly struct Key(ModelDef m) : IEquatable<Key>
        {
            private readonly ModelDef _m = m;
            public bool Equals(Key other) => ReferenceEquals(_m, other._m);
            public override bool Equals(object? obj) => obj is Key k && Equals(k);
            public override int GetHashCode() => System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(_m);
        }

        private readonly Dictionary<Key, uint> _of = new();
        private uint _last;

        /// <summary>0 for a model no recipe was made of.</summary>
        internal uint Find(ModelDef m) => _of.TryGetValue(new Key(m), out uint n) ? n : 0;

        internal uint Of(ModelDef m)
        {
            ref uint n = ref CollectionsMarshal.GetValueRefOrAddDefault(_of, new Key(m), out bool had);
            return had ? n : n = ++_last;
        }

        internal void Forget(ModelDef m) => _of.Remove(new Key(m));

        internal int Count => _of.Count;
    }
}
