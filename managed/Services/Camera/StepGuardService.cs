using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>
/// Client step guard: chains <c>CNWCCreature::WalkUpdateLocation</c> in <c>StepGuardRustService</c> via
/// <see cref="RustHost"/>, re-running each player step through <c>CNWCArea::TestDirectLine</c> so no packet claims
/// the far side of a closed door.
/// </summary>
public sealed unsafe class StepGuardService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        CameraKnobs.Declare();
        SelfCheckGuard.Run("StepGuard.SelfCheck", log, () => SelfCheck(log));
        nint stepLogCb = (nint)(delegate* unmanaged[Cdecl]<byte>)&StepLogEnabled;
        if (!RustHost.StepGuardInit(hooks, stepLogCb)) return;
        KnobSurface.Note(Report);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte StepLogEnabled() => General.StepLog.V ? (byte)1 : (byte)0;

    /// <summary>A walk step moved the desired point and by less than 4 m in the plane; anything else (unchanged, or
    /// a server rewrite) is not a step to test.</summary>
    private static bool IsStep(in Vector3 a, in Vector3 b) => RustHost.StepGuardIsStep(in a, in b);

    /// <summary>The /knobs note: the refusal ledger split by the driving flag, which answers
    /// whether refusals ever fire on a drive segment or only on waypoint steps.</summary>
    internal static string Report()
    {
        RustHost.StepGuardStats(out bool live, out bool probeOk, out ulong steps, out ulong walkRefusals, out ulong driveRefusals);
        return FormattableString.Invariant(
            $"step guard: {(live ? probeOk ? "live" : "probe failed" : "no player step yet")} | {steps} step(s) passed, {walkRefusals} walk + {driveRefusals} drive step(s) refused");
    }

    /// <summary>The step classifier off-device: stationary and teleport-sized moves pass untested, a walk step is tested.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "StepGuard.SelfCheck");
        static Vector3 V(float x, float y, float z) => new(x, y, z);
        check.Expect(!IsStep(V(1, 2, 3), V(1, 2, 3)), "an unchanged desired point is not a step");
        check.Expect(!IsStep(V(1, 2, 3), V(1, 2, 9)), "a height-only change is not a step");
        check.Expect(IsStep(V(1, 2, 3), V(1.05f, 2, 3)), "a centimetre move is a step");
        check.Expect(IsStep(V(0, 0, 0), V(2.8f, 2.8f, 0)), "a 3.96 m move is still a step");
        check.Expect(!IsStep(V(0, 0, 0), V(4, 0, 0)) && !IsStep(V(0, 0, 0), V(50, 50, 0)), "4 m and beyond is a rewrite, not a step");
        log.Info(check.Ok ? "StepGuard.SelfCheck: passed" : "StepGuard.SelfCheck: FAILED");
    }
}
