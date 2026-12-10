using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;

namespace CX.Alloy;

internal static partial class ContentStage
{
    /// <summary>A fragment half's <c>main</c> (already <see cref="PreFn"/>), split where the engine's lighting runs: the
    /// statements before its top-level <c>ApplyStandardShader()</c> stay the surface body, the ones after become
    /// <see cref="PostFn"/>, run on the lit colour. A local the post body reads becomes a global, renamed so it can
    /// clash with nothing. A stage that never makes the call is all post: it lights itself, as it does in the engine.</summary>
    private static string SplitMain(string text, Result r)
    {
        Match head = Regex.Match(text, @"\bvoid\s+" + PreFn + @"\s*\(\s*\)");
        if (!head.Success) return text;
        string blank = Blank(text);
        int open = blank.IndexOf('{', head.Index + head.Length);
        int close = open < 0 ? -1 : Matching(blank, open);
        if (close < 0) { r.Refused = "its main() has no closing brace"; return text; }
        int b0 = open + 1;
        var stmts = Statements(blank, b0, close);
        int apply = -1, applyEnd = -1;
        foreach ((int s, int e) in stmts)
        {
            Match m = ApplyCall.Match(blank, s, e - s);
            if (m.Success && m.Index == s && blank[s..e].TrimEnd().Length == m.Length) { apply = s; applyEnd = e; break; }
        }
        bool calls = ApplyAny.IsMatch(blank[b0..close]);
        if (apply < 0 && calls)
        {
            Match nested = ApplyAny.Match(blank, b0, close - b0);
            if (EditsAfter(blank, nested.Index + nested.Length, close))
                r.Notes.Add("edits its colour after an ApplyStandardShader() it makes inside a block, which under Alloy lands "
                          + "on the surface colour before the lighting");
            return text;
        }
        if (apply >= 0 && !EditsAfter(blank, applyEnd, close)) return text;
        // the post body: everything after the call, or the whole of main for a stage that never makes it
        int postFrom = apply >= 0 ? applyEnd : b0;
        int preTo = apply >= 0 ? apply : b0;
        r.Post = true;
        r.AlphaPost = apply >= 0 && AlphaOnly(blank[postFrom..close]);
        bool unlitCuts = false;
        r.UnlitPost = apply >= 0 && !r.AlphaPost && !r.ReadsLights && !r.WritesDepth
                      && OverwritesColour(blank[postFrom..close], blank, out unlitCuts);
        r.SetsAlpha = r.AlphaPost || r.UnlitPost || WritesAlpha(blank[postFrom..close]);
        if (unlitCuts) r.Cuts = true;
        if (apply < 0) r.Notes.Add("never calls ApplyStandardShader(), so it lights itself: its colour is drawn as it leaves it");
        var hoist = new List<(string Type, string Name, string? Arr)>();
        var used = Idents(blank[postFrom..close]);
        var pre = new StringBuilder();
        int at = b0;
        foreach ((int s, int e) in stmts)
        {
            if (e > preTo) break;
            Match d = LocalDecl.Match(blank, s, e - s);
            if (!d.Success || d.Index != s || Keyword.IsMatch(d.Groups[2].Value) || blank[s..e].TrimEnd().Length != d.Length) continue;
            var items = Items(d.Groups[3].Value).ToList();
            if (!items.Any(i => used.Contains(i.Name))) continue;
            pre.Append(text, at, d.Index - at);
            var keep = new List<string>();
            foreach ((string name, string? arr, string? init) in items)
            {
                if (!used.Contains(name)) { keep.Add(name + arr + (init != null ? " = " + init : "")); continue; }
                hoist.Add((d.Groups[2].Value, name, arr));
                if (init != null) pre.Append(HoistName(name)).Append(" = ").Append(init).Append("; ");
            }
            if (keep.Count > 0) pre.Append(d.Groups[1].Value).Append(d.Groups[2].Value).Append(' ').Append(string.Join(", ", keep)).Append(';');
            at = d.Index + d.Length;
        }
        pre.Append(text, at, preTo - at);
        string post = text[postFrom..close];
        string preText = pre.ToString();
        foreach ((_, string name, _) in hoist)
        {
            var word = new Regex(@"(?<![.\w])" + Regex.Escape(name) + @"\b");
            preText = word.Replace(preText, HoistName(name));
            post = word.Replace(post, HoistName(name));
        }
        var sb = new StringBuilder(text.Length + 256);
        sb.Append(text, 0, head.Index);
        foreach ((string type, string name, string? arr) in hoist) sb.Append(type).Append(' ').Append(HoistName(name)).Append(arr).Append(";\n");
        sb.Append("void ").Append(PreFn).Append("()\n{").Append(preText).Append("\n}\n");
        sb.Append("void ").Append(PostFn).Append("()\n{").Append(post).Append("\n}");
        sb.Append(text, close + 1, text.Length - close - 1);
        return sb.ToString();
    }

    private static string HoistName(string local) => "cxHoist_" + local;

    /// <summary>Does the code from <paramref name="from"/> to <paramref name="to"/> do anything but hand the colour to
    /// <c>gl_FragColor</c> (which the rename has made <c>FragmentColor = FragmentColor;</c>) and close its blocks?</summary>
    private static bool EditsAfter(string blank, int from, int to)
    {
        string tail = HandOff.Replace(blank[from..to], "");
        tail = Regex.Replace(tail, @"(?m)^[ \t]*#[^\n]*", "");
        return tail.Trim(' ', '\t', '\r', '\n', ';', '{', '}').Length > 0;
    }

    /// <summary>Does a post body touch nothing but the alpha? It may write <c>FragmentColor = vec4(FragmentColor.rgb, x)</c>
    /// or <c>FragmentColor.a</c>, its own locals, discard, and hand the colour on unchanged (<c>gl_FragColor = FragmentColor</c>);
    /// a call it could not be sure of, or any other write, says no.</summary>
    private static bool AlphaOnly(string post)
    {
        string held = FragmentAlpha.Replace(KeepsRgb.Replace(HandOff.Replace(post, ""), "cxHeld = vec4("), "cxHeld");
        if (Regex.IsMatch(held, @"\bFragmentColor\b")) return false;
        var locals = new HashSet<string>(LocalNames.Matches(held).Select(m => m.Groups[1].Value)) { "cxHeld" };
        return AssignTarget.Matches(held).All(m => locals.Contains(m.Groups[1].Value))
            && CallName.Matches(held).All(m => PureCalls.Contains(m.Groups[1].Value));
    }

    /// <summary>The hand-off to <c>gl_FragColor</c>, which the rename has made the colour assigned to itself.</summary>
    private static readonly Regex HandOff = new(@"\bFragmentColor\s*=\s*FragmentColor\s*;", RegexOptions.Compiled);
    private static readonly Regex KeepsRgb = new(@"\bFragmentColor\s*=\s*vec4\s*\(\s*FragmentColor\s*\.\s*rgb\s*,", RegexOptions.Compiled);
    private static readonly Regex FragmentAlpha = new(@"\bFragmentColor\s*\.\s*a\b", RegexOptions.Compiled);
    private static readonly Regex LocalNames = new(@"\b(?:float|int|uint|bool|vec[234]|mat[234])\s+([A-Za-z_]\w*)", RegexOptions.Compiled);
    private static readonly Regex AssignTarget = new(@"([A-Za-z_]\w*)(?:\s*\.\s*\w+|\s*\[[^\]]*\])?\s*[-+*/]?=(?!=)", RegexOptions.Compiled);
    private static readonly Regex CallName = new(@"([A-Za-z_]\w*)\s*\(", RegexOptions.Compiled);

    /// <summary>What a post body that touches only the alpha may call: GLSL's own, which write nothing.</summary>
    private static readonly HashSet<string> PureCalls =
    [
        "if", "float", "int", "bool", "vec2", "vec3", "vec4", "mat3", "mat4", "texture", "texture2D", "clamp", "min", "max", "dot",
        "mix", "step", "smoothstep", "abs", "pow", "sqrt", "exp", "length", "normalize", "floor", "fract", "sin", "cos",
    ];

    private readonly record struct FnInfo(List<string> Params, string Body);

    /// <summary>Does a post body unconditionally overwrite all four channels of <c>FragmentColor</c> without reading
    /// the lit colour (directly via <c>FragmentColor = expr;</c>, or through an <c>out</c>/<c>inout vec4</c> helper
    /// such as <c>mainImage(FragmentColor);</c>)? Such a stage needs no lit input from the deferred pass and can run
    /// directly in the deferred twin, bypassing the deferred light walk. Sets <paramref name="cutsAlpha"/> when the
    /// written alpha may drop below 1.0.</summary>
    private static bool OverwritesColour(string post, string wholeBlank, out bool cutsAlpha)
    {
        var fns = TopLevelFunctions(wholeBlank);
        return OverwritesTarget(post, Shadowed, fns, FragmentReaders(fns), isGlobalFragmentColor: true, out cutsAlpha);
    }

    private static Dictionary<string, List<FnInfo>> TopLevelFunctions(string blank)
    {
        var map = new Dictionary<string, List<FnInfo>>(StringComparer.Ordinal);
        int depth = 0;
        var depths = new int[blank.Length];
        for (int i = 0; i < blank.Length; i++)
        {
            depths[i] = depth;
            if (blank[i] == '{') depth++;
            else if (blank[i] == '}' && depth > 0) depth--;
        }
        foreach (Match m in FnDefHeader.Matches(blank))
        {
            if (depths[m.Index] != 0) continue;
            string name = m.Groups[1].Value;
            if (name == PreFn || Keyword.IsMatch(name)) continue;
            int open = m.Index + m.Length - 1;
            int close = Matching(blank, open);
            if (close < 0) continue;
            var ps = SplitTopCommas(m.Groups[2].Value);
            if (ps.Count == 1 && (ps[0].Length == 0 || ps[0] == "void")) ps.Clear();
            if (!map.TryGetValue(name, out var list)) map[name] = list = new List<FnInfo>();
            list.Add(new FnInfo(ps, blank[(open + 1)..close]));
        }
        return map;
    }

    private static bool OverwritesTarget(string body, string target, Dictionary<string, List<FnInfo>> fns,
                                         HashSet<string> readers, bool isGlobalFragmentColor, out bool cutsAlpha)
    {
        cutsAlpha = false;
        if (CondDirective.IsMatch(body)) return false;
        string code = isGlobalFragmentColor ? HandOff.Replace(body, "") : body;
        var stmts = Statements(code, 0, code.Length);
        Regex targetUse = isGlobalFragmentColor ? FragmentColorUse : new Regex(@"(?<!\.)\b" + Regex.Escape(target) + @"\b");
        var targetAssign = new Regex(@"^" + Regex.Escape(target) + @"\s*=(?!=)\s*(.+);\s*$", RegexOptions.Singleline);
        bool written = false;
        foreach ((int s, int e) in stmts)
        {
            string st = code[s..e].Trim();
            if (st.Length == 0 || st == ";") continue;
            if (!written)
            {
                Match am = targetAssign.Match(st);
                if (am.Success)
                {
                    string rhs = am.Groups[1].Value.Trim();
                    if (targetUse.IsMatch(rhs) || (!isGlobalFragmentColor && FragmentColorUse.IsMatch(rhs))
                        || CallsFragmentReader(rhs, readers))
                        return false;
                    cutsAlpha = !IsOpaqueVec4Rhs(rhs);
                    written = true;
                    continue;
                }
                if (isGlobalFragmentColor && TopCall(st, out string fnName, out List<string> args))
                {
                    int fcIdx = -1;
                    bool argBad = false;
                    for (int i = 0; i < args.Count; i++)
                    {
                        string a = args[i].Trim();
                        if (a == Shadowed)
                        {
                            if (fcIdx >= 0) { argBad = true; break; }
                            fcIdx = i;
                        }
                        else if (FragmentColorUse.IsMatch(a) || CallsFragmentReader(a, readers)) { argBad = true; break; }
                    }
                    if (fcIdx >= 0)
                    {
                        if (argBad || !fns.TryGetValue(fnName, out var ovs)) return false;
                        int matched = 0;
                        bool anyCuts = false;
                        foreach (FnInfo ov in ovs)
                        {
                            if (ov.Params.Count != args.Count) continue;
                            matched++;
                            Match pm = OutVec4Param.Match(ov.Params[fcIdx]);
                            if (!pm.Success || FragmentColorUse.IsMatch(ov.Body) || CallsFragmentReader(ov.Body, readers))
                                return false;
                            if (!OverwritesTarget(ov.Body, pm.Groups[1].Value, fns, readers, isGlobalFragmentColor: false, out bool ovCuts))
                                return false;
                            anyCuts |= ovCuts;
                        }
                        if (matched == 0) return false;
                        cutsAlpha = anyCuts;
                        written = true;
                        continue;
                    }
                }
                if (ReturnWord.IsMatch(st) || targetUse.IsMatch(st)
                    || (!isGlobalFragmentColor && FragmentColorUse.IsMatch(st))
                    || CallsFragmentReader(st, readers))
                    return false;
            }
            else if (AltersTargetAlpha(st, target))
            {
                cutsAlpha = true;
            }
        }
        return written;
    }

    private static bool CallsFragmentReader(string span, HashSet<string> readers)
    {
        foreach (Match m in CallName.Matches(span))
            if (readers.Contains(m.Groups[1].Value)) return true;
        return false;
    }

    /// <summary>Every function that reads the global <c>FragmentColor</c>, itself or through a call: the engine's two
    /// entry points, each function naming the colour, and every caller of one. Each body is scanned once and the
    /// callers are walked off a work list, so a stage's call depth and statement count cost nothing extra.</summary>
    private static HashSet<string> FragmentReaders(Dictionary<string, List<FnInfo>> fns)
    {
        var readers = new HashSet<string>(StringComparer.Ordinal) { "ApplyStandardShader", "SetupStandardShaderInputs" };
        var work = new Stack<string>(readers);
        var callers = new Dictionary<string, List<string>>(StringComparer.Ordinal);
        foreach ((string name, List<FnInfo> ovs) in fns)
            foreach (FnInfo ov in ovs)
            {
                if (FragmentColorUse.IsMatch(ov.Body) && readers.Add(name)) work.Push(name);
                foreach (Match m in CallName.Matches(ov.Body))
                {
                    string callee = m.Groups[1].Value;
                    if (Keyword.IsMatch(callee)) continue;
                    if (!callers.TryGetValue(callee, out var list)) callers[callee] = list = [];
                    list.Add(name);
                }
            }
        while (work.Count > 0)
            if (callers.TryGetValue(work.Pop(), out var up))
                foreach (string caller in up)
                    if (readers.Add(caller)) work.Push(caller);
        return readers;
    }

    private static bool TopCall(string st, out string fnName, out List<string> args)
    {
        fnName = "";
        args = [];
        Match m = TopCallOpen.Match(st);
        if (!m.Success) return false;
        fnName = m.Groups[1].Value;
        if (Keyword.IsMatch(fnName)) return false;
        int open = m.Index + m.Length - 1;
        int depth = 1, i = open + 1;
        for (; i < st.Length && depth > 0; i++)
            depth += st[i] == '(' ? 1 : st[i] == ')' ? -1 : 0;
        if (depth != 0) return false;
        if (st[i..].Trim() != ";") return false;
        string inside = st[(open + 1)..(i - 1)].Trim();
        args = inside.Length == 0 ? [] : SplitTopCommas(inside);
        return true;
    }

    private static List<string> SplitTopCommas(string text)
    {
        var list = new List<string>();
        int depth = 0, start = 0;
        for (int i = 0; i < text.Length; i++)
        {
            char c = text[i];
            if (c is '(' or '[') depth++;
            else if (c is ')' or ']') depth--;
            else if (c == ',' && depth == 0) { list.Add(text[start..i].Trim()); start = i + 1; }
        }
        list.Add(text[start..].Trim());
        return list;
    }

    private static bool IsOpaqueVec4Rhs(string rhs)
    {
        Match m = Vec4Open.Match(rhs);
        if (!m.Success) return false;
        int open = m.Index + m.Length - 1;
        int depth = 1, i = open + 1;
        for (; i < rhs.Length && depth > 0; i++)
            depth += rhs[i] == '(' ? 1 : rhs[i] == ')' ? -1 : 0;
        if (depth != 0 || i != rhs.Length) return false;
        return OpenerRhs.IsMatch(rhs, open + 1) || KeepsAlpha(rhs, open + 1);
    }

    private static bool AltersTargetAlpha(string st, string target)
    {
        string esc = Regex.Escape(target);
        if (Regex.IsMatch(st, $@"(?<!\.)\b{esc}\s*\.\s*(?=[rgbxyz]*[aw])[rgbaxyzw]+\s*[-+*/]?=(?!=)")) return true;
        if (st[^1] != ';') return false;
        Match am = Regex.Match(st, $@"(?<!\.)\b{esc}\s*=(?!=)\s*(.+);\s*$", RegexOptions.Singleline);
        return am.Success && !IsOpaqueVec4Rhs(am.Groups[1].Value.Trim());
    }

    private static readonly Regex FnDefHeader = new(@"(?m)^[ \t]*(?:(?:lowp|mediump|highp)\s+)?[A-Za-z_]\w*\s+([A-Za-z_]\w*)\s*\(([^)]*)\)\s*\{", RegexOptions.Compiled);
    private static readonly Regex CondDirective = new(@"(?m)^[ \t]*#[ \t]*(?:if|ifdef|ifndef|elif|else|endif)\b", RegexOptions.Compiled);
    private static readonly Regex TopCallOpen = new(@"^([A-Za-z_]\w*)\s*\(", RegexOptions.Compiled);
    private static readonly Regex OutVec4Param = new(@"^\s*(?:in)?out\s+(?:(?:lowp|mediump|highp)\s+)?vec4\s+([A-Za-z_]\w*)\s*$", RegexOptions.Compiled);
    private static readonly Regex Vec4Open = new(@"^vec4\s*\(", RegexOptions.Compiled);
    private static readonly Regex ReturnWord = new(@"\breturn\b", RegexOptions.Compiled);

    /// <summary><paramref name="text"/> with every comment blanked to spaces, newlines kept: same length, same offsets.</summary>
    private static string Blank(string text)
    {
        var c = text.ToCharArray();
        for (int i = 0; i < c.Length - 1; i++)
        {
            if (c[i] == '/' && c[i + 1] == '/')
                for (; i < c.Length && c[i] != '\n'; i++) c[i] = ' ';
            else if (c[i] == '/' && c[i + 1] == '*')
            {
                int e = text.IndexOf("*/", i + 2, StringComparison.Ordinal);
                e = e < 0 ? c.Length : e + 2;
                for (; i < e; i++) if (c[i] != '\n') c[i] = ' ';
                i--;
            }
        }
        return new string(c);
    }

    /// <summary>The name a stage's own local or parameter <c>FragmentColor</c> takes, so it no longer hides the global.</summary>
    internal const string ShadowName = "cxOwnFragmentColor";

    /// <summary>The name <see cref="Unshadow"/> renames where the stage declares it itself.</summary>
    private const string Shadowed = "FragmentColor";

    /// <summary>The GLSL types a <c>FragmentColor</c> of the stage's own is declared with.</summary>
    private const string ShadowTypes = @"(?:[biu]?vec[234]|float|int|uint|bool|mat[234])";

    /// <summary>A declaration of <c>FragmentColor</c> as a local or a parameter: after its type, or after a comma in a
    /// declaration (<see cref="DeclStatement"/> says which commas are), then what may follow the name.</summary>
    private static readonly Regex ShadowDecl = new(@"(?:\b" + ShadowTypes + @"\s+|,\s*)" + Shadowed + @"\b(?=\s*[=;,)\[])",
                                                   RegexOptions.Compiled);

    /// <summary><paramref name="text"/>'s fragment output written to <paramref name="target"/> (or the global working colour
    /// <c>FragmentColor</c>): its own local or parameter of that name renamed first (<see cref="Unshadow"/>), so the output
    /// cannot land on it.</summary>
    internal static string ToWorkingColour(string text, string? target = null)
        => VanillaShader.FragOut.Replace(Unshadow(text), target ?? Shadowed);

    /// <summary>A statement that opens with a type, its qualifiers before it: a declaration.</summary>
    private static readonly Regex DeclStatement = new(@"^\s*(?:(?:const|highp|mediump|lowp)\s+)*" + ShadowTypes + @"\s+\w",
                                                      RegexOptions.Compiled);

    /// <summary>A use of the name, not a member of the same name (<c>l.FragmentColor</c>).</summary>
    private static readonly Regex FragmentColorUse = new(@"(?<!\.)\b" + Shadowed + @"\b", RegexOptions.Compiled);

    /// <summary><paramref name="text"/> with every local or parameter it names <c>FragmentColor</c> renamed <see cref="ShadowName"/>
    /// through its scope, so the rename of <c>gl_FragColor</c> onto the global cannot land on the stage's own variable. Text whose
    /// braces do not balance is returned unchanged.</summary>
    internal static string Unshadow(string text)
    {
        string blank = Blank(text);
        if (blank.Count(c => c == '{') != blank.Count(c => c == '}')) return text;
        var scopes = new List<(int From, int To)>();
        foreach (Match m in ShadowDecl.Matches(blank))
        {
            if (blank[m.Index] == ',' && !InDeclaration(blank, m.Index)) continue;
            if (ShadowScope(blank, m.Index) is not (int end, bool param)) continue;
            int name = m.Index + m.Length - Shadowed.Length;
            scopes.Add((name, name));
            scopes.Add((param ? name : DeclaratorEnd(blank, name), end));
        }
        if (scopes.Count == 0) return text;
        var sb = new StringBuilder(text.Length + 32 * scopes.Count);
        int cursor = 0;
        foreach (Match u in FragmentColorUse.Matches(blank))
        {
            if (!scopes.Exists(s => u.Index >= s.From && u.Index <= s.To)) continue;
            sb.Append(text, cursor, u.Index - cursor).Append(ShadowName);
            cursor = u.Index + u.Length;
        }
        return sb.Append(text, cursor, text.Length - cursor).ToString();
    }

    /// <summary>Where a local declared at <paramref name="name"/> comes into scope: the comma or semicolon ending its
    /// declarator, so its own initialiser still reads the global.</summary>
    private static int DeclaratorEnd(string blank, int name)
    {
        int depth = 0;
        for (int i = name; i < blank.Length; i++)
        {
            char c = blank[i];
            if (c is '(' or '[') depth++;
            else if (c is ')' or ']') depth--;
            else if (depth == 0 && c is ',' or ';') return i;
        }
        return blank.Length;
    }

    /// <summary>Where the variable declared at <paramref name="at"/> goes out of scope: the brace closing the block it is
    /// declared in, or for a parameter (<c>Param</c>) the one closing its function's body. Null for a global or a prototype's parameter.</summary>
    private static (int End, bool Param)? ShadowScope(string blank, int at)
    {
        var open = new Stack<int>();
        int paren = 0;
        for (int i = 0; i < at; i++)
        {
            char c = blank[i];
            if (c == '{') open.Push(i);
            else if (c == '}' && open.Count > 0) open.Pop();
            else if (open.Count == 0 && c == '(') paren++;
            else if (open.Count == 0 && c == ')') paren--;
        }
        if (open.Count > 0) return StructBody(blank, open.Peek()) ? null : (Matching(blank, open.Peek()), false);
        if (paren <= 0) return null;
        int close = at;
        for (int depth = paren; close < blank.Length && depth > 0; close++)
            depth += blank[close] == '(' ? 1 : blank[close] == ')' ? -1 : 0;
        int body = close;
        while (body < blank.Length && char.IsWhiteSpace(blank[body])) body++;
        return body < blank.Length && blank[body] == '{' ? (Matching(blank, body), true) : null;
    }

    /// <summary>Is the comma at <paramref name="comma"/> between two names of one declaration, not two arguments of a call?</summary>
    private static bool InDeclaration(string blank, int comma)
    {
        int start = blank.LastIndexOfAny([';', '{', '}'], comma) + 1;
        string head = blank[start..comma];
        return DeclStatement.IsMatch(head) && head.Count(c => c == '(') == head.Count(c => c == ')');
    }

    /// <summary>Does the brace at <paramref name="open"/> open a struct's members rather than a block?</summary>
    private static bool StructBody(string blank, int open)
        => Regex.IsMatch(blank[..open], @"\bstruct\s+\w+\s*$");

    /// <summary>The brace closing the one at <paramref name="open"/>, or -1.</summary>
    private static int Matching(string blank, int open)
    {
        int depth = 0;
        for (int i = open; i < blank.Length; i++)
        {
            if (blank[i] == '{') depth++;
            else if (blank[i] == '}' && --depth == 0) return i;
        }
        return -1;
    }

    /// <summary>The top-level statements between <paramref name="from"/> and <paramref name="to"/>: each ends at a
    /// <c>;</c> or at the brace that closes a block back to the top level. A statement's leading preprocessor lines are
    /// left out of its span, so a declaration under an <c>#if</c> still reads as one.</summary>
    private static List<(int Start, int End)> Statements(string blank, int from, int to)
    {
        var list = new List<(int, int)>();
        int depth = 0, paren = 0, start = from;
        for (int i = from; i < to; i++)
        {
            char c = blank[i];
            if (c == '(') paren++;
            else if (c == ')') paren--;
            else if (c == '{') depth++;
            else if (c == '}' && --depth == 0 && paren == 0) { list.Add((Skip(blank, start, i + 1), i + 1)); start = i + 1; }
            else if (c == ';' && depth == 0 && paren == 0) { list.Add((Skip(blank, start, i + 1), i + 1)); start = i + 1; }
        }
        return list;
    }

    /// <summary>Past the whitespace and the preprocessor lines a statement span opens with.</summary>
    private static int Skip(string blank, int s, int e)
    {
        while (s < e)
        {
            while (s < e && char.IsWhiteSpace(blank[s])) s++;
            if (s >= e || blank[s] != '#') return s;
            while (s < e && blank[s] != '\n') s++;
        }
        return s;
    }

    /// <summary>The identifiers a span names, member accesses (<c>.x</c>) left out.</summary>
    private static HashSet<string> Idents(string span)
        => Regex.Matches(span, @"(?<![.\w])[A-Za-z_]\w*").Select(m => m.Value).ToHashSet(StringComparer.Ordinal);

    private static readonly Regex ApplyCall = new(@"\bApplyStandardShader\s*\(\s*\)\s*;", RegexOptions.Compiled);
    private static readonly Regex ApplyAny = new(@"\bApplyStandardShader\s*\(\s*\)", RegexOptions.Compiled);
    /// <summary>A local declaration statement: its <c>const</c>/precision prefix, its type, its declarators. Anchored at
    /// the statement's start (<c>\G</c>), which is the only match the caller takes, and atomic past the name, so a
    /// statement that is not one is refused in one pass rather than retried from every character in it.</summary>
    private static readonly Regex LocalDecl = new(@"\G((?:(?:const|lowp|mediump|highp)\s+)*)([A-Za-z_]\w*)\s+([A-Za-z_]\w*(?>\s*)(?:\[[^\]]*\](?>\s*))?(?:[=,](?>[^;]*))?);", RegexOptions.Compiled | RegexOptions.Singleline);
    /// <summary>Words that open a statement and are not a type.</summary>
    private static readonly Regex Keyword = new(@"^(?:return|else|if|for|while|do|switch|case|discard|break|continue)$", RegexOptions.Compiled);
}
