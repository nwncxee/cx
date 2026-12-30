using System;
using System.Numerics;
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
    /// <summary>The probe on one device as the shim sees it, replaced whole with the device: Rust's view of its targets
    /// (read after each ensure, drop and filter, never per draw) and the capture's time slicing.</summary>
    private sealed class VkProbeState
    {
        public VkBackend? Dev;
        public RustAlloyProbeView View;
        /// <summary>The prefiltered cube the lit stages sample, and its trilinear sampler.</summary>
        public ImageId Tex => new(View.Tex);
        public SamplerId Trilinear => new(View.Smp);
        /// <summary>In-progress live time-sliced capture step: -1 idle, 0..5 rendering one face into the capture, 6
        /// running Rust's box+GGX+SH9 filter and publishing into <see cref="Tex"/> and the SH9 block.</summary>
        public int SliceFace = -1;
        public Vector3 SliceOrigin;
        public float SliceFar;
        public bool SliceDome;
        public ulong SliceAreaEpoch;
        public int SliceRevokeGen;
    }

    private static VkProbeState _vkProbe = new();

    /// <summary>Drop compiled environment-probe compute stages on <paramref name="vk"/> while preserving probe targets and
    /// SH buffer; a stand-down lifts with them.</summary>
    private static void VkProbeDropPrograms(VkBackend vk)
    {
        VkProbeState s = _vkProbe;
        if (s.Dev != vk) return;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassProbe);
        VkProbeView(vk, s);
    }

    /// <summary>Rust's view of the probe on <paramref name="vk"/>, cached for the lit stages' binds.</summary>
    private static void VkProbeView(VkBackend vk, VkProbeState s)
    {
        RustAlloyProbeView v;
        if (RustHost.cxrs_alloy_probe_view(vk.Handle, &v) != 0) s.View = v;
    }

    /// <summary>The SH9 block's bytes: nine vec4 and the capture origin (<c>cx_core::alloy::pass::probe::SH_BYTES</c>).</summary>
    private const int VkProbeShBytes = 10 * 16;
    /// <summary>Rounds of programs and room one ensure may take before the capture waits a frame.</summary>
    private const int VkProbeMaxRounds = 72;
    /// <summary>Arena a single-frame capture may need: six faces of opaque binds. Less than this left, the capture waits a frame.</summary>
    private const int VkProbeArenaNeed = 1 << 20;
    /// <summary>Arena headroom required for one time-sliced probe face (1/6 of a full capture plus margin).</summary>
    private const int VkProbeFaceArenaNeed = 256 << 10;
    /// <summary>Number of cubemap faces captured before the filter/publish slice runs.</summary>
    private const int VkProbeFaceCount = 6;

    /// <summary>Do this pass's lit stages read the probe? Not while capturing it (the planar mirror does, as on GL).</summary>
    private static bool VkProbeLive => (!_capturing || _planar) && EnvProbe.Ready && _vkProbe.View.Failed == 0 && _vkProbe.View.Tex != 0;

    /// <summary>The probe's mip count as the pass block carries it: 0 = no probe for this pass.</summary>
    private static float VkProbeMips => VkProbeLive ? _vkProbe.View.Mips : 0f;

    /// <summary>The SH9 block for the <see cref="UboSlots.ProbeSh"/> point, or null when the probe is not live.</summary>
    private static BufferBinding? VkProbeSh(uint binding)
        => binding == UboSlots.ProbeSh && VkProbeLive ? new BufferBinding(binding, new BufferId(_vkProbe.View.Sh), 0, VkProbeShBytes) : null;

    /// <summary>A capture, when <see cref="EnvProbe.Wanted"/> asks for one: into <paramref name="cl"/> after the frame's own
    /// passes, which have read the previous cube. Under a load hold (<see cref="VkBackend.UnderHold"/>) all six faces and
    /// filter run in one frame; during live play the capture is time-sliced across seven frames (one face per frame into
    /// <see cref="VkProbeState.Cap"/>, filter + publish on frame 6) while keeping the previous published cube live.</summary>
    private static void VkProbeCapture(VkBackend vk, CommandList cl, VkColourState c, int* viewport, float far, bool lightingOn, ExtenderLog log)
    {
        VkProbeState s = VkProbeOwner(vk);
        VkProbeFollow(vk, s);
        if (!lightingOn || s.View.Failed != 0) { s.SliceFace = -1; return; }
        if (s.SliceFace >= 0 && (s.SliceAreaEpoch != AreaClock.Epoch || s.SliceRevokeGen != EnvProbe.RevokeGen
                                 || !EnvProbe.On || LightmapBake.Held))
            s.SliceFace = -1;

        if (s.SliceFace < 0)
        {
            // under a loading picture a sky still being made sits out, and a cube taken now would go without it
            if (StageResources.Covered && LoadProgress.Builds > 0) return;
            bool domeArrived = EnvProbe.Ready && !_probeDome && _skyN > 0;
            if (!domeArrived && !EnvProbe.Wanted(_eyePos, _frameSeq)) return;
            if (!ProbeLightSettled() || !EnvProbe.LightsSettled(AlloyLights.LastLightCount)) return;
            if (!VkProbeEnsure(vk, s)) return;

            if (vk.UnderHold)
            {
                if (c.ArenaHead->Cap - c.ArenaUsed < VkProbeArenaNeed) return;
                VkProbeCaptureAll(vk, cl, c, s, viewport, far, log);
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
            if (c.ArenaHead->Cap - c.ArenaUsed < VkProbeFaceArenaNeed) return;
            int f = s.SliceFace;
            if (!VkProbeCaptureFace(vk, cl, c, s, viewport, f, s.SliceOrigin, s.SliceFar, log))
            {
                s.SliceFace = -1;
                return;
            }
            s.SliceDome |= _skyN > 0;
            s.SliceFace = f + 1;
            return;
        }

        bool filtered = VkProbeFilter(vk, cl, s, s.SliceOrigin);
        bool sliceDome = s.SliceDome;
        Vector3 sliceOrigin = s.SliceOrigin;
        float sliceFar = s.SliceFar;
        s.SliceFace = -1;
        if (!filtered) return;
        EnvProbe.CommitVkSlice(sliceOrigin, _frameSeq, sliceFar);
        _probeDome = sliceDome;
    }

    private static void VkProbeCaptureAll(VkBackend vk, CommandList cl, VkColourState c, VkProbeState s, int* viewport, float far, ExtenderLog log)
    {
        EnvProbe.BeginVk(_eyePos, _frameSeq, far);
        (float fnear, float ffar) = EnvProbe.FacePlanes;
        bool ok = true;
        for (int f = 0; f < VkProbeFaceCount && ok; f++)
            ok = VkProbeCaptureFace(vk, cl, c, s, viewport, f, EnvProbe.Origin, ffar, log);
        if (ok) ok = VkProbeFilter(vk, cl, s, EnvProbe.Origin);
        if (!ok) return;
        EnvProbe.EndVk();
        _probeDome = _skyN > 0;
    }

    private static bool VkProbeCaptureFace(VkBackend vk, CommandList cl, VkColourState c, VkProbeState s,
                                           int* viewport, int face, Vector3 origin, float ffar, ExtenderLog log)
    {
        // while the eye is still the main view's, as the stages' frame passes ran with it
        StageResources.VkRunProbe(cl, viewport, face);
        long draws = Counters._draws, batches = Counters._batches;
        int builds = LoadProgress.BuildsSoFar;
        Vector3 eye = _eyePos;
        _capturing = true;
        _eyePos = origin;
        bool ok = true;
        try
        {
            (float fnear, _) = EnvProbe.FacePlanes;
            RustAlloyProbeView pv = s.View;
            ImageId cap = new(pv.Cap), depth = new(pv.Depth);
            int* faceVp = stackalloc int[4] { 0, 0, pv.Size, pv.Size };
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
            ReadOnlySpan<ColorAttachment> colors = [new(cap, 0, face, LoadOp.Clear, StoreOp.Store, clear)];
            var faceDepth = new DepthAttachment(depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear);
            ok &= VkWorldFlush(cl, c, arena0, colors, in faceDepth, pv.Size, pv.Size, false, CullPassVk.PhaseColour);
            // the real dome behind the world, parked at this capture's origin; the next face clears this depth
            ok &= VkRecordSky(vk, cl, c, vp, faceVp, fnear, ffar, log, cap, face, depth, StoreOp.DontCare);
        }
        finally
        {
            _capturing = false;
            _eyePos = eye;
            Counters._draws = draws; Counters._batches = batches;
        }
        // the cube is kept, so a face that lacks what waits for its pipeline is taken again
        return ok && LoadProgress.BuildsSoFar == builds;
    }

    /// <summary>Rust's filter over the faces just drawn into <paramref name="cl"/>: the box chain, the GGX levels into the
    /// published cube and the SH9 projection of <paramref name="origin"/>, then the cube handed over to the stages that
    /// sample it. False when nothing was recorded.</summary>
    private static bool VkProbeFilter(VkBackend vk, CommandList cl, VkProbeState s, Vector3 origin)
    {
        var f = new RustAlloyProbeFrame { OriginX = origin.X, OriginY = origin.Y, OriginZ = origin.Z, ZeroUbo = _vkc.ZeroUbo.Value };
        RustAlloyProbeOut o;
        if (RustHost.cxrs_alloy_probe_filter(vk.Handle, &f, &o) != RustHost.PassRecorded) return false;
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(VkBindBy.Effects, o.Binds);
        return true;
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
    private static void VkProbeFollow(VkBackend vk, VkProbeState s) => VkProbeFollowed(s, RustHost.cxrs_alloy_probe_follow(vk.Handle));

    private static void VkProbeFollowed(VkProbeState s, byte bits)
    {
        if ((bits & RustHost.ProbeFollowRevoke) != 0) EnvProbe.Revoke();
        if ((bits & RustHost.ProbeFollowCancel) != 0) s.SliceFace = -1;
    }

    /// <summary>A capture over <paramref name="tex"/> is revoked once <paramref name="moved"/> has run between two
    /// frames' follows; <see cref="EnvProbe.Ready"/> comes back as it was.</summary>
    internal static bool VkProbeRevokesForCheck(VkBackend vk, ImageId tex, Action moved)
    {
        var s = new VkProbeState { Dev = vk };
        int texSeen = 0, capSeen = 0;
        bool was = EnvProbe.Ready;
        try
        {
            VkProbeFollowed(s, RustHost.cxrs_alloy_probe_track_follow(vk.Handle, tex.Value, 0, &texSeen, &capSeen));
            EnvProbe.ReadyForCheck(true);
            moved();
            VkProbeFollowed(s, RustHost.cxrs_alloy_probe_track_follow(vk.Handle, tex.Value, 0, &texSeen, &capSeen));
            return !EnvProbe.Ready;
        }
        finally { EnvProbe.ReadyForCheck(was); }
    }

    /// <summary>The three stages, the two cubes, the face depth and the SH9 block, made by Rust once per device; a
    /// refusal is said once and the probe sits out on Vulkan until a shader reload. Cold: at a capture's start.</summary>
    private static bool VkProbeEnsure(VkBackend vk, VkProbeState s)
    {
        int size = EnvProbe.Size;
        long room = (long)size * size * 6 * 8 * 4 / 3 * 2 + (long)size * size * 4;
        RustAlloyProbeOut o;
        int evictions = 0;
        bool lastTry = false;
        try
        {
            for (int round = 0; round < VkProbeMaxRounds; round++)
            {
                switch (RustHost.cxrs_alloy_probe_ensure(vk.Handle, size, lastTry ? (byte)1 : (byte)0, &o))
                {
                    case RustHost.PassReady:
                        return true;
                    case RustHost.PassNeedPrograms:
                        VkProbeLoad(vk, o.Need);
                        break;
                    case RustHost.PassNeedRoom:
                        if (!vk.MakeRoom(room, ref evictions, ref lastTry)) return false;
                        break;
                    default:
                        return false;
                }
            }
            return false;
        }
        finally { VkProbeView(vk, s); }
    }

    /// <summary>Each stage Rust asks for (a bit per slot in <paramref name="need"/>), loaded; Rust stands the probe down when
    /// nothing of one was taken. Cold: once per device and shader reload.</summary>
    private static void VkProbeLoad(VkBackend vk, byte need)
    {
        for (byte slot = 0; need >> slot != 0; slot++)
            if ((need & 1 << slot) != 0) SlotPrograms.Dispatch(vk, RustHost.PassProbe, slot);
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

}