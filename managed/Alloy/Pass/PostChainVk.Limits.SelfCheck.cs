using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class PostChainVk
{
    /// <summary>The uniform buffer's end, at its edge, with no device. Oracle: the 32 KiB buffer written as a number.
    /// The bloom chain's sizes are Rust's (<c>cx_core::alloy::pass::post</c> tests).</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LimitsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PostChainVk.LimitsSelfCheck");
        check.Expect(!UboOver(32768 - 16, 16) && UboOver(32768 - 16, 17), "UboBytes: a block may end at 32 KiB and not one byte past");
        log.Info(check.Ok ? "PostChainVk.LimitsSelfCheck: passed" : "PostChainVk.LimitsSelfCheck: FAILED");
    }
}
