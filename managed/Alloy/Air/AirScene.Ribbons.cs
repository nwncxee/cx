using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>One packed trail segment of a hero curling wind ribbon for <c>cx_airribbon_v</c> (32 bytes, std430).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct AirRibbonSeg
{
    public Vector4 PosWidth;  // xyz = world point along ribbon curve, w = half-width (metres)
    public Vector4 TanAlpha;  // xyz = unit tangent vector, w = segment opacity (0..~0.12)
}

/// <summary>Pool of curling low-altitude wind ribbons that hug walkmesh slopes and deflect cleanly around walls,
/// walkers and blasts. Held on <see cref="AirSceneState"/>.</summary>
internal sealed class AirRibbons
{
    public readonly Vector3[] Points = new Vector3[AirScene.MaxRibbonSegs];
    public readonly Vector3[] HeadPos = new Vector3[AirScene.MaxRibbons];
    public readonly Vector3[] HeadVel = new Vector3[AirScene.MaxRibbons];
    public readonly float[] Age = new float[AirScene.MaxRibbons];
    public readonly float[] Life = new float[AirScene.MaxRibbons];
    public readonly float[] Seed = new float[AirScene.MaxRibbons];
    public readonly float[] Hover = new float[AirScene.MaxRibbons];
    public readonly float[] BaseWidth = new float[AirScene.MaxRibbons];
    public readonly float[] CurlSign = new float[AirScene.MaxRibbons];
    public readonly float[] DistAccum = new float[AirScene.MaxRibbons];
    public readonly bool[] Live = new bool[AirScene.MaxRibbons];
    public float Due;
    public int Next;
    public uint Births;
    public bool Any;

    public void Reset()
    {
        Array.Clear(Live);
        Due = 0f;
        Any = false;
    }
}

internal static partial class AirScene
{
    /// <summary>Shader names and fixed pool dimensions for curling wind ribbons.</summary>
    internal const string RibbonVs = "cx_airribbon_v", RibbonFs = "cx_airribbon_f";
    internal const int MaxRibbons = 28, RibbonSegs = 20, MaxRibbonSegs = MaxRibbons * RibbonSegs;

    private const float RibbonMinWind = 0.20f, RibbonSegSpacing = 0.28f, RibbonLookAhead = 1.4f, RibbonWallStep = 1.0f;
    private const uint RibbonSalt = 0xD1B54A35u; // not-an-offset: a hash salt
    private static readonly float[] RibbonWidthWeight = MakeRibbonWidthWeights();

    private static float[] MakeRibbonWidthWeights()
    {
        var w = new float[RibbonSegs];
        for (int k = 0; k < RibbonSegs; k++)
        {
            float t = (float)k / (RibbonSegs - 1);
            w[k] = 0.20f + 0.80f * MathF.Pow(MathF.Max(0f, MathF.Sin(t * MathF.PI)), 0.75f);
        }
        return w;
    }

    /// <summary>Whether hero wind ribbons draw outdoors this frame.</summary>
    internal static bool HasRibbons => _s.Laid && On(_s) && !_s.Indoors && !Air.Still && Air.Wisps.V && _s.Ribbons.Any;

    /// <summary>Advance all hero curling wind ribbons, hugging terrain slopes and steering away from walls. Hot: allocates nothing.</summary>
    private static void StepRibbons(AirSceneState s, float dt, Vector2 wind)
    {
        AirRibbons rb = s.Ribbons;
        bool active = !s.Indoors && !Air.Still && Air.Wisps.V && (s.Speed >= RibbonMinWind || s.Front.Live);
        if (!active)
        {
            rb.Reset();
            return;
        }
        int targetMax = Air.Quality.V == Air.Levels[0] ? 10 : Air.Quality.V == Air.Levels[2] ? MaxRibbons : 20;
        float strength = Math.Clamp((s.Speed - 0.15f) / 1.5f, 0.25f, 1.0f);
        if (s.Front.Live) strength = Math.Max(strength, 1.0f);
        int want = Math.Max(1, (int)MathF.Round(targetMax * strength));

        int alive = 0;
        for (int r = 0; r < MaxRibbons; r++)
            if (rb.Live[r]) alive++;

        Vector2 dir = s.Wave.Dir.LengthSquared() > 1e-4f ? s.Wave.Dir : (s.Speed > 1e-4f ? wind / s.Speed : s.Dir);
        Vector2 lat = new(-dir.Y, dir.X);
        Vector2 feet = s.Feet;

        if (alive < want)
        {
            float spawnRate = 5.5f + 8f * strength;
            for (rb.Due = MathF.Min(rb.Due + dt * spawnRate, 3f); rb.Due >= 1f && alive < want; rb.Due -= 1f)
            {
                for (int tries = 0; tries < 10; tries++)
                {
                    int slot = rb.Next;
                    rb.Next = (rb.Next + 1) % MaxRibbons;
                    if (rb.Live[slot]) continue;
                    uint key = ((uint)slot * 0x9E3779B1u ^ ++rb.Births * 0x85EBCA77u) ^ RibbonSalt;
                    float along = -20f + 38f * Hash(key, 0);
                    float side = (Hash(key, 1) - 0.5f) * 42f;
                    float sx = feet.X + dir.X * along + lat.X * side;
                    float sy = feet.Y + dir.Y * along + lat.Y * side;
                    float fl = SampleFloor(s, sx, sy);
                    if (float.IsNaN(fl)) continue;
                    // Reject spawning directly next to a wall edge or inside an active world impulse zone.
                    if (IsBlocked(s, sx + dir.X * 1.2f, sy + dir.Y * 1.2f, fl)) continue;
                    if (WorldImpulses.GustMaskAt(new Vector2(sx, sy)) < 0.5f) continue;
                    float hover = 0.55f + 4.45f * MathF.Pow(Hash(key, 2), 1.35f);
                    var startPos = new Vector3(sx, sy, fl + hover);
                    var startVel = new Vector3(dir * MathF.Max(s.Speed * 1.35f, 1.2f), 0f);
                    rb.Live[slot] = true;
                    rb.HeadPos[slot] = startPos;
                    rb.HeadVel[slot] = startVel;
                    rb.Age[slot] = 0f;
                    rb.Life[slot] = 2.6f + 2.0f * Hash(key, 3);
                    rb.Seed[slot] = Hash(key, 4);
                    rb.Hover[slot] = hover;
                    rb.BaseWidth[slot] = 0.075f + 0.055f * Hash(key, 5);
                    rb.CurlSign[slot] = Hash(key, 6) < 0.5f ? -1f : 1f;
                    rb.DistAccum[slot] = 0f;
                    int b = slot * RibbonSegs;
                    for (int k = 0; k < RibbonSegs; k++)
                    {
                        float backDist = k * RibbonSegSpacing;
                        float sway = MathF.Sin(k * 0.42f + rb.Seed[slot] * MathF.Tau) * 0.22f * rb.CurlSign[slot];
                        rb.Points[b + k] = new Vector3(sx - dir.X * backDist + lat.X * sway,
                                                       sy - dir.Y * backDist + lat.Y * sway, startPos.Z);
                    }
                    alive++;
                    break;
                }
            }
        }

        if (alive == 0)
        {
            rb.Any = false;
            return;
        }
        AirFront f = s.Front;
        AirWindWave ww = s.Wave;
        float waveAmp = ww.Amp;
        bool waveOn = waveAmp > 0f;
        Vector2 waveStep = ww.Dir * WaveFreq;
        float wavePhase = ww.Phase;
        Vector2 baseWindXY = wind * 1.25f + dir * 1.1f;
        Vector2 frontXY = f.Live ? f.Dir * (f.Strength * 2.1f) : Vector2.Zero;
        float phaseSpeed = 2.6f + 0.8f * s.Speed;
        float velBlend = Math.Min(1f, dt * 4.2f);
        bool any = false;
        for (int r = 0; r < MaxRibbons; r++)
        {
            if (!rb.Live[r]) continue;
            Vector3 head = rb.HeadPos[r];
            float gustMask = WorldImpulses.GustMaskAt(new Vector2(head.X, head.Y));
            float age = rb.Age[r] + dt * (gustMask < 0.35f ? 1f + 4f * (1f - gustMask) : 1f);
            if (age >= rb.Life[r]) { rb.Live[r] = false; continue; }
            rb.Age[r] = age;

            float curFloor = SampleFloor(s, head.X, head.Y);
            if (float.IsNaN(curFloor) || Vector2.DistanceSquared(new Vector2(head.X, head.Y), feet) > 36f * 36f)
            {
                rb.Live[r] = false;
                continue;
            }

            float surge = waveOn ? WaveSurgeAt(waveAmp, waveStep, wavePhase, head.X, head.Y) : 0f;
            float phase = age * phaseSpeed + rb.Seed[r] * MathF.Tau;
            (float sinPhase, float cosPhase) = MathF.SinCos(phase);
            float curlGain = (0.55f + 0.95f * surge) * rb.CurlSign[r];
            Vector2 swirl = lat * (sinPhase * 1.15f * curlGain) - dir * (0.30f * MathF.Max(0f, cosPhase) * surge);
            Vector2 desiredXY = baseWindXY + frontXY * gustMask + dir * (1.35f * surge) + swirl;

            float speedXY = desiredXY.Length();
            Vector2 heading = speedXY > 1e-4f ? desiredXY / speedXY : dir;
            float zDeflect = 0f;

            // Look ahead and deflect tangentially & slightly upward before entering an unwalkable wall or steep drop.
            if (IsBlocked(s, head.X + heading.X * RibbonLookAhead, head.Y + heading.Y * RibbonLookAhead, curFloor))
            {
                Vector2 left = Rot60(heading, 1f), right = Rot60(heading, -1f);
                bool leftFree = !IsBlocked(s, head.X + left.X * RibbonLookAhead, head.Y + left.Y * RibbonLookAhead, curFloor);
                bool rightFree = !IsBlocked(s, head.X + right.X * RibbonLookAhead, head.Y + right.Y * RibbonLookAhead, curFloor);
                Vector2 alt = leftFree && !rightFree ? left
                            : rightFree && !leftFree ? right
                            : new Vector2(-heading.Y, heading.X) * rb.CurlSign[r];
                desiredXY = alt * MathF.Max(speedXY, 1.4f);
                zDeflect = 0.85f;
            }

            float targetZ = curFloor + rb.Hover[r] + 0.30f * MathF.Sin(phase * 0.85f) + 0.25f * surge;
            float targetVz = (targetZ - head.Z) * 3.0f + zDeflect;
            Vector3 desiredVel = new(desiredXY, targetVz);
            rb.HeadVel[r] += (desiredVel - rb.HeadVel[r]) * velBlend;
            Vector3 step = rb.HeadVel[r] * dt;
            head += step;

            float newFloor = SampleFloor(s, head.X, head.Y);
            if (!float.IsNaN(newFloor) && head.Z < newFloor + 0.18f) head.Z = newFloor + 0.18f;
            rb.HeadPos[r] = head;

            int b = r * RibbonSegs;
            float moved = step.Length();
            rb.DistAccum[r] += moved;
            while (rb.DistAccum[r] >= RibbonSegSpacing)
            {
                rb.DistAccum[r] -= RibbonSegSpacing;
                for (int k = RibbonSegs - 1; k > 0; k--) rb.Points[b + k] = rb.Points[b + k - 1];
            }
            rb.Points[b] = head;
            any = true;
        }
        rb.Any = any;
    }

    /// <summary>Gently push nearby curling ribbons around a creature stepping onto <paramref name="now"/>.</summary>
    private static void DeflectRibbonsWalker(AirSceneState s, Vector3 now)
    {
        AirRibbons rb = s.Ribbons;
        if (!rb.Any || Air.Still || !Air.Wisps.V) return;
        for (int r = 0; r < MaxRibbons; r++)
        {
            if (!rb.Live[r]) continue;
            Vector3 off = rb.HeadPos[r] - now;
            if (off.Z < -0.2f || off.Z > WakeHeight) continue;
            float d2 = off.X * off.X + off.Y * off.Y;
            if (d2 >= WakeRadius * WakeRadius || d2 < 1e-6f) continue;
            float d = MathF.Sqrt(d2);
            Vector2 outDir = new Vector2(off.X, off.Y) / d;
            Vector2 lat = new Vector2(-outDir.Y, outDir.X) * rb.CurlSign[r];
            rb.HeadVel[r] += new Vector3((outDir * 1.4f + lat * 1.2f) * (1f - d / WakeRadius), 0.45f);
        }
    }

    /// <summary>Throw nearby wind ribbons radially outward from a spell blast at <paramref name="at"/>.</summary>
    private static void DeflectRibbonsBlast(AirSceneState s, Vector3 at, float radius)
    {
        AirRibbons rb = s.Ribbons;
        if (!rb.Any || Air.Still || !Air.Wisps.V || !(radius > 0f)) return;
        for (int r = 0; r < MaxRibbons; r++)
        {
            if (!rb.Live[r]) continue;
            Vector3 off = rb.HeadPos[r] - at;
            float d = off.Length();
            if (d >= radius || d < 1e-4f) continue;
            rb.HeadVel[r] += Vector3.Normalize(off + new Vector3(0f, 0f, 0.3f * radius)) * (3.2f * (1f - d / radius));
        }
    }

    private static float SampleFloor(AirSceneState s, float x, float y)
    {
        float f = GroundMist.FloorAt(x, y);
        if (!float.IsNaN(f)) return f;
        int c = Column(s, x, y);
        return c >= 0 ? s.Floor[c] : float.NaN;
    }

    private static bool IsBlocked(AirSceneState s, float x, float y, float refFloor)
    {
        float f = SampleFloor(s, x, y);
        return float.IsNaN(f) || MathF.Abs(f - refFloor) > RibbonWallStep;
    }

    private static Vector2 Rot60(Vector2 v, float sign)
    {
        const float cos60 = 0.5f, sin60 = 0.8660254f;
        float s = sin60 * sign;
        return new Vector2(v.X * cos60 - v.Y * s, v.X * s + v.Y * cos60);
    }

    /// <summary>Pack all live wind ribbons into <paramref name="into"/> (as <see cref="RibbonSegs"/> per ribbon); returns
    /// live ribbon count. Hot: allocates nothing.</summary>
    internal static int PackRibbons(Span<AirRibbonSeg> into)
    {
        AirSceneState s = _s;
        if (!HasRibbons || into.Length < RibbonSegs) return 0;
        AirRibbons rb = s.Ribbons;
        Vector2 feet = GroundMist.Corner(out _, out _, out Vector2 liveFeet) ? liveFeet : s.Feet;
        int maxRibs = Math.Min(MaxRibbons, into.Length / RibbonSegs);
        int packed = 0;
        for (int r = 0; r < MaxRibbons && packed < maxRibs; r++)
        {
            if (!rb.Live[r]) continue;
            float uLife = rb.Age[r] / Math.Max(rb.Life[r], 0.01f);
            float lifeFade = Math.Clamp(uLife / 0.16f, 0f, 1f) * Math.Clamp((1f - uLife) / 0.28f, 0f, 1f)
                           * Math.Clamp((36f - Vector2.Distance(new Vector2(rb.HeadPos[r].X, rb.HeadPos[r].Y), feet)) / 10f, 0f, 1f);
            float alphaBase = (0.075f + 0.045f * rb.Seed[r]) * lifeFade;
            if (alphaBase <= 0.002f) continue;

            int srcBase = r * RibbonSegs;
            int dstBase = packed * RibbonSegs;
            float baseW = rb.BaseWidth[r];
            for (int k = 0; k < RibbonSegs; k++)
            {
                Vector3 p = rb.Points[srcBase + k];
                Vector3 pPrev = rb.Points[srcBase + Math.Max(0, k - 1)];
                Vector3 pNext = rb.Points[srcBase + Math.Min(RibbonSegs - 1, k + 1)];
                Vector3 pSmooth = k > 0 && k < RibbonSegs - 1 ? pPrev * 0.20f + p * 0.60f + pNext * 0.20f : p;
                Vector3 tan = pNext - pPrev;
                float tlen = tan.Length();
                tan = tlen > 1e-4f ? tan / tlen : Vector3.Normalize(new Vector3(rb.HeadVel[r].X, rb.HeadVel[r].Y, 0.01f));
                float hw = baseW * RibbonWidthWeight[k];
                into[dstBase + k] = new AirRibbonSeg
                {
                    PosWidth = new Vector4(pSmooth, hw),
                    TanAlpha = new Vector4(tan, alphaBase),
                };
            }
            packed++;
        }
        return packed;
    }
}
