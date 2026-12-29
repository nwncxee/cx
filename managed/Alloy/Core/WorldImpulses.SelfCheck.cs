using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

internal static partial class WorldImpulses
{
    /// <summary>Off-device self-check for the global world impulse field: independence from <see cref="Air.Enabled"/>,
    /// shockwave expansion/coalescing/cap/prev-frame snapshot, combat hits &amp; swings, CPU cloth &amp; particle velocity
    /// fields, scene-change cleanup, UBO packing, and embedded consumer shader wiring.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WorldImpulses.SelfCheck");
        bool wasOn = Enabled.V, wasCombat = Combat.V, wasAirOn = Air.Enabled.V;
        float wasStr = Strength.V, wasGrass = Grass.V, wasCloth = Cloth.V, wasWater = Water.V, wasPart = Particles.V, wasWx = Weather.V;
        try
        {
            Enabled.SetTransient(true);
            Combat.SetTransient(true);
            Strength.SetTransient(1f);
            Grass.SetTransient(1f);
            Cloth.SetTransient(1f);
            Water.SetTransient(1f);
            Particles.SetTransient(1f);
            Weather.SetTransient(1f);
            Air.Enabled.SetTransient(false);
            Reset();

            // 0. A non-finite radius or position (a model's emitter can carry one) seats neither a wave nor a wake.
            Blast(Vector3.Zero, float.NaN);
            Blast(new Vector3(float.NaN, 0f, 0f), 6f);
            Blast(new Vector3(0f, 0f, float.PositiveInfinity), 6f);
            ProjectileWake(new Vector3(0f, 0f, float.NaN), new Vector3(1f, 0f, 1f), default);
            WalkerWake(new Vector3(float.NaN, 0f, 0f), new Vector3(1f, 0f, 0f));
            check.Expect(ActiveWaveCount == 0 && ActiveWakeCount == 0,
                $"non-finite impulses are dropped (waves={ActiveWaveCount}, wakes={ActiveWakeCount})");

            // 1. Works globally even when Air is off.
            Blast(new Vector3(0f, 0f, 0f), 6f, new Vector3(1f, 0.5f, 0.1f), 1f);
            ProjectileWake(new Vector3(5f, 0f, 1f), new Vector3(6.5f, 0f, 1f), new Vector3(0.2f, 0.6f, 1f));
            PackBlock(out ImpulseBlock b0);
            check.Expect(ActiveWaveCount == 1 && ActiveWakeCount == 1
                      && b0.Counts.X == 1 && b0.Counts.Y == 1 && (b0.Counts.W & 1) == 0
                      && b0.Scale.Y == 1f && b0.Scale.Z == 1f && b0.Scale.W == 1f,
                $"impulses run globally with Air off (waves={b0.Counts.X}, wakes={b0.Counts.Y}, airFlag={b0.Counts.W})");

            // 2. Monotonic expansion and exact previous-frame snapshot for grass CX_MOTION.
            float r0 = b0.WavePos[0].W;
            Step(0.12f);
            PackBlock(out ImpulseBlock b1);
            float r1 = b1.WavePos[0].W;
            float prevR1 = b1.PrevWavePos[0].W;
            check.Expect(b1.Counts.Z == 1 && MathF.Abs(prevR1 - r0) < 1e-4f && r1 > r0,
                $"shockwave expands monotonically ({r0:F2} -> {r1:F2}) and preserves previous-frame front ({prevR1:F2})");

            // 3. CPU cloth and particle fields push radially outward near the wavefront and vanish far away.
            Vector3 nearFront = new(r1, 0f, 0.5f);
            Vector3 clothV = SampleClothVelocity(nearFront);
            Vector3 farClothV = SampleClothVelocity(new Vector3(r1 + 20f, 0f, 0.5f));
            Vector3 partD = SampleParticleDisplacement(nearFront, 0.016f);
            check.Expect(clothV.X > 1f && MathF.Abs(clothV.Y) < 0.05f && farClothV == Vector3.Zero,
                $"cloth velocity pushes outward at wavefront ({clothV.X:F2} m/s) and is zero far away");
            check.Expect(partD.X > 0.01f && MathF.Abs(partD.Y) < 1e-3f,
                $"particle displacement pushes outward along wavefront ({partD.X:F4} m/frame)");

            // Scaling knobs take effect immediately.
            Cloth.SetTransient(0f);
            Particles.SetTransient(0f);
            check.Expect(SampleClothVelocity(nearFront) == Vector3.Zero && SampleParticleDisplacement(nearFront, 0.016f) == Vector3.Zero,
                "per-system cloth and particle scales mute their samplers at 0");
            Cloth.SetTransient(1f);
            Particles.SetTransient(1f);

            // Air gust availability drops inside the active blast zone and remains full far away.
            float gustInside = GustMaskAt(new Vector2(r1 * 0.5f, 0f));
            float gustOutside = GustMaskAt(new Vector2(40f, 0f));
            check.Expect(gustInside < 0.25f && gustOutside > 0.99f,
                $"gust mask suppresses Air gusts inside blast zone ({gustInside:F3}) and leaves far area clear ({gustOutside:F3})");

            // Expiry after 10 seconds restores full gust availability.
            for (int k = 0; k < 40; k++) Step(0.25f);
            check.Expect(ActiveWaveCount == 0 && ActiveWakeCount == 0 && !HasActive && GustMaskAt(Vector2.Zero) == 1f,
                $"waves and wakes retire cleanly after 10 s and restore gust availability (waves={ActiveWaveCount}, wakes={ActiveWakeCount})");

            // 3b. Source spell / model self-exclusion (e.g. Ice Storm shards do not deflect their sibling shards).
            uint iceHash = ModelHash("vfx_imp_frost_l");
            uint iceHashUpper = ModelHash("VFX_IMP_FROST_L");
            Blast(Vector3.Zero, 6f, new Vector3(0.5f, 0.8f, 1f), 1f, sourceObj: 0x42u, sourceModel: iceHash);
            Step(0.10f);
            PackBlock(out ImpulseBlock bIce);
            Vector3 iceFront = new(bIce.WavePos[0].W, 0f, 0.5f);
            Vector3 selfByObj = SampleParticleDisplacement(iceFront, 0.016f, excludeObj: 0x42u);
            Vector3 selfByModel = SampleParticleDisplacement(iceFront, 0.016f, excludeModel: iceHashUpper);
            Vector3 unrelated = SampleParticleDisplacement(iceFront, 0.016f, excludeObj: 0x99u, excludeModel: ModelHash("vfx_smoke"));
            check.Expect(iceHash != 0u && iceHash == iceHashUpper
                      && selfByObj == Vector3.Zero && selfByModel == Vector3.Zero && unrelated.X > 0.01f,
                $"source object/model self-exclusion zeroes sibling particle push (byObj={selfByObj.X:F4}, byModel={selfByModel.X:F4}, unrelated={unrelated.X:F4})");
            Reset();

            // 4. Coalescing, small-pop rejection, and capacity cap.
            Blast(Vector3.Zero, 7f, new Vector3(1f, 0.6f, 0.1f), 1f);
            Step(0.05f);
            Blast(new Vector3(0.8f, 0.4f, 0f), 10f, new Vector3(1f, 0.8f, 0.2f), 1f);
            Blast(new Vector3(15f, 0f, 0f), 0.3f, new Vector3(1f, 0.5f, 0f), 1f);
            PackBlock(out ImpulseBlock bm);
            check.Expect(bm.Counts.X == 1 && bm.WaveParam[0].X > 8.5f,
                $"nearby detonations coalesce into 1 upgraded wave (count={bm.Counts.X}, targetR={bm.WaveParam[0].X:F2}) and 0.3 m pop is ignored");
            for (int i = 0; i < 12; i++) Blast(new Vector3(-60f + i * 12f, 0f, 0f), 5f);
            check.Expect(ActiveWaveCount == MaxSlots, $"wave ring buffer caps at MaxSlots={MaxSlots} (got {ActiveWaveCount})");

            // 5. Combat hits (light vs heavy/crit), weapon swings, and walker-wake bitmask packing.
            Reset();
            WalkerWake(new Vector3(-15f, 0f, 0f), new Vector3(-14.2f, 0f, 0f));
            ProjectileWake(new Vector3(-8f, 0f, 0f), new Vector3(-6.5f, 0f, 0f), new Vector3(1f, 0.5f, 0.1f));
            CombatHit(new Vector3(2f, 3f, 0f), Vector2.UnitX, 0.3f);
            PackBlock(out ImpulseBlock bWakeMask);
            int walkerBits = (bWakeMask.Counts.W >> 8) & 0xFF;
            check.Expect(bWakeMask.Counts.Y == 3 && (bWakeMask.Counts.W & 1) == 0 && walkerBits == 0b001,
                $"PackBlock marks only walker wake slots in Counts.W bits 8..15 (wakes={bWakeMask.Counts.Y}, flags=0x{bWakeMask.Counts.W:X})");

            // 5b. Attached creature pieces (head/helmet/cloak/VFX carrying ObjFlag.Creature) must not emit walker wakes.
            Reset();
            DbId body = SceneDb.Objects.Alloc();
            DbId hat = SceneDb.Objects.Alloc();
            try
            {
                DbFeed.InitObject(body.Index);
                DbFeed.InitObject(hat.Index);
                SceneDb.ObjFlags[body.Index] = ObjFlag.Creature;
                SceneDb.ObjFlags[hat.Index] = ObjFlag.Creature;
                SceneDb.SetAttachTo(hat.Index, body);
                SceneDb.ObjMistPrev[hat.Index] = new Vector3(0f, 0f, 1.7f);
                SceneDb.ObjWorld[hat.Index] = Matrix4x4.CreateTranslation(0.4f, 0f, 1.7f);
                DbAnim.MovedMist(hat.Index);
                int hatWakes = ActiveWakeCount;
                SceneDb.ObjMistPrev[body.Index] = new Vector3(0f, 0f, 0f);
                SceneDb.ObjWorld[body.Index] = Matrix4x4.CreateTranslation(0.4f, 0f, 0f);
                DbAnim.MovedMist(body.Index);
                int bodyWakes = ActiveWakeCount;
                check.Expect(hatWakes == 0 && bodyWakes == 1,
                    $"DbAnim.MovedMist skips attached creature children (hatWakes={hatWakes}, rootWakes={bodyWakes})");
            }
            finally
            {
                SceneDb.SetAttachTo(hat.Index, default);
                SceneDb.ObjFlags[hat.Index] = 0;
                SceneDb.ObjFlags[body.Index] = 0;
                SceneDb.Objects.Free(hat);
                SceneDb.Objects.Free(body);
            }

            Reset();
            CombatHit(new Vector3(2f, 3f, 0f), Vector2.UnitX, 0.3f);
            int lightWaves = ActiveWaveCount, lightWakes = ActiveWakeCount;
            CombatHit(new Vector3(10f, 3f, 0f), Vector2.UnitY, 1.1f);
            int heavyWaves = ActiveWaveCount, heavyWakes = ActiveWakeCount;
            WeaponSwing(new Vector3(-5f, 0f, 0f), Vector2.UnitY);
            int swingWakes = ActiveWakeCount;
            check.Expect(lightWaves == 0 && lightWakes == 1 && heavyWaves == 1 && heavyWakes == 2 && swingWakes == 3,
                $"combat hits emit directional wakes (light={lightWaves}w/{lightWakes}k, heavy={heavyWaves}w/{heavyWakes}k, swing={swingWakes}k)");

            Reset();
            Combat.SetTransient(false);
            CombatHit(Vector3.Zero, Vector2.UnitX, 1.2f);
            WeaponSwing(Vector3.Zero, Vector2.UnitY);
            check.Expect(ActiveWaveCount == 0 && ActiveWakeCount == 0,
                "impulses.combat=0 suppresses combat hit and swing impulses");
            Combat.SetTransient(true);

            // 6. Scene transition clears live impulses; master off clears immediately.
            Reset();
            var sceneA = new DbId(0x901u);
            var sceneB = new DbId(0x902u);
            Frame(sceneA, 1, 0.016f);
            Blast(Vector3.Zero, 6f);
            check.Expect(ActiveWaveCount == 1, "wave stays active within same scene");
            Frame(sceneB, 2, 0.016f);
            check.Expect(ActiveWaveCount == 0 && ActiveWakeCount == 0, "scene change clears previous area's impulses");

            Blast(Vector3.Zero, 6f);
            Enabled.SetTransient(false);
            Step(0.016f);
            check.Expect(ActiveWaveCount == 0 && !HasActive, "impulses.enabled=0 clears and halts impulses");

            // 7. Embedded consumer shaders expand CxImpulses and call their evaluators (no fiery cylinder glow).
            check.Expect(ShaderSource.Get("cx_grass_vhead.glsl").Contains("uniform CxImpulses", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_grass_vmain.glsl").Contains("CxImpGrassPush(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_grass_vmain.glsl").Contains("CxImpGustMask(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_gblade_vhead.glsl").Contains("uniform CxImpulses", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_gblade_vmain.glsl").Contains("CxImpGrassPush(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_gblade_vmain.glsl").Contains("CxImpGustMask(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_water_fhead.glsl").Contains("uniform CxImpulses", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_water_fmain.glsl").Contains("CxImpWaterRipple(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_wx_place.glsl").Contains("CxImpWeatherDisplace(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_vfog_cs.glsl").Contains("CxImpFogDensity(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_resolve_f.glsl").Contains("CxImpAirRip(", StringComparison.Ordinal)
                      && ShaderSource.Get("cx_airdust_cs.glsl").Contains("uniform CxImpulses", StringComparison.Ordinal)
                      && !ShaderSource.Get("cx_airdust_cs.glsl").Contains("CxAirWaveGlowAt", StringComparison.Ordinal),
                "grass, blade, water, weather, volumetric fog, resolve air-rip, and air shaders all consume CxImpulses cleanly");
        }
        finally
        {
            Enabled.SetTransient(wasOn);
            Combat.SetTransient(wasCombat);
            Strength.SetTransient(wasStr);
            Grass.SetTransient(wasGrass);
            Cloth.SetTransient(wasCloth);
            Water.SetTransient(wasWater);
            Particles.SetTransient(wasPart);
            Weather.SetTransient(wasWx);
            Air.Enabled.SetTransient(wasAirOn);
            Reset();
        }
        log.Info(check.Ok ? "WorldImpulses.SelfCheck: passed" : "WorldImpulses.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>What the field does to a particle in <paramref name="dt"/>, as <c>emitters::motion</c> asks it.</summary>
    private static Vector3 SampleParticleDisplacement(Vector3 at, float dt, uint excludeObj = 0u, uint excludeModel = 0u)
        => HasActive && ParticleGain > 0f
            ? RustHost.P17AcImpSampleField(ref _s.Core, at, PartWaveSpeed * ParticleGain, PartWakeSpeed * ParticleGain, includeWalkers: true, excludeObj, excludeModel) * dt
            : Vector3.Zero;
}
