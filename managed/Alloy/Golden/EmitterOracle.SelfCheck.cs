using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What each emitter does over one fixed script, held to a table recorded once (<c>Fixtures/EmitterOracle.tsv</c>, whose head says
/// how to read a row and when one may change): every particle by its bits, the slots and their blocks, who sleeps, what was drawn of each
/// source of chance, the chunks, and what the particle pass is handed and builds.</summary>
internal static class EmitterOracle
{
    /// <summary>What the C library and the processor that recorded the table make of <see cref="Maths"/>.</summary>
    private const string Recorded = "f644b2a4";

    /// <summary>Whether this machine works out the last bit as the one that recorded did.</summary>
    internal static bool MathsAsRecorded(out string maths) => (maths = Maths()) == Recorded;

    /// <summary>A digest of the sines, cosines and powers a particle's launch and flight take, which are the C library's and not the
    /// same to the last bit in every one, and of a turn, whose products and sums <c>System.Numerics</c> fuses on a processor that can.</summary>
    private static string Maths()
    {
        var said = new System.Text.StringBuilder();
        for (int k = 0; k < 4096; k++)
        {
            float x = k * 0.005f;
            said.Append(BitConverter.SingleToInt32Bits(MathF.Sin(x))).Append(' ').Append(BitConverter.SingleToInt32Bits(MathF.Cos(x))).Append(' ').Append(BitConverter.SingleToInt32Bits(MathF.Pow(k / 4096f, 1f + k % 7 * 0.25f))).Append(' ');
        }
        for (int k = 0; k < 256; k++)
        {
            Vector3 way = new(k * 0.37f, 1f / (k + 3), k - 77.7f), side = Vector3.Cross(way, new Vector3(0.3f, k * 0.11f, 0.7f));
            Vector3 at = side + Vector3.Transform(way, Matrix4x4.CreateRotationZ(k * 0.1f) * Matrix4x4.CreateRotationX(k * 0.03f));
            foreach (float x in (ReadOnlySpan<float>)[at.X, at.Y, at.Z]) said.Append(BitConverter.SingleToInt32Bits(x)).Append(' ');
        }
        return TexRegistry.OracleHost.Digest(said.ToString());
    }

    /// <summary>The table against the script, twice: what a second run records may not hang on the first. Oracle: the recorded rows,
    /// which nothing here writes back.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterOracle.SelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: the script would run through the session's own emitters"); return; }
        List<string> rows = RecipeOracle.EmitterRows(check, log, null), again = RecipeOracle.EmitterRows(check, log, null);
        int at = rows.Zip(again).TakeWhile(static r => r.First == r.Second).Count();
        check.Expect(rows.Count == again.Count && at == rows.Count, $"a second run records what the first did, not `{again.ElementAtOrDefault(at)}` for `{rows.ElementAtOrDefault(at)}`");
        if (!MathsAsRecorded(out string maths)) check.Skip($"the C library's sine, cosine and power, or how the processor rounds a turn, are not those the table was recorded with ({maths}), and a particle is said to its last bit");
        else TexOracle.Compare(check, rows, "golden/EmitterOracle", "emitter-oracle", said => RecipeOracle.EmitterRows(check, log, said));
        log.Info(check.Ok ? $"EmitterOracle.SelfCheck: passed ({rows.Count} rows)" : "EmitterOracle.SelfCheck: FAILED");
    }
}
