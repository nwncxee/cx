using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The area's IBL probe (<see cref="EnvProbe"/>) on Vulkan: the opaque set and the dome drawn six more times into a
/// small cube from the camera, at the frame's tail, then its box chain, GGX prefilter and SH9 projection by compute --
/// the cube and the SH9 buffer every lit stage reads from then on. Edges and gates are <see cref="EnvProbe"/>'s.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The probe's targets and stages on one device, replaced whole with the device.</summary>
    private sealed class VkProbeState
    {
        public VkBackend? Dev;
        public bool Tried, Failed, Live;
        /// <summary>The capture with its box chain; the prefiltered cube the lit stages sample; the face depth.</summary>
        public ImageId Cap, Tex, Depth;
        /// <summary>The SH9 block, written as storage by the projection and read as <see cref="UboSlots.ProbeSh"/>.</summary>
        public BufferId Sh;
        public VkDefStage? Box, Ggx, Proj;
        public SamplerId Trilinear;
        public int Size, Mips, POrigin = -1;
        /// <summary>The published and scratch cubes' move-backs as last seen.</summary>
        public int TexMoves, CapMoves;
        /// <summary>In-progress live time-sliced capture step: -1 idle, 0..5 rendering one face into <see cref="Cap"/>,
        /// 6 running box+GGX+SH9 filter and publishing into <see cref="Tex"/>/<see cref="Sh"/>.</summary>
        public int SliceFace = -1;
        public Vector3 SliceOrigin;
        public float SliceFar;
        public bool SliceDome;
        public ulong SliceAreaEpoch;
        public int SliceRevokeGen;
    }

    /// <summary>The GGX prefilter's push block, member for member: the level this dispatch writes, which is the only
    /// term that differs from one level of the chain to the next.</summary>
    private struct VkProbeGgxPush
    {
        public int Level;
    }

    /// <summary><c>cx_probe_ggx</c>'s own push member, beside the field that fills it.</summary>
    private static VkPushTail VkProbeGgxTail()
    {
        var p = new VkProbeGgxPush();
        return VkPushTail.Of<VkProbeGgxPush>(VkPush.Of("int", "uLevel", ref p, ref p.Level));
    }

    private static VkProbeState _vkProbe = new();

    /// <summary>Drop compiled environment-probe compute stages on <paramref name="vk"/> while preserving probe targets and SH buffer.</summary>
    private static void VkProbeDropPrograms(VkBackend vk)
    {
        VkProbeState s = _vkProbe;
        if (s.Dev != vk) return;
        VkDefStageFree(vk, ref s.Box);
        VkDefStageFree(vk, ref s.Ggx);
        VkDefStageFree(vk, ref s.Proj);
        s.Tried = false;
        s.Failed = false;
    }

    /// <summary>The SH9 block's bytes: nine vec4 and the capture origin.</summary>
    private const int VkProbeShBytes = 10 * 16;
    /// <summary>Arena a single-frame capture may need: six faces of opaque binds. Less than this left, the capture waits a frame.</summary>
    private const int VkProbeArenaNeed = 1 << 20;
    /// <summary>Arena headroom required for one time-sliced probe face (1/6 of a full capture plus margin).</summary>
    private const int VkProbeFaceArenaNeed = 256 << 10;
    /// <summary>Number of cubemap faces captured before the filter/publish slice runs.</summary>
    private const int VkProbeFaceCount = 6;

    /// <summary>Do this pass's lit stages read the probe? Not while capturing it (the planar mirror does, as on GL).</summary>
    private static bool VkProbeLive => (!_capturing || _planar) && EnvProbe.Ready && !_vkProbe.Failed && !_vkProbe.Tex.IsNull;

    /// <summary>The probe's mip count as the pass block carries it: 0 = no probe for this pass.</summary>
    private static float VkProbeMips => VkProbeLive ? _vkProbe.Mips : 0f;

    /// <summary>The prefiltered cube for a <c>uProbe</c> declaration, or null when the probe is not live.</summary>
    private static ImageBinding? VkProbeImage(in VkOpaque o)
        => o.Name == "uProbe" && VkProbeLive ? new ImageBinding(o.Binding, _vkProbe.Tex, _vkProbe.Trilinear) : null;

    /// <summary>The SH9 block for the <see cref="UboSlots.ProbeSh"/> point, or null when the probe is not live.</summary>
    private static BufferBinding? VkProbeSh(uint binding)
        => binding == UboSlots.ProbeSh && VkProbeLive ? new BufferBinding(binding, _vkProbe.Sh, 0, VkProbeShBytes) : null;

    /// <summary>A capture, when <see cref="EnvProbe.Wanted"/> asks for one: into <paramref name="cl"/> after the frame's own
    /// passes, which have read the previous cube. Under a load hold (<see cref="VkBackend.UnderHold"/>) all six faces and
    /// filter run in one frame; during live play the capture is time-sliced across seven frames (one face per frame into
    /// <see cref="VkProbeState.Cap"/>, filter + publish on frame 6) while keeping the previous published cube live.</summary>
    private static void VkProbeCapture(VkBackend vk, CommandList cl, VkColourState c, float far, bool lightingOn, ExtenderLog log)
    {
        VkProbeState s = VkProbeOwner(vk);
        VkProbeFollow(vk, s);
        if (!lightingOn || s.Failed) { s.SliceFace = -1; return; }
        if (s.SliceFace >= 0 && (s.SliceAreaEpoch != AreaClock.Epoch || s.SliceRevokeGen != EnvProbe.RevokeGen
                                 || !EnvProbe.On || LightmapBake.Held))
            s.SliceFace = -1;

        if (s.SliceFace < 0)
        {
            bool domeArrived = EnvProbe.Ready && !_probeDome && _skyN > 0;
            if (!domeArrived && !EnvProbe.Wanted(_eyePos, _frameSeq)) return;
            if (!ProbeLightSettled() || !EnvProbe.LightsSettled(AlloyLights.LastLightCount)) return;
            if (!VkProbeEnsure(vk, s, log)) return;

            if (vk.UnderHold)
            {
                if (ArenaCap - c.ArenaUsed < VkProbeArenaNeed) return;
                VkProbeCaptureAll(vk, cl, c, s, far, log);
                return;
            }
            s.SliceFace = 0;
            s.SliceOrigin = _eyePos;
            s.SliceFar = EnvProbe.ClampFar(far);
            s.SliceDome = _skyN > 0;
            s.SliceAreaEpoch = AreaClock.Epoch;
            s.SliceRevokeGen = EnvProbe.RevokeGen;
        }

        if (s.SliceFace < VkProbeFaceCount)
        {
            if (ArenaCap - c.ArenaUsed < VkProbeFaceArenaNeed) return;
            int f = s.SliceFace;
            if (!VkProbeCaptureFace(vk, cl, c, s, f, s.SliceOrigin, s.SliceFar, log))
            {
                s.SliceFace = -1;
                return;
            }
            s.SliceDome |= _skyN > 0;
            s.SliceFace = f + 1;
            return;
        }

        if (ArenaCap - c.ArenaUsed < VkProbeFaceArenaNeed) return;
        bool filtered = VkProbeFilter(cl, s, s.SliceOrigin);
        bool sliceDome = s.SliceDome;
        Vector3 sliceOrigin = s.SliceOrigin;
        float sliceFar = s.SliceFar;
        s.SliceFace = -1;
        if (!filtered) return;
        EnvProbe.CommitVkSlice(sliceOrigin, _frameSeq, sliceFar);
        _probeDome = sliceDome;
        VkProbeSayLive(s, log);
    }

    private static void VkProbeCaptureAll(VkBackend vk, CommandList cl, VkColourState c, VkProbeState s, float far, ExtenderLog log)
    {
        EnvProbe.BeginVk(_eyePos, _frameSeq, far);
        (float fnear, float ffar) = EnvProbe.FacePlanes;
        bool ok = true;
        for (int f = 0; f < VkProbeFaceCount && ok; f++)
            ok = VkProbeCaptureFace(vk, cl, c, s, f, EnvProbe.Origin, ffar, log);
        if (ok) ok = VkProbeFilter(cl, s, EnvProbe.Origin);
        if (!ok) return;
        EnvProbe.EndVk();
        _probeDome = _skyN > 0;
        VkProbeSayLive(s, log);
    }

    private static bool VkProbeCaptureFace(VkBackend vk, CommandList cl, VkColourState c, VkProbeState s,
                                           int face, Vector3 origin, float ffar, ExtenderLog log)
    {
        long draws = Counters._draws, batches = Counters._batches;
        Vector3 eye = _eyePos;
        _capturing = true;
        _eyePos = origin;
        bool ok = true;
        try
        {
            (float fnear, _) = EnvProbe.FacePlanes;
            int* faceVp = stackalloc int[4] { 0, 0, s.Size, s.Size };
            Vector3 k = ProbeClear();
            // alpha 0 = nothing there, infinitely far: the parallax correction leaves the direction alone
            var clear = new Vector4(k, 0f);
            var r = new VkRange(false, true, false, false, VkTargets.Probe, false);
            Matrix4x4 vp = WorldDepth.Fold(EnvProbe.FaceVpAt(origin, face, ffar));
            int arena0 = c.ArenaUsed;
            var b = new VkBound { Tex = -1 };
            // the face's batches gather for Rust, recorded while _capturing still steers their binds
            VkWorldBegin(WorldKindProbe);
            ok &= VkIssue(ref b, 0, _gOpaqueEnd, r, vp, faceVp, fnear, ffar, false);
            ReadOnlySpan<ColorAttachment> colors = [new(s.Cap, 0, face, LoadOp.Clear, StoreOp.Store, clear)];
            var faceDepth = new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear);
            ok &= VkWorldFlush(cl, c, arena0, colors, in faceDepth, s.Size, s.Size, false, CullPassVk.PhaseColour);
            // the real dome behind the world, parked at this capture's origin; the next face clears this depth
            ok &= VkRecordSky(vk, cl, c, vp, faceVp, fnear, ffar, log, s.Cap, face, s.Depth, StoreOp.DontCare);
        }
        finally
        {
            _capturing = false;
            _eyePos = eye;
            Counters._draws = draws; Counters._batches = batches;
        }
        return ok;
    }

    private static void VkProbeSayLive(VkProbeState s, ExtenderLog log)
    {
        if (s.Live) return;
        s.Live = true;
        log.Always($"AlloyRenderer: the Vulkan environment probe is LIVE -- {s.Size}px x 6 faces, {s.Mips} mips, GGX "
                 + "prefiltered and SH9 projected; the faces are lit as the Vulkan forward pass lights (no froxel list)");
    }

    /// <summary>The box chain, the GGX levels into the published cube and the SH9 projection, then the cube handed over
    /// to the stages that sample it. False when the arena is full.</summary>
    private static bool VkProbeFilter(CommandList cl, VkProbeState s, Vector3 origin)
    {
        VkColourState c = _vkc;
        VkDefStage box = s.Box!, ggx = s.Ggx!, proj = s.Proj!;
        int arena0 = c.ArenaUsed;
        Array.Clear(proj.Block);
        LooseBlock.Capture(proj.Members, proj.Block);
        LooseBlock.Set(s.POrigin, [origin.X, origin.Y, origin.Z]);
        LooseBlock.EndCapture();
        int pAt = VkArena(proj.Block);
        if (pAt < 0) return false;
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        cl.SetPipeline(box.Pipe);
        for (int i = 1; i < s.Mips; i++)
        {
            VkProbeBind(cl, s, box, -1, i);
            VkProbeDispatch(cl, s.Size, i);
        }
        cl.SetPipeline(ggx.Pipe);
        for (int i = 0; i < s.Mips; i++)
        {
            VkProbeBind(cl, s, ggx, -1, i);
            var push = new VkProbeGgxPush { Level = i };
            cl.PushConstants(VkGlsl.PushTailAt, MemoryMarshal.AsBytes(new ReadOnlySpan<VkProbeGgxPush>(in push)));
            VkProbeDispatch(cl, s.Size, i);
        }
        cl.SetPipeline(proj.Pipe);
        VkProbeBind(cl, s, proj, pAt, 0);
        cl.Dispatch(1);
        ReadOnlySpan<ImageId> read = [s.Tex];
        cl.ReadImages(read);
        return true;
    }

    /// <summary>One level's 8x8 groups over all six faces.</summary>
    private static void VkProbeDispatch(CommandList cl, int size, int mip)
    {
        int n = (Math.Max(size >> mip, 1) + 7) / 8;
        cl.Dispatch(n, n, 6);
    }

    /// <summary>A filter stage's set 0: its loose block at <paramref name="at"/>, the capture sampled whole, the SH9 block as
    /// storage, and level <paramref name="mip"/> stored -- of the capture for the box (the level below as its source), of
    /// the published cube for the prefilter.</summary>
    private static void VkProbeBind(CommandList cl, VkProbeState s, VkDefStage st, int at, int mip)
    {
        VkColourState c = _vkc;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[2];
        Span<ImageBinding> sampled = stackalloc ImageBinding[2];
        Span<ImageBinding> images = stackalloc ImageBinding[2];
        int nu = 0, ns = 0, nt = 0, ni = 0;
        bool box = st == s.Box;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock when nu < ubo.Length:
                    ubo[nu++] = o.Binding == UboSlots.Loose && at >= 0 ? new BufferBinding(o.Binding, c.Arena, at, st.Block.Length)
                                                                       : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock when ns < ssbo.Length:
                    ssbo[ns++] = new BufferBinding(o.Binding, s.Sh, 0, VkProbeShBytes);
                    break;
                case VkBindKind.StorageImage when ni < images.Length:
                    images[ni++] = box ? new ImageBinding(o.Binding, s.Cap, default, o.Binding == 0 ? mip : mip - 1)
                                       : new ImageBinding(o.Binding, s.Tex, default, mip);
                    break;
                case VkBindKind.Sampled when nt < sampled.Length:
                    sampled[nt++] = new ImageBinding(o.Binding, s.Cap, s.Trilinear);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }

    /// <summary>The probe's state on <paramref name="vk"/>, replaced whole, and the last capture revoked, when the device
    /// is another.</summary>
    private static VkProbeState VkProbeOwner(VkBackend vk)
    {
        VkProbeState s = _vkProbe;
        if (s.Dev == vk) return s;
        _vkProbe = s = new VkProbeState { Dev = vk };
        EnvProbe.Revoke();
        return s;
    }

    /// <summary>The published or scratch cube moved back to device memory and holds nothing: revoke or cancel the in-progress slice.</summary>
    private static void VkProbeFollow(VkBackend vk, VkProbeState s)
    {
        if (vk.MovedBack(ref s.TexMoves, s.Tex)) { EnvProbe.Revoke(); s.SliceFace = -1; }
        if (vk.MovedBack(ref s.CapMoves, s.Cap)) s.SliceFace = -1;
    }

    /// <summary>A capture over <paramref name="tex"/> is revoked once <paramref name="moved"/> has run between two
    /// frames' follows; <see cref="EnvProbe.Ready"/> comes back as it was.</summary>
    internal static bool VkProbeRevokesForCheck(VkBackend vk, ImageId tex, Action moved)
    {
        var s = new VkProbeState { Dev = vk, Tex = tex };
        bool was = EnvProbe.Ready;
        try
        {
            VkProbeFollow(vk, s);
            EnvProbe.ReadyForCheck(true);
            moved();
            VkProbeFollow(vk, s);
            return !EnvProbe.Ready;
        }
        finally { EnvProbe.ReadyForCheck(was); }
    }

    /// <summary>The three stages, the two cubes, the face depth and the SH9 block, once per device; a refusal is said
    /// once and the probe sits the session out on Vulkan.</summary>
    private static bool VkProbeEnsure(VkBackend vk, VkProbeState s, ExtenderLog log)
    {
        if (s.Tried) return !s.Failed;
        s.Tried = true;
        s.Size = EnvProbe.Size;
        s.Mips = EnvProbe.MipsOf(s.Size);
        s.Box = VkDefBuild(vk, "cx_probe_box_c", null, PipeFeatures.Probe + "box chain", log);
        s.Ggx = VkDefBuild(vk, "cx_probe_ggx", null, PipeFeatures.Probe + "GGX prefilter", log, VkProbeGgxTail());
        s.Proj = VkDefBuild(vk, "cx_probe_sh", null, PipeFeatures.Probe + "SH9 projection", log);
        if (s.Proj != null)
            LooseBlock.Resolve(s.Proj.Names, () => s.POrigin = LooseBlock.Loc("uOrigin"));
        const ImageUse cube = ImageUse.Sampled | ImageUse.Storage;
        if (s.Cap.IsNull) s.Cap = vk.CreateImage(new ImageDesc(ImageKind.Cube, Format.Rgba16F, s.Size, s.Size, 1, s.Mips, 1, 1,
                                                               cube | ImageUse.ColorTarget, PipeFeatures.Probe + "capture"));
        if (s.Tex.IsNull) s.Tex = vk.CreateImage(new ImageDesc(ImageKind.Cube, Format.Rgba16F, s.Size, s.Size, 1, s.Mips, 1, 1, cube, "vk probe"));
        if (s.Depth.IsNull) s.Depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, s.Size, s.Size, 1, 1, 1, 1, ImageUse.DepthTarget,
                                                                   PipeFeatures.Probe + "depth"));
        if (s.Sh.IsNull) s.Sh = vk.CreateBuffer(new BufferDesc(VkProbeShBytes, BufferUse.Storage | BufferUse.Uniform, MemoryKind.Device, PipeFeatures.Probe + "sh9"));
        if (s.Trilinear.IsNull) s.Trilinear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Clamp));
        if (s.Box == null || s.Ggx == null || s.Proj == null || s.Cap.IsNull || s.Tex.IsNull || s.Depth.IsNull || s.Sh.IsNull
            || s.Trilinear.IsNull)
        {
            VkProbeDropPrograms(vk);
            s.Tried = true;
            s.Failed = true;
            log.Always("AlloyRenderer: a Vulkan environment probe stage or target was REFUSED (logged above) -- no IBL probe "
                     + "on Vulkan this session (Alloy parts keep direct lighting only)");
            return false;
        }
        return true;
    }
}
