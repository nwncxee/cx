using System.Text.RegularExpressions;
using CX.Framework;

namespace CX.Alloy;

internal static partial class ContentStage
{
    /// <summary>A fragment half's <c>main</c> (already <see cref="PreFn"/>), split where the engine's lighting runs: the
    /// statements before its top-level <c>ApplyStandardShader()</c> stay the surface body, the ones after become
    /// <see cref="PostFn"/>, run on the lit colour. A local the post body reads becomes a global, renamed so it can
    /// clash with nothing. A stage that never makes the call is all post: it lights itself, as it does in the engine. One that
    /// calls <c>ComputeLighting()</c> instead, an inlined copy of that function, is lit at that call: what it only adds
    /// afterwards is its self-illumination, and one that edits the lit colour runs its whole <c>main</c> in both halves.</summary>
    private static string SplitMain(string text, Result r)
    {
        RustP17AcSplitResult res = RustHost.P17AcSplitMain(text, r.ReadsLights, r.WritesDepth);
        if (res.Refused != null)
        {
            r.Refused = res.Refused;
            return text;
        }
        r.Post = res.Post;
        r.AlphaPost = res.AlphaPost;
        r.UnlitPost = res.UnlitPost;
        r.SetsAlpha = res.SetsAlpha;
        if (res.Cuts) r.Cuts = true;
        if (res.SelfIllum) r.SelfIllum = true;
        foreach (string note in res.Notes) r.Notes.Add(note);
        return res.Text;
    }

    /// <summary>The name a stage's own local or parameter <c>FragmentColor</c> takes, so it no longer hides the global.</summary>
    internal const string ShadowName = "cxOwnFragmentColor";

    /// <summary><paramref name="text"/>'s fragment output written to <paramref name="target"/> (or the global working colour
    /// <c>FragmentColor</c>): its own local or parameter of that name renamed first (<see cref="Unshadow"/>), so the output
    /// cannot land on it.</summary>
    internal static string ToWorkingColour(string text, string? target = null)
        => RustHost.P17AcToWorkingColour(text, target);

    /// <summary><paramref name="text"/> with every local or parameter it names <c>FragmentColor</c> renamed <see cref="ShadowName"/>
    /// through its scope, so the rename of <c>gl_FragColor</c> onto the global cannot land on the stage's own variable. Text whose
    /// braces do not balance is returned unchanged.</summary>
    internal static string Unshadow(string text)
        => RustHost.P17AcUnshadow(text);

    /// <summary>A local declaration statement: its <c>const</c>/precision prefix, its type, its declarators. Retained for
    /// <c>ContentStage.SelfCheck.Hostile</c> oracle pin.</summary>
    private static readonly Regex LocalDecl = new(@"\G((?:(?:const|lowp|mediump|highp)\s+)*)([A-Za-z_]\w*)\s+([A-Za-z_]\w*(?>\s*)(?:\[[^\]]*\](?>\s*))?(?:[=,](?>[^;]*))?);", RegexOptions.Compiled | RegexOptions.Singleline);
}
