using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The colour and prepass programs on Vulkan, as the text GL compiles for them -- the same stage, the same
/// transforms, the same override and library swaps, sizing tokens and vanilla splices -- translated by
/// <see cref="VkGlsl"/>. Built without GL: Vulkan always takes the bindless path and the sky-visibility unit.</summary>
internal static class VkPrograms
{
    /// <summary>The programs the Vulkan passes draw through. Those past <see cref="Id.SkyDome"/> are not among
    /// <see cref="All"/>: each is optional, built at its own pass's first frame, and a refusal stands
    /// that pass down rather than failing the frame.</summary>
    internal enum Id
    {
        Fullbright, Lit, LitDeferred, LitBlended, LitOitFoliage, Depth, DepthKey, DepthFeat, FullbrightGlow, LitGlow, SkyDome, LitDeferredNoSun, LitDeferredNoSoft, Decal, Water, WaterFluid, FluidObs, HighlightMask, GlowOcclude, Motion, Grass,
        GrassBlade, GrassDepth, GrassBladeDepth, GrassMotion, GrassBladeMotion,
    }

    /// <summary>The effects' programs, numbered on from <see cref="Id"/> in Rust's table
    /// (<c>cx_core::alloy::shader::program</c>). <see cref="ContentLit"/> is no program: the lit pair ahead of its splice,
    /// which a content pair is made from.</summary>
    internal enum Effect
    {
        Halos = Id.GrassBladeMotion + 1, HighlightGlow, Beams, Particles, ParticleMotion, Rain, Snow, RainMesh, SnowMesh, Splashes, RainMotion,
        StormSky, StormBolts, AirParticles, AirRibbons, AirDustUp, FluidSplash, FluidUnderwater, ContentLit,
        CasterDepth, CasterMasked, LightmapBake, IdView,
    }

    internal static readonly Id[] All =
        [Id.Fullbright, Id.Lit, Id.LitDeferred, Id.LitBlended, Id.LitOitFoliage, Id.Depth, Id.DepthKey, Id.DepthFeat, Id.FullbrightGlow, Id.LitGlow, Id.SkyDome];

    /// <summary>The glow-layer twin of a colour program: the additive class draws through it into the 8-bit
    /// display-space layer.</summary>
    internal static Id Glow(Id id) => id == Id.Fullbright ? Id.FullbrightGlow : Id.LitGlow;

    /// <summary>The binding each sampler these stages declare without a <c>layout(binding)</c> takes -- the one
    /// table for them: a declaration it does not name is a translation error, not a silent unit 0.</summary>
    internal static readonly IReadOnlyDictionary<string, uint> Units = RustHost.ProgUnits(RustHost.ProgUnitsWorld);

    /// <summary><see cref="Units"/> plus the material units a hosted sky declares as <c>texUnit1</c> and up, on the
    /// material-map block from unit 1, where a content stage's <c>texUnit1</c> sits too, and the engine noise.</summary>
    internal static readonly IReadOnlyDictionary<string, uint> SkyUnits = RustHost.ProgUnits(RustHost.ProgUnitsSky);

    /// <summary>Program <paramref name="id"/>'s stages as GL would compile them: the overrides, the program's own edits, the
    /// splice and the sizes. <see cref="VkProgramText.Error"/> says why it has none.</summary>
    internal static VkProgramText Gl(Id id, ExtenderLog? log, bool embeddedOnly = false) => Gl((uint)id, log, embeddedOnly);

    /// <summary><see cref="Gl(Id, ExtenderLog?, bool)"/> for an effect's program.</summary>
    internal static VkProgramText Gl(Effect id, ExtenderLog? log, bool embeddedOnly = false) => Gl((uint)id, log, embeddedOnly);

    private static VkProgramText Gl(uint id, ExtenderLog? log, bool embeddedOnly)
    {
        VkProgramText gl = VkGlsl.ToProgramText(RustHost.ProgText(id, embeddedOnly, quiet: log == null, out bool fellBack));
        if (fellBack)
            AlloyRenderer.NotePassShaderFallback(id == (uint)Effect.Halos ? "halos"
                : (Id)id is Id.GrassBlade or Id.GrassBladeDepth or Id.GrassBladeMotion ? "GrassField Vulkan Blades" : "GrassField Vulkan Cards");
        return gl;
    }

    /// <summary>The text <see cref="Gl(Id, ExtenderLog?, bool)"/> gave for <paramref name="id"/>, translated for Vulkan; one
    /// with an error stands as it is.</summary>
    internal static VkProgramText Vulkan(Id id, VkProgramText gl) => Vulkan((uint)id, gl);

    /// <summary><see cref="Vulkan(Id, VkProgramText)"/> for an effect's program.</summary>
    internal static VkProgramText Vulkan(Effect id, VkProgramText gl) => Vulkan((uint)id, gl);

    private static VkProgramText Vulkan(uint id, VkProgramText gl)
        => gl.Error != null ? gl
         : VkGlsl.ToProgramText(RustHost.ProgTranslate(id, gl.Ts, gl.Ts.Length > 0 ? gl.Ms : gl.Vs, gl.Fs, VkGlsl.ScalarBlocks));

    /// <summary>An effect's program translated for Vulkan.</summary>
    internal static VkProgramText Text(Effect id, ExtenderLog? log, bool embeddedOnly = false) => Vulkan(id, Gl(id, log, embeddedOnly));

    /// <summary>The program translated for Vulkan; <see cref="VkProgramText.Error"/> says why not.</summary>
    internal static VkProgramText Text(Id id, ExtenderLog? log, bool embeddedOnly = false) => Vulkan(id, Gl(id, log, embeddedOnly));

    /// <summary>Content pair <paramref name="feat"/>'s <paramref name="v"/> program translated for Vulkan, from the text
    /// its GL program compiled (library swaps, then the hosted splice); null when that variant is not built on GL.</summary>
    internal static VkProgramText? ContentText(int feat, ContentVariant v, int nativeVs, int nativeFs, ExtenderLog? log)
    {
        if (ContentPrograms.SplicedTexts(feat, v) is { } spliced)
        {
            VkProgramText translated = ContentTranslateSpliced(spliced.Vs, spliced.Fs, v, nativeVs, nativeFs, out bool unitFailed);
            if (unitFailed && translated.Error != null)
            {
                StageResources.Fail(nativeVs, translated.Error, log);
                StageResources.Fail(nativeFs, translated.Error, log);
            }
            return translated;
        }
        if (ContentPrograms.Texts(feat, v) is not { } t) return null;
        return ContentTranslate(t.Vs, t.Fs, v, nativeVs, nativeFs, $"VkPrograms content {feat} {v}", log);
    }

    /// <summary>Translate already-spliced and token-expanded content texts for Vulkan. Thread-safe: performs no
    /// engine I/O, logging, or <see cref="StageResources.Fail"/> mutation; sets <paramref name="stageUnitFailed"/>
    /// when a native stage's image/sampler budget failed so the main thread can stand it down.</summary>
    internal static VkProgramText ContentTranslateSpliced(string vs, string fs, ContentVariant v, int nativeVs, int nativeFs, out bool stageUnitFailed)
    {
        stageUnitFailed = false;
        if (StageResources.VkUnits(Units, vs + "\n" + fs, nativeVs, nativeFs, StageResources.DrawImgUnits, out string why) is not { } units)
        {
            stageUnitFailed = true;
            return new VkProgramText { Error = why };
        }
        // a caster twin draws into a shadow map, which keeps GL's window depth
        return !Pulled(v) ? VkGlsl.Translate(vs, fs, units, exact: true)
                          : WorldDepth.Translate(vs, fs, units, pull: true, exact: true);
    }

    /// <summary>The line that has a stage compiled with exact float arithmetic: every float operation's result is
    /// decorated <c>NoContraction</c>, so the driver evaluates it as written. <c>cx_core</c>'s <c>EXACT_PRAGMA</c>
    /// marks a fragment stage translated as <c>exact</c> with it; the toolchain reads it out of the source it compiles.
    /// A server's stage is written against the engine's GL compile, which evaluates an expression as written; a Vulkan
    /// driver regroups one, and a lattice hash then gives the corner two noise cells share two values -- flat panes with
    /// hard edges where the noise was smooth. The vertex stage stays as it was: its position has to match the depth
    /// twin's.</summary>
    internal const string ExactPragma = "#pragma cx_exact_arithmetic";

    /// <summary>A content pair's <paramref name="v"/> texts, as <see cref="ContentPrograms"/> spliced them, through the
    /// library swaps and the hosted splice and translated for Vulkan: a caster twin keeps GL's depth, the rest are pulled.</summary>
    internal static VkProgramText ContentTranslate(string rawVs, string rawFs, ContentVariant v, int nativeVs, int nativeFs, string what, ExtenderLog? log)
    {
        string vs = VanillaShader.Finish(ShaderSource.Lib(rawVs, log, what), log, what, true), fs = VanillaShader.Finish(ShaderSource.Lib(rawFs, log, what), log, what, true);
        if (StageResources.VkUnits(Units, vs + "\n" + fs, nativeVs, nativeFs, StageResources.DrawImgUnits, out string why) is not { } units)
        {
            StageResources.Fail(nativeVs, why, log);
            StageResources.Fail(nativeFs, why, log);
            return new VkProgramText { Error = why };
        }
        // a caster twin draws into a shadow map, which keeps GL's window depth
        return !Pulled(v) ? VkGlsl.Translate(vs, fs, units, exact: true)
                          : WorldDepth.Translate(vs, fs, units, pull: true, exact: true);
    }

    /// <summary>Does a content pair's <paramref name="v"/> program draw wash batches? Every variant but the casters, as
    /// the table in Rust says for Alloy's own: the depth twin draws the highlight mask too.</summary>
    internal static bool Pulled(ContentVariant v) => v is not (ContentVariant.Caster or ContentVariant.CasterLayer);

    /// <summary>A hosted sky's two stages as GL would compile them, the binding of every sampler they declare without one, the
    /// <c>.mtr</c> parameters they read, and why there is no program of them.</summary>
    internal sealed record SkyPairText(string Vs, string Fs, IReadOnlyDictionary<string, uint> Units, ContentStage.Param[] Params, string? Error);

    /// <summary>The hosted sky's program for content pair (<paramref name="vs"/>/<paramref name="fs"/>), made
    /// for Vulkan from the same text <see cref="SkyStage"/> builds (native stages under <c>CX_NATIVE</c> with their Vulkan
    /// images assigned non-colliding units). Null when either content stage is missing; says so in
    /// <see cref="SkyPairText.Error"/> when a stage or the unit budget refused it.</summary>
    internal static SkyPairText? SkyPair(string vs, string fs, bool nativeVs, bool nativeFs, int stageVs, int stageFs, ExtenderLog? log)
    {
        if (!SkyStage.Texts(vs, fs, nativeVs, nativeFs, out var pair, out _)) return null;
        string hostVs = vs.Length == 0 ? "" : nativeVs ? StageResources.Prefix + vs : vs;
        string hostFs = fs.Length == 0 ? "" : nativeFs ? StageResources.Prefix + fs : fs;
        string label = hostVs.Length > 0 ? $"{hostVs}/{(hostFs.Length > 0 ? hostFs : "stock")}" : hostFs;
        string what = $"VkPrograms sky {label}";
        string finalVs = VanillaShader.Finish(ShaderSource.Lib(pair.Vs, log, what), log, what, true);
        string finalFs = VanillaShader.Finish(ShaderSource.Lib(pair.Fs, log, what), log, what, true);
        ContentStage.Result? vr = hostVs.Length > 0 ? ContentStage.LastSky(false, hostVs, hostFs) : null;
        ContentStage.Result? fr = hostFs.Length > 0 ? ContentStage.LastSky(true, hostVs, hostFs) : null;
        if (vr?.Refused != null || fr?.Refused != null)
            return new SkyPairText(finalVs, finalFs, SkyUnits, [], vr?.Refused ?? fr?.Refused);
        ContentStage.Param[] skyParams = (fr ?? vr)?.Params ?? [];
        IReadOnlyDictionary<string, uint> units = SkyUnits;
        int sa = nativeVs && stageVs >= 0 ? stageVs : (nativeFs ? stageFs : -1);
        int sb = nativeVs && stageVs >= 0 && nativeFs && stageFs >= 0 ? stageFs : -1;
        if (sa >= 0)
        {
            if (StageResources.VkUnits(units, finalVs + "\n" + finalFs, sa, sb, StageResources.DrawImgUnits, out string why) is not { } u)
                return new SkyPairText(finalVs, finalFs, units, skyParams, why);
            units = u;
        }
        return new SkyPairText(finalVs, finalFs, units, skyParams, null);
    }

    /// <summary><see cref="SkyPair"/> translated for Vulkan.</summary>
    internal static VkProgramText? SkyText(string vs, string fs, bool nativeVs, bool nativeFs, int stageVs, int stageFs, ExtenderLog? log)
        => SkyPair(vs, fs, nativeVs, nativeFs, stageVs, stageFs, log) is not { } p ? null
         : p.Error != null ? new VkProgramText { Error = p.Error } : WorldDepth.Translate(p.Vs, p.Fs, p.Units, exact: true);

    /// <summary>The lit pair a content pair is spliced from on Vulkan: the text GL's lit build compiles, ahead of its
    /// splice.</summary>
    internal static (string Vs, string Fs) LitPair(ExtenderLog? log)
    {
        VkProgramText t = Gl(Effect.ContentLit, log);
        return (t.Vs, t.Fs);
    }

    // One entry owned by the content registry. Always resolve overrides first, including absent,
    // recently edited, and nested libraries. Only identical resolved text may reuse validation and
    // the bindless rewrite. No per-material facts, parameters or translated variants are shared.
    internal sealed record CheckedLit(string EmbeddedVs, string EmbeddedFs, string Vs, string Fs, string BoundFs);

    internal static (string Vs, string Fs) ReuseLitPair(ExtenderLog? log, ref CheckedLit? previous)
    {
        string embV = ShaderStages.Source(AlloyRenderer.ShdLitVs);
        string embF = ShaderStages.Source(AlloyRenderer.ShdLitFs);
        const string What = "VkPrograms content lit pair";
        (string? ov, string? of, bool staged) = RustHost.ShdPair(AlloyRenderer.ShdLitVs, embV, AlloyRenderer.ShdLitFs, embF,
                                                                 What, quiet: log == null, check: false);
        string v = ov ?? embV, f = of ?? embF;
        bool stock = !staged;
        if (stock && previous is { } hit && ReferenceEquals(embV, hit.EmbeddedVs) && ReferenceEquals(embF, hit.EmbeddedFs)
            && v == hit.Vs && f == hit.Fs)
            return (hit.Vs, hit.BoundFs);

        previous = null;
        if (!RustHost.ShdBlocksSafe(embV, v) || !RustHost.ShdBlocksSafe(embF, f))
        {
            log?.Info($"{What}: an override .shd reads a uniform block's terms outside the block -- building the embedded default");
            return (embV, AlloyRenderer.BindlessFs(embV, embF));
        }
        if (!stock) return (v, f);
        string bound = AlloyRenderer.BindlessFs(v, f);
        if (v.Length + f.Length <= 1024 * 1024) previous = new(embV, embF, v, f, bound);
        return (v, bound);
    }

    /// <summary>Run the vanilla splice over a content pair's spliced texts and return the expanded halves so
    /// every variant reuses them without re-running <see cref="ShaderSource.Lib"/> or <see cref="VanillaShader.Splice"/>.</summary>
    internal static (string Vs, string Fs) Splice(string vs, string fs, ExtenderLog? log, string what)
        => (VanillaShader.Finish(ShaderSource.Lib(vs, log, what), log, what, true),
            VanillaShader.Finish(ShaderSource.Lib(fs, log, what), log, what, true));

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
        VkProgramText t = VkGlsl.Translate(Vs, Fs, SkyUnits);
        check.Expect(t.Error == null, $"a sky stage's texUnit1..10 and texUnitNoise have units ({t.Error})");
        check.Expect(t.Opaques.Exists(o => o.Name == "texUnitNoise" && o.Binding == 15), "texUnitNoise sits on unit 15");
        check.Expect(t.Opaques.Exists(o => o.Name == "texUnit1" && o.Binding == 3) && t.Opaques.Exists(o => o.Name == "texUnit3" && o.Binding == 5)
                  && t.Opaques.Exists(o => o.Name == "texUnit7" && o.Binding == 9) && t.Opaques.Exists(o => o.Name == "texUnit8" && o.Binding == 20)
                  && t.Opaques.Exists(o => o.Name == "texUnit10" && o.Binding == 22),
            "texUnit1/3/7/8/10 sit on units 3, 5, 9, 20, 22");
    }

    /// <summary>The programs whose vertex stage takes the wash's pull, written out from the spec: those that draw a
    /// wash's colour or blended depth, and the highlight mask and glow occluder that test against its depth.</summary>
    private static readonly Id[] PulledIds = [Id.Fullbright, Id.Lit, Id.LitDeferred, Id.LitDeferredNoSun, Id.LitDeferredNoSoft, Id.LitBlended, Id.LitOitFoliage, Id.DepthFeat, Id.FullbrightGlow, Id.LitGlow, Id.HighlightMask, Id.GlowOcclude];

    /// <summary>Every program here, translated and compiled for Vulkan 1.3, its loose block reflected. Oracles:
    /// shaderc's verdict on each stage; the push block's offsets against the hand-written 0, 4 .. 28 its eight
    /// four-byte members take; the compiled block against the translator's member list; <see cref="PulledIds"/>.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkPrograms.SelfCheck");
        SkyMaterialUnits(check);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the Vulkan pass builds its programs at its first frame"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }
        var counts = new List<string>();
        var frags = new Dictionary<Id, byte[]>();
        foreach (Id id in Enum.GetValues<Id>())
        {
            VkProgramText t = Text(id, log);
            var spirv = new Dictionary<ShaderStage, byte[]>();
            if (!VkGlsl.Compiles(check, $"VkPrograms {id}", t, spirv)) continue;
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
                    if (VkSpirv.Block(spirv[k], 0, VulkanToolchain.UniformBase + VkGlsl.LooseBinding, names) is { } b)
                        kept += b.Members.Count == names.Length ? 1 : 0;
                check.Expect(kept > 0, $"{id}'s compiled loose block carries every one of the {names.Length} members the translator gathered");
            }
            if (VkSpirv.Push(spirv[ShaderStage.Vertex], Array.ConvertAll(VkGlsl.Push, p => p.Name)) is { } push)
            {
                int[] want = [0, 4, 8, 12, 16, 20, 24, 28];
                bool at = push.Members.Count == want.Length;
                for (int i = 0; at && i < want.Length; i++)
                    at = push.Members.TryGetValue(VkGlsl.Push[i].Name, out var m) && m.Offset == want[i] && m.Size == 4;
                check.Expect(at && push.Bytes == 32, $"{id}'s push block sits at 0, 4 .. 28, four bytes each, 32 in all");
            }
            else if (id < Id.Grass && id != Id.WaterFluid) check.Expect(false, $"{id}'s vertex stage declares the push block");
            // every set-0 binding a compiled stage decorates is one the host binds: a missing one is an unwritten
            // descriptor the device reads, which hangs it
            foreach (ShaderStage k in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in Bindings(spirv[k]))
                    check.Expect(t.Opaques.Exists(o => o.Set == 0 && Shifted(o) == bound),
                        $"{id}'s {k} declares set 0 binding {bound}, which no opaque the host binds names");
            foreach (VkOpaque a in t.Opaques)
                foreach (VkOpaque b in t.Opaques)
                    check.Expect(!(a.Set == b.Set && a.Binding == b.Binding && a.Kind == b.Kind && a.Type != b.Type),
                        $"{id}: {a.Name} ({a.Type}) and {b.Name} ({b.Type}) share binding {a.Binding} with different types");
        }
        foreach (Id plain in (ReadOnlySpan<Id>)[Id.Fullbright, Id.Lit])
        {
            // Given a colour program and its glow-layer twin
            // When both are compiled
            // Then the twin's fragment stage differs: its colour goes out in display space, not linear
            check.Expect(frags.TryGetValue(plain, out byte[]? a) && frags.TryGetValue(Glow(plain), out byte[]? g)
                         && !a.AsSpan().SequenceEqual(g), $"{Glow(plain)} compiles to a fragment stage of its own, apart from {plain}'s");
        }
        VkProgramText litBlended = Text(Id.LitBlended, log, embeddedOnly: true);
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
        VkProgramText litGlow = Text(Id.LitGlow, log, embeddedOnly: true);
        check.Expect(litGlow.Error == null
                     && litGlow.Fs.Contains("#define CX_BLENDED_LIT 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("#define CX_NO_HOT 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("#define CX_GLOW_WRITE 1", StringComparison.Ordinal)
                     && litGlow.Fs.Contains("void CxGlowMain()", StringComparison.Ordinal)
                     && !litGlow.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitGlow uses the ultra-lean CX_GLOW_WRITE path without soft sun or hot-light loops");
        if (frags.TryGetValue(Id.LitGlow, out byte[]? glowSpv))
        {
            List<uint> glowBinds = Bindings(glowSpv);
            check.Expect(!glowBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.CubeUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + EnvProbe.ProbeUnit)
                         && !glowBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.Ssao),
                "LitGlow SPIR-V drops local cube shadows, sun shadows, env probe, and SSAO bindings");
        }
        VkProgramText litFol = Text(Id.LitOitFoliage, log, embeddedOnly: true);
        check.Expect(litFol.Error == null
                     && litFol.Fs.Contains("#define CX_OIT_FOLIAGE 1", StringComparison.Ordinal)
                     && litFol.Fs.Contains("oFolAlbedo", StringComparison.Ordinal)
                     && litFol.Fs.Contains("oFolNormal", StringComparison.Ordinal)
                     && !litFol.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitOitFoliage compiles with CX_OIT_FOLIAGE and writes weighted foliage material targets");
        if (frags.TryGetValue(Id.LitOitFoliage, out byte[]? folSpv))
        {
            List<uint> folBinds = Bindings(folSpv);
            check.Expect(!folBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.CubeUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + EnvProbe.ProbeUnit)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.Ssao)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SkyMap)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.LightVolBlended)
                         && !folBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.VFog),
                "LitOitFoliage SPIR-V drops shadow, probe, SSAO, sky, light-volume, and volumetric-fog bindings");
        }
        VkProgramText litDefNoSun = Text(Id.LitDeferredNoSun, log, embeddedOnly: true);
        check.Expect(litDefNoSun.Error == null
                     && litDefNoSun.Fs.Contains("#define CX_DEFERRED 1", StringComparison.Ordinal)
                     && litDefNoSun.Fs.Contains("#define CX_GBUF_OUT 1", StringComparison.Ordinal)
                     && litDefNoSun.Fs.Contains("#define CX_DEFERRED_SUN 1", StringComparison.Ordinal)
                     && !litDefNoSun.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitDeferredNoSun compiles with CX_DEFERRED_SUN and strips CX_SUN_SOFT");
        if (frags.TryGetValue(Id.LitDeferredNoSun, out byte[]? noSunSpv))
        {
            List<uint> noSunBinds = Bindings(noSunSpv);
            check.Expect(!noSunBinds.Contains(VulkanToolchain.SampledBase + AlloyRenderer.SunDynUnit)
                         && !noSunBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowRaw)
                         && !noSunBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowDynRaw),
                "LitDeferredNoSun SPIR-V drops dynamic sun shadow and raw PCSS cascade bindings");
        }
        VkProgramText litDefNoSoft = Text(Id.LitDeferredNoSoft, log, embeddedOnly: true);
        check.Expect(litDefNoSoft.Error == null
                     && litDefNoSoft.Fs.Contains("#define CX_DEFERRED 1", StringComparison.Ordinal)
                     && litDefNoSoft.Fs.Contains("#define CX_GBUF_OUT 1", StringComparison.Ordinal)
                     && !litDefNoSoft.Fs.Contains("#define CX_DEFERRED_SUN 1", StringComparison.Ordinal)
                     && !litDefNoSoft.Fs.Contains(Programs.SunSoftDefine, StringComparison.Ordinal),
            "LitDeferredNoSoft keeps inline sun/snow probe terms while stripping CX_SUN_SOFT");
        if (frags.TryGetValue(Id.LitDeferredNoSoft, out byte[]? noSoftSpv))
        {
            List<uint> noSoftBinds = Bindings(noSoftSpv);
            check.Expect(!noSoftBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowRaw)
                         && !noSoftBinds.Contains(VulkanToolchain.SampledBase + TextureSlots.SunShadowDynRaw),
                "LitDeferredNoSoft SPIR-V drops raw PCSS cascade bindings");
        }
        VkProgramText oitResolve = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotResolve);
        check.Expect(oitResolve.Error == null, $"VkPrograms oit resolve translates cleanly ({oitResolve.Error})");
        VkGlsl.Compiles(check, "VkPrograms oit resolve", oitResolve);
        VkProgramText oitReact = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotReact);
        check.Expect(oitReact.Error == null, $"VkPrograms oit resolve (reactive) translates cleanly ({oitReact.Error})");
        VkGlsl.Compiles(check, "VkPrograms oit resolve (reactive)", oitReact);
        string oitCsSrc = SlotPrograms.Text(RustHost.PassOit, RustHost.OitSlotComposite, new ProgAt(16)).Cs;
        byte[]? oitCsSpv = VulkanToolchain.Compile(VkBackend.Translate(oitCsSrc), "vk oit resolve compute check",
                                                   ShaderStage.Compute, out string oitCsErr);
        check.Expect(oitCsSpv != null, $"cx_oitresolve_cs translates and compiles to SPIR-V ({oitCsErr})");
        ContentVariants(check, log);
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
        log.Info(check.Ok ? $"VkPrograms.SelfCheck: passed -- loose members {string.Join(", ", counts)}" : "VkPrograms.SelfCheck: FAILED");
    }

    /// <summary>A content pair with both halves its own, spliced from the lit pair as the pair build splices it, compiles
    /// in all five variants, and every vertex stage but the casters' is pulled. Oracles: shaderc; the table written here.</summary>
    private static void ContentVariants(Checker check, ExtenderLog log)
    {
        (string litVs, string litFs) = LitPair(log);
        string? vs = ContentPrograms.WithRegion(litVs, ContentPrograms.VsLib, VanillaShader.ContentVsMark, "cx_fixvs", "cx_fixture", ContentPrograms.VsStub);
        string? fs = ContentPrograms.WithRegion(litFs, ContentPrograms.FsLib, VanillaShader.ContentMark, "cx_fixture", "cx_fixvs", ContentPrograms.RegionStub);
        check.Expect(vs != null && fs != null, "the lit pair carries both content regions");
        if (vs == null || fs == null) return;
        vs = ShaderStages.AfterVersion(vs, AlloyRenderer.BindlessPrologue);
        var variants = new List<(ContentVariant V, bool Pulled, string Vs, string Fs)> { (ContentVariant.Forward, true, vs, fs) };
        foreach (var (_, tv, tf, slot) in ContentPrograms.Twins(vs, fs, forwardOnly: false, ownDepth: true))
            variants.Add(slot switch
            {
                1 => (ContentVariant.Deferred, true, tv, tf),
                2 => (ContentVariant.Depth, true, tv, tf),
                3 => (ContentVariant.Caster, false, tv, tf),
                _ => (ContentVariant.CasterLayer, false, tv, tf),
            });
        check.Expect(variants.Count == 5, $"a pair with its own depth has a forward program and four twins, not {variants.Count}");
        foreach ((ContentVariant v, bool pulled, string cvs, string cfs) in variants)
        {
            VkProgramText t = ContentTranslate(cvs, cfs, v, -1, -1, $"VkPrograms content fixture {v}", log);
            if (!VkGlsl.Compiles(check, $"VkPrograms content fixture {v}", t)) continue;
            check.Expect(t.Vs.Contains("cxPullMain();", StringComparison.Ordinal) == pulled,
                $"the content {v} vertex stage {(pulled ? "is" : "is not")} pulled toward the eye");
        }

        // Regression guard: when a server's inc_target.shd defines ApplyTargetGroundHighlighting ahead of
        // cx_host_f, content programs (Forward, Deferred, Depth, CasterLayer) must still compile cleanly without
        // colliding with cx_content_f's ApplyTargetGroundHighlighting stub.
        const string ServerTarget = "void ApplyTargetGroundHighlighting(inout vec4 FragmentColor) { FragmentColor.rgb *= 1.0; }\n";
        string? adapter = TargetOverride.Adapter(ServerTarget, null);
        check.Expect(adapter != null, "TargetOverride adapts a stock-signature inc_target.shd");
        if (adapter != null)
        {
            string splicedFs = fs;
            int ovAt = splicedFs.IndexOf(VanillaShader.Override + TargetOverride.Resref, StringComparison.Ordinal);
            int ovEnd = ovAt < 0 ? -1 : splicedFs.IndexOf("// $VANILLA-END", ovAt, StringComparison.Ordinal);
            check.Expect(ovAt >= 0 && ovEnd > ovAt, "lit fragment stage carries the inc_target override region");
            if (ovAt >= 0 && ovEnd > ovAt)
            {
                int ovEol = splicedFs.IndexOf('\n', ovAt);
                splicedFs = splicedFs[..(ovEol + 1)] + ServerTarget + adapter + splicedFs[ovEnd..];
                VkProgramText fwdWithTarget = ContentTranslate(vs, splicedFs, ContentVariant.Forward, -1, -1,
                                                               "VkPrograms content fixture with inc_target Forward", log);
                VkGlsl.Compiles(check, "VkPrograms content fixture with server inc_target Forward", fwdWithTarget);
            }
        }
    }

    /// <summary>Hosted sky pairs -- custom VS+FS, stock VS + custom FS, and a native HDR sky naming a
    /// <c>cx_image</c> -- translate through <see cref="ContentStage"/>, compile to valid SPIR-V, match custom
    /// varyings by location, bind <c>CxPass</c>/<c>CxEngine</c>/<c>CxLoose</c>, and keep all <c>cxSkyP*</c>/<c>cxSkyOn*</c>
    /// members in the compiled loose layout.</summary>
    private static void SkyVariants(Checker check, ExtenderLog log)
    {
        string litVs = ShaderStages.Source(AlloyRenderer.ShdLitVs);
        string? skyVsHost = ContentPrograms.WithRegion(litVs, ContentPrograms.VsLib, VanillaShader.SkyVsMark,
                                                       "cx_fixskyv", "cx_fixskyf", ContentPrograms.VsStub);
        string skyFsBase = ShaderStages.Source(SkyStage.ShdFs);
        int fsMark = skyFsBase.IndexOf("// $VANILLA-MAIN $SKYFS$", StringComparison.Ordinal);
        check.Expect(skyVsHost != null && fsMark >= 0, "cx_ownlit_vs and cx_sky_fs carry sky host brackets");
        if (skyVsHost == null || fsMark < 0) return;

        int vsAt = skyVsHost.IndexOf(VanillaShader.SkyVsMark, StringComparison.Ordinal);
        int vsEnd = skyVsHost.IndexOf("// $VANILLA-END", vsAt, StringComparison.Ordinal);
        string skyAhead = skyFsBase[..fsMark];
        int fsEnd = skyFsBase.IndexOf("// $VANILLA-END", fsMark, StringComparison.Ordinal);
        ContentStage.Result vr = ContentStage.Translate("cx_fixskyv", false, ContentStage.FixtureText, AlloyRenderer.ContentEnvVs,
                                                        "", skyVsHost[..vsAt], 8193, 37, partner: "cx_fixskyf", sky: true);
        ContentStage.Result fr = ContentStage.Translate("cx_fixskyf", true, ContentStage.FixtureText, AlloyRenderer.SkyEnvFs,
                                                        "", skyAhead, 8193, 37, vr.Refused == null ? vr : null, "cx_fixskyv", sky: true);
        check.Expect(vr.Refused == null && fr.Refused == null, $"sky fixture translation failed: {vr.Refused ?? fr.Refused}");
        if (vr.Refused != null || fr.Refused != null) return;

        string fullVs = ShaderStages.AfterVersion(
            string.Concat(skyVsHost.AsSpan(0, vsAt), VanillaShader.SkyVsMark + "cx_fixskyv cx_fixskyf\n", vr.Host, skyVsHost.AsSpan(vsEnd)),
            AlloyRenderer.BindlessPrologue);
        string fullFs = string.Concat(skyAhead, VanillaShader.SkyMark + "cx_fixskyf cx_fixskyv\n", fr.Host, skyFsBase.AsSpan(fsEnd));
        string pairVs = RustHost.ShdTokens(ShaderSource.Lib(fullVs, log, "VkPrograms sky pair"));
        string pairFs = RustHost.ShdTokens(ShaderSource.Lib(fullFs, log, "VkPrograms sky pair"));
        VkProgramText pairT = WorldDepth.Translate(pairVs, pairFs, SkyUnits);
        var spirv = new Dictionary<ShaderStage, byte[]>();
        if (VkGlsl.Compiles(check, "VkPrograms sky fixture (custom vs+fs)", pairT, spirv))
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
            check.Expect(LooseBlock.Layout(pairT, spirv[ShaderStage.Vertex], spirv[ShaderStage.Fragment]) is { } lb
                      && lb.Reflected.ContainsKey("uSkyTexMask") && lb.Reflected.ContainsKey("cxSkyP0") && lb.Reflected.ContainsKey("cxSkyOn1"),
                "sky fixture loose block layout reflects uSkyTexMask and cxSkyP*/cxSkyOn*");
            foreach (ShaderStage sk in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in Bindings(spirv[sk]))
                    check.Expect(pairT.Opaques.Exists(o => o.Set == 0 && Shifted(o) == bound),
                        $"sky fixture {sk} binding {bound} exists in Opaques");
            // Oracle: the SPIR-V specification's NoContraction (42). The fixture's stage as translated carries none;
            // marked as a server's stage is, its float arithmetic carries it and the vertex stage is untouched.
            int plain = Decorated(spirv[ShaderStage.Fragment], DecorationNoContraction);
            VkProgramText marked = WorldDepth.Translate(pairVs, pairFs, SkyUnits, exact: true);
            var exactSpv = new Dictionary<ShaderStage, byte[]>();
            if (VkGlsl.Compiles(check, "VkPrograms sky fixture (exact arithmetic)", marked, exactSpv))
            {
                int exact = Decorated(exactSpv[ShaderStage.Fragment], DecorationNoContraction);
                check.Expect(plain == 0 && exact > 0 && marked.Vs == pairT.Vs && marked.Fs.Contains(ExactPragma, StringComparison.Ordinal),
                    $"a server's sky stage compiles with exact arithmetic: {exact} NoContraction result(s), {plain} unmarked");
                check.Expect(exactSpv[ShaderStage.Fragment].Length == spirv[ShaderStage.Fragment].Length + exact * 12,
                    "exact arithmetic adds its decorations and nothing else to the module");
            }
        }

        ContentStage.Result stockFr = ContentStage.Translate("cx_fixskyf", true, ContentStage.FixtureText, AlloyRenderer.SkyEnvFs,
                                                             "", skyAhead, 8193, 37, null, "", sky: true);
        string stockFs = string.Concat(skyAhead, VanillaShader.SkyMark + "cx_fixskyf\n", stockFr.Host, skyFsBase.AsSpan(fsEnd));
        VkProgramText stockT = WorldDepth.Translate(RustHost.ShdTokens(ShaderSource.Lib(ShaderStages.Source(AlloyRenderer.ShdFullbrightVs), log, "VkPrograms sky stock")),
                                                    RustHost.ShdTokens(ShaderSource.Lib(stockFs, log, "VkPrograms sky stock")), SkyUnits);
        VkGlsl.Compiles(check, "VkPrograms sky fixture (stock vs)", stockT);

        const string NatShd = "#pragma cx_image uSkyLut tex2d 16 16 rgba16f\n"
                            + "layout(rgba16f) uniform writeonly image2D uSkyLut;\n"
                            + "void main() { gl_FragColor = vec4(1.0, 0.5, 0.25, 1.0) + vec4(lightAreaDiffuse, 0.0); }\n";
        ContentStage.Result natFr = ContentStage.Translate("cx_sc_nat_sky", true, n => n == "cx_sc_nat_sky" ? NatShd : null,
                                                           AlloyRenderer.SkyEnvFs, "", skyAhead, 8193, 37, sky: true);
        string natFs = ShaderStages.WithDefine(
            string.Concat(skyAhead, VanillaShader.SkyMark + "cx_sc_nat_sky\n", natFr.Host, skyFsBase.AsSpan(fsEnd)),
            StageResources.NativeDefine);
        var natUnits = new Dictionary<string, uint>(SkyUnits) { ["uSkyLut"] = TextureSlots.ResourceBase };
        VkProgramText natT = WorldDepth.Translate(RustHost.ShdTokens(ShaderSource.Lib(ShaderStages.Source(AlloyRenderer.ShdFullbrightVs), log, "VkPrograms sky native")),
                                                  RustHost.ShdTokens(ShaderSource.Lib(natFs, log, "VkPrograms sky native")), natUnits);
        var natSpv = new Dictionary<ShaderStage, byte[]>();
        if (VkGlsl.Compiles(check, "VkPrograms sky native fixture", natT, natSpv))
        {
            check.Expect(natT.Opaques.Exists(o => o.Name == "uSkyLut" && o.Kind == VkBindKind.StorageImage && o.Binding == TextureSlots.ResourceBase)
                      && natT.Opaques.Exists(o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Pass),
                "native sky keeps cx_image binding at ResourceBase and CxPass binding");
            foreach (ShaderStage sk in (ReadOnlySpan<ShaderStage>)[ShaderStage.Vertex, ShaderStage.Fragment])
                foreach (uint bound in Bindings(natSpv[sk]))
                    check.Expect(natT.Opaques.Exists(o => o.Set == 0 && Shifted(o) == bound),
                        $"native sky fixture {sk} binding {bound} exists in Opaques");
        }
    }

    /// <summary>SPIR-V's OpDecorate and its DescriptorSet and Binding decorations, from the specification's tables.</summary>
    private const uint OpDecorate = 71, DecorationDescriptorSet = 34, DecorationBinding = 33, DecorationNoContraction = 42;

    /// <summary>How many ids a module decorates <paramref name="decoration"/>.</summary>
    internal static int Decorated(byte[] spirv, uint decoration)
    {
        ReadOnlySpan<uint> w = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, uint>(spirv);
        int count = 0;
        for (int i = 5; i < w.Length;)
        {
            uint op = w[i] & 0xFFFF, n = w[i] >> 16;
            if (n == 0) break;
            if (op == OpDecorate && n >= 3 && w[i + 2] == decoration) count++;
            i += (int)n;
        }
        return count;
    }

    /// <summary>An opaque's binding as the toolchain lays the one set out: each kind shifted past the last.</summary>
    internal static uint Shifted(VkOpaque o) => o.Kind switch
    {
        VkBindKind.UniformBlock => VulkanToolchain.UniformBase + o.Binding,
        VkBindKind.StorageBlock => VulkanToolchain.StorageBase + o.Binding,
        VkBindKind.StorageImage => VulkanToolchain.ImageBase + o.Binding,
        _ => VulkanToolchain.SampledBase + o.Binding,
    };

    /// <summary>The bindings a module decorates on variables in set 0 (no DescriptorSet decoration means set 0).</summary>
    internal static List<uint> Bindings(byte[] spirv)
    {
        ReadOnlySpan<uint> w = System.Runtime.InteropServices.MemoryMarshal.Cast<byte, uint>(spirv);
        var binding = new Dictionary<uint, uint>();
        var set = new Dictionary<uint, uint>();
        for (int i = 5; i < w.Length;)
        {
            uint op = w[i] & 0xFFFF, n = w[i] >> 16;
            if (n == 0) break;
            if (op == OpDecorate && n >= 4 && w[i + 2] == DecorationBinding) binding[w[i + 1]] = w[i + 3];
            if (op == OpDecorate && n >= 4 && w[i + 2] == DecorationDescriptorSet) set[w[i + 1]] = w[i + 3];
            i += (int)n;
        }
        var list = new List<uint>();
        foreach (var (id, b) in binding) if (!set.TryGetValue(id, out uint s) || s == 0) list.Add(b);
        return list;
    }
}
