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
/// where the module ships one, reading that stage's Vulkan images. The CX sky engine draws no dome: it covers the view.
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
        /// <summary>Those the workers are making, by the same names: sets of Rust's (<see cref="SlotPrograms.AskSky"/>).</summary>
        public readonly Dictionary<string, ulong> Asked = new(StringComparer.Ordinal);
        public readonly RustAlloySkyDome[] Domes = new RustAlloySkyDome[MaxSkyDraws];
        /// <summary>The last sky staged had the area's plain dome in place of a server's that was still being made.</summary>
        public bool StoodIn;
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
        foreach (ulong set in k.Asked.Values) RustHost.ProgSetDrop(vk.Handle, set);
        k.Asked.Clear();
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
        var reads = default(RustAlloyReads);
        RustAlloySkyDome[] domes = k.Domes;
        // a dome sits out for its program or pipeline only where nobody sees that; a probe face is seen for long after
        bool ahead = StageResources.Covered && !_capturing;
        for (int i = 0; i < _skyN; i++)
        {
            ref RustAlloySkyDome d = ref domes[i];
            d = default;
            bool waits = false;
            VkProg? p = _skProg[i] != 0 ? VkSkyHosted(k, _skProg[i], ahead, log, out waits)
                                        : s.Progs[(int)ProgId.SkyDome];
            if (waits) LoadProgress.BuildWaits("a program of the sky's");
            int fmt = _skFmt[i];
            bool cover = fmt == SkyCoverFmt;
            // a dome with no program or a format not on Vulkan goes over with none: Rust counts it out
            if (p == null || !cover && ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull)) continue;
            d.Prog = VkRustProg(vk, p);
            if (d.Prog == 0) continue;
            int slot = _skyFirst + i;
            d.Cover = cover ? (byte)1 : (byte)0;
            if (!cover)
            {
                d.Layout = s.Layouts[fmt];
                d.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
            }
            d.Src = (byte)Math.Clamp(_skSrc[i], 0, 7);
            d.Dst = (byte)Math.Clamp(_skDst[i], 0, 7);
            d.DrawBase = slot;
            (d.Count, d.FirstIndex, d.BaseVertex) = _dSrc[slot].Whole;
            VkRustRoom(ref k.Blocks, nb + p.BlockBytes);
            if (!VkSkyFill(p, i, in vp, viewport, k.Blocks.AsSpan(nb, p.BlockBytes)))
            {
                d = default;
                continue;
            }
            d.BlockAt = nb;
            d.BlockLen = p.BlockBytes;
            nb += p.BlockBytes;
            VkRustRoom(ref k.Own, no + p.Plan.Length);
            VkRustRoom(ref k.Images, ni + p.Plan.Length);
            d.OwnAt = no;
            d.ImagesAt = ni;
            d.Tex = _skTex[i];
            VkRustOwn(p, s, k.Own, ref no, k.Images, ref ni);
            d.OwnN = no - d.OwnAt;
            d.ImagesN = ni - d.ImagesAt;
            reads.Add(in p.Reads);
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
            DepthStore = (byte)depthStore, Probe = _capturing ? (byte)1 : (byte)0, Ahead = ahead ? (byte)1 : (byte)0,
        };
        RustAlloySkyPassOut o;
        byte rec;
        fixed (RustAlloySkyDome* pd = domes)
        fixed (byte* pb = k.Blocks)
        fixed (ImageBinding* po = k.Own, pi = k.Images)
        {
            var lists = new RustAlloySkyPassLists
            {
                Domes = pd, Blocks = pb, Sampled = po, Images = pi, NDomes = _skyN, NBlocks = nb, NSampled = no, NImages = ni,
            };
            rec = RustHost.cxrs_alloy_sky_record(vk.Handle, &f, &lists, &binds, arena0, &o);
        }
        if (ahead) vk.WakeLinkerIfQueued();
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            VkArenaAbandon(arena0);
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

    /// <summary>Is sky program <paramref name="prog"/> made, with the pipelines that a draw of a mesh of format
    /// <paramref name="fmt"/>, or the sky engine's (<see cref="SkyCoverFmt"/>), takes for this blend? The workers make them, asked for
    /// here and polled once a frame from then on.</summary>
    internal static ContentPoll VkSkyAhead(uint prog, int fmt, int src, int dst)
    {
        VkSkyState k = _vkSky;
        bool cover = fmt == SkyCoverFmt;
        if (k.Dev is not { } vk || _log is not { } log || !cover && _vkc.Dev != vk) return ContentPoll.Waiting;
        VkProg? p = VkSkyHosted(k, prog, ahead: true, log, out bool waits);
        if (waits) return ContentPoll.Waiting;
        if (p == null) return ContentPoll.Refused;
        var d = new RustAlloySkyDome { Prog = VkRustProg(vk, p), Src = (byte)src, Dst = (byte)dst, Cover = cover ? (byte)1 : (byte)0 };
        if (!cover) d.Layout = _vkc.Layouts[fmt];
        var at = (WorldPipe)RustHost.cxrs_alloy_sky_ahead(vk.Handle, &d, (byte)WorldDepth.NearerOrEqual);
        vk.WakeLinkerIfQueued();
        return at switch
        {
            WorldPipe.Made => ContentPoll.Ready, WorldPipe.Building => ContentPoll.Waiting, WorldPipe.Later => ContentPoll.Later,
            _ => ContentPoll.Refused,
        };
    }

    /// <summary>Hosted sky program <paramref name="prog"/> (a GL name) translated for Vulkan, built the first time a
    /// dome asks; null when <see cref="SkyStage"/> does not hold it or Vulkan refused it -- said once per stage, and that
    /// dome then sits the frame out exactly as GL's refusal does. A refused native program stands its stage down.
    /// <paramref name="ahead"/>: the workers build it, and it is null, <paramref name="waits"/>, until they have.</summary>
    private static VkProg? VkSkyHosted(VkSkyState k, uint prog, bool ahead, ExtenderLog log, out bool waits)
    {
        waits = false;
        if (!SkyStage.Hosted(prog, out string vs, out string fs, out bool natVs, out bool natFs, out int stageVs, out int stageFs, out bool cover))
            return null;
        string key = $"{(cover ? "cover " : "")}{(natVs ? StageResources.Prefix : "")}{vs}/{(natFs ? StageResources.Prefix : "")}{fs}";
        if (k.Hosted.TryGetValue(key, out VkProg? hit)) return hit;
        VkProg? p = null;
        int sa = natVs && stageVs >= 0 ? stageVs : (natFs ? stageFs : -1);
        int sb = natVs && stageVs >= 0 && natFs && stageFs >= 0 ? stageFs : -1;
        PairNames names = SkyStage.Names(vs, fs, natVs, natFs, cover);
        if (_vkSky.Dev is { } dev && VkSkyMake(k, dev, key, in names, StageResources.VkImageList(sa, sb), ahead, out waits) is { } sky)
        {
            p = VkProgOf(dev, sky.Got, lit: false);
            if (p != null)
            {
                p.SkyParams = sky.Params;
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
        if (!waits) k.Hosted[key] = p;
        return p;
    }

    /// <summary>The program of sky pair <paramref name="names"/>, held as <paramref name="key"/>: built here or,
    /// <paramref name="ahead"/>, by the workers. One they have not finished when it is needed is built here all the same.</summary>
    private static (ProgGot Got, ContentStage.Param[] Params)? VkSkyMake(VkSkyState k, VkBackend dev, string key, in PairNames names, string images,
                                                                         bool ahead, out bool waits)
    {
        waits = false;
        if (!k.Asked.TryGetValue(key, out ulong set))
        {
            if (!ahead) return SlotPrograms.Sky(dev, in names, images);
            k.Asked[key] = set = SlotPrograms.AskSky(in names, images);
        }
        ContentPoll at = SlotPrograms.Poll(dev, set, all: StageResources.Covered);
        // an unasked one went with its device, and is asked for again
        waits = ahead && at is ContentPoll.Waiting or ContentPoll.Unasked;
        if (waits && at == ContentPoll.Waiting) return null;
        (ProgGot Got, ContentStage.Param[] Params)? made = at switch
        {
            ContentPoll.Ready => RustHost.ProgSetTakeSky(dev.Handle, set),
            ContentPoll.Refused => (new ProgGot(0, Made: false, Embedded: false, Lost: []), []),
            _ => null,
        };
        RustHost.ProgSetDrop(dev.Handle, set);
        k.Asked.Remove(key);
        return waits ? null : made ?? SlotPrograms.Sky(dev, in names, images);
    }

    /// <summary>Dome <paramref name="i"/>'s terms into <paramref name="into"/>, its program's block: the camera, the dome's own
    /// tint and textures, its material's parameters and the engine's state. False when Rust refused the fill.</summary>
    private static bool VkSkyFill(VkProg p, int i, in Matrix4x4 vp, int* viewport, Span<byte> into)
    {
        Vector3 tint = _skTint[i];
        var t = new RustAlloySkyTerms
        {
            // stock's sky reads the inverse view's translation column alone, so the eye position is the whole of it
            Vp = vp, ViewInv = Matrix4x4.CreateTranslation(_eyePos),
            Global = new Vector4(tint, _skAlpha[i]), Tint = tint, SkyFog = SceneFog.SkyBand,
            Viz = _capturing ? 0 : _lightViz, Capture = _capturing ? _planar ? 2 : 1 : 0,
            TexMask = _skTexMask[i], NoiseBound = FrameSnapshot.Noise != 0 ? 1 : 0,
        };
        int count = Math.Min(p.SkyParams.Length, ContentStage.SkyMaxLanes);
        if (count > 0)
        {
            Span<ContentTable.PoolEntry> on = stackalloc ContentTable.PoolEntry[1];
            Span<Vector4> values = stackalloc Vector4[count];
            on.Clear();
            values.Clear();
            ContentRows.Fill(on, values, _skMtr[i], p.SkyParams.AsSpan(0, count), Seam.MaterialParams.ContentOverrides(_skObj[i]));
            for (int k = 0; k < count; k++)
            {
                int lane = p.SkyParams[k].Lane;
                if ((uint)lane >= ContentStage.SkyMaxLanes) continue;
                t.LanesUsed.Set(lane);
                if ((ContentTable.MaskWord(on, k) & ContentTable.MaskBit(k)) != 0) t.LanesOn.Set(lane);
                t.Lanes[lane] = values[k];
            }
        }
        FeatureTerms(viewport[2], viewport[3], out RustAlloyFeatTerms f);
        return VkEffectInto(p, in t, &f, into);
    }
}
