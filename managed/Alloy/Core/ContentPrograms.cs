using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Which of a content pair's seven programs a draw binds (<see cref="ContentPrograms"/>).</summary>
internal enum ContentVariant : byte { Forward, Deferred, Depth, Caster, CasterLayer, Decal, DeferredNoSun }

/// <summary>
/// The CONTENT pairs: every <c>customShaderVS</c>/<c>customShaderFS</c> pair a <c>.mtr</c> names, keyed as the engine's
/// cache keys them, each with programs spliced from the lit stages with its halves translated (<see cref="ContentStage"/>):
/// forward, deferred (with the sun inline and without), a ground-decal writer, and -- for a pair placing or cutting its own
/// depth -- depth and caster twins. Rust reads and compiles them (<c>cx_alloy::programs::content</c>), in the background from
/// the frame a batch first asks; until then the parts draw plain. The game's thread, but for <see cref="Register"/>.
/// </summary>
internal static unsafe class ContentPrograms
{
    /// <summary>What a variant's program slot holds: the pair carries it, and <see cref="Ask"/> compiles it.</summary>
    private const uint VkReady = uint.MaxValue;

    /// <summary>One pair's programs and uniform locations in this context, and what its translation said.</summary>
    private sealed class ProgramSet
    {
        public uint Fwd, Def, Depth, Cast, CastLayer;
    }

    /// <summary>One content pair: its names, its programs, and the facts its build read off the translation.</summary>
    private sealed class Stage
    {
        public string Vs = "", Fs = "";
        /// <summary>What each half runs as: the native stage (<c>cx_</c> + the half, <see cref="StageResources"/>) where
        /// the chain has one, else the half itself -- and the native stage's id, -1 for a half hosted plainly.</summary>
        public string HostVs = "", HostFs = "";
        public int NatVs = -1, NatFs = -1;
        public ProgramSet P = new();
        /// <summary>A batch asked for the pair and its programs are not built: the next frame starts them.</summary>
        public bool Wanted;
        /// <summary>A <c>sample_framebuffer 2</c> water-class recipe asked for this pair.</summary>
        public bool WaterWanted;
        /// <summary>A lit blended material uses this pair; if it alters alpha (e.g. <c>fs_plt_hair</c>), its lean
        /// <see cref="ContentVariant.Forward"/> program draws the soft <c>&lt; 0.99</c> fringe.</summary>
        public bool BlendWanted;
        /// <summary>A lit alpha-to-coverage cutout material (<c>NWN_ALPHA_MODE 2</c>) uses this pair; the multisample
        /// coverage pass has no G-buffer, so even deferred-capable pairs run <see cref="ContentVariant.Forward"/> there.</summary>
        public bool CoverWanted;
        /// <summary>The pair as Rust read it (<see cref="RustHost.ContentRead"/>), its texts kept there; null before the read.
        /// This stage's to drop.</summary>
        public ContentPair? Pair;
        /// <summary>The pair could not translate or build against this module. A fact about the source, kept until the
        /// module changes.</summary>
        public bool Failed;
        /// <summary>Both halves add nothing to their stock counterparts: the pair IS the plain lit path, and no program
        /// is built for it.</summary>
        public bool Plain;
        public bool Cuts, Moves, WritesDepth, ReadsPlt, ForwardOnly, NoKeyhole, SetsAlpha;
        /// <summary>The fragment half hands back a surface and an alpha alone: nothing it does after its lighting call
        /// lights, adds to or replaces the colour, so <see cref="DecalLayer"/> can take what it made.</summary>
        public bool SurfaceOnly;
        /// <summary>The kinds of layer the fragment half may set for the pixel's own, which the G-buffer then carries (<c>cx_gbuf</c>'s
        /// G3).</summary>
        public SurfaceKind Kinds;
        /// <summary>Is the vertex half known to add nothing to stock -- off the feed's text at registration, then the
        /// chain's at the build? A pair not known so may move its vertices, so its parts never frustum-cull.</summary>
        public bool VsStock;
        public ContentStage.Param[] Params = [];
        /// <summary>Bumped at every build: a content-table row filled against an older layout fills again.</summary>
        public int Epoch;
        /// <summary><see cref="ReadFacts"/> has read the halves with no program behind them.</summary>
        public bool FactsRead;
    }

    private const int InitialContent = 128;

    /// <summary>The registry: ids live for the session (a recipe holds one), programs for the context and module.</summary>
    private sealed class RegistryState
    {
        public Stage?[] ById = new Stage?[InitialContent];
        public readonly Dictionary<string, int> ByName = new(StringComparer.OrdinalIgnoreCase);
        public int Count;
        public int SettledSerial;
        public long Spilled, StockPairs;
        /// <summary>A pair read this session sets layers per pixel: what a frame asks before it looks at its batches.</summary>
        public bool AnyKinds;
        public ExtenderLog? Log;
    }

    private static RegistryState _reg = new();
    /// <summary>Over the name table: recipes are interned on the scene feed's workers.</summary>
    private static readonly object _lock = new();

    internal static int Count => System.Threading.Volatile.Read(ref _reg.Count);
    internal static int FeatureCount => (int)ShaderFeature.Content0 + Count;
    internal static int SettledSerial => System.Threading.Volatile.Read(ref _reg.SettledSerial);

    private static void NoteSettled() => System.Threading.Interlocked.Increment(ref _reg.SettledSerial);

    internal static void Attach(ExtenderLog log) => _reg.Log = log;

    /// <summary>The feature id <paramref name="mtr"/>'s content pair runs under, or 0: no pair (the engine builds a content
    /// program only when the material names both halves), or a pair whose halves both add nothing to stock -- read off
    /// the texts the material feed already holds; a pair whose texts it does not hold yet takes an id, and its build
    /// finds out.</summary>
    internal static int Register(Db.MtrDef? mtr)
    {
        if (mtr == null || mtr.ShaderVs.Length == 0 || mtr.ShaderFs.Length == 0) return 0;
        string vs = mtr.ShaderVs, fs = mtr.ShaderFs;
        string key = vs + "\n" + fs;
        lock (_lock)
        {
            RegistryState s = _reg;
            if (s.ByName.TryGetValue(key, out int have)) return have;
            string? vsText = MtrFeed.ShaderText(vs), fsText = MtrFeed.ShaderText(fs);
            bool vsStock = Stock(vsText, false);
            if (StockPair(vs, fs, vsText, fsText))
            {
                s.ByName[key] = 0;
                s.StockPairs++;
                return 0;
            }
            if (s.Count >= ShaderFeatures.MaxContent)
            {
                if (s.Spilled++ == 0)
                    s.Log?.Always($"ContentPrograms: {ShaderFeatures.MaxContent} content pairs is the session's whole id range -- "
                                + $"\"{vs}\"/\"{fs}\" and any later one draw the plain lit path");
                return 0;
            }
            if (s.Count >= s.ById.Length)
            {
                var grown = new Stage?[RustHost.P17AcContentGrowCap(s.ById.Length, ShaderFeatures.MaxContent)];
                Array.Copy(s.ById, grown, s.Count);
                System.Threading.Volatile.Write(ref s.ById, grown);
            }
            int idx = s.Count;
            int feat = (int)ShaderFeature.Content0 + idx;
            s.ById[idx] = new Stage { Vs = vs, Fs = fs, VsStock = vsStock };
            System.Threading.Volatile.Write(ref s.Count, idx + 1);
            s.ByName[key] = feat;
            return feat;
        }
    }

    /// <summary>Do both halves of pair <paramref name="vs"/>/<paramref name="fs"/> add nothing to their stock
    /// counterparts, so the pair IS the plain path and no program is built for it? The ONE verdict, asked by the
    /// world's programs and by a GUI key's build. Over each half's OWN text, which is what
    /// <see cref="ContentStage.StockShaped"/> judges; a half the chain has not answered for is not stock.</summary>
    internal static bool StockPair(string vs, string fs, string? vsText, string? fsText)
        => RustHost.P17AcIsStockPair(
            MtrFeed.ShaderText(StageResources.Prefix + vs) != null,
            MtrFeed.ShaderText(StageResources.Prefix + fs) != null,
            vsText, fsText);

    private static bool Stock(string? text, bool fragment) => text != null && ContentStage.StockShaped(text, fragment);

    private static Stage? Of(int feat)
    {
        RegistryState r = _reg;
        int count = System.Threading.Volatile.Read(ref r.Count);
        Stage?[] byId = System.Threading.Volatile.Read(ref r.ById);
        int i = RustHost.P17AcContentSlotOfFeat(feat, (int)ShaderFeature.Content0, ShaderFeatures.MaxContent, count, byId.Length);
        return i >= 0 ? byId[i] : null;
    }

    private static RustP17AcPairVerdict VerdictOf(int feat)
    {
        Stage? s = Of(feat);
        var flags = s == null ? default : new RustP17AcPairFlags
        {
            Exists = 1,
            Failed = s.Failed ? (byte)1 : (byte)0,
            Plain = s.Plain ? (byte)1 : (byte)0,
            VsStock = s.VsStock ? (byte)1 : (byte)0,
            Cuts = s.Cuts ? (byte)1 : (byte)0,
            SetsAlpha = s.SetsAlpha ? (byte)1 : (byte)0,
            Moves = s.Moves ? (byte)1 : (byte)0,
            WritesDepth = s.WritesDepth ? (byte)1 : (byte)0,
            WaterWanted = s.WaterWanted ? (byte)1 : (byte)0,
            BlendWanted = s.BlendWanted ? (byte)1 : (byte)0,
            ReadsPlt = s.ReadsPlt ? (byte)1 : (byte)0,
            NoKeyhole = s.NoKeyhole ? (byte)1 : (byte)0,
            FactsRead = s.FactsRead ? (byte)1 : (byte)0,
            CoverWanted = s.CoverWanted ? (byte)1 : (byte)0,
            SurfaceOnly = s.SurfaceOnly ? (byte)1 : (byte)0,
            Fwd = s.P.Fwd,
            Def = s.P.Def,
        };
        return RustHost.P17AcContentPairVerdict(in flags);
    }

    /// <summary>Is this pair's forward program built and its body running? Render thread. Asking is what queues the
    /// build: a pair nothing draws never compiles, and one asked for here is owed to the screen.</summary>
    internal static bool AskReady(int feat)
    {
        Stage? s = Of(feat);
        if (s == null || s.Failed || s.Plain) return false;
        // Staged ahead of the frame's head, so a native half's passes run before its parts draw.
        StageResources.Use(s.NatVs);
        StageResources.Use(s.NatFs);
        if ((s.NatVs >= 0 && !StageResources.Live(s.NatVs)) || (s.NatFs >= 0 && !StageResources.Live(s.NatFs)))
            Renew(s, "a native half stood down");
        if (s.P.Fwd != 0) return true;
        s.Wanted = true;
        LoadProgress.BuildWaits(s.Fs);
        return false;
    }

    /// <summary>What the pairs' shaders make of a part, a byte to a feature, as they stand now: whoever draws one asks for it
    /// (<see cref="AskReady"/>). Render thread; one pass's at a time.</summary>
    internal static RouteTable.Traits* PairTraits(out int features)
    {
        features = FeatureCount;
        for (int feat = (int)ShaderFeature.Content0; feat < features; feat++)
        {
            var traits = RouteTable.Traits.None;
            if (Of(feat) is { P.Fwd: not 0 } s)
            {
                if (s.NoKeyhole) traits |= RouteTable.Traits.Whole;
                bool runs = !s.Failed && !s.Plain && (s.NatVs < 0 || StageResources.Live(s.NatVs)) && (s.NatFs < 0 || StageResources.Live(s.NatFs));
                if (runs && MayAlterAlpha(feat)) traits |= RouteTable.Traits.Alpha;
            }
            _traits[feat] = traits;
        }
        return StageTable.Place(_traits);
    }
    private static readonly RouteTable.Traits[] _traits = StageTable.Pinned<RouteTable.Traits>((int)ShaderFeature.Content0 + ShaderFeatures.MaxContent);

    /// <summary>What the pairs' shaders make of a shadow caster, a byte to a feature, as they stand now. Both caster twins exist together; Vulkan
    /// dispatches the layered variant. Render thread.</summary>
    internal static CasterTable.Traits* CasterTraits(out int features)
    {
        features = FeatureCount;
        for (int feat = (int)ShaderFeature.Content0; feat < features; feat++)
        {
            var traits = CasterTable.Traits.None;
            if (Cuts(feat)) traits |= CasterTable.Traits.Cuts;
            if (SetsAlpha(feat)) traits |= CasterTable.Traits.Alpha;
            if (Of(feat) is { P: { Cast: not 0, CastLayer: not 0 } } && VerdictOf(feat) is { OwnDepth: not 0 } v)
            {
                bool deferred = v.HasDeferred != 0;
                if (deferred || v.IsForwardOnly != 0) traits |= CasterTable.Traits.Casts;
                if (deferred || (traits & (CasterTable.Traits.Cuts | CasterTable.Traits.Alpha)) != 0) traits |= CasterTable.Traits.CastsBlended;
            }
            _casterTraits[feat] = traits;
        }
        return StageTable.Place(_casterTraits);
    }
    private static readonly CasterTable.Traits[] _casterTraits = StageTable.Pinned<CasterTable.Traits>((int)ShaderFeature.Content0 + ShaderFeatures.MaxContent);

    /// <summary>Queue this pair's build without asking to draw it, so it compiles behind a load screen rather
    /// than at the frame a batch first wants it.</summary>
    internal static void Want(int feat)
    {
        if (Of(feat) is { Failed: false, Plain: false, P.Fwd: 0 } s) s.Wanted = true;
    }

    /// <summary>Mark this pair as requested by a <c>sample_framebuffer 2</c> water-class material and queue its build
    /// (and, if already settled on Vulkan, its forward water-pass SPIR-V compilation).</summary>
    internal static void WantWater(int feat)
    {
        if (Of(feat) is not { Failed: false, Plain: false } s) return;
        s.WaterWanted = true;
        if (s.P.Fwd == 0) s.Wanted = true;
        else if (Renderer.OnVulkan) Queue(feat, ContentVariant.Forward);
    }

    /// <summary>True when a <c>sample_framebuffer 2</c> water-class material requested this pair.</summary>
    internal static bool IsWaterWanted(int feat) => Of(feat) is { WaterWanted: true };

    /// <summary>Mark this pair as used by a lit blended material; if the settled pair alters alpha (e.g.
    /// <c>fs_plt_hair</c>, deferred-capable or forward-only), queue its lean forward SPIR-V compilation.</summary>
    internal static void WantBlended(int feat)
    {
        if (Of(feat) is not { Failed: false, Plain: false } s) return;
        bool was = s.BlendWanted;
        s.BlendWanted = true;
        if (!was && s.P.Fwd != 0 && (s.Cuts || s.SetsAlpha) && Renderer.OnVulkan)
            Queue(feat, ContentVariant.Forward);
    }

    /// <summary>Mark this pair as used by a lit alpha-to-coverage cutout material (<c>NWN_ALPHA_MODE 2</c>);
    /// queue its lean <see cref="ContentVariant.Forward"/> SPIR-V compilation when settled on Vulkan.</summary>
    internal static void WantCoverage(int feat)
    {
        if (Of(feat) is not { Failed: false, Plain: false } s) return;
        bool was = s.CoverWanted;
        s.CoverWanted = true;
        if (!was && s.P.Fwd != 0 && Renderer.OnVulkan)
            Queue(feat, ContentVariant.Forward);
    }

    /// <summary>True when a lit alpha-to-coverage cutout material requested this pair.</summary>
    internal static bool IsCoverageWanted(int feat) => Of(feat) is { CoverWanted: true };

    /// <summary>True when this pair needs its lean <see cref="ContentVariant.Forward"/> program on Vulkan: a
    /// <c>sample_framebuffer 2</c> water-pass effect, an alpha-to-coverage cutout pair, a forward-only pair
    /// (no deferred twin), or a blended alpha-altering shader.</summary>
    internal static bool IsForwardWanted(int feat) => VerdictOf(feat).IsForwardWanted != 0;

    /// <summary>Read the pair's halves into the lit stages, with their facts. False when it builds nothing: the plain path, or
    /// (logged, the stage failed) refused.</summary>
    private static bool ReadHalves(int feat, Stage s)
    {
        s.Wanted = false;
        if (s.FactsRead && s.Pair != null) return true;
        s.HostVs = Host(s.Vs, out s.NatVs);
        s.HostFs = Host(s.Fs, out s.NatFs);
        DropPair(s);
        if (RustHost.ContentRead(feat, new PairNames(s.HostVs, s.HostFs, s.NatVs >= 0, s.NatFs >= 0), out string? refused) is not { } pair)
        {
            if (refused != null) { Fail(s, refused); return false; }
            s.VsStock = s.Plain = true;
            NoteSettled();
            _reg.Log?.Info($"{What(s)}: adds nothing to the stock pair -- Alloy's own lit stage is its shading");
            return false;
        }
        (ContentStage.Result? v, ContentStage.Result? f) = (pair.Vertex, pair.Fragment);
        s.Pair = pair;
        s.VsStock = v == null;
        s.Moves = v != null;
        s.Cuts = f?.Cuts ?? false;
        s.WritesDepth = f?.WritesDepth ?? false;
        s.SetsAlpha = f?.SetsAlpha ?? false;
        s.ReadsPlt = (f?.ReadsPlt ?? false) || (v?.ReadsPlt ?? false);
        s.ForwardOnly = f?.ForwardOnly ?? false;
        s.NoKeyhole = f?.NoKeyhole ?? false;
        s.SurfaceOnly = f == null || (!f.Post || f.AlphaPost) && !f.PastSurface && !f.ReadsLights;
        s.Kinds = f?.Kinds ?? SurfaceKind.None;
        _reg.AnyKinds |= s.Kinds != 0;
        s.Params = f?.Params ?? v!.Params;
        s.FactsRead = true;
        return true;
    }

    private static void DropPair(Stage s)
    {
        if (s.Pair != null) RustHost.ContentDrop(s.Pair.Handle);
        s.Pair = null;
    }

    /// <summary>Has this pair's halves been read, so its lanes are known? Asks for them now where no batch has: a GUI
    /// part may be the pair's first draw, with no world frame coming. Its programs stay unbuilt; the build that follows
    /// starts a new epoch. False when the pair has no lanes to offer: refused, or the plain path.</summary>
    internal static bool ReadFacts(int feat)
    {
        if (Of(feat) is not { Failed: false, Plain: false } s) return false;
        if (s.P.Fwd != 0 || s.FactsRead) return true;
        bool wanted = s.Wanted;
        if (!ReadHalves(feat, s)) return false;
        s.Wanted = wanted;
        s.Epoch = RustHost.P17AcEpochBump(s.Epoch);
        return true;
    }

    /// <summary>Has this pair's build happened -- its programs are up, or it is the plain path, or it was refused?
    /// Until then its pipeline keys are not knowable: the twins come off its translation.</summary>
    internal static bool Settled(int feat) => VerdictOf(feat).Settled != 0;

    /// <summary>Has this content pair settled onto the plain stock path (both halves stock-shaped, or refused/failed
    /// to build for this module)? Non-content ids also read plain; an unsettled or running pair reads false.</summary>
    internal static bool IsPlain(int feat) => VerdictOf(feat).IsPlain != 0;

    /// <summary>Non-zero when the pair carries variant <paramref name="v"/>, one of seven.</summary>
    internal static uint ProgramOf(int feat, ContentVariant v)
    {
        if (Of(feat) is not { } s) return 0;
        return v switch
        {
            ContentVariant.Forward => s.P.Fwd,
            ContentVariant.Deferred or ContentVariant.DeferredNoSun => s.P.Def,
            ContentVariant.Depth => s.P.Depth,
            ContentVariant.Caster => s.P.Cast,
            ContentVariant.Decal => WritesDecal(feat) ? s.P.Fwd : 0,
            _ => s.P.CastLayer,
        };
    }

    /// <summary>Asks for the pair's <paramref name="v"/> program, which a worker compiles from the first ask on: how far it is, and
    /// once ready with a <paramref name="vk"/> its handle, the caller's to free. <see cref="ContentPoll.Unasked"/> for a variant
    /// the pair does not carry. <see cref="ContentVariant.Forward"/> compiles with the lean blended-lit defines (single-tap sun
    /// shadow, no hot-light raymarch or water-film loop) for <c>sample_framebuffer 2</c> water-pass effects, forward-only
    /// opaque/cutout pairs, and alpha-altering blended pairs.</summary>
    internal static ContentPoll Ask(VkBackend? vk, int feat, ContentVariant v, out ulong handle, out string why)
    {
        (handle, why) = (0, "");
        if (Of(feat) is not { Pair: { } pair } s || ProgramOf(feat, v) == 0) return ContentPoll.Unasked;
        // the images are read when it is queued: a batch asks every frame until the worker is done
        ContentPoll at = SlotPrograms.Content(vk, pair.Handle, v, "", peek: true, out handle, out why);
        return at != ContentPoll.Unasked ? at
             : SlotPrograms.Content(vk, pair.Handle, v, StageResources.VkImageList(s.NatVs, s.NatFs), peek: false, out handle, out why);
    }

    /// <summary>Is the pair's <paramref name="v"/> program on its way? Queues nothing. An ask goes with the pair it was made of: once the pair
    /// is dropped, by a change of module or content, a reload or <see cref="Renew"/>, nobody compiles for it, and a pair that nothing draws
    /// again is never built again.</summary>
    internal static bool Compiling(int feat, ContentVariant v)
        => Of(feat) is { Pair: { } pair } && SlotPrograms.Content(null, pair.Handle, v, "", peek: true, out _, out _) == ContentPoll.Waiting;

    /// <summary>Has the pair's <paramref name="v"/> program compiled ahead of its first draw.</summary>
    private static void Queue(int feat, ContentVariant v) => Ask(null, feat, v, out _, out _);

    /// <summary>The native stages pair <paramref name="feat"/>'s halves run as, -1 for a half that runs plainly.</summary>
    internal static (int Vs, int Fs) NativeStages(int feat) => Of(feat) is { } s ? (s.NatVs, s.NatFs) : (-1, -1);

    /// <summary>Does this pair's fragment half make its own coverage (its own discard, a written alpha, or an alpha the
    /// stock setup does not cut on)? Only once it runs: before that its parts take Alloy's cut like any other.</summary>
    internal static bool Cuts(int feat) => Of(feat) is { P.Fwd: not 0, Cuts: true };

    /// <summary>Does this pair's fragment half set the fragment's alpha after its lighting call, as a stage that means
    /// the engine to blend it does? Only once it runs, as <see cref="Cuts"/>; the build's edge re-asks the recipes.</summary>
    internal static bool SetsAlpha(int feat) => Of(feat) is { P.Fwd: not 0, SetsAlpha: true };


    /// <summary>May this pair move its vertices -- a vertex half not known to be stock? Asked when a record's cull sphere
    /// is written, which may be before the pair builds: such a part is never frustum-culled, as a posed skin is not.</summary>
    internal static bool MayMove(int feat) => VerdictOf(feat).MayMove != 0;

    /// <summary>May this pair's fragment half alter coverage or alpha -- either not yet settled, or running
    /// with <see cref="Stage.Cuts"/> or <see cref="Stage.SetsAlpha"/>? Used by <see cref="AlloyRenderer.DbDecal"/>
    /// so a content pair that computes alpha or discards in its own fragment half never takes the plain decal writer.</summary>
    internal static bool MayAlterAlpha(int feat) => VerdictOf(feat).MayAlterAlpha != 0;

    /// <summary>May this pair's own body write <see cref="DecalLayer"/> (<see cref="ContentVariant.Decal"/>)? A settled
    /// pair on the stock vertex half whose fragment half makes a surface and an alpha and leaves the lit colour alone.</summary>
    internal static bool WritesDecal(int feat) => VerdictOf(feat).WritesDecal != 0;

    /// <summary>Off-device only: settle a registered content pair with explicit facts for self-checks.</summary>
    internal static void SelfCheckSettle(int feat, bool vsStock, bool cuts, bool setsAlpha, bool plain = false, bool failed = false,
                                         bool writesDepth = false, bool forwardOnly = false, bool surfaceOnly = false)
    {
        if (Of(feat) is not { } s) return;
        bool wasSetsAlpha = s.SetsAlpha;
        RustP17AcSettlePlan plan = RustHost.P17AcContentSettlePlan(
            vsStock, cuts, setsAlpha, plain, failed, writesDepth, forwardOnly);
        s.VsStock = vsStock;
        s.Moves = plan.Moves != 0;
        s.Plain = plain;
        s.Failed = failed;
        s.Cuts = cuts;
        s.WritesDepth = writesDepth;
        s.SetsAlpha = setsAlpha;
        s.SurfaceOnly = surfaceOnly;
        s.ForwardOnly = plan.NoDef != 0;
        s.P = new ProgramSet
        {
            Fwd = plan.Fwd,
            Def = plan.Def,
            Depth = plan.Depth,
            Cast = plan.Cast,
            CastLayer = plan.CastLayer,
        };
        s.Epoch = RustHost.P17AcEpochBump(s.Epoch);
        NoteSettled();
        if (wasSetsAlpha != setsAlpha) Db.DrawRecipe.MaterialLanded();
    }

    /// <summary>Off-device only: the lanes of pair <paramref name="feat"/>, which its next settling makes a layout of.</summary>
    internal static void ParamsForCheck(int feat, ContentStage.Param[] lanes) { if (Of(feat) is { } s) s.Params = lanes; }

    /// <summary>Off-device only: pair <paramref name="feat"/> reads the palette rows of whoever wears it, or no longer.</summary>
    internal static void ReadsPltForCheck(int feat, bool does) { if (Of(feat) is { } s) (s.FactsRead, s.ReadsPlt) = (true, does); }

    /// <summary>Off-device only: a registry with no pair in it, and the session's back again.</summary>
    internal static object TakeForCheck() { RegistryState had = _reg; _reg = new RegistryState(); return had; }
    internal static void PutBackForCheck(object had) => _reg = (RegistryState)had;

    /// <summary>Is the depth this pair's parts write its OWN -- its vertex half places them, or its fragment half cuts
    /// them or writes <c>gl_FragDepth</c> -- so the plain prepass and casters cannot stand in for it?</summary>
    internal static bool OwnDepth(int feat) => VerdictOf(feat).OwnDepth != 0;

    /// <summary>Does the pair read the engine's PLT scheme feed? Its records then carry the wearer's palette rows.</summary>
    internal static bool ReadsPlt(int feat) => Of(feat) is { FactsRead: true, ReadsPlt: true };

    /// <summary>Does the pair's fragment half switch keyholing off? Its parts then never dissolve, as in the engine.</summary>
    internal static bool NoKeyhole(int feat) => Of(feat) is { P.Fwd: not 0, NoKeyhole: true };

    /// <summary>The kinds of layer the pair's fragment half sets for the pixel's own, for which the frame keeps the target that holds
    /// them.</summary>
    internal static SurfaceKind Kinds(int feat) => Of(feat) is { P.Def: not 0 } s ? s.Kinds : SurfaceKind.None;
    /// <summary>Has a pair that does been read this session?</summary>
    internal static bool AnyKinds => _reg.AnyKinds;

    /// <summary>Has this pair a deferred twin to draw its opaque and cutout batches through?</summary>
    internal static bool HasDeferred(int feat) => VerdictOf(feat).HasDeferred != 0;

    /// <summary>Has this settled pair no deferred twin, so opaque/cutout world batches run its lean
    /// <see cref="ContentVariant.Forward"/> program with G-buffer writes masked off?</summary>
    internal static bool IsForwardOnly(int feat) => VerdictOf(feat).IsForwardOnly != 0;

    /// <summary>The pair's parameter lanes and the layout generation they belong to, for the content-table fill.</summary>
    internal static ContentStage.Param[] Params(int feat) => Of(feat)?.Params ?? [];
    internal static int Epoch(int feat) => Of(feat)?.Epoch ?? 0;

    /// <summary>The pair's depth twin (the prepass's program for it), or 0.</summary>
    internal static uint DepthProgram(int feat) => Of(feat)?.P.Depth ?? 0;

    /// <summary>The pair's caster twin -- the layered one for <paramref name="layered"/> -- or 0.</summary>
    internal static uint CastProgram(int feat, bool layered) => Of(feat) is { } s ? (layered ? s.P.CastLayer : s.P.Cast) : 0;

    /// <summary>Start every pair a batch asked for since the last frame. Render thread, in the bracket, ahead of
    /// every batch: the lit stage's text must exist, because a pair's programs are spliced from it.</summary>
    internal static void EnsureWanted()
    {
        RegistryState r = _reg;
        int count = System.Threading.Volatile.Read(ref r.Count);
        Stage?[] byId = System.Threading.Volatile.Read(ref r.ById);
        int n = Math.Min(count, byId.Length);
        for (int i = 0; i < n; i++)
            if (byId[i] is { Wanted: true } s) StartVk((int)ShaderFeature.Content0 + i, s);
    }

    /// <summary>A pair's build: its halves read for the facts, each variant it carries marked for <see cref="Ask"/>, and those a
    /// draw will want first queued.</summary>
    private static void StartVk(int feat, Stage s)
    {
        if (!ReadHalves(feat, s)) return;
        string what = What(s);
        var p = new ProgramSet { Fwd = VkReady };
        var built = new List<string>();
        byte mask = RustHost.P17AcContentTwinMask(s.ForwardOnly, s.Cuts || s.SetsAlpha || s.Moves || s.WritesDepth,
                                                   s.Pair!.Deferred);
        if ((mask & RustHost.P17AcTwinDeferred) != 0)
        {
            p.Def = VkReady;
            built.Add("deferred twin");
        }
        if ((mask & RustHost.P17AcTwinDepth) != 0)
        {
            p.Depth = p.Cast = p.CastLayer = VkReady;
            built.Add("depth twin");
            built.Add("caster twin");
            built.Add("layered caster twin");
        }
        s.P = p;
        s.Epoch = RustHost.P17AcEpochBump(s.Epoch);
        NoteSettled();
        if (Renderer.OnVulkan)
        {
            if (p.Def != 0)
            {
                Queue(feat, ContentVariant.Deferred);
                Queue(feat, ContentVariant.DeferredNoSun);
            }
            if (p.Def == 0 || s.WaterWanted || s.CoverWanted || (s.BlendWanted && (s.Cuts || s.SetsAlpha)))
                Queue(feat, ContentVariant.Forward);
            if (p.CastLayer != 0) Queue(feat, ContentVariant.CasterLayer);
        }
        // a recipe's class reads SetsAlpha, known only now
        if (s.SetsAlpha) Db.DrawRecipe.MaterialLanded();
        Say(s, what, built);
    }

    /// <summary>The one line a built pair says: what it runs as, which twins it has, and what its translation noted.</summary>
    private static void Say(Stage s, string what, List<string> built)
    {
        ProgramSet p = s.P;
        (ContentStage.Result? v, ContentStage.Result? f) = (s.Pair!.Vertex, s.Pair.Fragment);
        var notes = new List<string>();
        if (v != null) notes.AddRange(v.Notes);
        if (f != null) notes.AddRange(f.Notes);
        _reg.Log?.Always($"{what}: runs translated -- {(s.VsStock ? "stock" : "its own")} vertex half, "
                       + $"{(f == null ? "stock" : "its own")} fragment half, {s.Params.Length} parameter lane(s)"
                       + (s.Cuts ? ", its own coverage" : "") + (s.Moves ? ", its own vertex placement" : "")
                       + (f?.RouteNote ?? "")
                       + (s.NoKeyhole ? ", never dissolves" : "")
                       + (built.Count == 0 ? "" : "; " + string.Join(", ", built))
                       + (p.Def == 0 && !s.WaterWanted
                          ? "; world opaque/cutout draws use lean forward"
                          : "")
                       + (s.Cuts || s.Moves || s.WritesDepth ? (p.Depth == 0 ? "; NO depth twin, so its parts stay out of the prepass" : "")
                                              + (p.Cast == 0 ? "; NO caster twin, so its shadows cast off the diffuse alpha, unmoved" : "") : "")
                       + (notes.Count == 0 ? "" : "; it " + string.Join("; it ", notes)));
    }

    private static string What(Stage s) => $"Alloy content pair {(s.HostVs.Length > 0 ? s.HostVs : s.Vs)}/{(s.HostFs.Length > 0 ? s.HostFs : s.Fs)}";

    /// <summary>What a half runs as: its native stage, declared, where the chain has one that may run -- else the half
    /// itself, with <paramref name="id"/> -1. A native stage that stood down stays refused until the module changes.</summary>
    private static string Host(string half, out int id)
    {
        id = -1;
        string? native = StageResources.NativeOf(half);
        if (native == null) return half;
        int got = StageResources.Declare(native, _reg.Log);
        if (!StageResources.Live(got)) return half;
        id = got;
        return native;
    }

    /// <summary>A native half stood down (said by <see cref="StageResources.Fail"/>): the pair's programs go, and it
    /// rebuilds from its plain halves at the next frame that asks -- once, since the refusal is latched.</summary>
    private static void Renew(Stage s, string why)
    {
        Drop(s);
        s.Wanted = true;
        _reg.Log?.Info($"{What(s)}: {why} -- the pair rebuilds from {s.Vs}/{s.Fs}");
    }

    private static void Drop(Stage s)
    {
        bool hadSetsAlpha = s.SetsAlpha;
        s.P = new ProgramSet();
        s.Failed = false; s.Plain = false; s.Cuts = false; s.Moves = false; s.WritesDepth = false; s.Wanted = false; s.WaterWanted = false; s.BlendWanted = false; s.CoverWanted = false; s.FactsRead = false;
        s.ReadsPlt = false; s.SetsAlpha = false; s.NoKeyhole = false; s.ForwardOnly = false; s.SurfaceOnly = false; s.Kinds = SurfaceKind.None;
        DropPair(s);
        s.VsStock = Stock(MtrFeed.ShaderText(s.Vs), false);
        s.HostVs = ""; s.HostFs = "";
        s.NatVs = -1; s.NatFs = -1;
        s.Epoch = RustHost.P17AcEpochBump(s.Epoch);
        NoteSettled();
        if (hadSetsAlpha) Db.DrawRecipe.MaterialLanded();
    }

    private static void Fail(Stage s, string why)
    {
        s.Failed = true;
        NoteSettled();
        _reg.Log?.Always($"{What(s)}: NOT RUN -- {why}. Its parts draw the plain lit path");
    }

    /// <summary>Drop cached stock-0 entries synchronously on shader reload so subsequent <see cref="Register"/>
    /// calls see newly customized <c>.shd</c> pairs immediately.</summary>
    internal static void ClearStockZeroNames()
    {
        RegistryState r = _reg;
        lock (_lock)
        {
            r.StockPairs = 0;
            if (r.ByName.Count > 0)
            {
                var zeroKeys = new List<string>();
                foreach (var kv in r.ByName)
                    if (kv.Value == 0) zeroKeys.Add(kv.Key);
                foreach (string k in zeroKeys)
                    r.ByName.Remove(k);
            }
        }
    }

    /// <summary>A module change: every content program goes, and a pair that failed against the old module may build
    /// against the new one. Ids stay -- the recipes holding them outlive the edge.</summary>
    internal static void DropSpliced(bool keepWanted = false)
    {
        RegistryState r = _reg;
        lock (_lock)
        {
            int count = r.Count;
            Stage?[] byId = r.ById;
            for (int i = 0; i < count && i < byId.Length; i++)
            {
                if (byId[i] is not { } s) continue;
                bool restoreWanted = keepWanted && (s.Wanted || s.P.Fwd != 0 || s.Failed || s.Plain);
                bool restoreWater = keepWanted && s.WaterWanted;
                bool restoreBlend = keepWanted && s.BlendWanted;
                bool restoreCover = keepWanted && s.CoverWanted;
                Drop(s);
                if (restoreWanted) s.Wanted = true;
                if (restoreWater) s.WaterWanted = true;
                if (restoreBlend) s.BlendWanted = true;
                if (restoreCover) s.CoverWanted = true;
            }
        }
        ClearStockZeroNames();
    }

    /// <summary>The context took every program name: forget them, and rebuild on the next ask. A pair that failed is
    /// asked again too, since the context it failed against is gone.</summary>
    internal static void ContextLost()
    {
        RegistryState r = _reg;
        int count = System.Threading.Volatile.Read(ref r.Count);
        Stage?[] byId = System.Threading.Volatile.Read(ref r.ById);
        bool any = false;
        for (int i = 0; i < count && i < byId.Length; i++)
            // the native stage ids too: the table they index is the dead context's, and a new one numbers afresh
            if (byId[i] is { } s) { s.P = new ProgramSet(); s.Wanted = false; s.Failed = false; s.NatVs = -1; s.NatFs = -1; any = true; }
        if (any) NoteSettled();
    }

    /// <summary>The period line's clause: pairs named, running, compiling, refused.</summary>
    internal static string Note()
    {
        RegistryState r = _reg;
        int count = System.Threading.Volatile.Read(ref r.Count);
        if (count == 0 && r.StockPairs == 0) return "";
        int running = 0, failed = 0;
        Stage?[] byId = System.Threading.Volatile.Read(ref r.ById);
        for (int i = 0; i < count && i < byId.Length; i++)
            if (byId[i] is { } s) { if (s.P.Fwd != 0) running++; if (s.Failed) failed++; }
        return $"content pairs: {count} named, {running} running, {failed} NOT RUN, {r.StockPairs} stock"
             + (r.Spilled == 0 ? "" : $", {r.Spilled} past the id range") + "; ";
    }

    /// <summary>Off-device. Oracle: hand-written <c>.mtr</c> texts and the engine's own rule as the contract research
    /// states it -- both halves named or no program, one id per pair whatever its case, another pair for another half --
    /// the issue-loop numbering worked by hand, and for the stock verdict
    /// <c>ContentStage.Stock</c>, the hand-written shape of the bif's own lit pair.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        static Db.MtrDef Mtr(string text) => Db.MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes(text), "selfcheck");
        RegistryState saved = _reg;
        _reg = new RegistryState { Log = saved.Log };
        try
        {
            check.Expect(Register(Mtr("customshaderfs cx_selfcheck_a\n")) == 0,
                         "a material naming only a fragment stage gets a content id, where the engine builds nothing");
            int a = Register(Mtr("customshadervs cx_selfcheck_v\ncustomshaderfs cx_selfcheck_a\n"));
            int b = Register(Mtr("customShaderVS CX_SELFCHECK_V\ncustomShaderFS CX_SELFCHECK_A\n"));
            check.Expect(a == 2 && b == 2, $"the first content pair is not id 2 for both cases of its names (got {a}, {b})");
            check.Expect(Register(Mtr("customshadervs cx_selfcheck_w\ncustomshaderfs cx_selfcheck_a\n")) == 3,
                         "the same fragment half under another vertex half does not take the next id");
                check.Expect(!AskReady(2) && _reg.ById[0]!.Wanted && !AskReady(1),
                         "an unbuilt pair reads ready, does not queue its build, or the skin class reads as content");
            check.Expect(StockPair("vslit_nm", "fslit_nm", ContentStage.Stock.Vs, ContentStage.Stock.Fs),
                         "the bif's own lit pair reads as adding something to stock -- it IS the stock pair");
            check.Expect(!StockPair("vslit_nm", "fslit_nm", ContentStage.Stock.Vs,
                                    ContentStage.Stock.Fs.Replace("ApplyStandardShader();", "ApplyStandardShader();\n    FragmentColor.r = 1.0;")),
                         "a fragment half that edits the lit colour reads as stock");
            check.Expect(!StockPair("vslit_nm", "fslit_nm", ContentStage.Stock.Vs, null),
                         "a half the chain has not answered for reads as stock, which would shade one pair two ways");
            check.Expect(!MayAlterAlpha(0) && !MayAlterAlpha(1), "plain and skin features never read as content alpha modifiers");
            check.Expect(!Settled(a) && MayAlterAlpha(a) && !IsPlain(a) && IsPlain(0) && IsPlain(1),
                         "an unsettled content pair reads as potentially altering alpha and not plain");
            int s0 = SettledSerial;
            SelfCheckSettle(a, vsStock: true, cuts: true, setsAlpha: true);
            check.Expect(Settled(a) && MayAlterAlpha(a) && HasDeferred(a) && Issue.HostedBody(true, a) && !IsPlain(a) && SettledSerial > s0,
                         "a settled deferred content pair with Cuts/SetsAlpha reports MayAlterAlpha, HasDeferred, HostedBody and bumps SettledSerial");
            check.Expect(PairTraits(out int features)[a] == RouteTable.Traits.Alpha && features == FeatureCount && features > a,
                         "the route is not told that a pair that is drawn makes its own alpha");
            _reg.ById[0]!.NoKeyhole = true;
            check.Expect(PairTraits(out _)[a] == (RouteTable.Traits.Alpha | RouteTable.Traits.Whole), "...or that its shader leaves no room for the keyhole");
            _reg.ById[0]!.NoKeyhole = false;
            int s1 = SettledSerial;
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false, writesDepth: true);
            check.Expect(Settled(a) && !MayAlterAlpha(a) && OwnDepth(a) && !HasDeferred(a) && IsForwardOnly(a)
                         && !Issue.HostedBody(true, a) && Issue.ForwardOnlyHost(true, a)
                         && ShaderFeatures.OutOfPrepass(a) && IsForwardWanted(a) && SettledSerial > s1,
                         "a settled forward-only pair that writes gl_FragDepth reports OwnDepth, OutOfPrepass, ForwardOnlyHost, and IsForwardWanted");
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false);
            check.Expect(Settled(a) && !MayAlterAlpha(a) && !OwnDepth(a) && HasDeferred(a) && !IsForwardOnly(a)
                         && Issue.HostedBody(true, a) && !Issue.ForwardOnlyHost(true, a),
                         "a settled deferred content pair that alters neither alpha nor coverage nor depth stops blocking DecalLayer/prepass");
            SelfCheckSettle(a, vsStock: true, cuts: true, setsAlpha: true, surfaceOnly: true);
            check.Expect(WritesDecal(a) && MayAlterAlpha(a) && ProgramOf(a, ContentVariant.Decal) != 0,
                         "a pair that only sets its alpha has no ground-decal writer, so its roads are lit twice");
            SelfCheckSettle(a, vsStock: true, cuts: true, setsAlpha: true);
            check.Expect(!WritesDecal(a) && ProgramOf(a, ContentVariant.Decal) == 0,
                         "a pair that edits the lit colour writes the decal layer, which holds no light");
            SelfCheckSettle(a, vsStock: false, cuts: true, setsAlpha: false, forwardOnly: true);
            check.Expect(Settled(a) && !HasDeferred(a) && IsForwardOnly(a) && !Issue.HostedBody(true, a)
                         && Issue.ForwardOnlyHost(true, a) && OwnDepth(a) && ShaderFeatures.OutOfPrepass(a) && IsForwardWanted(a),
                         "a forward-only worn/post-lighting shader (e.g. Risenholm vsworn/fsworn) hosts opaque/cutout via lean forward and leaves plain prepass");
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false, plain: true);
            check.Expect(Settled(a) && !MayAlterAlpha(a) && IsPlain(a) && !IsForwardOnly(a), "a pair resolved as plain is settled, plain, and does not alter alpha");
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false, failed: true);
            check.Expect(Settled(a) && !MayAlterAlpha(a) && IsPlain(a) && !IsForwardOnly(a), "a failed pair is settled, plain, and draws the plain path");
            check.Expect(PairTraits(out _)[a] == RouteTable.Traits.None, "the route is told of a pair that is not drawn");
            int lastId = 0;
            for (int i = 0; i < 198; i++)
                lastId = Register(Mtr($"customshadervs cx_sc_v{i}\ncustomshaderfs cx_sc_f{i}\n"));
            check.Expect(Count == 200 && FeatureCount == (int)ShaderFeature.Content0 + 200
                         && _reg.Spilled == 0 && lastId == (int)ShaderFeature.Content0 + 199
                         && !AskReady(lastId) && _reg.ById[199]!.Wanted,
                         $"registry did not grow seamlessly past initial 128 content pairs (count {Count}, last {lastId})");
            WantWater(lastId);
            check.Expect(IsWaterWanted(lastId) && IsForwardWanted(lastId), "WantWater marks the pair as water- and forward-wanted");
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false);
            WantBlended(a);
            check.Expect(!IsForwardWanted(a) && !Issue.BlendedAlphaHost(true, a),
                         "a non-alpha-altering deferred blended custom shader (e.g. fs_snowed01) never wants ContentVariant.Forward");
            SelfCheckSettle(a, vsStock: true, cuts: false, setsAlpha: false, forwardOnly: true);
            WantBlended(a);
            check.Expect(IsForwardWanted(a) && Issue.ForwardOnlyHost(true, a) && !Issue.BlendedAlphaHost(true, a),
                         "a forward-only non-alpha-altering shader (e.g. fslit_nm with ApplyAreaFlagShader) wants lean forward for opaque draws without sitting OIT out");
            SelfCheckSettle(a, vsStock: true, cuts: true, setsAlpha: true, forwardOnly: true);
            WantBlended(a);
            check.Expect(!HasDeferred(a) && IsForwardOnly(a) && !Issue.HostedBody(true, a) && Issue.ForwardOnlyHost(true, a)
                         && Issue.BlendedAlphaHost(true, a) && IsForwardWanted(a) && !IsWaterWanted(a),
                         "a forward-only alpha-altering blended shader (e.g. fs_plt_hair with ApplyAreaFlagShader) wants lean ContentVariant.Forward and hosts blended draws");
            SelfCheckSettle(a, vsStock: true, cuts: true, setsAlpha: true);
            WantBlended(a);
            check.Expect(IsForwardWanted(a) && !IsWaterWanted(a) && Issue.BlendedAlphaHost(true, a),
                         "an alpha-altering deferred blended custom shader (e.g. fs_plt_hair) wants lean ContentVariant.Forward without marking water");
            SelfCheckSettle(a, vsStock: false, cuts: false, setsAlpha: false);
            WantCoverage(a);
            check.Expect(IsCoverageWanted(a) && IsForwardWanted(a) && HasDeferred(a) && !MayAlterAlpha(a),
                         "a deferred-capable coverage cutout shader wants lean ContentVariant.Forward even without Cuts or SetsAlpha");
            int epoch0 = Epoch(lastId);
            DropSpliced(keepWanted: true);
            check.Expect(Epoch(lastId) > epoch0 && IsWaterWanted(lastId) && _reg.ById[a - (int)ShaderFeature.Content0]!.BlendWanted && IsCoverageWanted(a),
                         "DropSpliced(keepWanted: true) bumps Epoch and preserves WaterWanted, BlendWanted, and CoverWanted across content edges and hot-reload");
            _reg.ByName["cx_sc_stock_v\ncx_sc_stock_f"] = 0;
            _reg.StockPairs = 1;
            int epoch1 = Epoch(lastId);
            DropSpliced();
            check.Expect(Epoch(lastId) > epoch1 && _reg.StockPairs == 0 && !_reg.ByName.ContainsKey("cx_sc_stock_v\ncx_sc_stock_f")
                         && !IsWaterWanted(lastId) && !_reg.ById[a - (int)ShaderFeature.Content0]!.BlendWanted && !IsCoverageWanted(a),
                         "DropSpliced bumps Epoch and clears stock-0 ByName entries, WaterWanted, BlendWanted, and CoverWanted on module unload");
            // Given a road whose stage cuts ahead of its lighting call and sets its alpha after it, and one that adds light there
            // When their halves are read from the resource chain
            // Then only the first is known to hand back a surface alone, which is what lets its body write the decal layer
            const string StockVs = "cx_sc_stock_vs";
            int road = Register(Mtr($"customshadervs {StockVs}\ncustomshaderfs cx_fixcutpre\n")),
                lamp = Register(Mtr($"customshadervs {StockVs}\ncustomshaderfs cx_fixinline\n"));
            (bool? roadIs, bool? lampIs) = HostedFixture.Over<(bool?, bool?)>(n => n == StockVs ? ContentStage.Stock.Vs : ContentStage.FixtureText(n), () => (Surface(road), Surface(lamp)));
            check.Expect(roadIs == true && lampIs == false,
                         $"a road that only cuts and sets its alpha reads as a surface alone {roadIs?.ToString() ?? "unread"}, one that adds light {lampIs?.ToString() ?? "unread"}");
            DropSpliced();
            NativeAskSelfCheck(check, StockVs);
            static bool? Surface(int feat) => ReadFacts(feat) ? Of(feat)!.SurfaceOnly : null;
            Programs.ProgramsState savedPrograms = Programs.State;
            Programs.State = new Programs.ProgramsState();
            try
            {
                Programs.MarkSpliceStale(keepWanted: true);
                check.Expect(Programs.State.SpliceStale && Programs.State.SpliceKeepWanted,
                             "content-edge splice invalidation preserves wanted flags");
                Programs.MarkSpliceStale(keepWanted: false);
                check.Expect(Programs.State.SpliceStale && !Programs.State.SpliceKeepWanted,
                             "module-unload splice invalidation clears SpliceKeepWanted");
                Programs.MarkSpliceStale(keepWanted: true);
                check.Expect(Programs.State.SpliceStale && !Programs.State.SpliceKeepWanted,
                             "a subsequent content edge before DropSpliced does not override a pending module unload");
            }
            finally { Programs.State = savedPrograms; }
        }
        finally { _reg = saved; }
        log.Info(check.Ok ? "ContentPrograms.SelfCheck: passed" : "ContentPrograms.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A pair on its native fragment stage, with an image of its own: asked for again, it answers with nothing allocated,
    /// however far its program is. Turns red when the image list is built for an ask that queues nothing.</summary>
    private static void NativeAskSelfCheck(Checker check, string stockVs)
    {
        const string Half = "sc_native_fs";
        int feat = Register(Db.MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes($"customshadervs {stockVs}\ncustomshaderfs {Half}\n"), "selfcheck"));
        (int stage, long bytes) = HostedFixture.Over(
            n => n == stockVs ? ContentStage.Stock.Vs
               : n == StageResources.Prefix + Half ? "#pragma cx_image cxGlare view 2 rgba16f\n" + ContentStage.FixtureText("cx_fixcutpre")
               : ContentStage.FixtureText(n),
            () =>
            {
                if (!ReadFacts(feat)) return (-1, -1L);
                Of(feat)!.P = new ProgramSet { Fwd = VkReady };
                if (Ask(null, feat, ContentVariant.Forward, out _, out _) == ContentPoll.Unasked) return (-1, -1L);
                AllocMark mark = AllocMark.Start();
                for (int i = 0; i < 4; i++) Ask(null, feat, ContentVariant.Forward, out _, out _);
                return (NativeStages(feat).Fs, mark.Delta());
            });
        check.Expect(stage >= 0, "the pair with a native fragment stage did not read, or its program was not queued");
        check.Expect(bytes == 0, $"four asks for a pair already queued allocated {bytes} B");
        DropSpliced();
    }
}
