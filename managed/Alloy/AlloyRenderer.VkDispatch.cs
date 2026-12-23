using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The compute stages that shade or light, as Rust fills and binds them (<c>cx_alloy::frame::dispatch</c>): the values
/// are gathered here, once for the dispatches that share them, and one call a dispatch fills its block, stages it with the
/// pass block and resolves its set 0. The pass that owns the stage records over that set.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One translated compute stage: its pipeline, the declarations the host binds, and its loose block.</summary>
    private sealed class VkDefStage
    {
        public PipelineId Pipe;
        /// <summary>A supplied shader may write every pixel regardless of who reads it.</summary>
        public bool External;
        public VkOpaque[] Opaques = [];
        /// <summary>How its declarations are bound (<see cref="VkProgramText.Plan"/>), and what that reads.</summary>
        public RustAlloyPlanEntry[] Declared = [];
        public RustAlloyReads Reads;
        public LooseBlock.Member[] Members = [];
        public Dictionary<string, int> Names = new();
        /// <summary>It declares the scene fog, which is gathered for no stage else.</summary>
        public bool Fogs;
        /// <summary>It can leave the baked lights to their volume (an older override may not).</summary>
        public bool TakesVolume;
        /// <summary>The block a fill still in this half writes, and where.</summary>
        public byte[] Block = [];
        public VkDefLoc L;
        /// <summary>The stage as Rust fills and binds it on <see cref="RustDev"/>, 0 before its first dispatch there.</summary>
        public ulong Rust;
        public nint RustDev;

        /// <summary>Loose member <paramref name="name"/>'s location in <see cref="Block"/>, -1 for one it lacks.</summary>
        public int At(string name) => Names.GetValueOrDefault(name, -1);
    }

    /// <summary>Where the terms the air's march and the weather's stages take from this half sit in their blocks.</summary>
    private struct VkDefLoc
    {
        public int Cubes, Material, LightOcc, LmMovers, SunMedia;
        public FeatLoc Feat;
    }

    /// <summary>What the dispatches recorded together share: read once for them.</summary>
    private struct VkShade
    {
        public RustAlloyDispatchTerms Terms;
        public RustAlloyFeatTerms Feat;
        public RustAlloyDispatchFrame Frame;
        public RustAlloyReads Reads;
        public bool Fogs;

        /// <summary><paramref name="st"/> is one of them; null for one that is not dispatched.</summary>
        public void Add(VkDefStage? st)
        {
            if (st == null) return;
            Reads.Add(in st.Reads);
            Fogs |= st.Fogs;
        }
    }

    /// <summary>The terms the lighting libraries read whichever dispatch includes them, the scene fog where one declares it, and
    /// the frame's resources; the pass block is staged for the view. Hot: allocates nothing.</summary>
    private static void VkShadeRead(ref VkShade g, int* viewport, float near, float far, BufferId slots)
    {
        StagePass(viewport, near, far);
        g.Terms.Cubes = PassCubes;
        g.Terms.Material = MaterialModel;
        g.Terms.LightOcc = new Vector2(Lighting.HiddenLights.V ? 1f : 0f, GlossyRough);
        g.Terms.LmMovers = LightmapBake.MoverMode;
        if (g.Fogs) FogTerms(ref g.Feat);
        VkDispatchFrame(in g.Reads, slots, out g.Frame);
    }

    /// <summary>The frame's resources for dispatches that read <paramref name="r"/>. The light tables are this frame's whatever
    /// the view, for no dispatch shades a capture.</summary>
    private static void VkDispatchFrame(in RustAlloyReads r, BufferId slots, out RustAlloyDispatchFrame f)
    {
        VkColourState s = _vkc;
        VkDeferredState d = _vkdef;
        f = new RustAlloyDispatchFrame { Deferred = d.Block, Stats = d.Stats, G0 = s.G0, G1 = s.G1, G2 = s.G2, Raw = s.Raw, Linear = s.Linear };
        ref RustAlloyFrameBinds t = ref f.Binds;
        t.Ubo[(int)VkUboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroUbo);
        t.Ubo[(int)VkUboKind.Impulses] = new BufferBinding(RustAnySlot, s.Impulses);
        if (VkProbeSh(UboSlots.ProbeSh) is { } sh) t.Ubo[(int)VkUboKind.ProbeSh] = sh;
        t.Ssbo[(int)VkSsboKind.Zero] = new BufferBinding(RustAnySlot, s.ZeroSsbo);
        t.Ssbo[(int)VkSsboKind.Draw] = new BufferBinding(RustAnySlot, s.Records);
        t.Ssbo[(int)VkSsboKind.DrawIdx] = new BufferBinding(RustAnySlot, slots);
        t.Ssbo[(int)VkSsboKind.Lights] = new BufferBinding(RustAnySlot, d.Lights);
        // the froxel table this frame's build wrote, and the spheres its hot partition read
        t.Ssbo[(int)VkSsboKind.ClusterCount] = new BufferBinding(RustAnySlot, VkClusterCounts);
        t.Ssbo[(int)VkSsboKind.ClusterIdx] = new BufferBinding(RustAnySlot, VkClusterIdx);
        t.Ssbo[(int)VkSsboKind.Movers] = new BufferBinding(RustAnySlot, VkMovers);
        t.Ssbo[(int)VkSsboKind.Chart] = new BufferBinding(RustAnySlot, LightmapBake.VkChart);
        VkRustSampled(ref t, in r, s);
    }

    /// <summary>Fills, stages and binds one dispatch as <paramref name="c"/> says it, over what <paramref name="g"/> shares, the
    /// set going into <paramref name="set"/>'s arrays. The pass block is staged beside it, from arena offset
    /// <paramref name="since"/> on for a list on another queue. False when the dispatch must sit out: the arena is full (said),
    /// or Rust refused the stage. One call. Hot: allocates nothing.</summary>
    private static bool VkDispatch(VkDefStage st, ref VkShade g, ref RustAlloyDispatchCall c, RustAlloyFogBindSet* set,
                                   out RustAlloyStaged at, int since = 0)
    {
        VkColourState s = _vkc;
        at = new RustAlloyStaged { Loose = -1, Pass = -1 };
        ReadOnlySpan<byte> block = PassStaged;
        if (block.IsEmpty) return false;
        Span<ImageBinding> named = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        c.NNamed = (uint)VkNamed(st, named);
        (c.Stamp, c.Mips, c.Since) = (_ps.Stamp, VkProbeMips, since);
        fixed (byte* pb = block)
        fixed (ImageBinding* pn = named)
        fixed (RustAlloyDispatchTerms* pt = &g.Terms)
        fixed (RustAlloyFeatTerms* pf = &g.Feat)
        fixed (RustAlloyDispatchFrame* pr = &g.Frame)
        {
            c.Named = pn;
            c.Block = pb;
            c.BlockLen = (nuint)block.Length;
            c.Terms = pt;
            c.Feat = g.Fogs ? pf : null;
            c.Frame = pr;
            return VkDispatchCall(st, ref c, set, out at);
        }
    }

    /// <summary>The images <paramref name="st"/> takes by a name Rust has no table of (the lightmap's pages, the weather's maps),
    /// into <paramref name="into"/>. How many.</summary>
    private static int VkNamed(VkDefStage st, Span<ImageBinding> into)
    {
        int n = 0;
        foreach (ref readonly RustAlloyPlanEntry e in st.Declared.AsSpan())
            if (e.Class == RustAlloyPlanEntry.Sampled && (VkSampledKind)e.Kind == VkSampledKind.CustomName && n < into.Length
                && VkSampledLive(in e, st.Opaques, _vkc, 0, default, out ImageBinding b))
                into[n++] = b;
        return n;
    }

    /// <summary>The call itself, over pinned terms.</summary>
    private static bool VkDispatchCall(VkDefStage st, ref RustAlloyDispatchCall c, RustAlloyFogBindSet* set, out RustAlloyStaged at)
    {
        VkColourState s = _vkc;
        bool ok;
        fixed (RustAlloyDispatchCall* pc = &c)
        fixed (RustAlloyStaged* pa = &at)
        {
            *pa = new RustAlloyStaged { Loose = -1, Pass = -1 };
            ok = RustHost.cxrs_alloy_dispatch_stage(s.ArenaKey, VkDispatchOf(st, s), pc, set, pa) != 0;
        }
        if (ok) LooseBlock.Tap(st.Members, s.ArenaBytes.Slice(at.Loose, st.Block.Length));
        return ok;
    }

    /// <summary><paramref name="st"/> as Rust holds it on this device, handed over at its first dispatch.</summary>
    private static ulong VkDispatchOf(VkDefStage st, VkColourState s)
    {
        if (st.Rust != 0 && st.RustDev == s.ArenaKey) return st.Rust;
        st.RustDev = s.ArenaKey;
        return st.Rust = RustHost.DispatchAdd(s.ArenaKey, "dispatch", st.Members, st.Block.Length, st.Declared, st.Opaques);
    }

    /// <summary>Lets go of a stage: its slot is empty, and what Rust holds of it goes. A pipeline stays its owner's.</summary>
    private static void VkDefLetGo(ref VkDefStage? st)
    {
        if (st is { Rust: not 0 }) RustHost.cxrs_alloy_dispatch_remove(st.RustDev, st.Rust);
        if (st != null) st.Rust = 0;
        st = null;
    }

    /// <summary>The arrays of a call's bind sets, on the caller's stack.</summary>
    private readonly struct VkSetRoom(BufferBinding* ubo, BufferBinding* ssbo, ImageBinding* sampled, ImageBinding* images)
    {
        /// <summary>Set <paramref name="i"/>'s arrays with their room as counts, as a dispatch fills them.</summary>
        public RustAlloyFogBindSet this[int i] => new()
        {
            Uniforms = ubo + i * (int)UboSlots.Budget, Storage = ssbo + i * (int)SsboSlots.Budget,
            Sampled = sampled + i * (int)VkBackend.SampledSlots, StorageImages = images + i * (int)VkBackend.ImageSlots,
            Nu = UboSlots.Budget, Ns = SsboSlots.Budget, Nt = VkBackend.SampledSlots, Ni = VkBackend.ImageSlots,
        };
    }

    /// <summary>Where <paramref name="st"/> keeps the terms this half still writes into it.</summary>
    private static void VkDefResolve(VkDefStage st)
    {
        st.Names = LooseBlock.Index(st.Members);
        st.Fogs = st.At("uFogParams") >= 0;
        st.TakesVolume = st.At("uLightVolMap") >= 0;
        LooseBlock.Resolve(st.Names, () =>
        {
            st.L.Cubes = LooseBlock.Loc("uLocalCubes");
            st.L.Material = LooseBlock.Loc("uMaterial");
            st.L.LightOcc = LooseBlock.Loc("uLightOcc");
            st.L.LmMovers = LooseBlock.Loc("uLmMovers");
            st.L.SunMedia = LooseBlock.Loc("uSunMedia");
            st.L.Feat = Programs.FeatLocs();
        });
    }

    /// <summary>Dispatch slot <paramref name="slot"/> of <paramref name="pass"/>, loaded, as its reflection; its pipeline is the
    /// pass's. Null, logged, when no text of it was taken.</summary>
    private static VkDefStage? VkDefLoaded(VkBackend? vk, byte pass, uint slot)
        => VkDefReflection(SlotPrograms.Dispatch(vk, pass, slot, new ProgAt(Wave: vk?.WaveOps ?? false)));

    /// <summary>The same as a stage that owns its pipeline, which no pass holds.</summary>
    private static VkDefStage? VkDefOwned(VkBackend? vk, byte pass, uint slot)
        => VkDefReflection(SlotPrograms.Owned(vk, pass, slot, new ProgAt(Wave: vk?.WaveOps ?? false)));

    /// <summary>Dispatch <paramref name="slot"/>, which no pass records.</summary>
    private static VkDefStage? VkDefOwned(VkBackend? vk, ProgOwned slot) => VkDefOwned(vk, RustHost.PassOwned, (uint)slot);

    /// <summary>A loaded dispatch's declarations and loose block, with the pipeline when the load handed it over; null for one
    /// that was refused.</summary>
    private static VkDefStage? VkDefReflection(ProgLoaded p)
    {
        if (p.Code != 0) return null;
        VkProgramText t = p.Declares;
        var st = new VkDefStage
        {
            Pipe = new PipelineId(p.Pipe), Opaques = t.Opaques.ToArray(), Declared = t.Plan, Reads = t.Reads, External = p.External,
        };
        (st.Members, st.Block) = p.Loose(t);
        VkDefResolve(st);
        return st;
    }

    /// <summary>Destroy one compute stage's pipeline and clear its slot.</summary>
    private static void VkDefStageFree(VkBackend vk, ref VkDefStage? st)
    {
        if (st == null) return;
        vk.Destroy(st.Pipe);
        VkDefLetGo(ref st);
    }
}
