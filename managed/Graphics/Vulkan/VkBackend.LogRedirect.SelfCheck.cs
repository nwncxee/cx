using System.Threading;
using CX.Framework;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>The log a device opens under takes the opening thread's Rust lines and no other thread's. Oracle: the
    /// log each thread's bridge would write to, read on this thread and on a second one while this one is redirected.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LogRedirectSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkBackend.LogRedirectSelfCheck");
        var own = new ExtenderLog();
        ExtenderLog? process = RustHost.ProcessLog, elsewhere = own, here;
        ExtenderLog? was = RustHost.RedirectThread(own);
        try
        {
            here = RustHost.BridgeLog;
            var other = new Thread(() => elsewhere = RustHost.BridgeLog);
            other.Start();
            other.Join();
        }
        finally { RustHost.RedirectThread(was); }
        check.Expect(ReferenceEquals(here, own), "a redirected thread's Rust lines go to the log it named");
        check.Expect(ReferenceEquals(elsewhere, process), "another thread's Rust lines stay on the process log meanwhile");
        check.Expect(ReferenceEquals(RustHost.ProcessLog, process), "redirecting one thread leaves the process log as it was");
        check.Expect(ReferenceEquals(RustHost.BridgeLog, was ?? process), "the thread's lines go back where they went once it restores");
        log.Info(check.Ok ? "VkBackend.LogRedirectSelfCheck: passed" : "VkBackend.LogRedirectSelfCheck: FAILED");
    }
}
