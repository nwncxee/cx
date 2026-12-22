using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Off-device: the particle pass's storage binds, its texture sampler, its classes' layers and its velocity
    /// arm. Oracles: the storage blocks the translated stages declare (the embedded GLSL), hand-made sampler ids, the
    /// motion define in our own stage text, and shaderc compiling the velocity stages.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkParticlesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkParticlesSelfCheck");
        VkProgramText t = VkPrograms.Text(VkPrograms.Effect.Particles, log);
        check.Expect(t.Error == null, $"the particle stages translate -- {t.Error}");
        var light = new List<uint>();
        foreach (VkOpaque o in t.Opaques)
        {
            if (o.Set != 0 || o.Kind != VkBindKind.StorageBlock) continue;
            // the records and the order are the pass's own; the light table and froxel lists are the frame's, which the
            // world pass binds by kind
            check.Expect(o.Binding is Particles.BindRecs or Particles.BindIdx or SsboSlots.Lights or SsboSlots.ClusterCount
                                   or SsboSlots.ClusterIdx or SsboSlots.Movers,
                $"the particle stages declare storage {o.Name} at {o.Binding}, which the pass leaves on the zero stand-in");
            if (o.Binding is SsboSlots.Lights or SsboSlots.ClusterCount or SsboSlots.ClusterIdx) light.Add(o.Binding);
        }
        check.Expect(light.Count == 3, $"the lit vertex stage walks the light table and both froxel lists, found {light.Count}");

        SamplerId pass = new(7), own = new(8);
        check.Expect(VkPartSampler(false, pass, own) == own,
            "a particle texture is read through its own sampler, so its mip levels and wrap mode reach the draw");
        check.Expect(VkPartSampler(true, pass, own) == pass, "particles.sampler on reads every one through the pass's clamp sampler");
        check.Expect(VkPartSampler(false, pass, default) == pass, "the stand-in, which has no sampler of its own, takes the pass's");

        check.Expect(VkPartTargets(Particles.VkAdd) == VkTargets.ParticlesGlow && VkPartTargets(Particles.VkBlend) == VkTargets.Particles
                  && VkPartTargets(Particles.VkPunch) == VkTargets.Particles,
            "the additive class draws into the glow layer, the blended and punch-through classes into the scene");
        check.Expect(VkPartBlend(Particles.VkBlend) == 2 && VkPartBlend(Particles.VkAdd) == 3 && VkPartBlend(Particles.VkPunch) == 0,
            "the blended class blends over by its alpha, the additive adds by it, and punch-through does not blend");

        var tLoose = new List<string>();
        foreach (VkLoose u in t.Loose) tLoose.Add(u.Name);
        check.Expect(!tLoose.Contains("uAlphaCut") && t.Fs.Contains("layout(push_constant)") && t.Fs.Contains(" float uAlphaCut;"),
            "the particle stages read their cut from the push block, which the pass pushes per group, not from the loose block");
        check.Expect(VkPartCut(Particles.VkPunch) == 0.2f && VkPartCut(Particles.VkBlend) < 0f && VkPartCut(Particles.VkAdd) < 0f,
            "a punch-through group cuts at vanilla's 0.2 and a blended or additive one cuts nothing, so soft smoke keeps its edge");

        VkProgramText m = VkPrograms.Text(VkPrograms.Effect.ParticleMotion, log);
        check.Expect(m.Error == null, $"the particle velocity stages translate -- {m.Error}");
        check.Expect(m.Vs.Contains("#define CX_MOTION 1\n") && m.Fs.Contains("#define CX_MOTION 1\n")
                  && !t.Vs.Contains("#define CX_MOTION") && !t.Fs.Contains("#define CX_MOTION"),
            "both velocity stages, and neither colour stage, compile the motion arm in");
        var names = new List<string>();
        foreach (VkLoose u in m.Loose) names.Add(u.Name);
        foreach (string term in (string[])["uPrevVP", "uJitter", "uSize", "uView", "uProj", "uAdditive"])
            check.Expect(names.Contains(term), $"the particle velocity stages carry {term}, which the velocity block writes");
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load, so the velocity arm is not compiled here"); return; }
        if (m.Error == null)
        {
            byte[]? vs = VulkanToolchain.Compile(VkBackend.Translate(m.Vs), "particle velocity vs", ShaderStage.Vertex, out string ve);
            byte[]? fs = VulkanToolchain.Compile(VkBackend.Translate(m.Fs), "particle velocity fs", ShaderStage.Fragment, out string fe);
            check.Expect(vs != null && fs != null, $"the particle velocity stages compile for Vulkan -- {(vs == null ? ve : fe)}");
        }
        log.Info(check.Ok ? "AlloyRenderer.VkParticlesSelfCheck: passed" : "AlloyRenderer.VkParticlesSelfCheck: FAILED");
    }
}
