using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The world's geometry on Vulkan through Rust (<c>cx_alloy::world</c>): every pass that draws the world's batches --
/// the depth prepass, the G-buffer pass, the decal layer, the coverage tail, the blended class's OIT accumulation, its
/// front depth and the pass that hosts what sat it out and lays its depth, water, glow, a probe face, the planar
/// mirror, the mover sweep and the grass (its colour, its sun cascade casts and its velocity). The issue loops still decide each batch -- its program, cut, blend, depth rule and whether it draws at all
/// -- and hand each one to <see cref="VkWorldBatch"/>: the bind is staged in the frame's arena, and the batch joins the
/// pass's list. <see cref="VkWorldFlush"/> then hands the whole pass to Rust in one call, which makes the pipelines,
/// resolves each bind set and records the render pass, and answers which batches drew; the counters the loops kept
/// are put right for the ones that did not.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass being gathered: its batches, its binds and their own images, and what its programs read, kept
    /// for their capacity across frames.</summary>
    private sealed class VkWorldState
    {
        /// <summary>A pass is being gathered.</summary>
        public bool Collecting;
        /// <summary>The passes begun so far.</summary>
        public long Passes;
        /// <summary>The pass is the depth prepass, whose batches measure <see cref="_gPrepassed"/>.</summary>
        public bool Prepass;
        /// <summary>Which pass (<c>cx_alloy::world::kind</c>), for its LIVE line.</summary>
        public byte Kind;
        /// <summary>The last recorded pass drew at least one batch.</summary>
        public bool AnyDrawn;
        /// <summary>The last recorded pass's bytes, waiting to be spliced (<see cref="VkWorldRecord"/>).</summary>
        public int Bytes;
        /// <summary>The draw order the pass's draws read (the cull's slots, or the frame's).</summary>
        public BufferId Slots;
        public int NBatches, NBinds, NSampled, NImages, NStorage;
        /// <summary>The draws of the batches the last recorded pass drew.</summary>
        public int DrawnDraws;
        public RustAlloyWorldBatch[] Batches = new RustAlloyWorldBatch[512];
        public RustAlloyWorldBind[] Binds = new RustAlloyWorldBind[64];
        public ImageBinding[] Sampled = new ImageBinding[256], Images = new ImageBinding[16];
        public BufferBinding[] Storage = new BufferBinding[8];
        public RustAlloyReads Reads;
        /// <summary>The draw table a pass with its own (<see cref="VkWorldOwnDraws"/>) reads in place of the frame's.</summary>
        public int[]? Counts, Bases;
        public nint[]? Offsets;
    }

    private static readonly VkWorldState _vkWorld = new();

    /// <summary>A batch's <see cref="RustAlloyWorldBatch.Tag"/>: a prepass batch, the group's <see cref="_gPrepassed"/>
    /// before it, a batch whose draws the per-class tally never took (a wash interior, a decal-layer writer), and a
    /// batch its issue loop counted in <see cref="Counters"/> (the others' loops count nothing).</summary>
    private const byte WorldTagPrepass = 1, WorldTagWasPrepassed = 2, WorldTagUntallied = 4, WorldTagCounted = 8;

    /// <summary><c>cx_alloy::world::flags</c>.</summary>
    private const byte WorldFlagDeferred = 1, WorldFlagRefl = 2, WorldFlagProbeAlpha = 4, WorldFlagOitFoliage = 8, WorldFlagReact = 16;

    /// <summary><c>cx_alloy::world::kind</c>.</summary>
    private const byte WorldKindGbuf = 0, WorldKindPrepass = 1, WorldKindDecal = 2, WorldKindCover = 3, WorldKindOitFront = 4,
                       WorldKindOit = 5, WorldKindBlended = 6, WorldKindWater = 7, WorldKindGlow = 8, WorldKindProbe = 9,
                       WorldKindMirror = 10, WorldKindMover = 11, WorldKindGrass = 12, WorldKindGrassCast = 13, WorldKindGrassMotion = 14,
                       WorldKindParticles = 15, WorldKindParticlesGlow = 16, WorldKindParticleMotion = 17, WorldKindBeams = 18,
                       WorldKindHalos = 19, WorldKindHighlightGlow = 20, WorldKindHighlightMask = 21, WorldKindSnowSheet = 36;

    /// <summary>A plain batch's draw (Rust `world::plain`): one of the commands the record is handed, its vertices, or
    /// its instances.</summary>
    private const byte WorldPlainCommands = 1, WorldPlainDirect = 2, WorldPlainInstanced = 3, WorldPlainMesh = 5;

    /// <summary>The camera the world's surfaces draw through: the unjittered one while the jitter moves their viewport
    /// (<see cref="PostChain.JitterMovesViewport"/>), else the frame's own. Every pass <c>cx_alloy::world::kind::surfaces</c>
    /// names binds this one, so the passes that test each other's depth lay the same corners.</summary>
    private static ref readonly Matrix4x4 VkSurfaceCamera(VkBackend vk, in Matrix4x4 vp, in Matrix4x4 vpClean)
        => ref PostChain.JitterMovesViewport(vk) ? ref vpClean : ref vp;

    /// <summary>Start gathering world pass <paramref name="kind"/>.</summary>
    private static void VkWorldBegin(byte kind)
    {
        VkWorldState w = _vkWorld;
        w.Collecting = true;
        w.Passes++;
        w.Prepass = kind == WorldKindPrepass;
        w.Kind = kind;
        w.AnyDrawn = false;
        w.Bytes = 0;
        w.Slots = default;
        w.NBatches = w.NBinds = w.NSampled = w.NImages = w.NStorage = 0;
        w.Reads = default;
        w.Counts = w.Bases = null;
        w.Offsets = null;
    }

    /// <summary>The pass being gathered draws its direct indexed batches from the caller's own table -- entry k an
    /// index count, an index byte offset and a base vertex -- rather than the frame's.</summary>
    private static void VkWorldOwnDraws(int[] counts, nint[] offsets, int[] bases)
    {
        VkWorldState w = _vkWorld;
        w.Counts = counts;
        w.Offsets = offsets;
        w.Bases = bases;
    }

    /// <summary>Shader reload: the programs go, and the next world pass says LIVE again.</summary>
    private static void VkWorldDropPrograms(VkBackend vk) => RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassWorld);

    /// <summary>A pass given up before its record (its loop failed, or it drew nothing worth a pass): what it staged in
    /// the arena from <paramref name="arena0"/> is never uploaded, so the pass and engine blocks are staged again by
    /// their next reader.</summary>
    private static void VkWorldAbandon(int arena0)
    {
        _vkWorld.Collecting = false;
        VkArenaAbandon(arena0);
    }

    /// <summary>Batch <paramref name="g"/> joins the pass being gathered, its program staged and listed as a new bind
    /// when it or the diffuse changed; <paramref name="tag"/> is <see cref="WorldTagCounted"/> (and
    /// <see cref="WorldTagUntallied"/>) for a loop that counts it. False (counted as skipped) for a format not on Vulkan,
    /// a program Rust refused, or a bind the arena had no room for.</summary>
    private static bool VkWorldBatch(ref VkBound b, VkProg p, int g, VkTargets targets, int blend, DepthState depth,
                                     RasterState raster, BufferId slots, int tex, in VkBatchPush push, in Matrix4x4 vp,
                                     int* viewport, float near, float far, bool indirect, byte tag = 0)
    {
        VkColourState s = _vkc;
        VkWorldState w = _vkWorld;
        int fmt = _batch[g].Vao & ~DbArenaVaoBit;
        if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) { s.Skipped += _batch[g].Len; return false; }
        ulong prog = VkRustProg(s.Dev!, p);
        if (prog == 0) { s.Skipped += _batch[g].Len; return false; }
        if (b.Prog != p || b.Tex != tex)
        {
            if (!VkWorldBind(w, s, p, prog, tex, in vp, viewport, near, far)) { s.Skipped += _batch[g].Len; return false; }
            b.Prog = p; b.Tex = tex;
        }
        w.Slots = slots;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Push = new RustAlloyWorldPush
        {
            DrawBase = _batch[g].Start, AlphaCut = push.AlphaCut, SsaoOn = push.SsaoOn, AoDirect = push.AoDirect,
            Decal = push.Decal, Solid = push.Solid, OitGob = push.OitGob, Pull = push.Pull,
        };
        o.Bind = w.NBinds - 1;
        o.Layout = s.Layouts[fmt];
        o.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
        o.Start = _batch[g].Start;
        o.Len = _batch[g].Len;
        o.Group = g;
        o.Depth = depth;
        o.Raster = raster;
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = indirect && CullPassVk.IsSortedBatch(g) ? (byte)1 : (byte)0;
        o.Tag = w.Prepass ? (byte)(WorldTagPrepass | (_gPrepassed[g] ? WorldTagWasPrepassed : 0)) : tag;
        return true;
    }

    /// <summary>Program <paramref name="p"/>'s bind, staged (<see cref="VkStageProgram"/>) and listed for Rust
    /// with its own images. False when the arena had no room.</summary>
    private static bool VkWorldBind(VkWorldState w, VkColourState s, VkProg p, ulong prog, int tex, in Matrix4x4 vp,
                                    int* viewport, float near, float far)
    {
        if (!VkStageProgram(p, in vp, viewport, near, far, out int loose, out int pass)) return false;
        VkRustRoom(ref w.Binds, w.NBinds + 1);
        VkRustRoom(ref w.Sampled, w.NSampled + p.Plan.Length);
        VkRustRoom(ref w.Images, w.NImages + p.Plan.Length);
        ref RustAlloyWorldBind d = ref w.Binds[w.NBinds++];
        d = new RustAlloyWorldBind
        {
            Prog = prog, LooseAt = loose, LooseLen = p.BlockBytes, PassAt = pass,
            EngineAt = p.ReadsEngine ? VkEngine() : -1, OwnAt = w.NSampled, ImagesAt = w.NImages,
            LightRec = s.LightRec ? (byte)1 : (byte)0, Tex = tex,
            Flags = (byte)((p.Deferred ? WorldFlagDeferred : 0) | (p.Refl ? WorldFlagRefl : 0)
                           | (p.Id == ProgId.Lit ? WorldFlagProbeAlpha : 0)
                           | (p.Id == ProgId.LitOitFoliage ? WorldFlagOitFoliage : 0) | (p.Id == ProgId.Glass && p.React ? WorldFlagReact : 0)),
        };
        VkRustOwn(p, s, w.Sampled, ref w.NSampled, w.Images, ref w.NImages);
        d.OwnN = w.NSampled - d.OwnAt;
        d.ImagesN = w.NImages - d.ImagesAt;
        w.Reads.Add(in p.Reads);
        VkBindTally.Count(VkBindBy.Colour);
        return true;
    }

    /// <summary>A bind whose loose block the caller staged at <paramref name="loose"/>, with its own storage buffers
    /// <paramref name="storage"/>, listed for the batches <see cref="VkWorldRun"/> or <see cref="VkWorldPlain"/> adds
    /// after it: the pass block staged at <paramref name="pass"/> (-1 none), the engine block when its program reads it,
    /// the caller's own sampled images <paramref name="sampledOwn"/> ahead of what draw <paramref name="tex"/> binds
    /// (0 an undiffused draw). False for a program Rust refused.</summary>
    private static bool VkWorldOwnBind(VkProg p, int loose, ReadOnlySpan<BufferBinding> storage, int pass = -1, int tex = 0,
                                       ReadOnlySpan<ImageBinding> sampledOwn = default)
    {
        VkColourState s = _vkc;
        VkWorldState w = _vkWorld;
        ulong prog = VkRustProg(s.Dev!, p);
        if (prog == 0) return false;
        VkRustRoom(ref w.Binds, w.NBinds + 1);
        VkRustRoom(ref w.Sampled, w.NSampled + sampledOwn.Length + p.Plan.Length);
        VkRustRoom(ref w.Images, w.NImages + p.Plan.Length);
        VkRustRoom(ref w.Storage, w.NStorage + storage.Length);
        ref RustAlloyWorldBind d = ref w.Binds[w.NBinds++];
        d = new RustAlloyWorldBind
        {
            Prog = prog, LooseAt = loose, LooseLen = p.BlockBytes, PassAt = pass,
            EngineAt = p.ReadsEngine ? VkEngine() : -1, OwnAt = w.NSampled, ImagesAt = w.NImages, StorageAt = w.NStorage,
            StorageN = storage.Length, Tex = tex, Flags = p.React ? WorldFlagReact : (byte)0,
        };
        sampledOwn.CopyTo(w.Sampled.AsSpan(w.NSampled));
        w.NSampled += sampledOwn.Length;
        VkRustOwn(p, s, w.Sampled, ref w.NSampled, w.Images, ref w.NImages);
        d.OwnN = w.NSampled - d.OwnAt;
        d.ImagesN = w.NImages - d.ImagesAt;
        storage.CopyTo(w.Storage.AsSpan(w.NStorage));
        w.NStorage += storage.Length;
        w.Reads.Add(in p.Reads);
        VkBindTally.Count(VkBindBy.Effects);
        return true;
    }

    /// <summary>Draws <paramref name="start"/>..+<paramref name="len"/> of format <paramref name="fmt"/>, read from
    /// the command buffer the record is handed and ordered by <paramref name="slots"/>, join the pass on the last bind
    /// (<see cref="VkWorldOwnBind"/>). The run is sorted: its draws are all its commands, with no count.</summary>
    private static void VkWorldRun(int fmt, int start, int len, BufferId slots, DepthState depth, RasterState raster,
                                   VkTargets targets, in VkBatchPush push)
    {
        VkWorldState w = _vkWorld;
        w.Slots = slots;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Push = new RustAlloyWorldPush
        {
            DrawBase = start, AlphaCut = push.AlphaCut, SsaoOn = push.SsaoOn, AoDirect = push.AoDirect,
            Decal = push.Decal, Solid = push.Solid, OitGob = push.OitGob, Pull = push.Pull,
        };
        o.Bind = w.NBinds - 1;
        o.Layout = _vkc.Layouts[fmt];
        o.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
        o.Start = start;
        o.Len = len;
        o.Depth = depth;
        o.Raster = raster;
        o.Targets = (byte)targets;
        o.Sorted = 1;
    }

    /// <summary>Entry <paramref name="draw"/> of the pass's own draw table (<see cref="VkWorldOwnDraws"/>), indexed in
    /// arena format <paramref name="fmt"/>, joins the pass on the last bind (<see cref="VkWorldOwnBind"/>): the faces
    /// <paramref name="cull"/> leaves (both, unless told) drawn under <paramref name="depth"/> into <paramref name="targets"/>, blended by engine pair
    /// <paramref name="blend"/> (0 none), its fragments under <paramref name="cut"/> discarded and its wash pulled by
    /// <paramref name="pull"/>, under the pass's depth bias when <paramref name="bias"/>. The pass records direct.</summary>
    private static void VkWorldIndexed(int fmt, int draw, DepthState depth, VkTargets targets, int blend, float cut = 0f, float pull = 0f,
                                       bool bias = false, CullMode cull = CullMode.None)
    {
        VkWorldState w = _vkWorld;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Bind = w.NBinds - 1;
        o.Layout = _vkc.Layouts[fmt];
        o.Vertices = MeshArena.VkVbo((MeshArena.Fmt)fmt);
        o.Push.AlphaCut = cut;
        o.Push.Pull = pull;
        o.Start = draw;
        o.Len = 1;
        o.Depth = depth;
        o.Raster = new RasterState(cull, false, bias);
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = 1;
    }

    /// <summary>Command <paramref name="cmd"/> of the command buffer the record is handed -- non-indexed, with no vertex
    /// input -- joins the pass on the last bind (<see cref="VkWorldOwnBind"/>): a plain batch, its triangles a
    /// <paramref name="strip"/> or a list, drawn under <paramref name="depth"/> with both faces into
    /// <paramref name="targets"/>, blended by engine pair <paramref name="blend"/> (0 none).</summary>
    private static void VkWorldPlain(int cmd, bool strip, DepthState depth, VkTargets targets, int blend = 0)
    {
        VkWorldState w = _vkWorld;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Bind = w.NBinds - 1;
        o.Start = cmd;
        o.Len = 1;
        o.Depth = depth;
        o.Raster = new RasterState(CullMode.None);
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = 1;
        o.Plain = WorldPlainCommands;
        o.Strip = strip ? (byte)1 : (byte)0;
    }

    /// <summary>Vertices <paramref name="first"/>..+<paramref name="verts"/>, read by the vertex index alone, join the
    /// pass on the last bind (<see cref="VkWorldOwnBind"/>): a plain batch of one instance, culling back faces when
    /// <paramref name="cull"/>, drawn under <paramref name="depth"/> into <paramref name="targets"/>, blended by engine
    /// pair <paramref name="blend"/> (0 none), discarding at <paramref name="cut"/>.</summary>
    private static void VkWorldDirect(int first, int verts, bool cull, DepthState depth, VkTargets targets, int blend, float cut)
    {
        VkWorldState w = _vkWorld;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Push.AlphaCut = cut;
        o.Bind = w.NBinds - 1;
        o.Start = first;
        o.Len = verts;
        o.Depth = depth;
        o.Raster = new RasterState(cull ? CullMode.Back : CullMode.None);
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = 1;
        o.Plain = WorldPlainDirect;
    }

    /// <summary>Instances <paramref name="first"/>..+<paramref name="n"/> of a strip of <paramref name="verts"/> vertices,
    /// read by the instance and vertex index alone (the first rides the base instance), join the pass on the last bind
    /// (<see cref="VkWorldOwnBind"/>): a plain batch with both faces drawn under <paramref name="depth"/> into
    /// <paramref name="targets"/>, blended by engine pair <paramref name="blend"/> (0 none).</summary>
    private static void VkWorldInstanced(int first, int n, int verts, DepthState depth, VkTargets targets, int blend)
    {
        VkWorldState w = _vkWorld;
        VkRustRoom(ref w.Batches, w.NBatches + 1);
        ref RustAlloyWorldBatch o = ref w.Batches[w.NBatches++];
        o = default;
        o.Bind = w.NBinds - 1;
        o.Start = first;
        o.Len = n;
        o.Group = verts;
        o.Depth = depth;
        o.Raster = new RasterState(CullMode.None);
        o.Targets = (byte)targets;
        o.Blend = (byte)blend;
        o.Sorted = 1;
        o.Plain = WorldPlainInstanced;
        o.Strip = 1;
    }

    /// <summary><paramref name="groups"/> task workgroups of a mesh program join the pass on the last bind
    /// (<see cref="VkWorldOwnBind"/>), under <paramref name="depth"/> into <paramref name="targets"/>, blended by engine pair
    /// <paramref name="blend"/>.</summary>
    private static void VkWorldMesh(int groups, DepthState depth, VkTargets targets, int blend)
    {
        VkWorldPlain(0, true, depth, targets, blend);
        ref RustAlloyWorldBatch o = ref _vkWorld.Batches[_vkWorld.NBatches - 1];
        o.Len = groups;
        o.Plain = WorldPlainMesh;
    }

    /// <summary>The pipeline a plain batch (<see cref="VkWorldPlain"/>, <see cref="VkWorldDirect"/>) of program
    /// <paramref name="p"/> draws with, asked for ahead of its first record (a prewarm step). False when Rust refused the
    /// program, or the pipeline for good (logged); true for one still to be made, whose batches sit out until it is. Cold.</summary>
    private static bool VkWorldPlainPipeline(VkBackend vk, VkProg p, bool strip, VkTargets targets, int blend = 0,
                                             Format screen = default)
        => VkWorldPipeline(vk, p, strip, targets, blend, default, screen) != WorldPipe.Refused;

    /// <summary>What <see cref="VkWorldPipeline"/> found (<c>cx_alloy::colour::Ahead</c>). A worker is <see cref="Building"/> it, or
    /// it was refused for now and is between two tries, <see cref="Later"/>, which no loading picture waits for; both are to be asked
    /// for again.</summary>
    private enum WorldPipe : byte { Refused, Made, Building, Later }

    /// <summary>The pipeline an indexed batch (<see cref="VkWorldIndexed"/>) of arena format <paramref name="fmt"/>
    /// draws with, as <see cref="VkWorldPlainPipeline"/> makes a plain batch's.</summary>
    private static bool VkWorldIndexedPipeline(VkBackend vk, VkProg p, int fmt, VkTargets targets, int blend)
        => VkWorldPipeline(vk, p, false, targets, blend, _vkc.Layouts[fmt]) != WorldPipe.Refused;

    /// <summary>Every prewarm: a batch's pipeline under its <paramref name="layout"/> (none for a plain batch), made by the link
    /// worker, but here in a check that asks with <paramref name="wait"/>.</summary>
    private static WorldPipe VkWorldPipeline(VkBackend vk, VkProg p, bool strip, VkTargets targets, int blend, VertexLayoutId layout,
                                             Format screen = default, bool wait = true)
    {
        ulong prog = VkRustProg(vk, p);
        if (prog == 0) return WorldPipe.Refused;
        if (vk.Fake != null) return WorldPipe.Made;
        var f = new RustAlloyWorldFrame
        {
            DepthClamp = vk.HasDepthClamp ? (byte)1 : (byte)0, Compare = (byte)WorldDepth.NearerOrEqual, Samples = 1,
            Screen = (byte)screen, SsrRecW = (byte)_vkc.SsrRecW,
        };
        var b = new RustAlloyWorldBatch
        {
            Targets = (byte)targets, Blend = (byte)blend, Plain = WorldPlainCommands, Strip = strip ? (byte)1 : (byte)0, Sorted = 1,
            Len = 1, Layout = layout,
        };
        int flags = (p.React ? WorldFlagReact : 0) | (p.Deferred ? WorldFlagDeferred : 0) | (p.Refl ? WorldFlagRefl : 0);
        var got = (WorldPipe)RustHost.cxrs_alloy_world_pipeline(vk.Handle, prog, &f, &b, (byte)flags, wait ? (byte)1 : (byte)0);
        if (got == WorldPipe.Building) vk.WakeLinkerIfQueued();
        return got;
    }

    /// <summary>Is a pipeline made that the grass or the water went into a kept shadow map without, the device having refused it for
    /// now? The maps are then to bake anew. Once a frame.</summary>
    internal static bool VkCastStampMade(VkBackend vk)
        => (RustHost.cxrs_alloy_world_made_since(vk.Handle, WorldKindGrassCast)
            | RustHost.cxrs_alloy_world_made_since(vk.Handle, WorldKindWaterCover)) != 0;

    /// <summary>The gathered pass into <paramref name="cl"/> (<see cref="VkWorldRecord"/>, spliced at once). False
    /// (logged by Rust) when the device refused the recording.</summary>
    private static bool VkWorldFlush(CommandList cl, VkColourState s, int arena0, ReadOnlySpan<ColorAttachment> colors,
                                     in DepthAttachment depth, int w, int h, bool indirect, int phase, bool writesDepth = true,
                                     BufferId commands = default, int x = 0, int y = 0, Format screen = default, float biasFactor = 0f,
                                     float biasUnits = 0f)
    {
        if (!VkWorldRecord(s, arena0, colors, in depth, w, h, indirect, phase, writesDepth, commands: commands, x: x, y: y, screen: screen,
                           biasFactor: biasFactor, biasUnits: biasUnits))
            return false;
        cl.AppendRust(_vkWorld.Bytes);
        return true;
    }

    /// <summary>The gathered pass recorded, held for its caller to splice (<c>cl.AppendRust(_vkWorld.Bytes)</c>) before
    /// Rust records anything else: Rust uploads the arena's range from <paramref name="arena0"/>, then records the
    /// render pass over <paramref name="colors"/> and <paramref name="depth"/> (none when its image is null) with every
    /// batch that can draw -- or, <paramref name="inside"/>, only the batches, for a pass the caller opens around them
    /// with the arena uploaded. The issue loops' counters, and the prepass's <see cref="_gPrepassed"/>, are then put
    /// right for the batches that sat out. A pass over the scene depth stales the snapshot unless
    /// <paramref name="writesDepth"/> says none of its draws write it. False (logged by Rust) when the device refused
    /// the recording. An indirect pass reads the cull's commands and counts for <paramref name="phase"/>, or the caller's
    /// own <paramref name="commands"/> (with sorted runs only, which read no count). The viewport is <paramref name="w"/> x
    /// <paramref name="h"/> at (<paramref name="x"/>, <paramref name="y"/>); a pass over the screen names its format
    /// <paramref name="screen"/>. A batch whose raster enables the depth bias draws under <paramref name="biasFactor"/> and
    /// <paramref name="biasUnits"/>.</summary>
    private static bool VkWorldRecord(VkColourState s, int arena0, ReadOnlySpan<ColorAttachment> colors, in DepthAttachment depth,
                                      int w, int h, bool indirect, int phase, bool writesDepth = true, bool inside = false,
                                      BufferId commands = default, int x = 0, int y = 0, Format screen = default,
                                      float biasFactor = 0f, float biasUnits = 0f)
    {
        VkWorldState k = _vkWorld;
        k.Collecting = false;
        // the binds were made before the pass's depth was written, so the frame's resources are read before that too
        VkWorldShared(k, s, out RustAlloyFrameBinds binds, out RustAlloyWorldFrame f);
        (f.Depth, f.NColors, f.ViewportW, f.ViewportH, f.ViewportX, f.ViewportY) = (depth, colors.Length, w, h, x, y);
        f.Commands = !commands.IsNull ? commands : indirect ? CullPassVk.Commands(phase) : default;
        f.Counts = indirect && commands.IsNull ? CullPassVk.Counts(phase) : default;
        (f.Indirect, f.Inside, f.Screen) = (indirect ? (byte)1 : (byte)0, inside ? (byte)1 : (byte)0, (byte)screen);
        (f.BiasFactor, f.BiasUnits) = (biasFactor, biasUnits);
        // Rust moves the viewport of a pass over the world's surfaces, whose binds hold the unjittered camera (VkSurfaceCamera)
        if (PostChain.JitterMovesViewport(s.Dev!)) f.Jitter = new Vector2(PostChain.JitterX, PostChain.JitterY);
        for (int i = 0; i < colors.Length; i++) f.Colors[i] = colors[i];
        if (!depth.Image.IsNull && depth.Image == s.Depth)
        {
            if (writesDepth) s.Snapshot.Wrote();
            s.WorldPasses++;
        }
        RustAlloyWorldOut o = default;
        byte rec;
        // a pass has a table of its own, or draws the frame's
        int[] counts = k.Counts ?? [], bases = k.Bases ?? [];
        nint[] offsets = k.Offsets ?? [];
        fixed (RustAlloyWorldBatch* pb = k.Batches)
        fixed (RustAlloyWorldBind* pd = k.Binds)
        fixed (ImageBinding* ps = k.Sampled, pi = k.Images)
        fixed (BufferBinding* pst = k.Storage)
        fixed (int* pc = counts, pbase = bases)
        fixed (nint* po = offsets)
        {
            var lists = new RustAlloyWorldLists
            {
                Batches = pb, Binds = pd, Sampled = ps, Images = pi, Storage = pst, Counts = pc, Offsets = po, Bases = pbase,
                NBatches = k.NBatches, NBinds = k.NBinds, NSampled = k.NSampled, NImages = k.NImages, NDraws = Math.Min(counts.Length, Math.Min(bases.Length, offsets.Length)),
                NStorage = k.NStorage, Sources = BatchTable.SourcesAt, NSources = k.Counts == null ? _dSrc.Length : 0,
            };
            rec = s.Dev.Fake?.World is { } taken ? taken(f) ? RustHost.PassRecorded : RustHost.PassFailed
                : RustHost.cxrs_alloy_world_record(s.Dev.Handle, &f, &lists, &binds, arena0, &o);
        }
        VkWorldSettle(k, s);
        if (rec != RustHost.PassRecorded)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            VkWorldAbandon(arena0);
            return false;
        }
        k.Bytes = o.Bytes;
        return true;
    }

    /// <summary>What every record of the gathered pass reads of the frame: its resources by kind, and the blocks' sizes and the
    /// record a bind may inherit.</summary>
    private static void VkWorldShared(VkWorldState k, VkColourState s, out RustAlloyFrameBinds binds, out RustAlloyWorldFrame f)
    {
        VkRustBinds(s, in k.Reads, -1, -1, k.Slots.IsNull ? s.Slots : k.Slots, out binds);
        f = new RustAlloyWorldFrame
        {
            Index = MeshArena.VkEbo, CmdStride = CullPass.CmdUints * sizeof(uint), PassBytes = PassBytes, EngineBytes = EngineBytes,
            LightRec = new ImageBinding(RustAnySlot, _vkdef.LightRec), Samples = (byte)_vkCover.Samples,
            SsrRecW = (byte)s.SsrRecW, DepthClamp = s.Dev!.HasDepthClamp ? (byte)1 : (byte)0, Compare = (byte)WorldDepth.NearerOrEqual,
            Prepass = k.Prepass ? (byte)1 : (byte)0, Kind = k.Kind,
        };
    }

    /// <summary>The counters for Rust's answer: a drawn batch's draws are drawn, a sat-out one's skipped and taken
    /// back out of the tallies its issue loop added; a prepass group is prepassed when any of its batches drew. The
    /// mover sweep's draws are its own count (<see cref="VkWorldState.DrawnDraws"/>), not the colour pass's.</summary>
    private static void VkWorldSettle(VkWorldState k, VkColourState s)
    {
        RustAlloyWorldBatch[] bs = k.Batches;
        int n = k.NBatches;
        k.AnyDrawn = false;
        k.DrawnDraws = 0;
        bool own = k.Kind >= WorldKindMover;
        // back to what each group was before this pass: the earliest batch of a group knows it
        if (k.Prepass)
            for (int i = n - 1; i >= 0; i--)
                _gPrepassed[bs[i].Group] = (bs[i].Tag & WorldTagWasPrepassed) != 0;
        for (int i = 0; i < n; i++)
        {
            ref RustAlloyWorldBatch x = ref bs[i];
            // a draw over no mesh (the near snow surface's) is counted in vertices, and is of no group
            if (k.Kind == WorldKindGbuf && x.Plain != 0) { k.AnyDrawn |= x.Drawn != 0; continue; }
            int len = x.Len;
            if (x.Drawn != 0)
            {
                k.AnyDrawn = true;
                k.DrawnDraws += len;
                if (own) continue;
                s.Drawn += len;
                if (k.Prepass) _gPrepassed[x.Group] = true;
                continue;
            }
            if (own) continue;
            s.Skipped += len;
            if ((x.Tag & WorldTagCounted) == 0) continue;
            Counters._batches--;
            Counters._draws -= len;
            if ((x.Tag & WorldTagUntallied) == 0) Counters._drawsByClass[_batch[x.Group].Cls] -= len;
        }
    }
}
