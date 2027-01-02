using System;
using CX.Framework;

namespace CX.Alloy;

internal static partial class ContentStage
{
    /// <summary><c>cx_fixlayers</c> on both branches of its <c>CX_LAYERS</c>: what its program is told of the layers it sets, and
    /// what of a stage that sets one, or none. <paramref name="none"/> is a stage that sets none.</summary>
    private static void LayersCheck(Checker check, Result none)
    {
        const string Name = "cx_fixlayers", Define = "#define CX_LAYERS 1\n", Sheen = "#define CX_CONTENT_SHEEN 1\n", Coat = "#define CX_CONTENT_COAT 1\n",
                     Skin = "#define CX_CONTENT_SKIN 1\n";
        Result On(string env, string? text = null, string name = Name)
            => Translate(name, true, n => n == name && text != null ? text : FixtureText(n), env, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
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
        check.Expect(none.Kinds == 0 && !none.Host.Contains(Sheen) && !none.Host.Contains(Coat) && !none.Host.Contains(Skin), "a stage that names no layer has its program read one");
        Result skin = On(env, name: "cx_fixskin");
        check.Expect(skin.Refused == null && !skin.ForwardOnly && skin.PastSurface && skin.Kinds == SurfaceKind.Skin && skin.Host.Contains(Skin)
                     && !skin.Host.Contains(Sheen) && !skin.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"a stage that sets skin under CX_SKIN does not draw it deferred as skin, or takes its stock branch too ({skin.Refused})");
        int at = env.IndexOf("vec3 cxSheenColor", StringComparison.Ordinal), end = env.IndexOf(Define, StringComparison.Ordinal);
        check.Expect(at >= 0 && end > at, "the content environment lost its layers, or the macro that says it has them");
        if (at < 0 || end < at) return;
        Result old = On(env.Remove(at, end + Define.Length - at));
        check.Expect(old.Refused == null && old.Kinds == 0 && !old.PastSurface && !old.Host.Contains(Sheen) && !old.Host.Contains(Coat)
                     && old.Host.Contains("#ifdef CX_LAYERS") && old.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"under an environment override that has no layers, a stage guarded on them loses its stock branch or is asked for one ({old.Refused})");
    }

    /// <summary><c>cx_fixstrands</c> on both branches of its <c>CX_STRANDS</c>, as <see cref="LayersCheck"/> has the layers.</summary>
    private static void StrandsCheck(Checker check, Result none)
    {
        const string Name = "cx_fixstrands", Define = "#define CX_STRANDS 1\n", Strand = "#define CX_CONTENT_STRAND 1\n";
        Result On(string env) => Translate(Name, true, FixtureText, env, AlloyRenderer.VanillaEnvDefs, "", 8193, 37);
        string env = AlloyRenderer.ContentEnvFs;
        Result hair = On(env);
        check.Expect(hair.Refused == null && !hair.ForwardOnly && hair.Kinds == SurfaceKind.Strand && hair.PastSurface && !hair.SelfIllum
                     && hair.Host.Contains(Strand) && hair.Host.Contains("cxStrandAngle = 90.0;") && !hair.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"a stage that sets strands under CX_STRANDS does not draw them deferred, or takes its stock branch too ({hair.Refused})");
        check.Expect(!none.Host.Contains(Strand), "a stage that names no strands has its program read them");
        int at = env.IndexOf("float cxStrandStrength", StringComparison.Ordinal), end = env.IndexOf(Define, StringComparison.Ordinal);
        check.Expect(at >= 0 && end > at, "the content environment lost its strands, or the macro that says it has them");
        if (at < 0 || end < at) return;
        Result old = On(env.Remove(at, end + Define.Length - at));
        check.Expect(old.Refused == null && old.Kinds == 0 && !old.PastSurface && !old.Host.Contains(Strand)
                     && old.Host.Contains("#ifdef CX_STRANDS") && old.Host.Contains("FragmentColor.rgb *= 0.5;"),
                     $"under an environment override that has no strands, a stage guarded on them loses its stock branch or is asked for them ({old.Refused})");
    }
}
