using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.water as a plugin meets it: the table through its own function pointers, the tick point carrying the
/// integration's weather, the reset point, and the ice amount. Oracle: sdk/services/cx_water.h, written out here.</summary>
internal static unsafe class WaterHostSelfCheck
{
    private sealed class SeenState
    {
        public CxWaterTick Tick;
        public int Ticks, Resets;
    }

    private static readonly SeenState _seen = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnTick(void* user, void* ctx)
    {
        _seen.Tick = *(CxWaterTick*)ctx;
        _seen.Ticks++;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnReset(void* user, void* ctx)
    {
        _seen.Resets++;
        return 0;
    }

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WaterHost.SelfCheck");
        var svc = new WaterHost();
        svc.Prepare(null!, log);
        try
        {
            var t = (CxWaterTable*)svc.Table("selfcheck");
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxWaterTable), "cx.water says its version and size");
            check.Expect(WaterHost.Tick >= 0 && WaterHost.Reset >= 0 && WaterHost.Tick != WaterHost.Reset, "cx.water declares its two points");
            check.Expect(HookPoints.On(WaterHost.Tick, HookPoints.PhaseAfter, &OnTick, null) == 0
                         && HookPoints.On(WaterHost.Reset, HookPoints.PhaseAfter, &OnReset, null) == 0, "a plugin hooks them");
            WaterHost.Publish(0.1f, WaterHost.FlagActive | WaterHost.FlagSnow, 0.5f, 0.75f, 900f, 7);
            check.Expect(_seen.Ticks == 1 && _seen.Tick.Flags == (WaterHost.FlagActive | WaterHost.FlagSnow) && _seen.Tick.Density == 0.5f
                         && _seen.Tick.Snow == 0.75f && _seen.Tick.MeltSec == 900f && _seen.Tick.Frame == 7 && _seen.Tick.Dt == 0.1f,
                         "the tick point hands over the integration's weather");
            CxWaterTick polled = default;
            t->State(&polled);
            check.Expect(polled.Frame == 7 && polled.Snow == 0.75f, "state() returns the last tick");
            t->SetIce(0, 0.4f);
            check.Expect(t->Ice() == 0.4f && WaterHost.Ice == 0.4f, "set_ice is what CX reports");
            t->SetIce(0, 3f);
            check.Expect(WaterHost.Ice == 1f, "set_ice clamps to 0..1");
            t->SetIce(0, float.NaN);
            check.Expect(WaterHost.Ice == 0f, "a non-finite amount reads as open water");
            t->SetIce(0, 0.6f);
            WaterHost.Cleared();
            check.Expect(_seen.Resets == 1 && WaterHost.Ice == 0f, "a cleared surface fires reset and thaws the reported amount");
        }
        finally
        {
            HookPoints.ResetForSelfCheck();
            WaterHost.ForgetSelfCheck();
        }
        log.Info(check.Ok ? "WaterHost.SelfCheck: passed" : "WaterHost.SelfCheck: FAILED");
        return check.Ok;
    }
}
