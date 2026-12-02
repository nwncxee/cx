using System;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>The target cursor's grading over a covering window: inside <c>CActionTarget::Update</c> the window's answer is
/// the pick, and outside it (a click, the keyhole read) the world's is. Oracle: the object pointers and verdicts written here.</summary>
internal static unsafe partial class TargetFire
{
    /// <summary>A stand-in CNWCObject* the cover answers; never dereferenced.</summary>
    private static readonly IntPtr Held = new(0x1000);   // not-an-offset: a fake object pointer

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TargetFire.CoverSelfCheck");
        CoverPick? prevCover = CurrentCover;
        RustHost.TestTargetFireGetState(out bool prevGrading, out nint prevAt, out _);
        try
        {
            IntPtr held = Held;
            bool covers = true;
            SetCover((out IntPtr o) => { o = held; return covers; });

            RustHost.TestTargetFireSetState(true, IntPtr.Zero);
            IntPtr obj = IntPtr.Zero;
            bool took = OverridePick(&obj, IntPtr.Zero, out int verdict);
            check.Expect(took && obj == Held && verdict == PickObject, $"a grading over the window's item picks it ({took} {obj:x} {verdict})");

            held = IntPtr.Zero;
            obj = Held;
            took = OverridePick(&obj, IntPtr.Zero, out verdict);
            check.Expect(took && obj == IntPtr.Zero && verdict == 0, $"a grading over an empty cell picks nothing ({took} {obj:x} {verdict})");

            covers = false;
            check.Expect(!OverridePick(&obj, IntPtr.Zero, out _), "a grading off the window leaves the pick to the world");

            covers = true;
            held = Held;
            RustHost.TestTargetFireSetState(false, IntPtr.Zero);
            check.Expect(!OverridePick(&obj, IntPtr.Zero, out _), "a pick outside a grading is the world's");
        }
        finally
        {
            SetCover(prevCover);
            RustHost.TestTargetFireSetState(prevGrading, prevAt);
        }
        log.Info(check.Ok ? "TargetFire.CoverSelfCheck: passed" : "TargetFire.CoverSelfCheck: FAILED");
    }
}
