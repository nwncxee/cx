using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// What the screen-space reflection's stages share: the period line's clause and the stages' contract check. The pass
/// itself is <c>AlloyRenderer.VkSsr</c> over <c>cx_alloy::ssr</c>, whose <c>cx_core</c> decisions hold the ray budget.
/// </summary>
internal static class Ssr
{
    /// <summary>The period line's clause: whether the reflections are asked for at all.</summary>
    internal static string Stats(int frames) => $"ssr {(Lighting.Ssr.V ? "on" : "off")}";

    /// <summary>Off-device: every <c>light.ssrdetail</c> choice is a block shift the pass has a ray budget for -- full, half
    /// or quarter, <c>cx_core::alloy::pass::ssr::STEPS</c>'s three rungs (oracle: the knob's own declaration), and the trace samples no colour, probe or mirror (oracle: the trace's GLSL text).</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        string trace = ShaderSource.Get("cx_ssrtrace_f.glsl");
        check.Expect(Array.TrueForAll(Lighting.SsrDetail.Values, v => v is >= 0 and <= 2), "every light.ssrdetail choice has its ray budget");
        check.Expect(!trace.Contains(" uColor;") && !trace.Contains("samplerCube uProbe;") && !trace.Contains(" uPlanar;"),
          "the trace fetches no colour, probe or mirror: it writes the hit and its pdf alone");
        log.Info(check.Ok ? "Ssr.SelfCheck: passed" : "Ssr.SelfCheck: FAILED");
    }
}
