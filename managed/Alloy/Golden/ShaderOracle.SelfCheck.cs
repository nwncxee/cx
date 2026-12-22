using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the shader path makes of every program the renderer asks for, held to a table recorded once from the C#
/// path (<c>Fixtures/ShaderOracle.tsv</c>, whose head says when a row may change). It needs no GPU and no game: whatever
/// the text takes from a device is an input the case names.</summary>
internal static class ShaderOracle
{
    /// <summary>One program: the stages as they reach shaderc, and the translation they came from (null for a stage the
    /// renderer compiles as written).</summary>
    internal sealed record Case(string Name, VkProgramText? Text, (ShaderStage Kind, string Glsl)[] Stages)
    {
        /// <summary>A vertex and fragment pair, and <paramref name="gs"/> between them when it has one.</summary>
        internal static Case Pair(string name, VkProgramText t, string? gs = null)
        {
            var stages = new List<(ShaderStage, string)> { (ShaderStage.Vertex, VkBackend.Translate(t.Vs)) };
            if (gs != null) stages.Add((ShaderStage.Geometry, VkBackend.Translate(gs)));
            stages.Add((ShaderStage.Fragment, VkBackend.Translate(t.Fs)));
            return new(name, t, stages.ToArray());
        }

        internal static Case Compute(string name, VkProgramText t) => new(name, t, [(ShaderStage.Compute, VkBackend.Translate(t.Cs))]);

        /// <summary>A task, mesh and fragment program. The task and mesh stages reach shaderc as translated: only a
        /// vertex stage's built-ins are respelled for the backend.</summary>
        internal static Case Mesh(string name, VkProgramText t)
            => new(name, t, [(ShaderStage.Task, t.Ts), (ShaderStage.Mesh, t.Ms), (ShaderStage.Fragment, VkBackend.Translate(t.Fs))]);

        /// <summary>A compute stage the renderer compiles without the translator.</summary>
        internal static Case Raw(string name, string glsl) => new(name, null, [(ShaderStage.Compute, VkBackend.Translate(glsl))]);
    }

    private const string Fixture = "golden/ShaderOracle";

    /// <summary>Hex digits of a SHA-256 a content column keeps. A cache key keeps all 64: it names a file on a player's disk.</summary>
    private const int ShortHash = 16;

    /// <summary>Failures said one by one; past these the count says enough, and the folder holds every row.</summary>
    private const int Said = 12;

    /// <summary>The table against the shader path as it runs now. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ShaderOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: shaderc compiles nothing at boot in a game session"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }

        var texts = new Dictionary<string, string>(StringComparer.Ordinal);
        var got = new List<string>();
        int programs = 0, stages = 0;
        // the table is recorded from a process that has translated nothing for a module, and leaves none behind
        bool scalar = VkGlsl.ScalarBlocks;
        int aa = SmaaStage.Level;
        try
        {
            Sources(got);
            VkGlsl.ScalarBlocks = false;
            SmaaStage.Level = 0;
            List<Case> cases = [.. AlloyRenderer.ShaderOracleCases(log), .. VkGlsl.ShaderOracleCases(), .. ShaderOracleContent.Cases(log)];
            programs = cases.Count;
            // the device's answer to scalar layout reaches the text; a program it does not move is recorded once
            VkGlsl.ScalarBlocks = true;
            var std140 = cases.ToDictionary(c => c.Name, c => c, StringComparer.Ordinal);
            foreach (Case c in AlloyRenderer.ShaderOracleCases(log))
                if (!c.Stages.SequenceEqual(std140[c.Name].Stages)) cases.Add(c with { Name = c.Name + " @scalar" });
            VkGlsl.ScalarBlocks = false;
            stages = Programs(cases, got, texts);
            Reached(check, cases);
            foreach ((string name, string value) in ShaderOracleBehaviour.Rows(log)) got.Add($"behaviour\t{name}\t{Escape(value)}");
        }
        finally
        {
            VkGlsl.ScalarBlocks = scalar;
            SmaaStage.Level = aa;
            FbPostStage.DropProgram();
            ContentStage.Forget();
            StageResources.Forget();
        }
        Compare(check, log, got, texts);
        log.Info(check.Ok ? $"ShaderOracle.SelfCheck: passed ({programs} programs, {stages} stages, {got.Count} rows)"
                          : "ShaderOracle.SelfCheck: FAILED");
    }

    /// <summary>Every embedded shader file's own text, so a row that moved can be told from a shader that was edited.</summary>
    private static void Sources(List<string> rows)
    {
        var asm = typeof(ShaderOracle).Assembly;
        foreach (string res in asm.GetManifestResourceNames().Where(n => n.EndsWith(".glsl", StringComparison.Ordinal)).Order(StringComparer.Ordinal))
        {
            using var r = new StreamReader(asm.GetManifestResourceStream(res)!);
            rows.Add($"source\t{res}\t{Short(r.ReadToEnd().Replace("\r\n", "\n"))}");
        }
    }

    /// <summary>A row per stage (text, cache key, module) and one per program (its interface), in the order given. A stage
    /// two programs share is compiled once. Returns the distinct stages.</summary>
    private static int Programs(List<Case> cases, List<string> rows, Dictionary<string, string> texts)
    {
        var batch = new List<(string, string, ShaderStage)>();
        var seen = new HashSet<(ShaderStage, string)>();
        foreach (Case c in cases)
            foreach ((ShaderStage kind, string glsl) in c.Stages)
                if (c.Text?.Error == null && seen.Add((kind, glsl)))
                {
                    // a module an earlier run left behind is another compiler's word, not this one's
                    File.Delete(VulkanToolchain.CachePath(glsl, kind));
                    batch.Add((glsl, "shader oracle", kind));
                }
        var faces = new Dictionary<string, string>(StringComparer.Ordinal);
        VulkanToolchain.PrecompileBatch(System.Runtime.InteropServices.CollectionsMarshal.AsSpan(batch));
        foreach (Case c in cases)
        {
            if (c.Text?.Error is { } refused) { rows.Add($"refused\t{c.Name}\t{Escape(refused)}"); continue; }
            var spirv = new List<(ShaderStage Kind, byte[] Module)>();
            foreach ((ShaderStage kind, string glsl) in c.Stages)
            {
                string key = Path.GetFileName(VulkanToolchain.CachePath(glsl, kind));
                byte[]? module = VulkanToolchain.CompileOffThread(glsl, "shader oracle", kind, out string error);
                texts[$"{c.Name}.{kind}"] = glsl;
                rows.Add($"stage\t{c.Name}\t{kind}\t{Short(glsl)}\t{key}\t"
                       + (module == null ? "error " + Escape(error) : $"{module.Length}\t{Short(module)}"));
                if (module != null) spirv.Add((kind, module));
            }
            if (spirv.Count != c.Stages.Length) continue;
            string face = Interface(c, spirv);
            // two programs with one interface say it once
            rows.Add($"interface\t{c.Name}\t{(faces.TryAdd(face, c.Name) ? face : "as " + faces[face])}");
        }
        return batch.Count;
    }

    /// <summary>What the host is told about a program: its loose block member by member, its declarations, the initial
    /// values it has to write, its push members, and the bindings and written buffers of each module.</summary>
    private static string Interface(Case c, List<(ShaderStage Kind, byte[] Module)> spirv)
    {
        var sb = new StringBuilder();
        var inv = CultureInfo.InvariantCulture;
        if (c.Text is { } t)
        {
            if (t.Loose.Count > 0)
            {
                string[] names = t.Loose.Select(u => VkGlsl.Spelling(u.Name)).ToArray();
                uint at = VulkanToolchain.UniformBase + VkGlsl.LooseBinding;
                (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? block = null;
                // the fragment module answers first, as it does for the renderer
                for (int i = spirv.Count - 1; i >= 0 && block == null; i--) block = VkSpirv.Block(spirv[i].Module, 0, at, names);
                sb.Append("loose=");
                if (block is not { } b) sb.Append("absent");
                else
                {
                    sb.Append(inv, $"{b.Bytes}");
                    var laid = LooseBlock.Members(t.Loose, b.Members).ToDictionary(m => m.Name, StringComparer.Ordinal);
                    foreach (VkLoose u in t.Loose)
                        sb.Append(inv, $",{u.Type} {u.Name}{u.Array}").Append(laid.TryGetValue(u.Name, out var m)
                            ? string.Create(inv, $"@{m.Offset}+{m.Bytes}/{m.Stride}{(m.Ints ? "i" : "")}") : "@none");
                }
                sb.Append("; ");
            }
            if (t.Opaques.Count > 0)
                sb.Append("opaque=").AppendJoin(',', t.Opaques.Select(o => string.Create(inv, $"{o.Type} {o.Name}@{o.Set}.{o.Binding}{Code(o.Kind)}"))).Append("; ");
            if (t.Initializers.Count > 0) sb.Append("init=").AppendJoin(',', t.Initializers).Append("; ");
            string[] push = [.. VkGlsl.Push.Select(p => p.Name), .. t.Tail.All.Select(p => p.Name)];
            // every member is a word, so one out of its place is worth a name and the rest are not
            foreach ((ShaderStage kind, byte[] module) in spirv)
                if (VkSpirv.Push(module, push) is { } p)
                    sb.Append(inv, $"push.{kind}={p.Bytes}").AppendJoin("", push.Where((n, i) => p.Members[n] != (4 * i, 4))
                                                                                .Select(n => string.Create(inv, $",{n}@{p.Members[n].Offset}+{p.Members[n].Size}"))).Append("; ");
        }
        foreach ((ShaderStage kind, byte[] module) in spirv)
            sb.Append(inv, $"{kind}=").AppendJoin(' ', VkPrograms.Bindings(module).Order())
              .Append(inv, $" writes {VkSpirv.WritableStorageMask(module, VulkanToolchain.StorageBase):x}; ");
        return sb.ToString(0, sb.Length - 2);
    }

    private static char Code(VkBindKind k) => k switch
    {
        VkBindKind.Sampled => 't', VkBindKind.StorageImage => 'i', VkBindKind.UniformBlock => 'u', _ => 's',
    };

    /// <summary>Files <see cref="Reached"/> cannot place by their lines, each with where they are. Written out by hand: a new
    /// shader that is in no case fails until it has one or a line here.</summary>
    private static readonly Dictionary<string, string> ByHand = new(StringComparer.Ordinal)
    {
        ["cx_castmask_v.glsl"] = "nowhere: only the caster suite reads it, and the masked casters draw the layered text",
        ["cx_mvfront.glsl"] = "gui model front, whose build fills the cut-off into its one line",
        ["cx_a2cseed_f.glsl"] = "post coverage seed, one line of a built-in",
        ["cx_cast_f.glsl"] = "effect casters, an empty main",
        ["cx_cast_fs.glsl"] = "effect casters, an empty main",
        ["cx_gatherblk.glsl"] = "plain caster cull, a block",
        ["cx_post_vs.glsl"] = "every post stage, the full-screen triangle",
        ["cx_sky_fs.glsl"] = "sky pair, whose region replaces the stub",
    };

    /// <summary>Every embedded file is in some program the table records: a library by the bracket its text stands in, a
    /// stage by one program holding every line of it that the build leaves as written.</summary>
    private static void Reached(Checker check, List<Case> cases)
    {
        var stages = new Dictionary<string, HashSet<int>>(StringComparer.Ordinal);
        var asm = typeof(ShaderOracle).Assembly;
        string[] files = asm.GetManifestResourceNames().Where(n => n.EndsWith(".glsl", StringComparison.Ordinal)).Order(StringComparer.Ordinal).ToArray();
        foreach (string f in files)
        {
            stages[ShaderSource.LibMark + f[..^5]] = [];
            foreach (string line in Lines(ShaderSource.Get(f))) stages.TryAdd(line, []);
        }
        int at = 0;
        foreach (Case c in cases)
            foreach ((_, string glsl) in c.Stages)
            {
                foreach (string line in glsl.Split('\n'))
                    if (stages.TryGetValue(line.Trim(), out var held)) held.Add(at);
                at++;
            }
        foreach (string f in files)
        {
            bool hit = stages[ShaderSource.LibMark + f[..^5]].Count > 0;
            if (!hit)
            {
                HashSet<int>? all = null;
                foreach (string line in Lines(ShaderSource.Get(f)))
                    if (all == null) all = [.. stages[line]]; else all.IntersectWith(stages[line]);
                hit = all is { Count: > 0 };
            }
            check.Expect(hit || ByHand.ContainsKey(f), $"{f} is in no program the table records -- add its program to the cases");
        }
    }

    /// <summary>The lines of a stage the build carries over as they stand: not a declaration the translator moves, a
    /// built-in it respells, a token it expands or a region mark.</summary>
    private static IEnumerable<string> Lines(string src)
        => src.Split('\n').Select(l => l.Trim()).Where(l => l.Length > 24 && !l.StartsWith("//") && !l.StartsWith("#include") && !l.Contains('@') && !l.Contains("uniform ") && !l.Contains("layout(") && !l.Contains(" in ") && !l.Contains(" out ")
                                                             && !l.StartsWith("in ") && !l.StartsWith("out ") && !l.Contains("gl_") && !l.Contains('$') && !l.Contains("sampler2D("));

    /// <summary>The recorded rows against <paramref name="got"/>. What differs is written, with every stage's text, beside
    /// the shader cache: two checkouts' folders diffed say what moved.</summary>
    private static void Compare(Checker check, ExtenderLog log, List<string> got, Dictionary<string, string> texts)
    {
        using Stream? s = typeof(ShaderOracle).Assembly.GetManifestResourceStream(Fixture);
        string recorded = s == null ? "" : new StreamReader(s).ReadToEnd();
        List<string> want = recorded.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0 && l[0] != '#').ToList();
        check.Expect(want.Count > 0, "the recorded table is embedded and holds rows");
        Dictionary<string, string> wantBy = Keyed(want), gotBy = Keyed(got);
        check.Expect(wantBy.Count == want.Count && gotBy.Count == got.Count, "no two rows of the table name one thing");
        var bad = new List<string>();
        foreach ((string key, string row) in gotBy)
            if (!wantBy.TryGetValue(key, out string? rec)) bad.Add($"{key} is not in the recorded table");
            else if (rec != row) bad.Add($"{key} {Differs(rec, row)}");
        foreach (string key in wantBy.Keys)
            if (!gotBy.ContainsKey(key)) bad.Add($"{key} is recorded, and nothing produced it");
        if (bad.Count == 0) return;
        string dir = Path.Combine(ShaderCache.Dir, "oracle");
        Directory.CreateDirectory(dir);
        File.WriteAllLines(Path.Combine(dir, "actual.tsv"), got);
        foreach ((string name, string glsl) in texts)
            File.WriteAllText(Path.Combine(dir, string.Concat(name.Select(ch => char.IsLetterOrDigit(ch) || ch is '.' or '-' or '_' ? ch : '_')) + ".glsl"), glsl);
        for (int i = 0; i < bad.Count && i < Said; i++) check.Expect(false, bad[i]);
        check.Expect(false, $"{bad.Count} of {want.Count} recorded rows differ -- {dir} holds every row and stage text as built now");
    }

    /// <summary>Rows by what they are about: the kind and the name, and for a stage which one.</summary>
    private static Dictionary<string, string> Keyed(List<string> rows)
    {
        var d = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string row in rows)
        {
            string[] f = row.Split('\t');
            d[string.Join(' ', f[..Math.Min(f.Length, f[0] == "stage" ? 3 : 2)])] = row;
        }
        return d;
    }

    /// <summary>The first field two rows of one thing differ in, by name, with both values from where they part.</summary>
    private static string Differs(string want, string got)
    {
        string[] w = want.Split('\t'), g = got.Split('\t');
        int i = 0;
        while (i < w.Length && i < g.Length && w[i] == g[i]) i++;
        string[] names = w[0] == "stage" ? ["", "", "", "text", "cache key", "module length", "module"] : ["", "", "value"];
        string a = i < w.Length ? w[i] : "", b = i < g.Length ? g[i] : "";
        int at = 0;
        while (at < a.Length && at < b.Length && a[at] == b[at]) at++;
        at = Math.Max(0, at - 24);
        return $"{(i < names.Length ? names[i] : "row")}: recorded `{Clip(a[at..])}`, built `{Clip(b[at..])}`";
    }

    private static string Clip(string s) => s.Length > 160 ? s[..160] + "..." : s;

    internal static string Escape(string s) => s.Replace("\\", "\\\\").Replace("\r", "\\r").Replace("\n", "\\n").Replace("\t", "\\t");

    internal static string Short(string text) => Short(Encoding.UTF8.GetBytes(text));

    internal static string Short(ReadOnlySpan<byte> bytes) => Convert.ToHexStringLower(Sha256.HashData(bytes))[..ShortHash];
}
