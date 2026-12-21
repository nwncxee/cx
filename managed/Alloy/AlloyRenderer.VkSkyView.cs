using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The sky-visibility bake (<see cref="PassId.SkyMap"/>) on Vulkan: the overhead depth view lands in the caster flush
/// like any other, then <see cref="SkyView"/>'s one dispatch turns it into the map the lit stage reads as
/// <c>uSkyMap</c>, once per area and again when the static set changes. The map, the stage's pipeline and the
/// recording are Rust's (<c>cx_alloy::sky_view</c>); this compiles the stage and splices what Rust records.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A bake's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its last
    /// try, and the record that lands. A loop past it is a Rust answer that never settles: the area goes unbaked.</summary>
    private const int VkSkyMaxRounds = 72;

    /// <summary>Drop the compiled sky-visibility compute stage on <paramref name="vk"/> while preserving the baked map image.</summary>
    private static void VkSkyViewDropPrograms(VkBackend vk) => RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSkyView);

    /// <summary>The baked map, or the null id until a bake landed for the area being drawn.</summary>
    internal static ImageId VkSkyMap => new(RustHost.cxrs_alloy_sky_view_map());

    /// <summary>The map describes an area that has gone; the next exterior frame bakes again.</summary>
    internal static void VkSkyRevoke() => RustHost.cxrs_alloy_sky_view_revoke();

    /// <summary>The map moved back to device memory and holds nothing: the overhead view renders again, and the bake
    /// after it refills the map.</summary>
    private static void VkSkyFollow(VkBackend vk)
    {
        if (RustHost.cxrs_alloy_sky_view_follow(vk.Handle) != 0) CasterPass.SkyMapLost();
    }

    /// <summary>A bake into <paramref name="map"/> is dropped, and the overhead view owed again, once
    /// <paramref name="moved"/> has run between two frames' follows; the view comes back as it was. Runs on the
    /// goldens' own device, never in a session, so the revoke it reaches is of no live map.</summary>
    internal static bool VkSkyDropsForCheck(VkBackend vk, ImageId map, Action moved)
    {
        int[] seen = [0];
        byte[] valid = [0];
        void Follow()
        {
            fixed (int* s = seen) fixed (byte* v = valid)
                if (RustHost.cxrs_alloy_sky_view_track_follow(vk.Handle, map.Value, s, v) != 0) CasterPass.SkyMapLost();
        }
        bool lost = CasterPass.SkyLostForCheck(() => { Follow(); valid[0] = 1; }, () => { moved(); Follow(); });
        return lost && valid[0] == 0;
    }

    /// <summary>The bake into <paramref name="cl"/>, after the flush that rendered <paramref name="depth"/>. A refusal
    /// is said once and the term stays at 1 everywhere until a shader reload.</summary>
    private static void VkSkyBake(VkBackend vk, CommandList cl, ImageId depth, in SkyFit fit, ExtenderLog log)
    {
        var f = new RustAlloySkyFrame
        {
            Depth = depth.Value, ZeroUbo = _vkc.ZeroUbo.Value,
            ZAt0 = fit.ZAt0, ZPerDepth = fit.ZPerDepth, UvPerMetre = fit.UvPerMetre, RangeM = SkyMath.RangeM,
        };
        RustAlloySkyOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkSkyMaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            switch (RustHost.cxrs_alloy_sky_view_record(vk.Handle, &f, &o))
            {
                case RustHost.PassRecorded:
                    cl.AppendRust(o.Bytes);
                    VkBindTally.Count(VkBindBy.Effects, o.Binds);
                    SkyView.Baked(in fit);
                    return;
                case RustHost.PassNeedPrograms:
                    VkSkyLoad(vk, log);
                    break;
                case RustHost.PassNeedRoom:
                    if (!vk.MakeRoom((long)SkyView.MapSize * SkyView.MapSize * 4, ref evictions, ref lastTry)) return;
                    break;
                default:
                    return;
            }
        }
    }

    /// <summary>The bake's stage as GL builds it (its override, else the embedded text), translated, compiled and
    /// handed to Rust with its reflected layout; an override Rust or the toolchain refuses falls back to the embedded
    /// stage. Empty SPIR-V as the last text when nothing compiled: Rust stands the bake down. Cold: once per device and
    /// shader reload.</summary>
    private static void VkSkyLoad(VkBackend vk, ExtenderLog log)
    {
        const string Label = "vk sky bake";
        if (!VkSkyLoadText(vk, ShaderResource.Override(SkyView.Shd, log), Label, log, out bool fromContent) && fromContent)
        {
            log.Always($"AlloyRenderer: {Label}'s override did not build (logged above) -- building the embedded stage");
            NotePassShaderFallback(Label);
            VkSkyLoadText(vk, null, Label, log, out _);
        }
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>One text (<paramref name="content"/>, null = the embedded stage) compiled and loaded; false when the
    /// toolchain or Rust refused it. Each try that is not the override is the last.</summary>
    private static bool VkSkyLoadText(VkBackend vk, string? content, string label, ExtenderLog log, out bool fromContent)
    {
        byte[] spirv = [];
        var l = new RustAlloySkyLayout { AtSize = -1, AtZ = -1, AtFit = -1, LooseSlot = -1 };
        if (VkDefText(SkyView.Shd, null, label, log, content, out fromContent) is ({ } t, _))
        {
            if (t.Error != null) log.Always($"AlloyRenderer: {label} did not translate -- {t.Error}");
            else if (ShaderBinary.Stage(SkyView.Shd, ShaderStage.Compute, t.Opaques, VkBackend.Translate(t.Cs), label, log,
                                        out string e, out _) is { } cs)
            {
                spirv = cs;
                VkSkyReflect(t, cs, ref l);
            }
            else log.Always($"AlloyRenderer: {label} did not compile -- {e}");
        }
        byte last = fromContent ? (byte)0 : (byte)1;
        fixed (byte* p = spirv)
            return RustHost.cxrs_alloy_sky_view_load(vk.Handle, p, (nuint)spirv.Length, &l, last) == 0;
    }

    /// <summary>What the bake fills and binds, read off the translated stage: the loose block's size and members, and
    /// set 0's blocks and images. Counts run past what the layout holds so Rust refuses a stage it cannot bind whole.</summary>
    private static void VkSkyReflect(VkProgramText t, byte[] spirv, ref RustAlloySkyLayout l)
    {
        var names = new List<string>(t.Loose.Count);
        foreach (VkLoose u in t.Loose) names.Add(u.Name);
        if (VkSpirv.Block(spirv, 0, VulkanToolchain.UniformBase + VkGlsl.LooseBinding, names) is { } b)
        {
            l.BlockBytes = (b.Bytes + 15) & ~15;
            l.AtSize = b.Members.TryGetValue("uSize", out var m) ? m.Offset : -1;
            l.AtZ = b.Members.TryGetValue("uSkyZ", out m) ? m.Offset : -1;
            l.AtFit = b.Members.TryGetValue("uSkyFit", out m) ? m.Offset : -1;
        }
        foreach (VkOpaque o in t.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock when o.Binding == UboSlots.Loose:
                    l.LooseSlot = (int)o.Binding;
                    break;
                case VkBindKind.UniformBlock:
                    if (l.ZeroN < 4) l.ZeroSlots[l.ZeroN] = o.Binding;
                    l.ZeroN++;
                    break;
                case VkBindKind.Sampled:
                    if (l.SampledN < 2) l.SampledSlots[l.SampledN] = o.Binding;
                    l.SampledN++;
                    break;
                case VkBindKind.StorageImage:
                    l.StorageSlot = o.Binding;
                    l.StorageN++;
                    break;
            }
        }
    }
}
