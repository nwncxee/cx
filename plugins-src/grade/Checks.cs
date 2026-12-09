// /gradecheck: the plugin's pure logic, the packing and the grade's curve as the GLSL computes it.
using System.Numerics;

namespace CX.Plugins.Grade;

internal static class Checks
{
    /// <summary>"gradecheck: N/N pass" or the first failures.</summary>
    internal static string Run()
    {
        var bad = new List<string>();
        int n = 0;
        void Expect(bool ok, string what) { n++; if (!ok) bad.Add(what); }

        Expect(Pack.Grade(1f, 1f) == Vector4.Zero, "the default rows pack to the neutral grade");
        Expect(Pack.Grade(1.5f, 0f) == new Vector4(0.5f, -1f, 0f, 0f), "contrast and saturation pack as offsets from 1");
        Expect(Pack.Haze(0f, 0.5f) == Vector4.Zero, "haze 0 is off, sun glow and all");
        Vector4 h = Pack.Haze(400f, 0.1f);
        Expect(MathF.Abs(h.X - 1f / 400f) < 1e-9f && h.Y == 0.1f && h.Z == Pack.HazeTightness, "haze packs 1 / distance, glow, tightness");

        Vector3 c = new(0.3f, 0.5f, 0.1f);
        Expect(GradeCpu(c, Vector4.Zero) == c, "the neutral grade leaves the colour bit-identical");
        Vector3 grey = GradeCpu(c, Pack.Grade(1f, 0f));
        Expect(MathF.Abs(grey.X - grey.Y) < 1e-6f && MathF.Abs(grey.Y - grey.Z) < 1e-6f, "saturation 0 is grey");
        Vector3 mid = GradeCpu(new Vector3(0.18f), Pack.Grade(1.5f, 1f));
        Expect(MathF.Abs(mid.X - 0.18f) < 1e-5f, "contrast pivots on 18% grey");
        Expect(GradeCpu(new Vector3(0.05f), Pack.Grade(1.5f, 1f)).X < 0.05f, "contrast above 1 darkens the shadows");
        Expect(GradeCpu(new Vector3(0.9f), Pack.Grade(1.5f, 1f)).X <= 1f, "...and never lifts past white");

        Expect(Shaders.Grade.Contains("vec3 CxPlugGrade(vec3 c)") && Shaders.Grade.Contains("CX_GRADE") && !Shaders.Grade.Contains("cx_plug_params"), "the grade slot text defines CxPlugGrade off CX_GRADE, never the pass block");
        Expect(Shaders.Haze.Contains("float CxHazeT(vec3 world)") && Shaders.Haze.Contains("vec3 CxHaze(vec3 lin, vec3 world)")
               && Shaders.Haze.Contains("CX_PLUG_HAZE"), "the haze slot text defines CxHaze and CxHazeT");

        return bad.Count == 0 ? $"gradecheck: {n}/{n} pass" : $"gradecheck: {n - bad.Count}/{n} pass; FAIL: {string.Join("; ", bad)}";
    }

    /// <summary>Shaders.Grade's CxPlugGrade, lane for lane.</summary>
    internal static Vector3 GradeCpu(Vector3 c, Vector4 g)
    {
        if (g.Y != 0f)
        {
            float l = Vector3.Dot(c, new Vector3(0.2126f, 0.7152f, 0.0722f));
            c = Vector3.Max(Vector3.Lerp(new Vector3(l), c, 1f + g.Y), Vector3.Zero);
        }
        if (g.X != 0f)
        {
            float pivot = MathF.Log2(0.18f);
            static float L(float v) => MathF.Log2(MathF.Max(v, 1e-5f));
            c = new Vector3(float.Exp2((L(c.X) - pivot) * (1f + g.X) + pivot),
                            float.Exp2((L(c.Y) - pivot) * (1f + g.X) + pivot),
                            float.Exp2((L(c.Z) - pivot) * (1f + g.X) + pivot));
            c = Vector3.Min(c, Vector3.One);
        }
        return c;
    }
}
