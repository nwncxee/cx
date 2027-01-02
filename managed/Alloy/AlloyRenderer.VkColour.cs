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
    /// <summary>One translated program: its modules, what it binds, its loose block in Rust, and its pipelines by state
    /// key.</summary>
    private sealed class VkProg
    {
        public ProgId Id;
        /// <summary>The program in Rust's table of them, which holds its modules; 0 for a content pair's, whose modules are
        /// this one's own.</summary>
        public ulong Handle;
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
        public ShaderId Vs, Fs;
        /// <summary>A mesh program's task and mesh stages, in place of <see cref="Vs"/>.</summary>
        public ShaderId Ts, Ms;
        /// <summary>The lightmap bake's geometry stage.</summary>
        public ShaderId Gs;
        /// <summary>Its loose block's size; 0 for none.</summary>
        public int BlockBytes;
        public VkOpaque[] Opaques = [];
        /// <summary>Declares the <c>CxEngine</c> block, so a bind needs the frame's copy staged.</summary>
        public bool ReadsEngine;
        /// <summary>Declares the <c>CxPass</c> block, so a sky bind stages and binds the pass block.</summary>
        public bool ReadsPass;
        /// <summary>Still declares <c>uTex</c> as a bound sampler, so its batches take the diffuse the issue loop
        /// binds. False once the bindless rewrite reached it: the diffuse then rides the record, per draw.</summary>
        public bool TexBound;
        /// <summary>It loops over the local shadow cubes by a count of its own.</summary>
        public bool CountsCubes;
        /// <summary>The material parameters a content sky declares, each by the lane it reads.</summary>
        public ContentStage.Param[] SkyParams = [];
        public readonly Dictionary<long, PipelineId> Pipes = new();
        /// <summary>What it is cut to for frames with less on their surfaces (<see cref="VkCutReady"/>), by <see cref="Surfaces"/> less
        /// one: its own, and empty until a frame could draw one.</summary>
        public VkCutSlot[] Cuts = [];
        /// <summary>The native stages it is built from (-1: none), and its declarations that are their images
        /// (<see cref="VkStageAttach"/>).</summary>
        public int StageA = -1, StageB = -1;
        public StageResources.VkBind[] StageBinds = [];
        /// <summary>The frame arena offset this program's loose block was last staged at (-1: none), and the frame
        /// and arena generation that staging belongs to. A refill equal to those bytes reuses the slice.</summary>
        public int LooseAt = -1;
        public int LooseFrame = -1, LooseGen = -1;
        /// <summary>What that slice was filled with: the bind's own terms and the shared ones' serials.</summary>
        public RustAlloyBindTerms LastTerms;
        public long FeatSerial = -1, LitSerial = -1;
        /// <summary>The block as Rust fills it on device <see cref="LooseDev"/> (<see cref="VkLooseOf"/>): 0 until the first bind.</summary>
        public ulong Loose;
        public nint LooseDev;
        /// <summary>How its set-0 <see cref="Opaques"/> are bound, one entry a sampled slot, and what that reads.</summary>
        public RustAlloyPlanEntry[] Plan = [];
        public RustAlloyReads Reads;
        /// <summary>The program as Rust's colour machinery holds it on device <see cref="RustDev"/>
        /// (<see cref="VkRustProg"/>): 0 until a Rust pass first draws it.</summary>
        public ulong Rust;
        public nint RustDev;
    }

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

    /// <summary>Program <paramref name="p"/> out of Rust's colour machinery and its pipelines freed, ahead of its modules.</summary>
    private static void VkProgUnlink(VkBackend vk, VkProg p)
    {
        if (p.Rust != 0 && p.RustDev == vk.Handle) RustHost.cxrs_alloy_colour_prog_remove(vk.Handle, p.Rust);
        p.Rust = 0;
        p.RustDev = 0;
        if (p.Loose != 0) RustHost.cxrs_alloy_loose_remove(p.LooseDev, p.Loose);
        p.Loose = 0;
        foreach (PipelineId pipe in p.Pipes.Values) vk.Destroy(pipe);
        p.Pipes.Clear();
    }

    private static void VkProgFree(VkBackend vk, VkProg? p)
    {
        if (p == null) return;
        foreach (VkCutSlot c in p.Cuts) VkProgFree(vk, c.Prog);
        VkProgUnlink(vk, p);
        if (p.Handle != 0) { RustHost.ProgFree(vk.Handle, p.Handle); return; }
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
        (int guiRebuilt, int guiKept, _) = GuiPassVk.DropContentPrograms(vk, fromWorldReload: true);
        VkDropSkyHosted(vk);
        VkWorldDropPrograms(vk);
        VkDefDropPrograms(vk);
        VkClusterDropPrograms(vk);
        VkFogDropPrograms(vk);
        VkLightVolDropPrograms(vk);
        VkWaterDropPrograms(vk);
        VkGlassDropPrograms(vk);
        VkFluidWaterDropPrograms(vk);
        VkGrassDropPrograms(vk);
        VkDecalDropPrograms(vk);
        VkSpillDropPrograms(vk);
        VkSsrDropPrograms(vk);
        VkAirDropPrograms(vk);
        VkWxDropPrograms(vk);
        VkStormDropPrograms(vk);
        VkSkyViewDropPrograms(vk);
        VkWxsDropPrograms(vk);
        VkSheetDropPrograms(vk);
        VkProbeDropPrograms(vk);
        VkBeamDropPrograms(vk);
        VkHaloDropPrograms(vk);
        VkPartDropPrograms(vk);
        VkHlDropPrograms(vk);
        VkMvDropPrograms(vk);
        VkOitDropPrograms(vk);
        VkGlowDropPrograms(vk);
        VkGlowDropOccluder(vk);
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
        Weather.ClumpLostVk();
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
        foreach (ProgId id in VkFramePrograms)
        {
            VkProg? next = VkGet(vk, id);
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
        VkDropNext(vk, s);
        foreach (VkProg? cp in s.Content.Values) VkProgFree(vk, cp);
        s.Content.Clear();
        s.ContentFailed.Clear();
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassHdrSpace);
        int fallbacks = System.Threading.Volatile.Read(ref _vkReload.ReloadFallbacks);
        int gen = System.Threading.Interlocked.Increment(ref _vkReload.Gen);
        System.Threading.Volatile.Write(ref _vkReload.Outcome, new ReloadOutcome(gen, rebuilt, kept, fallbacks));
        log.Always($"AlloyRenderer: hot-reloaded shaders ({rebuilt} rebuilt, {kept} preserved previous on compile error, {fallbacks} embedded fallback)");
    }

    /// <summary>Vulkan counterpart of <see cref="Programs.DropSpliced"/>: the hosted sky and the content pairs, whose native
    /// stages have gone, are dropped; the rest of the world's programs draw on until what the active resource chain makes of
    /// them can take their place (<see cref="VkFollowChain"/>).</summary>
    internal static void VkDropSpliced()
    {
        VkColourState s = _vkc;
        if (s.Dev is not VkBackend vk || _log == null) return;
        VkDropSkyHosted(vk);
        foreach (VkProg? cp in s.Content.Values) VkProgFree(vk, cp);
        s.Content.Clear();
        s.ContentFailed.Clear();
        VkDropNext(vk, s);
        SlotPrograms.WarmWorld(vk);
        (s.Follows, s.Loaded) = (true, -1);
    }

    /// <summary>Drops the programs still to take their old ones' place: newer ones are here or on their way.</summary>
    private static void VkDropNext(VkBackend vk, VkColourState s)
    {
        foreach (VkProg? next in s.Next) VkProgFree(vk, next);
        Array.Clear(s.Next);
        s.Follows = s.PassesFollow = false;
    }

    /// <summary>The programs after the resource chain changed: compiled by the workers, then loaded, one a frame, and each put in
    /// place of its old one, which draws until then, once the workers have its pipelines too. The world's own are owed until the
    /// last is; the passes' are asked for after them, the workers building in the order they are asked.</summary>
    private static void VkFollowChain()
    {
        VkColourState s = _vkc;
        if (!s.Follows && !s.PassesFollow || s.Dev is not VkBackend vk) return;
        bool world = s.Follows;
        if (world)
        {
            string what = "the programs of the new resource chain";
            foreach (VkProg? next in s.Next)
                if (next != null) { what = next.Label; break; }
            LoadProgress.BuildWaits(what);
        }
        if (RustHost.ProgWarming) return;
        if (s.Loaded < 0)
        {
            VkDecalDropPrograms(vk, contentEdge: true);
            VkWaterDropPrograms(vk, contentEdge: true);
            VkGlassDropPrograms(vk, contentEdge: true);
            VkGrassDropPrograms(vk, contentEdge: true);
            VkGlowDropOccluder(vk, contentEdge: true);
            VkSheetDropPrograms(vk);
            s.Loaded = 0;
            s.Follows = !s.ZeroUbo.IsNull;
            return;
        }
        VkLoadNext(vk, s);
        s.Follows = s.Loaded < VkSplicedPrograms.Length;
        uint waits = 0;
        for (int i = 0; i < s.Next.Length; i++)
        {
            if (s.Next[i] is not { } next) continue;
            bool pass = i >= s.Progs.Length;
            if (!(pass && world) && !VkNextWaits(vk, s, VkHolds(vk, (ProgId)i), next)) continue;
            waits |= 1u << i;
            s.Follows |= !pass;
        }
        // its stages agree on what a blade covers, so they change together
        if ((waits & GrassProgs) != 0) waits |= GrassProgs;
        for (int i = 0; i < s.Next.Length; i++)
            if (s.Next[i] != null && (waits >> i & 1) == 0) VkTakeNext(vk, s, (ProgId)i);
        s.PassesFollow = waits >> s.Progs.Length != 0;
    }

    /// <summary>Loads the next of <see cref="VkSplicedPrograms"/> that has an old one, as the resource chain has it. A pass without its
    /// program gets the chain's when it asks for one.</summary>
    private static void VkLoadNext(VkBackend vk, VkColourState s)
    {
        while (s.Loaded < VkSplicedPrograms.Length)
        {
            ProgId id = VkSplicedPrograms[s.Loaded++];
            VkProg? held = VkHolds(vk, id);
            // a grass stage that was refused is tried again with the rest
            if ((int)id >= s.Progs.Length && (VkIsGrass(id) ? _vkGrass.Cards : held) == null) continue;
            VkProg? made = VkIsGrass(id) ? VkGrassGet(vk, id, VkGrassColour(s, id), held) : VkGet(vk, id, reuse: held);
            if (made == null && VkIsGrass(id)) _vkGrass.Gone |= 1u << (int)id;
            else if (!ReferenceEquals(made, held)) s.Next[(int)id] = made;
            return;
        }
    }

    /// <summary>Is <paramref name="next"/> to wait while <paramref name="held"/> draws on? The workers are asked for every pipeline that
    /// one has, of the prewarm's and of its draws', and the loading picture waits for them too when it is being drawn with.</summary>
    private static bool VkNextWaits(VkBackend vk, VkColourState s, VkProg? held, VkProg next)
    {
        if (held == null) return false;
        ulong old = VkRustProg(vk, held);
        if ((held.Pipes.Count == 0 || !VkPipesWait(s, next, VkPrewarmSets(next)))
            && RustHost.cxrs_alloy_colour_follow(vk.Handle, old, VkRustProg(vk, next)) == 0) return false;
        vk.WakeLinkerIfQueued();
        if (RustHost.cxrs_alloy_colour_drawn(vk.Handle, old) != 0) LoadProgress.BuildWaits(next.Label);
        return true;
    }

    private static void VkTakeNext(VkBackend vk, VkColourState s, ProgId id)
    {
        VkReplace(vk, ref VkHolds(vk, id), s.Next[(int)id]);
        s.Next[(int)id] = null;
        if (id == ProgId.Water) _vkWater.PrewarmMask = 0;
        if (id == ProgId.Glass) _vkGlass.PrewarmMask = 0;
        // the class looks again at what the driver refused of them
        if (VkIsGrass(id)) (_vkGrass.Tried, _vkGrass.Step) = (false, 0);
    }

    /// <summary><paramref name="next"/> in place of <paramref name="held"/>, which goes unless it is the same one.</summary>
    private static void VkReplace(VkBackend vk, ref VkProg? held, VkProg? next)
    {
        if (!ReferenceEquals(held, next)) VkProgFree(vk, held);
        held = next;
    }

    /// <summary>Where program <paramref name="id"/> is held on <paramref name="vk"/>: with the world's own, or by its pass.</summary>
    private static ref VkProg? VkHolds(VkBackend vk, ProgId id)
    {
        if (VkIsGrass(id)) return ref VkGrassHolds(vk, id);
        switch (id)
        {
            case ProgId.Decal: return ref VkDecalOwner(vk).Prog;
            case ProgId.Water: return ref VkWaterOn(vk).Prog;
            case ProgId.WaterFluid:
                if (_vkFluid.Dev != vk) _vkFluid = new VkFluidWaterState { Dev = vk };
                return ref _vkFluid.WaterProg;
            case ProgId.GlowOcclude: return ref VkGlowOwner(vk).Occl;
            case ProgId.Glass: return ref VkGlassOn(vk).Prog;
            default: return ref _vkc.Progs[(int)id];
        }
    }

    /// <summary>A pass takes its program while a worker still builds the pipeline, so it is a draw that finds one the driver refuses
    /// for good. The pass of that draw lets its programs go here and asks for them again, which is answered at once: an override
    /// gives way to its shipped stages, and a pass with none left stands down.</summary>
    private static void VkHearRefused()
    {
        if (_vkc.Dev is not VkBackend vk) return;
        for (ulong late = RustHost.cxrs_alloy_colour_unheard(vk.Handle); late != 0; late &= late - 1)
        {
            uint id = (uint)BitOperations.TrailingZeroCount(late);
            switch ((ProgEffect)id)
            {
                case ProgEffect.Halos: VkHaloDropPrograms(vk); break;
                case ProgEffect.HighlightGlow: VkGlowDropPrograms(vk); break;
                case ProgEffect.Beams: VkBeamDropPrograms(vk); break;
                case ProgEffect.Particles or ProgEffect.ParticleMotion or ProgEffect.ParticleEffect: VkPartDropPrograms(vk); break;
                case ProgEffect.Rain or ProgEffect.Snow or ProgEffect.Splashes or ProgEffect.RainMotion: VkWxDropPrograms(vk); break;
                case ProgEffect.StormSky or ProgEffect.StormBolts: VkStormDropPrograms(vk); break;
                default:
                    if (VkIsGrass((ProgId)id)) VkGrassDropPrograms(vk);
                    break;
            }
        }
    }

    /// <summary>The programs every frame draws through, built with the colour bracket; the rest are built by the pass that
    /// draws them.</summary>
    private static readonly ProgId[] VkFramePrograms =
        [ProgId.Fullbright, ProgId.Lit, ProgId.LitDeferred, ProgId.LitBlended, ProgId.LitOitFoliage, ProgId.Depth, ProgId.DepthKey, ProgId.DepthFeat, ProgId.FullbrightGlow, ProgId.LitGlow, ProgId.SkyDome];

    /// <summary>Those of them that take text of the resource chain's, then the passes' that do, a grass colour stage ahead of the
    /// stages drawn beside it.</summary>
    private static readonly ProgId[] VkSplicedPrograms =
        [ProgId.LitDeferred, ProgId.Lit, ProgId.Fullbright, ProgId.DepthFeat, ProgId.LitBlended, ProgId.LitOitFoliage, ProgId.LitGlow, ProgId.FullbrightGlow, ProgId.SkyDome,
         ProgId.Decal, ProgId.Water, ProgId.WaterFluid, ProgId.GlowOcclude, ProgId.Glass,
         ProgId.Grass, ProgId.GrassBlade, ProgId.GrassBladeFar, ProgId.GrassDepth, ProgId.GrassBladeDepth, ProgId.GrassMotion, ProgId.GrassBladeMotion];

    /// <summary>The colour bracket's resources on one device, replaced whole with the device.</summary>
    private sealed class VkColourState
    {
        public VkBackend? Dev;
        public bool Failed, Live;
        public readonly VkProg?[] Progs = new VkProg?[VkFramePrograms.Length];
        /// <summary><see cref="Progs"/>, and the programs the passes hold, have yet to follow the resource chain's last change: how many
        /// of <see cref="VkSplicedPrograms"/> are loaded as it has them, -1 while the workers compile, and, by id, those whose
        /// pipelines are still being built.</summary>
        public bool Follows, PassesFollow;
        public int Loaded;
        public readonly VkProg?[] Next = new VkProg?[(int)ProgId.Glass + 1];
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
        public readonly VertexLayoutId[] Layouts = new VertexLayoutId[MeshArena.Formats];
        /// <summary>The reflection record pair's weight target on this device: the colour pass makes the image and
        /// <see cref="VkPipeline"/> keys its attachment set on it, so the one answer settles both.</summary>
        public Format SsrRecW;
        public ImageId Hdr, Depth, G0, G1, G2;
        /// <summary>What a pixel holds past its draw's record (<c>cx_gbuf</c>'s G3): the standing water, read by the rain
        /// splash after the walk, and its own layer, read by the walk and the sun. Its own memory, since the splash reads
        /// it after the frame's resolve.</summary>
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
        /// <summary>Tries at the scene targets the device has refused for room so far, 0 with all of them made, and the
        /// device frame of the next.</summary>
        public int TargetTries;
        public long TargetsAt;
        public BufferId Records, Slots, BonesA, BonesB, TexH, ZeroUbo, ZeroSsbo, Plt, Impulses, Sky;
        public long RecCap, SlotCap, BoneCapA, BoneCapB, PltCap;
        public int BonesParity, BoneSeedAllFrames = 2;
        /// <summary>Frame clock latched once at the head of <see cref="VkRecordFrame"/>, shared by every program's <c>uNow</c>.</summary>
        public float FrameNow;
        /// <summary>Inverse view-projection of the main view regardless of whether a sky dome drew (used by resolve air-rip in interiors).</summary>
        public Matrix4x4 MainInvVp;
        /// <summary>The PLT rows' send count last mirrored; -1 = never.</summary>
        public long PltSends = -1;
        public Db.PltPalettes.VkCopy Palette = new();
        /// <summary>Record slots moved since the last upload; <see cref="DirtyAll"/> when the list overflowed.</summary>
        public int[] Dirty = new int[VkHandoverSeats];
        public int DirtyN;
        public bool DirtyAll = true;
        private RustAlloyArenaHead* _arena;
        /// <summary>The device's handle as the arena's exports take it, 0 until <see cref="ArenaOn"/>.</summary>
        public nint ArenaKey;
        /// <summary>The frame's uniform arena (<c>cx_alloy::frame::arena</c>): a check's until <see cref="ArenaOn"/> puts it on
        /// the device. Opened by its first reader, never at load.</summary>
        public RustAlloyArenaHead* ArenaHead => _arena != null ? _arena : _arena = RustHost.cxrs_alloy_arena_open(0, 0, 16);
        /// <summary>The arena's bytes, its buffer and the device's offset alignment.</summary>
        public Span<byte> ArenaBytes => ArenaHead->Bytes;
        public BufferId Arena => ArenaHead->Buffer;
        public int Align { get => ArenaHead->Align; set => ArenaHead->Align = value; }
        public int ArenaUsed { get => ArenaHead->Used; set => ArenaHead->Used = value; }
        /// <summary>How many times the arena has been rewound. Every memo of an arena OFFSET carries it, so a
        /// rewind cannot leave a program reusing a slice another pass has since written over.</summary>
        public int ArenaGen => ArenaHead->Generation;
        /// <summary>The arena offset of the pass block copied last, -1 for none this frame.</summary>
        public int PassAt => ArenaHead->PassAt;
        /// <summary>This frame's <c>CxEngine</c> block in the arena, -1 until a program that reads it binds, -2 once it did
        /// not fit.</summary>
        public int EngineAt => ArenaHead->EngineAt;

        /// <summary>Opens the arena on <paramref name="vk"/>, whose destroy closes it; a check's device makes its own buffer.
        /// False when the device refused the buffer.</summary>
        public bool ArenaOn(VkBackend vk)
        {
            BufferId own = vk.Fake != null ? vk.CreateBuffer(new BufferDesc(ArenaCap, BufferUse.Uniform, MemoryKind.Upload, "vk uniform arena")) : default;
            RustAlloyArenaHead* a = RustHost.cxrs_alloy_arena_open(vk.Handle, own.Value, Math.Max(vk.UniformAlign, 16));
            if (a == null || a->Buffer.IsNull) return false;
            _arena = a;
            ArenaKey = vk.Handle;
            return true;
        }
        public ImageId Tex2D, TexU2D, Tex2DArray, Tex3D, TexCube, TexCubeArray, Depth2DArray, DepthCubeArray, DecalLayer, DecalSurf, DecalNrm, DecalPbr;
        public SamplerId Linear, Shadow;
        /// <summary>The blocker search's sampler: no compare and NEAREST, so a raw view reads one stored depth
        /// rather than a blend of four, which is what GL's own sampler object strips the arrays down to.</summary>
        public SamplerId Raw;
        public CommandList? Side;
        /// <summary>The frame's async queue work: the froxel build and the fog volume, beside the prepass through the G-buffer pass.</summary>
        public CommandList? Async;
        public uint WhiteIndex, NullIndex;
        public readonly VkTermsState Terms = new();
        public long Drawn, Skipped;
        /// <summary>This frame's colour pass wrote the G-buffer.</summary>
        public bool GbufWritten;
        /// <summary>This frame's colour pass wrote G-buffer slot 3 (<see cref="G3"/>).</summary>
        public bool G3Written;
        /// <summary>...and the kinds of layer a pixel in it may hold of its own, for which the deferred dispatches read it.</summary>
        public SurfaceKind KindsWritten;
        /// <summary>This frame's deferred pass will run mover debt, so baked writers sample <c>uLmC</c>.</summary>
        public bool MoverDebt;
        /// <summary>The blended range is being issued and this frame's deferred walk wrote the light record it reads.</summary>
        public bool LightRec;
        /// <summary>The scene HDR target is display-encoded for this pass, so blended shaders emit display-space colour.</summary>
        public bool DisplayBlend;
        /// <summary>The OIT accumulation is being issued: the lit and unlit stages write the weighted pair (<c>uOit</c> 1).</summary>
        public bool Oit;
        /// <summary>The current OIT accumulation pass attaches the 4-target foliage pair (<c>oFolAlbedo</c>/<c>oFolNormal</c>)
        /// so <see cref="WashFoliage"/> batches route through <see cref="ProgId.LitOitFoliage"/>.</summary>
        public bool OitFoliage;
        /// <summary>The blended batches this frame's accumulation stepped over, for the pass after the resolve.</summary>
        public int OitOut;
        /// <summary>The shadow terms a lit bind was handed have been said once.</summary>
        public bool ShadowSaid;
        /// <summary>Binds whose refilled loose block differed from the one already staged this frame, this device,
        /// and the first one named: its program, the byte that differed and the member holding it.</summary>
        public int LooseChanges;
        public string LooseChangeNote = "";
    }

    private static VkColourState _vkc = new();

    /// <summary>Slots the hand-over list seats between one pass's staging and the Vulkan frame's upload. Past
    /// it the frame sends the table whole, so it is sized for the movers a crowded area stages, not the few a
    /// quiet one does.</summary>
    internal const int VkHandoverSeats = 8192;

    /// <summary>The Vulkan frame's scene depth, which CX's windows test their world anchors against; null id before one,
    /// and while the scene targets wait, when nothing was drawn into it.</summary>
    internal static ImageId VkSceneDepth => VkSceneWaits ? default : _vkc.Depth;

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
    private enum VkTargets : byte { Prepass, Colour, Forward, Decal, Mask, Velocity, ColourRefl, Probe, Oit, ForwardDepth, Cover, Glow, OitDepth, CoverDepth, ColourDry, ColourReflDry, OitFoliage, Cast, Particles, ParticlesGlow, Halos, Screen, WeatherLate, StormSky, Storm, Falls }

    /// <summary>The eight per-batch values, in the order every translated stage declares them (<c>FIXED_PUSH</c>,
    /// <c>cx_core::graphics::vk::glsl</c>); <see cref="Pull"/> is a wash batch's <see cref="WorldDepth.Pull"/> and zero for
    /// every other.</summary>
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
    /// refused. The targets follow the render size; <see cref="VkSceneWaits"/> says they wait for room.</summary>
    private static bool VkEnsure(VkBackend vk, int w, int h, ExtenderLog log)
    {
        if (_vkc.Dev != vk) _vkc = new VkColourState { Dev = vk };
        VkColourState s = _vkc;
        if (s.Failed) return false;
        if (s.ZeroUbo.IsNull && !VkMakeStatic(vk, s, log)) { s.Failed = true; return false; }
        if (s.W != w || s.H != h || s.TargetTries != 0) s.Failed = !VkSceneTargets(vk, s, w, h, log);
        return !s.Failed;
    }

    /// <summary>Frames between two tries at scene targets refused for room, and how many tries before Alloy fails:
    /// about 10 s at 60 frames a second. The old size's targets are freed a few frames after they are let go, so
    /// the second try has their room.</summary>
    internal const int TargetRetryFrames = 30, TargetTries = 20;

    /// <summary>The scene targets wait for video memory: the world is not drawn and the GUI clears the screen, as over a menu.</summary>
    internal static bool VkSceneWaits => _vkc.TargetTries != 0;

    /// <summary>The scene targets at <paramref name="w"/> x <paramref name="h"/>, those of another size let go first. One
    /// refused for room leaves <see cref="VkColourState.TargetTries"/> counting: the ones made stay, and the rest are asked
    /// for again <see cref="TargetRetryFrames"/> on. False when the device refused one for another reason, or the last try.</summary>
    private static bool VkSceneTargets(VkBackend vk, VkColourState s, int w, int h, ExtenderLog log)
    {
        if (s.W != w || s.H != h)
        {
            VkDropSceneTargets(vk, s);
            (s.W, s.H, s.TargetTries, s.TargetsAt) = (w, h, 0, 0);
        }
        if (vk.Frame < s.TargetsAt) return true;
        // the deferred dispatch loads and stores the scene colour as an image, so it is a storage image too
        bool all = Made(ref s.Hdr, Format.Rgba16F, "vk scene colour", ImageUse.Storage | ImageUse.CopySrc)
                && Made(ref s.Depth, Format.D32F, "vk scene depth", ImageUse.CopySrc)
                && Made(ref s.G0, Format.Rgba32Ui, "vk g-buffer 0", alias: AliasLanes.Wide)
                && Made(ref s.G1, Format.Rgba32Ui, "vk g-buffer 1", alias: AliasLanes.Second)
                && Made(ref s.G2, Format.Rg32Ui, "vk g-buffer 2", alias: AliasLanes.Narrow)
                && Made(ref s.G3, Format.R32Ui, "vk g-buffer 3")
                // cleared once a frame outside any pass, which is a transfer
                && Made(ref s.React, Format.R8, "vk reactive mask", ImageUse.CopyDst)
                && Made(ref s.Glow, Format.Rgba8, "vk glow layer", ImageUse.CopyDst)
                // no pass draws into the copy; named a target, it may land in system RAM as the others may
                && Made(ref s.DepthRead, Format.D32F, "vk scene depth copy", ImageUse.CopyDst);
        if (all)
        {
            if (s.TargetTries != 0) log.Always($"AlloyRenderer: {TargetRoomTag} -- the Vulkan scene targets at {w}x{h} are made, the world draws again");
            s.TargetTries = 0;
            return true;
        }
        bool room = vk.LastRefusalWasRoom;
        if (room && ++s.TargetTries < TargetTries)
        {
            if (s.TargetTries == 1)
                log.Always($"AlloyRenderer: {TargetWaitTag} -- no video memory for the Vulkan scene targets at {w}x{h}; the world is not drawn "
                         + $"until there is, asked for every {TargetRetryFrames} frames, {TargetTries} times at most");
            s.TargetsAt = vk.Frame + TargetRetryFrames;
            return true;
        }
        log.Always($"AlloyRenderer: the Vulkan scene targets at {w}x{h} were REFUSED (logged above)" + (room ? $" {TargetTries} times" : ""));
        return false;

        bool Made(ref ImageId target, Format f, string label, ImageUse extra = ImageUse.None, string? alias = null)
        {
            if (target.IsNull) target = VkTarget(vk, f, w, h, label, extra, alias);
            return !target.IsNull;
        }
    }

    /// <summary>The marker of the line that says the scene targets wait for room.</summary>
    internal const string TargetWaitTag = "[vram] scene waits";

    /// <summary>The marker of the line that says waiting scene targets found room.</summary>
    internal const string TargetRoomTag = "[vram] scene goes on";

    /// <summary>Every scene target let go, and what was held of their contents with them.</summary>
    private static void VkDropSceneTargets(VkBackend vk, VkColourState s)
    {
        vk.Destroy(s.Hdr); vk.Destroy(s.Depth); vk.Destroy(s.G0); vk.Destroy(s.G1); vk.Destroy(s.G2); vk.Destroy(s.G3);
        vk.Destroy(s.DepthRead); vk.Destroy(s.React); vk.Destroy(s.Glow);
        s.Hdr = s.Depth = s.G0 = s.G1 = s.G2 = s.G3 = s.DepthRead = s.React = s.Glow = default;
        s.GlowSeq = -1;
        s.Snapshot.Remade();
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
        if (vk.Fake == null) SlotPrograms.Warm(vk, early: false);
        foreach (ProgId id in VkFramePrograms)
        {
            VkProg? p = VkGet(vk, id);
            if (p == null)
            {
                log.Always($"AlloyRenderer: the Vulkan {id} program did not build (logged above)");
                return false;
            }
            s.Progs[(int)id] = p;
        }
        s.ZeroUbo = vk.CreateBuffer(new BufferDesc(ZeroUboBytes, BufferUse.Uniform, MemoryKind.Device, "vk zero block"));
        s.ZeroSsbo = vk.CreateBuffer(new BufferDesc(ZeroSsboBytes, BufferUse.Storage, MemoryKind.Device, "vk zero storage"));
        bool arena = s.ArenaOn(vk);
        s.Impulses = vk.CreateBuffer(new BufferDesc(Std140.BlockBytes<ImpulseBlock>(), BufferUse.Uniform, MemoryKind.Upload, "vk world impulses"));
        if (!s.Impulses.IsNull)
        {
            ImpulseBlock emptyImp = default;
            vk.Upload(s.Impulses, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<ImpulseBlock>(in emptyImp)));
        }
        // the sky engine's CxSky block, packed once a frame (VkUploads); zeros until the first frame
        s.Sky = vk.CreateBuffer(new BufferDesc(SkyEngine.BlockBytes, BufferUse.Uniform, MemoryKind.Upload, "vk sky block"));
        if (!s.Sky.IsNull) vk.Upload(s.Sky, 0, new byte[SkyEngine.BlockBytes]);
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
        s.DecalNrm = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Storage, "vk decal normal stand-in"));
        s.DecalPbr = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1, 1, 1, 1, 1, 1, ImageUse.Storage, "vk decal material stand-in"));
        // the resolve reads three never-negative channels of the weight record and no alpha; settled before the
        // prewarm builds a reflection-set pipeline, which keys on it
        s.SsrRecW = PackedColour.Or16F(vk, SsrAttach, SsrRecWLabel, log, SsrRecUnneeded);
        s.Side = new CommandList("vulkan colour pass", 1 << 20, log);
        s.Async = new CommandList("vulkan async", 64 << 10, log) { Async = true };
        if (s.ZeroUbo.IsNull || s.ZeroSsbo.IsNull || !arena || s.Impulses.IsNull || s.Sky.IsNull || s.Tex2D.IsNull || s.TexU2D.IsNull || s.Tex2DArray.IsNull
            || s.Tex3D.IsNull || s.TexCube.IsNull || s.TexCubeArray.IsNull || s.Depth2DArray.IsNull || s.DepthCubeArray.IsNull
            || s.DecalLayer.IsNull || s.DecalSurf.IsNull || s.DecalNrm.IsNull || s.DecalPbr.IsNull || s.Linear.IsNull || s.Shadow.IsNull || s.Raw.IsNull)
        {
            log.Always("AlloyRenderer: the Vulkan colour pass's constant resources were REFUSED (logged above)");
            return false;
        }
        log.Info($"AlloyRenderer: the Vulkan colour programs are built -- {VkFramePrograms.Length} programs, {MeshArena.Formats} arena layouts");
        return true;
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

    /// <summary>World program <paramref name="id"/>, built by its ladder in Rust (<c>cx_alloy::programs::graphics</c>), which
    /// says each refusal: the resource chain's text, that with its override regions at their stub, the shipped one.
    /// <paramref name="reuse"/> itself while its text is still the one asked for; else it stays the caller's.</summary>
    private static VkProg? VkGet(VkBackend vk, ProgId id, bool embeddedOnly = false, bool allowEmbeddedFallback = true, VkProg? reuse = null)
    {
        uint flags = (embeddedOnly ? RustHost.ProgGetEmbedded : 0) | (allowEmbeddedFallback ? 0 : RustHost.ProgGetNoFallback);
        ProgGot got = SlotPrograms.Get(vk, (uint)id, flags, reuse?.Handle ?? 0);
        if (reuse != null && got.Handle == reuse.Handle) return reuse;
        VkProg? p = VkProgOf(vk, got, VkReadsLit((uint)id));
        if (p != null) { p.Id = id; p.Deferred = id is ProgId.LitDeferred or ProgId.LitDeferredNoSun or ProgId.LitDeferredNoSoft; }
        return p;
    }

    /// <summary>An effect's program, <paramref name="ready"/> once its pipelines are made: one
    /// <paramref name="ready"/> refuses is freed and its shipped stages tried in its place. Null when none was ready.</summary>
    private static VkProg? VkGet(VkBackend vk, ProgEffect id, Func<VkProg, bool>? ready = null, bool embeddedOnly = false)
    {
        VkProg? p = VkProgOf(vk, SlotPrograms.Get(vk, (uint)id, embeddedOnly ? RustHost.ProgGetEmbedded : 0), VkReadsLit((uint)id));
        return ready == null ? p : VkFirstReady(vk, p, ready);
    }

    /// <summary>The first of <paramref name="p"/> and its shipped stages that <paramref name="ready"/> takes; one it refuses is
    /// freed. Null when it took none.</summary>
    private static VkProg? VkFirstReady(VkBackend vk, VkProg? p, Func<VkProg, bool> ready)
    {
        while (p != null && !ready(p))
        {
            VkProg was = p;
            VkProgUnlink(vk, was);
            p = VkProgOf(vk, SlotPrograms.Next(vk, was.Handle), was.Lit);
            if (p != null) p.Id = was.Id;
        }
        return p;
    }

    /// <summary>Does program <paramref name="id"/> read the lit stage's terms: the lit world programs and the weather's.</summary>
    private static bool VkReadsLit(uint id)
        => (ProgId)id is ProgId.Lit or ProgId.LitDeferred or ProgId.LitDeferredNoSun or ProgId.LitDeferredNoSoft
                             or ProgId.LitBlended or ProgId.LitOitFoliage or ProgId.LitGlow or ProgId.Decal or ProgId.Glass
        || (ProgEffect)id is ProgEffect.Rain or ProgEffect.Snow or ProgEffect.Splashes or ProgEffect.RainMotion
                                 or ProgEffect.RainMesh or ProgEffect.SnowMesh or ProgEffect.SnowSheet;

    /// <summary>What <paramref name="got"/> declares, from the device that holds it; null when there is no program.</summary>
    internal static ProgView? VkProgViewOf(VkBackend vk, ProgGot got)
        => vk.Fake is { } fake ? fake.Program?.Invoke(got) : got.Handle == 0 ? null : RustHost.ProgDeclares(vk.Handle, got.Handle);

    /// <summary>What <paramref name="got"/> needs here to be filled and bound: what it declares, its bind plan, and whether it reads the
    /// lit stage's terms (<paramref name="lit"/>). Null when there is none.</summary>
    private static VkProg? VkProgOf(VkBackend vk, ProgGot got, bool lit)
    {
        if (VkProgViewOf(vk, got) is not { } v) return null;
        VkProgramText t = v.Declares;
        var p = new VkProg
        {
            Handle = got.Handle, Embedded = got.Embedded, Lit = lit, Label = v.Label, Opaques = t.Opaques.ToArray(), Plan = t.Plan, Reads = t.Reads,
            Vs = new ShaderId(v.Shaders[0]), Fs = new ShaderId(v.Shaders[1]), Ts = new ShaderId(v.Shaders[2]), Ms = new ShaderId(v.Shaders[3]), Gs = new ShaderId(v.Shaders[4]),
            Refl = (v.Writes & RustHost.ProgWritesReflection) != 0, React = (v.Writes & RustHost.ProgWritesReactive) != 0,
            OitFoliage = (v.Writes & RustHost.ProgWritesFoliage) != 0,
            BlockBytes = v.BlockBytes, Loose = v.Loose, LooseDev = vk.Handle, CountsCubes = lit && v.BlockBytes > 0 && t.Loose.Exists(l => l.Name == "uLocalCubes"),
            Rust = vk.Fake?.Make(v.Label) ?? 0,
        };
        if (!p.Ms.IsNull) return p;   // a mesh program is bound by its own pass
        p.ReadsEngine = (p.Reads.Ubo & 1u << (int)VkUboKind.Engine) != 0;
        p.ReadsPass = (p.Reads.Ubo & 1u << (int)VkUboKind.Pass) != 0;
        p.TexBound = Array.Exists(p.Opaques, o => o.Set == 0 && o.Name == "uTex");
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
        // compiled on cx-shaders, under the loading hold too: one custom shader's 4-5 variants take over 2 s, and its
        // parts draw the plain program until they are there
        ContentPoll at = ContentPrograms.Ask(s.Dev, feat, v, out ulong made, out string why);
        if (at == ContentPoll.Waiting)
        {
            compiling = true;
            return null;   // on its way; do NOT cache failure so next frame retries
        }
        VkProgFree(s.Dev, p);
        p = at == ContentPoll.Ready ? VkProgOf(s.Dev, new ProgGot(made, Made: true, Embedded: false, Lost: []), lit: true) : null;
        (int nativeVs, int nativeFs) = ContentPrograms.NativeStages(feat);
        if (p != null) VkContentDress(p, feat, v, epoch, nativeVs, nativeFs);
        else if (at != ContentPoll.Unasked)
        {
            string label = $"content {feat} {v}";
            if (at == ContentPoll.RefusedUnits)
            {
                StageResources.Fail(nativeVs, why, _log);
                StageResources.Fail(nativeFs, why, _log);
                _log.Always($"AlloyRenderer: the Vulkan {label} program did not translate -- {why}");
            }
            else if (why.Length > 0) _log.Always(why);
            _log.Always($"AlloyRenderer: Vulkan {label} NOT RUN (logged above) -- its parts draw the plain program");
        }
        if (p != null)
            _log.Always($"AlloyRenderer: Vulkan {p.Label} built -- its parts draw the content's own stages");
        else s.ContentFailed[key] = epoch;
        s.Content[key] = p;
        return p;
    }

    /// <summary>What a content program needs beyond the lit table's: its native stages' images and frame
    /// terms, and which pair, build and variant it is.</summary>
    private static void VkContentDress(VkProg p, int feat, ContentVariant v, int epoch, int nativeVs, int nativeFs)
    {
        if (nativeVs >= 0 || nativeFs >= 0) VkStageAttach(p, nativeVs, nativeFs);
        p.Feat = feat; p.Epoch = epoch; p.Deferred = v is ContentVariant.Deferred or ContentVariant.DeferredNoSun; p.Variant = v;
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
        if (p.BlockBytes > 0)
        {
            looseAt = VkStageCaster(cl, p, dither, mapSize);
            if (looseAt < 0) return false;
        }
        vs = p.Vs; fs = p.Fs; epoch = p.Epoch; label = p.Label;
        return true;
    }

    /// <summary>One program's blocks for a bind: the loose block's offset in the frame's arena and the pass
    /// block's (-1 for a program that takes none). False when the arena had no room for one the program reads.</summary>
    private static bool VkStageProgram(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far, out int loose, out int pass)
    {
        // the water stage is not the lit table's, but it takes the pass block's sun, ambient and fog as the lit stage does
        bool water = p.Id is ProgId.Water or ProgId.WaterFluid, passed = p.Lit || water;
        loose = water ? VkStageWater(p, in vp, viewport, near, far) : VkStageLoose(p, in vp, viewport, near, far);
        pass = passed ? VkArenaPass() : -1;
        return loose >= 0 && !(passed && pass < 0) && !(p.ReadsEngine && VkEngine() < 0);
    }

    /// <summary>Count a block that came out different inside one frame, <paramref name="now"/>, and, for the first few, name the program, the
    /// byte that differed and the member it falls in -- the term that moves within a frame, for the period line.</summary>
    private static void VkLooseChanged(VkProg p, VkColourState s, ReadOnlySpan<byte> now)
    {
        if (s.LooseChanges++ >= VkLooseChangeNames) return;
        ReadOnlySpan<byte> was = s.ArenaBytes.Slice(p.LooseAt, p.BlockBytes);
        int at = 0;
        while (at < now.Length && now[at] == was[at]) at++;
        string member = "past its members";
        foreach (LooseMember m in VkMembers(p))
            if (at >= m.Offset && at < m.Offset + m.Bytes) { member = m.Name; break; }
        s.LooseChangeNote = $"{p.Label} {member} at byte {at}";
    }

    /// <summary>The period line's clause for the blocks that changed inside a frame: how many, and the first named.</summary>
    private static string VkLooseNote()
        => _vkc.LooseChanges == 0 ? "no loose block changed inside a frame"
           : $"{_vkc.LooseChanges} loose blocks changed inside a frame (first: {_vkc.LooseChangeNote})";

    /// <summary>A water program's loose block, filled at every bind: its terms are the area's own. Its last slice again while
    /// the bytes come out the same.</summary>
    private static int VkStageWater(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkColourState s = _vkc;
        RustAlloyFeatTerms f;
        RustAlloyWaterTerms t = p.Id == ProgId.Water ? VkWaterTerms(in vp, viewport, near, far, out f) : VkFluidWaterTerms(in vp, viewport, near, far, out f);
        bool mine = VkLooseMine(p, s);
        int was = mine ? p.LooseAt : -1, at = VkEffect(p, in t, &f, was);
        if (at >= 0 && at == was) VkBindTally.CountReused();
        else
        {
            VkBindTally.CountStaged();
            if (mine && at >= 0) VkLooseChanged(p, s, s.ArenaBytes.Slice(at, p.BlockBytes));
        }
        (p.LooseAt, p.LooseFrame, p.LooseGen) = (at, _frameSeq, s.ArenaGen);
        return at;
    }

    /// <summary>This frame's <c>CxEngine</c> block in the arena, staged at the first program that reads it; negative (logged once) when the arena is full.</summary>
    private static int VkEngine()
    {
        VkColourState s = _vkc;
        if (s.EngineAt != -1) return s.EngineAt;
        fixed (EngineBlockPacked* b = &EngineBlockStaged())
            return RustHost.cxrs_alloy_engine_terms(s.ArenaKey, b, s.NullIndex, VulkanToolchain.ScalarBlocks ? (byte)1 : (byte)0);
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
        Db.ContentTable.DrawnOn(vk);
        cl.UpdateBuffer(s.ContentRows, 0, rows);
        rows.CopyTo(s.ContentSent);
        s.ContentSentN = n;
        s.ContentVersion = version; s.ContentTexGen = gen;
        return true;
    }

    /// <summary>Once per session, from the first lit bind that stages a cube count: what the shadow receiver was
    /// handed -- the count it will loop over and whether each map behind it is the bake's or a stand-in. A shadow
    /// that never appears is one of these three reading as nothing.</summary>
    private static void VkShadowSay(VkProg p, VkTermsState t)
    {
        // not before the bake has made a cube array: the first lit bind of a session runs ahead of it, and the
        // line is about the steady state, not about the frame the world was still loading in
        if (_vkc.ShadowSaid || !p.Lit || _log == null || CasterPass.VkCubeMap.IsNull
            || !p.CountsCubes) return;
        _vkc.ShadowSaid = true;
        _log.Always($"AlloyRenderer: the Vulkan lit stage's shadow terms -- uLocalCubes {t.Lit.Cubes} "
                  + $"(CubesFresh {CasterPass.CubesFresh}, CubeCount {CasterPass.CubeCount}), cube map "
                  + $"{(CasterPass.VkCubeMap.IsNull ? "STAND-IN" : "the bake's")}, mover cubes "
                  + $"{(CasterPass.VkCubeDynMap.IsNull ? "STAND-IN" : "the bake's")}, sun cascades "
                  + $"{(CasterPass.VkCascadeMap.IsNull ? "STAND-IN" : "the bake's")}");
    }

    /// <summary>Rewind the frame's uniform arena, and with it every memo of an offset in it: the pass block, the
    /// engine block and each program's loose block, which the generation on <see cref="VkProg.LooseGen"/> retires.</summary>
    private static void VkArenaRewind()
    {
        _ = _vkc.ArenaHead;
        RustHost.cxrs_alloy_arena_rewind(_vkc.ArenaKey);
    }

    /// <summary>What was staged from <paramref name="arena0"/> on is never uploaded -- its pass was given up, or Rust did not
    /// record it: the pass and engine blocks among it are staged again by their next reader.</summary>
    private static void VkArenaAbandon(int arena0) => RustHost.cxrs_alloy_arena_abandon(_vkc.ArenaKey, arena0);

    /// <summary>A pass sits this frame out: what it staged from <paramref name="arena0"/> on is given up, and Rust says once an
    /// episode whether the arena was full or the block refused. True: the frame goes on without it.</summary>
    private static bool VkSitsOut(VkSit pass, int arena0)
    {
        VkWorldAbandon(arena0);
        RustHost.cxrs_alloy_arena_sits(_vkc.ArenaKey, pass);
        return true;
    }

    /// <summary>Records the upload of everything staged since <paramref name="arena0"/>, ahead of the pass that reads it.</summary>
    private static void VkArenaUpload(CommandList cl, int arena0)
    {
        RustAlloyArenaHead* a = _vkc.ArenaHead;
        int len = Math.Min((a->Used - arena0 + 3) & ~3, a->Cap - arena0);
        if (len > 0) cl.UpdateBuffer(a->Buffer, arena0, a->Bytes.Slice(arena0, len));
    }

    /// <summary>Append <paramref name="bytes"/> to the frame's arena at the device's alignment; its offset, or -1 (said)
    /// when full. One call: for a block no fill in Rust makes, the lightmap bake's own pass block and the checks'.</summary>
    private static int VkArena(ReadOnlySpan<byte> bytes)
    {
        _ = _vkc.ArenaHead;
        fixed (byte* p = bytes) return RustHost.cxrs_alloy_arena_stage(_vkc.ArenaKey, p, (nuint)bytes.Length);
    }

    /// <summary>The pass block <see cref="StagePass"/> staged, in the arena with the probe as Vulkan has it (0 mips for none):
    /// copied the first time a block is asked for, and the same offset for every bind that reuses it. A list on another
    /// queue takes its own through <see cref="VkDispatch"/>'s <c>since</c>.</summary>
    private static int VkArenaPass()
    {
        ReadOnlySpan<byte> block = PassStaged;
        if (block.IsEmpty) return -1;
        RustAlloyArenaHead* a = _vkc.ArenaHead;
        float mips = VkProbeMips;
        if (a->PassAt >= 0 && a->PassStamp == _ps.Stamp && a->PassMips == mips) return a->PassAt;
        fixed (byte* p = block)
            return RustHost.cxrs_alloy_arena_pass(_vkc.ArenaKey, p, (nuint)block.Length, _ps.Stamp, mips, 0);
    }

    /// <summary>A snap frame's Vulkan half, after the frame's submit: the finished scene colour beside the set.</summary>
    internal static void VkFrameTap(VkBackend vk)
    {
        VkColourState s = _vkc;
        FrameTap.TakeVk(vk, s.Hdr, s.W, s.H);
    }

    // The kinds a binding plan names a resource by, numbered as cx_alloy::colour::plan has them: the indices of
    // RustAlloyFrameBinds, which this half fills because the images and buffers are its passes' own.
    private enum VkUboKind : byte { Zero, Loose, Pass, Engine, ProbeSh, Impulses, Fluid, Sky }
    private enum VkSsboKind : byte { Zero, Lights, ClusterCount, ClusterIdx, Movers, Content, Draw, DrawIdx, Bones, TexH, Plt, Chart }
    private enum VkStandInKind : byte { Tex2D, TexU2D, Tex2DArray, Depth2DArrayShadow, TexCube, DepthCubeArray, DepthCubeArrayShadow, Tex3D }
    private enum VkSampledKind : byte
    {
        StandIn, TexUnit, TexUnitNoise, Diffuse, PltPal, Probe,
        SunShadow, SunDynShadow, LocalShadow, LocalDynShadow,
        LightRec, LightVol, Ssao, SceneDepth, VFogVol, SkyMap, OitDepthOrCoverEsm,
        WaterFbColor, WaterFbDepth, WaterNoise, WaterEnvMap, FluidSim, FluidOceanC0, FluidOceanC0N, FluidOceanC1, FluidEnv, FluidObstacle, FluidHull, FluidFlowMap, FluidFlowField, FluidVel, FluidGroundWet, FluidWaterDep, WxStand, CustomName,
    }

    /// <summary>Sampled entry <paramref name="e"/>'s binding in a set that is still resolved here (the fluid's solver):
    /// the frame's image of its kind, or the map it names, else the stand-in of its type. <paramref name="declared"/> are its
    /// stage's declarations.</summary>
    private static ImageBinding VkSampled(in RustAlloyPlanEntry e, VkOpaque[] declared, VkColourState s)
    {
        var kind = (VkSampledKind)e.Kind;
        if (!(kind == VkSampledKind.CustomName ? VkNamedImage(declared[e.Decl].Name, e.Binding, out ImageBinding b) : VkFrameImage(kind, e.Binding, s, out b)))
            return VkStandInOf((VkStandInKind)e.StandIn, e.Binding, s);
        bool compared = (e.Flags & RustAlloyPlanEntry.Shadow) != 0
            && kind is (VkSampledKind.SunShadow or VkSampledKind.SunDynShadow or VkSampledKind.LocalShadow or VkSampledKind.LocalDynShadow);
        return compared ? new ImageBinding(e.Binding, b.Image, s.Shadow) : b;
    }

    /// <summary>The frame's image of <paramref name="kind"/> on binding <paramref name="slot"/>, a shadow map under the raw
    /// sampler: false (and <paramref name="b"/> default) when it is not live, or the kind is each draw's own. Rust
    /// (<c>cx_alloy::colour::plan</c>) takes the stand-in itself.</summary>
    private static bool VkFrameImage(VkSampledKind kind, uint slot, VkColourState s, out ImageBinding b)
    {
        switch (kind)
        {
            case VkSampledKind.TexUnitNoise:
                int noise = FrameSnapshot.Noise;
                if (noise != 0 && VkTextures.Image(noise) is { IsNull: false } grain) return VkHit(out b, new ImageBinding(slot, grain, VkTextures.SamplerId(noise)));
                break;
            case VkSampledKind.PltPal:
                if (!s.Palette.Image.IsNull) return VkHit(out b, new ImageBinding(slot, s.Palette.Image));
                break;
            case VkSampledKind.Probe:
                if (VkProbeLive) return VkHit(out b, new ImageBinding(slot, _vkProbe.Tex, _vkProbe.Trilinear));
                break;
            case VkSampledKind.SunShadow:
                if (CasterPass.VkCascadeMap is { IsNull: false } sun)
                    return VkHit(out b, new ImageBinding(slot, sun, s.Raw));
                break;
            case VkSampledKind.SunDynShadow:
                if (CasterPass.VkSunDynMap is { IsNull: false } sunDyn)
                    return VkHit(out b, new ImageBinding(slot, sunDyn, s.Raw));
                break;
            case VkSampledKind.LocalShadow:
                if (CasterPass.VkCubeMap is { IsNull: false } cube)
                    return VkHit(out b, new ImageBinding(slot, cube, s.Raw));
                break;
            case VkSampledKind.LocalDynShadow:
                if (CasterPass.VkCubeDynMap is { IsNull: false } cubeDyn)
                    return VkHit(out b, new ImageBinding(slot, cubeDyn, s.Raw));
                break;
            case VkSampledKind.LightRec:
                if (s.LightRec && !_vkdef.LightRec.IsNull) return VkHit(out b, new ImageBinding(slot, _vkdef.LightRec));
                break;
            case VkSampledKind.LightVol:
                if (_vkLightVol.FrameMap.W > 0f && !_vkLightVol.Image.IsNull) return VkHit(out b, new ImageBinding(slot, _vkLightVol.Image, s.Linear));
                break;
            case VkSampledKind.Ssao:
                if (SsaoPassVk.Live) return VkHit(out b, new ImageBinding(slot, SsaoPassVk.Visibility));
                break;
            case VkSampledKind.SceneDepth:
                if (!VkDecalDepth.IsNull) return VkHit(out b, new ImageBinding(slot, VkDecalDepth));
                if (s.Snapshot.Filled) return VkHit(out b, new ImageBinding(slot, s.DepthRead));
                break;
            case VkSampledKind.VFogVol:
                if (!VkFogVolume.IsNull) return VkHit(out b, new ImageBinding(slot, VkFogVolume, s.Linear));
                break;
            case VkSampledKind.SkyMap:
                if (!VkSkyMap.IsNull) return VkHit(out b, new ImageBinding(slot, VkSkyMap, s.Linear));
                break;
            case VkSampledKind.OitDepthOrCoverEsm:
                if (s.Oit && !_vkOit.FrontDepth.IsNull) return VkHit(out b, new ImageBinding(slot, _vkOit.FrontDepth, s.Raw));
                if (VkWxSampled("uCoverEsm", out ImageId esm, out SamplerId esms)) return VkHit(out b, new ImageBinding(slot, esm, esms));
                break;
            case VkSampledKind.WaterFbColor:
                if (_vkGlass.Ready && !_vkGlass.Col.IsNull) return VkHit(out b, new ImageBinding(slot, _vkGlass.Col, _vkGlass.Snap));
                if (_vkWater.Ready && !_vkWater.Col.IsNull) return VkHit(out b, new ImageBinding(slot, _vkWater.Col, _vkWater.Snap));
                break;
            case VkSampledKind.WaterFbDepth:
                // Vulkan 1.3 does not guarantee VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT on D32F, and
                // linear filtering of non-linear depth smears silhouette edges in GetDepth/GetNormalVector.
                if (_vkWater.Ready && !_vkWater.Dep.IsNull) return VkHit(out b, new ImageBinding(slot, _vkWater.Dep, s.Raw));
                if (!VkDecalDepth.IsNull) return VkHit(out b, new ImageBinding(slot, VkDecalDepth, s.Raw));
                if (!_capturing && s.Snapshot.Filled) return VkHit(out b, new ImageBinding(slot, s.DepthRead, s.Raw));
                break;
            case VkSampledKind.WaterNoise:
                if (_vkWater.Ready && VkTextures.Image(FrameSnapshot.Noise) is { IsNull: false } wn)
                    return VkHit(out b, new ImageBinding(slot, wn, _vkWater.Noise));
                break;
            case VkSampledKind.WaterEnvMap:
                if (_vkWater.Ready && _vkWater.EnvLive && VkTextures.Image(AlloyEnvMap.Tid()) is { IsNull: false } we)
                    return VkHit(out b, new ImageBinding(slot, we, _vkWater.Snap));
                break;
            case VkSampledKind.FluidSim:
                if (VkFluidSampleSim() is { IsNull: false } flSim)
                    return VkHit(out b, new ImageBinding(slot, flSim, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidOceanC0:
                if (VkFluidSampleOceanC0() is { IsNull: false } flC0)
                    return VkHit(out b, new ImageBinding(slot, flC0, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidOceanC0N:
                if (VkFluidSampleOceanC0N() is { IsNull: false } flC0N)
                    return VkHit(out b, new ImageBinding(slot, flC0N, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidOceanC1:
                if (VkFluidSampleOceanC1() is { IsNull: false } flC1)
                    return VkHit(out b, new ImageBinding(slot, flC1, !_vkFluid.LinearRepeat.IsNull ? _vkFluid.LinearRepeat : s.Linear));
                break;
            case VkSampledKind.FluidEnv:
                if (FluidWater.Active && VkWaterTex("uEnvMap") is { IsNull: false } fle)
                    return VkHit(out b, new ImageBinding(slot, fle, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidObstacle:
                if (VkFluidSampleObstacle() is { IsNull: false } flObs)
                    return VkHit(out b, new ImageBinding(slot, flObs, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidHull:
                if (VkFluidSampleHull() is { IsNull: false } flHull)
                    return VkHit(out b, new ImageBinding(slot, flHull, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidFlowField:
                if (VkFluidSampleFlowField() is { IsNull: false } flField)
                    return VkHit(out b, new ImageBinding(slot, flField, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidVel:
                if (VkFluidSampleVel() is { IsNull: false } flVel)
                    return VkHit(out b, new ImageBinding(slot, flVel, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidGroundWet:
                if (VkFluidSampleGroundWet() is { IsNull: false } flGwet)
                    return VkHit(out b, new ImageBinding(slot, flGwet, !_vkFluid.LinearClamp.IsNull ? _vkFluid.LinearClamp : s.Linear));
                break;
            case VkSampledKind.FluidWaterDep:
                if (FluidWater.Active && !_vkFluid.WaterDep.IsNull)
                    return VkHit(out b, new ImageBinding(slot, _vkFluid.WaterDep, s.Raw));
                break;
            case VkSampledKind.WxStand:
                if (!s.G3.IsNull && s.G3Written) return VkHit(out b, new ImageBinding(slot, s.G3, s.Raw));
                break;
        }
        b = default;
        return false;
    }

    /// <summary>The image a declaration takes by a name Rust has no table of, on binding <paramref name="slot"/>: a page of the
    /// lightmap or a map of the weather's. False when neither has it.</summary>
    private static bool VkNamedImage(string name, uint slot, out ImageBinding b)
    {
        if (LightmapBake.VkPage(name, out SamplerId lms) is { IsNull: false } lm) return VkHit(out b, new ImageBinding(slot, lm, lms));
        if (VkWxSampled(name, out ImageId wx, out SamplerId wxs)) return VkHit(out b, new ImageBinding(slot, wx, wxs));
        b = default;
        return false;
    }

    private static bool VkHit(out ImageBinding b, ImageBinding v)
    {
        b = v;
        return true;
    }

    /// <summary>The stand-in of a sampler's type, which reads as zero.</summary>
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
    /// blend-mode indices): asked of the workers, which build it while the game goes on. Rust's record finds the same one.</summary>
    private static WorldPipe VkPipeline(VkProg p, int fmt, VkTargets targets, int blend)
    {
        int samples = targets == VkTargets.Cover ? _vkCover.Samples : 1;
        long key = fmt | (long)targets << 4 | (long)blend << 10 | (long)samples << 24;
        if (p.Pipes.TryGetValue(key, out PipelineId id)) return id.IsNull ? WorldPipe.Refused : WorldPipe.Made;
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
            OitPass.FoliageAttachments(ref d, p.Id == ProgId.LitOitFoliage);
        }
        // a probe face: alpha is the lit stage's 1 / distance, which every other stage leaves at the clear's "far"
        else if (targets == VkTargets.Probe)
        {
            d.Targets.ColorCount = 1;
            d.Targets.Colors[0] = Format.Rgba16F;
            d.Blend[0] = new AttachmentBlend(Masked: p.Id == ProgId.Lit ? ColorMask.None : ColorMask.A);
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
            if (g3) d.Targets.Colors[GbufFirst + 3] = Format.R32Ui;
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
        VkStatus at = s.Dev!.CreatePipelineAsync(in d, out id);
        if (at.AskAgain()) return at == VkStatus.Later ? WorldPipe.Later : WorldPipe.Building;
        p.Pipes[key] = id;
        return id.IsNull ? WorldPipe.Refused : WorldPipe.Made;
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
        if (s.Progs[(int)ProgId.Depth] is null) return;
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
                Array.Resize(ref w.CoverOff, cap);
                Array.Resize(ref w.CoverBase, cap);
            }
            w.CoverSlotList[n] = slot;
            w.CoverFmt[n] = (byte)fmt;
            w.CoverCount[n] = idxCount;
            w.CoverOff[n] = off;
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
            w.CoverOrderOff = new nint[cap];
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
            w.CoverOrderOff[dst] = w.CoverOff[i];
            w.CoverOrderBase[dst] = w.CoverBase[i];
        }
        VkWaterCoverRecord(vk, cl, w, fmtCount, n, cascades, layer, size, in coverVp);
    }

    /// <summary>The dirty list cannot take <paramref name="n"/> more slots, so the whole table goes instead.</summary>
    internal static bool DirtyFull(int used, int n, int cap) => used + n > cap;
}
