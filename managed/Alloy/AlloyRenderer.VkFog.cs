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
/// the stage texts Rust asks for, hands the terms Rust decided to both dispatches with the frame's resources, and splices
/// the recorded dispatches in place. Synchronous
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

    /// <summary>The fog's two stages' reflection on one device -- their declarations and loose blocks; the
    /// pipelines themselves are the Rust pass's. Replaced whole with the device.</summary>
    private sealed class VkFogState
    {
        public VkBackend? Dev;
        public VkDefStage? Light, Sum;
    }

    private static VkFogState _vkFog = new();

    /// <summary>Drop the volumetric fog's compute stages on <paramref name="vk"/> (a shader reload) while keeping its
    /// volumes and history, and lift a refusal.</summary>
    private static void VkFogDropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassFog);
        VkFogState s = _vkFog;
        if (s.Dev != vk) return;
        VkDefLetGo(ref s.Light);
        VkDefLetGo(ref s.Sum);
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

        // both stages staged and bound, then the arena range they took sent ahead of the first dispatch reading it
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        BufferBinding* ub = stackalloc BufferBinding[2 * (int)UboSlots.Budget], sb = stackalloc BufferBinding[2 * (int)SsboSlots.Budget];
        ImageBinding* tb = stackalloc ImageBinding[2 * (int)VkBackend.SampledSlots], ib = stackalloc ImageBinding[2 * (int)VkBackend.ImageSlots];
        var room = new VkSetRoom(ub, sb, tb, ib);
        RustAlloyFogBindSet light = room[0], sum = room[1];
        if (!VkFogDispatches(l, m, ref b.Terms, viewport, near, far, cur, prev, total, c.Slots, arena0, &light, &sum, out _, out _))
        {
            VkArenaAbandon(arena0);
            return;
        }
        VkArenaUpload(cl, arena0);
        RustAlloyFogOut o;
        if (RustHost.cxrs_alloy_fog_record(&light, &sum, &o) != RustHost.PassRecorded) return;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Compute, o.Binds);
    }

    /// <summary>The light and the sum stage filled, staged and bound, with a pass block of their own list's: at or after arena
    /// offset <paramref name="arena0"/>. False when one must sit out.</summary>
    private static bool VkFogDispatches(VkDefStage l, VkDefStage m, ref RustAlloyFogTerms terms, int* viewport, float near, float far,
                                        ImageId cur, ImageId prev, ImageId total, BufferId slots, int arena0,
                                        RustAlloyFogBindSet* light, RustAlloyFogBindSet* sum, out RustAlloyStaged atLight,
                                        out RustAlloyStaged atSum)
    {
        VkShade g = default;
        g.Add(l);
        g.Add(m);
        VkShadeRead(ref g, viewport, near, far, slots);
        g.Terms.SunMedia = 1f;
        FogVolume.CoverTerms(in terms, out RustAlloyLitTerms cover);
        ReadOnlySpan<int> dark = FogVolume.Dark;
        atSum = default;
        fixed (RustAlloyFogTerms* pt = &terms)
        fixed (int* pd = dark)
        {
            var c = new RustAlloyDispatchCall { Fog = pt, Lit = &cover, Dark = pd, NDark = (uint)dark.Length };
            c.Images = new RustAlloyDispatchImages { First = cur, Hist = prev, Depth = _vkc.Depth };
            g.Terms.Kind = RustHost.DispatchFogLight;
            if (!VkDispatch(l, ref g, ref c, light, out atLight, arena0)) return false;
            c.Images = new RustAlloyDispatchImages { First = cur, Second = total, Depth = _vkc.Depth };
            g.Terms.Kind = RustHost.DispatchFogSum;
            return VkDispatch(m, ref g, ref c, sum, out atSum, arena0);
        }
    }

    /// <summary>The stages Rust asked for, loaded, with their reflection kept here: each slot ends loaded or refused, so
    /// the next begin does not ask again. Cold: once per device and shader reload.</summary>
    private static void VkFogLoad(VkBackend vk, VkFogState s, byte need, ExtenderLog log)
    {
        if ((need & (1 << VkFogSlotLight)) != 0) VkFogTake(ref s.Light, VkDefLoaded(vk, RustHost.PassFog, VkFogSlotLight));
        if ((need & (1 << VkFogSlotSum)) != 0) VkFogTake(ref s.Sum, VkDefLoaded(vk, RustHost.PassFog, VkFogSlotSum));
        if (s.Light == null || s.Sum == null)
            log.Always("AlloyRenderer: a Vulkan volumetric fog stage was REFUSED (logged above) -- the fog stays the ramp until a shader reload");
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary><paramref name="loaded"/> in the place of the stage before it.</summary>
    private static void VkFogTake(ref VkDefStage? st, VkDefStage? loaded)
    {
        VkDefLetGo(ref st);
        st = loaded;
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
