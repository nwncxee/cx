using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Text;
using CX.Alloy.Mdl;

namespace CX.Alloy;

/// <summary>The made models of the model oracle, their mutations, and what a parse makes of one. Engine-free, so
/// <c>tools/mdlcheck</c> plays them too.</summary>
internal static partial class MdlOracle
{
    /// <summary>Damaged models a row of the table stands for, and how many such rows there are.</summary>
    private const int Batch = 250, Batches = 16;

    /// <summary>Parts of one model said one by one; the rest of a larger one is a digest.</summary>
    private const int PartsSaid = 8;

    /// <summary>A model parser: its answer, its reason for none, and the materials it names on the way.</summary>
    internal delegate ModelDef? Parser(byte[] file, string name, out string? error, Action<List<string>> named);

    /// <summary>The parser in C# and the one in Rust.</summary>
    internal static readonly Parser Old = static (byte[] file, string name, out string? error, Action<List<string>> named)
        => MdlParser.Parse(file, name, out error, m => named([.. Materials(m)]));
    internal static readonly Parser New = static (byte[] file, string name, out string? error, Action<List<string>> named)
        => MdlRust.Parse(file, name, out error, named);

    /// <summary>The table as <paramref name="parser"/> makes it now.</summary>
    internal static List<string> Rows(List<Case> cases, Parser parser)
    {
        List<string> rows = [];
        foreach (string n in Numbers) rows.Add($"number\t{MdlFields.Say(n)}\t{Number(n, parser)}");
        foreach (Case c in cases)
        {
            Played p = Play(c.File, parser);
            rows.Add($"answer\t{c.Name}\t{p.Answer}");
            foreach (MdlFields.Part part in p.Parts.Take(PartsSaid)) rows.Add($"part\t{c.Name}: {part.Where}\t{Line(part)}");
            if (p.Parts.Count > PartsSaid)
                rows.Add($"part\t{c.Name}: the rest\t{p.Parts.Count - PartsSaid}:{MdlFields.Digest(string.Join('\n', p.Parts.Skip(PartsSaid).Select(Line)).AsSpan()):x8}");
        }
        var damaged = new Mutations(1, Mutations.Small(cases));
        for (int b = 0; b < Batches; b++)
        {
            int accepted = 0;
            var all = new uint[Batch];
            for (int i = 0; i < Batch; i++)
            {
                Played p = Play(damaged.Next().File, parser);
                all[i] = p.Digest();
                if (p.Accepted) accepted++;
            }
            rows.Add($"damaged\tbatch {b}\t{accepted} of {Batch} accepted, {MdlFields.Digest<uint>(all):x8}");
        }
        return rows;
    }

    private static string Line(MdlFields.Part p) => p.Fields.Count == 0 ? "-" : string.Join(' ', p.Fields.Select(f => $"{f.Name}={f.Value}"));

    /// <summary>What one parse did: the answer in words with everything it asked and counted, and the model part by part.</summary>
    internal sealed record Played(string Answer, bool Accepted, List<MdlFields.Part> Parts)
    {
        /// <summary>All of it in one number.</summary>
        internal uint Digest()
        {
            var all = new StringBuilder(Answer);
            foreach (MdlFields.Part p in Parts)
            {
                all.Append('\n').Append(p.Where);
                foreach ((string name, string value) in p.Fields) all.Append(' ').Append(name).Append('=').Append(value);
            }
            return MdlFields.Digest(all.ToString().AsSpan());
        }
    }

    /// <summary>The render hint of a made material: the digit its name states, a throw for <c>boom</c>, else none.</summary>
    private static int Hint(string material)
    {
        if (material == "boom") throw new InvalidOperationException("no such material");
        return material.StartsWith("hint", StringComparison.Ordinal) && material.Length > 4 && char.IsAsciiDigit(material[4]) ? material[4] - '0' : 0;
    }

    internal static Played Play(byte[] file, Parser parser, string name = "made", Func<string, int>? hint = null)
    {
        Func<string, int>? hints = MdlParser.MaterialHint;
        (int misses, int outside) = (MdlParser.MaterialHintMisses, MdlPost.OutOfRange);
        List<string> asked = [], named = [];
        try
        {
            MdlParser.MaterialHint = m => { asked.Add(m); return (hint ?? Hint)(m); };
            ModelDef? model = parser(file, name, out string? error, named.AddRange);
            var said = new StringBuilder(model != null && error == null ? "accepted" : $"refused: {error}{(model != null ? " with a model" : "")}");
            Add(said, "materials", named);
            Add(said, "asked", asked);
            Count(said, "without an answer", MdlParser.MaterialHintMisses - misses);
            Count(said, "indices out of range", MdlPost.OutOfRange - outside);
            return new Played(said.ToString(), model != null, model == null ? [] : MdlFields.Of(model));
        }
        finally
        {
            MdlParser.MaterialHint = hints;
            MdlParser.MaterialHintMisses = misses;
            MdlPost.OutOfRange = outside;
        }
    }

    /// <summary>The material each node would ask for, in node order: what the host reads ahead of the post-process.</summary>
    private static IEnumerable<string> Materials(ModelDef m)
        => m.Nodes.Select(n => n.Mesh != null ? n.Mesh.MaterialName.Length > 0 ? n.Mesh.MaterialName : n.Mesh.Textures[0] : n.Emitter?.Texture ?? "").Where(s => s.Length != 0);

    private static void Add(StringBuilder to, string what, List<string> names)
    {
        if (names.Count == 0) return;
        string all = string.Join(' ', names.Select(MdlFields.Say));
        to.Append(CultureInfo.InvariantCulture, $"; {what} {(names.Count > 6 ? $"{names.Count}:{MdlFields.Digest(all.AsSpan()):x8}" : all)}");
    }

    private static void Count(StringBuilder to, string what, int n) { if (n != 0) to.Append(CultureInfo.InvariantCulture, $"; {n} {what}"); }

    /// <summary>What <paramref name="token"/> reads as: a float, the first of three floats, an integer and a boolean.</summary>
    internal static string Number(string token, Parser parser)
    {
        ModelDef? m = parser(Bytes(Geo($"radius {token}\nbmin {token} 8 9\n" + Node("light", $" lightpriority {token}\n generateflare {token}") + Node("trimesh", $" rotatetexture {token}", "b"))), "n", out string? error, static _ => { });
        if (m == null) return $"refused: {error}";
        Dictionary<string, string> model = MdlFields.Of(m)[0].Fields.ToDictionary(f => f.Name, f => f.Value);
        LightDef l = m.Nodes[1].Light!;
        return $"float {model.GetValueOrDefault("Radius", "0")}, vector {model.GetValueOrDefault("BMin", "0")}, int {l.Priority}, flag {(l.GenerateFlare ? 1 : 0)}, bool {(m.Nodes[2].Mesh!.RotateTexture ? 1 : 0)}";
    }

    /// <summary>Damaged copies of the made models, the same ones for a <paramref name="seed"/> everywhere.</summary>
    internal sealed class Mutations(ulong seed, List<Case> cases)
    {
        /// <summary>The made models small enough to be damaged by the thousand.</summary>
        internal static List<Case> Small(List<Case> all) => all.FindAll(c => c.File.Length is > 12 and < 12_000);

        private static readonly string[] Words =
        [
            "0", "-1", "1", "nan", "inf", "1e39", "2147483647", "-2147483648", "99999999999", "x", "", "NULL", "root", "part", "endlist", "endnode", "node", "verts 9", "faces 3", "parent part", "-0", "0.5", "1e-40",
            "node trimesh part", "weights 2", "# ", "\t", "\0", "aabb 0 0 0 1 1 1 -1", "tverts 3 x", "newanim w", "doneanim", "beginmodelgeom", "endmodelgeom", "materialname hint2", "renderhint none", "constraints 3", "\r", "animverts 5",
        ];

        private static readonly int[] Counts = [0, 1, 2, 3, 4, 5, 8, 12, 0x20, 0x21, 0x61, 0xa1, 0x121, 0x221, 3, 5, 0x11, 0x70, 0xe8, 255, 256, 65535, 65536, 1 << 20, -1, -2, -4, int.MaxValue, int.MinValue, 0x40000000, 0x7FC00000, 0x7F800000];   // not-an-offset: numbers to damage a file with

        private ulong _s = seed * 0x9E3779B97F4A7C15 + 1;

        private int Next(int below)
        {
            _s ^= _s << 13; _s ^= _s >> 7; _s ^= _s << 17;
            return (int)((_s >> 11) % (ulong)below);
        }

        internal Case Next()
        {
            Case from = cases[Next(cases.Count)];
            byte[] b = (byte[])from.File.Clone();
            bool compiled = BitConverter.ToInt32(b, 0) == 0;
            for (int k = 1 + Next(4); k > 0; k--) b = compiled ? Compiled(b) : Text(b);
            return new Case(from.Name, b);
        }

        private byte[] Compiled(byte[] b)
        {
            int words = b.Length / 4;
            switch (Next(8))
            {
                case 0: b[Next(b.Length)] ^= (byte)(1 << Next(8)); break;
                case 1: BitConverter.TryWriteBytes(b.AsSpan(Next(words) * 4), Counts[Next(Counts.Length)]); break;
                case 2: BitConverter.TryWriteBytes(b.AsSpan(Next(words) * 4), Next(b.Length)); break;
                case 3: { int at = Next(words) * 4; BitConverter.TryWriteBytes(b.AsSpan(at), BitConverter.ToInt32(b, at) + Next(17) - 8); break; }
                case 4: b.AsSpan(Next(words) * 4, 4).CopyTo(b.AsSpan(Next(words) * 4)); break;
                case 5: { int n = Math.Min(b.Length, 4 * (1 + Next(24))), from = Next(b.Length - n + 1), to = Next(b.Length - n + 1); b.AsSpan(from, n).ToArray().CopyTo(b.AsSpan(to)); break; }
                case 6 when b.Length > 300:
                {
                    // Cut the end off and let the wrapper know, or it is refused at the door.
                    b = b[..(b.Length - Next(b.Length - 260))];
                    int model = Math.Min(BitConverter.ToInt32(b, 4), b.Length - 12);
                    BitConverter.TryWriteBytes(b.AsSpan(4), model);
                    BitConverter.TryWriteBytes(b.AsSpan(8), b.Length - 12 - model);
                    break;
                }
                default: b[Next(b.Length)] = (byte)Next(256); break;
            }
            return b;
        }

        private byte[] Text(byte[] b)
        {
            if (b.Length < 16) return b;
            switch (Next(8))
            {
                case 0: b[Next(b.Length)] ^= (byte)(1 << Next(8)); return b;
                case 1: return b[..(12 + Next(b.Length - 12))];
                case 2: b[Next(b.Length)] = (byte)" \t\n\r#0-.e"[Next(9)]; return b;
            }
            string text = Encoding.Latin1.GetString(b);
            List<string> lines = [.. text.Split('\n')];
            int at = Next(lines.Count);
            switch (Next(6))
            {
                case 0: lines.RemoveAt(at); break;
                case 1: lines.Insert(Next(lines.Count), lines[at]); break;
                case 2: { int other = Next(lines.Count); (lines[at], lines[other]) = (lines[other], lines[at]); break; }
                case 3: lines.Insert(at, " " + Words[Next(Words.Length)]); break;
                default:
                {
                    string[] words = lines[at].Split(' ');
                    words[Next(words.Length)] = Words[Next(Words.Length)];
                    lines[at] = string.Join(' ', words);
                    break;
                }
            }
            return Encoding.Latin1.GetBytes(string.Join('\n', lines));
        }
    }
}
