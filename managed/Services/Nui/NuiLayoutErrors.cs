using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Cold NUI Kiwi layout contradiction explainer backed by <c>cx_host::services::nui_layout_errors</c>.
/// Shares <see cref="KiwiOptimizeHook"/>'s C-exception-safe <c>libcxthunk</c> after-slot with <see cref="NuiSolver"/>.
/// </summary>
internal static unsafe class NuiLayoutErrors
{
    private const double Required = 1001001000.0;
    private const int DummyType = 4;

    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.Explain);
        bool ok = RustHost.NuiLayoutErrorsInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
        if (!ok) return;
        bool opt = KiwiOptimizeHook.Add(hooks, null, (delegate* unmanaged<IntPtr, IntPtr, void>)RustHost.NuiLayoutErrorsAfterOptimizePtr());
        if (!opt) RustHost.NuiLayoutErrorsMarkOptFailed();
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        if (EngineLayout.KiwiCnStride == 0 || EngineLayout.KiwiTermStride == 0)
        {
            check.Skip("no kiwi layout rows for this build");
            return;
        }
        using var scratch = new NuiScratch();
        IntPtr width = scratch.Block(512);
        IntPtr Data(double constant)
        {
            var cd = new kiwi__ConstraintData(scratch.Block(256));
            IntPtr terms = scratch.Block(256);
            new kiwi__Term(terms).Variable = width;
            new kiwi__Term(terms).Coefficient = 1.0;
            cd.Terms = new kiwi__Term(terms);
            cd.TermsEnd = new kiwi__Term(terms)[1].Ptr;
            cd.Constant = constant;
            cd.Strength = Required;
            cd.Op = 2;
            return cd.Ptr;
        }
        IntPtr accepted = Data(-64), adding = Data(-32);
        IntPtr solver = scratch.Block(512), cns = scratch.Block(512), row = scratch.Block(256), cells = scratch.Block(1024);
        var pair = new kiwi__impl__CnPair(cns);
        pair.Data = new kiwi__ConstraintData(accepted);
        pair.Marker = 5;
        var impl = new kiwi__impl__SolverImpl(solver);
        impl.Cns = pair;
        impl.CnsEnd = pair[1].Ptr;
        var c = new kiwi__impl__SymbolPair(cells);
        c[0].Id = 5; c[0].Type = DummyType;
        c[1].Id = 9; c[1].Type = DummyType;
        var r = new kiwi__impl__Row(row);
        r.Cells = cells;
        r.CellsEnd = c[2].Ptr;
        r.Constant = 32;

        check.Expect(RustHost.NuiLayoutErrAllDummies(row), "a row of dummies is all dummies");
        bool got = RustHost.NuiLayoutErrScProveExplain(solver, row, adding, width, out string combined, out int rc, out bool a0, out bool a1);
        check.Expect(got && rc == 2 && a0 && !a1, "the added rule, then the one its marker names");
        check.Expect(combined.Contains("1. \"a\".width == 32   <- the rule being added"), "the added rule is first and marked");
        check.Expect(combined.Contains("2. \"a\".width == 64\n"), "the accepted rule it contradicts");
        check.Expect(combined.Contains("(group) > row[0] > widget[1].width == 32"), "an element without an id is named by its path");
        check.Expect(RustHost.NuiLayoutErrScRules(), "chains, bounds, zero-pins, margin, width and aspect explain cleanly");

        IntPtr probe = 0x1234;
        check.Expect(RustHost.NuiTryReadPtr((IntPtr)(&probe), out IntPtr read) && read == 0x1234 && !RustHost.NuiTryReadPtr(IntPtr.Zero, out _),
            "a probe reads the stack and refuses page 0");
        if (check.Ok) log.Info("NuiLayoutErrors.SelfCheck: passed");
    }

    internal static string Status()
    {
        RustHost.NuiLayoutErrorsStatus(out bool broken, out long explained, out long unexplained);
        return broken ? "Explaining broken layouts is off (see cx.log)."
            : $"Broken layouts explained: {explained}, not explained: {unexplained}.";
    }
}
