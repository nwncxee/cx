using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary>A blast blows the mist out, and it rolls back: an Explosion emitter seated and burst through the walk's
    /// own detonate event and <c>ExplosionBirth</c>, its radius the emitter's blast radius. Oracle, by hand: area fog 10's floor read before the
    /// blast, against the mist inside the radius and a metre past it.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool MistBlastSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterSim.MistBlastApprovedExamples.SelfCheck");
        using var switches = MistFixture.Switches.Force();
        try
        {
            Reset();
            Fireball(check);
            Reset();
            OtherBlast(check);
            Reset();
            WindyBlast(check);
            Reset();
            ProjectileSkipsShockwave(check);
            Reset();
            CrossfadeAndTeleportBlast(check);
        }
        finally
        {
            Reset();
            AirScene.Reset();
        }
        log.Info(check.Ok ? "EmitterSim.MistBlastApprovedExamples.SelfCheck: passed" : "EmitterSim.MistBlastApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Seat <paramref name="model"/> at the origin, its own Explosion emitter's blast radius
    /// <paramref name="radius"/>, and play one frame of an animation whose "detonate" event bursts it. Free it after.</summary>
    private static void Detonate(string model, float radius)
    {
        ModelDef m = BlastModel(model, false);
        m.Nodes[1].Emitter!.BlastRadius = radius;
        DbId obj = SeatBlast(m, out int first);
        if (first < 0) return;
        int blast = first + 1, s = BlastSlot(blast);
        BlastFrame(obj, blast, s, BlastAnim("detonate", "detonate"), 0f, 0.3f);
        UnseatBlast(obj, first, m.Nodes.Length);
    }

    /// <summary>Seat <paramref name="model"/> with a reference node whose own Explosion child, blast radius
    /// <paramref name="radius"/>, is the emitter its "detonate" event bursts. Free it after.</summary>
    private static void DetonateChild(string model, float radius)
    {
        ModelDef m = BlastModel(model, false), sub = BlastModel(model + "_sub", false);
        m.Nodes[1].Emitter!.BlastRadius = 0f;
        DbId obj = SeatReach(m, sub, out int first);
        if (first < 0) return;
        m.Nodes[RefKid].Emitter!.BlastRadius = radius;
        int kid = first + RefKid, s = BlastSlot(kid);
        BlastFrame(obj, kid, s, BlastAnim("detonate", "detonate"), 0f, 0.3f);
        UnseatBlast(obj, first, ReachParts);
    }

    /// <summary>The mean depth on a ring of <paramref name="r"/> around the origin, eight points.</summary>
    private static float Ring(float r)
    {
        float sum = 0f;
        for (int k = 0; k < 8; k++) sum += GroundMist.At(r * MathF.Cos(k * MathF.PI / 4f), r * MathF.Sin(k * MathF.PI / 4f));
        return sum / 8f;
    }

    /// <summary>Flat ground under area fog 10, settled a second; returns the floor.</summary>
    private static float Floor()
    {
        Fogged(Flat(), Vector3.Zero);
        Run(1f, Vector2.Zero);
        return GroundMist.At(0.5f, 0.5f);
    }

    private static void Fireball(Checker check)
    {
        float floor = Floor();

        // Given ground mist around a point
        // When a fireball detonates there
        // Then the mist within the blast's radius thins at once and thickens just outside it
        Detonate("cx_fireball", 5f);
        GroundMist.Step(Frame, Vector2.Zero);
        float inside = MistFixture.Near(0f, 0f, 2f), outside = Ring(6f);
        check.Expect(floor > 0f && inside < floor * 0.5f, $"E1 a frame after the fireball the mist inside lies {inside:F4} m, the floor {floor:F4} (want under half, of some)");
        check.Expect(outside > floor, $"E1 a metre past the radius it lies {outside:F4} m, the floor {floor:F4} (want thicker)");

        // Given that cleared ring
        // When ten seconds pass
        // Then the mist has flowed back over the blast point
        Run(10f, Vector2.Zero);
        float back = GroundMist.At(0.5f, 0.5f);
        check.Expect(inside < floor * 0.5f && back >= floor * 0.9f,
            $"E3 10 s after a cleared ring ({inside:F4} m) the blast point holds {back:F4} m (want at least 90% of the {floor:F4} m floor)");
    }

    private static void OtherBlast(Checker check)
    {
        float floor = Floor();

        // Given ground mist around a point
        // When a detonation other than a fireball goes off there
        // Then the mist within its radius thins the same way
        DetonateChild("cx_holyblast", 3f);
        GroundMist.Step(Frame, Vector2.Zero);
        float inside = MistFixture.Near(0f, 0f, 1f);
        check.Expect(floor > 0f && inside < floor * 0.5f, $"E2 a frame after the other blast the mist inside lies {inside:F4} m, the floor {floor:F4} (want under half, of some)");
    }

    private static void WindyBlast(Checker check)
    {
        float floor = Floor();
        GroundMist.Place(new Vector3(-15f, 0f, 0f), 3f, 1f);
        Vector2 was = Centroid(60f, floor, out _);

        // Given high wind and a cleared ring
        // When ten seconds pass
        // Then the mist has closed over the blast point and drifts downwind again
        Detonate("cx_fireball", 5f);
        GroundMist.Step(Frame, HighWindX);
        float cleared = MistFixture.Near(0f, 0f, 2f);
        Run(10f, HighWindX);
        float back = GroundMist.At(0.5f, 0.5f);
        Vector2 now = Centroid(60f, floor, out float m);
        check.Expect(cleared < floor * 0.5f && back >= floor * 0.9f,
            $"E4 in high wind a ring cleared to {cleared:F4} m holds {back:F4} m after 10 s (want cleared, then at least 90% of the {floor:F4} m floor)");
        check.Expect(m > 0f && now.X - was.X > 1f, $"E4 the mist upwind moved {now.X - was.X:F3} m downwind over those 10 s (want over 1 m)");
    }

    private static void ProjectileSkipsShockwave(Checker check)
    {
        string wasQuality = Air.Quality.V;
        Air.Quality.V = Air.Levels[1];
        try
        {
            float floor = Floor();
            AirScene.Enter(new AirLook(AirPlace.Crypt, false, false, false), night: false, indoors: true);

            // Traveling projectile (vpr_fireball) must NOT stamp GroundMist or spawn a GPU shockwave on its detonate events.
            Detonate("vpr_fireball", 7f);
            GroundMist.Step(Frame, Vector2.Zero);
            float afterProj = MistFixture.Near(0f, 0f, 2f);
            int projWaves = AirScene.ActiveWaveCount;

            // Stationary explosion (vff_explfire) with an AuroraLight01 tint DOES blast mist and spawn a warm glowing shockwave.
            ModelDef expl = LitExplModel("vff_explfire", 11f, 1f);
            DbId obj = SeatBlast(expl, out int first);
            if (first >= 0)
            {
                int blast = first + 1, s = BlastSlot(blast);
                BlastFrame(obj, blast, s, BlastAnim("detonate", "detonate"), 0f, 0.3f);
                UnseatBlast(obj, first, expl.Nodes.Length);
            }
            GroundMist.Step(Frame, Vector2.Zero);
            float afterExpl = MistFixture.Near(0f, 0f, 2f);
            Span<Vector4> pos = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> param = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> tint = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachA = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachB = stackalloc Vector4[AirScene.MaxWaves];
            int explWaves = AirScene.PackWaves(pos, param, tint, reachA, reachB);

            check.Expect(afterProj == floor && projWaves == 0,
                $"vpr_fireball projectile skips shockwave & blast (mist={afterProj:F4} vs floor={floor:F4}, waves={projWaves})");
            check.Expect(afterExpl < floor * 0.5f && explWaves == 1 && tint[0].X > tint[0].Y && tint[0].Y > tint[0].Z,
                $"vff_explfire detonation blasts mist ({afterExpl:F4}) and spawns 1 warm tinted wave (waves={explWaves}, tint={tint[0].X:F2},{tint[0].Y:F2},{tint[0].Z:F2})");
        }
        finally
        {
            Air.Quality.V = wasQuality;
            GroundMist.Reset();
            AirScene.Reset();
        }
    }

    private static void CrossfadeAndTeleportBlast(Checker check)
    {
        string wasQuality = Air.Quality.V;
        Air.Quality.V = Air.Levels[1];
        try
        {
            Span<Vector4> pos = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> param = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> tint = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachA = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachB = stackalloc Vector4[AirScene.MaxWaves];

            // 1. Real vff_explfire crossfade shape: rest EmBirthRate = 0, animated to 1 under 0.008 smoothstep weight,
            // plus a follow-up detonate 0.10 s later that coalesces without rewinding the expanding front.
            float floor = Floor();
            AirScene.Enter(new AirLook(AirPlace.Crypt, false, false, false), night: false, indoors: true);
            AirScene.Step(1f, Vector2.Zero);

            ModelDef ring = LitExplModel("vff_explfire", 11f, 0f);
            DbId obj = SeatBlast(ring, out int first);
            float afterCross = floor, r0 = 0f, rPre = 0f, rCoalesced = 0f, targetR = 0f;
            int crossWaves = 0, coalescedWaves = 0;
            bool warm = false;
            if (first >= 0)
            {
                int blast = first + 1, s = BlastSlot(blast);
                DbEmitterChannels.Write(blast, Ctl.EmBirthRate, new Vector4(1f, 0f, 0f, 0f), 0.008f);
                BlastFrame(obj, blast, s, BlastAnim("detonate", "detonate"), 0f, 0.3f);
                GroundMist.Step(Frame, Vector2.Zero);
                afterCross = MistFixture.Near(0f, 0f, 2f);
                crossWaves = AirScene.PackWaves(pos, param, tint, reachA, reachB);
                if (crossWaves > 0)
                {
                    r0 = pos[0].W;
                    targetR = param[0].X;
                    warm = tint[0].X > tint[0].Y && tint[0].Y > tint[0].Z;
                }
                AirScene.Step(0.10f, Vector2.Zero);
                if (AirScene.PackWaves(pos, param, tint, reachA, reachB) > 0) rPre = pos[0].W;
                BlastFrame(obj, blast, s, BlastAnim("detonate", "detonate"), 0.3f, 0.4f);
                BlastFrame(obj, blast, s, BlastAnim("detonate", "detonate"), 0.4f, 0.6f);
                coalescedWaves = AirScene.PackWaves(pos, param, tint, reachA, reachB);
                if (coalescedWaves > 0) rCoalesced = pos[0].W;
                DbEmitterChannels.Forget(blast);
                UnseatBlast(obj, first, ring.Nodes.Length);
            }
            check.Expect(afterCross < floor * 0.5f && crossWaves == 1 && targetR > 9f && warm,
                $"vff_explfire crossfaded EmBirthRate still blasts mist ({afterCross:F4}) and spawns warm shockwave (waves={crossWaves}, targetR={targetR:F2})");
            check.Expect(coalescedWaves == 1 && rPre > r0 && rCoalesced >= rPre,
                $"repeated detonate coalesces monotonically without rewinding rFront ({r0:F2} -> {rPre:F2} -> {rCoalesced:F2})");

            // 2. One-frame spawn teleport from origin to target must NOT be misclassified as a projectile.
            Reset();
            Floor();
            AirScene.Enter(new AirLook(AirPlace.Crypt, false, false, false), night: false, indoors: true);
            AirScene.Step(1f, Vector2.Zero);
            ModelDef tp = LitExplModel("vff_explfire", 11f, 1f);
            obj = SeatBlast(tp, out first);
            int tpWaves = 0;
            if (first >= 0)
            {
                int blast = first + 1, s = BlastSlot(blast);
                AnimDef anim = BlastAnim("detonate", "detonate");
                StepPlaced(obj, blast, s, Vector3.Zero, anim, 0f, 0.1f, 1f / 60f);
                StepPlaced(obj, blast, s, new Vector3(20f, 15f, 0f), anim, 0.1f, 0.3f, 1f / 60f);
                tpWaves = AirScene.ActiveWaveCount;
                UnseatBlast(obj, first, tp.Nodes.Length);
            }
            check.Expect(tpWaves == 1, $"1-frame spawn teleport still launches shockwave (waves={tpWaves})");

            // 3. Non-vpr_ sustained fast motion (25 m/s over >= 2 frames) classifies as a projectile wake instead.
            Reset();
            Floor();
            AirScene.Enter(new AirLook(AirPlace.Crypt, false, false, false), night: false, indoors: true);
            AirScene.Step(1f, Vector2.Zero);
            ModelDef bolt = LitExplModel("cx_custom_bolt", 7f, 1f);
            obj = SeatBlast(bolt, out first);
            int boltWaves = -1, boltWakes = 0;
            if (first >= 0)
            {
                int blast = first + 1, s = BlastSlot(blast);
                AnimDef anim = BlastAnim("detonate", "detonate");
                StepPlaced(obj, blast, s, new Vector3(0f, 0f, 0.5f), anim, 0f, 0.05f, 0.016f);
                StepPlaced(obj, blast, s, new Vector3(0.4f, 0f, 0.5f), anim, 0.05f, 0.10f, 0.016f);
                StepPlaced(obj, blast, s, new Vector3(0.8f, 0f, 0.5f), anim, 0.10f, 0.30f, 0.016f);
                boltWaves = AirScene.ActiveWaveCount;
                boltWakes = AirScene.ActiveWakeCount;
                UnseatBlast(obj, first, bolt.Nodes.Length);
            }
            check.Expect(boltWaves == 0 && boltWakes >= 1,
                $"sustained custom projectile skips shockwave and records wake (waves={boltWaves}, wakes={boltWakes})");
        }
        finally
        {
            Air.Quality.V = wasQuality;
            GroundMist.Reset();
            AirScene.Reset();
        }
    }

    private static ModelDef LitExplModel(string name, float blastRadius, float birthRate)
    {
        ModelDef expl = BlastModel(name, false);
        NodeDef emit = expl.Nodes[1];
        emit.Emitter!.BlastRadius = blastRadius;
        emit.Controllers = new[] { Ctl1(Ctl.EmBirthRate, birthRate), Ctl1(Ctl.EmLifeExp, 2f) };
        var lightNode = new NodeDef
        {
            Name = "AuroraLight01", Index = 2, Parent = 0, Kind = NodeKind.Light,
            Controllers = new[] { Ctl3(Ctl.LightColor, 1f, 0.75f, 0f) },
            Light = new LightDef(),
        };
        expl.Nodes = new[] { expl.Nodes[0], emit, lightNode };
        expl.Nodes[0].Children = new[] { 1, 2 };
        expl.NodeByName["AuroraLight01"] = 2;
        return expl;
    }

    private static void StepPlaced(DbId obj, int part, int s, Vector3 pos, AnimDef anim, float from, float to, float dt)
    {
        SceneDb.PartWorld[part] = Matrix4x4.CreateTranslation(pos);
        DbAnim.FireEventsForCheck(obj, anim, from, to);
        Emitter e = default;
        if (!FillDb(part, ref e)) return;
        e.M = _tab[s].Mut;
        StepOne(ref _tab[s], ref e, dt);
        _tab[s].Mut = e.M;
    }
}
