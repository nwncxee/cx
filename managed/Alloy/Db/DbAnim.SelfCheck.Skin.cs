using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Runtime.CompilerServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The skin half of <see cref="DbAnim"/>'s suite: the bone palettes, the two forms of the bone
/// table, what a GRAFTED piece's bones resolve against, and the part-boundary stitch. Reached from
/// <c>DbAnim.SelfCheck.cs</c>'s <c>SelfCheck</c>, which is the suite's one entry point.</summary>
public static unsafe partial class DbAnim
{
    // ================= 6: skin palettes =================

    /// <summary>A two-bone palette against hand-computed matrices. The subject is a skinmesh at the chain's
    /// leaf whose bones are <c>root</c> and <c>mid</c>, with an identity bind pose: bone 0's matrix must then
    /// be "root expressed in the mesh's space", which for this chain is a translation of -2 along Z.</summary>
    private static void Skin(Checker check)
    {
        check.Expect(BoneNameOf("root").Same == 1 && BoneNameOf("Cloak_g").Same == 2 && BoneNameOf("CL1_g").Same == 3 && BoneNameOf("cm1_g").Same == 7
                     && BoneNameOf("cr4_g").Same == 14 && BoneNameOf("pelvis_g").Same == 15 && BoneNameOf("neck_g").Same == 16 && BoneNameOf("lbicep_g").Same == 17
                     && BoneNameOf("lforearm_g").Same == 18 && BoneNameOf("rbicep_g").Same == 19 && BoneNameOf("rforearm_g").Same == 20
                     && BoneNameOf("lthigh_g").Same == 21 && BoneNameOf("lshin_g").Same == 22 && BoneNameOf("lfoot_g").Same == 23
                     && BoneNameOf("rthigh_g").Same == 24 && BoneNameOf("rshin_g").Same == 25 && BoneNameOf("rfoot_g").Same == 26
                     && BoneNameOf("lhand_g").Same == 27 && BoneNameOf("rhand_g").Same == 28,
                     "the bones that Rust knows by number (skins::bone) have those numbers");
        ModelDef m = Chain();
        m.Nodes[2].Kind = NodeKind.Skin;
        m.Nodes[2].Mesh = new MeshDef { Positions = new[] { Vector3.Zero } };
        m.Nodes[2].Skin = new SkinDef
        {
            BoneNodes = new[] { 0, 1 },
            BindRotation = new[] { Quaternion.Identity, Quaternion.Identity },
            BindTranslation = new[] { Vector3.Zero, Vector3.Zero },
            Weights = new[] { new Vector4(1f, 0f, 0f, 0f) },
            Bones = new[] { 0u },
        };
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = Subject(m, scene, out int first);
        Moved(obj.Index);
        ComposeObject(obj);

        BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
        try
        {
            check.Expect(SkinPalette(first + 2, dst), "a skinmesh solves a palette");
            // bone 0 is `root` at the object's origin; the mesh is at (0,0,2), so root in mesh space is
            // (0,0,-2). A transposed store would put -2 in m[11] and leave m[14] at 0.
            check.Expect(Math.Abs((*dst)[0].M41) < 1e-4f && Math.Abs((*dst)[0].M42) < 1e-4f
                         && Math.Abs((*dst)[0].M43 + 2f) < 1e-4f,
                         "bone 0 is its node expressed in the SKINMESH's space, translation in 12..14");
            check.Expect(Math.Abs((*dst)[0].M11 - 1f) < 1e-4f && Math.Abs((*dst)[0].M22 - 1f) < 1e-4f
                         && Math.Abs((*dst)[0].M33 - 1f) < 1e-4f && (*dst)[0].M44 == 1f,
                         "...with an identity rotation for an unrotated chain");
            // bone 1 is `mid`, one link closer: (0,0,-1).
            check.Expect(Math.Abs((*dst)[1].M43 + 1f) < 1e-4f, "bone 1 is one link closer to the mesh");
            // An unused slot is the identity, not the previous part's matrices.
            check.Expect((*dst)[2].M11 == 1f && (*dst)[2].M44 == 1f, "an unused bone slot is the identity");

            // ...and the same thing under a ROTATED chain, against an oracle taken from the columns rather
            // than hand-worked: with an identity bind pose, a bone's matrix must carry its node's origin to
            // where that origin sits in the SKINMESH's space. This is the case a transposed or wrongly
            // associated product passes every identity test and fails.
            SceneDb.PartRot[first + 1] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2f);
            SceneDb.PartPos[first + 1] = new Vector3(1f, 0f, 1f);
            Moved(obj.Index);
            ComposeObject(obj);
            check.Expect(SkinPalette(first + 2, dst), "a rotated chain still solves");
            Matrix4x4.Invert(SceneDb.PartWorld[first + 2], out Matrix4x4 inv);
            for (int b = 0; b < 2; b++)
            {
                int bp = first + b;
                Vector3 want = Vector3.Transform(
                    new Vector3(SceneDb.PartWorld[bp].M41, SceneDb.PartWorld[bp].M42, SceneDb.PartWorld[bp].M43), inv);
                var bm = (*dst)[b];
                check.Expect(NearV(Vector3.Transform(Vector3.Zero, bm), want),
                             $"bone {b} carries its node's origin to the skinmesh's space under a rotated chain");
            }
        }
        finally { NativeMemory.Free(dst); }

        Drop(obj);
        SceneDb.Scenes.Free(scene);
        BoneTableForm(check);
        BoneMapOfRoot(check);
        SurfaceOfBody(check);
        GraftedBoneNames(check);
        HostRetree(check);
        BoundaryStitch(check);
    }

    /// <summary>A graft's bone table holds PART indices into the SKELETON's range, so a host re-tree -- which
    /// re-tenants exactly those indices and never touches the graft's own parts -- must not leave the table
    /// standing. Oracle: the world columns recorded at rest after the re-tree, against the part the name
    /// resolves to NOW and against the one it used to.</summary>
    private static void HostRetree(Checker check)
    {
        ModelDef? pm = MdlParser.Parse(System.Text.Encoding.ASCII.GetBytes(GraftSkinModel),
                                       "cx_selfcheck_skinned", out _);
        if (pm == null || pm.Nodes.Length != 3) { check.Expect(false, "the ASCII skin fixture parses"); return; }
        DbId scene = SceneDb.Scenes.Alloc();
        ModelDef bm = Chain();
        DbId body = Subject(bm, scene, out int bodyFirst);
        DbId piece = Subject(pm, scene, out int first);
        int pi = piece.Index, mesh = first + 2;
        SceneDb.PartParent[mesh] = first;
        ScanTree(pi);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");
        SceneDb.SetAttachTo(pi, body);
        SceneDb.SetAttachPart(pi, bodyFirst);
        Moved(body.Index); ComposeObject(body);
        Moved(pi); ComposeObject(piece);

        BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
        try
        {
            check.Expect(SkinPalette(mesh, dst), "the graft solves a palette against the first tree");
            // The re-tree: the same part range, each part now instancing the OTHER node, which is what a
            // rebuild of the host's tree does to the indices the graft's table holds.
            SceneDb.PartNode[bodyFirst + 1] = 2;
            SceneDb.PartNode[bodyFirst + 2] = 1;
            SceneDb.PartPos[bodyFirst + 1] = bm.Nodes[2].Position;
            SceneDb.PartPos[bodyFirst + 2] = bm.Nodes[1].Position;
            TreeChanged(body);
            ComposeObject(body);
            Moved(pi); ComposeObject(piece);
            int now = bodyFirst + 2, before = bodyFirst + 1;
            Matrix4x4 meshRest = SceneDb.PartWorld[mesh];
            Matrix4x4 nowRest = SceneDb.PartWorld[now], beforeRest = SceneDb.PartWorld[before];
            SceneDb.PartPos[now] = new Vector3(1f, 2f, 1f);
            Moved(body.Index); ComposeObject(body);
            Moved(pi); ComposeObject(piece);
            check.Expect(SkinPalette(mesh, dst), "...and again after the host re-trees");
            check.Expect(NearV(SlotPos(dst, 0), WantSlot(meshRest, nowRest, mesh, now)),
                         $"a host re-tree re-resolves the graft's bone table: slot 0 is the part \"mid\" "
                         + $"names NOW ({SlotPos(dst, 0)}, want {WantSlot(meshRest, nowRest, mesh, now)})");
            check.Expect(!NearV(SlotPos(dst, 0), WantSlot(meshRest, beforeRest, mesh, before)),
                         "...and not the part index the table was solved against");
        }
        finally { NativeMemory.Free(dst); }

        Unskin(mesh);
        SceneDb.PieceDropAll(body);
        SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
        SceneDb.SetAttachTo(pi, default);
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>An ASCII piece whose <c>weights</c> block names one bone of the SKELETON it is grafted onto
    /// ("mid"), one of its own file ("gmid") and one nothing carries ("nobone"). Three nodes in the shape
    /// <see cref="Subject"/> seats, with the skinmesh a SIBLING of the local bone so moving that bone does not
    /// carry the mesh with it.</summary>
    private const string GraftSkinModel = """
        newmodel cx_selfcheck_skinned
        beginmodelgeom cx_selfcheck_skinned
          node dummy groot
            parent NULL
          endnode
          node dummy gmid
            parent groot
            position 0.0 0.0 1.0
          endnode
          node skin gskin
            parent groot
            position 0.0 1.0 0.0
            verts 3
              0.0 0.0 0.0
              1.0 0.0 0.0
              0.0 1.0 0.0
            tverts 3
              0.0 0.0 0.0
              1.0 0.0 0.0
              0.0 1.0 0.0
            faces 1
              0 1 2 1 0 1 2 1
            weights 3
              mid 1.0
              gmid 1.0
              nobone 1.0
          endnode
        endmodelgeom
        donemodel cx_selfcheck_skinned
        """;

    /// <summary>A grafted ASCII piece resolves its bone NAMES against the skeleton it hangs off, then its own
    /// tree, leaves a name nothing carries at identity, and binds against the ASSEMBLED rest pose, so a
    /// re-anchored piece is still at rest. Oracles: <see cref="GraftSkinModel"/>'s authored text for the
    /// names, and the world columns RECORDED AT REST for the palettes (<see cref="WantSlot"/>).</summary>
    private static void GraftedBoneNames(Checker check)
    {
        ModelDef? pm = MdlParser.Parse(System.Text.Encoding.ASCII.GetBytes(GraftSkinModel),
                                       "cx_selfcheck_skinned", out string? err);
        check.Expect(pm != null, $"the ASCII skin fixture parses ({err ?? "no error"})");
        if (pm == null || pm.Nodes.Length != 3) { check.Expect(false, "...into three nodes"); return; }
        SkinDef? sk = pm.Nodes[2].Skin;
        check.Expect(sk != null && sk.BoneNames.Length == 3,
                     $"...keeping the three authored bone names (got {sk?.BoneNames.Length ?? -1})");
        if (sk == null || sk.BoneNames.Length != 3) return;
        check.Expect(string.Equals(sk.BoneNames[0], "mid", StringComparison.OrdinalIgnoreCase)
                     && string.Equals(sk.BoneNames[1], "gmid", StringComparison.OrdinalIgnoreCase)
                     && string.Equals(sk.BoneNames[2], "nobone", StringComparison.OrdinalIgnoreCase),
                     "...in the weights block's first-seen order");
        check.Expect(sk.BoneNodes[0] < 0 && sk.BoneNodes[1] == 1,
                     "...and only the LOCAL name resolves to a node of the piece's own file");

        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out int bodyFirst);
        DbId piece = Subject(pm, scene, out int first);
        int pi = piece.Index, mesh = first + 2, localBone = first + 1, extBone = bodyFirst + 1;
        // the skinmesh is the local bone's SIBLING, as the fixture's node tree says
        SceneDb.PartParent[mesh] = first;
        // ...and so is the body's leaf, so the external bone this piece names ("mid") is NOT an ancestor of
        // the anchor: a bone that carries the whole piece with it moves the mesh too, and every palette is
        // then the identity whether the name resolved or not.
        SceneDb.PartParent[bodyFirst + 2] = bodyFirst;
        ScanTree(pi);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");

        BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
        try
        {
            for (int pass = 0; pass < 2; pass++)
            {
                // pass 0 anchors the piece on the body's LEAF, pass 1 on its MID: the chain the bind is
                // composed along differs, and a bind cached from the first anchor is wrong for the second.
                int anchor = pass == 0 ? bodyFirst + 2 : bodyFirst;
                for (int k = 0; k < 3; k++) SceneDb.PartPos[bodyFirst + k] = SceneDb.PartModel[bodyFirst + k]!.Nodes[k].Position;
                for (int k = 0; k < 3; k++) SceneDb.PartPos[first + k] = pm.Nodes[k].Position;
                SceneDb.SetAttachTo(pi, body);
                SceneDb.SetAttachPart(pi, anchor);
                Moved(body.Index); ComposeObject(body);
                Moved(pi); ComposeObject(piece);
                string at = pass == 0 ? "the body's leaf" : "the body's root";

                Matrix4x4 meshRest = SceneDb.PartWorld[mesh];
                Matrix4x4 extRest = SceneDb.PartWorld[extBone], localRest = SceneDb.PartWorld[localBone];
                check.Expect(SkinPalette(mesh, dst), $"a grafted ASCII piece solves a palette on {at}");
                for (int b = 0; b < 3; b++)
                    check.Expect(Math.Abs((*dst)[b].M41) < 1e-4f && Math.Abs((*dst)[b].M42) < 1e-4f
                                 && Math.Abs((*dst)[b].M43) < 1e-4f && Math.Abs((*dst)[b].M11 - 1f) < 1e-4f,
                                 $"...and at REST every slot is the identity (slot {b}, on {at})");

                // the EXTERNAL bone moves: the body's own "mid", which no node of the piece's file carries
                SceneDb.PartPos[extBone] = new Vector3(1f, 2f, 1f);
                Moved(body.Index); ComposeObject(body);
                Moved(pi); ComposeObject(piece);
                check.Expect(SkinPalette(mesh, dst), $"...and again once the external bone moves (on {at})");
                check.Expect(NearV(SlotPos(dst, 0), WantSlot(meshRest, extRest, mesh, extBone)),
                             $"slot 0 is the SKELETON's bone carried into the mesh's space, not the identity a "
                             + $"lost name leaves (on {at}): got {SlotPos(dst, 0)}, want {WantSlot(meshRest, extRest, mesh, extBone)}");
                check.Expect(SlotPos(dst, 0).Length() > 1e-3f, $"...which is not the identity (on {at})");
                check.Expect(NearV(SlotPos(dst, 2), Vector3.Zero),
                             $"...while the name nothing carries stays identity (on {at})");

                // ...and the LOCAL bone moves on its own, with the mesh its sibling, so it cannot ride along
                SceneDb.PartPos[localBone] = new Vector3(0f, 0f, 3f);
                Moved(pi); ComposeObject(piece);
                check.Expect(SkinPalette(mesh, dst), $"...and again once the local bone moves (on {at})");
                check.Expect(NearV(SlotPos(dst, 1), WantSlot(meshRest, localRest, mesh, localBone)),
                             $"slot 1 is the piece's OWN bone, resolved in its own tree (on {at}): "
                             + $"got {SlotPos(dst, 1)}, want {WantSlot(meshRest, localRest, mesh, localBone)}");
                check.Expect(SlotPos(dst, 1).Length() > 1e-3f, $"...which is not the identity either (on {at})");
            }
        }
        finally { NativeMemory.Free(dst); }

        Unskin(mesh);
        SceneDb.PieceDropAll(body);
        SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
        SceneDb.SetAttachTo(pi, default);
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>A palette slot's translation, as the stage holds it.</summary>
    private static Vector3 SlotPos(BonePalette* dst, int b) => (*dst)[b].Translation;

    /// <summary>Where a bone's origin must land in the skinmesh's space, from the world columns the compose
    /// wrote: <c>meshRest * inverse(boneRest) * boneWorld * inverse(meshWorld)</c>, with the two rest matrices
    /// recorded while the composition was AT rest. The oracle for every grafted-skin expectation.</summary>
    private static Vector3 WantSlot(in Matrix4x4 meshRest, in Matrix4x4 boneRest, int mesh, int bone)
    {
        if (!Matrix4x4.Invert(boneRest, out Matrix4x4 boneRestInv)
            || !Matrix4x4.Invert(SceneDb.PartWorld[mesh], out Matrix4x4 meshInv)) return new Vector3(float.NaN);
        Matrix4x4 w = meshRest * boneRestInv * SceneDb.PartWorld[bone] * meshInv;
        return new Vector3(w.M41, w.M42, w.M43);
    }

    /// <summary>A compiled bone map names nodes of the TREE ROOT (<see cref="TreeRoot"/>): for a piece
    /// <c>Gob::Append</c> grafted, the body's skeleton; for a separately attached gob (a robe) its own model.
    /// The piece hangs off the body's leaf, so its own node 2 sits 2 m above the skeleton's. Then the freeze:
    /// only the BODY moves and the piece's staged palette must follow -- a rider is never <c>Moved</c> itself.</summary>
    private static void BoneMapOfRoot(Checker check)
    {
        ModelDef pm = Chain();
        pm.Nodes[1].Kind = NodeKind.Skin;
        pm.Nodes[1].Mesh = new MeshDef { Positions = new[] { Vector3.Zero } };
        pm.Nodes[1].Skin = new SkinDef
        {
            BoneNodes = new[] { -1, -1, 0 },
            BoneNodesAreMap = true,
            BindRotation = new[] { Quaternion.Identity, Quaternion.Identity, Quaternion.Identity },
            BindTranslation = new[] { Vector3.Zero, Vector3.Zero, Vector3.Zero },
            Weights = new[] { new Vector4(1f, 0f, 0f, 0f) },
            Bones = new[] { 0u },
        };
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(Chain(), scene, out int bodyFirst);
        DbId piece = Subject(pm, scene, out int first);
        int pi = piece.Index, mesh = first + 1;
        ScanTree(pi);
        SceneDb.SetAttachTo(pi, body);
        SceneDb.SetAttachPart(pi, bodyFirst + 2);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");
        Moved(body.Index); ComposeObject(body);
        Moved(pi); ComposeObject(piece);

        Vector3 Want(int bone)
        {
            Matrix4x4.Invert(SceneDb.PartWorld[mesh], out Matrix4x4 inv);
            return Vector3.Transform(SceneDb.PartWorld[bone].Translation, inv);
        }
        BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
        try
        {
            Vector3 want = Want(bodyFirst + 2);
            check.Expect(SkinPalette(mesh, dst) && NearV(new Vector3((*dst)[0].M41, (*dst)[0].M42, (*dst)[0].M43), want),
                         $"an appended piece's bone map names the BODY's node, not its own "
                         + $"(got {(*dst)[0].M41:F2},{(*dst)[0].M42:F2},{(*dst)[0].M43:F2}, want {want.X:F2},{want.Y:F2},{want.Z:F2})");
            SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
            want = Want(first + 2);
            check.Expect(SkinPalette(mesh, dst) && NearV(new Vector3((*dst)[0].M41, (*dst)[0].M42, (*dst)[0].M43), want),
                         "...and an ATTACHED gob's (a robe's) names its own, its tree being its own");
            SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;

            Moved(body.Index); Finish(body);
            SceneDb.PartPos[bodyFirst + 1] = new Vector3(1f, 2f, 1f);
            Moved(body.Index); Finish(body);
            int at = SceneDb.PartBoneBase[mesh];
            float* st = at < 0 ? null : (float*)Unsafe.AsPointer(ref AlloyRenderer.DbBoneStage(at / BoneCount));
            want = Want(bodyFirst + 2);
            check.Expect(st != null && NearV(new Vector3(st[12], st[13], st[14]), want),
                         "a riding piece's palette follows the BODY's pose, not frozen at its first solve "
                         + (st == null ? "(no slot)" : $"(got {st[12]:F2},{st[13]:F2},{st[14]:F2}, want {want.X:F2},{want.Y:F2},{want.Z:F2})"));
        }
        finally { NativeMemory.Free(dst); }
        Unskin(mesh);
        SceneDb.PieceDropAll(body);
        SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
        SceneDb.SetAttachTo(pi, default);
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>Water leaves a body where its meshes are. A rigid hand is 0.6 m out from <c>mid</c>, and a skinned mesh of a
    /// grafted piece rides the body's <c>leaf</c>. Oracle: the fixture's own numbers, one place per mesh, and again after both
    /// bones moved.</summary>
    private static void SurfaceOfBody(Checker check)
    {
        ModelDef bm = Chain(), pm = Chain();
        bm.Nodes[1].Kind = NodeKind.TriMesh;
        bm.Nodes[1].Mesh = new MeshDef { Positions = new[] { new Vector3(0.6f, 0f, 0f) }, BMax = new Vector3(0.6f, 0f, 0f) };
        pm.Nodes[1].Kind = NodeKind.Skin;
        pm.Nodes[1].Mesh = new MeshDef { Positions = new[] { new Vector3(0f, 0.1f, 0f) }, BMax = new Vector3(0f, 0.6f, 0f) };
        pm.Nodes[1].Skin = new SkinDef
        {
            BoneNodes = new[] { -1, -1, 0 },
            BoneNodesAreMap = true,
            BindRotation = new[] { Quaternion.Identity, Quaternion.Identity, Quaternion.Identity },
            BindTranslation = new[] { Vector3.Zero, Vector3.Zero, Vector3.Zero },
            Weights = new[] { new Vector4(1f, 0f, 0f, 0f) },
            Bones = new[] { 0u },
        };
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(bm, scene, out int bodyFirst), piece = Subject(pm, scene, out int first);
        int pi = piece.Index, hand = bodyFirst + 1, skin = first + 1;
        foreach ((int p, PartKind kind, MeshDef mesh) in new[] { (hand, PartKind.Mesh, bm.Nodes[1].Mesh!), (skin, PartKind.Skin, pm.Nodes[1].Mesh!) })
        {
            SceneDb.PartKindOf[p] = kind;
            SceneDb.PartMeshDef[p] = mesh;
            SceneDb.PartLodTree[p] = 0;
        }
        ScanTree(pi);
        SceneDb.SetAttachTo(pi, body);
        SceneDb.SetAttachPart(pi, bodyFirst + 2);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");
        Moved(body.Index); Finish(body);
        Moved(pi); Finish(piece);

        void Spots(string when, Vector3 wantHand, Vector3 wantSkin)
        {
            int hands = 0, skins = 0, off = 0;
            Vector3 stray = default;
            for (uint f = 0; f < 64; f++)
            {
                if (!SurfaceSpot(body, 0.14f, 9f, f, out Vector3 at, out int parts) || parts != 2) { off++; continue; }
                if (NearV(at, wantHand)) hands++;
                else if (NearV(at, wantSkin)) skins++;
                else { off++; stray = at; }
            }
            check.Expect(hands > 0 && skins > 0 && off == 0,
                         $"{when}, water leaves a body from its meshes alone (hand {hands}, skin {skins}, elsewhere {off}, at {stray})");
        }
        Spots("at rest", new Vector3(0.6f, 0f, 1f), new Vector3(0f, 0.1f, 2f));
        SceneDb.PartPos[bodyFirst + 1] = new Vector3(1f, 2f, 1.5f);
        Moved(body.Index); Finish(body);
        Spots("posed", new Vector3(1.6f, 2f, 1.5f), new Vector3(1f, 2.1f, 2.5f));
        bool low = true;
        for (uint f = 0; f < 64; f++) low &= !SurfaceSpot(body, 0.14f, 1.2f, f, out _, out _);
        check.Expect(low, "...and from none above the wet line");

        Unskin(skin);
        SceneDb.PieceDropAll(body);
        SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
        SceneDb.SetAttachTo(pi, default);
        foreach (int p in new[] { hand, skin }) { SceneDb.PartMeshDef[p] = null; SceneDb.PartKindOf[p] = PartKind.Dummy; }
        Drop(piece);
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>The look-at EASES as the engine's generated two-key track does: one 0.05 s step covers a fifth
    /// of the turn toward a target off to the side, and the head settles on the aim; the end fades back.</summary>
    private static void LookAtEase(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = Subject(Chain(), scene, out int first);
        DbId target = Subject(Chain(), scene, out _);
        SceneDb.ObjPos[target.Index] = new Vector3(-10f, 0f, 2f);   // yaw +90 (yaw 0 faces +Y), clamped to 60
        ComposeObject(obj);
        ComposeObject(target);
        LookAtBegin(obj, target, "leaf", "leaf", 60f, 30f, 0f);
        int head = first + 2;
        float Yaw() => MathF.Atan2(2f * (SceneDb.PartRot[head].W * SceneDb.PartRot[head].Z), 1f - 2f * SceneDb.PartRot[head].Z * SceneDb.PartRot[head].Z) * (180f / MathF.PI);
        LookAtStep(obj, 0.05f);
        float one = Yaw();
        check.Expect(one > 5f && one < 20f, $"one look-at step turns the head part of the way (yaw {one:F1}), not a snap");
        for (int k = 0; k < 60; k++) LookAtStep(obj, 0.05f);
        check.Expect(MathF.Abs(Yaw() - 60f) < 2f, $"...and settles on the clamped aim (yaw {Yaw():F1})");
        LookAtEnd(obj);
        for (int k = 0; k < 10; k++) LookAtStep(obj, 0.05f);
        check.Expect(_stepRows[obj.Index].Look == StepLooks.None, "an ended look fades out and lets go");

        fixed (byte* leaf = "leaf\0"u8)
        {
            BeginLookAt(obj, obj, leaf, 5, leaf, 5, 60f, 30f, 0.25f, 1e9f);
            bool measured = LookAtMeasure(obj, Vector3.UnitX, out float wy, out float wp);
            check.Expect(measured && MathF.Abs(wy + 90f) < 0.1f && MathF.Abs(wp) < 0.1f,
                $"byte* BeginLookAt trims NUL and LookAtMeasure answers east yaw -90 (got {wy:F1})");
            LookAtAim(obj, -45f, 0f);
            LookAtStep(obj, 0.25f);
            check.Expect(Yaw() < -20f, $"byte* LookAtAim steers head toward -45 yaw (got {Yaw():F1})");
            LookAtClear(obj.Index);
        }

        // Whom it looks at has other clothes on, and the part it held is nobody's or a stranger's: the one of the same name takes its place.
        LookAtBegin(obj, target, "leaf", "leaf", 60f, 30f, 0f);
        ref StepLook look = ref _looks[obj.Index];
        DbId leafNow = look.At;
        DbId dead = DbId.Make(leafNow.Index, leafNow.Gen + 1);
        look.At = dead;
        LookAtStep(obj, 0.05f);
        check.Expect(look.At == leafNow && _stepRows[obj.Index].Look == StepLooks.Active, $"a look goes on at the part of the same name ({look.At.Value:X}, want {leafNow.Value:X})");
        LookAtBegin(obj, target, "leaf", "mid", 60f, 30f, 0f);
        SceneDb.ObjModel[target.Index] = null;
        look.At = dead;
        LookAtStep(obj, 0.05f);
        check.Expect(_stepRows[obj.Index].Look == (StepLooks.Active | StepLooks.Ending), "...and is over when there is none");
        LookAtClear(obj.Index);

        Drop(target);
        Drop(obj);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>The two forms of <see cref="SkinDef.BoneNodes"/>, over a file that states NO bind pose -- the
    /// shape of every stock cloak, tail and wing, where the derived bind runs. One bone, node <c>mid</c>: the
    /// ASCII form says that as the slot LIST {1}, the compiled binary as the bone MAP {-1,0,-1}, and both must
    /// put <c>mid</c> in slot 0, though the list's length and its largest entry plus one disagree (1 vs 2).</summary>
    private static void BoneTableForm(Checker check)
    {
        // form 2: the compiled binary's map WITH its bind arrays, which are per NODE (ExecuteSkinGPU reads
        // them at the slot's part index) -- slot 0 is node 1, so entry 1 is the bind and 0/2 are poison
        var poison = new Vector3(9f);
        for (int form = 0; form < 3; form++)
        {
            ModelDef m = Chain();
            m.Nodes[2].Kind = NodeKind.Skin;
            m.Nodes[2].Mesh = new MeshDef { Positions = new[] { Vector3.Zero } };
            m.Nodes[2].Skin = new SkinDef
            {
                BoneNodes = form == 0 ? new[] { 1 } : new[] { -1, 0, -1 },
                BoneNodesAreMap = form != 0,
                BindRotation = form == 2 ? new[] { Quaternion.Identity, Quaternion.Identity, Quaternion.Identity } : Array.Empty<Quaternion>(),
                BindTranslation = form == 2 ? new[] { poison, Vector3.Zero, poison } : Array.Empty<Vector3>(),
                Weights = new[] { new Vector4(1f, 0f, 0f, 0f) },
                Bones = new[] { 0u },
            };
            string what = form == 0 ? "slot list" : form == 1 ? "bone map" : "bone map with per-node bind arrays";
            // The skinmesh is a SIBLING of the bone here, not its child: a mesh that rides its own bone
            // would hold the identity whether the slot resolved or not. Subject() parents its three parts in
            // a chain, so the part tree is re-pointed with the model.
            m.Nodes[0].Children = new[] { 1, 2 };
            m.Nodes[1].Children = Array.Empty<int>();
            m.Nodes[2].Parent = 0;
            DbId scene = SceneDb.Scenes.Alloc();
            DbId obj = Subject(m, scene, out int first);
            SceneDb.PartParent[first + 2] = first;
            Moved(obj.Index);
            ComposeObject(obj);
            Matrix4x4 meshRest = SceneDb.PartWorld[first + 2], boneRest = SceneDb.PartWorld[first + 1];

            BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
            try
            {
                check.Expect(SkinPalette(first + 2, dst), $"a bind-poseless skin solves from the {what}");
                check.Expect(Math.Abs((*dst)[0].M41) < 1e-4f && Math.Abs((*dst)[0].M42) < 1e-4f
                             && Math.Abs((*dst)[0].M43) < 1e-4f && Math.Abs((*dst)[0].M11 - 1f) < 1e-4f,
                             $"...and its REST pose is the identity ({what})");
                // Move the LINK between the bone and the mesh, so the mesh travels and the bone does not:
                // the palette must then stop being the identity. The broken reading resolved slot 0 to
                // nothing and left the identity there, which is exactly the term this pins.
                SceneDb.PartPos[first + 1] = new Vector3(1f, 2f, 1f);
                Moved(obj.Index);
                ComposeObject(obj);
                check.Expect(SkinPalette(first + 2, dst), $"...and again once the bone moves ({what})");
                Matrix4x4.Invert(boneRest, out Matrix4x4 boneRestInv);
                Matrix4x4.Invert(SceneDb.PartWorld[first + 2], out Matrix4x4 meshInv);
                Matrix4x4 want = meshRest * boneRestInv * SceneDb.PartWorld[first + 1] * meshInv;
                check.Expect(NearV(new Vector3((*dst)[0].M41, (*dst)[0].M42, (*dst)[0].M43),
                                   new Vector3(want.M41, want.M42, want.M43)),
                             $"...slot 0 is MID carried into the mesh's space, not the identity ({what})");
                check.Expect(Math.Abs((*dst)[0].M41) + Math.Abs((*dst)[0].M42) + Math.Abs((*dst)[0].M43) > 1e-3f,
                             $"...which is not the identity a lost bone would leave ({what})");
            }
            finally { NativeMemory.Free(dst); }
            Drop(obj);
            SceneDb.Scenes.Free(scene);
        }
    }

    /// <summary>A body whose skinmesh "askin" shares a ring with a grafted piece but is weighted to the
    /// skeleton's "root", while the bone "mid" (its sibling, so the mesh does not ride it) is what moves.
    /// Normals +Z, against the piece's +Y.</summary>
    private static ModelDef StitchBody(bool compiled)
    {
        var m = new ModelDef { Name = "cx_selfcheck_stitch_body", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "mid", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Dummy,
                          Position = new Vector3(0f, 0f, 1f) },
            new NodeDef { Name = "askin", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                          Mesh = Ring(new Vector3(0f, 1f, 0f), Vector3.UnitZ, Vector3.UnitX, 1f),
                          Skin = compiled ? MapBone() : OneBone("root") },
        };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;
        return m;
    }

    /// <summary>The grafted piece: "gskin" shares the body's ring (45 deg normal offset, smooth seam) but is
    /// weighted to "mid", so the ring comes apart when "mid" moves, and "glone" is a skinned part ten metres
    /// away with no partner at all. Its tangent lies in its own tangent plane 90 deg rotated in UV from the
    /// body's +X with handedness <paramref name="hand"/>.</summary>
    private static ModelDef StitchPiece(float hand)
    {
        var n = new Vector3(0f, 0.70710678f, 0.70710678f);
        var t = new Vector3(0f, 0.70710678f, -0.70710678f);
        var m = new ModelDef { Name = "cx_selfcheck_stitch_piece", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = "groot", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "glone", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                          Position = new Vector3(10f, 0f, 0f),
                          Mesh = Ring(new Vector3(0f, -1f, 0f), n, t, hand),
                          Skin = OneBone("mid") },
            new NodeDef { Name = "gskin", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                          Mesh = Ring(new Vector3(0f, -1f, 0f), n, t, hand),
                          Skin = OneBone("mid") },
        };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;
        return m;
    }

    /// <summary>One triangle whose first two corners are the SHARED ring -- the origin and (1,0,0) -- with
    /// <paramref name="third"/> its own corner and <paramref name="normal"/> on all three.</summary>
    private static MeshDef Ring(Vector3 third, Vector3 normal, Vector3 tangent, float hand)
    {
        var t = new Vector4(tangent, hand);
        var mesh = new MeshDef
        {
            Positions = new[] { Vector3.Zero, Vector3.UnitX, third },
            Normals = new[] { normal, normal, normal },
            Tangents = new[] { t, t, t },
            Indices = new uint[] { 0, 1, 2 },
        };
        mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.UnitY };
        return mesh;
    }

    /// <summary>The same three-vertex skin as a COMPILED file states it: a bone map (one entry per node,
    /// node 0 taking slot 0) with the per-node bind arrays, whose stated bind is half a metre off the rest
    /// pose -- so a derived bind and the authored one cannot be confused.</summary>
    private static SkinDef MapBone()
    {
        SkinDef s = OneBone("root");
        s.BoneNames = Array.Empty<string>();
        s.BoneNodes = new[] { 0, -1, -1 };
        s.BoneNodesAreMap = true;
        s.BindRotation = new[] { Quaternion.Identity, Quaternion.Identity, Quaternion.Identity };
        s.BindTranslation = new[] { new Vector3(0f, 0f, 0.5f), Vector3.Zero, Vector3.Zero };
        return s;
    }

    /// <summary>A three-vertex skin, every vertex fully weighted to one named bone.</summary>
    private static SkinDef OneBone(string bone) => new()
    {
        BoneNames = new[] { bone },
        BoneNodes = new[] { -1 },
        Weights = new[] { new Vector4(1f, 0f, 0f, 0f), new Vector4(1f, 0f, 0f, 0f), new Vector4(1f, 0f, 0f, 0f) },
        Bones = new uint[] { 0u, 0u, 0u },
        BoneIndices = new ushort[12],
        Influences = new[] { 1, 1, 1 },
    };

    /// <summary>The part-boundary heal: two skinned parts sharing a ring, weighted to different bones and
    /// normalled differently, come apart when posed and shade apart -- and after the stitch the ring deforms
    /// and shades as one, while a part with no partner keeps the geometry its file states. Oracles: the
    /// hand-written fixture, CPU skinning off the palette columns, and the arena's own vertex bytes.</summary>
    private static void BoundaryStitch(Checker check)
    {
        // pass 1 opposes the two rings' tangent handedness; pass 2 gives the body a COMPILED bone map whose
        // stated bind is not its rest pose.
        BoundaryStitch(check, 1f, false);
        BoundaryStitch(check, -1f, false);
        BoundaryStitch(check, 1f, true);
        BoundaryStitchPreservesUvAndCreases(check);
        BoundaryStitchSkipsSameObjectSiblings(check);
    }

    /// <inheritdoc cref="BoundaryStitch(Checker)"/>
    private static void BoundaryStitch(Checker check, float hand, bool compiled)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        DbId body = Subject(StitchBody(compiled), scene, out int bodyFirst);
        ModelDef pm = StitchPiece(hand);
        DbId piece = Subject(pm, scene, out int pieceFirst);
        int pi = piece.Index, skinA = bodyFirst + 2, skinB = pieceFirst + 2, lone = pieceFirst + 1;
        // Subject chains its three parts; these two trees are a root with two children.
        SceneDb.PartParent[skinA] = bodyFirst;
        SceneDb.PartParent[lone] = pieceFirst;
        SceneDb.PartParent[skinB] = pieceFirst;
        ScanTree(pi);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece would not link onto the body");
        SceneDb.SetAttachTo(pi, body);
        SceneDb.SetAttachPart(pi, bodyFirst);
        // the bone "mid" moves, which only the piece's ring is weighted to
        SceneDb.PartPos[bodyFirst + 1] = new Vector3(0f, 2f, 1f);
        Moved(body.Index); ComposeObject(body);
        Moved(pi); ComposeObject(piece);

        BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
        try
        {
            Vector3 a0 = PosedVertex(skinA, 0, dst), b0 = PosedVertex(skinB, 0, dst);
            check.Expect((a0 - b0).Length() > 1f,
                         $"as authored, the shared ring comes APART when posed -- that is the seam "
                         + $"({a0} against {b0})");

            // The corners NOBODY shares, posed before the stitch: a compiled part's own bind must still be
            // the one its file stated afterwards, to the bit.
            Vector3 keepA = PosedVertex(skinA, 2, dst), keepL = PosedVertex(lone, 2, dst);

            TreeChanged(body);
            SceneDb.PartPos[bodyFirst + 1] = new Vector3(0f, 2f, 1f);
            Moved(body.Index);
            Finish(body);
            check.Expect(PosedVertex(skinA, 2, dst) == keepA && PosedVertex(lone, 2, dst) == keepL,
                         $"a vertex no boundary touches poses IDENTICALLY after the stitch "
                         + $"({(compiled ? "compiled bind" : "derived bind")}: {PosedVertex(skinA, 2, dst)} "
                         + $"was {keepA})");
            check.Expect(StitchSkin(skinA) != null && StitchSkin(skinB) != null,
                         "a tree change owes the composition a stitch, and the step's tail runs it");
            check.Expect(StitchSkin(lone) == null,
                         "...and a skinned part with no partner is left exactly as its file states");
            check.Expect(ReferenceEquals(PartSkin(skinA), StitchSkin(skinA)),
                         "a stitched part's skin, as its feet are read, is the stitch its palette poses");

            a0 = PosedVertex(skinA, 0, dst); b0 = PosedVertex(skinB, 0, dst);
            check.Expect((a0 - b0).Length() < 1e-3f,
                         $"after the stitch the ring deforms as ONE ({a0} against {b0})");
            Vector3 a1 = PosedVertex(skinA, 1, dst), b1 = PosedVertex(skinB, 1, dst);
            check.Expect((a1 - b1).Length() < 1e-3f, $"...at both shared corners ({a1} against {b1})");
            // ...and the corner that is nobody's partner still rides the bone its file weighted it to.
            Vector3 own = PosedVertex(skinB, 2, dst);
            check.Expect((own - Vector3.Transform(pm.Nodes[2].Mesh!.Positions[2], SceneDb.PartWorld[skinB])).Length() > 1f,
                         "...while an unpartnered corner of the same mesh still follows its own bone");

            Vector3 na = ArenaNormal(skinA, 0), nb = ArenaNormal(skinB, 0);
            var wantN = new Vector3(0f, 0.38268343f, 0.92387953f); // 22.5 deg midpoint of +Z and (0,1,1)/sqrt2
            check.Expect(NearV(na, wantN) && NearV(nb, wantN),
                         $"the smooth shared ring's normals average to 22.5 deg in the arena ({na} against {nb})");
            check.Expect(NearV(ArenaNormal(skinB, 2), new Vector3(0f, 0.70710678f, 0.70710678f)),
                         "...and an unpartnered vertex keeps the normal it was authored with");

            // Tangents are NEVER averaged across independent UV charts: each side keeps its own UV orientation
            // and handedness, only re-orthogonalized onto the healed normal's tangent plane.
            Vector4 ta = ArenaTangent(skinA, 0), tb = ArenaTangent(skinB, 0);
            var wantTb = new Vector3(0f, 0.92387953f, -0.38268343f); // (0,1,-1)/sqrt2 projected onto wantN's plane
            check.Expect(NearT(ta, Vector3.UnitX) && ta.W == 1f,
                         $"the body keeps its +X UV tangent and +1 handedness ({ta})");
            check.Expect(NearT(tb, wantTb) && tb.W == hand,
                         $"the piece re-orthogonalizes its own tangent without twisting toward +X ({tb})");
            check.Expect(MathF.Abs(Vector3.Dot(na, new Vector3(ta.X, ta.Y, ta.Z))) < 0.01f
                         && MathF.Abs(Vector3.Dot(nb, new Vector3(tb.X, tb.Y, tb.Z))) < 0.01f,
                         "...leaving both tangent frames orthogonal to the healed normal");
        }
        finally { NativeMemory.Free(dst); }

        SceneDb.PieceDropAll(body);
        SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
        // The piece retires while it is still attached, which is the edge a re-equip takes: the neighbour it
        // leaves behind has a ring unified with vertices that no longer exist.
        _stitch.Due[body.Index] = false;
        Drop(piece);
        check.Expect(_stitch.Due[body.Index],
                     "retiring a grafted piece owes its composition a new stitch");
        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>Seam invariants: (1) matching weights and normals across rotated UV charts leave both parts
    /// untouched; (2) unifying mismatched weights across matching normals and rotated UV charts keeps the
    /// exact authored tangent in the arena; (3) a hard crease (&gt;60 deg) across grafted parts unifies skin
    /// weights so no gap opens when posed, while keeping each side's crisp normal. Oracles: hand-written
    /// tangents/normals read back from the arena and CPU-skinned positions.</summary>
    private static void BoundaryStitchPreservesUvAndCreases(Checker check)
    {
        var tRot = new Vector3(0.8660254f, 0.5f, 0f);

        // Case 1a: seamless neck/chest boundary with 30-deg rotated UV charts (matching weights & normals).
        {
            DbId scene = SceneDb.Scenes.Alloc();
            ModelDef bm = StitchBody(false);
            var pm = new ModelDef { Name = "cx_selfcheck_stitch_uv", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
            pm.Nodes = new[]
            {
                new NodeDef { Name = "groot", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
                new NodeDef { Name = "gpad", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Dummy },
                new NodeDef { Name = "gskin", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                              Mesh = Ring(new Vector3(0f, -1f, 0f), Vector3.UnitZ, tRot, 1f),
                              Skin = OneBone("root") },
            };
            for (int i = 0; i < pm.Nodes.Length; i++) pm.NodeByName[pm.Nodes[i].Name] = i;

            DbId body = Subject(bm, scene, out int bodyFirst);
            DbId piece = Subject(pm, scene, out int pieceFirst);
            int pi = piece.Index, skinA = bodyFirst + 2, skinB = pieceFirst + 2;
            SceneDb.PartParent[skinA] = bodyFirst;
            SceneDb.PartParent[skinB] = pieceFirst;
            ScanTree(pi);
            SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
            check.Expect(SceneDb.PieceLink(body, piece), "the rotated-UV piece links onto the body");
            SceneDb.SetAttachTo(pi, body);
            SceneDb.SetAttachPart(pi, bodyFirst);
            TreeChanged(body);
            Moved(body.Index);
            Finish(body);

            check.Expect(StitchSkin(skinA) == null && StitchSkin(skinB) == null
                         && SceneDb.PartRecipe[skinA] < 0 && SceneDb.PartRecipe[skinB] < 0,
                         "matching weights and normals across rotated UV charts leave both parts untouched");

            SceneDb.PieceDropAll(body);
            SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
            Drop(piece);
            Drop(body);
            SceneDb.Scenes.Free(scene);
        }

        // Case 1b: matching normals + 30-deg rotated UV charts with mismatched weights (publishes stitched skinB).
        {
            DbId scene = SceneDb.Scenes.Alloc();
            ModelDef bm = StitchBody(false);
            var pm = new ModelDef { Name = "cx_selfcheck_stitch_uv_gap", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
            pm.Nodes = new[]
            {
                new NodeDef { Name = "groot", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
                new NodeDef { Name = "gpad", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Dummy },
                new NodeDef { Name = "gskin", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                              Mesh = Ring(new Vector3(0f, -1f, 0f), Vector3.UnitZ, tRot, 1f),
                              Skin = OneBone("mid") },
            };
            for (int i = 0; i < pm.Nodes.Length; i++) pm.NodeByName[pm.Nodes[i].Name] = i;

            DbId body = Subject(bm, scene, out int bodyFirst);
            DbId piece = Subject(pm, scene, out int pieceFirst);
            int pi = piece.Index, skinA = bodyFirst + 2, skinB = pieceFirst + 2;
            SceneDb.PartParent[skinA] = bodyFirst;
            SceneDb.PartParent[skinB] = pieceFirst;
            ScanTree(pi);
            SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
            check.Expect(SceneDb.PieceLink(body, piece), "the rotated-UV gap piece links onto the body");
            SceneDb.SetAttachTo(pi, body);
            SceneDb.SetAttachPart(pi, bodyFirst);
            TreeChanged(body);
            Moved(body.Index);
            Finish(body);

            check.Expect(StitchSkin(skinA) == null && SceneDb.PartRecipe[skinA] < 0,
                         "the representative side needs no rewrite when normals already match");
            check.Expect(StitchSkin(skinB) != null, "the mismatched-weight side still receives a stitched skin");
            Vector4 tb = ArenaTangent(skinB, 0);
            check.Expect(NearT(tb, tRot) && tb.W == 1f,
                         $"a weight-only stitch across rotated UV charts preserves the authored tangent ({tb})");

            SceneDb.PieceDropAll(body);
            SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
            Drop(piece);
            Drop(body);
            SceneDb.Scenes.Free(scene);
        }

        // Case 2: 90-deg hard crease (+Z against +Y) across grafted parts with mismatched skin weights.
        {
            DbId scene = SceneDb.Scenes.Alloc();
            ModelDef bm = StitchBody(false);
            var pm = new ModelDef { Name = "cx_selfcheck_stitch_crease", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
            pm.Nodes = new[]
            {
                new NodeDef { Name = "groot", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
                new NodeDef { Name = "gpad", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Dummy },
                new NodeDef { Name = "gskin", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                              Mesh = Ring(new Vector3(0f, -1f, 0f), Vector3.UnitY, Vector3.UnitX, 1f),
                              Skin = OneBone("mid") },
            };
            for (int i = 0; i < pm.Nodes.Length; i++) pm.NodeByName[pm.Nodes[i].Name] = i;

            DbId body = Subject(bm, scene, out int bodyFirst);
            DbId piece = Subject(pm, scene, out int pieceFirst);
            int pi = piece.Index, skinA = bodyFirst + 2, skinB = pieceFirst + 2;
            SceneDb.PartParent[skinA] = bodyFirst;
            SceneDb.PartParent[skinB] = pieceFirst;
            ScanTree(pi);
            SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
            check.Expect(SceneDb.PieceLink(body, piece), "the hard-crease piece links onto the body");
            SceneDb.SetAttachTo(pi, body);
            SceneDb.SetAttachPart(pi, bodyFirst);
            TreeChanged(body);
            SceneDb.PartPos[bodyFirst + 1] = new Vector3(0f, 2f, 1f);
            Moved(body.Index);
            Finish(body);

            BonePalette* dst = (BonePalette*)NativeMemory.Alloc((nuint)sizeof(BonePalette));
            try
            {
                Vector3 a0 = PosedVertex(skinA, 0, dst), b0 = PosedVertex(skinB, 0, dst);
                check.Expect((a0 - b0).Length() < 1e-3f,
                             $"a hard crease still unifies skin weights so no gap opens ({a0} against {b0})");
            }
            finally { NativeMemory.Free(dst); }
            check.Expect(StitchSkin(skinA) == null && SceneDb.PartRecipe[skinA] < 0
                         && NearV(ArenaNormal(skinB, 0), Vector3.UnitY),
                         $"...while keeping each side's authored normal across the 90-deg crease "
                         + $"(skinB={ArenaNormal(skinB, 0)})");

            SceneDb.PieceDropAll(body);
            SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
            Drop(piece);
            Drop(body);
            SceneDb.Scenes.Free(scene);
        }
    }

    /// <summary>Sibling skinned sub-meshes inside ONE model (skin meeting hair, lashes, or undergarments in
    /// the same MDL) are never cross-stitched. Oracle: null stitch skins and untouched part recipes.</summary>
    private static void BoundaryStitchSkipsSameObjectSiblings(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        var nSibling = new Vector3(0f, 0.70710678f, 0.70710678f);
        var m = new ModelDef { Name = "cx_selfcheck_stitch_siblings", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        m.Nodes = new[]
        {
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = new[] { 1, 2 }, Kind = NodeKind.Dummy },
            new NodeDef { Name = "skin0", Index = 1, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                          Mesh = Ring(new Vector3(0f, 1f, 0f), Vector3.UnitZ, Vector3.UnitX, 1f),
                          Skin = OneBone("root") },
            new NodeDef { Name = "skin1", Index = 2, Parent = 0, Children = Array.Empty<int>(), Kind = NodeKind.Skin,
                          Mesh = Ring(new Vector3(0f, -1f, 0f), nSibling, Vector3.UnitX, 1f),
                          Skin = OneBone("root") },
        };
        for (int i = 0; i < m.Nodes.Length; i++) m.NodeByName[m.Nodes[i].Name] = i;

        DbId body = Subject(m, scene, out int first);
        int skin0 = first + 1, skin1 = first + 2;
        SceneDb.PartParent[skin0] = first;
        SceneDb.PartParent[skin1] = first;
        ScanTree(body.Index);
        TreeChanged(body);
        Moved(body.Index);
        Finish(body);

        check.Expect(StitchSkin(skin0) == null && StitchSkin(skin1) == null
                     && SceneDb.PartRecipe[skin0] < 0 && SceneDb.PartRecipe[skin1] < 0,
                     "sibling sub-meshes inside one model are never cross-stitched");

        Drop(body);
        SceneDb.Scenes.Free(scene);
    }

    /// <summary>One skinned vertex's posed WORLD position, skinned on the CPU as the vertex stage does: the
    /// weighted sum of the vertex through each bone matrix the palette holds, then the part's own world
    /// matrix. Independent of the stitch, which states weights and normals but never a position.</summary>
    private static Vector3 PosedVertex(int part, int vi, BonePalette* dst)
    {
        SkinDef? s = StitchSkin(part) ?? ModelSkin(part);
        MeshDef? mesh = ModelMesh(part);
        if (s == null || mesh == null || !SkinPalette(part, dst)) return new Vector3(float.NaN);
        Vector3 p = mesh.Positions[vi], acc = Vector3.Zero;
        Vector4 w = s.Weights[vi];
        for (int c = 0; c < 4; c++)
        {
            float wc = c == 0 ? w.X : c == 1 ? w.Y : c == 2 ? w.Z : w.W;
            if (wc <= 0f) continue;
            int b = s.BoneIndices[vi * 4 + c];
            acc += wc * Vector3.Transform(p, PaletteSlot(dst, b));
        }
        return Vector3.Transform(acc, SceneDb.PartWorld[part]);
    }

    /// <summary>One palette slot as a matrix, in the order <c>Store</c> wrote it.</summary>
    private static Matrix4x4 PaletteSlot(BonePalette* dst, int b) => (*dst)[b];

    /// <summary>The normal the ARENA holds for one of a part's vertices, in world terms: what the GPU will
    /// actually shade with, read back from the arena's own mirror rather than from any CPU copy.</summary>
    private static Vector3 ArenaNormal(int part, int vi)
    {
        int rec = SceneDb.PartRecipe[part];
        int range = rec >= 0 ? DrawRecipe.Range(rec) : SceneDb.PartMesh[part];
        if (range < 0 || !MeshArena.VertexProbe(range, vi, out _, out Vector3 n, out _, out _)) return Vector3.Zero;
        return Vector3.Normalize(Vector3.TransformNormal(n, SceneDb.PartWorld[part]));
    }

    /// <summary>The tangent frame the ARENA holds for one of a part's vertices, unpacked from the one word it
    /// uploaded -- so the assertion is on GPU bytes, not on a CPU copy.</summary>
    private static Vector4 ArenaTangent(int part, int vi)
    {
        int rec = SceneDb.PartRecipe[part];
        int range = rec >= 0 ? DrawRecipe.Range(rec) : SceneDb.PartMesh[part];
        if (range < 0 || !MeshArena.StreamProbe(range, vi, out uint packed, out _)) return default;
        return MeshArena.UnpackTangent(packed);
    }

    /// <summary>A packed tangent's direction against an expected one, inside the 10-bit lane's own step.</summary>
    private static bool NearT(Vector4 t, Vector3 want)
        => (new Vector3(t.X, t.Y, t.Z) - want).Length() < 0.01f;

    /// <summary>Mid-step <see cref="ComposeFor"/> from an animation event callback (and post-animate
    /// <see cref="PoseWritten"/> + <see cref="Settle"/>) must not leave a grafted skinmesh drawing with a
    /// current <c>PartWorld</c> and a previous-frame bone palette; a pure rigid root move still avoids
    /// redundant re-skinning.</summary>
    private static void SkinAfterMidStepCompose(Checker check, ExtenderLog log)
    {
        ModelDef pm = Chain();
        pm.Nodes[1].Kind = NodeKind.Skin;
        pm.Nodes[1].Mesh = new MeshDef { Positions = new[] { Vector3.Zero } };
        pm.Nodes[1].Skin = new SkinDef
        {
            BoneNodes = new[] { 0, -1, -1 },
            BoneNodesAreMap = true,
            BindRotation = new[] { Quaternion.Identity, Quaternion.Identity, Quaternion.Identity },
            BindTranslation = new[] { Vector3.Zero, Vector3.Zero, Vector3.Zero },
            Weights = new[] { new Vector4(1f, 0f, 0f, 0f) },
            Bones = new[] { 0u },
        };

        DbId scene = SceneDb.Scenes.Alloc();
        SetSceneGate(scene, true);
        DbId body = Subject(Chain(), scene, out int bodyFirst);
        DbId piece = Subject(pm, scene, out int first);
        int bi = body.Index, pi = piece.Index, mesh = first + 1;
        SceneDb.ObjFlags[bi] |= ObjFlag.Creature;
        ScanTree(pi);
        SceneDb.SetAttachTo(pi, body);
        SceneDb.SetAttachPart(pi, bodyFirst + 1);
        SceneDb.ObjSeamFlags[pi] |= (uint)SeamFlag.Composed;
        check.Expect(SceneDb.PieceLink(body, piece), "the piece links onto the body for mid-step compose check");

        nint shell = EventShell(check, log, body, out bool freshTables);
        byte* any = stackalloc byte[2];
        any[0] = (byte)'*'; any[1] = 0;
        _composeEvent.Obj = body;
        _composeEvent.Calls = 0;
        Listen(shell, (nint)(delegate* unmanaged<nint, byte*, nint, void>)&OnEventCompose, any);

        Vector3 SkinnedOrigin()
        {
            int at = SceneDb.PartBoneBase[mesh];
            if (at < 0) return new Vector3(float.NaN);
            Matrix4x4 b0 = AlloyRenderer.DbBoneStage(at / BoneCount)[0];
            return Vector3.Transform(Vector3.Transform(Vector3.Zero, b0), SceneDb.PartWorld[mesh]);
        }

        var before = PoseBefore; var after = PoseAfter;
        try
        {
            PlayAnimation(body, "wave", 1f, RunFlags.NoFadeIn | RunFlags.Loop, 0f);
            // Establish initial pose and staged bone palette before the event fires (t = 0 -> 0.15).
            _animAt[bi] = 0;
            StepObject(body, 0.15f, 0);
            check.Expect(SceneDb.PartBoneBase[mesh] >= 0 && NearV(SkinnedOrigin(), SceneDb.PartWorld[bodyFirst].Translation),
                         "initial step stages a consistent bone palette on the grafted piece");

            // Case 1: PoseLayer active, event callback calls ComposeFor(body) mid-step (t = 0.15 -> 0.35, crosses snd_one at 0.25).
            PoseBefore = &LayerPaced;
            PoseAfter = &LayerQuiet;
            int calls0 = _composeEvent.Calls;
            _animAt[bi] = 0;
            StepObject(body, 0.20f, 0);
            check.Expect(_composeEvent.Calls > calls0, "animation event callback ran ComposeFor(body) mid-step (PoseLayer on)");
            check.Expect(NearV(SkinnedOrigin(), SceneDb.PartWorld[bodyFirst].Translation),
                         $"grafted skinmesh palette stays synced with PartWorld after mid-step ComposeFor (PoseLayer on): "
                         + $"got {SkinnedOrigin()}, want {SceneDb.PartWorld[bodyFirst].Translation}");
            check.Expect((_flags[bi] & ObjAnim.SkinDue) == 0 && (_flags[pi] & ObjAnim.SkinDue) == 0,
                         "SkinDue is consumed after mid-step ComposeFor (PoseLayer on)");

            // Case 2: PoseLayer off, event callback calls ComposeFor(body) mid-step (t = 0.35 -> 1.10, crosses snd_two at 1.0).
            PoseBefore = null;
            PoseAfter = null;
            calls0 = _composeEvent.Calls;
            _animAt[bi] = 0;
            StepObject(body, 0.75f, 0);
            check.Expect(_composeEvent.Calls > calls0, "animation event callback ran ComposeFor(body) mid-step (PoseLayer off)");
            check.Expect(NearV(SkinnedOrigin(), SceneDb.PartWorld[bodyFirst].Translation),
                         $"grafted skinmesh palette stays synced with PartWorld after mid-step ComposeFor (PoseLayer off): "
                         + $"got {SkinnedOrigin()}, want {SceneDb.PartWorld[bodyFirst].Translation}");
            check.Expect((_flags[bi] & ObjAnim.SkinDue) == 0 && (_flags[pi] & ObjAnim.SkinDue) == 0,
                         "SkinDue is consumed after mid-step ComposeFor (PoseLayer off)");

            // Case 3: external PoseWritten(body) outside StepObject, resolved by Settle().
            SceneDb.PartPos[bodyFirst + 1] = new Vector3(3f, 2f, 1f);
            SceneDb.PartRot[bodyFirst + 1] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.9f);
            PoseWritten(body);
            Settle();
            check.Expect(NearV(SkinnedOrigin(), SceneDb.PartWorld[bodyFirst].Translation),
                         $"Settle flushes skin palette after external PoseWritten: "
                         + $"got {SkinnedOrigin()}, want {SceneDb.PartWorld[bodyFirst].Translation}");
            check.Expect((_flags[bi] & ObjAnim.SkinDue) == 0 && (_flags[pi] & ObjAnim.SkinDue) == 0,
                         "SkinDue is consumed by Settle after PoseWritten");

            // Case 4: rigid root move only (e.g. rate-throttled walk) updates PartWorld without redundant re-skinning.
            int skinned0 = _skinned;
            SceneDb.ObjPos[bi] = new Vector3(10f, 5f, 0f);
            SceneDb.Objects.Mark(bi, Dirty.Xform);
            Settle();
            check.Expect(_skinned == skinned0,
                         $"rigid world move without pose change does not redundantly re-skin (delta {_skinned - skinned0})");
            check.Expect(NearV(SkinnedOrigin(), SceneDb.PartWorld[bodyFirst].Translation),
                         $"rigid world move keeps bone palette consistent with PartWorld: "
                         + $"got {SkinnedOrigin()}, want {SceneDb.PartWorld[bodyFirst].Translation}");
        }
        finally
        {
            PoseBefore = before;
            PoseAfter = after;
            _composeEvent.Obj = default;
            DropEventShell(bi, shell, freshTables);
            Unskin(mesh);
            SceneDb.PieceDropAll(body);
            SceneDb.ObjSeamFlags[pi] &= ~(uint)SeamFlag.Composed;
            SceneDb.SetAttachTo(pi, default);
            Drop(piece);
            Drop(body);
            SetSceneGate(scene, false);
            SceneDb.Scenes.Free(scene);
        }
    }

    private sealed class ComposeEventState
    {
        public DbId Obj;
        public int Calls;
    }

    private static readonly ComposeEventState _composeEvent = new();

    [UnmanagedCallersOnly]
    private static void OnEventCompose(nint self, byte* name, nint data)
    {
        if (_composeEvent.Obj.IsNull) return;
        _composeEvent.Calls++;
        ComposeFor(_composeEvent.Obj);
    }
}
