using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Every program of Rust's table (<c>cx_core::alloy::shader::program</c>) compiled and read back, with a server's
/// pairs and sky beside them.</summary>
internal static class ProgramTable
{
    /// <summary>A sky stage that samples its material's engine textures and the engine noise translates: units 3..9
    /// for <c>texUnit1..7</c>, 20..22 for <c>texUnit8..10</c>, and 15 for noise. Oracle: the hand-written fixture and
    /// units.</summary>
    private static void SkyMaterialUnits(Checker check)
    {
        const string Vs = "#version 460 core\nout vec2 vUV;\nvoid main() { vUV = vec2(0.0); gl_Position = vec4(0.0); }\n";
        const string Fs = "#version 460 core\nin vec2 vUV;\nout vec4 o;\nuniform sampler2D texUnit1;\nuniform sampler2D texUnit3;\n"
                        + "uniform sampler2D texUnit7;\nuniform sampler2D texUnit8;\nuniform sampler2D texUnit10;\nuniform sampler2D texUnitNoise;\n"
                        + "void main() { o = texture(texUnit1, vUV) + texture(texUnit3, vUV) + texture(texUnit7, vUV)"
                        + " + texture(texUnit8, vUV) + texture(texUnit10, vUV) + texture(texUnitNoise, vUV); }\n";
        VkProgramText t = RustHost.GlslPair(Vs, Fs, RustHost.ProgUnits(RustHost.ProgUnitsSky));
        check.Expect(t.Error == null, $"a sky stage's texUnit1..10 and texUnitNoise have units ({t.Error})");
        check.Expect(t.Opaques.Exists(o => o.Name == "texUnitNoise" && o.Binding == 15), "texUnitNoise sits on unit 15");
        check.Expect(t.Opaques.Exists(o => o.Name == "texUnit1" && o.Binding == 3) && t.Opaques.Exists(o => o.Name == "texUnit3" && o.Binding == 5)
                  && t.Opaques.Exists(o => o.Name == "texUnit7" && o.Binding == 9) && t.Opaques.Exists(o => o.Name == "texUnit8" && o.Binding == 20)
                  && t.Opaques.Exists(o => o.Name == "texUnit10" && o.Binding == 22),
            "texUnit1/3/7/8/10 sit on units 3, 5, 9, 20, 22");
    }

    /// <summary>The programs whose vertex stage takes the wash's pull, written out from the spec: those that draw a
    /// wash's colour or blended depth, and the highlight mask and glow occluder that test against its depth.</summary>
    private static readonly ProgId[] PulledIds = [ProgId.Fullbright, ProgId.Lit, ProgId.LitDeferred, ProgId.LitDeferredNoSun, ProgId.LitDeferredNoSoft, ProgId.LitBlended, ProgId.LitOitFoliage, ProgId.DepthFeat, ProgId.FullbrightGlow, ProgId.LitGlow, ProgId.HighlightMask, ProgId.GlowOcclude];

    /// <summary>Every program here, translated and compiled for Vulkan 1.3, its loose block reflected. Oracles:
    /// shaderc's verdict on each stage; the push block's offsets against the hand-written 0, 4 .. 28 its eight
    /// four-byte members take; the compiled block against the translator's member list; <see cref="PulledIds"/>.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ProgramTable.SelfCheck");
        SkyMaterialUnits(check);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the Vulkan pass builds its programs at its first frame"); return; }
        if (!ProgramChecks.Staged()) { check.Skip("the staged shaderc did not load"); return; }
        var counts = new List<string>();
        var frags = new Dictionary<ProgId, byte[]>();
        foreach (ProgId id in Enum.GetValues<ProgId>())
        {
            VkProgramText t = SlotPrograms.Text(id, log);
            var spirv = new Dictionary<ShaderStage, byte[]>();
            if (!ProgramChecks.Compiles(check, $"program {id}", t, spirv)) continue;
            frags[id] = spirv[ShaderStage.Fragment];
            bool pulled = Array.IndexOf(PulledIds, id) >= 0;
            check.Expect(t.Vs.Contains("cxPullMain();", StringComparison.Ordinal) == pulled,
                $"{id}'s vertex stage {(pulled ? "is" : "is not")} pulled toward the eye");
            counts.Add($"{id} {t.Loose.Count}");
            if (t.Loose.Count > 0)
            {
                string[] names = t.Loose.ConvertAll(l => l.Name).ToArray();
                // a stage that reads no member keeps no block at all; one that keeps it keeps every member, where both declare it
                int kept = 0;
                foreach (ShaderStage k in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                    if (RustHost.SpirvUniformBlock(spirv[k], 0, VulkanToolchain.UniformBase + UboSlots.Loose, names) is { } b)
                        kept += b.Members.Count == names.Length ? 1 : 0;
                check.Expect(kept > 0, $"{id}'s compiled loose block carries every one of the {names.Length} members the translator gathered");
            }
            if (RustHost.SpirvPushBlock(spirv[ShaderStage.Vertex], ProgramChecks.PushNames) is { } push)
            {
                int[] want = [0, 4, 8, 12, 16, 20, 24, 28];
                bool at = push.Members.Count == want.Length;
                for (int i = 0; at && i < want.Length; i++)
                    at = push.Members.TryGetValue(ProgramChecks.PushNames[i], out var m) && m.Offset == want[i] && m.Size == 4;
                check.Expect(at && push.Bytes == 32, $"{id}'s push block sits at 0, 4 .. 28, four bytes each, 32 in all");
            }
            else if (id < ProgId.Grass && id != ProgId.WaterFluid) check.Expect(false, $"{id}'s vertex stage declares the push block");
            // every set-0 binding a compiled stage decorates is one the host binds: a missing one is an unwritten
            // descriptor the device reads, which hangs it
            foreach (ShaderStage k in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in ProgramChecks.Bindings(spirv[k]))
                    check.Expect(t.Opaques.Exists(o => o.Set == 0 && ProgramChecks.Shifted(o) == bound),
                        $"{id}'s {k} declares set 0 binding {bound}, which no opaque the host binds names");
            foreach (VkOpaque a in t.Opaques)
                foreach (VkOpaque b in t.Opaques)
                    check.Expect(!(a.Set == b.Set && a.Binding == b.Binding && a.Kind == b.Kind && a.Type != b.Type),
                        $"{id}: {a.Name} ({a.Type}) and {b.Name} ({b.Type}) share binding {a.Binding} with different types");
        }
        foreach (ProgId plain in (ReadOnlySpan<ProgId>)[ProgId.Fullbright, ProgId.Lit])
        {
            // Given a colour program and its glow-layer twin
            // When both are compiled
            // Then the twin's fragment stage differs: its colour goes out in display space, not linear
            check.Expect(frags.TryGetValue(plain, out byte[]? a) && frags.TryGetValue(AlloyRenderer.VkGlowTwin(plain), out byte[]? g)
                         && !a.AsSpan().SequenceEqual(g), $"{AlloyRenderer.VkGlowTwin(plain)} compiles to a fragment stage of its own, apart from {plain}'s");
        }
        VkProgramText litBlended = SlotPrograms.Text(ProgId.LitBlended, log, embeddedOnly: true);
        int blAt = litBlended.Fs.IndexOf("#elif defined(CX_BLENDED_LIT)", StringComparison.Ordinal);
        int blEnd = blAt >= 0 ? litBlended.Fs.IndexOf("\n#else\n", blAt, StringComparison.Ordinal) : -1;
        string blWalk = blAt >= 0 && blEnd > blAt ? litBlended.Fs[blAt..blEnd] : "";
        int blFaceCut = blWalk.IndexOf("if (tWrap <= ndlCut && cxTransl <= 0.0 && slot != -2) continue;", StringComparison.Ordinal);
        int blGamma = blWalk.IndexOf("CxLightLinear(cs.rgb)", StringComparison.Ordinal);
        check.Expect(litBlended.Error == null
                     && litBlended.Fs.Contains("#define CX_BLENDED_LIT 1", StringComparison.Ordinal)
                     && litBlended.Fs.Contains("#define CX_NO_HOT 1", StringComparison.Ordinal)
                     && !litBlended.Fs.Contains("#define CX_GLOW_WRITE 1", StringComparison.Ordinal)
                     && !litBlended.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal)
                     && blWalk.Length > 0
                     && !blWalk.Contains("CxLightImportance(", StringComparison.Ordinal)
                     && blFaceCut >= 0 && blGamma > blFaceCut
                     && blWalk.Contains("if (wantSpec)", StringComparison.Ordinal),
            "LitBlended drops relMax pre-walk, culls back-facing lights before gamma decode, and gates bare-matte specular");
        // Given the tile lights the volume holds, whose records sit at and past uLightVolLive
        // When the blended walk runs
        // Then it steps over each before reading its record, and adds the volume's one sample to both sums instead
        int blSkip = blWalk.IndexOf("if (li >= volLive) continue;", StringComparison.Ordinal);
        check.Expect(litBlended.Fs.Contains($"layout(binding = {TextureSlots.LightVolBlended}) uniform sampler3D uLightVol;", StringComparison.Ordinal)
                     && blSkip >= 0 && blSkip < blWalk.IndexOf("vec4 pr = uLights[li * 2u];", StringComparison.Ordinal)
                     && blWalk.Contains("if (k == volAt0) k = volTo0;", StringComparison.Ordinal)
                     && blWalk.IndexOf("if (k >= n) break;", StringComparison.Ordinal) < blSkip
                     && blWalk.Contains("cxAmbWalk = cxAmbWalk * uDayDim + vol;", StringComparison.Ordinal)
                     && blWalk.Contains("return acc * uDayDim + vol;", StringComparison.Ordinal)
                     && litBlended.Opaques.Exists(o => o.Name == "uLightVol" && o.Binding == TextureSlots.LightVolBlended),
            "LitBlended reads the baked tile lights from the light volume on a unit of its own and steps over their records");
        VkProgramText litGlow = SlotPrograms.Text(ProgId.LitGlow, log, embeddedOnly: true);
        check.Expect(litGlow.Error == null
                     && litGlow.Fs.Contains("#define CX_BLENDED_LIT 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("#define CX_NO_HOT 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("#define CX_GLOW_WRITE 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("void CxGlowMain()", StringComparison.Ordinal)
                     && !litGlow.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitGlow uses the ultra-lean CX_GLOW_WRITE path without soft sun or hot-light loops");
        if (frags.TryGetValue(ProgId.LitGlow, out byte[]? glowSpv))
        {
            List<uint> glowBinds = ProgramChecks.Bindings(glowSpv);
            check.Expect(!glowBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.CubeUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + EnvProbe.ProbeUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.Ssao),
                "LitGlow SPIR-V drops local cube shadows, sun shadows, env probe, and SSAO bindings");
        }
        VkProgramText litFol = SlotPrograms.Text(ProgId.LitOitFoliage, log, embeddedOnly: true);
        check.Expect(litFol.Error == null
                     && litFol.Fs.Contains("#define CX_OIT_FOLIAGE 1", StringComparison.Ordinal)
                     && litFol.Fs.Contains("oFolAlbedo", StringComparison.Ordinal)
                     && litFol.Fs.Contains("oFolNormal", StringComparison.Ordinal)
                     && !litFol.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitOitFoliage compiles with CX_OIT_FOLIAGE and writes weighted foliage material targets");
        if (frags.TryGetValue(ProgId.LitOitFoliage, out byte[]? folSpv))
        {
            List<uint> folBinds = ProgramChecks.Bindings(folSpv);
            check.Expect(!folBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.CubeUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + EnvProbe.ProbeUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.Ssao)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SkyMap)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.LightVolBlended)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.VFog),
                "LitOitFoliage SPIR-V drops shadow, probe, SSAO, sky, light-volume, and volumetric-fog bindings");
        }
        VkProgramText litDefNoSun = SlotPrograms.Text(ProgId.LitDeferredNoSun, log, embeddedOnly: true);
        check.Expect(litDefNoSun.Error == null
                     && litDefNoSun.Fs.Contains("#define CX_DEFERRED 1", StringComparison.Ordinal)
                     && litDefNoSun.Fs.Contains("#define CX_GBUF_OUT 1", StringComparison.Ordinal)
                     && litDefNoSun.Fs.Contains("#define CX_DEFERRED_SUN 1", StringComparison.Ordinal)
                     && !litDefNoSun.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitDeferredNoSun compiles with CX_DEFERRED_SUN and strips CX_SUN_SOFT");
        if (frags.TryGetValue(ProgId.LitDeferredNoSun, out byte[]? noSunSpv))
        {
            List<uint> noSunBinds = ProgramChecks.Bindings(noSunSpv);
            check.Expect(!noSunBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunDynUnit)
                         && !noSunBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowRaw)
                         && !noSunBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowDynRaw),
                "LitDeferredNoSun SPIR-V drops dynamic sun shadow and raw PCSS cascade bindings");
        }
        VkProgramText litDefNoSoft = SlotPrograms.Text(ProgId.LitDeferredNoSoft, log, embeddedOnly: true);
        check.Expect(litDefNoSoft.Error == null
                     && litDefNoSoft.Fs.Contains("#define CX_DEFERRED 1", StringComparison.Ordinal)
                     && litDefNoSoft.Fs.Contains("#define CX_GBUF_OUT 1", StringComparison.Ordinal)
                     && !litDefNoSoft.Fs.Contains("#define CX_DEFERRED_SUN 1", StringComparison.Ordinal)
                     && !litDefNoSoft.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitDeferredNoSoft keeps inline sun/snow probe terms while stripping CX_SUN_SOFT");
        if (frags.TryGetValue(ProgId.LitDeferredNoSoft, out byte[]? noSoftSpv))
        {
            List<uint> noSoftBinds = ProgramChecks.Bindings(noSoftSpv);
            check.Expect(!noSoftBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowRaw)
                         && !noSoftBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowDynRaw),
                "LitDeferredNoSoft SPIR-V drops raw PCSS cascade bindings");
        }
        VkProgramText oitResolve = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotResolve);
        check.Expect(oitResolve.Error == null, $"program oit resolve translates cleanly ({oitResolve.Error})");
        ProgramChecks.Compiles(check, "program oit resolve", oitResolve);
        VkProgramText oitReact = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotReact);
        check.Expect(oitReact.Error == null, $"program oit resolve (reactive) translates cleanly ({oitReact.Error})");
        ProgramChecks.Compiles(check, "program oit resolve (reactive)", oitReact);
        string oitCsSrc = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotComposite, new ProgAt(16)).Cs;
        byte[]? oitCsSpv = VulkanToolchain.Compile(VkBackend.Translate(oitCsSrc), "vk oit resolve compute check",
                                                   ShaderStage.Compute, out string oitCsErr);
        check.Expect(oitCsSpv != null, $"cx_oitresolve_cs translates and compiles to SPIR-V ({oitCsErr})");
        ContentVariants(check);
        SkyVariants(check, log);
        VkProgramText splashCs = SlotPrograms.Text(RustHost.PassOwned, (uint)ProgOwned.SplashPre, default, live: true);
        check.Expect(splashCs.Error == null && splashCs.Loose.Exists(m => m.Name == "uWxViz"),
                     $"cx_splash_cs translates as a Vulkan compute stage with uWxViz ({splashCs.Error ?? "missing uWxViz"})");
        if (splashCs.Error == null)
        {
            byte[]? spv = VulkanToolchain.Compile(VkBackend.Translate(splashCs.Cs), "vk weather splash prepass check",
                                                  ShaderStage.Compute, out string err);
            check.Expect(spv != null, $"cx_splash_cs compiles to SPIR-V ({err})");
        }
        log.Info(check.Ok ? $"ProgramTable.SelfCheck: passed -- loose members {string.Join(", ", counts)}" : "ProgramTable.SelfCheck: FAILED");
    }

    /// <summary>A content pair with both halves its own compiles in all seven variants, and every vertex stage but the casters'
    /// is pulled. Oracles: shaderc; the table written here.</summary>
    private static void ContentVariants(Checker check)
    {
        VkProgramText[] made = HostedFixture.Pair("cx_fixvs", "cx_fixture", ContentStage.FixtureText);
        check.Expect(made.Length == 7, $"a pair with its own depth has a forward program and six twins, not {made.Length}");
        foreach ((ContentVariant v, bool pulled) in (ReadOnlySpan<(ContentVariant, bool)>)[(ContentVariant.Forward, true), (ContentVariant.Deferred, true),
                     (ContentVariant.Depth, true), (ContentVariant.Caster, false), (ContentVariant.CasterLayer, false),
                     (ContentVariant.Decal, true), (ContentVariant.DeferredNoSun, true)])
        {
            VkProgramText t = made[(int)v];
            if (!ProgramChecks.Compiles(check, $"program content fixture {v}", t)) continue;
            check.Expect(t.Vs.Contains("cxPullMain();", StringComparison.Ordinal) == pulled,
                $"the content {v} vertex stage {(pulled ? "is" : "is not")} pulled toward the eye");
        }

        // Regression guard: when a server's inc_target.shd defines ApplyTargetGroundHighlighting ahead of
        // cx_host_f, content programs (Forward, Deferred, Depth, CasterLayer) must still compile cleanly without
        // colliding with cx_content_f's ApplyTargetGroundHighlighting stub.
        const string ServerTarget = "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) { FragmentColor.rgb *= 1.0; }\n";
        check.Expect(TargetOverride.Adapter(ServerTarget, null) != null, "TargetOverride adapts a stock-signature inc_target.shd");
        VkProgramText under = HostedFixture.Pair("cx_fixvs", "cx_fixture", n => n == TargetOverride.Resref ? ServerTarget : ContentStage.FixtureText(n),
                                                 server: true)[(int)ContentVariant.Forward];
        check.Expect(under.Fs.Contains("FragmentColor.rgb *= 1.0;", StringComparison.Ordinal), "lit fragment stage carries the inc_target override region");
        ProgramChecks.Compiles(check, "program content fixture with server inc_target Forward", under);
    }

    /// <summary>Hosted sky pairs -- custom VS+FS, stock VS + custom FS, and a native HDR sky naming a <c>cx_image</c> --
    /// compile to valid SPIR-V, match custom varyings by location, bind <c>CxPass</c>/<c>CxEngine</c>/<c>CxLoose</c>, and keep
    /// all <c>cxSkyP*</c>/<c>cxSkyOn*</c> members in the compiled loose layout.</summary>
    private static void SkyVariants(Checker check, ExtenderLog log)
    {
        VkProgramText pairT = HostedFixture.Sky("cx_fixskyv", "cx_fixskyf", false, ContentStage.FixtureText, log);
        var spirv = new Dictionary<ShaderStage, byte[]>();
        if (ProgramChecks.Compiles(check, "program sky fixture (custom vs+fs)", pairT, spirv))
        {
            var mVs = System.Text.RegularExpressions.Regex.Match(pairT.Vs, @"layout\s*\(\s*location\s*=\s*(\d+)\s*\)[^;]*\bout\b[^;]*\bvSkyDir\b");
            var mFs = System.Text.RegularExpressions.Regex.Match(pairT.Fs, @"layout\s*\(\s*location\s*=\s*(\d+)\s*\)[^;]*\bin\b[^;]*\bvSkyDir\b");
            check.Expect(mVs.Success && mFs.Success && mVs.Groups[1].Value == mFs.Groups[1].Value,
                $"sky varying vSkyDir links at matching location (vs={mVs.Groups[1].Value}, fs={mFs.Groups[1].Value})");
            check.Expect(pairT.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Pass)
                      && pairT.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Engine)
                      && pairT.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Loose)
                      && pairT.Opaques.Exists(o => o.Name == "texUnit10" && o.Binding == 22)
                      && pairT.Opaques.Exists(o => o.Name == "texUnitNoise" && o.Binding == 15),
                "sky fixture binds CxPass, CxEngine, CxLoose, texUnit10(22) and texUnitNoise(15)");
            check.Expect(pairT.Loose.Exists(l => l.Name == "uSkyTexMask") && pairT.Loose.Exists(l => l.Name == "uSkyNoiseBound")
                      && pairT.Loose.Exists(l => l.Name == "cxSkyP0") && pairT.Loose.Exists(l => l.Name == "cxSkyOn0")
                      && pairT.Loose.Exists(l => l.Name == "cxSkyP1") && pairT.Loose.Exists(l => l.Name == "cxSkyOn1")
                      && !pairT.Loose.Exists(l => l.Name is "fSkyScale" or "vSkyTint"),
                "sky fixture maps .mtr params to cxSkyP*/cxSkyOn* with no stray parameter uniforms");
            check.Expect(ProgramChecks.Layout(pairT, spirv[ShaderStage.Vertex], spirv[ShaderStage.Fragment]) is { } lb
                      && lb.Reflected.ContainsKey("uSkyTexMask") && lb.Reflected.ContainsKey("cxSkyP0") && lb.Reflected.ContainsKey("cxSkyOn1"),
                "sky fixture loose block layout reflects uSkyTexMask and cxSkyP*/cxSkyOn*");
            foreach (ShaderStage sk in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in ProgramChecks.Bindings(spirv[sk]))
                    check.Expect(pairT.Opaques.Exists(o => o.Set == 0 && ProgramChecks.Shifted(o) == bound),
                        $"sky fixture {sk} binding {bound} exists in Opaques");
            // Oracle: the SPIR-V specification's NoContraction (42). A server's stage carries the mark, so its float
            // arithmetic does; the same stage without its mark carries none, and the vertex stage has no mark.
            byte[]? unmarked = VulkanToolchain.Compile(VkBackend.Translate(pairT.Fs.Replace(ProgramChecks.ExactPragma + "\n", "", StringComparison.Ordinal)),
                                                       "program sky fixture (as it regroups)", ShaderStage.Fragment, out string err);
            check.Expect(unmarked != null, $"the sky fixture compiles without its mark ({err})");
            if (unmarked != null)
            {
                int plain = ProgramChecks.Decorated(unmarked, ProgramChecks.DecorationNoContraction), exact = ProgramChecks.Decorated(spirv[ShaderStage.Fragment], ProgramChecks.DecorationNoContraction);
                check.Expect(plain == 0 && exact > 0 && !pairT.Vs.Contains(ProgramChecks.ExactPragma, StringComparison.Ordinal) && pairT.Fs.Contains(ProgramChecks.ExactPragma, StringComparison.Ordinal),
                    $"a server's sky stage compiles with exact arithmetic: {exact} NoContraction result(s), {plain} unmarked");
                check.Expect(spirv[ShaderStage.Fragment].Length == unmarked.Length + exact * 12,
                    "exact arithmetic adds its decorations and nothing else to the module");
            }
        }

        ProgramChecks.Compiles(check, "program sky fixture (stock vs)", HostedFixture.Sky("", "cx_fixskyf", false, ContentStage.FixtureText, log));

        const string NatShd = "#pragma cx_image uSkyLut tex2d 16 16 rgba16f\n"
                            + "layout(rgba16f) uniform writeonly image2D uSkyLut;\n"
                            + "void main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 1.0) + vec4(lightAreaDiffuse, 0.0); }\n";
        VkProgramText natT = HostedFixture.Sky("", "sc_nat_sky", true, n => n == "cx_sc_nat_sky" ? NatShd : null, log);
        var natSpv = new Dictionary<ShaderStage, byte[]>();
        if (ProgramChecks.Compiles(check, "program sky native fixture", natT, natSpv))
        {
            check.Expect(natT.Opaques.Exists(o => o.Name == "uSkyLut" && o.Kind == VkBindKind.StorageImage && o.Binding == 0)
                      && natT.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Pass),
                "native sky keeps its cx_image on the first storage image a draw has free and CxPass binding");
            foreach (ShaderStage sk in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in ProgramChecks.Bindings(natSpv[sk]))
                    check.Expect(natT.Opaques.Exists(o => o.Set == 0 && ProgramChecks.Shifted(o) == bound),
                        $"native sky fixture {sk} binding {bound} exists in Opaques");
        }
    }
}
