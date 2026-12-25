using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>What a rig must say about a node, checked against numbers worked out by hand from the spec's
/// formulas and each fixture's own coordinates.</summary>
internal static class DanglyRigCheck
{
    internal static void Cases(Checker check)
    {
        Card(check);
        Banner(check);
        Blob(check);
        Static(check);
        Census(check);
        Weights(check);
        Ranks(check);
        Room(check);
        Honest(check);
    }

    /// <summary>Oracle: hand arithmetic on the card's authored numbers -- <c>m = 1 - 112/255</c>,
    /// <c>w = sqrt(0.5 * 112 * 1)</c>, <c>z = 1.5 * 0.8 / (2w)</c>, a cap of <c>0.3 * m</c>, and the spec's
    /// foliage air (0.4) and bend limit (40 degrees); the joints sit at the fixture's anchor and tip centroids.</summary>
    private static void Card(Checker check)
    {
        DanglyRig? r = DanglySelfCheck.Rig(DanglySelfCheck.Card());
        if (r == null) { check.Expect(false, "the vegetation card builds a rig"); return; }
        check.Expect(r.Class == DanglyClass.Sway, "a card whose mobility rises with height is Sway");
        check.Expect(DanglySelfCheck.Near(r.Mobility[4], 0.560784f, 1e-5f),
                     "constraint 112 is mobility 0.560784");
        check.Expect(r.Mobility[0] == 0f, "constraint 0 pins: mobility 0, not 1");
        check.Expect(DanglySelfCheck.Near(r.Omega, 7.483315f, 1e-4f), "the card's spring rate is 7.48331 rad/s");
        check.Expect(DanglySelfCheck.Near(r.Zeta, 0.0801784f, 1e-5f), "the card's damping ratio is 0.0801784");
        check.Expect(r.Columns == 1 && r.Segments == 1, "Sway is one joint on one column");
        check.Expect(r.BoneCount == 2, "Sway has the part's bone and one more");
        check.Expect(!r.Shear, "a Sway 1.5 tall bends: its bone turns about the root");
        check.Expect(DanglySelfCheck.Near(r.Cone, 0.6981317f, 1e-6f), "a plant bends 40 degrees at most");
        check.Expect(DanglySelfCheck.Near(r.Air, 0.4f, 1e-6f), "foliage takes the air at 0.4 per metre");
        check.Expect(DanglySelfCheck.Near(r.Arm, 1.5f, 1e-5f), "the card's arm is its 1.5 height");
        check.Expect(r.BoneJoint[0] == -1, "bone 0 is the part itself");
        check.Expect(r.JointParent.Length == 2 && r.JointParent[0] == -1 && r.JointParent[1] == 0,
                     "the tip hangs off a kinematic root");
        check.Expect(DanglySelfCheck.Near(r.JointRest[0], Vector3.Zero, 1e-5f),
                     "the root sits at the anchor centroid (0, 0, 0)");
        check.Expect(DanglySelfCheck.Near(r.JointRest[1], new Vector3(0f, 0f, 1.5f), 1e-5f),
                     "the tip sits at the mobility-weighted centroid (0, 0, 1.5)");
        check.Expect(DanglySelfCheck.Near(r.JointCap[1], 0.1682353f, 1e-5f),
                     "the tip's excursion cap is 0.3 * 0.560784 node units");
        check.Expect(DanglySelfCheck.Near(r.DragDiag[1], new Vector3(0f, 1f, 0f), 1e-5f)
                  && DanglySelfCheck.Near(r.DragOff[1], Vector3.Zero, 1e-5f),
                     "every card triangle faces +-y, so its drag tensor is diag(0, 1, 0)");
        check.Expect(DanglySelfCheck.Near(r.RestDown, new Vector3(0f, 0f, -1f), 1e-5f),
                     "an unrotated node's authored down is model down");
    }

    /// <summary>Oracle: the spec's counts over the banner's own extents -- 1.2 wide, 1.5 deep, so
    /// <c>K = round(2 * 1.2 / 1.5) = 2</c> and <c>J = round(1.5 / 0.35) = 4</c>, eight segment bones plus the
    /// part; the rope gives <c>K = 1</c>, <c>J = 6</c>, and its 0.04 width takes 0.04 / 0.5 of cloth's air.</summary>
    private static void Banner(Checker check)
    {
        DanglyRig? r = DanglySelfCheck.Rig(DanglySelfCheck.Banner());
        if (r == null) { check.Expect(false, "the banner builds a rig"); return; }
        check.Expect(r.Class == DanglyClass.Swing, "a banner pinned on its top row is Swing");
        check.Expect(r.Mobility[2] == 0f, "constraint 255 pins as hard as 0");
        check.Expect(r.Columns == 2, "1.2 wide over 1.5 deep is two columns");
        check.Expect(r.Segments == 4, "1.5 deep is four 0.35 segments");
        check.Expect(r.BoneCount == 9, "two columns of four segments, plus the part");
        check.Expect(!r.Shear, "a Swing segment turns, keeping its length");
        check.Expect(DanglySelfCheck.Near(r.Cone, 1.3962634f, 1e-6f), "cloth swings 80 degrees at most");
        check.Expect(DanglySelfCheck.Near(r.Air, 1f, 1e-6f), "cloth 1.2 wide takes the full air, 1 per metre");
        check.Expect(DanglySelfCheck.Near(r.Hang, new Vector3(0f, 0f, -1f), 1e-5f), "the banner hangs straight down");
        check.Expect(DanglySelfCheck.Near(r.Omega, 2.366432f, 1e-4f), "the banner's spring rate is 2.36643 rad/s");
        check.Expect(DanglySelfCheck.Near(r.Zeta, 0.0633875f, 1e-5f), "the banner's damping ratio is 0.0633875");

        DanglyRig? rope = DanglySelfCheck.Rig(DanglySelfCheck.Rope());
        if (rope == null) { check.Expect(false, "the rope builds a rig"); return; }
        check.Expect(rope.Columns == 1, "a rope 0.04 wide over 2 long is one column");
        check.Expect(rope.Segments == 6, "2 long is six 0.35 segments, rounded");
        check.Expect(rope.BoneCount == 7, "one column of six segments, plus the part");
        check.Expect(DanglySelfCheck.Near(rope.Air, 0.08f, 1e-6f), "a 0.04 cord takes 0.08 per metre: cord, not cloth");
        for (int j = 1; j <= 6; j++)
            check.Expect(DanglySelfCheck.Near((rope.JointRest[j] - rope.JointRest[j - 1]).Length(), 0.333333f, 1e-5f),
                         "every rope segment is 2/6 long at rest");
    }

    /// <summary>Oracle: hand arithmetic on the blob's authored numbers -- <c>w = sqrt(0.5 * 150 * 3) = 15</c>,
    /// <c>z = 1.5 * 8 / 30 = 0.4</c> -- and the fixture's deliberately uncorrelated heights.</summary>
    private static void Blob(Checker check)
    {
        DanglyRig? r = DanglySelfCheck.Rig(DanglySelfCheck.Blob());
        if (r == null) { check.Expect(false, "the blob builds a rig"); return; }
        check.Expect(r.Class == DanglyClass.Jiggle, "a well-damped blob with no height trend is Jiggle");
        check.Expect(DanglySelfCheck.Near(r.Omega, 15f, 1e-4f), "the blob's spring rate is 15 rad/s");
        check.Expect(DanglySelfCheck.Near(r.Zeta, 0.4f, 1e-5f), "the blob's damping ratio is 0.4");
        check.Expect(r.BoneCount == 2 && r.Shear, "Jiggle is one joint whose bone translates, as vanilla's vertices do");
        check.Expect(r.Cone == 0f, "a translating rig has no cone: the cage bounds it");
        check.Expect(DanglySelfCheck.Near(r.Air, 0.1f, 1e-6f), "a body part takes the air at 0.1 per metre");
        check.Expect(DanglySelfCheck.Near(r.JointRest[1], new Vector3(0f, 0f, 0.1f), 1e-5f),
                     "the tip sits at the mobility-weighted centroid (0, 0, 0.1)");
        check.Expect(DanglySelfCheck.Near(r.JointCap[1], 0.1235294f, 1e-5f),
                     "the tip's excursion cap is 0.3 * (1 - 150/255)");
    }

    /// <summary>Oracle: a mesh with no mobile vertex has nothing to move, so the rig the spec asks for is
    /// the empty one, not a null the caller would have to read as "unusable".</summary>
    private static void Static(Checker check)
    {
        DanglyRig? r = DanglySelfCheck.Rig(DanglySelfCheck.AllAnchors());
        if (r == null) { check.Expect(false, "an all-anchor node still builds a rig"); return; }
        check.Expect(r.Class == DanglyClass.Static, "every vertex pinned is Static");
        check.Expect(r.BoneCount == 0, "a Static rig has no bones");
        check.Expect(r.JointRest.Length == 0, "a Static rig has no joints");
        check.Expect(r.Skin == null, "a Static rig needs no skin weights");
    }

    /// <summary>Oracle: the census families' own medians, one synthetic node each, with the class the spec's
    /// decision tree gives for those numbers written out by hand.</summary>
    private static void Census(Checker check)
    {
        check.Expect(DanglySelfCheck.Rig(DanglySelfCheck.Card())?.Class == DanglyClass.Sway,
                     "vegetation at 0.3 / 1 / 0.8, free at the top, is Sway");
        check.Expect(DanglySelfCheck.Rig(DanglySelfCheck.BodyPart())?.Class == DanglyClass.Jiggle,
                     "a body part at 0.03 / 3.5 / 7, a quarter movable, is Jiggle");
        check.Expect(DanglySelfCheck.Rig(DanglySelfCheck.Banner())?.Class == DanglyClass.Swing,
                     "cloth at 0.3 / 0.1 / 0.2, free at the bottom, is Swing");
        check.Expect(DanglySelfCheck.Rig(DanglySelfCheck.Rope())?.Class == DanglyClass.Swing,
                     "rigging at 0.1 / 0.1 / 0.1, long and thin, is Swing");
    }

    /// <summary>Oracle: the skinning contract itself -- four weights summing to 1, the byte packing
    /// <see cref="SkinDef.Bones"/> documents, and an anchor riding the part's own bone.</summary>
    private static void Weights(Checker check)
    {
        ModelDef[] all = { DanglySelfCheck.Card(), DanglySelfCheck.Banner(), DanglySelfCheck.Rope(),
                           DanglySelfCheck.Blob(), DanglySelfCheck.BodyPart() };
        foreach (ModelDef m in all)
        {
            DanglyRig? r = DanglySelfCheck.Rig(m);
            SkinDef? skin = r?.Skin;
            if (r == null || skin == null) { check.Expect(false, "a moving dangly node generates skin weights"); continue; }
            int nv = m.Nodes[0].Mesh!.Positions.Length;
            bool sums = skin.Weights.Length == nv, packed = skin.Bones.Length == nv,
                 wide = skin.BoneIndices.Length == nv * 4, inf = skin.Influences.Length == nv,
                 anchored = true, inRange = true;
            for (int i = 0; i < nv && sums; i++)
            {
                Vector4 w = skin.Weights[i];
                sums = DanglySelfCheck.Near(w.X + w.Y + w.Z + w.W, 1f, 1e-5f);
            }
            for (int i = 0; i < nv && packed && wide; i++)
            {
                uint b = skin.Bones[i];
                for (int k = 0; k < 4; k++)
                {
                    uint slot = (b >> (k * 8)) & 0xffu;
                    packed &= slot == skin.BoneIndices[i * 4 + k];
                    inRange &= slot < (uint)r.BoneCount;
                }
            }
            for (int i = 0; i < nv; i++)
                if (r.Mobility[i] == 0f)
                {
                    Vector4 w = skin.Weights[i];
                    uint slot = skin.Bones[i] & 0xffu;
                    anchored &= slot == 0u && DanglySelfCheck.Near(w.X, 1f, 1e-5f);
                }
            check.Expect(sums, "every vertex's four weights sum to 1");
            check.Expect(packed, "the packed bone bytes are the wide bone slots, byte per influence");
            check.Expect(wide && inf, "the skin carries four wide slots and an influence count per vertex");
            check.Expect(inRange, "no vertex names a bone slot the rig does not have");
            check.Expect(anchored, "an anchor rides the part's own bone, at weight 1");
        }
    }

    /// <summary>Oracle: the whole list in order. Mobilities as files give them (steps of 1/255), any at all, all equal, and close
    /// together, with anchors between them.</summary>
    private static void Ranks(Checker check)
    {
        var rng = new Random(11);
        int far = 0;
        for (int round = 0; round < 200; round++)
        {
            var mob = new float[rng.Next(1, 300)];
            for (int i = 0; i < mob.Length; i++)
                mob[i] = i > 0 && rng.Next(4) == 0 ? 0f : (round % 4) switch
                {
                    0 => 1f - rng.Next(1, 255) / 255f,
                    1 => 1f - rng.NextSingle(),
                    2 => 1f,
                    _ => 0.5f + rng.NextSingle() * 1e-4f,
                };
            float[] sorted = Array.FindAll(mob, m => m > 0f);
            Array.Sort(sorted);
            for (int rank = 0; rank < sorted.Length; rank++)
                if (DanglyRig.Ranked(mob, rank) != sorted[rank]) far++;
        }
        check.Expect(far == 0, $"{far} mobilities are not the ones of their rank in the sorted list");
    }

    /// <summary>Many nodes over the same vertices, as a compiled file can have them. Oracle: the bytes a rig's arrays take, counted
    /// here, and the size said of the file.</summary>
    private static void Room(Checker check)
    {
        const int Verts = 65_000, Nodes = 40, File = 1 << 20;
        var pos = new Vector3[Verts];
        var cons = new float[Verts];
        for (int i = 0; i < Verts; i++) (pos[i], cons[i]) = (new Vector3(i % 250 * 0.01f, 0f, i / 250 * -0.01f), i < 250 ? 0f : 112f);
        ModelDef m = DanglySelfCheck.Node(pos, cons, [0, 1, 250], 0.3f, 0.1f, 0.2f), small = DanglySelfCheck.Card();
        NodeDef one = m.Nodes[0], last = small.Nodes[0];
        m.Nodes = new NodeDef[Nodes + 1];
        for (int i = 0; i < Nodes; i++) m.Nodes[i] = new NodeDef { Index = i, Kind = NodeKind.Dangly, Mesh = one.Mesh, Dangly = one.Dangly };
        (m.Nodes[Nodes], last.Index, m.FileBytes) = (last, Nodes, File);
        int still = DanglyRig.BuildAll(m), rigged = 0, plain = 0;
        long bytes = 0;
        foreach (NodeDef n in m.Nodes)
            if (n.Rig is { Class: DanglyClass.Swing or DanglyClass.Sway, Skin: { } skin } r)
            {
                rigged++;
                bytes += 4L * r.Mobility.Length + 16L * skin.Weights.Length + 4L * skin.Bones.Length + 2L * skin.BoneIndices.Length + 4L * skin.Influences.Length;
            }
            else if (n.Rig is { Class: DanglyClass.Static, Skin: null, BoneCount: 0, Mobility.Length: 0 }) plain++;
        check.Expect(rigged > 1 && bytes <= 40L * File, $"{rigged} rigs of one file of a megabyte keep {bytes} bytes");
        check.Expect(plain == still && plain + rigged == Nodes + 1 && plain > 0, $"{plain} nodes of {Nodes + 1} are at rest beside {rigged}, and {still} were said to be");
        check.Expect(last.Rig?.Skin != null, "a small one behind those there was no room for has its rig");
    }

    /// <summary>What an exporter writes has half as much room again as it takes, alone and as often as the largest file accepted holds
    /// it: a cloak of 60,000 vertices, one of as many whose faces share few corners, and flags of 63 vertices.</summary>
    private static void Honest(Checker check)
    {
        foreach ((string what, int nodes, int wide, int high, bool apart) in ((string, int, int, int, bool)[])
                 [("a cloak of 60,000 vertices", 1, 200, 300, false), ("a cloak of 60,000 corners", 1, 125, 125, true), ("40 flags", 40, 9, 7, true)])
        {
            byte[] file = Cloth(nodes, wide, high, apart);
            ModelDef m = MdlParser.Parse(file, "m", out string? why) ?? throw new InvalidOperationException(why);
            DanglyRoom full = DanglyRoom.For(file.Length), room = full;
            int still = DanglyRig.BuildAll(m, ref room), verts = 0, faces = 0;
            foreach (NodeDef n in m.Nodes)
                if (n.Mesh is { } mesh) { verts += mesh.Positions.Length; faces += mesh.Faces.Length; }
            check.Expect(m.Refusals == 0 && still == 0 && verts >= nodes * wide * high * (apart ? 3 : 1),
                $"{what}: {verts} vertices, {still} at rest, {m.RefusalNote}");
            double alone = room.Times(full);
            full = room = DanglyRoom.For(MdlParser.MaxModelBytes);
            for (int i = MdlParser.MaxModelBytes / file.Length; i > 0; i--)
                if (!room.Take(verts, faces)) { check.Expect(false, $"{what}: no room for as many as fit a file"); break; }
            check.Expect(alone >= 1.5 && room.Times(full) >= 1.5, $"{what}: goes {alone:F1} times into its room, and {room.Times(full):F1} times in the largest file");
        }
    }

    /// <summary>Hanging cloths as text, two decimals a number, with a smoothing group a face where they are to stand
    /// <paramref name="apart"/>.</summary>
    private static byte[] Cloth(int nodes, int wide, int high, bool apart)
    {
        var s = new System.Text.StringBuilder("newmodel m\nbeginmodelgeom m\nnode dummy m\nparent null\nendnode\n");
        for (int k = 0; k < nodes; k++)
        {
            s.Append($"node danglymesh c{k}\nparent m\ndisplacement 0.3\ntightness 0.1\nperiod 0.2\nverts {wide * high}\n");
            for (int i = 0; i < wide * high; i++) s.Append(System.Globalization.CultureInfo.InvariantCulture, $"{i % wide * 0.01:F2} {i % 2 * 0.01:F2} {i / wide * -0.01:F2}\n");
            s.Append($"constraints {wide * high}\n");
            for (int i = 0; i < wide * high; i++) s.Append(i < wide ? "0\n" : "112\n");
            s.Append($"faces {(wide - 1) * (high - 1) * 2}\n");
            for (int i = 0, group = 0; i < wide * (high - 1); i++)
            {
                if (i % wide == wide - 1) continue;
                s.Append($"{i} {i + 1} {i + wide} {(apart ? 1 << group++ % 31 : 1)} 0 0 0 1\n");
                s.Append($"{i + 1} {i + wide + 1} {i + wide} {(apart ? 1 << group++ % 31 : 1)} 0 0 0 1\n");
            }
            s.Append("endnode\n");
        }
        return System.Text.Encoding.Latin1.GetBytes(s.Append("endmodelgeom m\ndonemodel m\n").ToString());
    }
}
