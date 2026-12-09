// The GLSL this plugin splices into CX's slots (cx.shader): cx_plug_grade in the resolve, cx_plug_haze in the fog.
namespace CX.Plugins.Grade;

internal static class Shaders
{
    /// <summary>The cx.shader parameter the haze reads as CX_PLUG_HAZE.</summary>
    internal const string HazeParam = "haze";
    /// <summary>The slots this plugin fills.</summary>
    internal const string GradeSlot = "grade", HazeSlot = "haze";

    /// <summary>glsl/grade.glsl. CX_GRADE, cx.grade's vector (the resolve binds no pass block, so not a cx.shader
    /// parameter): x = contrast - 1, y = saturation - 1, so an unset vector is the neutral grade. Skipped at neutral so
    /// the default frame is bit-identical to no plugin.</summary>
    internal static string Grade => Read("grade.glsl");

    /// <summary>glsl/haze.glsl. CX_PLUG_HAZE: x = 1 / haze distance (0 = off), y = sun glow, z = glow tightness g. CX's
    /// uFogHaze.x says where outdoor air may haze at all, and uFogHazeColor is the sky colour it hazes toward.</summary>
    internal static string Haze => Read("haze.glsl");

    /// <summary>An embedded file's text, LF line ends; empty when the plugin carries no such file.</summary>
    private static string Read(string name)
    {
        using Stream? s = typeof(Shaders).Assembly.GetManifestResourceStream(name);
        if (s == null) return "";
        using var r = new StreamReader(s);
        return r.ReadToEnd().Replace("\r\n", "\n");
    }
}
