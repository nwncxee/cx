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

/// <summary>Atmospheric thunderstorms: brooding storm mood, rolling storm anvil clouds, multi-stroke cloud-to-ground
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

        // The sky engine's side of the frame (Weather.StormSky.cs): what it said, and where the strike is in its sky
        public RustSkyStormOut Sky;
        public float StrikePower = 1f;
        public float SkyAzimuth, SkyDistKm, SkyHeightKm, SkySpreadKm, SkyHaze = 1f;
        public byte SkyKind;
    }

    private static StormState _storm = new();

    private static void DeclareStormKnobs(
        out Knob<bool> enabled, out Knob<float> flash, out Knob<bool> bolts,
        out Knob<float> mood, out Knob<bool> thunder, out Knob<int> chance)
    {
        G.Section("Thunderstorms");
        enabled = G.Toggle("storm", "Thunderstorms", true,
                           help: "Adds forked lightning, flashing storm clouds, darkened skies, and distance-delayed thunder in stormy areas.").AllowServer();
        mood = G.Slider("stormmood", "Storm sky & mood", 0f, 1f, 0.05f, 1f, tier: Tier.Advanced,
                        help: "Darkens the atmosphere and rolls heavy storm clouds overhead during thunderstorms. 0 keeps regular rain lighting. Under the CX sky engine its own clouds are the storm's, and this darkens only the world's light.").AllowServer();
        bolts = G.Toggle("stormbolts", "Lightning bolts", true, Tier.Advanced,
                         help: "Draws branching 3D lightning bolts flashing down from storm clouds toward the horizon.").AllowServer();
        flash = G.Slider("stormflash", "Lightning flash brightness", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                         help: "How brightly lightning illuminates the sky, fog, rain, and world. Lower or set to 0 for gentler flashes.").AllowServer();
        thunder = G.Toggle("stormthunder", "Thunder audio", true, Tier.Advanced,
                           help: "Plays thunder cracks and distant rumbles delayed naturally by how far away each lightning strike hit.").AllowServer();
        chance = G.Slider("stormchance", "Storm chance override", 0, 100, 5, 0, "%", Tier.ChatOnly,
                          help: "Override the area's lightning chance (0 = use the area's own setting). Useful for testing thunderstorms in any raining or snowing area. Under the CX sky engine a storm the server sets strikes too, and the look scales the rate.").AllowServer();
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
        if (s.ThunderFn == null || !StormThunder.V)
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
        s.StrikeActive = false;
        s.StrikeAge = 0f;
        s.StrikeDuration = 0f;
        ClearFlashOutputs(s);
        s.NextCheckSec = 2.5f + NextFloat(s) * 3.0f;
    }

    /// <summary>Effective lightning chance (0..100) for the current area: override knob if non-zero, else area's own.</summary>
    internal static int EffectiveStormChance
        => RustHost.P18EnvStormEffectiveChance(StormChance.V, FrameInputs.ChanceLightning);

    private static bool StormBaseActive
        => !_off && Enabled.V && StormEnabled.V && !_arr.AwaitingPlacement;

    /// <summary>True when a thunderstorm is currently active (precipitating area with lightning chance).</summary>
    internal static bool Storming
        => StormBaseActive && CurrentKind != Kind.None && Density > 0f && EffectiveStormChance > 0;

    /// <summary>Smoothed storm strength 0..1 (remains non-zero briefly while fading out after rain stops).</summary>
    internal static float StormStrength => _storm.Strength;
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
        => StormBaseActive && _storm.Sky.On == 0 && (_storm.Strength * StormMood.V > 0.002f || _storm.SkyFlashIntensity > 0.002f);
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

    /// <summary>Whether the sky engine places the strikes: kilometres off, behind everything the area draws.</summary>
    internal static bool StormUnderSky => _storm.Sky.On != 0;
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
        TickStormSky(s, now);
        StepStorm(s, dt, eye, camFwd, focus, wind, now);
        FeedStormSky(s, now);
    }

    /// <summary>Pure simulation step (split out so self-checks can drive deterministic ticks without wall clock).</summary>
    internal static void StepStorm(StormState s, float dt, Vector3 eye, Vector3 camFwd, Vector3 focus, Vector2 wind, long nowTicks)
    {
        SyncStormReset(s);
        bool sky = s.Sky.On != 0;
        int chance = sky ? s.Sky.Chance : EffectiveStormChance;
        bool active = Storming || (sky && StormBaseActive && chance > 0);
        if (!StormBaseActive)
        {
            s.Strength = 0f;
            s.StrikeActive = false;
            ClearFlashOutputs(s);
            return;
        }

        float safeDt = float.IsFinite(dt) && dt > 0f ? dt : 0f;
        s.Clock += safeDt;
        s.Strength = RustHost.P18EnvStormStepStrength(
            s.Strength, active, Density, chance, safeDt, (_wet >= 0.95f || _snow >= 0.95f) && Arrive.V);

        // A strike asked for (sky.flash, /sky flash, photo mode): now, whatever the chance
        if (s.Sky.Request != 0)
            TriggerStrike(s, eye, camFwd, focus, wind, nowTicks, forceBolt: false, want: s.Sky.Request - 1,
                          azimuthDeg: s.Sky.ReqAzimuth, power: s.Sky.ReqPower, thunder: s.Sky.ReqThunder != 0);

        // Lightning scheduling while actively storming (not while photo mode holds a strike)
        if (active && safeDt > 0f && s.Sky.Hold == 0)
        {
            s.NextCheckSec -= safeDt;
            if (s.NextCheckSec <= 0f)
            {
                float pace = Math.Clamp(1.0f - 0.25f * (chance / 100f), 0.72f, 1.0f);
                s.NextCheckSec = (4.2f + NextFloat(s) * 4.8f) * pace;
                if (!s.StrikeActive && NextFloat(s) * 100f < chance)
                    TriggerStrike(s, eye, camFwd, focus, wind, nowTicks, forceBolt: false);
            }
        }

        // Advance active lightning strike envelope
        if (s.StrikeActive && s.Sky.Hold != 0)
            s.StrikeAge = s.Strokes[0].Start + 0.012f;
        else if (s.StrikeActive)
        {
            s.StrikeAge += safeDt;
            if (s.StrikeAge >= s.StrikeDuration)
            {
                s.StrikeActive = false;
                s.SegCount = 0;
            }
        }

        EvaluateLighting(s);
        SkyAfterLighting(s);
    }

    /// <summary>Spawns a procedural lightning strike (cloud-to-ground forked bolt or intra-cloud sheet flash)
    /// and queues its physically delayed thunder audio.</summary>
    /// <remarks>Under the sky engine (Weather.StormSky.cs) the strike goes where the engine has cloud. <paramref name="want"/>
    /// 1 asks for a bolt, 2 a sheet; <paramref name="azimuthDeg"/> a bearing (NaN: the storm's choice);
    /// <paramref name="thunder"/> false keeps it silent.</remarks>
    internal static void TriggerStrike(StormState s, Vector3 eye, Vector3 camFwd, Vector3 focus, Vector2 wind, long nowTicks, bool forceBolt,
                                       int want = 0, float azimuthDeg = float.NaN, float power = 1f, bool thunder = true)
    {
        bool sky = s.Sky.On != 0;
        s.StrikePower = float.IsFinite(power) ? Math.Clamp(power, 0f, 4f) : 1f;
        s.StrikeActive = true;
        s.StrikeAge = 0f;
        s.StrikeSeed = NextU32(s);
        Interlocked.Increment(ref s.StrikesTotal);

        bool wantBolt = forceBolt || want == 1 || (want != 2 && StormBolts.V && NextFloat(s) < (sky ? s.Sky.Bolts : 0.54f));
        s.StrikeIsSheet = !wantBolt;

        // Horizontal direction: bias toward the camera's forward hemisphere so players actually witness bolts & clouds lighting up
        Vector2 fwd2 = new(camFwd.X, camFwd.Y);
        float baseYaw = fwd2.LengthSquared() > 1e-4f ? MathF.Atan2(fwd2.Y, fwd2.X) : NextFloat(s) * MathF.Tau;
        // a strike asked for (sky.flash, photo mode's Strike) under the sky engine is always in view
        bool asked = sky && s.Sky.Request != 0;
        bool inFront = asked || NextFloat(s) < (wantBolt ? 0.68f : 0.78f);
        float yawOffset = inFront ? (NextFloat(s) - 0.5f) * (asked ? 0.8f : 2.15f) : (NextFloat(s) - 0.5f) * MathF.Tau;
        float yaw = float.IsFinite(azimuthDeg) ? (90f - azimuthDeg) * (MathF.PI / 180f) : baseYaw + yawOffset;
        float dist, cloudHeight;
        bool inCloud = true;
        if (sky)
        {
            inCloud = PlaceSkyStrike(s, eye, ref yaw, wantBolt, nowTicks, out dist, out cloudHeight);
            wantBolt &= inCloud;
            s.StrikeIsSheet = !wantBolt;
        }
        else
        {
            dist = wantBolt
                ? (NextFloat(s) < 0.48f ? 42f + NextFloat(s) * 44f : 86f + NextFloat(s) * 84f)
                : 65f + NextFloat(s) * 95f;
            cloudHeight = wantBolt
                ? MathF.Max(52f, dist * (0.48f + NextFloat(s) * 0.24f))
                : MathF.Max(46f, dist * (0.44f + NextFloat(s) * 0.42f));
        }
        Vector2 horiz = new(MathF.Cos(yaw), MathF.Sin(yaw));
        s.StrikeDistance = dist;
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
        else if (inCloud && StormBolts.V && NextFloat(s) < 0.42f)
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
        bool heard = sky ? inCloud && thunder && (asked || NextFloat(s) < s.Sky.Thunder) : thunder;
        if (StormThunder.V && heard && nowTicks > 0)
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
        StormTintSnapshot tint = CurrentStormTint;
        int sc = Math.Clamp(s.StrokeCount, 0, MaxStrokes);
        Span<RustP18StormStrokeDef> strokes = stackalloc RustP18StormStrokeDef[MaxStrokes];
        for (int i = 0; i < sc; i++)
        {
            StrokeDef st = s.Strokes[i];
            strokes[i] = new RustP18StormStrokeDef
            {
                Start = st.Start, Peak = st.Peak, FlashTau = st.FlashTau, BoltTau = st.BoltTau,
            };
        }
        RustP18StormEvalIn evIn = new()
        {
            Strength = s.Strength,
            StormMood = StormMood.V,
            StormFlash = StormFlash.V,
            StrikeAge = s.StrikeAge,
            StrikeDuration = s.StrikeDuration,
            StrikeDistance = s.StrikeDistance,
            TintLinear = tint.Linear,
            StrikeActive = s.StrikeActive ? (byte)1 : (byte)0,
            StrikeIsSheet = s.StrikeIsSheet ? (byte)1 : (byte)0,
            IsSnow = CurrentKind == Kind.Snow ? (byte)1 : (byte)0,
            HasTint = tint.Valid ? (byte)1 : (byte)0,
        };
        RustP18StormEvalOut res = RustHost.P18EnvStormEvaluateLighting(in evIn, strokes[..sc]);
        s.SunDim = res.SunDim;
        s.AmbientTint = res.AmbientTint;
        s.FogTint = res.FogTint;
        s.FlashColor = res.FlashColor;
        s.FlashTailColor = res.FlashTailColor;
        s.FlashIntensity = res.FlashIntensity;
        s.BoltIntensity = res.BoltIntensity;
        s.SkyFlashIntensity = res.SkyFlashIntensity;
        s.AfterglowShare = res.AfterglowShare;
        s.FlashAmbient = res.FlashAmbient;
        s.FlashDiffuse = res.FlashDiffuse;
        s.FlashFog = res.FlashFog;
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
        => s.SegCount = RustHost.P18EnvStormBuildForkedBolt(
            ref s.Rng, top, bottom, dist, MemoryMarshal.Cast<StormSegRec, RustP18StormSegRec>(s.Segs.AsSpan()));

    private static void BuildCloudCrawler(StormState s, Vector3 p0, Vector3 p1, float dist)
        => s.SegCount = RustHost.P18EnvStormBuildCloudCrawler(
            ref s.Rng, p0, p1, dist, MemoryMarshal.Cast<StormSegRec, RustP18StormSegRec>(s.Segs.AsSpan()));

    private static uint NextU32(StormState s)
    {
        uint x = RustHost.P18EnvStormNextU32(s.Rng);
        s.Rng = x;
        return x;
    }

    private static float NextFloat(StormState s) => (NextU32(s) & 0xFFFFFFu) * (1f / 16777216f);

    private static float SmoothStep(float e0, float e1, float x) => RustHost.P18EnvStormSmoothStep(e0, e1, x);

    private static string StormStats()
    {
        if (!StormEnabled.V) return "";
        float strength = Volatile.Read(ref _storm.Strength);
        int strikes = Volatile.Read(ref _storm.StrikesTotal);
        if (strength <= 0.001f && strikes <= 0) return "";
        StormTintSnapshot tint = CurrentStormTint;
        return $", storm {strength * 100f:F0}% (chance {EffectiveStormChance}%, {strikes} strikes{(tint.Valid ? $", colour {tint.Source}" : "")})";
    }

    /// <summary>Off-device verification of thunderstorm simulation, fractal bolt tree geometry, multi-stroke return
    /// envelope, distance-delayed thunder scheduling, and storm shader contracts. Oracle: hand-written physical
    /// bounds, zero-state invariants, and embedded GLSL text.</summary>
    private static void StormSelfCheck(Checker check)
    {
        var st = new StormState { Rng = 0x12345678u };
        bool prevEn = Enabled.V, prevStorm = StormEnabled.V, prevBolts = StormBolts.V, prevThunder = StormThunder.V;
        bool prevInterior = FrameInputs.Interior, prevAwait = _arr.AwaitingPlacement;
        byte prevChance = FrameInputs.ChanceLightning;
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

            // Interior-flagged areas match vanilla: active rain with lightning chance still storms, while a dry interior stays calm
            FrameInputs.Interior = true;
            check.Expect(Storming, "interior-flagged area receiving rain with lightning chance storms like vanilla");
            var dryIntSt = new StormState { Rng = 0x12345678u };
            CurrentKind = Kind.None; Density = 0f;
            StepStorm(dryIntSt, 0.1f, Vector3.Zero, Vector3.UnitY, Vector3.Zero, Vector2.Zero, t0);
            check.Expect(!Storming && dryIntSt.Strength == 0f && !dryIntSt.StrikeActive && dryIntSt.FlashIntensity == 0f && dryIntSt.SunDim == 1f,
                "dry interior areas stay calm with no storm mood, bolts or flashes");
            CurrentKind = Kind.Rain; Density = 1f;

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
            StormSkySelfCheck(check);
        }
        finally
        {
            Enabled.V = prevEn; StormEnabled.V = prevStorm; StormBolts.V = prevBolts; StormThunder.V = prevThunder;
            FrameInputs.Interior = prevInterior; FrameInputs.ChanceLightning = prevChance;
            _arr.AwaitingPlacement = prevAwait;
            CurrentKind = prevKind; Density = prevDens; StormFlash.V = prevFlash; StormMood.V = prevMood;
            StormChance.V = prevOverride;
            StormColor.V = prevColor;
            Volatile.Write(ref _stormColor.Published, prevPublished);
        }
    }
}
