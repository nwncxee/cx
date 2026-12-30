using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary>What the air hears of the emitters: a blast throws the pollen of a meadow away from it, and what flies past takes it along. Oracle,
    /// by hand: where the pollen has to go.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void AirHearsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterSim.AirHearsSelfCheck");
        using var switches = AirFixture.Switches.Force();
        try
        {
            Reset();
            Meadows();
            float before = Outward(AirLayer.Pollen, Vector3.Zero, 4f);
            Detonate("cx_fireball", 4f);
            Go(0.2f, Vector2.Zero);
            float after = Outward(AirLayer.Pollen, Vector3.Zero, 4f);
            check.Expect(before < Slow && after > Slow, $"a blast throws the pollen outward at {after:F3} m/s, which drifted at {before:F3} (want thrown)");

            foreach (float way in (float[])[1f, -1f])
            {
                Reset();
                Meadows();
                ModelDef bolt = LitExplModel("cx_custom_bolt", 7f, 1f);
                DbId obj = SeatBlast(bolt, out int first);
                int blast = first + 1, s = BlastSlot(blast);
                // it bursts at 0.25 s, which is not met before it is plain that it flies
                AnimDef anim = BlastAnim("detonate", "detonate");
                for (int k = -10; k <= 10; k++) StepPlaced(obj, blast, s, new Vector3(way * 0.4f * k, 0f, Knee), anim, k < -7 ? 0f : 0.1f, k < -7 ? 0.05f : 0.3f, 0.016f);
                UnseatBlast(obj, first, bolt.Nodes.Length);
                Go(0.05f, Vector2.Zero);
                float along = 0f;
                int swirled = 0;
                foreach (AirParticle p in AirScene.Particles(AirLayer.Pollen))
                    if (p.Vel.Length() > Slow) { along += way * p.Vel.X; swirled++; }
                check.Expect(swirled > 0 && along / swirled > Slow, $"what flies at 25 m/s takes the {swirled} grains about its way along at {along / swirled:F3} m/s (want some, {way} its way)");
            }
        }
        finally
        {
            Reset();
            GroundMist.Reset();
            AirScene.Reset();
        }
        log.Info(check.Ok ? "EmitterSim.AirHearsSelfCheck: passed" : "EmitterSim.AirHearsSelfCheck: FAILED");

        static void Meadows()
        {
            Enter(Meadow, Flat(), 0f, night: false);
            Go(3f, Vector2.Zero);
        }
    }
}
