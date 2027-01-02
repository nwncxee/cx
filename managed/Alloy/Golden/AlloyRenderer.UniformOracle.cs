using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The view every recorded block is filled for.</summary>
    private const int OracleW = 1280, OracleH = 720;
    private const float OracleNear = 0.45f, OracleFar = 210f;

    /// <summary>The frame it is filled in: no multiple of 64, which refills what it could reuse, to audit it.</summary>
    private const int OracleFrame = 1301;

    /// <summary>Synthetic texture names: two that have their image, one waiting for it, one unknown, and the frame's own.</summary>
    private const int OracleTexA = 0x7FFFFF01, OracleTexB = 0x7FFFFF02, OracleTexParked = 0x7FFFFF03, OracleTexNone = 0x7FFFFF04,   // not-an-offset: synthetic GL texture names
                      OracleTexNoise = 0x7FFFFF05, OracleTexEnv = 0x7FFFFF06, OracleTexBlack = 0x7FFFFF07;   // not-an-offset: synthetic GL texture names

    /// <summary>What a fill's inputs are set to: the settings all on or all off, and which of the frame's own terms stand.</summary>
    private sealed record OracleState(string Name)
    {
        /// <summary>Every switch on, the weather up and every map, table and engine value there; else none.</summary>
        public bool Full { get; init; } = true;
        public bool Capturing { get; init; }
        public bool Planar { get; init; }
        public bool Oit { get; init; }
        public bool DisplayBlend { get; init; }
        public bool Indoors { get; init; }
        /// <summary>The volume is the rain's veil over the area's own fog.</summary>
        public bool Veil { get; init; }
        /// <summary>The colour pass wrote the G-buffer and owes the movers' shadows.</summary>
        public bool Gbuf { get; init; }
        /// <summary>The decal layer is being written, not read.</summary>
        public bool DecalWriting { get; init; }
        /// <summary>The other half of every pair the frame alternates between.</summary>
        public bool Pong { get; init; }
    }

    private static readonly OracleState[] OracleStates =
    [
        new("on"), new("off") { Full = false }, new("capture") { Capturing = true }, new("mirror") { Capturing = true, Planar = true },
        new("oit") { Oit = true, DisplayBlend = true }, new("indoors") { Indoors = true, Veil = true, Gbuf = true, DecalWriting = true, Pong = true },
    ];

    /// <summary>One run's device, inputs and rows.</summary>
    private sealed class OracleRun(UniformSink to, ExtenderLog log, VkBackend vk)
    {
        public readonly UniformSink To = to;
        public readonly ExtenderLog Log = log;
        public readonly VkBackend Vk = vk;
        public readonly CommandList Cl = new("uniform oracle", 1 << 16, log);
        /// <summary>The view as passes take it, which stays where it is: its address is handed about.</summary>
        public readonly int[] Rect = GC.AllocateArray<int>(4, pinned: true);
        public int* Viewport { get { fixed (int* p = Rect) return p; } }
        /// <summary>A view and a projection of a few binary digits a lane: their product and its inverse come out the same with fused
        /// multiply-adds and without, on every build.</summary>
        public readonly Matrix4x4 View = new(0.75f, -0.25f, 0.5f, 0f, 0.25f, 0.5f, -0.75f, 0f, -0.5f, 1f, 0.25f, 0f, -25.5f, -11.25f, -3f, 1f);
        public readonly Matrix4x4 Proj = WorldDepth.Fold(new Matrix4x4(1f, 0f, 0f, 0f, 0f, 2f, 0f, 0f, 0f, 0f, -1.0625f, -1f, 0f, 0f, -1.03125f, 0f));
        public Matrix4x4 Vp => View * Proj;
        /// <summary>The engine's runtime block and its shader constants.</summary>
        public readonly byte[] Runtime = GC.AllocateArray<byte>(1024, pinned: true);
        public readonly float[] ConstF = GC.AllocateArray<float>(64, pinned: true), ConstV = GC.AllocateArray<float>(16, pinned: true);
        public readonly int[] ConstI = GC.AllocateArray<int>(64, pinned: true);
        public readonly Vector4[] ConstV4 = GC.AllocateArray<Vector4>(32, pinned: true);
        /// <summary>The program last offered in place of a device's, which the next question about one is of; a hosted text
        /// answers ahead of it.</summary>
        public ProgOffer Offer;
        public (string Name, VkProgramText Text)? Hosted;
        /// <summary>The loose and pass block offsets the next bind names, and the loose block's size.</summary>
        public int Loose, Pass, LooseLen;
    }

    /// <summary>Every row of one block layout, in the order the table holds them.</summary>
    internal static void UniformOracleRows(UniformSink to, ExtenderLog log)
    {
        var vk = VkBackend.Headless(log, UniformOracle.UniformAlign);
        var r = new OracleRun(to, log, vk);
        (r.Rect[2], r.Rect[3]) = (OracleW, OracleH);
        vk.Fake!.Program = got => OracleView(r, got);
        to.Device = vk.Fake;
        using var pins = new UniformPins();
        pins.Hold(_vkc, v => _vkc = v, new VkColourState { Dev = vk });
        pins.Hold(_frameSeq, v => _frameSeq = v, OracleFrame);
        pins.Hold(HeldInputs.S.Clock, v => HeldInputs.S.Clock = v, 17.25f);
        try
        {
            RustHost.ProgTaker = o => { r.Offer = o; return 0; };
            to.Check.Expect(VkEnsure(vk, OracleW, OracleH, log), "the colour bracket stands on a device that makes nothing");
            OracleTextures(pins, vk);
            OracleWorld(r);
            OracleDispatches(r);
            OracleEffects(r);
            OracleSurfaces(r);
            OracleHosted(r);
            OracleSceneWaits(r);
            to.Say("unset", "members no recorded state fills", string.Join(' ', to.NeverSet));
        }
        finally { RustHost.ProgTaker = null; }
    }

    /// <summary>What the program just built declares, read from its own text and modules as the renderer's table reads one it
    /// holds on a device.</summary>
    private static ProgView? OracleView(OracleRun r, ProgGot got)
    {
        if (!got.Made) return null;
        (string label, VkProgramText t) = r.Hosted ?? (r.Offer.Label, SlotPrograms.Text((ProgEffect)r.Offer.Slot, null, got.Embedded));
        if (t.Error != null) return null;
        (ShaderStage Kind, string Text)[] stages = t.Ts.Length > 0
            ? [(ShaderStage.Fragment, VkBackend.Translate(t.Fs)), (ShaderStage.Mesh, t.Ms), (ShaderStage.Task, t.Ts)]
            : [(ShaderStage.Fragment, VkBackend.Translate(t.Fs)), (ShaderStage.Vertex, VkBackend.Translate(t.Vs))];
        var v = new ProgView
        {
            Label = label, Declares = t,
            Writes = t.Ts.Length > 0 ? 0 : (!t.Fs.Contains("#define CX_BLENDED_LIT") && t.Fs.Contains("oReflN") ? RustHost.ProgWritesReflection : 0)
                   | (t.Fs.Contains("fragReact") ? RustHost.ProgWritesReactive : 0) | (t.Fs.Contains("oFolAlbedo") ? RustHost.ProgWritesFoliage : 0),
        };
        VkBackend.HeadlessIds ids = r.Vk.Fake!;
        if (t.Ts.Length > 0) { v.Shaders[2] = ids.Make(label + " task"); v.Shaders[3] = ids.Make(label + " mesh"); }
        else v.Shaders[0] = ids.Make(label + " vertex");
        v.Shaders[1] = ids.Make(label + " fragment");
        byte[]? first = null, fragment = null;
        foreach ((ShaderStage kind, string text) in stages)
        {
            byte[]? module = VulkanToolchain.CompileOffThread(text, "uniform oracle", kind, out string error);
            r.To.Check.Expect(module != null, $"{label}'s {kind} stage compiles ({error})");
            if (module == null) return null;
            if (kind == ShaderStage.Fragment) fragment = module;
            else if (kind != ShaderStage.Mesh) first = module;
        }
        v.Loose = RustHost.LooseLaidOut(label, t.Loose, first, fragment);
        RustHost.LooseMembers(r.Vk.Handle, v.Loose, out v.BlockBytes);
        return v;
    }

    /// <summary>The texture names the rows use: two and the frame's own with their images, one still waiting.</summary>
    private static void OracleTextures(UniformPins pins, VkBackend vk)
    {
        foreach ((int gl, string name) in ((int, string)[])[(OracleTexA, "texture A"), (OracleTexB, "texture B"), (OracleTexNoise, "noise"), (OracleTexEnv, "environment map"), (OracleTexBlack, "black map")])
        {
            RustHost.P19TexVkSeatSynthetic((uint)gl, OracleImage(vk, name).Value);
            pins.Hold(0, _ => RustHost.P19TexVkUnparkSynthetic((uint)gl), 0);
            RustHost.P19TexVkSeatSynthetic((uint)gl, OracleImage(vk, name).Value);
        }
        VkTextures.ParkForCheck(OracleTexParked);
        bool parked = true;
        pins.Hold(true, _ => { if (parked) parked = false; else VkTextures.UnparkForCheck(OracleTexParked); }, true);
        pins.Hold((uint)OwnedTextures.StandInName(StandIn.Black), static t => RustHost.P19TexStandInSet((int)StandIn.Black, t), 0u);
    }

    private static ImageId OracleImage(VkBackend vk, string name, ImageKind kind = ImageKind.Tex2D)
        => vk.CreateImage(new ImageDesc(kind, Format.Rgba8, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, name));

    private static BufferId OracleBuffer(VkBackend vk, string name) => vk.CreateBuffer(new BufferDesc(1, BufferUse.Storage, MemoryKind.Device, name));

    private static SamplerId OracleSampler(VkBackend vk, string name)
        => new(vk.Fake!.Make($"smp {name}"));

    /// <summary>Everything a fill or a bind reads, at the values <paramref name="st"/> names, until the pins go.</summary>
    private static UniformPins OraclePins(OracleRun r, OracleState st)
    {
        VkBackend vk = r.Vk;
        VkColourState c = _vkc;
        bool on = st.Full;
        var p = new UniformPins();
        p.Knobs(on);
        OracleFrameInputs(p, r, st);
        p.Hold((_capturing, _planar, _mirrorZ, _sceneEnv, _lodScale), v => (_capturing, _planar, _mirrorZ, _sceneEnv, _lodScale) = v,
               (st.Capturing, st.Planar, st.Planar ? 2.5f : 0f, on, on ? 0.77f : 0f));
        p.Hold(_eyePos, v => _eyePos = v, new Vector3(33f, 21f, 9f));
        p.Hold(_projMtx, v => _projMtx = v, r.Proj);
        p.Hold(_engineU, v => _engineU = v, new EngineNamedState { CurView = r.View });
        p.Hold((_ps.Valid, _ps.Stamp), v => (_ps.Valid, _ps.Stamp) = v, (false, _ps.Stamp + 1));
        p.Hold(PostStack.TaaLive, v => PostStack.TaaLive = v, on);
        p.Hold((PostChain.JitterX, PostChain.JitterY), v => (PostChain.JitterX, PostChain.JitterY) = v, on ? (0.0003125f, -0.00078125f) : (0f, 0f));
        p.Hold(HeldInputs.S.Noise, v => HeldInputs.S.Noise = v, on ? OracleTexNoise : 0);
        p.Hold(HeldInputs.S.EnvMap, v => HeldInputs.S.EnvMap = v, on ? OracleTexEnv : 0);
        p.Hold(vk.Fake!.SkyMap, v => vk.Fake.SkyMap = v, on ? OracleImage(vk, "sky view map").Value : 0);
        CasterPass.UniformOraclePins(p, vk, OracleFrame, on);
        AlloyLights.UniformOraclePins(p, OracleW, OracleH, OracleNear, OracleFar);
        SceneFog.UniformOraclePins(p, on);
        EnvProbe.UniformOraclePins(p, on);
        AlloyWind.UniformOraclePins(p, on);
        SsaoPassVk.UniformOraclePins(p, vk, OracleFrame, on);
        FogVolume.UniformOraclePins(p, vk, on, st.Veil);
        LightmapBake.UniformOraclePins(p, vk, on);
        Weather.UniformOraclePins(p, OracleFrame, on, st.Indoors);
        DecalLayer.UniformOraclePins(p);
        AirScene.UniformOraclePins(p, on, st.Indoors);
        GrassField.UniformOraclePins(p);
        MotionVectors.UniformOraclePins(p);
        FluidWater.UniformOraclePins(p, on);

        p.Hold((c.FrameNow, c.LightRec, c.DisplayBlend, c.Oit, c.GbufWritten, c.MoverDebt, c.G3Written, c.KindsWritten, c.WhiteIndex, c.NullIndex),
               v => (c.FrameNow, c.LightRec, c.DisplayBlend, c.Oit, c.GbufWritten, c.MoverDebt, c.G3Written, c.KindsWritten, c.WhiteIndex, c.NullIndex) = v,
               (12.625f, on && !st.Capturing, st.DisplayBlend, st.Oit, on && !st.Gbuf || st.Gbuf, st.Gbuf, on, on ? SurfaceKind.Cloth : SurfaceKind.None, 41u, 43u));
        p.Hold((c.Records, c.Slots, c.BonesA, c.BonesB, c.TexH, c.Plt, c.Palette.Image, c.ContentRows, c.ContentSentN, c.BonesParity),
               v => (c.Records, c.Slots, c.BonesA, c.BonesB, c.TexH, c.Plt, c.Palette.Image, c.ContentRows, c.ContentSentN, c.BonesParity) = v,
               !on ? (OracleBuffer(vk, "draw records"), OracleBuffer(vk, "draw order"), default, default, OracleBuffer(vk, "texture handles"), default, default, default, 0, 0)
                   : (OracleBuffer(vk, "draw records"), OracleBuffer(vk, "draw order"), OracleBuffer(vk, "bones A"), OracleBuffer(vk, "bones B"), OracleBuffer(vk, "texture handles"),
                      OracleBuffer(vk, "palette rows"), OracleImage(vk, "master palette"), OracleBuffer(vk, "content table"), 640, st.Pong ? 1 : 0));
        c.Snapshot.Remade();
        if (on && c.Snapshot.Take(r.Cl, new ImageId(1), new ImageId(2), 1, 1)) r.Cl.TakePending();
        p.Hold(0, _ => c.Snapshot.Remade(), 0);

        p.Hold(_vkProbe, v => _vkProbe = v, new VkProbeState
        {
            Dev = vk, View = !on ? default : new RustAlloyProbeView { Tex = OracleImage(vk, "probe").Value, Sh = OracleBuffer(vk, "probe harmonics").Value, Smp = OracleSampler(vk, "probe").Value, Size = 128, Mips = 6 },
        });
        var def = new VkDeferredState { Dev = vk, Block = OracleBuffer(vk, "deferred block") };
        if (on)
            (def.Lights, def.Stats, def.LightRec, def.ShVis, def.ShKey, def.MoverOcc) =
                (OracleBuffer(vk, "light records"), OracleBuffer(vk, "walk counters"), OracleImage(vk, "light record"), OracleImage(vk, "shadow record"), OracleImage(vk, "shadow record key"), OracleImage(vk, "mover occlusion"));
        for (int i = 0; i < def.SlotLight.Length; i++) def.SlotLight[i] = on ? 63 - i : 0f;
        p.Hold(_vkdef, v => _vkdef = v, def);
        p.Hold(_vkcl, v => _vkcl = v, new VkClusterState
        {
            Dev = vk, Grid = !on ? default : new RustAlloyLightGridView { Fresh = 1, Filled = 1, Counts = OracleBuffer(vk, "froxel counts"), Idx = OracleBuffer(vk, "froxel lights"), Movers = OracleBuffer(vk, "mover spheres") },
        });
        p.Hold(_vkLightVol, v => _vkLightVol = v, new VkLightVolState
        {
            Dev = vk, Image = on ? OracleImage(vk, "light volume") : default, FrameMap = on ? new Vector4(0.031f, -0.4f, 0.027f, 0.8f) : default, FrameLive = on ? 5 : 0,
        });
        p.Hold(_vkOit, v => _vkOit = v, new VkOitState
        {
            Dev = vk, FrontDepth = OracleImage(vk, "blended front depth"), FolAlbedo = OracleImage(vk, "foliage albedo"), FolNormal = OracleImage(vk, "foliage normal"),
        });
        p.Hold(_vkWxs, v => _vkWxs = v, !on ? new VkWxSurfState { Dev = vk } : new VkWxSurfState
        {
            Dev = vk, Clamp = OracleSampler(vk, "weather clamp"), NearClamp = OracleSampler(vk, "weather nearest"), Tile = OracleSampler(vk, "weather tile"), Print = OracleSampler(vk, "weather prints"),
            CoverDepth = OracleImage(vk, "cover depth"), Esm0 = OracleImage(vk, "snow field 0"), Esm1 = OracleImage(vk, "snow field 1"), Map = OracleImage(vk, "wetness map"),
            ShelTex = OracleImage(vk, "shelter cache"), NoiseTex = OracleImage(vk, "weather noise"), RipTex = OracleImage(vk, "ripples"), Track = OracleImage(vk, "footprints"),
            SnowClump = OracleImage(vk, "snow lumps"), EsmHolds = true, MapHolds = true, ShelHolds = true, RipHolds = true,
        });
        p.Hold(_vkWater, v => _vkWater = v, new VkWaterState
        {
            Dev = vk, Snap = OracleSampler(vk, "water snapshot"), Noise = OracleSampler(vk, "water noise"), Ready = on, NoiseReady = on, EnvLive = on,
            Col = OracleImage(vk, "water colour"), Dep = OracleImage(vk, "water depth"), View = r.View, Proj = WorldDepth.Unfold(r.Proj),
        });
        p.Hold(_vkFluid, v => _vkFluid = v, OracleFluid(vk, on, st.Pong));
        p.Hold(_vkDecals, v => _vkDecals = v, new VkDecalState
        {
            Dev = vk, Layer = OracleImage(vk, "decal layer"), Surf = OracleImage(vk, "decal surface"), Nrm = OracleImage(vk, "decal normal"), Pbr = OracleImage(vk, "decal material"),
            Depth = OracleImage(vk, "decal depth"), LiveAt = on ? OracleFrame : -1, Writing = st.DecalWriting,
        });
        p.Hold(_vkHl, v => _vkHl = v, new VkHlState { Dev = vk, TwinColour = new Vector4(0.9f, 0.7f, 0.2f, 0.5f) });
        return p;
    }

    /// <summary>The fluid water's images and uniform block, all there or none, on the <paramref name="pong"/> side of each pair.</summary>
    private static VkFluidWaterState OracleFluid(VkBackend vk, bool on, bool pong)
    {
        var f = new VkFluidWaterState { Dev = vk };
        ref VkFluidArea a = ref f.Area.Current;
        if (!on) return f;
        (a.FftInitialized, a.ObsCaptured, a.FlowSolved, a.NsReady, a.GroundWetReady) = (true, true, true, true, true);
        (a.CurrentUboOffset, a.UboBlockBytes, a.UboFrame) = (512, 1024, OracleFrame);
        int side = Math.Max(FluidWater.GridSize, 16), k = pong ? 1 : 0;
        (f.LinearClamp, f.LinearRepeat, f.Ubo) = (OracleSampler(vk, "fluid clamp"), OracleSampler(vk, "fluid repeat"), OracleBuffer(vk, "fluid block"));
        (f.SimA, f.SimB, f.SimSize, f.SimPing) = (OracleImage(vk, "fluid grid A"), OracleImage(vk, "fluid grid B"), side, k);
        (f.GroundWetA, f.GroundWetB, f.WetSize, f.WetPing) = (OracleImage(vk, "ground wetness A"), OracleImage(vk, "ground wetness B"), side, k);
        (f.OceanC0, f.OceanC0N, f.OceanC1) = (OracleImage(vk, "ocean 0"), OracleImage(vk, "ocean 0 slope"), OracleImage(vk, "ocean 1"));
        (f.Obstacle, f.HullMap, f.HullCount, f.FlowField, f.WaterDep) = (OracleImage(vk, "obstacles"), OracleImage(vk, "hulls"), 2, OracleImage(vk, "flow field"), OracleImage(vk, "fluid depth"));
        (f.NsVelA, f.NsVelB, f.NsPing) = (OracleImage(vk, "fluid velocity A"), OracleImage(vk, "fluid velocity B"), k);
        return f;
    }

    /// <summary>What the engine hands the frame: the area's lights and fog, the camera, the runtime block and the shader
    /// constants; without <see cref="OracleState.Full"/>, a frame that has read none of them yet.</summary>
    private static void OracleFrameInputs(UniformPins p, OracleRun r, OracleState st)
    {
        bool on = st.Full;
        p.Hold((FrameInputs.HasAreaAmbient, FrameInputs.HasAreaDiffuse, FrameInputs.AreaAmbient, FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir),
               v => (FrameInputs.HasAreaAmbient, FrameInputs.HasAreaDiffuse, FrameInputs.AreaAmbient, FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir) = v,
               (on, on, new Vector3(0.21f, 0.24f, 0.31f), new Vector3(0.83f, 0.71f, 0.52f), Vector3.Normalize(new Vector3(0.4f, 0.3f, 0.85f))));
        p.Hold((FrameInputs.FogOn, FrameInputs.FogStart, FrameInputs.FogEnd, FrameInputs.HasAreaFogAmount, FrameInputs.FogAmount, FrameInputs.FogColor),
               v => (FrameInputs.FogOn, FrameInputs.FogStart, FrameInputs.FogEnd, FrameInputs.HasAreaFogAmount, FrameInputs.FogAmount, FrameInputs.FogColor) = v,
               (on, 14f, 96f, on, 37f, new Vector3(0.44f, 0.51f, 0.63f)));
        p.Hold((FrameInputs.Interior, FrameInputs.Night, FrameInputs.Blind, FrameInputs.AreaExtent), v => (FrameInputs.Interior, FrameInputs.Night, FrameInputs.Blind, FrameInputs.AreaExtent) = v,
               (st.Indoors, false, false, new Vector2(120f, 80f)));
        p.Hold((FrameInputs.HasSun, FrameInputs.SunDir, FrameInputs.HasCamera, FrameInputs.CameraPos, FrameInputs.CameraRot),
               v => (FrameInputs.HasSun, FrameInputs.SunDir, FrameInputs.HasCamera, FrameInputs.CameraPos, FrameInputs.CameraRot) = v,
               (on, Vector3.Normalize(new Vector3(0.4f, 0.3f, 0.85f)), on, new Vector3(33f, 21f, 9f), new Quaternion(0.1f, 0.7f, -0.1f, 0.7f)));
        p.Hold((FrameInputs.HasSceneCam, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd, FrameInputs.SceneCamP11), v => (FrameInputs.HasSceneCam, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd, FrameInputs.SceneCamP11) = v,
               (on, new Vector3(33f, 21f, 9f), Vector3.Normalize(new Vector3(7f, 23f, -8f)), 1.9f));
        p.Hold((FrameInputs.HasPerspective, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar, FrameInputs.CamViewW, FrameInputs.CamViewH),
               v => (FrameInputs.HasPerspective, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar, FrameInputs.CamViewW, FrameInputs.CamViewH) = v,
               (on, 55f, 16f / 9f, OracleNear, OracleFar, OracleW, OracleH));
        p.Hold((FrameInputs.HasFocus, FrameInputs.Focus), v => (FrameInputs.HasFocus, FrameInputs.Focus) = v, (on, new Vector3(40f, 44f, 1f)));
        if (on)
        {
            DbId tile = SceneDb.Tiles.Alloc();
            SceneDb.TileIsBorder[tile.Index] = true;
            bool made = false;
            p.Hold(0, _ => { if (!made) made = true; else { SceneDb.TileIsBorder[tile.Index] = false; SceneDb.Tiles.Free(tile); } }, 0);
        }

        for (int i = 0; i < r.ConstF.Length; i++) r.ConstF[i] = 0.5f + 0.25f * i;
        for (int i = 0; i < r.ConstV.Length; i++) r.ConstV[i] = 11f + 3f * i;
        for (int i = 0; i < r.ConstI.Length; i++) r.ConstI[i] = 101 + i;
        for (int i = 0; i < r.ConstV4.Length; i++) r.ConstV4[i] = new Vector4(i + 0.1f, i + 0.2f, i + 0.3f, i + 0.4f);
        fixed (byte* rt = r.Runtime) fixed (float* f = r.ConstF, v3 = r.ConstV) fixed (int* n = r.ConstI) fixed (Vector4* v4 = r.ConstV4)
        {
            p.Hold((nint)_runtime, v => _runtime = (byte*)v, on ? (nint)rt : 0);
            p.Hold((nint)_shaderConstF, v => _shaderConstF = (float*)v, on ? (nint)f : 0);
            p.Hold((nint)_shaderConstV, v => _shaderConstV = (float*)v, on ? (nint)v3 : 0);
            p.Hold((nint)_shaderConstI, v => _shaderConstI = (int*)v, on ? (nint)n : 0);
            p.Hold((nint)_shaderConstV4, v => _shaderConstV4 = (Vector4*)v, on ? (nint)v4 : 0);
        }
        if (!on) return;
        ShaderExposedRuntimeData e = Rt;
        e.TimeOfDay = 43210; e.AreaWind = new Vector3(0.7f, -0.3f, 0.1f); e.AreaFlags = 0x15; e.AreaWeatherType = 1; e.AreaWeatherDensity = 0.65f;   // not-an-offset: area flag bits
        e.CamPos = new Vector3(33f, 21f, 9f); e.CamFocus = new Vector3(40f, 44f, 1f); e.PlayerPos = new Vector3(40.5f, 43f, 0.25f); e.CamDist = 26f; e.CamPitch = 0.6f;
        e.ModuleYear = 1372; e.ModuleMonth = 7; e.ModuleDay = 19; e.ModuleHour = 15; e.ModuleDawnHour = 6; e.ModuleDuskHour = 18; e.ModuleMinutesPerHour = 2;
        e.ModuleTimeIntoTransition = 0.3f; e.ModuleTransitionTime = 1.5f; e.MouseX = 611; e.MouseY = 402; e.MouseButtons = 2;
    }

    // --- what a row says of a bind

    private static string OracleName(uint id) => _vkc.Dev!.Fake!.Name(id);

    /// <summary>A buffer binding: the arena's blocks by what they are, any other buffer by its name and range.</summary>
    private static string OracleBufferText(OracleRun r, BufferBinding b)
    {
        VkColourState s = _vkc;
        if (b.Buffer.IsNull) return "null";
        if (b.Buffer == s.Arena)
            return b.Offset == r.Pass && b.Bytes == PassBytes ? "PASS" : b.Offset == s.EngineAt && b.Bytes == EngineBytes ? "ENGINE"
                 : b.Offset == r.Loose && b.Bytes == r.LooseLen ? "LOOSE" : string.Create(CultureInfo.InvariantCulture, $"arena {b.Offset}+{b.Bytes}");
        return OracleName(b.Buffer.Value) + (b.Offset != 0 || b.Bytes != 0 ? string.Create(CultureInfo.InvariantCulture, $" {b.Offset}+{b.Bytes}") : "");
    }

    private static string OracleImageText(ImageBinding b)
        => b.Image.IsNull ? "null" : OracleName(b.Image.Value) + (b.Sampler.IsNull ? "" : " / " + OracleName(b.Sampler.Value)) + (b.Mip != 0 ? $" mip {b.Mip}" : "");

    private static string OracleBinds(OracleRun r, ReadOnlySpan<BufferBinding> ubo, ReadOnlySpan<BufferBinding> ssbo, ReadOnlySpan<ImageBinding> tex, ReadOnlySpan<ImageBinding> img)
    {
        var sb = new StringBuilder();
        foreach (BufferBinding b in ubo) sb.Append(CultureInfo.InvariantCulture, $"u{b.Slot}=").Append(OracleBufferText(r, b)).Append("; ");
        foreach (BufferBinding b in ssbo) sb.Append(CultureInfo.InvariantCulture, $"s{b.Slot}=").Append(OracleBufferText(r, b)).Append("; ");
        foreach (ImageBinding b in tex) sb.Append(CultureInfo.InvariantCulture, $"t{b.Slot}=").Append(OracleImageText(b)).Append("; ");
        foreach (ImageBinding b in img) sb.Append(CultureInfo.InvariantCulture, $"i{b.Slot}=").Append(OracleImageText(b)).Append("; ");
        return sb.Length == 0 ? "nothing" : sb.ToString(0, sb.Length - 2);
    }

    /// <summary>Every set <paramref name="record"/> binds, and every constant block it pushes. Each block of the
    /// arena it binds was uploaded first, whole and as it stands, by this list or by one that left its uploads in
    /// <paramref name="sent"/>; but for the pass block, which goes with the first pass of the frame to stage it.</summary>
    private static void OracleSet(OracleRun r, string name, Action<CommandList> record, List<(long At, byte[] Bytes)>? sent = null)
    {
        record(r.Cl);
        CommandReader read = r.Cl.TakePending();
        int sets = 0;
        sent ??= [];
        while (read.Next(out Op op))
            switch (op)
            {
                case Op.BindSet:
                    BindSetCmd c = read.Read<BindSetCmd>();
                    ReadOnlySpan<BufferBinding> ubo = read.Span<BufferBinding>(c.Uniforms);
                    // a pass that stages for itself says in its set where its block went
                    if (r.Loose < 0) foreach (BufferBinding b in ubo) if (b.Slot == UboSlots.Loose && b.Buffer == _vkc.Arena) r.Loose = (int)b.Offset;
                    foreach (BufferBinding b in ubo)
                        if (b.Buffer == _vkc.Arena && b.Slot != UboSlots.Pass)
                            r.To.Check.Expect(sent.Exists(u => u.At <= b.Offset && b.Offset + b.Bytes <= u.At + u.Bytes.Length
                                                                 && u.Bytes.AsSpan((int)(b.Offset - u.At), (int)b.Bytes).SequenceEqual(_vkc.ArenaBytes.Slice((int)b.Offset, (int)b.Bytes))),
                                              $"{name}: the block at binding {b.Slot} is uploaded before the set that binds it");
                    r.To.Say("bind", name, OracleBinds(r, ubo, read.Span<BufferBinding>(c.Storage), read.Span<ImageBinding>(c.Sampled), read.Span<ImageBinding>(c.StorageImages)));
                    sets++;
                    break;
                case Op.PushConstants: r.To.Block($"{name}, pushed", read.Span<byte>(read.Read<PushConstantsCmd>().Bytes)); break;
                case Op.UpdateBuffer:
                    UpdateBufferCmd u = read.Read<UpdateBufferCmd>();
                    byte[] bytes = read.Span<byte>(u.Bytes).ToArray();
                    if (u.Buffer == _vkc.Arena) sent.Add((u.Offset, bytes));
                    break;
                case Op.ZeroBuffer: read.Read<ZeroBufferCmd>(); break;
                case Op.ClearImage or Op.GenerateMips: read.Read<ImageId>(); break;
                case Op.SetPipeline: read.Read<PipelineId>(); break;
                case Op.Dispatch or Op.DrawMeshTasks: read.Read<DispatchCmd>(); break;
                case Op.ReadImages: read.Span<ImageId>(read.Read<ReadImagesCmd>().Images); break;
                default: r.To.Check.Expect(false, $"{name} records {op}, which the oracle does not read"); return;
            }
        r.To.Check.Expect(sets > 0, $"{name} records a bind set");
    }

    /// <summary>What <paramref name="p"/>'s declarations were resolved to: each slot's kind, and a sampler's stand-in.</summary>
    private static void OraclePlan(OracleRun r, string name, VkProg p)
    {
        var sb = new StringBuilder();
        RustAlloyPlanEntry[] Of(byte c) => Array.FindAll(p.Plan, e => e.Class == c);
        foreach (RustAlloyPlanEntry e in Of(RustAlloyPlanEntry.Uniform)) sb.Append(CultureInfo.InvariantCulture, $"u{e.Binding}={(VkUboKind)e.Kind}; ");
        foreach (RustAlloyPlanEntry e in Of(RustAlloyPlanEntry.Storage)) sb.Append(CultureInfo.InvariantCulture, $"s{e.Binding}={(VkSsboKind)e.Kind}; ");
        foreach (RustAlloyPlanEntry e in Of(RustAlloyPlanEntry.Sampled)) sb.Append(OracleEntry(in e, p.Opaques));
        foreach (RustAlloyPlanEntry e in Of(RustAlloyPlanEntry.Image)) sb.Append(CultureInfo.InvariantCulture, $"i{e.Binding}={(DecalImage)e.Kind}; ");
        r.To.Say("plan", name, sb.Length == 0 ? "nothing" : sb.ToString(0, sb.Length - 2));
    }

    private static string OracleEntry(in RustAlloyPlanEntry e, VkOpaque[] declared)
    {
        string unit = e.Unit != 0 ? string.Create(CultureInfo.InvariantCulture, $" {e.Unit}") : "";
        string name = (VkSampledKind)e.Kind == VkSampledKind.CustomName ? " " + declared[e.Decl].Name : "";
        string compared = (e.Flags & RustAlloyPlanEntry.Shadow) != 0 ? " compared" : "";
        return string.Create(CultureInfo.InvariantCulture, $"t{e.Binding}={(VkSampledKind)e.Kind}{unit}{name} or {(VkStandInKind)e.StandIn}{compared}; ");
    }

    // --- the programs the world is drawn with

    /// <summary>The programs <see cref="VkStageProgram"/> fills.</summary>
    private static readonly ProgId[] OracleWorldPrograms =
        [.. VkFramePrograms, ProgId.LitDeferredNoSun, ProgId.LitDeferredNoSoft, ProgId.Decal, ProgId.Water, ProgId.WaterFluid, ProgId.FluidObs, ProgId.SpillFloor, ProgId.GroundColour, ProgId.GlowOcclude, ProgId.Glass];

    private static void OracleWorld(OracleRun r)
    {
        var progs = new List<(string Name, VkProg P)>();
        foreach (ProgId id in OracleWorldPrograms)
        {
            VkProg? p = VkGet(r.Vk, id);
            r.To.Check.Expect(p != null, $"world program {id} builds");
            if (p == null) continue;
            if (id is ProgId.Water or ProgId.WaterFluid) OracleUnnamed(p);
            progs.Add((id.ToString(), p));
            OraclePlan(r, id.ToString(), p);
        }
        foreach (OracleState st in OracleStates)
        {
            using UniformPins pins = OraclePins(r, st);
            VkArenaRewind();
            foreach ((string name, VkProg p) in progs) OracleWorldBind(r, $"{name}, {st.Name}", p);
            // the row above is a program no stage finished: this one is built as the water class builds it
            r.To.Check.Expect(VkWaterProgramEnsure(r.Vk, _vkWater, r.Log), "the stock water builds");
            if (_vkWater.Prog is { } stock) OracleWorldBind(r, $"stock water, {st.Name}", stock);
            r.To.Block($"pass block, {st.Name}", _vkc.ArenaBytes.Slice(Math.Max(_vkc.PassAt, 0), PassBytes));
            r.To.Block($"engine block, {st.Name}", _vkc.ArenaBytes.Slice(Math.Max(VkEngine(), 0), EngineBytes));
            OracleFrameBinds(r, st.Name);
        }
    }

    /// <summary>Water program <paramref name="p"/> without the names its class looks up when it builds the stage: the rows that go
    /// by the program's own name were recorded so, and hold those members at zero. The class's own stages have rows of
    /// their own.</summary>
    private static void OracleUnnamed(VkProg p)
    {
        LooseMember[] all = VkMembers(p), known = Array.FindAll(all, m => m.Name is not ("uView" or "uProj" or "uNearFar" or "uEnvOk" or "uSplash" or "uLocalCubes"
                                                                                 or "uFlFlow" or "uFlFlowTune" or "uFlMatter"));
        RustHost.cxrs_alloy_loose_remove(p.LooseDev, p.Loose);
        p.Loose = RustHost.LooseAdd(p.LooseDev, p.Label, known, p.BlockBytes);
        _vkc.Dev!.Fake!.Whole[p.Loose] = all;
    }

    /// <summary>Does <paramref name="p"/>'s loose block hold <paramref name="name"/>?</summary>
    private static bool VkHas(VkProg p, string name) => Array.Exists(VkMembers(p), m => m.Name == name);

    /// <summary>One bind of <paramref name="p"/> as the frame makes one: its loose block filled and staged, then its set as the
    /// world pass's record resolves it, and what of it the program hands Rust as its own.</summary>
    private static void OracleWorldBind(OracleRun r, string name, VkProg p, int tex = OracleTexA)
    {
        Matrix4x4 vp = r.Vp;
        VkColourState s = _vkc;
        r.To.Taps(name, () =>
        {
            bool ok = VkStageProgram(p, in vp, r.Viewport, OracleNear, OracleFar, out r.Loose, out r.Pass);
            r.To.Check.Expect(ok, $"{name} is staged");
        });
        r.LooseLen = p.BlockBytes;
        VkWorldBegin(WorldKindGbuf);
        VkWorldBind(_vkWorld, s, p, p.Rust, tex, in vp, r.Viewport, OracleNear, OracleFar);
        _vkWorld.Collecting = false;
        OracleWorldResolved(r, name, p);
        OracleWorldLast(r, name, p);
    }

    /// <summary>The last bind the world pass gathered: the offsets and flags it hands Rust, and the program's own images.</summary>
    private static void OracleWorldLast(OracleRun r, string name, VkProg p)
    {
        VkWorldState w = _vkWorld;
        ref RustAlloyWorldBind d = ref w.Binds[w.NBinds - 1];
        r.To.Check.Expect(d.LooseAt == r.Loose && d.LooseLen == r.LooseLen && d.PassAt == r.Pass && (d.EngineAt < 0 || d.EngineAt == _vkc.EngineAt),
                          $"{name}: the world pass is handed the blocks the bind staged");
        r.To.Say("own", name, string.Create(CultureInfo.InvariantCulture, $"flags {d.Flags}{(d.LightRec != 0 ? " light-record" : "")}{(d.PassAt >= 0 ? " PASS" : "")}{(d.EngineAt >= 0 ? " ENGINE" : "")}: ")
            + OracleBinds(r, default, w.Storage.AsSpan(d.StorageAt, d.StorageN), OracleOwn(p, w.Sampled.AsSpan(d.OwnAt, d.OwnN), [d.Tex]), w.Images.AsSpan(d.ImagesAt, d.ImagesN)));
    }

    /// <summary>A draw's own images as Rust binds them: what the shim listed (<paramref name="own"/>, the caller's before
    /// what <see cref="VkRustOwn"/> adds) with the textures <paramref name="units"/> names, each at its place in
    /// <paramref name="p"/>'s plan.</summary>
    private static ImageBinding[] OracleOwn(VkProg p, ReadOnlySpan<ImageBinding> own, ReadOnlySpan<int> units)
    {
        var all = new ImageBinding[p.Plan.Length];
        int n, listed = 0, images = 0;
        VkRustOwn(p, _vkc, all, ref listed, new ImageBinding[p.Plan.Length], ref images);
        ReadOnlySpan<ImageBinding> callers = own[..Math.Max(own.Length - listed, 0)];
        fixed (RustAlloyPlanEntry* pe = p.Plan)
        fixed (int* pu = units)
        fixed (ImageBinding* po = own, pa = all)
            n = (int)RustHost.cxrs_alloy_colour_own(pe, (nuint)p.Plan.Length, pu, (nuint)units.Length, po, (nuint)own.Length, pa, (nuint)all.Length);
        var list = new List<ImageBinding>(callers.ToArray());
        foreach (ImageBinding b in all.AsSpan(0, n)) if (!callers.Contains(b)) list.Add(b);
        return [.. list];
    }

    /// <summary>The frame's resources by kind, as every pass recorded in Rust is handed them.</summary>
    private static void OracleFrameBinds(OracleRun r, string name)
    {
        VkColourState s = _vkc;
        var all = new RustAlloyReads { Ubo = uint.MaxValue, Ssbo = uint.MaxValue, Sampled = (1ul << Enum.GetValues<VkSampledKind>().Length) - 1, Images = 1 };
        VkRustBinds(s, in all, r.Pass = VkArenaPass(), VkEngine(), s.Slots, out RustAlloyFrameBinds t);
        r.To.Say("frame", name, OracleKinds(r, ref t));
        VkRustCasterBinds(out t);
        r.To.Say("frame", name + ", casters", OracleKinds(r, ref t));
    }

    private static string OracleKinds(OracleRun r, ref RustAlloyFrameBinds t)
    {
        var sb = new StringBuilder();
        foreach (VkUboKind k in Enum.GetValues<VkUboKind>()) sb.Append(k).Append('=').Append(OracleBufferText(r, t.Ubo[(int)k])).Append("; ");
        foreach (VkSsboKind k in Enum.GetValues<VkSsboKind>()) sb.Append(k).Append('=').Append(OracleBufferText(r, t.Ssbo[(int)k])).Append("; ");
        foreach (VkSampledKind k in Enum.GetValues<VkSampledKind>()) sb.Append(k).Append('=').Append(OracleImageText(t.Sampled[(int)k])).Append("; ");
        foreach (VkStandInKind k in Enum.GetValues<VkStandInKind>()) sb.Append("or ").Append(k).Append('=').Append(OracleImageText(t.StandIn[(int)k])).Append("; ");
        foreach ((string n, ImageId i) in ((string, ImageId)[])[("decal", t.Decal), ("decal surface", t.DecalSurf), ("decal normal", t.DecalNrm), ("decal material", t.DecalPbr)])
            sb.Append(n).Append('=').Append(i.IsNull ? "null" : OracleName(i.Value)).Append("; ");
        return sb.Append("compared by ").Append(OracleName(t.Shadow.Value)).ToString();
    }
}
