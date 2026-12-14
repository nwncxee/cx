using CX.Framework;

namespace CX.Alloy;

/// <summary>The text a stage is built from, once the resource chain has had its say: a content
/// <c>&lt;resref&gt;.shd</c> override, the library overrides inside whichever text won, and the embedded
/// default back again where an override would read a uniform block's terms as loose uniforms. No compiler
/// and no device -- whoever compiles the text takes it from here.</summary>
internal static class ShaderTexts
{
    /// <summary><see cref="ShaderSource.Content"/>, refused for the embedded libraries when the swap leaves the
    /// stage reading a block's terms as loose uniforms (<see cref="RendererContract.BlocksSafe"/>).</summary>
    internal static string Lib(string src, ExtenderLog? log, string what)
    {
        string c = ShaderSource.Content(src, log);
        // A lit pair has already applied its library overrides. Reapplying one may produce a
        // different string object with exactly the same contents. Its fallback is that same text.
        if (string.Equals(c, src, System.StringComparison.Ordinal)) return src;
        if (RendererContract.BlocksSafe(src, c)) return c;
        log?.Info($"{what}: a library override .shd reads a uniform block's terms outside the block -- using the embedded libraries");
        return src;
    }

    /// <summary>An overridable pair's texts: the stage override first, then the libraries inside whichever text
    /// won, back to the embedded stages when either reads a uniform block's terms outside the block
    /// (<see cref="RendererContract.BlocksSafe"/>). True when the texts handed back are the ones given: no override reached either, or one did and was refused.</summary>
    internal static bool Pair(string vsRef, string vs, string fsRef, string fs, ExtenderLog? log, string what,
                              out string vsSource, out string fsSource)
        => Pair(vsRef, vs, fsRef, fs, log, what, out vsSource, out fsSource, out _);

    /// <summary><see cref="Pair(string, string, string, string, ExtenderLog?, string, out string, out string)"/>, and
    /// <paramref name="stagesStock"/>: no stage override won either stage. A library swap alone leaves it true.</summary>
    internal static bool Pair(string vsRef, string vs, string fsRef, string fs, ExtenderLog? log, string what,
                              out string vsSource, out string fsSource, out bool stagesStock)
    {
        (vsSource, fsSource, stagesStock) = ReadPair(vsRef, vs, fsRef, fs, log);
        if (ValidPair(vs, fs, vsSource, fsSource, log, what))
            return ReferenceEquals(vsSource, vs) && ReferenceEquals(fsSource, fs);
        vsSource = vs; fsSource = fs;
        stagesStock = true;
        return true;
    }

    internal static (string Vs, string Fs, bool Stock) ReadPair(string vsRef, string vs, string fsRef, string fs,
                                                                ExtenderLog? log)
    {
        // A stage override can itself carry library brackets.
        string? ovs = ShaderResource.Override(vsRef, log), ofs = ShaderResource.Override(fsRef, log);
        return (ShaderSource.Content(ovs ?? vs, log), ShaderSource.Content(ofs ?? fs, log), ovs == null && ofs == null);
    }

    internal static bool ValidPair(string vs, string fs, string vsSource, string fsSource, ExtenderLog? log, string what)
    {
        if (RendererContract.BlocksSafe(vs, vsSource) && RendererContract.BlocksSafe(fs, fsSource)) return true;
        log?.Info($"{what}: an override .shd reads a uniform block's terms outside the block -- building the embedded default");
        return false;
    }
}
