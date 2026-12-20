using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The volumetric fog (<see cref="PassId.FogVolume"/>) on Vulkan: the shim over the Rust pass
/// (<c>rust/cx_alloy/src/fog</c>), whose two compute stages run over the froxel grid, the sum bound wherever a stage
/// declares <c>uVFogVol</c>. Rust owns the volumes, the pipelines, the history and the recording; this file compiles
/// the stage texts Rust asks for, writes both stages' loose blocks into the uniform arena from the terms Rust decided,
/// fills their bind sets from the reflected bind plans, and splices the recorded dispatches in place. Synchronous
/// builds run ahead of the prepass so every pass of the frame reads this frame's sum; under
/// <see cref="VolumetricFog.Async"/> the build runs on the async queue beside the prepass through the sky, which fog
/// through last frame's sum as the two sums take turns.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary><c>cx_alloy::fog::SLOT_*</c>: the programs Rust asks for by bit.</summary>
    private const byte VkFogSlotLight = 0, VkFogSlotSum = 1;

    /// <summary>A build's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its last
    /// try, and the begin that lands. A loop past it is a Rust answer that never settles: the frame goes without.</summary>
    private const int VkFogMaxRounds = 72;

    /// <summary>The fog's two stages' reflection on one device -- their bind plans, loose blocks and locations; the
    /// pipelines themselves are the Rust pass's. Replaced whole with the device.</summary>
    private sealed class VkFogState
    {
        public VkBackend? Dev;
        public VkDefStage? Light, Sum;
        public FogVolume.LightLocs L;
        public FogVolume.GridLocs S;
        public int SunMedia = -1, LocalMedia = -1;
    }

    private static VkFogState _vkFog = new();

    /// <summary>Drop the volumetric fog's compute stages on <paramref name="vk"/> (a shader reload) while keeping its
    /// volumes and history, and lift a refusal.</summary>
    private static void VkFogDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassFog);
        VkFogState s = _vkFog;
        if (s.Dev != vk) return;
        s.Light = s.Sum = null;
    }

    /// <summary>This frame's summed volume, or the null id where none was built.</summary>
    internal static ImageId VkFogVolume => FogVolume.Total;

    /// <summary>The volume into <paramref name="cl"/> (the graphics list ahead of the prepass when synchronous, or the
    /// async list beside it when <see cref="VolumetricFog.Async"/> is on): every stage recorded before it reads last
    /// frame's sum, every one after it this one. Nothing (every reader on the ramp) when neither the mode nor the
    /// rain asks for it, the view is a capture, or a stage was refused; called then too, so the pass gives back
    /// what it no longer needs.</summary>
    private static void VkFogPass(VkBackend vk, CommandList cl, in Matrix4x4 view, in Matrix4x4 vpClean, int* viewport,
                                  float near, float far, bool main, bool lightingOn, ExtenderLog log)
    {
        VkFogState s = _vkFog;
        if (s.Dev != vk) _vkFog = s = new VkFogState { Dev = vk };
        FogVolume.Refresh();   // an area edge drops the history before the build reads it
        FogVolume.Gather(view, vpClean, viewport, far, main && !_capturing, lightingOn, Weather.VeilShare, out RustAlloyFogFrame f);
        VkFogBuild(vk, cl, s, ref f, viewport, near, far, log);
        FogVolume.Refresh();
    }

    private static void VkFogBuild(VkBackend vk, CommandList cl, VkFogState s, ref RustAlloyFogFrame f, int* viewport,
                                   float near, float far, ExtenderLog log)
    {
        RustAlloyFogBegin b;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; ; round++)
        {
            if (round == VkFogMaxRounds) return;
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            byte st;
            fixed (RustAlloyFogFrame* pf = &f) st = RustHost.cxrs_alloy_fog_begin(vk.Handle, pf, &b);
            if (st == RustHost.PassReady) break;
            if (st == RustHost.PassNeedPrograms) VkFogLoad(vk, s, b.Need, log);
            else if (st == RustHost.PassNeedRoom)
            {
                // Rust's refusal left the bytes it wanted; the fallback is one Rgba16F volume's worth
                if (!vk.MakeRoom((long)f.W * f.H * f.D * 8, ref evictions, ref lastTry)) return;
            }
            else return;
        }
        VkDefStage? l = s.Light, m = s.Sum;
        if (l == null || m == null)
        {
            // Rust holds pipelines this device's reflection lost: both are made again next frame, together
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassFog);
            return;
        }
        ImageId cur = new(b.Cur), prev = new(b.Prev), total = new(b.Total);

        // both stages' blocks staged, then the arena range they took sent ahead of the first dispatch reading it
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        Array.Clear(l.Block);
        LooseBlock.Capture(l.Members, l.Block);
        try
        {
            FogVolume.WriteLight(in b.Terms, in s.L, viewport, near, far);
            LooseBlock.Set(s.SunMedia, 1f);
            LooseBlock.Set(s.LocalMedia, 1f);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(l.Block), pass = VkArenaPass(since: arena0);
        Array.Clear(m.Block);
        LooseBlock.Capture(m.Members, m.Block);
        try { FogVolume.WriteSum(in b.Terms, in s.S); }
        finally { LooseBlock.EndCapture(); }
        int looseSum = VkArena(m.Block);
        if (loose < 0 || pass < 0 || looseSum < 0) return;
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        Span<BufferBinding> lu = stackalloc BufferBinding[(int)UboSlots.Budget], mu = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ls = stackalloc BufferBinding[(int)SsboSlots.Budget], ms = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> lt = stackalloc ImageBinding[(int)VkBackend.SampledSlots], mt = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> li = stackalloc ImageBinding[(int)VkBackend.ImageSlots], mi = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        (int lnu, int lns, int lnt, int lni) = VkDefBindFill(l, cur, default, loose, pass, c.Slots, lu, ls, lt, li, prev);
        (int mnu, int mns, int mnt, int mni) = VkDefBindFill(m, cur, total, looseSum, pass, c.Slots, mu, ms, mt, mi);
        RustAlloyFogOut o;
        byte rec;
        fixed (BufferBinding* plu = lu, pls = ls, pmu = mu, pms = ms)
        fixed (ImageBinding* plt = lt, pli = li, pmt = mt, pmi = mi)
        {
            var light = new RustAlloyFogBindSet { Uniforms = plu, Storage = pls, Sampled = plt, StorageImages = pli,
                                                  Nu = (uint)lnu, Ns = (uint)lns, Nt = (uint)lnt, Ni = (uint)lni };
            var sum = new RustAlloyFogBindSet { Uniforms = pmu, Storage = pms, Sampled = pmt, StorageImages = pmi,
                                                Nu = (uint)mnu, Ns = (uint)mns, Nt = (uint)mnt, Ni = (uint)mni };
            rec = RustHost.cxrs_alloy_fog_record(&light, &sum, &o);
        }
        if (rec != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute, o.Binds);
    }

    /// <summary>The stages Rust asked for, compiled and handed over with their reflection kept here: each slot ends
    /// loaded or refused, so the next begin does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkFogLoad(VkBackend vk, VkFogState s, byte need, ExtenderLog log)
    {
        nint dev = vk.Handle;
        bool Load(byte slot, byte[] spirv, bool last)
        {
            fixed (byte* p = spirv)
                return RustHost.cxrs_alloy_program_load(dev, RustHost.PassFog, slot, p, (nuint)spirv.Length, null, 0,
                                                        last ? (byte)1 : (byte)0) == 0;
        }
        if ((need & (1 << VkFogSlotLight)) != 0)
        {
            s.Light = VkDefBuild(vk, FogVolume.ShdLightCs, null, "vk vfog light", log, ShaderResource.Override(FogVolume.ShdLightCs, log),
                                 out _, default, (spirv, last) => Load(VkFogSlotLight, spirv, last));
            if (s.Light == null) Load(VkFogSlotLight, [], true);
        }
        if ((need & (1 << VkFogSlotSum)) != 0)
        {
            s.Sum = VkDefBuild(vk, FogVolume.ShdSumCs, null, "vk vfog integrate", log, ShaderResource.Override(FogVolume.ShdSumCs, log),
                               out _, default, (spirv, last) => Load(VkFogSlotSum, spirv, last));
            if (s.Sum == null) Load(VkFogSlotSum, [], true);
        }
        if (s.Light == null || s.Sum == null)
            log.Always("AlloyRenderer: a Vulkan volumetric fog stage was REFUSED (logged above) -- the fog stays the ramp until a shader reload");
        VkFogState f = s;
        if (s.Light != null)
            LooseBlock.Resolve(s.Light.Names, () =>
            {
                f.L = FogVolume.LightLocsOf();
                f.SunMedia = LooseBlock.Loc("uSunMedia");
                f.LocalMedia = LooseBlock.Loc("uLocalMedia");
            });
        if (s.Sum != null) LooseBlock.Resolve(s.Sum.Names, () => f.S = FogVolume.GridLocsOf());
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>The fog history over these volumes is dropped once <paramref name="moved"/> has run between two
    /// frames' follows (the pass's own follow, in Rust); the history flag comes back as it was.</summary>
    internal static bool VkFogDropsForCheck(VkBackend vk, ImageId medA, ImageId medB, ImageId sumA, ImageId sumB, Action moved)
    {
        bool was = FogVolume.HasHistory;
        try
        {
            int seen = 0;
            RustHost.cxrs_alloy_fog_follow(vk.Handle, medA.Value, medB.Value, sumA.Value, sumB.Value, &seen);
            FogVolume.HistoryForCheck(true);
            moved();
            RustHost.cxrs_alloy_fog_follow(vk.Handle, medA.Value, medB.Value, sumA.Value, sumB.Value, &seen);
            FogVolume.Refresh();
            return !FogVolume.HasHistory;
        }
        finally { FogVolume.HistoryForCheck(was); }
    }
}
