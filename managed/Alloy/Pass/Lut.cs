using CX.Framework;
using CX.Services.Camera;

namespace CX.Alloy;

/// <summary>The <c>lut</c> group: 3D color look-up table grading settings read by <see cref="LutPass"/>.
/// Kept in its own group rather than <see cref="Post"/> so a single-player area's <c>cx.lut.*</c> local
/// variables hold only color grading and never lock the player's anti-aliasing, render scale, or bloom.</summary>
internal static class Lut
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<string> Name;
    internal static readonly Knob<float> Strength, Fade;
    internal static readonly KnobButton Build;

    static Lut()
    {
        G = KnobGroup.Declare("lut", "Graphics", "Post-Processing",
                              master: "Color grading (LUT)",
                              masterHelp: "Applies a 3D color look-up table (LUT) for area or server color grading.",
                              masterDefault: true,
                              masterChanged: Capabilities.Refresh,
                              order: 620,
                              title: "Color grading (LUT)",
                              alloyOnly: true);
        G.Status = LutPass.Describe;
        Enabled = G.Master!.AllowServer();
        Build = G.Button("build", "Make your own look", PhotoPanel.OpenColor,
                         help: "Opens photo mode on its Color tab, where sliders and curves make a LUT of your own while you watch the game. Save it there to use it while playing.");
        Build.Enabled = static () => PhotoMode.Enabled.V;
        Name = G.Text("name", "Active LUT", "", tier: Tier.Advanced,
                      help: "3D LUT resref (.txt Adobe .cube or .tga strip/Hald CLUT) from haks, NWSync, or override. Leave blank or set to none to disable.")
                .AllowServer();
        Strength = G.Slider("strength", "LUT strength", 0f, 1f, 0.05f, 1f,
                            help: "Blend strength of the active color LUT. 0 leaves the image ungraded; 1 applies full LUT grading.")
                    .AllowServer();
        Fade = G.Slider("fade", "LUT transition", 0f, 10f, 0.25f, 0.5f, tier: Tier.Advanced,
                        help: "Seconds to smoothly crossfade when switching LUTs or entering an area with a different LUT. 0 switches instantly.")
                .AllowServer();
    }
}
