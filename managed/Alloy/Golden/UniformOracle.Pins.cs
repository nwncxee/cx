using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>State held at a value for one run of <see cref="UniformOracle"/>, and put back last first.</summary>
internal sealed class UniformPins : IDisposable
{
    private readonly List<Action> _undo = [];

    /// <summary>Every group whose settings the renderer reads. One declares itself when it is first touched, so without this
    /// the first fill would run on the defaults of the groups no suite before had read.</summary>
    internal static readonly KnobGroup[] Groups =
    [
        Renderer.G, Quality.G, Lod.G, Lightmap.G, CX.Alloy.Mdl.ModelKnobs.G, MdlParseCheck.G, WorldImpulses.G, Particles.G, Water.G, Glass.G, Lighting.G, Effects.G,
        Fog.G, VolumetricFog.G, Grass.G, Shadows.G, Weather.G, Dof.G, SkyEngine.G, EmitterSim.G, Lut.G, Ao.G, Unseen.G, Post.G, Db.DbTiles.G, Air.G,
        ViewKnobs.G, Dangly.G, Services.Halos.HalosKnobs.G,
    ];

    /// <summary>Has <paramref name="set"/> take <paramref name="value"/>, and <paramref name="now"/> back at the end.</summary>
    internal void Hold<T>(T now, Action<T> set, T value) { _undo.Add(() => set(now)); set(value); }

    /// <summary>Fills <paramref name="a"/> from <paramref name="value"/>, and what it held back at the end.</summary>
    internal void Fill<T>(Col<T> a, Func<int, T> value) where T : unmanaged
    {
        T[] was = a.AsSpan().ToArray();
        _undo.Add(() => was.CopyTo(a.AsSpan()));
        for (int i = 0; i < a.Length; i++) a[i] = value(i);
    }

    /// <summary>Fills <paramref name="a"/> from <paramref name="value"/>, and what it held back at the end.</summary>
    internal void Fill<T>(T[] a, Func<int, T> value)
    {
        T[] was = [.. a];
        _undo.Add(() => was.CopyTo(a, 0));
        for (int i = 0; i < a.Length; i++) a[i] = value(i);
    }

    /// <summary>Every setting at a value taken from its key, inside its range and nowhere from its default, so a default that
    /// is retuned moves no row. Every switch is <paramref name="on"/>.</summary>
    internal void Knobs(bool on)
    {
        foreach (KnobGroup g in Groups)
        {
            foreach (Knob k in g.Knobs)
            {
                float at = Share(k.Key + (on ? "" : " off"));
                object? saved = k.CaptureState();
                if (k is Knob<bool> b) b.SetTransient(on);
                else if (k is Knob<float> f) f.SetTransient(f.Values.Length > 0 ? f.Values[(int)(at * f.Values.Length)] : f.Min + (f.Max - f.Min) * at);
                else if (k is Knob<int> n) n.SetTransient(n.Values.Length > 0 ? n.Values[(int)(at * n.Values.Length)] : n.Min + (int)((n.Max - n.Min) * at));
                else continue;
                _undo.Add(() => k.RestoreIfChanged(saved));
            }
        }
    }

    /// <summary>A share of a range <paramref name="key"/> owns: a sixteenth to fifteen sixteenths.</summary>
    private static float Share(string key) => (Sha256.HashData(Encoding.UTF8.GetBytes(key))[0] + 17) / 290f;

    public void Dispose()
    {
        for (int i = _undo.Count - 1; i >= 0; i--) _undo[i]();
        _undo.Clear();
    }

    /// <summary>A matrix no two lanes of which are alike, told from another's by <paramref name="k"/>; exact in any arithmetic.</summary>
    internal static Matrix4x4 Mat(int k)
        => new(1f + k, 0.25f, -0.5f, 0f, -0.75f, 1.5f + k, 0.125f, 0f, 0.375f, -0.625f, 2f + k, 0f, 3f + k, -5f - k, 7f + 2f * k, 1f);

    internal static Vector3 Vec(int k) => new(0.11f + 0.07f * k, 0.23f + 0.05f * k, 0.37f + 0.03f * k);
    internal static Vector4 Vec4(int k) => new(Vec(k), 0.51f + 0.02f * k);
}

internal static unsafe partial class AlloyLights
{
    /// <summary>The caps as a frame picks them, for the whole rig and for the lights the volume does not hold.</summary>
    internal static void UniformOracleCaps(UniformPins p, int all, int live)
    {
        p.Hold(Lighting.BinCap.V, Lighting.BinCap.SetTransient, 0);
        p.Hold(_gl.AdaptiveBinCap, v => _gl.AdaptiveBinCap = v, all);
        p.Hold(_gl.LiveBinCap, v => _gl.LiveBinCap = v, live);
    }
}

public sealed unsafe partial class CasterPass
{
    /// <summary>The shadow maps' state as a bake leaves it: every cascade and cube fresh, or none.</summary>
    internal static void UniformOraclePins(UniformPins p, VkBackend vk, int frame, bool fresh)
    {
        ImageId Map(string name) => fresh ? vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, name)) : default;
        p.Hold(_vk, v => _vk = v, new CasterVkState
        {
            Dev = vk, Cascades = Map("sun cascades"), SunDyn = Map("mover cascades"), Cubes = Map("light cubes"), CubeDyn = Map("mover cubes"),
        });
        p.Hold(_frameSeq, v => _frameSeq = v, frame);
        p.Hold(_cascadeStamp, v => _cascadeStamp = v, frame);
        p.Hold(_cubeStamp, v => _cubeStamp = v, frame);
        p.Hold(_coverStamp, v => _coverStamp = v, frame);
        p.Hold(_cascades, v => _cascades = v, 3);
        p.Hold(_mapSize, v => _mapSize = v, 1536);
        p.Hold(_cubeSize, v => _cubeSize = v, 384);
        p.Hold(CoverCentre, v => CoverCentre = v, new Vector3(41f, 37f, 2.5f));
        p.Hold(CoverVp, v => CoverVp = v, AlloyCamera.Ortho(21f, 61f, 17f, 57f, -25f, 25f));
        p.Hold(CascadeCount, v => CascadeCount = v, fresh ? 3 : 0);
        p.Hold(CubeCount, v => CubeCount = v, fresh ? 5 : 0);
        p.Hold(SunFocusLive, v => SunFocusLive = v, new Vector3(12f, 14f, 1.5f));
        p.Fill(new Col<float>(System.Runtime.CompilerServices.Unsafe.AsPointer(ref CascadeVp[0]), MaxCascades * 16), i => 0.01f * (i + 1));
        p.Fill(CascadeTexel, i => 0.013f * (i + 1));
        p.Fill(CascadeRange, i => 30f + 11f * i);
        p.Fill(SunDynMask, i => i == 1 ? 0f : 1f);
        p.Fill(CascadeFitRadius, i => 9f + 5f * i);
        p.Fill(CubeLight, i => new CubeCaster(new Vector3(i, 2f * i + 1f, 3f), 6f + 0.5f * i));
        p.Fill(CubeDynPage, i => i % 3 == 0 ? -1f : i);
        p.Fill(CubeDynNear, i => 0.3f + 0.01f * i);
        p.Fill(CubeDynSphere, i => 0.25f * (i + 1));
        p.Fill(CubeFade, i => 1f / (i + 1));
        p.Hold((_sky.Fit, _sky.Baked, _sky.Area), v => (_sky.Fit, _sky.Baked, _sky.Area) = v,
               (new SkyFit(UniformPins.Mat(9), 60f, -90f, 0.0125f, new Vector3(40f, 40f, 0f), 40f), fresh, FrameInputs.AreaPtr));
    }
}

internal static unsafe partial class AlloyLights
{
    internal static void UniformOraclePins(UniformPins p, int w, int h, float near, float far)
    {
        p.Hold(_atten, v => _atten = v, new Vector2(0.9f, 1.7f));
        p.Hold(_rel, v => _rel = v, 0.06f);
        p.Hold((_builtW, _builtH, _builtNear, _builtFar, BorrowedTable), v => (_builtW, _builtH, _builtNear, _builtFar, BorrowedTable) = v, (w, h, near, far, false));
        p.Hold(_gl.Uploaded, v => _gl.Uploaded = v, 6);
        p.Hold(_stage, v => _stage = v, new float[256]);
        p.Fill(_stage, i => 0.125f * (i + 1));
    }
}

internal static unsafe partial class SceneFog
{
    internal static void UniformOraclePins(UniformPins p, bool sky)
        => p.Hold((_haveSky, _sky), v => (_haveSky, _sky) = v, (sky, new Vector3(0.21f, 0.34f, 0.55f)));
}

internal static partial class EnvProbe
{
    internal static void UniformOraclePins(UniformPins p, bool ready) => p.Hold(_area.Current.Ready, v => _area.Current.Ready = v, ready);
}

internal static unsafe partial class AlloyWind
{
    /// <summary>Three gusts, or none.</summary>
    internal static void UniformOraclePins(UniformPins p, bool on)
    {
        p.Hold(_count, v => _count = v, on ? 3 : 0);
        p.Hold(_base, v => _base = v, new Vector3(0.6f, 0.8f, 0f));
        p.Fill(Sources, i => new RustP18WindSourceRec { Pos = new Vector3(i, 2f * i, 1f), Radius = 4f + i, Life = 0.5f * (i + 1), Strength = 0.3f * (i + 1), Duration = 2f + i });
    }

    private static Col<RustP18WindSourceRec> Sources => new(&Air->Gusts, MaxSources);

    /// <summary>No gust yet, and those that come are taken.</summary>
    internal static void PinsForCheck(UniformPins p)
    {
        p.Hold(_count, static v => _count = v, 0);
        p.Hold(_armed, static v => _armed = v, true);
        p.Hold(_said, static v => _said = v, true);
        p.Hold(ViewKnobs.Wind.V, ViewKnobs.Wind.SetTransient, true);
        p.Fill(Sources, static _ => default);
    }

    internal static string GustsForCheck()
        => _count == 0 ? "no gust" : string.Create(System.Globalization.CultureInfo.InvariantCulture, $"{_count} gusts, the last {_src[_count - 1].Pos.X:R}/{_src[_count - 1].Pos.Y:R}/{_src[_count - 1].Pos.Z:R} of {_src[_count - 1].Life:R} by {_src[_count - 1].Strength:R}");
}

internal static partial class WorldImpulses
{
    /// <summary>Nothing that moved, struck or burst is felt yet.</summary>
    internal static void PinsForCheck(UniformPins p)
    {
        p.Hold(_s.Core, static v => _s.Core = v, WorldImpulsesState.Fresh());
        p.Hold(Enabled.V, Enabled.SetTransient, true);
        p.Hold(Combat.V, Combat.SetTransient, true);
    }

    internal static string WakesForCheck()
    {
        var from = new Vector4[MaxSlots]; var to = new Vector4[MaxSlots]; var tint = new Vector4[MaxSlots];
        int n = PackWakes(from, to, tint);
        return n == 0 ? "no wake" : $"{n} wakes {Db.DbAnim.ForCheck.Bits<Vector4, Vector4>(from.AsSpan(0, n), to.AsSpan(0, n))}";
    }
}

internal static unsafe partial class SsaoPassVk
{
    internal static void UniformOraclePins(UniformPins p, VkBackend vk, int frame, bool live)
        => p.Hold((_view.Seq, _view.View), v => (_view.Seq, _view.View) = v, (frame, new RustAlloySsaoView
        {
            Live = live ? (byte)1 : (byte)0, Half = live ? (byte)1 : (byte)0,
            Visibility = live ? vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, "ssao visibility")).Value : 0,
        }));
}

internal static unsafe partial class FogVolume
{
    internal static void UniformOraclePins(UniformPins p, VkBackend vk, bool built, bool veil)
    {
        p.Fill(_s.Hidden, i => built ? i * 0x01010101 + 3 : 0);   // not-an-offset: tile bits, no two words alike
        p.Hold((_s.Area, _s.View), v => (_s.Area, _s.View) = v, (AreaClock.Epoch, new RustAlloyFogView
        {
            Epoch = 7, Built = built ? (byte)1 : (byte)0, Veil = veil ? (byte)1 : (byte)0, D = 96, NearZ = 0.4f, InvLog = 0.19f,
            Total = built ? vk.CreateImage(new ImageDesc(ImageKind.Tex3D, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, "fog volume")).Value : 0,
            Vp = UniformPins.Mat(8), Ambient = UniformPins.Vec(8), Day = 0.8f, Medium = UniformPins.Vec4(8), Sun = UniformPins.Vec4(9), Bank = UniformPins.Vec4(10),
        }));
    }

    /// <summary>The volume as a rebuild inside the frame leaves it: another fit under the next number.</summary>
    internal static void UniformOracleMove() { _s.View.Epoch++; _s.View.Vp = UniformPins.Mat(11); }
}

internal static unsafe partial class LightmapBake
{
    internal static void UniformOraclePins(UniformPins p, VkBackend vk, bool live)
    {
        ImageId Page(string n) => vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.Rgba16F, 1, 1, 1, 1, 1, 1, ImageUse.Sampled, n));
        p.Hold(_vkb, v => _vkb = v, !live ? new BakeVkState { Dev = vk } : new BakeVkState
        {
            Dev = vk, Built = true, Layers = 4, ChartFilled = true,
            View = new RustAlloyLightmapView
            {
                PageA = Page("lightmap page A"), PageB = Page("lightmap page B"), PageC = Page("lightmap page C"), Layers = 4, Cols = 2,
                Clamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp)),
                Chart = vk.CreateBuffer(new BufferDesc(1, BufferUse.Storage, MemoryKind.Device, "lightmap charts")),
            },
        });
        p.Hold(_show, v => _show = v, new ShowState { Step = { Open = (byte)(live ? 1 : 0) } });
    }
}

internal static unsafe partial class Weather
{
    /// <summary>What the lit stage reads of the weather: a wet, snowed on, stormy area in the rain, or a dry one, its
    /// storm the sky engine's when <paramref name="engineSky"/>.</summary>
    internal static void UniformOraclePins(UniformPins p, int frame, bool wet, bool engineSky)
    {
        p.Hold((_wet, _snow, _puddle), v => (_wet, _snow, _puddle) = v, wet ? (0.7f, 0.45f, 0.3f) : (0f, 0f, 0f));
        p.Hold((_off, CurrentKind, Density, TilesetSkipsSnow), v => (_off, CurrentKind, Density, TilesetSkipsSnow) = v, (false, wet ? Kind.Rain : Kind.None, wet ? 0.65f : 0f, wet));
        p.Hold(_arr, v => _arr = v, new ArrivalState());
        p.Hold(_surfTick, v => _surfTick = v, new SurfaceTickState { Frame = frame });
        p.Hold(_snowArea, v => _snowArea = v, !wet ? new SnowAreaState() : new SnowAreaState
        {
            Now = new RustSnowAreaNow { Cover = 0.7f, SeedA = 12345, SeedB = 67891, Mix = 0.375f, Offset = new Vector2(61.5f, 133.25f), Crust = 0.3125f, WindA = 0.5f, WindB = 1.5f, Wind = 0.875f, Roads = 0.625f, Lies = 1 },
        });
        p.Hold((_mapArea, _mapClear, _mapArrive, _mapTpm), v => (_mapArea, _mapClear, _mapArrive, _mapTpm) = v, (FrameInputs.AreaPtr, false, false, 2.75f));
        p.Hold(_vks, v => _vks = v, new WeatherVkState
        {
            EsmValid = wet, ShelValid = wet, NoiseDone = wet, ClumpDone = wet, MapWetted = wet, MapSize = 512, MapPad = 30f, SnowSoftZ = 0.003f, SnowBaseLift = 0.004f, SnowSlopeLift = 0.005f,
        });
        // the cover's window clear of the map's corner, so the scatter's rectangle starts inside it
        CoverRange.SetTransient(wet ? 20f : 24f);
        p.Hold(_shelBaked, v => _shelBaked = v, _shelBaked);
        p.Hold((_phase, _wobble, _fall), v => (_phase, _wobble, _fall) = v, (3.25, 0.4f, new Vector3(0.1f, -0.2f, -9f)));
        // the print field itself is an image; what fills read of it is whether it is there, and its newest print
        p.Hold(_track, v => _track = v, wet ? [] : null);
        p.Hold(HeldInputs.S.TrackNow, v => HeldInputs.S.TrackNow = v, 88.5f);
        var side = new FootSideState();
        if (wet) (side.Ground.Last, side.Ground.Count, side.Ground.Ring[0]) = (87.75f, 1, new PrintBound { FirstAt = 80f, LastAt = 87.75f, MinX = 31f, MinY = 32f, MaxX = 43f, MaxY = 45f });
        p.Hold(_side, v => _side = v, side);
        p.Fill(_foot, i => new Vector4(30f + i, 40f - i, 0.5f, wet && i < 3 ? 88.375f - 0.0625f * i : float.NegativeInfinity));
        p.Hold((_splashT, _splashVel, _splashWasC, _splashWasT), v => (_splashT, _splashVel, _splashWasC, _splashWasT) = v, (0.625f, new Vector2(1.5f, -0.5f), new Vector2(39.9f, 43.8f), 0.5f));
        p.Hold(_hold, v => _hold = v, null);
        p.Hold(_storm, v => _storm = v, wet ? new StormState
        {
            Clock = 21.5, Strength = 0.8f, StrikeActive = true, StrikeAge = 0.12f, StrikeDuration = 0.9f, StrikeDistance = 700f, StrikeSpread = 0.35f, StrikeSeed = 12345,
            StrikeDir = new Vector3(0.6f, 0.64f, 0.48f), StrikeOrigin = new Vector3(100f, 220f, 300f), FlashIntensity = 0.55f, BoltIntensity = 0.75f, SkyFlashIntensity = 0.45f,
            AfterglowShare = 0.25f, FlashAmbient = UniformPins.Vec(1), FlashDiffuse = UniformPins.Vec(2), FlashFog = UniformPins.Vec(3), SunDim = 0.6f,
            AmbientTint = UniformPins.Vec(4), FogTint = UniformPins.Vec(5), StrikePower = 1.4f,
            Sky = new RustSkyStormOut { On = engineSky ? (byte)1 : (byte)0 },
        } : new StormState());
    }
}

internal static unsafe partial class DecalLayer
{
    internal static void UniformOraclePins(UniformPins p) => p.Hold((_s.Z0, _s.Z1), v => (_s.Z0, _s.Z1) = v, (-3.5f, 18.25f));
}

internal static partial class AirScene
{
    /// <summary>The air over the area: an interior's with unlit tiles, or one that never stirred.</summary>
    internal static void UniformOraclePins(UniformPins p, bool on, bool indoors)
    {
        var s = new AirSceneState { Laid = on, Indoors = indoors, Speed = on ? 3.5f : 0f, Dir = new Vector2(0.6f, 0.8f), Clock = 9.5f, Evolve = 0.35f, Travel = new Vector2(11f, 13f), Columns = on ? AirLayer.Dust : default, Look = new AirLook(on ? AirPlace.Desert : AirPlace.None, false, false, false) };
        if (on)
        {
            (s.Wave.Dir, s.Wave.PrevDir) = (new Vector2(0.8f, 0.6f), new Vector2(0.96f, 0.28f));
            (s.Wave.Phase, s.Wave.PrevPhase, s.Wave.Amp, s.Wave.PrevAmp) = (1.25f, 1.125f, 0.75f, 0.625f);
            (s.DarkW, s.DarkH, s.DarkOutside) = (12, 8, true);
            for (int i = 0; i < s.DarkRows.Length; i++) s.DarkRows[i] = 101 + i;
        }
        p.Hold(_s, v => _s = v, s);
    }
}

internal static unsafe partial class GrassField
{
    internal static void UniformOraclePins(UniformPins p)
    {
        p.Hold(_vkg.Plan, v => _vkg.Plan = v, new FramePlan(new Vector3(33f, 21f, 9f), 24f, 88f, 5, 3, Grass.Lod.V));
        p.Hold((_pushOriginX, _pushOriginY, _pushPerUnit), v => (_pushOriginX, _pushOriginY, _pushPerUnit) = v, (8.5f, -3.25f, 5.5f));
        p.Hold((_bladeNear, _bladeFar), v => (_bladeNear, _bladeFar) = v, (4000, 9000));
        p.Hold(_vkg.Terrain, v => _vkg.Terrain = v, new RustP18GrassTerrain { At = new Vector3(-79f, -91f, -39f), Side = 224f, Deep = 96f, Frame = 7, Draws = 2 });
    }

    /// <summary>One material of the engine's at <paramref name="list"/>, drawn in card slot 0 with atlas <paramref name="tex"/>.</summary>
    internal static void UniformOracleSlot(UniformPins p, EngineList list, int tex)
    {
        p.Hold(_grassInfo, v => _grassInfo = v, list);
        p.Hold(_slotMat[0], v => _slotMat[0] = v, 0);
        p.Hold(_vkg.Tids[0], v => _vkg.Tids[0] = v, tex);
    }
}

internal static unsafe partial class Beams
{
    /// <summary>One volume captured, of arena range <paramref name="range"/>, and the engine's own switch out of reach.</summary>
    internal static void UniformOracleVolume(UniformPins p, int range)
    {
        p.Hold((_count, _beams[0], _off), v => (_count, _beams[0], _off) = v, (1, new Beam { Part = 0, Range = range }, false));
        p.Hold((nint)_enable, v => _enable = (int*)v, 0);
    }
}

internal static unsafe partial class Halos
{
    /// <summary>One element staged, the untextured disc.</summary>
    internal static void UniformOracleElement(UniformPins p) => p.Hold(_st, v => _st = v, new HaloStageState { Count = 1 });
}

internal static unsafe partial class Particles
{
    /// <summary>One blended group of three particles staged, with texture <paramref name="tex"/>.</summary>
    internal static void UniformOracleGroup(UniformPins p, int tex)
    {
        PartTableState st = _st;
        p.Hold((st.GStart[0], st.GParts[0], st.GCls[0], st.GCull[0], st.GDb[0], st.GTexObj[0], st.GEmis[0]),
               v => (st.GStart[0], st.GParts[0], st.GCls[0], st.GCull[0], st.GDb[0], st.GTexObj[0], st.GEmis[0]) = v,
               (0, 3, ClsBlend, 0, true, (IntPtr)tex, 0.25f));
    }
}

internal static unsafe partial class MotionVectors
{
    internal static void UniformOraclePins(UniformPins p) => p.Hold(_view.FieldClock, v => _view.FieldClock = v, 43177);
}

internal static unsafe partial class FluidWater
{
    /// <summary>What the lens reads of the camera's own water: half under it, or dry; and the texture that water's colour is the
    /// average of, there or not.</summary>
    internal static void UniformOraclePins(UniformPins p, bool on)
    {
        p.Hold((_s.CamWaterZ, _s.CamLensWet, _s.CamOverWater, _s.CamSubmergeFrac), v => (_s.CamWaterZ, _s.CamLensWet, _s.CamOverWater, _s.CamSubmergeFrac) = v,
               on ? (1.75f, 0.375f, true, 0.625f) : (0f, 0f, false, 0f));
        p.Hold(_s.CamDiffuse, v => _s.CamDiffuse = v, on ? Db.TexRegistry.UniformOracleTexture(p, new Vector3(0.25f, 0.5f, 0.75f)) : default);
    }

    /// <summary>The simulation off for every water but the one whose own material asks for it, which did
    /// (<paramref name="asked"/>) or did not.</summary>
    internal static void UniformOracleAsk(UniformPins p, bool asked)
    {
        p.Hold(Water.Fluid.V, Water.Fluid.SetTransient, false);
        p.Hold(_s.AskHold, v => _s.AskHold = v, asked ? 1 : 0);
    }
}
