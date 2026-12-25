using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The two matches of nodes by name, against the plain way to do them: each child of the one node held against
/// each child of the other, the first of a name taking it.</summary>
public static partial class ModelCache
{
    /// <summary>Equality that counts how often it is asked.</summary>
    private sealed class Counting(IEqualityComparer<string> same) : IEqualityComparer<string>
    {
        internal long Asked;
        public bool Equals(string? a, string? b) { Asked++; return same.Equals(a, b); }
        public int GetHashCode(string s) => same.GetHashCode(s);
    }

    private static void NameMatches(Checker check)
    {
        // names that come twice, differ in case only, and differ in the case of a letter only one of the two rules folds
        string[] names = ["a", "A", "b", "Bone_L", "bone_l", "BONE_l", "\u00e9", "\u00c9", "", "c_", "C_", "d", "e", "f", "g", "h", "i", "j"];
        var rng = new Random(7);
        int far = 0;
        for (int round = 0; round < 400; round++)
        {
            string[] of = names[..rng.Next(1, names.Length + 1)];
            (string[] nodes, int[] parents) = Tree(rng, of);
            (string[] above, int[] aboveParents) = Tree(rng, of);
            ModelDef model = Fix("names", "names_super", 1f, [], nodes, parents);
            ModelDef super = Fix("names_super", "", 1f, [], above, aboveParents);
            for (int i = 0; i < super.Nodes.Length; i++) super.Nodes[i].PartNumber = 1000 + i;
            var number = new int[nodes.Length];
            for (int i = 0; i < number.Length; i++) number[i] = super.NodeIdNext + 1 + i;
            Number(0, 0);
            MdlNodes.Resync(model, super);
            for (int i = 0; i < number.Length; i++) if (model.Nodes[i].PartNumber != number[i]) far++;

            AnimDef anim = FixAnim("names", nodes, parents);
            var map = new int[nodes.Length];
            Array.Fill(map, -1);
            map[0] = 0;
            Pair(0, 0);
            int[] got = nodes.Length == 1 ? map : Bind(super, anim).Node;
            for (int i = 0; i < map.Length; i++) if (got[i] != map[i]) far++;
            Forget(super);

            void Number(int a, int b)
            {
                number[a] = 1000 + b;
                foreach (int c in model.Nodes[a].Children)
                {
                    int match = Array.Find(super.Nodes[b].Children.ToArray(), d =>
                        string.Equals(model.Nodes[c].Name, super.Nodes[d].Name, StringComparison.OrdinalIgnoreCase));
                    if (match > 0) Number(c, match);
                    else number[c] = -1;
                }
            }

            void Pair(int a, int b)
            {
                foreach (int c in model.Nodes[a].Children)
                {
                    int match = Array.Find(super.Nodes[b].Children.ToArray(), d => Strcasecmp(nodes[c], super.Nodes[d].Name) == 0);
                    if (match == 0) continue;
                    map[c] = match;
                    Pair(c, match);
                }
            }
        }
        check.Expect(far == 0, $"{far} nodes took another than the first child of their name");

        const int Many = 5000;
        var parts = new string[Many + 1];
        for (int i = 0; i <= Many; i++) parts[i] = $"part{i}";
        ModelDef wide = Fix("wide", "", 1f, [], parts, [-1, .. new int[Many]]);
        foreach (IEqualityComparer<string> rule in new IEqualityComparer<string>[] { StringComparer.OrdinalIgnoreCase, NameEq.Instance })
        {
            var counted = new Counting(rule);
            var children = new MdlNodes.ChildNames(wide.Nodes, counted);
            bool all = true;
            for (int i = Many; i > 0; i--) all &= children.First(0, parts[i]) == i;
            check.Expect(all && counted.Asked < 4 * Many, $"{Many} children were found among as many with {counted.Asked} comparisons");
        }
    }

    /// <summary>What a light's flares are called, as the parser leaves it and the budget counts it. Oracle: the letters written here,
    /// and the plain estimate of two nodes.</summary>
    private static void NamesKept(Checker check)
    {
        const int Flares = 200, Letters = 3000, Estimate = 512 + 2 * 256;
        ModelDef one = Flared(Flares, _ => new string('x', Letters)), each = Flared(Flares, i => i.ToString("d4").PadRight(Letters, 'x')), few = Flared(3, i => $"fx_flare{i}");
        string[] names = one.Nodes[1].Light!.FlareTextures;
        check.Expect(names.Length == Flares && names[0].Length == Letters && Array.TrueForAll(names, n => ReferenceEquals(n, names[0])), "a name that many have is one string");
        long shared = Footprint(one), apart = Footprint(each);
        check.Expect(shared < Estimate + 3 * Letters + 16 * Flares, $"{Flares} flares of one name count {shared} bytes");
        check.Expect(apart >= 2L * Letters * Flares, $"{Flares} names of {Letters} letters count {apart} bytes, and take two a letter");
        check.Expect(Footprint(few) == Estimate, $"names as models have them are in the estimate, which is {Estimate} and not {Footprint(few)}");
    }

    private static ModelDef Flared(int flares, Func<int, string> name)
    {
        var s = new System.Text.StringBuilder("newmodel m\nbeginmodelgeom m\nnode dummy m\nparent null\nendnode\nnode light l\nparent m\n");
        s.Append("texturenames ").Append(flares).Append('\n');
        for (int i = 0; i < flares; i++) s.Append(name(i)).Append('\n');
        s.Append("endnode\nendmodelgeom m\ndonemodel m\n");
        return MdlParser.Parse(System.Text.Encoding.Latin1.GetBytes(s.ToString()), "m", out string? why) ?? throw new InvalidOperationException(why);
    }

    /// <summary>A tree of up to 60 nodes, some with many children, each node after its parent.</summary>
    private static (string[] Names, int[] Parents) Tree(Random rng, string[] of)
    {
        int n = rng.Next(1, 60), near = rng.Next(1, 8);
        var names = new string[n];
        var parents = new int[n];
        for (int i = 0; i < n; i++)
        {
            names[i] = of[rng.Next(of.Length)];
            parents[i] = i == 0 ? -1 : rng.Next(Math.Min(i, near));
        }
        return (names, parents);
    }
}
