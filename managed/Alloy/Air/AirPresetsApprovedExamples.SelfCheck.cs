using System;
using System.Numerics;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>The five biome presets (<c>desert</c>, <c>frost</c>, <c>ash</c>, <c>swamp</c>, and <c>coastal</c>):
/// tileset &amp; terrain auto-detection, per-preset airborne grain dynamics, all-day swamp bog mist, place tinting,
/// and blast/toggle behaviour.</summary>
internal static class AirPresetsApprovedExamples
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirPresetsApprovedExamples.SelfCheck");
        using var switches = AirFixture.Switches.Force();
        try
        {
            Desert(check);
            Frost(check);
            Ash(check);
            Swamp(check);
            Coastal(check);
            DisabledHides(check);
        }
        finally
        {
            AirPlaces.Load(null);
            Unhold();
        }
        log.Info(check.Ok ? "AirPresetsApprovedExamples.SelfCheck: passed" : "AirPresetsApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void Desert(Checker check)
    {
        AirLook stock = LookOf(Plain("ttd01", 0, "Desert"));
        AirLook custom = LookOf(Plain("zcx21", 0, "Desert"));
        Hold((Air.Place.Key, "desert"));
        AirLook held = LookOf(Plain("ttr01", 0, "Grass"));
        Unhold();

        Enter(stock, Flat(), 0f, false);
        Go(2f, new Vector2(0.8f, 0f));
        float dust = Near(AirLayer.Dust, 0f, 0f, 4f);
        int sand = AirScene.Particles(AirLayer.Sand).Length;
        Vector4 tint = AirScene.GroundTint;
        check.Expect(stock.Place == AirPlace.Desert && custom.Place == AirPlace.Desert && held.Place == AirPlace.Desert,
            $"desert preset resolves from ttd01 ({stock.Place}), Desert corners ({custom.Place}), and cx.air.place=desert ({held.Place})");
        check.Expect(dust > 0f && sand > 0 && AirScene.HasAmbient && AirScene.HasDrift && tint.X > tint.Z,
            $"desert lays low sand veil ({dust:F3} m), {sand} grains, spindrift ({AirScene.HasDrift}), and warm tint {tint}");
    }

    private static void Frost(Checker check)
    {
        AirLook stock = LookOf(Plain("tti01", 0, "Floor"));
        Hold((Air.Place.Key, "frost"));
        AirLook held = LookOf(Plain("ttr01", 0, "Grass"));
        Unhold();

        Enter(stock, Flat(), 0f, false);
        Go(2f, Vector2.Zero);
        float dust = Near(AirLayer.Dust, 0f, 0f, 4f);
        Vector3 drift = Drift(AirLayer.Frost, new Vector3(0f, 0f, 4f), 26f);
        AirScene.Blast(new Vector3(0f, 0f, 4f), 8f);
        float outVel = Outward(AirLayer.Frost, new Vector3(0f, 0f, 4f), 8f);
        Vector4 tint = AirScene.GroundTint;
        check.Expect(stock.Place == AirPlace.Frost && held.Place == AirPlace.Frost,
            $"frost preset resolves from tti01 ({stock.Place}) and cx.air.place=frost ({held.Place})");
        check.Expect(dust > 0f && drift.Z < 0f && outVel > 0.1f && tint.Z > tint.X,
            $"frost lays cool snow veil ({dust:F3} m, tint {tint}), falling crystals (vz={drift.Z:F2}), and blast push ({outVel:F2} m/s)");
    }

    private static void Ash(Checker check)
    {
        AirLook inferno = LookOf(Plain("tii01", 0, "EvilCastle"));
        AirLook lavaDungeon = LookOf(Features("tde01", Interior, 4, _ => new[] { "Lava", "Floor", "Floor", "Floor" }, _ => new[] { "", "", "", "" }));
        AirLook plainDungeon = LookOf(Plain("tde01", Interior, "Floor"));

        Enter(inferno, Flat(), 0f, false);
        Go(2f, Vector2.Zero);
        float dust = Near(AirLayer.Dust, 0f, 0f, 4f);
        Vector4 tint = AirScene.GroundTint;
        int rising = 0, falling = 0;
        foreach (AirParticle p in AirScene.Particles(AirLayer.Embers))
        {
            if (p.Vel.Z > 0.1f) rising++;
            else if (p.Vel.Z < -0.05f) falling++;
        }
        check.Expect(inferno.Place == AirPlace.Ash && lavaDungeon.Place == AirPlace.Ash && plainDungeon.Place == AirPlace.Crypt,
            $"ash resolves for tii01 ({inferno.Place}) and lava dungeon ({lavaDungeon.Place}), leaving dry dungeon as {plainDungeon.Place}");
        check.Expect(dust > 0f && tint.W > 0f && rising > 0 && falling > 0,
            $"ash lays smoky haze ({dust:F3} m, glow={tint.W:F2}) with {rising} rising embers and {falling} falling ash flakes");
    }

    private static void Swamp(Checker check)
    {
        AirLook sewers = LookOf(Plain("tds01", Interior, "Floor"));
        AirLook bog = LookOf(Plain("zcx22", 0, "Swamp"));

        // Outdoor swamp in full DAYLIGHT still carries persistent low bog mist (thicker over water than dry walkways).
        Enter(bog, Stream(), 0f, night: false);
        Go(2f, Vector2.Zero);
        float onWater = Near(AirLayer.NightMist, 0f, 0f, 0.5f);
        float onLand = Near(AirLayer.NightMist, 12f, 0f, 2f);
        int spores = AirScene.Particles(AirLayer.Spores).Length;
        Vector4 tint = AirScene.GroundTint;

        // Outdoor night swamp packs both blinking fireflies (kind 5) and spores (kind 6); indoor sewers pack spores only.
        var packed = new AirPartRec[AirScene.MaxPackedParts];
        AirScene.Night(true);
        Go(0.5f, Vector2.Zero);
        int outCount = AirScene.PackAllParticles(packed);
        int outFireflies = 0, outSpores = 0;
        for (int i = 0; i < outCount; i++)
        {
            int k = (int)(packed[i].VelKind.W + 0.5f);
            if (k == 5) outFireflies++;
            else if (k == 6) outSpores++;
        }

        Lay(Room(), Vector3.Zero, true, 0f);
        AirScene.Enter(sewers, night: true, indoors: true);
        Go(0.5f, Vector2.Zero);
        int inCount = AirScene.PackAllParticles(packed);
        int inFireflies = 0, inSpores = 0;
        for (int i = 0; i < inCount; i++)
        {
            int k = (int)(packed[i].VelKind.W + 0.5f);
            if (k == 5) inFireflies++;
            else if (k == 6) inSpores++;
        }

        check.Expect(sewers.Place == AirPlace.Swamp && bog.Place == AirPlace.Swamp,
            $"swamp resolves for tds01 ({sewers.Place}) and Swamp corners ({bog.Place})");
        check.Expect(AirScene.Lies && onLand > 0f && onWater > onLand && spores > 0 && tint.Y > tint.X,
            $"daytime swamp lays bog mist (land={onLand:F3} m, water={onWater:F3} m, tint={tint}) and {spores} spores");
        check.Expect(outFireflies > 0 && outSpores > 0 && inFireflies == 0 && inSpores > 0,
            $"outdoor night swamp packs {outFireflies} fireflies + {outSpores} spores, indoor tds01 packs {inFireflies} fireflies + {inSpores} spores");
    }

    private static void Coastal(Checker check)
    {
        AirLook ship = LookOf(Plain("tss13", 0, "Water"));
        AirLayer day = ship.Layers(false), night = ship.Layers(true);

        Enter(ship, Quay(), 0f, false);
        Go(2f, new Vector2(0.5f, 0f));
        float dust = Near(AirLayer.Dust, 0f, 0f, 4f);
        int spray = AirScene.Particles(AirLayer.Spray).Length;
        Vector4 tint = AirScene.GroundTint;
        check.Expect(ship.Place == AirPlace.Coastal && day == (AirLayer.Dust | AirLayer.Spray) && night == (AirLayer.Dust | AirLayer.Spray | AirLayer.NightMist),
            $"coastal resolves for tss13 ({ship.Place}) with day={day}, night={night}");
        check.Expect(dust > 0f && spray > 0 && tint.Z > tint.X,
            $"coastal lays sea mist ({dust:F3} m, tint={tint}) and {spray} spray droplets");
    }

    private static void DisabledHides(Checker check)
    {
        Enter(LookOf(Plain("tii01", 0, "EvilCastle")), Flat(), 0f, false);
        Go(1f, Vector2.Zero);
        bool before = AirScene.HasAmbient && AirScene.HasParticles && AirScene.Lies;
        Air.Enabled.V = false;
        Go(0.1f, Vector2.Zero);
        bool after = AirScene.HasAmbient || AirScene.HasParticles || AirScene.Lies;
        Air.Enabled.V = true;
        check.Expect(before && !after, $"turning Air off hides active preset layers (before={before}, after={after})");
    }
}
