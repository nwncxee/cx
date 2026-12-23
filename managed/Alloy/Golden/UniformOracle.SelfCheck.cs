using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the renderer writes into every uniform block and binds to every descriptor, held to a table recorded once
/// (<c>Fixtures/UniformOracle.tsv</c>, whose head says how to read a row and when one may change). The renderer's own fill
/// and bind code runs over a device that makes nothing (<see cref="VkBackend.Headless"/>), from inputs pinned one by one, so
/// it needs no GPU and no game.</summary>
internal static class UniformOracle
{
    private const string Fixture = "golden/UniformOracle";

    /// <summary>Failures said one by one; past these the count says enough, and the folder holds every row.</summary>
    private const int Said = 12;

    /// <summary>The uniform offsets' alignment on the device the table was recorded for: the largest Vulkan allows one to ask.</summary>
    internal const int UniformAlign = 256;

    /// <summary>The table against the fills and binds as they run now. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UniformOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: shaderc compiles nothing at boot in a game session"); return; }
        if (!ProgramChecks.Staged()) { check.Skip("the staged shaderc did not load"); return; }
        bool scalar = VulkanToolchain.ScalarBlocks;
        int groups = UniformPins.Groups.Length > 0 ? KnobGroup.All.Count : 0;
        var runs = new UniformSink[2];
        try
        {
            for (int k = 0; k < runs.Length; k++)
            {
                VulkanToolchain.ScalarBlocks = k == 1;
                runs[k] = new UniformSink(check);
                AlloyRenderer.UniformOracleRows(runs[k], log);
            }
        }
        finally { VulkanToolchain.ScalarBlocks = scalar; }
        check.Expect(KnobGroup.All.Count == groups, "no settings group declared itself inside a fill, unpinned (UniformPins.Groups names them all)");
        (List<string> rows, Dictionary<string, string> values) = Merge(check, runs[0], runs[1]);
        Compare(check, rows, values);
        log.Info(check.Ok ? $"UniformOracle.SelfCheck: passed ({rows.Count} rows, {runs[0].Fills.Count} blocks in both layouts)" : "UniformOracle.SelfCheck: FAILED");
    }

    /// <summary>One row for what both layouts agree on, one each where they do not. A block has one row for its two layouts:
    /// each one's size and hash, then a digest of every member's own bytes, which the layouts have to share.</summary>
    private static (List<string> Rows, Dictionary<string, string> Values) Merge(Checker check, UniformSink a, UniformSink b)
    {
        var rows = new List<string>();
        var values = new Dictionary<string, string>(StringComparer.Ordinal);
        var other = b.Text.ToDictionary(t => (t.Kind, t.Name), t => t.Value);
        var seen = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach ((string kind, string name, string value) in a.Text)
        {
            Row(kind, name, value);
            if (!other.Remove((kind, name), out string? v)) check.Expect(false, $"{kind} {name} exists in the std140 layout alone");
            else if (v != value) Row(kind, name + " @scalar", v);
        }
        foreach ((string Kind, string Name) k in other.Keys) check.Expect(false, $"{k.Kind} {k.Name} exists in the scalar layout alone");
        var packed = b.Fills.ToDictionary(f => f.Name, StringComparer.Ordinal);
        var tables = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (UniformSink.Filled f in a.Fills)
        {
            if (!packed.Remove(f.Name, out UniformSink.Filled? p)) { check.Expect(false, $"{f.Name} is filled in the std140 layout alone"); continue; }
            string names = string.Join(' ', f.Members.Select(m => m.Name));
            check.Expect(names == string.Join(' ', p.Members.Select(m => m.Name)), $"{f.Name}'s two layouts declare one list of members");
            if (tables.TryAdd(names, f.Name)) Row("members", f.Name, names);
            var digests = new StringBuilder();
            var said = new StringBuilder();
            for (int i = 0; i < f.Members.Length && i < p.Members.Length; i++)
            {
                LooseMember s = f.Members[i], t = p.Members[i];
                byte[] own = Elements(t, p.Block, t);
                check.Expect(own.AsSpan().SequenceEqual(Elements(s, f.Block, t)), $"{f.Name}: {s.Name} holds one value in both layouts");
                digests.Append(i == 0 ? "" : " ").Append(own.AsSpan().ContainsAnyExcept((byte)0) ? ShaderOracle.Short(own)[..4] : "0");
                said.Append(s.Name).Append(" = ").Append(Value(own, s.Ints)).Append('\n');
            }
            values[$"fill {f.Name}"] = said.ToString();
            Row("fill", f.Name, $"{f.Block.Length} {ShaderOracle.Short(f.Block)}\t{p.Block.Length} {ShaderOracle.Short(p.Block)}\t{tables[names]}\t{digests}", same: false);
        }
        foreach (string k in packed.Keys) check.Expect(false, $"{k} is filled in the scalar layout alone");
        return (rows, values);

        void Row(string kind, string name, string value, bool same = true)
        {
            // what two rows of a kind share is said once
            if (same && value.Length > 40 && !seen.TryAdd(kind + value, name)) value = "as " + seen[kind + value];
            rows.Add($"{kind}\t{name}\t{value}");
        }
    }

    /// <summary>Member <paramref name="at"/>'s bytes in <paramref name="block"/> without the padding its layout puts between
    /// elements, whose own size is <paramref name="tight"/>'s, the scalar layout's.</summary>
    private static byte[] Elements(LooseMember at, byte[] block, LooseMember tight)
    {
        if (tight.Stride == 0) return block.AsSpan(at.Offset, tight.Bytes).ToArray();
        int n = tight.Bytes / tight.Stride;
        var own = new byte[n * tight.Stride];
        for (int i = 0; i < n; i++) block.AsSpan(at.Offset + i * at.Stride, tight.Stride).CopyTo(own.AsSpan(i * tight.Stride));
        return own;
    }

    private static string Value(byte[] own, bool ints)
        => ints ? string.Join(' ', MemoryMarshal.Cast<byte, int>(own).ToArray())
                : string.Join(' ', MemoryMarshal.Cast<byte, float>(own).ToArray().Select(v => v.ToString("R", CultureInfo.InvariantCulture)));

    /// <summary>The recorded rows against <paramref name="got"/>. What differs is written, with every member's value, beside the
    /// shader cache.</summary>
    private static void Compare(Checker check, List<string> got, Dictionary<string, string> values)
    {
        using Stream? s = typeof(UniformOracle).Assembly.GetManifestResourceStream(Fixture);
        string recorded = s == null ? "" : new StreamReader(s).ReadToEnd();
        List<string> want = recorded.Split('\n').Select(l => l.TrimEnd('\r')).Where(l => l.Length > 0 && l[0] != '#').ToList();
        check.Expect(want.Count > 0, "the recorded table is embedded and holds rows");
        Dictionary<string, string> wantBy = Keyed(want), gotBy = Keyed(got);
        check.Expect(wantBy.Count == want.Count && gotBy.Count == got.Count, "no two rows of the table name one thing");
        var names = got.Select(r => r.Split('\t')).Where(f => f[0] == "members").ToDictionary(f => f[1], f => f[2].Split(' '), StringComparer.Ordinal);
        var bad = new List<string>();
        foreach ((string key, string row) in gotBy)
            if (!wantBy.TryGetValue(key, out string? rec)) bad.Add($"{key} is not in the recorded table");
            else if (rec != row) bad.Add($"{key}: {Differs(rec.Split('\t'), row.Split('\t'), names)}");
        foreach (string key in wantBy.Keys)
            if (!gotBy.ContainsKey(key)) bad.Add($"{key} is recorded, and nothing produced it");
        if (bad.Count == 0) return;
        string dir = Path.Combine(ShaderCache.Dir, "uniform-oracle");
        Directory.CreateDirectory(dir);
        File.WriteAllLines(Path.Combine(dir, "actual.tsv"), got);
        File.WriteAllLines(Path.Combine(dir, "values.txt"), values.Select(v => $"{v.Key}\n{v.Value}"));
        for (int i = 0; i < bad.Count && i < Said; i++) check.Expect(false, bad[i]);
        check.Expect(false, $"{bad.Count} of {want.Count} recorded rows differ -- {dir} holds every row and every member's value as filled now");
    }

    private static Dictionary<string, string> Keyed(List<string> rows)
    {
        var d = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (string row in rows) { string[] f = row.Split('\t', 3); d[$"{f[0]} {f[1]}"] = row; }
        return d;
    }

    /// <summary>What two rows of one thing differ in: the members of a block by name, else the words from where they part.</summary>
    private static string Differs(string[] want, string[] got, Dictionary<string, string[]> names)
    {
        if (want[0] == "fill" && want.Length == 6 && got.Length == 6 && want[4] == got[4] && names.TryGetValue(got[4], out string[]? of))
        {
            string[] w = want[5].Split(' '), g = got[5].Split(' ');
            string[] moved = [.. of.Where((_, i) => i < w.Length && i < g.Length && w[i] != g[i])];
            if (moved.Length > 0) return $"{string.Join(", ", moved.Take(6))}{(moved.Length > 6 ? $" and {moved.Length - 6} more" : "")} filled with another value";
            return $"its members hold what they did, its bytes do not (recorded {want[2]} / {want[3]}, filled {got[2]} / {got[3]})";
        }
        string[] a = string.Join('\t', want.Skip(2)).Split(' ', '\t'), b = string.Join('\t', got.Skip(2)).Split(' ', '\t');
        int at = 0;
        while (at < a.Length && at < b.Length && a[at] == b[at]) at++;
        return $"recorded `{string.Join(' ', a.Skip(at).Take(6))}`, got `{string.Join(' ', b.Skip(at).Take(6))}`";
    }
}

/// <summary>One layout's rows as <see cref="UniformOracle"/> collects them.</summary>
internal sealed class UniformSink(Checker check)
{
    /// <summary>A block a fill staged, copied as it was.</summary>
    internal sealed record Filled(string Name, LooseMember[] Members, byte[] Block);

    internal readonly Checker Check = check;
    internal readonly List<Filled> Fills = [];
    internal readonly List<(string Kind, string Name, string Value)> Text = [];
    private readonly HashSet<string> _names = new(StringComparer.Ordinal);
    private readonly HashSet<string> _touched = new(StringComparer.Ordinal), _declared = new(StringComparer.Ordinal);

    /// <summary>The device whose fills <see cref="Taps"/> records.</summary>
    internal VkBackend.HeadlessIds? Device;

    /// <summary>Records every block <paramref name="run"/> fills, the second and later ones numbered.</summary>
    internal void Taps(string name, Action run)
    {
        Device!.Filled = (m, b) => Fill(name, m, b);
        try { run(); }
        finally { Device.Filled = null; }
    }

    internal void Fill(string name, LooseMember[] members, byte[] block)
    {
        Fills.Add(new Filled(Unique("fill", name), members, block.ToArray()));
        foreach (LooseMember m in members)
        {
            _declared.Add(m.Name);
            if (block.AsSpan(m.Offset, m.Bytes).ContainsAnyExcept((byte)0)) _touched.Add(m.Name);
        }
    }

    /// <summary>Members no recorded state filled with anything but zero: what the inputs leave unseen.</summary>
    internal IEnumerable<string> NeverSet => _declared.Except(_touched).Order(StringComparer.Ordinal);

    internal void Say(string kind, string name, string value) => Text.Add((kind, Unique(kind, name), value));

    /// <summary>A block with no table of members: its size, its hash, and a digest of every 64 bytes.</summary>
    internal void Block(string name, ReadOnlySpan<byte> bytes)
    {
        var sb = new StringBuilder(string.Create(CultureInfo.InvariantCulture, $"{bytes.Length} {ShaderOracle.Short(bytes)}\t"));
        for (int at = 0; at < bytes.Length; at += 64)
        {
            ReadOnlySpan<byte> part = bytes[at..Math.Min(at + 64, bytes.Length)];
            sb.Append(at == 0 ? "" : " ").Append(part.ContainsAnyExcept((byte)0) ? ShaderOracle.Short(part)[..4] : "0");
        }
        Say("block", name, sb.ToString());
    }

    private string Unique(string kind, string name)
    {
        string n = name;
        for (int k = 2; !_names.Add($"{kind} {n}"); k++) n = $"{name} #{k}";
        return n;
    }
}
