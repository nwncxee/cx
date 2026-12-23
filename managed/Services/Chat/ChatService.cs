using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>
/// Native-C# chatbox: one <see cref="IExtenderService"/> whose concerns live in pure Core
/// classes (<c>Chat/Core/</c>, unit-testable, no native refs) behind this thin shell of
/// hooks/GL/SDL. State is static because the <c>[UnmanagedCallersOnly]</c> handlers must be.
/// Coexists with <c>HotkeyInputService</c>; does not absorb it.
/// </summary>
public sealed unsafe partial class ChatService : IExtenderService
{
    private static ExtenderLog? _log;

    /// <summary>Shared arbitration flag: <c>HotkeyInputService</c> reads this to
    /// suppress gameplay hotkeys while the chat edit control owns the keyboard.
    /// Only ever set true with the chatbox up (<see cref="Enabled"/>).</summary>
    public static volatile bool IsTyping;

    /// <summary>The keyboard is wanted by chat typing OR an inline settings-field edit. HotkeyInputService
    /// routes keys/text into ChatService and suppresses gameplay hotkeys whenever this is true.</summary>
    public static bool WantsKey => Owns(IsTyping, _settings);

    /// <summary>Chat owns the keyboard while the player types or a field of the gear panel <paramref name="settings"/> is edited.</summary>
    private static bool Owns(bool typing, SettingsWindow settings) => typing || settings.Editing;

    /// <summary>The chat master, as it booted (<c>chat.enabled</c>, a Restart row -- ADR 0025). Off, the chatbox
    /// installs nothing: no tap, render, input capture or suppression, so the stock chat window runs untouched
    /// and HotkeyInputService observes the vanilla chat-focus hooks instead. The one pivot both services read.</summary>
    public static bool Enabled => ChatKnobs.Enabled.Boot;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        UiCategory.Declare();
        // The chat windows as a snap target for every other window's move, and their move or resize as a reason to show
        // the grid; both before the self-checks, and with the chatbox off too (the sources then answer nothing).
        WindowSnap.Register(WindowSnap.Order.Chat, WriteChatSnapRects);
        WindowSnap.RegisterPlacing(AnyWindowPlacing);
        SelfCheckGuard.Run("ChatService", log, () =>
        {
            ChatWindow.SelfCheck(log);
            ChatLayout.SelfCheck(log);
            SettingsWindow.SelfCheck(log);
            TellTarget.SelfCheck(log);
            TellRouter.SelfCheck(log);
            WindowRenderer.SelfCheck(log);
            InputMarkup.SelfCheck(log);
            InputStripLayout.SelfCheck(log);
            RowAlign.SelfCheck(log);
            TextWrapper.SelfCheck(log);
            ChatAnim.SelfCheck(log);
            ChatConfig.SelfCheck(log);
            TextRig.SelfCheck(log);
            FontRegistry.SelfCheck(log);
            FontRegistryApprovedExamples.SelfCheck(log);
            EditBuffer.SelfCheck(log);
            ChatCommands.SelfCheck(log);
            InboundChannel.SelfCheck(log);
            TypingSignal.SelfCheck(log);
            Snippets.SelfCheck(log);
            NameCompleter.SelfCheck(log);
            HistoryFile.SelfCheck(log);
            SpeechNotify.SelfCheck(log);
            TypingBarRegressions.SelfCheck(log);
            ChatWindowRegressions.SelfCheck(log);
            TypingBarApprovedExamples.SelfCheck(log);
            InputWindowApprovedExamples.SelfCheck(log);
            ClickThroughApprovedExamples.SelfCheck(log);
            WindowPickerApprovedExamples.SelfCheck(log);
            FocusLossApprovedExamples.SelfCheck(log);
            ChatScrollApprovedExamples.SelfCheck(log);
            VoiceMenuRegressions.SelfCheck(log);
            ChatSaveRegressions.SelfCheck(log);
            ChatStore.SelfCheck(log);
        });
        if (!Enabled)   // chat.enabled=0 at boot: install nothing -> the stock chat window runs
        {
            log.Info("ChatService: chat.enabled=0 -- standing down, vanilla chat left intact (/chat enabled 1 + relaunch)");
            return;
        }
        if (!SymbolMap.Require(log, "ChatService", RequiredSymbols)) return;   // whole or nothing
        SelfCheckGuard.Run("ChatService.MessageCore", log, () =>
        {
            ColorRunParser.SelfCheck(log);
        });
        InitRender(log, hooks);        // own SwapBuffers -> draw the window (bakes the atlas)
        InitEditControl(log);          // commands, history, player resolver
        InitRustHooks(hooks);          // all inbound tap, minor latch, suppression & opener hooks live in cx_host
        ChatKnobs.TellName.Changed = RelabelTells;
        ChatKnobs.StretchTop.Changed = RelayoutHeaders;
        _ = SymbolMap.Require(log, "Chat desktop notifications", SymbolMap.SdlGetKeyboardFocus);   // unresolved: never notifies
    }

    /// <summary>The chat unit: every symbol the chatbox cannot run without -- ingest tap, vanilla
    /// suppression, openers, senders, name lookups, SDL text/clipboard, the glyph bake and the GL loader. One
    /// unresolved member stands the whole feature down (a half-live chatbox is worse than vanilla). Optional and
    /// NOT listed: AurTextureGet (portraits), GetModule (game-time stamps fall back to wall clock).</summary>
    private static readonly string[] RequiredSymbols =
    {
        SymbolMap.AppendToMsgBuffer, SymbolMap.AppendToChatBuffer, SymbolMap.ChatWindowSetFilter,
        SymbolMap.ChatWindowShow, SymbolMap.ChatPromptShow, SymbolMap.SetFocusChatPrompt, SymbolMap.ShowChatPrompt,
        SymbolMap.PrepChatPromptForTell, SymbolMap.ChatPromptSetFocus, SymbolMap.ChatPromptCtor, SymbolMap.GuiPanelDeactivate,
        SymbolMap.ChatWindowDoSplitScreen,
        SymbolMap.SendChatTalk, SymbolMap.SendChatShout, SymbolMap.SendChatWhisper, SymbolMap.SendChatParty,
        SymbolMap.SendChatDM, SymbolMap.SendChatTell, SymbolMap.SendChatTellId, SymbolMap.NotifyServerGuiEvent,
        SymbolMap.GetPlayerByPlayerName, SymbolMap.GetPlayerByCreatureName, SymbolMap.AppManager,
        SymbolMap.SwapBuffers,
        SymbolMap.SdlStartTextInput, SymbolMap.SdlGetClipboardText, SymbolMap.SdlSetClipboardText, SymbolMap.SdlFree,
        SymbolMap.SdlGlGetProcAddress, SymbolMap.StbttInitFont, SymbolMap.StbttScaleForPixelHeight,
        SymbolMap.StbttGetFontVMetrics, SymbolMap.StbttGetCodepointHMetrics, SymbolMap.StbttGetCodepointBitmapBox,
        SymbolMap.StbttMakeCodepointBitmap, SymbolMap.StbttGetCodepointSDF, SymbolMap.StbttFreeSDF,
    };

    /// <summary>Backlog every ingested line lands in; tab views read from it.</summary>
    private static readonly ChatStore _store = new();

    private static long _ingestCount;

    /// <summary>Log the first line and every Nth after, so a live run leaves visible tap-&gt;store proof.</summary>
    private const int LogEveryNth = 50;

    /// <summary>Install all Chat engine hooks (inbound tap, server-chat minor latch, vanilla suppression,
    /// Windows inlined-Show fix-ups, and chat openers) in <c>cx_host::services::chat</c>.</summary>
    private static void InitRustHooks(HookService hooks)
    {
        _ = RustHost.ChatInit(
            hooks,
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, uint, uint, int, uint, int, byte*, nuint, void>)&OnRustIngest,
            (nuint)(delegate* unmanaged[Cdecl]<void>)&OnRustOpen,
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, uint, void>)&OnRustOpenTell,
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnRustOpenSetFocus);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustIngest(byte* rawPtr, nuint rawLen, uint engineChannel, uint channel, int minor,
                                     uint playerId, int hasPortrait, byte* portraitPtr, nuint portraitLen)
    {
        try
        {
            string raw = ClipIngested(RustHost.ReadLatin1Bytes(rawPtr, rawLen));
            if (channel != engineChannel && TellLog.Allow(Environment.TickCount64, _log))
                _log?.Info($"[chat] dm-channel ingest: minor=0x{minor:x} ch=0x{engineChannel:x}->0x{channel:x} chars={raw.Length}");
            string portraitRef = hasPortrait != 0 ? RustHost.ReadAsciiBytes(portraitPtr, portraitLen) : "";
            // Outbound Tell echoes: the server sends back a plain tell with speaker = self and no recipient
            // anywhere in it (nwserver SendServerToPlayerChatMessage case 4), so the name comes from what we sent.
            string tellRecip = (channel & InboundChannel.Tell) != 0 && _playerResolver?.LocalIngestId() == playerId
                ? TellTarget.TakeEcho(raw) : "";
            string speaker = hasPortrait != 0 || (channel & InboundChannel.Tell) != 0 ? _playerResolver?.PlayerNameOf(playerId) ?? "" : "";
            var line = new ChatLine(channel, speaker, playerId, portraitRef,
                ColorRunParser.Parse(raw), DateTime.UtcNow, raw, GameNow(), tellRecip);
            // Tells are rare + this path is cold: log each one up to the TellLog burst. Never the text:
            // cx.log is what a bug report attaches, and a player's private messages are not ours to post.
            if ((channel & InboundChannel.Tell) != 0 && TellLog.Allow(Environment.TickCount64, _log))
                _log?.Info($"[chat] tell ingest: pid={playerId} local={_playerResolver?.LocalIngestId()} recip=#{PlayerIdentity.LogTag(tellRecip)} chars={raw.Length}");
            _store.Append(line);
            if (ChatKnobs.Notify.V
                && SpeechNotify.ShouldNotify(channel, playerId, _playerResolver?.LocalIngestId(), DesktopNotify.Background))
                DesktopNotify.Show(FilterChannel.Label(channel), SpeechNotify.Text(line.ColorRuns), _log);

            long n = ++_ingestCount;
            if (n == 1)
            {
                int itid = Environment.CurrentManagedThreadId;
                _log?.Info($"[chatthread] ingest tid={itid} swap tid={_swapTid} same={(itid == _swapTid)}");
            }
            if (n == 1 || n % LogEveryNth == 0)
                _log?.Info($"[chat] ingest #{n} ch=0x{channel:x} pid={playerId} portrait={portraitRef} " +
                           $"runs={line.ColorRuns.Length} chars={raw.Length}");
        }
        // An escaped exception aborts the NativeAOT process (the live client), so swallow ingest
        // faults -- but log the first, or a parse/append bug is permanently silent (no ingest ever).
        catch (Exception e) { if (_faults++ == 0) _log?.Info($"[chat] ingest fault (swallowed): {e}"); }
    }

    private static long _faults;

    /// <summary>Longest ingested line kept, in chars (Latin-1, one per byte): far above any real chat or server
    /// message, and it bounds the per-line wrap and measure cost a server can force.</summary>
    internal const int MaxIngestChars = 8192;

    /// <summary>What a clipped line ends with.</summary>
    internal const string ClipMarker = "...";

    /// <summary><paramref name="raw"/> cut to <see cref="MaxIngestChars"/> with <see cref="ClipMarker"/> appended. The cut
    /// never splits a surrogate pair or an Aurora colour token (<c>&lt;cRGB&gt;</c>, <c>&lt;/c&gt;</c>): a token the cut would
    /// halve is dropped whole, so the parser sees only complete tokens.</summary>
    internal static string ClipIngested(string raw)
    {
        if (raw.Length <= MaxIngestChars) return raw;
        int cut = MaxIngestChars;
        if (char.IsHighSurrogate(raw[cut - 1])) cut--;
        // A colour open is 6 chars and a close 4, so a token the cut halves started within the last 5.
        for (int i = cut - 1; i >= cut - 5 && i >= 0; i--)
        {
            if (raw[i] != '<' || i + 1 >= raw.Length) continue;
            int len = raw[i + 1] == 'c' ? 6 : raw[i + 1] == '/' ? 4 : 0;
            if (len > 0 && i + len > cut) { cut = i; break; }
        }
        return string.Concat(raw.AsSpan(0, cut), ClipMarker);
    }

    /// <summary>Tell and DM-channel log lines a server can drive, held to a burst per window.</summary>
    internal static readonly LogBurst TellLog = new(30, 10_000);


    /// <summary>The chat window layout: the ordered window list ChatService drives for draw,
    /// input, and persistence. Index 0 is the undeletable Main; <see cref="ChatLayout.FocusedIndex"/>
    /// tracks which window owns the keyboard + input strip.</summary>
    private static ChatLayout? _layout;

    /// <summary>The focused chat window (owns keyboard + input strip). Falls back to Main.</summary>
    private static ChatWindow? _focused => _layout?.Focused;

    /// <summary>Swap the layout the hit-test and input read, handing back the one it replaces: a self-check's fixture seam.</summary>
    internal static ChatLayout? UseLayout(ChatLayout? layout) { ChatLayout? was = _layout; _layout = layout; return was; }

    /// <summary>Swap the roster tells are resolved against, handing back the one it replaces: a self-check's fixture seam.</summary>
    internal static IPlayerResolver? UsePlayerResolver(IPlayerResolver? roster) { IPlayerResolver? was = _playerResolver; _playerResolver = roster; return was; }

    /// <summary>The lines the live chat holds, tells included.</summary>
    internal static int LineCount => _store.Count;

    /// <summary>Empty the live chat, as a session edge does: a self-check that sent lines through it takes them back.</summary>
    internal static void DropLines() => _store.Clear();

    /// <summary>The main chat window, which the voice command menu sits over; null before the chatbox is built.</summary>
    internal static ChatWindow? MainWindow => _layout?.Main;

    /// <summary>True while any chat window is being moved or resized. Hot: read every frame, allocates nothing.</summary>
    internal static bool AnyWindowPlacing()
    {
        ChatLayout? layout = _layout;
        if (layout == null) return false;
        ChatWindow[] wins = layout.Windows;
        int n = System.Math.Min(layout.Count, wins.Length);
        for (int i = 0; i < n; i++) if (wins[i]?.Placing == true) return true;
        return false;
    }

    /// <summary>The chat settings window (opened from the gear icon). Edits
    /// <see cref="ChatWindow.Toggles"/>; holds no option state of its own.</summary>
    private static readonly SettingsWindow _settings = new();
}

/// <summary>Lets the first <c>burst</c> log lines of each <c>windowMs</c> window through and counts the rest; the first
/// line of the next window that has any is preceded by one "suppressed K" line. Allocates nothing on a held line.</summary>
internal sealed class LogBurst(int burst, long windowMs)
{
    private long _start = long.MinValue;
    private int _used, _held;

    /// <summary>Whether a line at <paramref name="nowMs"/> may be logged; logs the suppressed count to <paramref name="log"/>
    /// when a new window opens after held lines.</summary>
    public bool Allow(long nowMs, ExtenderLog? log)
    {
        if (_start == long.MinValue || nowMs - _start >= windowMs)
        {
            if (_held > 0) log?.Info($"[chat] tell log: suppressed {_held} line(s) in the last {windowMs / 1000}s");
            _start = nowMs; _used = 0; _held = 0;
        }
        if (_used < burst) { _used++; return true; }
        _held++;
        return false;
    }

    /// <summary>Lines held in the current window.</summary>
    public int Held => _held;
}
