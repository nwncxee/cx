using System;
using System.Diagnostics;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The volumetric fog <c>vfog.enabled</c> draws: a froxel grid over the main view, lit by the area's fog colour,
/// the sun through its cascades and every clustered lamp and filtered over frames (<c>cx_vfog_cs</c>), then integrated
/// from the eye with the area's fog wall (<c>cx_vfogsum_cs</c>) into the one volume every fogging stage reads
/// (<c>cx_vfog.glsl</c>). The area's fog start and end shape the wall; nothing here reproduces the ramp's look.</summary>
internal static unsafe partial class FogVolume
{
    internal const string ShdLightCs = "cx_vfog_cs", ShdSumCs = "cx_vfogsum_cs";
    /// <summary>The transmittance the fog leaves at the area's fog end, out from the player: the far plane sits past it.</summary>
    internal const float EndTransmittance = 0.01f;
    /// <summary>The largest share of that opacity the haze takes; the wall keeps the rest, so the far plane stays hidden.</summary>
    internal const float MaxHaze = 0.9f;
    /// <summary>The narrowest ramp the wall takes, metres: an area whose fog starts at its end gets a wall this thin.</summary>
    private const float MinRamp = 0.5f;
    /// <summary>In an area with no fog of its own, the haze spends its share over the view's far distance, or this if longer.</summary>
    private const float AirFloor = 150f;
    /// <summary>The volume's near distance inside the camera limit, metres: the grid's first slice starts here.</summary>
    private const float Near = 1f;
    /// <summary>The engine's default camera limit, metres from the player: out to here the fog keeps the area's distances,
    /// and past it the fog stretches whatever limit a server sets, since the area's fog was drawn for this one.</summary>
    private const float ZoomLimit = 25f;
    /// <summary>Invocations per group along x and y, matching both stages' <c>local_size</c>.</summary>
    private const int Group = 8;
    /// <summary>Seconds over which the sun's share of the air eases in at dawn and out at dusk.</summary>
    private const float DayEase = 2f;
    /// <summary>The most a channel of the sun's hue (its colour over its luminance) may weigh: a red dusk stays red, not a flare.</summary>
    private const float MaxHue = 2f;
    /// <summary>The haze's patches rise this fraction of their drift speed, so the air churns on a still day too.</summary>
    private const float Rise = 0.1f;
    /// <summary>The ramp's horizon band a pass that cannot read the volume (a probe face, a reflection) fogs its sky with.</summary>
    internal const float CaptureBand = 0.15f;
    /// <summary><c>uVFog.x</c> where the volume IS the fog: the area's ramp is replaced by it.</summary>
    private const float WholeMode = 1f;
    /// <summary><c>uVFog.x</c> where the volume carries the far rain veil alone, over the ramp the area draws.</summary>
    private const float VeilMode = 2f;

    /// <summary>The medium's extinction, per metre: <see cref="Haze"/> at the haze floor, <see cref="Wall"/> from
    /// <see cref="End"/> on, rising from nothing at <see cref="Start"/>; both distances from the player.</summary>
    internal readonly record struct Medium(float Haze, float Wall, float Start, float End);

    /// <summary>Uniform locations of the lighting pass.</summary>
    internal struct LightLocs
    {
        internal GridLocs Grid;
        internal int Height, Noise, Drift, Ambient, Sky, Sun, Local, Phase, Jitter, PrevVp, PrevZ, Cubes;
        internal int Rain, CoverVp, CoverLayer, Hidden, Tiles;
    }

    /// <summary>Locations of the grid and medium uniforms both passes declare (<c>cx_vfogmed.glsl</c>).</summary>
    internal struct GridLocs { internal int Size, Z, InvVp, Eye, Fwd, Med, Origin, Top; }

    /// <summary>Device-lifetime froxel state that stays monotonic across areas.</summary>
    [DeviceState]
    private sealed class FogVolumeBuildState
    {
        public bool CurA;
        public long Frame;
    }

    /// <summary>Per-area froxel history and flash-flush state: automatically zeroed at every area edge so
    /// another area's volume or storm flash can never blend into the new area.</summary>
    [AreaState]
    private struct FogVolumeArea
    {
        public int D;
        public bool History;
        /// <summary>The last build carried the rain veil alone, with no haze and no lamps.</summary>
        public bool Veil;
        public Matrix4x4 PrevVp;
        public float PrevInvLog;
        /// <summary>This frame's volume is built, for the main view whose unjittered view-projection is <see cref="Vp"/>.</summary>
        public bool Built;
        public Matrix4x4 Vp;
        public float InvLog;
        /// <summary>The near distance of the last grid built: this frame's readers' and the next build's history's.</summary>
        public float NearZ;
        /// <summary>Last frame's lightning flash intensity and post-flash flush decay.</summary>
        public float PrevStormFlash;
        public float FlashFlush;
    }

    /// <summary>What outlives a context: the log, the day/night easing, the drift, the counters.</summary>
    [SessionState]
    private sealed class FogVolumeSessionState
    {
        public ExtenderLog? Log;
        public float Day = 1f;
        public long LastTicks;
        /// <summary>How far the haze's patches have travelled, metres; double, since it grows all session.</summary>
        public double DriftX, DriftY, DriftZ;
        public int Runs;
        public Medium Last;
        public Vector3 LastAmbient;
        /// <summary>The world's dark tiles, as <see cref="DarkTiles"/> fills them each build.</summary>
        public readonly int[] Hidden = new int[MaskEdge];
        public Vector4 LastSun;
    }

    private static FogVolumeBuildState _b = new();
    private static readonly AreaSlot<FogVolumeArea> _area = new();
    private static FogVolumeSessionState _s = new();
    /// <summary>The mode is chosen: the far plane, the cull and the sky band follow the volume's shape rather
    /// than the ramp's.</summary>
    internal static bool On => VolumetricFog.Enabled.V;

    /// <summary>Does the froxel pass run this frame: the fog knob draws the volume, or it is raining and the far
    /// rain veil needs the froxels. Pure, so a golden judges the same choice the pass makes.</summary>
    internal static bool Runs(bool raining, bool vfogOn) => vfogOn || raining;

    internal static void Attach(ExtenderLog log) => _s.Log = log;

    /// <summary>The medium for an area's fog: <paramref name="haze"/> of the opacity spread evenly out to the fog end,
    /// the rest a ramp from start to end, so a ray out from the player keeps <see cref="EndTransmittance"/> at the end
    /// when <paramref name="intensity"/> is 1. With no area fog the haze alone spans <paramref name="far"/> (at least
    /// <see cref="AirFloor"/>). Every distance stretches by <see cref="Zoom"/> of <paramref name="eyeToPlayer"/>.</summary>
    internal static Medium MediumFor(bool on, float start, float end, float far, float haze, float eyeToPlayer, float intensity = 1f)
    {
        float k = MathF.Max(intensity, 0f);
        if (k <= 0f) return new Medium(0f, 0f, 0f, 1f);
        float zoom = Zoom(eyeToPlayer);
        start *= zoom; end *= zoom;
        float tau = -MathF.Log(EndTransmittance) * k;
        float h = Math.Clamp(haze, 0f, MaxHaze);
        if (!on || end <= 0f) return new Medium(h * tau / (MathF.Max(far, AirFloor) * zoom), 0f, 0f, 1f);
        float e = MathF.Max(end, MinRamp), s = MathF.Min(start, e - MinRamp);
        return new Medium(h * tau / e, (1f - h) * tau / WallSpan(s, e), s, e);
    }

    /// <summary>Exact integral of <c>smoothstep(s, e, r)</c> from <c>r = 0</c> to <c>r = e</c> for any
    /// <c>s &lt;= e - MinRamp</c>, including negative <paramref name="s"/> (dense fog where <c>FogAmount &gt; 30</c>).
    /// For <c>s &gt;= 0</c> this reduces to <c>0.5 * (e - s)</c>; for <c>s &lt; 0</c>, factoring out
    /// <c>(1 - u0) = e / (e - s)</c> avoids cancellation as <c>u0 -&gt; 1</c>.</summary>
    private static float WallSpan(float s, float e)
    {
        if (s >= 0f) return 0.5f * (e - s);
        float u0 = -s / (e - s);
        return 0.5f * e * (1f + u0 + u0 * u0 - u0 * u0 * u0);
    }

    /// <summary>How far the fog's lengths stretch for a camera <paramref name="eyeToPlayer"/> metres from the player
    /// (negative: no player): 1 inside <see cref="ZoomLimit"/>, then in proportion, so a camera zoomed out past the
    /// limit never looks through the wall at the player and frames the same fog it framed at the limit.</summary>
    private static float Zoom(float eyeToPlayer) => MathF.Max(1f, eyeToPlayer / ZoomLimit);

    /// <summary>The distance from the player past which the fog hides everything below the eye: where the wall alone
    /// spends the whole opacity, since the haze thins with height and the bank is whole below the eye. Infinity with
    /// no area fog or zero intensity.</summary>
    internal static float OpaqueDistance(bool on, float start, float end, float haze, float eyeToPlayer, float intensity = 1f)
    {
        Medium m = MediumFor(on, start, end, 0f, haze, eyeToPlayer, intensity);
        if (m.Wall <= 0f) return float.PositiveInfinity;
        float tau = -MathF.Log(EndTransmittance);
        float rem = tau - m.Wall * WallSpan(m.Start, m.End);
        return rem <= 0f ? m.End : m.End + rem / m.Wall;
    }

    /// <summary>The light the medium scatters from every direction, LINEAR: the area's fog colour, pulled toward the
    /// sky's average by <paramref name="skyMix"/> in display/perceptual space where a dome was read; with no area fog
    /// the sky or the area ambient.</summary>
    internal static Vector3 Ambient(bool fogOn, Vector3 fogDisplay, bool haveSky, Vector3 sky, Vector3 areaAmbient, float skyMix)
    {
        if (!fogOn) return haveSky ? sky : areaAmbient;
        if (!haveSky || skyMix <= 0f) return new Vector3(Lin(fogDisplay.X), Lin(fogDisplay.Y), Lin(fogDisplay.Z));
        if (skyMix >= 1f) return sky;
        var skyDisp = new Vector3(Disp(sky.X), Disp(sky.Y), Disp(sky.Z));
        Vector3 mixed = Vector3.Lerp(fogDisplay, skyDisp, skyMix);
        return new Vector3(Lin(mixed.X), Lin(mixed.Y), Lin(mixed.Z));
    }

    /// <summary>The share (w) of the medium's light that arrives as the sun's beam, and the sun's hue times it (xyz): the
    /// fog colour is the lit fog averaged over view directions, so a beam gains what its shade loses. Scales with <paramref name="day"/> (0 = the
    /// moon, which lights no air) and the sun's luminance up to 1; nothing indoors, under blind lights or unread.</summary>
    internal static Vector4 SunShare(bool interior, bool blind, bool haveDiffuse, Vector3 diffuse, float day, float strength)
    {
        if (interior || blind || !haveDiffuse) return default;
        Vector3 d = diffuse * AlloyLights.SunScale;
        float lum = 0.2126f * d.X + 0.7152f * d.Y + 0.0722f * d.Z;
        if (lum <= 1e-4f) return default;
        float k = Math.Clamp(strength, 0f, 1f) * day * MathF.Min(lum, 1f);
        return new Vector4(Vector3.Min(d / lum, new Vector3(MaxHue)) * k, k);
    }

    private static float Lin(float v) => MathF.Pow(MathF.Max(v, 0f), AlloyLights.SrgbGamma);
    private static float Disp(float v) => MathF.Pow(MathF.Max(v, 0f), 1f / AlloyLights.SrgbGamma);

    /// <summary>The froxel grid's depth range for a view whose far plane is <paramref name="far"/>: its slices are
    /// spaced evenly in log(view depth) from Near to Far, and LogZ is log(Far / Near). The near distance stretches by
    /// <see cref="Zoom"/> as the fog does, so the slices fall across the wall as they do at the camera limit.</summary>
    private static (float Near, float Far, float LogZ) Grid(float far, float eyeToPlayer)
    {
        float near = Near * Zoom(eyeToPlayer), f = MathF.Max(far, near * 2f);
        return (near, f, MathF.Log(f / near));
    }

    /// <summary>One build's terms, decided on the CPU and pushed identically by both renderers' dispatches.</summary>
    internal struct Terms
    {
        public int W, H, D;
        public float LogZ, Near, Far;
        public Matrix4x4 InvVp;
        public Vector3 Eye, Fwd, Origin, Ambient, Jit, Drift, Local;
        public Medium M;
        public Vector4 SkyColor, Sun, PrevZ;
        public Vector2 Height, Noise;
        public float Phase;
        public Matrix4x4 PrevVp;
        /// <summary>The share of one whole rain the far veil carries, 0..1.</summary>
        public float Rain;
        /// <summary>This build is the veil alone: no haze, no fog wall, no lamp gather.</summary>
        public bool Veil;
        /// <summary>The area's tile grid, tiles; zero when no tile is dark.</summary>
        public int TilesW, TilesH;
        /// <summary>The air past the grid's edge is dark too.</summary>
        public bool OutsideDark;
    }

    /// <summary>This frame's terms for the main view, the drift and the dawn stepped, carrying <paramref name="rain"/>
    /// of a whole rain; false (history dropped) when no volume is built this frame -- a capture, no perspective, a
    /// camera that does not invert.</summary>
    internal static bool Prepare(in Matrix4x4 view, in Matrix4x4 vpClean, int* viewport, float far, bool main, bool lightingOn,
                                 float rain, out Terms t)
    {
        t = default;
        ref FogVolumeArea a = ref _area.Current;
        // a frame without a volume leaves last frame's medium describing a camera from frames ago
        if (!main || viewport[2] <= 0 || viewport[3] <= 0
            || !Matrix4x4.Invert(vpClean, out Matrix4x4 invVp) || !Matrix4x4.Invert(view, out Matrix4x4 camToWorld))
        { a.History = false; return false; }
        t.Rain = Math.Clamp(rain, 0f, 1f);
        t.Veil = !VolumetricFog.Enabled.V;
        // the two forms are different air: last frame's volume is not this one's history across the edge
        if (t.Veil != a.Veil) a.History = false;
        (t.W, t.H, t.D) = VolumetricFog.Grid;
        float dt = Tick();
        t.InvVp = invVp;
        t.Eye = camToWorld.Translation;
        t.Fwd = -Vector3.Normalize(new Vector3(view.M13, view.M23, view.M33));
        t.Origin = SceneFog.Origin(out bool radial);
        (t.TilesW, t.TilesH) = DarkTiles(DbScene.World(), _s.Hidden);
        t.OutsideDark = OutsideDark(DbScene.World(), FrameInputs.Interior, out int gridW, out int gridH);
        if (t.OutsideDark) (t.TilesW, t.TilesH) = (gridW, gridH);
        float toPlayer = t.Veil ? -1f : SceneFog.EyeToPlayer(t.Eye);
        (t.Near, t.Far, t.LogZ) = Grid(far, toPlayer);
        // a veil build holds neither haze nor fog wall: the area's own ramp still draws, under the veil
        float fogStart = SceneFog.EffectiveStart(FrameInputs.FogStart, FrameInputs.FogEnd, radial);
        float fogIntensity = SceneFog.Intensity(FrameInputs.Interior);
        t.M = t.Veil ? MediumFor(false, 0f, 0f, t.Far, 0f, -1f)
                     : MediumFor(FrameInputs.FogOn, fogStart, FrameInputs.FogEnd, t.Far, VolumetricFog.Haze.V, toPlayer, fogIntensity);
        bool outdoors = !FrameInputs.Interior && !FrameInputs.Blind;
        bool haveSky = SceneFog.TrySky(out Vector3 sky) && outdoors;
        t.Ambient = Ambient(FrameInputs.FogOn, FrameInputs.FogColor, haveSky, sky,
                            (FrameInputs.HasAreaAmbient ? FrameInputs.AreaAmbient : default) * AlloyLights.AmbientScale,
                            VolumetricFog.Sky.V);
        t.Ambient = t.Ambient * Weather.StormFogTint + Weather.StormFlashFog;
        float skyPull = haveSky && VolumetricFog.Sky.V > 0f ? Math.Clamp(VolumetricFog.Sky.V * 1.5f, 0f, 1f) : 0f;
        Vector3 skyLit = sky * Weather.StormFogTint + Weather.StormFlashFog;
        t.SkyColor = skyPull > 0f ? new Vector4(skyLit, skyPull) : new Vector4(t.Ambient, 0f);
        _s.Day += ((FrameInputs.Night ? 0f : 1f) - _s.Day) * MathF.Min(dt / DayEase, 1f);
        t.Sun = SunShare(FrameInputs.Interior, FrameInputs.Blind, FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse,
                         _s.Day, VolumetricFog.Sun.V * Weather.StormSunDim);
        _s.Last = t.M; _s.LastAmbient = t.Ambient; _s.LastSun = t.Sun;
        Vector2 wind = AlloyRenderer.AreaWind();
        Vector2 dir = wind.LengthSquared() > 1e-6f ? Vector2.Normalize(wind) : new Vector2(0.8f, 0.6f);
        float step = VolumetricFog.Wind.V * dt;
        _s.DriftX += dir.X * step; _s.DriftY += dir.Y * step; _s.DriftZ += Rise * step;
        t.Drift = new Vector3((float)_s.DriftX, (float)_s.DriftY, (float)_s.DriftZ);
        bool temporal = VolumetricFog.Temporal.V > 0f;
        t.Jit = temporal ? Jitter(_b.Frame) : new Vector3(0f, 0f, 0.5f);
        t.Height = new Vector2(t.Origin.Z + VolumetricFog.Floor.V, VolumetricFog.Height.V);
        t.Noise = new Vector2(VolumetricFog.Noise.V, 1f / MathF.Max(VolumetricFog.NoiseSize.V, 0.5f));
        t.Local = new Vector3(lightingOn && !t.Veil ? VolumetricFog.Lights.V : 0f, VolumetricFog.LightShadows.V ? 1f : 0f, VolumetricFog.Reach.V);
        t.Phase = VolumetricFog.Aniso.V;
        t.PrevVp = a.PrevVp;
        // Drop temporal history weight on both rising and falling edges of a lightning flash (with a short post-flash
        // flush window) so flashes light the air crisply and never linger trapped in froxel history after the stroke ends.
        float flashNow = Weather.StormFlashNow;
        float flashDelta = MathF.Abs(flashNow - a.PrevStormFlash);
        a.PrevStormFlash = flashNow;
        a.FlashFlush = MathF.Max(MathF.Max(flashNow * 1.4f, flashDelta * 3.5f), MathF.Max(0f, a.FlashFlush - dt * 5.5f));
        float histWeight = VolumetricFog.Temporal.V * MathF.Max(0.12f, 1f - Math.Clamp(a.FlashFlush, 0f, 1f));
        float nearZ = a.NearZ > 0f ? a.NearZ : Near;
        t.PrevZ = new Vector4(nearZ, a.PrevInvLog, histWeight,
                              a.History && temporal ? ((_b.Frame & 1) == 0 ? 1f : 2f) : 0f);
        return true;
    }

    /// <summary>The light pass's terms into the open loose block.</summary>
    internal static void WriteLight(in Terms t, in LightLocs l, int* viewport, float near, float far)
    {
        AlloyRenderer.BindPass(l.Cubes, viewport, near, far);
        PushGrid(in l.Grid, in t);
        LooseBlock.Set(l.Height, t.Height.X, t.Height.Y);
        LooseBlock.Set(l.Noise, t.Noise.X, t.Noise.Y);
        LooseBlock.Set(l.Drift, t.Drift.X, t.Drift.Y, t.Drift.Z);
        LooseBlock.Set(l.Ambient, t.Ambient.X, t.Ambient.Y, t.Ambient.Z);
        LooseBlock.Set(l.Sky, t.SkyColor.X, t.SkyColor.Y, t.SkyColor.Z, t.SkyColor.W);
        LooseBlock.Set(l.Sun, t.Sun.X, t.Sun.Y, t.Sun.Z, t.Sun.W);
        LooseBlock.Set(l.Local, t.Local.X, t.Local.Y, t.Local.Z);
        LooseBlock.Set(l.Phase, t.Phase);
        LooseBlock.Set(l.Jitter, t.Jit.X, t.Jit.Y, t.Jit.Z);
        LooseBlock.Set(l.PrevVp, t.PrevVp);
        LooseBlock.Set(l.PrevZ, t.PrevZ.X, t.PrevZ.Y, t.PrevZ.Z, t.PrevZ.W);
        LooseBlock.Set(l.Rain, t.Rain, t.Veil ? 0f : 1f);
        // the precipitation pass's own map and layer: outside it, and with none baked, the shader reads open sky
        bool cover = t.Rain > 0f && Weather.Cover.V && CasterPass.CoverFresh;
        LooseBlock.Set(l.CoverVp, cover ? CasterPass.CoverVp : default);
        LooseBlock.Set(l.CoverLayer, (float)CasterPass.CoverLayer);
        LooseBlock.SetEach(l.Hidden, _s.Hidden);
        LooseBlock.Set(l.Tiles, t.TilesW, t.TilesH, t.OutsideDark ? 1 : 0);
    }

    /// <summary>The integration pass's terms, into the open loose block.</summary>
    internal static void WriteSum(in Terms t, in GridLocs g) => PushGrid(in g, in t);

    /// <summary>A built volume: the readers' camera and slice mapping, and next frame's history.</summary>
    internal static void Finish(in Terms t, in Matrix4x4 vpClean)
    {
        ref FogVolumeArea a = ref _area.Current;
        a.Vp = vpClean; a.InvLog = 1f / t.LogZ; a.NearZ = t.Near; a.D = t.D; a.Built = true; a.Veil = t.Veil;
        a.PrevVp = vpClean; a.PrevInvLog = a.InvLog; a.History = true;
        _b.CurA = !_b.CurA; _b.Frame++;
        _s.Runs++;
    }

    /// <summary>No volume this frame: every reader stays on the ramp.</summary>
    internal static void NotBuilt() => _area.Current.Built = false;

    /// <summary>This frame's volume is built: a reader that binds it fogs.</summary>
    internal static bool Built => _area.Current.Built;

    /// <summary>Monotonic fog-volume state version across built/not-built transitions inside a frame.</summary>
    internal static long Epoch => (_b.Frame << 1) | (_area.Current.Built ? 1L : 0L);

    /// <summary>Which of the ping-pong pair this build writes; the other holds last frame's medium.</summary>
    internal static bool CurrentIsA => _b.CurA;

    /// <summary>The two programs' members of the loose block being resolved.</summary>
    internal static LightLocs LightLocsOf() => new()
    {
        Grid = TakeGrid(), Height = LooseBlock.Loc("uVfHeight"), Noise = LooseBlock.Loc("uVfNoise"),
        Drift = LooseBlock.Loc("uVfDrift"), Ambient = LooseBlock.Loc("uVfAmbient"), Sky = LooseBlock.Loc("uVfSky"), Sun = LooseBlock.Loc("uVfSun"),
        Local = LooseBlock.Loc("uVfLocal"), Phase = LooseBlock.Loc("uVfPhase"), Jitter = LooseBlock.Loc("uVfJitter"),
        PrevVp = LooseBlock.Loc("uVfPrevVp"), PrevZ = LooseBlock.Loc("uVfPrevZ"), Cubes = LooseBlock.Loc("uLocalCubes"),
        Rain = LooseBlock.Loc("uVfRain"), CoverVp = LooseBlock.Loc("uVfCoverVp"), CoverLayer = LooseBlock.Loc("uVfCoverLayer"),
        Hidden = LooseBlock.Loc("uVfHidden"), Tiles = LooseBlock.Loc("uVfTiles"),
    };

    /// <inheritdoc cref="LightLocsOf"/>
    internal static GridLocs GridLocsOf() => TakeGrid();

    /// <summary>The grid's workgroup edge, as both stages declare it.</summary>
    internal const int VkGroup = Group;

    /// <summary>The grid and medium uniforms, into whichever pass is bound.</summary>
    private static void PushGrid(in GridLocs g, in Terms t)
    {
        LooseBlock.Set(g.Size, t.W, t.H, t.D);
        LooseBlock.Set(g.Z, t.Near, t.Far, t.LogZ);
        LooseBlock.Set(g.InvVp, t.InvVp);
        LooseBlock.Set(g.Eye, t.Eye.X, t.Eye.Y, t.Eye.Z);
        LooseBlock.Set(g.Fwd, t.Fwd.X, t.Fwd.Y, t.Fwd.Z);
        LooseBlock.Set(g.Med, t.M.Haze, t.M.Wall, t.M.Start, t.M.End);
        LooseBlock.Set(g.Origin, t.Origin.X, t.Origin.Y, t.Origin.Z);
        LooseBlock.Set(g.Top, VolumetricFog.Top.V);
    }

    /// <summary>Seconds since the last build, at most a tenth: a hitch does not throw the drift or the dawn ahead.</summary>
    private static float Tick()
    {
        long now = Stopwatch.GetTimestamp();
        float dt = _s.LastTicks == 0 ? 0f : (float)((now - _s.LastTicks) / (double)Stopwatch.Frequency);
        _s.LastTicks = now;
        return Math.Clamp(dt, 0f, 0.1f);
    }

    /// <summary>Frame <paramref name="f"/>'s sample point inside its froxel: the R2 sequence across, the golden ratio's
    /// along the slice -- low-discrepancy, so a few frames already cover the froxel evenly.</summary>
    private static Vector3 Jitter(long f)
    {
        double x = 0.5 + f * 0.7548776662466927, y = 0.5 + f * 0.5698402909980532, z = 0.5 + f * 0.6180339887498949;
        return new Vector3((float)(x - Math.Floor(x)) - 0.5f, (float)(y - Math.Floor(y)) - 0.5f, (float)(z - Math.Floor(z)));
    }

    /// <summary>The LINEAR light fully fogged geometry converges to, averaged over view directions, while this frame's
    /// volume is the whole fog: the area's fog colour as the medium scatters it. False under the veil alone, where
    /// the area's ramp still decides what the horizon converges to.</summary>
    internal static bool Horizon(out Vector3 lin)
    {
        lin = _s.LastAmbient;
        ref FogVolumeArea a = ref _area.Current;
        return a.Built && !a.Veil;
    }

    /// <summary>Push this frame's volume at one program (its <c>uVFog</c> and <c>uVFogVp</c>), as the whole fog or as
    /// the rain veil over the area's ramp, or stand it down (<c>uVFog.x</c> 0) where none was built or
    /// <paramref name="capture"/> says the pass is another camera's.</summary>
    internal static void Upload(int vfog, int vfogVp, bool capture)
    {
        ref FogVolumeArea a = ref _area.Current;
        bool on = a.Built && !capture;
        float nearZ = a.NearZ > 0f ? a.NearZ : Near;
        LooseBlock.Set(vfog, on ? (a.Veil ? VeilMode : WholeMode) : 0f, a.D, nearZ, a.InvLog);
        if (on) LooseBlock.Set(vfogVp, a.Vp);
    }

    private static GridLocs TakeGrid() => new()
    {
        Size = LooseBlock.Loc("uVfGrid"), Z = LooseBlock.Loc("uVfZ"), InvVp = LooseBlock.Loc("uVfInvVp"),
        Eye = LooseBlock.Loc("uVfEye"), Fwd = LooseBlock.Loc("uVfFwd"), Med = LooseBlock.Loc("uVfMed"),
        Origin = LooseBlock.Loc("uVfOrigin"), Top = LooseBlock.Loc("uVfTop"),
    };

    /// <summary>A new area or resized froxel volume: drop temporal history and flash-flush state.</summary>
    internal static void Revoke() => _area.Reset();

    /// <summary>Whether the next volume blends last frame's as its history.</summary>
    internal static bool HasHistory => _area.Current.History;

    /// <summary>Sets the history flag as a built frame would leave it, for a self-check that puts it back after.</summary>
    internal static void HistoryForCheck(bool history) => _area.Current.History = history;

    /// <summary>A device edge: the history belongs to the volumes that went with it.</summary>
    internal static void Forget() { _b = new FogVolumeBuildState(); _area.Reset(); }

    /// <summary>The period line's clause: nothing while the mode is off and no rain asked for the veil.</summary>
    internal static string Stats(int frames)
    {
        (int gw, int gh, int gd) = VolumetricFog.Grid;
        string s = !VolumetricFog.Enabled.V && _s.Runs == 0 ? ""
                 : $"vfog {gw}x{gh}x{gd} ({_s.Runs} builds in {frames} frames{(VolumetricFog.Enabled.V ? "" : ", rain veil only")})";
        _s.Runs = 0;
        return s;
    }

    /// <summary>Off-device: the medium's opacity budget, the far distance it implies, both colours, the grid ladder, the
    /// server's hold and SceneFog's arms. Oracle: the 1% target integrated numerically over the wall's smoothstep ramp
    /// (<see cref="WallDepth"/>), figures hand-worked off ln 100 = 4.60517 and the 2.2 curve at 0.5 (0.217638), and the
    /// ladder's one promise, that more effects quality never means fewer froxels.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        Medium m = MediumFor(true, 15f, 60f, 0f, 0.12f, -1f);
        check.Expect(MathF.Abs(m.Haze * 60f - 0.552620f) < 1e-4f, "the haze takes its share of ln 100 over the fog's end distance");
        check.Expect(MathF.Abs(MathF.Exp(-RadialDepth(m, 60f)) - 0.01f) < 2e-4f, "a ray out from the player keeps 1% at the area's fog end");
        // the toolset default: fog amount 0 puts the start 1.01 m short of the clip
        Medium thin = MediumFor(true, 43.99f, 45f, 0f, 0.12f, -1f);
        check.Expect(float.IsFinite(thin.Wall) && MathF.Abs(MathF.Exp(-RadialDepth(thin, 45f)) - 0.01f) < 2e-4f, "...and so does a ramp a metre thin");
        Medium bad = MediumFor(true, 50f, 45f, 0f, 0.12f, -1f);
        check.Expect(bad.Start < bad.End && float.IsFinite(bad.Wall), "a start past the end still leaves a ramp to cross");
        Medium air = MediumFor(false, 0f, 0f, 300f, 0.12f, -1f);
        check.Expect(air.Wall == 0f && MathF.Abs(air.Haze - 0.00184207f) < 1e-7f, "no area fog: the haze alone, spread over the far distance");
        check.Expect(MathF.Abs(MediumFor(false, 0f, 0f, 20f, 0.12f, -1f).Haze - 0.00368413f) < 1e-7f, "...but never over less than 150 m");
        check.Expect(MediumFor(true, 15f, 60f, 0f, 1f, -1f).Wall > 0f, "the haze never takes the whole budget: the wall always stands");

        float opaque = OpaqueDistance(true, 15f, 60f, 0.12f, -1f);
        // the wall ALONE spends ln 100 at e + h * tau / wall = 60 + 0.552620 / 0.180113
        check.Expect(MathF.Abs(opaque - 63.068f) < 0.01f, $"the opaque distance is where the wall alone keeps 1% ({opaque:F3})");
        check.Expect(MathF.Abs(MathF.Exp(-WallDepth(m, opaque)) - 0.01f) < 2e-4f, "...which the wall's own ramp, integrated, agrees with");
        check.Expect(float.IsPositiveInfinity(OpaqueDistance(false, 15f, 60f, 0.12f, -1f)), "no area fog, no opaque distance");

        // Negative start (dense storm fog, FogAmount > 30 -> radial start < 0): preserves near-field density
        // while keeping exact 1% transmittance at end, matching OpaqueDistance, and remaining zoom-invariant.
        Medium neg = MediumFor(true, -15f, 45f, 0f, 0.12f, -1f);
        Medium zeroStart = MediumFor(true, 0f, 45f, 0f, 0.12f, -1f);
        check.Expect(neg.Start == -15f && MathF.Abs(MathF.Exp(-RadialDepth(neg, 45f)) - 0.01f) < 2e-4f,
                     $"a negative fog start keeps 1% at FogEnd ({MathF.Exp(-RadialDepth(neg, 45f)):F4})");
        check.Expect(WallDepth(neg, 10f) > WallDepth(zeroStart, 10f) * 1.5f,
                     $"a negative fog start produces denser near-field fog than clamping at 0 ({WallDepth(neg, 10f):F3} vs {WallDepth(zeroStart, 10f):F3})");
        float negOpaque = OpaqueDistance(true, -15f, 45f, 0.12f, -1f);
        check.Expect(MathF.Abs(MathF.Exp(-WallDepth(neg, negOpaque)) - 0.01f) < 2e-4f,
                     $"negative-start opaque distance ({negOpaque:F3} m) matches the integrated wall");
        Medium extreme = MediumFor(true, -200f, 45f, 0f, 0.12f, -1f);
        check.Expect(float.IsFinite(extreme.Wall) && MathF.Abs(MathF.Exp(-RadialDepth(extreme, 45f)) - 0.01f) < 2e-4f,
                     "extreme negative start stays numerically exact without cancellation");
        float negZoom25 = MathF.Exp(-WallDepth(MediumFor(true, -15f, 45f, 0f, 0f, 25f), 25f));
        float negZoom80 = MathF.Exp(-WallDepth(MediumFor(true, -15f, 45f, 0f, 0f, 80f), 80f));
        check.Expect(MathF.Abs(negZoom25 - negZoom80) < 1e-3f,
                     $"negative-start fog stays invariant under far zoom ({negZoom25:F4} vs {negZoom80:F4})");

        // Intensity multiplier scales optical depth proportionally and keeps OpaqueDistance conservative and exact.
        Medium zeroInt = MediumFor(true, 15f, 60f, 0f, 0.12f, -1f, intensity: 0f);
        check.Expect(zeroInt.Haze == 0f && zeroInt.Wall == 0f && float.IsPositiveInfinity(OpaqueDistance(true, 15f, 60f, 0.12f, -1f, intensity: 0f)),
                     "volumetric fog intensity 0 zeroes haze and wall and disables opaque culling");
        Medium strongInt = MediumFor(true, 15f, 60f, 0f, 0.12f, -1f, intensity: 1.5f);
        check.Expect(MathF.Abs(strongInt.Haze - m.Haze * 1.5f) < 1e-6f && MathF.Abs(strongInt.Wall - m.Wall * 1.5f) < 1e-5f,
                     "volumetric fog intensity 1.5 scales haze and wall extinction by 1.5x");
        float strongOpaque = OpaqueDistance(true, 15f, 60f, 0.12f, -1f, intensity: 1.5f);
        check.Expect(MathF.Abs(strongOpaque - 60f) < 1e-3f && MathF.Exp(-WallDepth(strongInt, strongOpaque)) <= EndTransmittance + 1e-4f,
                     $"volumetric fog intensity 1.5 keeps opaque distance conservative at FogEnd ({strongOpaque:F3} m)");
        Medium halfInt = MediumFor(true, 15f, 60f, 0f, 0.12f, -1f, intensity: 0.5f);
        float halfOpaque = OpaqueDistance(true, 15f, 60f, 0.12f, -1f, intensity: 0.5f);
        check.Expect(halfOpaque > opaque && MathF.Abs(MathF.Exp(-WallDepth(halfInt, halfOpaque)) - EndTransmittance) < 2e-4f,
                     $"volumetric fog intensity 0.5 pushes opaque distance out to exact 1% wall transmittance ({halfOpaque:F3} m)");

        Vector3 red = new(1f, 0f, 0f), half = new(0.5f);
        Vector3 a0 = Ambient(true, half, true, red, new Vector3(0.3f), 0f);
        check.Expect(MathF.Abs(a0.X - 0.217638f) < 1e-4f && MathF.Abs(a0.Z - 0.217638f) < 1e-4f, "sky 0: the fog colour, linearised");
        check.Expect(Ambient(true, half, true, red, default, 1f) == red, "sky 1: the sky's average");
        check.Expect(MathF.Abs(Ambient(true, half, false, red, default, 1f).Y - 0.217638f) < 1e-4f, "no sky read: the fog colour whatever sky says");
        check.Expect(Ambient(false, half, false, default, new Vector3(0.3f), 1f) == new Vector3(0.3f), "no area fog and no sky: the area ambient");
        // Perceptual display-space mix of warm display fog (0.4, 0.35, 0.12) and dark night sky (0.004, 0.006, 0.015) at 0.5:
        // ((0.4+0.081288)/2)^2.2 = 0.043554, ((0.35+0.097739)/2)^2.2 = 0.037153, ((0.12+0.148235)/2)^2.2 = 0.012036.
        Vector3 percept = Ambient(true, new Vector3(0.4f, 0.35f, 0.12f), true, new Vector3(0.004f, 0.006f, 0.015f), default, 0.5f);
        check.Expect(MathF.Abs(percept.X - 0.043554f) < 1e-4f && MathF.Abs(percept.Y - 0.037153f) < 1e-4f && MathF.Abs(percept.Z - 0.012036f) < 1e-4f,
                     $"sky 0.5 blends perceptually so a warm fog does not drown a dark night sky ({percept})");

        float sunWas = Lighting.Sun.V;
        Lighting.Sun.V = 1f;
        // luminance of (0.8, 0.6, 0.4) is 0.62808: half of it is the share, and hue times share is the colour at half
        Vector4 sh = SunShare(false, false, true, new Vector3(0.8f, 0.6f, 0.4f), 1f, 0.5f);
        check.Expect(MathF.Abs(sh.W - 0.31404f) < 1e-4f && MathF.Abs(sh.X - 0.4f) < 1e-4f && MathF.Abs(sh.Z - 0.2f) < 1e-4f,
                     $"by day a sun under full luminance moves its luminance's share of the fog into the beam ({sh})");
        Vector4 bright = SunShare(false, false, true, new Vector3(2f), 1f, 0.5f);
        check.Expect(MathF.Abs(bright.W - 0.5f) < 1e-5f && MathF.Abs(bright.X - 0.5f) < 1e-5f,
                     "a sun past full luminance moves the whole strength, in its own hue");
        check.Expect(SunShare(false, false, true, new Vector3(0.8f), 0f, 0.5f) == Vector4.Zero, "the moon lights no air");
        check.Expect(SunShare(true, false, true, new Vector3(0.8f), 1f, 0.5f) == Vector4.Zero
                     && SunShare(false, true, true, new Vector3(0.8f), 1f, 0.5f) == Vector4.Zero, "nor does anything indoors or under blind lights");
        Lighting.Sun.V = sunWas;

        check.Expect(VolumetricFog.Grids.Length == VolumetricFog.Levels.Length, "every detail level names a grid");
        long cost = 0;
        bool rising = true;
        for (int i = 0; i < Quality.Levels.Length; i++)
        {
            (int gw, int gh, int gd) = VolumetricFog.Grids[Math.Max(Array.IndexOf(VolumetricFog.Levels, VolumetricFog.Quality.RungValue(i)), 0)];
            rising &= Array.IndexOf(VolumetricFog.Levels, VolumetricFog.Quality.RungValue(i)) >= 0 && (long)gw * gh * gd >= cost;
            cost = (long)gw * gh * gd;
        }
        check.Expect(rising, "raising the effects area never makes the fog volume coarser");

        bool enWas = VolumetricFog.Enabled.V;
        check.Expect(ServerPolicy.Set("vfog.enabled", enWas ? "0" : "1") && VolumetricFog.Enabled.Enforced && VolumetricFog.Enabled.V != enWas,
                     "a server may hold vfog.enabled");
        check.Expect(ServerPolicy.Set("vfog.haze", "0.3") && VolumetricFog.Haze.Enforced && VolumetricFog.Haze.V == 0.3f, "...and its dials");
        ServerPolicy.Set("vfog.*", "");
        check.Expect(!VolumetricFog.Enabled.Enforced && !VolumetricFog.Haze.Enforced && VolumetricFog.Enabled.V == enWas,
                     "releasing hands both back to the player");

        bool fogWas = Fog.Enabled.V, originWas = Fog.Origin.V;
        Fog.Enabled.V = false; Fog.Origin.V = false;
        VolumetricFog.Enabled.V = true;
        check.Expect(SceneFog.SkyBand == 0.15f && SceneFog.OriginPlayer,
                     "on: a capture's sky keeps a band with the fog group off, and the fog is measured from the player");
        VolumetricFog.Enabled.V = false;
        check.Expect(SceneFog.SkyBand == 0f && !SceneFog.OriginPlayer, "off: both are the fog group's again");
        Fog.Enabled.V = fogWas; Fog.Origin.V = originWas; VolumetricFog.Enabled.V = enWas;
        FarZoomApprovedExamples(check);
        FarZoomRegressions(check);
        FogOfWarApprovedExamples(check);
        BlankTileRegressions(check);
        log.Info(check.Ok ? "FogVolume.SelfCheck: passed" : "FogVolume.SelfCheck: FAILED");
    }

    /// <summary>Optical depth on a ray straight out from the player to <paramref name="d"/> metres, haze at its floor.</summary>
    private static float RadialDepth(Medium m, float d) => m.Haze * d + WallDepth(m, d);

    /// <summary>The wall's share of it: the documented shape, a smoothstep from start to end, summed every centimetre.</summary>
    private static float WallDepth(Medium m, float d)
    {
        const double step = 0.01;
        double tau = 0;
        for (double r = step * 0.5; r < d; r += step)
        {
            double t = Math.Clamp((r - m.Start) / (m.End - m.Start), 0, 1);
            tau += m.Wall * t * t * (3 - 2 * t) * step;
        }
        return (float)tau;
    }

    internal static string Describe()
    {
        (int gw, int gh, int gd) = VolumetricFog.Grid;
        if (!VolumetricFog.Enabled.V)
            return _area.Current.Built && _area.Current.Veil
                 ? $"OFF -- the fog group draws the fog; the {gw}x{gh}x{gd} froxels carry the far rain veil alone"
                 : "OFF -- the fog group draws the fog";
        Medium m = _s.Last;
        float opaque = SceneFog.OpaqueDistance();
        return $"{gw}x{gh}x{gd}  haze {m.Haze:F4}/m  wall {m.Wall:F3}/m over {m.Start:F0}..{m.End:F0} m, bank top {VolumetricFog.Top.V:F0} m  "
             + $"[opaque {(float.IsInfinity(opaque) ? "--" : opaque.ToString("F0"))} m]  "
             + $"ambient {_s.LastAmbient.X:F2},{_s.LastAmbient.Y:F2},{_s.LastAmbient.Z:F2}  "
             + $"sun share {_s.LastSun.W:F2} hue {_s.LastSun.X:F2},{_s.LastSun.Y:F2},{_s.LastSun.Z:F2} (day {_s.Day:F2})";
    }
}
