using System;
using CX.Framework;

namespace CX.Alloy;

internal static partial class ContentStage
{
    /// <summary><c>cx_fixlayers</c> on both branches of its <c>CX_LAYERS</c>: what its program is told of the layers it sets, and
    /// what of a stage that sets one, or none. <paramref name="none"/> is a stage that sets none.</summary>
    private static void LayersCheck(Checker check, Result none)
    {
        const string Name = "cx_fixlayers", Define = "#define CX_LAYERS 1\n", Sheen = "#define CX_CONTENT_SHEEN 1\n", Coat = "#define CX_CONTENT_COAT 1\n";
        Result On(string env, string? text = null)
            => Translate(Name, true, n => n == Name && text != null ? text : FixtureText(n), env, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        string env = AlloyRenderer.ContentEnvFs;
        Result both = On(env);
        check.Expect(both.Refused == null && !both.ForwardOnly && both.Kinds == SurfaceKind.Cloth && both.PastSurface && !both.SelfIllum
                     && both.Host.Contains(Sheen) && both.Host.Contains(Coat) && both.Host.Contains("cxClearcoat = 0.8;")
                     && !both.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"a stage that sets a sheen and a coat under CX_LAYERS does not draw them deferred, or takes its stock branch too ({both.Refused})");
        string text = Fixture[Name];
        Result coat = On(env, text.Replace("        cxSheenColor = vec3(1.0, 0.25, 0.0);\n        cxSheenRoughness = 0.5;\n", ""));
        check.Expect(coat.Refused == null && coat.PastSurface && coat.Kinds == 0 && coat.Host.Contains(Coat) && !coat.Host.Contains(Sheen),
                     $"a stage that sets a coat alone makes a frame keep the target that only a sheen needs ({coat.Refused})");
        check.Expect(none.Kinds == 0 && !none.Host.Contains(Sheen) && !none.Host.Contains(Coat), "a stage that names no layer has its program read one");
        int at = env.IndexOf("vec3 cxSheenColor", StringComparison.Ordinal), end = env.IndexOf(Define, StringComparison.Ordinal);
        check.Expect(at >= 0 && end > at, "the content environment lost its layers, or the macro that says it has them");
        if (at < 0 || end < at) return;
        Result old = On(env.Remove(at, end + Define.Length - at));
        check.Expect(old.Refused == null && old.Kinds == 0 && !old.PastSurface && !old.Host.Contains(Sheen) && !old.Host.Contains(Coat)
                     && old.Host.Contains("#ifdef CX_LAYERS") && old.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"under an environment override that has no layers, a stage guarded on them loses its stock branch or is asked for one ({old.Refused})");
    }
}
