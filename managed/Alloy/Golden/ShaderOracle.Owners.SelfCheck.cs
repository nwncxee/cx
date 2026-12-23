using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class PostStack
{
    /// <summary>The stack's stages' resrefs, for the shader oracle's table.</summary>
    internal static IEnumerable<string> OracleStages() => _stages.Select(s => s.Resref);

    /// <summary>The slot of the stage whose text is <paramref name="resref"/>.</summary>
    internal static uint OracleSlot(string resref) => (uint)Array.FindIndex(_stages, s => s.Resref == resref);

    /// <summary>The hosted chain's program over the resource chain as it answers now, at option mask 0.</summary>
    internal static VkProgramText OracleHosted(int quality, ExtenderLog log)
    {
        string fs = HostedChain(0, quality, log, out _, out _);
        return SlotPrograms.Text(RustHost.PassStack, FbPostSlot, new ProgHosted(fs, FbPostStage.HostsNative ? StageResources.VkImageList(FbPostStage.NativeId, -1) : null));
    }

    /// <summary>Stage <paramref name="name"/> built as a frame builds it, again while a refusal asks for another try: how
    /// each try ended.</summary>
    internal static string OracleBuild(string name, ExtenderLog log)
    {
        Stage st = Array.Find(_stages, s => s.Name == name)!;
        bool failed = st.Failed;
        var told = new List<string>();
        try
        {
            st.Failed = false;
            var v = new StageVk();
            for (int tries = 0; !v.Tried && tries < 4; tries++)
            {
                Build(null!, st, v, log);
                told.Add(v.Ready ? $"ready{(v.Native >= 0 ? $", native, {v.Binds.Length} image(s)" : "")}"
                                 : st.Failed ? "sits the session out" : v.Tried ? "not built" : "tries again");
            }
            return string.Join(", then ", told);
        }
        finally { st.Failed = failed; }
    }

    /// <summary>The fused sharpen and vibrance stage: whether it is used and loaded.</summary>
    internal static string OracleSharpVib()
    {
        var s = new StackVkState();
        return SharpVibReady(null!, s) ? "ready" : s.SharpVibStock ? "refused" : "not fused";
    }
}

internal static partial class GuiPassVk
{
    /// <summary>An interface pair as a model view's front-distance (<paramref name="front"/>) or accumulation pass.</summary>
    internal static VkProgramText? OracleWeighted(string vs, string fs, bool front)
        => RustHost.ProgWeighted(vs, fs, front, VulkanToolchain.ScalarBlocks);
}

internal static unsafe partial class Unseen
{
    /// <summary>What a module whose chain answers <paramref name="file"/> for the look wears.</summary>
    internal static string OracleLook(string? file, bool chainUp, ExtenderLog log)
    {
        UnseenLookState saved = _look;
        try
        {
            _look = new UnseenLookState();
            string? worn = LookFile(log, chainUp, r => r == LookRef ? file : null);
            return $"{(worn == null ? "stock" : "worn")}, {(_look.Asked ? "asked" : "not asked")}, opacity {_look.Look.Opacity * 100f:F0}, "
                 + $"{(_look.Look.Glow ? "glow" : "no glow")}, library {ShaderOracle.Short(Worn())}";
        }
        finally { _look = saved; }
    }
}

internal static unsafe partial class StageResources
{
    /// <summary>The distinct pass stages native stage <paramref name="id"/> declares, in declaration order.</summary>
    internal static IEnumerable<string> OraclePasses(int id) => At(id) is { } s ? s.Passes.Select(p => p.Ref).Distinct() : [];

    private const string OracleDecls = "#pragma cx_image cxVolume tex3d 32 32 32 rgba8 mips\n#pragma cx_image cxHist view 2 rgba16f history\n"
                                     + "#pragma cx_image cxBand tex2d 64 32 rgba16f clamp\n";

    /// <summary>A pass over a native stage's images, as the unit table seats them: the images it writes, the ones it
    /// samples, last frame's half of a history image and an image no declaration names.</summary>
    internal static IEnumerable<ShaderOracle.Case> OracleCases()
    {
        const string Head = ShaderStages.Version + "layout(local_size_x = 8, local_size_y = 4) in;\n";
        (string, string)[] stages =
        [
            ("writes one, samples two", "uniform sampler3D cxVolume;\nuniform sampler2D cxHist;\nlayout(rgba16f) uniform writeonly image2D cxBand;\n"
                + "void main() { imageStore(cxBand, ivec2(0), texture(cxVolume, vec3(0.5)) + texture(cxHist, vec2(0.5))); }\n"),
            ("reads last frame's half", "uniform sampler2D cxHist_prev;\nlayout(rgba16f) uniform writeonly image2D cxHist;\n"
                + "void main() { imageStore(cxHist, ivec2(0), texture(cxHist_prev, vec2(0.5))); }\n"),
            ("samples a volume as 2D", "uniform sampler2D cxVolume;\nlayout(rgba16f) uniform writeonly image2D cxBand;\n"
                + "void main() { imageStore(cxBand, ivec2(0), texture(cxVolume, vec2(0.5))); }\n"),
            ("reads a half no history has", "uniform sampler2D cxBand_prev;\nlayout(rgba16f) uniform writeonly image2D cxHist;\n"
                + "void main() { imageStore(cxHist, ivec2(0), texture(cxBand_prev, vec2(0.5))); }\n"),
            ("names an image nothing declares", "uniform sampler2D cxGone;\nlayout(rgba16f) uniform writeonly image2D cxBand;\n"
                + "void main() { imageStore(cxBand, ivec2(0), texture(cxGone, vec2(0.5))); }\n"),
            ("writes nine images", string.Concat(Enumerable.Range(0, 9).Select(i => $"layout(rgba8) uniform writeonly image2D cxI{i};\n")) + "void main() { }\n"),
        ];
        foreach ((string name, string glsl) in stages)
        {
            ResourcesState saved = _gl;
            VkProgramText t;
            try
            {
                _gl = new ResourcesState();
                var s = new Stage { Ref = "cx_oracle" };
                string decls = OracleDecls + string.Concat(Enumerable.Range(0, 5).Select(i => $"#pragma cx_image cxI{i} tex2d 8 8 rgba8\n"));
                if (glsl.Contains("cxI8", StringComparison.Ordinal))
                    decls = string.Concat(Enumerable.Range(0, 9).Select(i => $"#pragma cx_image cxI{i} tex2d 8 8 rgba8\n"));
                if (!ParseDecls(s, decls, out string why)) t = new VkProgramText { Error = why };
                else
                {
                    _gl.Stages[0] = s;
                    _gl.Count = 1;
                    t = VkUnits(RustHost.ProgUnits(RustHost.ProgUnitsWorld), Head + glsl, 0, -1, PassImgUnits, out why) is { } units
                        ? RustHost.GlslCompute(Head + glsl, units, VulkanToolchain.ScalarBlocks) : new VkProgramText { Error = why };
                }
            }
            finally { _gl = saved; }
            yield return ShaderOracle.Case.Compute($"stage pass {name}", t);
        }
    }

    /// <summary>What the declaration grammar answers <paramref name="pragmas"/>: the refusal, or what was declared.</summary>
    internal static string OracleDeclares(string pragmas)
    {
        var s = new Stage { Ref = "cx_oracle" };
        if (!ParseDecls(s, pragmas, out string why)) return "refused: " + why;
        return string.Join(' ', s.Images.Select(i => $"{i.Name}:{i.Shape}:{i.W}x{i.H}x{i.D}/{i.Div}:{i.Format:x}{(i.Mips ? "m" : "")}{(i.History ? "h" : "")}{(i.Clamp ? "c" : "")}"))
             + " | " + string.Join(' ', s.Passes.Select(p => $"{(p.Once ? "once" : "frame")}:{p.Ref}:{p.Image}"))
             + $" | fog {s.FogImage} {s.FogX},{s.FogY} overlay {s.OverlayImage} shade {s.ShadeImage}";
    }
}
