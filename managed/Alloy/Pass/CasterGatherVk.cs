using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// <see cref="CasterGather"/> on Vulkan: the same two compute stages over the same staged records and the same
/// bounds, recorded into the shadow bracket's command list. The buffers, the pipelines, the <c>CxGather</c> block
/// and the recording are Rust's (<c>cx_alloy::caster_gather</c>); this compiles the two stages, hands Rust the
/// frame's records, splices what it records, and serves the callers from the state Rust published with its last
/// answer. The geometric caster bounds are the pass's own; the colour-cull bounds are the generation the previous
/// build published, the bracket running ahead of this build's.
/// </summary>
internal static unsafe partial class CasterGatherVk
{
    /// <summary>The shim's side on one device: the check's own list, whether the stages loaded and the check ran,
    /// and the copy of what Rust published with its last answer.</summary>
    private sealed class GatherVkState
    {
        public VkBackend? Dev;
        public ExtenderLog? Log;
        /// <summary>The on-device check's own list; the frame's is the shadow bracket's.</summary>
        public CommandList? Cmds;
        /// <summary>The stages loaded and the on-device check (when on) agreed.</summary>
        public bool Checked;
        /// <summary>The stages did not build or the on-device check disagreed: the bake stands down, loudly.</summary>
        public bool Failed;
        public RustAlloyGatherView View;
    }

    private static GatherVkState _s = new();

    /// <summary>Room for the fixture's uploads and dispatches; the frame's own list is the bracket's.</summary>
    private const int ArenaBytes = 8192;

    /// <summary>An operation's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its
    /// last try, and the record that lands. A loop past it is a Rust answer that never settles: the operation sits
    /// out.</summary>
    private const int MaxRounds = 72;

    private const string ViewLabel = "CasterGatherVk caster cull", LayerLabel = "CasterGatherVk layered caster cull";

    /// <summary>The staged source is non-empty and the dispatches are armed.</summary>
    internal static bool Active => _s.View.Active != 0;

    /// <summary>Forget the frame's staging: a frame that stages nothing
    /// bakes empty views rather than the previous frame's world.</summary>
    internal static void Stand()
    {
        if (_s.Dev?.Fake != null) { (_s.View.Active, _s.View.DynamicReady) = (0, 0); return; }
        fixed (RustAlloyGatherView* v = &_s.View) RustHost.cxrs_alloy_caster_gather_stand(0, v);
    }

    internal static void StandDynamic()
    {
        if (_s.Dev?.Fake != null) { _s.View.DynamicReady = 0; return; }
        fixed (RustAlloyGatherView* v = &_s.View) RustHost.cxrs_alloy_caster_gather_stand(1, v);
    }

    /// <summary>The per-view set's five-word commands and per-batch counts, the pair the last
    /// <see cref="Dispatch"/> wrote.</summary>
    internal static BufferId Commands => new(_s.View.Commands);
    internal static BufferId Counts => new(_s.View.Counts);

    /// <summary>...and the layered set's, the pair the last <see cref="DispatchLayer"/> wrote.</summary>
    internal static BufferId LayerCommands => new(_s.View.LayerCommands);
    internal static BufferId LayerCounts => new(_s.View.LayerCounts);

    /// <summary>The view table the layered depth stages read their fit matrix and layer out of.</summary>
    internal static BufferId Views => new(_s.View.Views);

    /// <summary>The caster cull's own fixture on a device with no game behind it, for the goldens: the same build and
    /// the same <see cref="DeviceCheck"/> a session runs at its first bake, on <paramref name="vk"/>.</summary>
    internal static void GoldenCheck(VkBackend vk, Checker check, ExtenderLog log)
        => check.Expect(Ensure(vk, log), "the caster cull builds on this device and its fixture agrees with the reference list");

    /// <summary>The device's two stages, then the on-device check, once per device. False (logged) when the device
    /// refused one or the check disagreed: the caller stands the whole bake down.</summary>
    internal static bool Ensure(VkBackend vk, ExtenderLog log)
    {
        Adopt(vk);
        var s = _s;
        s.Log = log;
        if (s.Failed) return false;
        if (s.Checked) return true;
        if (!Load(vk))
        {
            s.Failed = true;
            return false;
        }
        s.Checked = true;
        if (!SelfCheckGuard.Enabled && !Renderer.GpuDebug.Boot) return true;
        s.Cmds = new CommandList("vulkan caster gather check", ArenaBytes, log);
        if (DeviceCheck(vk, log)) return true;
        s.Failed = true;
        fixed (RustAlloyGatherView* v = &s.View) RustHost.cxrs_alloy_caster_gather_fail(vk.Handle, v);
        log.Always("CasterGatherVk: the device's caster cull DISAGREES with the reference list (DeviceCheck above)");
        return false;
    }

    /// <summary>A new device starts the shim's side over; Rust's follows on its first call with it.</summary>
    private static void Adopt(VkBackend vk)
    {
        if (_s.Dev != vk) _s = new GatherVkState { Dev = vk, Log = _s.Log };
    }

    /// <summary>Both stages into Rust. They are embedded, so each load is the last: Rust stands the bake down (and says so
    /// once) on a refusal. Cold: once per device.</summary>
    private static bool Load(VkBackend vk)
        => SlotPrograms.Dispatch(vk, RustHost.PassCasterGather, RustHost.GatherSlotView).Code == 0
         & SlotPrograms.Dispatch(vk, RustHost.PassCasterGather, RustHost.GatherSlotLayer).Code == 0;

    /// <summary>An operation's inputs: the receiver frustum and the colour cull's published bounds.</summary>
    private static RustAlloyGatherArgs Args(byte op, int n)
    {
        var a = new RustAlloyGatherArgs
        {
            Op = op, N = n, AppendFrom = -1,
            Sph = CullPassVk.PublishedSpheres.Value, SphN = CullPassVk.PublishedSphereSlots,
        };
        for (int i = 0; i < CasterGather.Planes.Length; i++)
            a.Planes[i] = new Vector4(CasterGather.Planes[i].Normal, CasterGather.Planes[i].Offset);
        return a;
    }

    /// <summary>One operation run to its answer into <paramref name="cl"/>: stages loaded and room made as Rust asks,
    /// its recording spliced. True when the operation did what it was asked (Rust's <c>ok</c>).</summary>
    private static bool Run(VkBackend vk, CommandList cl, RustAlloyGatherArgs a, void* data, long dataLen,
                            ReadOnlySpan<int> dirty, out RustAlloyGatherOut o)
    {
        if (vk.Fake is { } fake) return RunForCheck(fake, a, (nint)data, dirty, out o);
        RustAlloyGatherOut r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            a.LastTry = lastTry ? (byte)1 : (byte)0;
            byte st;
            fixed (int* d = dirty)
                st = RustHost.cxrs_alloy_caster_gather_record(vk.Handle, &a, (byte*)data, (nuint)dataLen, d, (nuint)dirty.Length, &r);
            _s.View = r.View;
            if (st == RustHost.PassRecorded)
            {
                cl.AppendRust(r.Bytes);
                if (r.Binds > 0) VkBindTally.Count(VkBindBy.Casters, r.Binds);
                break;
            }
            if (st == RustHost.PassNeedPrograms && _s.Log != null && Load(vk)) continue;
            if (st == RustHost.PassNeedRoom && vk.MakeRoom(r.Room, ref evictions, ref lastTry)) continue;
            break;
        }
        o = r;
        return r.Ok != 0 && (r.Status == RustHost.PassRecorded || r.Status == RustHost.PassIdle);
    }

    /// <summary>The frame's geometric caster bounds into the pass's own buffer, whole: they stand in wherever the
    /// colour cull exempted a bound. The colour cull's own spheres are NOT copied here -- the bake binds
    /// <see cref="CullPassVk.PublishedSpheres"/>, the generation the previous colour build published.</summary>
    internal static void RecordSpheres(VkBackend vk, CommandList cl, Sphere* cast, int slots)
        => RecordSpheres(vk, cl, cast, slots, ReadOnlySpan<int>.Empty, full: true);

    /// <summary>The changed geometric caster bounds into the persistent buffer, as coalesced spans of the dirty
    /// slots and any grown tail, or whole when <paramref name="full"/> or the buffer was remade.</summary>
    internal static void RecordSpheres(VkBackend vk, CommandList cl, Sphere* cast, int slots,
                                       ReadOnlySpan<int> dirty, bool full)
    {
        if (slots <= 0) return;
        Adopt(vk);
        var a = Args(RustHost.GatherOpSpheres, slots);
        if (full) a.Flags = RustHost.GatherFull;
        Run(vk, cl, a, cast, (long)slots * sizeof(Sphere), dirty, out _);
    }

    /// <summary>There is a published colour-cull generation to bind. A generation SHORTER than this frame's
    /// slot count still stands: the dispatches take its length and leave a slot above it exempt from the cull,
    /// so a frame whose ownership table grew bakes rather than sitting out.</summary>
    internal static bool BoundsStanding => !CullPassVk.PublishedSpheres.IsNull;

    /// <summary>Count a bake that sat out for want of any published bounds generation: the n-th to say (the
    /// first, then one per ten seconds of a 60 Hz session), or 0 to say nothing this frame.</summary>
    internal static long NoteNoBounds() => RustHost.cxrs_alloy_caster_gather_note_no_bounds();

    /// <summary>Publish one frame's staging into <paramref name="cl"/>:
    /// the source buffer is persistent and a frame whose caller reports no changed bytes sends nothing.</summary>
    internal static bool Begin(VkBackend vk, CommandList cl, int drawN, int groups, CasterSrcRec* src, bool changed)
        => Begin(vk, cl, drawN, groups, src, full: changed, ReadOnlySpan<int>.Empty, appendFrom: -1);

    /// <summary>Publish one frame's staging into <paramref name="cl"/>, sending only coalesced
    /// <paramref name="dirtyRecs"/> and any appended tail starting at <paramref name="appendFrom"/> when the
    /// persistent source buffer was not remade and <paramref name="full"/> is false.</summary>
    internal static bool Begin(VkBackend vk, CommandList cl, int drawN, int groups, CasterSrcRec* src,
                               bool full, ReadOnlySpan<int> dirtyRecs, int appendFrom)
    {
        var a = Args(RustHost.GatherOpBegin, drawN);
        a.Groups = groups;
        a.AppendFrom = appendFrom;
        if (full) a.Flags = RustHost.GatherFull;
        bool ok = Run(vk, cl, a, src, (long)Math.Max(drawN, 0) * sizeof(CasterSrcRec), dirtyRecs, out var o);
        if (o.Upload == RustHost.GatherUploadSent) CasterGather.Uploads++;
        else if (o.Upload == RustHost.GatherUploadSkipped) CasterGather.UploadsSkipped++;
        return ok;
    }

    /// <summary>This frame's dynamic source, uploaded whole: a few hundred records whose membership moves every
    /// frame by construction. False = there is none, and a dynamic view falls back to the full source.</summary>
    internal static bool DynamicSource(VkBackend vk, CommandList cl, int drawN, CasterSrcRec* src)
        => Run(vk, cl, Args(RustHost.GatherOpDynamic, drawN), src, (long)Math.Max(drawN, 0) * sizeof(CasterSrcRec),
               ReadOnlySpan<int>.Empty, out _);

    /// <summary>Select one view's casters into <paramref name="cl"/>; <paramref name="cull"/> overrides the
    /// <c>/shadow gather</c> dial (the check's). False when nothing was dispatched.</summary>
    internal static bool Dispatch(CommandList cl, Vector3 focus, Vector3 dir, float reach, float along, bool point,
                                  float lodR1, float lodR2, int set, bool receiver, bool dynSrc, int cull = -1)
    {
        if (_s.Dev is not { } vk) return false;
        var a = Args(RustHost.GatherOpView, 0);
        a.Focus = focus; a.Dir = dir; a.Reach = reach; a.Along = along;
        a.LodR1 = lodR1; a.LodR2 = lodR2; a.Set = set;
        a.Cull = cull >= 0 ? cull : CasterGather.Mode != 0 ? 1 : 0;
        a.Flags = (byte)((point ? RustHost.GatherPoint : 0) | (receiver && CasterGather.Receiver != 0 ? RustHost.GatherRx : 0)
                         | (dynSrc ? RustHost.GatherDyn : 0));
        if (!Run(vk, cl, a, null, 0, ReadOnlySpan<int>.Empty, out var o)) return false;
        CasterGather.Views++;
        if (o.DynUsed != 0) CasterGather.DynDispatches++;
        return true;
    }

    /// <summary>Select every queued view's casters in ONE dispatch into <paramref name="cl"/>: the chunk's view
    /// table goes up, the command buffer is sized draws x views (for the frame's widest chunk,
    /// <paramref name="maxViews"/>), and a survivor's <c>baseInstance</c> packs its view index above the ownership
    /// slot.</summary>
    internal static bool DispatchLayer(VkBackend vk, CommandList cl, CasterViewRec* views, int viewN, bool dynSrc,
                                      int maxViews = 0, int cull = -1)
    {
        if (viewN <= 0) return false;
        var a = Args(RustHost.GatherOpLayer, viewN);
        a.MaxViews = maxViews;
        a.Cull = cull >= 0 ? cull : CasterGather.Mode != 0 ? 1 : 0;
        a.Flags = (byte)((CasterGather.Receiver != 0 ? RustHost.GatherRx : 0) | (dynSrc ? RustHost.GatherDyn : 0));
        if (!Run(vk, cl, a, views, (long)viewN * sizeof(CasterViewRec), ReadOnlySpan<int>.Empty, out var o)) return false;
        if (o.DynUsed != 0) CasterGather.DynDispatches++;
        CasterGather.LayerDispatches++; CasterGather.LayerViews += viewN;
        return true;
    }

    /// <summary>The cull on a device with no GPU behind it: whoever checks is handed what Rust would be.</summary>
    private static bool RunForCheck(VkBackend.HeadlessIds fake, in RustAlloyGatherArgs a, nint data, ReadOnlySpan<int> dirty, out RustAlloyGatherOut o)
    {
        o = default;
        if (fake.Gather?.Invoke(a, data, dirty.ToArray()) != true) return false;
        if (a.Op == RustHost.GatherOpBegin) _s.View.Active = 1;
        if (a.Op == RustHost.GatherOpDynamic) _s.View.DynamicReady = 1;
        return true;
    }

    /// <summary>The cull is <paramref name="vk"/>'s from here on, already checked; null is nobody's.</summary>
    internal static void SeatForCheck(VkBackend? vk) => _s = new GatherVkState { Dev = vk, Checked = vk != null };
}
