using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The colour bracket on Vulkan: the depth prepass, the G-buffer and the opaque, cutout and blended batches, recorded
/// from the same staged tables GL draws from. Every per-bind uniform the stages read -- the pass block, each program's
/// loose block -- is packed into one per-frame arena uploaded ahead of the render pass that reads it, and every per-batch
/// value is a push constant. A resource whose pass is not on Vulkan yet is a stand-in that reads as "nothing here".
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One translated program: its modules, its loose block's layout, the locations GL's setters resolve
    /// against it, and its pipelines by state key.</summary>
    private sealed class VkProg
    {
        public VkPrograms.Id Id;
        /// <summary>True when this program was built from the embedded shader after an override fallback.</summary>
        public bool Embedded;
        /// <summary>Reads the lit stage's terms (<see cref="L"/>): the lit programs and every content program.</summary>
        public bool Lit;
        /// <summary>Writes the G-buffer rather than the scene colour: the deferred lit program and every deferred twin.</summary>
        public bool Deferred;
        /// <summary>Writes the reflection record (<c>oReflN</c>/<c>oReflW</c>); every other program leaves the pair alone.</summary>
        public bool Refl;
        /// <summary>Writes the reactive mask (<c>fragReact</c>, from <c>cx_reactive.glsl</c>); a content override of
        /// an effect stage that declares no second output leaves the mask alone.</summary>
        public bool React;
        /// <summary>Writes the deferred foliage OIT targets (<c>oFolAlbedo</c>/<c>oFolNormal</c>); false if an
        /// override of <c>cx_ownlit_fs</c> dropped the <c>CX_OIT_FOLIAGE</c> branch.</summary>
        public bool OitFoliage;
        /// <summary>A content pair's program: its feature id and the pair's build generation it came from; 0 otherwise.</summary>
        public int Feat, Epoch;
        /// <summary>The variant a content program was built as; <see cref="ContentVariant.Forward"/> for a stock one.</summary>
        public ContentVariant Variant;
        public string Label = "";
        /// <summary>Exact pre-translation and translated GLSL source strings this program was built from, so content
        /// edges whose resource chain yields identical shader text skip <c>WorldDepth.Translate</c> and keep the
        /// standing shader modules and pipelines warm.</summary>
        public string? GlVs, GlFs, SrcVs, SrcFs;
        public ShaderId Vs, Fs;
        /// <summary>A mesh program's task and mesh stages, in place of <see cref="Vs"/>.</summary>
        public ShaderId Ts, Ms;
        public LooseBlock.Member[] Members = [];
        public Dictionary<string, int> Names = new();
        public byte[] Block = [];
        public VkOpaque[] Opaques = [];
        /// <summary>Declares the <c>CxEngine</c> block, so a bind needs the frame's copy staged.</summary>
        public bool ReadsEngine;
        /// <summary>Declares the <c>CxPass</c> block, so a sky bind stages and binds the pass block.</summary>
        public bool ReadsPass;
        /// <summary>Still declares <c>uTex</c> as a bound sampler, so its batches take the diffuse the issue loop
        /// binds. False once the bindless rewrite reached it: the diffuse then rides the record, per draw.</summary>
        public bool TexBound;
        public LitLoc L;
        public FeatLoc F;
        public int Vp = -1, Tex = -1, Viz = -1, Tint = -1, SkyFog = -1, Oit = -1, OitDim = -1, DisplayBlend = -1, LmMoverOff = -1, Capture = -1, CastDither = -1;
        /// <summary>The sky wrapper's terms: inverse view, globalColor, unit mask, noise bound, and <c>.mtr</c> param lanes.</summary>
        public int ViewInv = -1, Global = -1, SkyTexMask = -1, SkyNoiseBound = -1;
        public ContentStage.Param[] SkyParams = [];
        public (int Val, int On)[] SkyParamLocs = [];
        public readonly Dictionary<long, PipelineId> Pipes = new();
        /// <summary>The native stages it is built from (-1: none), its declarations that are their images, and where
        /// their frame uniforms sit (<see cref="VkStageAttach"/>).</summary>
        public int StageA = -1, StageB = -1;
        public StageResources.VkBind[] StageBinds = [];
        public FrameLoc StageFrame;
        /// <summary>The frame arena offset this program's loose block was last staged at (-1: none), and the frame
        /// and arena generation that staging belongs to. A refill equal to those bytes reuses the slice.</summary>
        public int LooseAt = -1;
        public int LooseFrame = -1, LooseGen = -1;
        public bool HasKey;
        public VkLooseKey LastKey;
        /// <summary>Pre-resolved set-0 bindings built once from <see cref="Opaques"/>, deduplicated per sampled slot.</summary>
        public VkBindPlan? Plan;
        /// <summary>The program as Rust's colour machinery holds it on device <see cref="RustDev"/>
        /// (<see cref="VkRustProg"/>): 0 until a Rust pass first draws it.</summary>
        public ulong Rust;
        public nint RustDev;
    }

    /// <summary>Per-bind inputs that can change a world <see cref="VkProg"/>'s loose block within one frame.</summary>
    private readonly record struct VkLooseKey(
        Matrix4x4 Vp, int VpX, int VpY, int VpW, int VpH, float Near, float Far,
        int Viz, bool Capturing, bool Planar, float MirrorZ, bool LightRec, bool DisplayBlend, bool Oit,
        bool GbufWritten, bool MoverDebt, bool FbBound, long PassStamp, long FogEpoch, Vector3 TwinColour,
        Vector4 LightVolMap, int LightVolLive);

    /// <summary>Changes of a loose block inside one frame named in the period line, per device.</summary>
    private const int VkLooseChangeNames = 1;

    /// <summary>Latest hot-reload outcome for UI toast notification (swapped atomically as one record).</summary>
    private sealed record ReloadOutcome(int Generation, int Rebuilt, int Kept, int Fallbacks);

    /// <summary>Hot-reload generation, outcome, and fallback notification holder.</summary>
    private sealed class VkReloadState
    {
        public int Gen;
        public int ReloadFallbacks;
        public ReloadOutcome Outcome = new(0, 0, 0, 0);
        public Action<string>? OnPassShaderFallback;
    }

    private static readonly VkReloadState _vkReload = new();

    /// <summary>Invoked when a non-core pass override fails to compile and falls back to its embedded stage.</summary>
    internal static Action<string>? OnPassShaderFallback
    {
        get => _vkReload.OnPassShaderFallback;
        set => _vkReload.OnPassShaderFallback = value;
    }

    /// <summary>Notify subscribers that a shader override fell back to its embedded stage.</summary>
    internal static void NotePassShaderFallback(string passName)
    {
        System.Threading.Interlocked.Increment(ref _vkReload.ReloadFallbacks);
        _vkReload.OnPassShaderFallback?.Invoke(passName);
    }

    /// <summary>Latest live Vulkan shader hot-reload generation and compiled/failed/fallback counts.</summary>
    internal static (int Generation, int Rebuilt, int Kept, int Fallbacks) ShaderReloadOutcome()
    {
        ReloadOutcome r = System.Threading.Volatile.Read(ref _vkReload.Outcome);
        return (r.Generation, r.Rebuilt, r.Kept, r.Fallbacks);
    }

    internal static void RequestShaderReload()
    {
        ContentPrograms.ClearStockZeroNames();
        Programs.State.ShaderReloadWanted = true;
        GuiPassVk.RequestReload();
    }

    internal static void NotifyGuiShaderReload(int rebuilt, int kept, int fallbacks)
    {
        if (!Programs.State.ShaderReloadWanted) return;
        int gen = System.Threading.Interlocked.Increment(ref _vkReload.Gen);
        System.Threading.Volatile.Write(ref _vkReload.Outcome, new ReloadOutcome(gen, rebuilt, kept, fallbacks));
    }

    private static void VkProgFree(VkBackend vk, VkProg? p)
    {
        if (p == null) return;
        if (p.Rust != 0 && p.RustDev == vk.Handle) RustHost.cxrs_alloy_colour_prog_remove(vk.Handle, p.Rust);
        p.Rust = 0;
        p.RustDev = 0;
        foreach (PipelineId pipe in p.Pipes.Values) vk.Destroy(pipe);
        p.Pipes.Clear();
        vk.Destroy(p.Vs);
        vk.Destroy(p.Fs);
        vk.Destroy(p.Ts);
        vk.Destroy(p.Ms);
    }

    private static void VkHotReloadShaders(VkBackend vk, ExtenderLog log)
    {
        Programs.DropSpliced(keepWanted: true, dropVk: false);
        Programs.State.ShaderReloadWanted = false;
        ContentPrograms.EnsureWanted();
        System.Threading.Volatile.Write(ref _vkReload.ReloadFallbacks, 0);
        (int guiRebuilt, int guiKept, _) = GuiPassVk.DropContentPrograms(vk, log, fromWorldReload: true);
        VkDropSkyHosted(vk);
        VkWorldDropPrograms(vk);
        VkDefDropPrograms(vk);
        VkClusterDropPrograms(vk);
        VkFogDropPrograms(vk);
        VkLightVolDropPrograms(vk);
        VkWaterDropPrograms(vk);
        VkFluidWaterDropPrograms(vk);
        VkGrassDropPrograms(vk);
        VkDecalDropPrograms(vk);
        VkSsrDropPrograms(vk);
        VkAirDropPrograms(vk);
        VkWxDropPrograms(vk);
        VkStormDropPrograms(vk);
        VkSkyViewDropPrograms(vk);
        VkWxsDropPrograms(vk);
        VkProbeDropPrograms(vk);
        VkBeamDropPrograms(vk);
        VkHaloDropPrograms(vk);
        VkPartDropPrograms(vk);
        VkHlDropPrograms(vk);
        VkMvDropPrograms(vk);
        VkOitDropPrograms(vk);
        VkGlowDropPrograms(vk);
        VkGlowResDropPrograms(vk);
        VkCoverDropPrograms(vk);
        VkLmDropPrograms(vk);
        VkIdDropPrograms(vk);
        CasterPass.VkDropPrograms(vk, log);
        CasterPass.ShadowInvalidate();
        CasterPass.SkyMapLost();
        EnvProbe.Revoke();
        Weather.CoverLostVk();
        Weather.MapLostVk();
        Weather.ShelterLostVk();
        Weather.NoiseLostVk();
        TriggerHighlight.DropPrograms(vk);
        SsaoPassVk.DropPrograms(vk);
        SmaaStage.VkDropPrograms(vk);
        PostChainVk.DropPrograms(vk);
        PostStack.DropAllPrograms(vk);
        VkColourState s = _vkc;
        if (s.Dev != vk)
        {
            int fallbacks0 = System.Threading.Volatile.Read(ref _vkReload.ReloadFallbacks);
            int gen0 = System.Threading.Interlocked.Increment(ref _vkReload.Gen);
            System.Threading.Volatile.Write(ref _vkReload.Outcome, new ReloadOutcome(gen0, guiRebuilt, guiKept, fallbacks0));
            return;
        }

        int rebuilt = guiRebuilt, kept = guiKept;
        foreach (VkPrograms.Id id in VkPrograms.All)
        {
            VkProg? next = VkBuild(vk, id, log);
            if (next != null)
            {
                VkProgFree(vk, s.Progs[(int)id]);
                s.Progs[(int)id] = next;
                rebuilt++;
            }
            else
            {
                kept++;
            }
        }
        foreach (VkProg? cp in s.Content.Values) VkProgFree(vk, cp);
        s.Content.Clear();
        s.ContentFailed.Clear();
        vk.Destroy(s.HdrSpace);
        s.HdrSpace = default;
        s.HdrSpaceTried = false;
        int fallbacks = System.Threading.Volatile.Read(ref _vkReload.ReloadFallbacks);
        int gen = System.Threading.Interlocked.Increment(ref _vkReload.Gen);
        System.Threading.Volatile.Write(ref _vkReload.Outcome, new ReloadOutcome(gen, rebuilt, kept, fallbacks));
        log.Always($"AlloyRenderer: hot-reloaded shaders ({rebuilt} rebuilt, {kept} preserved previous on compile error, {fallbacks} embedded fallback)");
    }

    /// <summary>Vulkan counterpart of <see cref="Programs.DropSpliced"/>: drop hosted/content/water/decal/grass/sky
    /// programs and rebuild overridable/spliced scene programs against the active resource chain.</summary>
    internal static void VkDropSpliced()
    {
        VkColourState s = _vkc;
        if (s.Dev is not VkBackend vk || _log is not ExtenderLog log) return;
        VkDropSkyHosted(vk);
        VkDecalDropPrograms(vk, contentEdge: true);
        VkWaterDropPrograms(vk, contentEdge: true);
        VkFluidWaterDropPrograms(vk, contentEdge: true);
        VkGrassDropPrograms(vk, contentEdge: true);
        foreach (VkProg? cp in s.Content.Values) VkProgFree(vk, cp);
        s.Content.Clear();
        s.ContentFailed.Clear();
        if (s.ZeroUbo.IsNull) return;
        ReadOnlySpan<VkPrograms.Id> spliced =
        [
            VkPrograms.Id.Fullbright, VkPrograms.Id.Lit, VkPrograms.Id.LitDeferred, VkPrograms.Id.LitBlended,
            VkPrograms.Id.LitOitFoliage, VkPrograms.Id.DepthFeat, VkPrograms.Id.FullbrightGlow, VkPrograms.Id.LitGlow,
            VkPrograms.Id.SkyDome,
        ];
        foreach (VkPrograms.Id id in spliced)
        {
            VkProg? prev = s.Progs[(int)id];
            VkProg? next = VkBuild(vk, id, log, reuse: prev);
            if (next != null && !ReferenceEquals(next, prev))
            {
                VkProgFree(vk, prev);
                s.Progs[(int)id] = next;
            }
        }
    }

    /// <summary>The colour bracket's resources on one device, replaced whole with the device.</summary>
    private sealed class VkColourState
    {
        public VkBackend? Dev;
        /// <summary>The arena's offset alignment: the device's uniform alignment, at least a vec4.</summary>
        public int Align = 16;
        public bool Failed, Live;
        public readonly VkProg?[] Progs = new VkProg?[VkPrograms.All.Length];
        /// <summary>Content programs by <see cref="VkContentKey"/>; null for one that did not build (logged once).</summary>
        public readonly Dictionary<int, VkProg?> Content = new();
        /// <summary>The pair build generation a content program last failed at: it is tried again when GL rebuilds.</summary>
        public readonly Dictionary<int, int> ContentFailed = new();
        /// <summary>The content table's Vulkan copy, its handles as bindless indices, and the bytes last sent.</summary>
        public BufferId ContentRows;
        public byte[] ContentSent = [], ContentStage = [];
        /// <summary>The bytes of <see cref="ContentSent"/> the buffer holds, and the table and mirror versions they came from.</summary>
        public int ContentSentN;
        public long ContentVersion = -1, ContentTexGen = -1;
        /// <summary>This frame's <c>CxEngine</c> block in the arena, -1 until a program that reads it binds.</summary>
        public int EngineAt = -1;
        public readonly VertexLayoutId[] Layouts = new VertexLayoutId[MeshArena.Formats];
        /// <summary>The reflection record pair's weight target on this device: the colour pass makes the image and
        /// <see cref="VkPipeline"/> keys its attachment set on it, so the one answer settles both.</summary>
        public Format SsrRecW;
        public ImageId Hdr, Depth, G0, G1, G2;
        /// <summary>The standing water the deferred twin records per pixel, read by the rain splash after the walk: its
        /// own memory, since the splash reads it after the frame's resolve.</summary>
        public ImageId G3;
        /// <summary>The reactive mask the beam, particle, halo and weather passes accumulate their coverage into,
        /// beside <see cref="Hdr"/>: its own memory, because it is written from the first of those passes to the last
        /// and read in the post pair, which leaves no window a lane could hand to anything else.</summary>
        public ImageId React;
        /// <summary>The mask has been said to be live on this device.</summary>
        public bool ReactLive;
        /// <summary>The additive class, meshes and particles, in display space, 8 bits a channel as the stock client's own target holds
        /// them, which the resolve lays on after the encode; drawn in the frame <see cref="GlowSeq"/> names.</summary>
        public ImageId Glow;
        public int GlowSeq = -1;
        /// <summary>The prepass depth as a SAMPLED copy: the colour pass's draws cannot sample their own depth
        /// attachment, and the lit stage tests every AO fetch against the depth the estimate was computed from.</summary>
        public ImageId DepthRead;
        /// <summary>What has been copied into <see cref="DepthRead"/> and whether it still speaks for
        /// <see cref="Depth"/>.</summary>
        public readonly DepthSnapshot Snapshot = new();
        /// <summary>Render passes flushed over <see cref="Depth"/> on this device: the count the air's place in the frame is read against.</summary>
        public int WorldPasses;
        public int W, H;
        public BufferId Records, Slots, BonesA, BonesB, TexH, Arena, ZeroUbo, ZeroSsbo, Plt, Impulses;
        public long RecCap, SlotCap, BoneCapA, BoneCapB, TexHCap, PltCap;
        public int BonesParity, BoneSeedAllFrames = 2;
        /// <summary>Frame clock latched once at the head of <see cref="VkRecordFrame"/>, shared by every program's <c>uNow</c>.</summary>
        public float FrameNow;
        /// <summary>Inverse view-projection of the main view regardless of whether a sky dome drew (used by resolve air-rip in interiors).</summary>
        public Matrix4x4 MainInvVp;
        /// <summary>The PLT rows' and master palette's send counts last mirrored; -1 = never.</summary>
        public long PltSends = -1, PaletteSends = -1;
        public ImageId Palette;
        /// <summary>Record slots moved since the last upload; <see cref="DirtyAll"/> when the list overflowed.</summary>
        public int[] Dirty = new int[VkHandoverSeats];
        public int DirtyN;
        public bool DirtyAll = true;
        public uint[] TexHTable = [];
        public byte[] ArenaBytes = new byte[ArenaCap];
        /// <summary>The arena offset of the pass block copied last, -1 for none this frame, and what it was copied from.</summary>
        public int PassAt = -1;
        public long PassStamp;
        public float PassMips;
        public int ArenaUsed;
        /// <summary>How many times the arena has been rewound. Every memo of an arena OFFSET carries it, so a
        /// rewind cannot leave a program reusing a slice another pass has since written over.</summary>
        public int ArenaGen;
        public ImageId Tex2D, TexU2D, Tex2DArray, Tex3D, TexCube, TexCubeArray, Depth2DArray, DepthCubeArray, DecalLayer, DecalSurf;
        public SamplerId Linear, Shadow;
        /// <summary>The blocker search's sampler: no compare and NEAREST, so a raw view reads one stored depth
        /// rather than a blend of four, which is what GL's own sampler object strips the arrays down to.</summary>
        public SamplerId Raw;
        public CommandList? Side;
        /// <summary>The frame's async queue work: the froxel build and the fog volume, beside the prepass through the G-buffer pass.</summary>
        public CommandList? Async;
        public uint WhiteIndex, NullIndex;
        public long Drawn, Skipped;
        /// <summary>This frame's colour pass wrote the G-buffer.</summary>
        public bool GbufWritten;
        /// <summary>This frame's colour pass wrote G-buffer slot 3 (standing water, <see cref="G3"/>).</summary>
        public bool G3Written;
        /// <summary>This frame's deferred pass will run mover debt, so baked writers sample <c>uLmC</c>.</summary>
        public bool MoverDebt;
        /// <summary>The blended range is being issued and this frame's deferred walk wrote the light record it reads.</summary>
        public bool LightRec;
        /// <summary>The scene HDR target is display-encoded for this pass, so blended shaders emit display-space colour.</summary>
        public bool DisplayBlend;
        /// <summary>In-place linear &lt;-&gt; display bracket compute pipeline for <see cref="Hdr"/>.</summary>
        public PipelineId HdrSpace;
        public int HdrSpaceGroup;
        public bool HdrSpaceTried;
        /// <summary>The OIT accumulation is being issued: the lit and unlit stages write the weighted pair (<c>uOit</c> 1).</summary>
        public bool Oit;
        /// <summary>The current OIT accumulation pass attaches the 4-target foliage pair (<c>oFolAlbedo</c>/<c>oFolNormal</c>)
        /// so <see cref="WashFoliage"/> batches route through <see cref="VkPrograms.Id.LitOitFoliage"/>.</summary>
        public bool OitFoliage;
        /// <summary>The blended batches this frame's accumulation stepped over, for the pass after the resolve.</summary>
        public int OitOut;
        /// <summary>The shadow terms a lit bind was handed have been said once.</summary>
        public bool ShadowSaid;
        /// <summary>Binds whose refilled loose block differed from the one already staged this frame, this device,
        /// and the first one named: its program, the byte that differed and the member holding it.</summary>
        public int LooseChanges;
        public string LooseChangeNote = "";
        /// <summary>A CPU multi-draw's index-buffer byte offsets as element indices, per call.</summary>
        public int[] Firsts = new int[4096];
    }

    private static VkColourState _vkc = new();

    /// <summary>Slots the hand-over list seats between one pass's staging and the Vulkan frame's upload. Past
    /// it the frame sends the table whole, so it is sized for the movers a crowded area stages, not the few a
    /// quiet one does.</summary>
    internal const int VkHandoverSeats = 8192;

    /// <summary>The Vulkan frame's scene depth, which CX's windows test their world anchors against; null id before one.</summary>
    internal static ImageId VkSceneDepth => _vkc.Depth;

    /// <summary>The frame clock latched once at the start of <see cref="VkRecordFrame"/>, eliminating mid-frame <c>uNow</c> cache invalidations.</summary>
    internal static float VkFrameNow => _vkc.FrameNow > 0f ? _vkc.FrameNow : TexStream.Clock;

    /// <summary>The per-frame uniform arena: every bind's pass block and loose block in a frame, at the device's offset
    /// alignment. Past it a frame refuses (logged) rather than reallocating under a list that names the old buffer.</summary>
    private const int ArenaCap = 4 << 20;
    /// <summary>The stand-in blocks' size: past every block a colour stage declares.</summary>
    private const int ZeroUboBytes = 16384, ZeroSsboBytes = 1 << 20;
    /// <summary>The draw buffer the G-buffer's first lane sits on, as GBuffer attaches it on GL.</summary>
    private const int GbufFirst = 4;
    /// <summary>Attachments the colour pass names: scene colour, three slots routed nowhere, the G-buffer's four.
    /// ponytail: eight is every colour attachment the RHI seats; the next lane needs a packed one or two passes.</summary>
    private const int ColourTargets = 8;

    /// <summary>Which attachment set a pipeline draws into.</summary>
    private enum VkTargets : byte { Prepass, Colour, Forward, Decal, Mask, Velocity, ColourRefl, Probe, Oit, ForwardDepth, Cover, Glow, OitDepth, CoverDepth, ColourDry, ColourReflDry, OitFoliage }

    /// <summary>The eight per-batch values, in <c>VkGlsl.Push</c>'s order; <see cref="Pull"/> is a wash batch's
    /// <see cref="WorldDepth.Pull"/> and zero for every other.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct VkBatchPush
    {
        public int DrawBase;
        public float AlphaCut;
        public int SsaoOn;
        public float AoDirect;
        public int Decal, Solid, OitGob;
        public float Pull;
    }

    /// <summary>The slots <see cref="Issue.UploadDraws"/> moved, handed over before it clears them.
    /// <paramref name="whole"/> = send the whole table instead of these runs.</summary>
    internal static void VkNoteDirty(int[] dirty, int n, bool whole)
    {
        VkColourState s = _vkc;
        RecordUploads.NoteMarks(n);
        if (s.DirtyAll) return;
        if (whole || DirtyFull(s.DirtyN, n, s.Dirty.Length))
        {
            if (!whole) RecordUploads.Claim(RecordWhole.Handover);
            s.DirtyAll = true; s.DirtyN = 0; return;
        }
        if (n > 0)
        {
            Array.Copy(dirty, 0, s.Dirty, s.DirtyN, n);
            s.DirtyN += n;
        }
    }

    /// <summary>The device's colour resources and programs, made once per device; false (Alloy failed, loudly) when one
    /// refused. The targets follow the render size.</summary>
    private static bool VkEnsure(VkBackend vk, int w, int h, ExtenderLog log)
    {
        if (_vkc.Dev != vk) _vkc = new VkColourState { Dev = vk, Align = Math.Max(vk.UniformAlign, 16) };
        VkColourState s = _vkc;
        if (s.Failed) return false;
        if (s.ZeroUbo.IsNull && !VkMakeStatic(vk, s, log)) { s.Failed = true; return false; }
        if (s.W != w || s.H != h)
        {
            vk.Destroy(s.Hdr); vk.Destroy(s.Depth); vk.Destroy(s.G0); vk.Destroy(s.G1); vk.Destroy(s.G2); vk.Destroy(s.G3);
            vk.Destroy(s.DepthRead);
            vk.Destroy(s.React);
            vk.Destroy(s.Glow);
            // the deferred dispatch loads and stores the scene colour as an image, so it is a storage image too
            s.Hdr = VkTarget(vk, Format.Rgba16F, w, h, "vk scene colour", ImageUse.Storage | ImageUse.CopySrc);
            s.Depth = VkTarget(vk, Format.D32F, w, h, "vk scene depth", ImageUse.CopySrc);
            s.G0 = VkTarget(vk, Format.Rgba32Ui, w, h, "vk g-buffer 0", alias: AliasLanes.Wide);
            s.G1 = VkTarget(vk, Format.Rgba32Ui, w, h, "vk g-buffer 1", alias: AliasLanes.Second);
            s.G2 = VkTarget(vk, Format.Rg32Ui, w, h, "vk g-buffer 2", alias: AliasLanes.Narrow);
            s.G3 = VkTarget(vk, Format.R8, w, h, "vk g-buffer standing water");
            // cleared once a frame outside any pass, which is a transfer
            s.React = VkTarget(vk, Format.R8, w, h, "vk reactive mask", ImageUse.CopyDst);
            s.Glow = VkTarget(vk, Format.Rgba8, w, h, "vk glow layer", ImageUse.CopyDst);
            s.GlowSeq = -1;
            s.DepthRead = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, w, h, 1, 1, 1, 1,
                                                       ImageUse.Sampled | ImageUse.CopyDst, "vk scene depth copy"));
            s.W = w; s.H = h;
            s.Snapshot.Remade();
            if (s.Hdr.IsNull || s.Depth.IsNull || s.G0.IsNull || s.G1.IsNull || s.G2.IsNull || s.G3.IsNull
                || s.React.IsNull || s.Glow.IsNull || s.DepthRead.IsNull)
            {
                s.Failed = true;
                log.Always($"AlloyRenderer: the Vulkan scene targets at {w}x{h} were REFUSED (logged above)");
                return false;
            }
        }
        return true;
    }

    /// <summary>The scene depth as it stands into <see cref="VkColourState.DepthRead"/>, outside any pass. Nothing
    /// when no pass has written depth since the last one: the snapshot there already IS that depth.</summary>
    private static void VkCopyDepth(CommandList cl, VkColourState s)
        => s.Snapshot.Take(cl, s.Depth, s.DepthRead, s.W, s.H);

    /// <summary>A scene target: sampled by the passes after it, and nothing else unless <paramref name="extra"/>
    /// says so -- a copy flag the target does not need costs it the device's framebuffer compression.</summary>
    private static ImageId VkTarget(VkBackend vk, Format f, int w, int h, string label, ImageUse extra = ImageUse.None, string? alias = null)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, f, w, h, 1, 1, 1, 1,
                                        (f.IsDepth() ? ImageUse.DepthTarget : ImageUse.ColorTarget)
                                        | ImageUse.Sampled | extra, label, alias));

    /// <summary>Everything that does not follow the render size: the programs, the layouts, the stand-ins, the arena.</summary>
    private static bool VkMakeStatic(VkBackend vk, VkColourState s, ExtenderLog log)
    {
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            s.Layouts[f] = vk.CreateVertexLayout(MeshArena.VkLayout((MeshArena.Fmt)f));
            if (s.Layouts[f].IsNull) { log.Always($"AlloyRenderer: the Vulkan device REFUSED arena layout {(MeshArena.Fmt)f}"); return false; }
        }
        VkWarmupCold(vk, log);
        foreach (VkPrograms.Id id in VkPrograms.All)
        {
            VkProg? p = VkBuild(vk, id, log);
            if (p == null)
            {
                log.Always($"AlloyRenderer: the Vulkan {id} program did not build (logged above)");
                return false;
            }
            s.Progs[(int)id] = p;
        }
        s.ZeroUbo = vk.CreateBuffer(new BufferDesc(ZeroUboBytes, BufferUse.Uniform, MemoryKind.Device, "vk zero block"));
        s.ZeroSsbo = vk.CreateBuffer(new BufferDesc(ZeroSsboBytes, BufferUse.Storage, MemoryKind.Device, "vk zero storage"));
        s.Arena = vk.CreateBuffer(new BufferDesc(ArenaCap, BufferUse.Uniform, MemoryKind.Upload, "vk uniform arena"));
        s.Impulses = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<ImpulseBlock>(), BufferUse.Uniform, MemoryKind.Upload, "vk world impulses"));
        if (!s.Impulses.IsNull)
        {
            ImpulseBlock emptyImp = default;
            vk.Upload(s.Impulses, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<ImpulseBlock>(in emptyImp)));
        }
        s.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        s.Shadow = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp, GlDepth.NearerOrEqual));
        s.Raw = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        s.Tex2D = VkStandIn(vk, ImageKind.Tex2D, Format.Rgba8, 1, "2D");
        s.TexU2D = VkStandIn(vk, ImageKind.Tex2D, Format.Rgba32Ui, 1, "uint 2D");
        s.Tex2DArray = VkStandIn(vk, ImageKind.Tex2DArray, Format.Rgba8, 1, "2D array");
        s.Tex3D = VkStandIn(vk, ImageKind.Tex3D, Format.Rgba8, 1, "3D");
        s.TexCube = VkStandIn(vk, ImageKind.Cube, Format.Rgba8, 6, "cube");
        s.TexCubeArray = VkStandIn(vk, ImageKind.CubeArray, Format.Rgba8, 6, "cube array");
        s.Depth2DArray = VkStandIn(vk, ImageKind.Tex2DArray, Format.D32F, 1, "shadow array");
        s.DepthCubeArray = VkStandIn(vk, ImageKind.CubeArray, Format.D32F, 6, "shadow cube array");
        s.DecalLayer = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Storage, "vk decal layer stand-in"));
        s.DecalSurf = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, 1, 1, 1, 1, 1, 1, ImageUse.Storage, "vk decal surface stand-in"));
        // the resolve reads three never-negative channels of the weight record and no alpha; settled before the
        // prewarm builds a reflection-set pipeline, which keys on it
        s.SsrRecW = PackedColour.Or16F(vk, SsrAttach, SsrRecWLabel, log, SsrRecUnneeded);
        s.Side = new CommandList("vulkan colour pass", 1 << 20, log);
        s.Async = new CommandList("vulkan async", 64 << 10, log) { Async = true };
        if (s.ZeroUbo.IsNull || s.ZeroSsbo.IsNull || s.Arena.IsNull || s.Impulses.IsNull || s.Tex2D.IsNull || s.TexU2D.IsNull || s.Tex2DArray.IsNull
            || s.Tex3D.IsNull || s.TexCube.IsNull || s.TexCubeArray.IsNull || s.Depth2DArray.IsNull || s.DepthCubeArray.IsNull
            || s.DecalLayer.IsNull || s.DecalSurf.IsNull || s.Linear.IsNull || s.Shadow.IsNull || s.Raw.IsNull)
        {
            log.Always("AlloyRenderer: the Vulkan colour pass's constant resources were REFUSED (logged above)");
            return false;
        }
        log.Info($"AlloyRenderer: the Vulkan colour programs are built -- {VkPrograms.All.Length} programs, {MeshArena.Formats} arena layouts");
        return true;
    }

    private sealed class VkWarmState
    {
        public Thread? Worker;
        public VkBackend? Dev;
    }

    private static readonly VkWarmState _vkWarm = new();

    /// <summary>Starts cold SPIR-V and compute-pipeline compilation on a background thread when the Vulkan window
    /// opens (main menu), overlapping cold compilation with module loading and character select. No-op when the
    /// on-disk pipeline cache is already seeded.</summary>
    internal static void PrewarmColdAsync(VkBackend vk, ExtenderLog log)
    {
        if (vk.PipelineCacheSeeded) return;
        lock (_vkWarm)
        {
            if (_vkWarm.Dev == vk && _vkWarm.Worker != null) return;
            _vkWarm.Dev = vk;
            var t = new Thread(() => VkWarmupColdInner(vk, log, embeddedOnly: true, mergeNow: false))
            { Name = "cx-shaderwarm", IsBackground = true };
            _vkWarm.Worker = t;
            t.Start();
        }
    }

    /// <summary>Waits for any background cold-shader warmup on <paramref name="vk"/> and merges its compute pipeline
    /// caches into <see cref="VkBackend"/> on the frame thread.</summary>
    internal static void JoinPrewarmCold(VkBackend vk)
    {
        Thread? worker;
        lock (_vkWarm)
        {
            worker = _vkWarm.Dev == vk ? _vkWarm.Worker : null;
            if (worker != null) _vkWarm.Worker = null;
        }
        worker?.Join();
        vk.MergeWarmComputeCaches();
    }

    /// <summary>Translates and parallel-compiles every uncached core colour, optional world, and deferred/compute
    /// stage in one multi-threaded shaderc batch. No-op when the on-disk SPIR-V cache is warm.</summary>
    private static void VkWarmupCold(VkBackend vk, ExtenderLog log)
    {
        JoinPrewarmCold(vk);
        VkWarmupColdInner(vk, log, embeddedOnly: false, mergeNow: true);
    }

    private static void VkWarmupColdInner(VkBackend vk, ExtenderLog log, bool embeddedOnly, bool mergeNow)
    {
        var batch = new List<(string Source, string Name, ShaderStage Kind)>(80);
        ReadOnlySpan<VkPrograms.Id> ids =
        [
            VkPrograms.Id.Fullbright, VkPrograms.Id.Lit, VkPrograms.Id.LitDeferred, VkPrograms.Id.LitBlended,
            VkPrograms.Id.LitOitFoliage,
            VkPrograms.Id.Depth, VkPrograms.Id.DepthKey, VkPrograms.Id.DepthFeat,
            VkPrograms.Id.FullbrightGlow, VkPrograms.Id.LitGlow, VkPrograms.Id.SkyDome,
            VkPrograms.Id.Decal, VkPrograms.Id.Water, VkPrograms.Id.WaterFluid, VkPrograms.Id.FluidObs, VkPrograms.Id.HighlightMask, VkPrograms.Id.Motion,
            VkPrograms.Id.Grass, VkPrograms.Id.GrassBlade, VkPrograms.Id.GrassDepth, VkPrograms.Id.GrassBladeDepth,
            VkPrograms.Id.GrassMotion, VkPrograms.Id.GrassBladeMotion,
        ];
        for (int i = 0; i < ids.Length; i++)
        {
            VkProgramText t = VkPrograms.Text(ids[i], log, embeddedOnly);
            if (t.Error != null) continue;
            if (!string.IsNullOrEmpty(t.Vs)) batch.Add((VkBackend.Translate(t.Vs), $"vk {ids[i]} vs", ShaderStage.Vertex));
            if (!string.IsNullOrEmpty(t.Fs)) batch.Add((VkBackend.Translate(t.Fs), $"vk {ids[i]} fs", ShaderStage.Fragment));
        }
        void AddDef(string resref, string? define, string label, VkPushTail pushTail = default)
        {
            string? over = embeddedOnly ? null : ShaderResource.Override(resref, log);
            if (VkDefText(resref, define, label, log, over, out _, pushTail) is ({ } t, _) && t.Error == null)
                batch.Add((VkBackend.Translate(t.Cs), label, ShaderStage.Compute));
        }
        AddDef(DeferredShadows.ShdCs, VkDefWaveOr(vk, null), "vk deferred shadow record");
        AddDef(DeferredLights.ShdCs, null, "vk deferred walk");
        AddDef(DeferredLights.ShdCs, "CX_FILM_PASS 1", "vk deferred film");
        AddDef(ShdOitFolCs, null, "vk oit foliage light");
        if (vk.WaveOps)
        {
            AddDef(DeferredLights.ShdCs, VkDefWave, "vk deferred walk with wave lockstep");
            AddDef(DeferredLights.ShdCs, "CX_FILM_PASS 1\n" + VkDefWave, "vk deferred film with wave lockstep");
            AddDef(ShdOitFolCs, VkDefWave, "vk oit foliage light with wave lockstep");
        }
        AddDef(MoverDebt.ShdCs, VkDefWaveOr(vk, null), "vk mover debt");
        AddDef(AlloyLights.ShdClusterCs, null, "vk froxel build");
        AddDef(ShdLightVol, null, "vk light volume fill");
        AddDef("cx_bakeenc_c", "CX_BAKEENC_LAYER 1", "vk lightmap encoder");
        AddDef("cx_probe_box_c", null, PipeFeatures.Probe + "box chain");
        AddDef("cx_probe_ggx", null, PipeFeatures.Probe + "GGX prefilter", VkProbeGgxTail());
        AddDef("cx_probe_sh", null, PipeFeatures.Probe + "SH9 projection");
        AddDef(SkyView.Shd, null, "vk sky bake");
        AddDef(AirScene.ShdCs, VkAirDiv, "vk air dust");
        AddDef(FluidWater.ShdFftInitCs, null, "vk fluid fft init");
        AddDef(FluidWater.ShdFftSpecCs, null, "vk fluid fft spec");
        AddDef(FluidWater.ShdFftHCs, null, "vk fluid fft h");
        AddDef(FluidWater.ShdFftVCs, null, "vk fluid fft v");
        AddDef(FluidWater.ShdFftPackCs, null, "vk fluid fft pack");
        AddDef(FluidWater.ShdObsCs, null, "vk fluid obstacle");
        AddDef(FluidWater.ShdObsDiffCs, null, "vk fluid obs diffuse");
        AddDef(FluidWater.ShdObsApplyCs, null, "vk fluid obs apply");
        AddDef(FluidWater.ShdFlowIterCs, null, "vk fluid flow iter");
        AddDef(FluidWater.ShdFlowGradCs, null, "vk fluid flow grad");
        AddDef(FluidWater.ShdNsAdvCs, null, "vk fluid ns adv");
        AddDef(FluidWater.ShdNsDivCs, null, "vk fluid ns div");
        AddDef(FluidWater.ShdNsSorCs, null, "vk fluid ns sor");
        AddDef(FluidWater.ShdNsPrjCs, null, "vk fluid ns prj");
        AddDef(FluidWater.ShdWetCs, null, "vk fluid ground wet");
        AddDef(FluidWater.ShdRipCs, null, "vk fluid rip");
        AddDef(FluidWater.ShdPartCs, null, "vk fluid particles cs");
        AddDef(FogVolume.ShdLightCs, null, "vk vfog light");
        AddDef(FogVolume.ShdSumCs, null, "vk vfog integrate");
        AddDef(Weather.ShdWeatherCull, VkDefWaveOr(vk, null), "vk weather cull");
        AddDef(Weather.ShdSplashCs, null, "vk weather splash prepass");
        AddDef("cx_wx_scat_c", null, "vk weather map scatter");
        AddDef("cx_wx_int_c", null, "vk weather map integrate");
        AddDef("cx_wx_shel_c", null, "vk weather shelter cache");
        AddDef("cx_wx_noise_c", null, "vk weather noise tile");
        AddDef("cx_wx_ripl_c", null, "vk weather ripple tile");
        AddDef("cx_wx_snowdn_c", null, "vk weather snow downsample");
        AddDef("cx_wx_snowblur_c", null, "vk weather snow blur");
        // Pure embedded compute stages for cull, caster gather and hi-Z.
        batch.Add((VkBackend.Translate(CullPass.CullCs), "CullPassVk frustum cull", ShaderStage.Compute));
        batch.Add((VkBackend.Translate(CullPass.SortCs), "CullPassVk back-to-front rank sort", ShaderStage.Compute));
        string hiz = ShaderSource.Get("cx_hiz_c.glsl");
        batch.Add((VkBackend.Translate(hiz.Replace(VkGlsl.Version, VkGlsl.Version + "#define CX_HIZ_FIRST\n")), "CullPassVk hi-Z first level", ShaderStage.Compute));
        batch.Add((VkBackend.Translate(hiz), "CullPassVk hi-Z level", ShaderStage.Compute));
        batch.Add((VkBackend.Translate(CasterGather.GatherCs), "CasterGatherVk caster cull", ShaderStage.Compute));
        batch.Add((VkBackend.Translate(CasterGather.LayerCs), "CasterGatherVk layered caster cull", ShaderStage.Compute));
        batch.Add((VkBackend.Translate(SsaoPassVk.HalfDepthCs()), "vk ssao half depth", ShaderStage.Compute));
        // SSAO fullscreen stages (embedded).
        void AddPair(string vsGlsl, string fsGlsl, IReadOnlyDictionary<string, uint> units, string label)
        {
            VkProgramText t = VkGlsl.Translate(vsGlsl, fsGlsl, units);
            if (t.Error != null) return;
            batch.Add((VkBackend.Translate(t.Vs), $"{label} vs", ShaderStage.Vertex));
            batch.Add((VkBackend.Translate(t.Fs), $"{label} fs", ShaderStage.Fragment));
        }
        string postVs = ShaderStages.Source(PostChain.ShdPostVs);
        AddPair(postVs, ShaderStages.Source(SsaoPass.ShdSsaoFs), VkPrograms.Units, "vk SSAO visibility");
        AddPair(postVs, ShaderStages.Source(SsaoPass.ShdSsaoBlurFs), VkPrograms.Units, "vk SSAO blur");
        AddPair(PostChain.FullscreenVs, SsaoPass.AccumFs, VkPrograms.Units, "vk SSAO accumulate");
        VkProgramText under = WorldDepth.Translate(ShaderResource.Tokens(postVs),
            ShaderResource.Tokens(ShaderSource.Get(FluidWater.ShdUnderFs + ".glsl")), VkPrograms.Units);
        if (under.Error == null)
        {
            batch.Add((VkBackend.Translate(under.Vs), "fluid underwater vs", ShaderStage.Vertex));
            batch.Add((VkBackend.Translate(under.Fs), "fluid underwater fs", ShaderStage.Fragment));
        }
        // Both coverage programs are embedded and use no content-stage images. Match
        // PostChainVk.Program's tokens and bindings without creating targets or touching history.
        void AddSkyCoverage(string file, string label)
        {
            string fs = ShaderResource.Tokens(ShaderSource.Get(file));
            AddPair(ShaderResource.Tokens(PostChain.FullscreenVs), fs, PostChainVk.UnitsFor(fs), label);
        }
        AddSkyCoverage(PostStack.SkyCoverFs, "vk post sky coverage");
        AddSkyCoverage(PostStack.DofSkyFs, "vk post dof sky coverage");
        // Thunderstorm sky & bolt stages (use WorldDepth.Translate so SPIR-V cache keys match BuildStorm*Prog).
        void AddWorldPair(string vsGlsl, string fsGlsl, IReadOnlyDictionary<string, uint> units, string label)
        {
            VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(vsGlsl), ShaderResource.Tokens(fsGlsl), units);
            if (t.Error != null) return;
            batch.Add((VkBackend.Translate(t.Vs), $"{label} vs", ShaderStage.Vertex));
            batch.Add((VkBackend.Translate(t.Fs), $"{label} fs", ShaderStage.Fragment));
        }
        AddWorldPair(postVs, ShaderStages.Source(Weather.ShdStormSkyFs), VkPrograms.Units, "vk storm sky");
        AddWorldPair(ShaderStages.Source(Weather.ShdStormVs), ShaderStages.Source(Weather.ShdStormFs), VkPrograms.Units, "vk storm bolts");
        AddWorldPair(ShaderSource.Get(FluidWater.ShdPartVs + ".glsl"), ShaderSource.Get(FluidWater.ShdPartFs + ".glsl"), VkPrograms.Units, "vk fluid splash");
        AddWorldPair(postVs, ShaderSource.Get(FluidWater.ShdUnderFs + ".glsl"), VkPrograms.Units, "vk fluid underwater");
        AddWorldPair(ShaderSource.Get("cx_gobglow_v.glsl"), ShaderSource.Get("cx_gobglow_f.glsl"), VkPrograms.Units, "vk highlight glow");
        VulkanToolchain.PrecompileBatch(CollectionsMarshal.AsSpan(batch));
        var compSpirvs = new List<byte[]>(32);
        for (int i = 0; i < batch.Count; i++)
            if (batch[i].Kind == ShaderStage.Compute && VulkanToolchain.TryGetCached(batch[i].Source, ShaderStage.Compute) is { } spv)
                compSpirvs.Add(spv);
        vk.WarmComputePipelines(compSpirvs, mergeNow);
    }

    /// <summary>The stand-ins handed over for sampling in the submit the async list waits on: either queue binds them, so
    /// neither may move one while the other runs. The caster maps were handed over by their own flush.</summary>
    private static void VkHandOverStandIns(CommandList cl)
    {
        VkColourState s = _vkc;
        ReadOnlySpan<ImageId> stand = [s.Tex2D, s.TexU2D, s.Tex2DArray, s.Tex3D, s.TexCube, s.TexCubeArray, s.Depth2DArray, s.DepthCubeArray];
        cl.ReadImages(stand);
    }

    /// <summary>A stand-in of one texel per layer: transparent black, or a depth of 1.0 that every shadow compare passes.</summary>
    private static ImageId VkStandIn(VkBackend vk, ImageKind kind, Format f, int faces, string label)
    {
        int layers = kind is ImageKind.Cube or ImageKind.CubeArray ? 1 : 1;
        ImageId img = vk.CreateImage(new ImageDesc(kind, f, 1, 1, 1, 1, layers, 1, ImageUse.Sampled | ImageUse.CopyDst | ImageUse.Async,
                                                   $"vk stand-in {label}"));
        if (img.IsNull) return img;
        Span<byte> texel = stackalloc byte[16];
        texel.Clear();
        if (f == Format.D32F) MemoryMarshal.Write(texel, 1f);
        int bytes = (int)VkBackend.LevelBytes(new ImageDesc(kind, f, 1, 1, 1, 1, layers, 1, ImageUse.Sampled, ""), 0);
        for (int layer = 0; layer < faces; layer++) vk.Upload(img, 0, layer, texel[..bytes]);
        return img;
    }

    /// <summary>Named program <paramref name="id"/>, built by <see cref="VkBuild(VkBackend, VkProgramText, string, bool, ExtenderLog)"/>.
    /// One that does not compile with a content copy in an override region is built again with every such region's
    /// stub, and the stub stays for the rest of the module (<see cref="Programs.ProgramsState.OverrideStub"/>).</summary>
    private static VkProg? VkBuild(VkBackend vk, VkPrograms.Id id, ExtenderLog log,
                                   bool embeddedOnly = false, bool allowEmbeddedFallback = true, VkProg? reuse = null)
    {
        bool lit = id is VkPrograms.Id.Lit or VkPrograms.Id.LitDeferred or VkPrograms.Id.LitBlended or VkPrograms.Id.LitOitFoliage or VkPrograms.Id.LitGlow or VkPrograms.Id.Decal;
        (string Vs, string Fs)? gl = VkPrograms.GlText(id, log, embeddedOnly);
        if (reuse != null && gl is { } g && reuse.Embedded == embeddedOnly
            && string.Equals(reuse.GlVs, g.Vs, StringComparison.Ordinal)
            && string.Equals(reuse.GlFs, g.Fs, StringComparison.Ordinal))
            return reuse;
        VkProgramText t = gl is { } g0
            ? VkPrograms.TranslateGl(id, g0.Vs, g0.Fs)
            : new VkProgramText { Error = "its vertex stage does not put last frame's blade back (an override without the sway's velocity arm)" };
        if (reuse != null && t.Error == null && reuse.Embedded == embeddedOnly
            && string.Equals(reuse.SrcVs, t.Vs, StringComparison.Ordinal)
            && string.Equals(reuse.SrcFs, t.Fs, StringComparison.Ordinal))
        {
            if (gl is { } g1) { reuse.GlVs = g1.Vs; reuse.GlFs = g1.Fs; }
            return reuse;
        }
        VkProg? p = VkBuild(vk, t, $"{id}", lit, log);
        (string Vs, string Fs)? builtGl = gl;
        bool usedFallback = embeddedOnly;
        if (p == null && !embeddedOnly && !Programs.State.OverrideStub)
        {
            Programs.State.OverrideStub = true;
            (string Vs, string Fs)? stubGl = VkPrograms.GlText(id, log);
            VkProgramText stub = stubGl is { } sg ? VkPrograms.TranslateGl(id, sg.Vs, sg.Fs) : t;
            if (stub.Vs != t.Vs || stub.Fs != t.Fs)
            {
                VkProg? stubProg = VkBuild(vk, stub, $"{id}", lit, log);
                if (stubProg != null)
                {
                    log.Always($"AlloyRenderer: the server's inc_target.shd does not compile in Alloy's {id} program -- Alloy's "
                             + "target shape draws until the module changes");
                    p = stubProg;
                    builtGl = stubGl;
                }
                else
                {
                    Programs.State.OverrideStub = false;
                }
            }
            else
            {
                Programs.State.OverrideStub = false;
            }
        }
        if (p == null && !embeddedOnly && allowEmbeddedFallback)
        {
            (string Vs, string Fs)? embGl = VkPrograms.GlText(id, log, embeddedOnly: true);
            VkProgramText emb = embGl is { } eg ? VkPrograms.TranslateGl(id, eg.Vs, eg.Fs) : t;
            if (emb.Vs != t.Vs || emb.Fs != t.Fs)
            {
                log.Always($"AlloyRenderer: {id}'s shader override did not build (logged above) -- falling back to the embedded stage");
                NotePassShaderFallback(id.ToString());
                p = VkBuild(vk, emb, $"{id}", lit, log);
                if (p != null) { usedFallback = true; builtGl = embGl; }
            }
        }
        if (p != null)
        {
            p.Id = id; p.Deferred = id == VkPrograms.Id.LitDeferred; p.Embedded = usedFallback;
            if (builtGl is { } bg) { p.GlVs = bg.Vs; p.GlFs = bg.Fs; }
        }
        return p;
    }

    /// <summary>A content program's cache key: its feature id and variant.</summary>
    private static int VkContentKey(int feat, ContentVariant v) => feat * 8 + (int)v;

    /// <summary>Content pair <paramref name="feat"/>'s <paramref name="v"/> program on this device, built the first time a
    /// batch asks and rebuilt when GL rebuilds the pair; null when GL has no such program or Vulkan refused it (logged
    /// once per build: its parts then draw the plain lit or depth program, as GL's do when a pair is not run).</summary>
    private static VkProg? VkContent(int feat, ContentVariant v) => VkContent(feat, v, out _);

    private static VkProg? VkContent(int feat, ContentVariant v, out bool compiling)
    {
        compiling = false;
        VkColourState s = _vkc;
        int key = VkContentKey(feat, v), epoch = ContentPrograms.Epoch(feat);
        if (s.Content.TryGetValue(key, out VkProg? p) && (p == null ? s.ContentFailed.GetValueOrDefault(key) == epoch : p.Epoch == epoch))
            return p;
        if (_log == null || s.Dev == null) return null;
        // Always compile custom .mtr content shaders asynchronously on cx-shaders (even under the loading hold):
        // synchronous compilation of a single custom shader (4-5 variants) can stall the hold for >2 s and trip
        // the cap while its few parts draw cleanly on the plain lit path until the worker finishes.
        if (!VkContentCompile.TryGetOrQueue(feat, (int)v, sync: false, out VkContentCompile.CompiledContent? c, _log))
        {
            compiling = true;
            return null;   // compiling asynchronously on cx-shaders; do NOT cache failure so next frame retries
        }
        if (c == null) p = null;
        else if (!c.Ok)
        {
            if (c.StageUnitFailed)
            {
                string why = c.Text?.Error ?? c.Error ?? "stage unit budget exceeded";
                StageResources.Fail(c.NativeVs, why, _log);
                StageResources.Fail(c.NativeFs, why, _log);
            }
            if (c.Error != null) _log.Always(c.Error);
            _log.Always($"AlloyRenderer: Vulkan {c.Label} NOT RUN (logged above) -- its parts draw the plain program");
            p = null;
        }
        else
        {
            p = new VkProg
            {
                Lit = true, Label = c.Label, Opaques = c.Opaques, Refl = c.Refl, React = c.React,
                ReadsEngine = c.ReadsEngine, ReadsPass = c.ReadsPass, TexBound = c.TexBound,
                Vs = s.Dev.CreateShader(ShaderStage.Vertex, c.VsSpirv!, $"vk {c.Label} vs"),
                Fs = s.Dev.CreateShader(ShaderStage.Fragment, c.FsSpirv!, $"vk {c.Label} fs"),
                Members = c.Members, Block = LooseBlock.Block(c.BlockBytes), Names = c.Names,
            };
            if (p.Vs.IsNull || p.Fs.IsNull)
            {
                _log.Always($"AlloyRenderer: Vulkan {c.Label} NOT RUN (logged above) -- its parts draw the plain program");
                p = null;
            }
            else
            {
                LooseBlock.Resolve(p.Names, () =>
                {
                    p.L = Programs.LitLocs();
                    p.LmMoverOff = LooseBlock.Loc("uLmMoverOff");
                    p.CastDither = LooseBlock.Loc("uCastDither");
                });
                if (c.NativeVs >= 0 || c.NativeFs >= 0) VkStageAttach(p, c.NativeVs, c.NativeFs);
                p.Plan = VkBindPlan.Build(p.Opaques);
            }
        }
        if (p != null)
        {
            p.Feat = feat; p.Epoch = epoch; p.Deferred = v == ContentVariant.Deferred; p.Variant = v;
            _log.Always($"AlloyRenderer: Vulkan {p.Label} built -- its parts draw the content's own stages");
        }
        else s.ContentFailed[key] = epoch;
        s.Content[key] = p;
        return p;
    }

    /// <summary>Prepare content pair <paramref name="feat"/>'s layered caster twin for this shadow flush, staging its
    /// loose block and <c>CxEngine</c> UBO outside any render pass. False when still compiling or unavailable.</summary>
    internal static bool VkContentCasterPrepare(CommandList cl, int feat, int dither, int mapSize,
                                                out ShaderId vs, out ShaderId fs, out int epoch, out string label,
                                                out int looseAt, out int engAt, out bool compiling)
    {
        vs = default; fs = default; epoch = 0; label = ""; looseAt = -1; engAt = -1;
        VkProg? p = VkContent(feat, ContentVariant.CasterLayer, out compiling);
        if (p == null) return false;
        if (p.ReadsEngine)
        {
            engAt = VkStageEngine(cl, out _, out _);
            if (engAt < 0) return false;
        }
        if (p.Block.Length > 0)
        {
            Array.Clear(p.Block);
            int* vp = stackalloc int[4];
            vp[0] = 0; vp[1] = 0; vp[2] = mapSize; vp[3] = mapSize;
            LooseBlock.Capture(p.Members, p.Block);
            try
            {
                UploadFeatureTerms(p.L.Feat, vp);
                LooseBlock.Set(p.L.Feat.LodBias, 0f);
                LooseBlock.Set(p.L.Feat.Now, VkFrameNow);
                LooseBlock.Set(p.CastDither, dither);
                VkStageFrame(p);
            }
            finally { LooseBlock.EndCapture(); }
            looseAt = VkStageUniforms(cl, p.Block, out _, out _);
            if (looseAt < 0) return false;
        }
        vs = p.Vs; fs = p.Fs; epoch = p.Epoch; label = p.Label;
        return true;
    }

    /// <summary>Bind set 0 for a prepared content caster twin inside the shadow render pass, routing scene/shadow
    /// samplers to type-matched stand-ins so the active depth target is never read while written. False, binding
    /// nothing, when the twin is gone: the caller must not draw it over whatever set is bound.</summary>
    internal static bool VkBindContentCaster(CommandList cl, int feat, int looseAt, int engAt, BufferId viewTbl)
    {
        VkColourState s = _vkc;
        if (!s.Content.TryGetValue(VkContentKey(feat, ContentVariant.CasterLayer), out VkProg? p) || p == null) return false;
        VkBindTally.Count(VkBindBy.Casters);
        VkBindPlan plan = p.Plan ??= VkBindPlan.Build(p.Opaques);
        Span<BufferBinding> ubo = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        int nu = 0, ns = 0, nt = 0, ni = 0;

        VkUboEntry[] ubos = plan.Ubos;
        for (int i = 0; i < ubos.Length; i++)
        {
            ref readonly VkUboEntry e = ref ubos[i];
            ubo[nu++] = e.Kind switch
            {
                VkUboKind.Loose when looseAt >= 0 => new BufferBinding(e.Binding, s.Arena, looseAt, p.Block.Length),
                VkUboKind.Engine when engAt >= 0 => new BufferBinding(e.Binding, s.Arena, engAt, EngineBytes),
                VkUboKind.Impulses when !s.Impulses.IsNull => new BufferBinding(e.Binding, s.Impulses),
                _ => new BufferBinding(e.Binding, s.ZeroUbo),
            };
        }

        VkSsboEntry[] ssbos = plan.Ssbos;
        for (int i = 0; i < ssbos.Length; i++)
        {
            ref readonly VkSsboEntry e = ref ssbos[i];
            if (e.Binding == SsboSlots.ViewTbl) { ssbo[ns++] = new BufferBinding(e.Binding, viewTbl); continue; }
            if (e.Kind == VkSsboKind.Content && !s.ContentRows.IsNull)
            {
                ssbo[ns++] = new BufferBinding(e.Binding, s.ContentRows, 0, s.ContentSentN);
                continue;
            }
            BufferId buf = e.Kind switch
            {
                VkSsboKind.Draw => s.Records,
                VkSsboKind.Bones => VkBones,
                VkSsboKind.TexH => s.TexH,
                VkSsboKind.Plt when !s.Plt.IsNull => s.Plt,
                _ => s.ZeroSsbo,
            };
            ssbo[ns++] = new BufferBinding(e.Binding, buf);
        }

        bool hasStage = p.StageBinds.Length > 0;
        VkStorageImageEntry[] imgs = plan.Images;
        for (int i = 0; i < imgs.Length; i++)
        {
            ref readonly VkStorageImageEntry e = ref imgs[i];
            images[ni++] = hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, true) is { } stImg
                         ? stImg : new ImageBinding(e.Binding, VkDecalImage(e.IsDecalSurf, s), default, 0);
        }

        VkSampledEntry[] samp = plan.Sampled;
        for (int i = 0; i < samp.Length; i++)
        {
            ref readonly VkSampledEntry e = ref samp[i];
            if (hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, false) is { } stImg)
                sampled[nt++] = stImg;
            else if (e.Kind == VkSampledKind.PltPal && !s.Palette.IsNull)
                sampled[nt++] = new ImageBinding(e.Binding, s.Palette);
            else if (e.Kind == VkSampledKind.TexUnitNoise && FrameSnapshot.Noise != 0
                     && !VkTextures.Image(FrameSnapshot.Noise).IsNull)
                sampled[nt++] = new ImageBinding(e.Binding, VkTextures.Image(FrameSnapshot.Noise),
                                                 VkTextures.SamplerId(FrameSnapshot.Noise));
            else
                sampled[nt++] = VkStandInOf(e.StandIn, e.Binding, s);
        }

        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
        return true;
    }

    /// <summary>One program: translated, compiled once to SPIR-V for both its module and its reflection, its loose
    /// block laid out, and its location tables resolved against that layout -- the lit table when
    /// <paramref name="lit"/>.</summary>
    private static VkProg? VkBuild(VkBackend vk, VkProgramText t, string label, bool lit, ExtenderLog log)
    {
        if (t.Error != null) { log.Always($"AlloyRenderer: the Vulkan {label} program did not translate -- {t.Error}"); return null; }
        byte[]? vs = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"vk {label} vs", ShaderStage.Vertex, out string ve);
        byte[]? fs = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"vk {label} fs", ShaderStage.Fragment, out string fe);
        if (vs == null || fs == null) { log.Always($"AlloyRenderer: the Vulkan {label} program did not compile -- {(vs == null ? ve : fe)}"); return null; }
        var p = new VkProg { Lit = lit, Label = label, SrcVs = t.Vs, SrcFs = t.Fs, Opaques = t.Opaques.ToArray(),
                          Refl = t.Fs.Contains("oReflN", StringComparison.Ordinal) && !t.Fs.Contains("#define CX_BLENDED_LIT", StringComparison.Ordinal),
                          React = t.Fs.Contains("fragReact", StringComparison.Ordinal),
                          OitFoliage = t.Fs.Contains("oFolAlbedo", StringComparison.Ordinal) };
        p.ReadsEngine = Array.Exists(p.Opaques, o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Engine);
        p.ReadsPass = Array.Exists(p.Opaques, o => o.Set == 0 && o.Kind == VkBindKind.UniformBlock && o.Binding == UboSlots.Pass);
        p.TexBound = Array.Exists(p.Opaques, o => o.Set == 0 && o.Name == "uTex");
        p.Vs = vk.CreateShader(ShaderStage.Vertex, vs, $"vk {label} vs");
        p.Fs = vk.CreateShader(ShaderStage.Fragment, fs, $"vk {label} fs");
        if (p.Vs.IsNull || p.Fs.IsNull)
        {
            vk.Destroy(p.Vs);
            vk.Destroy(p.Fs);
            return null;
        }
        if (LooseBlock.Layout(t, vs, fs) is { } l) { p.Members = l.Members; p.Block = LooseBlock.Block(l.Bytes); }
        p.Names = LooseBlock.Index(p.Members);
        LooseBlock.Resolve(p.Names, () =>
        {
            if (lit)
            {
                p.L = Programs.LitLocs();
                p.LmMoverOff = LooseBlock.Loc("uLmMoverOff");
            }
            else
            {
                p.Vp = LooseBlock.Loc("uVP"); p.Tex = LooseBlock.Loc("uTex"); p.Viz = LooseBlock.Loc("uViz");
                p.Tint = LooseBlock.Loc("uTint");
                p.SkyFog = LooseBlock.Loc("uSkyFog"); p.Oit = LooseBlock.Loc("uOit"); p.OitDim = LooseBlock.Loc("uOitDim");
                p.DisplayBlend = LooseBlock.Loc("uDisplayBlend");
                p.Capture = LooseBlock.Loc("uCapture");
                p.ViewInv = LooseBlock.Loc("uViewInv"); p.Global = LooseBlock.Loc("globalColor");
                p.SkyTexMask = LooseBlock.Loc("uSkyTexMask"); p.SkyNoiseBound = LooseBlock.Loc("uSkyNoiseBound");
                p.F = Programs.FeatLocs();
            }
        });
        p.Plan = VkBindPlan.Build(p.Opaques);
        return p;
    }

    /// <summary>Resolve a sky program's <c>cxSkyP{lane}</c> / <c>cxSkyOn{lane}</c> loose block locations once.</summary>
    private static void VkAttachSkyParams(VkProg p, ContentStage.Param[] ps)
    {
        p.SkyParams = ps;
        p.SkyParamLocs = ps.Length == 0 ? [] : new (int Val, int On)[ps.Length];
        if (ps.Length == 0) return;
        LooseBlock.Resolve(p.Names, () =>
        {
            for (int k = 0; k < ps.Length; k++)
                p.SkyParamLocs[k] = (LooseBlock.Loc($"cxSkyP{ps[k].Lane}"), LooseBlock.Loc($"cxSkyOn{ps[k].Lane}"));
        });
    }

    /// <summary>One program's bind: its loose block refilled, staged into the frame's arena -- or, byte for byte what
    /// the program's own slice already holds this frame, that slice again -- then the pass block, then the bind set.
    /// False (logged) when the arena is full.</summary>
    private static bool VkBindProgram(CommandList cl, VkProg p, in Matrix4x4 vp, int* viewport, float near, float far,
                                      BufferId slots, int tex)
    {
        if (!VkStageProgram(p, in vp, viewport, near, far, out int loose, out int pass)) return false;
        VkBindSet(cl, p, _vkc, loose, pass, slots, tex, by: VkBindBy.Colour);
        return true;
    }

    /// <summary><see cref="VkBindProgram"/>'s staging: the loose block's offset in the frame's arena and the pass
    /// block's (-1 for a program that takes none). False when the arena had no room for one the program reads.</summary>
    private static bool VkStageProgram(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far, out int loose, out int pass)
    {
        VkColourState s = _vkc;
        int viz = _capturing ? 0 : _lightViz;
        bool lit = p.Lit;
        // the water stage is not the lit table's, but it takes the pass block's sun, ambient and fog as the lit stage does
        bool passed = lit || p.Id is VkPrograms.Id.Water or VkPrograms.Id.WaterFluid;
        long stamp = passed ? _ps.Stamp : 0L;
        var key = new VkLooseKey(vp, viewport[0], viewport[1], viewport[2], viewport[3], near, far,
                                 viz, _capturing, _planar, _mirrorZ, s.LightRec, s.DisplayBlend, s.Oit,
                                 s.GbufWritten, s.MoverDebt, _vkWater.Ready, stamp, FogVolume.Epoch,
                                 p.Variant == ContentVariant.Depth ? _vkHl.TwinColour : default,
                                 _vkLightVol.FrameMap, _vkLightVol.FrameLive);
        bool cacheable = p.Id is not (VkPrograms.Id.Water or VkPrograms.Id.WaterFluid or VkPrograms.Id.FluidObs) && p.StageA < 0 && p.StageB < 0 && (_frameSeq & 63) != 0;
        if (cacheable && p.HasKey && p.LooseAt >= 0 && p.LooseFrame == _frameSeq && p.LooseGen == s.ArenaGen && p.LastKey == key)
        {
            loose = p.LooseAt;
            VkBindTally.CountReused();
        }
        else
        {
            // Every miss refills: the fill runs BindPass/StagePass, and the post-fill PassStamp is recorded into LastKey.
            VkFillLoose(p, in vp, viewport, near, far, viz, lit);
            loose = VkLooseStage(p, s);
            if (loose >= 0) { p.LastKey = passed ? key with { PassStamp = _ps.Stamp } : key; p.HasKey = true; }
            else p.HasKey = false;
        }
        pass = passed ? VkArenaPass() : -1;
        return loose >= 0 && !(passed && pass < 0) && !(p.ReadsEngine && VkEngine() < 0);
    }

    /// <summary>The just-filled block of <paramref name="p"/> in the frame's arena: its own slice again when the fill
    /// landed on the same bytes, else a fresh one. Its offset, or -1 (said by the arena) when the arena is full.</summary>
    private static int VkLooseStage(VkProg p, VkColourState s)
    {
        bool mine = p.LooseAt >= 0 && p.LooseFrame == _frameSeq && p.LooseGen == s.ArenaGen;
        if (mine && p.Block.AsSpan().SequenceEqual(s.ArenaBytes.AsSpan(p.LooseAt, p.Block.Length)))
        {
            VkBindTally.CountReused();
            return p.LooseAt;
        }
        VkBindTally.CountStaged();
        if (mine) VkLooseChanged(p, s);
        int at = VkArena(p.Block);
        p.LooseAt = at;
        p.LooseFrame = _frameSeq;
        p.LooseGen = s.ArenaGen;
        return at;
    }

    /// <summary>Count a block that came out different inside one frame and, for the first few, name the program, the
    /// byte that differed and the member it falls in -- the term that moves within a frame, for the period line.</summary>
    private static void VkLooseChanged(VkProg p, VkColourState s)
    {
        if (s.LooseChanges++ >= VkLooseChangeNames) return;
        ReadOnlySpan<byte> now = p.Block, was = s.ArenaBytes.AsSpan(p.LooseAt, p.Block.Length);
        int at = 0;
        while (at < now.Length && now[at] == was[at]) at++;
        string member = "past its members";
        foreach (LooseBlock.Member m in p.Members)
            if (at >= m.Offset && at < m.Offset + m.Bytes) { member = m.Name; break; }
        s.LooseChangeNote = $"{p.Label} {member} at byte {at}";
    }

    /// <summary>The period line's clause for the blocks that changed inside a frame: how many, and the first named.</summary>
    private static string VkLooseNote()
        => _vkc.LooseChanges == 0 ? "no loose block changed inside a frame"
           : $"{_vkc.LooseChanges} loose blocks changed inside a frame (first: {_vkc.LooseChangeNote})";

    /// <summary>Program <paramref name="p"/>'s loose block refilled from this bind's state -- its terms in the order
    /// the issue loop writes them. Hot: one clear, one capture bracket and the program's own setters.</summary>
    private static void VkFillLoose(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far, int viz, bool lit)
    {
        VkColourState s = _vkc;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            if (p.Id == VkPrograms.Id.Water) VkWaterTerms(p, in vp, viewport, near, far);
            else if (p.Id == VkPrograms.Id.WaterFluid) VkFluidWaterTerms(p, in vp, viewport, near, far);
            else if (lit)
            {
                ref LitLoc L = ref p.L;
                LooseBlock.Set(L.Vp, vp);
                LooseBlock.Set(L.Viz, viz);
                LooseBlock.Set(L.AoCutout, Ao.Cutout.V);
                LooseBlock.Set(L.AoMapOff, Ao.Map.V ? 0f : 1f);
                LooseBlock.Set(L.SsaoHalf, SsaoPassVk.Half ? 1 : 0);
                LooseBlock.Set(L.MirrorZ, _mirrorZ);
                LooseBlock.Set(L.LightRecOn, s.LightRec ? 1 : 0);
                LooseBlock.Set(L.LightVolMap, in _vkLightVol.FrameMap);
                LooseBlock.Set(L.LightVolLive, _vkLightVol.FrameLive);
                LooseBlock.Set(L.DisplayBlend, s.DisplayBlend ? 1 : 0);
                LooseBlock.Set(L.FbBound, _vkWater.Ready ? 1 : 0);
                LooseBlock.Set(L.Oit, s.Oit ? 1 : 0);
                LooseBlock.Set(L.Capture, _capturing ? _planar ? 2 : 1 : 0);
                UploadFeatureTerms(L.Feat, viewport);
                LooseBlock.Set(L.Feat.Now, VkFrameNow);
                BindPass(L.CubeCount, viewport, near, far);
                LooseBlock.Set(L.DecalZ, [DecalLayer.Z0, DecalLayer.Z1]);
                LooseBlock.Set(L.LightOcc, [Lighting.HiddenLights.V ? 1f : 0f, GlossyRough]);
                UploadMaterialModel(L.Material);
                bool wxOff = _capturing;
                Weather.UploadLit(L.Weather, L.WeatherLook, L.CoverVp, L.CoverLayer, L.SnowLook, L.SnowLight, L.SnowPom, L.WxEdge, L.WxRun, L.WxCache, L.WxTrackBounds, wxOff);
                Weather.BindEsm(L.CoverEsm, s.Oit);
                Weather.UploadMap(L.WxMapXf, L.WxMapP, wxOff);
                SkyView.UploadLitVk(L.SkyVp, L.SkyTerm, VkSkyMap, _capturing && !_planar);
                LooseBlock.Set(L.LmPages, LightmapBake.VkLivePages);
                LooseBlock.Set(L.LmMovers, LightmapBake.MoverMode);
                LooseBlock.Set(p.LmMoverOff, s.GbufWritten && !s.MoverDebt ? 1 : 0);
                if (p.Variant == ContentVariant.Depth && p.Names.TryGetValue("uHlColor", out int hl)) LooseBlock.Set(hl, _vkHl.TwinColour);
            }
            else
            {
                LooseBlock.Set(p.Vp, vp);
                LooseBlock.Set(p.Viz, viz);
                LooseBlock.Set(p.Tint, [1f, 1f, 1f]);
                LooseBlock.Set(p.Oit, s.Oit ? 1 : 0);
                LooseBlock.Set(p.DisplayBlend, s.DisplayBlend ? 1 : 0);
                UploadFeatureTerms(p.F, viewport);
                LooseBlock.Set(p.F.Now, VkFrameNow);
            }
            VkStageFrame(p);
        }
        finally { LooseBlock.EndCapture(); }
        // the terms whose resources are not on Vulkan yet read as absent: no cube, no lightmap, no sky map, no weather,
        // no fog volume -- every one gates on the value it is zeroed to
        VkShadowSay(p);
    }

    /// <summary>This frame's <c>CxEngine</c> block in the arena, staged at the first program that reads it, its noise
    /// handle as a bindless index; negative (logged once) when the arena is full.</summary>
    private static int VkEngine()
    {
        VkColourState s = _vkc;
        if (s.EngineAt != -1) return s.EngineAt;
        EngineBlockPacked b = EngineBlockStaged();
        ulong h = (ulong)b.Tail.Noise.Y << 32 | b.Tail.Noise.X;
        b.Tail.Noise = new UInt2(h != 0 ? VkTextures.IndexOfHandle(h) : 0u, 0u);
        if (b.Tail.Noise.X == 0) b.Tail.Noise.X = s.NullIndex;
        int at = VkArena(EngineBlockBytes(in b));
        // a full arena is remembered for the frame (-2), so no later batch stages the block again
        s.EngineAt = at >= 0 ? at : -2;
        return at;
    }

    /// <summary>The content table into its Vulkan copy, its palette handles as bindless indices (an empty slot the
    /// opaque-black <c>(0, 0, 0, 1)</c> stand-in matching OpenGL's unbound <c>GL_TEXTURE_2D</c>), sent when the bytes
    /// moved. False when refused.</summary>
    private static bool VkContentRows(VkBackend vk, CommandList cl)
    {
        VkColourState s = _vkc;
        long version = Db.ContentTable.Version, gen = VkTextures.Generation;
        if (!s.ContentRows.IsNull && version == s.ContentVersion && (gen == s.ContentTexGen || Db.ContentTable.Used == 0))
        {
            s.ContentTexGen = gen;
            return true;
        }
        int n = Db.ContentTable.Snapshot(ref s.ContentStage, out int rowCount);
        Span<byte> rows = s.ContentStage.AsSpan(0, n);
        int rb = Db.ContentTable.RowBytes;
        for (int at = Db.ContentTable.BlockHeaderBytes, end = at + rowCount * rb; at < end; at += rb)
            for (int k = 0; k < Db.ContentTable.PalSlots; k++)
            {
                Span<byte> slot = rows.Slice(at + k * sizeof(ulong), sizeof(ulong));
                ulong h = MemoryMarshal.Read<ulong>(slot);
                uint i = h != 0 ? VkTextures.IndexOfHandle(h) : 0;
                MemoryMarshal.Write(slot, (ulong)(i != 0 ? i : s.NullIndex));
            }
        if (!s.ContentRows.IsNull && rows.SequenceEqual(s.ContentSent.AsSpan(0, s.ContentSentN)))
        {
            s.ContentVersion = version; s.ContentTexGen = gen;
            return true;
        }
        if (s.ContentRows.IsNull || n > s.ContentSent.Length)
        {
            s.ContentSent = new byte[s.ContentStage.Length];
            vk.Destroy(s.ContentRows);
            s.ContentRows = vk.CreateBuffer(new BufferDesc(s.ContentStage.Length, BufferUse.Storage, MemoryKind.Device, "vk content table"));
            if (s.ContentRows.IsNull) return false;
        }
        cl.UpdateBuffer(s.ContentRows, 0, rows);
        rows.CopyTo(s.ContentSent);
        s.ContentSentN = n;
        s.ContentVersion = version; s.ContentTexGen = gen;
        return true;
    }

    /// <summary>Once per session, from the first lit bind that stages a cube count: what the shadow receiver was
    /// handed -- the count it will loop over and whether each map behind it is the bake's or a stand-in. A shadow
    /// that never appears is one of these three reading as nothing.</summary>
    private static void VkShadowSay(VkProg p)
    {
        // not before the bake has made a cube array: the first lit bind of a session runs ahead of it, and the
        // line is about the steady state, not about the frame the world was still loading in
        if (_vkc.ShadowSaid || !p.Lit || _log == null || CasterPass.VkCubeMap.IsNull
            || !p.Names.TryGetValue("uLocalCubes", out int i)) return;
        _vkc.ShadowSaid = true;
        int cubes = MemoryMarshal.Read<int>(p.Block.AsSpan(p.Members[i].Offset));
        _log.Always($"AlloyRenderer: the Vulkan lit stage's shadow terms -- uLocalCubes {cubes} "
                  + $"(CubesFresh {CasterPass.CubesFresh}, CubeCount {CasterPass.CubeCount}), cube map "
                  + $"{(CasterPass.VkCubeMap.IsNull ? "STAND-IN" : "the bake's")}, mover cubes "
                  + $"{(CasterPass.VkCubeDynMap.IsNull ? "STAND-IN" : "the bake's")}, sun cascades "
                  + $"{(CasterPass.VkCascadeMap.IsNull ? "STAND-IN" : "the bake's")}");
    }

    /// <summary>Zero loose member <paramref name="name"/>, when the program declares it.</summary>
    private static void VkZero(VkProg p, string name)
    {
        if (p.Names.TryGetValue(name, out int i))
            p.Block.AsSpan(p.Members[i].Offset, Math.Min(p.Members[i].Bytes, p.Block.Length - p.Members[i].Offset)).Clear();
    }

    /// <summary>Rewind the frame's uniform arena, and with it every memo of an offset in it: the pass block, the
    /// engine block and each program's loose block, which the generation on <see cref="VkProg.LooseGen"/> retires.</summary>
    private static void VkArenaRewind()
    {
        VkColourState s = _vkc;
        s.ArenaUsed = 0;
        s.PassAt = -1;
        s.EngineAt = -1;
        s.ArenaGen++;
    }

    /// <summary>Append <paramref name="bytes"/> to the frame's arena at the device's alignment; its offset, or -1 (logged) when full.</summary>
    private static int VkArena(ReadOnlySpan<byte> bytes)
    {
        VkColourState s = _vkc;
        int align = s.Align;
        int at = (s.ArenaUsed + align - 1) & ~(align - 1);
        if (at + bytes.Length > ArenaCap)
        {
            _log?.Always($"AlloyRenderer: the Vulkan uniform arena is full at {ArenaCap} bytes -- the frame refuses");
            return -1;
        }
        bytes.CopyTo(s.ArenaBytes.AsSpan(at));
        s.ArenaUsed = at + bytes.Length;
        return at;
    }

    /// <summary>The pass block <see cref="BindPass"/> staged, in the arena with the probe as Vulkan has it: copied the
    /// first time a block is asked for, and the same offset for every bind that reuses it. A list on another queue passes
    /// the first offset its own upload covers: a copy below it rides a list that may still be running.</summary>
    private static int VkArenaPass(int since = 0)
    {
        if (PassStaged.IsEmpty) return -1;
        VkColourState s = _vkc;
        float mips = VkProbeMips;
        if (s.PassAt >= since && s.PassStamp == _ps.Stamp && s.PassMips == mips) return s.PassAt;
        int at = VkArena(PassStaged);
        // the probe as Vulkan holds it, 0 mips for none, in place of GL's cube
        if (at >= 0) MemoryMarshal.Write(s.ArenaBytes.AsSpan(at + PbProbeMips, sizeof(float)), mips);
        s.PassAt = at; s.PassStamp = _ps.Stamp; s.PassMips = mips;
        return at;
    }

    /// <summary>A snap frame's Vulkan half, after the frame's submit: the finished scene colour beside the set.</summary>
    internal static void VkFrameTap(VkBackend vk)
    {
        VkColourState s = _vkc;
        FrameTap.TakeVk(vk, s.Hdr, s.W, s.H);
    }

    private enum VkUboKind : byte { Zero, Loose, Pass, Engine, ProbeSh, Impulses, Fluid }
    private enum VkSsboKind : byte { Zero, Lights, ClusterCount, ClusterIdx, Movers, Content, Draw, DrawIdx, Bones, TexH, Plt, Chart }
    private enum VkStandInKind : byte { Tex2D, TexU2D, Tex2DArray, Depth2DArrayShadow, TexCube, DepthCubeArray, DepthCubeArrayShadow, Tex3D }
    private enum VkSampledKind : byte
    {
        StandIn, TexUnit, TexUnitNoise, Diffuse, PltPal, Probe,
        SunShadow, SunDynShadow, LocalShadow, LocalDynShadow,
        LightRec, LightVol, Ssao, SceneDepth, VFogVol, SkyMap, OitDepthOrCoverEsm,
        WaterFbColor, WaterFbDepth, WaterNoise, WaterEnvMap, FluidSim, FluidOceanC0, FluidOceanC0N, FluidOceanC1, FluidEnv, FluidObstacle, FluidFlowMap, FluidFlowField, FluidVel, FluidGroundWet, FluidWaterDep, WxStand, CustomName,
    }

    private readonly record struct VkUboEntry(uint Binding, VkUboKind Kind);
    private readonly record struct VkSsboEntry(uint Binding, VkSsboKind Kind);
    private readonly record struct VkStorageImageEntry(uint Binding, bool IsDecalSurf);
    private readonly record struct VkSampledEntry(uint Binding, VkSampledKind Kind, VkStandInKind StandIn, int Unit, bool ShadowSampler, string Name);

    /// <summary>Pre-resolved set-0 descriptor slots for a <see cref="VkProg"/>, replacing per-draw string matching,
    /// <c>texUnitN</c> integer parsing, and <c>O(n^2)</c> duplicate-slot checks with compact enum switches.</summary>
    private sealed class VkBindPlan
    {
        public readonly VkUboEntry[] Ubos;
        public readonly VkSsboEntry[] Ssbos;
        public readonly VkStorageImageEntry[] Images;
        public readonly VkSampledEntry[] Sampled;

        private VkBindPlan(VkUboEntry[] ubos, VkSsboEntry[] ssbos, VkStorageImageEntry[] images, VkSampledEntry[] sampled)
        {
            Ubos = ubos; Ssbos = ssbos; Images = images; Sampled = sampled;
        }

        public static VkBindPlan Build(VkOpaque[] opaques)
        {
            var ubos = new List<VkUboEntry>(4);
            var ssbos = new List<VkSsboEntry>(8);
            var images = new List<VkStorageImageEntry>(2);
            var sampled = new List<VkSampledEntry>(opaques.Length);
            ulong seenMask = 0;
            foreach (VkOpaque o in opaques)
            {
                if (o.Set != 0) continue;
                switch (o.Kind)
                {
                    case VkBindKind.UniformBlock when ubos.Count < UboSlots.Budget:
                        ubos.Add(new VkUboEntry(o.Binding, ResolveUbo(o.Binding)));
                        break;
                    case VkBindKind.StorageBlock when ssbos.Count < SsboSlots.Budget:
                        ssbos.Add(new VkSsboEntry(o.Binding, ResolveSsbo(o.Binding)));
                        break;
                    case VkBindKind.StorageImage when images.Count < VkBackend.ImageSlots:
                        images.Add(new VkStorageImageEntry(o.Binding, o.Name == "uDecalSurf"));
                        break;
                    case VkBindKind.Sampled when sampled.Count < VkBackend.SampledSlots:
                        if (!MarkSeen(ref seenMask, sampled, o.Binding)) continue;
                        sampled.Add(VkResolveSampled(in o));
                        break;
                }
            }
            return new VkBindPlan(ubos.ToArray(), ssbos.ToArray(), images.ToArray(), sampled.ToArray());
        }

        private static bool MarkSeen(ref ulong seenMask, List<VkSampledEntry> sampled, uint binding)
        {
            if (binding < 64)
            {
                ulong bit = 1ul << (int)binding;
                if ((seenMask & bit) != 0) return false;
                seenMask |= bit;
                return true;
            }
            for (int k = 0; k < sampled.Count; k++)
                if (sampled[k].Binding == binding) return false;
            return true;
        }

        private static VkUboKind ResolveUbo(uint b)
            => b == UboSlots.ProbeSh ? VkUboKind.ProbeSh
             : b == UboSlots.Loose ? VkUboKind.Loose
             : b == UboSlots.Pass ? VkUboKind.Pass
             : b == UboSlots.Engine ? VkUboKind.Engine
             : b == UboSlots.Impulses ? VkUboKind.Impulses
             : b == UboSlots.Fluid ? VkUboKind.Fluid
             : VkUboKind.Zero;

        private static VkSsboKind ResolveSsbo(uint b) => b switch
        {
            SsboSlots.Lights => VkSsboKind.Lights,
            SsboSlots.ClusterCount => VkSsboKind.ClusterCount,
            SsboSlots.ClusterIdx => VkSsboKind.ClusterIdx,
            SsboSlots.Movers => VkSsboKind.Movers,
            Db.ContentTable.Binding => VkSsboKind.Content,
            SsboSlots.Draw => VkSsboKind.Draw,
            SsboSlots.DrawIdx => VkSsboKind.DrawIdx,
            SsboSlots.Bones => VkSsboKind.Bones,
            SsboSlots.TexH => VkSsboKind.TexH,
            SsboSlots.Plt => VkSsboKind.Plt,
            SsboSlots.Chart => VkSsboKind.Chart,
            _ => VkSsboKind.Zero,
        };
    }

    private static VkStandInKind VkResolveStandIn(string type) => type switch
    {
        "usampler2D" => VkStandInKind.TexU2D,
        "sampler2DArray" => VkStandInKind.Tex2DArray,
        "sampler2DArrayShadow" => VkStandInKind.Depth2DArrayShadow,
        "samplerCube" => VkStandInKind.TexCube,
        "samplerCubeArray" => VkStandInKind.DepthCubeArray,
        "samplerCubeArrayShadow" => VkStandInKind.DepthCubeArrayShadow,
        "sampler3D" => VkStandInKind.Tex3D,
        _ => VkStandInKind.Tex2D,
    };

    private static VkSampledEntry VkResolveSampled(in VkOpaque o)
    {
        VkStandInKind standIn = VkResolveStandIn(o.Type);
        bool shadowSampler = o.Type.EndsWith("Shadow", StringComparison.Ordinal);
        string name = o.Name;
        VkSampledKind kind;
        int unit = 0;
        if (name.StartsWith("texUnit", StringComparison.Ordinal) && int.TryParse(name.AsSpan(7), out int parsedUnit))
        {
            if (parsedUnit >= 1) { kind = VkSampledKind.TexUnit; unit = parsedUnit; }
            else kind = VkSampledKind.StandIn;
        }
        else kind = name switch
        {
            "texUnitNoise" => VkSampledKind.TexUnitNoise,
            "uTex" => VkSampledKind.Diffuse,
            "uPltPal" => VkSampledKind.PltPal,
            "uProbe" => VkSampledKind.Probe,
            "uSunShadow" or "uSunShadowRaw" or "uCover" => VkSampledKind.SunShadow,
            "uSunDynShadow" or "uSunDynShadowRaw" => VkSampledKind.SunDynShadow,
            "uLocalShadow" or "uLocalShadowRaw" => VkSampledKind.LocalShadow,
            "uLocalDynShadow" or "uLocalDynShadowRaw" => VkSampledKind.LocalDynShadow,
            "uLightRec" => VkSampledKind.LightRec,
            "uLightVol" => VkSampledKind.LightVol,
            "uSsao" => VkSampledKind.Ssao,
            "uSceneDepth" => VkSampledKind.SceneDepth,
            "uVFogVol" => VkSampledKind.VFogVol,
            "uSkyMap" => VkSampledKind.SkyMap,
            "uOitDepth" or "uCoverEsm" => VkSampledKind.OitDepthOrCoverEsm,
            "uFbColor" => VkSampledKind.WaterFbColor,
            "uFbDepth" => VkSampledKind.WaterFbDepth,
            "uNoise" => VkSampledKind.WaterNoise,
            "uEnvMap" => VkSampledKind.WaterEnvMap,
            "uFlSim" => VkSampledKind.FluidSim,
            "uFlOceanC0" => VkSampledKind.FluidOceanC0,
            "uFlOceanC0N" => VkSampledKind.FluidOceanC0N,
            "uFlOceanC1" => VkSampledKind.FluidOceanC1,
            "uFlEnvMap" => VkSampledKind.FluidEnv,
            "uFlObstacle" => VkSampledKind.FluidObstacle,
            "uFlFlowMap" => VkSampledKind.FluidFlowMap,
            "uFlFlowField" => VkSampledKind.FluidFlowField,
            "uFlVel" => VkSampledKind.FluidVel,
            "uFlGroundWet" => VkSampledKind.FluidGroundWet,
            "uFlWaterDep" => VkSampledKind.FluidWaterDep,
            "uWxStand" => VkSampledKind.WxStand,
            _ => VkSampledKind.CustomName,
        };
        return new VkSampledEntry(o.Binding, kind, standIn, unit, shadowSampler, kind == VkSampledKind.CustomName ? name : "");
    }

    /// <summary>The program's set 0: each declaration it makes, bound to its real resource where that is on Vulkan and to
    /// the stand-in of its kind otherwise. <paramref name="tex"/> is the batch's bound diffuse (GL name), 0 for none;
    /// <paramref name="storage"/> and <paramref name="sampledOwn"/> are the caller's buffers and images by binding.</summary>
    private static void VkBindSet(CommandList cl, VkProg p, VkColourState s, int loose, int pass, BufferId slots, int tex,
                                  ReadOnlySpan<int> extra = default, ReadOnlySpan<BufferBinding> storage = default,
                                  ReadOnlySpan<ImageBinding> sampledOwn = default, VkBindBy by = VkBindBy.Effects)
    {
        VkBindTally.Count(by);
        VkBindPlan plan = p.Plan ??= VkBindPlan.Build(p.Opaques);
        Span<BufferBinding> ubo = stackalloc BufferBinding[(int)UboSlots.Budget];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[(int)SsboSlots.Budget];
        Span<ImageBinding> sampled = stackalloc ImageBinding[(int)VkBackend.SampledSlots];
        Span<ImageBinding> images = stackalloc ImageBinding[(int)VkBackend.ImageSlots];
        int nu = 0, ns = 0, nt = 0, ni = 0;

        VkUboEntry[] ubos = plan.Ubos;
        for (int i = 0; i < ubos.Length; i++)
        {
            ref readonly VkUboEntry e = ref ubos[i];
            switch (e.Kind)
            {
                case VkUboKind.ProbeSh:
                    ubo[nu++] = VkProbeSh(e.Binding) ?? new BufferBinding(e.Binding, s.ZeroUbo);
                    break;
                case VkUboKind.Loose when loose >= 0:
                    ubo[nu++] = new BufferBinding(e.Binding, s.Arena, loose, p.Block.Length);
                    break;
                case VkUboKind.Pass when pass >= 0:
                    ubo[nu++] = new BufferBinding(e.Binding, s.Arena, pass, PassBytes);
                    break;
                case VkUboKind.Engine:
                    int eng = VkEngine();
                    ubo[nu++] = eng >= 0 ? new BufferBinding(e.Binding, s.Arena, eng, EngineBytes)
                                         : new BufferBinding(e.Binding, s.ZeroUbo);
                    break;
                case VkUboKind.Impulses:
                    ubo[nu++] = new BufferBinding(e.Binding, !s.Impulses.IsNull ? s.Impulses : s.ZeroUbo);
                    break;
                case VkUboKind.Fluid:
                    ref VkFluidArea flArea = ref _vkFluid.Area.Current;
                    ubo[nu++] = !_vkFluid.Ubo.IsNull && flArea.UboBlockBytes > 0
                        ? new BufferBinding(e.Binding, _vkFluid.Ubo, flArea.CurrentUboOffset, flArea.UboBlockBytes)
                        : new BufferBinding(e.Binding, s.ZeroUbo);
                    break;
                default:
                    ubo[nu++] = new BufferBinding(e.Binding, s.ZeroUbo);
                    break;
            }
        }

        VkSsboEntry[] ssbos = plan.Ssbos;
        if (ssbos.Length > 0)
        {
            BufferId lights = VkDeferredLights(), counts = VkClusterCounts, idx = VkClusterIdx, movers = VkMovers;
            bool litTables = !_capturing && !counts.IsNull;
            bool hasOwnStorage = !storage.IsEmpty;
            for (int i = 0; i < ssbos.Length; i++)
            {
                ref readonly VkSsboEntry e = ref ssbos[i];
                if (hasOwnStorage && Bound(storage, e.Binding) is { } own) { ssbo[ns++] = own; continue; }
                if (e.Kind == VkSsboKind.Content && !s.ContentRows.IsNull)
                {
                    ssbo[ns++] = new BufferBinding(e.Binding, s.ContentRows, 0, s.ContentSentN);
                    continue;
                }
                BufferId buf = e.Kind switch
                {
                    VkSsboKind.Lights when litTables && !lights.IsNull => lights,
                    VkSsboKind.ClusterCount when litTables => counts,
                    VkSsboKind.ClusterIdx when litTables && !idx.IsNull => idx,
                    VkSsboKind.Movers when litTables && !movers.IsNull => movers,
                    VkSsboKind.Draw => s.Records,
                    VkSsboKind.DrawIdx => slots,
                    VkSsboKind.Bones => VkBones,
                    VkSsboKind.TexH => s.TexH,
                    VkSsboKind.Plt when !s.Plt.IsNull => s.Plt,
                    VkSsboKind.Chart when !LightmapBake.VkChart.IsNull => LightmapBake.VkChart,
                    _ => s.ZeroSsbo,
                };
                ssbo[ns++] = new BufferBinding(e.Binding, buf);
            }
        }

        bool hasStage = p.StageBinds.Length > 0;
        VkStorageImageEntry[] imgs = plan.Images;
        for (int i = 0; i < imgs.Length; i++)
        {
            ref readonly VkStorageImageEntry e = ref imgs[i];
            if (hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, true) is { } stImg)
                images[ni++] = stImg;
            else
                images[ni++] = new ImageBinding(e.Binding, VkDecalImage(e.IsDecalSurf, s), default, 0);
        }

        bool hasOwnImg = !sampledOwn.IsEmpty;
        VkSampledEntry[] samp = plan.Sampled;
        for (int i = 0; i < samp.Length; i++)
        {
            ref readonly VkSampledEntry e = ref samp[i];
            if (hasOwnImg && Own(sampledOwn, e.Binding) is { } ownImg) sampled[nt++] = ownImg;
            else if (hasStage && StageResources.VkImageFor(p.StageBinds, e.Binding, false) is { } stImg) sampled[nt++] = stImg;
            else sampled[nt++] = VkSampled(in e, s, tex, extra);
        }

        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }

    /// <summary>The caller's own image for sampled binding <paramref name="slot"/>, or null.</summary>
    private static ImageBinding? Own(ReadOnlySpan<ImageBinding> own, uint slot)
    {
        foreach (ImageBinding b in own) if (b.Slot == slot) return b;
        return null;
    }

    /// <summary>The caller's own buffer for storage binding <paramref name="slot"/>, or null.</summary>
    private static BufferBinding? Bound(ReadOnlySpan<BufferBinding> storage, uint slot)
    {
        foreach (BufferBinding b in storage) if (b.Slot == slot) return b;
        return null;
    }

    /// <summary>A sampler declaration's binding: the batch's diffuse for a bound <c>uTex</c>, an engine unit out of
    /// <paramref name="extra"/> (unit 1 first) for a <c>texUnit</c><i>n</i> a hosted stage declares,
    /// <see cref="FrameSnapshot.Noise"/> for <c>texUnitNoise</c>, else the stand-in of its type.</summary>
    private static ImageBinding VkSampled(in VkOpaque o, VkColourState s, int tex, ReadOnlySpan<int> extra = default)
    {
        VkSampledEntry entry = VkResolveSampled(in o);
        return VkSampled(in entry, s, tex, extra);
    }

    /// <summary>Pre-resolved fast path for <see cref="VkSampled(in VkOpaque, VkColourState, int, ReadOnlySpan{int})"/>.</summary>
    private static ImageBinding VkSampled(in VkSampledEntry e, VkColourState s, int tex, ReadOnlySpan<int> extra = default)
        => VkSampledLive(in e, s, tex, extra, out ImageBinding b) ? b : VkStandInOf(e.StandIn, e.Binding, s);

    /// <summary>What <see cref="VkSampled(in VkSampledEntry, VkColourState, int, ReadOnlySpan{int})"/> binds when the
    /// declaration's resource is live, without the stand-in: false (and <paramref name="b"/> default) when it is not.
    /// Rust's bind (<c>cx_alloy::colour::plan</c>) takes the stand-in itself.</summary>
    private static bool VkSampledLive(in VkSampledEntry e, VkColourState s, int tex, ReadOnlySpan<int> extra, out ImageBinding b)
    {
        switch (e.Kind)
        {
            case VkSampledKind.TexUnit:
                if ((uint)(e.Unit - 1) < (uint)extra.Length && extra[e.Unit - 1] != 0 && !VkTextures.Image(extra[e.Unit - 1]).IsNull)
                    return VkHit(out b, new ImageBinding(e.Binding, VkTextures.Image(extra[e.Unit - 1]), VkTextures.SamplerId(extra[e.Unit - 1])));
                if (OwnedTextures.NullName is > 0 and int nullTid && VkTextures.Image(nullTid) is { IsNull: false } nullImg)
                    return VkHit(out b, new ImageBinding(e.Binding, nullImg, VkTextures.SamplerId(nullTid)));
                break;
            case VkSampledKind.TexUnitNoise:
                int noise = FrameSnapshot.Noise;
                if (noise != 0) return VkHit(out b, new ImageBinding(e.Binding, VkTextures.Image(noise), VkTextures.SamplerId(noise)));
                break;
            case VkSampledKind.Diffuse:
                if (tex != 0 && !VkTextures.Image(tex).IsNull)
                    return VkHit(out b, new ImageBinding(e.Binding, VkTextures.Image(tex), VkTextures.SamplerId(tex)));
                break;
            case VkSampledKind.PltPal:
                if (!s.Palette.IsNull) return VkHit(out b, new ImageBinding(e.Binding, s.Palette));
                break;
            case VkSampledKind.Probe:
                if (VkProbeLive) return VkHit(out b, new ImageBinding(e.Binding, _vkProbe.Tex, _vkProbe.Trilinear));
                break;
            case VkSampledKind.SunShadow:
                if (CasterPass.VkCascadeMap is { IsNull: false } sun)
                    return VkHit(out b, new ImageBinding(e.Binding, sun, e.ShadowSampler ? s.Shadow : s.Raw));
                break;
            case VkSampledKind.SunDynShadow:
                if (CasterPass.VkSunDynMap is { IsNull: false } sunDyn)
                    return VkHit(out b, new ImageBinding(e.Binding, sunDyn, e.ShadowSampler ? s.Shadow : s.Raw));
                break;
            case VkSampledKind.LocalShadow:
                if (CasterPass.VkCubeMap is { IsNull: false } cube)
                    return VkHit(out b, new ImageBinding(e.Binding, cube, e.ShadowSampler ? s.Shadow : s.Raw));
                break;
            case VkSampledKind.LocalDynShadow:
                if (CasterPass.VkCubeDynMap is { IsNull: false } cubeDyn)
                    return VkHit(out b, new ImageBinding(e.Binding, cubeDyn, e.ShadowSampler ? s.Shadow : s.Raw));
                break;
            case VkSampledKind.LightRec:
                if (s.LightRec) return VkHit(out b, new ImageBinding(e.Binding, _vkdef.LightRec));
                break;
            case VkSampledKind.LightVol:
                if (_vkLightVol.FrameMap.W > 0f && !_vkLightVol.Image.IsNull) return VkHit(out b, new ImageBinding(e.Binding, _vkLightVol.Image, s.Linear));
                break;
            case VkSampledKind.Ssao:
                if (SsaoPassVk.Live) return VkHit(out b, new ImageBinding(e.Binding, SsaoPassVk.Visibility));
                break;
            case VkSampledKind.SceneDepth:
                if (!VkDecalDepth.IsNull) return VkHit(out b, new ImageBinding(e.Binding, VkDecalDepth));
                if (s.Snapshot.Filled) return VkHit(out b, new ImageBinding(e.Binding, s.DepthRead));
                break;
            case VkSampledKind.VFogVol:
                if (!VkFogVolume.IsNull) return VkHit(out b, new ImageBinding(e.Binding, VkFogVolume, s.Linear));
                break;
            case VkSampledKind.SkyMap:
                if (!VkSkyMap.IsNull) return VkHit(out b, new ImageBinding(e.Binding, VkSkyMap, s.Linear));
                break;
            case VkSampledKind.OitDepthOrCoverEsm:
                if (s.Oit && !_vkOit.FrontDepth.IsNull) return VkHit(out b, new ImageBinding(e.Binding, _vkOit.FrontDepth, s.Raw));
                if (VkWxSampled("uCoverEsm", out ImageId esm, out SamplerId esms)) return VkHit(out b, new ImageBinding(e.Binding, esm, esms));
                break;
            case VkSampledKind.WaterFbColor:
                if (_vkWater.Ready && !_vkWater.Col.IsNull) return VkHit(out b, new ImageBinding(e.Binding, _vkWater.Col, _vkWater.Snap));
                break;
            case VkSampledKind.WaterFbDepth:
                // Vulkan 1.3 does not guarantee VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT on D32F, and
                // linear filtering of non-linear depth smears silhouette edges in GetDepth/GetNormalVector.
                if (_vkWater.Ready && !_vkWater.Dep.IsNull) return VkHit(out b, new ImageBinding(e.Binding, _vkWater.Dep, s.Raw));
                if (!VkDecalDepth.IsNull) return VkHit(out b, new ImageBinding(e.Binding, VkDecalDepth, s.Raw));
                if (!_capturing && s.Snapshot.Filled) return VkHit(out b, new ImageBinding(e.Binding, s.DepthRead, s.Raw));
                break;
            case VkSampledKind.WaterNoise:
                if (_vkWater.Ready && VkTextures.Image(FrameSnapshot.Noise) is { IsNull: false } wn)
                    return VkHit(out b, new ImageBinding(e.Binding, wn, _vkWater.Noise));
                break;
            case VkSampledKind.WaterEnvMap:
                if (_vkWater.Ready && _vkWater.EnvLive && VkTextures.Image(AlloyEnvMap.Tid()) is { IsNull: false } we)
                    return VkHit(out b, new ImageBinding(e.Binding, we, _vkWater.Snap));
                break;
            case VkSampledKind.FluidSim:
                if (VkFluidSampleSim() is { IsNull: false } flSim)
                    return VkHit(out b, new ImageBinding(e.Binding, flSim, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidOceanC0:
                if (VkFluidSampleOceanC0() is { IsNull: false } flC0)
                    return VkHit(out b, new ImageBinding(e.Binding, flC0, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidOceanC0N:
                if (VkFluidSampleOceanC0N() is { IsNull: false } flC0N)
                    return VkHit(out b, new ImageBinding(e.Binding, flC0N, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidOceanC1:
                if (VkFluidSampleOceanC1() is { IsNull: false } flC1)
                    return VkHit(out b, new ImageBinding(e.Binding, flC1, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidEnv:
                if (FluidWater.Active && VkWaterTex("uEnvMap") is { IsNull: false } fle)
                    return VkHit(out b, new ImageBinding(e.Binding, fle, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidObstacle:
                if (VkFluidSampleObstacle() is { IsNull: false } flObs)
                    return VkHit(out b, new ImageBinding(e.Binding, flObs, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidFlowField:
                if (VkFluidSampleFlowField() is { IsNull: false } flField)
                    return VkHit(out b, new ImageBinding(e.Binding, flField, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidVel:
                if (VkFluidSampleVel() is { IsNull: false } flVel)
                    return VkHit(out b, new ImageBinding(e.Binding, flVel, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidGroundWet:
                if (VkFluidSampleGroundWet() is { IsNull: false } flGwet)
                    return VkHit(out b, new ImageBinding(e.Binding, flGwet, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidWaterDep:
                if (FluidWater.Active && !_vkFluid.WaterDep.IsNull)
                    return VkHit(out b, new ImageBinding(e.Binding, _vkFluid.WaterDep, s.Raw));
                break;
            case VkSampledKind.WxStand:
                if (!s.G3.IsNull && s.G3Written) return VkHit(out b, new ImageBinding(e.Binding, s.G3, s.Raw));
                break;
            case VkSampledKind.CustomName:
                if (LightmapBake.VkPage(e.Name, out SamplerId lms) is { IsNull: false } lm)
                    return VkHit(out b, new ImageBinding(e.Binding, lm, lms));
                if (VkWxSampled(e.Name, out ImageId wx, out SamplerId wxs))
                    return VkHit(out b, new ImageBinding(e.Binding, wx, wxs));
                break;
        }
        b = default;
        return false;
    }

    private static bool VkHit(out ImageBinding b, ImageBinding v)
    {
        b = v;
        return true;
    }

    /// <summary>The stand-in of a sampler declaration's type, which reads as zero.</summary>
    private static ImageBinding VkStandInOf(in VkOpaque o, VkColourState s)
        => VkStandInOf(VkResolveStandIn(o.Type), o.Binding, s);

    private static ImageBinding VkStandInOf(VkStandInKind standIn, uint binding, VkColourState s) => standIn switch
    {
        VkStandInKind.TexU2D => new ImageBinding(binding, s.TexU2D),
        VkStandInKind.Tex2DArray => new ImageBinding(binding, s.Tex2DArray, s.Linear),
        VkStandInKind.Depth2DArrayShadow => new ImageBinding(binding, s.Depth2DArray, s.Shadow),
        VkStandInKind.TexCube => new ImageBinding(binding, s.TexCube, s.Linear),
        VkStandInKind.DepthCubeArray => new ImageBinding(binding, s.DepthCubeArray, s.Linear),
        VkStandInKind.DepthCubeArrayShadow => new ImageBinding(binding, s.DepthCubeArray, s.Shadow),
        VkStandInKind.Tex3D => new ImageBinding(binding, s.Tex3D, s.Linear),
        _ => new ImageBinding(binding, s.Tex2D, s.Linear),
    };

    /// <summary>The pipeline for program <paramref name="p"/> drawing arena format <paramref name="fmt"/> into
    /// <paramref name="targets"/> under blend <paramref name="blend"/> (0 = off, else 1 + src * 8 + dst over the engine's
    /// blend-mode indices), made on first ask. Null id when the device refused it.</summary>
    private static PipelineId VkPipeline(VkProg p, int fmt, VkTargets targets, int blend)
        => VkTryPipeline(p, fmt, targets, blend, out PipelineId id, asyncOnly: false) ? id : default;

    /// <summary>Resolve or build the pipeline for <paramref name="p"/>. When <paramref name="asyncOnly"/> is true
    /// (content programs outside the loading hold), queues a background whole-pipeline compile on <c>LinkWorker</c>
    /// and returns false while compilation is in flight so the caller falls back to the prewarmed plain program
    /// without stalling the frame thread.</summary>
    private static bool VkTryPipeline(VkProg p, int fmt, VkTargets targets, int blend, out PipelineId id, bool asyncOnly)
    {
        int samples = targets == VkTargets.Cover ? _vkCover.Samples : 1;
        long key = fmt | (long)targets << 4 | (long)blend << 10 | (long)samples << 24;
        if (p.Pipes.TryGetValue(key, out id)) return !id.IsNull;
        VkColourState s = _vkc;
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Layout = s.Layouts[fmt], Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.Back), Depth = new DepthState(true, true, WorldDepth.NearerOrEqual),
            Label = $"vk {p.Label} {(MeshArena.Fmt)fmt} {targets} blend {blend}", Prewarmed = true,
        };
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = samples;
        if (targets == VkTargets.Prepass) { d.Targets.ColorCount = PrepassTargets; d.Targets.Colors[1] = Format.R32Ui; }
        else if (targets == VkTargets.Decal) { d.Targets.Depth = Format.Unknown; VkDecalBlend(ref d); }
        else if (targets == VkTargets.Forward) { d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rgba16F; }
        else if (targets == VkTargets.Glow) { d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rgba8; }
        else if (targets == VkTargets.Cover) { d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rgba16F; d.AlphaToCoverage = true; }
        // the depth the blended class lays after the OIT resolve, inside the forward pass: its colour masked off
        else if (targets == VkTargets.ForwardDepth)
        {
            d.Targets.ColorCount = 1;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Blend[0] = new AttachmentBlend(Masked: ColorMask.All);
        }
        else if (targets == VkTargets.OitDepth) d.Targets.ColorCount = 0;
        else if (targets == VkTargets.CoverDepth)
        {
            d.Targets.ColorCount = 0;
            d.Raster = new RasterState(CullMode.None, DepthClamp: s.Dev!.HasDepthClamp);
        }
        // OitPass's pair, as its Begin sets the per-buffer blend: accumulation adds, revealage multiplies by 1 - a
        else if (targets == VkTargets.Oit)
        {
            OitPass.Attachments(ref d);
        }
        else if (targets == VkTargets.OitFoliage)
        {
            OitPass.FoliageAttachments(ref d, p.Id == VkPrograms.Id.LitOitFoliage);
        }
        // a probe face: alpha is the lit stage's 1 / distance, which every other stage leaves at the clear's "far"
        else if (targets == VkTargets.Probe)
        {
            d.Targets.ColorCount = 1;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Blend[0] = new AttachmentBlend(Masked: p.Id == VkPrograms.Id.Lit ? ColorMask.None : ColorMask.A);
        }
        else if (targets == VkTargets.Mask) { d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rgba8; }
        else if (targets == VkTargets.Velocity) { d.Targets.ColorCount = 1; d.Targets.Colors[0] = Format.Rg16F; }
        else if (targets is VkTargets.Colour or VkTargets.ColourRefl or VkTargets.ColourDry or VkTargets.ColourReflDry)
        {
            bool g3 = targets is VkTargets.Colour or VkTargets.ColourRefl;
            bool refl = targets is VkTargets.ColourRefl or VkTargets.ColourReflDry;
            int colorCount = g3 ? ColourTargets : ColourTargets - 1;
            d.Targets.ColorCount = colorCount;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Targets.Colors[GbufFirst] = Format.Rgba32Ui;
            d.Targets.Colors[GbufFirst + 1] = Format.Rgba32Ui;
            d.Targets.Colors[GbufFirst + 2] = Format.Rg32Ui;
            if (g3) d.Targets.Colors[GbufFirst + 3] = Format.R8;
            bool twin = p.Deferred;
            for (int i = GbufFirst; i < colorCount; i++) d.Blend[i] = new AttachmentBlend(Masked: twin ? ColorMask.None : ColorMask.All);
            if (refl)
            {
                d.Targets.Colors[SsrRecFirst] = Format.Rgba16F;
                d.Targets.Colors[SsrRecFirst + 1] = s.SsrRecW;
                for (int i = SsrRecFirst; i < SsrRecFirst + 2; i++) d.Blend[i] = new AttachmentBlend(Masked: p.Refl ? ColorMask.None : ColorMask.All);
            }
        }
        if (blend != 0 && targets != VkTargets.Prepass)
        {
            BlendFactor src = VkFactor((blend - 1) >> 3), dst = VkFactor((blend - 1) & 7);
            d.Blend[0] = new AttachmentBlend(true, src, dst, src, dst);
        }
        if (asyncOnly)
        {
            if (!s.Dev!.CreatePipelineAsync(in d, out PipelineId ready))
            {
                p.Pipes[key] = default;
                id = default;
                return false;
            }
            if (ready.IsNull)
            {
                id = default;
                return false;
            }
            p.Pipes[key] = ready;
            id = ready;
            return true;
        }
        id = s.Dev!.CreatePipeline(in d);
        p.Pipes[key] = id;
        return !id.IsNull;
    }

    /// <summary>An <c>Aurora::AuroraBlendModes</c> index as the seam's factor -- <see cref="Issue.BlendGl"/>'s table.</summary>
    private static BlendFactor VkFactor(int aurora) => aurora switch
    {
        0 => BlendFactor.SrcAlpha, 1 => BlendFactor.OneMinusSrcAlpha, 2 => BlendFactor.One, 3 => BlendFactor.Zero,
        4 => BlendFactor.DstColor, 5 => BlendFactor.SrcColor, 6 => BlendFactor.OneMinusDstAlpha, _ => BlendFactor.SrcAlpha,
    };

    /// <summary>Stamp the area's static/tile water planes (360° unculled, excluding <c>sample_framebuffer 2</c>
    /// transient VFX) into the freshly baked cover layer while it is still a depth attachment
    /// (<c>weather.waterroof</c>), so pond and river beds stay clear of snow and rain impacts without polluting the
    /// colour frame's draw counters or relying on the camera frustum.</summary>
    internal static void VkWaterCover(VkBackend vk, CommandList cl, ImageId cascades, int layer, int size, in Matrix4x4 coverVp)
    {
        VkColourState s = _vkc;
        if (s.Dev != vk || cascades.IsNull || MeshArena.VkEbo.IsNull || size <= 0) return;
        if (s.Progs[(int)VkPrograms.Id.Depth] is not { } p) return;
        int wFrom = _clsStart[(int)AlloyClass.Water], wTo = _clsEnd[(int)AlloyClass.Water];
        if (wTo <= wFrom) return;
        VkWaterState w = _vkWater;
        if (w.Dev != vk) _vkWater = w = new VkWaterState { Dev = vk, View = w.View, Proj = w.Proj };
        int n = 0;
        Span<int> fmtCount = stackalloc int[MeshArena.Formats];
        for (int k = wFrom; k < wTo; k++)
        {
            int slot = _order[k];
            if (_oTri[slot] == IntPtr.Zero || !DbSlot(slot)) continue;
            if (!VkWaterShedsCover(_oCls[slot], _oDst[slot])) continue;
            if (ContentPrograms.IsWaterWanted(DrawRecipe.Feat(_oDbRecipe[slot]))) continue;
            if (_gate[slot].EnrollGen == 0 || _gate[slot].RecEnroll != _gate[slot].EnrollGen) continue;
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part] || SceneDb.PartFade[part] <= 0f) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            if (!SceneDb.ObjVisible[o] || (SceneDb.ObjFlags[o] & (ObjFlag.Static | ObjFlag.Tile)) == 0
                || (SceneDb.ObjFlags[o] & ObjFlag.Sky) != 0)
                continue;
            DbId sc = SceneDb.ObjScene[o];
            if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;
            if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) continue;
            int range = DrawRecipe.Range(_oDbRecipe[slot]);
            if (range < 0 || !MeshArenaDraw.Draw(range, 0, out int idxCount, out nint off, out int baseVert) || idxCount <= 0) continue;
            int fmt = (int)MeshArena.FormatOf(range);
            if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) continue;
            if (n >= w.CoverSlotList.Length)
            {
                int cap = Math.Max(64, w.CoverSlotList.Length * 2);
                Array.Resize(ref w.CoverSlotList, cap);
                Array.Resize(ref w.CoverFmt, cap);
                Array.Resize(ref w.CoverCount, cap);
                Array.Resize(ref w.CoverFirst, cap);
                Array.Resize(ref w.CoverBase, cap);
            }
            w.CoverSlotList[n] = slot;
            w.CoverFmt[n] = (byte)fmt;
            w.CoverCount[n] = idxCount;
            w.CoverFirst[n] = (int)((long)off / sizeof(ushort));
            w.CoverBase[n] = baseVert;
            fmtCount[fmt]++;
            n++;
        }
        if (n == 0) return;
        if (w.CoverOrderSlot.Length < n)
        {
            int cap = Math.Max(64, n);
            w.CoverOrderSlot = new int[cap];
            w.CoverOrderCount = new int[cap];
            w.CoverOrderFirst = new int[cap];
            w.CoverOrderBase = new int[cap];
        }
        Span<int> fmtStart = stackalloc int[MeshArena.Formats];
        Span<int> fmtCursor = stackalloc int[MeshArena.Formats];
        int total = 0;
        for (int f = 0; f < MeshArena.Formats; f++) { fmtStart[f] = fmtCursor[f] = total; total += fmtCount[f]; }
        for (int i = 0; i < n; i++)
        {
            int dst = fmtCursor[w.CoverFmt[i]]++;
            w.CoverOrderSlot[dst] = w.CoverSlotList[i];
            w.CoverOrderCount[dst] = w.CoverCount[i];
            w.CoverOrderFirst[dst] = w.CoverFirst[i];
            w.CoverOrderBase[dst] = w.CoverBase[i];
        }
        if (!HeldBuffer.Doubled(vk, ref w.CoverSlots, ref w.CoverSlotCap, (long)n * sizeof(int),
                                BufferUse.Storage, MemoryKind.Upload, "vk water cover slots"))
            return;
        cl.UpdateBuffer(w.CoverSlots, 0, MemoryMarshal.AsBytes(w.CoverOrderSlot.AsSpan(0, n)));
        CommandList side = s.Side!;
        side.Reset();
        int arena0 = s.ArenaUsed;
        int* viewport = stackalloc int[4] { 0, 0, size, size };
        Matrix4x4 vp = WorldDepth.FoldGl(coverVp);
        var depth = new DepthState(true, true, GlDepth.NearerOrEqual);
        var raster = new RasterState(CullMode.None, DepthClamp: vk.HasDepthClamp);
        var push = new VkBatchPush { AlphaCut = -1f };
        bool any = false, bound = false;
        VkPassStart(side, size, size);
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            int len = fmtCount[f];
            if (len == 0) continue;
            PipelineId pipe = VkPipeline(p, f, VkTargets.CoverDepth, 0);
            if (pipe.IsNull) continue;
            if (!bound)
            {
                if (!VkBindProgram(side, p, vp, viewport, 0f, 0f, w.CoverSlots, 0)) return;
                bound = true;
            }
            side.SetPipeline(pipe);
            side.SetDepthState(depth);
            side.SetRasterState(raster);
            side.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)f));
            int start = fmtStart[f];
            push.DrawBase = start;
            side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
            side.DrawIndexedMulti(w.CoverOrderCount.AsSpan(start, len), w.CoverOrderFirst.AsSpan(start, len),
                                  w.CoverOrderBase.AsSpan(start, len));
            any = true;
        }
        if (!any) return;
        VkFlushPass(cl, side, arena0, new RenderPassDesc(default, new DepthAttachment(cascades, 0, layer, LoadOp.Load, StoreOp.Store, GlDepth.Clear)));
    }

    /// <summary>Depth-only <c>D32F</c> pipeline for the top-down fluid obstacle and water depth captures.
    /// Keeps <c>DepthClamp: false</c> so overhead geometry above <c>zTop</c> (masts, roofs, ceilings, sails)
    /// clips cleanly instead of clamping to near depth and stamping onto open water.</summary>
    private static PipelineId VkFluidObsPipe(VkBackend vk, VkProg depthProg, int fmt)
    {
        if ((uint)fmt >= MeshArena.Formats || _vkc.Layouts[fmt].IsNull) return default;
        var d = new PipelineDesc
        {
            Vs = depthProg.Vs,
            Fs = depthProg.Fs,
            Layout = _vkc.Layouts[fmt],
            Topo = Topology.Triangles,
            Raster = new RasterState(CullMode.None, DepthClamp: false),
            Depth = new DepthState(true, true, WorldDepth.NearerOrEqual),
            Label = $"vk fluid obs {(MeshArena.Fmt)fmt}",
        };
        d.Targets.ColorCount = 0;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        return vk.CreatePipeline(in d);
    }

    /// <summary>Flush a recorded solid-only top-down obstacle capture into <paramref name="depthTarget"/>,
    /// clearing to <see cref="WorldDepth.Clear"/> so <see cref="WorldDepth.NearerOrEqual"/> keeps the highest solid surface.</summary>
    private static void VkFluidObsFlush(CommandList cl, CommandList side, int arena0, ImageId depthTarget)
        => VkFlushPass(cl, side, arena0, new RenderPassDesc(default, new DepthAttachment(depthTarget, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)), writesDepth: false);

    /// <summary>The dirty list cannot take <paramref name="n"/> more slots, so the whole table goes instead.</summary>
    internal static bool DirtyFull(int used, int n, int cap) => used + n > cap;
}
