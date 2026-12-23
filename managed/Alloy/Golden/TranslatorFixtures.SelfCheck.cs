using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Case = CX.Alloy.ShaderOracle.Case;

namespace CX.Alloy;

/// <summary>Hand-written stages for the GLSL translator (<c>cx_core::graphics::vk::glsl</c>), whose rules its own tests hold;
/// here is what needs the shader compiler: each fixture's modules, and its rows of the shader oracle's table.</summary>
internal static class TranslatorFixtures
{
    private static readonly Dictionary<string, uint> FixtureUnits = new() { ["uTex"] = 0, ["uNrmTex"] = 3, ["uSpecTex"] = 4 };

    private const string LooseVs = """
        #version 460 core
        layout(location = 0) in vec3 aPos;
        uniform mat4 uVP;
        uniform int uDrawBase;
        uniform vec4 uPlanes[6], uTint;   // a comma list with an array
        out vec2 vUV;
        flat out int vDraw;
        void main() { vDraw = gl_DrawID + uDrawBase; vUV = uPlanes[0].xy + uTint.xy; gl_Position = uVP * vec4(aPos, 1.0); }
        """;

    private const string LooseFs = """
        #version 460 core
        flat in int vDraw;
        in vec2 vUV;
        uniform float uAlphaCut;
        uniform vec4 uTint;
        uniform float uGain = 2.0;
        uniform sampler2D uTex;
        uniform sampler2D uNrmTex, uSpecTex;
        layout(binding = 26) uniform usampler2D uLightRec;
        out vec4 frag;
        void main() { frag = texture(uTex, vUV) * uTint * uGain + texture(uNrmTex, vUV) + texture(uSpecTex, vUV); if (frag.a < uAlphaCut) discard; }
        """;

    private const string BindlessVs = """
        #version 460 core
        flat out int vDraw;
        void main() { vDraw = gl_InstanceID; gl_Position = vec4(0.0); }
        """;

    private const string BindlessFsText = """
        #version 460 core
        #define CX_BINDLESS 1
        #extension GL_ARB_bindless_texture : require
        layout(std430, binding = 3) readonly buffer CxTexH { uint uTexH[]; };
        uvec2 CxTexHandle(uint i) { return uvec2(i, 0u); }
        #define uTex sampler2D(CxTexHandle(uTexH[(vDraw << 3) + 0]))
        #define uPal(h) sampler2D(h)
        flat in int vDraw;
        out vec4 frag;
        void main() { frag = texture(uTex, vec2(0.5)) + texture(uPal(uvec2(2u, 0u)), vec2(0.5)); }
        """;

    /// <summary>A block whose std140 offsets were worked out by hand: a 0, b 16 (a vec3 aligns to 16), m 32 (64 bytes),
    /// arr 96 (stride 16, 48 bytes), c 144, d 152 (a vec2 aligns to 8), 160 bytes in all.</summary>
    private const string LayoutFs = """
        #version 460
        layout(std140, binding = 4) uniform CxLoose { float a; vec3 b; mat4 m; vec4 arr[3]; float c; vec2 d; };
        layout(location = 0) out vec4 o;
        void main() { o = vec4(a) + vec4(b, 1.0) + m[0] + arr[2] + vec4(c, d, 0.0); }
        """;

    private const string TailVs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";

    private const string TailFs = """
        #version 460 core
        uniform int uBias;
        uniform float uDither;
        uniform vec4 uTint;
        layout(location = 0) out vec4 o;
        void main() { o = uTint * uDither * float(uBias); }
        """;

    private const string VizVs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";

    /// <summary>A stage shaped like the lit chain's: the view selector declared as a plain uniform, a term only a view
    /// reads, a ladder over it, and -- as the decal writer does -- a variant that bakes the selector to 0 itself.</summary>
    private const string VizFs = """
        #version 460 core
        uniform int uViz;
        uniform vec4 uTint;
        layout(location = 0) out vec4 frag;
        #ifdef CX_DECAL_WRITE
        #define uViz 0
        #endif
        void main()
        {
            float hot = 0.0;
            for (int i = 0; i < 4; i++) hot += 1.0;
            if (uViz == 51) { frag = vec4(hot, 0.0, 0.0, 1.0); return; }
            frag = uTint;
        }
        """;

    /// <summary>The fixtures as Vulkan GLSL. Oracle: shaderc's verdict on each, and the std140 offsets of two fixture blocks
    /// computed by hand from the specification's alignment rules.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TranslatorFixtures.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: shaderc compiles nothing at boot in a game session"); return; }
        if (!ProgramChecks.Staged()) { check.Skip("the staged shaderc did not load"); return; }
        ProgramChecks.Compiles(check, "the loose fixture", RustHost.GlslPair(Lf(LooseVs), Lf(LooseFs), FixtureUnits));
        ProgramChecks.Compiles(check, "the bindless fixture", RustHost.GlslPair(Lf(BindlessVs), Lf(BindlessFsText), FixtureUnits));
        ProgramChecks.Compiles(check, "the push-tail fixture", RustHost.GlslPair(TailVs, Lf(TailFs), FixtureUnits, tailBytes: 8, tail:
            [("int", "uBias", 0, RustHost.P16PushFillInt, "Int32"), ("float", "uDither", 4, RustHost.P16PushFillFloat, "Single")]));
        VkProgramText viz = RustHost.GlslPair(VizVs, Lf(VizFs), FixtureUnits);
        var vizSpirv = new Dictionary<ShaderStage, byte[]>();
        if (ProgramChecks.Compiles(check, "the viz fixture", viz, vizSpirv)) VizReflects(check, viz, vizSpirv);
        ProgramChecks.Compiles(check, "the viz fixture's own-define variant",
                               RustHost.GlslPair(VizVs, Lf(VizFs).Replace("#version 460 core\n", "#version 460 core\n#define CX_DECAL_WRITE 1\n",
                                                                         StringComparison.Ordinal), FixtureUnits));
        Layout(check);
        Utf8(check);
        log.Info(check.Ok ? "TranslatorFixtures.SelfCheck: passed" : "TranslatorFixtures.SelfCheck: FAILED");
    }

    private static string Lf(string s) => s.Replace("\r\n", "\n");

    /// <summary>The selector's member is found in the compiled module and lands in the capture table under the name
    /// the stage declared: a host writing it by that name reaches the bytes the block reserves for it. Oracle: the
    /// module's own reflection, read back by <see cref="RustHost.SpirvUniformBlock"/>.</summary>
    private static void VizReflects(Checker check, VkProgramText r, Dictionary<ShaderStage, byte[]> spirv)
    {
        var l = ProgramChecks.Layout(r, spirv[ShaderStage.Vertex], spirv[ShaderStage.Fragment]);
        check.Expect(l != null, "the viz fixture's loose block reflects out of its module");
        if (l is not { } got) return;
        // the fixture's block by hand: the int at 0, four bytes, the vec4 that follows it aligned to 16
        int at = Array.FindIndex(got.Members, m => m.Name == "uViz");
        int tint = Array.FindIndex(got.Members, m => m.Name == "uTint");
        check.Expect(at >= 0 && got.Members[at] == new LooseBlock.Member("uViz", 0, 4, 0, true),
            $"the capture table carries the selector under uViz at the offset the module gives it, so a host "
          + $"writes it by the name the stage declared (got {string.Join(", ", got.Members)})");
        check.Expect(tint >= 0 && got.Members[tint].Offset == 16 && got.Bytes == 32,
            $"the member beside it keeps its own place, so the rename moved nothing ({string.Join(", ", got.Members)}; {got.Bytes} bytes)");
    }

    /// <summary>Valid GLSL whose comments hold multi-byte characters still compiles. Oracle: the hand-written fixture,
    /// which glslc accepts as it stands.</summary>
    private static void Utf8(Checker check)
    {
        const string Cs = "#version 460\nlayout(local_size_x = 1) in;\n// dawn — dusk — noon — night\nvoid main()\n{\n}\n";
        byte[]? b = VulkanToolchain.Compile(Cs, "vkglsl utf-8 fixture", ShaderStage.Compute, out string error);
        check.Expect(b != null, $"a shader with em dashes in a comment compiles whole ({error})");
    }

    /// <summary>The layout fixture's block as its module lays it out. Oracle: the offsets worked out by hand beside it.</summary>
    private static void Layout(Checker check)
    {
        byte[]? b = VulkanToolchain.Compile(LayoutFs.Replace("\r\n", "\n"), "vkglsl layout fixture", ShaderStage.Fragment, out string error);
        check.Expect(b != null, $"the layout fixture compiles ({error})");
        if (b == null) return;
        var blk = RustHost.SpirvUniformBlock(b, 0, VulkanToolchain.UniformBase + UboSlots.Loose, ["a", "b", "m", "arr", "c", "d"]);
        check.Expect(blk != null, "the module binds a six-member block where the fixture declares it");
        if (blk is not { } l) return;
        var m = l.Members;
        check.Expect(m.Count == 6 && m["a"] == (0, 4) && m["b"] == (16, 12) && m["m"] == (32, 64) && m["arr"] == (96, 48)
                  && m["c"] == (144, 4) && m["d"] == (152, 8) && l.Bytes == 160,
            $"the block reads back at the hand-computed std140 offsets (got {string.Join(", ", m)}; {l.Bytes} bytes)");
    }

    /// <summary>The translator suite's own fixtures as rows of the shader oracle's table: the ones that compile, and
    /// every refusal in the words a server's author reads.</summary>
    internal static IEnumerable<Case> ShaderOracleCases()
    {
        const string Head = "#version 460 core\n", Vs = Head + "void main() { gl_Position = vec4(0.0); }\n",
                     Out = Head + "layout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.0); }\n";
        static Case Pair(string name, string vs, string fs, (string, string, int, byte, string)[]? tail = null, int tailBytes = 0, bool glDepth = true, bool pull = false)
            => Case.Pair("glsl " + name, RustHost.GlslPair(vs, fs, FixtureUnits, glDepth: glDepth, pull: pull, tail: tail ?? [], tailBytes: tailBytes));

        yield return Pair("loose", Lf(LooseVs), Lf(LooseFs));
        yield return Pair("loose, reversed depth", Lf(LooseVs), Lf(LooseFs), glDepth: false);
        yield return Pair("loose, reversed depth and pull", Lf(LooseVs), Lf(LooseFs), glDepth: false, pull: true);
        yield return Pair("bindless", Lf(BindlessVs), Lf(BindlessFsText));
        yield return Pair("view selector", VizVs, Lf(VizFs));
        yield return Pair("view selector, baked", VizVs, Lf(VizFs).Replace(Head, Head + "#define CX_DECAL_WRITE 1\n", StringComparison.Ordinal));
        yield return Pair("no view selector", VizVs, Head + "layout(location = 0) out vec4 frag;\n#define uViz 0\nvoid main() { frag = vec4(float(uViz)); }\n");
        yield return new Case("glsl std140 block", null, [(ShaderStage.Fragment, Lf(LayoutFs))]);
        yield return Case.Raw("glsl utf-8 comment", "#version 460\nlayout(local_size_x = 1) in;\n// dawn \u2014 dusk\nvoid main()\n{\n}\n");
        // each member of a tail as its GLSL type and name, then the byte offset and type of the field that fills it
        var bias = ("int", "uBias", 0, RustHost.P16PushFillInt, "Int32");
        var dither = ("float", "uDither", 4, RustHost.P16PushFillFloat, "Single");
        yield return Pair("push tail", TailVs, Lf(TailFs), [bias, dither], 8) with { PushTail = ["uBias", "uDither"] };
        var over = new (string, string, int, byte, string)[26];
        for (int i = 0; i < over.Length; i++) over[i] = ("float", $"uOver{i}", i * 4, RustHost.P16PushFillFloat, "Single");
        foreach ((string name, (string, string, int, byte, string)[] tail, int bytes) in new (string, (string, string, int, byte, string)[], int)[]
        {
            ("not a scalar", [("vec4", "uTint", 0, RustHost.P16PushFillOther, "Vector4")], 16),
            ("filled with another type", [("float", "uBias", 0, RustHost.P16PushFillInt, "Int32"), dither], 8),
            ("named by the fixed block", [("int", "uSolid", 0, RustHost.P16PushFillInt, "Int32")], 4),
            ("declared twice", [bias, ("int", "uBias", 4, RustHost.P16PushFillInt, "Int32")], 8),
            ("out of place", [bias, ("float", "uDither", 8, RustHost.P16PushFillFloat, "Single")], 8),
            ("another struct size", [bias, dither], 12),
            ("past the push range", over, over.Length * 4),
        })
            yield return Pair("push tail " + name, TailVs, Lf(TailFs), tail, bytes);
        foreach ((string name, string vs, string fs) in new[]
        {
            ("a sampler with no unit", Vs, Head + "uniform sampler2D uMystery;\nvoid main() { }\n"),
            ("a push value of another type", Vs, Head + "uniform float uDrawBase;\nvoid main() { }\n"),
            ("a bindless cube", Vs, Head + "uniform uvec2 h;\nvoid main() { vec4 x = texture(sampler3D(h), vec3(0.0)); }\n"),
            ("a varying array of two billion", Vs.Replace("void", "out float x[2000000000];\nvoid"), Out),
            ("a varying at location two billion", Vs.Replace("void", "layout(location = 2000000000) out float y;\nvoid"), Out),
            ("an array length past int", Vs.Replace("void", "#define N 99999999999\nout float z[N];\nvoid"), Out),
            ("one loose name of two types", Vs.Replace("void", "uniform vec4 uTint;\nvoid"), Out.Replace("void", "uniform vec3 uTint;\nvoid")),
            ("a fragment input no vertex stage writes", Vs, Head + "in vec2 vLost;\nlayout(location = 0) out vec4 o;\nvoid main() { o = vLost.xyxy; }\n"),
            ("two samplers on one binding", Vs, Head + "layout(binding = 3) uniform sampler2D uA;\nuniform sampler2D uNrmTex;\n"
                + "layout(location = 0) out vec4 o;\nvoid main() { o = texture(uA, vec2(0.0)) + texture(uNrmTex, vec2(0.0)); }\n"),
            ("a carriage return", Vs.Replace("\n", "\r\n"), Out.Replace("\n", "\r\n")),
            ("no version line", Vs[Head.Length..], Out),
            ("an empty stage", Vs, ""),
        })
            yield return Pair(name, vs, fs);
        yield return Case.Compute("glsl view selector in compute",
                                  RustHost.GlslCompute("#version 460\nlayout(local_size_x = 1) in;\nuniform int uViz;\nvoid main() { if (uViz == 1) { } }\n", FixtureUnits));
    }

    /// <summary>Approved-spec: a program's modules, compiled under one GPU's bindless seat count, serve a GPU that seats
    /// another without shaderc running again. The count is a specialization constant given with each pipeline, which no text
    /// and no compile takes, so a session on another GPU asks for the same two stages. Oracle: the toolchain's own count of
    /// fresh compiles, held to zero.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void BindlessCapSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TranslatorFixtures.BindlessCapSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: shaderc compiles nothing at boot in a game session"); return; }
        if (!ProgramChecks.Staged()) { check.Skip("the staged shaderc did not load"); return; }
        // Given the shader cache one session left
        // When the next session opens, on a GPU that seats another number of textures
        // Then no shader is compiled again
        int before = VulkanToolchain.FreshCompiles;
        bool first = CompileBindlessFixture(check, "the first session");
        int fresh = VulkanToolchain.FreshCompiles;
        check.Expect(fresh - before == 2, $"the salted fixture's two stages were compiled fresh in the first session, not {fresh - before}");
        bool second = CompileBindlessFixture(check, "the next session");
        check.Expect(first && second, "the bindless fixture compiled in both sessions");
        check.Expect(VulkanToolchain.FreshCompiles == fresh,
            $"the next session compiled {VulkanToolchain.FreshCompiles - fresh} stage(s) the first one had cached");
        log.Info(check.Ok ? "TranslatorFixtures.BindlessCapSelfCheck: passed" : "TranslatorFixtures.BindlessCapSelfCheck: FAILED");
    }

    /// <summary>A comment unique to this run, so the persistent shader cache never holds the fixture's first compile and
    /// the second compile's hit is the one the check counts.</summary>
    private static readonly string Salt = $"\n// bindless cap check {Guid.NewGuid():N}\n";

    /// <summary>The bindless fixture translated and both stages compiled.</summary>
    private static bool CompileBindlessFixture(Checker check, string when)
    {
        VkProgramText t = RustHost.GlslPair(Lf(BindlessVs), Lf(BindlessFsText), FixtureUnits);
        check.Expect(t.Error == null && t.Fs.Contains("layout(constant_id = 1000) const uint cxBindlessCap = 1u;", StringComparison.Ordinal),
            $"the bindless fixture translates in {when}, its seat count a constant ({t.Error})");
        if (t.Error != null) return false;
        byte[]? v = VulkanToolchain.Compile(VkBackend.Translate(t.Vs) + Salt, $"bindless cap, {when}, vs", ShaderStage.Vertex, out _);
        byte[]? f = VulkanToolchain.Compile(VkBackend.Translate(t.Fs) + Salt, $"bindless cap, {when}, fs", ShaderStage.Fragment, out _);
        return v != null && f != null;
    }
}
