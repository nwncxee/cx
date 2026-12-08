using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>One packed 3D lightning bolt segment for <c>cx_storm_v</c> (48 bytes, std430): two world endpoints
/// with per-end half-widths and metadata (intensity, branch order, normalized progress along branch, seed).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct StormSegRec
{
    public Vector4 PosWidthA;
    public Vector4 PosWidthB;
    public Vector4 Meta;
}

/// <summary>Atmospheric thunderstorms: brooding storm mood, rolling squall wind surges, multi-stroke cloud-to-ground
/// forked lightning bolts, cloud-deck sheet lightning, world/fog flash illumination, and distance-delayed thunder audio
/// driven by the area's <c>ChanceLightning</c> (<c>CNWCArea+0xe3</c>) while precipitation falls.</summary>
internal static unsafe partial class Weather
{
    internal const string ShdStormVs = "cx_storm_v", ShdStormFs = "cx_storm_f", ShdStormSkyFs = "cx_stormsky_f";

    /// <summary>Maximum packed bolt segments per strike (main trunk + primary branches + secondary twigs).</summary>
    internal const int MaxStormSegs = 256;

    /// <summary>Subdivision levels of the main bolt trunk (<c>1 &lt;&lt; 5 = 32</c> segments).</summary>
    private const int TrunkLevels = 5;
    /// <summary>Subdivision levels of a primary branch (<c>1 &lt;&lt; 3 = 8</c> segments).</summary>
    private const int BranchLevels = 3;
    /// <summary>Subdivision levels of a secondary twig (<c>1 &lt;&lt; 2 = 4</c> segments).</summary>
    private const int TwigLevels = 2;
    /// <summary>Maximum return strokes in one lightning discharge.</summary>
    private const int MaxStrokes = 4;
    /// <summary>Pending distance-delayed thunder queue size.</summary>
    private const int ThunderQueueCap = 4;
    /// <summary>Seconds for storm atmosphere to ramp in and fade out.</summary>
    private const float StormRampInSec = 5f, StormRampOutSec = 7f;
    /// <summary>Priority on <c>CNWCArea::Update</c> chain for game-thread thunder playback.</summary>
    private const int StormUpdatePriority = 40;

    internal static readonly Knob<bool> StormEnabled, StormBolts, StormThunder;
    internal static readonly Knob<float> StormFlash, StormMood;
    internal static readonly Knob<int> StormChance;

    internal struct StrokeDef
    {
        public float Start;
        public float Peak;
        public float FlashTau;
        public float BoltTau;
    }

    internal struct PendingThunder
    {
        public long DueTicks;
        public int Rolling;
        public int Epoch;
        public int Active;
    }

    internal sealed class StormState
    {
        public int Frame = -1;
        public long LastTicks;
        public double Clock;
        public float Strength;
        public float SquallGust;
        public Vector2 SquallWindOffset;
        public float NextCheckSec = 3.5f;
        public uint Rng = 0x5A3C91E7u;

        // Cross-thread area reset signal: game thread bumps ResetGen/AreaEpoch; render thread clears its own fields.
        public int ResetGen;
        public int SeenResetGen;
        public int AreaEpoch;

        // Active lightning strike state
        public bool StrikeActive;
        public bool StrikeIsSheet;
        public float StrikeAge;
        public float StrikeDuration;
        public float StrikeDistance;
        public float StrikeSpread;
        public uint StrikeSeed;
        public Vector3 StrikeDir;
        public Vector3 StrikeOrigin;
        public int StrokeCount;
        public readonly StrokeDef[] Strokes = new StrokeDef[MaxStrokes];

        // Evaluated per-frame outputs
        public float FlashIntensity;
        public float BoltIntensity;
        public float SkyFlashIntensity;
        public float AfterglowShare;
        public Vector3 FlashColor = new(0.88f, 0.93f, 1.0f);
        public Vector3 FlashTailColor = new(0.40f, 0.56f, 1.0f);
        public Vector3 FlashAmbient;
        public Vector3 FlashDiffuse;
        public Vector3 FlashFog;
        public float SunDim = 1f;
        public Vector3 AmbientTint = Vector3.One;
        public Vector3 FogTint = Vector3.One;

        // Packed 3D bolt geometry (zero per-frame heap allocation)
        public readonly StormSegRec[] Segs = new StormSegRec[MaxStormSegs];
        public int SegCount;
        public int SegGen;

        // Scratch arrays for midpoint displacement (trunk max 33 points)
        public readonly Vector3[] ScratchPts = new Vector3[(1 << TrunkLevels) + 1];
        public readonly Vector3[] BranchPts = new Vector3[(1 << BranchLevels) + 1];
        public readonly Vector3[] TwigPts = new Vector3[(1 << TwigLevels) + 1];

        // Game-thread thunder audio hook & lock-free pending slots
        public AreaUpdateFn* UpdateSlot;
        public AmbientSoundThunderFn ThunderFn;
        public readonly PendingThunder[] Thunders = new PendingThunder[ThunderQueueCap];
        public int ThunderCount;
        public int StrikesTotal;
    }

    private static StormState _storm = new();

    private static void DeclareStormKnobs(
        out Knob<bool> enabled, out Knob<float> flash, out Knob<bool> bolts,
        out Knob<float> mood, out Knob<bool> thunder, out Knob<int> chance)
    {
        G.Section("Storm");
        enabled = G.Toggle("storm", "Thunderstorms", true,
                           help: "Atmospheric thunderstorms with forked lightning bolts, backlit storm clouds, squall wind gusts and distance-delayed thunder in areas with lightning.").AllowServer();
        flash = G.Slider("stormflash", "Lightning flash", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                         help: "How strongly lightning flashes illuminate the world, sky, fog and rain. Lower or set to 0 for gentler flashes.").AllowServer();
        bolts = G.Toggle("stormbolts", "Lightning bolts", true, Tier.Advanced,
                         help: "Draw 3D forked lightning bolts tearing from storm clouds to the horizon.").AllowServer();
        mood = G.Slider("stormmood", "Storm atmosphere", 0f, 1f, 0.05f, 1f, tier: Tier.Advanced,
                        help: "Brooding storm darkening, rolling clouds and gusting squall wind waves during thunderstorms. 0 = plain rain lighting.").AllowServer();
        thunder = G.Toggle("stormthunder", "Thunder audio", true, Tier.Advanced,
                           help: "Play close thunder cracks and distant rolling rumbles delayed by each lightning strike's distance.").AllowServer();
        chance = G.Slider("stormchance", "Storm chance override", 0, 100, 5, 0, "%", Tier.ChatOnly,
                          help: "Override the area's lightning chance (0 = use the area's own setting). Useful for testing thunderstorms in any raining or snowing area.").AllowServer();
    }

    private static void InstallStorm(ExtenderLog log, HookService hooks)
    {
        StormState s = _storm;
        s.ThunderFn = EngineFn.AmbientSoundThunder;
        if (SymbolMap.Require(log, "Weather.Storm", SymbolMap.AreaUpdate))
        {
            s.UpdateSlot = hooks.ChainAreaUpdate(&OnStormAreaUpdate, StormUpdatePriority);
            if (s.UpdateSlot == null)
                log.Info("Weather.Storm: CNWCArea::Update did not chain -- thunder audio will stay silent");
        }
        if (s.ThunderFn == null)
            log.Info("Weather.Storm: CNWCAmbientSound::Thunder unresolved -- thunder audio will stay silent");
        InstallStormColor(log);
    }

    /// <summary>Game-thread hook on <c>CNWCArea::Update</c>: refreshes colored lightning overrides when dirty
    /// and fires any distance-delayed thunder whose clock arrived. Hot and allocation-free in the steady state.</summary>
    [UnmanagedCallersOnly]
    private static void OnStormAreaUpdate(IntPtr area, float dt)
    {
        StormState s = _storm;
        if (s.UpdateSlot != null) (*s.UpdateSlot)(area, dt);
        if (area == IntPtr.Zero || !Enabled.V || !StormEnabled.V || _off)
        {
            DrainThunders(s);
            return;
        }
        RefreshStormColorGameThread(area);
        CNWCArea a = new(area);
        if (s.ThunderFn == null || !StormThunder.V || (a.Flags & 1) != 0)
        {
            DrainThunders(s);
            return;
        }
        if (Volatile.Read(ref s.ThunderCount) <= 0) return;
        long now = Stopwatch.GetTimestamp();
        int curEpoch = Volatile.Read(ref s.AreaEpoch);
        CNWCAmbientSound amb = a.AmbientSound;
        if (amb.IsNull) return;
        for (int i = 0; i < ThunderQueueCap; i++)
        {
            if (Volatile.Read(ref s.Thunders[i].Active) == 0) continue;
            long due = Volatile.Read(ref s.Thunders[i].DueTicks);
            int epoch = Volatile.Read(ref s.Thunders[i].Epoch);
            int rolling = Volatile.Read(ref s.Thunders[i].Rolling);
            if (epoch != curEpoch)
            {
                if (Interlocked.Exchange(ref s.Thunders[i].Active, 0) == 1)
                    Interlocked.Decrement(ref s.ThunderCount);
                continue;
            }
            if (now < due) continue;
            // Read payload fields (rolling, epoch) BEFORE releasing Active back to 0 so the render thread cannot reuse the slot first.
            if (Interlocked.Exchange(ref s.Thunders[i].Active, 0) == 1)
            {
                Interlocked.Decrement(ref s.ThunderCount);
                if (epoch == Volatile.Read(ref s.AreaEpoch))
                    s.ThunderFn(amb.Ptr, rolling);
            }
        }
    }

    private static void DrainThunders(StormState s)
    {
        if (Volatile.Read(ref s.ThunderCount) <= 0) return;
        for (int i = 0; i < ThunderQueueCap; i++)
        {
            if (Interlocked.Exchange(ref s.Thunders[i].Active, 0) == 1)
                Interlocked.Decrement(ref s.ThunderCount);
        }
    }

    /// <summary>Game-thread area edge reset: signals the render thread to clear its simulation state on the next
    /// frame without racing on render-thread fields, advances <see cref="StormState.AreaEpoch"/>, and drains queued thunder.</summary>
    private static void ResetStorm()
    {
        StormState s = _storm;
        Interlocked.Increment(ref s.AreaEpoch);
        Interlocked.Increment(ref s.ResetGen);
        DrainThunders(s);
        MarkStormColorDirty(modelsToo: true);
    }

    /// <summary>Render-thread counterpart of <see cref="ResetStorm"/>: clears simulation/output fields exclusively on the render thread.</summary>
    private static void ResetRenderState(StormState s)
    {
        s.Strength = 0f;
        s.SquallGust = 0f;
        s.SquallWindOffset = default;
        s.StrikeActive = false;
        s.StrikeAge = 0f;
        s.StrikeDuration = 0f;
        ClearFlashOutputs(s);
        s.NextCheckSec = 2.5f + NextFloat(s) * 3.0f;
    }

    /// <summary>Effective lightning chance (0..100) for the current area: override knob if non-zero, else area's own.</summary>
    internal static int EffectiveStormChance
        => StormChance.V > 0 ? StormChance.V : FrameInputs.ChanceLightning;

    /// <summary>Scales squall gust energy by the area's <c>WindPower</c> (<c>CNWCArea+0xe4</c>: 0=none, 1=weak, 2=strong).</summary>
    internal static float StormWindScale => FrameInputs.WindPower switch
    {
        0 => 0.55f,
        1 => 0.85f,
        2 => 1.30f,
        _ => 1.05f,
    };

    private static bool StormBaseActive
        => !_off && Enabled.V && StormEnabled.V && !FrameInputs.Interior && !_arr.AwaitingPlacement;

    /// <summary>True when a thunderstorm is currently active (precipitating outdoor area with lightning chance).</summary>
    internal static bool Storming
        => StormBaseActive && CurrentKind != Kind.None && Density > 0f && EffectiveStormChance > 0;

    /// <summary>Smoothed storm strength 0..1 (remains non-zero briefly while fading out after rain stops).</summary>
    internal static float StormStrength => _storm.Strength;
    /// <summary>Instantaneous squall wind gust envelope 0..1.</summary>
    internal static float StormSquall => _storm.SquallGust;
    /// <summary>Instantaneous lightning flash intensity (already scaled by <see cref="StormFlash"/>).</summary>
    internal static float StormFlashNow => _storm.FlashIntensity;
    /// <summary>Instantaneous bolt core brightness 0..1+.</summary>
    internal static float StormBoltNow => _storm.BoltIntensity;
    /// <summary>Instantaneous cloud-deck sky illumination 0..1+.</summary>
    internal static float StormSkyFlashNow => _storm.SkyFlashIntensity;
    /// <summary>Share of cooling afterglow phase 0..1 (drives plasma beading on fading bolts).</summary>
    internal static float StormAfterglow => _storm.AfterglowShare;
    /// <summary>Whether the sky-dome storm cloud / sheet-lightning pass has anything to draw this frame.</summary>
    internal static bool StormSkyActive
        => StormBaseActive && (_storm.Strength * StormMood.V > 0.002f || _storm.SkyFlashIntensity > 0.002f);
    /// <summary>Whether the post-effects distant aerial flash scatter pass has anything to draw this frame.</summary>
    internal static bool StormAerialActive
        => StormBaseActive && _storm.SkyFlashIntensity > 0.005f;
    /// <summary>True when 3D bolt segments are active and enabled this frame.</summary>
    internal static bool StormBoltsActive
        => StormBaseActive && StormBolts.V && _storm.BoltIntensity > 0.002f && _storm.SegCount > 0;
    /// <summary>Whether any storm visual pass (sky clouds, aerial scatter, or 3D bolts) is active this frame.</summary>
    internal static bool StormVisualActive => StormSkyActive || StormAerialActive || StormBoltsActive;
    /// <summary>Active bolt segments buffer and count.</summary>
    internal static ReadOnlySpan<StormSegRec> StormSegments => _storm.Segs.AsSpan(0, _storm.SegCount);
    /// <summary>Generation bumped whenever a new bolt tree is generated.</summary>
    internal static int StormSegGen => _storm.SegGen;
    /// <summary>Current strike unit direction from camera toward cloud origin.</summary>
    internal static Vector3 StormFlashDir => _storm.StrikeDir;
    /// <summary>Current strike angular spread (wider for sheet lightning, tighter around CG bolt emergence).</summary>
    internal static float StormFlashSpread => _storm.StrikeSpread;
    /// <summary>Current lightning colour temperature (incandescent peak shifting toward tail hue in afterglow).</summary>
    internal static Vector3 StormFlashColor => _storm.FlashColor;
    /// <summary>Deep saturated outer-halo and backlit-cloud hue matching the active lightning colour.</summary>
    internal static Vector3 StormFlashTailColor => _storm.FlashTailColor;
    /// <summary>Whether the current strike is an intra-cloud sheet discharge.</summary>
    internal static bool StormStrikeIsSheet => _storm.StrikeIsSheet;
    /// <summary>Storm clock in seconds for cloud drift and plasma shimmer.</summary>
    internal static float StormTime => (float)(_storm.Clock % 3600.0);

    /// <summary>Lighting modifiers applied to the pass block (<c>CxPass</c>) and fog during storms and flashes.</summary>
    internal static float StormSunDim => _storm.SunDim;
    internal static Vector3 StormAmbientTint => _storm.AmbientTint;
    internal static Vector3 StormFogTint => _storm.FogTint;
    internal static Vector3 StormFlashAmbient => _storm.FlashAmbient;
    internal static Vector3 StormFlashDiffuse => _storm.FlashDiffuse;
    internal static Vector3 StormFlashFog => _storm.FlashFog;

    /// <summary>Modulates the area wind vector with organic rolling squall gusts during thunderstorms.</summary>
    internal static Vector2 ApplyStormWind(Vector2 wind)
    {
        StormState s = _storm;
        if (s.Strength <= 0.001f || StormMood.V <= 0f) return wind;
        float mood = s.Strength * StormMood.V;
        float boost = 1f + 0.55f * mood * s.SquallGust * StormWindScale;
        return wind * boost + s.SquallWindOffset * mood;
    }

    /// <summary>Precipitation density multiplier during thunderstorm squalls (1.0 outside storms).</summary>
    internal static float StormDensityBoost
        => 1f + 0.24f * _storm.Strength * StormMood.V * (0.4f + 0.6f * _storm.SquallGust);

    /// <summary>Rain fall speed multiplier during squall peaks (1.0 outside storms).</summary>
    internal static float StormSpeedBoost
        => 1f + 0.28f * _storm.Strength * StormMood.V * _storm.SquallGust;

    /// <summary>Applies any pending game-thread area reset on the render thread before stepping or reading storm state.</summary>
    internal static void SyncStormReset(StormState s)
    {
        int rg = Volatile.Read(ref s.ResetGen);
        if (s.SeenResetGen != rg)
        {
            s.SeenResetGen = rg;
            ResetRenderState(s);
        }
    }

    /// <summary>Advances the thunderstorm state ONCE per frame before any pass reads <c>StageSky</c>, <c>CxPass</c> or fog.</summary>
    internal static void TickStorm(int frameSeq, Vector3 eye, Vector3 camFwd, Vector3 focus, Vector2 wind)
    {
        StormState s = _storm;
        if (s.Frame == frameSeq) return;
        s.Frame = frameSeq;
        SyncStormReset(s);
        long now = Stopwatch.GetTimestamp();
        float dt = s.LastTicks == 0 ? 0f : MathF.Min((float)(now - s.LastTicks) / Stopwatch.Frequency, 0.1f);
        s.LastTicks = now;
        StepStorm(s, dt, eye, camFwd, focus, wind, now);
    }

    /// <summary>Pure simulation step (split out so self-checks can drive deterministic ticks without wall clock).</summary>
    internal static void StepStorm(StormState s, float dt, Vector3 eye, Vector3 camFwd, Vector3 focus, Vector2 wind, long nowTicks)
    {
        SyncStormReset(s);
        bool active = Storming;
        int chance = EffectiveStormChance;
        if (!StormBaseActive)
        {
            s.Strength = 0f;
            s.SquallGust = 0f;
            s.SquallWindOffset = default;
            s.StrikeActive = false;
            ClearFlashOutputs(s);
            return;
        }

        s.Clock += dt;
        float target = active ? Math.Clamp(Density * (0.45f + 0.55f * (chance / 100f)), 0f, 1f) : 0f;
        if (active && s.Strength == 0f && (_wet >= 0.95f || _snow >= 0.95f) && Arrive.V)
            s.Strength = target;
        else if (dt > 0f)
        {
            float tau = target > s.Strength ? StormRampInSec : StormRampOutSec;
            float alpha = MathF.Min(dt / tau, 1f);
            s.Strength += (target - s.Strength) * alpha;
            if (s.Strength < 0.001f && target == 0f) s.Strength = 0f;
        }

        // Rolling multi-harmonic squall gust envelope scaled by area WindPower
        double t = s.Clock;
        float wave = 0.50f
                   + 0.26f * MathF.Sin((float)(t * 0.23))
                   + 0.15f * MathF.Sin((float)(t * 0.61 + 1.3))
                   + 0.09f * MathF.Sin((float)(t * 1.37 + 2.7));
        float gust = Math.Clamp(wave, 0f, 1f);
        s.SquallGust = gust * gust;

        Vector2 baseDir = wind.LengthSquared() > 1e-4f ? Vector2.Normalize(wind) : new Vector2(0.78f, 0.62f);
        float sway = 0.24f * MathF.Sin((float)(t * 0.31 + 0.5));
        float cs = MathF.Cos(sway), sn = MathF.Sin(sway);
        Vector2 gustDir = new(baseDir.X * cs - baseDir.Y * sn, baseDir.X * sn + baseDir.Y * cs);
        float basePush = (1.6f + 2.2f * s.SquallGust) * StormWindScale;
        s.SquallWindOffset = gustDir * basePush;

        // Lightning scheduling while actively storming
        if (active && dt > 0f)
        {
            s.NextCheckSec -= dt;
            if (s.NextCheckSec <= 0f)
            {
                float pace = Math.Clamp(1.0f - 0.25f * (chance / 100f), 0.72f, 1.0f);
                s.NextCheckSec = (4.2f + NextFloat(s) * 4.8f) * pace;
                if (!s.StrikeActive && NextFloat(s) * 100f < chance)
                    TriggerStrike(s, eye, camFwd, focus, wind, nowTicks, forceBolt: false);
            }
        }

        // Advance active lightning strike envelope
        if (s.StrikeActive)
        {
            s.StrikeAge += dt;
            if (s.StrikeAge >= s.StrikeDuration)
            {
                s.StrikeActive = false;
                s.SegCount = 0;
            }
        }

        EvaluateLighting(s);
    }

    /// <summary>Spawns a procedural lightning strike (cloud-to-ground forked bolt or intra-cloud sheet flash)
    /// and queues its physically delayed thunder audio.</summary>
    internal static void TriggerStrike(StormState s, Vector3 eye, Vector3 camFwd, Vector3 focus, Vector2 wind, long nowTicks, bool forceBolt)
    {
        s.StrikeActive = true;
        s.StrikeAge = 0f;
        s.StrikeSeed = NextU32(s);
        Interlocked.Increment(ref s.StrikesTotal);

        bool wantBolt = forceBolt || (StormBolts.V && NextFloat(s) < 0.54f);
        s.StrikeIsSheet = !wantBolt;

        // Horizontal direction: bias toward the camera's forward hemisphere so players actually witness bolts & clouds lighting up
        Vector2 fwd2 = new(camFwd.X, camFwd.Y);
        float baseYaw = fwd2.LengthSquared() > 1e-4f ? MathF.Atan2(fwd2.Y, fwd2.X) : NextFloat(s) * MathF.Tau;
        bool inFront = NextFloat(s) < (wantBolt ? 0.68f : 0.78f);
        float yawOffset = inFront ? (NextFloat(s) - 0.5f) * 2.15f : (NextFloat(s) - 0.5f) * MathF.Tau;
        float yaw = baseYaw + yawOffset;
        Vector2 horiz = new(MathF.Cos(yaw), MathF.Sin(yaw));

        float dist = wantBolt
            ? (NextFloat(s) < 0.48f ? 42f + NextFloat(s) * 44f : 86f + NextFloat(s) * 84f)
            : 65f + NextFloat(s) * 95f;
        s.StrikeDistance = dist;

        float cloudHeight = wantBolt
            ? MathF.Max(52f, dist * (0.48f + NextFloat(s) * 0.24f))
            : MathF.Max(46f, dist * (0.44f + NextFloat(s) * 0.42f));
        Vector3 cloudOrigin = new(eye.X + horiz.X * dist, eye.Y + horiz.Y * dist, eye.Z + cloudHeight);
        s.StrikeOrigin = cloudOrigin;
        s.StrikeDir = Vector3.Normalize(cloudOrigin - eye);
        s.StrikeSpread = wantBolt ? 0.42f : 0.78f;

        // Build authentic multi-stroke return-stroke sequence (2 to 4 strokes)
        int strokes = wantBolt ? (2 + (int)(NextFloat(s) * 2.4f)) : (2 + (int)(NextFloat(s) * 2.6f));
        strokes = Math.Clamp(strokes, 2, MaxStrokes);
        s.StrokeCount = strokes;
        float cursor = 0.025f;
        float lastEnd = 0.35f;
        for (int i = 0; i < strokes; i++)
        {
            float peak = i == 0 ? 0.82f + NextFloat(s) * 0.18f
                       : i == 1 ? 0.62f + NextFloat(s) * 0.38f
                                : 0.32f + NextFloat(s) * 0.42f;
            float flashTau = (wantBolt ? 0.052f : 0.085f) + NextFloat(s) * 0.042f;
            float boltTau = flashTau * 1.45f;
            s.Strokes[i] = new StrokeDef { Start = cursor, Peak = peak, FlashTau = flashTau, BoltTau = boltTau };
            lastEnd = MathF.Max(lastEnd, cursor + boltTau * 3.8f);
            cursor += (wantBolt ? 0.060f : 0.075f) + NextFloat(s) * 0.065f;
        }
        s.StrikeDuration = Math.Clamp(lastEnd, 0.42f, 0.95f);

        // Generate 3D bolt geometry (CG forked tree, or occasional high horizontal cloud-crawler during sheet lightning)
        s.SegCount = 0;
        if (wantBolt)
        {
            float groundZ = MathF.Min(focus.Z, eye.Z - 2f) - 4f;
            Vector2 drift = wind.LengthSquared() > 1e-4f ? Vector2.Normalize(wind) * (cloudHeight * 0.07f) : default;
            Vector3 target = new(cloudOrigin.X + drift.X + (NextFloat(s) - 0.5f) * 14f,
                                 cloudOrigin.Y + drift.Y + (NextFloat(s) - 0.5f) * 14f,
                                 groundZ);
            BuildForkedBolt(s, cloudOrigin, target, dist);
            s.SegGen++;
        }
        else if (StormBolts.V && NextFloat(s) < 0.42f)
        {
            // High-altitude anvil crawler arcing across the cloud deck
            Vector2 perp = new(-horiz.Y, horiz.X);
            float span = 34f + NextFloat(s) * 42f;
            float sign = NextFloat(s) < 0.5f ? -1f : 1f;
            Vector3 p0 = cloudOrigin - new Vector3(perp.X * span * 0.4f * sign, perp.Y * span * 0.4f * sign, 0f);
            Vector3 p1 = cloudOrigin + new Vector3(perp.X * span * 0.6f * sign, perp.Y * span * 0.6f * sign, (NextFloat(s) - 0.5f) * 12f);
            BuildCloudCrawler(s, p0, p1, dist);
            s.SegGen++;
        }

        // Schedule distance-delayed thunder audio on the game thread
        if (StormThunder.V && nowTicks > 0)
        {
            float delaySec = wantBolt
                ? Math.Clamp(0.08f + (dist - 35f) / 115f, 0.08f, 1.85f)
                : Math.Clamp(0.45f + dist / 95f, 0.50f, 2.40f);
            bool rolling = !wantBolt || dist > 82f;
            EnqueueThunder(s, nowTicks + (long)(delaySec * Stopwatch.Frequency), rolling);
        }
    }

    private static void EnqueueThunder(StormState s, long dueTicks, bool rolling)
    {
        int epoch = Volatile.Read(ref s.AreaEpoch);
        for (int i = 0; i < ThunderQueueCap; i++)
        {
            if (Volatile.Read(ref s.Thunders[i].Active) != 0) continue;
            s.Thunders[i].DueTicks = dueTicks;
            s.Thunders[i].Rolling = rolling ? 1 : 0;
            s.Thunders[i].Epoch = epoch;
            if (Interlocked.Exchange(ref s.Thunders[i].Active, 1) == 0)
            {
                Interlocked.Increment(ref s.ThunderCount);
                return;
            }
        }
    }

    /// <summary>Evaluates multi-stroke return-stroke envelope and derives coherent world/sky/fog illumination.</summary>
    internal static void EvaluateLighting(StormState s)
    {
        float mood = s.Strength * StormMood.V;
        s.SunDim = 1f - 0.42f * mood;
        s.AmbientTint = Vector3.Lerp(Vector3.One, new Vector3(0.76f, 0.84f, 0.96f), 0.34f * mood);
        s.FogTint = Vector3.Lerp(Vector3.One, new Vector3(0.72f, 0.80f, 0.93f), 0.28f * mood);

        bool snow = CurrentKind == Kind.Snow;
        StormTintSnapshot tint = CurrentStormTint;
        DeriveLightningPalette(tint.Valid, tint.Linear, snow, out Vector3 peakCol, out Vector3 tailCol);
        s.FlashTailColor = tailCol;

        if (!s.StrikeActive)
        {
            s.FlashIntensity = 0f;
            s.BoltIntensity = 0f;
            s.SkyFlashIntensity = 0f;
            s.AfterglowShare = 0f;
            s.FlashColor = peakCol;
            s.FlashAmbient = default;
            s.FlashDiffuse = default;
            s.FlashFog = default;
            return;
        }

        float age = s.StrikeAge;
        // Brief stepped-leader pre-glow right before the first return stroke
        float leader = age < 0.03f ? 0.14f * MathF.Sin(age / 0.03f * MathF.PI) : 0f;
        float flash = leader;
        float bolt = leader * 0.55f;
        for (int i = 0; i < s.StrokeCount; i++)
        {
            StrokeDef st = s.Strokes[i];
            if (age < st.Start) continue;
            float dt = age - st.Start;
            float rise = Math.Clamp(dt / 0.008f, 0f, 1f);
            float f = st.Peak * rise * MathF.Exp(-dt / st.FlashTau);
            float b = st.Peak * rise * MathF.Exp(-dt / st.BoltTau);
            flash = MathF.Max(flash, f);
            bolt = MathF.Max(bolt, b);
        }

        // Smooth fade to zero right at the end of duration so there is never a pop
        float tailFade = 1f - SmoothStep(s.StrikeDuration - 0.08f, s.StrikeDuration, age);
        flash *= tailFade;
        bolt *= tailFade;

        // Distance attenuation: close strikes dramatically flood the area; distant ones flash mainly the clouds/horizon
        float distAtten = 1f / (1f + MathF.Pow(MathF.Max(s.StrikeDistance - 35f, 0f) / 85f, 1.45f));
        float sheetWorldScale = s.StrikeIsSheet ? 0.58f : 1.0f;
        float flashDial = StormFlash.V;

        // Color temperature shifts from incandescent peak hue to rich saturated tail hue during cooling afterglow
        float coolT = 1f - Math.Clamp(flash * 1.25f, 0f, 1f);
        s.FlashColor = Vector3.Lerp(peakCol, tailCol, coolT);
        s.AfterglowShare = coolT;

        float worldFlash = flash * distAtten * sheetWorldScale * flashDial;
        s.FlashIntensity = worldFlash;
        s.BoltIntensity = bolt * (0.35f + 0.65f * MathF.Min(flashDial, 1.5f));
        s.SkyFlashIntensity = flash * (s.StrikeIsSheet ? 1.15f : 1.0f) * (0.30f + 0.70f * distAtten) * MathF.Min(flashDial, 1.6f);

        // Linear HDR additions for CxPass & fog: strong enough to transform night scenes without flat white clipping
        s.FlashAmbient = s.FlashColor * (worldFlash * 0.52f);
        s.FlashDiffuse = s.FlashColor * (worldFlash * 1.35f);
        s.FlashFog = s.FlashColor * (worldFlash * 0.38f);
    }

    private static void ClearFlashOutputs(StormState s)
    {
        s.FlashIntensity = 0f;
        s.BoltIntensity = 0f;
        s.SkyFlashIntensity = 0f;
        s.AfterglowShare = 0f;
        s.FlashAmbient = default;
        s.FlashDiffuse = default;
        s.FlashFog = default;
        s.SunDim = 1f;
        s.AmbientTint = Vector3.One;
        s.FogTint = Vector3.One;
        s.SegCount = 0;
    }

    // ---- 3D Fractal Lightning Tree Generator (zero allocation) -------------------------------------------

    private static void BuildForkedBolt(StormState s, Vector3 top, Vector3 bottom, float dist)
    {
        float trunkLen = Vector3.Distance(top, bottom);
        float baseWidth = MathF.Max(0.28f, dist * 0.0044f);
        SubdividePolyline(s, s.ScratchPts, TrunkLevels, top, bottom, trunkLen * 0.17f);

        int trunkCount = 1 << TrunkLevels;
        for (int i = 0; i < trunkCount; i++)
        {
            float t0 = i / (float)trunkCount;
            float t1 = (i + 1) / (float)trunkCount;
            float w0 = baseWidth * (1.10f - 0.35f * t0);
            float w1 = baseWidth * (1.10f - 0.35f * t1);
            AppendSeg(s, s.ScratchPts[i], w0, s.ScratchPts[i + 1], w1, 1.0f, 0f, t0, NextFloat(s));
        }

        // Primary branches forking off upper & middle trunk nodes
        int branches = 5 + (int)(NextFloat(s) * 4f);
        for (int b = 0; b < branches; b++)
        {
            int node = 3 + (int)(NextFloat(s) * (trunkCount - 9));
            Vector3 start = s.ScratchPts[node];
            float frac = node / (float)trunkCount;
            float len = trunkLen * (0.24f + NextFloat(s) * 0.24f) * (1.05f - 0.45f * frac);
            float az = NextFloat(s) * MathF.Tau;
            float down = -(0.58f + NextFloat(s) * 0.30f);
            float horiz = MathF.Sqrt(MathF.Max(1f - down * down, 0.05f));
            Vector3 dir = new(MathF.Cos(az) * horiz, MathF.Sin(az) * horiz, down);
            Vector3 end = start + dir * len;
            SubdividePolyline(s, s.BranchPts, BranchLevels, start, end, len * 0.22f);

            int bCount = 1 << BranchLevels;
            float bWidth = baseWidth * (0.48f + NextFloat(s) * 0.16f);
            float bBright = 0.62f + NextFloat(s) * 0.26f;
            for (int i = 0; i < bCount; i++)
            {
                float u0 = i / (float)bCount;
                float u1 = (i + 1) / (float)bCount;
                AppendSeg(s, s.BranchPts[i], bWidth * (1f - 0.68f * u0),
                          s.BranchPts[i + 1], bWidth * (1f - 0.68f * u1),
                          bBright * (1f - 0.62f * u0), 1f, u0, NextFloat(s));
            }

            // Secondary twigs off this primary branch
            int twigs = 1 + (NextFloat(s) < 0.55f ? 1 : 0);
            for (int tw = 0; tw < twigs; tw++)
            {
                int bNode = 1 + (int)(NextFloat(s) * (bCount - 3));
                Vector3 tStart = s.BranchPts[bNode];
                float tLen = len * (0.28f + NextFloat(s) * 0.25f);
                float tAz = az + (NextFloat(s) < 0.5f ? -1f : 1f) * (0.45f + NextFloat(s) * 0.65f);
                float tDown = -(0.45f + NextFloat(s) * 0.40f);
                float tHoriz = MathF.Sqrt(MathF.Max(1f - tDown * tDown, 0.05f));
                Vector3 tEnd = tStart + new Vector3(MathF.Cos(tAz) * tHoriz, MathF.Sin(tAz) * tHoriz, tDown) * tLen;
                SubdividePolyline(s, s.TwigPts, TwigLevels, tStart, tEnd, tLen * 0.24f);

                int tCount = 1 << TwigLevels;
                float tWidth = bWidth * 0.45f;
                for (int i = 0; i < tCount; i++)
                {
                    float v0 = i / (float)tCount;
                    float v1 = (i + 1) / (float)tCount;
                    AppendSeg(s, s.TwigPts[i], tWidth * (1f - 0.72f * v0),
                              s.TwigPts[i + 1], tWidth * (1f - 0.72f * v1),
                              0.44f * (1f - 0.65f * v0), 2f, v0, NextFloat(s));
                }
            }
        }
    }

    private static void BuildCloudCrawler(StormState s, Vector3 p0, Vector3 p1, float dist)
    {
        float len = Vector3.Distance(p0, p1);
        float baseWidth = MathF.Max(0.24f, dist * 0.0038f);
        SubdividePolyline(s, s.ScratchPts, TrunkLevels - 1, p0, p1, len * 0.20f);
        int count = 1 << (TrunkLevels - 1);
        for (int i = 0; i < count; i++)
        {
            float t0 = i / (float)count;
            float t1 = (i + 1) / (float)count;
            float env0 = MathF.Sin(t0 * MathF.PI);
            float env1 = MathF.Sin(t1 * MathF.PI);
            AppendSeg(s, s.ScratchPts[i], baseWidth * (0.35f + 0.65f * env0),
                      s.ScratchPts[i + 1], baseWidth * (0.35f + 0.65f * env1),
                      0.55f * (0.35f + 0.65f * env0), 1f, t0, NextFloat(s));
        }

        int branches = 3 + (int)(NextFloat(s) * 3f);
        for (int b = 0; b < branches; b++)
        {
            int node = 2 + (int)(NextFloat(s) * (count - 4));
            Vector3 start = s.ScratchPts[node];
            float az = NextFloat(s) * MathF.Tau;
            float bLen = len * (0.18f + NextFloat(s) * 0.20f);
            Vector3 end = start + new Vector3(MathF.Cos(az) * bLen, MathF.Sin(az) * bLen, (NextFloat(s) - 0.65f) * bLen * 0.35f);
            SubdividePolyline(s, s.BranchPts, BranchLevels - 1, start, end, bLen * 0.24f);
            int bCount = 1 << (BranchLevels - 1);
            for (int i = 0; i < bCount; i++)
            {
                float u0 = i / (float)bCount;
                float u1 = (i + 1) / (float)bCount;
                AppendSeg(s, s.BranchPts[i], baseWidth * 0.42f * (1f - 0.7f * u0),
                          s.BranchPts[i + 1], baseWidth * 0.42f * (1f - 0.7f * u1),
                          0.36f * (1f - 0.7f * u0), 2f, u0, NextFloat(s));
            }
        }
    }

    private static void SubdividePolyline(StormState s, Vector3[] pts, int levels, Vector3 a, Vector3 b, float disp)
    {
        int n = 1 << levels;
        pts[0] = a;
        pts[n] = b;
        Vector3 axis = b - a;
        float alen = axis.Length();
        axis = alen > 1e-4f ? axis / alen : Vector3.UnitZ;
        Vector3 refUp = MathF.Abs(axis.Z) < 0.92f ? Vector3.UnitZ : Vector3.UnitX;
        Vector3 sideA = Vector3.Normalize(Vector3.Cross(axis, refUp));
        Vector3 sideB = Vector3.Cross(axis, sideA);

        float amp = disp;
        for (int step = n; step >= 2; step >>= 1)
        {
            int half = step >> 1;
            for (int i = 0; i < n; i += step)
            {
                Vector3 mid = (pts[i] + pts[i + step]) * 0.5f;
                float rx = (NextFloat(s) - 0.5f) * 2f;
                float ry = (NextFloat(s) - 0.5f) * 2f;
                float rz = (NextFloat(s) - 0.5f) * 0.35f;
                pts[i + half] = mid + sideA * (rx * amp) + sideB * (ry * amp) + axis * (rz * amp);
            }
            amp *= 0.54f;
        }
    }

    private static void AppendSeg(StormState s, Vector3 a, float wa, Vector3 b, float wb, float bright, float order, float along, float seed)
    {
        if (s.SegCount >= MaxStormSegs) return;
        s.Segs[s.SegCount++] = new StormSegRec
        {
            PosWidthA = new Vector4(a, wa),
            PosWidthB = new Vector4(b, wb),
            Meta = new Vector4(bright, order, along, seed),
        };
    }

    private static uint NextU32(StormState s)
    {
        uint x = s.Rng;
        if (x == 0) x = 0x9E3779B9u;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        s.Rng = x;
        return x;
    }

    private static float NextFloat(StormState s) => (NextU32(s) & 0xFFFFFFu) * (1f / 16777216f);

    private static float SmoothStep(float e0, float e1, float x)
    {
        float t = Math.Clamp((x - e0) / MathF.Max(e1 - e0, 1e-5f), 0f, 1f);
        return t * t * (3f - 2f * t);
    }

    private static string StormStats()
    {
        if (!StormEnabled.V) return "";
        float strength = Volatile.Read(ref _storm.Strength);
        int strikes = Volatile.Read(ref _storm.StrikesTotal);
        if (strength <= 0.001f && strikes <= 0) return "";
        float gust = Volatile.Read(ref _storm.SquallGust);
        StormTintSnapshot tint = CurrentStormTint;
        return $", storm {strength * 100f:F0}% (chance {EffectiveStormChance}%, gust {gust * 100f:F0}%, {strikes} strikes{(tint.Valid ? $", colour {tint.Source}" : "")})";
    }

    /// <summary>Off-device verification of thunderstorm simulation, fractal bolt tree geometry, multi-stroke return
    /// envelope, distance-delayed thunder scheduling, and storm shader contracts. Oracle: hand-written physical
    /// bounds, zero-state invariants, and embedded GLSL text.</summary>
    private static void StormSelfCheck(Checker check)
    {
        var st = new StormState { Rng = 0x12345678u };
        bool prevEn = Enabled.V, prevStorm = StormEnabled.V, prevBolts = StormBolts.V, prevThunder = StormThunder.V;
        bool prevInterior = FrameInputs.Interior, prevAwait = _arr.AwaitingPlacement;
        byte prevChance = FrameInputs.ChanceLightning, prevWind = FrameInputs.WindPower;
        Kind prevKind = CurrentKind;
        float prevDens = Density, prevFlash = StormFlash.V, prevMood = StormMood.V;
        int prevOverride = StormChance.V;
        string prevColor = StormColor.V;
        StormTintSnapshot prevPublished = CurrentStormTint;

        try
        {
            Enabled.V = true; StormEnabled.V = true; StormBolts.V = true; StormThunder.V = true;
            StormFlash.V = 1f; StormMood.V = 1f; StormChance.V = 0;
            StormColor.V = "auto";
            Volatile.Write(ref _stormColor.Published, DefaultStormTint);
            FrameInputs.Interior = false;
            FrameInputs.ChanceLightning = 0;
            FrameInputs.WindPower = 1;
            _arr.AwaitingPlacement = false;
            CurrentKind = Kind.Rain; Density = 1f;

            StepStorm(st, 0.5f, new Vector3(0f, 0f, 5f), Vector3.UnitY, Vector3.Zero, new Vector2(1f, 0f), 1000);
            check.Expect(st.Strength == 0f && !st.StrikeActive && st.SunDim == 1f,
                "rain in an area with 0% lightning chance stays a calm rain, not a storm");

            FrameInputs.ChanceLightning = 80;
            for (int i = 0; i < 60; i++)
                StepStorm(st, 0.1f, new Vector3(0f, 0f, 5f), Vector3.UnitY, Vector3.Zero, new Vector2(1f, 0f), 1000 + i * 100);
            check.Expect(st.Strength > 0.5f && st.SunDim < 0.9f && st.AmbientTint.X < st.AmbientTint.Z,
                $"rain with ChanceLightning=80 ramps into a brooding storm (strength {st.Strength:F2}, sunDim {st.SunDim:F2})");

            // WindPower scales storm squall push
            FrameInputs.WindPower = 0;
            StepStorm(st, 0.01f, new Vector3(0f, 0f, 5f), Vector3.UnitY, Vector3.Zero, new Vector2(1f, 0f), 8000);
            float calmPush = st.SquallWindOffset.Length();
            FrameInputs.WindPower = 2;
            StepStorm(st, 0.01f, new Vector3(0f, 0f, 5f), Vector3.UnitY, Vector3.Zero, new Vector2(1f, 0f), 8100);
            float strongPush = st.SquallWindOffset.Length();
            check.Expect(strongPush > calmPush * 1.8f,
                $"WindPower=2 produces stronger squall gusts than WindPower=0 ({strongPush:F2} vs {calmPush:F2})");

            // Fresh state for deterministic single-strike verification
            var strikeSt = new StormState { Rng = 0x12345678u, Strength = 1f };
            long t0 = Stopwatch.Frequency * 10;
            TriggerStrike(strikeSt, new Vector3(10f, 10f, 6f), new Vector3(0f, 1f, 0f), new Vector3(10f, 10f, 0f), new Vector2(2f, 0f), t0, forceBolt: true);
            check.Expect(strikeSt.StrikeActive && !strikeSt.StrikeIsSheet && strikeSt.SegCount >= (1 << TrunkLevels) + 20 && strikeSt.SegCount <= MaxStormSegs,
                $"cloud-to-ground bolt generates main trunk + branches ({strikeSt.SegCount} segments)");
            check.Expect(strikeSt.StrokeCount >= 2 && strikeSt.StrokeCount <= MaxStrokes && strikeSt.ThunderCount == 1,
                $"bolt schedules multi-stroke flicker ({strikeSt.StrokeCount} strokes) and delayed thunder ({strikeSt.ThunderCount} queued)");
            check.Expect(strikeSt.Thunders[0].DueTicks > t0, "thunder audio is delayed behind the lightning flash");

            // Deferred reset via ResetGen clears render-thread state on next sync
            Interlocked.Increment(ref strikeSt.ResetGen);
            SyncStormReset(strikeSt);
            check.Expect(strikeSt.Strength == 0f && !strikeSt.StrikeActive && strikeSt.SegCount == 0,
                "deferred area reset clears render-thread storm state cleanly on next sync");

            // Re-trigger for peak/tail evaluation
            strikeSt.Strength = 1f;
            TriggerStrike(strikeSt, new Vector3(10f, 10f, 6f), new Vector3(0f, 1f, 0f), new Vector3(10f, 10f, 0f), new Vector2(2f, 0f), t0, forceBolt: true);
            strikeSt.StrikeAge = strikeSt.Strokes[0].Start + 0.008f;
            EvaluateLighting(strikeSt);
            float peakFlash = strikeSt.FlashIntensity, peakBolt = strikeSt.BoltIntensity;
            Vector3 peakDiffuse = strikeSt.FlashDiffuse;
            check.Expect(peakFlash > 0.15f && peakBolt > 0.5f && peakDiffuse.Z >= peakDiffuse.X,
                $"return-stroke peak produces bright cool-blue world illumination (flash {peakFlash:F2}, bolt {peakBolt:F2})");

            // Setting stormflash=0 suppresses world flash while preserving storm mood
            StormFlash.V = 0f;
            EvaluateLighting(strikeSt);
            check.Expect(strikeSt.FlashIntensity == 0f && strikeSt.FlashAmbient == Vector3.Zero && strikeSt.FlashDiffuse == Vector3.Zero,
                "weather.stormflash=0 silences world flash illumination");
            StormFlash.V = 1f;

            // Awaiting placement suppresses provisional storms during loading holds
            _arr.AwaitingPlacement = true;
            check.Expect(!Storming && !StormSkyActive,
                "pre-placement loading hold suppresses provisional thunderstorms");
            _arr.AwaitingPlacement = false;

            // Interior immediately suppresses storm
            FrameInputs.Interior = true;
            StepStorm(strikeSt, 0.1f, Vector3.Zero, Vector3.UnitY, Vector3.Zero, Vector2.Zero, t0);
            check.Expect(strikeSt.Strength == 0f && !strikeSt.StrikeActive && strikeSt.FlashIntensity == 0f && strikeSt.SunDim == 1f,
                "interior areas suppress storm mood, bolts and flashes completely");

            // Override knob allows storms in a 0% lightning area while raining
            FrameInputs.Interior = false; FrameInputs.ChanceLightning = 0; StormChance.V = 60;
            check.Expect(Storming && EffectiveStormChance == 60,
                "weather.stormchance overrides area lightning chance while precipitating");

            // StormMood == 0 between strikes disables sky cloud pass
            StormState prevGlobal = _storm;
            try
            {
                _storm = new StormState { Strength = 0.8f, SkyFlashIntensity = 0f };
                StormMood.V = 0f;
                check.Expect(!StormSkyActive && !StormAerialActive,
                    "weather.stormmood=0 between strikes skips the storm sky pass completely");
            }
            finally { _storm = prevGlobal; StormMood.V = 1f; }

            // Shader contract checks (independent oracle: embedded GLSL source)
            string bv = ShaderSource.Get(ShdStormVs + ".glsl");
            string bf = ShaderSource.Get(ShdStormFs + ".glsl");
            string sf = ShaderSource.Get(ShdStormSkyFs + ".glsl");
            check.Expect(bv.Contains("CxStormSegs") && bv.Contains("binding = 14"),
                "storm bolt vertex shader reads CxStormSegs on SSBO slot 14");
            check.Expect(ShaderContract.LinearSafe(bf) && ShaderContract.LinearSafe(sf)
                      && bf.Contains("fragReact") && sf.Contains("fragReact"),
                "storm bolt and storm sky fragment shaders stay linear and write reactive mask");
            StormColorSelfCheck(check);
        }
        finally
        {
            Enabled.V = prevEn; StormEnabled.V = prevStorm; StormBolts.V = prevBolts; StormThunder.V = prevThunder;
            FrameInputs.Interior = prevInterior; FrameInputs.ChanceLightning = prevChance; FrameInputs.WindPower = prevWind;
            _arr.AwaitingPlacement = prevAwait;
            CurrentKind = prevKind; Density = prevDens; StormFlash.V = prevFlash; StormMood.V = prevMood;
            StormChance.V = prevOverride;
            StormColor.V = prevColor;
            Volatile.Write(ref _stormColor.Published, prevPublished);
        }
    }
}
