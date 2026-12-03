using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>A meadow's pollen glints by day. Oracle, by hand: the height a person looks at and the wind each
/// script sets.</summary>
internal static class AirMeadowApprovedExamples
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirMeadowApprovedExamples.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        PollenByDay(check);
        NoPollenAtNight(check);
        PollenDownwind(check);
        BlastPollen(check);
        PollenSwirls(check);
        log.Info(check.Ok ? "AirMeadowApprovedExamples.SelfCheck: passed" : "AirMeadowApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A meadow by day or by night, three still seconds after entry.</summary>
    private static void Field(bool night)
    {
        Enter(Meadow, Flat(), 0f, night);
        Go(3f, Vector2.Zero);
    }

    // Given a meadow in sunlight
    // When the player looks around them
    // Then pollen glints in the air.
    private static void PollenByDay(Checker check)
    {
        Field(false);
        int pollen = Within(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 8f);
        check.Expect(pollen > 0, $"E58 {pollen} grains of pollen float round the player by day (want some)");
    }

    // Given the same meadow at night
    // When the player looks around them
    // Then no pollen shows.
    private static void NoPollenAtNight(Checker check)
    {
        Field(true);
        check.Expect(AirScene.Particles(AirLayer.Pollen).Length == 0, $"E59 {AirScene.Particles(AirLayer.Pollen).Length} grains of pollen at night (want none)");
    }

    // Given pollen glinting over a meadow
    // When the wind is strong
    // Then the pollen drifts along the wind's direction, and a gust front crossing the field carries it along.
    private static void PollenDownwind(Checker check)
    {
        Field(false);
        Go(0.3f, Strong);
        Vector3 front = Drift(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 8f);
        Go(60f, Strong);
        Vector3 steady = Drift(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 8f);
        check.Expect(steady.X > 0f && steady.X > MathF.Abs(steady.Y), $"E129 in a steady strong wind the pollen drifts at {steady} (want along {Strong})");
        check.Expect(front.X > steady.X, $"E129 the front carries the pollen at {front.X:F3} m/s against {steady.X:F3} m/s steady (want carried along)");
    }

    // Given pollen in the air over a meadow
    // When a fireball detonates there
    // Then the pollen near the blast is thrown outward.
    private static void BlastPollen(Checker check)
    {
        var at = new Vector3(2f, 0f, Knee);
        Field(false);
        AirScene.Blast(at, 4f);
        Go(0.2f, Vector2.Zero);
        float outward = Outward(AirLayer.Pollen, at, 4f);
        check.Expect(outward > Slow, $"E132 the blast throws the pollen outward at {outward:F3} m/s (want thrown)");
    }

    // Given pollen around the player in a meadow
    // When they walk through it
    // Then pollen beside their path swirls aside and settles back.
    private static void PollenSwirls(Checker check)
    {
        Field(false);
        int before = Within(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 3f);
        DbId world = MistPartingApprovedExamples.World(), who = MistPartingApprovedExamples.Seat(world, new Vector3(-6f, 0f, 0f), true);
        Walk(world, who, new Vector3(-6f, 0f, 0f), new Vector3(6f, 0f, 0f), true, Pace(12f));
        float swirl = Fastest(AirLayer.Pollen, new Vector3(4f, 0f, 1f), 2f);
        Still(world, Frames(10f));
        float settled = Fastest(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 3f);
        int back = Within(AirLayer.Pollen, new Vector3(0f, 0f, 1f), 3f);
        MistPartingApprovedExamples.Drop(world, who);
        check.Expect(swirl > Slow, $"E133 the pollen beside the path swirls at {swirl:F3} m/s (want swirled aside)");
        check.Expect(settled < Slow && back >= (int)(0.8f * before) && before > 0, $"E133 ten seconds on it drifts at {settled:F3} m/s, {back} grains against {before} (want settled back)");
    }
}
