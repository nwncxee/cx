using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The shim's half of the colour machinery a Rust pass draws with (<c>cx_alloy::colour</c>). The shim keeps what
/// its frame state knows: it names a built <see cref="VkProg"/> once (<see cref="VkRustProg"/>; its plan is Rust's),
/// fills the frame's resources by kind once per pass call (<see cref="VkRustBinds"/>), and lists each draw's own images
/// (<see cref="VkRustOwn"/>). Rust makes the pipelines, stages the loose blocks into the lent arena, resolves each bind
/// set as <see cref="VkBindSet"/> does and records the draws.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Program <paramref name="p"/> as Rust holds it on <paramref name="vk"/>, registered
    /// the first time a Rust pass draws it; 0 (said once) when Rust refused it -- neither a vertex nor a mesh stage, or
    /// a plan past the set's slots -- and its draws sit out. Cold: once per program and device.</summary>
    private static ulong VkRustProg(VkBackend vk, VkProg p)
    {
        if (p.RustDev == vk.Handle) return p.Rust;
        p.Rust = RustHost.cxrs_alloy_colour_prog_add(vk.Handle, p.Handle);
        p.RustDev = vk.Handle;
        if (p.Rust == 0)
            _log?.Always($"AlloyRenderer: Rust REFUSED the Vulkan program {p.Label} (no vertex or mesh stage, or more bindings than the set holds) -- its draws sit out");
        return p.Rust;
    }

    /// <summary>The pass and engine blocks the call's programs read, staged in the arena before Rust borrows it; -1 for
    /// one no program reads or (said by the arena) that did not fit, which a reader then sits out without.</summary>
    private static void VkRustStage(in RustAlloyReads r, int* viewport, float near, float far, out int pass, out int engine)
    {
        pass = engine = -1;
        if ((r.Ubo & 1u << (int)VkUboKind.Pass) != 0)
        {
            StagePass(viewport, near, far);
            pass = VkArenaPass();
        }
        if ((r.Ubo & 1u << (int)VkUboKind.Engine) != 0) engine = VkEngine();
    }

    /// <summary>The frame's resources by kind for one call, as <see cref="VkBindSet"/> would bind each this frame: a
    /// kind no program of the call reads, or one not live, is left null for Rust's fallback (the zero buffer, the
    /// stand-in). The four shadow maps carry the raw sampler; Rust gives a <c>*Shadow</c> declaration
    /// <see cref="VkColourState.Shadow"/>. <paramref name="slots"/> is the draw order the call's draws read.</summary>
    private static void VkRustBinds(VkColourState s, in RustAlloyReads r, int pass, int engine, BufferId slots, out RustAlloyFrameBinds t)
    {
        t = default;
        t.Ubo[(int)VkUboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroUbo);
        t.Ssbo[(int)VkSsboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroSsbo);
        if (pass >= 0) t.Ubo[(int)VkUboKind.Pass] = new BufferBinding(RustAnySlot, s.Arena, pass, PassBytes);
        if (engine >= 0) t.Ubo[(int)VkUboKind.Engine] = new BufferBinding(RustAnySlot, s.Arena, engine, EngineBytes);
        if ((r.Ubo & 1u << (int)VkUboKind.ProbeSh) != 0 && VkProbeSh(RustAnySlot) is { } sh) t.Ubo[(int)VkUboKind.ProbeSh] = sh;
        t.Ubo[(int)VkUboKind.Impulses] = new BufferBinding(RustAnySlot, s.Impulses);
        t.Ubo[(int)VkUboKind.Sky] = new BufferBinding(RustAnySlot, s.Sky);
        if ((r.Ubo & 1u << (int)VkUboKind.Fluid) != 0)
        {
            ref VkFluidArea flArea = ref _vkFluid.Area.Current;
            if (!_vkFluid.Ubo.IsNull && flArea.UboBlockBytes > 0)
                t.Ubo[(int)VkUboKind.Fluid] = new BufferBinding(RustAnySlot, _vkFluid.Ubo, flArea.CurrentUboOffset, flArea.UboBlockBytes);
        }

        if (r.Ssbo != 0)
        {
            BufferId counts = VkClusterCounts;
            bool litTables = !_capturing && !counts.IsNull;
            if (litTables)
            {
                t.Ssbo[(int)VkSsboKind.Lights] = new BufferBinding(RustAnySlot, VkDeferredLights());
                t.Ssbo[(int)VkSsboKind.ClusterCount] = new BufferBinding(RustAnySlot, counts);
                t.Ssbo[(int)VkSsboKind.ClusterIdx] = new BufferBinding(RustAnySlot, VkClusterIdx);
                t.Ssbo[(int)VkSsboKind.Movers] = new BufferBinding(RustAnySlot, VkMovers);
            }
            if (!s.ContentRows.IsNull) t.Ssbo[(int)VkSsboKind.Content] = new BufferBinding(RustAnySlot, s.ContentRows, 0, s.ContentSentN);
            t.Ssbo[(int)VkSsboKind.Draw] = new BufferBinding(RustAnySlot, s.Records);
            t.Ssbo[(int)VkSsboKind.DrawIdx] = new BufferBinding(RustAnySlot, slots);
            t.Ssbo[(int)VkSsboKind.Bones] = new BufferBinding(RustAnySlot, VkBones);
            t.Ssbo[(int)VkSsboKind.TexH] = new BufferBinding(RustAnySlot, s.TexH);
            t.Ssbo[(int)VkSsboKind.Plt] = new BufferBinding(RustAnySlot, s.Plt);
            t.Ssbo[(int)VkSsboKind.Chart] = new BufferBinding(RustAnySlot, LightmapBake.VkChart);
        }

        if (r.Images != 0) VkRustDecalImages(ref t, s);

        VkRustSampled(ref t, in r, s);
    }

    /// <summary>The frame's images by kind, of the kinds in <paramref name="r"/>, and the stand-ins.</summary>
    private static void VkRustSampled(ref RustAlloyFrameBinds t, in RustAlloyReads r, VkColourState s)
    {
        // the per-draw kinds (a unit, the diffuse, a name) are each draw's own, never the frame's
        ulong frame = r.Sampled & ~(1ul << (int)VkSampledKind.StandIn | 1ul << (int)VkSampledKind.TexUnit
                                    | 1ul << (int)VkSampledKind.Diffuse | 1ul << (int)VkSampledKind.CustomName);
        for (int k = 0; frame != 0; k++, frame >>= 1)
            if ((frame & 1) != 0 && VkSampledLive(new RustAlloyPlanEntry { Binding = RustAnySlot, Class = RustAlloyPlanEntry.Sampled, Kind = (byte)k }, [], s, 0, default, out ImageBinding b))
                t.Sampled[k] = b;
        for (int k = 0; k < RustStandIns; k++) t.StandIn[k] = VkStandInOf((VkStandInKind)k, RustAnySlot, s);
        t.Shadow = s.Shadow;
    }

    /// <summary>A frame resource's slot: Rust places each on the declaration's binding, so this one is never read.</summary>
    private const uint RustAnySlot = 0;

    /// <summary><see cref="VkStandInKind"/>'s count, the stand-ins <see cref="RustAlloyFrameBinds"/> carries.</summary>
    private const int RustStandIns = (int)VkStandInKind.Tex3D + 1;

    /// <summary>One draw's own images by <paramref name="p"/>'s plan, appended at <paramref name="ns"/> and
    /// <paramref name="ni"/>: a hosted stage's, then the lightmap pages and weather maps it takes by name. Its textures go
    /// as the engine's names, which Rust looks up. What <see cref="VkBindSet"/> takes ahead of the frame's; the caller
    /// leaves room for the whole plan in each list.</summary>
    private static void VkRustOwn(VkProg p, VkColourState s, Span<ImageBinding> sampled, ref int ns, Span<ImageBinding> images, ref int ni)
    {
        bool hasStage = p.StageBinds.Length > 0;
        foreach (ref readonly RustAlloyPlanEntry e in p.Plan.AsSpan())
        {
            bool stored = e.Class == RustAlloyPlanEntry.Image;
            if (!stored && e.Class != RustAlloyPlanEntry.Sampled) continue;
            if (hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, stored) is { } st)
            {
                if (stored) images[ni++] = st;
                else sampled[ns++] = st;
            }
            else if (!stored && (VkSampledKind)e.Kind == VkSampledKind.CustomName
                     && VkSampledLive(in e, p.Opaques, s, 0, default, out ImageBinding b))
                sampled[ns++] = b;
        }
    }

    /// <summary><paramref name="a"/> with room for <paramref name="need"/>: grown (doubling) only past its high water,
    /// so a warm frame allocates nothing.</summary>
    private static void VkRustRoom<T>(ref T[] a, int need)
    {
        if (need > a.Length) Array.Resize(ref a, Math.Max(need, a.Length * 2));
    }
}
