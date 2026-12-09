// The bounce term's GLSL, embedded: the 'bake' slot (bake.glsl).
namespace CX.Plugins.BakeBounce;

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
