using System;
using System.Collections.Generic;
using System.Linq;

namespace CX.Alloy;

internal static partial class MdlOracle
{
    /// <summary>Models made after the table's first recording, for what faults planted in the parser showed it did not say. The
    /// damaged ones are not made of these, so their batches stay what they were.</summary>
    internal static List<Case> MoreCases()
    {
        List<Case> all = [];
        void A(string name, string text) => all.Add(new Case("ascii " + name, Bytes(text)));
        void B(string name, byte[] file) => all.Add(new Case("binary " + name, file));

        foreach (string order in (string[])["40000", "-40000", "65536"]) A($"render order {order}", Geo(Node("emitter", $" renderorder {order}")));
        string noQuad = Quad.Replace("0 0 0\n  1 0 0\n  1 1 0\n  0 1 0.5", "nan 0 0\n  1 0 0\n  1 1 0\n  0 1 0.5", StringComparison.Ordinal);
        A("a corner that is no number, shared", Geo(Node("trimesh", noQuad)));
        A("a normal that is no number, shared", Geo(Node("trimesh", Quad + " normals 4\n0 0 nan\n0 0 1\n0 nan 1\n0 0 1\n")));
        A("mirrors past a byte", Geo(Node("trimesh", Quad + " mirrorlist 2\n256\n0\n")));
        A("groups of raw words", Geo(Node("trimesh", " vertexindices 1 raw\n12345678 bitmap after\n shininess 3\n" + Quad)));
        string twice = " verts 5\n0 0 0\n1 0 0\n1 1 0\n0 1 0.5\n0 0 1\n faces 4\n0 0 1 1 0 0 0 0\n0 1 2 1 0 0 0 0\n0 2 3 1 0 0 0 0\n4 0 3 1 0 0 0 0\n";
        foreach (string kind in (string[])["trimesh", "animmesh"])
            A($"a corner twice in the first face of a smooth {kind}", Geo(Node(kind, twice + (kind == "animmesh" ? $" animverts 10\n{Lines(10, i => $"{i % 3} {i % 2} {i / 4}")}\n" : "") + " tangents 6\n1 0 0 1\n0 1 0 1\n0 0 1 1\n1 1 0 1\n0 1 1 1\n1 0 1 1\n normals 0\n")));
        for (int seed = 1; seed <= 6; seed++) A($"an uneven sheet {seed} with tangents", Geo(Node("trimesh", " materialname hint2\n" + Uneven(seed))));

        B("three animations over one list of events", Made((c, _) =>
        {
            (float, string)[] many = [.. Enumerable.Range(0, 600).Select(i => (i * 0.5f, $"e{i}"))];
            int[] at = [c.Anim("a", 0, many), c.Anim("b", 0), c.Anim("c", 0)];
            foreach (int to in at[1..]) for (int o = 0xb8; o < 0xc0; o++) c.Model[to + o] = c.Model[at[0] + o];
            c.Anims(at);
        }));
        foreach (int type in Types)
            B($"an animation of a node of type {type:x} whose arrays are not there", Made((c, _) =>
            {
                int root = c.Node(1, "CX_Root"), part = c.Node(type, "Part");
                foreach (int o in (int[])[0x7c, 0x84, 0x90, 0x9c, 0xa8, 0x208, 0x214, 0x274, 0x288, 0x290]) c.Int(part + o, 1 << 28);
                c.Kids(root, part).Verts(part, 3).Anims(c.Anim("w", root));
            }));
        B("skin bones past the slots, without weights", Made((c, at) => c.Faces(at, (0, 1, 2)).Verts(at, 3).Int(at + 0x27c, -1).Int(at + 0x280, c.RawShorts(63, 64, 65, 255, 256, 1, 2, 3, 64, 0, 0, 0)), 0x61));
        foreach (int slots in (int[])[65_535, 65_536])
            B($"a skin map of {slots} slots", Made((c, at) => c.Faces(at, (0, 1, 2)).Verts(at, 3).Int(at + 0x284, c.Shorts([.. Enumerable.Range(0, slots).Select(i => i % 7 - 1)])).Int(at + 0x288, slots), 0x61));
        B("animmesh frames at the start of the block", Made((c, at) => c.Faces(at, (0, 1, 2)).Verts(at, 3).Int(at + 0x298, 0).Int(at + 0x2a0, 1).Int(at + 0x29c, 0).Int(at + 0x2a4, 2), 0xa1));
        return all;
    }

    /// <summary>A sheet of 25 corners at numbers no two of which add up to a round one.</summary>
    private static string Uneven(int seed)
    {
        ulong s = (ulong)seed * 0x9E3779B97F4A7C15 + 1;
        string Next() { s ^= s << 13; s ^= s >> 7; s ^= s << 17; return F((int)(s >> 40) * 1.7e-7f - 0.71f); }
        string corners = Lines(25, i => $"{F(i % 5 + 0.3f)} {F(i / 5 * 1.1f)} {Next()}"), uvs = Lines(25, _ => $"{Next()} {Next()} 0");
        string faces = Lines(16, i => { int at = i / 4 * 5 + i % 4; return $"{at} {at + 1} {at + 5} 1 {at} {at + 1} {at + 5} 0\n{at + 1} {at + 6} {at + 5} 1 {at + 1} {at + 6} {at + 5} 0"; });
        return $" verts 25\n{corners}\n tverts 25\n{uvs}\n faces 32\n{faces}\n";
    }
}
