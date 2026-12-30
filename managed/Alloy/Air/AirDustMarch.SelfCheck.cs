using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>The dust stage's march in C#, step for step, over the bytes <see cref="GroundMist.Pack"/> wrote, its numbers
/// read out of the shipped <c>cx_airdust_cs</c>; the look examples run it where no device can run the stage itself.</summary>
internal static class AirDustMarch
{
    /// <summary>A lamp of the rig: where it stands, how far it reaches and its colour as the engine hands it over.</summary>
    internal readonly record struct Point(Vector3 At, float Reach, Vector3 Colour);

    /// <summary>The room's light: the area's ambient and its sun or moon, and the way to that sun or moon.</summary>
    internal readonly record struct Shine(Vector3 Ambient, Vector3 Diffuse, Vector3 Dir = default);

    /// <summary>Per-ray evaluation counts collected by <see cref="Field.MarchMeasured"/> for grazing-budget checks.</summary>
    internal readonly record struct MarchStats(int AtCalls, int LampWalks, int ShadowTaps);

    /// <summary>The attenuation pair the engine latches at its shipped lighting settings: maximum intensity 1.5, intensity
    /// 0.2 at range and a cutoff range multiplier of 2, the defaults both clients bind, as <see cref="AlloyLights.LatchAtten"/> forms it.</summary>
    internal static readonly Vector2 ShippedPair = new(MathF.Pow(1.5f, -AlloyLights.SrgbGamma),
                                                       4f * (MathF.Pow(0.2f, -AlloyLights.SrgbGamma) - MathF.Pow(1.5f, -AlloyLights.SrgbGamma)));

    /// <summary>The crypt's light, and the night's by the water: a dim ambient, under a pale moon outdoors.</summary>
    private static readonly Shine CryptLight = new(new Vector3(0.03f, 0.03f, 0.04f), Vector3.Zero),
        NightLight = new(new Vector3(0.02f, 0.02f, 0.03f), new Vector3(0.05f, 0.06f, 0.1f));

    /// <summary>The eye over the floor and its distance across it, the height the air spans, and the turn's headings.</summary>
    private const float TurnEye = 6f, TurnOff = 8f, TallSlab = 3.5f;
    private const int Headings = 16;

    /// <summary>The player's feet on a stair up to the raised deck at the room's far side, whose floor lifts the air's top.</summary>
    private static readonly Vector3 Raised = new(0f, 0f, 1.5f);

    /// <summary>The most the keep of the floor, and the light added over it, may stray from heading to heading.</summary>
    private const float TurnKeep = 0.005f, TurnLight = 0.02f;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirDustMarch.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        CryptTurn(check);
        QuayTurn(check);
        GrazingBudget(check);
        ShortWay(check);
        log.Info(check.Ok ? "AirDustMarch.SelfCheck: passed" : "AirDustMarch.SelfCheck: FAILED");
        return check.Ok;
    }

    // Given dust on a crypt's floor
    // When the camera turns a full circle in place
    // Then no stripes or bands show in the dust, and the dust stays where it lies in the world.
    private static void CryptTurn(Checker check)
    {
        List<Tile> hall = Ground(40f, 2f, (_, _) => 0f, (x, y) => MathF.Abs(x) >= 30f || MathF.Abs(y) >= 30f ? Nonwalk : Stone);
        Deck(hall, 18f, 18f, 26f, 26f, TallSlab - 0.4f, Stone);
        Lay(hall, Raised, true, 0f);
        AirScene.Enter(AirFixture.Crypt, false);
        Go(3f, Vector2.Zero);
        Turn(check, "E47 the crypt's dust", new Vector3(-10f, 0.3f, 0f), CryptLight);
    }

    // Given night mist over the water by the quay
    // When the camera turns a full circle in place
    // Then no stripes or bands show in the mist, and the mist stays where it lies in the world.
    private static void QuayTurn(Checker check)
    {
        List<Tile> quay = AirFixture.Quay();
        Deck(quay, 30f, 30f, 38f, 38f, TallSlab - AirScene.MistTop, MistFixture.Water);
        Lay(quay, Raised, true, 0f);
        AirScene.Enter(WetMeadow, true);
        Go(Gather, Vector2.Zero);
        Turn(check, "E144 the quay's night mist", new Vector3(12f, 0.3f, 0f), NightLight);
    }

    /// <summary>March the floor point <paramref name="floor"/> from an eye <see cref="TurnEye"/> up and <see cref="TurnOff"/>
    /// off at each heading of a full turn, each from its own step offset as the screen block's noise gave it, through the
    /// air laid even: the patches differ by heading, as the world does.</summary>
    private static void Turn(Checker check, string what, Vector3 floor, Shine room)
    {
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new Field(Sent, 0f);
        check.Expect(f.Slab.Y - f.Slab.X >= TallSlab - 0.05f, $"{what}: the air spans {f.Slab.Y - f.Slab.X:F2} m (want {TallSlab} m, a tall slab)");
        float lo = 1f, hi = 0f, dim = float.MaxValue, bright = 0f;
        for (int n = 0; n < Headings; n++)
        {
            float a = MathF.Tau * n / Headings;
            var eye = floor + new Vector3(TurnOff * MathF.Cos(a), TurnOff * MathF.Sin(a), TurnEye);
            (float keep, Vector3 added) = f.March(eye, floor, room, ReadOnlySpan<Point>.Empty, (n * 5 % Headings + 0.5f) / Headings);
            float light = added.X + added.Y + added.Z;
            (lo, hi, dim, bright) = (MathF.Min(lo, keep), MathF.Max(hi, keep), MathF.Min(dim, light), MathF.Max(bright, light));
        }
        check.Expect(hi < 1f && hi - lo <= TurnKeep, $"{what}: over a full turn the eye keeps {lo:P2} to {hi:P2} of the floor (want {TurnKeep:P1} apart at most, some air)");
        check.Expect(bright > 0f && bright - dim <= TurnLight * bright, $"{what}: over a full turn the air adds {dim:F5} to {bright:F5} (want {TurnLight:P0} apart at most)");
    }

    // Given a 64 m grazing horizon ray across open or stepped mist
    // When the dust stage marches density, sun shadows, and clustered lamps
    // Then sub-step counts, shadow taps, and far lamp walks stay within budget while near rays keep full detail.
    private static void GrazingBudget(Checker check)
    {
        string cs = Stage;
        check.Expect(cs.Contains("CX_AIR_NEAR_SUB_MAX", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SUB_MAX", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SPLIT_MAX", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SPLIT_FAR", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SH_FAR", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_SH_MAX", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_LAMP_FADE", StringComparison.Ordinal)
                  && cs.Contains("CX_AIR_LAMP_FAR", StringComparison.Ordinal),
            "cx_airdust_cs declares and applies grazing-horizon sub-step, shadow, and lamp-distance caps");

        List<Tile> lake = Ground(40f, TileSize, (_, _) => 0f, (_, _) => MistFixture.Water);
        Enter(WetMeadow, lake, 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var flat = new Field(Sent, 0f);
        check.Expect(flat.Declared && flat.NearSubMax == 4 && flat.SubMax <= 2 && flat.SplitMax <= 6 && flat.SplitFar <= 24f
                  && flat.ShMax <= 2 && flat.ShFar <= 20f && flat.LampFade >= 32f && flat.LampFar <= 48f && flat.LampFade < flat.LampFar,
            $"grazing caps are declared within budget (nearSub={flat.NearSubMax}, farSub={flat.SubMax}, split={flat.SplitMax}@{flat.SplitFar:F0}m, sh={flat.ShMax}@{flat.ShFar:F0}m, lamp={flat.LampFade:F0}..{flat.LampFar:F0}m)");

        var eye = new Vector3(-32f, 0.5f, 0.3f);
        var surfFar = new Vector3(32f, 0.5f, 0.3f);
        var surfNear = new Vector3(-16f, 0.5f, 0.3f);
        var nearLamp = new Point(new Vector3(-22f, 0.5f, 0.5f), 6f, new Vector3(1f, 0.6f, 0.2f));
        var midLamp = new Point(new Vector3(6f, 0.5f, 0.5f), 6f, new Vector3(1f, 0.6f, 0.2f));
        var farLamp = new Point(new Vector3(22f, 0.5f, 0.5f), 5f, new Vector3(1f, 0.6f, 0.2f));
        Func<Vector3, float> halfSun = _ => 0.5f;

        (_, Vector3 addNone, MarchStats flatNone) = flat.MarchMeasured(eye, surfFar, NightLight, ReadOnlySpan<Point>.Empty, shadow: halfSun);
        (_, Vector3 addFar, MarchStats flatFar) = flat.MarchMeasured(eye, surfFar, NightLight, [farLamp], pair: ShippedPair, shadow: halfSun);
        (_, Vector3 addMid, _) = flat.MarchMeasured(eye, surfFar, NightLight, [midLamp], pair: ShippedPair, shadow: halfSun);
        (_, Vector3 addNear, _) = flat.MarchMeasured(eye, surfFar, NightLight, [nearLamp], pair: ShippedPair, shadow: halfSun);
        (_, _, MarchStats nearStats) = flat.MarchMeasured(eye, surfNear, NightLight, [nearLamp], pair: ShippedPair, shadow: halfSun);

        check.Expect(flatFar.AtCalls == 44 && flatFar.ShadowTaps == 21 && flatFar.LampWalks == 12,
            $"64 m flat grazing ray uses {flatFar.AtCalls} density evals, {flatFar.ShadowTaps} sun taps, {flatFar.LampWalks} lamp walks (want 44, 21, 12)");
        check.Expect(Vector3.Distance(addFar, addNone) == 0f && addMid.X > addNone.X && addNear.X > addNone.X + 0.005f,
            $"lamp scatter fades smoothly and skips past {flat.LampFar:F0} m (farDiff={Vector3.Distance(addFar, addNone):F6}, mid+R={addMid.X - addNone.X:F5}, near+R={addNear.X - addNone.X:F4})");
        check.Expect(nearStats.AtCalls == 16 && nearStats.ShadowTaps == 32 && nearStats.LampWalks == 16 && flatNone.LampWalks == 0,
            $"16 m near ray keeps full per-step sampling ({nearStats.AtCalls} evals, {nearStats.ShadowTaps} sun taps, {nearStats.LampWalks} lamp walks)");

        List<Tile> stepped = Ground(40f, 2f, (_, _) => 0f, (_, _) => MistFixture.Water);
        for (float x = -31f; x <= 33f; x += 4f)
            Deck(stepped, x, -38f, x + 2f, 38f, 1.5f, MistFixture.Water);
        Enter(WetMeadow, stepped, 0f, true);
        Go(Gather, Vector2.Zero);
        gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var rough = new Field(Sent, 0f);
        (_, _, MarchStats roughFar) = rough.MarchMeasured(new Vector3(-32.25f, 0.5f, 1.55f), new Vector3(31.75f, 0.5f, 1.55f),
                                                          NightLight, [nearLamp], pair: ShippedPair, shadow: halfSun);
        check.Expect(roughFar.AtCalls > 44 && roughFar.AtCalls <= 80 && roughFar.ShadowTaps <= 21 && roughFar.LampWalks <= 12,
            $"64 m stepped grazing ray refines near steps only ({roughFar.AtCalls} evals in 45..80, {roughFar.ShadowTaps} sun taps <= 21, {roughFar.LampWalks} lamp walks <= 12)");
    }

    // Given a thin layer of night mist with a lamp over it
    // When the eye looks down through it from any side
    // Then the march takes a few steps, and lays the light that a march of many lays.
    private static void ShortWay(Checker check)
    {
        Enter(WetMeadow, Ground(40f, TileSize, (_, _) => 0f, (_, _) => MistFixture.Water), 0f, true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        Field own = new(Sent), fine = new(Sent, steps: 128);
        Point[] lamp = [new Point(new Vector3(1f, 0.5f, 1.5f), 6f, new Vector3(1f, 0.6f, 0.2f))];
        float keepOff = 0f, lightOff = 0f, most = 0f;
        int walks = 0;
        for (int n = 0; n < Headings; n++)
        {
            float a = MathF.Tau * n / Headings;
            var floor = new Vector3(0.3f * n - 2f, 0.2f * n, 0f);
            var eye = floor + new Vector3(3f * MathF.Cos(a), 3f * MathF.Sin(a), TurnEye);
            (float keep, Vector3 added, MarchStats took) = own.MarchMeasured(eye, floor, NightLight, lamp, pair: ShippedPair);
            (float want, Vector3 light) = fine.March(eye, floor, NightLight, lamp, pair: ShippedPair);
            (keepOff, lightOff) = (MathF.Max(keepOff, MathF.Abs(keep - want)), MathF.Max(lightOff, MathF.Abs(added.X - light.X)));
            (most, walks) = (MathF.Max(most, light.X), Math.Max(walks, took.LampWalks));
        }
        check.Expect(walks > 0 && walks <= own.Steps / 2, $"a short way down through thin air walks the lamps {walks} times (want half of {own.Steps} at most)");
        check.Expect(most > 0f && keepOff <= 0.002f && lightOff <= 0.01f * most,
            $"...and is within {keepOff:F5} of what the eye keeps and {lightOff:F6} of {most:F5} added by a march of {fine.Steps} steps (want 0.002 and 1%)");
    }

    /// <summary>The shipped stage's text.</summary>
    internal static string Stage => ShaderSource.Get(AirScene.ShdCs + ".glsl");

    /// <summary>The value of the <c>const</c> <paramref name="name"/> the dust stage, or <paramref name="stage"/>'s text,
    /// declares, int or float; NaN when it declares none.</summary>
    internal static float Const(string name, string? stage = null)
    {
        string src = stage ?? Stage;
        foreach (string kind in new[] { "const float ", "const int " })
        {
            int at = src.IndexOf(kind + name + " = ", StringComparison.Ordinal);
            if (at < 0) continue;
            at += kind.Length + name.Length + 3;
            int end = src.IndexOf(';', at);
            if (end > at && float.TryParse(src.AsSpan(at, end - at), NumberStyles.Float, CultureInfo.InvariantCulture, out float v)) return v;
        }
        return float.NaN;
    }

    /// <summary>The field as the stage reads it.</summary>
    internal readonly struct Field
    {
        private readonly byte[] _bytes;
        internal readonly Vector4 Head, Slab, Wind;
        internal readonly float Sigma, Albedo, MistAlbedo, LampWide, LampHalo, LampFade, LampFar, TauKnee, TauMax, DustAmbKnee, DustAmbMax, DustLitKnee, DustLitMax, LitKnee, LitMax, Step, Drop, Wall, Far, SplitFar, Fade, Ragged, Low, Broad, Fine, BroadShare, Lump, Vary, SunShare, SunRatio, AmbFloor, ShLift, LampShLift, ShStep, ShFar, PhaseG, BackG, BackW;
        internal readonly int Steps, Fewest, NearSubMax, SubMax, SplitMax, ShMax;
        internal readonly float Finest;

        /// <summary>The field in <paramref name="bytes"/>, its patches thickened by <paramref name="lumps"/> of the
        /// stage's own: 0 lays the air even, to look at the floor it lies on alone. With <paramref name="steps"/> it is marched in
        /// that many however short the way, for a march to hold the stage's own against.</summary>
        internal Field(byte[] bytes, float lumps = 1f, int steps = 0)
        {
            _bytes = bytes;
            Head = MemoryMarshal.Read<Vector4>(bytes);
            Slab = MemoryMarshal.Read<Vector4>(bytes.AsSpan(GroundMist.SlabAt));
            Wind = MemoryMarshal.Read<Vector4>(bytes.AsSpan(GroundMist.WindAt));
            Fade = Const("CX_AIR_FADE");
            Ragged = Const("CX_AIR_RAGGED");
            Low = Const("CX_AIR_LOW");
            Broad = Const("CX_AIR_BROAD");
            Fine = Const("CX_AIR_FINE");
            BroadShare = Const("CX_AIR_BROAD_SHARE");
            Lump = Const("CX_AIR_LUMP") * lumps;
            Vary = Const("CX_AIR_VARY") * lumps;
            Sigma = Const("CX_AIR_SIGMA");
            Albedo = Const("CX_AIR_ALBEDO");
            MistAlbedo = Const("CX_AIR_MIST_ALBEDO");
            LampWide = Const("CX_AIR_LAMP_WIDE");
            LampHalo = Const("CX_AIR_LAMP_HALO");
            LampFade = Const("CX_AIR_LAMP_FADE");
            LampFar = Const("CX_AIR_LAMP_FAR");
            TauKnee = Const("CX_AIR_TAU_KNEE");
            TauMax = Const("CX_AIR_TAU_MAX");
            DustAmbKnee = Const("CX_AIR_DUST_AMB_KNEE");
            DustAmbMax = Const("CX_AIR_DUST_AMB_MAX");
            DustLitKnee = Const("CX_AIR_DUST_LIT_KNEE");
            DustLitMax = Const("CX_AIR_DUST_LIT_MAX");
            LitKnee = Const("CX_AIR_LIT_KNEE");
            LitMax = Const("CX_AIR_LIT_MAX");
            Step = Const("CX_AIR_STEP");
            Drop = Const("CX_AIR_DROP");
            Wall = Const("CX_AIR_WALL");
            Far = Const("CX_AIR_FAR");
            SplitFar = Const("CX_AIR_SPLIT_FAR");
            SunShare = Const("CX_AIR_SUN_SHARE");
            SunRatio = Const("CX_AIR_SUN_RATIO");
            AmbFloor = Const("CX_AIR_AMB_FLOOR");
            ShLift = Const("CX_AIR_SH_LIFT");
            LampShLift = Const("CX_AIR_LAMP_SH_LIFT");
            ShStep = Const("CX_AIR_SH_STEP");
            ShFar = Const("CX_AIR_SH_FAR");
            PhaseG = Const("CX_AIR_PHASE_G");
            BackG = Const("CX_AIR_BACK_G");
            BackW = Const("CX_AIR_BACK_W");
            Steps = steps > 0 ? steps : (int)Const("CX_AIR_STEPS");
            Fewest = steps > 0 ? steps : (int)Const("CX_AIR_FEWEST");
            Finest = Const("CX_AIR_FINEST");
            NearSubMax = (int)Const("CX_AIR_NEAR_SUB_MAX");
            SubMax = (int)Const("CX_AIR_SUB_MAX");
            SplitMax = (int)Const("CX_AIR_SPLIT_MAX");
            ShMax = (int)Const("CX_AIR_SH_MAX");
        }

        /// <summary>Does the stage declare every number the march takes?</summary>
        internal bool Declared => !float.IsNaN(Sigma + Albedo + MistAlbedo + LampWide + LampHalo + LampFade + LampFar + TauKnee + TauMax + DustAmbKnee + DustAmbMax + DustLitKnee + DustLitMax + LitKnee + LitMax + Step + Drop + Wall + Far + SplitFar + Fade + Ragged + Low + Broad + Fine + BroadShare + Lump + Vary + SunShare + SunRatio + AmbFloor + ShLift + LampShLift + ShStep + ShFar + PhaseG + BackG + BackW + Const("CX_AIR_STEPS") + Const("CX_AIR_FEWEST") + Finest + Const("CX_AIR_NEAR_SUB_MAX") + Const("CX_AIR_SUB_MAX") + Const("CX_AIR_SPLIT_MAX") + Const("CX_AIR_SH_MAX"));

        private static float SmoothStep(float e0, float e1, float x)
        {
            float t = Math.Clamp((x - e0) / (e1 - e0), 0f, 1f);
            return t * t * (3f - 2f * t);
        }

        /// <summary>Column (<paramref name="x"/>, <paramref name="y"/>) of the field, or one with no floor off it.</summary>
        internal GroundMist.Cell Cell(int x, int y)
        {
            int side = (int)Head.Z;
            if ((uint)x >= (uint)side || (uint)y >= (uint)side) return new GroundMist.Cell(-1e9f, 0f, 0f, 0f);
            return MemoryMarshal.Cast<byte, GroundMist.Cell>(_bytes.AsSpan(GroundMist.Head)).Slice(y * side, side)[x];
        }

        /// <summary><c>CxAirPlane</c>: column (<paramref name="x"/>, <paramref name="y"/>)'s climb along x and y and its
        /// centre's distance from its floor's edge, or a level plane half a column past the edge off the field.</summary>
        internal Vector4 Plane(int x, int y)
        {
            int side = (int)Head.Z;
            if ((uint)x >= (uint)side || (uint)y >= (uint)side) return new Vector4(0f, 0f, -0.5f, 0f);
            return MemoryMarshal.Cast<byte, Vector4>(_bytes.AsSpan(GroundMist.PlanesAt)).Slice(y * side, side)[x];
        }

        /// <summary>Do two neighbouring columns with floors <paramref name="a"/> and <paramref name="b"/> blend: one floor,
        /// or a floor beside a column with none?</summary>
        internal bool Joined(float a, float b) => MathF.Abs(a - b) <= Step || MathF.Min(a, b) < Wall;

        /// <summary><c>CxAirBlends</c>: do columns <paramref name="a"/> and <paramref name="b"/>, b one column along
        /// (<paramref name="dx"/>, <paramref name="dy"/>), blend, each floor run along its plane to where they meet?</summary>
        private bool Blends(GroundMist.Cell a, Vector4 pa, GroundMist.Cell b, Vector4 pb, float dx, float dy)
            => Joined(a.Floor + 0.5f * (pa.X * dx + pa.Y * dy), b.Floor - 0.5f * (pb.X * dx + pb.Y * dy));

        /// <summary><c>CxAirNoise</c>: the air's noise at (<paramref name="x"/>, <paramref name="y"/>), carried along its
        /// travel: the broad with the fine laid in, and the fine alone.</summary>
        internal (float Lump, float Fray) Noise(float x, float y)
        {
            float ax = x - Wind.X, ay = y - Wind.Y;
            float broad = AirNoise.Sample(ax / Broad, ay / Broad, Wind.Z), fine = AirNoise.Sample(ax / Fine, ay / Fine, Wind.Z + 0.5f);
            return (fine + (broad - fine) * BroadShare, fine);
        }

        /// <summary>The share each of two neighbouring column centres takes a fraction <paramref name="f"/> of the way across.</summary>
        internal static (float A, float B) Pair(float f, bool joined)
            => joined ? (1f - f, f) : (MathF.Max(1f - 2f * f, 0f), MathF.Max(2f * f - 1f, 0f));

        /// <summary>The dust and the mist per metre at <paramref name="p"/> on a ray that ends at height <paramref name="end"/>.</summary>
        internal (float Dust, float Mist) At(Vector3 p, float end) => At(p, end, p.Z, 0f);

        /// <summary>The mean dust and mist per metre over heights <paramref name="z"/> give or take <paramref name="hz"/>
        /// at <paramref name="p"/>'s place: a march step's own span of height, <c>CxAirAt</c>.</summary>
        internal (float Dust, float Mist) At(Vector3 p, float end, float z, float hz)
            => AtCore(p, default, 0f, end, z, hz, slopeAware: false, allowSplit: false, out _, out _, out _);

        /// <summary>The mean dust and mist per metre at <paramref name="p"/> across step <paramref name="dl"/> along
        /// <paramref name="dir"/>, accounting for each corner column's slope in its height span, mirroring <c>CxAirAt</c>.</summary>
        internal (float Dust, float Mist) At(Vector3 p, Vector3 dir, float dl, float end)
            => AtCore(p, dir, dl, end, p.Z, 0f, slopeAware: true, allowSplit: false, out _, out _, out _);

        private (float Dust, float Mist) AtCore(Vector3 p, Vector3 dir, float dl, float end, float z, float hz,
                                                bool slopeAware, bool allowSplit, out bool needSplit, out float floorZ, out float topH)
        {
            needSplit = false;
            floorZ = 0f;
            topH = 0f;
            float qx = p.X - Head.X - 0.5f, qy = p.Y - Head.Y - 0.5f;
            int x = (int)MathF.Floor(qx), y = (int)MathF.Floor(qy);
            float fx = qx - x, fy = qy - y;
            GroundMist.Cell c00 = Cell(x, y), c10 = Cell(x + 1, y), c01 = Cell(x, y + 1), c11 = Cell(x + 1, y + 1);
            if (Slab.Z > 0.5f)
            {
                float hereFloor = fy < 0.5f ? (fx < 0.5f ? c00.Floor : c10.Floor) : (fx < 0.5f ? c01.Floor : c11.Floor);
                if (hereFloor < Wall) return (0f, 0f);
            }
            if (c00.Dust + c10.Dust + c01.Dust + c11.Dust + c00.Mist + c10.Mist + c01.Mist + c11.Mist <= 0f) return (0f, 0f);
            Vector4 p00 = Plane(x, y), p10 = Plane(x + 1, y), p01 = Plane(x, y + 1), p11 = Plane(x + 1, y + 1);
            bool jx0 = Blends(c00, p00, c10, p10, 1f, 0f), jx1 = Blends(c01, p01, c11, p11, 1f, 0f);
            bool jy0 = Blends(c00, p00, c01, p01, 0f, 1f), jy1 = Blends(c10, p10, c11, p11, 0f, 1f);
            (float a0, float b0) = Pair(fx, jx0);
            (float a1, float b1) = Pair(fx, jx1);
            (float l0, float u0) = Pair(fy, jy0);
            (float l1, float u1) = Pair(fy, jy1);
            float w00 = a0 * l0, w10 = b0 * l1, w01 = a1 * u0, w11 = b1 * u1;
            float edge = w00 * p00.Z + w10 * p10.Z + w01 * p01.Z + w11 * p11.Z;
            if (edge <= 0f) return (0f, 0f);
            float floored = Floored(c00, w00) + Floored(c10, w10) + Floored(c01, w01) + Floored(c11, w11);
            if (floored <= 0f) return (0f, 0f);
            float minFloor = MathF.Min(MathF.Min(c00.Floor > Wall ? c00.Floor : 1e9f, c10.Floor > Wall ? c10.Floor : 1e9f),
                                       MathF.Min(c01.Floor > Wall ? c01.Floor : 1e9f, c11.Floor > Wall ? c11.Floor : 1e9f));
            bool onDropLip = !(jx0 && jx1 && jy0 && jy1) || edge < 0.5f;
            float dropEnd = onDropLip ? end : 1e9f;
            if (dropEnd < minFloor - Drop) return (0f, 0f);
            float maxFloor = MathF.Max(MathF.Max(c00.Floor, c10.Floor), MathF.Max(c01.Floor, c11.Floor));
            float maxTop = MathF.Max(MathF.Max(MathF.Max(c00.Top, c10.Top), MathF.Max(c01.Top, c11.Top)), Slab.W);
            float hz00 = slopeAware ? 0.5f * MathF.Abs(dir.Z - (p00.X * dir.X + p00.Y * dir.Y)) * dl : hz;
            float hz10 = slopeAware ? 0.5f * MathF.Abs(dir.Z - (p10.X * dir.X + p10.Y * dir.Y)) * dl : hz;
            float hz01 = slopeAware ? 0.5f * MathF.Abs(dir.Z - (p01.X * dir.X + p01.Y * dir.Y)) * dl : hz;
            float hz11 = slopeAware ? 0.5f * MathF.Abs(dir.Z - (p11.X * dir.X + p11.Y * dir.Y)) * dl : hz;
            float maxHz = MathF.Max(MathF.Max(hz00, hz10), MathF.Max(hz01, hz11));
            float maxTilt = MathF.Max(MathF.Max(MathF.Abs(p00.X) + MathF.Abs(p00.Y), MathF.Abs(p10.X) + MathF.Abs(p10.Y)),
                                      MathF.Max(MathF.Abs(p01.X) + MathF.Abs(p01.Y), MathF.Abs(p11.X) + MathF.Abs(p11.Y)));
            float pad = 0.5f * maxTilt;
            if (z - maxHz >= maxFloor + maxTop + pad) return (0f, 0f);
            if (z + maxHz <= minFloor - pad) return (0f, 0f);
            if (allowSplit && (maxTilt > 0.8f || !(jx0 && jx1 && jy0 && jy1)))
            {
                needSplit = true;
                return (0f, 0f);
            }
            (float lump, float fray) = Noise(p.X, p.Y);
            float fade = Math.Clamp((edge - Ragged * fray) / Fade, 0f, 1f);
            if (fade <= 0f) return (0f, 0f);
            float top = (Low + (1f - Low) * fade) * (1f - Vary * lump);
            float dust = 0f, mist = 0f;
            float ox = Head.X + x + 0.5f, oy = Head.Y + y + 0.5f;
            GroundMist.Cell hC = fy < 0.5f ? (fx < 0.5f ? c00 : c10) : (fx < 0.5f ? c01 : c11);
            Vector4 hP = fy < 0.5f ? (fx < 0.5f ? p00 : p10) : (fx < 0.5f ? p01 : p11);
            float hOx = ox + (fx < 0.5f ? 0f : 1f), hOy = oy + (fy < 0.5f ? 0f : 1f);
            float hW = fy < 0.5f ? (fx < 0.5f ? w00 : w10) : (fx < 0.5f ? w01 : w11);
            float zRef = (hW > 0f && hC.Floor >= Wall && dropEnd >= hC.Floor - Drop)
                ? hC.Floor + hP.X * Math.Clamp(p.X - hOx, -0.5f, 0.5f) + hP.Y * Math.Clamp(p.Y - hOy, -0.5f, 0.5f)
                : -1e9f;
            float baseFloor = (Floored(c00, w00) * c00.Floor + Floored(c10, w10) * c10.Floor
                             + Floored(c01, w01) * c01.Floor + Floored(c11, w11) * c11.Floor) / floored;
            floorZ = zRef >= Wall ? MathF.Max(baseFloor, zRef) : baseFloor;
            topH = (Floored(c00, w00) * c00.Top + Floored(c10, w10) * c10.Top
                  + Floored(c01, w01) * c01.Top + Floored(c11, w11) * c11.Top) / floored;
            Add(c00, p00, ox, oy, w00, p, z, hz00, dropEnd, 1f, top, zRef, ref dust, ref mist);
            Add(c10, p10, ox + 1f, oy, w10, p, z, hz10, dropEnd, 1f, top, zRef, ref dust, ref mist);
            Add(c01, p01, ox, oy + 1f, w01, p, z, hz01, dropEnd, 1f, top, zRef, ref dust, ref mist);
            Add(c11, p11, ox + 1f, oy + 1f, w11, p, z, hz11, dropEnd, 1f, top, zRef, ref dust, ref mist);
            return (fade / floored * dust, fade / floored * mist * MathF.Max(1f + Lump * (2f * lump - 1f), 0f));
        }

        private float Floored(GroundMist.Cell c, float w) => c.Floor < Wall ? 0f : w;

        /// <summary><c>CxAirLayer</c>: what one cell centred at (<paramref name="ox"/>, <paramref name="oy"/>) lays over
        /// heights <paramref name="z"/> give or take <paramref name="hz"/> at <paramref name="p"/>'s place, its extrapolated
        /// plane bounded by the home column's own height <paramref name="zRef"/>.</summary>
        private void Add(GroundMist.Cell c, Vector4 plane, float ox, float oy, float w, Vector3 p, float z, float hz, float end,
                         float dustTop, float mistTop, float zRef, ref float dust, ref float mist)
        {
            if (w <= 0f || c.Floor < Wall || end < c.Floor - Drop) return;
            float dx = p.X - ox, dy = p.Y - oy;
            float zCap = c.Floor + plane.X * Math.Clamp(dx, -0.5f, 0.5f) + plane.Y * Math.Clamp(dy, -0.5f, 0.5f);
            float zFloor = zRef >= Wall ? Math.Clamp(c.Floor + plane.X * dx + plane.Y * dy, MathF.Min(zCap, zRef), MathF.Max(zCap, zRef)) : zCap;
            float h = z - zFloor;
            dust += w * c.Dust * Layer(h, hz, c.Top * dustTop);
            mist += w * c.Mist * Layer(h, hz, Slab.W * mistTop);
        }

        /// <summary><c>CxAirProfile</c>: the profile's mean over heights <paramref name="h"/> give or take
        /// <paramref name="hz"/>, or its value at <paramref name="h"/> on a level step.</summary>
        private static float Layer(float h, float hz, float top) => hz > 1e-4f ? DustSpan(h, hz, top) : Profile(h, top);

        /// <summary><c>CxAirDustSpan</c>: the profile's exact mean over heights <paramref name="h"/> give or take <paramref name="hz"/>.</summary>
        private static float DustSpan(float h, float hz, float top)
        {
            if (top <= 0f) return 0f;
            float lo = Math.Clamp(h - hz, 0f, top) / top, hi = Math.Clamp(h + hz, 0f, top) / top;
            return (2f * (hi - lo) - (hi * hi - lo * lo)) / (2f * hz);
        }

        /// <summary><c>CxAirDust</c>: thickest on the floor, nothing at <paramref name="top"/>, integrating to 1.</summary>
        private static float Profile(float z, float top) => top <= 0f || z < 0f || z >= top ? 0f : 2f * (1f - z / top) / top;

        /// <summary>The light the lamps lay on air at <paramref name="at"/>: mirrors <c>CxAirLamps</c> with negative-light
        /// preservation and peak-biased multi-lamp overlap compression over the attenuation pair <paramref name="pair"/>.</summary>
        internal Vector3 LampsAt(ReadOnlySpan<Point> lamps, Vector3 at, Vector2 pair = default)
            => LampsOver(lamps, at, at, Vector3.UnitX, 0f, pair);

        /// <summary><c>CxAirLamps</c> integrated analytically along the active ray step from <paramref name="p0"/> along <paramref name="dir"/> for <paramref name="span"/> metres.</summary>
        internal Vector3 LampsOver(ReadOnlySpan<Point> lamps, Vector3 at, Vector3 p0, Vector3 dir, float span, Vector2 pair = default)
        {
            Vector3 acc = Vector3.Zero, peak = Vector3.Zero, negAcc = Vector3.Zero;
            float peakLum = 0f;
            for (int i = 0; i < lamps.Length; i++)
            {
                float att = LampSeg(lamps[i], p0, dir, span, at, pair, LampWide, LampHalo);
                if (att <= 1e-4f) continue;
                Vector3 raw = lamps[i].Colour;
                var c = new Vector3(LightLin(raw.X), LightLin(raw.Y), LightLin(raw.Z));
                Vector3 contrib = c * att;
                if (MathF.Min(c.X, MathF.Min(c.Y, c.Z)) < 0f) { negAcc += contrib; continue; }
                acc += contrib;
                float lum = 0.2126f * contrib.X + 0.7152f * contrib.Y + 0.0722f * contrib.Z;
                if (lum > peakLum) { peakLum = lum; peak = contrib; }
            }
            Vector3 excess = Vector3.Max(acc - peak, Vector3.Zero);
            float exLum = 0.2126f * excess.X + 0.7152f * excess.Y + 0.0722f * excess.Z;
            return Vector3.Max(peak + excess * (0.45f / (1f + exLum * 2.5f)) + negAcc, Vector3.Zero);
        }

        private float TauCap(float tau)
        {
            if (tau <= TauKnee) return tau;
            float over = tau - TauKnee, span = TauMax - TauKnee;
            return TauKnee + span * (over / (over + span));
        }

        private static Vector3 CapSoft(Vector3 c, float knee, float cap)
        {
            float lum = 0.2126f * c.X + 0.7152f * c.Y + 0.0722f * c.Z;
            if (lum <= knee) return c;
            float over = lum - knee, span = cap - knee;
            float eff = knee + span * (over / (over + span));
            return c * (eff / lum);
        }

        private static Vector3 FogHueOf(Vector3 fogColor)
        {
            float fMax = MathF.Max(fogColor.X, MathF.Max(fogColor.Y, fogColor.Z));
            if (fMax <= 1e-4f) return Vector3.One;
            float fMin = MathF.Min(fogColor.X, MathF.Min(fogColor.Y, fogColor.Z));
            float fSat = Math.Clamp((fMax - fMin) / fMax, 0f, 1f);
            return Vector3.Lerp(Vector3.One, fogColor / fMax, 0.90f * fSat);
        }

        /// <summary><c>CxAirLamp</c>: the lit stage's falloff over the pair, its master gain, light.binreach's window,
        /// and wide-radius fill confinement past <paramref name="lampWide"/>.</summary>
        internal static float Lamp(Point lamp, Vector3 at, Vector2 pair = default, float lampWide = 10f, float lampHalo = 8f)
        {
            float dd = Vector3.DistanceSquared(lamp.At, at);
            float f2 = dd / MathF.Max(lamp.Reach * lamp.Reach, 1e-8f);
            if (f2 >= 1f) return 0f;
            float fade = 1f - f2, reach = AlloyLights.ReachUniform;
            if (reach > 0f)
            {
                float r2 = reach * reach;
                if (f2 > r2) return 0f;
                fade *= MathF.Min((r2 - f2) / (r2 * 0.3f), 1f);
            }
            if (!(pair.X > 0f)) pair = AlloyLights.Atten.X > 0f ? AlloyLights.Atten : Vector2.One;
            float att = Lighting.Gain.V * fade / (pair.X + pair.Y * f2);
            if (lampWide > 0f && lamp.Reach > lampWide)
            {
                float wide = Math.Clamp((lamp.Reach - lampWide) / lampWide, 0f, 1f);
                float confine = (lampWide / lamp.Reach) / (1f + dd / (lampHalo * lampHalo));
                att *= 1f + wide * (confine - 1f);
            }
            return att;
        }

        /// <summary><c>CxAirLampSeg</c>: exact segment-averaged point-light attenuation from <paramref name="p0"/> along <paramref name="dir"/> for <paramref name="span"/> metres.</summary>
        internal static float LampSeg(Point lamp, Vector3 p0, Vector3 dir, float span, Vector3 mid, Vector2 pair = default, float lampWide = 10f, float lampHalo = 8f)
        {
            if (span <= 0.05f) return Lamp(lamp, mid, pair, lampWide, lampHalo);
            float rr = lamp.Reach * lamp.Reach;
            if (rr <= 1e-8f) return 0f;
            float reach = AlloyLights.ReachUniform;
            float rMax2 = reach > 0f ? MathF.Min(reach * reach, 1f) : 1f;
            Vector3 toL = lamp.At - p0;
            float tProj = Vector3.Dot(toL, dir);
            float dPerp2 = MathF.Max(Vector3.Dot(toL, toL) - tProj * tProj, 0f);
            if (dPerp2 >= rr * rMax2) return 0f;
            float halfChord = MathF.Sqrt(MathF.Max(rr * rMax2 - dPerp2, 0f));
            float s0 = MathF.Max(0f, tProj - halfChord);
            float s1 = MathF.Min(span, tProj + halfChord);
            if (s1 <= s0) return 0f;
            float u0 = s0 - tProj, u1 = s1 - tProj;
            float tEval = Math.Clamp(tProj, s0, s1);
            float uEval = tEval - tProj;
            float ddEval = dPerp2 + uEval * uEval;
            float f2Eval = ddEval / rr;
            if (!(pair.X > 0f)) pair = AlloyLights.Atten.X > 0f ? AlloyLights.Atten : Vector2.One;
            float ay = MathF.Max(pair.Y, 1e-4f);
            float p = (pair.X * rr) / ay + dPerp2;
            float sp = MathF.Sqrt(MathF.Max(p, 1e-6f));
            float a = u0 / sp, b = u1 / sp, ab = a * b;
            float ip = (ab >= 0f ? MathF.Atan((b - a) / (1f + ab)) : MathF.Atan(b) - MathF.Atan(a)) / sp;
            float num = MathF.Max(rr - dPerp2, 0f);
            float att = Lighting.Gain.V * MathF.Max(((num + p) * ip - (u1 - u0)) / (ay * span), 0f);
            if (reach > 0f) att *= Math.Clamp((rMax2 - f2Eval) / (rMax2 * 0.3f), 0f, 1f);
            if (lampWide > 0f && lamp.Reach > lampWide)
            {
                float wide = Math.Clamp((lamp.Reach - lampWide) / lampWide, 0f, 1f);
                float confine = (lampWide / lamp.Reach) / (1f + ddEval / (lampHalo * lampHalo));
                att *= 1f + wide * (confine - 1f);
            }
            return att;
        }

        private static float LightLin(float c) => c > 0f ? MathF.Pow(c, AlloyLights.SrgbGamma) : c;

        /// <summary>What the eye at <paramref name="eye"/> keeps of <paramref name="surf"/> over the exact floor
        /// <paramref name="floor"/>: each of <paramref name="steps"/> samples lays its own column's air from that floor.</summary>
        internal float ExactKeep(Vector3 eye, Vector3 surf, Func<float, float, float> floor, int steps)
        {
            Vector3 ray = surf - eye;
            float dl = ray.Length() / steps, tau = 0f;
            for (int k = 0; k < steps; k++)
            {
                Vector3 p = eye + ray * ((k + 0.5f) / steps);
                GroundMist.Cell c = Cell((int)MathF.Floor(p.X - Head.X), (int)MathF.Floor(p.Y - Head.Y));
                float z = p.Z - floor(p.X, p.Y);
                tau += (c.Dust * Profile(z, c.Top) + c.Mist * Profile(z, Slab.W)) * Sigma * dl;
            }
            return MathF.Exp(-tau);
        }

        /// <summary><c>CxAirPhase</c>: the mist's phase at cosine <paramref name="c"/> between the way to the sun or moon and
        /// the eye's ray, its mean over the sphere 1.</summary>
        private float Phase(float c) => (1f - BackW) * Hg(c, PhaseG) + BackW * Hg(c, BackG);

        private static float Hg(float c, float g)
        {
            float d = MathF.Max(1f + g * g - 2f * g * c, 1e-4f);
            return (1f - g * g) / (d * MathF.Sqrt(d));
        }

        /// <summary>March the eye's ray from <paramref name="eye"/> to the surface <paramref name="surf"/>, using
        /// deterministic on-ray sub-stepped midpoints with slope-aware height spans (matching <c>cx_airdust_cs</c>;
        /// <paramref name="jitter"/> is retained for caller compatibility and ignored), lit through <paramref name="shadow"/>
        /// and seen through <paramref name="fog"/>: what it keeps of the surface and the light the air adds over it.</summary>
        internal (float Keep, Vector3 Added) March(Vector3 eye, Vector3 surf, Shine room, ReadOnlySpan<Point> lamps, float jitter = 0.5f,
                                                   Vector2 pair = default, Func<Vector3, float>? shadow = null,
                                                   Func<Vector3, Vector3, Vector3>? fog = null, bool sky = false,
                                                   Vector3 fogColor = default)
        {
            (float keep, Vector3 added, _) = MarchMeasured(eye, surf, room, lamps, jitter, pair, shadow, fog, sky, fogColor);
            return (keep, added);
        }

        /// <summary><see cref="March"/> with exact per-ray density, lamp-walk, and sun-shadow tap counts.</summary>
        internal (float Keep, Vector3 Added, MarchStats Stats) MarchMeasured(Vector3 eye, Vector3 surf, Shine room, ReadOnlySpan<Point> lamps,
                                                                             float jitter = 0.5f, Vector2 pair = default,
                                                                             Func<Vector3, float>? shadow = null,
                                                                             Func<Vector3, Vector3, Vector3>? fog = null, bool sky = false,
                                                                             Vector3 fogColor = default)
        {
            _ = jitter;
            int atCalls = 0, lampWalks = 0, shadowTaps = 0;
            Vector3 ray = surf - eye;
            float len = MathF.Min(ray.Length(), Far);
            if (Head.W < 0.5f || len <= 0f) return (1f, Vector3.Zero, default);
            Vector3 dir = Vector3.Normalize(ray);
            float t0 = 0f, t1 = len;
            if (MathF.Abs(dir.Z) > 1e-6f)
            {
                float ta = (Slab.X - eye.Z) / dir.Z, tb = (Slab.Y - eye.Z) / dir.Z;
                t0 = MathF.Max(t0, MathF.Min(ta, tb));
                t1 = MathF.Min(t1, MathF.Max(ta, tb));
            }
            else if (eye.Z < Slab.X || eye.Z > Slab.Y) return (1f, Vector3.Zero, default);
            if (t1 <= t0) return (1f, Vector3.Zero, default);
            int steps = Math.Clamp((int)MathF.Ceiling((t1 - t0) / Finest), Fewest, Steps);
            float dl = (t1 - t0) / steps;
            bool pitDown = !sky && dir.Z < -0.85f;
            int nearSub = Math.Clamp((int)MathF.Ceiling(dl), 1, NearSubMax);
            int farSub = Math.Clamp((int)MathF.Ceiling(dl), 1, SubMax);
            Span<float> rd = stackalloc float[Steps], rm = stackalloc float[Steps], midT = stackalloc float[Steps];
            Span<float> floorAt = stackalloc float[Steps], stepT0 = stackalloc float[Steps], stepT1 = stackalloc float[Steps], tallAt = stackalloc float[Steps];
            int first = -1, last = -1;
            for (int k = 0; k < steps; k++)
            {
                float sd = 0f, sm = 0f, stepFloor = 0f, stepT = 0f, stepW = 0f, stepTall = 0f, tLo = 1e9f, tHi = -1e9f, tBase = t0 + dl * k;
                bool nearStep = tBase < SplitFar;
                int nSub = nearStep ? nearSub : farSub, s = 0;
                float subDl = dl / nSub;
                bool refined = false;
                bool canSplit = nearStep && subDl > 0.8f;
                while (s < nSub)
                {
                    float tMid = tBase + subDl * (s + 0.5f);
                    Vector3 pm = eye + dir * tMid;
                    float dxSurf = surf.X - pm.X, dySurf = surf.Y - pm.Y;
                    float stepEndZ = pitDown && dxSurf * dxSurf + dySurf * dySurf < 0.25f ? surf.Z : 1e9f;
                    atCalls++;
                    (float d, float m) = AtCore(pm, dir, subDl, stepEndZ, pm.Z, 0f, slopeAware: true, allowSplit: !refined && canSplit, out bool split, out float fz, out float th);
                    if (split)
                    {
                        sd = 0f;
                        sm = 0f;
                        stepFloor = 0f;
                        stepT = 0f;
                        stepW = 0f;
                        stepTall = 0f;
                        tLo = 1e9f;
                        tHi = -1e9f;
                        nSub = Math.Clamp((int)MathF.Ceiling(1.5f * dl), nSub + 1, SplitMax);
                        subDl = dl / nSub;
                        s = 0;
                        refined = true;
                        continue;
                    }
                    d *= Sigma * subDl;
                    m *= Sigma * subDl;
                    float wAt = d + m;
                    if (wAt > 0f)
                    {
                        sd += d;
                        sm += m;
                        stepFloor += fz * wAt;
                        stepT += tMid * wAt;
                        stepW += wAt;
                        tLo = MathF.Min(tLo, MathF.Max(tMid - 0.5f * subDl, t0));
                        tHi = MathF.Max(tHi, MathF.Min(tMid + 0.5f * subDl, t1));
                        stepTall += SmoothStep(1.8f, 3.0f, th) * d;
                    }
                    s++;
                }
                rd[k] = sd;
                rm[k] = sm;
                if (stepW <= 0f) continue;
                floorAt[k] = stepFloor / stepW;
                midT[k] = stepT / stepW;
                stepT0[k] = tLo;
                stepT1[k] = tHi;
                tallAt[k] = stepTall / stepW;
                if (first < 0) first = k;
                last = k;
            }
            if (first < 0) return (1f, Vector3.Zero, new MarchStats(atCalls, lampWalks, shadowTaps));
            bool indoors = Slab.Z > 0.5f;
            Vector3 ambRaw = room.Ambient;
            Vector3 dusty = CapSoft(ambRaw, DustAmbKnee, DustAmbMax) * FogHueOf(fogColor);
            Vector3 added = Vector3.Zero;
            Vector3 sun = indoors ? Vector3.Zero : room.Diffuse * (SunShare * Phase(Vector3.Dot(room.Dir, dir)));
            float ambLum = MathF.Max(0.2126f * room.Ambient.X + 0.7152f * room.Ambient.Y + 0.0722f * room.Ambient.Z, AmbFloor);
            float sunLum = 0.2126f * sun.X + 0.7152f * sun.Y + 0.0722f * sun.Z;
            float sunCap = ambLum * SunRatio;
            float knee = 0.5f * sunCap;
            float over = MathF.Max(sunLum - knee, 0f);
            float eff = over > 0f ? knee + (sunCap - knee) * (over / (over + (sunCap - knee))) : sunLum;
            Vector3 groundSun = sunLum > 1e-6f ? sun * (eff / sunLum) : sun;
            float keep = 1f, tauSum = 0f;
            for (int k = first; k <= last; k++)
            {
                float tau = rd[k] + rm[k];
                if (tau <= 0f) continue;
                float prevTau = TauCap(tauSum);
                tauSum += tau;
                float stepTau = TauCap(tauSum) - prevTau;
                if (stepTau <= 0f) continue;
                Vector3 p = eye + dir * midT[k];
                float span = MathF.Max(stepT1[k] - stepT0[k], 0f);
                Vector3 p0 = eye + dir * stepT0[k];
                float eyeD = midT[k];
                Vector3 lamp = Vector3.Zero;
                if (lamps.Length > 0 && eyeD < LampFar)
                {
                    lampWalks++;
                    float distFade = eyeD > LampFade ? 1f - SmoothStep(LampFade, LampFar, eyeD) : 1f;
                    lamp = LampsOver(lamps, p, p0, dir, span, pair) * distFade;
                }
                float estFloor = floorAt[k], tall = tallAt[k];
                float shade = 0f;
                if (!indoors && (rm[k] > 0f || tall > 0f))
                {
                    if (shadow == null) shade = 1f;
                    else
                    {
                        int shSub = midT[k] >= ShFar ? 1 : Math.Clamp((int)MathF.Ceiling(span / ShStep), 1, ShMax);
                        if (shSub <= 1)
                        {
                            float zBase = MathF.Min(p.Z, estFloor + ShLift);
                            var shP = new Vector3(p.X, p.Y, zBase + (p.Z - zBase) * tall);
                            shadowTaps++;
                            shade = shadow(shP);
                        }
                        else
                        {
                            float shSum = 0f, shW = 0f, topRef = MathF.Max(Slab.W, 0.35f);
                            for (int j = 0; j < shSub; j++)
                            {
                                float tj = stepT0[k] + span * (j + 0.5f) / shSub;
                                Vector3 pj = eye + dir * tj;
                                float zBase = MathF.Min(pj.Z, estFloor + ShLift);
                                var sj = new Vector3(pj.X, pj.Y, zBase + (pj.Z - zBase) * tall);
                                float wj = (1f - tall) * MathF.Max(1f - MathF.Max(pj.Z - estFloor, 0f) / topRef, 0.05f) + tall;
                                shadowTaps++;
                                shSum += shadow(sj) * wj;
                                shW += wj;
                            }
                            shade = shSum / MathF.Max(shW, 1e-5f);
                        }
                    }
                }
                Vector3 skyCol = indoors ? ambRaw : room.Ambient + groundSun * shade;
                Vector3 dustScatter = CapSoft(Albedo * (dusty + lamp), DustLitKnee + (LitKnee - DustLitKnee) * tall, DustLitMax + (LitMax - DustLitMax) * tall);
                Vector3 mistScatter = CapSoft((indoors ? Albedo : MistAlbedo) * (skyCol + lamp), LitKnee, LitMax);
                Vector3 l = (rd[k] * dustScatter + rm[k] * mistScatter) / tau;
                float trans = MathF.Exp(-stepTau);
                added += keep * (1f - trans) * (fog?.Invoke(l, p) ?? l);
                keep *= trans;
                if (keep < 0.005f) break;
            }
            return (keep, added, new MarchStats(atCalls, lampWalks, shadowTaps));
        }
    }
}
