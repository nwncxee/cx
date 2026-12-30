using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The transform step.</b> <c>ObjWorld</c> from the placement columns plus the attach chain and
/// <c>PartWorld</c> down each part tree, visiting only what moved (ADR 0028 section 4). A leaf is
/// <c>S_leaf T_leaf ... S_obj T_obj</c>, row-vector, translation in the fourth row; every scale is uniform, so
/// a part's matrix is its local times its parent's world -- a flat pre-order walk. Rust does it
/// (<c>cx_core::alloy::db::transforms</c>); what is here is who asks for it, and what only C# knows. GAME thread only.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Compose everything that has changed since the last pass, then <paramref name="then"/> in any case. Idempotent and cheap to
    /// repeat: a still frame walks an empty tail and composes nothing.</summary>
    private static void ComposePending(DbId then = default) => Heard(cxrs_xforms_pending(_xforms, GuiScaleNow(), then.Value));

    /// <summary>True when neither objects nor part pose/tree clocks moved since the last completed compose of the whole lists.</summary>
    private static bool ComposeIsSettled() => cxrs_xforms_settled(_xforms, GuiScaleNow()) != 0;

    /// <summary>A getter's compose: everything pending, then THIS object even when the dirty tail no longer
    /// holds it. An object moved twice in one pass is on the dirty list once, behind the tail cursor after the
    /// first compose, so <see cref="Compose"/> alone would answer its old matrix.</summary>
    public static void ComposeFor(DbId obj) => ComposePending(obj);

    /// <summary>Compose one object now (the end of its animate step, and what a getter asks for).</summary>
    private static void ComposeObject(DbId obj)
    {
        if (SceneDb.Objects.Valid(obj)) Compose(obj.Index);
    }

    /// <summary>What object <paramref name="i"/> owes for having moved, once it is composed: its own skin and its body's, when it is a
    /// piece of one.</summary>
    private static void SkinMoved(int i)
    {
        if (HasSkinWork(i) || (SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0) MarkSkinDue(i);
        if (!Grafted(i)) return;
        int root = TreeRoot(SceneDb.Objects.IdAt(i)).Index;
        if (root != i && HasSkinWork(root)) MarkSkinDue(root);
    }

    /// <summary>What the transform step reads of an object's model, said whenever that is another: whether the view gate may hold it, and its
    /// bounding radius ABOUT ITS ORIGIN: the furthest of the eight bound corners, because a part tree is placed at the object's origin and not
    /// at the bound's centre. <see cref="ModelDef.Radius"/> is used when the bounds are empty.</summary>
    internal static void ModelIs(int i, ModelDef? m)
    {
        ref XformRow r = ref _rows[i];
        r.Model = m == null ? XformModel.None : (m.Classification & HitTest.ClassEffect) != 0 ? XformModel.Effect : XformModel.Some;
        r.Bound = m == null ? 0f : RustHost.P18DbSceneXformBoundRadius(m.BMin, m.BMax, m.Radius);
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
        ComposeAsked(i);
        return SceneDb.ObjWorld[i];
    }

    /// <summary>Part <paramref name="part"/>'s composed world matrix (an absolute index into
    /// <see cref="SceneDb.Parts"/>), composing its object first if anything moved.</summary>
    public static Matrix4x4 PartWorld(int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(part)) return Matrix4x4.Identity;
        DbId obj = SceneDb.PartObj[part];
        if (SceneDb.Objects.Valid(obj)) ComposeAsked(obj.Index);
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
        => RustHost.P18DbSceneXformRotOf(in m);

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
        var r = (_head->Composed, _head->Parts);
        (_head->Composed, _head->Parts) = (0, 0);
        return r;
    }
}
