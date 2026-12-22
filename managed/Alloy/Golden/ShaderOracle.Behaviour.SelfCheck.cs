using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the shader path does rather than what it makes: which copy of a stage wins and in what order they are
/// asked for, what it refuses and in which words, and when it compiles. Rows of <see cref="ShaderOracle"/>'s table.</summary>
internal static partial class ShaderOracleBehaviour
{
    internal static IEnumerable<(string Name, string Value)> Rows(ExtenderLog log)
        => ContentStages().Concat(Declarations()).Concat(Lookups(log)).Concat(Overrides(log)).Concat(Compiler()).Concat(Cache()).Concat(Modules(log))
                         .Concat(Ladders()).Concat(AuthoredModules()).Concat(Looks());

    // ---- content stages ----

    private static string Tell(ContentStage.Result r)
    {
        if (r.Refused != null) return "refused: " + r.Refused;
        string flags = string.Concat((r.Cuts ? "cuts " : ""), r.ReadsPlt ? "plt " : "", r.ReadsLights ? "lights " : "", r.Post ? "post " : "",
                                     r.AlphaPost ? "alphapost " : "", r.UnlitPost ? "unlitpost " : "", r.SetsAlpha ? "setsalpha " : "")
                     + string.Concat(r.WritesDepth ? "depth " : "", r.SelfIllum ? "selfillum " : "", r.NoKeyhole ? "nokeyhole " : "", r.ForwardOnly ? "forwardonly " : "");
        return $"{ShaderOracle.Short(r.Host)} {flags}| {string.Join(' ', r.Params.Select(p => $"{p.Name}:{p.Kind}:{p.Lane}"))} | "
             + $"{string.Join(' ', r.Outputs.Order(StringComparer.Ordinal))} | {string.Join("; ", r.Notes)}{r.RouteNote}";
    }

    /// <summary>Every fixture stage as both halves and as a sky stage: a half read as the other is what a pair named the
    /// wrong way round does. Then the pairs, whose fragment half reads its vertex half's lanes and varyings.</summary>
    private static IEnumerable<(string, string)> ContentStages()
    {
        foreach (string stage in ContentStage.Fixture.Keys.Order(StringComparer.Ordinal))
        {
            yield return ($"stage {stage} fragment", Tell(ShaderOracleContent.Translate(stage, true, "")));
            yield return ($"stage {stage} vertex", Tell(ShaderOracleContent.Translate(stage, false, AlloyRenderer.OwnedLitVs)));
            yield return ($"stage {stage} sky", Tell(ShaderOracleContent.Translate(stage, true, "", sky: true)));
        }
        foreach ((string v, string f) in new[] { ("cx_fixvs", "cx_fixture"), ("cx_fixengv", "cx_fixeng"), ("cx_fixdualv", "cx_fixdualf"), ("cx_fixfbv", "cx_fixfbf") })
        {
            ContentStage.Result vr = ShaderOracleContent.Translate(v, false, AlloyRenderer.OwnedLitVs, partner: f);
            yield return ($"stage pair {v}/{f} vertex", Tell(vr));
            yield return ($"stage pair {v}/{f} fragment", Tell(ShaderOracleContent.Translate(f, true, "", vr, v)));
        }
        foreach (string stage in ContentStageApprovedExamples.Stages.Keys.Order(StringComparer.Ordinal))
            yield return ($"stage example {stage}", Tell(ShaderOracleContent.Translate(stage, true, "", chain: n => ContentStageApprovedExamples.Stages.GetValueOrDefault(n))));
        const string Head = "#define SHADER_TYPE 2\n#include \"inc_standard\"\n", Main = "void main()\n{\n    ApplyStandardShader();\n",
                     Vert = "#define SHADER_TYPE 1\n#include \"inc_standard\"\n";
        const string Snap = "uniform float wmSpec;\n#define SHADER_TYPE 2\n#define LIGHTING 1\n#ifndef MATERIAL_SPECULAR_COLOR_VALUE\n"
            + "#define MATERIAL_SPECULAR_COLOR_VALUE vec3(clamp(wmSpec, 0.0, 1.0))\n#endif\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
            + "    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    if (FragmentColor.a <= 0.001) discard;\n    FragmentColor.a = 1.0;\n"
            + "#ifdef SNAP\n    gl_FragDepth = 0.5;\n#endif\n    gl_FragColor = FragmentColor;\n}\n";
        foreach ((string name, bool fragment, string? text) in new (string, bool, string?)[]
        {
            ("missing file", true, null),
            ("empty file", true, ""),
            ("no main", true, Head),
            ("missing include", true, Head + "#include \"cx_nowhere\"\n" + Main + "}\n"),
            ("include of itself", true, Head + "#include \"cx_oracle\"\n" + Main + "}\n"),
            ("carriage returns", true, (Head + Main + "}\n").Replace("\n", "\r\n")),
            ("ends inside a constructor", true, Head + Main + "    gl_FragColor = vec4(0.0, 0.0,"),
            ("over the size limit", true, Head + "// " + new string('x', 1 << 19) + "\n" + Main + "}\n"),
            ("dead depth write", true, Snap),
            ("live depth write", true, "#define SNAP 1\n" + Snap),
            ("vertex colours", false, Vert + "attribute vec4 vCustomColor;\nattribute vec4 vColor;\nvarying float fWind;\n" + Main + "    fWind = vCustomColor.r + vColor.r;\n}\n"),
            ("vertex uv sets", false, Vert + "attribute vec2 vTcIn1;\nattribute vec2 vTcIn2;\nattribute vec2 vTcIn3;\nvarying vec3 vMask;\n" + Main
                + "    vMask = vec3(vTcIn1.x, vTcIn2.x, vTcIn3.x);\n}\n"),
            ("vertex writes gl_Layer", false, Vert + Main + "    gl_Layer = 3;\n}\n"),
            ("vertex names gl_Layer in a comment", false, Vert + Main + "    // gl_Layer\n}\n"),
        })
            yield return ($"stage text {name}", Tell(ShaderOracleContent.Translate("cx_oracle", fragment, fragment ? "" : AlloyRenderer.OwnedLitVs,
                                                                                    chain: n => n == "cx_oracle" ? text : null)));
    }

    /// <summary>The native stages' declaration grammar.</summary>
    private static IEnumerable<(string, string)> Declarations()
    {
        const string A = "#pragma cx_image cxA tex2d 64 32 rgba8";
        foreach (string p in new[]
        {
            "", "#pragma optimize(on)", "#pragma cx_image cxA tex3d 32 32 32 rgba8 mips", "#pragma cx_image cxA view 2 rgba16f history", A + " clamp",
            A + "\n#pragma cx_pass once p cxA\n#pragma cx_pass frame q cxA\n#pragma cx_fog cxA 3 0\n#pragma cx_overlay cxA", "#pragma cx_image cxG tex2d 32 33 r32f\n#pragma cx_shade cxG",
            "#pragma cx_image cxA 3d:32x32x32 rgba8", "#pragma cx_image cxA tex2d 64x32 rgba16f", "#pragma cx_image cxA tex2d 8192 8192 rgba8", "#pragma cx_image cxA tex3d 512 512 512 rgba8",
            "#pragma cx_image cxA view 9 rgba8", "#pragma cx_image cxA view 0 rgba8", "#pragma cx_image cxA tex2d 64 32 rgba12f", A + " wrap", "#pragma cx_image cxA tex2d 64 32",
            "#pragma cx_image gl_A tex2d 64 32 rgba8", "#pragma cx_image cxA cube 64 32 rgba8", A + "\n" + A, "#pragma cx_volume cxA tex2d 64 32 rgba8",
            A + "\n#pragma cx_pass sometime p cxA", A + "\n#pragma cx_pass once p cxB", A + "\n#pragma cx_pass once p", A + "\n#pragma cx_fog cxB 0 0", A + "\n#pragma cx_fog cxA 64 0",
            A + "\n#pragma cx_fog cxA 0 32", A + "\n#pragma cx_fog cxA 0", A + "\n#pragma cx_fog cxA 0 0\n#pragma cx_fog cxA 1 0", "#pragma cx_image cxA view 2 rgba16f\n#pragma cx_fog cxA 0 0",
            "#pragma cx_image cxA tex3d 8 8 8 rgba16f\n#pragma cx_fog cxA 0 0", A + "\n#pragma cx_overlay cxB", "#pragma cx_image cxA tex3d 8 8 8 rgba16f\n#pragma cx_overlay cxA",
            A + "\n#pragma cx_overlay", A + "\n#pragma cx_overlay cxA 0 0", A + "\n#pragma cx_overlay cxA\n#pragma cx_overlay cxA", "#pragma cx_image cxA tex2d 32 33 r32f\n#pragma cx_shade cxB",
            "#pragma cx_image cxA tex2d 32 32 r32f\n#pragma cx_shade cxA", "#pragma cx_image cxA tex2d 32 33 r16f\n#pragma cx_shade cxA", "#pragma cx_image cxA tex2d 32 33 r32f\n#pragma cx_shade cxA 0",
            "#pragma cx_image cxA tex2d 32 33 r32f\n#pragma cx_shade cxA\n#pragma cx_shade cxA",
        })
            yield return ($"declares {ShaderOracle.Escape(p)}", StageResources.OracleDeclares(p));
    }

    // ---- the resource chain ----

    /// <summary><paramref name="build"/> with the resource chain stood in by <paramref name="chain"/>, and the resrefs it was
    /// asked for in order, a repeat counted once.</summary>
    private static T Under<T>(Func<string, byte[]?> chain, Func<T> build, out List<string> asked)
    {
        var order = new List<string>();
        var saved = ShaderResource.FreshLooseOverride;
        try
        {
            ShaderResource.FreshLooseOverride = (r, type) =>
            {
                string name = type == ShaderResource.ResTypeShd ? r : $"{r}.{type}";
                if (!order.Contains(name)) order.Add(name);
                return type == ShaderResource.ResTypeShd ? chain(r) : null;
            };
            return build();
        }
        finally { ShaderResource.FreshLooseOverride = saved; asked = order; }
    }

    /// <summary>What each program asks the resource chain for, in order: the stage, then each library where it stands.</summary>
    private static IEnumerable<(string, string)> Lookups(ExtenderLog log)
    {
        var told = new Dictionary<string, string>(StringComparer.Ordinal);
        (string, string) Row<T>(string name, Func<T> build)
        {
            Under(_ => null, build, out var asked);
            string list = asked.Count == 0 ? "nothing" : string.Join(' ', asked);
            return ("asks " + name, told.TryAdd(list, name) || asked.Count < 3 ? list : "as " + told[list]);
        }
        foreach (VkPrograms.Id id in Enum.GetValues<VkPrograms.Id>())
        {
            yield return Row($"world {id}", () => VkPrograms.Text(id, log));
            yield return Row($"world {id} (embedded only)", () => VkPrograms.Text(id, log, embeddedOnly: true));
        }
        foreach (string resref in (string[])[DeferredLights.ShdCs, DeferredShadows.ShdCs, FluidWater.ShdFftInitCs, FogVolume.ShdLightCs])
            yield return Row($"compute {resref}", () => AlloyRenderer.ShaderOracleDispatch(resref, log));
        yield return Row("halos", () => VkPrograms.Gl(VkPrograms.Effect.Halos, log));
        yield return Row("rain", () => VkPrograms.Gl(VkPrograms.Effect.Rain, log));
        yield return Row("rain mesh", () => VkPrograms.Gl(VkPrograms.Effect.RainMesh, log));
        yield return Row("gui cx_gui_f.glsl", () => GuiPassVk.Text("cx_gui_f.glsl", log));
    }

    private const string Marker = "// SHADER ORACLE OVERRIDE\n";

    private static byte[] Utf8(string s) => Encoding.UTF8.GetBytes(s);

    /// <summary>A stage and a library override of every kind the chain can hand over: which text is built, by the marker it
    /// carries and by the hash of what comes out.</summary>
    private static IEnumerable<(string, string)> Overrides(ExtenderLog log)
    {
        string vsRef = AlloyRenderer.ShdFullbrightVs, fsRef = AlloyRenderer.ShdFullbrightFs;
        string vs = ShaderStages.Source(vsRef), fs = ShaderStages.Source(fsRef), marked = ShaderStages.AfterVersion(fs, Marker);
        VkProgramText stock = VkPrograms.Text(VkPrograms.Id.SkyDome, log);
        string Built(VkProgramText t)
            => t.Error != null ? "refused: " + t.Error
             : (t.Vs == stock.Vs && t.Fs == stock.Fs ? "embedded" : $"{(t.Vs == stock.Vs ? "embedded" : ShaderOracle.Short(t.Vs))} {(t.Fs == stock.Fs ? "embedded" : ShaderOracle.Short(t.Fs))}")
             + (t.Fs.Contains(Marker.TrimEnd(), StringComparison.Ordinal) ? " marked" : "");
        string lib = Library(fs, out string libText);
        byte[] module = VulkanToolchain.Compile(VkBackend.Translate(stock.Fs), "shader oracle", ShaderStage.Fragment, out _) ?? [];
        foreach ((string name, string resref, byte[] bytes) in new (string, string, byte[])[]
        {
            ("stage", fsRef, Utf8(marked)),
            ("vertex stage", vsRef, Utf8(ShaderStages.AfterVersion(vs, Marker))),
            ("stage behind a BOM", fsRef, [0xEF, 0xBB, 0xBF, .. Utf8(marked)]),
            ("stage in CRLF", fsRef, Utf8(marked.Replace("\n", "\r\n"))),
            ("empty stage", fsRef, []),
            ("stage that is a SPIR-V module", fsRef, module),
            ("stage over the size limit", fsRef, Utf8(marked + "// " + new string('x', ShaderSource.MaxExpandedChars))),
            ("stage without its libraries", fsRef, Utf8(VkGlsl.Version + Marker + "void main() { }\n")),
            ("stage that includes a library", fsRef, Utf8(VkGlsl.Version + Marker + $"#include \"{lib}.glsl\"\nvoid main() {{ }}\n")),
            ("stage that includes nothing known", fsRef, Utf8(VkGlsl.Version + Marker + "#include \"cx_nowhere.glsl\"\nvoid main() { }\n")),
            ("stage that reads a block's term loose", fsRef, Utf8(VkGlsl.Version + Marker + "uniform vec3 uAreaAmbient;\nout vec4 frag;\nvoid main() { frag = vec4(uAreaAmbient, 1.0); }\n")),
            ("stage that reads a term the pass guard does not name", fsRef, Utf8(VkGlsl.Version + Marker + "uniform vec3 uAreaDiffuse;\nout vec4 frag;\nvoid main() { frag = vec4(uAreaDiffuse, 1.0); }\n")),
            ("stage with a loose uniform of its own", fsRef, Utf8(ShaderStages.AfterVersion(fs, Marker + "uniform vec4 uOracleOwn;\n"))),
            ("library", lib, Utf8(Marker + libText)),
            ("library in CRLF", lib, Utf8((Marker + libText).Replace("\n", "\r\n"))),
            ("library with forged marks", lib, Utf8(Marker + ShaderSource.LibMark + "cx_forged\n" + ShaderSource.EndMark + "cx_forged\n" + libText)),
            ("library that includes itself without end", lib, Utf8(string.Concat(Enumerable.Repeat($"#include \"{lib}.glsl\"\n", 300)))),
        })
        {
            VkProgramText t = Under(r => r == resref ? bytes : null, () => VkPrograms.Text(VkPrograms.Id.SkyDome, log), out _);
            yield return ($"override {name}", Built(t));
        }
        string including = VkGlsl.Version + Marker + $"#include \"{lib}.glsl\"\nvoid main() {{ }}\n";
        VkProgramText both = Under(r => r == fsRef ? Utf8(including) : r == lib ? Utf8("// LIBRARY OVERRIDE\n" + libText) : null,
                                   () => VkPrograms.Text(VkPrograms.Id.SkyDome, log), out _);
        yield return ("override stage and library", Built(both) + (both.Fs.Contains("// LIBRARY OVERRIDE", StringComparison.Ordinal) ? " library" : ""));
        yield return ("override embedded only", Built(Under(r => r == fsRef ? Utf8(marked) : null, () => VkPrograms.Text(VkPrograms.Id.SkyDome, log, embeddedOnly: true), out _)));
        // the compute build's own ladder: the stage, its block contract, its record contract
        string cs = ShaderStages.Source(DeferredLights.ShdCs);
        string dispatch = AlloyRenderer.ShaderOracleDispatch(DeferredLights.ShdCs, log).Cs;
        foreach ((string name, string text) in new[]
        {
            ("dispatch", ShaderStages.AfterVersion(cs, Marker)),
            ("dispatch with another draw record", ShaderStages.AfterVersion(cs, Marker).Replace("struct CxDraw", "struct CxDraw { vec4 old; };\nstruct CxDrawNew", StringComparison.Ordinal)),
            ("dispatch that reads a block's term loose", VkGlsl.Version + Marker + "layout(local_size_x = 1) in;\nuniform mat4 uInvVp;\nvoid main() { }\n"),
            ("dispatch without its libraries", VkGlsl.Version + Marker + "layout(local_size_x = 1) in;\nvoid main() { }\n"),
        })
        {
            VkProgramText t = Under(r => r == DeferredLights.ShdCs ? Utf8(text) : null, () => AlloyRenderer.ShaderOracleDispatch(DeferredLights.ShdCs, log), out _);
            yield return ($"override {name}", t.Error != null ? "refused: " + t.Error : t.Cs == dispatch ? "embedded" : ShaderOracle.Short(t.Cs));
        }
    }

    /// <summary>The first library <paramref name="src"/> carries, and its text.</summary>
    private static string Library(string src, out string text)
    {
        int at = src.IndexOf(ShaderSource.LibMark, StringComparison.Ordinal) + ShaderSource.LibMark.Length, eol = src.IndexOf('\n', at);
        string name = src[at..eol];
        text = src[(eol + 1)..src.IndexOf(ShaderSource.EndMark + name + "\n", eol, StringComparison.Ordinal)];
        return name;
    }

    // ---- the compiler and its cache ----

    private const string Probe = "#version 460\nlayout(local_size_x = 1) in;\n// shader oracle cache probe\nvoid main()\n{\n}\n";

    private static string Verdict(string source, ShaderStage kind)
        => VulkanToolchain.Compile(source, "oracle.probe", kind, out string error) is { } b ? $"{b.Length} {ShaderOracle.Short(b)}" : "error " + error;

    private static IEnumerable<(string, string)> Compiler()
    {
        foreach ((string name, string source, ShaderStage kind) in new[]
        {
            ("undeclared name", Probe.Replace("{\n}", "{\n    x = 1;\n}"), ShaderStage.Compute),
            ("two errors", Probe.Replace("{\n}", "{\n    x = 1;\n    y = 2;\n}"), ShaderStage.Compute),
            ("empty source", "", ShaderStage.Compute),
            ("no main", "#version 460\n", ShaderStage.Vertex),
            ("compute text as a fragment stage", Probe, ShaderStage.Fragment),
            ("exact arithmetic", "#version 460\nlayout(location = 0) in vec2 a;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vec4(a.x * a.y + a.x); }\n" + VkPrograms.ExactPragma + "\n",
             ShaderStage.Fragment),
            ("include in quotes", "#version 460\n#include \"cx-oracle-nowhere\"\nvoid main() {}\n", ShaderStage.Compute),
            ("include in brackets", "#version 460\n  #  include <cx-oracle-nowhere>\nvoid main() {}\n", ShaderStage.Compute),
            ("include after a comment", "#version 460\n/*\n*/ #include \"cx-oracle-nowhere\"\nvoid main() {}\n", ShaderStage.Compute),
            ("include inside a comment", "/*\n#include \"cx-oracle-nowhere\"\n*/\n" + Probe, ShaderStage.Compute),
        })
            yield return ($"compile {name}", Verdict(source, kind));
        foreach (ShaderStage kind in Enum.GetValues<ShaderStage>())
            yield return ($"cache key {kind}", Path.GetFileName(VulkanToolchain.CachePath(Probe, kind)));
        yield return ("cache folder", Path.GetRelativePath(UserFolders.Cache, Path.GetDirectoryName(VulkanToolchain.CachePath(Probe, ShaderStage.Compute))!));
    }

    /// <summary>One module through every place a compile can be answered from, each step told by whether shaderc ran, whether
    /// the bytes are the first compile's and whether a file is there after it.</summary>
    private static IEnumerable<(string, string)> Cache()
    {
        string path = VulkanToolchain.CachePath(Probe, ShaderStage.Compute), second = Probe + "// batch\n",
               batchPath = VulkanToolchain.CachePath(second, ShaderStage.Compute), bad = Probe.Replace("{\n}", "{\n    z = 1;\n}");
        File.Delete(path);
        File.Delete(batchPath);
        byte[] first = [];
        string Step(string source, Func<byte[]?> act)
        {
            int before = VulkanToolchain.FreshCompiles;
            byte[]? b = act();
            if (first.Length == 0 && b != null) first = b;
            string file = VulkanToolchain.CachePath(source, ShaderStage.Compute);
            return $"{(b == null ? "nothing" : b.AsSpan().SequenceEqual(first) ? "the module" : $"{b.Length} other bytes")}, "
                 + $"{VulkanToolchain.FreshCompiles - before} compiled, resident {(VulkanToolchain.TryGetCached(source, ShaderStage.Compute) != null ? "yes" : "no")}, "
                 + $"file {(File.Exists(file) ? new FileInfo(file).Length.ToString(System.Globalization.CultureInfo.InvariantCulture) : "none")}";
        }
        byte[]? Compile(string s, bool thread = false) => thread ? VulkanToolchain.CompileOffThread(s, "oracle.probe", ShaderStage.Compute, out _)
                                                                 : VulkanToolchain.Compile(s, "oracle.probe", ShaderStage.Compute, out _);
        byte[]? Batch(params string[] s)
        {
            VulkanToolchain.PrecompileBatch(s.Select(x => (x, "oracle.probe", ShaderStage.Compute)).ToArray());
            return VulkanToolchain.TryGetCached(s[0], ShaderStage.Compute);
        }
        try
        {
            yield return ("cache 01 nothing held, peek", Step(Probe, () => VulkanToolchain.TryGetCached(Probe, ShaderStage.Compute)));
            yield return ("cache 02 first compile", Step(Probe, () => Compile(Probe)));
            yield return ("cache 03 again, from the file", Step(Probe, () => Compile(Probe)));
            yield return ("cache 04 off the thread, from the file", Step(Probe, () => Compile(Probe, thread: true)));
            byte[] framed = File.Exists(path) ? File.ReadAllBytes(path) : [];
            yield return ("cache 05 file bytes", ShaderOracle.Short(framed));
            if (framed.Length < 8) yield break;   // the rows below are then reported as not produced
            foreach ((string name, byte[] bytes) in new (string, byte[])[]
                     { ("06 file cut short", framed[..^4]), ("07 file with one bit turned", [.. framed[..^5], (byte)(framed[^5] ^ 1), .. framed[^4..]]), ("08 file emptied", []), ("09 file with a tail", [.. framed, 0]) })
            {
                File.WriteAllBytes(path, bytes);
                yield return ($"cache {name}", Step(Probe, () => Compile(Probe)));
            }
            yield return ("cache 10 a refused source", Step(bad, () => Compile(bad)));
            yield return ("cache 11 the refused source again", Step(bad, () => Compile(bad)));
            yield return ("cache 12 a batch over a held file", Step(Probe, () => Batch(Probe)));
            yield return ("cache 13 a batch naming one source twice", Step(second, () => Batch(second, second)));
            File.Delete(batchPath);
            yield return ("cache 14 resident, its file gone", Step(second, () => Compile(second)));
            yield return ("cache 15 a batch with a refused source", Step(bad, () => Batch(bad)));
        }
        finally { File.Delete(path); File.Delete(batchPath); }
    }

    /// <summary>A content author's SPIR-V: with the gate off it is not taken, and what the validator says of modules a
    /// stage cannot use.</summary>
    private static IEnumerable<(string, string)> Modules(ExtenderLog log)
    {
        const string Cs = "#version 460\nlayout(local_size_x = 1) in;\nlayout(std430, binding = 2) buffer B { uint b[]; };\nvoid main() { b[0] = 1u; }\n";
        byte[] m = VulkanToolchain.Compile(Cs, "oracle.probe", ShaderStage.Compute, out _) ?? [];
        if (m.Length == 0) yield break;   // likewise
        VkOpaque[] named = [new("B", "B", 0, 2, VkBindKind.StorageBlock)];
        yield return ("module offered, gate " + (ShaderResource.SpirvArmed ? "on" : "off"),
            Under(_ => m, () => ShaderBinary.Stage("cx_oracle", ShaderStage.Compute, named, Probe, "oracle.probe", log, out _, out bool binary) is { } b
                ? $"{(binary ? "taken" : "compiled")} {ShaderOracle.Short(b)}" : "nothing", out var asked) + $", asked for {(asked.Count == 0 ? "nothing" : string.Join(' ', asked))}");
        int half = (m.Length / 8 + 1) * 4;
        byte[] With(int word, uint value) { byte[] c = [.. m]; BitConverter.TryWriteBytes(c.AsSpan(word * 4), value); return c; }
        foreach ((string name, byte[] module, ShaderStage kind, VkOpaque[] binds) in new (string, byte[], ShaderStage, VkOpaque[])[]
        {
            ("sound", m, ShaderStage.Compute, named), ("another stage", m, ShaderStage.Fragment, named), ("a binding the host lacks", m, ShaderStage.Compute, []),
            ("not a module", Utf8(Probe), ShaderStage.Compute, named), ("not whole words", m[..^1], ShaderStage.Compute, named), ("cut mid instruction", m[..half], ShaderStage.Compute, named),
            ("a later SPIR-V", With(1, 0x00010700), ShaderStage.Compute, named), ("no id bound", With(3, 0), ShaderStage.Compute, named), ("empty", [], ShaderStage.Compute, named),
        })
            yield return ($"module {name}", ShaderBinary.Validate(module, kind, binds, out string why) ? "accepted" : why);
    }
}
