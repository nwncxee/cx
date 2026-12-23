using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>A module's own stages, an author's overrides, a texture that is not there, the arena they all share, and what a program keeps in it.</summary>
    private static void OracleHosted(OracleRun r)
    {
        OracleContent(r);
        OracleSky(r);
        OracleNativeStage(r);
        OracleOverrides(r);
        OracleTextureStates(r);
        OracleArena(r);
        OracleReuse(r);
        OracleSkyPass(r);
        OracleNativeAllocates(r);
        OracleNativeTerms(r);
    }

    /// <summary><paramref name="text"/> as the renderer would hold it once built.</summary>
    private static VkProg? OracleHostedProg(OracleRun r, string name, VkProgramText text, bool lit)
    {
        r.To.Check.Expect(text.Error == null, $"{name} translates ({text.Error})");
        if (text.Error != null) return null;
        r.Hosted = (name, text);
        VkProg? p;
        try { p = VkProgOf(r.Vk, new ProgGot(0, Made: true, Embedded: false, Lost: []), lit); }
        finally { r.Hosted = null; }
        r.To.Check.Expect(p != null, $"{name} builds");
        return p;
    }

    /// <summary>The states a hosted stage is filled in: the inputs all there, all missing, and a probe's face.</summary>
    private static IEnumerable<OracleState> OracleHostedStates => OracleStates.Where(st => st.Name is "on" or "off" or "capture");

    // --- content pairs

    /// <summary>The hand-written pairs: one with its own vertex half, parameters and maps, one that reads the frame behind it, one
    /// unlit, one lit after the stock lighting, and one naming the engine's own globals.</summary>
    private static readonly (string Vs, string Fs)[] OraclePairs =
        [("cx_fixvs", "cx_fixture"), ("cx_fixfbv", "cx_fixfbf"), (OracleStockVs, "cx_fixunlit"), (OracleStockVs, "cx_fixpost"), ("cx_fixengv", "cx_fixeng")];

    /// <summary>The name the stock vertex half goes by here, for a pair with a fragment half of its own alone.</summary>
    private const string OracleStockVs = "oracle_vs";

    private static void OracleContent(OracleRun r)
    {
        var progs = new List<(string Name, VkProg P)>();
        VkProg? caster = null;
        foreach ((string vs, string fs) in OraclePairs)
        {
            VkProgramText[] texts = HostedFixture.Pair(vs, fs, n => n == OracleStockVs ? ContentStage.Stock.Vs : ContentStage.FixtureText(n));
            foreach (ContentVariant v in Enum.GetValues<ContentVariant>())
            {
                string name = $"content {fs} {v}";
                if (texts[(int)v].Error is { } why) { r.To.Say("refused", name, why); continue; }
                if (OracleHostedProg(r, name, texts[(int)v], lit: true) is not { } p) continue;
                VkContentDress(p, OracleFeat, v, ContentPrograms.Epoch(OracleFeat), -1, -1);
                if (v == ContentVariant.CasterLayer && p.BlockBytes > 0) caster ??= p;
                progs.Add((name, p));
                OraclePlan(r, name, p);
            }
        }
        foreach (OracleState st in OracleHostedStates)
        {
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            foreach ((string name, VkProg p) in progs) OracleWorldBind(r, $"{name}, {st.Name}", p);
            r.To.Check.Expect(caster != null, "a pair casts by a program of its own");
            if (caster == null) continue;
            int key = VkContentKey(OracleFeat, ContentVariant.CasterLayer);
            _vkc.Content[key] = caster;
            foreach (int dither in (int[])[0, 1])
            {
                string name = $"content caster, dither {dither}, {st.Name}";
                bool made = false, compiling = false;
                int loose = -1, eng = -1;
                r.To.Taps(name, () => made = VkContentCasterPrepare(r.Cl, OracleFeat, dither, 2048, out _, out _, out _, out _, out loose, out eng, out compiling));
                r.Cl.TakePending();
                r.To.Check.Expect(made && !compiling && loose >= 0, $"{name} is staged");
                r.To.Say("arena", name, eng < 0 ? "loose" : "loose, engine");
            }
            _vkc.Content.Remove(key);
        }
    }

    /// <summary>A pair no material registered.</summary>
    private const int OracleFeat = 0x7FFF00;   // not-an-offset: a synthetic feature number

    // --- sky domes

    private static readonly byte[] OracleSkyMtr = Encoding.ASCII.GetBytes("customshadervs cx_fixskyv\ncustomshaderfs cx_fixskyf\nparameter float fSkyScale 0.75\nparameter float vSkyTint 0.3 0.5 0.7 0.9\n");

    /// <summary>The parameters the fixture pair declares, vertex half first, in the lanes its text numbers.</summary>
    private static readonly ContentStage.Param[] OracleSkyParams =
        [new("fSkyScale", ContentStage.ParamKind.Float, 0), new("vSkyTint", ContentStage.ParamKind.Vec4, 1)];

    private static void OracleSky(OracleRun r)
    {
        var progs = new List<(string Name, VkProg P)>();
        if (VkGet(r.Vk, ProgId.SkyDome) is { } stock) progs.Add(("sky, stock", stock));
        if (OracleHostedProg(r, "sky, hosted", HostedFixture.Sky("cx_fixskyv", "cx_fixskyf", false, ContentStage.FixtureText, r.Log), lit: false) is { } hosted)
        {
            foreach (ContentStage.Param p in OracleSkyParams) r.To.Check.Expect(VkHas(hosted, $"cxSkyP{p.Lane}"), $"the hosted sky takes {p.Name} in lane {p.Lane}");
            hosted.SkyParams = OracleSkyParams;
            progs.Add(("sky, hosted", hosted));
        }
        r.To.Check.Expect(progs.Count == 2, "both skies build");
        foreach ((string name, VkProg p) in progs) OraclePlan(r, name, p);
        foreach (OracleState st in OracleHostedStates)
        {
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            foreach (bool authored in (bool[])[true, false])
            {
                SkyTexUnits tex = default;
                (tex[0], tex[1], tex[10]) = authored ? (OracleTexA, OracleTexB, OracleTexNoise) : (OracleTexNone, OracleTexParked, 0);
                pins.Hold((_skTint[0], _skAlpha[0], _skTexMask[0], _skMtr[0], _skObj[0], _skTex[0]),
                          v => (_skTint[0], _skAlpha[0], _skTexMask[0], _skMtr[0], _skObj[0], _skTex[0]) = v,
                          (new Vector3(0.6f, 0.7f, 0.8f), 0.55f, authored ? 0x403 : 0, authored ? MtrDef.Parse(OracleSkyMtr, "oracle") : null, 0u, tex));   // not-an-offset: texture unit bits
                foreach ((string sky, VkProg p) in progs) OracleDome(r, $"{sky}{(authored ? "" : ", nothing authored")}, {st.Name}", p);
            }
        }
    }

    /// <summary>Dome 0 as the sky pass fills it, and its own images.</summary>
    private static void OracleDome(OracleRun r, string name, VkProg p)
    {
        Matrix4x4 vp = r.Vp;
        byte[] block = new byte[p.BlockBytes];
        r.To.Taps(name, () => r.To.Check.Expect(VkSkyFill(p, 0, in vp, r.Viewport, block), $"{name} is filled"));
        var own = new ImageBinding[VkBackend.SampledSlots];
        var img = new ImageBinding[VkBackend.ImageSlots];
        int no = 0, ni = 0;
        VkRustOwn(p, _vkc, own, ref no, img, ref ni);
        r.To.Say("own", name, OracleBinds(r, default, default, OracleOwn(p, own.AsSpan(0, no), _skTex[0]), img.AsSpan(0, ni)));
    }

    // --- a native stage: its images, its passes, and a sky that reads them

    /// <summary>A native sky with a volume filled once, a history pair and a table written every frame.</summary>
    private static string? OracleNativeText(string resref) => resref switch
    {
        "cx_oracle_sky" => """
            #pragma cx_image cxVolume tex3d 32 32 32 rgba8 mips
            #pragma cx_image cxHist view 2 rgba16f history
            #pragma cx_image cxBand tex2d 64 32 rgba16f
            #pragma cx_pass once oracle_vol cxVolume
            #pragma cx_pass frame oracle_hist cxHist
            #pragma cx_pass frame oracle_band cxBand
            #pragma cx_overlay cxHist
            uniform sampler3D cxVolume;
            uniform sampler2D cxHist;
            uniform sampler2D cxHist_prev;
            uniform sampler2D cxBand;
            uniform vec3 cxEye;
            uniform ivec2 cxView;
            uniform int cxFrame, cxFresh;
            void main()
            {
                vec3 dir = normalize(vPosWorld - cxEye);
                vec2 at = gl_FragCoord.xy / vec2(max(cxView, ivec2(1)));
                vec3 c = texture(cxVolume, dir).rgb + texture(cxHist, at).rgb + texture(cxHist_prev, at).rgb + texture(cxBand, at).rgb;
                gl_FragColor = vec4(c * float(cxFrame + cxFresh), 1.0);
            }
            """,
        "oracle_vol" => """
            layout(local_size_x = 4, local_size_y = 4, local_size_z = 4) in;
            layout(rgba8) uniform image3D cxVolume;
            void main() { imageStore(cxVolume, ivec3(gl_GlobalInvocationID), vec4(1.0)); }
            """,
        "oracle_hist" => """
            layout(local_size_x = 8, local_size_y = 8) in;
            layout(rgba16f) uniform image2D cxHist;
            uniform sampler2D cxHist_prev;
            uniform int cxFrame, cxFresh;
            uniform mat4 cxInvVp, cxPrevVp;
            void main()
            {
                ivec2 at = ivec2(gl_GlobalInvocationID.xy);
                vec4 was = cxFresh != 0 ? vec4(float(cxFrame)) : texelFetch(cxHist_prev, at, 0);
                imageStore(cxHist, at, cxPrevVp * (cxInvVp * was));
            }
            """,
        "oracle_band" => """
            layout(local_size_x = 8, local_size_y = 8) in;
            layout(rgba16f) uniform image2D cxBand;
            uniform sampler3D cxVolume;
            void main()
            {
                imageStore(cxBand, ivec2(gl_GlobalInvocationID.xy), textureLod(cxVolume, vec3(0.5), 2.0) * moduleTimeIntoTransition);
            }
            """,
        "cx_oracle_table" => """
            #pragma cx_image cxTable tex2d 16 16 rgba16f
            #pragma cx_pass frame oracle_table cxTable
            uniform sampler2D cxTable;
            void main() { gl_FragColor = texture(cxTable, vec2(0.5)); }
            """,
        "cx_oracle_terms" => """
            #pragma cx_image cxGlow view 2 rgba16f
            #pragma cx_pass frame oracle_glow cxGlow
            #pragma cx_overlay cxGlow
            uniform sampler2D cxGlow;
            uniform mat4 cxInvVp, cxPrevVp;
            uniform vec3 cxEye;
            uniform ivec2 cxView;
            uniform int cxFrame, cxMain, cxFresh, cxOverlay;
            void main()
            {
                vec4 was = cxPrevVp * (cxInvVp * vec4(gl_FragCoord.xy / vec2(cxView), 0.5, 1.0));
                gl_FragColor = texture(cxGlow, was.xy) + vec4(cxEye * float(cxFrame), float(cxMain + cxFresh + cxOverlay));
            }
            """,
        "oracle_glow" => """
            layout(local_size_x = 8, local_size_y = 8) in;
            layout(rgba16f) uniform image2D cxGlow;
            void main() { imageStore(cxGlow, ivec2(gl_GlobalInvocationID.xy), vec4(1.0)); }
            """,
        // the sky engine's block, declared through a macro as the sky engine's own passes declare it
        "oracle_table" => """
            #define ORACLE_SKY layout(std140, binding = 7) uniform CxSky { vec4 cxSkyV[261]; }
            ORACLE_SKY;
            layout(local_size_x = 8, local_size_y = 8) in;
            layout(rgba16f) uniform image2D cxTable;
            uniform int cxFrame;
            void main() { imageStore(cxTable, ivec2(gl_GlobalInvocationID.xy), cxSkyV[3] * float(cxFrame) * moduleTimeIntoTransition); }
            """,
        _ => null,
    };

    /// <summary>A native stage whose pass reads the sky engine's block beside the engine's and its own.</summary>
    private static void OracleSkyPass(OracleRun r) => HostedFixture.Over(OracleNativeText, () =>
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, OracleFrame);
        VkArenaRewind();
        int stage = StageResources.Declare("cx_oracle_table", r.Log);
        Matrix4x4 vp = r.Vp;
        StageResources.NoteView(r.Viewport, &vp, _eyePos);
        StageResources.Use(stage);
        const string Name = "native passes, the sky's block";
        OracleSet(r, Name, cl => r.To.Taps(Name, () => StageResources.VkRun(r.Vk, cl, r.Viewport, capturing: false, r.Log)));
        StageResources.Fail(stage, "the oracle stands it down", null);
        VkArenaRewind();
        return 0;
    });

    private static void OracleNativeStage(OracleRun r) => HostedFixture.Over(OracleNativeText, () =>
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, _frameSeq);
        // the halves of a history pair are made under one name
        pins.Hold(r.Vk.Fake!.Numbered, v => r.Vk.Fake.Numbered = v, true);
        VkArenaRewind();
        int stage = StageResources.Declare("cx_oracle_sky", r.Log);
        Matrix4x4 vp = r.Vp;
        // both frames fill one arena, so the second reads the engine's block the first uploaded
        var sent = new List<(long At, byte[] Bytes)>();
        for (int frame = 0; frame < 2; frame++)
        {
            _frameSeq = OracleFrame + frame;
            StageResources.NoteView(r.Viewport, &vp, _eyePos);
            StageResources.Use(stage);
            string name = $"native passes, {(frame == 0 ? "first" : "next")} frame";
            OracleSet(r, name, cl => r.To.Taps(name, () => StageResources.VkRun(r.Vk, cl, r.Viewport, capturing: false, r.Log)), sent);
        }
        VkProgramText? text = RustHost.SkyText(SkyStage.Names("", "oracle_sky", false, true), StageResources.VkImageList(stage, -1), VulkanToolchain.ScalarBlocks);
        r.To.Check.Expect(text != null, "the native sky has a text");
        if (text == null || OracleHostedProg(r, "sky, native", text, lit: false) is not { } p) return 0;
        VkStageAttach(p, stage, -1);
        OraclePlan(r, "sky, native", p);
        OracleDome(r, "sky, native, on", p);
        StageResources.Fail(stage, "the oracle stands it down", null);
        OracleDome(r, "sky, native, stood down", p);
        return 0;
    });

    /// <summary>A native stage's own passes take nothing from the heap once its images are made.</summary>
    private static void OracleNativeAllocates(OracleRun r) => HostedFixture.Over(OracleNativeText, () =>
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, _frameSeq);
        int stage = StageResources.Declare("cx_oracle_sky", r.Log);
        Frames(2);
        AllocMark before = AllocMark.Start();
        int ran = Frames(8);
        long took = before.Delta();
        r.To.Check.Expect(ran == 8 && took == 0, $"a native stage's passes allocate nothing ({took} bytes over 8 frames, {ran} ran)");
        StageResources.Fail(stage, "the oracle stands it down", null);
        VkArenaRewind();
        return 0;

        int Frames(int n)
        {
            int ran = 0;
            Matrix4x4 vp = r.Vp;
            for (int f = 0; f < n; f++)
            {
                _frameSeq++;
                VkArenaRewind();
                StageResources.NoteView(r.Viewport, &vp, _eyePos);
                StageResources.Use(stage);
                StageResources.VkRun(r.Vk, r.Cl, r.Viewport, capturing: false, null);
                if (_vkc.ArenaUsed > 0) ran++;
                r.Cl.Reset();
            }
            return ran;
        }
    });

    /// <summary>The frame terms of a native stage, all eight, in its sky's block and in the same program bound as a batch's:
    /// before the stage's passes ran, after them, and in a capture. Oracle: the view, the frame and the eye the stage was told.</summary>
    private static void OracleNativeTerms(OracleRun r) => HostedFixture.Over(OracleNativeText, () =>
    {
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, OracleFrame - 1);
        VkArenaRewind();
        int stage = StageResources.Declare("cx_oracle_terms", r.Log);
        VkProgramText? text = RustHost.SkyText(SkyStage.Names("", "oracle_terms", false, true), StageResources.VkImageList(stage, -1), VulkanToolchain.ScalarBlocks);
        r.To.Check.Expect(text != null, "the native stage of every frame term has a text");
        if (text == null || OracleHostedProg(r, "a native stage of every frame term", text, lit: false) is not { } p) return 0;
        VkStageAttach(p, stage, -1);
        LooseMember[] members = VkMembers(p);
        int declared = OracleFrameTerms.Count(n => Array.Exists(members, m => m.Name == n));
        r.To.Check.Expect(declared == OracleFrameTerms.Length, $"the native stage declares every frame term ({declared} of {OracleFrameTerms.Length})");
        if (declared != OracleFrameTerms.Length) return 0;

        Matrix4x4 vp = r.Vp, last = r.Proj;
        Matrix4x4* told = stackalloc[] { last, vp };
        StageResources.NoteView(r.Viewport, &told[0], _eyePos);
        _frameSeq = OracleFrame;
        StageResources.NoteView(r.Viewport, &told[1], _eyePos);
        StageResources.Use(stage);

        VkWorldBegin(WorldKindGbuf);
        int before = Bind("ahead of the stage's passes", main: 1, ran: 0);
        StageResources.VkRun(r.Vk, r.Cl, r.Viewport, capturing: false, r.Log);
        r.Cl.Reset();
        int after = Bind("behind the stage's passes", main: 1, ran: 1);
        r.To.Check.Expect(after > before, "a native program bound again in a pass takes a new block when its frame terms moved");
        r.To.Check.Expect(VkStageLoose(p, in vp, r.Viewport, OracleNear, OracleFar) == after, "...and keeps it while they stand");
        _capturing = true;
        Bind("in a capture", main: 0, ran: 1);
        _vkWorld.Collecting = false;
        StageResources.Fail(stage, "the oracle stands it down", null);
        VkArenaRewind();
        return 0;

        int Bind(string when, int main, int ran)
        {
            int at = VkStageLoose(p, in vp, r.Viewport, OracleNear, OracleFar);
            r.To.Check.Expect(at >= 0, $"the native program is bound {when}");
            if (at < 0) return at;
            Holds($"a batch {when}", _vkc.ArenaBytes.Slice(at, p.BlockBytes), main, ran);
            byte[] sky = new byte[p.BlockBytes];
            r.To.Check.Expect(VkSkyFill(p, 0, in vp, r.Viewport, sky), $"the native sky is filled {when}");
            Holds($"the sky {when}", sky, main, ran);
            return at;
        }
        void Holds(string what, ReadOnlySpan<byte> block, int main, int ran)
        {
            Is(what, block, "cxFrame", [OracleFrame]);
            Is(what, block, "cxMain", [main]);
            Is(what, block, "cxFresh", [ran]);
            Is(what, block, "cxOverlay", [ran]);
            Is(what, block, "cxView", [OracleW, OracleH]);
            Is(what, block, "cxEye", [33f, 21f, 9f]);
            Is(what, block, "cxPrevVp", MemoryMarshal.CreateReadOnlySpan(ref last.M11, 16));
            Matrix4x4 back = MemoryMarshal.Read<Matrix4x4>(Of(block, "cxInvVp")) * vp, one = Matrix4x4.Identity;
            float off = 0f;
            for (int i = 0; i < 16; i++) off = MathF.Max(off, MathF.Abs(back[i / 4, i % 4] - one[i / 4, i % 4]));
            r.To.Check.Expect(off < 1e-3f, $"cxInvVp undoes the view in {what} (off by {off})");
        }
        void Is<T>(string what, ReadOnlySpan<byte> block, string name, ReadOnlySpan<T> want) where T : unmanaged
            => r.To.Check.Expect(Of(block, name).SequenceEqual(MemoryMarshal.AsBytes(want)),
                                 $"{name} is {string.Join(' ', want.ToArray())} in {what} (got {string.Join(' ', MemoryMarshal.Cast<byte, T>(Of(block, name)).ToArray())})");
        ReadOnlySpan<byte> Of(ReadOnlySpan<byte> block, string name)
        {
            LooseMember m = Array.Find(members, m => m.Name == name);
            return block.Slice(m.Offset, m.Bytes);
        }
    });

    /// <summary>What a native stage may read of the frame, by the names <c>docs/shader-overrides.md</c> gives.</summary>
    private static readonly string[] OracleFrameTerms = ["cxFrame", "cxMain", "cxFresh", "cxInvVp", "cxPrevVp", "cxEye", "cxView", "cxOverlay"];

    // --- an author's overrides

    /// <summary>An unlit stage of an author's own: <c>uLodBias</c> renamed, <c>uAlphaCut</c> dropped, <c>uViz</c> a float and
    /// <c>uSkyFog</c> an int, the probe a flat map, the noise a volume, and a uniform nobody knows.</summary>
    private const string OracleOwnFs = """
        #version 460 core
        in vec2 vUV;
        flat in float vAlpha;
        uniform sampler2D uTex;
        uniform sampler2D uProbe;
        uniform sampler3D uNoise;
        uniform float uMyBias;
        uniform float uViz;
        uniform int uSkyFog;
        uniform vec3 uTint;
        uniform vec4 uMine;
        layout(location = 0) out vec4 frag;
        void main()
        {
            vec4 c = texture(uTex, vUV, uMyBias) + texture(uProbe, vUV) + texture(uNoise, vec3(vUV, uViz));
            frag = vec4(c.rgb * uTint, vAlpha) + uMine * float(uSkyFog);
        }
        """;

    private static void OracleOverrides(OracleRun r)
    {
        VkProg? own = HostedFixture.Over(n => n == ShdFullbrightFs ? OracleOwnFs : null, () => VkGet(r.Vk, ProgId.Fullbright));
        r.To.Check.Expect(own != null && VkHas(own, "uMyBias") && !VkHas(own, "uAlphaCut"),
                          "the author's unlit stage is the one that is built");
        // a sampler nobody knows refuses the whole stage, and the shipped one stands in its place
        string unknown = OracleOwnFs.Replace("uniform sampler2D uProbe;", "uniform sampler2D uProbe; uniform sampler2D uMyMap;").Replace("+ texture(uProbe, vUV)", "+ texture(uProbe, vUV) + texture(uMyMap, vUV)");
        VkProg? refused = HostedFixture.Over(n => n == ShdFullbrightFs ? unknown : null, () => VkGet(r.Vk, ProgId.Fullbright));
        r.To.Say("refused", "author's unlit with an unknown sampler", refused == null ? "nothing is drawn" : VkHas(refused, "uMyBias") ? "it stands" : "the shipped stage stands in");
        // the shipped dispatch with one of its terms under another name
        string shipped = ShaderSource.Get("cx_defshadow_cs.glsl");
        string renamed = shipped.Replace("uInvVp", "uMyInvVp", StringComparison.Ordinal);
        r.To.Check.Expect(renamed != shipped, "the shadow record's dispatch declares uInvVp");
        if (own == null) return;
        OraclePlan(r, "author's unlit", own);
        VkDefStage? record = HostedFixture.Over(n => n == "cx_defshadow_cs" ? renamed : null, () => OracleDispatch(r, "author's shadow record", () => VkDefReflection(SlotPrograms.Dispatch(r.Vk, RustHost.PassDeferred, 0))));
        r.To.Check.Expect(record != null && record.Members.Any(m => m.Name == "uMyInvVp"), "the author's shadow record is the one that is built");
        foreach (OracleState st in OracleHostedStates)
        {
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            OracleWorldBind(r, $"author's unlit, {st.Name}", own);
            if (record != null && !st.Capturing) OracleDeferred(r, st, 0, $"author's shadow record, {st.Name}", record);
        }
    }

    // --- a diffuse that is not there

    private static void OracleTextureStates(OracleRun r)
    {
        VkProg? unlit = VkGet(r.Vk, ProgId.Fullbright), lit = VkGet(r.Vk, ProgId.Lit);
        r.To.Check.Expect(unlit != null && lit != null, "the unlit and the lit program build");
        if (unlit == null || lit == null) return;
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        VkArenaRewind();
        foreach ((string what, int tex) in ((string, int)[])[("another texture", OracleTexB), ("a texture still waiting", OracleTexParked), ("a texture nobody knows", OracleTexNone), ("no texture", 0)])
        {
            OracleWorldBind(r, $"unlit, {what}", unlit, tex);
            OracleWorldBind(r, $"lit, {what}", lit, tex);
        }
        // a frame's image that is not there leaves its reader the stand-in, never a null image
        static bool Live(VkSampledKind k) => VkFrameImage(k, 0, _vkc, out _);
        r.To.Check.Expect(Live(VkSampledKind.TexUnitNoise) && Live(VkSampledKind.LightRec), "the frame's noise and light record are bound while they are there");
        pins.Hold(HeldInputs.S.Noise, v => HeldInputs.S.Noise = v, OracleTexParked);
        pins.Hold(_vkdef.LightRec, v => _vkdef.LightRec = v, default);
        r.To.Check.Expect(!Live(VkSampledKind.TexUnitNoise) && !Live(VkSampledKind.LightRec), "a noise texture that waits, and a light record nothing wrote, are not");
    }

    // --- the arena

    private static void OracleArena(OracleRun r)
    {
        VkProg? lit = VkGet(r.Vk, ProgId.Lit), depth = VkGet(r.Vk, ProgId.Depth);
        r.To.Check.Expect(lit != null && depth != null, "the lit and the depth program build");
        if (lit == null || depth == null) return;
        VkColourState s = _vkc;
        Matrix4x4 vp = r.Vp, other = r.Proj;
        using UniformPins pins = OraclePins(r, OracleStates[0]);
        pins.Hold(_frameSeq, v => _frameSeq = v, _frameSeq);
        pins.Hold(s.Align, v => s.Align = v, s.Align);
        foreach (int align in (int[])[16, 64, 256])
        {
            s.Align = align;
            VkArenaRewind();
            Say($"align {align}", $"{VkArena(stackalloc byte[5])} {VkArena(stackalloc byte[7])} {VkArena(default)} {VkArena(stackalloc byte[align])} {VkArena(stackalloc byte[1])}, used {s.ArenaUsed}");
        }
        VkArenaRewind();
        Say("one program, one view twice, another, the first again", $"{Stage(depth, in vp)} {Stage(depth, in vp)} {Stage(depth, in other)} {Stage(depth, in vp)}, used {s.ArenaUsed}");
        VkArenaRewind();
        Say("the same view once rewound", $"{Stage(depth, in vp)}, used {s.ArenaUsed}");
        _frameSeq++;
        Say("the same view in the next frame, not rewound", $"{Stage(depth, in vp)}, used {s.ArenaUsed}");

        VkArenaRewind();
        Say("two lit binds share one pass block", $"{Bind(lit, in vp)}; {Bind(lit, in vp)}, used {s.ArenaUsed}");
        Say("the pass block, asked for from past it", $"{VkArenaPass()} {PassSince(s.PassAt + 1)} {VkArenaPass()}");
        int before = s.PassAt;
        _ps.Stamp++;
        Say("the pass block, staged anew by its writer", $"{before} {VkArenaPass()} {VkArenaPass()}");
        VkProbeState probe = _vkProbe;
        probe.View.Mips = 4;
        Say("the pass block, the probe remade", $"{VkArenaPass()} mips {BitConverter.ToSingle(s.ArenaBytes[(s.PassAt + PbProbeMips)..]).ToString("R", CultureInfo.InvariantCulture)}");
        Say("the engine block twice", $"{VkEngine()} {VkEngine()}");
        int mark = s.ArenaUsed;
        VkWorldAbandon(mark);
        Say("a pass abandoned past both", $"{s.PassAt} {s.EngineAt}");
        VkWorldAbandon(s.EngineAt);
        Say("a pass abandoned from the engine block on", $"{s.PassAt} {s.EngineAt}, then {VkArenaPass()} {VkEngine()}");
        VkWorldAbandon(0);
        Say("a pass abandoned from the start", $"{s.PassAt} {s.EngineAt}, then {VkArenaPass()} {VkEngine()}");

        VkArenaRewind();
        s.ArenaUsed = ArenaCap - 256;
        Say("the last slice, then one byte more", $"{VkArena(stackalloc byte[256])} {VkArena(stackalloc byte[1])}, used {s.ArenaUsed}");
        Say("full: the engine block, asked for twice", $"{VkEngine()} {VkEngine()}, remembered {s.EngineAt}");
        Say("full: the pass block", $"{VkArenaPass()}, remembered {s.PassAt}");
        Say("full: a loose block, twice", $"{Stage(depth, in vp)} {Stage(depth, in vp)}, remembered {depth.LooseAt}");
        Say("full: a lit bind", Bind(lit, in vp));
        VkWorldBegin(WorldKindGbuf);
        Say("full: a bind the world pass gathers", $"{VkWorldBind(_vkWorld, s, lit, lit.Rust, OracleTexA, in vp, r.Viewport, OracleNear, OracleFar)}, {_vkWorld.NBinds} gathered");
        _vkWorld.Collecting = false;
        VkArenaRewind();
        Say("rewound: the same bind", Bind(lit, in vp));
        VkArenaRewind();

        void Say(string name, string value) => r.To.Say("arena", name, value);

        int Stage(VkProg p, in Matrix4x4 view) => VkStageLoose(p, in view, r.Viewport, OracleNear, OracleFar);

        string Bind(VkProg p, in Matrix4x4 view)
            => $"{VkStageProgram(p, in view, r.Viewport, OracleNear, OracleFar, out int loose, out int pass)} {loose} {pass}";
    }
}
