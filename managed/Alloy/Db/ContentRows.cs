using System;
using System.Buffers;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>A content stage's side-table lanes (a <see cref="ContentTable"/> row's pool span): what each uniform the stage declares
/// reads, from the material's <c>.mtr</c> <c>parameter</c> lines and the object's own <c>SetMaterialShaderUniform*</c>
/// values, under the engine's own upload rules. Engine-free, so the self-check drives it on hand-written materials.</summary>
internal static class ContentRows
{
    /// <summary>What a fill reads beside the material, in two arrays of the pool's, which <see cref="Dispose"/> gives back: four ints
    /// for each uniform (its name's place and length in <see cref="Text"/>, kind, lane), then four for each value an object set (its
    /// name's place and length, its text's), and the characters of them all.</summary>
    internal ref struct Words
    {
        private const int Each = 4;
        public readonly int[] Head;
        public readonly char[] Text;
        public readonly int Uniforms;
        public int Overs, TextLen;

        /// <summary>Of <paramref name="overs"/>, those that reach the material named <paramref name="mtr"/>.</summary>
        public Words(string mtr, ReadOnlySpan<ContentStage.Param> ps, IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
        {
            Uniforms = ps.Length;
            int chars = 1, set = overs?.Count ?? 0;
            foreach (ContentStage.Param p in ps) chars += p.Name.Length;
            for (int i = 0; i < set; i++) chars += overs![i].Name.Length + overs[i].Value.Length;
            Head = ArrayPool<int>.Shared.Rent((ps.Length + set + 1) * Each);
            Text = ArrayPool<char>.Shared.Rent(chars);
            Span<int> to = Head;
            foreach (ContentStage.Param p in ps) { Add(p.Name, to); to[2] = (int)p.Kind; to[3] = p.Lane; to = to[Each..]; }
            for (int i = 0; i < set; i++)
            {
                if (!overs![i].Applies(mtr)) continue;
                Add(overs[i].Name, to);
                Add(overs[i].Value, to[2..]);
                to = to[Each..];
                Overs++;
            }
        }

        private void Add(string word, Span<int> at)
        {
            word.CopyTo(Text.AsSpan(TextLen));
            (at[0], at[1]) = (TextLen, word.Length);
            TextLen += word.Length;
        }

        public readonly void Dispose() { ArrayPool<int>.Shared.Return(Head); ArrayPool<char>.Shared.Return(Text); }
    }

    [DllImport("cxrs")]
    private static extern unsafe void cxrs_content_fill(ContentTable.PoolEntry* on, int onCount, Vector4* lanes, int laneCount, IntPtr mtr,
                                                        int* head, int uniforms, int overs, char* text, int textLen);

    /// <summary>Fill <paramref name="lanes"/> and their on-masks <paramref name="on"/> for a stage laid out as
    /// <paramref name="ps"/>, in Rust (<c>cx_core::alloy::db::content_rows</c>). A lane the material does not state -- or
    /// states in a shape its uniform cannot take -- stays off, and the stage reads the uniform's own GLSL default there.</summary>
    internal static unsafe void Fill(Span<ContentTable.PoolEntry> on, Span<Vector4> lanes, MtrDef? mtr, ReadOnlySpan<ContentStage.Param> ps,
                                     IReadOnlyList<Seam.MaterialParams.ContentOverride>? overs)
    {
        using var w = new Words(mtr?.Name ?? "", ps, overs);
        fixed (ContentTable.PoolEntry* o = on) fixed (Vector4* l = lanes) fixed (int* head = w.Head) fixed (char* text = w.Text)
            cxrs_content_fill(o, on.Length, l, lanes.Length, mtr?.Rust ?? IntPtr.Zero, head, w.Uniforms, w.Overs, text, w.TextLen);
        GC.KeepAlive(mtr);
    }

    /// <summary>Off-device. Oracle: a hand-written <c>.mtr</c>, hand-written overrides as the engine's NWScript path
    /// formats them (<c>%f %f %f %f</c>, <c>%d</c>) and the values worked out by hand.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        MtrDef mtr = MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes(
            "customshadervs vslit\ncustomshaderfs rambo\nparameter float fScale 26.0\n"
            + "parameter float vBase 0.58 0.60 0.43\nparameter int iMode 1\nparameter float vMis 1 2\n"
            + "parameter float fscale 99.0\n"), "rambo_mat");
        ContentStage.Param[] ps =
        [
            new("fScale", ContentStage.ParamKind.Float, 0), new("vBase", ContentStage.ParamKind.Vec4, 1),
            new("iMode", ContentStage.ParamKind.Int, 2), new("vMis", ContentStage.ParamKind.Float, 3),
            new("fAbsent", ContentStage.ParamKind.Float, 4),
        ];
        var cp = new Vector4[5];
        var on = new ContentTable.PoolEntry[1];
        Fill(on, cp, mtr, ps, null);
        check.Expect(cp[0].X == 26f, "fScale is not the value its own-case .mtr line states (a differently cased line won)");
        check.Expect(cp[1] == new Vector4(0.58f, 0.60f, 0.43f, 0f), "a three-value line does not reach a vec4 as (r, g, b, 0)");
        check.Expect(cp[2].X == 1f, "an int line does not reach an int uniform");
        check.Expect(on[0][0] == 0b0111, $"lanes on are {Convert.ToString(on[0][0], 2)}: a two-value line fed a float, "
                                         + "or a parameter the .mtr never states was stated");
        var overs = new List<Seam.MaterialParams.ContentOverride>
        {
            new("", "VBASE", "0.100000 0.200000 0.300000 1.000000"),
            new("other_mat", "fScale", "5.0"),
            new("RAMBO_MAT", "iMode", "0"),
            new("", "fAbsent", "3.0"),
        };
        Fill(on, cp, mtr, ps, overs);
        check.Expect(cp[1] == new Vector4(0.1f, 0.2f, 0.3f, 1f), "a Vec4 override did not replace the vec4, case-blind on the name");
        check.Expect(cp[0].X == 26f, "an override filtered to another material reached this one");
        check.Expect(cp[2].X == 0f, "an override filtered to this material, in another case, did not reach it");
        check.Expect((on[0][0] & (1u << 4)) == 0, "an override added a parameter the .mtr never declares");
        Fill(on, cp, mtr, ps, [new("", "fScale", "7 8"), new("", "iMode", "x")]);
        check.Expect(cp[0].X == 7f && cp[2].X == 1f,
                     "a one-value float does not keep only its first token, or a non-number scanned");
        log.Info(check.Ok ? "ContentRows.SelfCheck: passed" : "ContentRows.SelfCheck: FAILED");
        return check.Ok;
    }
}
