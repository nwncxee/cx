// The relief terms' GLSL, embedded: the 'ai' slot (ai.glsl).
namespace CX.Plugins.Aitex;

internal static class Glsl
{
    /// <summary>An embedded file's text, LF line ends; empty when the plugin carries no such file.</summary>
    internal static string Read(string name)
    {
        using Stream? s = typeof(Glsl).Assembly.GetManifestResourceStream(name);
        if (s == null) return "";
        using var r = new StreamReader(s);
        return r.ReadToEnd().Replace("\r\n", "\n");
    }
}
