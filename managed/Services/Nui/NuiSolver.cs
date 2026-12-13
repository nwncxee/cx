using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Perf;

namespace CX.Services.Nui;

/// <summary>
/// NUI layout solve thin wrapper backed by <c>cx_host::services::nui_solver</c>.
/// Keeps per-solver symbol-to-row indexing in Rust; on Windows pairs with <see cref="KiwiOptimizeHook"/>'s
/// C exception-safe thunk. With <c>perf.enabled</c> on at boot, the pure-Rust Cassowary solver
/// (<c>cx_host::services::nui_fast_solver</c>) is installed on top and takes the NUI group solves.
/// </summary>
internal static unsafe class NuiSolver
{
    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.Solve, NuiKnobs.SolveCheck);
        if (!EngineLayout.Require(log, "NuiSolver", "kiwi::impl::SolverImpl", "kiwi::impl::Row", "kiwi::impl::SymbolPair")
            || !SymbolMap.Require(log, "NuiSolver", SymbolMap.KiwiSubstitute, SymbolMap.KiwiOptimize))
        {
            Fail("the kiwi solver symbols or layout rows did not resolve");
            return;
        }
        nuint noticeCb = (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice;
        bool subOk = RustHost.NuiSolverInit(hooks, noticeCb);
        bool optOk = !OperatingSystem.IsWindows()
            || KiwiOptimizeHook.Add(hooks, (delegate* unmanaged<IntPtr, IntPtr, void>)RustHost.NuiSolverBeforeOptimizePtr(), null);
        if (!subOk || !optOk)
        {
            Fail("kiwi substitute/optimize did not hook");
            return;
        }

        // The pure-Rust Cassowary solver is one of the perf.enabled CPU paths: with the master off at boot none of
        // its hooks are installed and kiwi's five entry points stay untouched.
        if (!EnginePerfKnobs.Enabled.Boot)
        {
            log.Info("NuiSolver: indexed substitute path active (perf.enabled is off: Rust Cassowary solver not installed)");
            return;
        }

        // Replaces NUI LayoutGroup/SingleGroup solves via C exception-safe thunks.
        nuint* thunks = stackalloc nuint[5];
        nuint* origs = stackalloc nuint[5];
        for (int i = 0; i < 5; i++) origs[i] = 0;
        cx_kiwi_get_thunks(thunks);
        bool installed = RustHost.NuiFastSolverInit(hooks, noticeCb, thunks, origs);
        // Trampolines first and always: a thunk prepared before a later hook failed must still reach its original.
        // The callbacks follow only after a complete install, so a partial one is thunk -> trampoline pass-through.
        cx_kiwi_set_origs(origs);
        RustKiwiCallbacks cbs = installed ? RustHost.NuiFastSolverCallbacks() : default;
        if (installed && cx_kiwi_set_cbs(cbs.AddCn, cbs.RemCn, cbs.AddEdit, cbs.RemEdit, cbs.Suggest, cbs.PostCheck) != 0)
            log.Info("NuiSolver: Rust Cassowary solver active (perf.enabled)");
        else
            log.Always("NuiSolver: Rust Cassowary hooks unavailable -- indexed substitute path active");
    }

    [DllImport("cxthunk")] private static extern int cx_kiwi_set_cbs(nuint addCn, nuint remCn, nuint addEdit, nuint remEdit, nuint suggest, nuint postCheck);
    [DllImport("cxthunk")] private static extern void cx_kiwi_get_thunks(nuint* outFive);
    [DllImport("cxthunk")] private static extern void cx_kiwi_set_origs(nuint* origFive);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }

    private static void Fail(string why)
    {
        RustHost.NuiSolverMarkBroken();
        S.Log?.Always($"NuiSolver: {why} -- NUI layouts solve the stock way");
        Notice.Show(S.Log, "Faster NUI layout solving is off: " + why);
    }

    /// <summary>Bare <c>/nui</c>: Rust Cassowary solver activity (or substitute-index fallback).</summary>
    internal static string Status()
    {
        RustNuiFastSolverStatus f = RustHost.NuiFastSolverStatus();
        RustNuiSolverStatus s = RustHost.NuiSolverStatus();
        if (s.Off != 0 || f.Broken != 0)
            return "Fast layout solve is off (see cx.log).";
        if (f.Active != 0)
        {
            if (f.Constraints == 0 && f.Suggests == 0 && s.Total == 0)
                return "No layout solved since the last /nui.";
            ulong folded = f.FoldedPins + f.FoldedConsts + f.DedupedEqs;
            string extra = f.Fallbacks > 0 ? $", {f.Fallbacks:N0} stock fallback(s)" : "";
            return $"Layout solve (Rust): {f.Constraints:N0} constraints ({folded:N0} folded/deduped), {f.Suggests:N0} resize solves{extra}.";
        }
        return s.Total == 0
            ? "No layout solved since the last /nui."
            : $"Layout solve: {s.Calls:N0} substitutions visited {s.Visited:N0} of {s.Total:N0} tableau rows ({100.0 * s.Visited / s.Total:F1}%).";
    }

    /// <summary>Off-device: the index over a hand-built tableau finds exactly the rows holding a symbol, drops a row the
    /// tableau lost, and after a substitution's bookkeeping finds the rows that gained its cells. The engine
    /// substitute itself is not called here -- live-unverified.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        int stride = EngineLayout.KiwiPairStride;
        if (stride == 0) { check.Skip("no kiwi layout rows for this build"); return; }

        nuint sc = RustHost.NuiSolverScNew();
        try
        {
            Span<int> cand = stackalloc int[16];
            using var scratch = new NuiScratch();
            var rowBlocks = new IntPtr[4];
            IntPtr rows = scratch.Block(4096), cellArea = scratch.Block(1024);
            for (int b = 0; b < rowBlocks.Length; b++) rowBlocks[b] = scratch.Block(64);
            int cellAt = 0;
            IntPtr MakeRow(int slot, params ulong[] ids)
            {
                IntPtr row = rowBlocks[slot];
                IntPtr c0 = new kiwi__impl__SymbolPair(cellArea)[cellAt].Ptr;
                for (int i = 0; i < ids.Length; i++) new kiwi__impl__SymbolPair(c0)[i].Id = ids[i];
                cellAt += ids.Length;
                var r = new kiwi__impl__Row(row);
                r.Cells = c0;
                r.CellsEnd = new kiwi__impl__SymbolPair(c0)[ids.Length].Ptr;
                return row;
            }
            void Entry(int i, ulong key, IntPtr row)
            {
                var e = new kiwi__impl__SymbolPair(rows)[i];
                e.Id = key;
                e.Value = row;
            }
            Entry(0, 5, MakeRow(0, 1, 3));
            Entry(1, 7, MakeRow(1, 3, 4));
            Entry(2, 9, MakeRow(2, 2));
            RustHost.NuiSolverScRebuild(sc, rows, new kiwi__impl__SymbolPair(rows)[3].Ptr);
            check.Expect(RustHost.NuiSolverScCollect(sc, 3, rows, 3, 0, cand) == 2 && cand[0] == 0 && cand[1] == 1, "symbol 3 is in the rows keyed 5 and 7");
            check.Expect(RustHost.NuiSolverScCollect(sc, 2, rows, 3, 0, cand) == 1 && cand[0] == 2, "symbol 2 only in row 9");
            check.Expect(RustHost.NuiSolverScCollect(sc, 8, rows, 3, 0, cand) == 0, "symbol 8 is nowhere");
            check.Expect(RustHost.NuiSolverScCollect(sc, 2, rows, 2, 0, cand) == 0, "a row the tableau lost is not a candidate");

            // substitute(3, {4, 6}): rows 5 and 7 trade 3 for 4 and 6; the row joins under key 3.
            RustHost.NuiSolverScClearSym(sc, 3);
            foreach (ulong key in new ulong[] { 5, 7 }) { RustHost.NuiSolverScAdd(sc, 4, key); RustHost.NuiSolverScAdd(sc, 6, key); }
            RustHost.NuiSolverScAdd(sc, 4, 3);
            RustHost.NuiSolverScAdd(sc, 6, 3);
            cellAt = 0;
            Entry(0, 3, MakeRow(3, 4, 6));
            Entry(1, 5, MakeRow(0, 1, 4, 6));
            Entry(2, 7, MakeRow(1, 4, 6));
            Entry(3, 9, MakeRow(2, 2));
            check.Expect(RustHost.NuiSolverScCollect(sc, 6, rows, 4, 0, cand) == 3 && cand[0] == 0 && cand[2] == 2, "symbol 6 is now in rows 3, 5, 7");
            check.Expect(RustHost.NuiSolverScCollect(sc, 3, rows, 4, 0, cand) == 0, "symbol 3 left every row");
            check.Expect(RustHost.NuiSolverScCollect(sc, 2, rows, 4, 9, cand) == 1 && cand[0] == 3, "the artificial key is checked directly, once");
            check.Expect(RustHost.NuiSolverScCovered(sc, 6, rows, 4, RustHost.NuiSolverScCollect(sc, 6, rows, 4, 0, cand)) && !RustHost.NuiSolverBroken, "the full walk agrees");
            log.Info(check.Ok ? "NuiSolver.SelfCheck: passed" : "NuiSolver.SelfCheck: FAILED");
        }
        finally
        {
            RustHost.NuiSolverScFree(sc);
        }
    }
}
