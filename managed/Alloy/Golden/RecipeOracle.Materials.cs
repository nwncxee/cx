using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    private sealed partial class Script
    {
        /// <summary>A material file as the script writes it: what it is for, and its characters, one byte each.</summary>
        private static IEnumerable<(string What, string Text)> Texts()
        {
            yield return ("empty", "");
            yield return ("blank lines", "\n\r\n   \n\t\n");
            yield return ("comments", "# texture0 a\n// texture0 b\n/texture0 c\n  # texture0 d\ntexture1 e # f\n");
            yield return ("every texture", "bitmap b\n" + string.Concat(Enumerable.Range(0, 18).Select(k => $"texture{k} t{k}\n")));
            yield return ("texture names", "texture00 a\ntexture01 b\nTEXTURE2 C\ntexture3\ntexture4 \ntexture5\t\td\te\ntexture-1 f\ntexture1x g\ntexture16 h\n");
            yield return ("bitmap after texture0", "texture0 a\nbitmap b\n");
            yield return ("no line end", "texture0 last");
            yield return ("line ends of every kind", "texture0 a\rtexture1 b\r\ntexture2 c\n\rtexture3 d");
            yield return ("hints", "renderhint NormalAndSpecMapped\n");
            foreach (string h in (string[])["none", "NORMALTANGENTS", "normalandspecmapped", "normal", "", new('n', 64), new('n', 65), "none x"]) yield return ($"hint `{(h.Length > 20 ? $"{h.Length} long" : h)}`", $"renderhint {h}\n");
            yield return ("a hint taken back", "renderhint none\nrenderhint x\n");
            yield return ("shaders", "customShaderVS Vs_A\nCUSTOMSHADERFS fs_b x\ncustomshadergs gs_c\n");
            yield return ("a shader taken back", "customshadervs a\ncustomshadervs\n");
            foreach (string v in (string[])["1", "0", "true", "FALSE", "yes", "2", "", "True x", "on", " 1 ", new('1', 33), "-1", "\u00e9"])
                yield return ($"flags `{v}`", $"transparency {v}\ntwosided 1\ntwosided {v}\nvolumetric {v}\n");
            foreach (string v in (string[])["2", "-3", "true", "False", "+4", "2x", "0x2", "2.0", "", "99999999999", "2147483647", "-2147483648", "1 2", " 7", "1e1", "(3)", "1,000", "\u0663"])
                yield return ($"int `{v}`", $"sample_framebuffer 9\nsample_framebuffer {v}\n");
            foreach (string v in (string[])["1", "-1", "+.5", "5.", ".5", "-.5", ".", "1e3", "1E-3", "1e", "1e+", "0x10", "1f", "1,5", "nan", "NaN", "-nan", "inf", "Infinity", "-infinity", "\u221e", "1e39", "-1e39", "1e-46", "1e-45", "3.4028235e38", "3.4028236e38", "0.1", "16777217",
                                             "0.30000000000000004", "1.17549435e-38", "2.00000011920928955078125", "2.000000119209289550781250000001", "123456789012345678901234567890", "-0", "00012", "1_0", "$1", "(1)", "1-", "--1", "+ 1", "0.000000000000000000000000000000000000000000000000000001e54",
                                             "1e2147483648", "1e-2147483649", "1e99999999999999999999", "0e99999999999", "\u00bd"])
                yield return ($"float `{v}`", $"parameter float p {v}\n");
            yield return ("parameter shapes", "parameter\nparameter float\nparameter float a\nparameter float a \nparameter float  b  1\nparameter\tint\tc\t2\nparameter double d 1\nparameter FLOAT e 1 2 3 4 5 6\nparameter Int f 1.5\nparameter float g x 1 y 2\nparameter  float h 1\nparameter vec4 i 1\nparameter float j 1\t\t2\n");
            yield return ("a parameter twice", "parameter float a 1\nparameter float A 2\nparameter int a 3\nparameter float a 4\n");
            yield return ("the alpha mode", "parameter int NWN_ALPHA_MODE 2\n");
            foreach (string v in (string[])["1", "0", "2.5", "-1", "nan", "inf", "1e10", "-1e10", "x", "2147483648", "0.5", "-0.5", "1.5"])
                yield return ($"whole numbers `{v}`", $"parameter float nwn_alpha_mode {v}\nparameter float cx_fluid_mode {v}\nparameter int CX_FLUID_FLOW_SPACE {v}\nparameter int cx_fluid_surface {v}\nparameter float cx_fluid_enable {v}\n");
            yield return ("every fluid word", "parameter float cx_fluid_flow 1 2 3\nparameter float cx_fluid_turbulence 0.5\nparameter float cx_fluid_foam 0.25\nparameter float cx_fluid_viscosity 0.1\nparameter float cx_fluid_thickness 0.2\nparameter float cx_fluid_clarity 0.3\nparameter float cx_fluid_texture 0.4\ntexture12 orc_flow\n");
            yield return ("fluid words with too few values", "parameter float cx_fluid_flow 1\nparameter float cx_fluid_foam\nparameter float cx_fluid_foam x\n");
            yield return ("a flow, then a shorter one", "parameter float cx_fluid_flow 1 2 3\nparameter float cx_fluid_flow 4 5\n");
            yield return ("a flow map that is null", "texture12 NULL\n");
            yield return ("a flow map taken back", "texture12 a\ntexture12\n");
            yield return ("characters past 127", "texture0 \u00e9t\u00e9\nparameter float \u00fcber 1\ntexture1\u00a0a\ntexture2 \u00a0b\u0085\n\u00a0texture3 c\n");
            yield return ("control characters", "texture0 a\0b\ntexture1 \0\n\0texture2 c\ntexture3 d\v\f\ntexture4\ve\n\x1ctexture5 f\n\x1ftexture6 g\n");
            foreach (string v in (string[])["1\v\f", "1\0\0", "1\v\0", "1\0\v", "1\u0085", "1\u00a0", "nan\v", "+nan", "+Infinity", "+\vnan", "nan\0", "-\v1", ".e5", "1.e2", "1.5e+3"])
                yield return ($"a number and `{string.Concat(v.Select(static c => c < ' ' || c > '~' ? $"\\x{(int)c:x2}" : $"{c}"))}`", $"parameter float p {v} 7\nsample_framebuffer {v} 7\n");
            yield return ("a line of 512", "texture0 " + new string('a', 503) + "\n");
            yield return ("a line of 600", "texture0 " + new string('b', 591) + " \ntexture1 c\n");
            yield return ("values past the 512th character", "parameter float p" + new string(' ', 480) + "1 2 3 4 5 6 7 8 9 10 11 12\n");
            yield return ("a value cut at the 512th", "parameter float " + new string('q', 494) + " 12345\n");
            yield return ("300 parameters", string.Concat(Enumerable.Range(0, 300).Select(k => $"parameter float p{k} {k} 1\n")));
            yield return ("250 values", "parameter float p" + string.Concat(Enumerable.Repeat(" 1", 247)) + "\n");
            yield return ("a million bytes with no line end", new string('x', 1_000_000));
            yield return ("the record's words", "parameter float Specularity 0.5\nparameter float roughness -1\nparameter float Metallicness 2\nparameter float DisplacementOffset 1\nparameter float DisplacementMultiplier 2\nparameter float CustomSpecularColor 0.1 0.2 0.3\n");
            yield return ("the record's words with a pair", "customshadervs a\ncustomshaderfs b\nparameter float DisplacementOffset 1\nparameter float DisplacementMultiplier 2\nparameter float CustomSpecularColor 0 0 0\n");
            yield return ("the record's words as ints", "parameter int Specularity 1\nparameter int Roughness 1\nparameter int CxMetallic 1\nparameter int CustomSpecularColor 1 1 1\n");
            yield return ("a colour of two", "parameter float CustomSpecularColor 0.1 0.2\nparameter float CxSheenColor 1 1\n");
            yield return ("the extension words", "parameter float CxMetallic 0.1\nparameter float CxRoughness 0.2\nparameter float CxClearcoat 0.3\nparameter float CxClearcoatRoughness 0.4\nparameter float CxSheenColor 0.5 0.6 0.7\nparameter float CxSheenRoughness 0.8\nparameter float CxEmissiveStrength 0.9\nparameter float CxOrm 1\n");
            yield return ("the extension words out of range", "parameter float cxmetallic 50\nparameter float CXROUGHNESS -3\nparameter float CxClearcoat nan\nparameter float CxSheenColor inf -1 0.5\nparameter float CxEmissiveStrength 1e9\nparameter float CxOrm 0.5\n");
            yield return ("the glass words", "parameter float CxTransmission 0.9\nparameter float CxIor 1.33\nparameter float CxThickness 0.2\nparameter float CxAttenuationColor 0.1 0.2 0.3\nparameter float CxAttenuationDistance 2\n");
            yield return ("the glass words out of range", "parameter float cxtransmission 4\nparameter float CXIOR 0.5\nparameter float CxThickness -1\nparameter float CxAttenuationColor 2 -1 nan\nparameter float CxAttenuationDistance 1e9\n");
            foreach (string t in (string[])["int", "float"])
                foreach (string v in (string[])["0", "1", "0.5", "3", "5", "6", "-1", "nan"])
                    yield return ($"switches {t} {v}", $"parameter {t} CxSnowCover {v}\nparameter {t} CxRainWetness {v}\nparameter {t} CxFootprints {v}\nparameter {t} CxOrm {v}\n");
        }

        /// <summary>What each material file parses to, word for word, and the record's parameters worked out from it for a plain and
        /// for a content pair's draw.</summary>
        private void Materials()
        {
            foreach ((string what, string text) in Texts())
            {
                MtrDef m = MtrDef.Parse(Encoding.Latin1.GetBytes(text), "orc_mtr");
                _rows.Add($"material\t{what}\t{Facts(m)}");
                _rows.Add($"fold\t{what}\t{Fold(m, 0)} | {Fold(m, 1)} | {Fold(m, (int)ShaderFeature.Content0)}");
            }
            _rows.Add($"fold\tno material\t{Fold(null, 0)} | {Fold(null, (int)ShaderFeature.Content0)}");
        }

        private static string Fold(MtrDef? m, int feat)
        {
            var row = new ParamRow();
            Span<float> f = stackalloc float[4];
            f.Clear();
            f[0] = feat;
            MtrParams.ResetExt(ref row.Ext);
            MtrParams.Fold(m, ref row, f);
            return $"{DrawRecipe.Words(row)} feat {DrawRecipe.Floats(f)} orm {row.Orm} feet {row.Footprints} slots {row.SlotFlags:x}";
        }

        private static string Facts(MtrDef m)
        {
            var s = new StringBuilder($"\"{Shown(m.Name)}\"");
            void If(bool on, string what) { if (on) s.Append(' ').Append(what); }
            for (int k = 0; k < MtrDef.MaxTextures; k++) If(m.Textures[k].Length > 0, $"t{k}=\"{Shown(m.Textures[k])}\"");
            If(m.RenderHint != 0, $"hint {m.RenderHint}");
            If(m.ShaderVs.Length + m.ShaderFs.Length + m.ShaderGs.Length > 0, $"shaders \"{Shown(m.ShaderVs)}\",\"{Shown(m.ShaderFs)}\",\"{Shown(m.ShaderGs)}\"");
            If(m.AlphaMode != 0, $"mode {m.AlphaMode}"); If(m.Transparency, "transparency"); If(m.TwoSided, "twosided"); If(m.Volumetric, "volumetric"); If(m.SampleFramebuffer != 0, $"fb {m.SampleFramebuffer}");
            If(m.HasFluidParams, "fluid"); If(m.HasFluidFlow, $"flow {F(m.FluidFlowX)} {F(m.FluidFlowY)}"); If(m.HasFluidFlowSpeed || m.FluidFlowSpeed != 0, $"speed {m.HasFluidFlowSpeed} {F(m.FluidFlowSpeed)}");
            If(m.FluidFlowSpace != 0, $"space {m.FluidFlowSpace}"); If(m.FluidMode != 0, $"fluid-mode {m.FluidMode}"); If(m.HasFluidTurbulence || m.FluidTurbulence != 1f, $"turbulence {F(m.FluidTurbulence)}");
            If(m.HasFluidFoam || m.FluidFoam != 1f, $"foam {F(m.FluidFoam)}"); If(m.HasFluidViscosity || m.FluidViscosity != 0f, $"viscosity {F(m.FluidViscosity)}"); If(m.HasFluidThickness || m.FluidThickness != 0f, $"thickness {F(m.FluidThickness)}");
            If(m.HasFluidClarity || m.FluidClarity != 1f, $"clarity {F(m.FluidClarity)}"); If(m.HasFluidTexture || m.FluidTexture != 0f, $"texture {F(m.FluidTexture)}"); If(m.FluidSurface, "surface"); If(m.FluidEnable, "enable");
            If(m.FluidFlowMap.Length > 0, $"map \"{Shown(m.FluidFlowMap)}\"");
            var ps = m.Parameters().Select(p => $"{(p.Int ? "int" : "float")} \"{Shown(p.Name)}\"={(p.Values.Length == 0 ? "nothing" : p.Values.Length > 12 ? $"({p.Values.Length}: {TexRegistry.OracleHost.Digest(DrawRecipe.Floats(p.Values))})" : string.Join(',', p.Values.Select(F)))}").ToList();
            If(ps.Count > 0, ps.Count <= 16 ? string.Join(' ', ps) : $"{ps.Count} parameters {TexRegistry.OracleHost.Digest(string.Join(' ', ps))} {ps[0]} .. {ps[^1]}");
            return s.ToString();
        }

        /// <summary>A float by its shortest text and its bits.</summary>
        private static string F(float v) => $"{v.ToString("r", CultureInfo.InvariantCulture)}:{BitConverter.SingleToUInt32Bits(v):x8}";

        /// <summary>Text on one line: what is not plain ASCII by its number, what is long by its length and digest.</summary>
        private static string Shown(string v)
        {
            if (v.Length > 40) return $"({v.Length}: {TexRegistry.OracleHost.Digest(v)})";
            var s = new StringBuilder();
            foreach (char c in v) s.Append(c is >= ' ' and < '\x7f' ? c : $"\\x{(int)c:x2}");
            return s.ToString();
        }
    }
}
