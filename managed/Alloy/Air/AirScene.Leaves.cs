using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The leaves a forest's trunks shed about the player: each is loosed from a crown, tumbles down with the air's
/// drift, races with a live front and is gone once it reaches the floor.</summary>
internal static partial class AirScene
{
    /// <summary>The trunks a forest seats at most, the leaves aloft at once at most, and the records <see cref="PackLeaves"/> writes at most.</summary>
    internal const int MaxTrunks = 4096, MaxLeaves = 256, LeavesPacked = MaxLeaves + 1, MaxSkitter = 64;

    /// <summary>How near the player's feet a trunk sheds, metres, and how far the feet move before the near trunks are counted again.</summary>
    private const float LeafReach = 16f, NearMove = 2f;

    /// <summary>Leaves loosed a second in calm air, and how many times more for each metre a second of wind.</summary>
    private const float LeafRate = 0.4f, LeafPerSpeed = 4.5f;

    /// <summary>How far from its trunk a crown looses a leaf, metres, and the lowest and highest it looses one over the floor.</summary>
    private const float LeafCrown = 2f, LeafLow = 3f, LeafHigh = 6f;

    /// <summary>How fast a leaf falls, metres a second, the share of the air's drift it takes, and how fast it sways as it tumbles.</summary>
    private const float LeafFall = 0.8f, LeafShare = 1f, LeafSway = 0.4f;

    /// <summary>Turns the leaves' draws from the motes' and the pollen's.</summary>
    private const uint LeafSalt = 0x27D4EB2Fu; // not-an-offset: a hash salt

    /// <summary>Does the area's look shed leaves, with the leaves toggle on?</summary>
    private static bool Falls(AirSceneState s) => Air.Leaves.V && (s.Look.Layers(s.Night) & AirLayer.Leaves) != 0;

    /// <summary>Seat a trunk at <paramref name="at"/> among <paramref name="l"/>'s; past <see cref="MaxTrunks"/> one sheds none.</summary>
    private static void AddTrunk(AirLeaves l, Vector2 at)
    {
        if (l.Trunks == MaxTrunks) return;
        l.TrunkAt[l.Trunks++] = at;
        l.NearAt = new Vector2(float.NaN);
    }

    /// <summary>Count again the trunks within <see cref="LeafReach"/> of <paramref name="feet"/>.</summary>
    private static void Gather(AirLeaves l, Vector2 feet)
    {
        l.NearAt = feet;
        l.NearCount = 0;
        for (int t = 0; t < l.Trunks; t++)
            if (Vector2.DistanceSquared(l.TrunkAt[t], feet) <= LeafReach * LeafReach) l.Near[l.NearCount++] = t;
    }

    /// <summary>Loose the leaves due by <paramref name="dt"/>, more in a stronger wind, and move every leaf aloft on: its
    /// sway, the air's drift and a live front's rush, falling; a leaf at the floor is gone. Hot: allocates nothing.</summary>
    private static void StepLeaves(AirSceneState s, float dt)
    {
        AirLeaves l = s.Leaves;
        if (l.Trunks == 0 || !Falls(s))
        {
            if (l.SkitterAny) { Array.Clear(l.SkitterLive); l.SkitterAny = false; l.SkitterDue = 0f; }
            return;
        }
        l.Clock += dt;
        GroundMist.Corner(out _, out _, out Vector2 feet);
        if (!(Vector2.Distance(feet, l.NearAt) <= NearMove)) Gather(l, feet);
        int loosed = RustHost.P18SceneAirLeafAdvance(ref l.Due, dt, s.Speed);
        for (int k = 0; k < loosed; k++) Loose(s, l);
        AirFront f = s.Front;
        Vector3 air = new(s.Drift * LeafShare + (f.Live ? f.Dir * (RacePerSpeed * f.Strength) : Vector2.Zero), -LeafFall);
        float follow = 1f - MathF.Exp(-dt / (f.Live ? RaceTau : FollowTau)), fade = MathF.Exp(-dt / KickTau);
        AirWindWave ww = s.Wave;
        float waveAmp = ww.Amp;
        bool waveOn = waveAmp > 0f;
        Vector2 waveStep = ww.Dir * WaveFreq, waveDir = ww.Dir;
        float wavePhase = ww.Phase;
        float twoClock = 2f * l.Clock, spinBase = 1f + 0.8f * s.Speed;
        float yawDt = 2.2f * dt, pitchDt = 1.9f * dt, rollDt = 2.6f * dt;
        for (int i = 0; i < MaxLeaves; i++)
        {
            if (l.Dark[i]) continue;
            Vector3 p = l.Pos[i];
            Vector3 w = l.Rate[i] * twoClock + l.Phase[i];
            float surge = waveOn ? WaveSurgeAt(waveAmp, waveStep, wavePhase, p.X, p.Y) : 0f;
            Vector3 sway = LeafSway * new Vector3(MathF.Sin(w.X), MathF.Sin(w.Y), 0.5f * MathF.Sin(w.Z));
            Vector3 drive = waveOn
                ? air + new Vector3(waveDir * (surge * 0.90f), surge * 0.22f) + sway
                : air + sway;
            Float(l, i, drive, follow, fade, dt);
            float spin = spinBase + 1.5f * surge;
            l.Yaw[i] += l.Rate[i].X * spin * yawDt;
            l.Pitch[i] += l.Rate[i].Y * spin * pitchDt;
            l.Roll[i] += l.Rate[i].Z * spin * rollDt;
            Vector3 moved = l.Pos[i];
            int c = Column(s, moved.X, moved.Y);
            if (c < 0 || moved.Z <= s.Floor[c]) l.Dark[i] = true;
        }
        StepSkitter(s, l, feet, dt);
    }

    /// <summary>Advance visual-only ground-skittering fallen leaves in outdoors wind; excluded from <see cref="Particles"/>.</summary>
    private static void StepSkitter(AirSceneState s, AirLeaves l, Vector2 feet, float dt)
    {
        bool active = !s.Indoors && !Air.Still && (s.Speed >= 0.45f || s.Front.Live);
        bool any = false;
        AirWindWave ww = s.Wave;
        Vector2 wdir = ww.Dir.LengthSquared() > 1e-4f ? ww.Dir : s.Dir;
        if (active && l.NearCount > 0)
        {
            float rate = 4f + 6f * s.Speed + (s.Front.Live ? 8f : 0f);
            for (l.SkitterDue = MathF.Min(l.SkitterDue + dt * rate, 4f); l.SkitterDue >= 1f; l.SkitterDue -= 1f)
            {
                int slot = l.SkitterNext;
                l.SkitterNext = (l.SkitterNext + 1) % MaxSkitter;
                if (l.SkitterLive[slot]) continue;
                uint key = ((uint)slot * 0x9E3779B1u ^ ++l.SkitterBirths * 0x85EBCA77u) ^ (LeafSalt ^ 0x51F7A3u);
                float r = 2f + 20f * MathF.Sqrt(Hash(key, 0)), a = MathF.Tau * Hash(key, 1);
                float x = feet.X + r * MathF.Cos(a), y = feet.Y + r * MathF.Sin(a);
                int c = Column(s, x, y);
                if (c < 0) continue;
                l.SkitterLive[slot] = true;
                l.SkitterPos[slot] = new Vector3(x, y, s.Floor[c] + 0.04f);
                l.SkitterVel[slot] = new Vector3(wdir * (0.9f + s.Speed * 0.8f), 0f);
                l.SkitterYaw[slot] = MathF.Tau * Hash(key, 2);
                l.SkitterPitch[slot] = (Hash(key, 3) - 0.5f) * 0.45f;
                l.SkitterAge[slot] = 0f;
                l.SkitterLife[slot] = 1.4f + 1.4f * Hash(key, 4);
                l.SkitterSeed[slot] = Hash(key, 5);
            }
        }
        else if (!l.SkitterAny)
        {
            return;
        }
        float waveAmp = ww.Amp;
        bool waveOn = waveAmp > 0f;
        Vector2 waveStep = ww.Dir * WaveFreq;
        float wavePhase = ww.Phase;
        Vector2 lat = new(-wdir.Y, wdir.X);
        float speed = s.Speed, moveBase = 0.85f + 0.85f * speed, hopRate = 5.2f + speed * 1.4f, yawStep = (3.2f + 2.4f * speed) * dt;
        for (int i = 0; i < MaxSkitter; i++)
        {
            if (!l.SkitterLive[i]) continue;
            float age = l.SkitterAge[i] + dt;
            if (age >= l.SkitterLife[i] || !active) { l.SkitterLive[i] = false; continue; }
            l.SkitterAge[i] = age;
            Vector3 p = l.SkitterPos[i];
            float surge = waveOn ? WaveSurgeAt(waveAmp, waveStep, wavePhase, p.X, p.Y) : 0f;
            float seed = l.SkitterSeed[i];
            float hop = MathF.Sin(age * hopRate + seed * 19f);
            Vector2 move = wdir * (moveBase + 1.25f * surge) + lat * (0.55f * MathF.Cos(age * 3.1f + seed * 11f));
            p.X += move.X * dt;
            p.Y += move.Y * dt;
            int c = Column(s, p.X, p.Y);
            if (c < 0 || Vector2.DistanceSquared(new Vector2(p.X, p.Y), feet) > 28f * 28f) { l.SkitterLive[i] = false; continue; }
            p.Z = s.Floor[c] + 0.03f + 0.24f * MathF.Abs(hop) * (0.4f + 0.6f * surge);
            l.SkitterPos[i] = p;
            l.SkitterVel[i] = new Vector3(move, 0f);
            l.SkitterYaw[i] += yawStep;
            l.SkitterPitch[i] = 0.25f * hop;
            any = true;
        }
        l.SkitterAny = any;
    }

    /// <summary>Loose one leaf from the crown of a trunk near the player into the next free place; none with no trunk near
    /// or every place aloft.</summary>
    private static void Loose(AirSceneState s, AirLeaves l)
    {
        if (l.NearCount == 0) return;
        for (int tries = 0; tries < MaxLeaves; tries++)
        {
            int i = l.Next;
            l.Next = (l.Next + 1) % MaxLeaves;
            if (!l.Dark[i]) continue;
            uint key = ((uint)i * 0x9E3779B1u ^ l.Births[i]++ * 0x85EBCA77u) ^ LeafSalt;
            Vector2 trunk = l.TrunkAt[l.Near[Math.Min((int)(Hash(key, 0) * l.NearCount), l.NearCount - 1)]];
            float r = LeafCrown * MathF.Sqrt(Hash(key, 1)), round = MathF.Tau * Hash(key, 2);
            Vector2 at = trunk + r * new Vector2(MathF.Cos(round), MathF.Sin(round));
            int c = Column(s, at.X, at.Y);
            if (c < 0) return;
            Afloat(l, i, key, new Vector3(at, s.Floor[c] + LeafLow + (LeafHigh - LeafLow) * Hash(key, 9)));
            l.Yaw[i] = MathF.Tau * Hash(key, 6);
            l.Pitch[i] = MathF.Tau * Hash(key, 7);
            l.Roll[i] = MathF.Tau * Hash(key, 8);
            l.ColorSeed[i] = Hash(key, 10);
            return;
        }
    }

    /// <summary>Do leaves fall this frame: the air on, in a forest with a trunk seated?</summary>
    internal static bool Falling => _s.Laid && On(_s) && Falls(_s) && _s.Leaves.Trunks > 0;

    /// <summary>Do visual ground-skittering leaves show outdoors in wind?</summary>
    internal static bool HasSkitter => _s.Laid && On(_s) && Falls(_s) && _s.Leaves.SkitterAny;

    /// <summary>Write the leaves aloft into <paramref name="into"/> as the mote stage's sky-lit build reads them: a head
    /// holding their count, then each leaf's place and how
    /// brightly it shows, fading in once loosed. Returns the records written, 0 when none fall. Hot: allocates nothing.</summary>
    internal static int PackLeaves(Span<Vector4> into)
    {
        if (!Falling || into.Length < 1) return 0;
        AirLeaves l = _s.Leaves;
        int n = 0;
        for (int i = 0; i < MaxLeaves && n + 1 < into.Length; i++)
        {
            if (l.Dark[i]) continue;
            into[++n] = new Vector4(l.Pos[i], Math.Clamp((l.Clock - l.Born[i]) / MoteFadeIn, 0f, 1f));
        }
        into[0] = new Vector4(n, 0f, 0f, 0f);
        return n + 1;
    }
}

/// <summary>One area's trunks and the leaves aloft, each leaf out of sight until a crown looses it.</summary>
internal sealed class AirLeaves : AirGrains
{
    /// <summary>Each seated trunk's place on the ground, and how many are seated.</summary>
    public readonly Vector2[] TrunkAt = new Vector2[AirScene.MaxTrunks];
    public int Trunks;

    /// <summary>The trunks near the player as last counted, where the feet stood then and how many there were.</summary>
    public readonly int[] Near = new int[AirScene.MaxTrunks];
    public Vector2 NearAt = new(float.NaN);
    public int NearCount;

    /// <summary>The leaves owed and not yet loosed, and the place the next one is looked for from.</summary>
    public float Due;
    public int Next;

    /// <summary>Per-leaf 3D tumble angles and leaf palette seed.</summary>
    public readonly float[] Yaw = new float[AirScene.MaxLeaves];
    public readonly float[] Pitch = new float[AirScene.MaxLeaves];
    public readonly float[] Roll = new float[AirScene.MaxLeaves];
    public readonly float[] ColorSeed = new float[AirScene.MaxLeaves];

    /// <summary>Visual-only ground-skittering leaves (excluded from <see cref="AirScene.Particles"/>).</summary>
    public readonly Vector3[] SkitterPos = new Vector3[AirScene.MaxSkitter];
    public readonly Vector3[] SkitterVel = new Vector3[AirScene.MaxSkitter];
    public readonly float[] SkitterYaw = new float[AirScene.MaxSkitter];
    public readonly float[] SkitterPitch = new float[AirScene.MaxSkitter];
    public readonly float[] SkitterAge = new float[AirScene.MaxSkitter];
    public readonly float[] SkitterLife = new float[AirScene.MaxSkitter];
    public readonly float[] SkitterSeed = new float[AirScene.MaxSkitter];
    public readonly bool[] SkitterLive = new bool[AirScene.MaxSkitter];
    public float SkitterDue;
    public int SkitterNext;
    public uint SkitterBirths;
    public bool SkitterAny;

    public AirLeaves() : base(AirScene.MaxLeaves) => Array.Fill(Dark, true);
}
