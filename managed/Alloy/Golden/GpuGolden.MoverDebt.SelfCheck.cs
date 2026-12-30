using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// A creature's shadow on baked ground goes on where one surface ends and the next begins. A surface's lightmap holds a
/// mover's share for four lights and two surfaces side by side pick different ones, so under a crowd of lamps one of them has
/// the share of the lamp behind a creature and the other does not. Oracle: geometry for where the shadow lies, and stock's
/// point light curve for how much of the surface's light that lamp is. The stage is the shipped one.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>Two surfaces of one floor that meet at x = 0: the lamps the creature stands under, then for each surface the
    /// four lamps it has a share for and the shares.</summary>
    private readonly record struct DebtCase(string What, int[] Under, Vector4 LeftPick, Vector4 LeftShare, Vector4 RightPick, Vector4 RightShare);

    private const float DebtReach = 12f, DebtBaked = 1.6f, DebtBallRadius = 0.63f;
    private static readonly Vector3 DebtColour = new(0.8f, 1f, 0.4f), DebtBall = new(0.05f, 1f, 0f);

    /// <summary>Five lamps over the floor, the last above the seam between the two surfaces.</summary>
    private static readonly Vector3[] DebtLamps = [new(-1.5f, 3f, -1f), new(1.5f, 3f, -1f), new(-1.5f, 3f, 1f), new(1.5f, 3f, 1f), new(0f, 3f, 0f)];

    private static void MoverDebtSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        DebtCase[] cases =
        [
            new("the surface on the left has the lamp's share, the one on the right has four others", [4],
                new Vector4(4f, 0f, 1f, 2f), new Vector4(0.5f, 0f, 0f, 0f), new Vector4(0f, 1f, 2f, 3f), Vector4.Zero),
            new("the surface on the right has it", [4],
                new Vector4(0f, 1f, 2f, 3f), Vector4.Zero, new Vector4(0f, 1f, 2f, 4f), new Vector4(0f, 0f, 0f, 0.5f)),
            new("neither has it", [4], new Vector4(0f, 1f, 2f, 3f), Vector4.Zero, new Vector4(3f, 2f, 1f, 0f), Vector4.Zero),
            new("a surface with a share for no lamp at all", [4], new Vector4(-1f), Vector4.Zero, new Vector4(4f, -1f, -1f, -1f), new Vector4(0.5f, 0f, 0f, 0f)),
            new("two lamps throw the creature's shadow, one of them past the four", [1, 4],
                new Vector4(0f, 1f, 2f, 3f), new Vector4(0f, 0.3f, 0f, 0f), new Vector4(0f, 1f, 2f, 3f), new Vector4(0f, 0.3f, 0f, 0f)),
            new("a creature under none of the lamps", [], new Vector4(0f, 1f, 2f, 3f), new Vector4(0.5f), new Vector4(0f, 1f, 2f, 3f), new Vector4(0.5f)),
        ];
        foreach (DebtCase c in cases) DebtOne(vk, check, log, c);
    }

    private static void DebtOne(VkBackend vk, Checker check, ExtenderLog log, in DebtCase c)
    {
        DeferredRigScene sc = DebtScene(c);
        float[,]? got = AlloyRenderer.MoverDebtRig(vk, sc, log);
        check.Expect(got != null, $"mover debt: {c.What}: the stage was refused (logged above)");
        if (got == null) return;
        int wrong = 0;
        Span<int> shadowed = stackalloc int[2];
        float worst = 0f;
        string at = "";
        for (int y = 0; y < got.GetLength(0); y++)
            for (int x = 0; x < got.GetLength(1); x++)
            {
                int full = y * 2 * DwW + x * 2;
                if (sc.Pixels[full].ViewDepth <= 0f || DebtOwed(sc, c, x * 2, y * 2) is not { } want) continue;
                bool left = x * 2 < DwW / 2;
                if (want > 0f) shadowed[left ? 0 : 1]++;
                float off = MathF.Abs(got[y, x] - want);
                if (off > 0.01f) wrong++;
                if (off <= worst) continue;
                worst = off;
                at = FormattableString.Invariant($"{(left ? "left" : "right")} surface at ({x}, {y}): {got[y, x]:F3} of its light taken back, {want:F3} is that lamp's");
            }
        check.Expect(c.Under.Length == 0 || shadowed[0] >= 20 && shadowed[1] >= 20,
                     $"mover debt: {c.What}: precondition, the creature's shadow lies on both surfaces ({shadowed[0]} and {shadowed[1]} points)");
        log.Info(FormattableString.Invariant($"GpuGolden: mover debt, {c.What}: {shadowed[0]} and {shadowed[1]} points in the shadow, {wrong} wrong, at most {worst:F4} off"));
        check.Expect(wrong == 0, $"mover debt: {c.What}: the creature's shadow is wrong at {wrong} points, worst on the {at}");
    }

    /// <summary>The floor seen from above the seam, the lamps baked into it, and the creature's sphere under those of the case.</summary>
    private static DeferredRigScene DebtScene(in DebtCase c)
    {
        DeferredRigScene sc = DwCamera(new Vector3(0f, 3.5f, 3.5f), Vector3.Zero);
        sc.Plain = true;
        DwSurfaces(sc, [new(Vector3.Zero, Vector3.UnitY, (x, _) => DwStone with { Flags = GbBaked, Slot = x < DwW / 2 ? 0 : 1 })]);
        for (int i = 0; i < sc.Pixels.Length; i++)
        {
            sc.Pixels[i].LmLum = DebtBaked;
            sc.Pixels[i].LmMover = i % DwW < DwW / 2 ? c.LeftShare : c.RightShare;
        }
        var rect = new Vector4(0f, 0f, 0f, 0.5f);
        sc.Charts = [new RigChart(rect, c.LeftPick), new RigChart(rect, c.RightPick)];
        sc.Lights = new float[DebtLamps.Length * DeferredRigScene.LightFloats];
        sc.Cubes = new CubeCaster[DebtLamps.Length];
        for (int i = 0; i < DebtLamps.Length; i++)
        {
            WriteRigLight(sc.Lights, i, DebtLamps[i], DebtReach, DebtColour, AlloyLights.LightStatic + AlloyLights.LightSetStride * (i + 1) + i);
            sc.Cubes[i] = new CubeCaster(DebtLamps[i], DebtReach);
        }
        sc.Movers = Array.ConvertAll(c.Under, i => new RigMover(i, new Vector4(DebtBall, DebtBallRadius)));
        return sc;
    }

    /// <summary>What the floor under a pixel owes: of each lamp whose light on it goes through the creature, the surface's share
    /// where it has one, else that lamp's part of the baked light, less the tenth a shadow keeps. Null within a centimetre of a
    /// shadow's edge, where the processors' last digits decide.</summary>
    private static float? DebtOwed(DeferredRigScene sc, in DebtCase c, int x, int y)
    {
        Matrix4x4.Invert(sc.View * sc.Proj, out Matrix4x4 inv);
        float nx = 2f * (x + 0.5f) / DwW - 1f, ny = 2f * (y + 0.5f) / DwH - 1f;
        Vector4 a = Vector4.Transform(new Vector4(nx, ny, 1f, 1f), inv), b = Vector4.Transform(new Vector4(nx, ny, 0.5f, 1f), inv);
        Vector3 o = new Vector3(a.X, a.Y, a.Z) / a.W, to = new Vector3(b.X, b.Y, b.Z) / b.W - o, floor = o - to * (o.Y / to.Y);
        (Vector4 pick, Vector4 share) = x < DwW / 2 ? (c.LeftPick, c.LeftShare) : (c.RightPick, c.RightShare);
        float owed = 0f;
        foreach (int lamp in c.Under)
        {
            Vector3 ray = floor - DebtLamps[lamp], ball = DebtBall - DebtLamps[lamp];
            float dd = ray.LengthSquared(), past = Vector3.Cross(ball, ray).Length() / MathF.Sqrt(dd) - DebtBallRadius;
            if (MathF.Abs(past) < 0.01f) return null;
            if (past > 0f) continue;
            int have = pick.X == lamp ? 0 : pick.Y == lamp ? 1 : pick.Z == lamp ? 2 : pick.W == lamp ? 3 : -1;
            float f2 = dd / (DebtReach * DebtReach);
            var linear = new Vector3(MathF.Pow(DebtColour.X, 2.2f), MathF.Pow(DebtColour.Y, 2.2f), MathF.Pow(DebtColour.Z, 2.2f));
            float lum = Vector3.Dot(linear, new Vector3(0.2126f, 0.7152f, 0.0722f)) * (1f - f2) / (1f + f2) * (-ray.Y / MathF.Sqrt(dd));
            owed += have >= 0 ? share[have] : 0.9f * lum / DebtBaked;
        }
        return MathF.Min(owed, 1f);
    }
}
