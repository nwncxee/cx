using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;
using NuiModelDoll = CX.Services.Nui.NuiModelDoll;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>A content pair as the engine's prologue leaves it, declaring the five terms
    /// a content draw's block takes, in that order. Hand-written: it is the fixture the std140 oracle below
    /// is laid out against, not a copy of anything the code produces.</summary>
    private const string FixtureVs =
        "#version 330 core\n#define attribute in\n#define varying out\n"
      + "uniform mat4 m_mvp;\nuniform mat4 m_mv;\nuniform mat4 m_texture;\nuniform vec4 globalColor;\n"
      + "uniform vec2 screenParams;\nattribute vec3 vPos;\nattribute vec2 vTcIn;\nvarying vec2 vTc;\n"
      + "void main()\n{\n    vTc = (m_texture * vec4(vTcIn, 0.0, 1.0)).xy / screenParams;\n"
      + "    gl_Position = m_mvp * m_mv * vec4(vPos, 1.0) * globalColor.a;\n}\n";

    private const string FixtureFs =
        "#version 330 core\n#define varying in\n#define texture2D texture\n"
      + "uniform sampler2D texUnit0;\nuniform vec4 globalColor;\nvarying vec2 vTc;\nout vec4 oColor;\n"
      + "void main() { oColor = texture2D(texUnit0, vTc) * globalColor; }\n";

    /// <summary>The std140 offsets the fixture's five terms take, worked out by hand from the layout rules: three
    /// mat4 of four 16-byte columns, then a vec4, then a vec2 on the next 8-byte boundary.</summary>
    private static readonly (string Name, int Offset, int Bytes)[] FixtureBlock =
    [
        ("m_mvp", 0, 64), ("m_mv", 64, 64), ("m_texture", 128, 64), ("globalColor", 192, 16), ("screenParams", 208, 8),
    ];

    /// <summary>The GUI path's translations, headless. Oracles: the hand-laid std140 offsets of
    /// <see cref="FixtureBlock"/> against what the compiled module reflects (two artifacts), the attribute locations
    /// the mesh arena's layout feeds, written out by hand, and the two terms <c>cx_gui_v/f.glsl</c> declare as
    /// loose -- read from the embedded GLSL, not from the pass that sets them.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GuiPassVk.SelfCheck");
        var card = new GuiCapture.Draw { Arena = true, Content = 7, ConAt = 0, ModelClass = AlloyClass.Blended,
            Blend = true, Src = EngineTokens.SRC_ALPHA, Dst = EngineTokens.ONE_MINUS_SRC_ALPHA };
        check.Expect(HostedAlpha(in card), "graded custom alpha follows solid model geometry");
        card.ModelClass = AlloyClass.Cutout;
        check.Expect(!HostedAlpha(in card), "cutout geometry stays in the depth-writing pass");
        card.ModelClass = AlloyClass.Blended;
        card.Dst = EngineTokens.ONE;
        check.Expect(!HostedAlpha(in card), "additive effects keep their original blend");
        card.Dst = EngineTokens.ONE_MINUS_SRC_ALPHA;
        card.ConAt = -1;
        check.Expect(!HostedAlpha(in card), "missing content rows keep their fallback");
        string located = GuiContent.Located(FixtureVs);
        check.Expect(located.Contains("layout(location = 0) in vec3 vPos;", StringComparison.Ordinal),
            "the engine's vPos takes the position location the arena layout feeds");
        check.Expect(located.Contains("layout(location = 1) in vec2 vTcIn;", StringComparison.Ordinal),
            "...and vTcIn the UV location");
        check.Expect(!located.Contains("attribute vec3 vPos;", StringComparison.Ordinal),
            "...with no unlocated declaration left behind");
        string colLoc = GuiContent.Located("attribute vec4 vCustomColor;\nattribute vec4 vColor;\n");
        check.Expect(colLoc.Contains($"layout(location = {AlloyRenderer.LocPaint}) in vec4 vCustomColor;", StringComparison.Ordinal)
                  && colLoc.Contains($"layout(location = {GuiContent.UnusedLoc}) in vec4 vColor;", StringComparison.Ordinal),
            "vCustomColor binds to the arena's paint stream and vColor to the unused location");
        check.Expect(GuiContent.Vulkan(FixtureFs).StartsWith("#version 460 core\n", StringComparison.Ordinal)
                  && GuiContent.Vulkan(FixtureFs).Contains("#define texture2D texture", StringComparison.Ordinal),
            "the engine's version line is raised and its defines kept");

        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the GUI pass builds its programs at its first flush"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }

        Block(check, log, "the content fixture", GuiContent.Vulkan(located), GuiContent.Vulkan(FixtureFs),
              new Dictionary<string, uint>(StringComparer.Ordinal) { ["texUnit0"] = 0 }, FixtureBlock);
        // uBoneStart is the vertex stage's and uGamma the fragment stage's, and the translator gathers the vertex
        // stage first, so two ints land at 0 and 4 -- the offsets the capture writes at.
        Block(check, log, "the GUI program", ShaderSource.Get("cx_gui_v.glsl"), ShaderSource.Get("cx_gui_f.glsl"),
              new Dictionary<string, uint>(StringComparer.Ordinal), [("uBoneStart", 0, 4), ("uGamma", 4, 4)]);
        Block(check, log, "the theme transition program", ShaderSource.Get("cx_fullscreen_v.glsl"), ShaderSource.Get("cx_theme_f.glsl"),
              new Dictionary<string, uint>(StringComparer.Ordinal), [("uWave", 0, 16), ("uGlow", 16, 16), ("uView", 32, 8)]);
        Block(check, log, "the area change program", ShaderSource.Get("cx_fullscreen_v.glsl"), Text("cx_areaswap_f.glsl", log),
              new Dictionary<string, uint>(StringComparer.Ordinal), [("uOldInvVp", 0, 64), ("uNewInvVp", 64, 64), ("uOldAt", 128, 16), ("uNewAt", 144, 16), ("uWhen", 160, 16), ("uHow", 176, 16)]);
        PltRows(check, log);
        TwinNoise(check, log);
        ModelPair(check, log);
        check.Expect(ModelSamples(0, 8) == 1 && ModelSamples(8, 1) == 1 &&
                     ModelSamples(2, 8) == 2 && ModelSamples(4, 8) == 2 && ModelSamples(8, 8) == 2,
                     "model coverage uses two samples when enabled and supported");
        var coverageCard = new GuiCapture.Draw { Arena = true, ModelClass = AlloyClass.Cutout, ModelCoverage = true };
        check.Expect(IsCoverage(in coverageCard), "an authored coverage cutout enters the model coverage pass");
        coverageCard.ModelClass = AlloyClass.Blended;
        check.Expect(!IsCoverage(in coverageCard), "blended cards keep their alpha route");
        coverageCard.ModelClass = AlloyClass.Cutout;
        coverageCard.ModelCoverage = false;
        check.Expect(!IsCoverage(in coverageCard), "ordinary cutouts stay single-sampled");
        string full = Text("cx_fullscreen_v.glsl", log);
        string mvCover = Text("cx_mvcover_f.glsl", log);
        check.Expect(mvCover.Contains("if (k == 0) discard;", StringComparison.Ordinal)
                     && mvCover.Contains("d[j - 1] > v", StringComparison.Ordinal),
                     "cx_mvcover_f discards uncovered pixels and resolves half-covered depth in GUI ascending order");
        Block(check, log, "model coverage seed", full, Text("cx_a2cseed_f.glsl", log), new Dictionary<string, uint>(StringComparer.Ordinal) { ["uDepth"] = 0 }, [], requireBlock: false);
        Block(check, log, "model coverage resolve", full, mvCover,
              new Dictionary<string, uint>(StringComparer.Ordinal), [], requireBlock: false);
        CheckWeighted(check, log, Text("cx_gui_f.glsl", log));
        Block(check, log, "model OIT resolve", Text("cx_fullscreen_v.glsl", log), Text("cx_mvoit_f.glsl", log),
              new Dictionary<string, uint>(StringComparer.Ordinal), [], requireBlock: false);
        CheckViewIsolation(check);
        CheckPictures(check);
        check.Expect(Issue.SitsOitOut(true, 0, 1) && !Issue.SitsOitOut(false, 0, 1),
            "alpha-changing shader pairs bypass weighted accumulation for ordinary source-alpha blending");
        check.Expect(RustHost.GuiAbiMismatch() is null, $"the GUI pass's C ABI mirrors match Rust ({RustHost.GuiAbiMismatch()})");
        log.Info(check.Ok ? "GuiPassVk.SelfCheck: passed" : "GuiPassVk.SelfCheck: FAILED");
    }

    /// <summary>One pair translated and compiled, its loose block reflected, and each <paramref name="want"/> member
    /// held at the offset and size the hand-written oracle gives it.</summary>
    private static LooseMember[]? Block(Checker check, ExtenderLog log, string what, string vs, string fs,
                              IReadOnlyDictionary<string, uint> units, (string Name, int Offset, int Bytes)[] want, bool requireBlock = true)
        => Block(check, log, what, RustHost.GlslPair(vs, fs, units), want, requireBlock);

    private static LooseMember[]? Block(Checker check, ExtenderLog log, string what, VkProgramText t,
                                              (string Name, int Offset, int Bytes)[] want, bool requireBlock = true)
    {
        if (t.Error != null) { check.Expect(false, $"{what} translates ({t.Error})"); return null; }
        byte[]? vb = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"{what} vs", ShaderStage.Vertex, out string ve);
        byte[]? fb = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"{what} fs", ShaderStage.Fragment, out string fe);
        check.Expect(vb != null, $"{what}'s vertex stage compiles ({ve})");
        check.Expect(fb != null, $"{what}'s fragment stage compiles ({fe})");
        if (vb == null || fb == null) return null;
        // the compiled modules' own reflection, which is the second artifact the hand-written offsets are held against
        if (ProgramChecks.Layout(t, vb, fb) is not { } l)
        { check.Expect(!requireBlock, $"{what} declares the loose block"); return null; }
        foreach ((string name, int off, int bytes) in want)
            check.Expect(l.Reflected.TryGetValue(name, out var m) && m.Offset == off && m.Size == bytes,
                $"{what}'s {name} sits at {off} over {bytes} bytes"
              + (l.Reflected.TryGetValue(name, out var g) ? $" (got {g.Offset}, {g.Size})" : " (absent)"));
        log.Info($"GuiPassVk.SelfCheck: {what} -- {t.Loose.Count} loose member(s) in {l.Bytes} bytes, {t.Opaques.Count} declaration(s)");
        return l.Members;
    }

    /// <summary>A hand-written stage that reads the engine's noise unit and its flag, the shape a water stage has.</summary>
    private const string TwinNoiseStage =
        "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nuniform sampler2D texUnitNoise;\n"
      + "void main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
      + "    if (texNoiseBound == 0) FragmentColor.rgb *= texture(texUnitNoise, vec2(0.0)).rgb;\n"
      + "    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";

    /// <summary>A GUI twin has no handle table, and a stage reading the noise unit still compiles in it. Oracle: shaderc.</summary>
    private static void TwinNoise(Checker check, ExtenderLog log)
    {
        string? fs = GuiContent.TwinFs("vslit", "cx_sc_twinnoise", [], n => n == "cx_sc_twinnoise" ? TwinNoiseStage : null, log, out string why);
        check.Expect(fs != null, $"the GUI twin of a stage reading the noise unit is translated ({why})");
        if (fs != null) CheckWeighted(check, log, fs);
        if (fs != null) Block(check, log, "the noise-unit GUI twin", Text("cx_gui_v.glsl", log), fs, new Dictionary<string, uint>(StringComparer.Ordinal), []);
    }

    private static void CheckWeighted(Checker check, ExtenderLog log, string fs)
    {
        foreach (bool front in new[] { true, false })
        {
            VkProgramText? variant = RustHost.ProgWeighted(Text("cx_gui_v.glsl", log), fs, front, VulkanToolchain.ScalarBlocks);
            check.Expect(variant != null, "the model shader supports both weighted passes");
            if (variant != null) Block(check, log, front ? "model front" : "model accumulation",
                variant, []);
        }
    }

    private static void CheckViewIsolation(Checker check)
    {
        var first = NuiModelDoll.Claim();
        var second = NuiModelDoll.Claim();
        var previous = _s;
        try
        {
            check.Expect(first != null && second != null, "two preview slots are available");
            if (first == null || second == null) return;
            _s = new GuiVkState();
            NuiModelDoll.SetTarget(first, 71, 64, 64);
            NuiModelDoll.SetTarget(second, 72, 64, 64);
            _s.Views[first.Index] = new View { Tex = 71, Colour = new CX.Rhi.ImageId(1) };
            _s.Views[second.Index] = new View { Tex = 72, Colour = new CX.Rhi.ImageId(2) };
            check.Expect(ViewImage(71).Value == 1 && ViewImage(72).Value == 2, "views sample their own colour targets");
            NuiModelDoll.SetTarget(first, 0, 0, 0);
            check.Expect(ViewImage(71).IsNull, "an unclaimed texture cannot expose the last frame");
            NuiModelDoll.SetTarget(second, 71, 64, 64);
            check.Expect(ViewImage(71).IsNull, "a recycled name waits for its new target");
            _s.Views[second.Index].Tex = 71;
            check.Expect(ViewImage(71).Value == 2, "a recycled name resolves through its current owner");
        }
        finally
        {
            _s = previous;
            if (first != null) NuiModelDoll.Free(first);
            if (second != null) NuiModelDoll.Free(second);
        }
    }

    // Exercise the real translation and shaderc path without requiring any module assets.
    private static void ModelPair(Checker check, ExtenderLog log)
    {
        static string? Chain(string name) => name switch
        {
            "cx_test_mdl_v" => """
                #define SHADER_TYPE 1
                #define NORMAL_MAP 1
                #include "inc_standard"
                attribute vec4 vCustomColor;
                attribute vec2 vTcIn1;
                attribute vec2 vTcIn2;
                attribute vec2 vTcIn3;
                varying vec2 coverageUV;
                uniform float amplitude = 0.01;
                void main() {
                    ApplyStandardShader();
                    coverageUV = vTcIn1 + vTcIn2 * 0.5 + vTcIn3 * 0.25;
                    vPosView.x += amplitude * vCustomColor.r * sin(float(worldtimerTimeOfDay) * 0.001);
                    gl_Position = m_proj * vec4(vPosView, 1.0);
                }
                """,
            "cx_test_mdl_f" => """
                #define SHADER_TYPE 2
                #define NORMAL_MAP 1
                #include "inc_standard"
                #define SPECULAR_MAP 1
                #define ROUGHNESS_MAP 1
                uniform sampler2D texUnit9;
                varying vec2 coverageUV;
                void main() {
                    SetupStandardShaderInputs();
                    vec3 axis = SetupTSB()[0];
                    float along = dot(axis, lightAreaDiffuseDirection);
                    FragmentColor.rgb += lightAreaDiffuse * along * along;
                    FragmentColor.a = texture2D(texUnit9, coverageUV).b;
                    if (FragmentColor.a < 0.01) discard;
                    ApplyStandardShader();
                }
                """,
            _ => null,
        };
        string head = ShaderSource.Get("cx_model_v.glsl");
        ContentStage.Result vertex = ContentStage.ModelVertex("cx_test_mdl_v", "cx_test_mdl_f", Chain, head, log);
        check.Expect(vertex.Refused == null && vertex.Params.Length == 1, $"model vertex has one material lane ({vertex.Refused})");
        if (vertex.Refused != null) return;
        check.Expect(vertex.Outputs.Contains("coverageUV") && !vertex.Notes.Exists(n => n.Contains("vTcIn1", StringComparison.Ordinal)),
            "the opacity varying survives translation");
        check.Expect(head.Contains($"int(misc.x) & {GuiCapture.FlagUvSets}", StringComparison.Ordinal),
            "the model shader reads the secondary UV flag from its draw record");
        for (int set = 1; set <= 3; set++)
        {
            check.Expect(head.Contains($"layout(location = {10 + set}) in vec2 aUv{set};", StringComparison.Ordinal)
                && vertex.Host.Contains($"#define vTcIn{set} (cxModelHasUvs ? aUv{set} : vec2(0.0))", StringComparison.Ordinal),
                $"coordinate set {set} reads its arena input only when present");
        }
        string vs = VanillaShader.Finish(head.Replace("//$MODEL-VERTEX", vertex.Host, StringComparison.Ordinal), log, "model pair check");
        string? fs = GuiContent.TwinFs("cx_test_mdl_v", "cx_test_mdl_f", vertex.Params, Chain, log, out string why, vertex);
        check.Expect(fs != null, $"the paired fragment stage translates ({why})");
        if (fs != null) Block(check, log, "model view pair", vs, fs, new Dictionary<string, uint>(StringComparer.Ordinal), []);
    }

    /// <summary>The PLT icon window program's ten palette rows, each written where the shader reads it. Oracle: std140
    /// pads every element of an int array to 16 bytes, so <c>uRows[i]</c> sits 16 * i past the member; the rows are
    /// hand-written literals.</summary>
    private static void PltRows(Checker check, ExtenderLog log)
    {
        if (Block(check, log, "the PLT icon window", Vk460(TextRig.VertexText), Vk460(TextRig.FragmentText(UiDrawKind.IconPlt)),
                  new Dictionary<string, uint>(StringComparer.Ordinal) { ["uTex"] = 0, ["uPal"] = 1, ["uDepth"] = TextureSlots.HiliteDepth }, []) is not { } members) return;
        int at = Array.FindIndex(members, m => m.Name == "uRows");
        check.Expect(at >= 0, "the PLT icon window declares uRows as a loose member");
        if (at < 0) return;
        LooseMember rows = members[at];
        check.Expect(rows.Stride == 16, $"uRows steps 16 bytes per element (got {rows.Stride})");
        int[] want = [0, 1, 770, 771, 1025, 1026, 1283, 1284, 0, 0];
        byte[] block = new FixtureBlock(members, rows.Offset + 16 * 10).SetEach("uRows", want).Bytes;
        for (int i = 0; i < want.Length; i++)
        {
            int got = System.Runtime.InteropServices.MemoryMarshal.Read<int>(block.AsSpan(rows.Offset + 16 * i));
            check.Expect(got == want[i], $"uRows[{i}] holds row {want[i]} (got {got})");
        }
    }
}
