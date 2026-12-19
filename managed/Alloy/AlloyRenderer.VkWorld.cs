using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The opaque world on Vulkan through Rust (<c>cx_alloy::world</c>): the depth prepass and the G-buffer pass. The issue
/// loops still decide each batch -- its program, cut, blend, depth rule and whether it draws at all -- and
/// <see cref="VkBatch"/> hands each one here instead of recording it: the bind is staged in the frame's arena where
/// <see cref="VkBindProgram"/> staged it, and the batch joins the pass's list. <see cref="VkWorldFlush"/> then hands the
/// whole pass to Rust in one call, which makes the pipelines, resolves each bind set and records the render pass, and
/// answers which batches drew; the counters the loops kept are put right for the ones that did not.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass being gathered: its batches, its binds and their own images, and what its programs read, kept
    /// for their capacity across frames.</summary>
    private sealed class VkWorldState
    {
        /// <summary><see cref="VkBatch"/> gathers rather than records.</summary>
        public bool Collecting;
        /// <summary>The pass is the depth prepass, whose batches measure <see cref="_gPrepassed"/>.</summary>
        public bool Prepass;
        /// <summary>The world golden's other side: the batches record through <see cref="VkBatch"/>'s C# body, as
        /// before the pass moved to Rust. Never set outside the golden.</summary>
        public bool CsRecord;
        /// <summary>The draw order the pass's draws read (the cull's slots, or the frame's).</summary>
        public BufferId Slots;
        public int NBatches, NBinds, NSampled, NImages;
        public RustAlloyWorldBatch[] Batches = new RustAlloyWorldBatch[512];
        public RustAlloyWorldBind[] Binds = new RustAlloyWorldBind[64];
        public ImageBinding[] Sampled = new ImageBinding[256], Images = new ImageBinding[16];
        public VkRustReads Reads;
    }

    private static readonly VkWorldState _vkWorld = new();

    /// <summary>A batch's <see cref="RustAlloyWorldBatch.Tag"/>: a prepass batch, the group's <see cref="_gPrepassed"/>
    /// before it, and a wash interior (whose draws the per-class tally never took).</summary>
    private const byte WorldTagPrepass = 1, WorldTagWasPrepassed = 2, WorldTagInterior = 4;

    /// <summary><c>cx_alloy::world::flags</c>.</summary>
    private const byte WorldFlagDeferred = 1, WorldFlagRefl = 2, WorldFlagProbeAlpha = 4;

    /// <summary>Start gathering a world pass.</summary>
    private static void VkWorldBegin(bool prepass)
    {
        VkWorldState w = _vkWorld;
        if (w.CsRecord)
        {
            VkColourState s = _vkc;
            s.Side!.Reset();
            VkPassStart(s.Side, s.W, s.H);
        }
        w.Collecting = !w.CsRecord;
        w.Prepass = prepass;
        w.Slots = default;
        w.NBatches = w.NBinds = w.NSampled = w.NImages = 0;
        w.Reads = default;
    }

    /// <summary>Shader reload: the programs go, and the next world pass says LIVE again.</summary>
    private static void VkWorldDropPrograms(VkBackend vk) => RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassWorld);

    /// <summary><see cref="VkBatch"/>'s gathering half: batch <paramref name="g"/> joins the pass, its program staged
    /// and listed as a new bind when it or the diffuse changed. False (counted as skipped) for a format not on Vulkan,
    /// a program Rust refused, or a bind the arena had no room for -- as the recorded batch was.</summary>
    private static bool VkWorldBatch(ref VkBound b, VkProg p, int g, VkTargets targets, int blend, DepthState depth,
                                     RasterState raster, BufferId slots, int tex, in VkBatchPush push, in Matrix4x4 vp,
                                     int* viewport, float near, float far, bool indirect)
    {
        VkColourState s = _vkc;
        VkWorldState w = _vkWorld;
        int fmt = _gVao[g] & ~DbArenaVaoBit;
        if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) { s.Skipped += _gLen[g]; return false; }
        ulong prog = VkRustProg(s.Dev!, p);
        if (prog == 0) { s.Skipped += _gLen[g]; return false; }
        if (b.Prog != p || b.Tex != tex)
        {
            if (!VkWorldBind(w, s, p, prog, tex, in vp, viewport, near, far)) { s.Skipped += _gLen[g]; return false; }
            b.Prog = p; b.Tex = tex;
        }
        w.Slots = slots;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Push = new RustAlloyWorldPush
        {
            DrawBase = _gStart[g], AlphaCut = push.AlphaCut, SsaoOn = push.SsaoOn, AoDirect = push.AoDirect,
            Decal = push.Decal, Solid = push.Solid, OitGob = push.OitGob, Pull = push.Pull,
        };
        o.Bind = w.NBinds - 1;
        o.Layout = s.Layouts[fmt];
        o.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
        o.Start = _gStart[g];
        o.Len = _gLen[g];
        o.Group = g;
        o.Depth = depth;
        o.Raster = raster;
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = indirect && CullPassVk.IsSortedBatch(g) ? (byte)1 : (byte)0;
        // the G-buffer pass's only range past the opaque end is the wash interiors' (VkRange.Interior)
        o.Tag = w.Prepass ? (byte)(WorldTagPrepass | (_gPrepassed[g] ? WorldTagWasPrepassed : 0))
                          : g >= _gOpaqueEnd ? WorldTagInterior : (byte)0;
        return true;
    }

    /// <summary>Program <paramref name="p"/>'s bind, staged as <see cref="VkBindProgram"/> stages it and listed for Rust
    /// with its own images. False when the arena had no room.</summary>
    private static bool VkWorldBind(VkWorldState w, VkColourState s, VkProg p, ulong prog, int tex, in Matrix4x4 vp,
                                    int* viewport, float near, float far)
    {
        if (!VkStageProgram(p, in vp, viewport, near, far, out int loose, out int pass)) return false;
        VkBindPlan plan = p.Plan ??= VkBindPlan.Build(p.Opaques);
        VkRustRoom(ref w.Binds, w.NBinds + 1);
        VkRustRoom(ref w.Sampled, w.NSampled + plan.Sampled.Length);
        VkRustRoom(ref w.Images, w.NImages + plan.Images.Length);
        ref RustAlloyWorldBind d = ref w.Binds[w.NBinds++];
        d = new RustAlloyWorldBind
        {
            Prog = prog, LooseAt = loose, LooseLen = p.Block.Length, PassAt = pass,
            EngineAt = p.ReadsEngine ? VkEngine() : -1, OwnAt = w.NSampled, ImagesAt = w.NImages,
            LightRec = s.LightRec ? (byte)1 : (byte)0,
            Flags = (byte)((p.Deferred ? WorldFlagDeferred : 0) | (p.Refl ? WorldFlagRefl : 0)
                           | (p.Id == VkPrograms.Id.Lit ? WorldFlagProbeAlpha : 0)),
        };
        VkRustOwn(p, s, tex, default, w.Sampled, ref w.NSampled, w.Images, ref w.NImages);
        d.OwnN = w.NSampled - d.OwnAt;
        d.ImagesN = w.NImages - d.ImagesAt;
        VkRustRead(p, ref w.Reads);
        VkBindTally.Count(VkBindBy.Colour);
        return true;
    }

    /// <summary>The gathered pass into <paramref name="cl"/>: Rust uploads the arena's range from
    /// <paramref name="arena0"/>, then records the render pass over <paramref name="colors"/> and
    /// <paramref name="depth"/> with every batch that can draw. The issue loops' counters, and the prepass's
    /// <see cref="_gPrepassed"/>, are then put right for the batches that sat out. False (logged by Rust) when the
    /// device refused the recording.</summary>
    private static bool VkWorldFlush(CommandList cl, VkColourState s, int arena0, ReadOnlySpan<ColorAttachment> colors,
                                     in DepthAttachment depth, int w, int h, bool indirect, int phase)
    {
        VkWorldState k = _vkWorld;
        k.Collecting = false;
        if (k.CsRecord)
        {
            VkFlushPass(cl, s.Side!, arena0, new RenderPassDesc(colors, depth));
            return true;
        }
        // the binds were made before the pass's depth was written, so the frame's resources are read before that too
        VkRustBinds(s, in k.Reads, -1, -1, k.Slots.IsNull ? s.Slots : k.Slots, out RustAlloyFrameBinds binds);
        var f = new RustAlloyWorldFrame
        {
            Depth = depth, NColors = colors.Length, ViewportW = w, ViewportH = h, Index = MeshArena.VkEbo,
            Commands = indirect ? CullPassVk.Commands(phase) : default, Counts = indirect ? CullPassVk.Counts(phase) : default,
            CmdStride = CullPass.CmdUints * sizeof(uint), PassBytes = PassBytes, EngineBytes = EngineBytes,
            LightRec = new ImageBinding(RustAnySlot, _vkdef.LightRec), Samples = (byte)_vkCover.Samples,
            SsrRecW = (byte)s.SsrRecW, DepthClamp = s.Dev!.HasDepthClamp ? (byte)1 : (byte)0,
            Indirect = indirect ? (byte)1 : (byte)0, Compare = (byte)WorldDepth.NearerOrEqual,
        };
        for (int i = 0; i < colors.Length; i++) f.Colors[i] = colors[i];
        if (depth.Image == s.Depth)
        {
            s.Snapshot.Wrote();
            s.WorldPasses++;
        }
        RustAlloyWorldOut o;
        byte rec;
        fixed (RustAlloyWorldBatch* pb = k.Batches)
        fixed (RustAlloyWorldBind* pd = k.Binds)
        fixed (ImageBinding* ps = k.Sampled, pi = k.Images)
        fixed (int* pc = _dCount, pbase = _dBase)
        fixed (nint* po = _dOff)
        fixed (byte* pa = s.ArenaBytes)
        {
            var lists = new RustAlloyWorldLists
            {
                Batches = pb, Binds = pd, Sampled = ps, Images = pi, Counts = pc, Offsets = po, Bases = pbase,
                NBatches = k.NBatches, NBinds = k.NBinds, NSampled = k.NSampled, NImages = k.NImages, NDraws = _dCount.Length,
            };
            var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = s.ArenaUsed, Align = s.Align, Buffer = s.Arena };
            rec = RustHost.cxrs_alloy_world_record(s.Dev.Handle, &f, &lists, &binds, &arena, &o);
            s.ArenaUsed = arena.Used;
        }
        VkWorldSettle(k, s);
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            if (s.PassAt >= arena0) s.PassAt = -1;
            if (s.EngineAt >= arena0) s.EngineAt = -1;
            return false;
        }
        cl.AppendRust(o.Bytes);
        return true;
    }

    /// <summary>The counters for Rust's answer: a drawn batch's draws are drawn, a sat-out one's skipped and taken
    /// back out of the tallies its issue loop added; a prepass group is prepassed when any of its batches drew.</summary>
    private static void VkWorldSettle(VkWorldState k, VkColourState s)
    {
        RustAlloyWorldBatch[] bs = k.Batches;
        int n = k.NBatches;
        // back to what each group was before this pass: the earliest batch of a group knows it
        if (k.Prepass)
            for (int i = n - 1; i >= 0; i--)
                _gPrepassed[bs[i].Group] = (bs[i].Tag & WorldTagWasPrepassed) != 0;
        for (int i = 0; i < n; i++)
        {
            ref RustAlloyWorldBatch x = ref bs[i];
            int len = x.Len;
            if (x.Drawn != 0)
            {
                s.Drawn += len;
                if (k.Prepass) _gPrepassed[x.Group] = true;
                continue;
            }
            s.Skipped += len;
            if (k.Prepass) continue;
            Counters._batches--;
            Counters._draws -= len;
            if ((x.Tag & WorldTagInterior) == 0) Counters._drawsByClass[_gCls[x.Group]] -= len;
        }
    }
}
