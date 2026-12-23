using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The shader text path as the C# callers reach it: every Alloy stage and library is a <c>.glsl</c> file under
/// <c>managed/Alloy/Shaders/</c>, embedded in the Rust library (ADR 0012), whose <c>cx_core::alloy::shader</c> splices the
/// <c>#include "other.glsl"</c> lines between brackets and swaps a .shd into a bracket. This class keeps the expanded
/// strings and names the content chain.</summary>
internal static class ShaderSource
{
    /// <summary>Opens a spliced library: the line is this plus its resref.</summary>
    internal const string LibMark = "//@cx-lib ";
    /// <summary>Closes a spliced library: the line is this plus its resref.</summary>
    internal const string EndMark = "//@cx-end ";

    /// <summary>The most characters a stage may expand to, and the most bytes an override may have.</summary>
    internal const int MaxExpandedChars = 4 * 1024 * 1024;

    private sealed class SourceCache
    {
        public readonly ConcurrentDictionary<string, string> Expanded = new(StringComparer.Ordinal);
        public readonly Lazy<string[]> Names = new(RustHost.ShdNames);
    }

    private static readonly SourceCache _cache = new();

    /// <summary>Every embedded file's name, in ordinal order.</summary>
    internal static ReadOnlySpan<string> Files => _cache.Names.Value;

    /// <summary>One embedded stage or library, its includes spliced and cached: a name gives the same object every time.
    /// Returns "" (logged) for a name no file has -- the program built from it then fails to compile, which is the loud
    /// failure.</summary>
    internal static string Get(string name)
        => _cache.Expanded.TryGetValue(name, out string? hit) ? hit
         : RustHost.ShdEmbedded(name, expand: true) is { } text ? _cache.Expanded.GetOrAdd(name, text) : "";

    /// <summary>Embedded file <paramref name="name"/> as it is written, its includes unexpanded; null for no such file.</summary>
    internal static string? Raw(string name) => RustHost.ShdEmbedded(name, expand: false);

    /// <summary>A content override's text with its includes spliced as an embedded stage's are: what
    /// <see cref="ShaderResource.Override"/> hands back, and what a golden standing one in hands over.</summary>
    internal static string Expand(string src, string name) => RustHost.ShdExpand(src, name) ?? "";

    /// <summary>Expand a content override's <c>#include</c>s. False, logged, when it exceeds the budget.</summary>
    internal static bool TryExpand(string src, string name, out string? expanded)
        => (expanded = RustHost.ShdExpand(src, name)) != null;

    /// <summary>True when <paramref name="src"/> carries a spliced library a content override could replace.</summary>
    internal static bool HasLibs(string src) => src.Contains(LibMark, StringComparison.Ordinal);

    /// <summary><paramref name="src"/> with every bracketed library the resource chain supplies as
    /// <c>&lt;resref&gt;.shd</c> swapped in; the rest stays embedded, and an override's own <c>#include</c>s
    /// are expanded (and themselves overridable). Returns <paramref name="src"/> itself when nothing was
    /// swapped. ponytail: one resman ask per bracket, not per resref -- cache if build time ever shows it.</summary>
    internal static string Content(string src, ExtenderLog? log)
        => HasLibs(src) ? RustHost.ShdSwap(src, quiet: log == null) ?? src : src;

    /// <summary><see cref="Content(string, ExtenderLog?)"/>, refused for the embedded libraries when the swap leaves the
    /// stage reading a uniform block's terms as loose uniforms (<see cref="RustHost.ShdBlocksSafe"/>).</summary>
    internal static string Lib(string src, ExtenderLog? log, string what)
        => HasLibs(src) ? RustHost.ShdLib(src, what, quiet: log == null) ?? src : src;

    /// <summary><see cref="Content(string, ExtenderLog?)"/> with the resource chain stood in by <paramref name="lookup"/>.</summary>
    internal static string Content(string src, Func<string, string?> lookup)
        => HasLibs(src) ? RustHost.ShdContent(src, lookup) ?? src : src;

    /// <summary>Every embedded library -- a file no stage resref names -- as (resref, its own text, includes
    /// unexpanded): the dump's starting point for a library override.</summary>
    internal static IEnumerable<(string Ref, string Text)> Libraries()
    {
        HashSet<string> stages = new();
        foreach ((string r, _) in ShaderStages.All) stages.Add(r);
        foreach (string res in _cache.Names.Value)
            if (!stages.Contains(res[..^5]) && Raw(res) is string t)
                yield return (res[..^5], t);
    }

    /// <summary>Every GLSL text the image ships, named: each embedded stage and library with its includes
    /// spliced, plus the stages composed in C#. This is the text a binding-contract check reads, so a block
    /// or a slot declared anywhere is seen by it.</summary>
    internal static List<(string Name, string Src)> EveryStage()
    {
        var texts = new List<(string, string)>();
        foreach (string res in Files) texts.Add((res, Get(res)));
        texts.Add(("CasterGather.GatherCs", CasterGather.GatherCs));
        texts.Add(("CasterGather.LayerCs", CasterGather.LayerCs));
        texts.Add(("cx_ownlit_fs, bindless", VkPrograms.Gl(VkPrograms.Effect.ContentLit, null, embeddedOnly: true).Fs));
        texts.Add(("GpuGolden.CaseBlocks", GpuGolden.CaseBlocks(1, 1)));
        return texts;
    }

    /// <summary>Every embedded .glsl reaches C# with text, the swap runs through the callback, and a text nothing changed
    /// is the same object back. That every name is a resref and every include resolves is
    /// <c>cx_core::alloy::shader</c>'s own test.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        List<string> bad = new();
        int n = Files.Length;
        foreach (string res in Files)
            if (Get(res).Length == 0) bad.Add(res);
        // the library swap: nothing supplied is the same object back; a nested library is reached; an
        // override's own #include expands; the text either side of the bracket survives
        string lit = Get("cx_ownlit_fs.glsl");
        string over = "// SELFCHECK FOGMIX\n#include \"cx_ssaolib.glsl\"\n";
        string swapped = Content(lit, r => r == "cx_fogmix" ? over : null);
        if (!ReferenceEquals(Content(lit, _ => null), lit)
            || !swapped.Contains("// SELFCHECK FOGMIX") || swapped.Contains("vec3 CxFogColourLin(")
            || !lit.Contains("vec3 CxFogColourLin(") || !swapped.Contains(LibMark + "cx_ssaolib\n")
            || swapped.Length - swapped.Replace("#include \"", "").Length != 0
            || !swapped.StartsWith(lit[..lit.IndexOf(LibMark + "cx_fogmix\n", StringComparison.Ordinal)], StringComparison.Ordinal)
            || !swapped.EndsWith(lit[(lit.IndexOf(EndMark + "cx_fogmix\n", StringComparison.Ordinal))..], StringComparison.Ordinal))
            bad.Add("the library swap (Content)");
        const string leaf = "//@cx-lib cx_leaf\nold\n//@cx-end cx_leaf\n";
        string nested = "//@cx-lib cx_outer\n" + leaf + "//@cx-end cx_outer\n" + leaf;
        int visits = 0;
        string same = Content(nested, _ => { visits++; return null; });
        string changed = Content(nested, r => r == "cx_leaf" ? "new" : null);
        if (!ReferenceEquals(same, nested) || visits != 3 || changed != nested.Replace("old", "new"))
            bad.Add("nested and sibling libraries must both see a late leaf override");
        // exponential include/library bomb hits the expansion budget and falls back cleanly
        string bomb = string.Concat(System.Linq.Enumerable.Repeat("#include \"cx_fogmix.glsl\"\n", 8));
        string bombRes = Content(lit, r => r == "cx_fogmix" ? bomb : null);
        if (!ReferenceEquals(bombRes, lit))
            bad.Add("exponential library bomb did not fall back to embedded source");
        // synthetic //@cx-lib markers inside an override cannot hijack another library lookup
        bool hijacked = false;
        string forged = LibMark + "cx_forged\n" + EndMark + "cx_forged\n";
        _ = Content(lit, r => { if (r == "cx_forged") hijacked = true; return r == "cx_fogmix" ? forged : null; });
        if (hijacked)
            bad.Add("forged //@cx-lib marker inside an override triggered a lookup");
        string? thrown = null;
        try { _ = Content(lit, r => throw new InvalidOperationException(r)); }
        catch (InvalidOperationException e) { thrown = e.Message; }
        if (thrown == null || !lit.Contains(LibMark + thrown + "\n"))
            bad.Add("what a lookup throws must reach Content's caller, from the first bracket asked");
        bool ok = n > 0 && bad.Count == 0;
        log.Info(ok ? $"ShaderSource.SelfCheck: passed ({n} embedded .glsl, each with text)"
                    : $"ShaderSource.SelfCheck: FAILED -- {(n == 0 ? "no .glsl embedded at all" : "" + string.Join(", ", bad))}");
        return ok;
    }
}
