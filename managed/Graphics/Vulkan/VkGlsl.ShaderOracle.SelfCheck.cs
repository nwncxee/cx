using System;
using System.Collections.Generic;
using CX.Alloy;
using CX.Rhi;
using Case = CX.Alloy.ShaderOracle.Case;

namespace CX.Graphics.Rhi;

internal static partial class VkGlsl
{
    /// <summary>The translator suite's own fixtures as rows of the shader oracle's table: the ones that compile, and
    /// every refusal in the words a server's author reads.</summary>
    internal static IEnumerable<Case> ShaderOracleCases()
    {
        static string Lf(string s) => s.Replace("\r\n", "\n");
        const string Head = "#version 460 core\n", Vs = Head + "void main() { gl_Position = vec4(0.0); }\n",
                     Out = Head + "layout(location = 0) out vec4 o;\nvoid main() { o = vec4(0.0); }\n";
        Case Pair(string name, string vs, string fs, VkPushTail tail = default, bool glDepth = true, bool pull = false)
            => Case.Pair("glsl " + name, Translate(vs, fs, FixtureUnits, pushTail: tail, glDepth: glDepth, pull: pull));

        yield return Pair("loose", Lf(LooseVs), Lf(LooseFs));
        yield return Pair("loose, reversed depth", Lf(LooseVs), Lf(LooseFs), glDepth: false);
        yield return Pair("loose, reversed depth and pull", Lf(LooseVs), Lf(LooseFs), glDepth: false, pull: true);
        yield return Pair("bindless", Lf(BindlessVs), Lf(BindlessFsText));
        yield return Pair("view selector", VizVs, Lf(VizFs));
        yield return Pair("view selector, baked", VizVs, Lf(VizFs).Replace(Head, Head + "#define CX_DECAL_WRITE 1\n", StringComparison.Ordinal));
        yield return Pair("no view selector", VizVs, Head + "layout(location = 0) out vec4 frag;\n#define uViz 0\nvoid main() { frag = vec4(float(uViz)); }\n");
        yield return new Case("glsl std140 block", null, [(ShaderStage.Fragment, Lf(LayoutFs))]);
        yield return Case.Raw("glsl utf-8 comment", "#version 460\nlayout(local_size_x = 1) in;\n// dawn \u2014 dusk\nvoid main()\n{\n}\n");
        yield return Pair("push tail", TailVs, Lf(TailFs), TailSound());
        VkPush[] sound = TailSound().All;
        VkPush bias = sound[0], dither = sound[1];
        var over = new VkPush[26];
        for (int i = 0; i < over.Length; i++) over[i] = new VkPush("float", $"uOver{i}", i * 4, typeof(float));
        foreach ((string name, VkPushTail tail) in new (string, VkPushTail)[]
        {
            ("not a scalar", new([new VkPush("vec4", "uTint", 0, typeof(System.Numerics.Vector4))], 16)),
            ("filled with another type", new([new VkPush("float", "uBias", 0, typeof(int)), dither], 8)),
            ("named by the fixed block", new([new VkPush("int", "uSolid", 0, typeof(int))], 4)),
            ("declared twice", new([bias, new VkPush("int", "uBias", 4, typeof(int))], 8)),
            ("out of place", new([bias, new VkPush("float", "uDither", 8, typeof(float))], 8)),
            ("another struct size", new([bias, dither], 12)),
            ("past the push range", new(over, over.Length * 4)),
        })
            yield return Pair("push tail " + name, TailVs, Lf(TailFs), tail);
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
                                  TranslateCompute("#version 460\nlayout(local_size_x = 1) in;\nuniform int uViz;\nvoid main() { if (uViz == 1) { } }\n", FixtureUnits));
    }
}
