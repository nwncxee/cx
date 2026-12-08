using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>dof</c> group: depth of field's settings. They mimic the game's own, with its defaults and ranges, and
/// the game's own are not read.</summary>
internal static class Dof
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, NeverBlur;
    internal static readonly Knob<float> Amount, DeadZone;
    internal static readonly Knob<int> Focus;

    /// <summary><see cref="Focus"/>'s values, the stock shader's <c>DOF_FOCUS_TYPE_*</c>.</summary>
    internal const int FocusPlayer = 0, FocusPitch = 1, FocusDynamic = 2, FocusMouse = 3;

    static Dof()
    {
        G = KnobGroup.Declare("dof", "Graphics", "Post-Processing", master: "Depth of field",
                              masterHelp: "Softly blurs objects nearer or farther than your focus point while keeping menus and text sharp.",
                              masterDefault: false, order: 612, title: "Depth of field", alloyOnly: true);
        G.PanelStatus = DepthOfField.PanelLine;
        Enabled = G.Master!.AllowServer();
        Focus = G.Dropdown("focus", "Focus target", new[] { FocusPlayer, FocusPitch, FocusDynamic, FocusMouse }, FocusPitch,
                           new[] { "Player Character", "Camera Pitch", "Dynamic", "Mouse" },
                           help: "Chooses what stays sharp: your character, a distance based on camera tilt, whatever is ahead of the camera, or under your cursor.").AllowServer();
        Amount = G.Slider("amount", "Blur strength", 0f, 5f, 0.05f, 1f,
                          help: "How strongly out-of-focus areas blur with distance. Higher creates a stronger camera-lens look.").AllowServer();
        DeadZone = G.Slider("deadzone", "Focus range", 0f, 10f, 0.1f, 3f, " m",
                            help: "Depth of the sharp area around your focus point before blurring begins. Larger keeps more of the scene crisp.").AllowServer();
        NeverBlur = G.Toggle("neverblur", "Keep player sharp", true,
                             help: "Ensures your character always stays in sharp focus regardless of where the camera is aimed.").AllowServer();
    }
}
