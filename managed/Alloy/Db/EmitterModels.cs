using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary>The models of a table's rows. Whoever writes one here also writes the id by which Rust knows it (<see cref="EmitterModels"/>).
/// The game thread alone writes.</summary>
public readonly struct ModelColumn
{
    private readonly ModelDef?[] _of;
    private readonly Col<uint> _row;
    /// <summary>Of objects alone: what the model is classified as, which says whether a cloth keeps clear of it.</summary>
    private readonly Col<byte> _class;
    private readonly bool _objects;

    internal ModelColumn(int length, string row, string? classes = null)
    {
        (_of, _row, _objects) = (new ModelDef?[length], SceneColumnBook.Bind<uint>(row, length), classes != null);
        if (classes != null) _class = SceneColumnBook.Bind<byte>(classes, length);
    }

    public int Length => _of.Length;

    internal ModelDef?[] AllForCheck => _of;

    /// <summary>What Rust reads of row <paramref name="i"/>: the id of its model, 0 for none.</summary>
    internal uint RowAt(int i) => _row[i];

    public ModelDef? this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => _of[i];
        set
        {
            if (ReferenceEquals(_of[i], value)) return;
            uint now = value == null ? 0 : EmitterModels.RowOf(value);
            EmitterModels.Named(now, _row[i]);
            (_of[i], _row[i]) = (value, now);
            if (!_objects) return;
            _class[i] = value?.Classification ?? 0;
            DbAnim.ModelIs(i, value);
        }
    }
}

/// <summary><b>What models say of their emitters</b>, stated to Rust (<c>cx_core::alloy::db::emitter_models</c>) when the first part or object
/// is of a model, once for as long as any is and usually longer.</summary>
internal static unsafe partial class EmitterModels
{
    private const uint IndexMask = 0xf_ffff; // not-an-offset: the row of an id

    [InlineArray(32)]
    private struct Rest { private float _first; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Node
    {
        public int Index, Flags, Mode, Kind, Order;
        public bool Chunk, Looped, Trail, Pictured, Mist, Pad0, Pad1, Pad2;
        public float ConeCap, BlastRadius, BlastLength, SizeMid, SizeMidY, Reach;
        public Vector3 ColorStart;
        public Rest Rest;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Facts
    {
        public uint Hash;
        public bool Effect, Flies, FootDust, HasLamp, HasKin, Pad0, Pad1, Pad2;
        public Vector3 Lamp, Kin;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public uint* Ids;
        public int* Users;
        public int Rows;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_emitter_models_new(View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern uint cxrs_emitter_models_state(IntPtr t, uint id, Facts* facts, int nodes, Node* emitters, int n);

    /// <summary>Rust's, for the calls that read a model by its id.</summary>
    internal static readonly IntPtr Handle = Open(out _view);
    private static readonly View _view;

    private static IntPtr Open(out View view)
    {
        Node e; Facts f; View v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Node), At(&e, &e.Index), At(&e, &e.Flags), At(&e, &e.Mode), At(&e, &e.Kind), At(&e, &e.Order), At(&e, &e.Chunk), At(&e, &e.Looped), At(&e, &e.Trail),
            At(&e, &e.Pictured), At(&e, &e.Mist), At(&e, &e.Pad0), At(&e, &e.ConeCap), At(&e, &e.BlastRadius), At(&e, &e.BlastLength), At(&e, &e.SizeMid),
            At(&e, &e.SizeMidY), At(&e, &e.Reach), At(&e, &e.ColorStart), At(&e, &e.Rest),
            sizeof(Facts), At(&f, &f.Hash), At(&f, &f.Effect), At(&f, &f.Flies), At(&f, &f.FootDust), At(&f, &f.HasLamp), At(&f, &f.HasKin), At(&f, &f.Pad0), At(&f, &f.Lamp), At(&f, &f.Kin),
            sizeof(View), At(&v, &v.Ids), At(&v, &v.Users), At(&v, &v.Rows),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout) t = cxrs_emitter_models_new(to, at, layout.Length);
        if (t == IntPtr.Zero) throw new InvalidOperationException("the structs of the models' emitters are not Rust's");
        return t;
    }

    private static bool Lives(uint id) => id != 0 && (id & IndexMask) < (uint)_view.Rows && _view.Ids[id & IndexMask] == id;

    /// <summary>The id of <paramref name="m"/>, 0 when more models are in use than there may be.</summary>
    internal static uint RowOf(ModelDef m)
    {
        if (!Lives(m.EmitterRow)) m.EmitterRow = State(m, 0);
        return m.EmitterRow;
    }

    /// <summary>One more row of a column is of model <paramref name="now"/>, and one less of <paramref name="was"/>.</summary>
    internal static void Named(uint now, uint was)
    {
        if (Lives(now)) _view.Users[now & IndexMask]++;
        if (Lives(was)) _view.Users[was & IndexMask]--;
    }

    /// <summary>Says anew what <paramref name="m"/> says. A model never changes once it was read; those that a check makes do.</summary>
    internal static void Restate(ModelDef m)
    {
        if (!Lives(m.EmitterRow)) return;
        State(m, m.EmitterRow);
        DbAnim.BonesForgotten(m.EmitterRow);
    }

    private static uint State(ModelDef m, uint id)
    {
        int n = 0;
        foreach (NodeDef nd in m.Nodes) if (nd.Emitter != null) n++;
        Node[] emitters = n == 0 ? [] : new Node[n];
        n = 0;
        for (int k = 0; k < m.Nodes.Length; k++)
        {
            NodeDef nd = m.Nodes[k];
            if (nd.Emitter is not { } d) continue;
            ref Node e = ref emitters[n++];
            (e.Index, e.Flags, e.Mode, e.Kind, e.Order) = (k, (int)d.Flags, d.UpdateMode, d.RenderType, d.RenderOrder);
            (e.Chunk, e.Looped, e.Trail, e.Pictured) = (d.IsChunk, d.Loop, d.SpawnType != 0, !string.IsNullOrEmpty(d.Texture));
            e.Mist = MistEmitters.Matches(m.Name, nd.Name);
            (e.ConeCap, e.BlastRadius, e.BlastLength) = (d.DeadSpace, d.BlastRadius, d.BlastLength);
            EmitterSim.StateRest(nd, e.Rest, out e.SizeMid, out e.SizeMidY, out e.ColorStart);
        }
        Facts f = new()
        {
            Hash = WorldImpulses.ModelHash(m.Name),
            Effect = (m.Classification & EmitterSim.ClassEffect) != 0,
            Flies = m.Name.StartsWith("vpr_", StringComparison.OrdinalIgnoreCase),
            FootDust = Weather.IsVanillaFootDustModel(m.Name),
        };
        foreach (NodeDef nd in m.Nodes)
        {
            if (!f.HasLamp && nd.Kind == NodeKind.Light && Colour(nd, Ctl.LightColor, out Vector3 lamp, out float high, out _) && high > 0.12f) (f.HasLamp, f.Lamp) = (true, lamp);
            if (!f.HasKin && nd.Kind == NodeKind.Emitter && Colour(nd, Ctl.EmColorStart, out Vector3 kin, out high, out float low) && high > 0.12f && high - low > 0.08f) (f.HasKin, f.Kin) = (true, kin);
        }
        fixed (Node* at = emitters) return cxrs_emitter_models_state(Handle, id, &f, m.Nodes.Length, at, n);
    }

    /// <summary>The first colour <paramref name="nd"/> states under controller <paramref name="kind"/>, and its largest and smallest number.</summary>
    private static bool Colour(NodeDef nd, int kind, out Vector3 of, out float high, out float low)
    {
        (of, high, low) = (default, 0f, 0f);
        if (nd.Controller(kind) is not { Values.Length: >= 3 } c) return false;
        of = new Vector3(c.Values[0], c.Values[1], c.Values[2]);
        high = MathF.Max(of.X, MathF.Max(of.Y, of.Z));
        low = MathF.Min(of.X, MathF.Min(of.Y, of.Z));
        return true;
    }
}
