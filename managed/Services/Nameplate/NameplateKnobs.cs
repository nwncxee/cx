using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Nameplate;

/// <summary>The <c>nameplate</c> group and the storage <see cref="NameplateService"/> reads on the frame: the
/// master (off = the engine's own bubble mode back, stock names and bubbles draw; live both ways), then one
/// section per thing drawn. <see cref="Queue"/> and <see cref="Lines"/> stop at the table's
/// <see cref="PlateTable.MaxLines"/>/<see cref="PlateTable.MaxWrapped"/>, past which the drain clamps silently.</summary>
internal static class NameplateKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Portraits, Background, HealthBand, ChannelStyle, ClickToTell,
                                        WhileTalking, Apart, Titles, Shadow, PortraitFrame;
    /// <summary>The plate names' text (<c>nameplate.font</c> / <c>typeface</c> / <c>outline</c>, the outline the old
    /// toggle's key) and the chat bubbles' (<c>nameplate.bubble*</c>).</summary>
    internal static readonly TextStyle Plate, Bubble;
    internal static readonly Knob<string> Look, Padding;
    internal static readonly Knob<float> MaxDist, Width, FadeDist, BgOpacity;
    internal static readonly Knob<int> Queue, Lines, Anim, PortraitLines;
    /// <summary>Percent of a plate's or bubble's alpha left while the scene hides its creature; 100 = no scene test.</summary>
    internal static readonly Knob<int> BehindWalls;
    /// <summary>A mask of <see cref="SpeakerName"/> and <see cref="SpeakerPortrait"/>.</summary>
    internal static readonly Knob<int> Speaker;
    internal static readonly KnobButton Probe;

    internal const string LookAuto = "auto", LookNative = "native", LookFlat = "flat", LookMinimal = "minimal";
    internal const string PadCompact = "compact", PadNormal = "normal", PadSpacious = "spacious";

    /// <summary>Design-px bounds of the text wrap width (bubbles AND plate names).</summary>
    internal const float WidthMin = 120f, WidthMax = 480f;
    /// <summary>Upper bound of the distance knobs, so a file cannot ask for an unbounded cull radius.</summary>
    internal const float DistMax = 100f;
    /// <summary><see cref="Speaker"/>'s bits: the name header over a bubble, the portrait beside it.</summary>
    internal const int SpeakerName = 1, SpeakerPortrait = 2;

    static NameplateKnobs()
    {
        G = KnobGroup.Declare("nameplate", "Interface", "Nameplates & Combat", master: "Enable CX nameplates & chat bubbles",
            masterHelp: "Draws sharper nameplates, portraits, and stacked speech bubbles over characters. Off uses the stock game's names and bubbles. The game's own \"Text bubble mode: Off\" hides chat bubbles here too.",
            order: 220, title: "Nameplates & chat bubbles");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true).AllowServer();

        G.Section("Nameplates");
        Portraits = G.Toggle("portraits", "Show portraits", true,
                             help: "Displays each creature's portrait next to its nameplate.").AllowServer();
        HealthBand = G.Toggle("healthband", "Show damage level", true,
                              help: "Displays each creature's damage level (such as Uninjured or Badly Wounded) beneath its name, matching the stock game. Off hides the damage level line.").AllowServer();
        Apart = G.Toggle("apart", "Prevent overlapping names", false,
                         help: "Spreads nearby nameplates apart so crowded names stay readable. Off lets them overlap like the stock game.").AllowServer();
        WhileTalking = G.Toggle("whiletalking", "Show name while talking", false,
                                help: "Keeps a character's nameplate visible under their chat bubble when hovered or holding Tab.").AllowServer();
        Titles = G.Toggle("titles", "Separate bracketed titles", true, Tier.Advanced,
                          help: "Moves bracketed titles like [Archmage] onto their own line below the name.").AllowServer();
        ClickToTell = G.Toggle("clicktotell", "Click name to send tell", false, Tier.Advanced,
                               help: "Clicking a player's nameplate opens a tell to them (consumes the click instead of targeting the world).").AllowServer();
        Plate = new TextStyle(G, "names", outline: 1, tier: Tier.Advanced);

        G.Section("Chat bubbles");
        Speaker = G.Dropdown("speaker", "Bubble header", new[] { SpeakerName | SpeakerPortrait, SpeakerName, SpeakerPortrait, 0 },
                             SpeakerName | SpeakerPortrait, new[] { "Name and portrait", "Name only", "Portrait only", "Neither (stock)" },
                             help: "Shows the speaker's name and/or portrait on chat bubbles. Avoids duplicating what a visible nameplate already shows.").AllowServer();
        Queue = G.Dropdown("queue", "Stacked messages", new[] { 1, 2, 3, 4 }, 2,
                           help: "How many recent messages stay stacked in a character's chat bubble (stock keeps 1).").AllowServer();
        ChannelStyle = G.Toggle("channelstyle", "Style by channel", true, Tier.Advanced,
                                help: "Applies distinct colours and emphasis to shouts, whispers, and emotes.").AllowServer();
        Bubble = new TextStyle(G, "chat bubbles", prefix: "bubble", outline: 1, tier: Tier.Advanced);
        // ponytail: 6 lines tops, as the portrait is the engine's MEDIUM (64x100) image; a bigger one needs the LARGE fetched
        PortraitLines = G.Dropdown("portraitsize", "Portrait size", new[] { 2, 3, 4, 5, 6 }, 3,
                                   new[] { "2 lines", "3 lines", "4 lines", "5 lines", "6 lines" }, tier: Tier.ChatOnly,
                                   help: "How tall the portrait beside a bubble is, in lines of bubble text.").AllowServer();
        Lines = G.Slider("lines", "Lines per message", 1, PlateTable.MaxWrapped, 1, PlateTable.MaxWrapped, tier: Tier.ChatOnly,
                         help: "A longer message is cut to this many wrapped lines.").AllowServer();

        G.Section("Visibility & style");
        Background = G.Toggle("background", "Show background box", true,
                              help: "Draws a themed panel behind names and chat bubbles for readability. Colours follow Interface » Theme & Fonts.").AllowServer();
        Look = G.Dropdown("look", "Box style", new[] { LookAuto, LookNative, LookFlat, LookMinimal }, LookAuto,
                          new[] { "Follow UI theme", "Game art", "Flat colour", "Minimal" },
                          help: "How nameplate and chat bubble boxes are drawn. Follow UI theme matches your global Theme & Fonts setting; Minimal removes borders and drop shadows.").AllowServer();
        Look.ShowIf = () => Background.V;
        BgOpacity = G.Slider("bgopacity", "Background opacity", 0.2f, 1f, 0.05f, 0.80f, "", Tier.Advanced,
                             help: "Background opacity of themed nameplate and chat bubble boxes.").AllowServer();
        BgOpacity.ShowIf = () => Background.V;
        Padding = G.Dropdown("padding", "Box padding", new[] { PadCompact, PadNormal, PadSpacious }, PadNormal,
                             new[] { "Compact", "Normal", "Spacious" }, tier: Tier.Advanced,
                             help: "Inner spacing inside nameplate and chat bubble boxes.").AllowServer();
        Shadow = G.Toggle("shadow", "Drop shadow", true, Tier.Advanced,
                          help: "Draws a soft exterior drop shadow behind nameplate and chat bubble boxes.").AllowServer();
        Shadow.ShowIf = () => Background.V && Look.V != LookMinimal;
        PortraitFrame = G.Toggle("portraitframe", "Frame portraits", true, Tier.Advanced,
                                 help: "Draws a thin themed border around portraits on nameplates and speech cards.").AllowServer();
        PortraitFrame.ShowIf = () => Portraits.V || (Speaker.V & SpeakerPortrait) != 0;
        MaxDist = G.Slider("maxdist", "Visible distance", 0f, DistMax, 5f, 45f, "m",
                           help: "Maximum distance at which names and bubbles appear. Set to 0 to show at any range.").AllowServer();
        BehindWalls = G.Slider("behindwalls", "Opacity behind walls", 0, 100, 5, 100, "%",
                               help: "How visible names and bubbles stay when a wall or terrain blocks line of sight (100% is always opaque, 0% hides them).").AllowServer().NeedsAlloy();
        FadeDist = G.Slider("fadedist", "Fade distance", 0f, DistMax, 1f, 10f, "m", Tier.Advanced,
                            help: "Distance over which names and bubbles smoothly fade out before disappearing.").AllowServer();
        Width = G.Slider("width", "Maximum text width", WidthMin, WidthMax, 10f, 300f, "px", Tier.Advanced,
                         help: "Widest a nameplate or chat bubble grows before wrapping to a new line.").AllowServer();
        Anim = G.Slider("anim", "Animation", 0, 1000, 10, 180, "ms", Tier.ChatOnly, help: "0 = they pop in.").AllowServer();
        Probe = G.Button("probe", "probe", NameplateService.ArmProbe, Tier.ChatOnly);
    }
}
