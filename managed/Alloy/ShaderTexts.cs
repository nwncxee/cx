using CX.Framework;

namespace CX.Alloy;

/// <summary>The text a stage is built from, once the resource chain has had its say, as the C# builders ask for it:
/// <c>cx_core::alloy::shader::overrides</c> decides, and a text nothing changed is the object handed in.</summary>
internal static class ShaderTexts
{
    /// <summary><see cref="ShaderSource.Content(string, ExtenderLog?)"/>, refused for the embedded libraries when the swap
    /// leaves the stage reading a uniform block's terms as loose uniforms (<see cref="RustHost.ShdBlocksSafe"/>).</summary>
    internal static string Lib(string src, ExtenderLog? log, string what)
        => ShaderSource.HasLibs(src) ? RustHost.ShdLib(src, what, quiet: log == null) ?? src : src;

    /// <summary>An overridable pair's texts: the stage override first, then the libraries inside whichever text
    /// won, back to the embedded stages when either reads a uniform block's terms outside the block. True when the texts
    /// handed back are the ones given: no override reached either, or one did and was refused.</summary>
    internal static bool Pair(string vsRef, string vs, string fsRef, string fs, ExtenderLog? log, string what,
                              out string vsSource, out string fsSource)
        => Pair(vsRef, vs, fsRef, fs, log, what, out vsSource, out fsSource, out _);

    /// <summary><see cref="Pair(string, string, string, string, ExtenderLog?, string, out string, out string)"/>, and
    /// <paramref name="stagesStock"/>: no stage override won either stage. A library swap alone leaves it true.</summary>
    internal static bool Pair(string vsRef, string vs, string fsRef, string fs, ExtenderLog? log, string what,
                              out string vsSource, out string fsSource, out bool stagesStock)
    {
        (string? v, string? f, bool staged) = RustHost.ShdPair(vsRef, vs, fsRef, fs, what, quiet: log == null, check: true);
        vsSource = v ?? vs;
        fsSource = f ?? fs;
        stagesStock = !staged;
        return v == null && f == null;
    }
}
