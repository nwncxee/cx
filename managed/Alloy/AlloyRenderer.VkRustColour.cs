using System;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The shim's half of the colour machinery a Rust pass draws with (<c>cx_alloy::colour</c>). The shim keeps what
/// its reflection and its frame state know: it hands a built <see cref="VkProg"/> over once with its bind plan
/// (<see cref="VkRustProg"/>), fills the frame's resources by kind once per pass call (<see cref="VkRustBinds"/>),
/// and lists each draw's own images (<see cref="VkRustOwn"/>). Rust makes the pipelines, stages the loose blocks into
/// the lent arena, resolves each bind set as <see cref="VkBindSet"/> does and records the draws.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The kinds one call's programs read (bit per <see cref="VkUboKind"/>, <see cref="VkSsboKind"/>,
    /// <see cref="VkSampledKind"/>), so <see cref="VkRustBinds"/> resolves, and the frame stages, only those.</summary>
    private struct VkRustReads
    {
        public uint Ubo, Ssbo;
        public ulong Sampled;
        public bool Images;
    }

    /// <summary>Program <paramref name="p"/> as Rust holds it on <paramref name="vk"/>, handed over with its bind plan
    /// the first time a Rust pass draws it; 0 (said once) when Rust refused it -- no vertex stage (a mesh program), or
    /// a plan past the set's slots -- and its draws sit out. Cold: once per program and device.</summary>
    private static ulong VkRustProg(VkBackend vk, VkProg p)
    {
        if (p.RustDev == vk.Handle) return p.Rust;
        p.Rust = VkRustAdd(vk, p.Vs, p.Fs, p.Plan ??= VkBindPlan.Build(p.Opaques), p.Label);
        p.RustDev = vk.Handle;
        if (p.Rust == 0)
            _log?.Always($"AlloyRenderer: Rust REFUSED the Vulkan program {p.Label} (no vertex stage, or more bindings than the set holds) -- its draws sit out");
        return p.Rust;
    }

    /// <summary>Modules <paramref name="vs"/> and <paramref name="fs"/> (and <paramref name="gs"/>, when not null) handed
    /// to Rust with <paramref name="plan"/>; its handle, 0 when Rust refused them. Cold.</summary>
    private static ulong VkRustAdd(VkBackend vk, ShaderId vs, ShaderId fs, VkBindPlan plan, string label, ShaderId gs = default)
    {
        var e = new RustAlloyPlanEntry[plan.Ubos.Length + plan.Ssbos.Length + plan.Images.Length + plan.Sampled.Length];
        int n = 0;
        foreach (VkUboEntry u in plan.Ubos)
            e[n++] = new RustAlloyPlanEntry { Binding = u.Binding, Class = 0, Kind = (byte)u.Kind };
        foreach (VkSsboEntry b in plan.Ssbos)
            e[n++] = new RustAlloyPlanEntry { Binding = b.Binding, Class = 1, Kind = (byte)b.Kind };
        foreach (VkStorageImageEntry im in plan.Images)
            e[n++] = new RustAlloyPlanEntry { Binding = im.Binding, Class = 2, Flags = im.IsDecalSurf ? RustPlanDecalSurf : (byte)0 };
        foreach (VkSampledEntry sm in plan.Sampled)
            e[n++] = new RustAlloyPlanEntry
            {
                Binding = sm.Binding, Class = 3, Kind = (byte)sm.Kind, StandIn = (byte)sm.StandIn,
                Flags = sm.ShadowSampler ? RustPlanShadow : (byte)0,
            };
        byte[] name = Encoding.UTF8.GetBytes(label.Length > 0 ? label : "colour");
        fixed (RustAlloyPlanEntry* pe = e)
        fixed (byte* pl = name)
            return gs.IsNull
                ? RustHost.cxrs_alloy_colour_prog_add(vk.Handle, vs.Value, fs.Value, pe, (nuint)n, pl, (nuint)name.Length)
                : RustHost.cxrs_alloy_colour_prog_add_gs(vk.Handle, vs.Value, gs.Value, fs.Value, pe, (nuint)n, pl, (nuint)name.Length);
    }

    /// <summary><c>cx_alloy::colour::plan</c>'s entry flags.</summary>
    private const byte RustPlanShadow = 1, RustPlanDecalSurf = 2;

    /// <summary>Add what <paramref name="p"/>'s plan reads to <paramref name="r"/>.</summary>
    private static void VkRustRead(VkProg p, ref VkRustReads r)
    {
        VkBindPlan plan = p.Plan ??= VkBindPlan.Build(p.Opaques);
        foreach (VkUboEntry u in plan.Ubos) r.Ubo |= 1u << (int)u.Kind;
        foreach (VkSsboEntry b in plan.Ssbos) r.Ssbo |= 1u << (int)b.Kind;
        VkSampledEntry[] sampled = plan.Sampled;
        for (int i = 0; i < sampled.Length; i++) r.Sampled |= 1ul << (int)sampled[i].Kind;
        r.Images |= plan.Images.Length > 0;
    }

    /// <summary>The pass and engine blocks the call's programs read, staged in the arena before Rust borrows it; -1 for
    /// one no program reads or (said by the arena) that did not fit, which a reader then sits out without.</summary>
    private static void VkRustStage(in VkRustReads r, int* viewport, float near, float far, out int pass, out int engine)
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
    private static void VkRustBinds(VkColourState s, in VkRustReads r, int pass, int engine, BufferId slots, out RustAlloyFrameBinds t)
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

        if (r.Images)
        {
            t.Decal = VkDecalImage(false, s);
            t.DecalSurf = VkDecalImage(true, s);
        }

        // the per-draw kinds (a unit, the diffuse, a name) are each draw's own (VkRustOwn), never the frame's
        ulong frame = r.Sampled & ~(1ul << (int)VkSampledKind.StandIn | 1ul << (int)VkSampledKind.TexUnit
                                    | 1ul << (int)VkSampledKind.Diffuse | 1ul << (int)VkSampledKind.CustomName);
        for (int k = 0; frame != 0; k++, frame >>= 1)
            if ((frame & 1) != 0 && VkSampledLive(new VkSampledEntry(RustAnySlot, (VkSampledKind)k, VkStandInKind.Tex2D, 0, false, ""), s, 0, default, out ImageBinding b))
                t.Sampled[k] = b;
        for (int k = 0; k < RustStandIns; k++) t.StandIn[k] = VkStandInOf((VkStandInKind)k, RustAnySlot, s);
        t.Shadow = s.Shadow;
    }

    /// <summary>A frame resource's slot: Rust places each on the declaration's binding, so this one is never read.</summary>
    private const uint RustAnySlot = 0;

    /// <summary><see cref="VkStandInKind"/>'s count, the stand-ins <see cref="RustAlloyFrameBinds"/> carries.</summary>
    private const int RustStandIns = (int)VkStandInKind.Tex3D + 1;

    /// <summary>One draw's own bindings by <paramref name="p"/>'s plan, appended at <paramref name="ns"/> and
    /// <paramref name="ni"/>: a hosted stage's images, then the per-draw sampler kinds that are live --
    /// <paramref name="tex"/> the diffuse, <paramref name="extra"/> the engine units (unit 1 first), a name's page.
    /// What <see cref="VkBindSet"/> takes ahead of the frame's; the caller leaves room for the plan's whole lists.</summary>
    private static void VkRustOwn(VkProg p, VkColourState s, int tex, ReadOnlySpan<int> extra,
                                  Span<ImageBinding> sampled, ref int ns, Span<ImageBinding> images, ref int ni)
    {
        VkBindPlan plan = p.Plan ??= VkBindPlan.Build(p.Opaques);
        bool hasStage = p.StageBinds.Length > 0;
        if (hasStage)
            foreach (VkStorageImageEntry e in plan.Images)
                if (StageResources.VkImageFor(p.StageBinds, e.Binding, true) is { } st) images[ni++] = st;
        VkSampledEntry[] samp = plan.Sampled;
        for (int i = 0; i < samp.Length; i++)
        {
            ref readonly VkSampledEntry e = ref samp[i];
            if (hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, false) is { } st) sampled[ns++] = st;
            else if (e.Kind is VkSampledKind.TexUnit or VkSampledKind.Diffuse or VkSampledKind.CustomName
                     && VkSampledLive(in e, s, tex, extra, out ImageBinding b))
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
