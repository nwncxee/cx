using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Weather impulse displacement golden: runs the shipped <c>CxImpWeatherDisplace</c>, <c>CxImpGrassPush</c>, and
/// <c>CxImpWaterRipple</c> (<c>cx_impulses.glsl</c>) against a live <see cref="ImpulseBlock"/> packed by
/// <see cref="WorldImpulses.PackBlock"/>. Oracle: walking-creature wakes produce zero displacement on snow and rain
/// while still pushing grass and water; projectile wakes, combat wakes, and spell shockwaves displace snow and rain.
/// </summary>
internal static partial class GpuGolden
{
    private const int WxImpIn = 4, WxImpOut = 4;

    private static void WeatherImpulseSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        bool wasOn = WorldImpulses.Enabled.V, wasCombat = WorldImpulses.Combat.V;
        float wasStr = WorldImpulses.Strength.V, wasGrass = WorldImpulses.Grass.V, wasWater = WorldImpulses.Water.V, wasWx = WorldImpulses.Weather.V;
        BufferId ubo = default;
        PipelineId pipe = default;
        try
        {
            WorldImpulses.Enabled.SetTransient(true);
            WorldImpulses.Combat.SetTransient(true);
            WorldImpulses.Strength.SetTransient(1f);
            WorldImpulses.Grass.SetTransient(1f);
            WorldImpulses.Water.SetTransient(1f);
            WorldImpulses.Weather.SetTransient(1f);
            WorldImpulses.Reset();

            // 1. Walker wake only (typical player movement in snow/rain).
            WorldImpulses.WalkerWake(new Vector3(0f, 0f, 0f), new Vector3(0.8f, 0f, 0f));
            // 2. Projectile wake far away at X = 20.
            WorldImpulses.ProjectileWake(new Vector3(20f, 0f, 0f), new Vector3(21.5f, 0f, 0f), new Vector3(1f, 0.5f, 0.1f));
            // 3. Combat swing wake far away at X = 40.
            WorldImpulses.WeaponSwing(new Vector3(40f, 0f, 0f), Vector2.UnitX);
            // 4. Spell shockwave far away at X = 60.
            WorldImpulses.Blast(new Vector3(60f, 0f, 0f), 6f, new Vector3(1f, 0.5f, 0.1f), 1f);
            WorldImpulses.Step(0.08f);
            WorldImpulses.PackBlock(out ImpulseBlock blk);

            pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n"
                + ShaderSource.Get("cx_impulses.glsl") + "\n"
                + CaseBlocks(WxImpIn, WxImpOut) + """
                void main()
                {
                    uint b = gl_WorkGroupID.x * uint(CX_GOLD_IN);
                    vec3 p = vec3(uIn[b], uIn[b + 1u], uIn[b + 2u]);
                    bool isSnow = uIn[b + 3u] > 0.5;
                    vec3 wd = CxImpWeatherDisplace(p, isSnow);
                    float flatG = 0.0;
                    vec2 gp = CxImpGrassPush(p, false, flatG);
                    float wr = CxImpWaterRipple(p);
                    uint o = gl_WorkGroupID.x * uint(CX_GOLD_OUT);
                    uOut[o] = length(wd);
                    uOut[o + 1u] = length(gp);
                    uOut[o + 2u] = abs(wr);
                    uOut[o + 3u] = wd.y;
                }
                """, "golden weather impulse");

            ubo = vk.CreateBuffer(new BufferDesc(Unsafe.SizeOf<ImpulseBlock>(),
                BufferUse.Uniform | BufferUse.CopyDst, MemoryKind.Device, "golden weather impulse ubo"));
            if (!ubo.IsNull)
                vk.Upload(ubo, 0, MemoryMarshal.AsBytes(new ReadOnlySpan<ImpulseBlock>(in blk)));

            float blastR = blk.WavePos[0].W;
            // Cases:
            // 0: snow next to walker wake -> 0 weather disp, >0 grass & water
            // 1: rain next to walker wake -> 0 weather disp
            // 2: snow next to projectile wake -> >0 weather disp
            // 3: rain next to projectile wake -> >0 weather disp
            // 4: snow next to combat wake -> >0 weather disp
            // 5: snow at shockwave front -> >0 weather disp
            float[] cases =
            [
                0.4f, 0.35f, 0.2f, 1f,
                0.4f, 0.35f, 0.2f, 0f,
                20.75f, 0.4f, 0.2f, 1f,
                20.75f, 0.4f, 0.2f, 0f,
                41.25f, 0.35f, 0.9f, 1f,
                60f + blastR, 0f, 0.5f, 1f,
            ];
            BufferBinding[] ubos = [new BufferBinding(UboSlots.Impulses, ubo)];
            float[]? got = pipe.IsNull || ubo.IsNull ? null
                : RunCases(vk, log, pipe, 6, cases, 6 * WxImpOut, "golden weather impulse", ubos: ubos);
            check.Expect(got != null, "weather impulse: compute golden ran cleanly");
            if (got != null)
            {
                ReadOnlySpan<Vector4> res = MemoryMarshal.Cast<float, Vector4>(got.AsSpan());
                float walkSnow = res[0].X, walkGrass = res[0].Y, walkWater = res[0].Z;
                float walkRain = res[1].X;
                float projSnow = res[2].X;
                float projRain = res[3].X;
                float combatSnow = res[4].X;
                float blastSnow = res[5].X;
                log.Info(FormattableString.Invariant(
                    $"GpuGolden: weather impulses walker(snow={walkSnow:F4}, rain={walkRain:F4}, grass={walkGrass:F3}, water={walkWater:F4}) proj(snow={projSnow:F3}, rain={projRain:F3}) combat={combatSnow:F3} blast={blastSnow:F3}"));
                check.Expect(walkSnow == 0f && walkRain == 0f,
                    $"walker wake does not displace snow ({walkSnow:F4}) or rain ({walkRain:F4})");
                check.Expect(walkGrass > 0.05f && walkWater > 0.001f,
                    $"walker wake still bends grass ({walkGrass:F3}) and ripples water ({walkWater:F4})");
                check.Expect(projSnow > 0.1f && projRain > 0.05f && combatSnow > 0.05f && blastSnow > 0.1f,
                    $"non-walker wakes and blasts still displace precipitation (projSnow={projSnow:F3}, projRain={projRain:F3}, combat={combatSnow:F3}, blast={blastSnow:F3})");
            }
        }
        finally
        {
            if (!pipe.IsNull) vk.Destroy(pipe);
            if (!ubo.IsNull) vk.Destroy(ubo);
            WorldImpulses.Enabled.SetTransient(wasOn);
            WorldImpulses.Combat.SetTransient(wasCombat);
            WorldImpulses.Strength.SetTransient(wasStr);
            WorldImpulses.Grass.SetTransient(wasGrass);
            WorldImpulses.Water.SetTransient(wasWater);
            WorldImpulses.Weather.SetTransient(wasWx);
            WorldImpulses.Reset();
        }
    }
}
