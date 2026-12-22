using System;
using System.Numerics;
using System.Runtime.CompilerServices;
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
    /// <see cref="ShaderResource.Tokens"/> entry: the splice runs BEFORE token expansion, so a marker naming
    /// a token would ask the resource chain for a file called <c>$SKYFS$</c>.</summary>
    private const string FsToken = "$SKYFS$";
    /// <summary>The CX sky engine's dome: a native sky stage hosted here under <c>CX_NATIVE</c>, its text and the
    /// passes its <c>#pragma cx_pass</c> lines name embedded (<c>cx_se_*.glsl</c>) rather than read off the resource
    /// chain. A content file of this resref overrides it like any other.</summary>
    internal const string ShdEngine = "cx_skyengine";
    /// <summary>The engine's libraries' prefix: <c>cx_se_*</c>, read from the embedded text as the engine is.</summary>
    internal const string ShdLibPrefix = "cx_se_";

    /// <summary>Cached sky stage pairs per session; 32 leaves ample headroom beyond typical area packs while still
    /// bounding pathological thrashing.</summary>
    private const int MaxProgs = 32;

    /// <summary>The names a Vulkan session's entries go by, one per slot: no GL program exists behind them, and the
    /// Vulkan sky builds each from <see cref="Texts"/> through <see cref="Hosted"/>.</summary>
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

    /// <summary>The program for a material's custom fragment stage <paramref name="fs"/> (with stock vertex half).</summary>
    internal static uint Program(string fs) => Program("", fs);

    /// <summary>The program for a material's custom stage pair (<paramref name="vs"/>/<paramref name="fs"/>, either empty
    /// for stock), built on first sight and cached for the module. 0 when it cannot be built (logged there), which refuses
    /// the sky rather than drawing a dome whose whole look that stage was. Staging path: once per staged sky part per frame.</summary>
    internal static uint Program(string vs, string fs)
    {
        if (vs.Length == 0 && fs.Length == 0) return 0;
        string vsRef = vs.ToLowerInvariant(), fsRef = fs.ToLowerInvariant();
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
            if (!g.Progs[i].Engine && string.Equals(vsRef, g.Progs[i].Vs, StringComparison.OrdinalIgnoreCase)
                && string.Equals(fsRef, g.Progs[i].Fs, StringComparison.OrdinalIgnoreCase))
            {
                ref Entry hit = ref g.Progs[i];
                bool deadVs = hit.NatVsLive && !StageResources.Live(hit.NatVs);
                bool deadFs = hit.NatFsLive && !StageResources.Live(hit.NatFs);
                if (deadVs || deadFs) Replant(ref hit, deadVs, deadFs);
                if (hit.NatVsLive) StageResources.Use(hit.NatVs);
                if (hit.NatFsLive) StageResources.Use(hit.NatFs);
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
        if (e.NatVsLive) StageResources.Use(e.NatVs);
        if (e.NatFsLive) StageResources.Use(e.NatFs);
        string name = vsRef.Length > 0 ? (fsRef.Length > 0 ? $"{vsRef}/{fsRef}" : $"{vsRef}/stock") : fsRef;
        _log?.Info(e.NatVsLive || e.NatFsLive
            ? $"SkyStage: {name} hosted for the sky -- native stage in linear HDR"
            : $"SkyStage: {name} hosted for the sky");
        return e.Prog;
    }

    /// <summary>The CX sky engine's dome: <see cref="ShdEngine"/> hosted as a native fragment stage over the fullbright
    /// vertex stage, its text embedded (<see cref="VanillaShader.Owned"/>), built on first sight and cached for the
    /// module. A stage put away by <see cref="RetireEngine"/> is declared again here. 0 when it cannot run -- the
    /// table is full, the stage or its program would not build -- and then the latch is taken (said once): the
    /// area's own sky draws for the rest of the session. Staging path: once per staged sky per frame.</summary>
    internal static uint EngineProgram()
    {
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
        {
            if (!g.Progs[i].Engine) continue;
            ref Entry hit = ref g.Progs[i];
            if (hit.Failed) { SkyEngine.Latch(); return 0; }
            if (!StageResources.Live(hit.NatFs) && StageResources.Declare(ShdEngine, _log, embedded: true) != hit.NatFs)
                return EngineFailed(ref hit, "its native stage was declared afresh under another id");
            if (!StageResources.Live(hit.NatFs)) return EngineFailed(ref hit, "its native stage stood down (see the line above)");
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
        e.NatFs = StageResources.Declare(ShdEngine, _log, embedded: true);
        e.NatFsLive = true;
        if (!StageResources.Live(e.NatFs)) return EngineFailed(ref e, "its native stage would not declare (see the line above)");
        e.Prog = Build("", e.Fs, false, true, vkName);
        if (e.Prog == 0)
        {
            StageResources.Fail(e.NatFs, "the sky engine's program did not build (see the compile log above)", _log);
            return EngineFailed(ref e, "its program did not build");
        }
        StageResources.Use(e.NatFs);
        _log?.Info($"SkyStage: the CX sky engine ({ShdEngine}) hosted for the sky -- native stage in linear HDR");
        return e.Prog;
    }

    /// <summary>The engine cannot run this session: the latch taken, said once, the area's own sky drawn instead.</summary>
    private static uint EngineFailed(ref Entry e, string why)
    {
        bool said = e.Failed;
        e.Failed = true;
        e.Prog = 0;
        SkyEngine.Latch();
        if (!said)
            _log?.Always($"SkyStage: the CX sky engine is not drawn -- {why}. The area's own sky draws for the rest of the "
                       + "session (a new device or the next module tries again).");
        return 0;
    }

    /// <summary>The engine stopped drawing (switched off, or the server let it go): its images and passes go back
    /// (<see cref="StageResources.Retire"/>). The program stays cached, so switching back on costs no compile.</summary>
    internal static void RetireEngine()
    {
        var g = _gl;
        for (int i = 0; i < g.Count; i++)
            if (g.Progs[i].Engine && g.Progs[i].NatFs >= 0) StageResources.Retire(g.Progs[i].NatFs);
    }

    /// <summary>Move one entry off dead native half/halves and onto the plain stage the engine runs.</summary>
    private static void Replant(ref Entry e, bool deadVs, bool deadFs)
    {
        uint vkName = e.Prog;
        if (deadVs) e.NatVsLive = false;
        if (deadFs) e.NatFsLive = false;
        e.Prog = Build(e.Vs, e.Fs, e.NatVsLive, e.NatFsLive, vkName);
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
    /// native version: what a second backend needs to build the same dome. False for a program this cache does
    /// not hold.</summary>
    internal static bool Hosted(uint prog, out string vs, out string fs, out bool nativeVs, out bool nativeFs, out int stageVs, out int stageFs)
    {
        vs = ""; fs = ""; nativeVs = nativeFs = false; stageVs = stageFs = -1;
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
                return true;
            }
        return false;
    }

    /// <summary>What a build of sky pair <paramref name="vs"/>/<paramref name="fs"/> is called in the log.</summary>
    private static string What(string vs, string fs, bool native)
        => $"AlloyRenderer sky program ({(vs.Length > 0 ? vs + "/" : "")}{(fs.Length > 0 ? fs : "stock")}{(native ? ", native, linear HDR" : "")})";

    /// <summary>The sky pair's text for (<paramref name="vs"/>, <paramref name="fs"/>): custom vertex half hosted inside
    /// <c>cx_ownlit_vs</c> (or Alloy's fullbright VERTEX stage when <paramref name="vs"/> is empty) and <see cref="ShdFs"/>
    /// with <paramref name="fs"/> written into its <c>// $VANILLA-SKY</c> region. <paramref name="pair"/> prefers an
    /// override of either host, <paramref name="embedded"/> is the shipped pair a failed override falls back to. False
    /// (said once) when either content stage is not in the resource chain, which is no sky for this area.</summary>
    internal static bool Texts(string vs, string fs, bool nativeVs, bool nativeFs, out (string Vs, string Fs) pair, out (string Vs, string Fs) embedded)
    {
        pair = embedded = ("", "");
        if (vs.Length > ShaderResource.ResRefBytes || fs.Length > ShaderResource.ResRefBytes) return false;
        string hostVs = vs.Length == 0 ? "" : nativeVs ? StageResources.Prefix + vs : vs;
        string hostFs = fs.Length == 0 ? "" : nativeFs ? StageResources.Prefix + fs : fs;
        if (hostVs.Length == 0 && hostFs.Length == 0) return false;
        foreach (string resref in (ReadOnlySpan<string>)[hostVs, hostFs])
        {
            if (resref.Length > 0 && !VanillaShader.InChain(resref))
            {
                _log?.Always($"SkyStage: {resref}.shd is not in the resource chain (or alloy.vanillabridge=0) -- the "
                           + "sky cannot be compiled here and is NOT DRAWN (nothing else draws the sky since CX-87)");
                return false;
            }
        }
        string what = What(hostVs, hostFs, nativeVs || nativeFs);
        string evs, pvs;
        if (hostVs.Length > 0)
        {
            string baseEvs = ShaderStages.Source(AlloyRenderer.ShdLitVs);
            string baseVs = ShaderResource.Override(AlloyRenderer.ShdLitVs, _log) ?? baseEvs;
            if (!ReferenceEquals(baseVs, baseEvs)
                && !(RendererContract.RecordSafe(baseVs) && ShaderContract.SlotIndexSafe(baseVs) && RendererContract.BlocksSafe(baseEvs, baseVs)))
            {
                _log?.Info($"{what}: the {AlloyRenderer.ShdLitVs} override breaks vertex host contracts -- the sky takes the embedded vertex stage");
                baseVs = baseEvs;
            }
            string? regEvs = ContentPrograms.WithRegion(baseEvs, ContentPrograms.VsLib, VanillaShader.SkyVsMark, hostVs, hostFs, ContentPrograms.VsStub);
            string? regVs = ReferenceEquals(baseVs, baseEvs) ? regEvs
                           : ContentPrograms.WithRegion(baseVs, ContentPrograms.VsLib, VanillaShader.SkyVsMark, hostVs, hostFs, ContentPrograms.VsStub);
            if (regEvs == null) return false;
            if (regVs == null)
            {
                _log?.Info($"{what}: the {AlloyRenderer.ShdLitVs} override carries no {ContentPrograms.VsLib} region -- the sky takes the embedded vertex stage");
                regVs = regEvs;
            }
            evs = ShaderStages.AfterVersion(regEvs, AlloyRenderer.BindlessPrologue);
            pvs = ReferenceEquals(regVs, regEvs) ? evs : ShaderStages.AfterVersion(regVs, AlloyRenderer.BindlessPrologue);
            if (nativeVs)
            {
                bool same = ReferenceEquals(pvs, evs);
                evs = ShaderStages.WithDefine(evs, StageResources.NativeDefine);
                pvs = same ? evs : ShaderStages.WithDefine(pvs, StageResources.NativeDefine);
            }
        }
        else
        {
            evs = ShaderStages.Source(AlloyRenderer.ShdFullbrightVs);
            pvs = ShaderResource.Override(AlloyRenderer.ShdFullbrightVs, _log) ?? evs;
            if (!ReferenceEquals(pvs, evs) && !(RendererContract.RecordSafe(pvs) && ShaderContract.SlotIndexSafe(pvs)))
            {
                _log?.Info($"{what}: the {AlloyRenderer.ShdFullbrightVs} override does not declare the per-draw record -- the sky takes the embedded vertex stage");
                pvs = evs;
            }
        }
        string baseEfs = ShaderStages.Source(ShdFs);
        string baseFs = ShaderResource.Override(ShdFs, _log) ?? baseEfs;
        if (!ReferenceEquals(baseFs, baseEfs) && !RendererContract.BlocksSafe(baseEfs, baseFs))
        {
            _log?.Info($"{what}: the {ShdFs} override violates uniform block contracts -- the sky takes the embedded fragment stage");
            baseFs = baseEfs;
        }
        string marker = VanillaShader.Main + FsToken;
        if (hostFs.Length > 0 && !baseFs.Contains(marker, StringComparison.Ordinal))
        {
            _log?.Info($"{what}: the {ShdFs} override carries no whole-stage region -- the sky takes the embedded fragment stage");
            baseFs = baseEfs;
        }
        string efs, pfs;
        if (hostFs.Length > 0)
        {
            string skyLine = VanillaShader.SkyMark + hostFs + (hostVs.Length > 0 ? " " + hostVs : "");
            efs = baseEfs.Replace(marker, skyLine, StringComparison.Ordinal);
            pfs = ReferenceEquals(baseFs, baseEfs) ? efs : baseFs.Replace(marker, skyLine, StringComparison.Ordinal);
            if (nativeFs)
            {
                bool same = ReferenceEquals(pfs, efs);
                efs = ShaderStages.WithDefine(efs, StageResources.NativeDefine);
                pfs = same ? efs : ShaderStages.WithDefine(pfs, StageResources.NativeDefine);
            }
        }
        else
        {
            const string stockLine = "void CxVanMain() { CxVanOut = vec4(0.0, 0.0, 0.0, 1.0); }";
            const string stockSub = "void CxVanMain() { CxVanOut = CxWholeTexel * vec4(uTint, 1.0); }";
            efs = baseEfs.Replace(marker, "// stock sky fragment", StringComparison.Ordinal)
                         .Replace(stockLine, stockSub, StringComparison.Ordinal);
            pfs = ReferenceEquals(baseFs, baseEfs) ? efs
                : baseFs.Replace(marker, "// stock sky fragment", StringComparison.Ordinal)
                        .Replace(stockLine, stockSub, StringComparison.Ordinal);
        }
        pair = (pvs, pfs);
        embedded = (evs, efs);
        return true;
    }

    /// <summary>Content stage pair's GL program; on Vulkan, <paramref name="vkName"/> once its texts are verified in
    /// the chain, the Vulkan sky compiling them itself. 0 when it cannot be built (said here).</summary>
    private static uint Build(string vs, string fs, bool nativeVs, bool nativeFs, uint vkName)
        => Texts(vs, fs, nativeVs, nativeFs, out _, out _) ? vkName : 0;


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
            sb.Append(e.Fs.Length > 0 ? e.Fs : "stock").Append(e.Failed ? " REFUSED" : " hosted");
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
        check.Expect(litVs.Contains(ShaderSource.LibMark + ContentPrograms.VsLib + "\n"), "cx_ownlit_vs carries the vertex host library");
        check.Expect(ContentPrograms.WithRegion(litVs, ContentPrograms.VsLib, VanillaShader.SkyVsMark, "v", "f", ContentPrograms.VsStub)?.Contains(VanillaShader.SkyVsMark + "v f\n") == true,
            "cx_ownlit_vs takes a // $VANILLA-SKY-VS region");
        string skyEnv = AlloyRenderer.SkyEnvFs;
        check.Expect(skyEnv.Contains("texture0Bound") && skyEnv.Contains("lightAreaDiffuseDirection"),
            "cx_skyenv_f defines texture0Bound..10Bound and lightAreaDiffuseDirection");
        check.Expect(!skyEnv.Contains("gl_FrontFacing", StringComparison.Ordinal), "cx_skyenv_f never uses gl_FrontFacing");

        // --- the Vulkan dome's shared structs match Rust's (cx_alloy::colour, cx_alloy::sky)
        check.Expect(RustHost.cxrs_alloy_colour_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloyPlanEntry>()
                  && RustHost.cxrs_alloy_colour_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloyFrameBinds>()
                  && RustHost.cxrs_alloy_colour_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloyArena>(),
                     "the colour machinery's plan entry, frame binds and arena mirror Rust's byte for byte");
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
        check.Expect(VanillaShader.Owned(ShdEngine) && VanillaShader.Owned("CX_SE_LIB") && !VanillaShader.Owned(ShdFs)
                  && !VanillaShader.Owned("sky_fs") && !VanillaShader.Owned("cx_sky"),
                     "the engine and its cx_se_* libraries are CX's own stages, and nothing else is");
        string? engineText = VanillaShader.ChainText(ShdEngine);
        check.Expect(engineText != null && VanillaShader.InChain(ShdEngine)
                  && engineText.Contains("#pragma cx_pass", StringComparison.Ordinal)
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
