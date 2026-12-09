// The layer's GLSL, embedded in the plugin: its own snow_* includes spliced here, CX's cx_* ones left for CX.
using System.Text;

namespace CX.Plugins.Snow;

internal static class Glsl
{
    /// <summary>The plugin's own libraries' prefix; any other include is CX's.</summary>
    private const string OwnPrefix = "snow_";
    private const string Include = "#include \"";

    /// <summary>Stage <paramref name="name"/> with every <c>#include "snow_*.glsl"</c> replaced by that file's text.</summary>
    internal static string Stage(string name) => Splice(Read(name), 0);

    private static string Splice(string text, int depth)
    {
        if (depth > 4) return text;
        var sb = new StringBuilder(text.Length);
        foreach (string line in text.Split('\n'))
        {
            string t = line.Trim();
            if (t.StartsWith(Include + OwnPrefix, StringComparison.Ordinal) && t.EndsWith('"'))
                sb.Append(Splice(Read(t[Include.Length..^1]), depth + 1));
            else sb.Append(line).Append('\n');
        }
        return sb.ToString();
    }

    /// <summary>An embedded file's text, LF line ends; empty when the plugin carries no such file.</summary>
    internal static string Read(string name)
    {
        using Stream? s = typeof(Glsl).Assembly.GetManifestResourceStream(name);
        if (s == null) return "";
        using var r = new StreamReader(s);
        return r.ReadToEnd().Replace("\r\n", "\n");
    }
}
