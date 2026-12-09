// Grade & haze: the player's contrast and saturation after the tonemap, and outdoor distance haze toward the sky's
// colour. All drawing is GLSL spliced into CX (cx.shader); this side keeps the rows and feeds their values through
// cx.grade (the resolve's grade vector) and a cx.shader parameter (the haze).
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.PluginSdk;

namespace CX.Plugins.Grade;

internal static unsafe class Plugin
{
    private sealed class GradeState
    {
        public CxShaderService* Shader;
        public CxGradeService* Grade;
        public int HazeParam = -1;
        public int Contrast = -1, Saturation = -1, Haze = -1, HazeSun = -1;
    }

    private static readonly GradeState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        CxShaderService* sh = Cx.Service<CxShaderService>("cx.shader", 1);
        if (sh == null) { Cx.Log("this CX has no cx.shader service; nothing to draw with"); return 1; }
        CxGradeService* gr = Cx.Service<CxGradeService>("cx.grade", 1);
        if (gr == null) { Cx.Log("this CX has no cx.grade service; nothing to grade with"); return 1; }
        _s.Shader = sh;
        _s.Grade = gr;

        _s.Contrast = Cx.Slider("contrast", "Contrast", 0.5f, 1.5f, 0.05f, 1f,
                                "Spreads the picture's tones apart around mid-grey after tone mapping. 1 is neutral.");
        _s.Saturation = Cx.Slider("saturation", "Saturation", 0f, 2f, 0.05f, 1f,
                                  "How strong colours are after tone mapping. 1 is neutral, 0 is greyscale.");
        _s.Haze = Cx.Slider("haze", "Distance haze (m)", 0f, 1000f, 25f, 400f,
                            "Outdoors, far scenery fades softly into the sky's colour, glowing toward the sun, so distance reads "
                          + "as distance. The value is how far until it is mostly hazed; 0 is off. Interiors are never hazed.",
                            CxAbi.TierAdvanced);
        _s.HazeSun = Cx.Slider("hazesun", "Haze sun glow", 0f, 1f, 0.05f, 0.1f,
                               "How much brighter the haze is looking toward the sun.", CxAbi.TierAdvanced);

        _s.HazeParam = Param(Shaders.HazeParam);
        if (_s.HazeParam < 0) return 1;
        if (!Splice(Shaders.GradeSlot, Shaders.Grade) || !Splice(Shaders.HazeSlot, Shaders.Haze)) return 1;

        Cx.Host->KnobOnChange(_s.Contrast, &OnKnob, null);
        Cx.Host->KnobOnChange(_s.Saturation, &OnKnob, null);
        Cx.Host->KnobOnChange(_s.Haze, &OnKnob, null);
        Cx.Host->KnobOnChange(_s.HazeSun, &OnKnob, null);
        Push();

        Cx.Command("gradecheck", "Runs the grade plugin's self-checks.", &OnCheck);
        Cx.Log("loaded");
        return 0;
    }

    private static int Param(string name)
    {
        byte[] b = Encoding.UTF8.GetBytes(name + "\0");
        int i;
        fixed (byte* p = b) i = _s.Shader->Param(Cx.Self, p);
        if (i < 0) Cx.Log($"cx.shader refused parameter {name} ({i})");
        return i;
    }

    private static bool Splice(string slot, string glsl)
    {
        byte[] s = Encoding.UTF8.GetBytes(slot + "\0"), g = Encoding.UTF8.GetBytes(glsl + "\0");
        int r;
        fixed (byte* ps = s) fixed (byte* pg = g) r = _s.Shader->Splice(Cx.Self, ps, pg);
        if (r != 0) Cx.Log($"cx.shader refused slot {slot} ({r})");
        return r == 0;
    }

    /// <summary>The rows' values into cx.grade and the haze parameter; cheap, allocates nothing.</summary>
    private static void Push()
    {
        Vector4 g = Pack.Grade(Cx.GetFloat(_s.Contrast), Cx.GetFloat(_s.Saturation));
        Vector4 h = Pack.Haze(Cx.GetFloat(_s.Haze), Cx.GetFloat(_s.HazeSun));
        _s.Grade->Set(g.X, g.Y, g.Z, g.W);
        _s.Shader->SetParam(_s.HazeParam, h.X, h.Y, h.Z, h.W);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnKnob(void* user, int knob) => Push();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap)
        => Cx.Reply(reply, cap, Checks.Run());
}

/// <summary>The rows' values as the GLSL reads them: zero is neutral in every lane, so a parameter nobody has set yet
/// draws the plain frame.</summary>
internal static class Pack
{
    /// <summary>The haze sun glow's tightness, the Henyey-Greenstein g: 0.6 is a hazy afternoon's forward scatter.</summary>
    internal const float HazeTightness = 0.6f;

    internal static Vector4 Grade(float contrast, float saturation) => new(contrast - 1f, saturation - 1f, 0f, 0f);

    internal static Vector4 Haze(float distance, float sun)
        => distance > 0f ? new Vector4(1f / distance, sun, HazeTightness, 0f) : Vector4.Zero;
}
