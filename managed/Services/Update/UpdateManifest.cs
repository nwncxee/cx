using CX.Framework;

namespace CX.Services.Update;

/// <summary>A release notice: the release's version, its changelog lines, and each zip's SHA-256 by file name.</summary>
internal sealed record UpdateManifest(string Version, string[] Changes, IReadOnlyDictionary<string, string> Sums)
{
    /// <summary>The first line every notice opens with.</summary>
    public const string Header = "cx-update 1";

    /// <summary>Read a notice's text, or null when it is not one. Delegated to Verus-verified Rust core.</summary>
    public static UpdateManifest? Parse(string text)
        => RustHost.UpdateParseManifest(text) is { } m ? new UpdateManifest(m.Version, m.Changes, m.Sums) : null;

    /// <summary>The X.Y.Z a version string opens with (<c>v0.13.11-3-g27e6276a</c> is 0.13.11), or null.</summary>
    public static (int, int, int)? Parse3(string v) => RustHost.UpdateParse3(v);

    /// <summary>True when <paramref name="version"/> is strictly newer than <paramref name="mark"/> (or <paramref name="mark"/> is unset).</summary>
    public static bool BeyondMark(string version, string mark) => RustHost.UpdateVersionBeyondMark(version, mark);
}
