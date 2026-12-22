using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The sky dome on Vulkan: the same staged sky list <c>SkyOwnedPass</c> draws, in its own render pass over the scene
/// colour with the window-depth range collapsed to 1, so a dome parked at the camera survives only where nothing
/// wrote depth. A dome whose material names its own fragment stage draws that stage, translated -- its native version
/// where the module ships one, reading that stage's Vulkan images.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The sky's Vulkan programs on one device, replaced whole with the device, and the lists a record hands
    /// Rust, kept for their capacity.</summary>
    private sealed class VkSkyState
    {
        public VkBackend? Dev;
        /// <summary>One translated program per hosted content stage, by resref (the native one's under its own); null for
        /// one that did not build (logged once, then the dome sits out).</summary>
        public readonly Dictionary<string, VkProg?> Hosted = new(StringComparer.Ordinal);
        public readonly RustAlloySkyDome[] Domes = new RustAlloySkyDome[MaxSkyDraws];
        /// <summary>The domes' loose blocks back to back, and their own sampled and storage images.</summary>
        public byte[] Blocks = new byte[1 << 14];
        public ImageBinding[] Own = new ImageBinding[64], Images = new ImageBinding[8];
    }

    private static VkSkyState _vkSky = new();

    /// <summary>Drop every translated sky program on <paramref name="vk"/> so edited stages rebuild on next use.</summary>
    private static void VkDropSkyHosted(VkBackend vk)
    {
        VkSkyState k = _vkSky;
        if (k.Dev != vk) return;
        foreach (VkProg? cp in k.Hosted.Values) VkProgFree(vk, cp);
        k.Hosted.Clear();
        // the pipelines went with the programs; the next record says LIVE again
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSky);
    }


    /// <summary>The sky dome into <paramref name="cl"/>: its own pass over the scene colour and depth -- or layer
    /// <paramref name="layer"/> of <paramref name="into"/> over <paramref name="depth"/>, a probe face -- depth test on and
    /// write off as GL's is, at window depth 1. The shim fills each dome's loose block and lists its own images; Rust
    /// (<c>cx_alloy::sky</c>) makes the pipelines, stages the blocks and records the pass. False (logged) only when the
    /// device refused the recording.</summary>
    /// <param name="depthStore">Whether anything after this pass reads the depth it drew against.</param>
    private static bool VkRecordSky(VkBackend vk, CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport,
                                    float near, float far, ExtenderLog log, ImageId into = default, int layer = 0,
                                    ImageId depth = default, StoreOp depthStore = StoreOp.Store)
    {
        if (_vkSky.Dev != vk) _vkSky = new VkSkyState { Dev = vk };
        VkSkyState k = _vkSky;
        if (_skyN == 0) return true;
        int arena0 = s.ArenaUsed, nb = 0, no = 0, ni = 0;
        var reads = default(VkRustReads);
        RustAlloySkyDome[] domes = k.Domes;
        for (int i = 0; i < _skyN; i++)
        {
            ref RustAlloySkyDome d = ref domes[i];
            d = default;
            VkProg? p = _skProg[i] != 0 ? VkSkyHosted(k, _skProg[i], log)
                                        : s.Progs[(int)VkPrograms.Id.SkyDome];
            int fmt = _skFmt[i];
            // a dome with no program or a format not on Vulkan goes over with none: Rust counts it out
            if (p == null || (uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) continue;
            d.Prog = VkRustProg(vk, p);
            if (d.Prog == 0) continue;
            int slot = _skyFirst + i;
            d.Layout = s.Layouts[fmt];
            d.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
            d.Src = (byte)Math.Clamp(_skSrc[i], 0, 7);
            d.Dst = (byte)Math.Clamp(_skDst[i], 0, 7);
            d.DrawBase = slot;
            d.Count = _dCount[slot];
            d.FirstIndex = (int)(_dOff[slot] / sizeof(ushort));
            d.BaseVertex = _dBase[slot];
            VkSkyFill(p, i, in vp, viewport);
            VkRustRoom(ref k.Blocks, nb + p.Block.Length);
            p.Block.CopyTo(k.Blocks.AsSpan(nb));
            d.BlockAt = nb;
            d.BlockLen = p.Block.Length;
            nb += p.Block.Length;
            VkBindPlan plan = p.Plan!;
            VkRustRoom(ref k.Own, no + plan.Sampled.Length);
            VkRustRoom(ref k.Images, ni + plan.Images.Length);
            d.OwnAt = no;
            d.ImagesAt = ni;
            Span<int> tex = _skTex[i];
            VkRustOwn(p, s, tex[0], tex[1..], k.Own, ref no, k.Images, ref ni);
            d.OwnN = no - d.OwnAt;
            d.ImagesN = ni - d.ImagesAt;
            VkRustRead(p, ref reads);
        }
        VkRustStage(in reads, viewport, near, far, out int pass, out int engine);
        VkRustBinds(s, in reads, pass, engine, s.Slots, out RustAlloyFrameBinds binds);
        var f = new RustAlloySkyPassFrame
        {
            Color = into.IsNull ? s.Hdr : into, Layer = layer, Depth = depth.IsNull ? s.Depth : depth,
            ViewportW = viewport[2], ViewportH = viewport[3], Index = MeshArena.VkEbo,
            // the dome sits AT the camera: a range collapsed onto the far plane under the nearer-or-equal test is what
            // makes "after the opaque pass" mean "only where nothing was drawn"
            DepthClear = WorldDepth.Clear, Compare = (byte)WorldDepth.NearerOrEqual,
            DepthStore = (byte)depthStore, Probe = _capturing ? (byte)1 : (byte)0,
        };
        RustAlloySkyPassOut o;
        byte rec;
        fixed (RustAlloySkyDome* pd = domes)
        fixed (byte* pb = k.Blocks, pa = s.ArenaBytes)
        fixed (ImageBinding* po = k.Own, pi = k.Images)
        {
            var lists = new RustAlloySkyPassLists
            {
                Domes = pd, Blocks = pb, Sampled = po, Images = pi, NDomes = _skyN, NBlocks = nb, NSampled = no, NImages = ni,
            };
            var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = s.ArenaUsed, Align = s.Align, Buffer = s.Arena };
            rec = RustHost.cxrs_alloy_sky_record(vk.Handle, &f, &lists, &binds, &arena, &o);
            s.ArenaUsed = arena.Used;
        }
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            if (s.PassAt >= arena0) s.PassAt = -1;
            if (s.EngineAt >= arena0) s.EngineAt = -1;
            return rec != RustHost.PassFailed;
        }
        cl.AppendRust(o.Bytes);
        if (o.Drawn > 0)
        {
            if (f.Depth == s.Depth) s.WorldPasses++;
            Counters._batches += o.Drawn;
            Counters._draws += o.Drawn;
            VkBindTally.Count(VkBindBy.Effects, o.Drawn);
        }
        return true;
    }

    /// <summary>Hosted sky program <paramref name="prog"/> (a GL name) translated for Vulkan, built the first time a
    /// dome asks; null when <see cref="SkyStage"/> does not hold it or Vulkan refused it -- said once per stage, and that
    /// dome then sits the frame out exactly as GL's refusal does. A refused native program stands its stage down.</summary>
    private static VkProg? VkSkyHosted(VkSkyState k, uint prog, ExtenderLog log)
    {
        if (!SkyStage.Hosted(prog, out string vs, out string fs, out bool natVs, out bool natFs, out int stageVs, out int stageFs))
            return null;
        string key = $"{(natVs ? StageResources.Prefix : "")}{vs}/{(natFs ? StageResources.Prefix : "")}{fs}";
        if (k.Hosted.TryGetValue(key, out VkProg? hit)) return hit;
        VkProg? p = null;
        if (VkPrograms.SkyPair(vs, fs, natVs, natFs, stageVs, stageFs, log) is { } t && _vkSky.Dev is { } dev)
        {
            if (t.Error != null) log.Always($"AlloyRenderer: the Vulkan sky {key} program did not translate -- {t.Error}");
            else p = VkProgOf(dev, SlotPrograms.Pair(dev, $"sky {key}", t.Vs, t.Fs, t.Units, RustHost.ProgGetExact), lit: false);
            if (p != null)
            {
                VkAttachSkyParams(p, t.Params);
                int sa = natVs && stageVs >= 0 ? stageVs : (natFs ? stageFs : -1);
                int sb = natVs && stageVs >= 0 && natFs && stageFs >= 0 ? stageFs : -1;
                if (sa >= 0) VkStageAttach(p, sa, sb);
            }
            else
            {
                if (natVs && stageVs >= 0) StageResources.Fail(stageVs, "its Vulkan sky program did not build (logged above)", log);
                if (natFs && stageFs >= 0) StageResources.Fail(stageFs, "its Vulkan sky program did not build (logged above)", log);
            }
            log.Always(p != null ? $"AlloyRenderer: the Vulkan sky hosts {key} -- {(natVs || natFs ? "the native stage, its images and passes on Vulkan" : "the dome draws the content's own stage")}"
                                 : $"AlloyRenderer: the Vulkan sky program for {key} did not build (logged above) -- the dome is NOT DRAWN");
        }
        k.Hosted[key] = p;
        return p;
    }

    /// <summary>Dome <paramref name="i"/>'s terms into its program's loose block: the per-pass terms the stage's own
    /// uniforms carry and the per-draw ones its <c>Draw</c> does.</summary>
    private static void VkSkyFill(VkProg p, int i, in Matrix4x4 vp, int* viewport)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(p.Vp, in vp);
            LooseBlock.Set(p.Viz, _capturing ? 0 : _lightViz);
            LooseBlock.Set(p.Capture, _capturing ? _planar ? 2 : 1 : 0);
            Vector3 t = _skTint[i];
            LooseBlock.Set(p.Tint, [t.X, t.Y, t.Z]);
            LooseBlock.Set(p.SkyFog, SceneFog.SkyBand);
            LooseBlock.Set(p.Global, [t.X, t.Y, t.Z, _skAlpha[i]]);
            // stock's sky reads the inverse view's translation column alone, so the eye position is the whole of it
            LooseBlock.Set(p.ViewInv, Matrix4x4.CreateTranslation(_eyePos));
            LooseBlock.Set(p.SkyTexMask, _skTexMask[i]);
            LooseBlock.Set(p.SkyNoiseBound, FrameSnapshot.Noise != 0 ? 1 : 0);
            if (p.SkyParams.Length > 0)
            {
                int count = Math.Min(p.SkyParams.Length, ContentStage.SkyMaxLanes);
                Span<ContentTable.PoolEntry> on = stackalloc ContentTable.PoolEntry[1];
                Span<Vector4> lanes = stackalloc Vector4[count];
                on.Clear();
                lanes.Clear();
                ContentRows.Fill(on, lanes, _skMtr[i], p.SkyParams.AsSpan(0, count), Seam.MaterialParams.ContentOverrides(_skObj[i]));
                for (int k = 0; k < count; k++)
                {
                    bool set = (ContentTable.MaskWord(on, k) & ContentTable.MaskBit(k)) != 0;
                    LooseBlock.Set(p.SkyParamLocs[k].On, set ? 1 : 0);
                    LooseBlock.Set(p.SkyParamLocs[k].Val, lanes[k]);
                }
            }
            UploadFeatureTerms(p.F, viewport);
            VkStageFrame(p);
        }
        finally { LooseBlock.EndCapture(); }
    }
}
