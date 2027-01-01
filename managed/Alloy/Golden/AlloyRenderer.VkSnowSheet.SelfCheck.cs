using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The near snow surface's checks that need no device: off it does nothing at all, and the plan keeps the grids on
/// their lattice and the snow under its cap. What its stage writes is <see cref="GpuGolden"/>'s.</summary>
public sealed unsafe partial class AlloyRenderer
{
    internal static void SnowSheetSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SnowSheet.SelfCheck");
        check.Expect(RustHost.cxrs_alloy_snow_sheet_abi_size(0) == (nuint)Unsafe.SizeOf<RustAlloySheetAsk>()
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(1) == (nuint)Unsafe.SizeOf<RustAlloySheetPlan>()
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(2) == (nuint)Unsafe.SizeOf<RustAlloySheetBox>()
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(3) == (nuint)Unsafe.SizeOf<RustAlloySheetOut>()
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(7) == (nuint)Unsafe.SizeOf<RustAlloySheetGround>(),
                     "the near snow surface's ask, plan, box, record answer and ground map are the size Rust reads and writes");
        check.Expect(RustHost.cxrs_alloy_snow_sheet_abi_size(4) == RustHost.SheetImageW && RustHost.cxrs_alloy_snow_sheet_abi_size(5) == RustHost.SheetImageH
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(6) == RustHost.SheetVertices,
                     "the near snow surface's image and its draw have the sides and the vertices Rust counts on");
        check.Expect(RustHost.cxrs_alloy_snow_sheet_abi_size(8) == RustHost.SheetGroundTexels
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(9) == (nuint)MathF.Round(RustHost.SheetGroundSideM * 100f)
                     && RustHost.cxrs_alloy_snow_sheet_abi_size(10) == (nuint)MathF.Round(RustHost.SheetGroundDeepM * 100f)
                     && ShaderSource.Get("cx_snowsheet.glsl").Contains("CX_SHEET_GROUND_M = 38.4;"),
                     "the map of the ground is as wide and as deep for Rust, for the draw and for the stage that reads it");
        SheetOffSelfCheck(check);
        SheetPlanSelfCheck(check);
        SheetRaiseSelfCheck(check);
        log.Info(check.Ok ? "SnowSheet.SelfCheck: passed" : "SnowSheet.SelfCheck: FAILED");
    }

    private static void SheetOffSelfCheck(Checker check)
    {
        // Given the setting, which ships on, turned off, and a frame before that drew the surface
        // When Alloy arms the next frame, with no device and no command list to reach for
        // Then it touches neither, and the frame draws no surface
        check.Expect(Weather.SnowSheet.Default, "the near snow surface ships on");
        bool was = Weather.SnowSheet.V;
        VkSheetState state = _vkSheet;
        try
        {
            Weather.SnowSheet.V = false;
            _vkSheet = new VkSheetState { Live = true, RoundEye = true };
            VkSheetArm(null!, null!, default, true);
            check.Expect(!_vkSheet.Live && !SnowSheetDraws && !Weather.SnowSheetLive && _vkSheet.Dev == null,
                         "with the setting off nothing is asked, made or drawn");
            check.Expect(VkSheetDepth(null!, null!, default, null, 0f, 0f), "with the setting off the depth has nothing to lay, and the frame goes on");
            check.Expect(Weather.SheetAsk(true).On == 0, "with the setting off the surface is not asked for");
        }
        finally
        {
            Weather.SnowSheet.V = was;
            _vkSheet = state;
        }
    }

    private static void SheetPlanSelfCheck(Checker check)
    {
        // Given a player's view of a snowed-over area, and the focus moving less than a cell and then further
        // When Alloy asks where the surface lies
        // Then the grids stand still, then move by whole cells, and the snow stands 25 cm at most
        var ask = new RustAlloySheetAsk { Focus = new Vector3(40f, 31f, 2f), Cover = 1f, FullM = 3f, Extent = new Vector2(80f, 80f), On = 1, View = 1, Maps = 1 };
        RustAlloySheetPlan at = default, near = default, far = default;
        bool asked = RustHost.cxrs_alloy_snow_sheet_draws(&ask) != 0 && RustHost.cxrs_alloy_snow_sheet_plan(&ask, null, 0, null, 0, &at) != 0;
        ask.Focus.X += 0.03f;
        asked &= RustHost.cxrs_alloy_snow_sheet_plan(&ask, null, 0, null, 0, &near) != 0;
        ask.Focus.X += 1f;
        asked &= RustHost.cxrs_alloy_snow_sheet_plan(&ask, null, 0, null, 0, &far) != 0;
        float cells = (far.Grid[0].X - at.Grid[0].X) / at.Grid[1].Z;
        check.Expect(asked && at.Focus.W == 0.25f, $"snow three metres deep stands 25 cm at most (got {at.Focus.W})");
        check.Expect(near.Grid[0] == at.Grid[0] && near.Grid[1] == at.Grid[1], "a step within a cell moves no vertex");
        check.Expect(cells > 3f && MathF.Abs(cells - MathF.Round(cells)) < 1e-3f, $"a metre's step moves the grids by whole cells (got {cells})");
        ask.Eye = new Vector2(ask.Focus.X, ask.Focus.Y - 5f);
        byte close = RustHost.cxrs_alloy_snow_sheet_draws(&ask);
        ask.Eye.Y -= 10f;
        check.Expect(close == RustHost.SheetRoundEye && RustHost.cxrs_alloy_snow_sheet_draws(&ask) is not 0 and not RustHost.SheetRoundEye,
                     "the grass round the eye is left to the surface only from where the surface reaches all of it");
        SheetClearSelfCheck(check, ask);
        ask.View = 0;
        check.Expect(RustHost.cxrs_alloy_snow_sheet_draws(&ask) == 0, "a reflection, a probe or another secondary view draws no surface");
    }

    private static void SheetRaiseSelfCheck(Checker check)
    {
        // Given a marker on the snow for a frame, and another in its place the next
        // When Alloy raises what is on the snow and lowers what no longer is
        // Then each stands up only while it is there, and nothing is left raised
        const int first = SceneDb.MaxObjects - 1, second = SceneDb.MaxObjects - 2;
        bool had = FluidWater.HasAnyBob;
        var s = new VkSheetState();
        bool up = FluidWater.Raise(first, 0.1f) && FluidWater.Raise(second, 0.1f) && FluidWater.Raise(first, 0.12f) && FluidWater.HasAnyBob;
        (s.Raises[0], s.Raises[1]) = (first, second);
        VkSheetLower(s, 2);
        s.Raises[0] = second;
        VkSheetLower(s, 1);
        bool one = FluidWater.HasAnyBob && s.NRaised == 1 && FluidWater.RaisedBy(first) == 0f && FluidWater.RaisedBy(second) == 0.1f;
        VkSheetLower(s, 0);
        check.Expect(up && one && FluidWater.HasAnyBob == had && FluidWater.RaisedBy(second) == 0f, "a marker stands on the snow while it is there, and no longer");
    }

    private static void SheetClearSelfCheck(Checker check, RustAlloySheetAsk ask)
    {
        // Given grease on the ground, a wide rug, a chest and a barrel near the focus
        // When Alloy asks where the surface lies
        // Then it keeps the snow off the grease first, then off the rug, and lets it lie round the other two
        Vector3 at = ask.Focus;
        RustAlloySheetBox Box(float x, float half, float tall, RustAlloySheetKind kind) => new()
        {
            Min = at + new Vector3(x - half, -half, 0f), Max = at + new Vector3(x + half, half, tall), Kind = kind,
        };
        ReadOnlySpan<RustAlloySheetBox> things =
        [
            Box(-4f, 4f, 0.01f, RustAlloySheetKind.Thing), Box(1f, 0.5f, 0.9f, RustAlloySheetKind.Thing), Box(2f, 0.4f, 1.1f, RustAlloySheetKind.Thing),
            Box(9f, 3f, 0.04f, RustAlloySheetKind.Sprites),
        ];
        RustAlloySheetPlan p = default;
        bool asked;
        fixed (RustAlloySheetBox* b = things) asked = RustHost.cxrs_alloy_snow_sheet_plan(&ask, b, (uint)things.Length, null, 0, &p) != 0;
        check.Expect(asked && p.NItems == 2 && Vector4.Distance(p.Item[0], new Vector4(at.X + 9f, at.Y, 3f, 3f)) < 1e-3f
                     && Vector4.Distance(p.Item[1], new Vector4(at.X - 4f, at.Y, 4f, 4f)) < 1e-3f && MathF.Abs(p.ItemZ[0].X - at.Z) < 1e-3f,
                     $"a spell's mark and a wide flat thing stay clear of snow, the mark first, and what stands up does not ({p.NItems} places)");
    }
}
