using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>
/// The sky's own fragment shader, compiled as an ALLOY program: a dynamic sky IS its fragment stage, spliced
/// off the resource chain into <c>cx_sky_fs</c> (whose environment stands in for the engine's own includes,
/// so stock text drops in unedited) and linked against Alloy's sky vertex stage -- so the dome takes
/// <c>uVP</c> like any Alloy draw and renders into the probe's cube faces. Its textures stay the ENGINE's.
/// </summary>
internal static unsafe class SkyStage
{
    /// <summary>The stage's resref (an override point): the environment plus the <c>// $VANILLA-MAIN</c>
    /// region the content sky stage is spliced into. An author overriding this replaces the environment, not
    /// the content's sky.</summary>
    internal const string ShdFs = "cx_sky_fs";
    /// <summary>The token the region's resref is written into before the splice. Not a
    /// <see cref="RustHost.ShdTokens"/> entry: the splice runs BEFORE token expansion, so a marker naming
    /// a token would ask the resource chain for a file called <c>$SKYFS$</c>.</summary>
    private const string FsToken = "$SKYFS$";
    /// <summary>The CX sky engine: a native sky stage hosted here under <c>CX_NATIVE</c>, its text and the
    /// passes its <c>#pragma cx_pass</c> lines name embedded (<c>cx_se_*.glsl</c>) rather than read off the resource
    /// chain. A content file of this resref overrides it like any other.</summary>
    internal const string ShdEngine = "cx_skyengine";
    /// <summary>The engine's libraries' prefix: <c>cx_se_*</c>, read from the embedded text as the engine is.</summary>
    internal const string ShdLibPrefix = "cx_se_";

    /// <summary>Cached sky stage pairs per session; 32 leaves ample headroom beyond typical area packs while still
    /// bounding pathological thrashing.</summary>
    private const int MaxProgs = 32;

    /// <summary>The names a Vulkan session's entries go by, one per slot: no GL program exists behind them, and the
    /// Vulkan sky builds each through <see cref="Hosted"/>.</summary>
    private const uint VkNameBase = 0xFFFFFF00;   // not-an-offset: a reserved name range

    private struct Entry
    {
        public string Vs;
        public string Fs;
        public uint Prog;
        public bool Failed;
        /// <summary>The native stage declared for each half (<see cref="StageResources"/>), or -1 where the module
        /// ships none -- kept even when it stood down.</summary>
        public int NatVs;
        public int NatFs;
        /// <summary>Is that native stage what this half hosts? False = the stage the engine runs is hosted plainly.</summary>
        public bool NatVsLive;
        public bool NatFsLive;
        /// <summary>The CX sky engine's entry (<see cref="EngineProgram"/>), which no material names: a content stage
        /// that happens to be called <c>skyengine</c> is its own entry.</summary>
        public bool Engine;
        /// <summary>A server's: all that it draws with has been made (<see cref="Make"/>), and the area's plain dome stands in for it
        /// no more.</summary>
        public bool Made;
        /// <summary>When it was asked for and had to be made; 0 while it is not.</summary>
        public long Asked;
    }

    /// <summary>Every sky stage this session built, in one object: a device change replaces it, so neither a
    /// program name nor the failure latch taken against the one before survives as a field nobody reset.</summary>
    private sealed class SkyState
    {
        public readonly Entry[] Progs = new Entry[MaxProgs];
        public int Count;
    }

    private static SkyState _gl = new();
    private static ExtenderLog? _log;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        SkyEngine.Attach(log);
    }

    /// <summary>Device loss: every program name is gone, and a failure latch taken against the old device is
    /// not evidence about the new one.</summary>
    internal static void Forget()
    {
        _gl = new SkyState();
        SkyEngine.DeviceLost();
    }

    /// <summary>Module change: the spliced text came off THAT module's resource chain, so it has a module
    /// lifetime (the server-switch trap -- a program built from one server's chain running on another's). Rebuilds
    /// lazily on the next sky frame.</summary>
    internal static void DropPrograms()
    {
        _gl = new SkyState();
        // the engine's text can come off the module's chain too (a content override), so its latch lives as long
        SkyEngine.Unlatch();
    }

    /// <summary>The program for a material's custom stage pair (<paramref name="vs"/>/<paramref name="fs"/>, either empty
    /// for stock), built on first sight and cached for the module. 0 when it cannot be built (logged there), which refuses
    /// the sky rather than drawing a dome whose whole look that stage was. <paramref name="draws"/>: the frame draws with it, and
    /// so the passes of its native halves run. Staging path: twice per staged sky part per frame.</summary>
    internal static uint Program(string vs, string fs, bool draws)
    {
        if (vs.Length == 0 && fs.Length == 0) return 0;
        string vsRef = vs.ToLowerInvariant(), fsRef = fs.ToLowerInvariant();
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
            if (!g.Progs[i].Engine && string.Equals(vsRef, g.Progs[i].Vs, StringComparison.OrdinalIgnoreCase)
                && string.Equals(fsRef, g.Progs[i].Fs, StringComparison.OrdinalIgnoreCase))
            {
                ref Entry hit = ref g.Progs[i];
                // a half put away while the CX sky engine drew comes back; one that failed is hosted plainly
                bool deadVs = hit.NatVsLive && !StageResources.Revive(hit.NatVs);
                bool deadFs = hit.NatFsLive && !StageResources.Revive(hit.NatFs);
                if (deadVs || deadFs) Replant(ref hit, deadVs, deadFs);
                if (draws) Use(in hit);
                return hit.Prog;
            }
        if (g.Count >= MaxProgs)
        {
            _log?.Always($"SkyStage: more than {MaxProgs} distinct sky stage pairs in one session -- the sky "
                       + "is NOT DRAWN for this area");
            return 0;
        }
        uint vkName = VkNameBase + (uint)g.Count;
        ref Entry e = ref g.Progs[g.Count++];
        e.Vs = vsRef;
        e.Fs = fsRef;
        e.NatVs = -1;
        e.NatFs = -1;
        bool liveVs = DeclareNative(vsRef, out e.NatVs);
        bool liveFs = DeclareNative(fsRef, out e.NatFs);
        uint prog = Build(vsRef, fsRef, liveVs, liveFs, vkName);
        if ((liveVs || liveFs) && prog == 0)
        {
            if (liveVs) StageResources.Fail(e.NatVs, "the sky program for it did not build (see the compile log above)", _log);
            if (liveFs) StageResources.Fail(e.NatFs, "the sky program for it did not build (see the compile log above)", _log);
            liveVs = liveFs = false;
            prog = Build(vsRef, fsRef, false, false, vkName);
        }
        e.NatVsLive = liveVs;
        e.NatFsLive = liveFs;
        e.Prog = prog;
        if (e.Prog == 0) { e.Failed = true; return 0; }
        if (draws) Use(in e);
        string name = vsRef.Length > 0 ? (fsRef.Length > 0 ? $"{vsRef}/{fsRef}" : $"{vsRef}/stock") : fsRef;
        _log?.Info(e.NatVsLive || e.NatFsLive
            ? $"SkyStage: {name} hosted for the sky -- native stage in linear HDR"
            : $"SkyStage: {name} hosted for the sky");
        return e.Prog;
    }

    private static void Use(in Entry e)
    {
        if (e.NatVsLive) StageResources.Use(e.NatVs);
        if (e.NatFsLive) StageResources.Use(e.NatFs);
    }

    /// <summary>The entry <see cref="Program"/> answered <paramref name="prog"/> for.</summary>
    private static ref Entry Of(uint prog) => ref _gl.Progs[prog - VkNameBase];

    /// <summary>Has all that <paramref name="prog"/>, a server's, draws with been made? Hot.</summary>
    internal static bool Made(uint prog) => Of(prog).Made;

    /// <summary>Has the workers make what <paramref name="prog"/>, a server's, draws a mesh of format <paramref name="fmt"/> with: the
    /// passes of its native halves, its program, and its pipelines for this blend. True on the frame that finds all of it there, and
    /// it is <see cref="Made"/> from then on. Until then the area's plain dome stands in for it, and a loading picture waits. What is
    /// refused is not waited for: the sky it leaves missing is missing as ever. Staging path: once a frame until then.</summary>
    internal static bool Make(uint prog, int fmt, int src, int dst)
    {
        ref Entry e = ref Of(prog);
        if (e.Asked == 0) e.Asked = Environment.TickCount64;
        bool there = !e.NatVsLive || Done(StageResources.MakePasses(e.NatVs, _log), e.Vs);
        there &= !e.NatFsLive || Done(StageResources.MakePasses(e.NatFs, _log), e.Fs);
        ContentPoll drawn = AlloyRenderer.VkSkyAhead(prog, fmt, src, dst);
        there &= Done(drawn, "a program of the sky's");
        if (e.NatVsLive && !StageResources.Live(e.NatVs) || e.NatFsLive && !StageResources.Live(e.NatFs))
        {
            // that half is hosted plainly from the next frame on (Replant), which is made as this was
            LoadProgress.BuildWaits("a program of the sky's");
            return false;
        }
        if (!there) return false;
        e.Made = true;
        if (drawn == ContentPoll.Ready)
            _log?.Info($"SkyStage: {(e.Vs.Length > 0 ? e.Vs + "/" : "")}{e.Fs} is made for the sky, off the frame, in "
                     + $"{Environment.TickCount64 - e.Asked} ms");
        e.Asked = 0;
        return true;
    }

    /// <summary>Is a part of a sky made or refused, rather than under way? A loading picture waits for one that is: each counts, so
    /// that the picture sees one of them come. It does not wait for one that was refused and is tried again later.</summary>
    private static bool Done(ContentPoll at, string what)
    {
        if (at == ContentPoll.Later) return false;
        if (at is not (ContentPoll.Waiting or ContentPoll.Unasked)) return true;
        LoadProgress.BuildWaits(what);
        return false;
    }

    /// <summary>The CX sky engine: <see cref="ShdEngine"/> hosted as a native fragment stage over the whole view
    /// (<c>cx_skycover_v</c>: no dome's mesh, so a dome open at the top leaves no hole in it), its text embedded
    /// (<see cref="VanillaShader.Owned"/>). Asked for on first sight, and again after <see cref="RetireEngine"/>, it is made off
    /// the frame and takes the sky over whole (<see cref="EngineMade"/>). 0 until then, when the area's own sky draws, and when
    /// it cannot run -- the table is full, the stage or its program would not build: then the latch is taken (said once), and
    /// the area's own sky draws for the rest of the session. Staging path: once per staged sky per frame.</summary>
    internal static uint EngineProgram()
    {
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
        {
            if (!g.Progs[i].Engine) continue;
            ref Entry hit = ref g.Progs[i];
            if (hit.Failed) { SkyEngine.Latch(); return 0; }
            if (!StageResources.Live(hit.NatFs) && !EngineMade(ref hit)) return 0;
            StageResources.Use(hit.NatFs);
            return hit.Prog;
        }
        if (g.Count >= MaxProgs)
        {
            if (!SkyEngine.Failed)
                _log?.Always($"SkyStage: more than {MaxProgs} distinct sky stage pairs in one session -- the CX sky engine is "
                           + "not drawn, and the area's own sky is, for the rest of the session");
            SkyEngine.Latch();
            return 0;
        }
        uint vkName = VkNameBase + (uint)g.Count;
        ref Entry e = ref g.Progs[g.Count++];
        e.Engine = true;
        e.Vs = "";
        e.Fs = ShdEngine[StageResources.Prefix.Length..];
        e.NatVs = -1;
        e.NatFs = -1;
        e.NatFsLive = true;
        e.Prog = vkName;
        if (!EngineMade(ref e)) return 0;
        StageResources.Use(e.NatFs);
        return e.Prog;
    }

    /// <summary>Takes the engine on, its passes, its program and the pipelines that draw it side by side with the workers, and
    /// puts it in the area's sky's place on the frame that finds all of them made. False until then, and when a part of it is
    /// refused.</summary>
    private static bool EngineMade(ref Entry e)
    {
        if (e.Asked == 0) e.Asked = Environment.TickCount64;
        ContentPoll passes = StageResources.Prepare(ShdEngine, _log, out int id);
        if (e.NatFs >= 0 && id != e.NatFs) return EngineFailed(ref e, "its native stage was declared afresh under another id");
        e.NatFs = id;
        if (passes == ContentPoll.Refused) return EngineFailed(ref e, "its native stage stood down (see the line above)");
        ContentPoll drawn = AlloyRenderer.VkSkyAhead(e.Prog, AlloyRenderer.SkyCoverFmt, DbSky.BlendSrcAlpha, DbSky.BlendZero);
        if (drawn == ContentPoll.Refused)
        {
            StageResources.Fail(id, "the sky engine's program did not build (see the compile log above)", _log);
            return EngineFailed(ref e, "its program did not build");
        }
        if (!Done(passes, ShdEngine) | !Done(drawn, ShdEngine)) return false;
        StageResources.Declare(ShdEngine, _log, embedded: true);
        if (!StageResources.Live(id)) return EngineFailed(ref e, "its native stage stood down (see the line above)");
        _log?.Info($"SkyStage: the CX sky engine ({ShdEngine}) hosted for the sky -- native stage in linear HDR, made off the frame in "
                 + $"{Environment.TickCount64 - e.Asked} ms");
        e.Asked = 0;
        return true;
    }

    /// <summary>Does the engine draw the sky, rather than being switched on and still in the making? Hot.</summary>
    internal static bool EngineDraws
    {
        get
        {
            var g = _gl;
            for (int i = 0; i < g.Count; i++) if (g.Progs[i].Engine) return StageResources.Live(g.Progs[i].NatFs);
            return false;
        }
    }

    /// <summary>The engine cannot run this session: the latch taken, said once, the area's own sky drawn instead.</summary>
    private static bool EngineFailed(ref Entry e, string why)
    {
        bool said = e.Failed;
        e.Failed = true;
        e.Prog = 0;
        SkyEngine.Latch();
        if (!said)
            _log?.Always($"SkyStage: the CX sky engine is not drawn -- {why}. The area's own sky draws for the rest of the "
                       + "session (a new device or the next module tries again).");
        return false;
    }

    /// <summary>The engine stopped drawing (switched off, or the server let it go): its images and passes go back
    /// (<see cref="StageResources.Retire"/>), those still being made too. The program stays cached, so switching back on
    /// makes the passes alone.</summary>
    internal static void RetireEngine()
    {
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
            if (g.Progs[i].Engine && g.Progs[i].NatFs >= 0) { StageResources.Retire(g.Progs[i].NatFs); g.Progs[i].Asked = 0; }
    }

    /// <summary>Move one entry off dead native half/halves and onto the plain stage the engine runs.</summary>
    private static void Replant(ref Entry e, bool deadVs, bool deadFs)
    {
        uint vkName = e.Prog;
        if (deadVs) e.NatVsLive = false;
        if (deadFs) e.NatFsLive = false;
        e.Prog = Build(e.Vs, e.Fs, e.NatVsLive, e.NatFsLive, vkName);
        e.Made = false;
        if (e.Prog == 0) { e.Failed = true; return; }
        _log?.Info($"SkyStage: {(e.Vs.Length > 0 ? e.Vs + "/" : "")}{e.Fs} is hosted plainly from here on -- its native stage stood down");
    }

    private static bool DeclareNative(string resref, out int id)
    {
        id = -1;
        if (resref.Length == 0) return false;
        string? native = StageResources.NativeOf(resref);
        if (native == null) return false;
        id = StageResources.Declare(native, _log);
        return StageResources.Live(id);
    }

    /// <summary>The content stage pair GL program <paramref name="prog"/> hosts, and whether either half hosts a
    /// native version: what a second backend needs to build the same dome. <paramref name="cover"/> is the sky engine's,
    /// which covers the view. False for a program this cache does not hold.</summary>
    internal static bool Hosted(uint prog, out string vs, out string fs, out bool nativeVs, out bool nativeFs, out int stageVs, out int stageFs,
                                out bool cover)
    {
        vs = ""; fs = ""; nativeVs = nativeFs = cover = false; stageVs = stageFs = -1;
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
            if (g.Progs[i].Prog == prog && prog != 0)
            {
                ref Entry e = ref g.Progs[i];
                vs = e.Vs;
                fs = e.Fs;
                nativeVs = e.NatVsLive;
                nativeFs = e.NatFsLive;
                stageVs = nativeVs ? e.NatVs : -1;
                stageFs = nativeFs ? e.NatFs : -1;
                cover = e.Engine;
                return true;
            }
        return false;
    }

    /// <summary>Sky pair (<paramref name="vs"/>, <paramref name="fs"/>) by the names its halves run under, an empty one stock;
    /// <paramref name="cover"/> for the sky engine's, which covers the view.</summary>
    internal static PairNames Names(string vs, string fs, bool nativeVs, bool nativeFs, bool cover = false)
        => new(vs.Length > 0 && nativeVs ? StageResources.Prefix + vs : vs, fs.Length > 0 && nativeFs ? StageResources.Prefix + fs : fs, nativeVs, nativeFs, cover);

    /// <summary><paramref name="vkName"/> once the pair is known to be in the resource chain, for the Vulkan sky to build
    /// (<c>cx_alloy::programs::content</c>); 0 when it is not (said there).</summary>
    private static uint Build(string vs, string fs, bool nativeVs, bool nativeFs, uint vkName)
        => RustHost.SkyThere(Names(vs, fs, nativeVs, nativeFs)) ? vkName : 0;

    /// <summary>Diagnostic: the stages built this session and the ones that refused, by name -- "no stage named",
    /// "a stage that would not build" and "a native stage running" are different facts and read differently; why a
    /// native stage fell back is on the native stages' own clause.</summary>
    internal static string Stats()
    {
        var g = _gl;
        if (g.Count == 0) return "none";
        var sb = new System.Text.StringBuilder();
        for (int i = 0; i < g.Count; i++)
        {
            ref Entry e = ref g.Progs[i];
            sb.Append(i > 0 ? "; " : "");
            if (e.Vs.Length > 0) sb.Append(e.Vs).Append('/');
            sb.Append(e.Fs.Length > 0 ? e.Fs : "stock").Append(e.Failed ? " REFUSED" : e.Engine || e.Made ? " hosted" : " being made");
            if (e.NatVsLive || e.NatFsLive)
            {
                sb.Append(" as ");
                if (e.NatVsLive) sb.Append(StageResources.Prefix).Append(e.Vs);
                if (e.NatVsLive && e.NatFsLive) sb.Append('/');
                if (e.NatFsLive) sb.Append(StageResources.Prefix).Append(e.Fs);
            }
            else if (e.NatVs >= 0 || e.NatFs >= 0) sb.Append(" plainly, its native stage stood down");
        }
        return sb.ToString();
    }

    /// <summary>Off-device: the token, the place a typo would show as "there is no sky and nothing says
    /// why", the vertex host region in <c>cx_ownlit_vs</c>, and <c>cx_skyenv_f</c>.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string src = ShaderStages.Source(ShdFs);
        check.Expect(src.Contains("// $VANILLA-MAIN " + FsToken + "\n"), "the stage carries the whole-stage region, token and all");
        check.Expect(src.Contains("void " + VanillaShader.MainEntry + "()"), "...and a stub under the entry name the splice renames to");
        check.Expect(src.Contains("CxWholeTexel = texture("), "...and the wrapper samples the texel inc_standard's setup call multiplies in");
        check.Expect(src.Contains("CxPass"), "...and includes the pass block so sky stages can read area lighting");
        check.Expect(!src.Contains(FsToken + "$"), "the token is not itself a sizing token (the splice runs first)");
        string litVs = ShaderStages.Source(AlloyRenderer.ShdLitVs);
        check.Expect(litVs.Contains(ShaderSource.LibMark + "cx_host_v\n"), "cx_ownlit_vs carries the vertex host library");
        string skyEnv = AlloyRenderer.SkyEnvFs;
        check.Expect(skyEnv.Contains("texture0Bound") && skyEnv.Contains("lightAreaDiffuseDirection"),
            "cx_skyenv_f defines texture0Bound..10Bound and lightAreaDiffuseDirection");
        check.Expect(!skyEnv.Contains("gl_FrontFacing", StringComparison.Ordinal), "cx_skyenv_f never uses gl_FrontFacing");

        // --- the Vulkan dome's shared structs match Rust's (cx_alloy::colour, cx_alloy::sky)
        check.Expect(RustHost.cxrs_alloy_colour_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyPlanEntry>()
                  && RustHost.cxrs_alloy_colour_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyFrameBinds>()
                  && RustHost.cxrs_alloy_colour_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyArenaHead>()
                  && RustHost.cxrs_alloy_colour_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloyReads>(),
                     "the colour machinery's plan entry, frame binds, arena and reads mirror Rust's byte for byte");
        check.Expect(RustHost.cxrs_alloy_loose_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyBindTerms>()
                  && RustHost.cxrs_alloy_loose_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyLitTerms>()
                  && RustHost.cxrs_alloy_loose_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyNativeTerms>()
                  && RustHost.cxrs_alloy_loose_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloyLooseField>(),
                     "a loose fill's bind, lit and native terms and its members mirror Rust's byte for byte");
        check.Expect(RustHost.EffectSizesMatch(), "every effect's terms and their call mirror Rust's byte for byte");
        check.Expect(RustHost.cxrs_alloy_dispatch_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyDispatchTerms>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyTableTerms>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyDispatchFrame>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloyDispatchImages>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(4) == (nuint)Unsafe.SizeOf<RustAlloyDispatchCall>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(5) == (nuint)Unsafe.SizeOf<RustAlloyDispatchNew>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(6) == (nuint)Unsafe.SizeOf<RustAlloyStaged>()
                  && RustHost.cxrs_alloy_dispatch_abi_size(7) == (nuint)sizeof(RustAlloyEffectDispatch),
                     "a shading dispatch's terms, resources, call and answer mirror Rust's byte for byte");
        check.Expect(RustHost.cxrs_alloy_sky_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloySkyPassFrame>()
                  && RustHost.cxrs_alloy_sky_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloySkyDome>()
                  && RustHost.cxrs_alloy_sky_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloySkyPassOut>()
                  && RustHost.cxrs_alloy_sky_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloySkyPassLists>(),
                     "the sky pass's frame, dome, answer and lists mirror Rust's byte for byte");
        // --- ...and the opaque world pass's (cx_alloy::world), which draws with the same machinery
        check.Expect(RustHost.cxrs_alloy_world_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyWorldFrame>()
                  && RustHost.cxrs_alloy_world_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyWorldBind>()
                  && RustHost.cxrs_alloy_world_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyWorldBatch>()
                  && RustHost.cxrs_alloy_world_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloyWorldOut>()
                  && RustHost.cxrs_alloy_world_abi_size(4) == (nuint)Unsafe.SizeOf<RustAlloyWorldLists>()
                  && RustHost.cxrs_alloy_world_abi_size(5) == (nuint)Unsafe.SizeOf<RustAlloyWorldPush>(),
                     "the world pass's frame, bind, batch, answer, lists and push mirror Rust's byte for byte");
        // --- ...and the layered caster loop's (cx_alloy::caster)
        check.Expect(RustHost.cxrs_alloy_caster_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyCasterFrame>()
                  && RustHost.cxrs_alloy_caster_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyCasterBatch>()
                  && RustHost.cxrs_alloy_caster_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyCasterBind>()
                  && RustHost.cxrs_alloy_caster_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloyCasterOut>()
                  && RustHost.cxrs_alloy_caster_abi_size(4) == (nuint)Unsafe.SizeOf<RustAlloyCasterLists>(),
                     "the caster loop's frame, batch, bind, answer and lists mirror Rust's byte for byte");
        check.Expect(RustHost.cxrs_alloy_caster_layers_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyCasterCuts>()
                  && RustHost.cxrs_alloy_caster_layers_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyCasterLayersOut>(),
                     "the caster cut blocks and layer clears' inputs and answer mirror Rust's byte for byte");
        // --- the CX sky engine resolves from its embedded text, whatever the bridge's knobs and the chain say
        string? engineText = VanillaShader.ChainText(ShdEngine);
        check.Expect(engineText != null && VanillaShader.InChain(ShdEngine)
                  && engineText.Contains("#pragma cx_pass", StringComparison.Ordinal)
                  && engineText.Contains("#pragma cx_pass probe cx_se_pano", StringComparison.Ordinal)
                  && engineText.Contains("#pragma cx_image", StringComparison.Ordinal)
                  && !engineText.Contains("#include", StringComparison.Ordinal),
                     "cx_skyengine reads as a native stage from its embedded text, its passes and images declared and every include expanded");
        check.Expect(VanillaShader.InChain("cx_se_weather") && VanillaShader.InChain("cx_se_view") && !VanillaShader.InChain("cx_se_nosuchpass"),
                     "the engine's passes resolve embedded, and a name no file answers does not");
        check.Expect(StageResources.Fits(ShdEngine[StageResources.Prefix.Length..])
                  && ShdEngine.StartsWith(StageResources.Prefix, StringComparison.Ordinal),
                     "the engine's dome is the native version of a stage the sky host can name");
        log.Info(check.Ok ? "SkyStage.SelfCheck: passed" : "SkyStage.SelfCheck: FAILED");
        SkyEngine.SelfCheck(log);
    }
}
