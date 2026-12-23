using System;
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
}
