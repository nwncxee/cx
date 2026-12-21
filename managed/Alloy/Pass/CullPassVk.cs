using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// <see cref="CullPass"/> on Vulkan: the same compute stages over the same source records and spheres, in GL's order --
/// the prepass set against last frame's pyramid (marking what it rejected), the pyramid rebuilt from the prepass
/// depth, the marked draws retested against it, then the colour set against it. The buffers, the pyramid, the
/// pipelines, the <c>CxCull</c> block and the recording are Rust's (<c>cx_alloy::cull</c>); this compiles the four
/// stages, stages the frame's block through Rust, hands it the frame's records, splices what it records, and serves
/// the callers from the state Rust published with its last answer.
/// </summary>
internal static unsafe class CullPassVk
{
    /// <summary>The shim's side on one device: the check's own list, whether the stages loaded and the check ran,
    /// the copy of what Rust published with its last answer, and the inputs the cull site staged for this frame.</summary>
    private sealed class CullVkState
    {
        public VkBackend? Dev;
        public ExtenderLog? Log;
        /// <summary>The on-device check's own list; the frame's is <see cref="VulkanFrame"/>'s.</summary>
        public CommandList? Cmds;
        /// <summary>The stages loaded and the on-device check (when on) agreed.</summary>
        public bool Checked;
        /// <summary>The pipelines did not build or the on-device check disagreed: Alloy has already failed, loudly.</summary>
        public bool Failed;
        public RustAlloyCullView View;
        /// <summary>This frame's list, staged at the cull site; <see cref="Groups"/> 0 means nothing to cut.</summary>
        public CullSrcRec[]? Records;
        public Sphere[]? Spheres;
        public CullBox[]? Boxes;
        /// <summary>The staged bounds are this pass's to publish: a world pass's are, a capture pass's are not.</summary>
        public bool Publish;
        public int Groups, DrawN, SphereSlots;
        /// <summary>The block Rust staged for this frame, kept for the per-draw detail mirror
        /// (<see cref="ResolveDrawLod(in CullSrcRec, in Sphere, out int, out int, out int)"/>).</summary>
        public CullBlock Block;
    }

    private static CullVkState _s = new();

    /// <summary>This port's output sets: the prepass's (which writes the hi-Z verdicts), the colour pass's, the
    /// retest's (the prepass's stale rejections the fresh pyramid clears), and the planar mirror's own.</summary>
    private const int Prepass = CullPass.PhasePrepass, Colour = CullPass.PhaseColour, Retest = CullPass.PhaseRetest,
                      Mirror = CullPass.PhaseMirror;

    /// <summary>The sets a pass draws.</summary>
    internal const int PhasePrepass = Prepass, PhaseColour = Colour, PhaseRetest = Retest, PhaseMirror = Mirror;

    /// <summary>The prepass cull marked draws the stale pyramid rejected: the frame retests them once it is rebuilt.</summary>
    internal static bool RetestPending => _s.View.RetestPending != 0;

    /// <summary>The cull recorded this frame's sets; read by the passes after it, false when it staged nothing.</summary>
    internal static bool Ran => _s.View.Ran != 0;

    /// <summary>Phase <paramref name="p"/>'s five-word draw commands, one per staged draw.</summary>
    internal static BufferId Commands(int p) => new(_s.View.Cmd[p]);

    /// <summary>Phase <paramref name="p"/>'s survivor count per batch, the count an indirect-count draw reads.</summary>
    internal static BufferId Counts(int p) => new(_s.View.Cnt[p]);

    /// <summary>Phase <paramref name="p"/>'s compacted draw-to-record order, on the draw-index point.</summary>
    internal static BufferId Slots(int p) => new(_s.View.Slot[p]);

    /// <summary>The first blended batch: batches below this are opaque/cutout; only batches satisfying
    /// <see cref="IsSortedBatch(int)"/> defer to <c>cx_cullsort_c.glsl</c> (dense, zero-instance tail padding).</summary>
    internal static int CompactBelow => _s.Block.CompactBelow;

    /// <summary>True when batch <paramref name="g"/> runs <c>cx_cullsort_c.glsl</c> (dense back-to-front commands);
    /// false when <c>cx_cull_c.glsl</c> compacts it directly into <see cref="Counts"/> (opaque, cutout, OIT-eligible
    /// blended, water, and additive).</summary>
    internal static bool IsSortedBatch(in CullBlock b, int g)
        => g >= b.CompactBelow && g < b.SortEnd && !(g >= b.NoSortFrom && g < b.NoSortTo);

    /// <inheritdoc cref="IsSortedBatch(in CullBlock, int)"/>
    internal static bool IsSortedBatch(int g) => IsSortedBatch(in _s.Block, g);

    /// <summary>Self-check only: <paramref name="run"/> as though this frame's cull had written
    /// <paramref name="cmd"/>, <paramref name="cnt"/> and <paramref name="slot"/> for every phase, its sorted batches
    /// where <paramref name="block"/> places them. The frame's own state is back when it returns.</summary>
    internal static bool WithFixtureLists(BufferId cmd, BufferId cnt, BufferId slot, in CullBlock block, Func<bool> run)
    {
        CullVkState saved = _s;
        var f = new CullVkState { Dev = saved.Dev, Block = block };
        f.View.Ran = 1;
        for (int p = 0; p < CullPass.PhaseCount; p++) { f.View.Cmd[p] = cmd.Value; f.View.Cnt[p] = cnt.Value; f.View.Slot[p] = slot.Value; }
        _s = f;
        try { return run(); }
        finally { _s = saved; }
    }

    /// <summary>Resolve the draw run <c>cx_cull_c.glsl</c> selected for staged draw <paramref name="src"/> against
    /// <paramref name="sph"/> and <paramref name="box"/> under <paramref name="b"/>, so direct passes depth-testing
    /// against the culled scene depth (highlight mask, glow occluder, mover velocity) draw the same LOD run as the
    /// prepass and colour pass.</summary>
    internal static void ResolveDrawLod(in CullBlock b, in CullSrcRec src, in Sphere sph, in CullBox box, bool ran,
                                        out int count, out int firstIndex, out int baseVertex)
    {
        uint cnt = src.IndexCount, first = src.FirstIndex;
        uint cnt1 = src.IndexCount1 & CullPass.LodCountMask, cnt2 = src.IndexCount2 & CullPass.LodCountMask;
        bool leaf = (src.IndexCount1 | src.IndexCount2) >> CullPass.LodGainShift != 0u;
        uint boxFlags = box.Max.W > 0.5f ? (uint)(box.Max.W + 0.5f) : 0u;
        bool isCharacter = (boxFlags & CullPass.BoxFlagCharacter) != 0u;
        bool isPlayer = (boxFlags & CullPass.BoxFlagPlayer) != 0u;
        bool skipLod = isPlayer && b.PlayerFull != 0;
        float lodPx1 = skipLod ? 0f : (isCharacter ? b.CharLodPx1 : b.LodPx1);
        float lodPx2 = skipLod ? 0f : (isCharacter ? b.CharLodPx2 : b.LodPx2);
        if (ran && !IsSortedBatch(in b, (int)src.Batch)
            && lodPx1 > 0f && b.LodScale > 0f && sph.Radius < 1e29f
            && (cnt1 != 0u || cnt2 != 0u))
        {
            float dx = sph.Center.X - b.Eye.X, dy = sph.Center.Y - b.Eye.Y, dz = sph.Center.Z - b.Eye.Z;
            float dist = MathF.Sqrt(dx * dx + dy * dy + dz * dz);
            if (dist > 0f)
            {
                float px = 2f * (leaf ? MeshLod.LeafRadius : sph.Radius) * b.LodScale / dist;
                if (px < lodPx2 && cnt2 != 0u) { cnt = cnt2; first = src.FirstIndex2; }
                else if (px < lodPx1 && cnt1 != 0u) { cnt = cnt1; first = src.FirstIndex1; }
            }
        }
        count = (int)cnt;
        firstIndex = (int)first;
        baseVertex = (int)src.BaseVertex;
    }

    /// <inheritdoc cref="ResolveDrawLod(in CullBlock, in CullSrcRec, in Sphere, in CullBox, bool, out int, out int, out int)"/>
    internal static void ResolveDrawLod(in CullBlock b, in CullSrcRec src, in Sphere sph, bool ran,
                                        out int count, out int firstIndex, out int baseVertex)
        => ResolveDrawLod(in b, in src, in sph, default, ran, out count, out firstIndex, out baseVertex);

    /// <inheritdoc cref="ResolveDrawLod(in CullBlock, in CullSrcRec, in Sphere, in CullBox, bool, out int, out int, out int)"/>
    internal static void ResolveDrawLod(in CullSrcRec src, in Sphere sph, in CullBox box,
                                        out int count, out int firstIndex, out int baseVertex)
        => ResolveDrawLod(in _s.Block, in src, in sph, in box, Ran, out count, out firstIndex, out baseVertex);

    /// <inheritdoc cref="ResolveDrawLod(in CullBlock, in CullSrcRec, in Sphere, in CullBox, bool, out int, out int, out int)"/>
    internal static void ResolveDrawLod(in CullSrcRec src, in Sphere sph,
                                        out int count, out int firstIndex, out int baseVertex)
        => ResolveDrawLod(in _s.Block, in src, in sph, default, Ran, out count, out firstIndex, out baseVertex);

    private static bool HasSortedBatches(in CullBlock b, int groups)
    {
        int from = Math.Max(b.CompactBelow, 0);
        int to = Math.Min(b.SortEnd, groups);
        return from < to && !(b.NoSortFrom <= from && b.NoSortTo >= to);
    }

    /// <summary>The bounds generation most recently published. The shadow bracket records ahead of this frame's
    /// build, so this is the PREVIOUS frame's bounds there -- which is what the bake culls against by design. Null
    /// until a build has published one.</summary>
    internal static BufferId PublishedSpheres => new(_s.View.Sph);

    /// <summary>...and how many slots that generation holds: a bake naming a higher slot has no bound for it.</summary>
    internal static int PublishedSphereSlots => _s.View.SphSlots;

    /// <summary>Publish <paramref name="sph"/> (and optional tight AABB <paramref name="boxes"/>) whole as this build's
    /// bounds generation: the ring advances and the slot it moves to takes the bytes, so the slot it left is still
    /// the one a bake recorded before this build reads. False when the device refused a buffer.</summary>
    internal static bool PublishSpheres(VkBackend vk, CommandList cl, ReadOnlySpan<Sphere> sph,
                                        ReadOnlySpan<CullBox> boxes = default)
    {
        Adopt(vk);
        var a = new RustAlloyCullArgs { Op = RustHost.CullOpPublish, SphereSlots = sph.Length, BoxN = boxes.Length };
        return Run(vk, cl, a, default, sph, boxes, default, default);
    }

    /// <summary>The mirror-plane height that clips nothing: only the planar reflection's dispatch sets one.</summary>
    private const float NoClipPlane = -1e30f;

    /// <summary>Room for the fixture's uploads, blocks and binds; the frame's own list is <see cref="VulkanFrame"/>'s.</summary>
    private const int ArenaBytes = 16384;

    /// <summary>An operation's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its
    /// last try, and the record that lands. A loop past it is a Rust answer that never settles: the operation sits
    /// out.</summary>
    private const int MaxRounds = 72;

    /// <summary>Stage this frame's draw list for <see cref="Record"/>. Zero groups (a probe capture, or
    /// <c>/alloy cull 0</c>) stages no list, so none from an older pass stays armed -- but a world pass still
    /// publishes its bounds, which the shadow bake reads whether or not this pass cuts anything with them. The
    /// block is Rust's (<c>cx_alloy::cull::stage</c>) from the knob values read here.</summary>
    internal static void Stage(int groups, int drawN, CullSrcRec[] src, Sphere[] sph, int sphereSlots,
                               float lodScale, int compactBelow, Vector3 eye, Matrix4x4* vp,
                               CullBox[]? boxes = null, int noSortFrom = 0, int noSortTo = 0, int sortEnd = -1)
    {
        var s = _s;
        s.Spheres = sph; s.Boxes = boxes; s.SphereSlots = sphereSlots;
        s.Publish = groups > 0 && drawN > 0;
        s.Groups = CullPass.Mode > CullPass.ModeOff && drawN > 0 ? groups : 0;
        if (s.Groups <= 0) return;
        s.Records = src; s.DrawN = drawN;
        bool fogCull = CullPass.FogCull;
        float opaque = fogCull ? SceneFog.OpaqueDistance() : float.PositiveInfinity;
        Vector3 origin = SceneFog.Origin(out bool radial);
        var a = new RustAlloyCullStage
        {
            Vp = *vp, Eye = eye, LodScale = lodScale, FogOrigin = origin, FogOpaque = opaque,
            LodPx = CullPass.LodPx, Px1 = Lod.Px1.V, Px2 = Lod.Px2.V, Bias = Lod.Bias.V, SmallPx = Lod.SmallPx.V,
            HlodDist = Lod.HlodDist.V, DrawN = drawN, Groups = groups, CompactBelow = compactBelow,
            NoSortFrom = noSortFrom, NoSortTo = noSortTo, SortEnd = sortEnd,
            CharPx1 = Lod.CharPx1.V, CharPx2 = Lod.CharPx2.V,
            LodOn = MeshLod.On ? (byte)1 : (byte)0, Hlod = Lod.Hlod.V ? (byte)1 : (byte)0,
            Radial = radial ? (byte)1 : (byte)0, FogCull = fogCull ? (byte)1 : (byte)0,
            CharsOn = Lod.Chars.V ? (byte)1 : (byte)0, PlayerFull = Lod.PlayerFull.V ? (byte)1 : (byte)0,
        };
        SceneFog.CullBankInputs(ref a);
        RustAlloyCullBlock block;
        RustHost.cxrs_alloy_cull_stage(&a, &block);
        s.Block = Unsafe.BitCast<RustAlloyCullBlock, CullBlock>(block);
    }

    /// <summary>Record the staged bounds' publish, the list's upload and the prepass set into <paramref name="cl"/>,
    /// ahead of anything that reads them; the colour set waits for <see cref="RecordColour"/>. False (logged) when
    /// the device refused the pass: the frame has no other visibility test, so the caller fails Alloy.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, ExtenderLog log, int srcVer = -1, int dirtyFrom = 0)
    {
        if (!Ensure(vk, log)) return false;
        var s = _s;
        int groups = s.Records != null ? s.Groups : 0;
        bool publish = s.Publish && s.Spheres != null;
        s.Groups = 0;
        s.Publish = false;
        var a = new RustAlloyCullArgs
        {
            Op = RustHost.CullOpFrame, Block = Unsafe.BitCast<CullBlock, RustAlloyCullBlock>(s.Block),
            Groups = groups, DrawN = s.DrawN, SrcVer = srcVer, DirtyFrom = dirtyFrom, Flags = Occlusion(),
        };
        if (CullPass.Retest) a.Flags |= RustHost.CullRetest;
        ReadOnlySpan<int> prev = default, curr = default;
        ReadOnlySpan<Sphere> sph = default;
        ReadOnlySpan<CullBox> boxes = default;
        if (publish)
        {
            AlloyRenderer.TakeCullSphereDirty(out prev, out curr, out bool full);
            a.Flags |= RustHost.CullPublish;
            if (full) a.Flags |= RustHost.CullFull;
            sph = s.Spheres.AsSpan(0, s.SphereSlots);
            boxes = s.Boxes != null ? s.Boxes.AsSpan(0, Math.Min(s.SphereSlots, s.Boxes.Length)) : default;
            a.SphereSlots = sph.Length;
            a.BoxN = boxes.Length;
        }
        ReadOnlySpan<CullSrcRec> src = groups > 0 ? s.Records.AsSpan(0, s.DrawN) : default;
        return Run(vk, cl, a, src, sph, boxes, prev, curr);
    }

    /// <summary><c>alloy.cull</c> asks for the occlusion test.</summary>
    private static byte Occlusion() => CullPass.Mode >= CullPass.ModeHiZ ? RustHost.CullOcclude : (byte)0;

    /// <summary>The retest set into <paramref name="cl"/>: what the stale pyramid rejected, against the one
    /// <see cref="BuildHiZ"/> just made. Only when <see cref="RetestPending"/>.</summary>
    internal static void RecordRetest(CommandList cl)
    {
        if (_s.Dev is { } vk && Ran && RetestPending)
            Run(vk, cl, new RustAlloyCullArgs { Op = RustHost.CullOpRetest, Flags = Occlusion() }, default, default, default, default, default);
    }

    /// <summary>The colour set into <paramref name="cl"/>, against this frame's pyramid when one was built.</summary>
    internal static void RecordColour(CommandList cl)
    {
        if (_s.Dev is { } vk && Ran)
            Run(vk, cl, new RustAlloyCullArgs { Op = RustHost.CullOpColour, Flags = Occlusion() }, default, default, default, default, default);
    }

    /// <summary>The planar mirror's own set into <paramref name="cl"/>: this frame's list against the mirrored
    /// view-projection, from <paramref name="eye"/>, with everything wholly below <paramref name="clipZ"/> dropped and
    /// the sub-pixel test at the mirror target's <paramref name="lodScale"/>. False = draw the staged list, which is
    /// also the first mirror frame of a session: that one asks for the set the next upload allocates.</summary>
    internal static bool RecordMirror(CommandList cl, in Matrix4x4 vp, Vector3 eye, float clipZ, float lodScale)
    {
        if (_s.Dev is not { } vk || !Ran) return false;
        var a = new RustAlloyCullArgs { Op = RustHost.CullOpMirror, Vp = vp, Eye = eye, ClipZ = clipZ, LodScale = lodScale };
        return Run(vk, cl, a, default, default, default, default, default);
    }

    /// <summary>The cull's own fixture on a device with no game behind it, for the goldens: the same build and the
    /// same <see cref="DeviceCheck"/> a session runs at its first frame, on <paramref name="vk"/>.</summary>
    internal static void GoldenCheck(VkBackend vk, Checker check, ExtenderLog log)
        => check.Expect(Ensure(vk, log), "the cull builds on this device and its fixture agrees with the reference list");

    /// <summary>A new device starts the shim's side over, staging included; Rust's follows on its first call with it.</summary>
    private static void Adopt(VkBackend vk)
    {
        if (_s.Dev != vk) _s = new CullVkState { Dev = vk, Log = _s.Log };
    }

    /// <summary>The device's pipelines and constant resources, then the on-device check, once per device.</summary>
    private static bool Ensure(VkBackend vk, ExtenderLog log)
    {
        Adopt(vk);
        var s = _s;
        s.Log = log;
        if (s.Failed) return false;
        if (s.Checked) return true;
        s.Cmds ??= new CommandList("vulkan cull check", ArenaBytes, log);
        if (!Run(vk, s.Cmds, new RustAlloyCullArgs { Op = RustHost.CullOpEnsure }, default, default, default, default, default))
        {
            s.Failed = true;
            // Rust says a refusal once itself; an ensure that ran out of room has not been said yet
            if (s.View.Failed == 0) log.Always("CullPassVk: the device REFUSED the cull's pipelines or constants (logged above)");
            return false;
        }
        if ((SelfCheckGuard.Enabled || Renderer.GpuDebug.Boot) && !DeviceCheck(vk, log))
        {
            s.Failed = true;
            fixed (RustAlloyCullView* v = &s.View) RustHost.cxrs_alloy_cull_fail(vk.Handle, v);
            log.Always("CullPassVk: the device's cull DISAGREES with the reference draw list (DeviceCheck above)");
            return false;
        }
        s.Checked = true;
        return true;
    }

    private static string HiZCs => ShaderSource.Get("cx_hiz_c.glsl");

    /// <summary>The first line of every embedded stage; a variant's define goes right after it.</summary>
    private const string VersionLine = VkGlsl.Version;

    /// <summary>The stages Rust asked for (<paramref name="need"/>, a bit per slot), compiled and handed over. The
    /// stages are embedded, so each load is the last: Rust fails the cull (and says so once) on a refusal, empty
    /// SPIR-V included. Cold: once per device.</summary>
    private static bool Load(VkBackend vk, ExtenderLog log, byte need)
    {
        bool ok = true;
        if ((need & 1 << RustHost.CullSlotCull) != 0)
            ok &= LoadStage(vk, RustHost.CullSlotCull, CullPass.CullCs, "CullPassVk frustum cull", log);
        if ((need & 1 << RustHost.CullSlotSort) != 0)
            ok &= LoadStage(vk, RustHost.CullSlotSort, CullPass.SortCs, "CullPassVk back-to-front rank sort", log);
        if ((need & 1 << RustHost.CullSlotHiZFirst) != 0)
            ok &= LoadStage(vk, RustHost.CullSlotHiZFirst, HiZCs.Replace(VersionLine, VersionLine + "#define CX_HIZ_FIRST\n"),
                            "CullPassVk hi-Z first level", log);
        if ((need & 1 << RustHost.CullSlotHiZ) != 0)
            ok &= LoadStage(vk, RustHost.CullSlotHiZ, HiZCs, "CullPassVk hi-Z level", log);
        return ok;
    }

    private static bool LoadStage(VkBackend vk, byte slot, string glsl, string label, ExtenderLog log)
    {
        byte[]? spirv = VulkanToolchain.Compile(VkBackend.Translate(glsl), label, ShaderStage.Compute, out string error);
        if (spirv == null) log.Always($"CullPassVk: {label} did not compile -- {error}");
        spirv ??= [];
        fixed (byte* p = spirv)
            return RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassCull, slot, p, (nuint)spirv.Length, null, 0, 1) == 0;
    }

    /// <summary>One operation run to its answer into <paramref name="cl"/>: stages loaded and room made as Rust asks,
    /// its recording spliced. Only its first try drops what a prior recording retired. True when the operation did
    /// what it was asked (Rust's <c>ok</c>).</summary>
    private static bool Run(VkBackend vk, CommandList cl, RustAlloyCullArgs a, ReadOnlySpan<CullSrcRec> src,
                            ReadOnlySpan<Sphere> sph, ReadOnlySpan<CullBox> boxes, ReadOnlySpan<int> prev,
                            ReadOnlySpan<int> curr)
    {
        RustAlloyCullOut r = default;
        int evictions = 0;
        bool lastTry = false;
        byte flags = a.Flags;
        ReadOnlySpan<byte> srcBytes = MemoryMarshal.AsBytes(src), sphBytes = MemoryMarshal.AsBytes(sph),
                           boxBytes = MemoryMarshal.AsBytes(boxes);
        fixed (byte* ps = srcBytes) fixed (byte* pp = sphBytes) fixed (byte* pb = boxBytes)
        fixed (int* pv = prev) fixed (int* pc = curr)
        {
            var d = new RustAlloyCullData
            {
                Src = ps, SrcLen = (nuint)srcBytes.Length, Sph = pp, SphLen = (nuint)sphBytes.Length,
                Boxes = pb, BoxesLen = (nuint)boxBytes.Length, Prev = pv, PrevN = (nuint)prev.Length,
                Curr = pc, CurrN = (nuint)curr.Length,
            };
            for (int round = 0; round < MaxRounds; round++)
            {
                a.LastTry = lastTry ? (byte)1 : (byte)0;
                a.Flags = round == 0 ? (byte)(flags | RustHost.CullFirst) : flags;
                byte st = RustHost.cxrs_alloy_cull_record(vk.Handle, &a, &d, &r);
                _s.View = r.View;
                if (st == RustHost.PassRecorded)
                {
                    cl.AppendRust(r.Bytes);
                    if (r.Binds > 0) VkBindTally.Count(VkBindBy.Compute, r.Binds);
                    break;
                }
                if (st == RustHost.PassNeedPrograms && _s.Log is { } log && Load(vk, log, r.Need)) continue;
                if (st == RustHost.PassNeedRoom && vk.MakeRoom(r.Room, ref evictions, ref lastTry)) continue;
                break;
            }
        }
        return r.Ok != 0 && (r.Status == RustHost.PassRecorded || r.Status == RustHost.PassIdle);
    }

    /// <summary>The max-depth pyramid from <paramref name="depth"/> (<paramref name="w"/> x <paramref name="h"/>, drawn
    /// under the staged view-projection) into <paramref name="cl"/>: half
    /// size, each texel the max of the 3x3 under it. It is this frame's for the retest and colour sets and next frame's
    /// stale one for its prepass. Nothing when the cull did not run or hi-Z is off.</summary>
    internal static void BuildHiZ(VkBackend vk, CommandList cl, ImageId depth, int w, int h)
    {
        var a = new RustAlloyCullArgs { Op = RustHost.CullOpHiZ, Depth = depth.Value, W = w, H = h, Flags = Occlusion() };
        Run(vk, cl, a, default, default, default, default, default);
    }

    /// <summary>A prior frame's pyramid in <paramref name="pyr"/> is no longer tested against once <paramref name="moved"/>
    /// has run between two frames' follows. Rust's follow on a counter of its own: the live cull is left alone.</summary>
    internal static bool DropsForCheck(VkBackend vk, ImageId pyr, Action moved)
    {
        int seen = 0;
        RustHost.cxrs_alloy_cull_follow(vk.Handle, pyr.Value, &seen);
        moved();
        return RustHost.cxrs_alloy_cull_follow(vk.Handle, pyr.Value, &seen) != 0;
    }

    // ---- The on-device check's fixture steps: each one Rust operation into the check's own list ----

    /// <summary>The fixture's list uploaded whole into sets sized for <paramref name="drawN"/> draws in
    /// <paramref name="groups"/> batches.</summary>
    private static bool FixUpload(VkBackend vk, CommandList cl, int groups, int drawN, CullSrcRec[] src)
        => Run(vk, cl, new RustAlloyCullArgs { Op = RustHost.CullOpFixUpload, Groups = groups, DrawN = drawN },
               src, default, default, default, default);

    /// <summary>Phase <paramref name="p"/>'s dispatches under the fixture's block <paramref name="b"/>.</summary>
    private static bool FixPhase(VkBackend vk, CommandList cl, int p, int groups, in CullBlock b, bool occlude)
    {
        var a = new RustAlloyCullArgs
        {
            Op = RustHost.CullOpFixPhase, Block = Unsafe.BitCast<CullBlock, RustAlloyCullBlock>(b), Phase = p,
            Groups = groups, Flags = occlude ? RustHost.CullOcclude : (byte)0,
        };
        return Run(vk, cl, a, default, default, default, default, default);
    }

    /// <summary>The pyramid reduced from <paramref name="depth"/>, as the prior frame's when <paramref name="stale"/>,
    /// drawn under <paramref name="b"/>'s view.</summary>
    private static bool FixReduce(VkBackend vk, CommandList cl, ImageId depth, in CullBlock b, bool stale)
    {
        var a = new RustAlloyCullArgs
        {
            Op = RustHost.CullOpFixReduce, Block = Unsafe.BitCast<CullBlock, RustAlloyCullBlock>(b), Depth = depth.Value,
            Flags = stale ? RustHost.CullStale : (byte)0,
        };
        return Run(vk, cl, a, default, default, default, default, default);
    }

    /// <summary>The pyramid at <paramref name="w"/> x <paramref name="h"/>, remade on a resize.</summary>
    private static bool FixPyramid(VkBackend vk, int w, int h)
        => Run(vk, _s.Cmds!, new RustAlloyCullArgs { Op = RustHost.CullOpFixPyramid, W = w, H = h },
               default, default, default, default, default);

    /// <summary>The mirror's ask set to <paramref name="asked"/>, and its set dropped when <paramref name="drop"/>.</summary>
    private static void FixAsk(VkBackend vk, bool asked, bool drop = false)
        => Run(vk, _s.Cmds!, new RustAlloyCullArgs
        {
            Op = RustHost.CullOpFixAsk, Phase = asked ? 1 : 0, Flags = drop ? RustHost.CullDropMirror : (byte)0,
        }, default, default, default, default, default);

    /// <summary>The fixture's pyramid no longer this frame's or a prior one's, and no retest pending.</summary>
    private static void FixClear(VkBackend vk)
        => Run(vk, _s.Cmds!, new RustAlloyCullArgs { Op = RustHost.CullOpFixClear }, default, default, default, default, default);

    /// <summary>The cull on this device over a fixed ten-draw list, read back and held against <see cref="CullPass"/>'s
    /// parity fixture. Oracle: the hand-counted survivors, slots and order that fixture asserts, written out again here.</summary>
    private static bool DeviceCheck(VkBackend vk, ExtenderLog log)
    {
        var check = new Checker(log, "CullPassVk.DeviceCheck");
        const int drawN = 10, groups = 3;
        ReadOnlySpan<int> start = [0, 0, 0, 3, 3, 3, 6, 6, 6, 6];
        var src = new CullSrcRec[drawN];
        var sph = new Sphere[drawN];
        for (int n = 0; n < drawN; n++)
        {
            CullPass.Pack(ref src[n], 30 + n, 2 * n, n, n, Math.Min(n / 3, groups - 1), start[n]);
            sph[n] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
        }
        sph[1].Center.X = 500f;
        sph[4].Radius = AlloyRenderer.NeverCull;
        sph[5].Radius = 0.001f;
        sph[7].Center.Z = -30f;
        sph[8].Center.Z = -30f;
        sph[9].Center.X = 500f;
        Matrix4x4 vp = Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0, 0, -10), Vector3.UnitY)
                     * Matrix4x4.CreatePerspectiveFieldOfView(1.0f, 1.0f, 1f, 100f);
        var b = new CullBlock { DrawN = drawN, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 2, SortEnd = groups };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[groups];
        var slot = new int[drawN];
        var cmd = new DrawCmdRec[drawN];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;

        check.Expect(_s.View.Cmd[Mirror] == 0 && _s.View.Cmd[Colour] != 0,
            "no mirror has asked yet, so the frame's phases hold their sets and the mirror's is not allocated");
        check.Expect(cnt[0] == 2 && cnt[1] == 3 && cnt[2] == 3,
            $"survivors per batch are 2, 3, 3 (got {cnt[0]}, {cnt[1]}, {cnt[2]}): the off-frustum draws 1 and 9 are dropped, nothing else");
        check.Expect((slot[0], slot[1]) is (0, 2) or (2, 0), "batch 0 compacts draws 0 and 2, in either order");
        check.Expect(Same(slot.AsSpan(3, 3), [3, 4, 5]), "batch 1 keeps draws 3, 4 and 5, in any order");
        check.Expect(slot[6] == 7 && slot[7] == 8 && slot[8] == 6 && slot[9] == 9,
            $"the sorted batch is 7, 8, 6 farthest first with the tie on the lower index, and 9 pads it (got {slot[6]}, {slot[7]}, {slot[8]}, {slot[9]})");
        check.Expect(cmd[9].InstanceCount == 0u && cmd[6].InstanceCount == 1u && cmd[7].InstanceCount == 1u && cmd[8].InstanceCount == 1u,
            "the dropped sorted draw is a zero-instance command behind three single-instance survivors");
        bool ranges = true;
        foreach (int o in (ReadOnlySpan<int>)[0, 1, 3, 4, 5, 6, 7, 8, 9])
        {
            int d = slot[o];
            ranges &= d >= 0 && d < drawN && cmd[o].Count == (uint)(30 + d) && cmd[o].FirstIndex == (uint)d
                   && cmd[o].BaseVertex == (uint)d && cmd[o].BaseInstance == 0u;
        }
        check.Expect(ranges, "every command is its own draw's count 30+n, first index n, base vertex n");

        // LOD: 540 px per unit at unit depth (1080 rows, 90 degrees), 1 px threshold -- the speck goes, NeverCull stays
        b.LodPx = 1f; b.LodScale = 540f;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(cnt[1] == 2 && Same(slot.AsSpan(3, 2), [3, 4]), $"a sub-pixel draw is LOD-culled and 3, 4 survive (got {cnt[1]})");
        check.Expect(cnt[2] == 3, "...and nothing in the sorted batch, which runs no LOD test");
        b.LodPx = 0f; b.LodScale = 0f;
        if (!MirrorPhase(vk, check, src, sph, ref b)) return false;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(_s.View.Cmd[Mirror] == 0,
            "an upload after the mirror fixture buys no mirror set: the ask is a session's own, so one that never "
            + "reflects holds no output set and its first mirror frame is the frame that asks");
        if (!Occlusion(vk, check, src, sph, ref b)) return false;
        if (!TightBoxOcclusionCheck(vk, check, vp)) return false;
        if (!LodDeviceCheck(vk, check, vp)) return false;
        if (!OitNoSortDeviceCheck(vk, check, vp)) return false;
        if (!HlodAndSmallPropDeviceCheck(vk, check, vp)) return false;
        log.Info(check.Ok ? "CullPassVk.DeviceCheck: passed" : "CullPassVk.DeviceCheck: FAILED -- see above");
        return check.Ok;
    }

    /// <summary>One fixture submit, then the colour set read back into the three arrays.</summary>
    private static bool Run(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b,
                            uint[] cnt, int[] slot, DrawCmdRec[] cmd, CullBox[]? boxes = null)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        bool ran = PublishSpheres(vk, cl, sph, boxes != null ? boxes.AsSpan() : default)
                && FixUpload(vk, cl, cnt.Length, src.Length, src)
                && FixPhase(vk, cl, Prepass, cnt.Length, in b, false) && FixPhase(vk, cl, Colour, cnt.Length, in b, false)
                && vk.Submit(cl);
        check.Expect(ran, "the fixture's submit runs");
        bool read = ran
            && vk.ReadBack(Counts(Colour), MemoryMarshal.AsBytes(cnt.AsSpan()))
            && vk.ReadBack(Slots(Colour), MemoryMarshal.AsBytes(slot.AsSpan()))
            && vk.ReadBack(Commands(Colour), MemoryMarshal.AsBytes(cmd.AsSpan()));
        check.Expect(!ran || read, "the colour set reads back");
        return read;
    }

    /// <summary>The fixture's mirror plane: above the near spheres, below the two at 30 units, so those two are
    /// wholly past it.</summary>
    private const float MirrorClipZ = -10.5f;
    /// <summary>The fixture's mirror target divisor, the sub-pixel radius it culls at that scale and the full-size
    /// scale it survives at.</summary>
    private const int MirrorRes = 8;
    private const float MirrorLodRadius = 0.05f, MirrorLodScale = 540f;

    /// <summary>The mirror phase on this device. Oracle: hand-worked -- the clip drops the two draws whose spheres lie
    /// wholly past the plane, a mirrored view facing the other way keeps only the never-culled one, the colour set is
    /// untouched either way, and the mirror's own LOD scale drops a draw the full-size view keeps.</summary>
    private static bool MirrorPhase(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        bool asked = _s.View.MirrorAsked != 0;
        try { return MirrorBornSmall(vk, check, src, sph, ref b) && MirrorRuns(vk, check, src, sph, ref b); }
        finally
        {
            // The live state is the session's: a fixture that left the ask latched would buy every session a
            // mirror set, and one sized for the fixture's ten draws, which the frame's own list overruns.
            FixAsk(vk, asked, drop: true);
        }
    }

    /// <summary>The fixture's short list: its first four draws, in two batches.</summary>
    private const int ShortDraws = 4, ShortGroups = 2;

    /// <summary>A mirror first asked on a frame with fewer draws and batches than an earlier frame had, then a frame
    /// back at the full list. Oracle: hand-worked -- the mirror set holds all ten commands and three counts, and with no
    /// clip plane and the frame's own view it keeps what the colour set keeps, 2, 3, 3.</summary>
    private static bool MirrorBornSmall(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        FixAsk(vk, true);
        bool born = FixUpload(vk, cl, ShortGroups, ShortDraws, src) && vk.Submit(cl);
        check.Expect(born && _s.View.Cmd[Mirror] != 0, "a mirror that asks on a shorter list has its set from that upload on");
        if (!born) return false;
        const int Groups = 3;
        var col = new uint[Groups];
        var mir = new uint[Groups];
        CullBlock m = b;
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(mir[0] == 2 && mir[1] == 3 && mir[2] == 3,
            $"back on the full list the mirror set counts all three batches: 2, 3, 3 (got {mir[0]}, {mir[1]}, {mir[2]})");
        var cmd = new DrawCmdRec[src.Length];
        bool whole = vk.ReadBack(Commands(Mirror), MemoryMarshal.AsBytes(cmd.AsSpan()));
        check.Expect(whole, $"the mirror set holds a command for each of the {src.Length} draws an indirect draw reads");
        var slot = new uint[src.Length];
        bool slots = vk.ReadBack(Slots(Mirror), MemoryMarshal.AsBytes(slot.AsSpan()));
        check.Expect(slots, $"the mirror set holds a slot for each of the {src.Length} draws a mirror draw reads");
        return whole && slots;
    }

    /// <inheritdoc cref="MirrorPhase"/>
    private static bool MirrorRuns(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        const int Groups = 3;
        var col = new uint[Groups];
        var mir = new uint[Groups];
        CullBlock m = b;
        m.ClipZ = MirrorClipZ;
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(_s.View.Cmd[Mirror] != 0, "a mirror that asked has its own set from the next upload on");
        check.Expect(mir[0] == 2 && mir[1] == 3 && mir[2] == 1,
            $"the mirror drops the two draws wholly past its plane: 2, 3, 1 survive (got {mir[0]}, {mir[1]}, {mir[2]})");
        check.Expect(col[0] == 2 && col[1] == 3 && col[2] == 3,
            $"...and the colour set the frame draws from is untouched: 2, 3, 3 (got {col[0]}, {col[1]}, {col[2]})");

        m = b;
        // the mirrored camera turned to face the other way: every sphere but the never-culled one is behind it
        m.Vp = Matrix4x4.CreateLookAt(Vector3.Zero, new Vector3(0, 0, 10), Vector3.UnitY)
             * Matrix4x4.CreatePerspectiveFieldOfView(1.0f, 1.0f, 1f, 100f);
        CullPass.Planes(in m.Vp, m.Planes, Vector3.Zero);
        if (!MirrorRun(vk, check, src, sph, ref b, ref m, col, mir)) return false;
        check.Expect(mir[0] == 0 && mir[1] == 1 && mir[2] == 0,
            $"behind the mirrored camera only the never-culled draw survives (got {mir[0]}, {mir[1]}, {mir[2]})");
        check.Expect(col[0] == 2 && col[1] == 3 && col[2] == 3,
            $"...while the same spheres stay in the colour set: 2, 3, 3 (got {col[0]}, {col[1]}, {col[2]})");

        float keep = sph[0].Radius;
        sph[0].Radius = MirrorLodRadius;
        CullBlock full = b;
        full.LodPx = 1f;
        full.LodScale = MirrorLodScale;
        m = full;
        m.LodScale = MirrorLodScale / MirrorRes;
        bool ok = MirrorRun(vk, check, src, sph, ref full, ref m, col, mir);
        sph[0].Radius = keep;
        if (!ok) return false;
        check.Expect(col[0] == 2 && mir[0] == 1,
            $"a draw too small to see in a 1/{MirrorRes} mirror is culled there and kept full size (got {col[0]}, {mir[0]})");
        return true;
    }

    /// <summary>One fixture submit of the prepass and colour sets under <paramref name="b"/> and the mirror set under
    /// <paramref name="mirror"/>, in that order, then both counts read back -- the frame's own order, so a mirror phase
    /// that trod on the colour set's buffers shows up here.</summary>
    private static bool MirrorRun(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b,
                                  ref CullBlock mirror, uint[] col, uint[] mir)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        FixAsk(vk, true);
        bool ran = PublishSpheres(vk, cl, sph) && FixUpload(vk, cl, col.Length, src.Length, src)
                && FixPhase(vk, cl, Prepass, col.Length, in b, false) && FixPhase(vk, cl, Colour, col.Length, in b, false)
                && FixPhase(vk, cl, Mirror, col.Length, in mirror, false)
                && vk.Submit(cl);
        check.Expect(ran, "the mirror fixture's submit runs");
        bool read = ran
            && vk.ReadBack(Counts(Colour), MemoryMarshal.AsBytes(col.AsSpan()))
            && vk.ReadBack(Counts(Mirror), MemoryMarshal.AsBytes(mir.AsSpan()));
        check.Expect(!ran || read, "the colour and mirror sets both read back");
        return read;
    }

    /// <summary>The fixture's source depth: 64x64, reduced to a 32x32 pyramid.</summary>
    private const int FixtureDepth = 64;

    /// <summary>The pyramid and the retest on this device. Oracle: hand-worked verdicts for the fixture's spheres
    /// (every one at least 9 units out, so its nearest depth is past 0.5) against a reversed depth of all 1 (a wall at
    /// the near plane hides all but the never-culled draw), and all 0 save one 1 texel (nothing hides).</summary>
    private static bool Occlusion(VkBackend vk, Checker check, CullSrcRec[] src, Sphere[] sph, ref CullBlock b)
    {
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, FixtureDepth, FixtureDepth, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "cull hi-Z fixture depth"));
        check.Expect(!depth.IsNull && FixPyramid(vk, FixtureDepth / 2, FixtureDepth / 2), "the fixture's depth and pyramid exist");
        if (!check.Ok) { vk.Destroy(depth); return false; }
        var wall = new float[FixtureDepth * FixtureDepth];
        var open = new float[wall.Length];
        Array.Fill(wall, 1f);
        open[FixtureDepth * FixtureDepth / 2 + FixtureDepth / 2] = 1f;
        int groups = 3;
        var cnt = new uint[groups];
        var slot = new int[src.Length];
        bool ok = true;

        ok &= Fixture(vk, check, depth, wall, src, sph, ref b, Colour, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1 && slot[3] == 4 && cnt[2] == 0,
            $"behind a wall at the near plane only the never-culled draw 4 survives (got {cnt[0]}, {cnt[1]}, {cnt[2]})");
        ok &= Fixture(vk, check, depth, open, src, sph, ref b, Colour, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 3 && cnt[2] == 3,
            $"with one near texel in an open depth the max hides nothing: 2, 3, 3 survive (got {cnt[0]}, {cnt[1]}, {cnt[2]})");

        ok &= Fixture(vk, check, depth, wall, src, sph, ref b, Prepass, true, cnt, slot);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1 && cnt[2] == 3 && RetestPending,
            $"against a stale wall the prepass keeps draw 4 and the untested sorted batch, and asks for a retest (got {cnt[0]}, {cnt[1]}, {cnt[2]})");
        ok &= Fixture(vk, check, depth, open, src, sph, ref b, Retest, false, cnt, slot);
        check.Expect(!ok || cnt[0] == 2 && cnt[1] == 2 && cnt[2] == 0 && Same(slot.AsSpan(0, 2), [0, 2]) && Same(slot.AsSpan(3, 2), [3, 5]),
            $"the retest against the open pyramid draws exactly the stale rejects 0, 2, 3, 5 (got {cnt[0]}, {cnt[1]}, {cnt[2]})");

        FixClear(vk);
        vk.Destroy(depth);
        return ok;
    }

    /// <summary>One occlusion fixture submit: <paramref name="texels"/> into the depth, reduced into the pyramid (as the
    /// prior frame's when <paramref name="stale"/>), phase <paramref name="p"/> run, its set read back.</summary>
    private static bool Fixture(VkBackend vk, Checker check, ImageId depth, float[] texels, CullSrcRec[] src, Sphere[] sph,
                                ref CullBlock b, int p, bool stale, uint[] cnt, int[] slot, CullBox[]? boxes = null)
    {
        CommandList cl = _s.Cmds!;
        cl.Reset();
        bool ran = vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(texels.AsSpan()))
                && PublishSpheres(vk, cl, sph, boxes != null ? boxes.AsSpan() : default)
                && FixUpload(vk, cl, cnt.Length, src.Length, src)
                && FixReduce(vk, cl, depth, in b, stale) && FixPhase(vk, cl, p, cnt.Length, in b, true)
                && vk.Submit(cl);
        check.Expect(ran, $"the occlusion fixture's phase {p} submit runs");
        bool read = ran && vk.ReadBack(Counts(p), MemoryMarshal.AsBytes(cnt.AsSpan())) && vk.ReadBack(Slots(p), MemoryMarshal.AsBytes(slot.AsSpan()));
        check.Expect(!ran || read, $"phase {p}'s set reads back");
        return read;
    }

    /// <summary>Tight world-AABB + exact 2x2 Hi-Z + elongated horizon multi-tap on device: a wide flat ground tile
    /// tucked below a near horizon wall (with open sky 0.0 reversed-Z above row 32) is occluded by its tight AABB,
    /// whereas the identical draw using sphere fallback (2r cube) leaks into sky and survives.</summary>
    private static bool TightBoxOcclusionCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        ImageId depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, FixtureDepth, FixtureDepth, 1, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "cull tight-box depth"));
        check.Expect(!depth.IsNull && FixPyramid(vk, FixtureDepth / 2, FixtureDepth / 2), "tight-box depth and pyramid exist");
        if (!check.Ok) { vk.Destroy(depth); return false; }
        // Bottom half (rows 0..31) = near wall at reversed-Z 0.95 (GL depth 0.05); top half (rows 32..63) = open sky 0.0 (GL depth 1.0).
        var horizon = new float[FixtureDepth * FixtureDepth];
        horizon.AsSpan(0, FixtureDepth * (FixtureDepth / 2)).Fill(0.95f);
        var src = new CullSrcRec[2];
        CullPass.Pack(ref src[0], 30, 0, 0, 0, 0, 0);
        CullPass.Pack(ref src[1], 30, 0, 0, 1, 1, 1);
        var sph = new Sphere[2];
        sph[0] = new Sphere { Center = new Vector3(0f, -2f, -10f), Radius = 4.13f };
        sph[1] = sph[0];
        var boxes = new CullBox[2];
        // Draw 0: tight wide flat ground tile strictly below the horizon wall (width 8m, height 0.4m).
        boxes[0] = new CullBox { Min = new Vector4(-4f, -2.2f, -11f, 0f), Max = new Vector4(4f, -1.8f, -9f, 0f) };
        // Draw 1: zero box -> falls back to sphere cube [-4.13..+4.13], whose top reaches y=+2.13 (open sky).
        boxes[1] = default;
        var b = new CullBlock { DrawN = 2, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 2, SortEnd = 2 };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[2];
        var slot = new int[2];
        bool ok = Fixture(vk, check, depth, horizon, src, sph, ref b, Colour, false, cnt, slot, boxes);
        check.Expect(!ok || cnt[0] == 0 && cnt[1] == 1,
            $"tight flat AABB below horizon wall is occluded while sphere-cube fallback leaks into sky (got tight={cnt[0]}, sphere={cnt[1]})");
        FixClear(vk);
        vk.Destroy(depth);
        return ok;
    }

    /// <summary>GPU mesh LOD command substitution: near keeps LOD0, mid switches to LOD1, far switches to LOD2,
    /// an absent LOD2 falls back cleanly to LOD1, and character/player tags follow character thresholds.</summary>
    private static bool LodDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        const int n = 8;
        var src = new CullSrcRec[n];
        var sph = new Sphere[n];
        var boxes = new CullBox[n];
        // 4 and 5: leaf-card levels, picked as a sphere of MeshLod.LeafRadius and handing their gain to the draw as baseInstance
        CullPass.Pack(ref src[4], 100, 20, 4, 4, 0, 0, 50, 400, 20, 600, 144, 168);
        CullPass.Pack(ref src[5], 100, 20, 5, 5, 0, 0, 50, 400, 20, 600, 144, 168);
        sph[4] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // as 12.5 m: px = 337 -> LOD0
        sph[5] = new Sphere { Center = new Vector3(0f, 0f, -95f), Radius = 1f };  // as 12.5 m: px = 142 -> LOD1
        CullPass.Pack(ref src[0], 100, 20, 0, 0, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[1], 100, 20, 1, 1, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[2], 100, 20, 2, 2, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[3], 100, 20, 3, 3, 0, 0, 50, 400, 0, 0);
        CullPass.Pack(ref src[6], 100, 20, 6, 6, 0, 0, 50, 400, 20, 600);
        CullPass.Pack(ref src[7], 100, 20, 7, 7, 0, 0, 50, 400, 20, 600);
        sph[0] = new Sphere { Center = new Vector3(0f, 0f, -5f), Radius = 1f };   // px = 216 -> LOD0
        sph[1] = new Sphere { Center = new Vector3(0f, 0f, -15f), Radius = 1f };  // px = 72  -> LOD1
        sph[2] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // px = 27  -> LOD2
        sph[3] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // px = 27, no LOD2 -> LOD1
        sph[6] = new Sphere { Center = new Vector3(0f, 0f, -15f), Radius = 1f };  // px = 72, char (50/20) -> LOD0
        sph[7] = new Sphere { Center = new Vector3(0f, 0f, -40f), Radius = 1f };  // px = 27, player (full=1) -> LOD0
        boxes[6].Max.W = CullPass.BoxFlagCharacter;
        boxes[7].Max.W = CullPass.BoxFlagCharacter | CullPass.BoxFlagPlayer;
        var b = new CullBlock
        {
            DrawN = n, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1,
            LodScale = 540f, LodPx1 = 150f, LodPx2 = 40f,
            CharLodPx1 = 50f, CharLodPx2 = 20f, PlayerFull = 1,
        };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[1];
        var slot = new int[n];
        var cmd = new DrawCmdRec[n];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd, boxes)) return false;
        bool ok = cnt[0] == n;
        for (int o = 0; o < n && ok; o++)
        {
            int d = slot[o];
            (uint wantCnt, uint wantFirst) = d switch
            {
                0 or 6 or 7 => (100u, 10u),
                1 => (50u, 200u),
                2 => (20u, 300u),
                3 or 5 => (50u, 200u),
                4 => (100u, 10u),
                _ => (0u, 0u),
            };
            uint wantGain = d == 5 ? 144u : 0u;
            ResolveDrawLod(in b, in src[d], in sph[d], in boxes[d], ran: true, out int rCnt, out int rFirst, out int rBase);
            ok &= cmd[o].Count == wantCnt && cmd[o].FirstIndex == wantFirst && cmd[o].InstanceCount == 1u
               && cmd[o].BaseInstance == wantGain
               && rCnt == (int)cmd[o].Count && rFirst == (int)cmd[o].FirstIndex && rBase == (int)cmd[o].BaseVertex;
        }
        check.Expect(ok, "GPU mesh LOD selects LOD0 near, LOD1 mid, LOD2 far, falls back to LOD1 when LOD2 is absent, honors character/player flags, picks a leaf-card level by distance and hands the draw its gain, and matches ResolveDrawLod");
        return ok;
    }

    /// <summary>Order-independent batches ([NoSortFrom, NoSortTo) OIT and >= SortEnd water/additive) compact directly
    /// without running cx_cullsort_c.glsl, while decals and OIT sit-outs outside that span still rank-sort.</summary>
    private static bool OitNoSortDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        // Pure order-independent case: 3 batches (0=opaque, 1=OIT, 2=additive), HasSortedBatches == false.
        const int drawN = 6, groups = 3;
        var src = new CullSrcRec[drawN];
        var sph = new Sphere[drawN];
        for (int g = 0; g < groups; g++)
        {
            int d0 = g * 2, d1 = d0 + 1;
            CullPass.Pack(ref src[d0], 30 + d0, 0, d0, d0, g, d0);
            CullPass.Pack(ref src[d1], 30 + d1, 0, d1, d1, g, d0);
            sph[d0] = new Sphere { Center = new Vector3(0f, 0f, -10f), Radius = 1f };
            sph[d1] = new Sphere { Center = new Vector3(500f, 0f, -10f), Radius = 1f }; // off-frustum
        }
        var b = new CullBlock
        {
            DrawN = drawN, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane,
            CompactBelow = 1, NoSortFrom = 1, NoSortTo = 2, SortEnd = 2,
        };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        check.Expect(!HasSortedBatches(in b, groups) && !IsSortedBatch(in b, 1) && !IsSortedBatch(in b, 2),
            "order-independent OIT and additive batches report HasSortedBatches == false");
        var cnt = new uint[groups];
        var slot = new int[drawN];
        var cmd = new DrawCmdRec[drawN];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd)) return false;
        check.Expect(cnt[0] == 1 && cnt[1] == 1 && cnt[2] == 1
                  && slot[0] == 0 && slot[2] == 2 && slot[4] == 4
                  && cmd[2].Count == 32u && cmd[2].InstanceCount == 1u
                  && cmd[4].Count == 34u && cmd[4].InstanceCount == 1u,
            $"OIT and additive batches compact directly when rank sort is skipped (got cnt={cnt[0]},{cnt[1]},{cnt[2]})");
        return check.Ok;
    }

    /// <summary>HLOD member (mode 1) vs proxy (mode 2) clean handoff at uHlodDist with zero overlap/gap, plus
    /// small-prop clutter screen-size culling (uSmallPx).</summary>
    private static bool HlodAndSmallPropDeviceCheck(VkBackend vk, Checker check, Matrix4x4 vp)
    {
        const int n = 4;
        var src = new CullSrcRec[n];
        var sph = new Sphere[n];
        var boxes = new CullBox[n];
        for (int k = 0; k < n; k++)
        {
            CullPass.Pack(ref src[k], 30 + k, 0, k, k, 0, 0);
            sph[k] = new Sphere { Center = new Vector3(0f, 0f, -20f), Radius = 1f };
        }
        // Chunk (0,0) centre=(20,20) cd=28.3m < 60m -> member 0 kept, proxy 1 culled.
        // Chunk (2,0) centre=(100,20) cd=102m >= 60m -> member 2 culled, proxy 3 kept.
        boxes[0].Min.W = CullPass.EncodeHlod(0, 0, CullPass.HlodMember);
        boxes[1].Min.W = CullPass.EncodeHlod(0, 0, CullPass.HlodProxy);
        boxes[2].Min.W = CullPass.EncodeHlod(2, 0, CullPass.HlodMember);
        boxes[3].Min.W = CullPass.EncodeHlod(2, 0, CullPass.HlodProxy);
        var b = new CullBlock { DrawN = n, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1, HlodDist = 60f };
        CullPass.Planes(in vp, b.Planes, Vector3.Zero);
        var cnt = new uint[1];
        var slot = new int[n];
        var cmd = new DrawCmdRec[n];
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd, boxes)) return false;
        check.Expect(cnt[0] == 2 && Same(slot.AsSpan(0, 2), [0, 3]),
            $"HLOD at uHlodDist=60m keeps near member 0 and far proxy 3 with zero overlap/gap (got cnt={cnt[0]})");

        b.HlodDist = 0f;
        if (!Run(vk, check, src, sph, ref b, cnt, slot, cmd, boxes)) return false;
        check.Expect(cnt[0] == 2 && Same(slot.AsSpan(0, 2), [0, 2]),
            $"HLOD off (uHlodDist=0) keeps both members 0, 2 and hides both proxies (got cnt={cnt[0]})");

        // Small-prop clutter culling: r=0.2 at z=-50, LodScale=540 -> screen radius = 2.16 px.
        // With LodPx=0.5, SmallPx=3.5: draw 0 (clutter Max.W=1) is culled; draw 1 (non-clutter Max.W=0) and
        // draw 2 (character Max.W=2) survive.
        var spSrc = new CullSrcRec[3];
        var spSph = new Sphere[3];
        var spBox = new CullBox[3];
        for (int k = 0; k < 3; k++)
        {
            CullPass.Pack(ref spSrc[k], 30, 0, k, k, 0, 0);
            spSph[k] = new Sphere { Center = new Vector3(0f, 0f, -50f), Radius = 0.2f };
        }
        spBox[0].Max.W = CullPass.BoxFlagSmallProp;
        spBox[1].Max.W = 0f;
        spBox[2].Max.W = CullPass.BoxFlagCharacter;
        var sb = new CullBlock
        {
            DrawN = 3, Vp = vp, PyrVp = vp, ClipZ = NoClipPlane, CompactBelow = 1, SortEnd = 1,
            LodPx = 0.5f, LodScale = 540f, SmallPx = 3.5f,
        };
        CullPass.Planes(in vp, sb.Planes, Vector3.Zero);
        var spCnt = new uint[1];
        var spSlot = new int[3];
        var spCmd = new DrawCmdRec[3];
        if (!Run(vk, check, spSrc, spSph, ref sb, spCnt, spSlot, spCmd, spBox)) return false;
        check.Expect(spCnt[0] == 2 && Same(spSlot.AsSpan(0, 2), [1, 2]),
            $"small-prop clutter under uSmallPx is culled while equal-radius non-clutter and character draws survive (got cnt={spCnt[0]})");
        return check.Ok;
    }

    /// <summary>The same values in any order: a compacting batch's survivors land in atomic order.</summary>
    private static bool Same(Span<int> got, ReadOnlySpan<int> want)
    {
        Span<int> g = stackalloc int[got.Length];
        got.CopyTo(g);
        g.Sort();
        return g.SequenceEqual(want);
    }
}
