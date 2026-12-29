using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>A model the cache holds, as <c>cx_core</c>'s <c>ModelId</c> has it: a place in the low 16 bits, and how often the
/// place was given out. The id of a model that left resolves to nothing, for ever. 0 is no model.</summary>
[StructLayout(LayoutKind.Sequential)]
internal readonly record struct ModelId(ulong Raw)
{
    public bool IsNone => Raw == 0;
    public int Place => (int)(Raw & 0xFFFF);
}

/// <summary>One parsed, post-processed model -- CX's replacement for the engine's <c>Model</c> +
/// <c>MdlNode*</c> tree. Immutable once the parser returns it, except for <see cref="Name"/> and
/// <see cref="Super"/>, which the model cache writes on the game thread before handing it out; every instance
/// shares it, so any thread may read it. Engine-free by contract, which lets <c>tools/mdlcheck</c> run it.</summary>
public sealed class ModelDef
{
    /// <summary>The model's resref, lower-cased (the engine's <c>FindModel</c> key). The parser fills in the
    /// name the FILE states; the model cache then rewrites it to the resref the model was asked for, counting
    /// the difference (the engine's "Model Names Differ").</summary>
    public string Name = "";
    /// <summary>The number of <see cref="Name"/> among the blasts (<c>WorldImpulses.ModelHash</c>), and the name it is of.</summary>
    internal uint ImpulseHash;
    /// <inheritdoc cref="ImpulseHash"/>
    internal string? ImpulseOf;
    /// <summary>The id Rust knows it by, or knew it by last (<c>CX.Alloy.Db.EmitterModels</c>); 0 before the first.</summary>
    internal uint EmitterRow;
    /// <summary>The model's name as its file states it, case kept (<c>Model+0x10</c>): what an object made
    /// without a name of its own is called, and so what a GUI panel loaded from a <c>.gui</c> is named.</summary>
    public string StatedName = "";
    /// <summary>The supermodel resref, lower-cased; empty for none (the file's <c>"null"</c>).</summary>
    public string SuperName = "";
    /// <summary>Resolved by the model cache, never by the parser.</summary>
    public ModelDef? Super;
    /// <summary>What the model cache filed it under last; nothing once it left.</summary>
    internal ModelId StoreId;
    /// <summary>The file's classification byte (effect, tile, character, door, ...).</summary>
    public byte Classification;
    /// <summary>The model is affected by fog.</summary>
    public bool Fog = true;
    /// <summary><c>setanimationscale</c>; 1 when absent.</summary>
    public float AnimScale = 1f;
    /// <summary>Model-space bounds of the geometry, as the file states them or the post-process derives them.</summary>
    public Vector3 BMin, BMax;
    /// <summary>Bounding radius about the origin.</summary>
    public float Radius;
    /// <summary>Every node, pre-order: index 0 is the root and a parent always precedes its children.</summary>
    public NodeDef[] Nodes = Array.Empty<NodeDef>();
    /// <summary><c>DrawRecipe.CarriesGroundSheet</c>'s answer for this model: 0 not asked yet, 1 yes, -1 no.</summary>
    internal sbyte GroundSheet;
    /// <summary>The model's own animations (not its supermodel's; the cache walks the chain).</summary>
    public AnimDef[] Anims = Array.Empty<AnimDef>();
    private Tuple<AnimDef[], HashSet<string>>? _movedNames;
    /// <summary>The size of the file it was parsed from.</summary>
    internal int FileBytes;
    /// <summary>What the model's names take in memory, about, one that many share counted once.</summary>
    internal long NameBytes;
    /// <summary>Does one of the model's own animations carry a controller for a node of this name? The names are
    /// gathered once per <see cref="Anims"/> array: a creature's chain holds hundreds of animations, and a part that
    /// draws nothing is asked about again on every frame its creature moves.</summary>
    internal bool Moves(string node) => MovedNames().Contains(node);
    /// <summary>The names <see cref="Moves"/> answers from.</summary>
    internal HashSet<string> MovedNames()
    {
        AnimDef[] anims = Anims;
        Tuple<AnimDef[], HashSet<string>>? have = _movedNames;
        if (have != null && ReferenceEquals(have.Item1, anims)) return have.Item2;
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (AnimDef a in anims)
            foreach (AnimNode an in a.Nodes)
                if (an.Name.Length > 0 && an.Controllers.Length > 0) names.Add(an.Name);
        _movedNames = Tuple.Create(anims, names);
        return names;
    }
    /// <summary>Node index by name, case-insensitive (animation binding, attach points, <c>GetPartByName</c>).</summary>
    public Dictionary<string, int> NodeByName = new(StringComparer.OrdinalIgnoreCase);
    /// <summary>True when the source was ASCII (the post-process derived what a binary file stores).</summary>
    public bool FromAscii;
    /// <summary>A content hash of the source bytes: the identity the census and the mesh arena share on.</summary>
    public ulong ContentHash;
    /// <summary>How many bounds the parse refused on this file -- a cyclic or out-of-range node link, a
    /// declared element count the file could not supply, a node whose <c>parent</c> names nothing. A model
    /// with a non-zero count parsed, but not everything the file claimed is in it; <see cref="RefusalNote"/>
    /// says what, and every consumer reports it rather than passing it over.</summary>
    public int Refusals;
    /// <summary>What <see cref="Refusals"/> counted, in one clause, or empty.</summary>
    public string RefusalNote = "";

    /// <summary>The engine's node counter (<c>Model+0x58</c>) after the parse: a binary model states it, and
    /// an ASCII one counts it. <c>beginmodelgeom</c> seeds the counter of a model WITH a supermodel from this
    /// value plus one, which is the number an unmatched node keeps -- so the chain has to carry it.</summary>
    public int NodeIdNext;

    /// <summary>The model's node numbers have been re-keyed off its supermodel chain (the engine's
    /// <c>MaxTree::SynchronizeTree</c>). Until then an ASCII model numbers them in file order.</summary>
    public bool NodeIdsSynced;

    /// <summary>The node named <paramref name="name"/>, or -1.</summary>
    public int Find(string name) => NodeByName.TryGetValue(name, out int i) ? i : -1;
}

/// <summary>What a node is. A node carries exactly one payload for its kind (a skin, dangly or animmesh node
/// carries <see cref="NodeDef.Mesh"/> as well as its own).</summary>
public enum NodeKind : byte { Dummy, Light, Emitter, Camera, Reference, TriMesh, Skin, AnimMesh, Dangly, Aabb, Trigger }

/// <summary>One node of a <see cref="ModelDef"/>: hierarchy, rest pose, controllers and its kind's payload.</summary>
public sealed class NodeDef
{
    public string Name = "";
    /// <summary>This node's index in <see cref="ModelDef.Nodes"/>, and its parent's (-1 for the root).</summary>
    public int Index, Parent = -1;
    public Kept<int> Children = Kept<int>.Empty;
    public NodeKind Kind;
    /// <summary>The file's node-type bit set, kept verbatim (the kind is derived from it).</summary>
    public uint ContentFlags;
    /// <summary>The file's part number (the engine's per-model part index).</summary>
    public int PartNumber;
    /// <summary>Where this node sat in the FILE: the index <c>ParseNode</c> counted it at, before any
    /// supermodel re-key. <c>MdlNodes.Resync</c> needs it, because the engine seeds its counter from the
    /// supermodel and an unmatched node keeps <c>base + fileIndex</c>.</summary>
    public int FileIndex;
    public bool InheritColor;
    /// <summary>Rest pose, parent-relative: the geometry's position/orientation/scale controllers at key 0.</summary>
    public Vector3 Position;
    public Quaternion Orientation = Quaternion.Identity;
    public float Scale = 1f;
    /// <summary>Every geometry controller as the file states it (colour, alpha, self-illumination, light and
    /// emitter parameters, and the rest-pose keys above).</summary>
    public ControllerTrack[] Controllers = Array.Empty<ControllerTrack>();

    public MeshDef? Mesh;
    public SkinDef? Skin;
    public DanglyDef? Dangly;
    /// <summary>A dangly node's generated rig (<see cref="CX.Alloy.Physics.DanglyRig"/>), built once at load.</summary>
    public CX.Alloy.Physics.DanglyRig? Rig;
    public AnimMeshDef? AnimMesh;
    public AabbDef? Aabb;
    public LightDef? Light;
    public EmitterDef? Emitter;
    public ReferenceDef? Reference;

    /// <summary>A consumer's resolved memo of this node's EMITTER rest keys -- the first key of every animatable
    /// emitter controller, in <c>CX.Alloy.EmitterSim</c>'s channel ordinals. A pure function of
    /// <see cref="Controllers"/>, so there is no invalidation edge; idempotent and published only once filled,
    /// so two threads racing cost one duplicate array and never a half-written one.</summary>
    public Vector4[]? EmRest;

    /// <summary>The first controller of <paramref name="type"/>, or null.</summary>
    public ControllerTrack? Controller(int type)
    {
        foreach (ControllerTrack c in Controllers) if (c.Type == type) return c;
        return null;
    }

    /// <summary>Memo for <see cref="LitKeyed"/>: 0 not yet asked, 1 no, 2 yes. The controller array is
    /// immutable once parsed, so no invalidation edge is needed, and the race is benign by construction -- a
    /// pure function of that array, an atomic byte store, and 0 the only value meaning "ask again".</summary>
    private byte _litKeyed;

    /// <summary>Does a light track that changes (colour, radius or multiplier) drive this node, i.e. does its
    /// light never settle? Asked once per light per frame by the bake's static verdict and again by the halo
    /// enrolment, so the answer -- a property of the parsed node -- is computed once and kept.</summary>
    public bool LitKeyed
    {
        get
        {
            if (_litKeyed != 0) return _litKeyed == 2;
            bool keyed = false;
            foreach (ControllerTrack c in Controllers)
                if ((c.Type == Ctl.LightColor || c.Type == Ctl.LightRadius || c.Type == Ctl.LightMultiplier) && c.Varies)
                { keyed = true; break; }
            _litKeyed = keyed ? (byte)2 : (byte)1;
            return keyed;
        }
    }
}

/// <summary>One controller: <see cref="Times"/>.Length keys of <see cref="Columns"/> floats each in
/// <see cref="Values"/> (a bezier key stores three rows: value, in-tangent, out-tangent).</summary>
public sealed class ControllerTrack
{
    /// <summary>The controller id as the FILE numbers it -- position 8, orientation 20, scale 36, light
    /// colour 76, mesh alpha 128, ... See <see cref="Ctl"/>, which is the complete table, and
    /// <c>MdlNodes.EngineControllerId</c> for the engine's own in-memory numbering.</summary>
    public int Type;
    public int Columns;
    public bool Bezier;
    /// <summary>True when parsed from an ASCII single-value controller line with zero float values
    /// (e.g. a bare <c>detonate</c> line on an emitter, which writes column byte <c>0xff</c> per MDL-CTRL-012).</summary>
    public bool EmptySingle;
    private readonly KeptTwo<float> _keys;
    public KeptIn<float> Times { get => _keys.First; init => _keys = new(value, _keys.Second); }
    public KeptIn<float> Values { get => _keys.Second; init => _keys = new(_keys.First, value); }
    /// <summary>Lazy immutable cache of Hermite slopes (3-col) or SQUAD control quaternions (4-col), matching
    /// <c>cx_core::anim_curves</c>; published once constructed.</summary>
    internal PrecomputedCurve? Curves;

    /// <summary>Memo for <see cref="Varies"/>: 0 not yet asked, 1 no, 2 yes. As benign a race as <see cref="NodeDef.LitKeyed"/>'s.</summary>
    private byte _varies;

    /// <summary>Does the track change from key to key? A model that holds a value still through an animation often writes
    /// it twice, at the start and at the end: such a track has two keys and moves nothing.</summary>
    public bool Varies
    {
        get
        {
            if (_varies == 0) _varies = Changes() ? (byte)2 : (byte)1;
            return _varies == 2;
        }
    }

    private bool Changes()
    {
        int cols = Columns, n = Times.Length;
        if (n <= 1 || cols <= 0) return false;
        int row = (Bezier ? 3 : 1) * cols;
        ReadOnlySpan<float> values = Values;
        if (values.Length < n * row) return false;   // nothing samples a track that is short of keys
        for (int at = 0; at < n * row; at += row)
        {
            ReadOnlySpan<float> key = values.Slice(at, row);
            for (int j = 0; j < row; j++)
            {
                float still = j < cols ? values[j] : 0f;   // past the value stand its two tangents
                if (!(MathF.Abs(key[j] - still) <= 1e-4f)) return true;
            }
        }
        return false;
    }
}

/// <summary>Precomputed monotone cubic Hermite tangents (for 3-column non-Bezier tracks) or SQUAD inner control
/// quaternions (for 4-column orientation tracks) over a <see cref="ControllerTrack"/> of <c>n &gt;= 3</c> keys.
/// Matches <c>rust/cx_core/src/anim_curves.rs</c> bit-for-bit without per-frame FFI or log/exp work.</summary>
internal sealed class PrecomputedCurve
{
    private const float SameTime = 1e-5f;

    /// <summary>The track's times again, beside the curve: a sample then reads nothing of the model's block, which is a miss
    /// of its own when the track is out of the cache.</summary>
    internal readonly float[] Times;
    internal readonly Vector3[]? Points;
    internal readonly Vector3[]? M0;
    internal readonly Vector3[]? M1;
    internal readonly Quaternion[]? Keys;
    internal readonly Quaternion[]? S0;
    internal readonly Quaternion[]? S1;

    private PrecomputedCurve(float[] times, Vector3[] points, Vector3[] m0, Vector3[] m1)
    {
        Times = times;
        Points = points;
        M0 = m0;
        M1 = m1;
    }

    private PrecomputedCurve(float[] times, Quaternion[] keys, Quaternion[] s0, Quaternion[] s1)
    {
        Times = times;
        Keys = keys;
        S0 = s0;
        S1 = s1;
    }

    /// <summary>Return the cached precomputed curve for <paramref name="track"/>, building and publishing it
    /// lazily on first access; returns null if the track is shorter than 3 keys, Bezier, or malformed.</summary>
    internal static PrecomputedCurve? For(ControllerTrack track)
    {
        PrecomputedCurve? c = track.Curves;
        if (c != null) return c;
        if (track.Bezier) return null;
        ReadOnlySpan<float> times = track.Times;
        ReadOnlySpan<float> values = track.Values;
        int n = times.Length;
        if (n < 3) return null;
        PrecomputedCurve? built = track.Columns switch
        {
            3 when values.Length >= n * 3 => BuildPosition(times.ToArray(), MemoryMarshal.Cast<float, Vector3>(values[..(n * 3)]), n),
            4 when values.Length >= n * 4 => BuildTurn(times.ToArray(), MemoryMarshal.Cast<float, Quaternion>(values[..(n * 4)]), n),
            _ => null,
        };
        if (built != null) track.Curves = built;
        return built;
    }

    private static PrecomputedCurve BuildPosition(float[] times, ReadOnlySpan<Vector3> src, int n)
    {
        Vector3[] pts = src.ToArray();
        bool isLoop = pts[0] == pts[n - 1];
        var m0 = new Vector3[n - 1];
        var m1 = new Vector3[n - 1];
        for (int a = 0; a < n - 1; a++)
        {
            float h = times[a + 1] - times[a];
            if (!(h > 0f)) continue;
            Vector3 pa = pts[a], pb = pts[a + 1];
            Vector3 d = (pb - pa) * (1f / h);
            int bi = a > 0 ? a - 1 : (isLoop ? n - 2 : -1);
            if (bi >= 0)
            {
                float hb = a > 0 ? times[a] - times[bi] : times[n - 1] - times[bi];
                m0[a] = hb > SameTime ? SlopeVec3((pa - pts[bi]) * (1f / hb), hb, d, h) : d;
            }
            else m0[a] = d;

            int b = a + 1;
            int ai = b + 1 < n ? b + 1 : (isLoop ? 1 : -1);
            if (ai >= 0)
            {
                float ha = b + 1 < n ? times[ai] - times[b] : times[1] - times[0];
                m1[a] = ha > SameTime ? SlopeVec3(d, h, (pts[ai] - pb) * (1f / ha), ha) : d;
            }
            else m1[a] = d;
        }
        return new PrecomputedCurve(times, pts, m0, m1);
    }

    private static PrecomputedCurve BuildTurn(float[] times, ReadOnlySpan<Quaternion> src, int n)
    {
        bool isLoop = MathF.Abs(Quaternion.Dot(src[0], src[n - 1])) >= 1f - 1e-6f;
        var keys = new Quaternion[n];
        keys[0] = QNorm(src[0]);
        for (int k = 1; k < n; k++)
        {
            Quaternion q = QNorm(src[k]);
            if (Quaternion.Dot(keys[k - 1], q) < 0f) q = -q;
            keys[k] = q;
        }
        var s0 = new Quaternion[n - 1];
        var s1 = new Quaternion[n - 1];
        for (int a = 0; a < n - 1; a++)
        {
            float h = times[a + 1] - times[a];
            if (!(h > 0f)) continue;
            Quaternion q0 = keys[a], q1 = keys[a + 1];
            Quaternion back0 = Quaternion.Conjugate(q0);
            Quaternion back1 = Quaternion.Conjugate(q1);
            Vector3 l = QuatLog(back0 * q1);

            Vector3 w0;
            int bi = a > 0 ? a - 1 : (isLoop ? n - 2 : -1);
            if (bi >= 0)
            {
                float hb = a > 0 ? times[a] - times[bi] : times[n - 1] - times[bi];
                w0 = hb > SameTime ? SpinVec3(QuatLog(back0 * src[bi]), hb, l, h) : l * (1f / h);
            }
            else w0 = l * (1f / h);

            Vector3 w1;
            int b = a + 1;
            int ai = b + 1 < n ? b + 1 : (isLoop ? 1 : -1);
            if (ai >= 0)
            {
                float ha = b + 1 < n ? times[ai] - times[b] : times[1] - times[0];
                w1 = ha > SameTime ? SpinVec3(-l, h, QuatLog(back1 * src[ai]), ha) : l * (1f / h);
            }
            else w1 = l * (1f / h);

            s0[a] = q0 * QuatExp((w0 * h - l) * 0.5f);
            s1[a] = q1 * QuatExp((l - w1 * h) * 0.5f);
        }
        return new PrecomputedCurve(times, keys, s0, s1);
    }

    /// <summary>Evaluate precomputed monotone cubic Hermite position at <paramref name="t"/>; returns false
    /// when <paramref name="t"/> lies at or before key 0 or past the last key (matching <c>eval_position</c>).</summary>
    internal bool EvalPosition(float t, out Vector3 v)
    {
        ReadOnlySpan<float> times = Times;
        int n = times.Length;
        if (Points == null || M0 == null || M1 == null || n < 3 || !(t > times[0]) || t > times[n - 1])
        {
            v = default;
            return false;
        }
        int a = FindSegment(times, n, t);
        float h = times[a + 1] - times[a];
        if (!(h > 0f)) { v = default; return false; }
        float u = (t - times[a]) / h;
        float u2 = u * u, u3 = u2 * u;
        v = Points[a] * (2f * u3 - 3f * u2 + 1f)
          + M0[a] * ((u3 - 2f * u2 + u) * h)
          + Points[a + 1] * (3f * u2 - 2f * u3)
          + M1[a] * ((u3 - u2) * h);
        return true;
    }

    /// <summary>Evaluate precomputed SQUAD orientation at <paramref name="t"/>; returns false when
    /// <paramref name="t"/> lies at or before key 0 or past the last key (matching <c>eval_turn</c>).</summary>
    internal bool EvalQuat(float t, out Quaternion q)
    {
        ReadOnlySpan<float> times = Times;
        int n = times.Length;
        if (Keys == null || S0 == null || S1 == null || n < 3 || !(t > times[0]) || t > times[n - 1])
        {
            q = default;
            return false;
        }
        int a = FindSegment(times, n, t);
        float h = times[a + 1] - times[a];
        if (!(h > 0f)) { q = default; return false; }
        float u = (t - times[a]) / h;
        Quaternion a1 = QSlerp(Keys[a], Keys[a + 1], u);
        Quaternion a2 = QSlerp(S0[a], S1[a], u);
        q = QNorm(QSlerp(a1, a2, 2f * u * (1f - u)));
        return true;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int FindSegment(ReadOnlySpan<float> times, int n, float t)
    {
        int lo = 1, hi = n - 1;
        while (lo < hi)
        {
            int mid = (int)(((uint)lo + (uint)hi) >> 1);
            if (times[mid] < t) lo = mid + 1; else hi = mid;
        }
        return lo - 1;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float SlopeAxis(float d0, float h0, float d1, float h1)
    {
        if (d0 * d1 <= 0f) return 0f;
        float w0 = 2f * h1 + h0;
        float w1 = h1 + 2f * h0;
        return (w0 + w1) / (w0 / d0 + w1 / d1);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Vector3 SlopeVec3(Vector3 d0, float h0, Vector3 d1, float h1)
        => new(SlopeAxis(d0.X, h0, d1.X, h1), SlopeAxis(d0.Y, h0, d1.Y, h1), SlopeAxis(d0.Z, h0, d1.Z, h1));

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Vector3 SpinVec3(Vector3 back, float hb, Vector3 on, float ho)
    {
        Vector3 vb = back * (-1f / hb);
        Vector3 vo = on * (1f / ho);
        if (Vector3.Dot(vb, vo) <= 0f) return Vector3.Zero;
        Vector3 w = (vb * ho + vo * hb) * (1f / (hb + ho));
        float cap = 3f * MathF.Sqrt(MathF.Min(vb.LengthSquared(), vo.LengthSquared()));
        float len = w.Length();
        return len > cap ? w * (cap / len) : w;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Quaternion QNorm(Quaternion q)
    {
        float lsq = q.LengthSquared();
        if (lsq <= 0f) return Quaternion.Identity;
        float inv = 1f / MathF.Sqrt(lsq);
        return new Quaternion(q.X * inv, q.Y * inv, q.Z * inv, q.W * inv);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Vector3 QuatLog(Quaternion q)
    {
        if (q.W < 0f) q = -q;
        var v = new Vector3(q.X, q.Y, q.Z);
        float s = v.Length();
        if (s < 1e-7f) return v * 2f;
        return v * (2f * MathF.Atan2(s, q.W) / s);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Quaternion QuatExp(Vector3 r)
    {
        float a = r.Length();
        if (a < 1e-7f) return QNorm(new Quaternion(0.5f * r.X, 0.5f * r.Y, 0.5f * r.Z, 1f));
        float half = a * 0.5f;
        float k = MathF.Sin(half) / a;
        return new Quaternion(r.X * k, r.Y * k, r.Z * k, MathF.Cos(half));
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static Quaternion QSlerp(Quaternion a, Quaternion b, float t)
    {
        float cosOmega = Quaternion.Dot(a, b);
        if (cosOmega < 0f) { cosOmega = -cosOmega; b = -b; }
        float s0, s1;
        if (cosOmega > 1f - 1e-6f) { s0 = 1f - t; s1 = t; }
        else
        {
            float omega = MathF.Acos(Math.Clamp(cosOmega, -1f, 1f));
            float invSin = 1f / MathF.Sin(omega);
            s0 = MathF.Sin((1f - t) * omega) * invSin;
            s1 = MathF.Sin(t * omega) * invSin;
        }
        return new Quaternion(s0 * a.X + s1 * b.X, s0 * a.Y + s1 * b.Y, s0 * a.Z + s1 * b.Z, s0 * a.W + s1 * b.W);
    }
}

/// <summary>Render geometry after the post-process: one GPU vertex per (position, normal, uv) combination, a
/// triangle list over them, and the faces the walkmesh, hit test and shadow passes read.</summary>
public sealed class MeshDef
{
    public Kept<Vector3> Positions = Kept<Vector3>.Empty;
    /// <summary>Final (welded, smoothing-group) normals: the per-model source <c>MeshLod</c> reads.</summary>
    public Kept<Vector3> Normals = Kept<Vector3>.Empty;
    /// <summary>xyz tangent, w handedness; empty when the mesh has no UVs to derive them from.</summary>
    public Kept<Vector4> Tangents = Kept<Vector4>.Empty;
    /// <summary>Up to four UV sets; an absent set is an empty array. Set 0 is the diffuse one; 1..3 are what a
    /// content shader reads at <c>vTcIn1..3</c>, uploaded only for a mesh that carries one.</summary>
    public Kept<Vector2>[] Uv = [Kept<Vector2>.Empty, Kept<Vector2>.Empty, Kept<Vector2>.Empty, Kept<Vector2>.Empty];
    /// <summary>Per-vertex RGBA8, or empty.</summary>
    public Kept<uint> Colors = Kept<uint>.Empty;
    /// <summary>How far the surface may move at each vertex before it meets another surface of the model, in the mesh's
    /// own units; empty for a mesh on its own. What its coarser levels are cut by (<see cref="MeshSimplify.CutLodPair"/>).</summary>
    public Kept<float> Room = Kept<float>.Empty;
    /// <summary>Triangle list into the vertex arrays, three per face, in face order.</summary>
    public Kept<uint> Indices = Kept<uint>.Empty;
    public Kept<FaceDef> Faces = Kept<FaceDef>.Empty;

    /// <summary>Texture names: <c>bitmap</c>/<c>texture0</c> then <c>texture1..3</c>; empty for none.</summary>
    public string[] Textures = { "", "", "", "" };
    /// <summary>The <c>.mtr</c> material name (<c>materialname</c>), or empty.</summary>
    public string MaterialName = "";
    /// <summary>The EE render hint (<c>renderhint</c>), or empty.</summary>
    public string RenderHint = "";
    public Vector3 Diffuse = Vector3.One, Ambient = Vector3.One, Specular;
    public float Shininess;
    public int TransparencyHint, TileFade;
    public bool Render = true, Shadow = true, Beaming, Lightmapped, RotateTexture;
    /// <summary>Model-space bounds of this mesh, its average point and its total face area.</summary>
    public Vector3 BMin, BMax, Average;
    public float Radius, SurfaceArea;
    /// <summary><c>MeshArena.ReclaimEpoch</c> when the arena last refused this mesh, 0 never: a retry at the same
    /// value is refused without re-hashing.</summary>
    internal int ArenaRefused;
    /// <summary>The arena's shortcut from this mesh to its range, 0 for none; the arena alone reads it.</summary>
    internal ulong ArenaKey;

    /// <summary>What the file authored, before the post-process paired positions with UVs. Non-null whenever
    /// the source stated it (every ASCII mesh, and a binary one for the arrays it still carries).</summary>
    public MeshRaw? Raw;
    /// <summary><c>renderhint</c> as the engine's <c>SharedMaterial::ExtractRenderHint</c> scores it:
    /// <c>none</c> 1, <c>normalandspecmapped</c> 2, <c>normaltangents</c> 3, anything else (and absent) 0.</summary>
    public int RenderHintId;
    /// <summary>The engine's precomputed draw groups: <c>vertexindicescount</c> gives a count per group and
    /// <c>vertexindices</c> the group's indices; <c>leftoverfaces</c> the faces no group covers. CX rebuilds
    /// its own batches, so these are carried for fidelity and for the comparison, not consumed.</summary>
    public Kept<int> VertexIndexCounts = Kept<int>.Empty;
    public Kept<uint>[] VertexIndices = [];
    public Kept<uint> LeftoverFaces = Kept<uint>.Empty;
    /// <summary>How many UV streams the compiled file says it uploaded (the engine's <c>uvSetCount</c>);
    /// zero for an ASCII mesh, where <see cref="Uv"/>'s own lengths are the answer.</summary>
    public int UvSetCount;
    /// <summary>True when the mesh was authored as a walkmesh/AABB node, which the engine forces to
    /// <c>render = 0</c> and <c>shadow = 0</c>.</summary>
    public bool WalkMesh;

    /// <summary>A field-for-field copy, for a consumer that owns per-INSTANCE geometry (the part-boundary
    /// stitch): the arrays are shared until the caller replaces the ones it rewrites, so a copy that changes
    /// only its normals costs one array.</summary>
    public MeshDef Copy()
    {
        var m = (MeshDef)MemberwiseClone();
        m.ArenaKey = 0;   // the copy may change, and must not find the original's range
        return m;
    }

    /// <summary>Takes over the <see cref="Room"/> of a mesh whose vertices are put into this one from
    /// <paramref name="at"/> on, <paramref name="scale"/> times as large. The first that has any makes the list.</summary>
    internal void TakeRoom(MeshDef from, int at, float scale)
    {
        if (from.Room.Length != from.Positions.Length) return;
        if (Room.Length == 0)
        {
            Room = new float[Positions.Length];
            Room.Own.Fill(float.PositiveInfinity);
        }
        Span<float> own = Room.Own[at..];
        for (int v = 0; v < from.Room.Length; v++) own[v] = from.Room[v] * scale;
    }
}

/// <summary>One triangle: corner vertex indices, smoothing group, surface (material) id, the three edge-adjacent
/// faces (-1 for none) and its plane.</summary>
public struct FaceDef
{
    public int V0, V1, V2;
    public int SmoothGroup, Surface;
    public int Adj0, Adj1, Adj2;
    public Vector3 PlaneNormal;
    public float PlaneDistance;
}

/// <summary>Skinning: up to four (bone, weight) pairs per vertex, the bone slots' node indices, and the bind pose.</summary>
public sealed class SkinDef
{
    /// <summary>Per vertex, four weights summing to 1.</summary>
    public Kept<Vector4> Weights = Kept<Vector4>.Empty;
    /// <summary>Per vertex, four bone SLOTS packed one per byte (slot -> <see cref="BoneNodes"/>).</summary>
    public Kept<uint> Bones = Kept<uint>.Empty;
    /// <summary>Slot -> node index in the owning model. <b>A compiled binary states a PART index instead</b>
    /// (the engine resolves bone names against the instantiated part tree in <c>PartSkin::PostProcess</c>, not
    /// against the file), so this member is the one place where the two readers legitimately disagree.</summary>
    public Kept<int> BoneNodes = Kept<int>.Empty;
    /// <summary>Which of the two forms <see cref="BoneNodes"/> is in, stated by the reader that filled it
    /// rather than inferred from its length. False is the ASCII form (one entry per SLOT, holding that slot's
    /// node); true is the compiled binary's BONE MAP (one entry per model NODE, holding that node's slot, or
    /// -1). Length cannot tell them apart once the bind arrays are absent, as they are on stock cloaks.</summary>
    public bool BoneNodesAreMap;

    /// <summary>Vertex <paramref name="v"/> of <paramref name="rest"/> moved by <paramref name="bones"/>: each of
    /// its four slots, one byte of <see cref="Bones"/>, weighted. A slot past the bones given is skipped.</summary>
    public Vector3 Skin(int v, Vector3 rest, ReadOnlySpan<Matrix4x4> bones)
    {
        Vector4 w = Weights[v];
        uint slots = Bones[v];
        Vector3 p = Vector3.Zero;
        for (int k = 0; k < 4; k++)
        {
            int b = (int)((slots >> (8 * k)) & 0xFF);
            if (w[k] > 0f && b < bones.Length) p += Vector3.Transform(rest, bones[b]) * w[k];
        }
        return p;
    }
    /// <summary>Slot -> the bone NAME the file stated, in the ASCII <c>weights</c> block's spelling; empty for
    /// a compiled binary, which carries no names. The name outlives <see cref="BoneNodes"/> because a grafted
    /// piece's bones live in the skeleton it is grafted onto, which its own file knows nothing about.</summary>
    public string[] BoneNames = Array.Empty<string>();
    /// <summary>The faithful per-vertex bone slots, four per vertex: a slot can exceed 255, which
    /// <see cref="Bones"/>'s byte packing cannot carry.</summary>
    public Kept<ushort> BoneIndices = Kept<ushort>.Empty;
    /// <summary><c>boneconstantindices</c>, as the file states it.</summary>
    public Kept<int> BoneConstantIndices = Kept<int>.Empty;
    /// <summary>Influences per vertex (the engine's <c>SkinVertexWeight::influenceCount</c>, which is half the
    /// field count its <c>sscanf</c> matched). Part of the weld key, so the parser keeps it.</summary>
    public Kept<int> Influences = Kept<int>.Empty;
    /// <summary>Per slot, the inverse bind pose (node space -> bone space).</summary>
    public Kept<Quaternion> BindRotation = Kept<Quaternion>.Empty;
    public Kept<Vector3> BindTranslation = Kept<Vector3>.Empty;
    /// <summary>Per SLOT, the inverse bind pose already flattened out of whichever form stated it, for a
    /// consumer that rebuilt the bone table (the part-boundary stitch). A null entry, and any slot past the
    /// array, is derived from the assembled rest pose instead; an empty array is every slot derived.</summary>
    public Matrix4x4?[] SlotBind = Array.Empty<Matrix4x4?>();

    /// <summary>A field-for-field copy, for a consumer that owns per-INSTANCE skin data (the part-boundary
    /// stitch): the arrays are shared until the caller replaces the ones it rewrites.</summary>
    public SkinDef Copy() => (SkinDef)MemberwiseClone();
}

/// <summary>Dangly mesh: per-vertex constraint weights and the three solver terms.</summary>
public sealed class DanglyDef
{
    public Kept<float> Constraints = Kept<float>.Empty;
    public float Displacement, Tightness, Period;
}

/// <summary>Animmesh: the sampled vertex and UV sets an animation morphs between.</summary>
public sealed class AnimMeshDef
{
    public float SamplePeriod;
    public Kept<Vector3>[] Positions = [];
    public Kept<Vector2>[] Uvs = [];
    /// <summary>The per-frame smooth normals the post-process derives (the engine's <c>animNormals</c> at
    /// <c>MdlNodeAnimMesh+0x2f0</c>); no keyword states them.</summary>
    public Kept<Vector3>[] Normals = [];
}

/// <summary>AABB tree over a mesh's faces (walkmesh / hit test): a node is a leaf when <see cref="AabbNode.Face"/> >= 0.</summary>
public sealed class AabbDef
{
    public Kept<AabbNode> Tree = Kept<AabbNode>.Empty;
}

public struct AabbNode
{
    public Vector3 BMin, BMax;
    public int Left, Right, Face;
    public int Plane;
}

/// <summary>Light node parameters the file states as fields (colour, radius and multiplier are controllers).</summary>
public sealed class LightDef
{
    public float FlareRadius;
    public int Priority = 5;
    /// <summary><c>MdlNodeLight</c>'s constructor sets shadow, isdynamic, affectdynamic and fadingLight to 1
    /// and <c>lightpriority</c> to 5 (<c>MdlNodeLight.c:418-425</c>), so those are the defaults a file
    /// overrides rather than the zeroes a C# field would get.</summary>
    public bool AmbientOnly, Dynamic = true, AffectDynamic = true, Shadow = true, GenerateFlare,
                Fading = true;
    public string[] FlareTextures = Array.Empty<string>();
    public Kept<float> FlareSizes = Kept<float>.Empty, FlarePositions = Kept<float>.Empty;
    public Kept<Vector3> FlareColors = Kept<Vector3>.Empty;
}

/// <summary>Emitter node parameters the file states as fields (rates, sizes, colours are controllers).</summary>
public sealed class EmitterDef
{
    public string Update = "", Render = "", Blend = "", Texture = "", ChunkName = "";
    public int XGrid, YGrid, SpawnType, RenderOrder;
    public uint Flags;
    public float DeadSpace, BlastRadius, BlastLength;
    public bool TwoSidedTex, Loop;

    private string? _modeSrc, _renderSrc, _blendSrc;
    private int _modeCache, _renderCache, _blendCache;
    private Vector4[]? _ballisticRestSrc;
    private float _ballisticRestCache;
    private ModelDef? _mistModel;
    private string? _mistNode;
    private bool _isMist;

    /// <summary>Cached update mode ordinal (<c>0=Fountain, 1=Single, 2=Explosion, 3=Lightning</c>), refreshed only if <see cref="Update"/> changes.</summary>
    internal int UpdateMode => ReferenceEquals(_modeSrc, Update) ? _modeCache : CacheUpdateMode();

    /// <summary>Cached render type ordinal matching <c>PartEmitter::Initialize</c>, refreshed only if <see cref="Render"/> changes.</summary>
    internal int RenderType => ReferenceEquals(_renderSrc, Render) ? _renderCache : CacheRenderType();

    /// <summary>Cached blend mode ordinal (<c>0=Normal, 1=Punch-Through, 2=Additive</c>), refreshed only if <see cref="Blend"/> changes.</summary>
    internal int BlendType => ReferenceEquals(_blendSrc, Blend) ? _blendCache : CacheBlendType();

    /// <summary>True when this emitter spawns chunk objects rather than sprites.</summary>
    internal bool IsChunk => ChunkName.Length > 0;

    /// <summary>Parse an MDL <c>update</c> literal using case-insensitive match matching <c>MdlNodeEmitter::InternalCreateInstance</c>.</summary>
    internal static int ParseUpdateMode(string update)
        => string.Equals(update, "Fountain", StringComparison.OrdinalIgnoreCase) ? 0
         : string.Equals(update, "Explosion", StringComparison.OrdinalIgnoreCase) ? 2
         : string.Equals(update, "Lightning", StringComparison.OrdinalIgnoreCase) ? 3
         : 1;

    /// <summary>Parse an MDL <c>render</c> literal using <c>PartEmitter::Initialize</c>'s seven-way ladder.</summary>
    internal static int ParseRenderType(string render)
        => string.Equals(render, "Normal", StringComparison.OrdinalIgnoreCase) ? 0
         : string.Equals(render, "Billboard_to_World_Z", StringComparison.OrdinalIgnoreCase) ? 2
         : string.Equals(render, "Billboard_to_Local_Z", StringComparison.OrdinalIgnoreCase) ? 1
         : string.Equals(render, "Linked", StringComparison.OrdinalIgnoreCase) ? 3
         : string.Equals(render, "Aligned_to_World_Z", StringComparison.OrdinalIgnoreCase) ? 4
         : string.Equals(render, "Aligned_to_Particle_Dir", StringComparison.OrdinalIgnoreCase) ? 5
         : string.Equals(render, "Motion_Blur", StringComparison.OrdinalIgnoreCase) ? 6
         : 0;

    /// <summary>Parse an MDL <c>blend</c> literal (<c>0=Normal, 1=Punch-Through, 2=Additive</c>).</summary>
    internal static int ParseBlendType(string blend)
        => string.Equals(blend, "Normal", StringComparison.OrdinalIgnoreCase) ? 0
         : string.Equals(blend, "Punch-Through", StringComparison.OrdinalIgnoreCase) ? 1
         : 2;

    private int CacheUpdateMode() { _modeCache = ParseUpdateMode(Update); _modeSrc = Update; return _modeCache; }
    private int CacheRenderType() { _renderCache = ParseRenderType(Render); _renderSrc = Render; return _renderCache; }
    private int CacheBlendType() { _blendCache = ParseBlendType(Blend); _blendSrc = Blend; return _blendCache; }

    /// <summary>Retrieve cached un-animated, windless ballistic radius computed from <paramref name="rest"/>.</summary>
    internal bool TryGetRestBallistic(Vector4[] rest, out float radius)
    {
        if (ReferenceEquals(_ballisticRestSrc, rest))
        {
            radius = _ballisticRestCache;
            return true;
        }
        radius = 0f;
        return false;
    }

    /// <summary>Cache un-animated, windless ballistic radius for <paramref name="rest"/>.</summary>
    internal void RememberRestBallistic(Vector4[] rest, float radius)
    {
        _ballisticRestCache = radius;
        _ballisticRestSrc = rest;
    }

    /// <summary>Retrieve cached ground-mist classification for (<paramref name="model"/>, <paramref name="nodeName"/>) observed while <c>AirScene.On()</c>.</summary>
    internal bool TryGetKnownMist(ModelDef model, string nodeName, out bool isMist)
    {
        if (ReferenceEquals(_mistModel, model) && ReferenceEquals(_mistNode, nodeName))
        {
            isMist = _isMist;
            return true;
        }
        isMist = false;
        return false;
    }

    /// <summary>Record ground-mist classification for (<paramref name="model"/>, <paramref name="nodeName"/>).</summary>
    internal void RememberMist(ModelDef model, string nodeName, bool isMist)
    {
        _isMist = isMist;
        _mistModel = model;
        _mistNode = nodeName;
    }
}

/// <summary>Reference node: a model attached at this node by name.</summary>
public sealed class ReferenceDef
{
    public string Model = "";
    public bool Reattachable;
}

/// <summary>One animation: length, cross-fade time, root, events, and per-node controller tracks bound by NAME
/// (an animation lives in a supermodel and drives whichever instance tree names the same nodes).</summary>
public sealed class AnimDef
{
    public string Name = "";
    public float Length, TransTime;
    public string AnimRoot = "";
    /// <summary>Pre-pruning node count from the ASCII animation block or binary animation header
    /// (MDL-NODE-042 / MDL-NODE-045).</summary>
    public int RawNodeCount;
    public AnimEvent[] Events = Array.Empty<AnimEvent>();
    public AnimNode[] Nodes = Array.Empty<AnimNode>();
}

public struct AnimEvent
{
    public float Time;
    public string Name;
}

/// <summary>One animated node of an <see cref="AnimDef"/>: its name, its tracks, and an animmesh's frames.</summary>
public sealed class AnimNode
{
    public string Name = "";
    public NodeKind Kind = NodeKind.Dummy;
    /// <summary>0-based declaration index in the animation block before <c>animroot</c> pruning (MDL-NODE-040).</summary>
    public int DeclaredIndex = -1;
    /// <summary>Stored binary part number when parsed from a binary <c>.mdl</c> (<see cref="int.MinValue"/> for ASCII).</summary>
    public int PartNumber = int.MinValue;
    public ControllerTrack[] Controllers = Array.Empty<ControllerTrack>();
    public AnimMeshDef? AnimMesh;
    /// <summary>This node's parent in <see cref="AnimDef.Nodes"/>, -1 for the animation's root. The animation
    /// carries its OWN hierarchy because the engine's node binding is scoped to it (a child is matched only
    /// against its matched parent's children: <c>SynchronizeNodes</c> @0x453760). Left at -1 for every node,
    /// the model cache falls back to a flat name match and says so once.</summary>
    public int Parent = -1;
}

/// <summary><see cref="ControllerTrack.Type"/> is a FILE id -- the canonical <c>.mdl</c> number both readers
/// agree on, so <c>Position == 8</c>, <c>LightColor == 76</c>, <c>LightMultiplier == 140</c>. The engine
/// renumbers them on load into <c>Part</c> byte offsets; <c>MdlNodes.EngineControllerId</c> is that map.
/// <para>COMPLETE for this client: three geometry controllers, two mesh, five light, thirty-nine emitter.</para></summary>
public static class Ctl
{
    public const int Position = 8, Orientation = 20, Scale = 36;

    /// <summary>Mesh controllers (<c>MdlNodeTriMesh</c> and every mesh subclass).</summary>
    public const int SelfIllumColor = 100, Alpha = 128;

    /// <summary>Light controllers.</summary>
    public const int LightColor = 76, LightRadius = 88, LightShadowRadius = 96,
                     LightVerticalDisplacement = 100, LightMultiplier = 140;

    /// <summary>Emitter controllers. <c>alphaMid</c>, <c>colorMid</c> and the <c>percent*</c> trio are parsed
    /// into engine fields nothing in the client reads; they are kept because the file states them.</summary>
    public const int EmAlphaEnd = 80, EmAlphaStart = 84, EmBirthRate = 88, EmBounceCo = 92, EmColorEnd = 96,
                     EmColorStart = 108, EmCombineTime = 120, EmDrag = 124, EmFps = 128, EmFrameEnd = 132,
                     EmFrameStart = 136, EmGrav = 140, EmLifeExp = 144, EmMass = 148, EmP2PBezier2 = 152,
                     EmP2PBezier3 = 156, EmParticleRot = 160, EmRandVel = 164, EmSizeStart = 168,
                     EmSizeEnd = 172, EmSizeStartY = 176, EmSizeEndY = 180, EmSpread = 184, EmThreshold = 188,
                     EmVelocity = 192, EmXSize = 196, EmYSize = 200, EmBlurLength = 204, EmLightningDelay = 208,
                     EmLightningRadius = 212, EmLightningScale = 216, EmDetonate = 228, EmAlphaMid = 448,
                     EmColorMid = 452, EmPercentStart = 464, EmPercentMid = 465, EmPercentEnd = 466,
                     EmSizeMid = 468, EmSizeMidY = 472;
}

/// <summary>What a mesh node's file states before the post-process derives the render geometry: the authored
/// vertex, UV and face arrays, with a face naming its position corners and its UV corners SEPARATELY. The
/// engine throws the split away once <c>ProcessVerts</c> has paired them; CX keeps it, because the oracle
/// compares an ASCII read against a compiled one on exactly these arrays.</summary>
public sealed class MeshRaw
{
    /// <summary>Authored positions, one per <c>verts</c> line.</summary>
    public Kept<Vector3> Verts = Kept<Vector3>.Empty;
    /// <summary>Authored UV sets, one per <c>tverts</c>/<c>tverts1..3</c> array, indexed by a face's
    /// <c>T</c> corners and not by vertex. THREE floats wide, because a <c>tverts</c> line states three and
    /// <c>NodeVertex::operator==</c> compares all three -- dropping the unused <c>w</c> before the weld would
    /// merge two corners the engine keeps apart. Only the upload drops it.</summary>
    public Kept<Vector3>[] TVerts = [Kept<Vector3>.Empty, Kept<Vector3>.Empty, Kept<Vector3>.Empty, Kept<Vector3>.Empty];
    /// <summary>Per-face UV corner triples for sets 1..3 (<c>texindices1..3</c>), set 0 being the face's own
    /// <see cref="RawFace.T"/>. The engine reads these as floats and rounds; an absent set is empty.</summary>
    public Kept<Vector3>[] TexIndices = [Kept<Vector3>.Empty, Kept<Vector3>.Empty, Kept<Vector3>.Empty];
    /// <summary>Authored per-vertex colours (<c>colors</c>), RGB in 0..1.</summary>
    public Kept<Vector3> Colors = Kept<Vector3>.Empty;
    /// <summary>Authored per-vertex normals (<c>normals</c>), when the file states them.</summary>
    public Kept<Vector3> Normals = Kept<Vector3>.Empty;
    /// <summary>Authored tangent frames (<c>tangents</c>), when the file states them.</summary>
    public Kept<Vector4> Tangents = Kept<Vector4>.Empty;
    public Kept<RawFace> Faces = Kept<RawFace>.Empty;
    /// <summary><c>mirrorlist</c>: the faces whose winding the skin post-process flips.</summary>
    public Kept<int> MirrorList = Kept<int>.Empty;
}

/// <summary>One authored face: three position corners, the smoothing group, three UV corners for set 0, and
/// the surface/material id -- the eight integers of a <c>faces</c> line, in its order.</summary>
public struct RawFace
{
    public int V0, V1, V2;
    public int SmoothGroup;
    public int T0, T1, T2;
    public int Surface;
}
