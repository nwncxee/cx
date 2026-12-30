using CX.Framework;
using CX.Services.Setup;

namespace CX.Services.Chat.Core;

/// <summary>The <c>chat</c> group: the master (<see cref="Enabled"/>, which <see cref="ChatService.Enabled"/>
/// follows at the main menu -- off, the stock chat window runs), the User rows, the Advanced
/// input-line toys, the Chat-only markup colours, and the Hidden per-window state (<see cref="Windows"/>: every
/// <c>w&lt;N&gt;.*</c> key <see cref="ChatConfig"/> writes, edited on a window's gear, outside <c>/chat reset</c>).</summary>
internal static class ChatKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<int> TellOpen, TellName;
    /// <summary><see cref="TellName"/>'s values: what a Tell tab is called.</summary>
    internal const int TellNameLogin = 0, TellNameCharacter = 1;
    internal static readonly Knob<bool> Notify;
    internal static readonly Knob<bool> PlayerTip;
    internal static readonly Knob<bool> BehindWindows;
    /// <summary>A grab bar along the top of each chat window stretches it (<see cref="ChatWindow.WinGrabH"/>).</summary>
    internal static readonly Knob<bool> StretchTop;
    internal static readonly Knob<bool> Pairs, Markup, Counter;
    internal static readonly Knob<int> Tab;
    internal static readonly Knob<bool> DelWord, Undo, Mouse, Drafts;
    internal static readonly Knob<bool> HistRecall, HistSearch, HistSave;
    internal static readonly Knob<bool> StickyShout, StickyWhisper, StickyParty, StickyDM;
    internal static readonly Knob<uint> EmoteCol, SpeechCol, OocCol;
    internal static readonly Knob<int> Voice, VoiceGrow;
    internal static readonly Knob<float> VoiceScale, VoiceOpacity;
    internal static readonly CX.Ui.WindowPlacement VoicePlacement;
    internal static readonly Knob<float> VoiceX, VoiceY, VoiceBottom, VoiceW;
    internal static readonly Knob<bool> VoicePlaced;
    /// <summary>Where the input line that is a bar of its own was dragged, and its width (0 = the chat's).</summary>
    internal static readonly CX.Ui.WindowPlacement InputPlacement;
    /// <summary>That bar stays where it is: it has no handles.</summary>
    internal static readonly Knob<bool> InputLocked;
    internal static readonly KnobBag Windows;

    static ChatKnobs()
    {
        G = KnobGroup.Declare("chat", "Interface", "Chat", master: "Enable CX chatbox",
            masterHelp: "Replaces the stock chat with multi-window, tabbed chat, portraits, and tell routing. Off uses the stock chat window. A change made in a running game waits until you are back at the main menu.",
            order: 210, title: "Chatbox",
            header: "Per-window size, opacity, tabs, and animations live on each chat window's gear icon.");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true);

        G.Section("Messages & alerts");
        TellOpen = G.Dropdown("tellopen", "When a tell arrives", new[] { 0, 1, 2 }, 0,
                              new[] { "nothing", "open a tab", "open a window" },
                              help: "Chooses whether a tell from a new player stays in the main chat, opens a new tab, or pops out its own window.").AllowServer();
        TellName = G.Dropdown("tellname", "Name on tell tabs", new[] { TellNameLogin, TellNameCharacter }, TellNameLogin,
                              new[] { "login name", "character name" },
                              help: "What a tell tab or window is called: the player's login name, or the character they are playing. Pick the character name on a server that hides login names.").AllowServer();
        TellName.ShowIf = static () => TellOpen.V != 0;
        BehindWindows = G.Toggle("behindwindows", "Keep chat behind game windows", false,
                                 help: "Let game panels and NUI windows cover the chat and receive clicks and scrolling. Overrides Draw above NUI.");
        StretchTop = G.Toggle("stretchtop", "Stretch chat from the top edge", false,
                              help: "Adds a grab bar along the top of each chat window. Drag it to make the window taller or shorter while the bottom stays put, as in the stock chat. The corner grip still works.");
        PlayerTip = G.Toggle("playertip", "Player name on portrait hover", true,
                             help: "Hovering a portrait in the chat log shows the login name of the player who sent the line. With portraits off, hover the character's name instead.");
        Notify = G.Toggle("notify", "Desktop chat notifications", false,
                          help: "Shows a desktop notification when another player speaks to you while the game is in the background. Ignores combat and server messages.");
        HistRecall = G.Toggle("histrecall", "Up-arrow history", false,
                              help: "Pressing Up while typing brings back lines you sent earlier, and Down walks forward again. Turn this off if you hit the arrow keys by accident.").AllowServer();
        HistSave = G.Toggle("histsave", "Save chat history", true,
                            help: "Keeps your sent lines in Up-arrow history across restarts (saved in cx-chat-history.txt). Turning this off deletes the saved history.")
                    .Share(Sharing.Never);   // off deletes the file, which undoing a paste could not bring back
        HistSearch = G.Toggle("histsearch", "Prefix-search history", true, Tier.Advanced,
                              help: "Pressing Up with text already typed only recalls earlier messages starting with that text.").AllowServer();
        HistSearch.ShowIf = static () => HistRecall.V;

        G.Section("Typing & editing");
        Tab = G.Dropdown("tab", "Tab key action", new[] { TabOff, TabComplete, TabChannel }, TabChannel,
                         new[] { "off", "complete names", "cycle chat channel" },
                         help: "What Tab does while typing: nothing, autocomplete nearby and online character names, or cycle chat channels. Shift+Tab goes backward.").AllowServer();
        Mouse = G.Toggle("mouse", "Mouse cursor in chat input", true,
                         help: "Click to place the typing cursor, drag to select text, double-click a word, or triple-click the whole line.").AllowServer();
        Drafts = G.Toggle("drafts", "Keep unsent drafts", true,
                          help: "Pressing Escape closes chat without losing what you typed. Each tab remembers its own draft.").AllowServer();
        Markup = G.Toggle("markup", "Highlight emotes & speech", false,
                          help: "Colours *emotes*, \"speech\", and ((OOC)) as you type so unclosed marks stand out before you send.").AllowServer();
        Pairs = G.Toggle("pairs", "Auto-close brackets & quotes", true, Tier.Advanced,
                         help: "Automatically inserts a matching closing ), ], \", or * and wraps selected text when you type one.").AllowServer();
        Counter = G.Toggle("counter", "Show character count", false, Tier.Advanced,
                           help: "Displays your current message length at the right end of the input bar (max 4000 characters).").AllowServer();
        DelWord = G.Toggle("delword", "Delete words with Ctrl", true, Tier.Advanced,
                           help: "Ctrl+Backspace deletes the word before the cursor; Ctrl+Delete deletes the word after it.").AllowServer();
        Undo = G.Toggle("undo", "Undo and redo", true, Tier.Advanced,
                        help: "Ctrl+Z undoes your last typing change; Ctrl+Y or Ctrl+Shift+Z redoes it.").AllowServer();

        G.Section("Markup colors");
        EmoteCol = G.Swatch("emotecol", "Emote colour", 0xe0b872ff, Tier.Advanced,
                            help: "Preview colour for *emote* text while typing when Highlight emotes & speech is enabled.").AllowServer();
        SpeechCol = G.Swatch("speechcol", "Speech colour", 0xf2f2e6ff, Tier.Advanced,
                             help: "Preview colour for \"quoted speech\" while typing when Highlight emotes & speech is enabled.").AllowServer();
        OocCol = G.Swatch("ooccol", "OOC colour", 0x8c96a0ff, Tier.Advanced,
                          help: "Preview colour for ((out-of-character)) text while typing when Highlight emotes & speech is enabled.").AllowServer();

        G.Section("Sticky channels");
        StickyWhisper = G.Toggle("stickywhisper", "Whisper", false,
                                 help: "Stay in Whisper after sending a message instead of switching back to Talk.").AllowServer();
        StickyParty = G.Toggle("stickyparty", "Party", false,
                               help: "Stay in Party chat after sending a message instead of switching back to Talk.").AllowServer();
        StickyShout = G.Toggle("stickyshout", "Shout", false,
                               help: "Stay in Shout after sending a message instead of switching back to Talk.").AllowServer();
        StickyDM = G.Toggle("stickydm", "DM", false,
                            help: "Stay in DM channel after sending a message instead of switching back to Talk.").AllowServer();

        G.Section("Voice menu");
        Voice = G.Dropdown("voicemenu", "Voice command menu", new[] { VoiceOverlay, VoiceFloating }, VoiceOverlay,
                           new[] { "over the chat window", "in its own window" },
                           help: "Shows the voice menu over the main chat window, or as a standalone draggable window.").AllowServer();
        VoiceGrow = G.Dropdown("voicegrow", "Floating menu direction", new[] { VoiceDown, VoiceUp }, VoiceDown,
                               new[] { "down", "up" },
                               help: "Direction the standalone voice menu expands when a longer list opens. Up keeps the bottom edge anchored.").AllowServer();
        VoiceGrow.ShowIf = () => Voice.V == VoiceFloating;
        VoiceScale = G.Slider("voicescale", "Voice menu scale", 0.75f, 2f, 0.05f, 1f, "x", Tier.Advanced,
                              help: "Scales the CX voice command menu.").AllowServer();
        VoiceOpacity = G.Slider("voiceopacity", "Voice menu opacity", 0.25f, 1f, 0.05f, 0.92f, "", Tier.Advanced,
                                help: "Background opacity of the CX voice command menu.").AllowServer();

        VoicePlacement = new CX.Ui.WindowPlacement(G, prefix: "voice", hasW: true, defaultW: 0f, minW: 0f);
        VoiceX = VoicePlacement.X; VoiceY = VoicePlacement.Y; VoiceW = VoicePlacement.W!; VoicePlaced = VoicePlacement.Placed;
        VoiceBottom = G.Slider("voicebottom", "voicebottom", 0f, CX.Ui.WindowPlacement.RectMax, 1f, 0f, tier: Tier.Hidden).Share(Sharing.Always);

        InputPlacement = new CX.Ui.WindowPlacement(G, prefix: "input", hasW: true, defaultW: 0f, minW: 0f);
        InputLocked = G.Toggle("inputlocked", "inputlocked", false, Tier.Hidden);

        Windows = G.Bag("w");
        Windows.Shared = true;
    }

    /// <summary>The values <see cref="Tab"/> stores: nothing, name completion, or channel cycling.</summary>
    internal const int TabOff = 0, TabComplete = 1, TabChannel = 2;
    /// <summary>The values <see cref="Voice"/> stores: the menu over the main chat window, or in its own window.</summary>
    internal const int VoiceOverlay = 0, VoiceFloating = 1;
    /// <summary>The values <see cref="VoiceGrow"/> stores: the floating menu keeps its top edge, or its bottom edge.</summary>
    internal const int VoiceDown = 0, VoiceUp = 1;

    /// <summary>The tell routing mode <see cref="TellOpen"/> stores.</summary>
    internal static TellAutoOpen TellMode => (TellAutoOpen)TellOpen.V;

    /// <summary>Whether <paramref name="ch"/> stays selected after sending a line. Talk is the default channel
    /// and always sticks; Tell is ephemeral on unpinned tabs (pinned Tell tabs are clamped to Tell).</summary>
    internal static bool IsSticky(Channel ch) => ch switch
    {
        Channel.Talk    => true,
        Channel.Shout   => StickyShout.V,
        Channel.Whisper => StickyWhisper.V,
        Channel.Party   => StickyParty.V,
        Channel.DM      => StickyDM.V,
        _               => false,
    };
}

/// <summary>The <c>snippets</c> group: the Shortcuts heading of the Chat submenu. The master switches expansion;
/// <see cref="List"/> holds one shortcut per item, written <c>abbreviation expansion</c> (the first space splits
/// them), parsed by <see cref="Snippets.Parse"/>. Last in the submenu so a long list doesn't bury the chat
/// toggles.</summary>
internal static class SnippetKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<TextList> List;

    static SnippetKnobs()
    {
        G = KnobGroup.Declare("snippets", "Interface", "Chat", master: "Enable text shortcuts",
            masterHelp: "Automatically expands short abbreviations when you press Space or Enter (press Ctrl+Z right after to undo).",
            parent: "chat.enabled", order: 212, title: "Text shortcuts");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true).AllowServerDisableOnly();
        List = G.List("list", "Shortcuts", hint: "Add one:  ;bow *bows deeply*",
                      help: "Enter a trigger word, a space, and its replacement text. Press Enter to add another, or click × to remove one.")
                .Share(Sharing.Never);   // Enter expands and sends in one step, so a stranger's shortcut could run any command unseen
    }
}
