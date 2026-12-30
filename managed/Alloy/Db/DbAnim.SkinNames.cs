using CX.Engine;
using System;
using System.Numerics;
using CX.Alloy.Mdl;

namespace CX.Alloy.Db;

/// <summary>Skin bones addressed by NAME, which is every ASCII file. <c>PartSkin::PostProcess</c> @0x583120
/// climbs Part+0x48 to the topmost part, lists that tree (<c>MakeInlinePartList</c> @0x582690) once
/// <c>Gob::Reset</c> has it at REST, and resolves each weight's names against that list with
/// <c>FindPartIndexDFS</c> @0x582750: a graft's bones are the SKELETON's parts, bound to that rest pose.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>One part's bone table as the composition it sits in resolves it: slot -> part, slot -> inverse
    /// bind pose, and the four things that invalidate both -- the skin it was solved for, the anchor its object
    /// rides (the bind is composed along that chain), the tree root it resolved against, and that root's TREE
    /// generation, because a re-tree re-tenants the very part indices these slots hold.</summary>
    private sealed class SkinBindState
    {
        public SkinDef? Def;
        public ModelDef? BoneModel;
        public DbId RootId;
        public int Anchor = -2, Root = -1, RootGen = -1, Count, TailSlot = -1, TailLimit;
        public int[] Bone = Array.Empty<int>();
        public Matrix4x4[] Bind = Array.Empty<Matrix4x4>();
    }

    /// <summary>The named-bone layer's state: per part the resolved bone table (released by
    /// <see cref="Unskin"/>), per object how many times its part tree has been rebuilt, and the counters.</summary>
    private sealed class NamedBoneState
    {
        public readonly SkinBindState?[] Bind = new SkinBindState?[SceneDb.MaxParts];
        public readonly int[] TreeGen = new int[SceneDb.MaxObjects];
        public long Palettes, Lost;
        public int Said;
    }

    private static readonly NamedBoneState _named = new();

    /// <summary>This object's part range has been rebuilt, so every bone table resolved against it -- its own
    /// and every grafted piece's, which hold PART indices into it -- is stale. One counter, compared on the
    /// next solve: a piece is not walked here, because a piece may be seated after this edge.</summary>
    private static void TreeBumped(DbId obj)
    {
        if (SceneDb.Objects.Valid(obj)) _named.TreeGen[obj.Index]++;
    }

    /// <summary>The palette of a skin whose bone table is names: each slot's part comes from
    /// <see cref="ResolveBone"/> and its inverse bind from <see cref="SkinDef.SlotBind"/> where the file
    /// stated one and from the assembled rest pose where it did not. Row-vector throughout --
    /// <c>bind = meshRest * inverse(boneRest)</c>, and the slot is <c>bind * boneWorld * inverse(meshWorld)</c>.</summary>
    private static bool NamedPalette(int part, SkinDef skin, int slots, ref BonePalette dst, int slot = -1, bool freshSlot = true)
    {
        if (!Matrix4x4.Invert(SceneDb.PartWorld[part], out Matrix4x4 meshInv)) return false;
        SkinBindState? st = NamedBind(part, skin, slots);
        if (st == null) return false;
        int limit = Math.Min(slots, BoneCount);
        FillBonePalette(ref dst, st, limit, in meshInv, slot, freshSlot);
        _named.Palettes++;
        return true;
    }

    /// <summary>This part's named bone table, solved once and kept until the part, its skin or its anchor
    /// changes.</summary>
    private static SkinBindState? NamedBind(int part, SkinDef skin, int slots)
    {
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj) || slots <= 0) return null;
        DbId root = TreeRoot(obj);
        int anchor = SceneDb.ObjAttachPart[obj.Index];
        int gen = _named.TreeGen[root.Index];
        SkinBindState? st = _named.Bind[part];
        if (st != null && ReferenceEquals(st.Def, skin) && st.Bone.Length == slots
            && st.Anchor == anchor && st.Root == root.Index && st.RootGen == gen && st.BoneModel == null) return st;
        if (!RestWorldOfPart(part, out Matrix4x4 meshRest)) return null;
        st ??= new SkinBindState();
        if (st.Bone.Length != slots) { st.Bone = new int[slots]; st.Bind = new Matrix4x4[slots]; }
        st.Def = skin;
        st.BoneModel = null;
        st.RootId = root;
        st.Anchor = anchor;
        st.Root = root.Index;
        st.RootGen = gen;
        st.Count = 0;
        for (int b = 0; b < slots; b++)
        {
            string name = b < skin.BoneNames.Length ? skin.BoneNames[b] : string.Empty;
            int bp = ResolveBone(root, obj, name);
            Matrix4x4 bind = Matrix4x4.Identity;
            if (bp >= 0)
            {
                // A slot the FILE stated a bind for keeps it; only a slot with none is derived from the rest
                // pose, which is the engine's own division in PartSkin::PostProcess.
                if ((b < skin.SlotBind.Length ? skin.SlotBind[b] : null) is { } stated) bind = stated;
                else if (RestWorldOfPart(bp, out Matrix4x4 boneRest)
                         && Matrix4x4.Invert(boneRest, out Matrix4x4 inv)) bind = meshRest * inv;
                else bp = -1;
            }
            st.Bone[b] = bp;
            st.Bind[b] = bind;
            if (bp < 0 && name.Length != 0) NamedLost(part, name);
        }
        _named.Bind[part] = st;
        return st;
    }

    /// <summary>The part a bone name addresses: the owning skeleton (<see cref="TreeRoot"/>) first, as
    /// <c>PartSkin::PostProcess</c> resolves it, then the piece's own tree, which is where a model that is
    /// nobody's graft carries its own bones. -1 when neither answers.</summary>
    private static int ResolveBone(DbId root, DbId own, string name)
    {
        if (string.IsNullOrEmpty(name)) return -1;
        // FindPartIndexDFS @0x582750 answers index 0 for the name "root" whatever the tree holds -- the
        // topmost part of the composition, which is also what an unnamed weight pair defaults to.
        if (string.Equals(name, "root", StringComparison.OrdinalIgnoreCase)) return RootPart(root);
        int p = PartByName(root, name);
        if (p < 0 && root.Value != own.Value) p = PartByName(own, name);
        return p;
    }

    /// <summary>A part's REST world in the composition's own space: its node's local transform, every parent
    /// part's, then the anchor chain a grafted piece rides -- the same tree <see cref="TreeRoot"/> stops at.
    /// The node locals, never the pose columns: the engine derives its bind from a tree it has just
    /// <c>Gob::Reset</c>, so a creature caught mid-animation must bind the same way.</summary>
    private static bool RestWorldOfPart(int part, out Matrix4x4 world)
    {
        world = Matrix4x4.Identity;
        for (int p = part, hop = 0; hop < MaxRestHops; hop++)
        {
            if ((uint)p >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) return false;
            ModelDef? m = SceneDb.PartModel[p];
            int node = SceneDb.PartNode[p];
            if (m == null || (uint)node >= (uint)m.Nodes.Length) return false;
            NodeDef nd = m.Nodes[node];
            world *= Matrix4x4.CreateScale(nd.Scale) * Matrix4x4.CreateFromQuaternion(nd.Orientation)
                   * Matrix4x4.CreateTranslation(nd.Position);
            int up = SceneDb.PartParent[p];
            if (up >= 0) { p = up; continue; }
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj)
                || (SceneDb.ObjSeamFlags[obj.Index] & (uint)SeamFlag.Composed) == 0
                || !SceneDb.Objects.Valid(SceneDb.ObjAttachTo[obj.Index])) return true;
            int at = SceneDb.ObjAttachPart[obj.Index];
            if (at < 0) return true;
            p = at;
        }
        return false;
    }

    /// <summary>Hops the rest walk follows before it refuses. A bound on a part chain crossed by graft
    /// anchors: a humanoid's deepest bone is a dozen links, a composition a handful deep.</summary>
    private const int MaxRestHops = 256;

    /// <summary>A bone name no part of the composition carries: that slot deforms nothing, so the vertices
    /// weighted to it stay in their bind pose. Named for the first few, counted always -- this is a property
    /// of the content, which is why it is reported rather than refused.</summary>
    private static void NamedLost(int part, string name)
    {
        _named.Lost++;
        if (_named.Said >= MaxLostBoneSaid) return;
        _named.Said++;
        ModelDef? m = SceneDb.PartModel[part];
        _log?.Info($"DbAnim: skin bone \"{name}\" of \"{m?.Name ?? "-"}\" resolves to no part of the "
                 + "composition -- the vertices weighted to it stay in their BIND POSE. Counted on [dbanim] "
                 + "as skin-lostbone.");
    }

    private const int MaxLostBoneSaid = 8;

    /// <summary>The named-bone layer's half of the skin period line.</summary>
    private static string SkinNamePeriod()
        => (_named.Palettes == 0 ? "" : $", {_named.Palettes} named")
         + (_named.Lost == 0 ? "" : $", {_named.Lost} skin-lostbone");

    /// <summary>The parent's root part, which is what <c>Gob::AttachToObject</c> resolves a NULL part name to.</summary>
    private static int RootPart(DbId up)
    {
        int first = SceneDb.ObjPartFirst[up.Index];
        return SceneDb.ObjPartCount[up.Index] > 0 && (uint)first < SceneDb.MaxParts
               && SceneDb.Parts.LiveAt(first) ? first : -1;
    }
}
