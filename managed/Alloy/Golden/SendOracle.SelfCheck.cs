using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What of the draw records and of their textures a frame sends to the device, over one fixed script, held to a table recorded
/// once (<c>Fixtures/SendOracle.tsv</c>, whose head says how to read a row and when one may change).</summary>
internal static class SendOracle
{
    /// <summary>The table against the script. Oracle: the recorded rows, which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SendOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own records"); return; }
        List<string> rows = AlloyRenderer.SendRows(check.Expect);
        AlloyRenderer.SendCopies(log, check.Expect);
        TexOracle.Compare(check, rows, "golden/SendOracle", "send-oracle", null);
        log.Info(check.Ok ? $"SendOracle.SelfCheck: passed ({rows.Count} rows)" : "SendOracle.SelfCheck: FAILED");
    }
}
