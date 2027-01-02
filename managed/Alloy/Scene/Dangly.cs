using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>dangly</c> group (docs/spec/dangly-motions.md section 7): what the dangly dispatch reads
/// once per part per frame. <see cref="Motion"/> chooses between each node's generated rig and the stock
/// solve; with the toggle of its kind off a node moves the stock way. The master is ChatOnly (ADR 0030) and off means rigid
/// parts. Touched from <see cref="RenderCommands.Register"/> so it declares on the main thread.</summary>
internal static class Dangly
{
    /// <summary>The two <see cref="Motion"/> values: each node's own class, or the stock solve for every part.</summary>
    internal const string MotionAuto = "auto", MotionVanilla = "vanilla";

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Sway, Swing, Jiggle, Collide, Cloak;
    internal static readonly Knob<string> Motion;
    internal static readonly Knob<float> WindGain, Tilt, Breeze, Cage, Strand, Still;

    static Dangly()
    {
        G = KnobGroup.Declare("dangly", "Graphics", "Effects & Visuals", master: "Swaying cloaks and hair",
            masterHelp: "Cloaks, hair, banners and other swaying parts move with wind and their own weight. Off, "
                      + "they go rigid: nothing else sways them, so this is a cfg-only switch.",
            masterTier: Tier.ChatOnly, order: 664, title: "Cloth & hair physics", alloyOnly: true);
        Enabled = G.Master!.AllowServer();

        Motion = G.Dropdown("motion", "Physics style", new[] { MotionAuto, MotionVanilla }, MotionAuto,
                            new[] { "automatic", "stock" },
                            help: "Automatic gives cloaks, hair, banners, and leaves natural swinging and swaying motion. "
                                + "Stock uses the game's original simple sway.").AllowServer();

        G.Section("Forces");
        WindGain = G.Slider("windgain", "Wind strength", 0f, 3f, 0.05f, 1f,
                            help: "How strongly wind and character movement push cloaks, banners, and hair. 0 removes wind push.").AllowServer();
        Tilt = G.Slider("tilt", "Gravity pull", 0f, 1f, 0.05f, 1f,
                        help: "How naturally hanging cloth and chains droop toward the ground when tilted. 0 keeps them stiff.").AllowServer();
        Breeze = G.Slider("breeze", "Minimum outdoor breeze", 0f, 2f, 0.05f, 0.5f,
                          help: "Adds a gentle baseline breeze outdoors so calm areas still show subtle motion. 0 uses only the area's wind. Automatic physics only.").AllowServer();

        G.Section("Movement");
        Cloak = G.Toggle("cloak", "Cloak physics", false,
                         help: "Cloaks hang, swing and blow by their own weight instead of following the game's fixed animations. "
                             + "Sitting, kneeling, lying and distant characters keep the animations. Off by default.").AllowServer();
        Strand = G.Slider("strand", "Long hair & tail swing", 0f, 2f, 0.05f, 1f,
                          help: "How freely long hair, braids, and tails swing while moving without clipping through the body. 0 keeps them stiff. Automatic physics only.").AllowServer();
        Cage = G.Slider("cage", "Short cloth & hair range", 0.5f, 4f, 0.1f, 1.5f, tier: Tier.Advanced,
                        help: "How far short hair, worn clothing, and small plants may sway from their resting spot. Higher allows looser motion. Automatic physics only.").AllowServer();

        G.Section("");
        Sway = G.Toggle("sway", "sway", true, tier: Tier.ChatOnly,
                        help: "Off, vegetation and other parts free at the top move the stock way.").AllowServer();
        Swing = G.Toggle("swing", "swing", true, tier: Tier.ChatOnly,
                         help: "Off, cloth and rigging move the stock way.").AllowServer();
        Jiggle = G.Toggle("jiggle", "jiggle", true, tier: Tier.ChatOnly,
                          help: "Off, body parts and creature appendages move the stock way.").AllowServer();
        Collide = G.Toggle("collide", "collide", true, tier: Tier.ChatOnly,
                           help: "Off, banners and other hanging cloth swing through the walls and floors they "
                               + "hang beside. Automatic motion only.").AllowServer();
        Still = G.Slider("still", "still", 0f, 1f, 0.001f, 0.01f, tier: Tier.ChatOnly).AllowServer();
    }
}
