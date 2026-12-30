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

/// <summary>The keyboard side of the chatbox: the one EditBuffer, the skip-original vanilla openers, open / close /
/// submit, key + text routing, clipboard, and the keyboard-ownership handshake with the arbiter.</summary>
public sealed unsafe partial class ChatService
{
    /// <summary>Wires the edit buffer, typing state, history file and player resolver.
    /// The vanilla opener hooks live in <c>cx_host::services::chat</c>.</summary>
    private static void InitEditControl(ExtenderLog log)
    {
        RegisterCommands();            // chat's own commands go on the shared registry like anyone's
        _histPath = HistoryFile.PathBeside(Settings.Path);
        if (ChatKnobs.HistSave.V) Edit.LoadHistory(HistoryFile.Load(_histPath, log));
        ChatKnobs.HistSave.Changed = () =>
        {
            if (ChatKnobs.HistSave.Enforced) return;
            if (ChatKnobs.HistSave.V) HistoryFile.SaveAsync(_histPath, Edit.History, _log);
            else HistoryFile.Delete(_histPath, _log);
        };

        GetPlayerByPlayerNameFn getByName = EngineFn.GetPlayerByPlayerName;
        GetPlayerByCreatureNameFn getByCreature = EngineFn.GetPlayerByCreatureName;
        if (getByName != null || getByCreature != null)
        {
            _playerResolver = new NativePlayerResolver(getByName, getByCreature);
            log.Info("ChatService: player roster resolver installed (creature-name first, player-name fallback)");
        }
    }

    /// <summary>The one chat input line; the native shell drives it, all logic is in Core.</summary>
    public static readonly EditBuffer Edit = new();

    /// <summary>Where the sent-line history is saved (<c>chat.histsave</c>); "" when there is no settings path.</summary>
    private static string _histPath = "";

    /// <summary>The tab the live line belongs to (<c>chat.drafts</c>): where it parks when chat closes unsent or the
    /// typing moves to another tab.</summary>
    private static Tab? _typingTab;

    /// <summary>Shortcut expansion as the delegate <see cref="EditBuffer.ExpandBeforeCaret"/> takes, made once.</summary>
    private static readonly Func<string, string?> ShortcutLookup = Snippets.Lookup;


    // SDL keycodes. Printable ones are their codepoint; nav keys carry SDLK_SCANCODE_MASK (0x40000000).
    private const uint KeyReturn = 0x0D, KeyKpEnter = 0x40000058, KeyEsc = 0x1B, KeyBackspace = 0x08, KeyDelete = 0x7F;  // not-an-offset: SDL key/event code
    private const uint KeyA = 0x61, KeyC = 0x63, KeyV = 0x76, KeyX = 0x78, KeyY = 0x79, KeyZ = 0x7A, KeyTab = 0x09;  // not-an-offset: SDL key/event code
    private const uint KeyRight = 0x4000004F, KeyLeft = 0x40000050, KeyDown = 0x40000051, KeyUp = 0x40000052;  // not-an-offset: SDL key/event code
    private const uint KeyHome = 0x4000004A, KeyEnd = 0x4000004D;  // not-an-offset: SDL key/event code

    /// <summary>SDL_TextInputEvent.text is char[32]; scan the null-terminated UTF-8 within it.</summary>
    private const int SdlTextMax = 31;

    // Managed callbacks invoked from cx_host::services::chat skip-original opener hooks.
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void OnRustOpen() => Open();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustOpenTell(byte* namePtr, nuint nameLen, uint playerId)
    {
        StartTellTo(nameLen == 0 ? "" : RustHost.ReadLatin1Bytes(namePtr, nameLen), playerId, nameIsPlayer: true);
    }

    /// <summary>Skip-original CGuiInGameChatPrompt::SetFocus(CExoString): the player-list "Tell Player"
    /// button (<c>CGuiIngamePVPPanel::HandleTellButton</c>, which prefills <c>/t "Character" </c>) and friends
    /// open the vanilla prompt with a prefill. With Tell routing on, a tell prefill whose target is on the roster
    /// goes to that player's tab; otherwise the box opens with the engine's own text, as vanilla shows it.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustOpenSetFocus(byte* textPtr, nuint textLen)
    {
        string text = RustHost.ReadLatin1Bytes(textPtr, textLen);
        var (ch, tellTarget, _) = ChatCommands.Parse(text.TrimEnd(), out bool byPlayer);
        if (ch == Channel.Tell && !string.IsNullOrEmpty(tellTarget) && ChatKnobs.TellMode != TellAutoOpen.Off
            && (byPlayer ? _playerResolver?.ResolvePlayer(tellTarget!) : _playerResolver?.Resolve(tellTarget!)) is uint pid)
        {
            StartTellTo(tellTarget!, pid, nameIsPlayer: false);
            return;
        }
        Open(draft: text.Length == 0);
        if (text.Length > 0 && IsTyping)
        {
            Edit.Insert(Native.EngineText(text));
            Rebuild();
        }
    }

    /// <summary>One-shot: swallow the SDL_TEXTINPUT that the keypress which opened chat still delivers. Starting
    /// text input mid-keypress does not retract the character, and the prefix is inserted explicitly, so without
    /// this the line opens with it twice. ponytail: cleared by the first text event either way, so at worst a
    /// prefix SDL never echoed eats the next identical character.</summary>
    private static byte _eatEcho;

    /// <summary>Open chat with <paramref name="prefix"/> already typed. Used by the "/" chord to start a
    /// command line. No-op when chat is already typing, or when no window has a sendable channel.</summary>
    internal static void OpenWith(char prefix)
    {
        if (IsTyping) return;
        Open(draft: false);
        if (!IsTyping) return;             // Open() refuses when no window has a sendable channel
        Edit.InsertUtf8(new[] { (byte)prefix });
        _eatEcho = (byte)prefix;
        Rebuild();
    }

    /// <summary>Take the keyboard: reset the line, start SDL text input, gate gameplay keys. Targets the focused
    /// window, falling back to Main; refuses if neither has a sendable channel, and whenever the line would not
    /// be visible (out of game, HUD hidden, app unfocused, a NUI window over the box) -- each would eat every key unseen.
    /// <paramref name="draft"/> takes back the line parked on the target tab (<c>chat.drafts</c>).</summary>
    internal static void Open(bool draft = true)
    {
        if (_layout == null) return;
        if (!GameGate.InGame || GameGate.ScreenFade || RustHost.UiHostLiveHudHidden())
        {
            _log?.Info($"[chat] open refused: inGame={GameGate.InGame} fade={GameGate.ScreenFade} hudHidden={RustHost.UiHostLiveHudHidden()}");
            return;
        }
        int ti = _layout.TypingWindow();
        if (ti < 0) return;
        if (ti != _layout.FocusedIndex)
        {
            _layout.FocusedIndex = ti;
            if (_settings.Open) _settings.Reset();
        }
        ChatWindow target = _layout.Focused;
        if (!UiInputService.AppFocused || Hidden(target))
        {
            _log?.Info($"[chat] open refused: focused={UiInputService.AppFocused} nuiOver={Hidden(target)}");
            return;
        }
        if (IsTyping) ParkDraft();
        IsTyping = true;
        if (TypingSignal.Focus()) NotifyChatBar(TypingSignal.EventFocus, target.SendChannel);
        Edit.Clear();
        _completer.Reset();
        _typingTab = target.Active;
        if (draft && (ChatKnobs.Drafts.V || AlwaysShows(target))) { Edit.Load(_typingTab.Draft); _typingTab.Draft = ""; }
        if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
        KeyboardMode(true);
        Rebuild();
    }

    /// <summary>Why the typing bar / settings edit box cannot be seen or safely own keyboard input right now,
    /// or null when chat input is visible and focused.</summary>
    internal static string? UnusableTypingReason(ChatWindow w)
    {
        if (!GameGate.InGame) return "out of game or HUD hidden";
        if (GameGate.ScreenFade) return "screen fade active";
        if (RustHost.UiHostLiveHudHidden()) return "HUD toggled off";
        if (!UiInputService.AppFocused) return "window unfocused";
        if (Hidden(w)) return "a NUI window covers the typing line";
        return null;
    }

    /// <summary>Cancel any active typing bar or inline settings field edit without submitting.</summary>
    private static void CloseActiveInput()
    {
        if (_settings.Editing)
        {
            _settings.CancelEdit();
            SyncFieldKeyboard();
            Rebuild();
        }
        if (IsTyping) CloseChat(false);
    }

    /// <summary>Window focus-loss callback: immediately close active typing/edit input so unfocused or overlay
    /// sessions (e.g. screenshot tools) never leave chat invisibly open.</summary>
    private static void CancelActiveInputOnFocusLost()
    {
        if (!Owns(IsTyping, _settings)) return;
        _log?.Info("[chat] window lost focus -- closing typing line");
        CloseActiveInput();
    }

    /// <summary>Park the live line on the tab it belongs to (<c>chat.drafts</c>). A parked line is never overwritten:
    /// only an empty slot takes one, so a prefilled or command line closing unsent leaves an older draft alone.</summary>
    private static void ParkDraft()
    {
        if (ChatKnobs.Drafts.V && _typingTab != null && _typingTab.Draft.Length == 0) _typingTab.Draft = Edit.Text;
    }

    /// <summary>The typing moved to another tab or window (a click, a tell opening): park the line on the old tab and
    /// take the new tab's (<c>chat.drafts</c>).</summary>
    private static void SyncDraftTab()
    {
        if (!IsTyping || _layout == null || !ChatKnobs.Drafts.V) return;
        Tab now = _layout.Focused.Active;
        if (ReferenceEquals(now, _typingTab)) return;
        ParkDraft();
        Edit.Load(now.Draft);
        now.Draft = "";
        _typingTab = now;
        _completer.Reset();
        Rebuild();
    }

    /// <summary>True when a NUI window covers the centre of the box, or of an input line outside it, so the line would be
    /// typed unseen.</summary>
    internal static bool Hidden(ChatWindow w)
    {
        CxRect r = w.InputMode == InputMode.Typing || w.StripInside ? new CxRect(w.X, w.Y, w.W, w.H) : w.Strip;
        return HiddenAt(w, UiInputService.NuiCovers(r.X + r.W * 0.5f, r.Y + r.H * 0.5f));
    }

    /// <summary>Whether <paramref name="w"/>'s typed line would be unseen: a NUI window covers its centre and the
    /// window draws under NUI.</summary>
    internal static bool HiddenAt(ChatWindow w, bool nuiCovers) => nuiCovers && !w.AboveNui;

    /// <summary>
    /// Release the keyboard. <paramref name="submit"/> recalls the line into history; either way the
    /// line clears and gameplay input resumes.
    /// </summary>
    public static void CloseChat(bool submit)
    {
        _eatEcho = 0;
        _completer.Reset();
        if (submit)
        {
            string text = Edit.Submit();
            if (!string.IsNullOrEmpty(text) && CommandRegistry.Global.TryDispatch(text, out string? reply))
            {
                // Handled by whichever service registered it -- don't send. The chat service's only remaining
                // job is putting the handler's answer, if any, in front of the player.
                if (reply != null) EchoLocal(reply);
            }
            else if (!string.IsNullOrEmpty(text) && ChatCommands.TryParseConsole(text, out string consoleCmd))
            {
                // Vanilla ParseChatString ## console prefix: run through FuncInterp and echo via
                // AppendToMsgBuffer (GUIINGAME_MESSAGE_CONSOLE). Never falls through to Send().
                RustHost.ChatRunConsole(consoleCmd);
            }
            else if (!string.IsNullOrEmpty(text) && RunAction(text)) { }
            else if (_layout?.Focused is ChatWindow win && !string.IsNullOrEmpty(text))
            {
                var (switchTo, tellTarget, rest) = ChatCommands.Parse(text, out bool tellByPlayer, out bool tellByServer);
                Channel sendCh = switchTo ?? win.SendChannel;
                // A channel word always sends, an empty message too, as vanilla does. A tell word sends only with a
                // target, which is looked up even with no message after it: a name nobody bears gets the engine's
                // feedback either way.
                bool sent = switchTo == null ? !string.IsNullOrEmpty(rest) : sendCh != Channel.Tell || tellTarget != null;
                if (sent)
                {
                    TellTarget.Target tellTo = default;
                    if (sendCh == Channel.Tell)
                    {
                        tellTo = TellTarget.SendTarget(win.Active, tellTarget, tellByPlayer, _playerResolver, tellByServer);
                        _log?.Info($"[chat] tell resolve: target=#{PlayerIdentity.LogTag(tellTarget)} pin=#{PlayerIdentity.LogTag(win.Active.PinnedName)} name=#{PlayerIdentity.LogTag(tellTo.Name)} byPlayer={tellTo.ByPlayer} pid={tellTo.Id}");
                    }
                    _log?.Info($"[chat] submit: ch={sendCh} fi={_layout!.FocusedIndex} tab={win.ActiveTab} pin=#{PlayerIdentity.LogTag(win.Active.PinnedName)} tell=#{PlayerIdentity.LogTag(tellTo.Name)}");
                    Send(sendCh, tellTo, rest);
                }
                win.AfterSubmit(sendCh, sent, win.Stays);
            }
            if (text.Length > 0 && ChatKnobs.HistSave.V) HistoryFile.SaveAsync(_histPath, Edit.History, _log);
        }
        else { ParkDraft(); Edit.Clear(); }
        _typingTab = null;
        IsTyping = false;
        if (_layout != null) foreach (ChatWindow w in _layout.Windows) w.ChannelListOpen = false;
        // After the send, like vanilla's HandleEnter (ParseChatString, then the unfocus event). Cancel
        // paths (Esc, focus loss, a window losing its sendable channel) all funnel here too, so the
        // server never keeps a stuck "typing" state -- the same three cases vanilla covers.
        if (TypingSignal.Unfocus())
            NotifyChatBar(TypingSignal.EventUnfocus, _layout?.Focused.SendChannel ?? Channel.Talk);
        // Do NOT SDL_StopTextInput: the engine leaves text input globally on (it never toggles it) and the
        // debug console + other text fields depend on TEXTINPUT events firing. KeyboardModeOff below is the
        // real gate that stops chars reaching us. Stopping SDL text input here breaks the console.
        KeyboardMode(false);
        Rebuild();
    }

    /// <summary>Register the chat service's own window-management commands into the shared registry. Every
    /// other command on the surface belongs to the service that implements it.</summary>
    private static void RegisterCommands()
    {
        var r = CommandRegistry.Global;
        r.Register("/newwin", "open a new chat window", _ => { CreateWindow(); return null; }, static () => Enabled);
        r.Register("/closewin", "close the focused chat window", _ =>
        {
            if (_layout == null) return null;
            int idx = _layout.FocusedIndex;
            if (_layout.CloseWindow(idx))
            {
                SaveConfig();
                _log?.Info($"[chat] /closewin: window {idx} closed");
            }
            return null;
        }, static () => Enabled);
    }

    /// <summary>Insert finished UTF-8 codepoints (SDL_TEXTINPUT payload) at the caret.</summary>
    public static void InsertUtf8(IntPtr text)
    {
        if (text == IntPtr.Zero) return;
        if (Owns(IsTyping, _settings) && _layout != null && UnusableTypingReason(_layout.Focused) != null)
        {
            CloseActiveInput();
            return;
        }
        byte* p = (byte*)text;
        int n = 0;
        while (n < SdlTextMax && p[n] != 0) n++;
        if (_eatEcho != 0)
        {
            byte echo = _eatEcho;
            _eatEcho = 0;
            if (n == 1 && p[0] == echo) return;   // the opening keypress's own character, already inserted
        }
        string s = Encoding.UTF8.GetString(p, n);
        if (_settings.Editing)   // typed chars go to the focused settings value box, not the chat line
        { _settings.EditInsert(s); return; }
        _completer.Reset();
        s = Native.EngineTyped(s);
        if (s == " ") Edit.ExpandBeforeCaret(ShortcutLookup);
        Edit.Type(s, ChatKnobs.Pairs.V);
        Rebuild();   // reflect the new text in the footer
    }

    /// <summary>The framework key delegate: route the key while chat owns the keyboard (typing or editing a settings
    /// field), or on Esc for the gear panel or an open channel list on <paramref name="above"/>'s side of NUI so band order holds.</summary>
    private static bool OnChatKey(bool above, uint key, int mods)
    {
        if (Owns(IsTyping, _settings) && _layout != null && UnusableTypingReason(_layout.Focused) is string why)
        {
            _log?.Info($"[chat] key rejected ({why}) -- closing typing line");
            CloseActiveInput();
            return false;
        }
        if (key == KeyEsc && !Owns(IsTyping, _settings) && CloseIdleList(above)) return true;
        if (!Owns(IsTyping, _settings) && SettingsAbove() != above) return false;
        if (!TakesKey(key, IsTyping, _settings)) return false;
        RouteKey(key, mods);
        return true;
    }

    /// <summary>Whether chat's window takes <paramref name="key"/>: while chat owns the keyboard, as <see cref="WantsKey"/>
    /// says with <paramref name="typing"/> and the gear panel <paramref name="settings"/>, and Esc while that panel is open.</summary>
    internal static bool TakesKey(uint key, bool typing, SettingsWindow settings)
        => Owns(typing, settings) || (key == KeyEsc && settings.Open);

    /// <summary>Dispatch a control/nav key to the edit line while the box owns the keyboard.</summary>
    public static void RouteKey(uint key, int mods)
    {
        // A settings value box owns the keyboard first (before the chat ctrl block, or Ctrl+V would hit chat).
        if (_settings.Editing)
        {
            switch (key)
            {
                case KeyReturn: case KeyKpEnter: _settings.CommitEdit(_focused); break;
                case KeyEsc:       _settings.CancelEdit(); break;
                default:           _settings.Panel.Key(key, mods); break;
            }
            if (_settings.FontChanged && _focused != null) { _settings.FontChanged = false; EnsureFace(_focused); }   // Enter on the size / typeface list
            DirtyAll();
            SaveConfig();   // a keyboard commit has no paired mouse-up to persist on
            SyncFieldKeyboard(); Rebuild();
            return;
        }
        if (!IsTyping && _settings.Open)
        {
            if (key == KeyEsc) { if (_settings.Panel.Drop.Open) _settings.Panel.Drop.Close(); else _settings.Reset(); Rebuild(); }
            return;
        }
        bool shift = (mods & SdlKeymod.Shift) != 0;
        bool ctrl  = (mods & SdlKeymod.Ctrl) != 0;
        if (key != KeyTab) _completer.Reset();
        if (ctrl)
        {
            if (key == KeyA) { Edit.SelectAll(); Rebuild(); return; }
            if (key == KeyC) { Copy(); return; }
            if (key == KeyV) { Paste(); return; }
            if (key == KeyX) { Cut(); return; }
            if (key == KeyZ || key == KeyY)
            {
                if (ChatKnobs.Undo.V) { if (key == KeyY || shift) Edit.Redo(); else Edit.Undo(); }
                Rebuild(); return;
            }
        }
        if (key == KeyEsc && _focused is { ChannelListOpen: true } open) { open.ChannelListOpen = false; Rebuild(); return; }
        bool words = ctrl && ChatKnobs.DelWord.V;
        switch (key)
        {
            case KeyReturn:    Edit.ExpandBeforeCaret(ShortcutLookup); CloseChat(true); break;
            case KeyEsc:       CloseChat(false); break;
            case KeyBackspace: if (words) Edit.DeleteWordLeft(); else Edit.Backspace(); break;
            case KeyDelete:    if (words) Edit.DeleteWordRight(); else Edit.Delete(); break;
            case KeyLeft:      if (ctrl) Edit.MoveWordLeft(shift); else Edit.MoveLeft(shift); break;
            case KeyRight:     if (ctrl) Edit.MoveWordRight(shift); else Edit.MoveRight(shift); break;
            case KeyHome:      Edit.Home(shift); break;
            case KeyEnd:       Edit.End(shift); break;
            case KeyUp:        ArrowKey(Edit, -1); break;
            case KeyDown:      ArrowKey(Edit, 1); break;
            case KeyTab:       HandleTab(_focused, Edit, _completer, shift, mods, ChatKnobs.Tab.V, CompletionNamesFn); break;
        }
        Rebuild();   // caret move / edit / history recall all change the footer
    }

    /// <summary>Up (<paramref name="dir"/> -1) or Down on the line in <paramref name="edit"/>: the line is one row,
    /// so the arrows walk the sent history, unless <c>chat.histrecall</c> is off and they do nothing.</summary>
    internal static void ArrowKey(EditBuffer edit, int dir)
    {
        if (!ChatKnobs.HistRecall.V) return;
        if (dir < 0) edit.HistoryPrev(ChatKnobs.HistSearch.V);
        else edit.HistoryNext();
    }

    private static void Copy()
    {
        if (!Edit.HasSelection) return;
        SelectableText.Copy(Edit.SelectedText);
    }

    /// <summary>Ctrl+X: copy the selection to the clipboard, then delete it (Backspace removes a selection).</summary>
    private static void Cut()
    {
        if (!Edit.HasSelection) return;
        Copy();
        Edit.Backspace();
        Rebuild();
    }

    private static void Paste()
    {
        if (EngineFn.SdlGetClipboardText == null) return;
        IntPtr p = EngineFn.SdlGetClipboardText();
        if (p == IntPtr.Zero) return;
        byte* s = (byte*)p;
        int n = 0;
        while (s[n] != 0) n++;
        Edit.Insert(Native.EngineTyped(Encoding.UTF8.GetString(s, n)));
        if (EngineFn.SdlFree != null) EngineFn.SdlFree(p);   // SDL_GetClipboardText returns SDL-malloc'd memory
        Rebuild();   // Ctrl+V early-returns from RouteKey before its trailing Rebuild -> redraw the footer here
    }

    /// <summary>Sync the engine keyboard-capture gate with a settings field edit: take the keyboard (so
    /// TEXTINPUT/keydown reach us and gameplay keys are gated) while a value box is being typed, release it
    /// when neither a field nor chat wants it. Called after any settings interaction that may start/end an edit.</summary>
    private static void SyncFieldKeyboard()
    {
        if (_settings.Editing) { KeyboardMode(true); if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput(); }
        else if (!IsTyping) KeyboardMode(false);
    }

    /// <summary>Take/release the keyboard by asserting this window's keyboard ownership on the arbiter. The
    /// engine gate itself (KeyboardModeOn/Off plus the drive-latch reset) lives in <c>UiInputService</c>, once
    /// for all consumers; chat only declares intent.</summary>
    private static void KeyboardMode(bool on)
    {
        if (_uiWindow != null) UiHost.RequestKeyboard(_uiWindow, on);
    }
}
