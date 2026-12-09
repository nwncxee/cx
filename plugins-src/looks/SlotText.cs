// The plugin's GLSL, embedded: each slot text with the files of this plugin it includes spliced in.
using System.Text;

namespace CX.Plugins.Looks;

internal static class SlotText
{
    private const string Include = "#include \"";

    /// <summary>File <paramref name="name"/> with every <c>#include</c> of a file this plugin carries replaced by that
    /// file's text; CX's cx_* includes are left for CX.</summary>
    internal static string Stage(string name) => Splice(Read(name), 0);

    private static string Splice(string text, int depth)
    {
        if (depth > 4) return text;
        var sb = new StringBuilder(text.Length);
        foreach (string line in text.Split('\n'))
        {
            string t = line.Trim();
            string own = t.StartsWith(Include, StringComparison.Ordinal) && t.EndsWith('"') ? t[Include.Length..^1] : "";
            if (own.Length > 0 && Exists(own)) sb.Append(Splice(Read(own), depth + 1));
            else sb.Append(line).Append('\n');
        }
        return sb.ToString();
    }

    private static bool Exists(string name) => typeof(SlotText).Assembly.GetManifestResourceInfo("glsl/" + name) != null;

    /// <summary>An embedded file's text, LF line ends; empty when the plugin carries no such file.</summary>
    internal static string Read(string name)
    {
        using Stream? s = typeof(SlotText).Assembly.GetManifestResourceStream("glsl/" + name);
        if (s == null) return "";
        using var r = new StreamReader(s);
        return r.ReadToEnd().Replace("\r\n", "\n");
    }
}
