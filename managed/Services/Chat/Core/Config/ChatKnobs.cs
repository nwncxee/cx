using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>The <c>chat</c> group: the Restart master (<see cref="Enabled"/>, read through <c>Boot</c> -- off,
/// <c>ChatService.Initialize</c> installs nothing and the stock chat window runs), the User rows, the Advanced
/// input-line toys, the Chat-only markup colours, and the Hidden per-window state (<see cref="Windows"/>: every
/// <c>w&lt;N&gt;.*</c> key <see cref="ChatConfig"/> writes, edited on a window's gear, outside <c>/chat reset</c>).</summary>
internal static class ChatKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<int> TellOpen;
    internal static readonly Knob<bool> Notify;
    internal static readonly Knob<bool> Pairs, Markup, Counter;
    internal static readonly Knob<int> Tab;
    internal static readonly Knob<bool> DelWord, Undo, Mouse, Drafts;
    internal static readonly Knob<bool> HistSearch, HistSave;
    internal static readonly Knob<bool> StickyShout, StickyWhisper, StickyParty, StickyDM;
    internal static readonly Knob<uint> EmoteCol, SpeechCol, OocCol;
    internal static readonly Knob<int> Voice, VoiceGrow;
    internal static readonly Knob<float> VoiceX, VoiceY, VoiceBottom, VoiceW;
    internal static readonly Knob<bool> VoicePlaced;
    internal static readonly KnobBag Windows;

    static ChatKnobs()
    {
        G = KnobGroup.Declare("chat", "Interface", "Chat", master: "Enable the CX chatbox",
            masterHelp: "CX's own chat: multiple windows, tabs, portraits, tells routing. Off, the stock chat window runs. Takes effect at the next launch.",
            masterEffect: Effect.Restart, order: 210,
            header: "Window animation, background opacity and shape, and tabs are on each window's own gear; the colours "
                  + "come from the look under UI.");
        Enabled = G.Master!;
        TellOpen = G.Dropdown("tellopen", "When a tell arrives", new[] { 0, 1, 2 }, 0,
                              new[] { "nothing", "open a tab", "open a window" },
                              help: "Where a tell from someone new lands: nowhere special, a new tab in the main window, or its own window.").AllowServer();
        Notify = G.Toggle("notify", "Desktop notification when a player speaks", false,
                          help: "While the game window is in the background, a line another player's character says to you (talk, whisper, shout, party, tell, or a DM speaking) shows as a desktop notification. Server messages, combat and feedback never do. At most three a second; lines past that raise none.");
        Voice = G.Dropdown("voicemenu", "Voice command menu", new[] { VoiceOverlay, VoiceFloating }, VoiceOverlay,
                           new[] { "over the chat window", "in its own window" },
                           help: "Where the voice command menu shows. Over the chat window, it fades in on top of the main chat window. In its own window, drag it by its title to anywhere on the screen and it opens there from then on.").AllowServer();
        VoiceGrow = G.Dropdown("voicegrow", "Voice command menu grows", new[] { VoiceDown, VoiceUp }, VoiceDown,
                               new[] { "down", "up" },
                               help: "In its own window, which way the menu grows when a longer list opens. Up keeps its bottom edge where you put it.").AllowServer();

        G.Section("Typing");
        Pairs = G.Toggle("pairs", "Close brackets and quotes", true, Tier.Advanced,
                         help: "Typing ( [ \" or * adds the closing mark after the cursor, and typing it again steps over it. Backspace between an empty pair removes both. With text selected, the mark wraps it: select a few words, press * and they become *a few words*.").AllowServer();
        Tab = G.Dropdown("tab", "Tab key", new[] { TabOff, TabComplete, TabChannel }, TabChannel,
                         new[] { "off", "complete names", "cycle chat channel" },
                         help: "What Tab does while typing in chat: nothing, finish a name at the cursor (nearest people and creatures first, then everyone online; Shift+Tab steps back), or cycle the active chat channel (Shift+Tab goes backward).").AllowServer();
        Markup = G.Toggle("markup", "Colour emotes, speech and OOC", false,
                          help: "While you type, *emotes*, \"speech\" and ((out of character)) text take their own colours, so a missing closing * shows before you send.").AllowServer();
        Counter = G.Toggle("counter", "Show a character count", false, Tier.Advanced,
                           help: "A running count of the characters in the line, at the right end of the typing bar. A line holds up to 4000.").AllowServer();

        G.Section("Editing");
        DelWord = G.Toggle("delword", "Delete whole words with Ctrl", true, Tier.Advanced,
                           help: "Ctrl+Backspace deletes the word before the cursor, Ctrl+Delete the word after it.").AllowServer();
        Undo = G.Toggle("undo", "Undo and redo", true, Tier.Advanced,
                        help: "Ctrl+Z takes back the last change to the line, Ctrl+Y (or Ctrl+Shift+Z) puts it back.").AllowServer();
        Mouse = G.Toggle("mouse", "Place the cursor with the mouse", true,
                         help: "Click in the typing bar to move the cursor, drag to select, double-click to select a word, triple-click for the whole line. Shift+click extends the selection.").AllowServer();
        Drafts = G.Toggle("drafts", "Keep unsent lines", true,
                          help: "Escape closes the input without losing what you typed; it is back the next time you open chat. Each tab keeps its own unsent line, so you can answer a tell and come back to a half-written post.").AllowServer();

        G.Section("Sticky channels");
        StickyShout = G.Toggle("stickyshout", "Shout", false,
                               help: "Stay on Shout after sending a message instead of returning to Talk (or the last sticky channel).").AllowServer();
        StickyWhisper = G.Toggle("stickywhisper", "Whisper", false,
                                 help: "Stay on Whisper after sending a message instead of returning to Talk (or the last sticky channel).").AllowServer();
        StickyParty = G.Toggle("stickyparty", "Party", false,
                               help: "Stay on Party after sending a message instead of returning to Talk (or the last sticky channel).").AllowServer();
        StickyDM = G.Toggle("stickydm", "DM", false,
                            help: "Stay on DM after sending a message instead of returning to Talk (or the last sticky channel).").AllowServer();

        G.Section("History");
        HistSearch = G.Toggle("histsearch", "Search history by what you typed", true, Tier.Advanced,
                              help: "With text in the line, Up recalls only earlier lines that start with it. With an empty line, Up walks every line.").AllowServer();
        HistSave = G.Toggle("histsave", "Remember sent lines between sessions", true,
                            help: "Lines you sent stay in the Up-arrow history after a restart. They are kept in cx-chat-history.txt beside cx.cfg; turning this off deletes the file.");

        G.Section("Markup colours");
        EmoteCol = G.Swatch("emotecol", "Emote colour", 0xe0b872ff, Tier.Advanced).AllowServer();
        SpeechCol = G.Swatch("speechcol", "Speech colour", 0xf2f2e6ff, Tier.Advanced).AllowServer();
        OocCol = G.Swatch("ooccol", "OOC colour", 0x8c96a0ff, Tier.Advanced).AllowServer();

        VoiceX = G.Slider("voicex", "voicex", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        VoiceY = G.Slider("voicey", "voicey", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        VoiceBottom = G.Slider("voicebottom", "voicebottom", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        VoiceW = G.Slider("voicew", "voicew", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        VoicePlaced = G.Toggle("voiceplaced", "voiceplaced", false, Tier.Hidden);

        Windows = G.Bag("w");
    }

    /// <summary>The values <see cref="Tab"/> stores: nothing, name completion, or channel cycling.</summary>
    internal const int TabOff = 0, TabComplete = 1, TabChannel = 2;
    /// <summary>The values <see cref="Voice"/> stores: the menu over the main chat window, or in its own window.</summary>
    internal const int VoiceOverlay = 0, VoiceFloating = 1;
    /// <summary>The values <see cref="VoiceGrow"/> stores: the floating menu keeps its top edge, or its bottom edge.</summary>
    internal const int VoiceDown = 0, VoiceUp = 1;
    /// <summary>The floating voice menu's spot is screen px; the menu clamps itself on-screen when it opens.</summary>
    private const float RectMax = 16384f;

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
        G = KnobGroup.Declare("snippets", "Interface", "Chat", master: "Expand chat shortcuts",
            masterHelp: "Type a shortcut, then a space (or Enter), and it turns into its text. Ctrl+Z right after takes it back.",
            parent: "chat.enabled", order: 212, title: "Shortcuts");
        Enabled = G.Master!.AllowServerDisableOnly();
        List = G.List("list", "Shortcuts", hint: "Add one:  ;bow *bows deeply*",
                      help: "Each entry is the word to type, a space, then what it becomes. Enter adds the next one; clear an entry or press × to remove it.");
    }
}
