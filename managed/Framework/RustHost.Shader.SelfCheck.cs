using System;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    /// <summary>Holds that the renderer's module, content and reload edge reaches the overrides Rust keeps: turns red when a new
    /// module would draw with the last one's shaders. Oracle: the two texts the resource chain answers by turns here.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ShaderEdgeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "RustHost.ShaderEdgeSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the resource chain is the game's"); return; }
        const string Ref = "cx_edgecheck";
        ShdReader? chain = _shdSource.Read;
        Programs.ProgramsState programs = Programs.State;
        string holds = "// first\n";
        try
        {
            _shdSource.Read = (uint kind, string name, bool _, out byte[]? bytes, out long edge) =>
            {
                edge = 0;
                bytes = kind == ShdKindShd && name == Ref ? System.Text.Encoding.UTF8.GetBytes(holds) : null;
                return ShdSaysUp | ShdSaysKeep;
            };
            cxrs_shd_edge();
            // Given an override Rust has read once
            string? first = ShdOverride(Ref, quiet: true);
            // When the chain holds another
            holds = "// second\n";
            // Then the first stands, for it is kept
            check.Expect(first == "// first\n" && ShdOverride(Ref, quiet: true) == first, "an override is kept while nothing changed");
            // When the renderer drops what it made of the last module
            Programs.DropSpliced();
            // Then the second is read
            check.Expect(ShdOverride(Ref, quiet: true) == holds, "after a module, content or reload edge an override is read again");
        }
        finally
        {
            _shdSource.Read = chain;
            Programs.State = programs;
            cxrs_shd_edge();
        }
        log.Info(check.Ok ? "RustHost.ShaderEdgeSelfCheck: passed" : "RustHost.ShaderEdgeSelfCheck: FAILED");
    }
    /// <summary>Holds that what a reader threw is rethrown on the thread it was thrown on: turns red when a worker asking for a text
    /// at that moment takes the game thread's exception, which the game thread then never sees.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ShaderThrowSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "RustHost.ShaderThrowSelfCheck");
        Exception? mine = null, theirs = null;
        _shdThrown = ExceptionDispatchInfo.Capture(new InvalidOperationException("self-check"));
        try
        {
            var worker = new Thread(() => { try { ShdRethrow(); } catch (InvalidOperationException e) { theirs = e; } }) { IsBackground = true };
            worker.Start();
            worker.Join();
            ShdRethrow();
        }
        catch (InvalidOperationException e) { mine = e; }
        finally { _shdThrown = null; }
        check.Expect(theirs == null && mine != null, "a reader's exception is rethrown on its own thread and on no other");
        log.Info(check.Ok ? "RustHost.ShaderThrowSelfCheck: passed" : "RustHost.ShaderThrowSelfCheck: FAILED");
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_prog_abi_size(uint which);

    /// <summary>The structs the shader and program calls share with Rust are as large here as there. A size says nothing of two
    /// fields that changed places.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void ShaderAbiSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "RustHost.ShaderAbiSelfCheck");
        (string Name, int Bytes)[] mirrors =
        [
            (nameof(RustShdText), sizeof(RustShdText)), (nameof(RustShdPairIn), sizeof(RustShdPairIn)), (nameof(RustShdFinishIn), sizeof(RustShdFinishIn)),
            (nameof(RustShdSizes), sizeof(RustShdSizes)), (nameof(RustShdTranslateIn), sizeof(RustShdTranslateIn)), (nameof(RustProgGot), sizeof(RustProgGot)),
            (nameof(RustProgDeclaresOut), sizeof(RustProgDeclaresOut)), (nameof(RustProgHostedIn), sizeof(RustProgHostedIn)), (nameof(RustProgOffered), sizeof(RustProgOffered)),
            (nameof(RustProgOut), sizeof(RustProgOut)), (nameof(RustProgStagePassOut), sizeof(RustProgStagePassOut)), (nameof(RustProgPairNames), sizeof(RustProgPairNames)),
            (nameof(RustProgPairOut), sizeof(RustProgPairOut)), (nameof(RustProgPollIn), sizeof(RustProgPollIn)), (nameof(RustProgPollOut), sizeof(RustProgPollOut)),
            (nameof(RustProgSkyOut), sizeof(RustProgSkyOut)),
        ];
        for (int i = 0; i < mirrors.Length; i++)
            check.Expect((nuint)mirrors[i].Bytes == cxrs_prog_abi_size((uint)i), $"{mirrors[i].Name} is {mirrors[i].Bytes} bytes here, {cxrs_prog_abi_size((uint)i)} in Rust");
        check.Expect(cxrs_prog_abi_size((uint)mirrors.Length) == 0, "Rust shares no struct this check leaves out");
        log.Info(check.Ok ? "RustHost.ShaderAbiSelfCheck: passed" : "RustHost.ShaderAbiSelfCheck: FAILED");
    }
}
