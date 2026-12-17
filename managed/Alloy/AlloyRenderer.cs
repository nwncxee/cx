using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The SERVICE -- hook install, the frame anchor, the pass-generation clock, the iterator's
/// suppression answer and the end-of-frame report. Alloy draws the whole 3D world; its lit program
/// is forward except for point lights, which a G-buffer twin and <see cref="DeferredLights"/> add (ADR 0029).
/// The frame path lives in the siblings: <c>.Table</c>, <c>.Enroll</c>, <c>.Frame</c>, <c>.Batches</c>.</summary>
public sealed unsafe partial class AlloyRenderer : IExtenderService
{
    internal const int LogEvery = 900;
    /// <summary>Frames before the FIRST period line. The 900-frame cadence is right for steady-state cost,
    /// but it is also the only proof this pass runs at all -- and at 900 a short session (or one that ends at
    /// a module unload) produces no line, which reads as "never armed" rather than "not yet". Report once
    /// early, then settle into the long cadence.</summary>
    internal const int FirstLogAt = 120;
    /// <summary>Ownership capacity; the surplus is not drawn, there being no engine walk behind a refusal. A
    /// ceiling that should not be reachable rather than a budget to tune: ~29x the parts a large stock area
    /// carries, ~400 bytes per slot (62.5MB resident). WHICH parts spill is a first-come-first-served hash
    /// walk, so ponytail: an area past even this flickers, and the fix is a deterministic near-to-far spill.</summary>
    internal const int MaxOwned = 163840, MaxVdos = 4096;
    /// <summary>Batch-sort texture keys: distinct diffuse textures the sort can separate. Overflow shares the
    /// last key, which costs batch size and nothing else -- the live flush key is the texture id -- but a
    /// saturated table makes that key a bucket every unseen texture shares, costing the sort its point.</summary>
    internal const int MaxMats = 16384;
    /// <summary>Floats per CxDraw record: std430 <c>mat4 + vec4 rot + vec4 amb + vec4 dif + vec4 emi + vec4
    /// pbr + vec4 spc + vec4 feat + mat4 prev + vec4 ext0..ext2</c> = 288 bytes, whose alignment (16) already
    /// divides the size, so the array stride is 288 with no padding.</summary>
    internal const int DrawFloats = 72;
    /// <summary>ADR 0026: where the three material-extension vec4s (<c>ext0..ext2</c>) start -- after
    /// <c>prev</c>, so no older field moved.</summary>
    internal const int ExtFloat = 60;
    /// <summary>ext2.w, the tile's fog-of-war term as HIDDEN (<c>1 - reveal</c>), so that <b>0 means
    /// explored</b>. The polarity is the whole point: a spare lane is zero in every record that does not write
    /// it, and carrying REVEAL made an unwritten 0 read as "never seen" -- the lit stage fogged the world to
    /// black.</summary>
    internal const int RevealFloat = ExtFloat + 11;
    /// <summary>Where <c>prev</c>, the previous frame's model matrix, starts in the record.</summary>
    internal const int PrevFloat = 44;
    /// <summary>Record slots the persistent buffer can hold -- one per ownership slot, plus the sky's reserved
    /// block immediately above them. The sky's parts are not in the ownership table (they are captured off the
    /// engine's matrix stack) and are restaged every pass, so they take a fixed block at the top.</summary>
    internal const int MaxRecords = MaxOwned + MaxSkyDraws;
    /// <summary>SSBO binding point of the per-draw block. Must match <c>DrawBufDecl</c>'s literal.</summary>
    internal const uint BindDraw = SsboSlots.Draw;
    /// <summary>SSBO binding of the Alloy pass's bone block; must match <c>BoneBufDecl</c>'s literal.</summary>
    internal const uint BindBones = SsboSlots.Bones;
    /// <summary>Last frame's bone block, read by the mover sweep alone.</summary>
    internal const uint BindBonesPrev = SsboSlots.BonesPrev;
    /// <summary>SSBO binding of the per-draw texture-handle block (8 uvec2 per record).</summary>
    internal const uint BindTexH = SsboSlots.TexH;
    /// <summary>SSBO binding of the per-DRAW index array -- draw n of this pass names the record slot it
    /// reads. Must match <c>DrawBufDecl</c>'s literal.</summary>
    internal const uint BindDrawIdx = SsboSlots.DrawIdx;
    /// <summary>Bones per skinned part, fixed by the engine: <c>GLRender::m_bones</c> is a 64 x mat4 static
    /// array and the vertex stream's indices address it directly. <c>SetBoneMatrix</c> stores each matrix
    /// transposed and <c>SetUniforms</c> uploads it with <c>transpose=0</c>, so the matrices already sit in
    /// GLSL's column-major order and a snapshot is a straight memcpy.</summary>
    internal const int BoneCount = 64, BoneFloats = BoneCount * 16;
    /// <summary>Skinned parts posed per frame, INITIAL capacity: 4KB each, so 512 slots is 2MB and covers a
    /// crowd. Not a ceiling -- the stage doubles rather than drop a creature, and the high-water mark is
    /// reported. <see cref="CasterPass"/> keeps it as a hard cap: a shadow that does not bake is a missing
    /// shadow, not a missing creature.</summary>
    internal const int MaxBoneSlots = 512;
    /// <summary>Map slot 6 of the block, the ambient-occlusion map -- a baked visibility term in .r, sampled
    /// straight onto the ambient, sourced from <c>.mtr</c> <see cref="AoTexture"/> (texture11) past the
    /// engine's own vocabulary so it cannot collide with a community model's texture7. Probed on EVERY shared
    /// material, since no shader feature announces it.</summary>
    internal const int AoSlot = 6, MapSlots = TextureSlots.MapCount;
    /// <summary>The <c>.mtr</c> line the AO map is declared on -- the first extender-owned slot
    /// (<see cref="MaterialExtraSlots.First"/>). A stock client parses and drops it.</summary>
    internal const int AoTexture = MaterialExtraSlots.First;
    /// <summary>The AO slot's MASK bit -- 1 &lt;&lt; 7, deliberately NOT <c>1 &lt;&lt; AoSlot</c>. Every other
    /// slot's bit is its index, but bit 6 is <see cref="EnvSlot"/>'s and the lit stage is content-overridable:
    /// a hak shipped against an older build still reads 64 as "env-mapped", so taking 64 for AO would render
    /// every env material shiny-and-unreflective with nothing in the log.</summary>
    internal const int AoBit = 1 << 7;
    /// <summary>The record takes no shadow (<c>CX_SLOT_NOSHADOW</c>): an untextured blended sheet such as a door's
    /// <c>sam</c> transition sheen. Binds nothing.</summary>
    internal const int NoShadowBit = 1 << 8;
    /// <summary>The four PALETTE slots: <c>.mtr</c> <see cref="PalTexture0"/>..<c>texture10</c>, the engine's
    /// own last four material stages (it pins <c>texUnit7</c>..<c>texUnit10</c> to units 7..10 at link). Alloy
    /// has no unit left for them -- the lit stage spends 0..30 -- so they reach their readers, the content pairs,
    /// as bindless handles in <see cref="Db.ContentTable"/>' row.</summary>
    internal const int PalSlots = 4, PalTexture0 = 7;
    /// <summary>The first palette slot's MASK bit; the other three follow it. Above
    /// <see cref="NoShadowBit"/>, and nowhere near <see cref="EnvSlot"/>'s frozen 64.</summary>
    internal const int PalBit0 = 1 << 9;
    /// <summary>The silhouette amount's field in the mask, <c>CX_SLOT_SILHOUETTE</c>: eight bits from this one up, above
    /// the palette bits, 255 a whole silhouette. Binds nothing; <see cref="Unseen.SlotMask"/> writes it.</summary>
    internal const int SilhouetteShift = 13, SilhouetteLevels = 255;
    /// <summary>The record takes no weather snow cover (<c>CX_SLOT_NOSNOW</c>, bit 21): set by a material's
    /// <c>parameter int CxSnowCover 0</c> or per-object override. Binds nothing; bits 0..21 stay exact in float32.</summary>
    internal const int NoSnowBit = 1 << 21;
    /// <summary>The record takes no weather rain wetness or puddles (<c>CX_SLOT_NOWET</c>, bit 22): set by a material's
    /// <c>parameter int CxRainWetness 0</c> or per-object override. Binds nothing; bits 0..22 stay exact in float32.</summary>
    internal const int NoWetBit = 1 << 22;
    /// <summary>Material slot-mask bits opting a surface out of Alloy weather effects.</summary>
    internal const int WeatherOptOutBits = NoSnowBit | NoWetBit;
    /// <summary>The record belongs to an area border ring tile (<c>CX_SLOT_BORDER</c>, bit 23): set from
    /// <see cref="Db.ObjFlag.Border"/> so lit and water stages apply border shading strictly to <c>_Edge.2da</c>
    /// tiles. Binds nothing; bits 0..23 stay exact in float32.</summary>
    internal const int BorderBit = 1 << 23;
    /// <summary>Mask bit of palette slot <paramref name="k"/> (<c>texture7</c> is 0).</summary>
    internal static int PalSlotBit(int k) => PalBit0 << k;
    /// <summary>Texture unit slot 1 binds on; the rest follow it. Units 0/1/2 are diffuse, sun cascades and
    /// the local cube array, and <see cref="EnvProbe.ProbeUnit"/> sits above all of them -- SelfCheck holds
    /// that ordering, because a samplerCube sharing a unit with a sampler2D kills every lit draw in silence.</summary>
    internal const uint PbrUnit0 = TextureSlots.MapBase;
    /// <summary>The env-map bit of the same mask (<c>Material::HasEnvMap</c>, mat+0x40). One past the bindable
    /// texture slots, and unlike them it binds nothing -- it only tells the fragment stage that this is legacy
    /// "shiny" content whose diffuse alpha is a reflectivity mask. FROZEN at 64: shipped
    /// <c>cx_ownlit_fs.shd</c> overrides carry a copy, so a new slot takes the next free bit, never this one.</summary>
    internal const int EnvSlot = 64;
    internal const uint GlUnsignedShort = 0x1403;   // not-an-offset: GL enum
    /// <summary>The GL blend factors <see cref="Issue.BlendGl"/> maps the Aurora ones onto.</summary>
    internal const uint GlZero = 0, GlOne = 1, GlSrcColor = 0x0300, GlSrcAlpha = 0x0302,   // not-an-offset: GL blend-factor enums
                       GlOneMinusSrcAlpha = 0x0303, GlDstColor = 0x0306, GlOneMinusDstAlpha = 0x0305;   // not-an-offset: as above
    /// <summary>Our locations for the two bone streams, which the skinned vertex stages declare.</summary>
    internal const uint LocBoneIdx = 8, LocBoneW = 9;
    /// <summary>Our own program's attribute locations. VAOs are ours, so the engine's locations only tell us
    /// which buffer/offset holds each stream -- we re-bind them wherever the program wants them.</summary>
    internal const uint LocPos = 0, LocUv = 1, LocNrm = 2;
    /// <summary>The mesh arena's two packed words: a tangent frame (<c>INT_2_10_10_10_REV</c>, xyz plus the
    /// handedness in the 2-bit lane) and vertex paint (normalized RGBA8). Location 3 is the lightmap chart
    /// (<see cref="MeshChart.LocChartUv"/>), so these take the next two free slots.</summary>
    internal const uint LocTangent = 4, LocPaint = 5;
    /// <summary>UV set 1's attribute, with sets 2 and 3 after it: the engine's own <c>vTcIn1..3</c> locations
    /// (<c>GLRender::ConnectShaderData</c> @0x4ce8e0), so a content stage reads them where it would in vanilla.</summary>
    internal const uint LocUvSet1 = 11;

    internal static ExtenderLog? _log;
    private static bool _armed;
    private static uint* _primTable;
    private static byte* _mtxStacks;

    /// <summary>Pass generation: bumped at every RenderSinglePass entry (main view, reflection subframes,
    /// each is its own pass). An Alloy draw stamps it into AlloyCensus's OwnGen column; the iterator
    /// suppresses a part only when the stamp matches the pass it is walking.</summary>
    internal static int PassGen;
    private static bool _prepassFeat => Renderer.PrepassFeat.V;
    /// <summary><c>/alloy prepass 0</c>: skip the prepass, which is the A/B for its own acceptance number.</summary>
    private static bool _depthPrepass => Renderer.Prepass.V;
    /// <summary><c>/alloy depthequal 0</c>: prepassed opaque/cutout batches draw LEQUAL with depth writes, as
    /// before -- the A/B for <see cref="Issue._matchDepth"/>.</summary>
    private static bool _depthEqual => Renderer.DepthEqual.V;
    /// <summary>The lit program's uniform locations, ONE struct per program: the lit stage is built several times --
    /// <see cref="Programs._progLit46"/> from the content regions' stubs, which every ordinary lit batch draws with,
    /// its twins, and each content pair's own programs (<see cref="ContentPrograms"/>). A content override leaves
    /// newer terms at -1.</summary>
    internal struct LitLoc
    {
        public int Oit, OitDim, OitGob, LightRecOn, DisplayBlend, FbBound;
        public int LightVolMap, LightVolLive;   // the baked tile lights' volume, in the blended lit stage alone
        public int Decal, DecalZ;   // CX-273: the decal layer's mode and the projection terms its depth test reads
        public int Solid;           // a wash's solid interior (Issue._solidPass)
        public int Tex, Vp, Base, Cut, Viz, Ssao, SsaoOn, SsaoHalf, AoDirect, AoCutout, AoMapOff,
                   SunTex, SunDynTex, CubeTex, CubeCount, CubeDynTex,   // CX-43: the rest of the receiver and the light curve ride CxPass
                   Probe, Capture, MirrorZ,          // MirrorZ: CX-51 the planar mirror's plane
                   Weather, WeatherLook, CoverVp, CoverLayer, SnowLook, SnowLight, SnowPom, CoverEsm,
                   WxMapXf, WxMapP,                    // R2: the area wetness map's fit and look
                   WxEdge, WxRun, WxCache, WxTrackBounds, // R5: the shelter kernel, the run-off / shoreline terms, the shelter cache flag, live track AABB
                   LmPages, LmMovers,                  // #674
                   LightOcc,                           // light.hidden
                   SkyVp, SkyTerm,                     // CX-290: the overhead sky view's fit and look terms
                   Material;                           // ADR 0026: light.brdf / ambientdir / specaa
        public FeatLoc Feat;
    }
    /// <summary>light.hidden: the roughness under which a surface's highlight is a mirror image of the source
    /// (a puddle 0.12; wet ground's 0.35 is not) and takes the source's shadow whatever the cube cap says; a rougher
    /// lobe keeps the lightmap's, which only the pages have exact. Faded in from half of it (CxGlossW).</summary>
    internal const float GlossyRough = 0.25f;
    /// <summary>THIS pass's eye, from the inverse of the view matrix the pass is drawing with. Never
    /// <c>FrameInputs.CameraPos</c> -- that belongs to whichever pass set a view last -- and taken per pass
    /// rather than from the scene latch, so a reflection subframe reflects from its own camera.</summary>
    private static Vector3 _eyePos;
    /// <summary>This pass's camera, for anything drawing inside the colour bracket with its own program.
    /// Latched by <see cref="DrawOwned"/> from the inverted view matrix -- never <c>CurrentCamera</c>, which
    /// at present time is the UI frame's camera.</summary>
    internal static Vector3 EyePos => _eyePos;

    /// <summary>The PC's world position, straight off the engine's own <c>m_shaderExposedRuntimeData</c> --
    /// the same value its shaders read as <c>playerPosition</c>. Zero before the struct resolves, which for
    /// the grass displacement window just means it stays at the origin until it does.</summary>
    internal static Vector3 PlayerPos => _runtime == null ? default : Rt.PlayerPos;
    /// <summary>The presented-frame counter, what a content stage gets as <c>sceneCurrentFrame</c>.</summary>
    internal static int FrameSeq => _frameSeq;
    /// <summary>The forward class's light-source view: the one viz mode the deferred pass keeps running for.</summary>
    internal const int VizLightFrom = 52;
    /// <summary>Highest mode <c>/alloy viz N</c> accepts; each mode is documented where it branches, in
    /// <see cref="OwnedLitFsMain"/> and the water stage. Raise it when a stage adds one, or the new mode is
    /// silently clamped at the parse and the screenshot is of the old view.
    /// <see cref="FrameSnapshot.SelfCheck"/> asserts the water stage's highest view against this.</summary>
    internal const int LightVizMax = 54;   // 54 = a material's AO map alone; 53 = the CX-273 decal layer folded into each surface (white = all decal); 52 = a forward fragment's light source (green deferred record, yellow baked walk, red unbaked walk); 51 = the hot-light path per fragment (red tested, green ray hit); 40 = the #493 vis-ID target (IdTarget.VizMode); 43/44 = the #674 lightmap term and its texel grid; 47..50 = CX-117's PLT forensics
    internal static int _lightViz => Renderer.Viz.V;

    /// <summary>Any stage's diagnostic view is asked for: the world's, the transparency resolve's, the halos', the
    /// particles', the weather's or the post chain's. The pipelines carry the view ladder only while this holds, so
    /// it answers for every stage at once rather than per pass.</summary>
    internal static bool VizAsked => Renderer.Viz.V != 0 || Renderer.OitViz.V != 0 || Effects.HaloViz.V != 0
                                  || Particles.Viz.V != 0 || Weather.Viz.V != 0 || Post.Viz.V != 0;

    /// <summary>This draw is going into the <see cref="EnvProbe"/> cube, not onto the screen. The lit and
    /// water stages read it, so a capture never samples the probe -- which is an attachment of the framebuffer
    /// being drawn into. It says nothing about COLOUR SPACE: the screen target is linear too, so the capture
    /// and the frame want the same values.</summary>
    internal static bool _capturing;
    /// <summary>The capture in progress is the mirrored draw of the planar reflection, not the probe:
    /// creatures stay in and every stage writes its alpha.</summary>
    internal static bool _planar;
    /// <summary>The planar mirror's world z while <see cref="_planar"/> is set: its draw drops what lies under it.</summary>
    internal static float _mirrorZ;
    internal static bool Capturing => _capturing;
    /// <summary>Does the area declare an environment map at all? Read off the enrolled Scene each pass.
    /// <c>RenderFlat</c> @0x450eb0 binds <c>currentscene+0x1e8</c> to the env sampler only where that field is
    /// set, and most areas leave it null -- so where it is, ambient specular is a term vanilla does not have
    /// and only genuinely env-mapped materials get the probe.</summary>
    private static bool _sceneEnv;
    /// <summary><c>/alloy light 0</c> forces every Alloy part back to the fullbright variant (the lighting A/B).</summary>
    internal static bool _lighting => Renderer.Light.V;
    /// <summary>RenderInterface::IsEnabled -- queried for cap 5 (LIGHTING) once per Alloy pass.</summary>
    private static RiIsEnabledFn _isEnabled;
    // lifecycle
    private static readonly EdgeState _was = new();

    /// <summary>The <see cref="Counters._cutBy"/> labels, by index.</summary>
    private static readonly string[] CutTerms =
        { "vao", "feat", "dissolve", "blend", "cull", "prim", "lit", "tex", "gob", "a2c", "decal" };
    private static bool CutCensusSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(CutTerms.Length == Counters.CutTermCount, "CutTerms labels every _cutBy slot");
        check.Expect(Counters._cutByBlend.Length == CutTerms.Length, "...and every _cutByBlend slot");
        return check.Ok;
    }
    private static string CutCensus(long[] by)
    {
        var sb = new System.Text.StringBuilder();   // cold: the period line
        for (int t = 0; t < CutTerms.Length; t++)
            sb.Append(t == 0 ? "" : ", ").Append(CutTerms[t]).Append(' ').Append(RustHost.P19RendererPerFrameRate(by[t], Counters._frames).ToString("F0"));
        return sb.ToString();
    }
    /// <summary>Monotonic presented-frame counter: the light SSBO uploads once per frame, not once per pass.</summary>
    private static int _frameSeq;

    /// <summary>Advance <see cref="PassGen"/> through the Rust overflow-safe monotonic clock (never 0 or negative).</summary>
    internal static int StepPassGen() => PassGen = RustHost.P19RendererStepPassGen();

    private static nint EndFrameThunkPtr => (nint)(delegate* unmanaged[Cdecl]<void>)&EndFrameThunk;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void EndFrameThunk() => EndFrame();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        // #165: ahead of every stand-down and every check below -- /alloy reports the renderer for a
        // misrendering session, so it must exist even in a session whose renderer never armed.
        RenderCommands.Register();
        // ModelCompile hooks install ahead of the Alloy stand-down so headless CLI compile mode works
        // without Vulkan/GPU, while normal vanilla sessions fall through to the engine's handlers.
        ModelCompile.Attach(log);
        ModelCompile.Install(log, hooks);
        // Up here with the other unconditional checks, ahead of every stand-down: the scenery predicate and
        // the record contract every path submits from are ours and depend on no engine symbol, so a build
        // that never arms still reports whether the arithmetic it ships is right.
        SelfCheckGuard.Run("AlloyRenderer.StaticSelfCheck", log, () => StaticSelfCheck(log));
        // #170: ahead of every stand-down, matching the host's unconditional calls. The verdict must
        // outlive a renderer that never armed -- /alloy is the report it drives.
        AlloyGate.Arm(log);
        PresentTarget.Attach(log);
        // #263: the config half of the verdict is the FIRST stand-down, ahead of every Attach and every
        // Install. Steps 4-7 replace engine paths rather than watching them -- Alloy performs the pool
        // upload, mints the texture handles, forces PLT compositing to the CPU -- so arming them in a
        // session the engine is going to render is not a wasted hook, it is a broken world. Restart-only
        // (ADR 0018's amendment to ADR 0010) is exactly what buys the two worlds never being warm at once.
        if (AlloyGate.OptedOut)
        { RustHost.P19RendererSetArmed(false, RustHost.P19StandOptedOut); log.Info("AlloyRenderer: stood down (alloy.enabled=0, or Vulkan cannot start) -- the engine owns every resource this session"); return; }
        if (!Renderer.On)
        { RustHost.P19RendererSetArmed(false, RustHost.P19StandNoSeam); log.Info("AlloyRenderer: stood down (the scene seam did not install) -- the engine owns every resource this session"); return; }
        // CX-120: ahead of every stand-down below, because the feed's own refusals have to have a log to be loud
        // in even in a session that arms nothing.
        DbFeed.Attach(log);
        // The recipe table's one lifetime edge: without this subscription nothing retires a recipe, so the
        // model cache can never free a model and the texture cache can never evict a slot. It had no caller.
        DrawRecipe.Attach();
        DbEmitterChannels.Attach();   // seam-anim's emitter tracks land somewhere instead of being counted
        DbArmPass(log);
        if (!RustHost.P19RendererInit(hooks, EndFrameThunkPtr))
            FrameRegistry.Global.Register(FramePhase.PostPresent, 20, EndFrame, "AlloyRenderer.endFrame", log);
        // #175: the whole pass roll-call, in one walk over one declared table. Attach is ahead of every check
        // because #129's asserts that the ownable-bucket list AGREES with whether Alloy water can draw -- and
        // water.enabled off is exactly the case where it must, so water's knobs have to be read first.
        RenderPasses.Register(log);
        SelfCheckGuard.Run("PassRegistry.SelfCheck", log, () => PassRegistry.SelfCheck(log));
        PassRegistry.Global.Attach(log);
        // #211/#212: the retired texture and geometry deletes need a point in the frame, not a draw. Hung on
        // the present's deferred work so they still happen while Alloy is stood down (main menu, the disarm
        // latch), states in which the colour bracket's own Drain never runs.
        FramePump.Deferred = static () =>
        {
            OwnedTextures.Drain(); SampleVram();
            LightmapBake.ReleaseIdle();
            // CX-117: the registry's uploads and bindless mints, the master palette's upload and the
            // per-record PLT rows -- all of them belong at this one point in the frame, and all of them run
            // in BOTH modes. The registry is not DB mode's alone (CX-119's bitmap font atlases acquire from it
            // on an engine-scene session, and gating the drain left them loading for ever); the row block must
            // be bound either way because cx_plt.glsl is part of the lit stage either way and an unbound
            // shader-storage binding is an undefined read; and the palette upload is a no-op until something
            // has loaded a slot. Each is two queue tests when there is nothing to do.
            Db.TexRegistry.Drain();
            Db.PltColors.Upload();
            Db.ContentTable.Upload();
            Db.PltPalettes.Create();
        };
        // #117: ahead of every stand-down -- a broken pass order is a misrender in BOTH bracket sites, so the
        // one service that happens to host the check must not be able to opt the check out.
        if (!SelfCheckGuard.Run("FrameGraph.SelfCheck", log, () => FrameGraph.SelfCheck(log))) { RustHost.P19RendererSetArmed(false, RustHost.P19StandSelfCheckFail); return; }
        SelfCheckGuard.Run("AlloyRenderer.Advisory", log, () =>
        {
            AlloyClasses.SelfCheck(log);
            RspShim.SelfCheck(log);
            ShaderStages.SelfCheck(log);
            ShaderSource.SelfCheck(log);
            TriggerHighlight.SelfCheck(log);
            GobGlow.SelfCheck(log);
            GuiCapture.SelfCheck(log);
            GuiPass.SelfCheck(log);
            GuiModelSolve.SelfCheck(log);
            Quality.SelfCheck(log);
            GuiStream.SelfCheck(log);
            NuiFlush.SelfCheck(log);
            Issue.UploadSelfCheck(log);
            RecordUploads.SelfCheck(log);
        });
        // ADR 0012: the dump is how a customizer gets a current starting point. Ahead of every stand-down
        // below, so a session that owns nothing can still produce one.
        ShaderStages.DumpIfConfigured(log);
        // Every pass's own check. Advisory by convention -- the checks that GATE arming are the contract ones
        // below, which the passes do not own.
        PassRegistry.Global.RunSelfChecks(log);
        // #179: CX_OWNDRAW is gone rather than moved -- the vanilla setting is the same switch, and it
        // stands the shadow and residency sides down too (#263).
        // never arm on a broken contract: the misrender either predicts must not ship
        // #242: the split joins that chain for the same reason -- a record that stopped carrying a
        // per-frame field renders stale state and says nothing at all.
        // #571: the stock-settings reader forges a std::string for the engine; a header packed wrong is a
        // crash on the first world frame, not a misrender, so it joins the gating chain.
        StockConfig.Attach(log);
        if (!SelfCheckGuard.Run("AlloyRenderer.ContractGates", log, () =>
            CutCensusSelfCheck(log) && CasterBoundSelfCheck(log) && RecipeBoneSwapSelfCheck(log) && DbStageCastAdmissionSelfCheck(log) && SortSelfCheck(log) && OitOrderSelfCheck(log) && BatchMergeSelfCheck(log) && CullSortSelfCheck(log) && SplitSelfCheck(log) && GradedPltSelfCheck(log) && MotionSelfCheck(log) && Highlight.SelfCheck(log) && MtrParams.SelfCheck(log) && Db.MapGateApprovedExamples.SelfCheck(log) && PeriodLineSelfCheck(log) && PassBlockSelfCheck(log) && PassBlockEdgesSelfCheck(log) && LooseStagingSelfCheck(log) && ChaseSelfCheck(log) && KeyholeBoxSelfCheck(log)
            && AreaGrid.SelfCheck(log)
            && Db.TileHlod.SelfCheck(log)
            && DbSelfChecks(log)
            && RendererContract.SelfCheck(log)
            && StockConfig.SelfCheck(log))) { RustHost.P19RendererSetArmed(false, RustHost.P19StandSelfCheckFail); return; }
        SelfCheckGuard.Run("AlloyRenderer.PostGates", log, () =>
        {
            FrameDump.SelfCheck(log);
            VkBindTally.SelfCheck(log);
            WrapDefaultApprovedExamples.SelfCheck(log);
        });
        // #128: same rule. A wrong gob offset draws a creature at the wrong alpha and a leaky refused-gob set
        // half-owns one -- both misrenders, neither of which errors.
        if (!SelfCheckGuard.Run("AlloyCensus.SelfCheck", log, () => AlloyCensus.SelfCheck(log))) { RustHost.P19RendererSetArmed(false, RustHost.P19StandSelfCheckFail); return; }
        // CX-89: same rule, and the failure is worse than a misrender -- a wrong door fade freezes Gob+0x10c and
        // Gob::HitCheck then refuses the click. A failed check keeps the engine's own FadeDoors by keeping the
        // whole Alloy path down.
        if (!SelfCheckGuard.Run("DoorFade.SelfCheck", log, () => DoorFade.SelfCheck(log))) { RustHost.P19RendererSetArmed(false, RustHost.P19StandSelfCheckFail); return; }
        if (SelfCheckGuard.Run("PlaceableHold.SelfCheck", log, () => PlaceableHold.SelfCheck(log))) PlaceableHold.Install(log, hooks);   // failed: placeables fade as vanilla
        log.Info(Db.DrawRecipe.FaultKeysLine);
        _primTable = (uint*)Native.Sym(SymbolMap.PrimTypeTranslationTable);
        _mtxStacks = (byte*)Native.Sym(SymbolMap.MAurMtxStack);
        _runtime = (byte*)Native.Sym(SymbolMap.GlShaderRuntimeData);
        if (_runtime == null)
            log.Info("AlloyRenderer: GLRender::m_shaderExposedRuntimeData unresolved -- the clock, the area wind and "
                     + "the module calendar read zero (no sway in a content pair, roofs where authored), and #124's "
                     + "camera dissolve with them -- uKeyholeCam reads this struct too");
        _shaderConstF = (float*)Native.Sym(SymbolMap.GlGlobalShaderConstantsF);
        _shaderConstI = (int*)Native.Sym(SymbolMap.GlGlobalShaderConstantsI);
        _shaderConstV = (float*)Native.Sym(SymbolMap.GlGlobalShaderConstantsV);
        _shaderConstV4 = (Vector4*)Native.Sym(SymbolMap.GlGlobalShaderConstantsV4);
        // #346: the targeting shape degrades the same way the dissolve does -- unresolved leaves uTgtMode
        // at the "nothing to draw" default, which is a missing overlay, not a misrender.
        if (_shaderConstI == null || _shaderConstV == null || _shaderConstV4 == null)
            log.Info("AlloyRenderer: GLRender::m_globalShaderConstants{i,v,v4} unresolved -- the spell " +
                     "targeting shape stays undrawn on Alloy parts");
        // #124 degrades one term at a time and says which: no fog block leaves Alloy parts unfogged (the
        // pre-#124 look), no constants leaves the dissolve aperture at zero, i.e. no dissolve. Neither is a
        // misrender, and neither is worth standing the pass down for.
        // The dissolve needs BOTH the diameter pair and the runtime struct's camera terms: without the
        // latter uKeyholeCam stays (0,0), the fragment offset never goes negative, and the aperture never
        // opens. Naming only one of them would send the next reader to the wrong symbol.
        if (_shaderConstF == null || _runtime == null)
            log.Info("AlloyRenderer: " +
                     (_shaderConstF == null ? "GLRender::m_globalShaderConstantsf" : "GLRender::m_shaderExposedRuntimeData") +
                     " unresolved -- #124's camera dissolve stays off on Alloy parts");
        if (!AurTex.Ready || _primTable == null || _mtxStacks == null)
        { RustHost.P19RendererSetArmed(false, RustHost.P19StandMissingSyms); log.Info("AlloyRenderer: engine symbols unresolved -- Alloy world pass unavailable"); return; }

        // #336: the highlight SOURCE. Cold -- it fires on a mouseover edge or a VFX starting, never per
        // frame -- and it is the only place the channel that produced a highlight is visible.
        GobGlow.Attach(log);
        Highlight._origRefreshHilite = hooks.InstallRefreshHilite(&Highlight.OnRefreshHilite);
        if (Highlight._origRefreshHilite == null)
            log.Info("AlloyRenderer: RefreshHilite unhooked -- no highlight claims a source, so every"
                     + " highlight keeps the engine glow and the owned outline draws nothing");
        // #137: the skinmesh class. Config bucket (ADR 0013): a capability gate that decides what the vertex
        // stages are BUILT from, so it cannot move mid-session and is not a command. The pose math is
        // DbAnim's, checked by its own self-check.
        _skinning = Renderer.OwnSkin.Boot;
        _isEnabled = EngineFn.RiIsEnabled;
        // Hook install is its own walk, and it stays HERE rather than joining Attach above: a pass that hooks
        // the engine on a client where the Alloy renderer cannot arm would be suppressing draws nothing
        // replaces. Everything above this line has already returned in that case.
        PassRegistry.Global.Install(log, hooks);
        // #215: last, and after PassRegistry -- the shim calls through hook sites every pass above it owns
        // (the beam window, the emitter suppression, the bucket gate), so they have to be installed first.
        RspShim.Install(log, hooks);
        _armed = true;
        RustHost.P19RendererSetArmed(true, RustHost.P19StandNone);
        // CX-95: after the shim, whose two funnel hooks are where a GUI scene's draws are captured.
        if (_armed && RspShim.Armed) GuiPass.Install(log, hooks);
        // After GuiPass, so the nk_sdl_render chain runs panels (40), CX windows (20), NUI (1) with Alloy off.
        if (_armed && RspShim.Armed) NuiFlush.Install(log, hooks);
        if (_armed) log.Info(_skinning
            ? "AlloyRenderer: #262 skinmeshes owned -- posed per frame from engine animation state, no draw re-entry (alloy.ownskin=0 in cx.cfg disables)"
            : "AlloyRenderer: skinmeshes stay engine-drawn (cloaks, robes, tails)");
        log.Info(_armed
            ? "AlloyRenderer: armed -- Alloy world pass at the CX-89 frame anchor, called from the shim (alloy.enabled=0 in cx.cfg disables)"
            : "AlloyRenderer: the RenderSinglePass hook failed -- Alloy world pass unavailable");
    }

    /// <summary>Boot worker count for the stage: six, xtul's call. Live-verified 2026-09-05 on 12 cores: audit
    /// 0/0/0/0/0, Build 2,6 -> 1,9ms. A woken worker spins up to 4ms, so on a machine with fewer than eight cores
    /// this oversubscribes; <c>/alloy threads N</c> is the dial.</summary>
    internal const int DefThreads = 6;
    /// <summary>Does the prepass run its keyhole sweep? See <c>/alloy prepasskey</c>.</summary>
    private static bool _prepassKey => Renderer.PrepassKey.V;

    /// <summary><c>scriptableInt1..16</c> and <c>scriptableFloat1..16</c> out of the engine's own constant
    /// tables, exactly what <c>UploadVanillaEnv</c> writes. Cold; the input thread reading ints the render
    /// thread also only reads.</summary>
    internal static unsafe string DescribeScriptables()
    {
        if (_shaderConstI == null || _shaderConstF == null) return "scriptables: no table";
        var sb = new System.Text.StringBuilder("scriptableInt");
        for (int i = 0; i < ScriptableSlots; i++) sb.Append(' ').Append(i + 1).Append('=').Append(_shaderConstI[SIntBase + i]);
        sb.Append("  scriptableFloat");
        for (int i = 0; i < ScriptableSlots; i++) sb.Append(' ').Append(i + 1).Append('=').Append(_shaderConstF[SFloatBase + i].ToString("F2"));
        return sb.ToString();
    }

    /// <summary>The <c>alloy.consts</c> button: the scriptable block as the client table holds it NOW -- the
    /// numbers a hosted content stage gates on (snow, wet, rain).</summary>
    internal static void LogScriptables() => _log?.Info("AlloyRenderer: " + DescribeScriptables());

    /// <summary>The term <see cref="AlloyGate"/> reads out of this class: "the hooks installed", which
    /// latches and is deliberately never cleared by a context loss (see <see cref="ContextLost"/>).</summary>
    internal static bool ArmedForFrame => _armed;

    /// <summary>Inside the world view's colour pass (<see cref="DbWorldPass"/>), which is the only place
    /// Alloy draws: nothing of Alloy's runs inside the engine's own RenderSinglePass.</summary>
    private static bool _inColourPass;
    /// <summary>Scene the ownership table was enrolled from. The Alloy block draws only into a bucket walk of
    /// THIS Scene, which is what makes one-owner true by construction rather than by the colour-pass gate
    /// alone. An area transition that replaces the Scene leaves it stale, so nothing draws until the next
    /// enrollment picks up the new one -- which the walk's Scene check triggers on the same frame.</summary>
    internal static IntPtr _enrollScene;

    /// <summary>Ownable parts the last enrollment turned away for want of a slot. Non-zero means the area is
    /// past <see cref="MaxOwned"/>, and there is no vanilla walk to spill to: a spilled part is INVISIBLE.
    /// The first number to read when geometry is missing.</summary>
    private static int _capacitySpill;

    /// <summary>The capacity clause of the [alloy] line -- silent when there is room, loud when there is not,
    /// because "4082/5631" only reads as a bug if you happen to know what MaxOwned is.</summary>
    internal static string CapacityNote()
        => _capacitySpill == 0 ? "" :
           $" (AT CAPACITY: {_capacitySpill} ownable parts spilled, MaxOwned={MaxOwned} -- since #264 nothing "
         + "else draws the world, so those parts are NOT RENDERED AT ALL, and the spill set re-picks itself "
         + "every enrollment, so which geometry is missing changes as you watch)";

    /// <summary>The renderer's device-loss edge: it rings every part that latched something on the device that
    /// went. Nothing is deleted -- the objects went with it -- and each latch clears itself here or in its own
    /// slot, so the next Ensure rebuilds rather than short-circuiting on a name and drawing through a dead one.</summary>
    internal static void ContextLost()
    {
        RustHost.P19RendererContextLost();
        _capturing = false; _planar = false; _mirrorZ = 0f;
        MotionContextLost();
        DbFeed.ContextLost();   // R1-30: the feed's own device-backed tables
        CX.Alloy.Db.DbAnim.DanglyBonesContextLost();
        // #242: ...and the persistent records went with the buffers that held them. Both halves matter -- the
        // capacity so the next upload reallocates rather than writing into a dead name, and the epoch so
        // every record is rebuilt rather than assumed still on the GPU.
        _recCapGpu = 0; InvalidateRecords(RecordWhole.Device);
        // #257: the target latch goes too -- every name in it belonged to the device that just went.
        ForgetTarget();
        DepthResource.Revoke();
        PresentTarget.ContextLost();   // #456: names only -- the images died with the device
        GuiPass.ContextLost();
        VkContentCompile.Clear();
        EngineBlockContextLost();
    }

    /// <summary>Detect NWSync manifest mounts/unmounts and module entry/exit edges so spliced programs (fbpost,
    /// inc_target, content pairs, hosted sky) drop and rebuild against the active resource chain instead of keeping
    /// a main-menu stock skip latched for the session.</summary>
    private static void CheckContentEdge(bool inModule)
    {
        if (!RustHost.P19RendererCheckContentEdge(NwSyncReader.ContentEdge, inModule)) return;
        Programs.MarkSpliceStale(keepWanted: true);
    }

    /// <summary>Frame tick from the present (after the bucket walks). Module unload, a PartTable
    /// wipe and a lost render device all invalidate every recorded identity wholesale.</summary>
    public static void EndFrame()
    {
        // CX-109: the per-present frame edge the world-camera sighting is stamped against. HERE rather than in
        // GuiPass, which only installs when the GUI pass arms -- a sighting that never expires would leave
        // a freed camera readable after a module unload.
        AlloyCamera.NewFrame();
        bool available = FramePump.Available;
        bool inModule = GameGate.InModule;
        long nowTicks = _bench != null ? Stopwatch.GetTimestamp() : 0;
        RustHost.P19RendererEndFrameStep(
            available, inModule, NwSyncReader.ContentEdge,
            nowTicks, Stopwatch.Frequency,
            CasterPass.HotSlots, CasterPass.HotSpheres, CasterPass.HotEngulf, CasterPass.MoverFrames,
            out RustRendererEndFrameOut ef, out RustRendererBenchStepOut benchStep);
        if (benchStep.Action != RustHost.P19BenchActIdle)
            BenchHandleStep(in benchStep);
        // Post-present invariant: no probe/planar capture can remain open across frame boundaries.
        _capturing = false; _planar = false; _mirrorZ = 0f;
        // CX-110: and the wind's own, which ages its gusts on a frame that never reached a world
        // Scene::Render (the main menu) -- see AlloyWind's remarks.
        AlloyWind.NewFrame();
        if (!_armed || ef.Armed == 0) return;
        _frameSeq = ef.FrameSeq;
        _was.Available = available;
        if (ef.RevokeDeviceLost != 0) RevokeAll("render device lost");
        // On the edge only: the owners' reset allocates, and the device stays lost for the session.
        if (ef.DeviceLostEdge != 0) PassRegistry.Global.ContextLost();
        if (ef.ModuleUnloadEdge != 0) { RevokeAll("module unload"); Programs.MarkSpliceStale(keepWanted: false); OwnedTextures.ModuleUnloaded(); StockConfig.ModuleUnloaded(); AlloyEnvMap.ModuleUnloaded(); DbFeed.ModuleEdge(_log); }
        _was.InModule = inModule;
        if (ef.ContentEdgeChanged != 0) Programs.MarkSpliceStale(keepWanted: true);
        if (inModule && !DbPassScene.IsNull) StockConfig.OnScene((IntPtr)DbPassScene.Value);

        if (ef.ShouldReport == 0) { Counters._frames++; return; }
        Counters._frames = ef.ReportFrames;
        Diag._loggedOnce = true;
        PeriodReport();
        Counters._frames = 0; Counters._draws = 0; Counters._batches = 0;
        Counters._twoSidedDraws = 0; Counters._cullCuts = 0;
        Array.Clear(Counters._cutBy); Array.Clear(Counters._cutByBlend);
        Counters._drawsGob = 0;
        Counters._skinDrawn = 0; Counters._skinNoPose = 0; Counters._boneHigh = 0;
        SkyBox.ResetPeriod();
        StageResources.ResetPeriod();
        GrassField.ResetPeriod();
        Beams.ResetPeriod();
        Halos.ResetPeriod();
        Weather.ResetPeriod();
        Particles.ResetPeriod();
        EmitterSim.ResetPeriod();
        DrawRecipe.ResetPeriod();
        Counters._skipNoLight = Counters._skipIdentity = Counters._skipNoMdl = Counters._skipTex = Counters._skipRange = Counters._skipVao = 0; Counters._skipLod = 0;
        Counters._skipForeignScene = 0;
        ResetChasePeriod();
        Counters._ownDissolve = 0; Counters._ownFade = 0; Counters._skipFogTile = Counters._skipFogGob = 0;
        Counters._recWritten = 0; Counters._recStable = 0; Counters._recSettled = 0; ResetPassPeriod();
        RecordUploads.ResetPeriod();
        VkBindTally.ResetPeriod();
        _vkc.LooseChanges = 0; _vkc.LooseChangeNote = "";
        Counters._nrmDeclared = Counters._nrmBound = 0;
        Array.Clear(Counters._drawsByClass);
        Counters._clusterOverflow = 0;
    }

    /// <summary>R1-24: the scene database's checks. They GATE the renderer: a wrong answer is the whole world
    /// drawn wrong.</summary>
    private static bool DbSelfChecks(ExtenderLog log)
        => DbGrid.SelfCheck(log) & DbFeed.SelfCheck(log) & DbInputs.SelfCheck(log) & DbGui.SelfCheck(log)
           & DbLights.SelfCheck(log) & DbSky.SelfCheck(log) & DbEmitterChannels.SelfCheck(log)
           & DbKeyhole.SelfCheck(log) & Db.FrameHoist.SelfCheck(log) & SceneDb.PieceSelfCheck(log);

    internal static bool _waterArmed;
    /// <summary>The engine's water draw bucket (<c>Scene::RenderSinglePass</c> @0x46e5f0's "Water" scope).
    /// One name, read by the ownable-bucket list and by the suppression that has to agree with it.</summary>
    internal const int WaterBucket = 6;
    internal static Matrix4x4 _waterView, _waterProj;
    internal static float _waterNear = 1f, _waterFar = 100f;

    /// <summary>One uniform location per scriptable slot of one kind.</summary>
    [System.Runtime.CompilerServices.InlineArray(ScriptableSlots)]
    internal struct ScriptableLocs { private int _e; }
    [System.Runtime.CompilerServices.InlineArray(TgtInts)]
    internal struct TargetIntLocs { private int _e; }

    /// <summary>Every location the shared feature terms upload to, the eye and the four fog-target terms
    /// included: the fog colour is direction-dependent, so every stage that fogs uploads the same five values
    /// through <see cref="UploadFog"/>.</summary>
    internal unsafe struct FeatLoc { internal int Time, Wind, Flags, Cam, CamFocus, Player, Fog, FogColor, KhDia, KhCam,
                                       Pixel, ShaderQuality, Eye, FogSky, FogSkyColor, FogSun, FogSunColor, FogOrigin, VFog, VFogVp, LodBias,
                                       TgtSizeXL, TgtSizeYL, TgtRangeL, TgtColL, TgtWorldL, Now;
        /// <summary>The engine's target ints, slots <see cref="TgtShape"/> to <see cref="TgtObjType"/>, by location.</summary>
        internal TargetIntLocs TgtInt;
        /// <summary>The WHOLE scriptable block, by location. Picking entries one feature at a time was a
        /// standing bug: a content shader that starts reading a new slot compiles, links and reads zero --
        /// a feature that silently does nothing under Alloy and works under the engine. Filled at program
        /// build; a slot the stage does not use is -1, which the loose block drops.</summary>
        internal ScriptableLocs SInt;
        internal ScriptableLocs SFloat;
        internal ScriptableLocs SVec;
        /// <summary>Bit i set when slot i of that kind resolved to a live location, so the upload walks only
        /// what the program declares instead of 48 calls, nearly all of them to -1.</summary>
        internal int SIntLive, SFloatLive, SVecLive;
    }
    /// <summary><c>GLRender::m_shaderExposedRuntimeData</c>, the struct the engine's own SetUniforms uploads
    /// these five from. Null (symbol unresolved) leaves the wind still and the roofs wherever they were
    /// authored, which is a stock look rather than a misrender.</summary>
    private static byte* _runtime;

    /// <summary>The same struct as a typed view; every reader below null-checks <see cref="_runtime"/> first,
    /// and the view itself is one pointer. <c>CamFocus</c> (+0x90) is the camera's PIVOT, as the engine's own
    /// stages read it under the name <c>cameraFocus</c> -- not the camera POSITION (<c>CamPos</c>, +0x64): in
    /// chase cam the pivot sits on the controlled character, which content measures a sight range against.</summary>
    internal static ShaderExposedRuntimeData Rt => new((IntPtr)_runtime);
    /// <summary>Is <see cref="Rt"/> readable at all? The null check every reader of it owes, for a caller
    /// outside this class (the sky stage uploads eight of the struct's scalars).</summary>
    internal static bool HasRuntime => _runtime != null;
    /// <summary>The keyhole terms inside <see cref="SymbolMap.GlGlobalShaderConstantsF"/>: the diameter pair, stored
    /// unordered (SetUniforms uploads min as <c>keyholeDiameterMin</c> and max as <c>keyholeDiameterMax</c>, so the
    /// ordering happens here too), then <c>keyholeMinZOffset</c>, the height over the player nothing below dissolves.</summary>
    internal const int KeyholeDiaA = 21, KeyholeDiaB = 22, KeyholeMinZ = 23;
    private static float* _shaderConstF;

    /// <summary>The spell-targeting shape's own slice of the same three tables, indices read off the
    /// <c>SetUniforms</c>/<c>ConnectShaderData</c> pairing and confirmed against the setters
    /// (<c>SpellTargeting::UpdateSpellTargetingStaticData</c> @0x958790, and
    /// <c>CClientExoAppInternal::MainLoop</c> @0x658c13 for the object type and world point).</summary>
    internal const int TgtShape = 27, TgtObjType = 35, TgtInts = TgtObjType - TgtShape + 1,
                       TgtSizeX = 40, TgtSizeY = 41, TgtRange = 42, TgtColour = 16;
    /// <summary>The scriptable block is 16 of each, and the engine's own tables hold them at these bases:
    /// <c>scriptableInt(n)</c> is <c>m_globalShaderConstantsi[10 + n]</c>, <c>scriptableFloat(n)</c> is
    /// <c>m_globalShaderConstantsf[23 + n]</c> and <c>scriptableVec(n)</c> is
    /// <c>m_globalShaderConstantsv4[n - 1]</c>. NWScript's own 48 uniforms are these three sixteens.</summary>
    internal const int ScriptableSlots = 16, SIntBase = 11, SFloatBase = 24, SVecBase = 0;

    /// <summary>This pass's PROJECTION, latched where the frame reads it off the engine's matrix stack, for
    /// the spliced stock files that ask for <c>m_proj</c>. Per pass, not per frame: the probe cube renders
    /// under its own, and a stale one would tell a stock file it was drawing 2D UI.</summary>
    private static Matrix4x4 _projMtx = Matrix4x4.Identity;
    private static int* _shaderConstI;
    private static float* _shaderConstV;
    private static Vector4* _shaderConstV4;

    /// <summary>Stand-in area ambient for the frames before the engine's first index -1 light bind. Grey, not
    /// black: a missing capture must not paint the world dark.</summary>
    internal const float DefaultAmbient = 0.25f;

    /// <summary>Texture units the shadow maps bind on. Unit 0 is the part's diffuse and gets rebound per
    /// batch, so the maps live above it and are bound once per pass.</summary>
    internal const uint SunUnit = TextureSlots.SunShadow, CubeUnit = TextureSlots.LocalShadow,
                        CubeDynUnit = TextureSlots.LocalShadowDyn,
                        SunDynUnit = TextureSlots.SunShadowDyn, SunDynUnitGrass = TextureSlots.SunShadowDynGrass;
    /// <summary>Shadow depth bias in WORLD units, sent per cascade as a fraction of that cascade's published
    /// depth range so it stays a constant world distance whatever the fit. Small because the receiver's normal
    /// offset carries most of the acne fight; <c>/shadow csmbias</c> tunes it.</summary>
    private static float _sunWorldBias => Shadows.CsmBias.V;
}
