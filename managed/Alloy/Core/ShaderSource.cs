using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Text;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The embedded GLSL: every Alloy stage and library is a <c>.glsl</c> file under
/// <c>managed/Alloy/Shaders/</c>, embedded in the image (ADR 0012), and this is the one reader. A file
/// composes others with <c>#include "Other.glsl"</c> on a line of its own, spliced here; anything else stands
/// as written. A spliced library is bracketed, which is what lets <see cref="Content"/> swap a .shd into it.</summary>
internal static class ShaderSource
{
    /// <summary>Opens a spliced library: the line is this plus its resref.</summary>
    internal const string LibMark = "//@cx-lib ";
    /// <summary>Closes a spliced library: the line is this plus its resref.</summary>
    internal const string EndMark = "//@cx-end ";

    /// <summary>Include nesting cap. Four is the deepest chain that ships; the cap is what turns a cycle
    /// into a log line instead of a hang.</summary>
    private const int MaxDepth = 8;

    /// <summary>Generous upper bound on total expanded shader length (4 MiB of chars): accommodates large
    /// authored shaders while blocking exponential <c>#include</c> / library-override OOM bombs.</summary>
    internal const int MaxExpandedChars = 4 * 1024 * 1024;

    /// <summary>Generous upper bound on cumulative <c>#include</c> and library-override expansions per stage.</summary>
    internal const int MaxExpansions = 256;

    private struct ExpansionBudget
    {
        public int Expansions;
        public int Chars;
        public bool Exceeded;

        public bool TakeExpansion()
        {
            if (Exceeded) return false;
            if (++Expansions > MaxExpansions) { Exceeded = true; return false; }
            return true;
        }

        public bool TakeChars(int count)
        {
            if (Exceeded) return false;
            if (count < 0 || Chars > MaxExpandedChars - count) { Exceeded = true; return false; }
            Chars += count;
            return true;
        }
    }

    private sealed class SourceCache
    {
        public readonly ConcurrentDictionary<string, string> Expanded = new(StringComparer.Ordinal);
    }

    private static readonly SourceCache _cache = new();

    /// <summary>One embedded stage or library, its includes spliced and cached. Returns "" (logged) for a name no
    /// resource answers -- the program built from it then fails to compile, which is the loud failure.</summary>
    internal static string Get(string name)
        => _cache.Expanded.TryGetValue(name, out string? hit) ? hit : GetAndCache(name);

    private static string GetAndCache(string name)
    {
        string text = Get(name, 0);
        if (text.Length > 0) _cache.Expanded.TryAdd(name, text);
        return text;
    }

    /// <summary>A content override's text with its includes spliced as an embedded stage's are: what
    /// <see cref="ShaderResource.Override"/> hands back, and what a golden standing one in hands over.</summary>
    internal static string Expand(string src, string name)
    {
        TryExpand(src, name, out string? expanded);
        return expanded ?? "";
    }

    /// <summary>Expand a content override's <c>#include</c>s under <see cref="MaxExpandedChars"/> /
    /// <see cref="MaxExpansions"/>. Returns false when untrusted input exceeds the budget.</summary>
    internal static bool TryExpand(string src, string name, out string? expanded)
    {
        var budget = new ExpansionBudget();
        string result = Expand(StripUntrustedMarks(src), name, 0, ref budget);
        if (budget.Exceeded)
        {
            KnobGroup.Log?.Always($"ShaderSource: refused '{name}' -- exceeded expansion budget ({MaxExpansions} includes / {MaxExpandedChars} chars)");
            expanded = null;
            return false;
        }
        expanded = result;
        return true;
    }

    /// <summary>Neutralize raw <see cref="LibMark"/> / <see cref="EndMark"/> directives from untrusted content
    /// overrides so an override cannot forge library brackets; real <c>#include</c>s still emit brackets.</summary>
    private static string StripUntrustedMarks(string src)
    {
        if (!src.Contains(LibMark, StringComparison.Ordinal) && !src.Contains(EndMark, StringComparison.Ordinal))
            return src;
        return src.Replace(LibMark, "// cx-lib ", StringComparison.Ordinal)
                  .Replace(EndMark, "// cx-end ", StringComparison.Ordinal);
    }

    private static string Get(string name, int depth)
    {
        var budget = new ExpansionBudget();
        return Get(name, depth, ref budget);
    }

    private static string Get(string name, int depth, ref ExpansionBudget budget)
    {
        string? src = Read(name);
        if (src == null)
        {
            KnobGroup.Log?.Info($"ShaderSource: no embedded {name} -- whatever names it will not build");
            return "";
        }
        return Expand(src, name, depth, ref budget);
    }

    private static string Expand(string src, string name, int depth, ref ExpansionBudget budget)
    {
        if (budget.Exceeded) return "";
        if (depth >= MaxDepth)
        {
            KnobGroup.Log?.Info($"ShaderSource: {name} is {MaxDepth} includes deep -- a cycle? its own includes stand unexpanded");
            budget.TakeChars(src.Length);
            return budget.Exceeded ? "" : src;
        }
        if (!src.Contains("#include \""))
        {
            budget.TakeChars(src.Length);
            return budget.Exceeded ? "" : src;
        }
        string[] lines = src.Split('\n');
        int initCap = Math.Min(Math.Max(src.Length, 256), MaxExpandedChars);
        StringBuilder sb = new(initCap);
        for (int i = 0; i < lines.Length; i++)
        {
            string inc = Included(lines[i]);
            if (inc.Length > 0)
            {
                if (!budget.TakeExpansion()) return "";
                string body = Get(inc, depth + 1, ref budget);
                if (budget.Exceeded) return "";
                if (body.Length > 0)
                {
                    string r = inc[..^5];
                    int added = LibMark.Length + r.Length + 1 + body.Length + (body.EndsWith('\n') ? 0 : 1) + EndMark.Length + r.Length + 1;
                    if (sb.Length > MaxExpandedChars - added) { budget.Exceeded = true; return ""; }
                    sb.Append(LibMark).Append(r).Append('\n').Append(body);
                    if (!body.EndsWith('\n')) sb.Append('\n');
                    sb.Append(EndMark).Append(r).Append('\n');
                    continue;
                }
            }
            int lineAdd = lines[i].Length + (i < lines.Length - 1 ? 1 : 0);
            if (!budget.TakeChars(lineAdd) || sb.Length > MaxExpandedChars - lineAdd) { budget.Exceeded = true; return ""; }
            sb.Append(lines[i]);
            if (i < lines.Length - 1) sb.Append('\n');
        }
        return sb.ToString();
    }

    /// <summary>True when <paramref name="src"/> carries a spliced library a content override could replace.</summary>
    internal static bool HasLibs(string src) => src.Contains(LibMark, StringComparison.Ordinal);

    /// <summary><paramref name="src"/> with every bracketed library the resource chain supplies as
    /// <c>&lt;resref&gt;.shd</c> swapped in; the rest stays embedded, and an override's own <c>#include</c>s
    /// are expanded (and themselves overridable). Returns <paramref name="src"/> itself when nothing was
    /// swapped. ponytail: one resman ask per bracket, not per resref -- cache if build time ever shows it.</summary>
    internal static string Content(string src, ExtenderLog? log)
        => HasLibs(src) ? Content(src, r => r == Unseen.LookRef ? Unseen.LookFile(log) : ShaderResource.Override(r, log), 0) : src;

    /// <summary><see cref="Content(string, ExtenderLog?)"/> with the resource chain stood in by <paramref name="lookup"/>.</summary>
    internal static string Content(string src, Func<string, string?> lookup, int depth = 0)
    {
        var budget = new ExpansionBudget();
        string result = ContentCore(src, lookup, depth, ref budget);
        if (budget.Exceeded)
        {
            KnobGroup.Log?.Always($"ShaderSource: content library override exceeded expansion budget ({MaxExpansions} expansions / {MaxExpandedChars} chars) -- keeping embedded stage");
            return src;
        }
        return result;
    }

    private static string ContentCore(string src, Func<string, string?> lookup, int depth, ref ExpansionBudget budget)
    {
        if (depth >= MaxDepth || budget.Exceeded) return src;
        StringBuilder? sb = null;
        int copied = 0, pos = 0, at;
        while ((at = src.IndexOf(LibMark, pos, StringComparison.Ordinal)) >= 0)
        {
            int eol = src.IndexOf('\n', at);
            if (eol < 0) break;
            string r = src[(at + LibMark.Length)..eol];
            string end = EndMark + r + "\n";
            int close = src.IndexOf(end, eol, StringComparison.Ordinal);
            if (close < 0) break;
            int after = close + end.Length;
            string? over = lookup(r);
            // Do the lookup even for leaves so a changed override takes effect on the next build.
            // Most brackets are untouched leaves. Avoid slicing potentially large library bodies.
            if (over == null && !src.AsSpan(eol + 1, close - eol - 1).Contains(LibMark, StringComparison.Ordinal))
            {
                pos = after;
                continue;
            }
            string candidate;
            if (over != null)
            {
                if (!budget.TakeExpansion()) return src;
                candidate = Expand(StripUntrustedMarks(over.Replace("\r\n", "\n")), r + ".shd", depth + 1, ref budget);
                if (budget.Exceeded) return src;
            }
            else
            {
                candidate = src[(eol + 1)..close];
            }
            string body = ContentCore(candidate, lookup, depth + 1, ref budget);
            if (budget.Exceeded) return src;
            pos = after;
            if (over == null && ReferenceEquals(body, candidate)) continue;
            int prefixLen = eol + 1 - copied;
            int addLen = prefixLen + body.Length + (body.EndsWith('\n') ? 0 : 1) + end.Length;
            if ((sb?.Length ?? 0) > MaxExpandedChars - addLen) { budget.Exceeded = true; return src; }
            sb ??= new StringBuilder(Math.Min(src.Length + 1024, MaxExpandedChars));
            sb.Append(src, copied, prefixLen).Append(body);
            if (!body.EndsWith('\n')) sb.Append('\n');
            sb.Append(end);
            copied = after;
        }
        if (sb == null) return src;
        int tail = src.Length - copied;
        if (sb.Length > MaxExpandedChars - tail) { budget.Exceeded = true; return src; }
        return sb.Append(src, copied, tail).ToString();
    }

    /// <summary>The resource an <c>#include</c> line names, or "" for any other line. The whole line has to
    /// be the directive: the SMAA notice carries <c>#include "SMAA.h"</c> inside a comment block, and a
    /// hosted stand-in carries the engine's <c>#include "inc_scriptable"</c>.</summary>
    private static string Included(string line)
    {
        string t = line.Trim();
        return t.StartsWith("#include \"", StringComparison.Ordinal) && t.EndsWith(".glsl\"", StringComparison.Ordinal)
             ? t[10..^1] : "";
    }

    /// <summary>Every embedded library -- a file no stage resref names -- as (resref, its own text, includes
    /// unexpanded): the dump's starting point for a library override.</summary>
    internal static IEnumerable<(string Ref, string Text)> Libraries()
    {
        HashSet<string> stages = new();
        foreach ((string r, _) in ShaderStages.All) stages.Add(r);
        foreach (string res in typeof(ShaderSource).Assembly.GetManifestResourceNames())
            if (res.EndsWith(".glsl", StringComparison.Ordinal) && !stages.Contains(res[..^5]) && Read(res) is string t)
                yield return (res[..^5], t);
    }

    private static string? Read(string name)
    {
        using Stream? s = typeof(ShaderSource).Assembly.GetManifestResourceStream(name);
        if (s == null) return null;
        using StreamReader r = new(s);
        // A CRLF checkout would otherwise put \r inside every line the stages match on themselves.
        return r.ReadToEnd().Replace("\r\n", "\n");
    }

    /// <summary>Every GLSL text the image ships, named: each embedded stage and library with its includes
    /// spliced, plus the stages composed in C#. This is the text a binding-contract check reads, so a block
    /// or a slot declared anywhere is seen by it.</summary>
    internal static List<(string Name, string Src)> EveryStage()
    {
        var texts = new List<(string, string)>();
        foreach (string res in typeof(ShaderSource).Assembly.GetManifestResourceNames())
            if (res.EndsWith(".glsl", StringComparison.Ordinal)) texts.Add((res, Get(res)));
        texts.Add(("CasterGather.GatherCs", CasterGather.GatherCs));
        texts.Add(("CasterGather.LayerCs", CasterGather.LayerCs));
        texts.Add(("bindless header", AlloyRenderer.BindlessFs("flat out int vDraw;\n", "uniform sampler2D uTex;\n")));
        texts.Add(("GpuGolden.CaseBlocks", GpuGolden.CaseBlocks(1, 1)));
        return texts;
    }

    /// <summary>Every embedded .glsl loads and every include in it resolves. A mistyped include is
    /// otherwise invisible until the one program that carries it builds -- on a machine that reaches that
    /// feature.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        int n = 0;
        List<string> bad = new();
        foreach (string res in typeof(ShaderSource).Assembly.GetManifestResourceNames())
        {
            if (!res.EndsWith(".glsl", StringComparison.Ordinal)) continue;
            n++;
            // a hak/NWSync entry is a 16-char resref, and ShaderResource only ever asks for cx_* names
            if (res.Length - 5 > ShaderResource.ResRefBytes || !res.StartsWith("cx_", StringComparison.Ordinal))
            { bad.Add($"{res} is not a cx_* resref of <= {ShaderResource.ResRefBytes} chars"); continue; }
            string src = Get(res);
            if (src.Length == 0) { bad.Add(res); continue; }
            foreach (string line in src.Split('\n'))
                if (Included(line).Length > 0) { bad.Add($"{res} -> {Included(line)}"); break; }
        }
        // the library swap: nothing supplied is the same object back; a nested library is reached; an
        // override's own #include expands; the text either side of the bracket survives
        string lit = Get("cx_ownlit_fs.glsl");
        string over = "// SELFCHECK FOGMIX\n#include \"cx_ssaolib.glsl\"\n";
        string swapped = Content(lit, r => r == "cx_fogmix" ? over : null, 0);
        if (!ReferenceEquals(Content(lit, _ => null, 0), lit)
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
        string bombRes = Content(lit, r => r == "cx_fogmix" ? bomb : null, 0);
        if (!ReferenceEquals(bombRes, lit))
            bad.Add("exponential library bomb did not fall back to embedded source");
        // synthetic //@cx-lib markers inside an override cannot hijack another library lookup
        bool hijacked = false;
        string forged = LibMark + "cx_forged\n" + EndMark + "cx_forged\n";
        _ = Content(lit, r => { if (r == "cx_forged") hijacked = true; return r == "cx_fogmix" ? forged : null; }, 0);
        if (hijacked)
            bad.Add("forged //@cx-lib marker inside an override triggered a lookup");
        bool ok = n > 0 && bad.Count == 0;
        log.Info(ok ? $"ShaderSource.SelfCheck: passed ({n} embedded .glsl, every include resolved)"
                    : $"ShaderSource.SelfCheck: FAILED -- {(n == 0 ? "no .glsl embedded at all" : "unresolved: " + string.Join(", ", bad))}");
        return ok;
    }
}
