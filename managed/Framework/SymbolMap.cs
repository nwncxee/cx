using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>
/// The one place that knows a symbol's identity and how it resolves per platform: each engine symbol is a
/// <c>public const</c> Linux (Itanium) mangled name paired with its Windows resolution. Linux exports everything
/// by name; Windows name-exports only shared-engine classes, so client GUI/message classes resolve by build-locked
/// RVA. HookService.Install and Native.Sym both go through <see cref="Resolve"/>. RVA recipe: docs/windows-symbols.md.
/// </summary>
internal static unsafe class SymbolMap
{
    // ---- symbol identity: the Linux mangled name of everything we resolve ----
    // input / frame
    [Fn("int(uint key, uint flags)")]
    public const string HandleWMKeyDown   = "_Z22HandleWMKeyDownMessagejj";
    [Fn("int(IntPtr ev)")]
    public const string WinMessageHandler = "_Z17WinMessageHandlerP9SDL_Event";
    [Fn("void(IntPtr window)")]
    public const string SwapBuffers       = "_ZN8GLRender11SwapBuffersEP10SDL_Window";
    /// <summary>The engine main loop's four non-render steps, timed by <c>EngineZonesService</c>.
    /// <c>CNetLayer::ProcessReceivedFrames(int)</c> @0x5b92c0, <c>CExoResMan::Update(unsigned)</c> @0x536c60,
    /// <c>CClientAIMaster::UpdateState()</c> @0x991c30, <c>CGuiMan::UpdateAndRender(float)</c> @0x580450.</summary>
    [Fn("long(CNetLayer this, int frames)")]
    public const string NetProcessReceivedFrames = "_ZN9CNetLayer21ProcessReceivedFramesEi";
    [Fn("long(IntPtr resman, uint arg)")]
    public const string ResManUpdate = "_ZN10CExoResMan6UpdateEj";
    /// <summary>CNetLayer::GetServerNetworkAddress() @0x5ba070 returns a CExoString BY VALUE ("a.b.c.d:port"):
    /// Itanium <c>(CExoString* sret, CNetLayer* this)</c>, Win64 <c>(this, sret)</c>. The net layer itself is the
    /// <see cref="EngineLayout.InternalNetLayer"/> field (what <c>CClientExoApp::GetNetLayer</c> returns). Read by
    /// <see cref="PlayerIdentity"/> for the radial layout's key and by <c>ServerPing</c> for the /fps readout.</summary>
    [Fn("sret(CNetLayer this)")]
    public const string GetServerNetworkAddress = "_ZN9CNetLayer23GetServerNetworkAddressEv";
    /// <summary>CNetLayer::GetSessionName() @0x6b9d30 returns a CExoString BY VALUE (the human-readable server
    /// session name): Itanium <c>(CExoString* sret, CNetLayer* this)</c>, Win64 <c>(this, sret)</c>.</summary>
    [Fn("sret(CNetLayer this)")]
    public const string GetSessionName = "_ZN9CNetLayer14GetSessionNameEv";
    [Fn("long(IntPtr master)")]
    public const string ClientAiUpdateState = "_ZN15CClientAIMaster11UpdateStateEv";
    [Fn("long(CGuiMan this, float dt)")]
    public const string GuiUpdateAndRender = "_ZN7CGuiMan15UpdateAndRenderEf";
    // window focus (CClientExoApp). Empty stubs reached by indirect dispatch, so no Windows anchor
    // was derivable -- they skip there, which the OS focus handling already covers.
    [Fn("void(CClientExoApp this)")]
    public const string OnGainFocus       = "_ZN13CClientExoApp11OnGainFocusEv";
    [Fn("void(CClientExoApp this)")]
    public const string OnLostFocus       = "_ZN13CClientExoApp11OnLostFocusEv";
    // chat prompt (typing gate)
    [Fn("void(CGuiInGame this)")]
    public const string SetFocusChatPrompt   = "_ZN10CGuiInGame18SetFocusChatPromptEv";           // chat opened by key
    [Fn("void(CGuiInGameChatPrompt this)")]
    public const string ChatHandleLMouseDown = "_ZN20CGuiInGameChatPrompt24HandleLMouseDownGuiEventEv"; // clicked into
    [Fn("void(CGuiInGameChatPrompt this)")]
    public const string ChatHandleEnter      = "_ZN20CGuiInGameChatPrompt11HandleEnterEv";
    [Fn("void(CGuiInGameChatPrompt this)")]
    public const string ChatHandleEsc        = "_ZN20CGuiInGameChatPrompt9HandleEscEv";
    [Fn("void(CGuiInGameChatPrompt this)")]
    public const string ChatHandleLoseFocus  = "_ZN20CGuiInGameChatPrompt41HandleLoseKeyboardFocusLMouseDownGuiEventEv";
    /// <summary>CGuiEdit::GetText() @0x592680 -- the prompt's typed line, joined from the edit's CAurString lines.
    /// Returns a CExoString BY VALUE, i.e. <b>sret</b>: Itanium <c>(CExoString* out, CGuiEdit* this)</c>, Win64
    /// <c>(this, out)</c>; the buffer it writes is CALLER-OWNED (zero the struct first, dtor it after). What
    /// <c>HandleEnter</c> itself calls first, so the command chain reads exactly what vanilla would have sent.</summary>
    [Fn("sret(CGuiEdit this)")]
    public const string GuiEditGetText       = "_ZN8CGuiEdit7GetTextEv";
    // ---- chat edit control: focus suppression, keyboard-mode gate, SDL
    //      text-input + clipboard. Chatbox-specific symbols are Linux-only (no _win entries -> skip-with-log
    //      on Windows). EXCEPTIONS: ExoInput + GetKeyboardMode carry _win mappings -- the hotkey
    //      keyboard-mode gate (cross-platform) reads them, and both are name-exported on Windows. ----
    /// <summary>CGuiInGame::ShowChatPrompt() -- a chat opener we skip to suppress vanilla focus.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string ShowChatPrompt = "_ZN10CGuiInGame14ShowChatPromptEv";
    /// <summary>CGuiInGameChatPrompt::CGuiInGameChatPrompt() -- hooked on WINDOWS ONLY: MSVC inlined Show into
    /// it, so the prompt is activated at birth there; Linux's ctor calls Show, which the skip already covers.</summary>
    [Fn("IntPtr(CGuiInGameChatPrompt this)")]
    public const string ChatPromptCtor = "_ZN20CGuiInGameChatPromptC1Ev";
    /// <summary>CGuiInGameChatWindow::DoSplitScreen(int) -- hooked on WINDOWS ONLY: MSVC inlined Show for the split-off
    /// window into it, so that panel activates past the Show skip; Linux calls Show, which the skip covers.</summary>
    [Fn("void(CGuiInGameChatWindow this, int arg)")]
    public const string ChatWindowDoSplitScreen = "_ZN20CGuiInGameChatWindow13DoSplitScreenEi";
    /// <summary>CGuiPanel::Deactivate(int) -- what vanilla Hide pairs with Activate; undoes the ctor-inlined Show.</summary>
    [Fn("void(CGuiPanel this, int arg)")]
    public const string GuiPanelDeactivate = "_ZN9CGuiPanel10DeactivateEi";
    /// <summary>CGuiPanel::Hide() -- takes an active panel's model out of its scene and sets the hidden bit; the
    /// keyboard capture stays. CX hides the stock voice command panel with it.</summary>
    [Fn("void(CGuiPanel this)")]
    public const string GuiPanelHide = "_ZN9CGuiPanel4HideEv";
    /// <summary>CGuiMan::FindInActivePanels(CGuiPanel*) -- whether the panel is active; it compares the pointer alone, so a
    /// freed panel is a safe question.</summary>
    [Fn("byte(IntPtr guiMan, IntPtr panel)")]
    public const string GuiManFindInActivePanels = "_ZN7CGuiMan18FindInActivePanelsEP9CGuiPanel";
    /// <summary>CGuiPanel::UnHide() -- clears the hidden bit and puts the model back in its scene when the panel is
    /// active and was not already showing. CX restores the stock action queue and effect bar with it.</summary>
    [Fn("void(CGuiPanel this)")]
    public const string GuiPanelUnHide = "_ZN9CGuiPanel6UnHideEv";
    /// <summary>CQuickChat::Activate() -- the quick chat key (V unless rebound) opens the voice command menu at its root and activates its panel. Hooked after,
    /// to hide that panel while the CX chatbox draws the menu.</summary>
    [Fn("void(CQuickChat this)")]
    public const string QuickChatActivate = "_ZN10CQuickChat8ActivateEv";
    /// <summary>CQuickChat::UnHide() -- the interface coming back shows the panel again. Hooked after, to hide it again.</summary>
    [Fn("void(CQuickChat this)")]
    public const string QuickChatUnHide = "_ZN10CQuickChat6UnHideEv";
    /// <summary>CQuickChat::HandleGuiMouseSelection(int) -- the stock panel's click: selects the current category's child
    /// at that index, exactly as its letter does.</summary>
    [Fn("void(CQuickChat this, int index)")]
    public const string QuickChatMouseSelect = "_ZN10CQuickChat23HandleGuiMouseSelectionEi";
    /// <summary>CGuiModalPanel::Deactivate(int) -- the panel's Deactivate plus <c>CGuiMan::UnSetModal</c>; all the in-game
    /// Options panel's Resume button (and its Esc key) runs.</summary>
    [Fn("void(IntPtr panel, int arg)")]
    public const string GuiModalPanelDeactivate = "_ZN14CGuiModalPanel10DeactivateEi";
    /// <summary>CGuiInGame::PrepChatPromptForTellToPlayer(CNWCPlayer*) -- (this, player) chat opener; skipped.</summary>
    [Fn("void(CGuiInGame this, IntPtr player)")]
    public const string PrepChatPromptForTell = "_ZN10CGuiInGame29PrepChatPromptForTellToPlayerEP10CNWCPlayer";
    /// <summary>CExoInput* global; deref for the instance to drive KeyboardModeOn/Off.</summary>
    public const string ExoInput = "g_pExoInput";
    /// <summary>CExoInput::KeyboardModeOn() -- engine gameplay-key gate on (text entry).</summary>
    [Fn("void(IntPtr input)")]
    public const string KeyboardModeOn = "_ZN9CExoInput14KeyboardModeOnEv";
    /// <summary>CExoInput::KeyboardModeOff() -- gameplay-key gate off (resume movement).</summary>
    [Fn("void(IntPtr input)")]
    public const string KeyboardModeOff = "_ZN9CExoInput15KeyboardModeOffEv";
    /// <summary>CExoInput::GetKeyboardMode() -- nonzero while the engine is capturing text (chat, console,
    /// any vanilla edit field); the signal to suppress gameplay hotkeys.</summary>
    [Fn("int(IntPtr input)")]
    public const string GetKeyboardMode = "_ZN9CExoInput15GetKeyboardModeEv";
    /// <summary>CExoInput::GetMouseMode() -- 0 for the OS hardware pointer, 1 for the engine's software cursor
    /// (<c>gui_mouse</c>). Name-exported on both OSes.</summary>
    [Fn("byte(IntPtr input)")]
    public const string GetMouseMode = "_ZN9CExoInput12GetMouseModeEv";
    /// <summary>CAurora::GetGUIScale() -- static float accessor for the engine's live GUI-scale multiplier
    /// (floor 1.0; changes with resolution / the options slider). We fold it into the chatbox scale so our
    /// overlay tracks the game's UI scaling. Name-exported on Windows (CAurora is a shared-engine class).</summary>
    [Fn("float()")]
    public const string GetGuiScale = "_ZN7CAurora11GetGUIScaleEv";
    /// <summary>TurnOffKeyboardModal() -- the free function vanilla runs from CGuiEdit::SetFocus right after
    /// KeyboardModeOn: resets modal keys, clears the WASD drive-mode latch, and sends AbortDriveControl so the
    /// server stops too. We SkipOriginal the vanilla focus path, so we must call it ourselves or movement
    /// sticks when chat grabs the keyboard mid-walk. Takes no args -- it walks g_pAppManager itself.</summary>
    [Fn("void()")]
    public const string TurnOffKeyboardModal = "_Z20TurnOffKeyboardModalv";
    /// <summary>CClientExoAppInternal::UpdateQuickBarAppearance() -- shows the stock quickbar's row for the held Shift
    /// and Ctrl the engine keeps (Shift's row, else Ctrl's, else the first).</summary>
    [Fn("void(CClientExoAppInternal this)")]
    public const string UpdateQuickBarAppearance = "_ZN21CClientExoAppInternal24UpdateQuickBarAppearanceEv";
    [Fn("void()")]
    public const string SdlStartTextInput   = "SDL_StartTextInput";
    [Fn("IntPtr()")]
    public const string SdlGetClipboardText = "SDL_GetClipboardText";
    [Fn("int(byte* text)")]
    public const string SdlSetClipboardText = "SDL_SetClipboardText";
    [Fn("void(IntPtr block)")]
    public const string SdlFree             = "SDL_free";

    // client<->server messages (CNWCMessage)
    [Fn("uint(IntPtr msg, byte* data, uint len)")]
    public const string HandleServerToPlayerMessage = "_ZN11CNWCMessage27HandleServerToPlayerMessageEPhj";
    [Fn("uint(IntPtr msg, byte subcmd)")]
    public const string HandleServerToPlayerLogin   = "_ZN11CNWCMessage25HandleServerToPlayerLoginEh";
    /// <summary>Returns the net layer's send verdict (0 = nothing went out): the tail is
    /// <c>mov %r13d,%eax</c> off <c>CNetLayer::SendMessageToPlayer</c> (@0x7f9a85).</summary>
    [Fn("int(IntPtr self, byte major, byte minor, byte* buf, uint len)")]
    public const string SendPlayerToServerMessage   = "_ZN11CNWCMessage25SendPlayerToServerMessageEhhPhj";
    [Fn("void(IntPtr msg, IntPtr name, int value)")]
    public const string SendDeviceAdvertiseProperty = "_ZN11CNWCMessage41SendPlayerToServerDeviceAdvertisePropertyERK10CExoStringi";
    // ---- the area-loaded hold, for the lightmap bake;
    //      nothing hooks them yet. ----
    /// <summary>CNWCMessage::SendPlayerToServerArea_AreaLoaded() @0x7fa0c0 -- major 4 minor 3, no payload; the
    /// send whose arrival makes the server place the player (<c>MovePlayerToArea</c>). Three call sites: the
    /// post-loading-screen tail of <c>CNWCMessage::HandleUpdateWorkRemaining</c> and the two movie exits.</summary>
    [Fn("void(IntPtr msg)")]
    public const string SendAreaLoaded = "_ZN11CNWCMessage33SendPlayerToServerArea_AreaLoadedEv";
    /// <summary>CNWCArea::SetTile(CNWCTile*, int id, int orientation, int height) @0x708e60 -- the server tile-change
    /// message's one callee that re-spawns a tile's model and lights (HandleServerToPlayerArea case 0x14). The
    /// lightmap's static set reopens on it. <c>(this, tile, int, int, int) -> void</c>, no sret.</summary>
    [Fn("void(CNWCArea this, IntPtr tile, int id, int orientation, int height)")]
    public const string AreaSetTile = "_ZN8CNWCArea7SetTileEP8CNWCTileiii";
    /// <summary>CClientExoApp::StartLoadBar(int state, char const* image, int rebuild) @0x638a70 -- forwarder to the
    /// internal; disables input, stores <c>state</c> at <c>internal+0x450</c> (1 = local stall, 2 = area transition).</summary>
    [Fn("IntPtr(CClientExoApp this, int state, IntPtr image, int rebuild)")]
    public const string StartLoadBar = "_ZN13CClientExoApp12StartLoadBarEiPKci";
    // chat-render probe -- Linux-only throwaway; no Windows anchors (skip + log there).
    public const string AppendToMsgBuffer   = "_ZN10CGuiInGame17AppendToMsgBufferE10CExoStringjji7CResRef"; // inbound tap
    // chat-render suppression: while the CX chatbox is the chat these skip the original so vanilla draws nothing, and
    // while it is off they hand every call on (cx_host::services::hud::chat). AppendToChatBuffer stops
    // new lines reaching the docked windows' text model; SetFilter stops any filter/split re-rendering the
    // backlog (and both births of CReplyButton).
    /// <summary>CGuiInGameChatWindow::AppendToChatBuffer(CExoString, uint, uint, int, CResRef) -> void, both classes by
    /// value: the callee frees the string on Win64, the caller on Linux. No [Fn]: it cannot spell a by-value class, so
    /// the handler carries the shape, as for <see cref="AppendToMsgBuffer"/>.</summary>
    public const string AppendToChatBuffer  = "_ZN20CGuiInGameChatWindow18AppendToChatBufferE10CExoStringjji7CResRef";
    /// <summary>CGuiInGameChatWindow::SetFilter(uint mask, CGuiInGameMessage** messages, uint count) -> void.</summary>
    [Fn("void(IntPtr self, uint mask, IntPtr messages, uint count)")]
    public const string ChatWindowSetFilter = "_ZN20CGuiInGameChatWindow9SetFilterEjPP17CGuiInGameMessagej";
    // ...and the chrome: Show on the docked window + input prompt, skipped so they never activate into
    // the render tree (Show pairs with Activate, Hide with Deactivate). The gate reads module-presence, not
    // the window's IsVisible flag, so keeping the window un-shown doesn't hide our own box.
    [Fn("void(IntPtr self)")]
    public const string ChatWindowShow      = "_ZN20CGuiInGameChatWindow4ShowEv";
    [Fn("void(IntPtr self)")]
    public const string ChatPromptShow      = "_ZN20CGuiInGameChatPrompt4ShowEv";

    // dialog reimplementation (#dialog): SkipOriginal the three GUI-layer entry points so the vanilla
    // CGuiInGameChatDialog panel is never created/populated/activated (its ptr at CGuiInGame+0x70 stays
    // null); we capture the already-decoded data and render our own overlay. The message layer
    // (HandleServerToPlayerDialog) runs unmodified -> VO, camera, speaker tracking preserved. CloseDialog is
    // call-through (panel null -> it guards and just runs ResetGuiState). Replies go out via
    // SendPlayerToServerDialog_Reply (major 0x14, minor 0x03) with ClientApi.Message() as `this`. RVA on
    // Windows; ForceDialogVisible is an empty body on both builds and has no Windows anchor (optional).
    [Fn("long(CGuiInGame this, IntPtr text, uint speakerId, uint arg)")]
    public const string ShowDialogEntry   = "_ZN10CGuiInGame15ShowDialogEntryERK10CExoStringjj";
    [Fn("long(CGuiInGame this, int count, IntPtr texts, IntPtr ids, int arg4, uint arg5, int arg6)")]
    public const string ShowDialogReplies = "_ZN10CGuiInGame17ShowDialogRepliesEiP10CExoStringPjiji";
    [Fn("long(CGuiInGame this, uint arg1, uint arg2, IntPtr text)")]
    public const string ShowReplyChosen   = "_ZN10CGuiInGame15ShowReplyChosenEjj10CExoString";
    [Fn("void(CGuiInGame this)")]
    public const string CloseDialog       = "_ZN10CGuiInGame11CloseDialogEv";
    [Fn("void(IntPtr msg, uint dialogId, uint replyIndex, byte isAbort, uint pageId)")]
    public const string SendDialogReply   = "_ZN11CNWCMessage30SendPlayerToServerDialog_ReplyEjjhj";
    /// <summary>CGuiInGameChatDialog::ForceDialogVisible(float) -- a timer-driven re-show (arg is likely the VO
    /// duration). SkipOriginal it too: its body only touches the vanilla panel we never create, so if the
    /// message layer calls it against our null panel it would deref garbage. Skipping is always correct.</summary>
    [Fn("long(IntPtr chatDialog, float arg)")]
    public const string ForceDialogVisible = "_ZN20CGuiInGameChatDialog18ForceDialogVisibleEf";
    /// <summary>CClientExoApp::GetGameObject(uint) -> CGameObject* (or null). Speaker-id -> object for the
    /// dialog portrait; the object's portrait comes from its virtual GetPortrait (vtable+0x1d8), so no extra
    /// symbol is needed for that. Resolved via the same *(*g_pAppManager) chain ShowDialogEntry uses.</summary>
    [Fn("CGameObject(CClientExoApp this, uint id)")]
    public const string GetGameObject = "_ZN13CClientExoApp13GetGameObjectEj";

    /// <summary>CClientExoApp::GetObjectName(uint objId, CExoString* out) -- the speaker's display name (creature
    /// full name, item, placeable/door StrRef via TLK) into a caller-allocated 16-byte CExoString; pass the
    /// CClientExoApp* (the wrapper does the +8 to the internal itself). The out buffer is CALLER-OWNED heap: zero it
    /// before the call (the engine frees any non-null buf) and free it after via <see cref="ExoStringDtor"/>.</summary>
    [Fn("void(CClientExoApp this, uint objId, IntPtr name)")]
    public const string GetObjectName = "_ZN13CClientExoApp13GetObjectNameEjP10CExoString";
    // Frees GetObjectName's caller-owned CExoString buffer -> the existing ExoStringDtor (in "misc helpers").

    /// <summary>CGuiInGameChatPrompt::SetFocus(CExoString) -- opens the vanilla prompt with a prefill
    /// string. The player-list "Tell Player" button calls this directly (with '/t "Name" '), bypassing
    /// the three opener hooks -- so it gets its own skip-original hook. By-value CExoString is
    /// non-trivial -> lowered to a pointer arg.</summary>
    [Fn("void(CGuiInGameChatPrompt this, IntPtr text)")]
    public const string ChatPromptSetFocus  = "_ZN20CGuiInGameChatPrompt8SetFocusE10CExoString";
    /// <summary>The outbound chat senders, all on <c>CNWCMessage</c>. Each <c>CExoString</c> argument is a
    /// non-trivial C++ class, so it travels by invisible reference on both ABIs: the slot is a pointer, the callee
    /// copies, and the caller owns and frees it.</summary>
    [Fn("void(IntPtr msg, IntPtr text)")]
    public const string SendChatTalk        = "_ZN11CNWCMessage27SendPlayerToServerChat_TalkE10CExoString"; // outbound verify

    /// <summary>CGuiInGame::NotifyServerAboutGuiEvent(int type, int integer, uint oid, Vector const&amp;) -- the sole
    /// caller of SendPlayerToServerGuiEvent_Notify; it reads g_pAppManager itself and sends nothing when
    /// GetPlayerCreature or GetNWCMessage is null, so it carries the not-in-a-module guard, and `this` may be null.
    /// Chat bar: type 1 = focus, 2 = unfocus, integer = chat mode, oid = 0x7f000000; wire major 0x35 minor 0x01.</summary>
    [Fn("void(IntPtr self, int eventType, int mode, uint objectId, IntPtr pos)")]
    public const string NotifyServerGuiEvent = "_ZN10CGuiInGame25NotifyServerAboutGuiEventEiijRK6Vector";
    // outbound send parity: the other five channel senders. All major 0x09; minor per §4.3.
    // Talk/Shout/Whisper/Party/DM take (this, CExoString); TellName takes (this, const CExoString&, const CExoString&).
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, IntPtr text)")]
    public const string SendChatShout   = "_ZN11CNWCMessage28SendPlayerToServerChat_ShoutE10CExoString";        // minor 0x02
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, IntPtr text)")]
    public const string SendChatWhisper = "_ZN11CNWCMessage30SendPlayerToServerChat_WhisperE10CExoString";      // minor 0x03
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, IntPtr name, IntPtr text)")]
    public const string SendChatTell    = "_ZN11CNWCMessage31SendPlayerToServerChat_TellNameERK10CExoStringS2_"; // minor 0x04, (name, text); server resolves by FIRST name only
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, uint playerId, IntPtr text)")]
    public const string SendChatTellId  = "_ZN11CNWCMessage27SendPlayerToServerChat_TellEj10CExoString";         // minor 0x04, (playerId, text) -- vanilla /t path
    /// <summary>CClientExoApp::AddFeedbackMessage(unsigned short id, CNWCCMessageData*, CExoString): puts feedback
    /// message <c>id</c> in the chat log. <c>ParseChatString</c> calls it with 0x6a, a null data pointer and an
    /// empty string when a tell names nobody on the roster.</summary>
    [Fn("void(IntPtr app, int id, IntPtr data, IntPtr text)")]
    public const string AddFeedbackMessage = "_ZN13CClientExoApp18AddFeedbackMessageEtP16CNWCCMessageData10CExoString";
    /// <summary>CNWCMessage::SendPlayerToServerParty_Action(unsigned int objectId, int action): one party action.
    /// <c>ParseChatString</c> sends action 4 with the object id at <c>CNWCPlayer+0x38</c> for <c>/invite</c>, and
    /// action 6 with the invalid object id for <c>/accept</c>.</summary>
    [Fn("void(IntPtr msg, uint objectId, int action)")]
    public const string SendPartyAction = "_ZN11CNWCMessage30SendPlayerToServerParty_ActionEji";
    /// <summary>CClientExoApp::GetDebugMode(): non-zero in debug mode, which lets a non-DM run <c>/d</c>.</summary>
    [Fn("int(IntPtr app)")]
    public const string GetDebugMode = "_ZN13CClientExoApp12GetDebugModeEv";
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, IntPtr text)")]
    public const string SendChatParty   = "_ZN11CNWCMessage28SendPlayerToServerChat_PartyE10CExoString";        // minor 0x06
    /// <inheritdoc cref="SendChatTalk"/>
    [Fn("void(IntPtr msg, IntPtr text)")]
    public const string SendChatDM      = "_ZN11CNWCMessage36SendPlayerToServerChat_DungeonMasterE10CExoString"; // minor 0x0e

    /// <summary><c>FuncInterp(char*)</c> (Linux @0x433720, Windows RVA 0x5ebf0) -- the Aurora console
    /// interpreter called by vanilla <c>CGuiInGameChatPrompt::ParseChatString</c> on a leading <c>##</c>.
    /// Takes a non-null NUL-terminated command string (copied into a 16 KiB stack buffer) and returns a
    /// pointer to the engine's static result string.</summary>
    [Fn("byte*(byte* cmd)")]
    public const string FuncInterp      = "_Z10FuncInterpPc";

    /// <summary>CClientExoApp::GetPlayerByPlayerName(CExoString) -> CNWCPlayer* or null.
    /// Name→player roster lookup for Tell-pinned tabs (ADR 0002).</summary>
    [Fn("IntPtr(CClientExoApp this, IntPtr name)")]
    public const string GetPlayerByPlayerName = "_ZN13CClientExoApp21GetPlayerByPlayerNameE10CExoString";

    /// <summary>CClientExoApp::GetPlayerByCreatureName(CExoString) -> CNWCPlayer* or null.
    /// What vanilla /t resolves with -- pinned tab names are character names, so try this first.</summary>
    [Fn("IntPtr(CClientExoApp this, IntPtr name)")]
    public const string GetPlayerByCreatureName = "_ZN13CClientExoApp23GetPlayerByCreatureNameE10CExoString";

    // cursor override: client-internal, anchored by RVA on Windows.
    [Fn("void(CClientExoAppInternal this, int param1)")]
    public const string UpdateMouseCursorAppearance = "_ZN21CClientExoAppInternal27UpdateMouseCursorAppearanceEi";
    [Fn("void(CCachedMouseCursorManager this, int cursorId, int hotspot, int p3, int p4, int p5)")]
    public const string SetMouseCursor = "_ZN25CCachedMouseCursorManager14SetMouseCursorEiiiii";

    // quickbar positioning (client GUI, Windows = RVA rows)
    [Fn("void(IntPtr panel)")]
    public const string QuickbarReposition = "_ZN14CPanelQuickBar10RepositionEv";
    [Fn("void(CGuiPanel this, int x, int y)")]
    public const string SetPositionScreen  = "_ZN9CGuiPanel17SetPositionScreenEii";
    // compass hide/show (CGuiInGame methods, take `this`)
    [Fn("void(CGuiInGame this)")]
    public const string HideCompass = "_ZN10CGuiInGame11HideCompassEv";
    [Fn("void(CGuiInGame this)")]
    public const string ShowCompass = "_ZN10CGuiInGame11ShowCompassEv";

    // misc engine helpers
    [Fn("IntPtr(CClientExoApp this)")]
    public const string GetNWCMessage = "_ZN13CClientExoApp13GetNWCMessageEv";
    [Fn("void(IntPtr exo, byte* s, uint len)")]
    public const string ExoStringInit = "_ZN10CExoString17InitFromCharArrayEPKcj";
    [Fn("void(IntPtr self)")]
    public const string ExoStringDtor = "_ZN10CExoStringD1Ev";
    /// <summary><c>Encoding::FromUTF8(const char*, Encoding::Locale)</c> @0x5fd710 -- the engine's UTF-8 -> codepage
    /// transcode, run on SDL_TEXTINPUT before any vanilla edit field sees a byte; locale 0 = the configured default
    /// (a module <c>encoding.2da</c> overrides it), unmappable -> <c>'?'</c>. Returns <c>std::string</c> BY VALUE from
    /// a FREE function: sret is the first arg on both ABIs, layout per CRT (<see cref="Native.StdString"/>).</summary>
    [Fn("byte*(byte* ret, byte* s, int locale)")]
    public const string EncodingFromUtf8 = "_ZN8Encoding8FromUTF8B5cxx11EPKcNS_6LocaleE";
    /// <summary><c>operator delete(void*)</c> -- frees a heap <c>std::string</c> buffer the engine handed us. Linux:
    /// libstdc++'s, through the global scope; Windows: the game's own (static CRT: the <c>_free_base</c> thunk).</summary>
    [Fn("void(IntPtr block)")]
    public const string OperatorDelete = "_ZdlPv";
    // consent modal (CPanelOkCancel, as used by the quit dialog). All name-exported on both
    // platforms except operator new (static CRT on Windows -> RVA; see the _win table).
    [Fn("IntPtr(nuint size)")]
    public const string OperatorNew     = "_Znwm";                                     // Linux: libstdc++ operator new(size_t); Windows: the game's own by RVA
    [Fn("void(IntPtr panel)")]
    public const string OkCancelCtor    = "_ZN14CPanelOkCancelC1Ev";
    [Fn("void(IntPtr panel, IntPtr msg, uint ok, uint cancel)")]
    public const string OkCancelActivate= "_ZN14CPanelOkCancel8ActivateE10CExoStringjj"; // (CExoString msg, uint ok, uint cancel)
    [Fn("byte*(int key)")]
    public const string SdlGetKeyName   = "SDL_GetKeyName";
    [Fn("int(byte* name)")]
    public const string SdlGetKeyFromName = "SDL_GetKeyFromName";                        // action-camera toggle key by name
    /// <summary><c>SDL_GetScancodeFromKey(SDL_Keycode)</c>: the physical key a key code sits on in the current layout,
    /// which is what the engine's key table (<see cref="EngineLayout.ExoInputKeyScancodes"/>) holds.</summary>
    [Fn("int(int key)")]
    public const string SdlGetScancodeFromKey = "SDL_GetScancodeFromKey";
    /// <summary><c>CClientExoAppInternal::WalkPlayerToPoint(float, float, float, int, uint, int)</c> @0x663950: the one
    /// seam every left-click walk goes through (the action camera refuses it). Windows: the only function referencing
    /// "gui_nowalk" on both builds (StringRefs).</summary>
    [Fn("int(CClientExoAppInternal this, float x, float y, float z, int flags, uint obj, int extra)")]
    public const string WalkPlayerToPoint = "_ZN21CClientExoAppInternal17WalkPlayerToPointEfffiji";
    /// <summary><c>CClientExoAppInternal::FeedbackHitCheck{Hostile,NonHostile}(CNWCObject**, Vector*, int*, int)</c>
    /// @0x660a10 / @0x6618f0: the world pick under the cursor (hover, cursor shape, tooltip, both clicks). The
    /// dispatcher between them is inlined on Windows, so both are hooked; paired by callee lists (the hostile one
    /// calls CNWTileSet::GetHeightTransition, the other does not).</summary>
    [Fn("int(CClientExoAppInternal this, IntPtr* obj, IntPtr point, int* ground, int mask)")]
    public const string FeedbackHitCheckHostile = "_ZN21CClientExoAppInternal23FeedbackHitCheckHostileEPP10CNWCObjectP6VectorPii";
    /// <inheritdoc cref="FeedbackHitCheckHostile"/>
    [Fn("int(CClientExoAppInternal this, IntPtr* obj, IntPtr point, int* ground, int mask)")]
    public const string FeedbackHitCheckNonHostile = "_ZN21CClientExoAppInternal26FeedbackHitCheckNonHostileEPP10CNWCObjectP6VectorPii";
    /// <summary><c>CClientExoAppInternal::SetHitcheckIgnoreList(List&lt;CAurObject*&gt;*)</c> @0x645970 (Windows rva 0x6e1700):
    /// appends every non-usable/ignored world object's model to <c>CHitInfo+0x10</c> before a camera pick so decor and
    /// non-usable placeables are skipped, matching <c>FeedbackHitCheck</c>.</summary>
    [Fn("void(CClientExoAppInternal this, IntPtr ignoreList)")]
    public const string SetHitcheckIgnoreList = "_ZN21CClientExoAppInternal21SetHitcheckIgnoreListEP4ListIP10CAurObjectE";
    [Fn("int()")]
    public const string SdlGetModState  = "SDL_GetModState";                            // live Ctrl/Shift/Alt state at capture
    /// <summary><c>SDL_GetKeyboardFocus()</c>: the window holding keyboard focus, null while the game is in the
    /// background. What chat reads to notify only when nobody is looking.</summary>
    [Fn("IntPtr()")]
    public const string SdlGetKeyboardFocus = "SDL_GetKeyboardFocus";
    /// <summary><c>SDL_ShowSimpleMessageBox(flags, title, message, window)</c>: a modal OS message box that returns once
    /// the player dismisses it, 0 on success. What <see cref="OsDialog"/> raises a warning with.</summary>
    [Fn("int(uint flags, byte* title, byte* message, IntPtr window)")]
    public const string SdlShowSimpleMessageBox = "SDL_ShowSimpleMessageBox";
    [Fn("uint(int* x, int* y)")]
    public const string SdlGetMouseState = "SDL_GetMouseState";
    /// <summary><c>SDL_CaptureMouse(SDL_bool)</c>: while on, SDL keeps reporting the pointer and its buttons outside the window.</summary>
    [Fn("int(int enabled)")]
    public const string SdlCaptureMouse = "SDL_CaptureMouse";
    /// <summary><c>SDL_SetWindowSize(SDL_Window*, int, int)</c>: CX's one trigger for the engine's own resize path.
    /// SDL posts <c>SDL_WINDOWEVENT_SIZE_CHANGED</c> for a size it set itself, and <c>WinMessageHandler</c> @0x62f960
    /// (event type <c>0x200</c>, code 5) answers it with <c>CGuiMan::SetGuiSize</c> @0x77efc0 -- every panel re-laid
    /// out, which is the path <c>alloy.resizeat</c> pulls under a harness that cannot resize a window.</summary>
    [Fn("void(IntPtr window, int w, int h)")]
    public const string SdlSetWindowSize = "SDL_SetWindowSize";
    /// <inheritdoc cref="SdlSetWindowSize"/>
    [Fn("void(IntPtr window, int* w, int* h)")]
    public const string SdlGetWindowSize = "SDL_GetWindowSize";
    /// <summary><c>SDL_GetWindowFlags(SDL_Window*)</c>: live SDL2 window flag bitmask (<c>SDL_WINDOW_MINIMIZED</c>,
    /// <c>SDL_WINDOW_HIDDEN</c>, <c>SDL_WINDOW_INPUT_FOCUS</c>), read by background audio muting on both OSes.</summary>
    [Fn("uint(IntPtr window)")]
    public const string SdlGetWindowFlags = "SDL_GetWindowFlags";
    /// <summary><c>g_pWindow</c> (<c>SDL_Window*</c>): the game's main SDL window pointer, exported by name on both OSes.</summary>
    public const string MainWindow = "g_pWindow";
    /// <summary><c>CActionTarget::ActivateTargetMode()</c> @0x9652b0 -- the one funnel every "pick a target" mode
    /// reaches (quickbar spell/feat/item, radial, DM tool, script <c>SetupScriptTargetMode</c>); the subclasses only
    /// build the mode and call this last. Takes <c>this</c> and nothing else, returns void, on both builds.</summary>
    [Fn("void(CActionTarget this)")]
    public const string ActivateTargetMode = "_ZN13CActionTarget18ActivateTargetModeEv";
    /// <summary><c>CActionTarget::HandleLMouseDown()</c> @0x965840 -- resolve a live targeting mode at the engine's own
    /// mouse position (<c>CGuiMan::GetMousePos</c> + <c>FeedbackHitCheck</c> + the allowed-target scan + the per-mode
    /// validation callback); called, not hooked. Safe re-entrantly from the <see cref="ActivateTargetMode"/> post-hook:
    /// it touches no member after the fire callback (which may <c>delete this</c>), which every caller invokes last.</summary>
    [Fn("void(CActionTarget this)")]
    public const string ActionTargetLMouseDown = "_ZN13CActionTarget16HandleLMouseDownEv";
    /// <summary><c>CActionTarget::Update(float)</c> @0x965570 (rva 0x83c230) -- a live target mode's per-frame cursor: the same
    /// GUI hit check, world pick and allowed-type scan as <see cref="ActionTargetLMouseDown"/>, ending in <c>SetMouseCursor</c>.
    /// Returns 0; the float is not read on either build.</summary>
    [Fn("int(CActionTarget this, float dt)")]
    public const string ActionTargetUpdate = "_ZN13CActionTarget6UpdateEf";
    /// <summary><c>SpellTargeting::UpdateSpellTargetingStaticData(float width, float height, int flags, int spellId, int featId)</c>
    /// @0x958790 (Windows rva 0x704bd0): called immediately before <see cref="ActivateTargetMode"/> by
    /// <c>CGuiSpellActionTarget</c>, <c>CGuiCreatureActionTarget</c> (spell-backed feats), <c>CGuiItemActionTarget</c>
    /// (cast-spell items), and <c>CActionTargetCommandLine</c> with the live spell and feat ids.</summary>
    [Fn("void(float width, float height, int flags, int spellId, int featId)")]
    public const string UpdateSpellTargetingStaticData = "_ZN14SpellTargeting30UpdateSpellTargetingStaticDataEffiii";
    /// <summary>Tab-target. <c>CClientExoAppInternal::PerformDefaultActionOnObject(CNWCObject*)</c>
    /// @0x660830: the one world-click seam -- <c>PerformLButtonDownAction</c> calls it when the pick returned an
    /// object (verdict 2) and walks to the point when it answers 0, so a non-zero answer is "handled, no walk".
    /// Dispatches on the type byte to the creature / item / placeable / door defaults on both builds.</summary>
    [Fn("int(CClientExoAppInternal this, IntPtr obj)")]
    public const string PerformDefaultActionOnObject = "_ZN21CClientExoAppInternal28PerformDefaultActionOnObjectEP10CNWCObject";
    /// <summary>SDL: the live scancode array (<c>const Uint8*</c>, <c>SDL_NUM_SCANCODES</c> entries). The
    /// preview cast snapshots which keys were down when a target mode opened, to fire on their release.</summary>
    [Fn("byte*(int* numkeys)")]
    public const string SdlGetKeyboardState = "SDL_GetKeyboardState";
    /// <summary>The Tab-highlight colour globals <c>HiliteAreaObjects</c> @0x7119f0 picks from (Vector, 16-byte
    /// stride, plain C names). Linux 0x19fac00/0x19fabf0/0x19fabe0/0x19faba0/0x19fabc0; the Windows body
    /// (rva 0x7db2f0) reads them in a different order, so each has its own RVA.</summary>
    public const string HiliteEnemy = "g_vCreatureEnemyHighlight";
    public const string HiliteFriend = "g_vCreatureFriendHighlight";
    public const string HiliteNeutral = "g_vCreatureNeutralHighlight";
    public const string HilitePlaceable = "g_vPlaceableHighlight";
    public const string HiliteDoor = "g_vDoorHighlight";
    /// <summary>The box-pick margin (a Vector), <c>g_HitCheckBoxExpansion</c> @0x19da638; Windows exports it by name.</summary>
    public const string HitCheckBoxExpansion = "g_HitCheckBoxExpansion";
    /// <summary><c>CExoMoviePlayerInternal::ShowFrame(int frameW, int frameH, int texW, int texH)</c> @0x1165e30 --
    /// the movie's whole DRAW and nothing else: a colour clear plus one letterboxed textured quad. Its one caller
    /// <c>UpdateMovie</c> @0x1168210 has already decoded the frame and uploaded it into the player's own GL texture
    /// (<see cref="EngineLayout.MovieTexture"/>); the A/V pacing and the present stay outside, in RenderFrame.</summary>
    [Fn("void(CExoMoviePlayerInternal this, int frameW, int frameH, int texW, int texH)")]
    public const string MovieShowFrame = "_ZN23CExoMoviePlayerInternal9ShowFrameEiiii";
    // The SDL glue of the client's nuklear is C++-linkage on this build (mangled), so nk_sdl_render
    // must use its mangled name or the hook never installs. Windows anchors it by RVA (Framework/Builds).
    /// <summary>Nuklear's GL flush, called from <c>CGuiMan::UpdateAndRender</c> @0x5809fa straight after
    /// <c>Nui__Render()</c> (which only fills the command queue and touches no GL). With Alloy off, what is
    /// drawn before it lands under every NUI window and over the vanilla GUI panels, and what is drawn after
    /// it lands over NUI: the two window layers of <c>UiHostService</c>.</summary>
    [Fn("void(float aa)")]
    public const string NkSdlRender        = "_Z13nk_sdl_renderf";
    /// <summary><c>int nk_window_is_any_hovered(nk_context*)</c> -- pointer precedence for the layering
    /// above. NUI draws over our below-NUI windows, so it must get the click too.</summary>
    [Fn("int(IntPtr ctx)")]
    public const string NkWindowIsAnyHovered = "nk_window_is_any_hovered";
    /// <summary><c>void nk_tooltip(nk_context*, const char*)</c> @0xe01b00 (Windows rva 0xa91180) -- nuklear's tooltip
    /// entry point. Hooked by <c>CardService</c> so stock NUI tooltips stand down while a rich card covers the element.</summary>
    [Fn("void(IntPtr ctx, IntPtr text)")]
    public const string NkTooltip = "nk_tooltip";
    /// <summary><c>void nk_sdl_copy_event(SDL_Event*)</c> -- nuklear's own event feed, normally reached via
    /// <c>CExoInput::AddEvent</c>. Swallowing an event at <c>WinMessageHandler</c> starves it, so a swallowed
    /// pointer motion is handed here directly to keep <see cref="NkWindowIsAnyHovered"/> answering live.</summary>
    [Fn("void(IntPtr ev)")]
    public const string NkSdlCopyEvent      = "_Z17nk_sdl_copy_eventP9SDL_Event";
    /// <summary><c>Nui::Layout::Widget::Render(nk_context*)</c> @0x84a610 (Windows rva 0x9528e0, vftable slot 4 of
    /// <c>Widget</c> and <c>StatefulWidget</c>) -- every NUI leaf widget's per-frame draw, dispatched from the parent's
    /// child loop in <c>Layoutable::Render</c> right after <c>nk_layout_space_push</c> put this child's rect in
    /// <c>panel-&gt;row.item</c>. Containers, <c>movieplayer</c> and <c>SelectList</c> have their own Render.</summary>
    [Fn("void(IntPtr self, IntPtr ctx)")]
    public const string NuiWidgetRender = "_ZN3Nui6Layout6Widget6RenderEP10nk_context";
    /// <summary><c>Nui::JSON::JsonWindow::Render()</c> @0x86e3c0 (Windows rva 0x74b810, the one of three vftable slots whose body is a
    /// profiler zone around a single call into <c>Window::Render</c>) -- a server window's per-frame draw. Every
    /// <see cref="NuiWidgetRender"/> of that window runs inside it, so its <c>this</c> is the window a widget belongs to.</summary>
    [Fn("void(IntPtr self)")]
    public const string NuiJsonWindowRender = "_ZN3Nui4JSON10JsonWindow6RenderEv";
    /// <summary><c>Nui::Window::RenderWindow()</c> @0x845410 (Windows rva 0x6c5350, the caller of <c>nk_begin_titled</c>
    /// that builds the window's flags) -- one NUI window's whole frame, called by <c>Window::RenderAll</c> for each open
    /// window: nuklear's begin with the window's own flags, its <see cref="NuiJsonWindowRender"/>, nuklear's end.</summary>
    [Fn("void(IntPtr self)")]
    public const string NuiWindowRenderWindow = "_ZN3Nui6Window12RenderWindowEv";
    /// <summary><c>Nui::Window::GetImageWithCache(string const&amp; key, std::function loader)</c> @0x8487c0 -- an image widget's per-frame look-up of
    /// the window's image cache; <c>key</c> is the image's resref and type. Returns a <c>shared_ptr</c> by value: Itanium <c>(sret, this, key, loader)</c>, Win64 <c>(this, sret, key, loader)</c> (rva 0x6c24b0).
    /// It is how a hit learns which <c>@item:</c> or <c>@look:</c> image a widget drew.</summary>
    public const string NuiGetImageWithCache = "_ZN3Nui6Window17GetImageWithCacheERKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEESt8functionIFSt10shared_ptrI7NkImageEvEE";
    /// <summary>The int <c>DynamicBinding::SetArrayIndex</c> writes and <c>GetArrayIndex</c> reads (Linux lva 0x18ab050, Windows rva
    /// 0x129728c; both accessors are inlined on Windows). A list's draw sets it to the visible row before each row's cells
    /// render and to -1 after the last, and it starts as -1. The constant is a key, never looked up as an export.</summary>
    public const string NuiArrayIndex = "Nui::JSON::DynamicBinding::s_array_index";
    /// <summary>nuklear's <c>nk_layout_widget_space</c> (static: Linux lva 0xdd8340, Windows rva 0xa6c0b0), the row-type switch behind
    /// <c>nk_panel_alloc_space</c>: where the next widget of the current panel will land, for every row type. Called with
    /// <c>modify</c> 0 it writes nothing. Linux's copy dropped its window parameter: <c>(bounds, ctx, modify)</c>; Windows keeps it:
    /// <c>(bounds, ctx, window, modify)</c>. No <c>[Fn]</c> row: the caller declares each order.</summary>
    public const string NkLayoutWidgetSpace = "nk_layout_widget_space";
    /// <summary><c>Nui::Layout::StatefulWidget</c>'s vtable. Not a hook -- an identity: <c>textedit</c> is built on it
    /// and owns keyboard focus, so it is never culled. The object's vptr is the symbol + <see cref="EngineLayout.VtblSymbolHeader"/>.</summary>
    public const string NuiStatefulWidgetVtbl = "_ZTVN3Nui6Layout14StatefulWidgetE";
    // in-game game clock (chat game-time timestamps). The SERVER-synced module time lives on CNWCModule
    // (hour at +0x16c); CClientExoApp::GetModule(app) fetches it off the same *g_pAppManager chain the
    // in-game gate walks. NOT CWorldTimer -- that's a free-running local clock never anchored to server time.
    // Linux-only (no _win entry -> skip on Windows).
    [Fn("CNWCModule(CClientExoApp this)")]
    public const string GetModule         = "_ZN13CClientExoApp9GetModuleEv";

    // ---- overhead nameplate / chat bubble. Client-side classes: RVA on Windows. ----
    /// <summary>CGuiInGamePopUpBubble::SetChatBubbleMode(int) @0x6a0be0 -- STATIC (mode in edi, no `this`).
    /// Bubble mode 0 sets every bubble's <c>+0x150</c>, and every path that could activate the panel is guarded on
    /// it: the engine stops drawing both the plate and the bubble while still building the state and
    /// refreshing the screen anchor we read. This is a supported vanilla setting, not a patch.</summary>
    [Fn("void(int mode)")]
    public const string SetChatBubbleMode = "_ZN21CGuiInGamePopUpBubble17SetChatBubbleModeEi";
    /// <summary>CNWCCreature::ShowFeedbackBubbleText() @0x71a800 -- builds the mouse-over/Tab plate string and
    /// sets the creature's own "plate is up" flag. ABI: <c>(this) -&gt; void</c>.</summary>
    [Fn("void(CNWCCreature this)")]
    public const string CreatureShowFeedbackBubbleText = "_ZN12CNWCCreature22ShowFeedbackBubbleTextEv";
    /// <summary>CNWCPlaceable::ShowFeedbackBubbleText() @0x7ea8a0 -- the placeable twin.</summary>
    [Fn("void(CNWCPlaceable this)")]
    public const string PlaceableShowFeedbackBubbleText = "_ZN13CNWCPlaceable22ShowFeedbackBubbleTextEv";
    /// <summary>CNWCItem::ShowFeedbackBubbleText() @0x7cea90 -- the item twin. Hook the PRIMARY only: the
    /// <c>_ZThn72_</c> thunk @0x7ced80 is <c>sub $0x48,%rdi; jmp</c> straight into it, so hooking both
    /// would double-fire.</summary>
    [Fn("void(CNWCItem this)")]
    public const string ItemShowFeedbackBubbleText = "_ZN8CNWCItem22ShowFeedbackBubbleTextEv";
    /// <summary>CNWCObject::SetPopUpBubbleText(CExoString, int, float, float) @0x7e8050 -- the ONE sink both the plate
    /// and an overhead chat line pass through, and the only place the speaking object is a clean <c>CNWCObject*</c>.
    /// ABI by disassembly: <c>(this /*rdi*/, CExoString* /*rsi, the by-value string lowered to a hidden pointer*/,
    /// int forceShow /*edx*/, float perChar /*xmm0*/, float fixedSec /*xmm1*/)</c> -- Ghidra drops the two floats.</summary>
    [Fn("void(CNWCObject this, IntPtr text, int forceShow, float perChar, float fixedSec)")]
    public const string SetPopUpBubbleText = "_ZN10CNWCObject18SetPopUpBubbleTextE10CExoStringiff";
    /// <summary>CGuiPanel::UnToggleOff() @0x5876a0 -- clears the hide bit (<c>+0xb8 &amp;= ~4</c>) and re-attaches the
    /// model only when that leaves the panel at exactly state 1 (was 5: active AND hidden); on an inactive panel it is
    /// the bit clear and nothing else. An idling vanilla bubble carries that bit and <c>UpdatePopUpBubble</c>
    /// early-outs on it, so the suppressed anchor stays frozen until a call here clears it -- <c>SetChatBubbleMode(0)</c> only Deactivates.</summary>
    [Fn("void(CGuiPanel this)")]
    public const string GuiPanelUnToggleOff = "_ZN9CGuiPanel11UnToggleOffEv";
    /// <summary>CNWCMessage::HandleServerToPlayerChat(unsigned char) @0x75b280 -- the channel byte arrives in
    /// esi and the SetPopUpBubbleText for that line runs on the same stack, so it latches the channel for
    /// per-channel bubble styling. ABI: <c>(this /*rdi*/, uchar channel /*esi*/)</c>.</summary>
    [Fn("void(IntPtr msg, byte channel)")]
    public const string HandleServerToPlayerChat = "_ZN11CNWCMessage24HandleServerToPlayerChatEh";
    /// <summary>CNWCArea::HiliteAreaObjects(int) @0x7119f0 -- Tab's highlight-all, on press (<c>on != 0</c>) and release
    /// (0). With 0 it zeroes every creature's popup-bubble decay time, so its speech goes at once. Two callers:
    /// <c>HandleTooltip</c> and <c>TurnOffKeyboardModal</c> (text box focus, options menu, quick chat, focus loss).</summary>
    [Fn("void(CNWCArea this, int on)")]
    public const string HiliteAreaObjects = "_ZN8CNWCArea17HiliteAreaObjectsEi";
    /// <summary><c>CNWCMessage::HandleServerToPlayerPlaceableUpdate_Delete()</c> @0x75f960 -- the server took a
    /// placeable out of this player's view: fades it out, and expires it after 45 s if it is still in the area
    /// (its BOOL 0) or at once if not. One caller on each build (<c>HandleServerToPlayerUpdate_Delete</c>; Windows
    /// <c>0x7b35b0</c>). Returns the parse verdict.</summary>
    [Fn("int(IntPtr msg)")]
    public const string PlaceableUpdateDelete = "_ZN11CNWCMessage42HandleServerToPlayerPlaceableUpdate_DeleteEv";
    // ---- combat text: damage numbers + floating combat text. RVA on Windows. ----
    /// <summary>CNWCObject::ShowFloatyText(CExoString, Vector, CExoString, int) @0x7e7010 -- the ONE funnel every
    /// damage number and combat-text banner passes through; skipping it means the engine never allocates a
    /// <c>CGuiInGameFloatyText</c>. ABI: <c>(this /*rdi*/, CExoString* text /*rsi*/, Vector colour /*xmm0 = (r,g),
    /// xmm1 = b*/, CExoString* font /*rdx*/, int bg /*ecx*/)</c>; font <c>fnt_floaty_smal</c> = number, "" = banner.</summary>
    [Fn("void(CNWCObject this, IntPtr text, VectorArg colour, IntPtr font, int background)")]
    public const string ShowFloatyText = "_ZN10CNWCObject14ShowFloatyTextE10CExoString6VectorS0_i";
    /// <summary>CTlkTable::GetSimpleString(unsigned int) @0x541fe0 -- strref to text, through the server's overrides
    /// and custom TLK. Returns a CExoString by value (<b>sret</b>); the buffer it writes is CALLER-OWNED (zero the
    /// struct first, free it with <see cref="ExoStringDtor"/>).</summary>
    [Fn("sret(CTlkTable this, uint strref)")]
    public const string TlkGetSimpleString = "_ZN9CTlkTable15GetSimpleStringEj";
    /// <summary>CTlkTable::SetOverride(uint strref, CExoString const&amp;) -- the server's text for one strref. Hooked
    /// only to learn that a resolved string may have changed.</summary>
    [Fn("void(IntPtr self, uint strref, IntPtr text)")]
    public const string TlkSetOverride = "_ZN9CTlkTable11SetOverrideEjRK10CExoString";
    /// <summary>CTlkTable::ClearOverrides() -- drops every server text. Hooked like <see cref="TlkSetOverride"/>.</summary>
    [Fn("void(IntPtr self)")]
    public const string TlkClearOverrides = "_ZN9CTlkTable14ClearOverridesEv";
    /// <summary>CTlkTable::OpenFileAlternate(CExoString const&amp;) -- opens a module's custom TLK. Hooked like
    /// <see cref="TlkSetOverride"/>.</summary>
    [Fn("int(IntPtr self, IntPtr file)")]
    public const string TlkOpenFileAlternate = "_ZN9CTlkTable17OpenFileAlternateERK10CExoString";
    /// <summary>CTlkTable::CloseFileAlternate() -- closes the custom TLK. Hooked like <see cref="TlkSetOverride"/>.</summary>
    [Fn("void(IntPtr self)")]
    public const string TlkCloseFileAlternate = "_ZN9CTlkTable18CloseFileAlternateEv";
    /// <summary>CTlkTable::Reload() -- re-reads the base TLK (a language change). Hooked like <see cref="TlkSetOverride"/>.</summary>
    [Fn("int(IntPtr self)")]
    public const string TlkReload = "_ZN9CTlkTable6ReloadEv";
    /// <summary>CNWRules::ReloadAll() -- re-reads the rules' 2das, damagelevels.2da among them, when a module
    /// loads or a hak is re-attached. Hooked like <see cref="TlkSetOverride"/>.</summary>
    [Fn("void(IntPtr self)")]
    public const string RulesReloadAll = "_ZN8CNWRules9ReloadAllEv";

    /// <summary>RenderInterface::GetViewPort(float*) @0x45d0b0 -- tail-jumps to GLRender::GetViewPort, which
    /// widens the four ints of <c>GLRender::m_viewport</c> into the caller's float[4] {x, y, w, h}. The same
    /// call <c>Camera::MapToScreen</c> falls back to when the camera carries no viewport of its own.</summary>
    [Fn("void(float* out4)")]
    public const string GetViewPort = "_ZN15RenderInterface11GetViewPortEPf";

    // data globals
    public const string AppManager = "g_pAppManager";
    public const string GuiMan     = "g_pGuiMan";
    /// <summary><c>CGuiObject* CGuiMan::GuiObjectHitCheck(int x, int y, int fresh, int mask)</c>: the engine's own
    /// "which GUI object is under this point" test. fresh=0 returns the object cached at CGuiMan+0x78 when one
    /// is (x, y and mask then ignored); the mask only filters the secondary layer list, not the primary scene hit.
    /// Pass it exactly as the engine's own handlers do: press (mouseX, mouseY, 0, 1), wheel (…, 0, 8). Same on both builds.</summary>
    [Fn("IntPtr(CGuiMan this, int x, int y, int fresh, int mask)")]
    public const string GuiObjectHitCheck = "_ZN7CGuiMan17GuiObjectHitCheckEiiii";
    /// <summary><c>CGuiMan::HandleGuiTimer(int dt)</c>: counts the tooltip delay down and, at zero, hit-tests the mouse
    /// and calls the hit object's <c>HandleTriggerTooltip</c>. alloy.hitcheck's tooltip probe chains it.</summary>
    [Fn("void(IntPtr self, int dt)")]
    public const string GuiManHandleGuiTimer = "_ZN7CGuiMan14HandleGuiTimerEi";
    /// <summary><c>CGuiMan::ShowTooltipText(CExoString const&amp;, int instant)</c>: every tooltip's one funnel -- sets the
    /// text bubble's text, positions it by the mouse and activates it. alloy.hitcheck's tooltip probe chains it.</summary>
    [Fn("void(IntPtr self, IntPtr text, int instant)")]
    public const string GuiManShowTooltipText = "_ZN7CGuiMan15ShowTooltipTextERK10CExoStringi";
    /// <summary><c>CGuiMan::HideTooltipText()</c>: hides the live tooltip text bubble.</summary>
    [Fn("void(CGuiMan this)")]
    public const string GuiManHideTooltipText = "_ZN7CGuiMan15HideTooltipTextEv";
    /// <summary><c>CGuiMan::HandleKeyPress(int)</c> @0x57e060: hands an engine key code to the keyboard-capture
    /// object's own <c>HandleKeyPress</c> virtual. <see cref="CX.Alloy.Db.EditSelect"/> deletes a selection through it,
    /// one backspace at a time, so every edit subclass's own key handling runs.</summary>
    [Fn("int(IntPtr self, int key)")]
    public const string GuiManHandleKeyPress = "_ZN7CGuiMan14HandleKeyPressEi";
    /// <summary><c>CGuiMan::HandleMouseMove(int, int)</c> @0x57e140: stores the mouse, hit-tests it into the hit point
    /// at +0x108 and forwards to the mouse-capture object. Text selection chains it for the drag.</summary>
    [Fn("void(IntPtr self, int x, int y)")]
    public const string GuiManHandleMouseMove = "_ZN7CGuiMan15HandleMouseMoveEii";
    /// <summary><c>CGuiMan::HandleLMouseDown(int doubleClick)</c>: dispatches a left press to the hit GUI object.</summary>
    [Fn("int(IntPtr self, int dblClick)")]
    public const string GuiManHandleLMouseDown = "_ZN7CGuiMan16HandleLMouseDownEi";
    /// <summary><c>CGuiMan::HandleLMouseUp()</c>: finishes mouse capture on left release.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiManHandleLMouseUp = "_ZN7CGuiMan14HandleLMouseUpEv";
    /// <summary><c>CGuiMan::ReleaseMouse(CGuiObject*)</c>: releases mouse capture held by a GUI object.</summary>
    [Fn("void(CGuiMan this, IntPtr obj)")]
    public const string GuiManReleaseMouse = "_ZN7CGuiMan12ReleaseMouseEP10CGuiObject";
    /// <summary><c>CGuiDragBar::HandleLMouseDown()</c>: begins a native height-handle drag.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiDragBarHandleLMouseDown = "_ZN11CGuiDragBar16HandleLMouseDownEv";
    /// <summary><c>CGuiDragBar::HandleMouseMoveCaptured(int x, int y)</c>: updates a dragged height handle.</summary>
    [Fn("void(IntPtr self, int x, int y)")]
    public const string GuiDragBarHandleMouseMoveCaptured = "_ZN11CGuiDragBar23HandleMouseMoveCapturedEii";
    /// <summary><c>CGuiDragBar::HandleLMouseUp()</c>: finishes a native height-handle drag.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiDragBarHandleLMouseUp = "_ZN11CGuiDragBar14HandleLMouseUpEv";
    /// <summary><c>CGuiObject::HandleLMouseDown()</c>: base no-op press handler (vtable identity test for passive panel frames).</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiObjectHandleLMouseDown = "_ZN10CGuiObject16HandleLMouseDownEv";
    /// <summary><c>CGuiMan::RefreshMouseModel()</c> @0x57fe30: swaps the pointer model between <c>gui_mouse</c>
    /// (software cursor) and <c>gui_empty</c> (hardware pointer) on every <c>SetMouseMode</c> transition. Chained by
    /// <c>PointerCapture</c> to hold <c>SDL_ShowCursor(0)</c> while software cursor mode is active.</summary>
    [Fn("void(CGuiMan this)")]
    public const string GuiManRefreshMouseModel = "_ZN7CGuiMan17RefreshMouseModelEv";
    /// <summary><c>CGuiEdit::HandleLMouseDown()</c> @0x593270: a click in an edit box places the caret at the hit point
    /// and takes the keyboard. Text selection chains it for the click, shift-click and double-click.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiEditHandleLMouseDown = "_ZN8CGuiEdit16HandleLMouseDownEv";
    /// <summary><c>CGuiEdit::SetFocus()</c> @0x592b60: Tab, or a panel, moves the keyboard into an edit box.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiEditSetFocus = "_ZN8CGuiEdit8SetFocusEv";
    /// <summary>CTlkTable* global; the <c>this</c> for <see cref="TlkGetSimpleString"/>.</summary>
    public const string TlkTable   = "g_pTlkTable";
    /// <summary>The client's nuklear context, a <c>nk_context*</c> (Linux @0x1a039e0 -> the context itself at
    /// @0x1a12b00; Windows rva 0x14299a0 -> 0x1429ab0). The NUI edit-focus probe reads it; the nuklear flush
    /// converts and clears through it.</summary>
    public const string Nuklear    = "g_pNuklear";
    // ---- nuklear's flush, drawn by Alloy. All three take pointers and ints only, so ONE declaration
    //      fits both ABIs; a by-value nk_rect is an NkRect parameter, which fits both too.
    //      docs/windows-symbols.md records where every address was read.
    /// <summary><c>nk_sdl_refresh_config()</c> @0xe066a0 (Windows rva 0xa70d90) -- the skin/font reload edge.
    /// Early-outs on a clear dirty byte at <c>g_pNuklearConfig</c>, so calling it every frame is free.</summary>
    [Fn("void()")]
    public const string NkSdlRefreshConfig = "_Z21nk_sdl_refresh_configv";
    /// <summary><c>nk_flags nk_convert(ctx, cmds, vertices, elements, config)</c> @0xded460 (Windows rva
    /// 0xa7c340) -- nuklear's command queue into a vertex/index pair and a draw-command list. Returns a byte of
    /// <c>NK_CONVERT_*</c> flags: 1 invalid param, 2 command buffer full, 4 vertex buffer full, 8 element buffer
    /// full (read off the accumulator at the tail of the Linux body). Re-runnable: it resets the draw list first.</summary>
    [Fn("byte(IntPtr ctx, IntPtr cmds, IntPtr vertices, IntPtr elements, IntPtr config)")]
    public const string NkConvert = "nk_convert";
    /// <summary><c>nk_clear(ctx)</c> @0xde60d0 (Windows rva 0xa77df0) -- nuklear's per-frame lifecycle: the
    /// command queue, the draw list and the window seq/cull. Skipping it breaks NUI within a frame or two, so
    /// a flush that draws nothing still calls it.</summary>
    [Fn("void(IntPtr ctx)")]
    public const string NkClear = "nk_clear";
    /// <summary>DATA: the SDL backend's <c>nk_buffer</c> of draw commands (Linux @0x1a12a28, Windows rva
    /// 0x14299d8). A file-static with no name on either binary, so it is anchored on both.</summary>
    public const string NkCmds = "nk_sdl.ogl.cmds";
    /// <summary>DATA: the backend's <c>nk_draw_null_texture</c> (16 bytes: the atlas handle and the white
    /// texel's uv) that every solid fill is drawn with (Linux @0x1a12aa0, Windows rva 0x1429a50). Re-read every
    /// frame -- <see cref="NkSdlRefreshConfig"/> rewrites it whenever the atlas is rebaked.</summary>
    public const string NkTexNull = "nk_sdl.ogl.tex_null";
    /// <summary>CExoBase* global; deref for the instance whose CExoString@0x38 is the resolved user directory.</summary>
    public const string ExoBase    = "g_pExoBase";
    /// <summary><c>CExoConfig::Get&lt;T&gt;(std::string const&amp;, bool)</c> @0x4efce0 / @0x4ef6a0 / @0x4f9120 -- the stock
    /// <c>settings.tml</c> reader. <c>this</c> is CExoBase's first member (<see cref="EngineLayout.ExoBaseConfig"/>); the
    /// key is a <c>std::string</c> by const reference (a pointer on both ABIs, forged by <see cref="StockConfig"/>), the
    /// bool picks the committed table. An unbound key answers the type's zero, so the caller names the bound type.</summary>
    [Fn("byte(CExoConfig this, byte* key, byte committed)")]
    public const string ExoConfigGetBool   = "_ZN10CExoConfig3GetIbEET_RKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEEb";
    [Fn("long(CExoConfig this, byte* key, byte committed)")]
    public const string ExoConfigGetLong   = "_ZN10CExoConfig3GetIlEET_RKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEEb";
    [Fn("double(CExoConfig this, byte* key, byte committed)")]
    public const string ExoConfigGetDouble = "_ZN10CExoConfig3GetIdEET_RKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEEb";

    // ---- owned-render text. Linux-only throwaway rig; no Windows anchors
    //      (Resolve returns Zero + logs on Windows, so the feature degrades gracefully there). ----
    // stb_truetype: the client statically links stb and exports every entry point as extern "C".
    [Fn("int(byte* info, byte* data, int offset)")]
    public const string StbttInitFont              = "stbtt_InitFont";
    /// <summary>Where font <c>index</c> of a collection starts in <c>data</c>, the offset <see cref="StbttInitFont"/> takes; -1 past its last.</summary>
    [Fn("int(byte* data, int index)")]
    public const string StbttGetFontOffsetForIndex = "stbtt_GetFontOffsetForIndex";
    [Fn("float(byte* info, float px)")]
    public const string StbttScaleForPixelHeight   = "stbtt_ScaleForPixelHeight";
    [Fn("void(byte* info, int* ascent, int* descent, int* lineGap)")]
    public const string StbttGetFontVMetrics       = "stbtt_GetFontVMetrics";
    [Fn("void(byte* info, int codepoint, int* advance, int* leftSideBearing)")]
    public const string StbttGetCodepointHMetrics  = "stbtt_GetCodepointHMetrics";
    [Fn("int(byte* info, int codepoint)")]
    public const string StbttFindGlyphIndex        = "stbtt_FindGlyphIndex";
    [Fn("void(byte* info, int codepoint, float scaleX, float scaleY, int* x0, int* y0, int* x1, int* y1)")]
    public const string StbttGetCodepointBitmapBox = "stbtt_GetCodepointBitmapBox";
    [Fn("void(byte* info, byte* output, int outW, int outH, int outStride, float scaleX, float scaleY, int codepoint)")]
    public const string StbttMakeCodepointBitmap   = "stbtt_MakeCodepointBitmap";
    /// <summary>A codepoint's signed distance field: 0..255 with <c>onedge</c> on the outline, <c>pixelDistScale</c> per
    /// pixel inward, <c>padding</c> texels around the box. Malloc'd, freed by <see cref="StbttFreeSDF"/>; null for a blank glyph.</summary>
    [Fn("byte*(byte* info, float scale, int codepoint, int padding, byte onedge, float pixelDistScale, int* width, int* height, int* xoff, int* yoff)")]
    public const string StbttGetCodepointSDF       = "stbtt_GetCodepointSDF";
    [Fn("void(byte* bitmap, void* userdata)")]
    public const string StbttFreeSDF               = "stbtt_FreeSDF";
    // ---- the engine's OWN stb_truetype pack API and codepage mapper. CX bakes a font atlas by
    //      calling the same statically linked rasteriser at the same parameters, so glyph pixels match by
    //      construction rather than by matching a library version. All name-exported on BOTH OSes (verified
    //      in nwmain.exe's export table), so one Nm() row each. ----
    [Fn("void(byte* spc, byte* pixels, int width, int height, int strideInBytes, int padding, void* allocContext)")]
    public const string StbttPackBegin             = "stbtt_PackBegin";
    [Fn("void(byte* spc)")]
    public const string StbttPackEnd               = "stbtt_PackEnd";
    [Fn("void(byte* spc, int hOversample, int vOversample)")]
    public const string StbttPackSetOversampling   = "stbtt_PackSetOversampling";
    [Fn("int(byte* spc, byte* fontdata, int fontIndex, byte* ranges, int numRanges)")]
    public const string StbttPackFontRanges        = "stbtt_PackFontRanges";
    /// <summary><c>CAuroraTTFTexture::Load</c>: engine TTF rasteriser entry point, hooked so untrusted server/hak
    /// <c>.ttf</c> resources are validated with the Rust SFNT reader before reaching <c>stb_truetype</c>.</summary>
    [Fn("void(CAuroraTTFTexture this, float height, int* codepoints, int count, float contrast, float outlineBright, float outlineOpacity, IntPtr outData)")]
    public const string AuroraTtfLoad              = "_ZN17CAuroraTTFTexture4LoadEfPiifffP10AurTTFData";
    /// <summary><c>Encoding::SingleCharToUTF8(char, Encoding::Locale)</c> @0x5fcef0 -- one codepage byte to its
    /// Unicode codepoint, honouring the client's locale and a module's <c>encoding.2da</c> override. Returns
    /// <c>int</c>, which the MSVC export name carries and the Itanium one does not.</summary>
    [Fn("int(byte b, int locale)")]
    public const string EncodingSingleCharToUtf8   = "_ZN8Encoding16SingleCharToUTF8EcNS_6LocaleE";

    // The client asks SDL for an OpenGL 3.3 CORE context (verified: SDL_GL_SetAttribute PROFILE_MASK=CORE)
    // and resolves its own GL entries (>=1.3) through this exported SDL entry, which is where a Vulkan
    // session hands it CX's stubs instead.
    public const string SdlGlGetProcAddress = "SDL_GL_GetProcAddress";
    // RenderInterface blend/depth wrappers (static; args in edi/esi, no `this`). We route only these
    // through the engine so its enable-cache stays in sync; matrices are ours (software stack -> shader
    // uniforms in the engine, useless for a raw draw). Immediates read from PrintStringScreenPos (0x4351f0).
    [Fn("void(int cap)")]
    public const string RiEnable       = "_ZN15RenderInterface6EnableEN6Aurora17AuroraEnableEnumsE";
    [Fn("void(int cap)")]
    public const string RiDisable      = "_ZN15RenderInterface7DisableEN6Aurora17AuroraEnableEnumsE";
    /// <summary>RenderInterface::IsEnabled(AuroraEnableEnums) @0x45cf30 -- read an Aurora render cap's cached enable
    /// bit; cull is saved and restored around the two-sided shadow depth pass. Cap 3 = GL_CULL_FACE, cap 5 = LIGHTING,
    /// which is the lit predicate: <c>PartTriMesh::MatStatic</c> @0x450560 sends flat white instead of the material
    /// ambient/diffuse/emissive when it reads false.</summary>
    [Fn("byte(int cap)")]
    public const string RiIsEnabled    = "_ZN15RenderInterface9IsEnabledEN6Aurora17AuroraEnableEnumsE";
    /// <summary>RenderInterface::ResetRenderStates() @0x45d330 -- a static thunk to <c>GLRender::ResetRenderStates()</c>
    /// @0x4d1810 (no <c>this</c>): it force-applies the engine's default render state to real GL and rewrites every
    /// cache global that mirrors it (bindings, enables, masks, blend, lights, material, fog, program, texture units).
    /// It does NOT touch the viewport. Called on hand-back, so the engine's state cache and GL agree again.</summary>
    [Fn("void()")]
    public const string RiResetRenderStates = "_ZN15RenderInterface17ResetRenderStatesEv";
    /// <summary><c>RenderInterface::CheckAndUpdateUniformDirtyDataForFrame(float)</c> @0x45de90 -- a static thunk to
    /// <c>GLRender::CheckAndUpdateUniformDirtyDataForFrame</c> @0x4d4e50, which refills <see cref="GlShaderRuntimeData"/>
    /// from the game (world clock, area wind and flags, player and camera positions, module date); no GL, no allocation.
    /// Alloy must call it: its own <c>Scene::Render</c> draws nothing, and unset the struct is a frozen clock.</summary>
    [Fn("void(float dt)")]
    public const string RiCheckUniformData = "_ZN15RenderInterface38CheckAndUpdateUniformDirtyDataForFrameEf";
    /// <summary>RenderInterface::BindBuffer(target, name) @0x45d190 -- a static thunk to <c>GLRender::BindBuffer</c>
    /// @0x4d04a0, a CACHING wrapper: for GL_ARRAY_BUFFER it compares the name against <c>m_nArrayBufferBound</c> and
    /// skips glBindBuffer on a match. <c>ResetRenderStates</c> leaves that global alone (array and uniform bindings are
    /// outside its write set), so hand-back routes one bind through here to bring cache and GL back into agreement.</summary>
    [Fn("void(uint target, uint name)")]
    public const string RiBindBuffer = "_ZN15RenderInterface10BindBufferEjj";
    /// <summary><c>GLRender::m_boundTextures</c> @0x19ad0e0 -- the engine's per-stage bound-texture CACHE, 16 entries of
    /// <c>{AuroraEnableEnums target, GLuint name}</c>, with <c>m_activeTextureStage</c> @0x19ad0d8 and
    /// <c>m_bEnabledTextureStages</c> @0x19ad0d4 beside it. <c>SetActiveTextureAndBind</c> early-outs on a cache match,
    /// so a bind that never reaches the engine's own renderer leaves this cache stale: snapshot all three.</summary>
    public const string GlBoundTextures = "_ZN8GLRender15m_boundTexturesE";
    public const string GlActiveTextureStage = "_ZN8GLRender20m_activeTextureStageE";
    public const string GlEnabledTextureStages = "_ZN8GLRender23m_bEnabledTextureStagesE";
    /// <summary><c>GLRender::m_viewport</c> -- four ints {x, y, w, h} that <c>SetViewPort</c> @0x4cb3f0 writes
    /// beside every glViewport; <c>Camera::RenderScene</c> sets each view's here before <c>Scene::Render</c>.</summary>
    public const string GlViewport = "_ZN8GLRender10m_viewportE";
    /// <summary><c>Scene::RenderOnlyGobs()</c> @0x4682e0 -- the draw of every scene with no tile BSP (every
    /// GUI panel, the menus, the minimap, the cursor overlay): <c>Scene::Render</c> reaches it through
    /// <c>call *0x278</c> @0x4767d9. Alloy replaces it with its own loop over the same gobs, whose draws it
    /// captures at the two funnels (<see cref="CX.Alloy.GuiCapture"/>).</summary>
    [Fn("void(Scene this)")]
    public const string SceneRenderOnlyGobs = "_ZN5Scene14RenderOnlyGobsEv";
    /// <summary>The window size the engine lays its GUI out in (ints; <c>GLRender::SetViewPortLight</c> @0x4cb4b0
    /// clamps every view to it) -- the size of the default framebuffer a GUI flush draws into.</summary>
    public const string ScreenWidth = "g_nScreenWidth";
    /// <inheritdoc cref="ScreenWidth"/>
    public const string ScreenHeight = "g_nScreenHeight";
    /// <summary><c>CGuiStatusBar::SetStatus(float percent)</c> @0x594be0 -- stores the fill (clamped to 0..100)
    /// and plays the bar's state animation at percent/30. The load screen's bar is one of these; its load and the
    /// lightmap bake hold share it through this call.</summary>
    [Fn("void(CGuiStatusBar this, float percent)")]
    public const string StatusBarSetStatus = "_ZN13CGuiStatusBar9SetStatusEf";
    /// <summary>SDL's present -- what <c>GLRender::SwapBuffers</c> @0x4d2070 calls between
    /// <c>BindDefaultFramebuffer</c> and <c>ResetRenderStates</c>. Alloy's present calls it directly. C linkage.</summary>
    [Fn("void(IntPtr window)")]
    public const string SdlGlSwapWindow = "SDL_GL_SwapWindow";
    /// <summary>SDL's swap interval as the engine set it (0 off, 1 vsync, -1 adaptive): Vulkan's present picks its mode
    /// from it. C linkage.</summary>
    [Fn("int()")]
    public const string SdlGlGetSwapInterval = "SDL_GL_GetSwapInterval";
    /// <summary>The SDL version the client links, which <c>SDL_GetWindowWMInfo</c> requires its caller to stamp. C linkage.</summary>
    [Fn("void(byte* ver)")]
    public const string SdlGetVersion = "SDL_GetVersion";
    /// <summary>The window's native handles (X display + window, or the HWND): what a Vulkan surface is made over. C linkage.</summary>
    [Fn("int(IntPtr window, byte* info)")]
    public const string SdlGetWindowWmInfo = "SDL_GetWindowWMInfo";
    /// <summary><c>SDL_CreateWindow</c>, called once from <c>main</c> with <c>SDL_WINDOW_OPENGL</c> set: a Vulkan
    /// session swaps that flag for <c>SDL_WINDOW_VULKAN</c> here, so no GL library or context is ever made. C linkage.</summary>
    [Fn("IntPtr(byte* title, int x, int y, int w, int h, uint flags)")]
    public const string SdlCreateWindow = "SDL_CreateWindow";
    /// <summary><c>RenderInterface::Shutdown(int)</c> @0x45d2b0, called once from <c>main</c> after the frame loop ends,
    /// before the services stop and SDL quits: the client is quitting, and nothing is drawn after it.</summary>
    [Fn("void(int final)")]
    public const string RiShutdown = "_ZN15RenderInterface8ShutdownEi";
    /// <summary>The free function <c>Quit()</c> @0x42b160: raises <c>g_bExitProgram</c> and returns, so the main loop ends
    /// after this frame and the client shuts down as it does behind the main menu's Exit button.</summary>
    [Fn("void()")]
    public const string ClientQuit = "_Z4Quitv";
    /// <summary><c>SDL_GL_CreateContext</c>, called once from <c>main</c> right after the window: a Vulkan session
    /// answers it with a token and no context. C linkage.</summary>
    [Fn("IntPtr(IntPtr window)")]
    public const string SdlGlCreateContext = "SDL_GL_CreateContext";
    /// <summary><c>SDL_GL_SetSwapInterval</c>: the engine's vsync choice, which a Vulkan session keeps for its own
    /// present instead of handing it to a GL context that does not exist. C linkage.</summary>
    [Fn("int(int interval)")]
    public const string SdlGlSetSwapInterval = "SDL_GL_SetSwapInterval";
    /// <summary><c>SDL_GL_GetDrawableSize</c>, which nuklear's GL backend reads: answered from the window's Vulkan
    /// drawable in a session with no GL. C linkage.</summary>
    [Fn("void(IntPtr window, int* w, int* h)")]
    public const string SdlGlGetDrawableSize = "SDL_GL_GetDrawableSize";
    /// <inheritdoc cref="SdlGlGetDrawableSize"/>
    [Fn("void(IntPtr window, int* w, int* h)")]
    public const string SdlVulkanGetDrawableSize = "SDL_Vulkan_GetDrawableSize";
    /// <summary><c>RenderInterface::ReadPixelsFromBuffer(fb, x, y, w, h, format, dst)</c> @0x45d260 -- the static thunk
    /// <c>AurSnapshot</c> (screenshots) and <c>AurSaveGameSnapshot</c> (save thumbnails) read the frame through; with no
    /// GL the pixels come from Vulkan's screen.</summary>
    [Fn("void(uint fb, int x, int y, int w, int h, int format, byte* dst)")]
    public const string RiReadPixelsFromBuffer = "_ZN15RenderInterface20ReadPixelsFromBufferEjiiiiN6Aurora20AuroraTextureFormatsEPv";
    /// <summary><c>AurSnapshot(path, pano)</c> @0x4867a0 -- writes a screenshot; the main loop calls it between presents,
    /// where a session with no GL has no finished screen to read.</summary>
    [Fn("void(byte* path, byte pano)")]
    public const string AurSnapshot = "_Z11AurSnapshotPKcb";
    /// <summary><c>RenderInterface::Clear(uint mask)</c> @0x45d2a0 -- every engine clear (the frame's
    /// <c>Clear(3)</c> in <c>Update</c>, each GUI view's <c>Clear(2)</c>, snapshots) funnels through this static thunk
    /// to <c>GLRender::Clear</c>. Bits: 1 colour, 2 depth+stencil, 4 stencil.</summary>
    [Fn("void(uint mask)")]
    public const string RiClear = "_ZN15RenderInterface5ClearEj";
    /// <summary><c>RenderInterface::SetClearColor(float, float, float, float)</c> @0x45d290 -- a thunk to a
    /// bare <c>glClearColor</c>. Observed (not swallowed) so Alloy's own frame clear uses the engine's colour.</summary>
    [Fn("void(float r, float g, float b, float a)")]
    public const string RiSetClearColor = "_ZN15RenderInterface13SetClearColorEffff";
    /// <summary>The framebuffer <c>GLRender::BindDefaultFramebuffer</c> binds (0 unless the engine renders
    /// through one of its own), and the draw-framebuffer binding cache <c>GLRender::BindFramebuffer</c> keeps.</summary>
    public const string GlDefaultFramebuffer = "_ZN8GLRender22cm_nDefaultFramebufferE";
    /// <inheritdoc cref="GlDefaultFramebuffer"/>
    public const string GlDrawFramebufferBound = "_ZN8GLRender23m_nDrawFrameBufferBoundE";
    /// <inheritdoc cref="GlDefaultFramebuffer"/>
    public const string GlReadFramebufferBound = "_ZN8GLRender23m_nReadFrameBufferBoundE";
    /// <summary>RenderInterface::DeleteTextures(n, names) @0x45d1d0 -- the SINGLE funnel through which every engine GL
    /// texture name dies (the CAurTextureBasic dtor, Reset, the glImageBasic re-upload, AurTextureFreeAll,
    /// <c>Camera::ClearFrameBufferResources</c>, the movie/nuklear teardowns). Alloy keys its owned copies on the
    /// engine name, so this is the moment a name stops meaning what was copied from it -- area transitions included.</summary>
    [Fn("void(uint count, uint* names)")]
    public const string RiDeleteTextures = "_ZN15RenderInterface14DeleteTexturesEjPKj";
    /// <summary>RenderInterface::CreateTexture(CAurTexture*, bool, int) @0x45d200 -- the engine's per-cell texture
    /// UPLOAD, and the only window in which decoded pixels exist: <c>glImageBasic</c> @0x48bcf0 calls it once per cell
    /// and <c>FreeImage</c> releases the pixels as soon as that loop ends. It uploads into whatever is bound to
    /// <c>GL_TEXTURE_2D</c> on unit 0. ABI <c>(CAurTexture* /*rdi*/, bool useSubImage /*sil*/, int cell /*edx*/)</c>.</summary>
    [Fn("void(IntPtr tex, byte useSubImage, int cell)")]
    public const string RiCreateTexture = "_ZN15RenderInterface13CreateTextureEP11CAurTexturebi";
    /// <summary><c>GLRender::DirectCreateSubTexture</c> @0x4c9ef0 -- a <c>glTexSubImage2D</c> wrapper on whatever is
    /// bound to <c>GL_TEXTURE_2D</c>, and the ONE funnel the movie's decoded frames pass through: its only caller is
    /// the <c>RenderInterface</c> forwarder @0x45df80, whose only caller is <c>CExoMoviePlayerInternal::UpdateMovie</c>
    /// @0x1168210. <c>rows</c> is a host pointer; static, so no <c>this</c>.</summary>
    [Fn("void(int level, int selector, int width, int height, int extFormat, void* rows, int x, int y, int align)")]
    public const string GlDirectCreateSubTexture =
        "_ZN8GLRender22DirectCreateSubTextureEiN6Aurora20AuroraTextureFormatsEiiS1_Pviii";
    /// <summary><c>RenderInterface::CreateCubeTexture(CAurTexture*, bool, int)</c> @0x45d1f0 -> <c>GLRender</c>'s
    /// @0x4caab0 (Windows RVA 0xBE930, a jump to GLRender's at 0xAEFF0): the cube twin of <see cref="RiCreateTexture"/>, same ABI.
    /// It cuts the image as a vertical strip of six faces (remap {1,0,2,3,4,5}, quarter turns {1,3,0,2,2,0}) and
    /// uploads each into whatever is bound to <c>GL_TEXTURE_CUBE_MAP</c> on unit 0.</summary>
    [Fn("void(IntPtr tex, byte useSubImage, int cell)")]
    public const string RiCreateCubeTexture = "_ZN15RenderInterface17CreateCubeTextureEP11CAurTexturebi";
    /// <summary><c>g_bGeneratePLTOnGPU</c> @0x19abd7c (a 4-byte int) -- does the engine composite PLT textures (every
    /// player character's layered body) on the GPU? Non-zero takes them around <see cref="RiCreateTexture"/>, so Alloy
    /// never sees decoded pixels; the upload is gated on <c>(flag == 0 || tex+0x84 != 4)</c>, <c>+0x84 == 4</c> = PLT.
    /// Held at the two readers: the settings callback @0x8ca140 rebuilds every PLT texture in the SAME engine step.</summary>
    public const string PltOnGpu = "g_bGeneratePLTOnGPU";
    /// <summary><c>CAurTextureBasic::ConstructImage()</c> @0x48a5d0 -- the first of the two <see cref="PltOnGpu"/>
    /// readers, and the one that decides whether the PLT composite happens on the CPU at all. Hooked only to hold that
    /// flag at zero across the call. ABI <c>(CAurTextureBasic* /*rdi*/)</c>, no return.</summary>
    [Fn("void(IntPtr tex)")]
    public const string AurTextureConstructImage = "_ZN16CAurTextureBasic14ConstructImageEv";
    /// <summary><c>CAurTextureBasic::BuildAndStoreTexture()</c> @0x48b320 -- the inner build: ConstructImage (read +
    /// decode) unless +0xe6, glImageBasic (the upload) unless the image is null, the alpha mean, FreeImage; skipped
    /// outright when +0xe8 is set. ADR 0023 hooks it to stand a resident texture in for the whole of that.
    /// ABI <c>(CAurTextureBasic* /*rdi*/)</c>, no return.</summary>
    [Fn("void(IntPtr tex)")]
    public const string AurTextureBuildAndStoreTexture = "_ZN16CAurTextureBasic20BuildAndStoreTextureEv";
    /// <summary><c>AurTextureBuildAndStoreAll()</c> @0x48e680 (Windows RVA 0xe6910, same body) -- the drain of
    /// <see cref="RefreshTextures"/>: builds every queued entry whose <c>+0xeb</c> is clear, newest first, zeroes the
    /// count, then re-sorts <c>m_StaticTextureList</c> and rebuilds <c>TextureIndices</c>. Called from
    /// <c>AurTextureMakeCurrent</c>, <c>RefreshAll</c> and <c>AurResetTexture</c>.</summary>
    [Fn("void()")]
    public const string AurTextureBuildAndStoreAll = "_Z26AurTextureBuildAndStoreAllv";
    /// <summary><c>AurResetTexture(char const*)</c> @0x48fa90 (Windows: exported by name) -- called by
    /// <c>CNWCMessage::HandleServerToPlayerResman</c> after a server sets or clears a texture override.</summary>
    [Fn("void(byte* name)")]
    public const string AurResetTexture = "_Z15AurResetTexturePKc";
    /// <summary><c>AurTextureRefreshAll()</c> @0x48f050 (Windows: exported by name) -- <c>AurInitFont</c>, then
    /// <c>CAurTextureBasic::Reset</c> over every entry of <c>m_OrderedTextureList</c> whose <c>+0xeb</c> is clear
    /// (GL names deleted, image freed), then <see cref="AurTextureBuildAndStoreAll"/>. The engine runs it itself
    /// from <c>AurTextureMakeCurrent</c> @0x48f560 whenever the anisotropy option changes.</summary>
    [Fn("void()")]
    public const string AurTextureRefreshAll = "_Z20AurTextureRefreshAllv";
    /// <summary>The engine's texture build queue, a DATA symbol: <c>List&lt;CAurTextureBasic*&gt;</c> -- array pointer
    /// at +0, int count at +8 (@0x19abe20 / Windows RVA 0x140b328). <c>AurTextureGet</c> appends on a miss;
    /// <c>~CAurTextureBasic</c> @0x486c30 removes itself.</summary>
    public const string RefreshTextures = "RefreshTextures";
    /// <summary><c>CNWCArea::LoadArea(CAurCamera*, CGuiAreaLoadscreen*)</c> @0x70e010 (Windows RVA
    /// 0x7dba70, anchored by its "CNWCArea::LoadArea() failed" log strings; its one caller tests the int) -- the
    /// straight-line area parse, run inside <c>HandleServerToPlayerArea</c> with the loadscreen up.</summary>
    [Fn("int(IntPtr area, IntPtr camera, IntPtr loadscreen)")]
    public const string AreaLoadArea = "_ZN8CNWCArea8LoadAreaEP10CAurCameraP18CGuiAreaLoadscreen";
    /// <summary><c>CNWCArea::AddPlaceableObjectStatic(uint id, ushort appearance, Vector pos, Vector orient)</c>
    /// @0x7091c0 (Windows RVA 0x7d95a0) -- one call per record of <c>LoadArea</c>'s "Static Placeables" block; the
    /// appearance row's <c>ModelName</c> goes to the scene's add-static-object slot, so the model is read and parsed
    /// inside the call. The two vectors are a SysV xmm pair and a Win64 pointer, i.e. <see cref="CX.Engine.VectorArg"/>.</summary>
    [Fn("int(IntPtr area, uint id, ushort appearance, VectorArg pos, VectorArg orient)")]
    public const string AreaAddPlaceableStatic = "_ZN8CNWCArea24AddPlaceableObjectStaticEjt6VectorS0_";
    /// <summary><c>C2DA::GetCExoStringEntry(int row, CExoString const&amp; column, CExoString* out)</c>
    /// @0x543b00 (exported on Windows) -- the table read and nothing else; an out-of-range row yields the table's
    /// default and returns 0. The out CExoString is the caller's and engine-heap: zero it first (the engine frees a
    /// non-null buffer) and free it with <see cref="ExoStringDtor"/>.</summary>
    [Fn("int(IntPtr twoda, int row, IntPtr column, IntPtr result)")]
    public const string C2DAGetCExoStringEntry = "_ZN4C2DA18GetCExoStringEntryEiRK10CExoStringPS0_";
    /// <summary><c>C2DA::GetINTEntry(int row, CExoString const&amp; column, int* out)</c> @0x544590 (exported on
    /// Windows): <c>PlayFootstep</c>'s appearance.2da reads. Nonzero = the cell held an int.</summary>
    [Fn("int(IntPtr twoda, int row, IntPtr column, int* result)")]
    public const string C2DAGetINTEntry = "_ZN4C2DA11GetINTEntryEiRK10CExoStringPi";
    /// <summary><c>C2DA::GetINTEntry(CExoString const&amp; row, CExoString const&amp; column, int* out)</c> @0x545840 (exported on
    /// Windows): a cell by its row label, how SetEventDescriptions reads keymap.2da's "ActionN" rows. Nonzero = an int.</summary>
    [Fn("int(IntPtr twoda, IntPtr row, IntPtr column, int* result)")]
    public const string C2DAGetINTEntryByLabel = "_ZN4C2DA11GetINTEntryERK10CExoStringS2_Pi";
    /// <summary><c>CTwoDimArrays::GetCached2DA(CExoString name, int cached)</c> @0x11bfe60 (exported on Windows) -- the 2DA
    /// a script's <c>Get2DAString</c> reads, loaded through the resource manager into the engine's own LRU cache (with
    /// <c>cached</c> 0); null when no such 2DA loads. The name is by value: the caller destroys it on Itanium, the callee
    /// on Win64. The table may be evicted later, so read it at once.</summary>
    [Fn("IntPtr(IntPtr arrays, IntPtr name, int cached)")]
    public const string TwoDimGetCached2DA = "_ZN13CTwoDimArrays12GetCached2DAE10CExoStringi";
    /// <summary><c>CNWCArea::GetSurfaceMaterial(Vector)</c> @0x703390 -- the surfacemat.2da row under a point, what
    /// <c>PlayFootstep</c> picks its column by. Windows: CNWCArea name-exports nothing here, so rva 0x7db100, the
    /// call Windows <c>PlayFootstep</c> (rva 0x8057c0) makes with the creature's +0x30 and a pointer to its +0x38.</summary>
    [Fn("int(IntPtr area, VectorArg pos)")]
    public const string AreaGetSurfaceMaterial = "_ZN8CNWCArea18GetSurfaceMaterialE6Vector";
    /// <summary><c>CExoSound::Play3DOneShotSound(CResRef const&amp;, Vector, float, uchar group, uint delayMs, uchar
    /// volume)</c> @0x574e00 (exported on Windows) -- a positional one-shot, how <c>PlayFootstep</c> plays a step. The
    /// float is added to z (<c>addss xmm1, xmm2</c> before the tail call); volume 0 = the source's default.</summary>
    [Fn("void(IntPtr sound, ResRef* resref, VectorArg pos, float lift, byte group, uint delay, byte volume)")]
    public const string SoundPlay3DOneShot = "_ZN9CExoSound18Play3DOneShotSoundERK7CResRef6Vectorfhjh";
    /// <summary><c>CExoSound::PlayOneShotSound(CResRef const&amp;, uchar group, uint delayMs, uchar volume)</c> @0x574dd0
    /// (exported on Windows) -- a flat one-shot, how <c>PlayGuiSound</c> plays the refused-move <c>gui_nowalk</c>: group 9,
    /// delay 0, volume 0 (the source's default). An empty resref plays nothing.</summary>
    [Fn("void(IntPtr sound, ResRef* resref, byte group, uint delay, byte volume)")]
    public const string SoundPlayOneShot = "_ZN9CExoSound16PlayOneShotSoundERK7CResRefhjh";
    /// <summary><c>g_pExoSound</c> @0x18b96b8, the <c>CExoSound*</c> <c>PlayFootstep</c> plays through.</summary>
    public const string ExoSound = "g_pExoSound";
    /// <summary><c>g_pRules</c> @0x18b9680, a <c>CNWRules*</c>. placeables.2da is two hops off it
    /// (<see cref="EngineLayout.RulesTwoDimArrays"/> then <see cref="EngineLayout.TwoDimPlaceables"/>) -- the
    /// same walk <c>AddPlaceableObjectStatic</c> and <c>RespawnStaticPlaceablesForTile</c> make, identical on
    /// both builds (Windows <c>AddPlaceableObjectStatic</c> rva 0x7d95a0).</summary>
    public const string Rules = "g_pRules";
    /// <summary><c>Material::InitializeTextures(char const*, char const*, char const*, char const*)</c>
    /// @0x4c73f0 (Windows RVA 0x83c90, exported) -- a model material's first texture requests, four
    /// <c>AurTextureGetReference</c> calls. What it appends to <see cref="RefreshTextures"/> is world content; the 2D
    /// GUI never comes through it. ABI: <c>(Material* this, four char*)</c>, no return.</summary>
    [Fn("void(IntPtr mat, IntPtr t0, IntPtr t1, IntPtr t2, IntPtr t3)")]
    public const string MaterialInitializeTextures = "_ZN8Material18InitializeTexturesEPKcS1_S1_S1_";
    /// <summary><c>CAurTextureBasic::glImageBasic(bool)</c> @0x48bcf0 -- the other <see cref="PltOnGpu"/>
    /// reader, and the one that routes a PLT texture (<c>+0x84 == 4</c>) around the upload funnel. Hooked
    /// for the same reason and on the same terms as <see cref="AurTextureConstructImage"/>.
    /// <para>ABI: <c>(CAurTextureBasic* /*rdi*/, bool useSubImage /*sil*/)</c>, no return.</para></summary>
    [Fn("int(IntPtr tex, byte useSubImage)")]
    public const string AurTextureGlImageBasic = "_ZN16CAurTextureBasic12glImageBasicEb";
    /// <summary>The engine's <c>operator new[]</c> -- what ADR 0023's warm hand-back allocates the cell-name array
    /// with, because <c>CAurTextureBasic::Reset</c> frees it with the engine's <c>delete[]</c>. Windows resolves it to
    /// the exported <c>MaxTree::operator new</c> @0x8a060, which is <c>_malloc_base</c> on the same statically linked
    /// UCRT heap that <c>Reset</c>'s <c>_free_base</c> @0xc10370 returns to; unresolved, every Windows build is cold.</summary>
    [Fn("IntPtr(nuint size)")]
    public const string OperatorNewArray = "_Znam";

    // ---- shadow replacement. Linux-only; no _win entries -> skip-with-log on Windows. ----
    // The three self-contained shadow sub-passes Scene::RenderShadows dispatches. No-op'ing these
    // suppresses stencil shadows while RenderShadows keeps managing all pipeline state itself
    // (its post-skip net state is runtime-dependent).
    /// <summary>CAurScene::ComputeStaticLighting() @0x465590 -- the engine's own "the static lighting changed"
    /// signal, called after a script toggles a placeable light: the lightmap's re-classify edge.
    /// <c>(this) -> void</c>, virtual (Scene vtable 0x68 Linux / 0x60 Windows; hooked by name).</summary>
    [Fn("void(IntPtr scene)")]
    public const string ComputeStaticLighting = "_ZN9CAurScene21ComputeStaticLightingEv";

    // ---- shadow-map caster re-drive: the frame slot + the geometry submission. ----
    /// <summary>Scene::RenderDrawBucket(int bucketId) @ 0x46d060 -- draws one geometry bucket (the whole
    /// iterate+SetModelMatrix+RenderVertexData loop, DrawBucketManager @Scene+0x208). Ids 1..8 (RenderSinglePass);
    /// bucket 1 = opaque casters. Called directly to render casters into our depth FBO. ABI: <c>(Scene* /*rdi*/,
    /// int bucketId /*esi*/)</c>.</summary>
    [Fn("void(Scene this, int bucketId)")]
    public const string RenderDrawBucket = "_ZN5Scene16RenderDrawBucketEi";
    /// <summary>GLRender's matrix-stack array <c>m_aurMtxStack</c> @0x19e2f60, indexed by AuroraTransStates
    /// (PROJECTION=0, VIEW=1, ...), stride 0x58 per stack: a std::vector&lt;Matrix4x4&gt; (0x18 bytes of
    /// pointers) then the TOP matrix as row-major float[16] at +0x18 (Ghidra GLRender::PushMatrix /
    /// PopMatrix / aurMatrixStack::SetIdentity). Data symbol -- read the tops, never write.</summary>
    public const string MAurMtxStack = "m_aurMtxStack";
    /// <summary>GLRender::RenderVertexData(VertexDataObject*, uint item, AuroraPrimitiveTypes, uint size, uint offset)
    /// @0x4d0570 -- the single GL draw-submit funnel (glDrawElementsBaseVertex for indexed VDO modes 1/2, glDrawArrays
    /// otherwise; picks and sets the program from VDO attributes first). Static member: the first arg IS the VDO, no
    /// <c>this</c>. Hooked by DrawStatsService for the per-frame draw histogram.</summary>
    [Fn("void(IntPtr vdo, uint item, uint prim, uint size, uint offset)")]
    public const string GlRenderVertexData = "_ZN8GLRender16RenderVertexDataEP16VertexDataObjectjN6Aurora20AuroraPrimitiveTypesEjj";
    /// <summary>GLRender::RenderVertexStreamData(VertexStreamDataObject*, AuroraPrimitiveTypes, uint, uint) @0x4d0ca0
    /// -- the engine's SECOND and last 3D draw funnel: <c>glDrawArrays</c>/<c>glDrawElements</c> are called only here,
    /// in <see cref="GlRenderVertexData"/>, and in <c>nk_sdl_render</c> (the 2D overlay, outside any Scene pass).
    /// ABI static, no <c>this</c>: <c>(VSDO* /*rdi*/, prim /*esi*/, size /*edx*/, offset /*ecx*/)</c>.</summary>
    [Fn("void(IntPtr vsdo, uint prim, uint size, uint offset)")]
    public const string GlRenderVertexStreamData = "_ZN8GLRender22RenderVertexStreamDataEP22VertexStreamDataObjectN6Aurora20AuroraPrimitiveTypesEjj";
    /// <summary><c>g_bFullDynamicLighting</c> @0x19ab8a4 -- the int that decides which of
    /// <c>LightManager</c>'s two enable walks <c>Scene::RenderSinglePass</c> runs. Non-zero on this client
    /// (FRAGMENT_LIGHTING=1), so <c>EnableLights</c> is the live arm and <c>EnableLightsDynamicOnly</c> is
    /// dead. Read, never written -- the shim replicates RSP's gate rather than assuming its value.</summary>
    public const string FullDynamicLighting = "g_bFullDynamicLighting";
    /// <summary><c>LightManager::GetLensFlareLights()</c> @0x4c1d80 -- returns the frame's flare-light list
    /// (<c>CExoArrayList&lt;PartLight*&gt;*</c>) consumed by <c>Scene::RenderLensFlares</c>. Hooked by
    /// <c>HalosRustService</c> so disabling light halos suppresses vanilla lens flares without altering
    /// <c>RenderInterface</c> state.</summary>
    [Fn("IntPtr(LightManager this)")]
    public const string LightManagerGetLensFlareLights = "_ZN12LightManager18GetLensFlareLightsEv";
    /// <summary><c>AurPartTriggerCreate(scene, points, n, snap, colour, data)</c> @0x4da840: an area transition's
    /// prism, filed into the scene's BSP -- which a DB-mode scene does not have, so <see cref="CX.Alloy.Db.DbTriggers"/>
    /// chains it to keep its own list.</summary>
    [Fn("IntPtr(IntPtr scene, IntPtr points, int count, int snap, IntPtr colour, IntPtr data)")]
    public const string AurPartTriggerCreate = "_Z20AurPartTriggerCreateP9CAurSceneP6VectoriiPfPv";
    /// <summary><c>AurPartTriggerDelete(scene, trigger)</c> @0x4d9fc0: out of the scene (the object lives on).</summary>
    [Fn("void(IntPtr scene, IntPtr trigger)")]
    public const string AurPartTriggerDelete = "_Z20AurPartTriggerDeleteP9CAurSceneP11PartTrigger";
    /// <summary><c>AurPartTriggerReleaseMemory(trigger)</c> @0x4d9fd0: the virtual delete.</summary>
    [Fn("void(IntPtr trigger)")]
    public const string AurPartTriggerReleaseMemory = "_Z27AurPartTriggerReleaseMemoryP11PartTrigger";
    /// <summary><c>AurPartTriggerSetHighlight(trigger, on, height, half)</c> @0x4da2a0: the only writer of the
    /// highlighted/half bytes and the extrusion height (<c>PartTrigger::SetHighlighted</c>).</summary>
    [Fn("void(IntPtr trigger, byte on, float height, byte half)")]
    public const string AurPartTriggerSetHighlight = "_Z26AurPartTriggerSetHighlightP11PartTriggerbfb";
    /// <summary><c>AurPartTriggerSetHighlightParams(trigger, rgb, alpha, flag, value)</c> @0x4da030: the only
    /// writer of the highlight colour and its alpha (<c>PartTrigger::SetHighlightColor</c>).</summary>
    [Fn("void(IntPtr trigger, System.Numerics.Vector3* rgb, float alpha, byte flag, float value)")]
    public const string AurPartTriggerSetHighlightParams = "_Z32AurPartTriggerSetHighlightParamsP11PartTriggerRK6Vectorfbf";
    /// <summary><c>mindooralpha</c> @0x18aa15c (0.25f as shipped) -- the floor a door's fade alpha is clamped to, and
    /// what <c>Gob::HitCheck</c> @0x4381d0 compares <c>Gob+0x10c</c> against before it will hit-test a door.
    /// <see cref="CX.Alloy.DoorFade"/> reads it per frame rather than caching it. Data symbol; read only.</summary>
    public const string MinDoorAlpha = "mindooralpha";
    /// <summary><c>DeltaT</c> @0x18aa028 -- the frame's length in SECONDS, written once per frame in
    /// <c>CClientExoAppInternal::MainLoop</c> @0x658250. The engine's own time source for every per-frame
    /// integrator, including the door fade. Data symbol; read only.</summary>
    public const string DeltaT = "DeltaT";
    /// <summary>The four <c>Scene</c> statics <c>Scene::DoHighlightGob</c> @0x470fc0 shapes the glow with: pulse
    /// <c>((sin*0.5 + 0.5) * 0.25*amplitude + 1) * size</c> at <c>frequency</c> Hz, quad alpha
    /// <c>dot(n, eye)^2 * intensity</c>. Read per frame -- <c>CNWCArea::LoadArea</c> sets 0.5 / 1 / 2.5 / 0.3 on every
    /// area load and a console command can change them. Data symbols; read only.</summary>
    public const string GobHighlightAmplitude = "_ZN5Scene24m_fGobHighlightAmplitudeE";
    /// <inheritdoc cref="GobHighlightAmplitude"/>
    public const string GobHighlightFrequency = "_ZN5Scene24m_fGobHighlightFrequencyE";
    /// <inheritdoc cref="GobHighlightAmplitude"/>
    public const string GobHighlightIntensity = "_ZN5Scene24m_fGobHighlightIntensityE";
    /// <inheritdoc cref="GobHighlightAmplitude"/>
    public const string GobHighlightSize = "_ZN5Scene19m_fGobHighlightSizeE";

    /// <summary><c>CNWCAnimBase::RefreshHilite()</c> @0x9cb260 -- the ONE funnel every highlight passes through (Tab, a
    /// mouseover and every highlighting VFX all reach <c>CNWCAnimBase::Hilite</c>, which calls this). It recomputes the
    /// winner and calls <c>Scene::AddHighlightGob(gob, Vector&amp;)</c>, so an After hook sees the engine's own verdict,
    /// and it takes a single pointer -- dodging the by-value Vector in Hilite's ABI.</summary>
    [Fn("void(IntPtr obj)")]
    public const string RefreshHilite = "_ZN12CNWCAnimBase13RefreshHiliteEv";
    // ---- the engine draw funnel Alloy sits on, Linux-only -> DrawFunnelService stands down on Windows ----
    /// <summary>Part::GetWorld(Vector&amp;, Quaternion&amp;) @0x437930 -- composes a part's world transform by walking
    /// <c>part+0x48</c> to the root, then applying the owning Gob's adjusted scale/orientation/position. No Part
    /// subclass overrides vtable slot 0x20, so it is safe to call by symbol, and both results are OUT PARAMETERS:
    /// ABI <c>(Part* /*rdi*/, Vector* /*rsi*/, Quaternion* /*rdx*/)</c>, no by-value return to lower.</summary>
    [Fn("void(Part this, System.Numerics.Vector3* pos, float* rot)")]
    public const string PartGetWorld = "_ZN4Part8GetWorldER6VectorR10Quaternion";
    /// <summary>Gob::GetAdjustedScale() @0x437cf0 -- <c>LerpFloat(gob+0x1c0).Lerped() * *(float*)(gob+0x49c)</c>, the
    /// uniform scale <c>Gob::Render</c> pushes and <see cref="PartGetWorld"/> applies to the position but does not hand
    /// back. ABI <c>(Gob const* /*rdi*/) -&gt; float</c>.</summary>
    [Fn("float(Gob this)")]
    public const string GobGetAdjustedScale = "_ZNK3Gob16GetAdjustedScaleEv";

    // ---- the beam globals. Beams are NOT walked by Scene::RenderDrawBucket -- they live in
    //      DRAW BUCKET 15, which Scene::RenderBeams @0x46aba0 (vt+0x1d8) walks with its own program and its
    //      own state. Alloy enumerates that bucket itself (Beams.EnrollDb); the vtable slot is the shim's.
    /// <summary>Global <c>enablebeams</c> @0x18aa18c (int, 1 by default) -- the flag
    /// <c>Scene::RenderBeams</c> gates its whole body on. The owned pass honours it: beams off means the
    /// owned draw does nothing AND does not suppress.</summary>
    public const string EnableBeams = "enablebeams";
    /// <summary>Global <c>projectionalpha</c> @0x18aa188 (float, 0.2) -- the alpha
    /// <c>Scene::RenderBeams</c> homogenizes onto a white RGB and pushes as <c>globalColor</c>. Read live so
    /// the console variable keeps meaning what it says.</summary>
    public const string ProjectionAlpha = "projectionalpha";

    // ---- what the simulation needs once Scene::DoEmitterBucket is no longer called ----
    /// <summary><c>emitterbucket</c> @0x19abc00 -- the BSP walk's in-view emitter list, items at +0 and count at +8,
    /// the engine's own list shape. <c>Scene::DoEmitterBucket</c> @0x476f00 is its only engine reader; this is the
    /// list <see cref="EmitterSim"/> walks in its place. Data symbol; read only, and already this frame's when the
    /// shim runs (<c>ManageSceneBSP</c> refills it first).</summary>
    public const string EmitterBucket = "emitterbucket";
    /// <summary><c>WindManager::AddPointSourceWind(Vector, float, float, float)</c> @0x491dc0 -- the gust a detonation
    /// pushes into the wind field, and the one side effect of <c>ExplosionEmitter::Update</c> @0x4b23a0 that leaves the
    /// emitter; dropped, an explosion stops disturbing grass. The by-value <c>Vector</c> ARGUMENT is xmm0/xmm1 on Linux
    /// and a pointer on Windows -- two argument lists, hence <see cref="CX.Alloy.AurXform"/>.</summary>
    public const string AddPointSourceWind = "_ZN11WindManager18AddPointSourceWindE6Vectorfff";
    /// <summary><c>PartEmitter::AnimateParticles(float)</c> @0x4ac660 and <c>PartEmitter::RenderNothing()</c> @0x4ad200
    /// -- the engine's own step and the CHUNK emitter's "draw". Alloy calls both for chunk emitters only: a chunk
    /// particle holds a real <c>CAurObject</c>, so it is a scene object and stays the engine's (ADR 0018). Neither
    /// draws -- <c>RenderNothing</c> pushes each particle's transform onto its gob and nothing else.</summary>
    [Fn("void(PartEmitter this, float dt)")]
    public const string AnimateParticles = "_ZN11PartEmitter16AnimateParticlesEf";
    /// <inheritdoc cref="AnimateParticles"/>
    [Fn("void(PartEmitter this)")]
    public const string RenderNothing = "_ZN11PartEmitter13RenderNothingEv";

    // ---- the emitter site. Particles are NOT draw-bucket residents either -- Scene::DoEmitterBucket
    //      @0x476f00 (step 28, dead last in Scene::RenderSinglePass) animates each emitter, depth-sorts the
    //      visible ones back-to-front, then calls each one's own render pointer, which funnels into
    //      PartEmitter::RenderEmitter. There is no bindable buffer: the vertex build is CPU-side into one
    //      SHARED VertexStreamDataObject, committed and drawn once per emitter.
    /// <summary>PartEmitter::GetTileAlpha() @0x4ac300 -- one of the two factors the engine folds into
    /// every particle's alpha. Called rather than reproduced. ABI: <c>(PartEmitter* /*rdi*/) -&gt; float</c>.
    /// </summary>
    [Fn("float(PartEmitter this)")]
    public const string EmitterGetTileAlpha = "_ZN11PartEmitter12GetTileAlphaEv";
    /// <summary>PartEmitter::GetGobAlpha() @0x4ac2d0 -- the other one. Same treatment.
    /// ABI: <c>(PartEmitter* /*rdi*/) -&gt; float</c>.</summary>
    [Fn("float(PartEmitter this)")]
    public const string EmitterGetGobAlpha = "_ZN11PartEmitter11GetGobAlphaEv";
    /// <summary>MdlNodeEmitter::IsSplat() @0x4ab070 -- the model flag that turns an emitter's quads into ground splats:
    /// the billboard basis comes off the particle's own splat normal, size stops interpolating and the softness term is
    /// suppressed. ABI <c>(MdlNodeEmitter* /*rdi*/) -&gt; bool</c>.</summary>
    [Fn("byte(MdlNodeEmitter this)")]
    public const string EmitterIsSplat = "_ZN14MdlNodeEmitter7IsSplatEv";
    /// <summary>MdlNodeEmitter::IsTinted() @0x4aafc0 -- the flag that runs the emitter's start/end
    /// colours through the scene lighting at its own position before interpolation.
    /// ABI: <c>(MdlNodeEmitter* /*rdi*/) -&gt; bool</c>.</summary>
    [Fn("byte(MdlNodeEmitter this)")]
    public const string EmitterIsTinted = "_ZN14MdlNodeEmitter8IsTintedEv";
    /// <summary>The <c>currentscene</c> global @0x19ab950 -- <c>RenderEmitter</c> reads the tint's light list at
    /// <c>*currentscene + 0x158</c>. Read live at build time, like <see cref="Beams"/>'s own Scene: an area
    /// transition frees the list.</summary>
    public const string CurrentScene = "currentscene";
    /// <summary><c>int hitcheck_static_trimesh_parts</c> @0x19abaf8 -- while non-zero, <c>HitPartOnBSPNode</c> @0x47b790
    /// also tests the static placeables' parts baked into the scene BSP (node +0x20); they are in no gob list, so
    /// <c>Scene::HitCheck</c> misses them otherwise. Zero by default -- the engine raises it around its own floor casts
    /// and restores it, and so must any other caller.</summary>
    public const string HitcheckStaticTrimesh = "hitcheck_static_trimesh_parts";
    /// <summary><c>int counthitcheckscenebspnode</c> -- the engine's own counter, bumped once per BSP node
    /// <c>HitPartOnBSPNode</c> @0x47b790 visits: the honest measure of what a vanilla cast walked, to compare against
    /// Alloy's own candidate count. Data symbol; read only.</summary>
    public const string HitCheckBspNodeCount = "counthitcheckscenebspnode";
    /// <summary>Hit-check probe: <c>CNWCCreature::ComputeZValue(CNWCArea*, Vector*, float, Vector*)</c> @0x61d4f0
    /// writes the literal 9.0f into the caller's position BEFORE its floor raycast and leaves it there on any early-out
    /// (null area, null <c>CNWCArea+0x248</c>, a <c>GetTile</c> miss, two casts that answer 0) -- that sentinel is the
    /// +9 camera. Linux-only: a diagnostic behind <c>alloy.hitcheck</c>, skipped with a log on Windows.</summary>
    [Fn("void(IntPtr self, IntPtr area, IntPtr pos, float f, IntPtr outv)")]
    public const string ComputeZValue = "_ZN12CNWCCreature13ComputeZValueEP8CNWCAreaP6VectorfS3_";
    /// <summary>Hit-check probe: <c>CNWCArea::GetTile(Vector)</c> @0x703160 -- the game layer's own tile lookup, and
    /// <c>ComputeZValue</c>'s last early-out before it casts. It answers 0 when the area's tile array
    /// (<c>CNWCArea+0x298</c>) is null or the position is off the grid, which is why no floor cast is issued at all.
    /// Called by the diagnostic, never hooked; Linux-only, as above.</summary>
    [Fn("IntPtr(IntPtr area, VectorArg at)")]
    public const string AreaGetTile = "_ZN8CNWCArea7GetTileE6Vector";
    /// <summary><c>SafePointer&lt;CAurObject&gt;::operator=(CAurObject*)</c> @0x477d70 -- the ONLY correct way to put an
    /// object into <c>CHitInfo+0x48</c>: it unregisters the record from the object it held (an UNGUARDED
    /// <c>array[index]</c> write, so a hand-written -1 back-index reads <c>array[-1]</c>), stores the pointer, and takes
    /// an index in the new object's back-reference array. Hand-writing the pair corrupts the next <c>~CHitInfo</c>.</summary>
    [Fn("IntPtr(IntPtr self, IntPtr obj)")]
    public const string SafePointerObjectAssign = "_ZN11SafePointerI10CAurObjectEaSEPS0_";
    /// <summary><c>int hitcheck_static_bsp_parts</c> -- the other half of the static gate: while
    /// non-zero, <c>HitPartOnBSPNode</c> also tests the tile's walkmesh part (node bin +0x90), which is the
    /// ground a click-to-move pick lands on. Non-zero by default, unlike its trimesh sibling.</summary>
    public const string HitcheckStaticBsp = "hitcheck_static_bsp_parts";
    /// <summary><c>int enablenonbspgroundhit</c> @0x18aba88 -- the last arm of <c>HitPartOnBSPNode</c> @0x47b790: for a
    /// tile whose BSP node carries NO walkmesh part (<c>TileData+0x90</c> null, which is MOST tiles), a downward
    /// segment crossing z=0 whose <c>CHitInfo</c> has no ignore list hits the z=0 PLANE, normal (0,0,1). That is the
    /// floor a client-side ground query lands on, <c>ComputeZValue</c>'s included.</summary>
    public const string EnableNonBspGroundHit = "enablenonbspgroundhit";
    /// <summary>CAurTexture::BindInUnit(unsigned int, int) @0x48e1e0 -- the engine's OWN texture bind, and why a raw
    /// <c>glBindTexture</c> of <c>AurTextureGetTID</c>'s answer is not equivalent: it resolves the object through
    /// vtable+0x18 then +0x10 and asks for the id on THAT, passes vtable+0x20's flag and ticks the animation
    /// controller. ABI <c>(CAurTexture* /*rdi*/, uint unit /*esi*/, int frame /*edx*/)</c>; -1 = "ask the controller".</summary>
    [Fn("void(CAurTexture this, uint unit, int stage)")]
    public const string AurTextureBindInUnit = "_ZN11CAurTexture10BindInUnitEji";
    // ---- the grass site. Grass is NOT a draw-bucket resident -- Scene::RenderSinglePass calls
    //      Scene::DoBinBucket @0x474c50 (vt+0x1c0) under the engine's own Tracy scope "Grass", between the
    //      sky and RenderDynamicGeometry. That placement, plus a depth mask it never sets and a distance
    //      fade pushed through the alpha channel the 0.2 cutout reads, IS the punch-through.
    /// <summary>Scene::DoBinBucket() @0x474c50 -- the whole grass draw: the per-frame CPU wind rewrite over
    /// EVERY bin in the area, an optional bin sort, then one RenderVertexData per (bin, material) triangle
    /// list with no frustum culling. Skipped outright on the passes the owned grass drew, which is what
    /// retires the wind rewrite as well as the draw. ABI: <c>(Scene* /*rdi*/)</c>.</summary>
    // Not `Scene this`: the view method Scene.DoBinBucket() is the virtual call through its vtbl row.
    /// <summary>Scene::ReloadGrass() @0x469540 -- rebuilds every bin from the tile BSP (area load, grass
    /// option change, a server grass override). Every CAurTriangleBin and CAurTriangleList the owned pass
    /// captured is freed here, so it is the one signal that invalidates the whole capture.
    /// ABI: <c>(Scene* /*rdi*/)</c>.</summary>
    [Fn("void(Scene this)")]
    public const string ReloadGrass = "_ZN5Scene11ReloadGrassEv";
    /// <summary>Global <c>binbucket</c> @0x19abbc0 -- the BSP visibility walk's active-bin list. The
    /// symbol's address IS the list: <c>CAurTriangleBin**</c> at +0, count at +8. Rebuilt per frame, so a
    /// bin that stops appearing has simply gone out of view (or been freed) and needs no other liveness
    /// test.</summary>
    public const string BinBucket = "binbucket";
    // ---- the area border ring. CNWCArea::LoadBorder @0x70a5c0 walks four strips of edge tiles
    //      (-5..-1 past each edge) out of <tileset>_edge.2da and spawns each through CAurScene vt+0x38 =
    //      Scene::SpawnTile with the border flag set; ReloadBorder @0x711ff0 deletes (vt+0x58) and respawns
    //      them. LoadArea sizes the tile BSP for exactly that ring: InitBSP(w, h, 5, true, 10.0).
    /// <summary>CNWCArea::LoadBorder(CGuiAreaLoadscreen*, float) @0x70a5c0. ABI: <c>(CNWCArea* /*rdi*/,
    /// CGuiAreaLoadscreen* /*rsi*/, float progress /*xmm0*/) -> int</c>.</summary>
    [Fn("int(CNWCArea this, IntPtr loadscreen, float progress)")]
    public const string AreaLoadBorder = "_ZN8CNWCArea10LoadBorderEP18CGuiAreaLoadscreenf";
    /// <summary>CNWCArea::ReloadBorder() @0x711ff0 -- the server's tile-border toggle / tile change path
    /// (HandleServerToPlayerArea). ABI: <c>(CNWCArea* /*rdi*/)</c>.</summary>
    [Fn("void(CNWCArea this)")]
    public const string AreaReloadBorder = "_ZN8CNWCArea12ReloadBorderEv";

    // ---- the weather entry points. CNWCArea::SetWeather @0x702b10 is VIRTUAL (vtbl+0x60), and it is the
    //      one that carries state: (type, density 0..100). Its body deletes the six fx CAurObjects at area+0x258
    //      and the lightning one at +0x288 whenever density is 0 or the type changes, and re-creates them from
    //      weathertypes.2da "Model" when density > 0 -- so forwarding density 0 IS the vanilla-emitter silence.
    //      CNWCArea::Update ramps it: (target, (fade-left)/fade*100) up, (current, left/fade*100) down, then
    //      (target, target ? 100 : 0) once at the end. StartWeather/StopWeather @0x704de0/@0x704e20 only set the
    //      target byte (+0x2f1) and the 6000ms ramp (+0x2ec) and cue the rain sound; not hooked: Windows inlines them into LoadArea, which is the area edge.
    /// <summary>CNWCArea::SetWeather(unsigned char type, float density). ABI: <c>(CNWCArea*, uchar, float)</c>
    /// -- Linux <c>rdi, esi, xmm0</c>; Win64 <c>rcx, dl, xmm2</c>. Returns int (1 = applied).</summary>
    [Fn("int(CNWCArea this, byte kind, float density)")]
    public const string AreaSetWeather = "_ZN8CNWCArea10SetWeatherEhf";
    /// <summary>CNWCArea::StartWeather(unsigned char type). ABI: <c>(CNWCArea*, uchar)</c>.</summary>
    [Fn("void(CNWCArea this, byte kind)")]
    public const string AreaStartWeather = "_ZN8CNWCArea12StartWeatherEh";
    /// <summary>CNWTileSet* CNWTileSetManager::GetTileSet(CResRef const&amp;) -- the area load's one ask for its
    /// tileset, by name. ABI: <c>(CNWTileSetManager*, const CResRef*)</c>, a pointer return, so no sret on either build.</summary>
    [Fn("IntPtr(IntPtr manager, IntPtr resref)")]
    public const string TileSetGet = "_ZN17CNWTileSetManager10GetTileSetERK7CResRef";
    /// <summary>CNWCArea::StopWeather(unsigned char). ABI: <c>(CNWCArea*, uchar)</c>; the byte is unused.</summary>
    [Fn("void(CNWCArea this, byte kind)")]
    public const string AreaStopWeather = "_ZN8CNWCArea11StopWeatherEh";
    /// <summary>CNWCAmbientSound::Thunder(int rolling). ABI: <c>(CNWCAmbientSound*, int)</c>; 0 plays a close
    /// thunder crack (<c>as_wt_thundercl1..4</c>), non-zero plays distant rolling thunder (<c>as_wt_thunderds1..4</c>).
    /// Anchored on Windows as the sole callee of <c>CNWCArea::Update</c>'s lightning branch taking <c>ambientSound</c> + 0/1.</summary>
    [Fn("void(CNWCAmbientSound this, int rolling)")]
    public const string AmbientSoundThunder = "_ZN16CNWCAmbientSound7ThunderEi";

    // ---- the day/night machine. Three layers: CNWCModule::SetTimeOfDayState is the
    //      state machine (1 day, 2 night, 3 dawn, 4 dusk); the four CNWCArea::SetAs* switch the area between
    //      its two palettes and start/stop a transition; UpdateDayNightCycle crossfades them every frame, and
    //      the five Set*Light*/SetFog* leaves are where the server's packets and all of the above land.
    //      Every `Vector` here crosses BY VALUE -- SysV xmm pair, Win64 a pointer -- i.e. VectorArg.
    //      Windows anchors: SetTimeOfDayState and the SetAs* from the state machine's own body; the two
    //      global-light setters by their unique "controlpart sun gidy_sun_*" format strings; the rest from
    //      callers/callees of those (docs/windows-symbols.md). Every field displacement is IDENTICAL on both.
    /// <summary>
    /// <c>CNWCModule::SetTimeOfDayState(uchar state, uint elapsedMs, int force)</c> @0x7d96e0 (rva 0x7cfbb0) --
    /// state 1 day, 2 night, 3 dawn, 4 dusk. On a cycle area it runs the matching <c>SetAs*</c> pair BEFORE its
    /// same-state early-out, so a repeat of the live state still relights; then it stores the state and resets
    /// the transition clock. ABI <c>(this, uchar, uint, int)</c>; called by ModuleUpdate_Time and LoadArea.
    /// </summary>
    [Fn("void(CNWCModule this, byte state, uint elapsedMs, int force)")]
    public const string ModuleSetTimeOfDayState = "_ZN10CNWCModule17SetTimeOfDayStateEhji";
    /// <summary>
    /// <c>CNWCArea::SetAsDawn()</c> @0x7067a0 (rva 0x7e5330) -- on a cycle area it only arms the transition
    /// (dawn-running, isNight, shadow alpha) and leaves the crossfade to <see cref="AreaUpdateDayNightCycle"/>;
    /// on a non-cycle area it degrades to <see cref="AreaSetAsNight"/> or <see cref="AreaSetAsDay"/>.
    /// ABI <c>(this)</c>, no return.
    /// </summary>
    [Fn("void(CNWCArea this)")]
    public const string AreaSetAsDawn = "_ZN8CNWCArea9SetAsDawnEv";
    /// <summary><c>CNWCArea::SetAsDusk()</c> @0x706640 (rva 0x7e5580) -- <see cref="AreaSetAsDawn"/>'s mirror:
    /// arms dusk-running and clears isNight. ABI <c>(this)</c>, no return.</summary>
    [Fn("void(CNWCArea this)")]
    public const string AreaSetAsDusk = "_ZN8CNWCArea9SetAsDuskEv";
    /// <summary>
    /// <c>CNWCArea::SetAsDay()</c> @0x7064a0 (rva 0x7e5390) -- the whole day palette at once: clears isNight and
    /// both transition flags, pushes the day fog/ambient/diffuse through the three virtuals, moves the sun to the
    /// day direction, sets one shadow light and the day skybox, and plays the day tile animations.
    /// ABI <c>(this)</c>, no return.
    /// </summary>
    [Fn("void(CNWCArea this)")]
    public const string AreaSetAsDay = "_ZN8CNWCArea8SetAsDayEv";
    /// <summary><c>CNWCArea::SetAsNight()</c> @0x7062f0 (rva 0x7e55f0) -- <see cref="AreaSetAsDay"/>'s mirror on
    /// the night palette; the shadow-light count comes from the client options. ABI <c>(this)</c>.</summary>
    [Fn("void(CNWCArea this)")]
    public const string AreaSetAsNight = "_ZN8CNWCArea10SetAsNightEv";
    /// <summary>
    /// <c>CNWCArea::UpdateDayNightCycle(float dt)</c> @0x706a20 (rva 0x7e90b0) -- the per-frame crossfade while
    /// a transition runs: t = module elapsed / length, clamped; lerps ambient, diffuse, fog colour and fog
    /// amount, scales diffuse and shadow alpha by |2t-1|, swaps the light direction at t = 0.5 and ends the
    /// transition at t = 1. ABI <c>(this, float)</c>, no return; its one caller is <see cref="AreaUpdate"/>.
    /// </summary>
    [Fn("void(CNWCArea this, float dt)")]
    public const string AreaUpdateDayNightCycle = "_ZN8CNWCArea19UpdateDayNightCycleEf";
    /// <summary>
    /// <c>CNWCArea::SetGlobalLightAmbient(int, Vector)</c> @0x7022d0 (rva 0x7e5b40) -- VIRTUAL (Linux vtbl+0x58,
    /// Windows +0x48), hooked at the body. Pushes the colour as <c>controlpart sun gidy_sun_amb color</c> and
    /// ignores the int. Returns 1 when the area has a scene, else 0. ABI <c>(this, int, Vector)</c> -- Linux
    /// <c>rdi, esi, xmm0+xmm1</c>, Win64 <c>rcx, edx, r8</c>.
    /// </summary>
    [Fn("int(CNWCArea this, int apply, VectorArg colour)")]
    public const string AreaSetGlobalLightAmbient = "_ZN8CNWCArea21SetGlobalLightAmbientEi6Vector";
    /// <summary>
    /// <c>CNWCArea::SetGlobalLightDiffuse(int apply, Vector)</c> @0x702510 (rva 0x7e5be0) -- VIRTUAL (Linux
    /// vtbl+0x50, Windows +0x40), hooked at the body. apply 0 hides the sun light outright; otherwise the colour
    /// goes to <c>gidy_sun_diff</c> AND to <c>AurSetTileColor(colour * 0.5)</c>. Returns 1 when the sun object
    /// exists. Same register shape as <see cref="AreaSetGlobalLightAmbient"/>.
    /// </summary>
    [Fn("int(CNWCArea this, int apply, VectorArg colour)")]
    public const string AreaSetGlobalLightDiffuse = "_ZN8CNWCArea21SetGlobalLightDiffuseEi6Vector";
    /// <summary>
    /// <c>CNWCArea::SetGlobalLightDirection(Vector dir, bool coarse)</c> @0x704000 (rva 0x7e5d10) -- moves
    /// <c>gidy_sun</c> to <c>dir * 9233.093</c> immediately, but rebuilds the static projections only once the
    /// direction has turned past 1 degree (coarse: 5 degrees) since the last rebuild. Returns 1 when the sun
    /// object exists. ABI <c>(this, Vector, bool)</c> -- Linux <c>rdi, xmm0+xmm1, esi</c>; Win64 <c>rcx, rdx, r8b</c>.
    /// </summary>
    [Fn("int(CNWCArea this, VectorArg dir, byte coarse)")]
    public const string AreaSetGlobalLightDirection = "_ZN8CNWCArea23SetGlobalLightDirectionE6Vectorb";
    /// <summary>
    /// <c>CNWCArea::SetAreaLightColor(uint slot, Vector colour, float fade)</c> @0x704140 (rva 0x7e5010) --
    /// slot 0/1 moon ambient/diffuse, 2/3 sun ambient/diffuse. fade 0 writes the live slot and pushes it when it
    /// is the live palette and no transition runs; fade &gt; 0 writes the slot's target and its timer instead.
    /// ABI <c>(this, uint, Vector, float)</c>; the only caller is <see cref="HandleServerToPlayerArea"/>.
    /// </summary>
    [Fn("void(CNWCArea this, uint slot, VectorArg colour, float fade)")]
    public const string AreaSetAreaLightColor = "_ZN8CNWCArea17SetAreaLightColorEj6Vectorf";
    /// <summary>
    /// <c>CNWCArea::SetAreaLightDirection(uint which, Vector dir, float fade)</c> @0x704350 (rva 0x7e5250) --
    /// which 0 the moon direction, 1 the sun's; same fade-0 / fade-&gt;-target split as
    /// <see cref="AreaSetAreaLightColor"/>, and an immediate one tail-calls
    /// <see cref="AreaSetGlobalLightDirection"/> with the fine threshold. ABI <c>(this, uint, Vector, float)</c>.
    /// </summary>
    [Fn("void(CNWCArea this, uint which, VectorArg dir, float fade)")]
    public const string AreaSetAreaLightDirection = "_ZN8CNWCArea21SetAreaLightDirectionEj6Vectorf";
    /// <summary>
    /// <c>CNWCArea::SetFogColors(Vector sun, Vector moon, float fade)</c> @0x704440 (rva 0x7e5a50) -- writes the
    /// day and night fog colours, each skipped when all three of its floats are -1e7 ("leave this one"). fade 0
    /// writes the live colour, fade &gt; 0 the target plus its timer; it never pushes, so the next
    /// <see cref="AreaSetFog"/> is what reaches the scene. ABI <c>(this, Vector, Vector, float)</c>.
    /// </summary>
    [Fn("void(CNWCArea this, VectorArg sun, VectorArg moon, float fade)")]
    public const string AreaSetFogColors = "_ZN8CNWCArea12SetFogColorsE6VectorS0_f";
    /// <summary>
    /// <c>CNWCArea::SetFogAmount(int amount)</c> @0x7026e0 (rva 0x7e5990) -- VIRTUAL (Linux vtbl+0x68), hooked at
    /// the body: re-pushes the area's STORED fog colour and stores the amount at
    /// <see cref="EngineLayout.AreaFogAmount"/> (and its byte copy). Returns 1 when the area has a scene.
    /// ABI <c>(this, int)</c>. The fog amount has no fade slot of its own.
    /// </summary>
    [Fn("int(CNWCArea this, int amount)")]
    public const string AreaSetFogAmount = "_ZN8CNWCArea12SetFogAmountEi";
    /// <summary>
    /// <c>CNWCArea::SetFog(int amount, Vector colour)</c> @0x702380 (rva 0x7e5850) -- VIRTUAL (Linux vtbl+0x30,
    /// Windows +0x28), hooked at the body: the one push of fog to the scene, and it sets the CLEAR COLOUR to the
    /// fog colour as well. Returns 1 when the area has a scene. ABI <c>(this, int, Vector)</c> -- Linux
    /// <c>rdi, esi, xmm0+xmm1</c>, Win64 <c>rcx, edx, r8</c>.
    /// </summary>
    [Fn("int(CNWCArea this, int amount, VectorArg colour)")]
    public const string AreaSetFog = "_ZN8CNWCArea6SetFogEi6Vector";
    /// <summary>
    /// <c>CNWCArea::Update(float dt)</c> @0x707560 (rva 0x7e7da0) -- the area's per-frame step, and the only site
    /// of the lightning flash (inline on both builds: screen fade, <c>flash0N</c> model, thunder, shadow alpha
    /// x 0.4, and its end). It also drives the light/fog fade timers and calls
    /// <see cref="AreaUpdateDayNightCycle"/>. HOT: once per frame. ABI <c>(this, float)</c>.
    /// </summary>
    [Fn("void(CNWCArea this, float dt)")]
    public const string AreaUpdate = "_ZN8CNWCArea6UpdateEf";
    // Minor -> leaf, so a consumer hooks the leaf instead of this switch (each one is a direct call):
    //   0x01 ClientArea -> CNWCArea::LoadArea (palette, directions, fog, cycle and isNight from the packet,
    //        then SetAsDay/SetAsNight, then SetTimeOfDayState(state, elapsed, force = 1))
    //   0x06 Area_ChangeDayNight -> the cycle flag forced to 1 for the call, then SetAsDawn (ReadBOOL true) or
    //        SetAsDusk, then module transition length = the packet's float and elapsed = 0
    //   0x08 -> SetFogColors   0x09 -> SetFogAmount   0x0e/0x0f/0x11/0x12 -> SetAreaLightColor slot 0/1/2/3
    //   0x10/0x13 -> SetAreaLightDirection moon/sun   0x04 -> Start/StopWeather   0x14 -> AreaSetTile
    /// <summary>
    /// <c>CNWCMessage::HandleServerToPlayerArea(uchar minor)</c> @0x7a79b0 (rva 0x76d910) -- the area message's
    /// whole switch; the minor-to-leaf map is in the comment above. Both the ClientArea reload (0x01) and the
    /// day/night flip (0x06) are INLINE here, so this is the only hook point for either edge.
    /// ABI <c>(this, uchar)</c>, returns int (1 = handled).
    /// </summary>
    [Fn("int(IntPtr msg, byte minor)")]
    public const string HandleServerToPlayerArea = "_ZN11CNWCMessage24HandleServerToPlayerAreaEh";
    /// <summary>Global <c>shadowalpha</c> @0x18aa17c (float) -- the shadow tint the day/night machine owns: area
    /// shadow opacity / 100, scaled to 0 across a transition's midpoint and to 40% during a lightning flash.</summary>
    public const string ShadowAlpha = "shadowalpha";
    /// <summary>Global <c>g_GrassInfo</c> @0x19acc90 -- <c>List&lt;CAurGrassInfo&gt;</c>: element pointer at
    /// +0, count at +8. One 0x54-byte record per grass material (name, density, height, diffuse, ambient,
    /// four atlas probabilities). Filled from the tileset's <c>.set</c> and from per-area / server
    /// overrides.</summary>
    public const string GrassInfo = "g_GrassInfo";
    /// <summary>Scene::m_fGrassFarRenderDistance @0x18aa1b4 -- the SQUARED far radius, and the player's own
    /// "Grass Far Render Distance" option (clamped to [900, 30000], i.e. 30..173 world units). The owned
    /// pass dithers to zero exactly at it, so the player's knob still means what it says.</summary>
    public const string GrassFarDistance = "_ZN5Scene25m_fGrassFarRenderDistanceE";
    /// <summary>CAurTriangleBin::m_fNearRadiusSquared @0x18aa3b0 -- squared radius inside which vanilla grass
    /// is at full alpha (225 = 15 units). The owned pass reuses it as the near edge of the dither ramp.</summary>
    public const string GrassNearRadius = "_ZN15CAurTriangleBin20m_fNearRadiusSquaredE";
    /// <summary>GLRender::m_lightAreaDiffuse / m_lightAreaAmbient / m_lightAreaDiffuseDirection @0x19af5f0 / 0x19af600
    /// / 0x19af5e0 -- the three area-light uniforms as the ENGINE holds them. The two setters store their argument
    /// unmodified (no scale) and <c>GLRender::SetUniforms</c> uploads them. Alloy re-derives the values off the
    /// PartLight instead; these are what that derivation is checked against.</summary>
    public const string LightAreaDiffuse = "_ZN8GLRender18m_lightAreaDiffuseE";
    public const string LightAreaAmbient = "_ZN8GLRender18m_lightAreaAmbientE";
    public const string LightAreaDiffuseDir = "_ZN8GLRender27m_lightAreaDiffuseDirectionE";

    /// <summary>Scene::m_bGrassIsEnabled @0x19ab970 -- the player's "Grass Mode" option, and the flag
    /// <c>DoBinBucket</c> gates its whole body on. The owned pass honours it: grass off means the owned
    /// draw does nothing AND does not suppress, so the option keeps meaning what it says.</summary>
    public const string GrassEnabled = "_ZN5Scene17m_bGrassIsEnabledE";
    /// <summary><c>Scene::GetWindVector(Vector const&amp;, float)</c> @0x460c60 -- the AREA's wind at a world position:
    /// it forwards to <c>WindManager::GetGlobalWind</c> @0x490ab0 (<c>base * noiseBlend + pointSources</c>). Reading
    /// <c>WindManager+0x20</c> is not equivalent -- only <c>setglobalwind</c> writes it, so in play all wind is point
    /// sources. Returns a <c>Vector</c> BY VALUE, no sret on SysV but a buffer on Win64: <see cref="CX.Alloy.AurXform"/>.</summary>
    public const string SceneGetWindVector = "_ZN5Scene13GetWindVectorERK6Vectorf";
    /// <summary><c>int Scene::HitCheck(Vector from, Vector to, Vector* hit, CHitInfo* info)</c> @0x462960 -- the
    /// engine's own segment test, tile BSP parts first then every gob (<c>info+0</c> == 0), nearest hit wins; the
    /// camera's pull-in is built on it. The <c>Vector</c>s are BY VALUE and the return is <c>int</c>, so no sret:
    /// SysV puts each in an xmm pair, Win64 hands a pointer to a copy -- one blittable struct lowers to both.</summary>
    [Fn("int(Scene this, VectorArg from, VectorArg to, Vec3* hit, CHitInfo info)")]
    public const string SceneHitCheck = "_ZN5Scene8HitCheckE6VectorS0_PS0_P8CHitInfo";
    /// <summary><c>CHitInfo::Reset(int mode, long mask, int box)</c> @0x45fa90 -- (re)initialises a hit
    /// record, unlinking the SafePointer a previous hit left in it.</summary>
    [Fn("void(CHitInfo this, int mode, long flags, int box)")]
    public const string HitInfoReset = "_ZN8CHitInfo5ResetEili";
    /// <summary>Material::HasBumpyShinyMap -- bumpy-shiny parts take RenderBumpyShiny; excluded.</summary>
    [Fn("byte(IntPtr mat)")]
    public const string MatHasBumpyShinyMap = "_ZN8Material16HasBumpyShinyMapEv";
    /// <summary><c>SharedMaterial::ParseField(char const*)</c> @0x4c6760 -- one <c>.mtr</c> line. The
    /// engine's chain ends at <c>texture10</c>; the hook keeps <c>texture11+</c> in a side table.</summary>
    [Fn("void(IntPtr shared, byte* line)")]
    public const string SharedMaterialParseField = "_ZN14SharedMaterial10ParseFieldEPKc";
    /// <summary><c>SharedMaterial::Init(char const*)</c> @0x4c6ff0 -- after the parse, where the
    /// engine loads its own slots (<c>LoadTextureArray</c>, which MSVC inlines here -- hence Init, not it).</summary>
    [Fn("void(IntPtr shared, byte* line)")]
    public const string SharedMaterialInit = "_ZN14SharedMaterial4InitEPKc";
    /// <summary><c>SharedMaterial::~SharedMaterial()</c> @0x4c5260 (D1 = D2), the side table's death
    /// notice. Called from <c>RemoveRef</c> (last Material gone) and <c>RefreshSharedMaterial</c>.</summary>
    [Fn("IntPtr(IntPtr shared, uint flags)")]
    public const string SharedMaterialDtor = "_ZN14SharedMaterialD2Ev";
    /// <summary><c>LoadTexture(char const*)</c> @0x4c50f0 -- <c>AurTextureGetReference</c> (an ADDREF'd
    /// reference, unlike <see cref="AurTextureGet"/>), or the NULL texture for an empty/"NULL" name.</summary>
    [Fn("IntPtr(byte* resref)")]
    public const string LoadTexture = "_Z11LoadTexturePKc";
    /// <summary><c>AurTextureRelease(CAurTexture*)</c> @0x486010 -- the release the destructor pairs
    /// with <see cref="LoadTexture"/>.</summary>
    [Fn("void(IntPtr tex)")]
    public const string AurTextureRelease = "_Z17AurTextureReleaseP11CAurTexture";
    /// <summary><c>Gob::SetScene(Scene*)</c> @0x43e020 -- the SOLE writer of <c>sceneseq</c>, the engine's
    /// global scene-membership epoch (the only other reference to that global is <c>ManageSceneBSP</c>'s read). It
    /// bumps only when <c>gob+0x88</c> actually changes and has the gob and BOTH scenes in hand, which lets
    /// <see cref="CX.Alloy.SceneWalk"/> answer a membership change with one gob's tree, not the whole area's.</summary>
    [Fn("void(IntPtr gob, IntPtr scene)")]
    public const string GobSetScene = "_ZN3Gob8SetSceneEP5Scene";
    /// <summary>VertexDataObject::Repack() @0x45c270 -- compacts tombstoned items (RemoveItem only zeroes
    /// sizes), MOVING the surviving items' indices and offsets. Triggered by AddItem on fragmentation, so
    /// streaming fires it mid-play; every batch member of that VDO must recapture its item.</summary>
    [Fn("void(VertexDataObject this)")]
    public const string VdoRepack = "_ZN16VertexDataObject6RepackEv";
    /// <summary><c>GLRender::GetVertexBufferMaxElementVertices</c> @0x4cb730 / <c>...Indices</c> @0x4cb700:
    /// <c>glGetIntegerv(GL_MAX_ELEMENTS_VERTICES / _INDICES)</c>, cached. <c>GetVertexDataObjectTokenByAttributes</c>
    /// @0x45bdc0 reuses a shared VDO only while its totals stay under them, so the driver's answer IS the shared
    /// pool's capacity: NVIDIA answers 1048576, every Mesa driver 3000, which fragments an area into hundreds of VDOs.</summary>
    [Fn("int()")]
    public const string GlMaxElementVertices = "_ZN8GLRender33GetVertexBufferMaxElementVerticesEv";
    [Fn("int()")]
    public const string GlMaxElementIndices = "_ZN8GLRender32GetVertexBufferMaxElementIndicesEv";
    /// <summary>GLRender::SetVertexDataObject(VertexDataObject*) @0x4cff30 -- binds (lazily creating) the
    /// VDO's VAO + element buffer and updates the engine's current-VDO cache. The owned caster path (ADR 0008)
    /// binds engine geometry through this so the cache never desyncs; null unbinds to the default VAO.</summary>
    [Fn("void(IntPtr vdo)")]
    public const string GlSetVertexDataObject = "_ZN8GLRender19SetVertexDataObjectEP16VertexDataObject";
    /// <summary>primTypeTranslationTable @0x12f50e0 (R) -- AuroraPrimitiveTypes -> GLenum table indexed by
    /// the prim id RenderVertexData receives.</summary>
    public const string PrimTypeTranslationTable = "primTypeTranslationTable";
    /// <summary>GLRender::m_shaderExposedRuntimeData @0x19e1ea0 -- the struct <c>GLRender::SetUniforms</c> @0x4ccbf0
    /// uploads the "what is the world doing" uniforms out of: <c>worldtimerTimeOfDay</c> int at +0x18,
    /// <c>areaGlobalWind</c> vec3 at +0x28, <c>areaFlags</c> int at +0x3c, <c>playerPosition</c> vec3 at +0x4c,
    /// <c>cameraPosition</c> vec3 at +0x64 -- the SCENE's camera, set once per frame, not the last pass's.</summary>
    public const string GlShaderRuntimeData = "_ZN8GLRender26m_shaderExposedRuntimeDataE";
    /// <summary>GLRender::m_globalShaderConstantsf @0x19af8a0 -- the float side of the engine's global shader
    /// constants. [21] and [22] are the two keyhole diameters, unordered in storage: SetUniforms uploads the MIN as
    /// <c>keyholeDiameterMin</c> and the MAX as <c>keyholeDiameterMax</c>. [23] is <c>keyholeMinZOffset</c>, the
    /// current <c>inc_keyhole.shd</c>'s floor offset.</summary>
    public const string GlGlobalShaderConstantsF = "_ZN8GLRender24m_globalShaderConstantsfE";
    /// <summary>GLRender::m_globalShaderConstantsi @0x19af6e0 (B) -- the INTEGER side of the same table.
    /// [27] is <c>targetShape</c>, [32] <c>targetShapeOriginOnSelf</c>, [35] <c>targetObjectType</c>; the
    /// pairing is <c>SetUniforms</c> @0x4ccbf0 (slot 0x1eb0 &lt;- +0x6c, 0x1ec4 &lt;- +0x80, 0x1ee0 &lt;- +0x8c)
    /// against <c>ConnectShaderData</c>'s names, not the ADR. Read, never written.</summary>
    public const string GlGlobalShaderConstantsI = "_ZN8GLRender24m_globalShaderConstantsiE";
    /// <summary>GLRender::m_globalShaderConstantsv @0x19af890 (B) -- ONE Vector entry, and [0] is
    /// <c>targetWorldCoords</c>, the ground point under the mouse (SetUniforms slot 0x1ee4). There is no
    /// [1]: the array is 16 bytes wide.</summary>
    public const string GlGlobalShaderConstantsV = "_ZN8GLRender24m_globalShaderConstantsvE";
    /// <summary>GLRender::m_globalShaderConstantsv4 @0x19af780 (B) -- 17 Vector4 entries. [0..15] are the
    /// scriptable vec4s and [16] is <c>targetShapeColour</c> (SetUniforms slot 0x1edc &lt;- +0x100).</summary>
    public const string GlGlobalShaderConstantsV4 = "_ZN8GLRender25m_globalShaderConstantsv4E";
    /// <summary>Global <c>g_nEnableBumpyWater</c> @0x19ace10 (B) -- the int
    /// <c>Scene::AddPartsTreeToDrawBuckets</c> @0x460880 ANDs with <c>Material::HasBumpyShinyMap</c> before
    /// routing a part to draw bucket 6. Data symbol; read, never write.</summary>
    public const string EnableBumpyWater = "g_nEnableBumpyWater";

    /// <summary>Global shader param scalar getter -- param 0x12 is the light-radius multiplier
    /// GetLightAdjustedRadius applies (adjR = range * intensity * overbright * this).</summary>
    [Fn("float(uint param)")]
    public const string RiGetGlobalShaderParamf = "_ZN15RenderInterface21GetGlobalShaderParamfEN6Aurora23AurGlobalShaderParamf_tE";
    /// <summary>Global shader param INTEGER getter -- param 0 is the gamma pipeline, the engine's own gate on the
    /// colour-space round trip: it becomes <c>#define GAMMA_CORRECTION %d</c> in every shader preamble, and
    /// <c>ApplyColorSpace</c>/<c>RevertColorSpace</c> in inc_common.shd are identity when it is 0. Alloy's resolve
    /// reads it, so its one encode is gated on the same value.</summary>
    [Fn("int(uint param)")]
    public const string RiGetGlobalShaderParami = "_ZN15RenderInterface21GetGlobalShaderParamiEN6Aurora23AurGlobalShaderParami_tE";
    /// <summary><c>enableFBeffects</c> @0x18aa34c, the engine's console gate on the whole
    /// framebuffer-effect walk -- <c>Camera::DoFrameBufferEffects</c> @0x4a8eb0 returns at once when it is 0.
    /// A plain int global (data symbol, not a function); Alloy's post stack honours it the same way.</summary>
    public const string EnableFBEffects = "enableFBeffects";
    /// <summary><c>Camera::m_nFramebufferEffectsEnabled</c>: the FB-effect enable bits (Camera::SetFBEffectEnabled
    /// @0x5a6500); bit 0 = SSAO, what settings.tml <c>graphics.fbo.ssao.enabled</c> toggles.</summary>
    public const string FbEffectsMask = "_ZN6Camera28m_nFramebufferEffectsEnabledE";
    /// <summary>The three Toon video sliders, as the plain float globals the options write and
    /// <c>Camera::SetFrameBufferParameters</c> @0x4a6d10 publishes as global float params 0x0c/0x0d/0x0e (settings.tml
    /// <c>graphics.fbo.toon.*</c>; 0.02 / 1.00 / 0.80 stock). Read directly rather than through the params: the
    /// publish sits in the frame walk Alloy replaced.</summary>
    public const string ToonDepthEdge = "toon_depth_edge_threshold";
    /// <summary>See <see cref="ToonDepthEdge"/>: the colour-edge threshold, global float param 0x0d.</summary>
    public const string ToonColorEdge = "toon_color_edge_threshold";
    /// <summary>See <see cref="ToonDepthEdge"/>: the edge hardness, global float param 0x0e. Zero is the
    /// stock stage's own off switch.</summary>
    public const string ToonEdgeHardness = "toon_edge_hardness";
    /// <summary>The <c>ssao_intensity</c> config float (settings.tml, 0.5 stock). Read directly: the engine
    /// only copies it into global float param 1 inside Camera::InitializeFrameBufferResources, which lives in
    /// the Scene::RenderSinglePass loop Alloy replaced, so under Alloy that param stays 0.</summary>
    public const string SsaoIntensity = "ssao_intensity";

    // ---- the deleted shadow-map caster re-walk and its four symbols --
    //      ManageSceneBSP, AddPartToMeshBuckets, BSPTraverse (sphere) and CExoArrayList<Gob*>::Add. All of it
    //      existed to push camera-culled casters through the engine's draw buckets so the capture could see
    //      them; SceneWalk enumerates the area's containers directly, and nothing reads those buckets as a
    //      caster source. The two symbols the re-walk shared with live code stay below. ----
    /// <summary>PartTriMesh::GetIsOpaque() @0x43cee0 -- true if the part is opaque. ABI:
    /// <c>(PartTriMesh* /*rdi*/) -> bool</c>.</summary>
    [Fn("byte(PartTriMesh this)")]
    public const string PartGetIsOpaque = "_ZN11PartTriMesh11GetIsOpaqueEv";

    // ---- camera-follow anchor: the real, camera-INDEPENDENT PC position, independent of the vanilla
    //      shadow path. Ghidra-verified; Linux-only (skip on Windows). ----
    /// <summary>Global <c>CurrentCamera</c> @0x19acbb0 -- the symbol's 8 bytes hold a live <c>CAurCamera*</c> (or 0),
    /// and the camera's orientation QUATERNION sits at <c>*CurrentCamera + 0xbc</c> stored (w, x, y, z), which is what
    /// <c>PartEmitter::RenderEmitter</c> builds every billboard basis out of. The anchor to use: the Scene "shadow
    /// gob" at Scene+0x58 reads NULL whenever the vanilla shadow path is off.</summary>
    public const string CurrentCamera = "CurrentCamera";

    /// <summary><c>CAurBehaviorCameraFollow::Control(float dt)</c> @0x4a2290 -- the camera solve. Integrates
    /// yaw/pitch/dist, lerps the focus and writes the pose (Camera+0xb0/+0xbc) through the owner Gob's vtable;
    /// every engine reader, Alloy included, is downstream of those two fields. <c>this</c> = the behavior; the
    /// owner at +0x18 is <c>Camera+8</c>. Returns int. Chained by CameraService (post-adjusts the answer).</summary>
    [Fn("int(CAurBehaviorCameraFollow this, float dt)")]
    public const string CameraFollowControl = "_ZN24CAurBehaviorCameraFollow7ControlEf";

    /// <summary><c>CAurBehaviorCameraFollow::CAurBehaviorCameraFollow(CAurObject* owner, CAurObject* target)</c>
    /// @0x5a33f0 -- the constructor <c>Camera::SetFollow</c> @0x5aa500 runs on <c>operator_new(0x90)</c>, with the
    /// camera's OWN <c>CAurObject</c> sub-object (<c>Camera+8</c>) as the owner. ADR 0028: the seam runs the
    /// constructor the GAME would have run rather than inventing a stand-in behavior.</summary>
    [Fn("void(nint self, nint owner, nint target)")]
    public const string CameraFollowCtor = "_ZN24CAurBehaviorCameraFollowC2EP10CAurObjectS1_";

    /// <summary><c>CNWCModule::TurnCamera(float deg, int impulse)</c> @0x7d8960 / <c>TiltCamera</c> @0x7d88a0 -- the
    /// engine's own orbit input. impulse=1 adds to the behavior's one-shot yaw/pitch impulse (+0x88/+0x8c),
    /// consumed by the next Control; the flag byte (+0x2bc bit 0x10 / 0x20) refuses a server-disabled axis and the
    /// dialog "user turned" bookkeeping (+0x134, +0x280) is kept. Middle-drag calls exactly these.</summary>
    [Fn("void(CNWCModule this, float deg, int impulse)")]
    public const string TurnCamera = "_ZN10CNWCModule10TurnCameraEfi";
    /// <inheritdoc cref="TurnCamera"/>
    [Fn("void(CNWCModule this, float deg, int impulse)")]
    public const string TiltCamera = "_ZN10CNWCModule10TiltCameraEfi";
    /// <summary><c>CNWCModule::SetDialogCamera(uchar state, uint speaker)</c> @0x7da240 (Windows rva 0x7cfa90) --
    /// enters (state=1), exits (state=2), or clears (state=0) the engine's dialog framing camera
    /// (<see cref="EngineLayout.ModuleDialogCamera"/>). Hooked by MouseLook so Action Camera stays in player control
    /// instead of snapping into dialogue camera mode.</summary>
    [Fn("void(CNWCModule this, byte state, uint speaker)")]
    public const string SetDialogCamera = "_ZN10CNWCModule15SetDialogCameraEhj";
    /// <summary><c>CClientExoAppInternal::UpdateDriveMode()</c> @0x65f780 -- the per-frame drive step: the key
    /// booleans at +0x1b8.. and the "input changed" latch at +0x1b0, the wire heading off the player creature's
    /// orientation (<c>round(atan2 * 10)</c>), <c>DriveControl</c> on the latch or the 500 ms keep-alive, then the
    /// local snap and prediction. Pre-hooked: CameraDriveService writes the orientation and key set first.</summary>
    [Fn("void(CClientExoAppInternal this)")]
    public const string UpdateDriveMode = "_ZN21CClientExoAppInternal15UpdateDriveModeEv";
    /// <summary><c>CNWCCreature::WalkUpdateLocation()</c> @0x725830 -- the per-frame walk step: picks the rate off
    /// the animation, steps the desired position (<see cref="EngineLayout.CreatureDesiredPos"/>) along the waypoints and
    /// moves the model to it, testing no walkmesh and no door. <c>(this) -> int</c>, always 1. Pre-hooked by
    /// StepGuardService for the player creature.</summary>
    [Fn("int(CNWCCreature this)")]
    public const string WalkUpdateLocation = "_ZN12CNWCCreature18WalkUpdateLocationEv";
    /// <summary><c>CNWCArea::TestDirectLine(CNWCCreature*, Vector from, Vector to, float, float, int)</c> @0x703850 --
    /// the engine's own door-aware swept walkability test (tile meshes, placeable walkmeshes, then every door's DWK
    /// with closed and mid-animation doors solid), 1 = clear. The two floats are the pair at
    /// <see cref="EngineLayout.PathfindSpaceArgs"/>; both Vectors by value, so SysV xmm pairs and Win64 pointers.</summary>
    [Fn("int(CNWCArea this, CNWCCreature creature, VectorArg from, VectorArg to, float space, float height, int checkCreatures)")]
    public const string TestDirectLine = "_ZN8CNWCArea14TestDirectLineEP12CNWCCreature6VectorS2_ffi";
    /// <summary><c>CNWArea::NoNonWalkPolysInDoors(float x1, y1, x2, y2, zMin, zMax, radius, uint callerOid, uint&amp; blockingOid, int checkOpen, CExoArrayList&lt;CGameObject*&gt;* exclude, int transparent)</c>
    /// @0x734a70 (Windows name-exported @rva 0x298700) -- the door-only leg of <see cref="TestDirectLine"/> (<c>CNWCArea</c>
    /// inherits <c>CNWArea</c> at offset 0 on both builds). Returns 1 = clear of closed/closing doors, 0 = blocked;
    /// zero heap allocation when <c>transparent == 0</c>.</summary>
    [Fn("int(CNWCArea this, float x1, float y1, float x2, float y2, float zMin, float zMax, float radius, uint callerOid, uint* blockingOid, int checkOpen, IntPtr excludeList, int transparent)")]
    public const string AreaNoNonWalkPolysInDoors = "_ZN7CNWArea21NoNonWalkPolysInDoorsEfffffffjRjiP13CExoArrayListIP11CGameObjectEi";
    /// <summary><c>CNWCCreature::SetWayPoints(ushort count, Vector* points)</c> @0x81ff30 (Windows rva 0x80b0d0) --
    /// replaces or frees the client walk waypoint array and resets <see cref="EngineLayout.CreatureWaypointCursor"/>.
    /// Guard with <c>waypointCount != 0</c> before calling <c>(0, null)</c>.</summary>
    [Fn("void(CNWCCreature this, ushort count, IntPtr points)")]
    public const string CreatureSetWayPoints = "_ZN12CNWCCreature12SetWayPointsEtP6Vector";
    /// <summary><c>CNWCObject::SetAnimation(ushort anim)</c> @0x8e4bc0 (Windows rva 0x764300) -- switches the object's
    /// active animation and plays it on its anim base. Called at the tail of <c>WalkUpdateLocation</c> when a walk ends.</summary>
    [Fn("int(CNWCObject this, ushort anim)")]
    public const string ObjSetAnimation = "_ZN10CNWCObject12SetAnimationEt";
    /// <summary><c>CNWCMessage::HandleServerToPlayerCreatureUpdate_Update(uint objectId, uint flags)</c> @0x8a1550
    /// (Windows rva 0x781e80) -- applies server creature position, animation, waypoint, and driving updates. Chained by
    /// <c>StepGuardRustService</c> to clear stale <see cref="EngineLayout.CreatureDriving"/> when no drive key is held.</summary>
    [Fn("int(IntPtr msg, uint objectId, uint flags)")]
    public const string HandleServerToPlayerCreatureUpdate_Update = "_ZN11CNWCMessage41HandleServerToPlayerCreatureUpdate_UpdateEjj";
    /// <summary><c>CNWCObject::FadeObject()</c> @0x7e7720 (Windows rva 0x762e40) -- steps object fade alpha, detaches the
    /// gob when fade-out lands with <see cref="EngineLayout.ObjFadeExpire"/> set, and returns non-zero once
    /// <see cref="EngineLayout.ObjFadeHoldMs"/> expires. Chained to unload retired invisible placeable walkmeshes.</summary>
    [Fn("int(CNWCObject this)")]
    public const string ObjFadeObject = "_ZN10CNWCObject10FadeObjectEv";
    /// <summary><c>CNWCPlaceable::UpdateWalkMesh()</c> @0x7ea4f0 (Windows rva 0x871fb0) -- registers or refreshes the
    /// placeable's <c>.pwk</c> in <c>CNWArea</c> and stores its slot at <see cref="EngineLayout.PlaceableStaticObjectIndex"/>.</summary>
    [Fn("void(CNWCPlaceable this)")]
    public const string PlaceableUpdateWalkMesh = "_ZN13CNWCPlaceable14UpdateWalkMeshEv";
    /// <summary><c>CNWArea::RemoveStaticObject(int index)</c> @0x635c60 (Windows name-exported @rva 0x298b70) --
    /// removes a placeable walkmesh slot from <c>CNWArea</c> (inlined body of <c>CNWCPlaceable::UnloadWalkMesh</c> on Windows).</summary>
    [Fn("void(CNWCArea this, int index)")]
    public const string AreaRemoveStaticObject = "_ZN7CNWArea18RemoveStaticObjectEi";
    /// <summary><c>CClientAIMaster::NoCreaturesOnLine(float x1, float y1, float x2, float y2, uint excludeOid, float radius)</c>
    /// @0x9918a0 (Windows rva 0x767740) -- tests <c>CClientAIList</c> creatures against a walk segment (1 = clear, 0 = blocked).
    /// Chained to ignore retired faded-out creature ghosts during their 45 s client expiry window.</summary>
    [Fn("int(CClientAIMaster this, float x1, float y1, float x2, float y2, uint excludeOid, float radius)")]
    public const string AiMasterNoCreaturesOnLine = "_ZN15CClientAIMaster17NoCreaturesOnLineEffffjf";
    /// <summary><c>CNWCArea::ClearLineOfSightOneWay(Vector from, Vector to, Vector* hit)</c> @0x704620 -- the area's
    /// walkmesh sight test, objects never blocking it: 1 = clear, 0 = blocked with the blocking point written to the
    /// non-null <c>hit</c>. A point off every tile reads clear. Interact's sight test, raised 1m as the server's
    /// <c>CNWSArea::CountVisibleToPlayers</c> raises its own.</summary>
    [Fn("int(CNWCArea this, VectorArg from, VectorArg to, Vec3* hit)")]
    public const string ClearLineOfSightOneWay = "_ZN8CNWCArea22ClearLineOfSightOneWayE6VectorS0_PS0_";
    /// <summary>SDL2 relative mouse mode: hides the cursor and streams deltas. Mouse-look's capture on Windows, where
    /// SDL runs it on raw input.</summary>
    [Fn("int(int enabled)")]
    public const string SdlSetRelativeMouseMode = "SDL_SetRelativeMouseMode";
    /// <inheritdoc cref="SdlSetRelativeMouseMode"/>
    [Fn("void(IntPtr window, int x, int y)")]
    public const string SdlWarpMouseInWindow = "SDL_WarpMouseInWindow";
    /// <summary>SDL2 <c>SDL_ShowCursor(toggle)</c>: 0 hides, 1 shows, -1 asks. Mouse-look hides the cursor itself on
    /// Linux, where it measures the pointer instead of using SDL's warp-emulated relative mode.</summary>
    [Fn("int(int toggle)")]
    public const string SdlShowCursor = "SDL_ShowCursor";
    /// <summary>SDL2 <c>SDL_SetWindowGrab(window, grabbed)</c>: confines the pointer to the window while a look on
    /// Linux holds it, as relative mode's own grab did.</summary>
    [Fn("void(IntPtr window, int grabbed)")]
    public const string SdlSetWindowGrab = "SDL_SetWindowGrab";
    /// <inheritdoc cref="SdlSetWindowGrab"/>
    [Fn("int(IntPtr window)")]
    public const string SdlGetWindowGrab = "SDL_GetWindowGrab";
    /// <summary><c>CGuiInGame::ToggleOff()</c> @0x66dda0 / <c>UnToggleOff()</c> @0x66e930 -- the engine's own
    /// hide/show of the whole in-game GUI (every panel, quick chat, the NUI scope), the pair the server's
    /// Cutscene_HideGui message (major 0x33 minor 7) and <c>SetCutsceneMode</c> call. Photo mode
    /// hides the UI through exactly these; <c>this</c> = <c>CClientExoAppInternal+0x90</c>.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string GuiInGameToggleOff = "_ZN10CGuiInGame9ToggleOffEv";
    /// <inheritdoc cref="GuiInGameToggleOff"/>
    [Fn("void(CGuiInGame this)")]
    public const string GuiInGameUnToggleOff = "_ZN10CGuiInGame11UnToggleOffEv";

    /// <summary><c>CNWCCreature::UpdateLookAt()</c> @0x726f00 -- the engine's per-frame head-track target chooser, one
    /// call per creature from <c>AIUpdate</c> @0x730ad0. It rejects anything past 110 deg off the facing, and with the
    /// mode word at +0x39c failing <c>&amp; 3 == 3</c> calls <c>LookAt(INVALIDOBJID, 0)</c>, tearing the animation
    /// down. Windows rva 0x80fa60, where that mode word is +0x37c (the class's -0x20 shift).</summary>
    [Fn("void(CNWCCreature this)")]
    public const string UpdateLookAt = "_ZN12CNWCCreature12UpdateLookAtEv";
    /// <summary><c>CNWCCreature::PlayFootstep()</c> @0x72ff90 (Windows rva 0x8057c0) -- one footstep: the surface
    /// material under the creature picks the sound (footstepsounds.2da by FootstepType) and the water visual, played
    /// as a 3D one-shot at its position. Reached from the model's <c>snd_Footstep</c> animation event, from
    /// <c>AnimationUpdate</c> for fire-and-forget 0x18-0x1b, and from <c>AIUpdate</c>'s random idle shuffle.</summary>
    [Fn("void(CNWCCreature this)")]
    public const string PlayFootstep = "_ZN12CNWCCreature12PlayFootstepEv";
    /// <summary><c>Gob::BeginLookAtAnimate(CAurObject* target, char const* targetNode, char const* myNode, float arcH,
    /// float arcV, float blend, float maxDist)</c> @0x49d5b0 -- finds both nodes (returning silently if either misses),
    /// destroys any existing <c>LookAtAnimation</c> at Gob+0x1b0 and builds a fresh one plus its AnimRun. Virtual (Gob
    /// slot +0x250 / Windows +0x248) with one implementation, so it is called by symbol; nothing crosses by value.</summary>
    [Fn("void(Gob this, IntPtr target, byte* targetNode, byte* myNode, float arcH, float arcV, float blend, float maxDist)")]
    public const string BeginLookAtAnimate = "_ZN3Gob18BeginLookAtAnimateEP10CAurObjectPKcS3_ffff";
    /// <summary><c>LookAtAnimation::Control()</c> @0x4973c0 -- one head-aim step, driven by <c>Gob::Animate</c>
    /// @0x49d8c0 through the vtable. It deactivates past the max distance, else writes the clamped look-at quaternion
    /// into the synthetic animation's second keyframe (<c>*(float**)(this+0x58)</c>, x/y/z/w) and the head's current
    /// local rotation into the first (+0x60), so every frame is a fresh 0.25 s ease. Chained, aim overwritten after.</summary>
    [Fn("void(LookAtAnimation this)")]
    public const string LookAtControl = "_ZN15LookAtAnimation7ControlEv";
    /// <summary><c>Gob::Animate(float dt)</c> @0x49d8c0 -- one gob's whole animation step, called for every gob in the
    /// scene every frame by <c>Scene::Animate</c>. It advances the AnimRun list at <c>Gob+0xe0</c> and writes every
    /// part's local pos/rot; nothing composes world transforms here, so a local written after it reaches every draw.
    /// Chained. ABI <c>(Gob* /*rdi*/, float dt /*xmm0*/)</c>.</summary>
    [Fn("void(Gob gob, float dt)")]
    public const string GobAnimate = "_ZN3Gob7AnimateEf";
    /// <summary><c>AnimateHierarchy(Part*, MdlNode*, float from, float to, float weight)</c> @0x499990 -- one AnimRun
    /// applied to a part and, by self-call, to each child. <c>Gob::Animate</c> passes the run's times and its crossfade
    /// weight (raised by dt / fade time to 1, a fading run lowered to 0), which every controller blends by. Chained.
    /// ABI Itanium <c>(rdi, rsi, xmm0, xmm1, xmm2)</c>, Win64 <c>(rcx, rdx, xmm2, xmm3, [rsp+0x28])</c> -- weight on the stack.</summary>
    [Fn("void(IntPtr part, IntPtr node, float from, float to, float weight)")]
    public const string AnimateHierarchy = "_Z16AnimateHierarchyP4PartP7MdlNodefff";
    /// <summary><c>NewController::GetQuaternionValue(float t, MdlNode*, Quaternion&amp;)</c> @0x498640 -- a rotation
    /// track's value at animation time <c>t</c>: the bracketing keys slerped, the end key held past either end, and 0
    /// (nothing written) unless the track is 4 wide. The out value is w-first (<see cref="CX.Engine.Quat"/>); the
    /// return is int in eax on both builds (the MSVC name says <c>H</c>).</summary>
    [Fn("int(NewController self, float t, IntPtr node, Quat* rot)")]
    public const string CtrlGetQuaternion = "_ZN13NewController18GetQuaternionValueEfP7MdlNodeR10Quaternion";
    /// <summary><c>NewController::GetVectorValue(float t, MdlNode*, Vector&amp;)</c> @0x498620 -- a vector
    /// track's value (a position, or a colour), linear or Bezier; a position track (id <see cref="EngineLayout.PartPos"/>)
    /// comes out times <see cref="PositionScaleFactor"/>. Same callers and return as <see cref="CtrlGetQuaternion"/>.</summary>
    [Fn("int(NewController self, float t, IntPtr node, System.Numerics.Vector3* v)")]
    public const string CtrlGetVector = "_ZN13NewController14GetVectorValueEfP7MdlNodeR6Vector";
    /// <summary>The float <c>GetVectorValue</c> multiplies a position track by (both builds). Data symbol; read only.</summary>
    public const string PositionScaleFactor = "position_scale_factor";

    // ---- the owned animation runtime ----
    // Every symbol in this block is NAME-EXPORTED by nwmain.exe, so the block carries no RVA row.

    /// <summary><c>CNWCAnimBase::GetAnimationName(ushort)</c> @0x9ccd80 -- a creature's anim id to its animation name
    /// (vtable +0x60), then <c>GetAnimationReplace</c>; <c>SetAnimation</c>, <c>GetAnimationLength</c> and
    /// <c>GetAnimationTime</c> all resolve through it, so an id swapped here swaps the length and pacing too. Returns a
    /// <c>CExoString</c> BY VALUE: Itanium <c>(sret, this, id)</c>, Win64 <c>(this, sret, id)</c>; hooked by hand.</summary>
    public const string AnimGetName = "_ZN12CNWCAnimBase16GetAnimationNameEt";

    /// <summary><c>CNWCCreature::SpawnHitVisuals(uchar flag, CNWCCombatAttackData*, Vector, CExoString)</c> -- the one
    /// funnel a landed melee swing and a projectile impact both call on the TARGET with flag 1; a parry calls it on the
    /// attacker with flag 0. Chained cold by the pose layer's hit reactions. ABI <c>(this /*rdi*/, flag /*esi*/, ad
    /// /*rdx*/, Vector /*xmm0 = (x,y), xmm1 = z*/, CExoString* /*rcx*/)</c>; Win64 passes both aggregates as pointers.</summary>
    [Fn("void(CNWCCreature this, byte flag, IntPtr attackData, VectorArg push, IntPtr text)")]
    public const string SpawnHitVisuals = "_ZN12CNWCCreature15SpawnHitVisualsEhP20CNWCCombatAttackData6Vector10CExoString";

    // Aurora texture manager: get a portrait as an engine-resident GL texture. AurTextureGet(name,
    // NULL, NULL, NULL, 0, false) loads/caches a CAurTexture*; AurTextureGetTID(tex) returns its GL
    // texture id (0 until the engine's RefreshTextures pass uploads it). Chat portraits bind it
    // directly -- no decode, no upload. See ConvertPortrait for the H/L/M/S/T size suffixes.
    // AlloyEnvMap's per-frame env-map lookup is this same call. It returns a BORROWED pointer and
    // takes no reference (AurTextureGetReference @0x48e480 is this plus a second call that passes the result
    // back in argument 2), which is the whole reason the env map keeps the resref and re-fetches every world
    // frame rather than holding a pointer -- the engine frees AND RELOADS its textures on an area transition
    // (agent memory aurtexture-lifetime), and a reference taken over that cannot be released safely.
    [Fn("IntPtr(byte* name, IntPtr tex, byte* plt, int* scheme, int count, byte byName)")]
    public const string AurTextureGet    = "_Z13AurTextureGetPKcP11CAurTextureS0_Piib";
    [Fn("int(IntPtr tex)")]
    public const string AurTextureGetTID = "_Z16AurTextureGetTIDP11CAurTexture";
    /// <summary>The two texture vtables, which is the whole of "is this pointer still a texture" -- see
    /// <see cref="AurTex"/>. Data symbols, never called: what is read is the value a live object's first word
    /// holds, i.e. the symbol plus the Itanium ABI's 0x10.</summary>
    public const string AurTextureVtbl = "_ZTV11CAurTexture";
    /// <inheritdoc cref="AurTextureVtbl"/>
    public const string AurTextureBasicVtbl = "_ZTV16CAurTextureBasic";

    // Resource manager: read a resource's bytes the way the engine's own CResHelper does (the owned-pipeline
    // .shd overrides). Sequence, from CResHelper<CResSHD,2069>::SetResRef / ClearResHelper:
    //   Exists -> GetResObject -> (null? engine operator new(0x60) + CRes::CRes + SetResObject) -> Demand
    //   -> read CRes+0x20 (data) / CRes+0x30 (size) -> Release + ReleaseResObject.
    // SetResObject seeds the object refcount at 1, so both paths release exactly once.
    public const string ExoResMan          = "g_pExoResMan";
    [Fn("int(IntPtr resman, ResRef* resref, ushort type, uint* id)")]
    public const string ResManExists       = "_ZN10CExoResMan6ExistsERK7CResReftPj";
    [Fn("IntPtr(IntPtr resman, ResRef* resref, ushort type)")]
    public const string ResManGetResObject = "_ZN10CExoResMan12GetResObjectERK7CResReft";
    [Fn("void(IntPtr resman, ResRef* resref, ushort type, IntPtr res)")]
    public const string ResManSetResObject = "_ZN10CExoResMan12SetResObjectERK7CResReftP4CRes";
    [Fn("long(IntPtr resman, IntPtr res)")]
    public const string ResManDemand       = "_ZN10CExoResMan6DemandEP4CRes";
    /// <summary><c>CExoResMan::ServiceFromManifest(CRes*)</c> (Linux @0x63a640, Windows name-exported) -- reads
    /// a manifest resource through the engine's own SQLite handle, calls <see cref="ResManMalloc"/>, copies the
    /// bytes into <see cref="EngineLayout.CResData"/>, runs <c>CRes::OnResourceServiced</c>, and updates bit 2 of
    /// <see cref="EngineLayout.CResStatus"/>. Hooked by <c>NwSyncReader</c> to serve foreground demands through its
    /// tuned handles and <c>CachePack</c>, falling back to the engine on any guard or miss.</summary>
    [Fn("int(IntPtr resman, IntPtr res)")]
    public const string ResManServiceFromManifest = "_ZN10CExoResMan19ServiceFromManifestEP4CRes";
    /// <summary><c>CExoResMan::Malloc(CRes*)</c> -- allocates <see cref="EngineLayout.CResSize"/> bytes into
    /// <see cref="EngineLayout.CResData"/> under the engine's own allocator and budget tracking.</summary>
    [Fn("int(IntPtr resman, IntPtr res)")]
    public const string ResManMalloc       = "_ZN10CExoResMan6MallocEP4CRes";
    /// <summary>The one PURE lookup -- "where does this resref live", with no I/O, no allocation and no <c>CRes</c>. It
    /// applies the server's <c>GetOverride</c> alias itself (so the RAW resref goes in), walks the priority-sorted
    /// tables skipping any mid-rebuild, and hands back the winning table and key entry; <c>logMissing: false</c> makes
    /// it side-effect free. Out-params, so no <c>sret</c> -- unlike <c>GetResID</c>, which must not be called directly.</summary>
    [Fn("int(IntPtr resman, ResRef* resref, ushort type, IntPtr* table, IntPtr* entry, byte logMissing)")]
    public const string ResManGetKeyEntry  = "_ZN10CExoResMan11GetKeyEntryERK7CResReftPP12CExoKeyTablePP14CKeyTableEntryb";
    /// <summary>Every resref of one restype across every key table, highest priority first, as a heap
    /// <c>CExoStringList*</c> the caller frees (<see cref="ExoStringListDtor"/> then <see cref="OperatorDelete"/>). No I/O,
    /// no <c>CRes</c>; dedup is case-sensitive. Main thread only, outside any resman hook: the tables take no lock.</summary>
    [Fn("IntPtr(IntPtr resman, ushort type, int encapsulatedOnly)")]
    public const string ResManGetResOfType = "_ZN10CExoResMan12GetResOfTypeEti";
    [Fn("int(IntPtr list)")]
    public const string ExoStringListCount = "_ZN14CExoStringList8GetCountEv";
    /// <summary>The <c>CExoString*</c> at <paramref name="i"/>, borrowed from the list.</summary>
    [Fn("IntPtr(IntPtr list, int i)")]
    public const string ExoStringListGet = "_ZN14CExoStringList9GetStringEi";
    /// <summary>Frees every string and the array; the list's own 0x18-byte shell is left for <see cref="OperatorDelete"/>.</summary>
    [Fn("void(IntPtr list)")]
    public const string ExoStringListDtor = "_ZN14CExoStringListD2Ev";
    /// <summary>Alias name plus restype to an absolute filename -- what <c>CExoFileInternal</c> itself calls (Linux
    /// @0x516dc0, Windows RVA 0x166D20): the <c>':'</c> prefix through the alias list, the remainder, then
    /// <c>'.' + GetResourceExtension(restype)</c>. Returns a <c>CExoString</c> BY VALUE, so <b>sret</b>, and the
    /// buffer is the CALLER's to free (<see cref="ExoStringDtor"/>).</summary>
    [Fn("sret(CExoAliasList this, IntPtr name, ushort resType)")]
    public const string AliasResolveFileName = "_ZNK13CExoAliasList15ResolveFileNameERK10CExoStringt";
    /// <summary>The directory an alias name (<c>"NWSYNC"</c>) maps to: an <c>[Alias]</c> entry in <c>nwn.ini</c> when it
    /// sets one, the engine's default otherwise. A <c>const CExoString&amp;</c> BORROWED from the list (no sret);
    /// <paramref name="len"/> 0 means the whole name.</summary>
    [Fn("IntPtr(CExoAliasList this, IntPtr name, int len)")]
    public const string AliasGetPath = "_ZNK13CExoAliasList12GetAliasPathERK10CExoStringi";

    // Steam Workshop / Resource search-path symbols (cross-platform: all name-exported on both Linux and Windows)
    public const string ExoSteam = "g_pSteam";
    [Fn("void(CExoAliasList this, IntPtr alias, IntPtr path)")]
    public const string AliasAdd = "_ZN13CExoAliasList3AddE10CExoStringS0_";
    [Fn("void(CExoAliasList this, IntPtr alias)")]
    public const string AliasDelete = "_ZN13CExoAliasList6DeleteE10CExoString";
    [Fn("int(CExoBase this, IntPtr outList, IntPtr dirAlias, ushort resType, int getDirs, int sort)")]
    public const string ExoBaseGetDirAndWorkshopList = "_ZN8CExoBase27GetDirectoryAndWorkshopListEP13CExoArrayListI10CExoStringES1_tii";
    [Fn("IntPtr(CExoBase this, ushort resType)")]
    public const string ExoBaseGetResourceExtension = "_ZN8CExoBase20GetResourceExtensionEt";
    [Fn("int(IntPtr resman, IntPtr alias, uint priority, int allowDynamicReload, IntPtr filterFn)")]
    public const string ResManAddResourceDirectory = "_ZN10CExoResMan20AddResourceDirectoryERK10CExoStringjiPFbP12CExoKeyTableRK7CResReftE";
    [Fn("int(IntPtr resman, IntPtr alias)")]
    public const string ResManRemoveResourceDirectory = "_ZN10CExoResMan23RemoveResourceDirectoryERK10CExoString";
    [Fn("int(IntPtr resman, IntPtr alias)")]
    public const string ResManUpdateResourceDirectory = "_ZN10CExoResMan23UpdateResourceDirectoryERK10CExoString";
    [Fn("int(IntPtr resman, IntPtr alias, uint priority)")]
    public const string ResManAddEncapsulatedResourceFile = "_ZN10CExoResMan27AddEncapsulatedResourceFileERK10CExoStringj";
    [Fn("int(IntPtr resman, uint priority, IntPtr alias, uint tableKind, int allowDynamicReload, IntPtr filterFn)")]
    public const string ResManAddKeyTable = "_ZN10CExoResMan11AddKeyTableEjRK10CExoStringjiPFbP12CExoKeyTableRK7CResReftE";
    [Fn("int(IntPtr resman, IntPtr alias, int deleteAfter)")]
    public const string ResManRemoveEncapsulatedResourceFile = "_ZN10CExoResMan30RemoveEncapsulatedResourceFileERK10CExoStringi";
    [Fn("int(IntPtr resman, IntPtr alias)")]
    public const string ResManUpdateEncapsulatedResourceFile = "_ZN10CExoResMan30UpdateEncapsulatedResourceFileERK10CExoString";
    [Fn("void(IntPtr resman)")]
    public const string ResManSetupDefaultSearchPath = "_ZN10CExoResMan22SetupDefaultSearchPathEv";
    [Fn("void(IntPtr list, IntPtr str)")]
    public const string ExoStringListAdd = "_ZN13CExoArrayListI10CExoStringE3AddES0_";
    [Fn("void(IntPtr list, int size)")]
    public const string InstalledModListSetSize = "_ZN13CExoArrayListIN6CSteam12InstalledModEE7SetSizeEi";
    [Fn("void(IntPtr steamInternal)")]
    public const string SteamUgcLoad = "_ZN14CSteamInternal7UGCLoadEv";
    [Fn("int(IntPtr steamInternal, IntPtr filename, ushort resType, IntPtr outDir)")]
    public const string SteamResolveWorkshopFilename = "_ZN14CSteamInternal23ResolveWorkshopFilenameERK10CExoStringtRS0_";
    public const string SteamGetWorkshopPathsForAlias = "_ZN14CSteamInternal24GetWorkshopPathsForAliasERK10CExoString";
    public const string SteamGetSubscribedWorkshopItems = "_ZN6CSteam26GetSubscribedWorkshopItemsEv";
    /// <summary>Two of the twelve decoder slots <c>CAuroraInterface::CAuroraInterface()</c> @0x1124ac0 stores at boot
    /// -- DATA symbols holding function pointers, swapped by a store, not a hook. The getter is <c>uchar*(const char*
    /// name, int* container, int* w, int* h, int* channels, int* level0Size, float* alphaMean)</c> and returns level 0
    /// inside the demanded resource; the release is <c>void(void*, int w, int h, int bpp, int level0Size, int)</c>.</summary>
    public const string AurGetCompressedImage = "AurGetCompressedImage", AurReleaseRaster = "AurReleaseRaster";
    /// <summary>The raster (TGA) slot beside them, live target <c>CAuroraInterface::GetRaster</c> @0x1123080:
    /// <c>uchar*(const char* name, int* w, int* h, int* bytesPerPixel)</c>. Released through
    /// <see cref="AurReleaseRaster"/> with level-0 size 0.</summary>
    public const string AurGetRaster = "AurGetRaster";
    /// <summary><c>AurGetImageWrapper</c> @0x484cc0, the one caller of every decoder slot (resource read + decode for
    /// one texture build). Timed only. Out params: w, h, bpp, level-0 size, container, format, alpha mean; the int is
    /// the TXI-derived allow-compressed flag.</summary>
    [Fn("IntPtr(IntPtr name, int* w, int* h, int* bpp, int* size, int* container, int* format, float* alpha, int allowCompressed)")]
    public const string AurGetImageWrapper = "_Z18AurGetImageWrapperPKcPiS1_S1_S1_PN6Aurora22AuroraContainerFormatsEPNS2_20AuroraTextureFormatsEPfi";
    /// <summary>The whole TGA decode -- header walk, RLE expand, R/B swap -- runs in this virtual,
    /// inside <c>CRes::Demand</c>'s servicing (@0x1154a60, Windows RVA 0x1A4730, identical). 1 parsed, 0 refused.</summary>
    [Fn("int(IntPtr res)")]
    public const string TgaServiced = "_ZN7CResTGA18OnResourceServicedEv";
    /// <summary>The PLT composite (@0x4b6580, Windows RVA 0x71360, identical): a fresh
    /// <c>new[](w*h*4)</c> where each 2-byte {palette index, layer} pixel becomes the 4-byte entry
    /// <c>palette + (layerRows[layer] &lt;&lt; 10) + index*4</c>. The palette height is unused.</summary>
    [Fn("IntPtr(byte* px, int w, int h, byte* palette, int paletteHeight, int* layerRows, int layers)")]
    public const string ImageDecode = "_Z11ImageDecodePhiiS_iPii";
    /// <summary>Static functions the Linux client has no symbol for (nm lists nothing): resolved from the running
    /// build's <c>lva</c> line (<see cref="ClientBuilds.Lva"/>), as an <c>At()</c> symbol is from its <c>rva</c>
    /// line on Windows. The constant is the function's source name, a key, never looked up as an export.</summary>
    internal static readonly HashSet<string> LinuxAnchored = new() { NkScrollbarBehavior, NkDrawScrollbar, NkDoScrollbarV, NkDoScrollbarH,
                                                                     NkCmds, NkTexNull, NuiArrayIndex, NkLayoutWidgetSpace, NuiEventPush,
                                                                     NkFontTextWidth, NuiTextWidgetDraw, NkTextClamp };
    /// <summary>nuklear's <c>nk_scrollbar_behavior</c> (static: Linux lva 0xdf5ba0, Windows rva 0xa6f320) -- the one
    /// function that turns input into a scrollbar's new offset: the thumb drag (and the one <c>nk_input</c> write,
    /// <c>clicked_pos</c>), the page clicks, the wheel, the scroll keys. Called only by <c>nk_do_scrollbarv/h</c>,
    /// with every rect by pointer, so one signature fits both ABIs; <c>axis</c> 0 = vertical.</summary>
    [Fn("float(IntPtr state, IntPtr input, int hasScrolling, IntPtr track, IntPtr thumb, IntPtr empty0, IntPtr empty1, float offset, float target, float step, int axis)")]
    public const string NkScrollbarBehavior = "nk_scrollbar_behavior";
    /// <summary>nuklear's <c>nk_draw_scrollbar(out, state, style, &amp;track, &amp;thumb)</c> (static: Linux lva 0xddf6b0,
    /// Windows rva 0xa68af0): the pixels, from the thumb rect it is handed. Called only by <c>nk_do_scrollbarv/h</c>,
    /// right after <see cref="NkScrollbarBehavior"/>.</summary>
    [Fn("void(IntPtr output, uint state, IntPtr style, IntPtr track, IntPtr thumb)")]
    public const string NkDrawScrollbar = "nk_draw_scrollbar";
    /// <summary>nuklear's <c>nk_do_scrollbarv</c> / <c>nk_do_scrollbarh</c> (static: Linux lva 0xdf6100 / 0xdf65c0, Windows rva
    /// 0xa65d10 / 0xa65700): one whole scrollbar -- its buttons, <see cref="NkScrollbarBehavior"/>,
    /// <see cref="NkDrawScrollbar"/> -- returning the new offset, which is all its callers use. No <c>[Fn]</c>: the
    /// track rect is by value on Linux (xmm0/xmm1) and by pointer on Windows (r8), so both are declared by hand.</summary>
    public const string NkDoScrollbarV = "nk_do_scrollbarv", NkDoScrollbarH = "nk_do_scrollbarh";
    /// <summary>A PLT's raw raster, two bytes a pixel <c>{palette index, layer}</c>, bottom-up (@0x485040, Windows rva
    /// 0xe5ef0): a synchronous private copy through <c>CAuroraInterface::GetLayeredRaster</c>, freed through
    /// <see cref="AurReleaseLayeredRaster"/>. Writes <c>*bpp = 2</c> unconditionally.</summary>
    [Fn("byte*(byte* name, int* w, int* h, int* bpp)")]
    public const string AurGetLayeredRasterWrapper = "_Z26AurGetLayeredRasterWrapperPKcPiS1_S1_";
    /// <summary>DATA slot <c>void(*)(void* data, int w, int h)</c> that frees a <see cref="AurGetLayeredRasterWrapper"/>
    /// raster (<c>AurTextureFreeImage</c> @0x4850f0 calls it for a PLT). The master palette the PLT composite indexes:
    /// <c>paletteimage</c> (<c>uchar*</c>, 256 RGBA entries a row, palette k owning rows k*256..; REALLOCATED by
    /// <c>AurSetPalette</c> mid-session, so re-read at every use) and <c>paletteheight</c> (its row count).</summary>
    public const string AurReleaseLayeredRaster = "AurReleaseLayeredRaster", PaletteImage = "paletteimage", PaletteHeight = "paletteheight";
    /// <summary><c>nk_loadimg(char const*, ushort)</c> @0xe1a820 (Windows rva 0xa95e30) -- the one funnel under every NUI
    /// image kind that turns a resref string into a <c>shared_ptr&lt;NkImage&gt;</c>, returned BY VALUE: a free function,
    /// so the hidden return slot is first on both ABIs. Type 0xFFFF probes six image types; any other type goes
    /// straight to <see cref="ExoResManGet"/>. Returns the slot, as the ABI has it in rax.</summary>
    [Fn("IntPtr(IntPtr ret, byte* resref, ushort type)")]
    public const string NkLoadImg = "_Z10nk_loadimgPKct";
    /// <summary>nuklear's <c>nk_font_text_width</c> (static: Linux lva 0xde3fe0, Windows rva 0xa6ba50), the width every baked
    /// atlas font reports: <c>nk_font_atlas_bake</c> stores it as each font's <c>handle.width</c>. Alignment, clamping
    /// and wrapping all measure through it.</summary>
    [Fn("float(IntPtr userData, float height, byte* text, int len)")]
    public const string NkFontTextWidth = "nk_font_text_width";
    /// <summary>nuklear's <c>nk_text_clamp</c> (static: Linux lva 0xddb620, Windows rva 0xa72c20): how many bytes of a text go on
    /// one row <c>space</c> wide. A text field that wraps asks it for every row, to measure, hit-test and draw.</summary>
    [Fn("int(IntPtr font, byte* text, int len, float space, int* glyphs, float* width, uint* seps, int sepCount)")]
    public const string NkTextClamp = "nk_text_clamp";
    /// <summary><c>nk_draw_list_add_text(list, font, rect, text, len, height, fg)</c> (Linux @0xde3aa0, Windows rva 0xa7de20):
    /// <c>nk_convert</c>'s text case, the one place a queued text command becomes glyphs, under either renderer.</summary>
    [Fn("void(IntPtr list, IntPtr font, NkRect rect, byte* text, int len, float height, uint fg)")]
    public const string NkDrawListAddText = "nk_draw_list_add_text";
    /// <summary><c>nk_flags nk_edit_buffer(ctx, flags, edit, filter)</c> (Linux @0xdfb350, Windows rva 0xa817d0): one edit
    /// field's whole frame, its layout and its text commands, under every <c>nk_edit_string</c>.</summary>
    [Fn("uint(IntPtr ctx, uint flags, IntPtr edit, IntPtr filter)")]
    public const string NkEditBuffer = "nk_edit_buffer";
    /// <summary>The NUI <c>text</c> widget's draw (static: Linux lva 0x8b2e20, the invoker <c>(any_data, Widget**, nk_context**)</c>;
    /// Windows rva 0x9584c0, the lambda <c>(captures, Widget*, nk_context*)</c>): wraps the text and draws each line. Its
    /// arguments mean different things per OS, so a hook only passes them on, and nothing calls it.</summary>
    [Fn("void(IntPtr arg0, IntPtr arg1, IntPtr arg2)")]
    public const string NuiTextWidgetDraw = "Nui::Layout::Widgets::text::draw";
    /// <summary><c>shared_ptr&lt;DataBlock&gt; CExoResMan::Get(CResRef const&amp;, ushort)</c> @0x53e620 (Windows rva 0x18f920):
    /// a resource's raw bytes, null when the key table has no entry. A member returning by value, so the hidden slot
    /// sits (ret, this, ...) on Itanium and (this, ret, ...) on Win64; no <c>[Fn]</c>, because no one signature
    /// describes it -- <c>NuiItemIcons</c> declares both orders. Cold: 14 callers, none per frame.</summary>
    public const string ExoResManGet = "_ZN10CExoResMan3GetERK7CResReft";
    /// <summary><c>static shared_ptr&lt;DataBlock&gt; DataBlock::FromBase64(std::string const&amp;)</c> @0x61f0e0 (Windows rva
    /// 0x309040): decodes and ADOPTS the decoded buffer, null on a bad string. Static, so the return slot is first on
    /// both ABIs. The string is only read.</summary>
    [Fn("IntPtr(IntPtr ret, IntPtr str)")]
    public const string DataBlockFromBase64 = "_ZN9DataBlock10FromBase64ERKNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEE";
    /// <summary><c>CNWCMessage::CreateItem(uint baseItem, ushort* models, uchar* colors, uchar* partColors, char gender,
    /// uchar visualEffect, ObjectVisualTransformData const&amp;)</c> @0x7577f0 (Windows rva 0x769130) -- a whole client
    /// item, icon and ground model, from the appearance an engine store sends. Never reads its <c>this</c>; returns a
    /// <c>CNWCItem*</c> registered nowhere, which the caller must delete.</summary>
    [Fn("IntPtr(IntPtr self, uint baseItem, ushort* models, byte* colors, byte* partColors, sbyte gender, byte visualEffect, IntPtr visualTransform)")]
    public const string NwcCreateItem = "_ZN11CNWCMessage10CreateItemEjPtPhS1_chRK25ObjectVisualTransformData";
    /// <summary>DATA: <c>ObjectVisualTransformData::s_IdentityVisualTransformData</c>, the constructed identity transform
    /// (its std::map is a live empty tree), for <see cref="NwcCreateItem"/>'s last argument.</summary>
    public const string IdentityVisualTransform = "_ZN25ObjectVisualTransformData29s_IdentityVisualTransformDataE";
    // ---- the model view: a throwaway creature in a free-standing GUI viewport ----

    /// <summary><c>CNWCCreature::CNWCCreature()</c> @0x71b190 (Windows rva 0x7fb140) -- constructs a creature in storage
    /// the caller got from <see cref="OperatorNew"/> (<see cref="EngineLayout.SizeOfCreature"/> bytes). The Windows
    /// constructor returns <c>this</c>; on Itanium nothing is read from the return.</summary>
    [Fn("IntPtr(IntPtr self)")]
    public const string NwcCreatureCtor = "_ZN12CNWCCreatureC1Ev";
    /// <summary><c>CNWCCreature::SetAppearance(CCAppearanceInfo*, uchar flags)</c> @0x72dc50 (Windows rva 0x809a00) --
    /// builds the creature's model from an appearance record: 0x2f as character creation first builds (body, parts,
    /// head, tail, wing). Returns 0 when the body failed to build.</summary>
    [Fn("int(IntPtr self, IntPtr info, byte flags)")]
    public const string NwcCreatureSetAppearance = "_ZN12CNWCCreature13SetAppearanceEP16CCAppearanceInfoh";
    /// <summary><c>CNWCCreature::EquipToInventorySlot(uint slotMask, CNWCItem*)</c> @0x729d40 (Windows rva 0x7fff10) -- the
    /// appearance update's own equip: records the item's id for the slot, wields a hand item and re-reads the weapon class.
    /// A null item empties the slot. The item must be a registered game object, because the wield looks it up by id.</summary>
    [Fn("void(IntPtr self, uint slot, IntPtr item)")]
    public const string NwcCreatureEquip = "_ZN12CNWCCreature20EquipToInventorySlotEjP8CNWCItem";
    /// <summary><c>CNWCObject::AddVisualEffect(ushort, int, uint, uchar, uchar, Vector, ObjectVisualTransformData)</c> @0x7e9e30 --
    /// the row, 0, the beam target (0x7f000000 for none), the body part, 0, a zero vector and the transform. Linux copies the transform
    /// and leaves the caller's alone. Win64 destroys the copy it is handed, so it needs one the engine can free (<see cref="TransformCopy"/>).</summary>
    [Fn("int(IntPtr self, ushort row, int unknown, uint beamTarget, byte bodyPart, byte unknown2, VectorArg at, IntPtr transform)")]
    public const string ObjAddVisualEffect = "_ZN10CNWCObject15AddVisualEffectEtijhh6Vector25ObjectVisualTransformData";
    /// <summary><c>CNWCObject::KillAllVisualEffects()</c> @0x7e2f20 -- kills, destroys and frees every effect on the object.</summary>
    [Fn("void(IntPtr self)")]
    public const string ObjKillAllVisualEffects = "_ZN10CNWCObject20KillAllVisualEffectsEv";
    /// <summary>WINDOWS ONLY: the MSVC <c>std::_Tree</c> copy constructor of <c>ObjectVisualTransformData</c>'s map (this, source, an unused
    /// allocator). It builds a fresh tree on the engine's own heap, the copy <see cref="ObjAddVisualEffect"/> destroys. The Linux name is the
    /// libstdc++ twin and is never resolved.</summary>
    [Fn("IntPtr(IntPtr dst, IntPtr src, IntPtr allocator)")]
    public const string TransformCopy = "_ZNSt8_Rb_treeIiSt4pairIKi25CAurObjectVisualTransformDataESt10_Select1stIS4_ESt4lessIiESaIS4_EEC1ERKSB_";
    /// <summary><c>CExoSound::Play3DOneShotSound(CResRef const&amp;, Vector, float, uchar, uint, uchar)</c> @0x574e00 -- the one-shot
    /// an effect's impact sound goes through, by <c>CNWCVisualEffectOnObject::StartVisualEffect</c>. The result is passed on untouched.</summary>
    [Fn("IntPtr(IntPtr self, IntPtr resref, VectorArg at, float volume, byte group, uint unknown, byte unknown2)")]
    public const string ExoSoundPlay3DOneShot = "_ZN9CExoSound18Play3DOneShotSoundERK7CResRef6Vectorfhjh";
    /// <summary><c>CExoSoundSource::Play()</c> @0x573f80 -- starts a source; the looping sound an effect keeps starts here.</summary>
    [Fn("IntPtr(IntPtr self)")]
    public const string ExoSoundSourcePlay = "_ZN15CExoSoundSource4PlayEv";
    /// <summary><c>CNWCObject::SetFadeState(uchar)</c> @0x7e7ba0 (Windows rva 0x765c80) -- 1 shows the object (its model's parts enabled, alpha from its fade), 0 hides it.</summary>
    [Fn("void(IntPtr self, byte state)")]
    public const string ObjSetFadeState = "_ZN10CNWCObject12SetFadeStateEh";
    /// <summary><c>CNWCObject::SetMaterialShaderParamList(CExoArrayList const&amp;)</c> @0x7e9b90 (Windows rva 0x765f80): the object keeps a copy of the
    /// list and replays it onto its model and the model's tail, wings, cloak and head. Every later rebuild of the model replays it again.</summary>
    [Fn("void(IntPtr self, IntPtr list)")]
    public const string ObjSetMaterialParamList = "_ZN10CNWCObject26SetMaterialShaderParamListERK13CExoArrayListI19MaterialShaderParamE";
    /// <summary><c>CClientExoApp::GetGameObjectArray()</c> @0x6377c0 (Windows rva 0x6abb70).</summary>
    [Fn("IntPtr(IntPtr app)")]
    public const string GetGameObjectArray = "_ZN13CClientExoApp18GetGameObjectArrayEv";
    /// <summary><c>CClientExoApp::GetClientAIMaster()</c> @0x637d20 (Windows rva 0x6ab940).</summary>
    [Fn("IntPtr(IntPtr app)")]
    public const string GetClientAIMaster = "_ZN13CClientExoApp17GetClientAIMasterEv";
    /// <summary><c>CClientAIMaster::AddObject(CNWCObject*)</c> @0x991c10 (Windows rva 0x7675d0) -- puts an object on the
    /// per-frame AI list, which is what plays a creature's animation.</summary>
    [Fn("void(IntPtr master, IntPtr obj)")]
    public const string AiMasterAddObject = "_ZN15CClientAIMaster9AddObjectEP10CNWCObject";
    /// <summary><c>CGameObjectArray::AddInternalObject(uint&amp; id, CGameObject*, int character)</c> @0x11a4ed0, a name
    /// export on Windows. <paramref name="id"/> goes in as the invalid id and comes back as the new one; 0 = added.</summary>
    [Fn("byte(IntPtr array, uint* id, IntPtr obj, int character)")]
    public const string GameObjectArrayAdd = "_ZN16CGameObjectArray17AddInternalObjectERjP11CGameObjecti";
    /// <summary><c>CGameObjectArray::Delete(uint id, CGameObject** out)</c> @0x11a4610, a name export on Windows: removes
    /// the id and hands back the object, which the caller destroys. 0 = removed.</summary>
    [Fn("byte(IntPtr array, uint id, IntPtr* obj)")]
    public const string GameObjectArrayDelete = "_ZN16CGameObjectArray6DeleteEjPP11CGameObject";
    /// <summary><c>CGuiViewport::CGuiViewport(char const* name)</c> @0x597280, a name export on Windows: makes the scene
    /// <c>sceneGUI_&lt;name&gt;</c> and the camera <c>cameraGUI_&lt;name&gt;</c> (storage: <see cref="EngineLayout.SizeOfGuiViewport"/>).</summary>
    [Fn("IntPtr(IntPtr self, byte* name)")]
    public const string GuiViewportCtor = "_ZN12CGuiViewportC1EPKc";
    /// <summary><c>CGuiViewport::~CGuiViewport()</c> @0x597830 (the complete, non-deleting destructor): unlists the view,
    /// deletes its scene and camera. The caller frees the storage.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiViewportDtor = "_ZN12CGuiViewportD1Ev";
    /// <summary><c>CGuiViewport::Enable()</c> @0x597590 -- lists the view, so the GUI draws it every frame.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiViewportEnable = "_ZN12CGuiViewport6EnableEv";
    /// <summary><c>CGuiViewport::Disable()</c> @0x597910.</summary>
    [Fn("void(IntPtr self)")]
    public const string GuiViewportDisable = "_ZN12CGuiViewport7DisableEv";
    /// <summary><c>CGuiViewport::SetViewport(int x, int y, int w, int h)</c> @0x597510 -- the camera's screen rectangle.</summary>
    [Fn("void(IntPtr self, int x, int y, int w, int h)")]
    public const string GuiViewportSetViewport = "_ZN12CGuiViewport11SetViewportEiiii";
    /// <summary><c>CGuiViewport::TakeModel(CAurObject*)</c> @0x597550 -- moves a model into the view's scene.</summary>
    [Fn("void(IntPtr self, IntPtr model)")]
    public const string GuiViewportTakeModel = "_ZN12CGuiViewport9TakeModelEP10CAurObject";
    /// <summary><c>CGuiViewport::GetCamera()</c> @0x597670 -- the view's <c>CAurCamera*</c>.</summary>
    [Fn("IntPtr(IntPtr self)")]
    public const string GuiViewportGetCamera = "_ZN12CGuiViewport9GetCameraEv";
    /// <summary><c>NewCAurObject(char const* model, char const* tag, FILE*)</c> @0x4412c0, a name export on Windows -- the engine's
    /// model loader: a <c>CAurObject</c> for any model resref, or null when there is none. The caller deletes it through its vtable.</summary>
    [Fn("IntPtr(byte* model, byte* tag, IntPtr file)")]
    public const string NewAurObject = "_Z13NewCAurObjectPKcS0_P8_IO_FILE";
    /// <summary><c>CNWCItem::LoadModel(CResRef, uchar slot, uchar)</c> @0x7cf7e0 -- builds the item's animation base and loads its model; slot 0xff
    /// is the item on its own, not held. The <c>CResRef</c> is not read. No <c>[Fn]</c>: Itanium copies the 17-byte
    /// <c>CResRef</c> onto the stack, Win64 passes a pointer to it, so <c>NuiModelTarget</c> calls it per OS.</summary>
    public const string ItemLoadModel = "_ZN8CNWCItem9LoadModelE7CResRefhh";
    /// <summary><c>kiwi::impl::SolverImpl::substitute(Symbol const&amp;, Row const&amp;)</c> @0x85b890 (Windows rva 0x3458e0): replaces
    /// a symbol by a row in every tableau row, the objective and the artificial row -- the full row walk that makes a
    /// NUI layout solve quadratic. Never throws; its callers are addConstraint, addWithArtificialVariable, optimize
    /// (Linux only), dualOptimize and removeConstraint, all by call.</summary>
    [Fn("void(IntPtr self, IntPtr symbol, IntPtr row)")]
    public const string KiwiSubstitute = "_ZN4kiwi4impl10SolverImpl10substituteERKNS0_6SymbolERKNS0_3RowE";
    /// <summary><c>kiwi::impl::SolverImpl::optimize(Row const&amp;)</c> @0x85cc50 (Windows rva 0x3433d0): the primal pivot loop.
    /// MSVC inlined <see cref="KiwiSubstitute"/> into it, so on Windows its pivots bypass the substitute hook; GCC calls
    /// it. Throws InternalSolverError("The objective is unbounded."), so it is hooked only through native/cxthunk.c's
    /// C wrapper (<c>KiwiOptimizeHook</c>), never by a managed handler.</summary>
    [Fn("void(IntPtr self, IntPtr objective)")]
    public const string KiwiOptimize = "_ZN4kiwi4impl10SolverImpl8optimizeERKNS0_3RowE";
    /// <summary><c>kiwi::impl::SolverImpl::addConstraint(Constraint const&amp;)</c> @0x85f2e0 (Windows rva 0x33fa80).
    /// Throws DuplicateConstraint/UnsatisfiableConstraint; hooked only through native/cxthunk.c.</summary>
    [Fn("void(IntPtr self, IntPtr constraint)")]
    public const string KiwiAddConstraint = "_ZN4kiwi4impl10SolverImpl13addConstraintERKNS_10ConstraintE";
    /// <summary><c>kiwi::impl::SolverImpl::removeConstraint(Constraint const&amp;)</c> @0x85d310 (Windows rva 0x344e20).
    /// Throws UnknownConstraint/InternalSolverError; hooked only through native/cxthunk.c.</summary>
    [Fn("void(IntPtr self, IntPtr constraint)")]
    public const string KiwiRemoveConstraint = "_ZN4kiwi4impl10SolverImpl16removeConstraintERKNS_10ConstraintE";
    /// <summary><c>kiwi::impl::SolverImpl::addEditVariable(Variable const&amp;, double)</c> @0x85fb90 (Windows rva 0x33fef0).
    /// Throws DuplicateEditVariable/BadRequiredStrength; hooked only through native/cxthunk.c.</summary>
    [Fn("void(IntPtr self, IntPtr variable, double strength)")]
    public const string KiwiAddEditVariable = "_ZN4kiwi4impl10SolverImpl15addEditVariableERKNS_8VariableEd";
    /// <summary><c>kiwi::impl::SolverImpl::removeEditVariable(Variable const&amp;)</c> @0x11fdd40 (Windows rva 0x345470).
    /// Throws UnknownEditVariable; hooked only through native/cxthunk.c.</summary>
    [Fn("void(IntPtr self, IntPtr variable)")]
    public const string KiwiRemoveEditVariable = "_ZN4kiwi4impl10SolverImpl18removeEditVariableERKNS_8VariableE";
    /// <summary><c>kiwi::impl::SolverImpl::suggestValue(Variable const&amp;, double)</c> @0x85c790 (Windows rva 0x345a80).
    /// Throws UnknownEditVariable/InternalSolverError; hooked only through native/cxthunk.c.</summary>
    [Fn("void(IntPtr self, IntPtr variable, double value)")]
    public const string KiwiSuggestValue = "_ZN4kiwi4impl10SolverImpl12suggestValueERKNS_8VariableEd";
    /// <summary><c>kiwi::impl::SolverImpl::~SolverImpl()</c> @0x8554d0 (Windows rva 0x3379e0): called directly by
    /// <c>LayoutGroup</c>/<c>SingleGroup</c> destructors on Windows.</summary>
    [Fn("void(IntPtr self)")]
    public const string KiwiSolverDtor = "_ZN4kiwi4impl10SolverImplD1Ev";
    /// <summary><c>Nui::Layout::Layoutable::~Layoutable()</c> @0x857630 (Linux base destructor): GCC inlines
    /// <see cref="KiwiSolverDtor"/> into <c>LayoutGroup</c>/<c>SingleGroup</c> destructors on Linux, so hooking the
    /// shared base destructor frees per-group Rust shadow solvers deterministically on window close.</summary>
    [Fn("void(IntPtr self)")]
    public const string NuiLayoutableDtor = "_ZN3Nui6Layout10LayoutableD2Ev";
    /// <summary><c>CrashReporter_Linux::ReportCrashToUser(char const*, char const*)</c> @0xf075b0 (Windows
    /// <c>CrashReporter_Windows</c>'s): the crash handler's last call (vtable +0x40), after the report file is closed, with
    /// the dialog's title and text. Runs inside a signal handler, so it is hooked only through native/cxthunk.c
    /// (<c>CrashReport</c>), never by a managed handler.</summary>
    [Fn("void(IntPtr self, byte* title, byte* text)")]
    public const string ReportCrashToUser = "_ZN19CrashReporter_Linux17ReportCrashToUserEPKcS1_";
    /// <summary><c>CrashHandlerExpose(char const* key, char const* value, bool append)</c> @0xf056c0: files a
    /// <c>key = 'value'</c> line under the crash report's <c>=== Props</c> (the engine's own: GL_VENDOR, GL_RENDERER).
    /// Copies both strings.</summary>
    [Fn("void(byte* key, byte* value, bool append)")]
    public const string CrashHandlerExpose = "_Z18CrashHandlerExposePKcS0_b";
    /// <summary><c>CrashReporter_Linux::InternalCrashHandler(int)</c> @0xf07580: the engine's signal handler. A crash inside
    /// it, or any crash once the client is quitting, re-enters it; hooked only through native/cxthunk.c, which exits
    /// the process there instead of letting it spin.</summary>
    [Fn("void(int sig)")]
    public const string CrashHandlerLinux = "_ZN19CrashReporter_Linux20InternalCrashHandlerEi";
    /// <summary><c>kiwi::impl::SolverImpl::createRow(Constraint const&amp;, Tag&amp;)</c> @0x85eb40 (Windows rva 0x340e00):
    /// the constraint rewritten over the tableau's parametric symbols, returned as a <c>unique_ptr&lt;Row&gt;</c> BY
    /// VALUE -- Itanium <c>(sret, this, constraint, tag)</c>, Win64 <c>(this, sret, constraint, tag)</c>. It throws
    /// nothing; <c>addConstraint</c> throws UnsatisfiableConstraint after it when the row is all dummies.</summary>
    [Fn("sret(kiwi__impl__SolverImpl this, IntPtr constraint, IntPtr tag)")]
    public const string KiwiCreateRow = "_ZN4kiwi4impl10SolverImpl9createRowERKNS_10ConstraintERNS1_3TagE";
    /// <summary><c>Nui::JSON::JsonWindow::HandleError(char const* tag, char const* message)</c> @0x86d480 (Windows rva
    /// 0x746650): vanilla's only NUI error surface. Retitles the window "Error " + tag and replaces its whole layout
    /// with one text widget holding a copy of message. Called by Initialize and Render inside their catch, and by
    /// Update after it.</summary>
    [Fn("void(IntPtr self, IntPtr tag, IntPtr message)")]
    public const string NuiHandleError = "_ZN3Nui4JSON10JsonWindow11HandleErrorEPKcS3_";
    /// <summary><c>Nui::JSON::JsonWindow::JsonWindow(int id, std::string name, json const&amp; window)</c> @0x8702d0 (Windows rva 0x730620):
    /// a window object built from the server's NUI JSON. The string and the JSON arrive by pointer on both ABIs; the Windows
    /// constructor returns <c>this</c>, which the Linux one leaves in the register as well, so one signature serves both.</summary>
    [Fn("IntPtr(IntPtr self, int id, IntPtr name, IntPtr window)")]
    public const string NuiJsonWindowCtor = "_ZN3Nui4JSON10JsonWindowC1EiNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEERKN8nlohmann10basic_jsonISt3mapSt6vectorS7_blmdSaNS8_14adl_serializerESB_IhSaIhEEEE";
    /// <summary><c>Nui::JSON::JsonWindow::Update()</c> @0x8859c0 (Windows rva 0x74d750): the window's per-frame tick. It applies the
    /// layout updates and then drains the window's own queue of server bind updates, discarding one for a bind no element named.</summary>
    [Fn("void(IntPtr self)")]
    public const string NuiJsonWindowUpdate = "_ZN3Nui4JSON10JsonWindow6UpdateEv";
    /// <summary>The helper that queues a NUI event for the server (Linux lva 0x86f680, Windows rva 0x746130): window, event name,
    /// element id, array index and a JSON payload it copies. Linux takes the address of the window's id, Windows the window.
    /// Queues nothing for an empty element id.</summary>
    [Fn("void(IntPtr window, IntPtr eventName, IntPtr elementId, int index, IntPtr payload)")]
    public const string NuiEventPush = "Nui::JSON::PushEvent";
    /// <summary><c>Nui::JSON::JsonWindow::Bind(json const&amp; leaf)</c> @0x8735c0 (Windows rva 0x7408f0): finds or creates the window's
    /// binding for the leaf's <c>bind</c> name, so the engine knows the name, and returns a <c>DynamicBinding</c> (0x188 bytes on both
    /// builds) BY VALUE -- Itanium <c>(sret, this, leaf)</c>, Win64 <c>(this, sret, leaf)</c>. The copy holds a reference to the
    /// window, so the caller must end it with <see cref="NuiDynamicBindingDtor"/>. Needs the window to be owned by a shared pointer.</summary>
    [Fn("sret(Nui__JSON__JsonWindow this, IntPtr leaf)")]
    public const string NuiJsonWindowBind = "_ZN3Nui4JSON10JsonWindow4BindERKN8nlohmann10basic_jsonISt3mapSt6vectorNSt7__cxx1112basic_stringIcSt11char_traitsIcESaIcEEEblmdSaNS2_14adl_serializerES5_IhSaIhEEEE";
    /// <summary><c>Nui::JSON::DynamicBinding::~DynamicBinding()</c> @0x88dff0 (Windows rva 0x735970): the destructor of a binding
    /// <see cref="NuiJsonWindowBind"/> returned.</summary>
    [Fn("void(IntPtr self)")]
    public const string NuiDynamicBindingDtor = "_ZN3Nui4JSON14DynamicBindingD1Ev";
    /// <summary><c>Nui::Layout::LayoutGroup</c>'s and <c>SingleGroup</c>'s vtables: the only layout classes that embed a kiwi
    /// solver. Identities, not hooks; an object's vptr is the symbol + <see cref="EngineLayout.VtblSymbolHeader"/>.</summary>
    public const string NuiLayoutGroupVtbl = "_ZTVN3Nui6Layout11LayoutGroupE";
    /// <inheritdoc cref="NuiLayoutGroupVtbl"/>
    public const string NuiSingleGroupVtbl = "_ZTVN3Nui6Layout11SingleGroupE";
    /// <summary><c>Nui::Layout::Span</c>'s vtable: a JSON <c>row</c> or <c>col</c>. An identity for naming elements.</summary>
    public const string NuiSpanVtbl = "_ZTVN3Nui6Layout4SpanE";
    /// <summary>The two pre-dispatch calls of the world scene render, inside the AI update: the BSP
    /// management (every gob, three passes, the frustum traverse) and the draw-bucket build (the sole
    /// writer of the gob model matrix Alloy draws with). Timed only.</summary>
    [Fn("long(Scene scene)")]
    public const string ManageSceneBSP         = "_Z14ManageSceneBSPP5Scene";
    [Fn("long(Scene this)")]
    public const string AddPartsToDrawBuckets  = "_ZN5Scene21AddPartsToDrawBucketsEv";
    // ---- the scene pipeline's own symbols ----
    /// <summary><c>LerpFloat::Lerped() const</c> @0x5f8fc0 -- the engine's interpolator, evaluated against its own
    /// <c>CWorldTimer</c> clock. Alloy calls it on <see cref="EngineLayout.GobScaleLerp"/> for each ancestor of an
    /// attached gob: the scale term <c>Scene::AddPartsToDrawBuckets</c> @0x4751d0 folds in and <c>Part::GetWorld</c>
    /// does not. Windows: name-exported <c>?Lerped@LerpFloat@@QEBAMXZ</c>.</summary>
    [Fn("float(LerpFloat this)")]
    public const string LerpFloatLerped = "_ZNK9LerpFloat6LerpedEv";
    /// <summary><c>g_fLODScaleFactor</c> @0x18aa14c (float) -- the LOD switch-distance multiplier
    /// <c>Gob::SetLODModel</c> reads. Alloy's chooser honours it, so the console variable keeps meaning what
    /// it says. Data symbol; read only.</summary>
    public const string LodScaleFactor = "g_fLODScaleFactor";

    /// <summary>The BSP visit callback's per-frame tile-part lists. meshbuckets/fadebuckets are
    /// <c>List&lt;Bucket&gt;</c> objects (CExoArrayList: items at +0, count at +8, alloc at +0xc) whose 16-byte
    /// {items, count} pairs live on the heap, one per texture id; the shadow and cap lists are single
    /// CExoArrayLists. A write past the 16-byte object lands on the decoder function pointers -- a crash.</summary>
    public const string MeshBuckets = "meshbuckets", FadeBuckets = "fadebuckets", CapBuckets = "capbuckets",
                        StaticShadowBucket = "staticshadowbucket", MeshShadowBucket = "meshshadowbucket";
    [Fn("ulong(IntPtr resman, IntPtr res)")]
    public const string ResManRelease      = "_ZN10CExoResMan7ReleaseEP4CRes";
    [Fn("int(IntPtr resman, IntPtr res, byte flag)")]
    public const string ResManReleaseObj   = "_ZN10CExoResMan16ReleaseResObjectEP4CResb";

    // the engine's OWN resource read, which is how a stock .shd must be fetched. CResHelper builds a
    // typed CRes subclass per resource type and the engine reads it back through that type -- registering a
    // bare CRes under someone else's resref is a type confusion that crashes the engine, not a leak. See
    // ShaderResource.Override's warning. GLRender's shader-source loader @0x4d2940 calls exactly these three,
    // in this order, and this replays that: AurResGet -> AurResGetData(size) -> AurResFree(handle).
    /// <summary><c>AurResGet(const char* name, const char* ext, int* size, bool)</c> @0x4332c0 -- opens a
    /// resource and pushes it on the <c>Resources</c> stack. Returns the handle and writes the byte count.
    /// The engine passes the extension WITH its dot (".shd") and true for the bool.</summary>
    [Fn("IntPtr(byte* name, byte* ext, int* size, byte push)")]
    public const string AurResGet = "_Z9AurResGetPKcS0_Pib";
    /// <summary><c>AurResGetData(int nBytes)</c> @0x432fe0 -- read that many bytes from the resource on TOP
    /// of the stack into its own buffer and return it. Stack-based, so the trio runs back to back with no
    /// engine call in between, exactly as @0x4d2940 does it.</summary>
    [Fn("byte*(int handle)")]
    public const string AurResGetData = "_Z13AurResGetDatai";
    /// <summary><c>AurResFree(void* handle)</c> @0x4335d0 -- pop and release. Called only on the path where
    /// the handle AND the size are non-zero; the engine's own loader does not free on the failure path, so
    /// neither do we.</summary>
    [Fn("void(IntPtr handle)")]
    public const string AurResFree = "_Z10AurResFreePv";
    [Fn("void(IntPtr res)")]
    public const string CResCtor           = "_ZN4CResC1Ev";
    [Fn("void(IntPtr res, int force)")]
    public const string CResDump           = "_ZN4CRes4DumpEi";

    // ---- the model load funnel, measured. All four are name-exported on nwmain.exe.
    //      Verified from the Linux decompilation: FindModel -> BinaryFindModel (the name cache) and, on a
    //      miss, IODispatcher::ReadSync -> AurResGet(name, ".mdl", 0, true) -> the AurGetResource slot,
    //      which is CAuroraInterface::GetResource. ----
    /// <summary><c>FindModel(const char*)</c> @0x44c2a0 -- the ONE funnel every model load goes through, and
    /// the engine's name cache: <c>BinaryFindModel</c> over the sorted global <c>Models</c> answers a hit with
    /// no I/O, a miss goes to <see cref="IoReadSync"/>. Recurses from inside the parse for a supermodel, so
    /// only the outermost call is one model asked for.</summary>
    [Fn("IntPtr(byte* name)")]
    public const string FindModel = "_Z9FindModelPKc";
    /// <summary><c>IODispatcher::ReadSync(const char*)</c> @0x4bf670 -- the miss path: one model file read plus its
    /// parse, returning a <c>MaxTree*</c>. It branches on the first byte <c>AurResGetDataBytes</c> hands back: 0 = the
    /// binary reader @0x4bee60 (which recurses here for the supermodel and demands every texture slot), anything else
    /// = the ASCII <c>dofile</c>, which reads the file a second time.</summary>
    [Fn("IntPtr(IntPtr dispatcher, byte* name)")]
    public const string IoReadSync = "_ZN12IODispatcher8ReadSyncEPKc";
    /// <summary><c>CAuroraInterface::GetResource(const char*, const char*, int*)</c> @0x1123fd0 -- STATIC (the MSVC
    /// export says <c>SA</c>), the <c>AurGetResource</c> slot <c>AurResGet</c> calls: the whole file read of a model.
    /// Its return is the resource bytes themselves, the same pointer <c>AurResGetDataBytes</c> hands back, so byte 0
    /// of it IS the binary/ASCII discriminator -- the cheapest place to read it.</summary>
    [Fn("byte*(byte* name, byte* ext, int* size)")]
    public const string AuroraGetResource = "_ZN16CAuroraInterface11GetResourceEPKcS1_Pi";
    /// <summary><c>SpawnPartsForTile(...)</c> @0x463450 -- the half of <c>Scene::SpawnTile</c> that loads a tile's
    /// models. Bracketed by <c>ModelZonesService</c> so a model read can be told apart from a placeable's or a
    /// creature's. Returns <c>Gob*</c> (the MSVC export carries the return type Itanium drops).</summary>
    [Fn("IntPtr(byte* resref, IntPtr pos, IntPtr rot, int id, int orientation, IntPtr parts)")]
    public const string SpawnPartsForTile = "_Z17SpawnPartsForTilePKcRK6VectorRK10QuaternioniiR4ListIP4PartE";
    // ---- the model file read. AurResGet's function-pointer slot AurGetResource @0x18b9aa0 IS
    //      CAuroraInterface::GetResource, so every .mdl the engine reads funnels through it, and AurResFree's
    //      AurReleaseResource slot is its pair. The pointer it answers with carries a 10-byte engine header
    //      (CAuroraModel::LoadModel @0x1134df0 writes restype 0x7d2 at ptr-10 and the owning CAuroraModel* at
    //      ptr-8, the same on Windows rva 0xf4a70), which ReleaseResource switches on -- so a buffer of ours
    //      leaves that header ZERO, and the engine's release is a no-op for it if our chain ever misses. ----
    /// <summary><c>CAuroraInterface::ReleaseResource(void*)</c> @0x1123b90 -- STATIC, the matching edge that
    /// <c>AurResFree</c> @0x4335d0 always reaches (<c>AurReleaseResource(res+0x68)</c>, the base pointer
    /// <see cref="AuroraGetResource"/> returned). Reads <c>*(ushort*)(ptr-10)</c> to pick the resource kind.</summary>
    [Fn("void(IntPtr data)")]
    public const string AuroraReleaseResource = "_ZN16CAuroraInterface15ReleaseResourceEPv";
    /// <summary><c>FindAnimation(Model*, const char*)</c> @0x497c30 -- the engine's own animation lookup: it walks the
    /// supermodel chain (<c>Model+0xa8</c>) answering the first model whose own <c>Animation*</c> array holds the name,
    /// then falls back to <c>"default"</c> in the TERMINAL model only. Each model owns its array, so the returned
    /// pointer identifies the owning model too. Windows rva 0x50f80 tail-recurses to the same answer.</summary>
    [Fn("IntPtr(IntPtr model, byte* name)")]
    public const string FindAnimation = "_Z13FindAnimationP5ModelPKc";
    /// <summary><c>FindAnimScale(Model*, Animation*)</c> @0x499b10 -- the product of <c>Model+0xcc</c> over
    /// every model in the chain BELOW the one whose array holds <paramref name="anim"/> (found by pointer
    /// identity). Takes no string, so CX can call it directly with the pointer
    /// <see cref="FindAnimation"/> answered. Windows rva 0x50ed0, same loads.</summary>
    [Fn("float(IntPtr model, IntPtr anim)")]
    public const string FindAnimScale = "_Z13FindAnimScaleP5ModelP9Animation";
    /// <summary><c>List&lt;Model*&gt; Models</c> @0x18da6f0 -- the engine's sorted model table, maintained by
    /// <c>BinaryInsertModel</c> @0x4481b0 and <c>BinarySearchModel</c> @0x448110: the items pointer at
    /// <see cref="EngineLayout.ListItems"/> and the count at <see cref="EngineLayout.ListItemCount"/>. Windows exports
    /// it as data too, with the same two offsets.</summary>
    public const string ModelTable = "Models";
    /// <summary><c>BinaryFindModel(const char*)</c> @0x448190 -- the model name cache, and nothing else:
    /// <c>BinarySearchModel</c> @0x448110 <c>strcasecmp</c>s <c>Model+0x10</c> over the sorted global
    /// <c>Models</c> @0x18da6f0 and reads no file. <c>FindModel</c> @0x44c2a0 calls it first and only loads on
    /// a zero, which is exactly what makes it the "the engine already has this one" test.</summary>
    [Fn("IntPtr(byte* name)")]
    public const string BinaryFindModel = "_Z15BinaryFindModelPKc";
    /// <summary><c>ExoLog::EmitStartupInfo()</c> @0x4df3a0 -- called once in <c>main()</c> immediately after
    /// <c>CClientExoApp::Initialize</c> (once all key tables, BIFs, HAKs, Override, Workshop, and <c>nwn.ini</c>
    /// aliases are mounted) and ahead of <c>BeginIntro</c> / GUI / audio init. Hooked for headless model compile.</summary>
    [Fn("void()")]
    public const string ExoLogEmitStartupInfo = "_ZN6ExoLog15EmitStartupInfoEv";
    /// <summary><c>CNWTileSet::GetTileData(int)</c> @0x5e10d0 -- the i-th <c>CNWTileData</c> of a loaded tileset
    /// (records of 0xb8 from <c>tileset+0x58</c> / Windows <c>+0x60</c>). Logs an EXOWARNING past the count, so
    /// callers stop at <see cref="EngineLayout.TileSetTileCount"/>.</summary>
    [Fn("IntPtr(CNWTileSet this, int id)")]
    public const string TileSetGetTileData = "_ZN10CNWTileSet11GetTileDataEi";
    /// <summary><c>CNWTileData::GetModelResRef()</c> @0x632a00 -- the tile's model resref, a <c>CResRef</c> (17
    /// bytes) returned BY VALUE out of <c>tiledata+0x10</c>; identical offset on Windows rva 0x2c5ea0, and the
    /// hidden buffer is ordered per OS by the <c>sret</c> declaration.</summary>
    [Fn("sret(CNWTileData this)")]
    public const string TileDataGetModelResRef = "_ZN11CNWTileData14GetModelResRefEv";

    // ---- the radial menu seam. The whole
    //      CRadialMenu surface is name-exported on Windows; the client roots are identified by vtable compare
    //      (the _ZTV / vftable rows below), never called by name. ----
    /// <summary><c>CRadialMenu::ActivateInternal()</c> @0x585010 -- the GUI-side half of <c>Activate</c>: LoadGraphics,
    /// CGuiPanel::Activate, static_nMenuDepth++, CaptureMouse, SetModal. Skipped by RadialService: at this point
    /// <c>this</c> is a fully built root (top ring filled, XY at +0x85c/+0x860) and no engine modality has been
    /// engaged, so there is nothing to release. <c>(this) -> void</c>.</summary>
    [Fn("void(CRadialMenu this)")]
    public const string RadialActivateInternal = "_ZN11CRadialMenu16ActivateInternalEv";
    /// <summary><c>CRadialMenu::CreateSubMenu(int slot)</c> @0x584790 -- materializes slot <c>i</c>'s child through its
    /// creator callback under the <see cref="GuiCurrentEventObject"/> bracket, stores it at m_pSubMenu[i] and bumps
    /// the child's refcount. Returns 1 if the child exists after the call. <c>(this, int) -> int</c>.</summary>
    [Fn("int(CRadialMenu this, int slot)")]
    public const string RadialCreateSubMenu = "_ZN11CRadialMenu13CreateSubMenuEi";
    /// <summary><c>CRadialMenu::RecursiveAutoDelete()</c> @0x583680 -- the teardown vanilla's <c>Deactivate</c> runs on
    /// the root: recurses into every materialized child, then virtual-deletes self when m_bAutoDelete and the
    /// refcount reaches 0. CX calls it on the root at dropdown close. <c>(this) -> int</c>.</summary>
    [Fn("int(CRadialMenu this)")]
    public const string RadialRecursiveAutoDelete = "_ZN11CRadialMenu19RecursiveAutoDeleteEv";
    /// <summary><c>CRadialMenu::static_nMenuDepth</c> (int) -- what <c>CGuiMan::InMenuMode</c> returns. Read-only
    /// sanity: stays 0 under the CX scheme because ActivateInternal never runs.</summary>
    public const string RadialMenuDepth = "_ZN11CRadialMenu17static_nMenuDepthE";
    /// <summary><c>CGuiObject::s_pCurrentEventObject</c> (CGuiObject*) -- the engine sets it to the menu around every
    /// creator and leaf callback (CreateSubMenu, HandleMenuAction) and restores it after; CX brackets its own
    /// invokes the same way.</summary>
    public const string GuiCurrentEventObject = "_ZN10CGuiObject21s_pCurrentEventObjectE";
    /// <summary><c>g_nCRadialMenu_ctorCounter</c> (int) -- MONOTONIC: the ctor @0x583460 is its only writer (one
    /// <c>addl $1</c> in the whole image; the dtor @0x583010 never touches it), so a delta counts constructions
    /// per open, not live instances (research §9.1). Exported by both builds.</summary>
    public const string RadialCtorCounter = "g_nCRadialMenu_ctorCounter";
    /// <summary>Root-kind vtables (Linux <c>_ZTV</c>; the object's vptr is the symbol + 0x10). The roots
    /// themselves are not exported on Windows -- the kind is a vptr compare against these, nothing is called.</summary>
    public const string VtCRadialMenu = "_ZTV11CRadialMenu";
    public const string VtCGuiCreatureMenu = "_ZTV16CGuiCreatureMenu";
    public const string VtCClientSpellMenu = "_ZTV16CClientSpellMenu";
    public const string VtCRadialSpellMenu = "_ZTV16CRadialSpellMenu";
    public const string VtCClientTrapMenu = "_ZTV15CClientTrapMenu";
    public const string VtCGuiItemMenu = "_ZTV12CGuiItemMenu";
    public const string VtCGuiPlaceableMenu = "_ZTV17CGuiPlaceableMenu";
    public const string VtCGuiDoorMenu = "_ZTV12CGuiDoorMenu";
    public const string VtCGuiQuickbarMenu = "_ZTV16CGuiQuickbarMenu";
    public const string VtCGuiChatWindowMenu = "_ZTV18CGuiChatWindowMenu";

    // --- self pins: the leaf handlers CX may invoke on a stand-in of the SELF root's menu object, i.e. the
    //     actions the self menu fires that read only the menu's target fields (+0x878 / +0x8b0 on CGuiCreatureMenu,
    //     +0x900 / +0x90c / +0x910 on CClientSpellMenu) or nothing at all. A persisted `self:<key>` row names one of
    //     these and nothing else; Windows twins paired by their SetEntryx tuples and bodies (docs/windows-symbols.md).
    /// <summary><c>CGuiCreatureMenu::RadialMenuUseFeat(long)</c> @0x73d540: toggle feats go to <c>PerformToggleMode</c>,
    /// the rest to <c>PerformFeat(feat, +0x878, +0x8b0)</c> or the targeting cursor when the target is self and the feat
    /// needs one. <c>(this, long) -> void</c>.</summary>
    public const string CreatureMenuUseFeat = "_ZN16CGuiCreatureMenu17RadialMenuUseFeatEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuEmote(long)</c> @0x73dc90: PlayAnimation on the +0x878 creature (self when
    /// it is not one) + the emote's quickchat. <c>(this, long)</c>.</summary>
    public const string CreatureMenuEmote = "_ZN16CGuiCreatureMenu15RadialMenuEmoteEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuToggleMode(long)</c> @0x73dac0: <c>PerformToggleMode(param)</c>. <c>(this, long)</c>.</summary>
    public const string CreatureMenuToggleMode = "_ZN16CGuiCreatureMenu20RadialMenuToggleModeEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuQuickChat(long)</c> @0x73d8d0: <c>PerformQuickChat(param)</c>. <c>(this, long)</c>.</summary>
    public const string CreatureMenuQuickChat = "_ZN16CGuiCreatureMenu19RadialMenuQuickChatEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuUseSkill(long)</c> @0x73c030: <c>PerformSkill(skill, +0x878)</c>, 10 = the
    /// search toggle. <c>(this, long)</c>.</summary>
    public const string CreatureMenuUseSkill = "_ZN16CGuiCreatureMenu18RadialMenuUseSkillEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuRest(long)</c> @0x73efb0: the rest send; reads nothing off <c>this</c>. <c>(this, long)</c>.</summary>
    public const string CreatureMenuRest = "_ZN16CGuiCreatureMenu14RadialMenuRestEl";
    /// <summary><c>CGuiCreatureMenu::RadialMenuCharacterSheet(long)</c> @0x73bd70: <c>ToggleCharSheet</c>; reads nothing off <c>this</c>.</summary>
    public const string CreatureMenuCharacterSheet = "_ZN16CGuiCreatureMenu24RadialMenuCharacterSheetEl";
    /// <summary><c>CClientSpellMenu::RadialMenuCast(long)</c> @0x6efb10: unpacks the spell key and calls
    /// <c>PerformCastSpell(spell, +0x90c, +0x900, slot, level, meta)</c>. <c>(this, long)</c>.</summary>
    public const string SpellMenuCast = "_ZN16CClientSpellMenu14RadialMenuCastEl";
    /// <summary><c>CClientSpellMenu::RadialMenuCastSpellLikeAbility(long)</c> @0x6efbc0. <c>(this, long)</c>.</summary>
    public const string SpellMenuCastSla = "_ZN16CClientSpellMenu30RadialMenuCastSpellLikeAbilityEl";
    /// <summary><c>CClientSpellMenu::RadialMenuUseFeat(long)</c> @0x6f0050: the feat leaves of the cast tree. <c>(this, long)</c>.</summary>
    public const string SpellMenuUseFeat = "_ZN16CClientSpellMenu17RadialMenuUseFeatEl";
    /// <summary><c>CClientSpellMenu::TargetIsValid(uint spell)</c> @0x6f0450: <c>spells.2da TargetType</c> masked by the
    /// menu's +0x918 against the +0x90c object's type (self / creature / ground / item / door / placeable / trigger);
    /// what the spell creators grey a leaf on. <c>(this, uint) -> ushort</c>.</summary>
    [Fn("ushort(CClientSpellMenu this, uint spell)")]
    public const string SpellMenuTargetIsValid = "_ZN16CClientSpellMenu13TargetIsValidEj";
    /// <summary><c>CGuiCreatureMenu::CGuiCreatureMenu(CNWCCreature*, Vector)</c> @0x73f110: the self root's ctor -- target
    /// id, associate fields and portrait off the creature, the vector at +0x8b0, quickbutton null, m_bAutoDelete 1.
    /// Itanium <c>(xmm0 = x|y, xmm1 = z, this, creature)</c>; Win64 <c>(this, creature, Vector*)</c>.</summary>
    public const string CreatureMenuCtor = "_ZN16CGuiCreatureMenuC1EP12CNWCCreature6Vector";
    /// <summary><c>CClientSpellMenu::CClientSpellMenu(Vector, uint target, CGuiQuickButton*, int build)</c> @0x6f1650:
    /// stores the target fields (only when the player creature has stats -- guard before calling), builds the class
    /// ring when <c>build</c> is set. Itanium <c>(xmm0 = x|y, xmm1 = z, this, target, btn, build)</c>; Win64
    /// <c>(this, Vector*, target, btn, build)</c>.</summary>
    public const string SpellMenuCtor = "_ZN16CClientSpellMenuC1E6VectorjP15CGuiQuickButtoni";

    // ---- CX Spellbook, Quickcast & Spell Radial ----

    /// <summary><c>CGuiInGame::ToggleSpellBook()</c> (Linux nm @0x671f10, Windows rva 0x6fc790): opens or closes
    /// the stock spellbook + memorization panels. Hooked by CX Spellbook to present the CX window instead.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string ToggleSpellBook = "_ZN10CGuiInGame15ToggleSpellBookEv";
    /// <summary><c>CNWCMessage::SendPlayerToServerSpellMemorize</c> (Linux nm @0x803b80, Windows rva 0x7c3870):
    /// major 0x06 minor 0x10.</summary>
    [Fn("void(IntPtr msg, byte multiClass, uint spellId, byte slotIndex, byte domainLevel, byte metaType)")]
    public const string SendSpellMemorize = "_ZN11CNWCMessage31SendPlayerToServerSpellMemorizeEhjhhh";
    /// <summary><c>CNWCMessage::SendPlayerToServerSpellUnMemorize</c> (Linux nm @0x803d30, Windows rva 0x7c3960):
    /// major 0x06 minor 0x11.</summary>
    [Fn("void(IntPtr msg, byte multiClass, byte spellLevel, byte slotIndex)")]
    public const string SendSpellUnmemorize = "_ZN11CNWCMessage33SendPlayerToServerSpellUnMemorizeEhhh";
    /// <summary><c>CNWCCreature::PerformCastSpell</c> (Linux nm @0x728a90, Windows rva 0x804d00): direct cast at
    /// target/position without entering cursor target mode.</summary>
    [Fn("void(CNWCCreature this, uint spellId, uint targetOid, VectorArg pos, byte classIdx, byte domainLevel, byte metaMagic, int spontaneous)")]
    public const string PerformCastSpell = "_ZN12CNWCCreature16PerformCastSpellEjj6Vectorhhhi";
    /// <summary><c>CNWCCreature::PerformCastSpellLikeAbility</c> (Linux nm @0x728ba0, Windows rva 0x804e20).</summary>
    [Fn("void(CNWCCreature this, uint spellId, byte casterLevel, uint targetOid, VectorArg pos)")]
    public const string PerformCastSla = "_ZN12CNWCCreature27PerformCastSpellLikeAbilityEjhj6Vector";
    /// <summary><c>CNWCCreature::PerformFeat(int feat, uint target, Vector*)</c> (Linux nm @0x7280a0, Windows rva
    /// 0x805310): sends the use-feat input, the feat id in the low word and its sub-feat in the high one. The
    /// position is a pointer on both ABIs.</summary>
    [Fn("void(CNWCCreature this, int feat, uint targetOid, IntPtr pos)")]
    public const string PerformFeat = "_ZN12CNWCCreature11PerformFeatEijP6Vector";
    /// <summary><c>CNWRules::GetMetaMagicLevelCost(uchar)</c>: live ruleset.2da metamagic slot cost (signed byte).</summary>
    [Fn("byte(CNWRules this, byte meta)")]
    public const string RulesMetaMagicCost = "_ZN8CNWRules21GetMetaMagicLevelCostEh";
    /// <summary><c>CNWRules::GetFeat(ushort featId)</c>: returns live <c>CNWFeat*</c> from <c>feat.2da</c> or null (Linux nm @0x11af4d0, Windows export rva 0x2a3bd0).</summary>
    [Fn("IntPtr(CNWRules this, ushort featId)")]
    public const string RulesGetFeat = "_ZN8CNWRules7GetFeatEt";
    /// <summary><c>CNWClass::LoadFeatsTable(CExoString table, CNWRules*)</c> (Linux nm @0x11a5e40, Windows export rva 0x29a9a0): fills
    /// a class's feat list from its <c>cls_feat_*.2da</c>. The name crosses as a pointer on both ABIs, and on Windows the
    /// callee destroys it.</summary>
    [Fn("void(CNWClass this, IntPtr table, CNWRules rules)")]
    public const string ClassLoadFeatsTable = "_ZN8CNWClass14LoadFeatsTableE10CExoStringP8CNWRules";
    /// <summary><c>CNWSpell::GetSpellLevel(uchar classId)</c>: handles custom classes.2da spell table columns.</summary>
    [Fn("byte(CNWSpell this, byte classId)")]
    public const string SpellGetLevel = "_ZN8CNWSpell13GetSpellLevelEh";
    /// <summary><c>CNWCCreatureStats::GetSpellMinAbilityMet(uchar multiClass, uchar level)</c> (returns <c>bool</c>).</summary>
    [Fn("byte(CNWCCreatureStats this, byte multiClass, byte level)")]
    public const string StatsSpellMinAbilityMet = "_ZN17CNWCCreatureStats21GetSpellMinAbilityMetEhh";
    /// <summary><c>CNWCCreatureStats::GetSpellGainWithBonus(uchar multiClass, uchar level)</c> (Linux nm @0x749930,
    /// Windows rva 0x7f6b20): live spell gain including <c>cls_spgn_*.2da</c>, prestige caster progression, and bonuses.</summary>
    [Fn("byte(CNWCCreatureStats this, byte multiClass, byte level)")]
    public const string StatsSpellGainWithBonus = "_ZN17CNWCCreatureStats21GetSpellGainWithBonusEhh";
    /// <summary><c>CGuiSpellActionTarget::CGuiSpellActionTarget()</c> (Linux nm @0x6e7e00, Windows rva 0x704290).</summary>
    [Fn("IntPtr(IntPtr self)")]
    public const string SpellActionTargetCtor = "_ZN21CGuiSpellActionTargetC2Ev";
    /// <summary><c>CGuiSpellActionTarget::ActivateActionTarget(long packed, CResRef icon, int isSla)</c>
    /// (Linux nm @0x6e8400, Windows rva 0x704500): enters native spell/AoE targeting cursor.</summary>
    public const string SpellActionTargetActivate = "_ZN21CGuiSpellActionTarget20ActivateActionTargetEl7CResRefi";
    /// <summary><c>CSpellInfoPanel::CSpellInfoPanel(uint spellId)</c> (Linux nm @0x988b10, Windows rva 0x9c3680):
    /// constructs the native spell examine modal panel.</summary>
    [Fn("IntPtr(IntPtr self, uint spellId)")]
    public const string SpellInfoPanelCtor = "_ZN15CSpellInfoPanelC2Ej";
    /// <summary><c>CGuiModalPanel::Activate()</c> (Linux nm @0x587bb0, Windows rva 0x1fbe40):
    /// activates a modal panel such as <c>CSpellInfoPanel</c>.</summary>
    [Fn("void(IntPtr self)")]
    public const string ModalPanelActivate = "_ZN14CGuiModalPanel8ActivateEv";

    // --- item-root composite icons. The icon subclasses are told apart by vptr; the PLT layer's texture is
    //     found by the same (name, scheme) hash the engine's own ReplaceTexturePLT keys it under.
    /// <summary><c>AurTextureFind(const char* name, const char* pltName, int* scheme, int count, bool byName)</c>
    /// @0x488b90 (Windows rva 0xe7560) -- the resman's texture lookup WITHOUT the create. With a pltName and
    /// <c>byName == false</c> it takes the same hashed path <c>AurTextureGet</c> uses for a tinted PLT, so a call with
    /// the icon's own (resref, scheme) finds that texture or null. Returns a BORROWED pointer -- see <see cref="AurTex"/>.</summary>
    [Fn("IntPtr(byte* name, byte* plt, int* scheme, int count, byte byName)")]
    public const string AurTextureFind = "_Z14AurTextureFindPKcS0_Piib";
    /// <summary>Icon-kind vtables (Linux <c>_ZTV</c>; the object's vptr is the symbol + 0x10). Any vptr not listed is
    /// the plain kind (<c>CGuiIcon</c>, <c>CSpellIcon</c>: every subclass keeps the resref at +0x8); these three change
    /// what a draw is: one PLT texture, three plain textures, up to six PLT textures.</summary>
    public const string VtCLayeredIcon = "_ZTV12CLayeredIcon";
    /// <inheritdoc cref="VtCLayeredIcon"/>
    public const string VtCCompositeIcon = "_ZTV14CCompositeIcon";
    /// <inheritdoc cref="VtCLayeredIcon"/>
    public const string VtCArmorIcon = "_ZTV10CArmorIcon";
    /// <summary><c>CGuiIcon::GetIconModel()</c> @0x58cfa0 -- the icon's model, built on the first call (a PLT icon's
    /// <c>CreateCopyIconModel</c> runs <c>ReplaceTexturePLT</c>, which mints the tinted texture) and kept at
    /// <c>+0x30</c> until <c>~CGuiIcon</c> purges it. The stock grid builds models only for its resident page's icon
    /// COPIES, so a PLT item on another page has no texture until a call here on the item's own icon builds one.</summary>
    [Fn("IntPtr(IntPtr icon)")]
    public const string GuiIconGetIconModel = "_ZN8CGuiIcon12GetIconModelEv";

    /// <summary><c>CExoResMan::AddManifest(Hash::SHA1 const&amp;, unsigned priority)</c> @0x53bae0 -- the one place a
    /// NWSync manifest becomes a search source: it copies the hash's hex text out of <c>sha1+0x15</c> and calls
    /// <c>AddKeyTable(priority, hex, 5, 0, null)</c>, so the kind-5 key table's NAME is that hex. Hooked, not called --
    /// it is the main-thread edge saying which manifest is live. <c>(this, SHA1 const*, uint) -&gt; int</c>.</summary>
    [Fn("int(IntPtr resman, IntPtr sha1, uint priority)")]
    public const string ResManAddManifest = "_ZN10CExoResMan11AddManifestERKN4Hash4SHA1Ej";
    /// <summary><c>CExoResMan::RemoveManifest(Hash::SHA1 const&amp;)</c> @0x537440 -- the matching edge, same hex read
    /// then <c>RemoveKeyTable(hex, 5, 1)</c>. <c>(this, SHA1 const*) -&gt; int</c>.</summary>
    [Fn("int(IntPtr resman, IntPtr sha1)")]
    public const string ResManRemoveManifest = "_ZN10CExoResMan14RemoveManifestERKN4Hash4SHA1E";
    /// <summary><c>sqlite3_open_v2(path, &amp;db, flags, vfs)</c>. Alloy opens the NWSync DBs READ-ONLY on its own
    /// connection, on the worker thread that uses it. The client links SQLite 3.45.3 (THREADSAFE=1) statically and
    /// name-exports its C API on both binaries; zstd is unexported on Windows and anchored (see the <c>_win</c> rows).</summary>
    [Fn("int(byte* path, IntPtr* db, int flags, byte* vfs)")]
    public const string Sqlite3OpenV2 = "sqlite3_open_v2";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr db)")]
    public const string Sqlite3CloseV2 = "sqlite3_close_v2";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr db, byte* sql, int nByte, IntPtr* stmt, byte** tail)")]
    public const string Sqlite3PrepareV2 = "sqlite3_prepare_v2";
    /// <summary><c>sqlite3_exec</c> -- used ONLY by the self-check, to build its own fixture DBs.</summary>
    [Fn("int(IntPtr db, byte* sql, IntPtr cb, IntPtr arg, byte** err)")]
    public const string Sqlite3Exec = "sqlite3_exec";
    /// <summary><c>sqlite3_busy_timeout(db, ms)</c>. The engine writes these DBs from its own task threads, so the
    /// reader sets this explicitly to 0: a locked DB is a counted miss, never a stalled worker.</summary>
    [Fn("int(IntPtr db, int ms)")]
    public const string Sqlite3BusyTimeout = "sqlite3_busy_timeout";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt, int idx, byte* text, int n, IntPtr dtor)")]
    public const string Sqlite3BindText = "sqlite3_bind_text";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt, int idx, int v)")]
    public const string Sqlite3BindInt = "sqlite3_bind_int";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt)")]
    public const string Sqlite3Step = "sqlite3_step";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt)")]
    public const string Sqlite3Reset = "sqlite3_reset";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt)")]
    public const string Sqlite3Finalize = "sqlite3_finalize";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("byte*(IntPtr stmt, int col)")]
    public const string Sqlite3ColumnText = "sqlite3_column_text";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("void*(IntPtr stmt, int col)")]
    public const string Sqlite3ColumnBlob = "sqlite3_column_blob";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("int(IntPtr stmt, int col)")]
    public const string Sqlite3ColumnBytes = "sqlite3_column_bytes";
    /// <summary><c>sqlite3_threadsafe()</c> -- the compile-time mode, asserted once. The binaries carry
    /// <c>THREADSAFE=1</c> (serialized), so a private connection per thread is sound.</summary>
    [Fn("int()")]
    public const string Sqlite3ThreadSafe = "sqlite3_threadsafe";
    /// <inheritdoc cref="Sqlite3OpenV2"/>
    [Fn("byte*(IntPtr db)")]
    public const string Sqlite3ErrMsg = "sqlite3_errmsg";
    /// <summary><c>ZSTD_createDCtx()</c> -- one context per reader, never freed, exactly as the engine's own
    /// <c>ZstdCompressionProvider::DecompressBuffer</c> @0x649270 keeps one in thread-local storage.</summary>
    [Fn("IntPtr()")]
    public const string ZstdCreateDCtx = "ZSTD_createDCtx";
    /// <summary><c>ZSTD_decompressDCtx(dctx, dst, dstCap, src, srcSize)</c> -- returns the produced size, or an
    /// error code far larger than any real size, so comparing against the expected length is the check.</summary>
    [Fn("nuint(IntPtr dctx, void* dst, nuint dstCap, void* src, nuint srcSize)")]
    public const string ZstdDecompressDCtx = "ZSTD_decompressDCtx";

    // ---- the exosound seams (docs/audio.md). The whole of exosound is a
    //      shared-engine library, so every one of these is name-exported on Windows. ----
    /// <summary><c>CExoSoundInternal::PlaySourceOn3DVoice(CExoSoundSourceInternal*, C3DVoice*)</c> @0x577dc0 -- decodes
    /// the WAV, fills the voice's AL buffer and source, and ends in <c>alSourcePlay</c>. The Steam Audio path
    /// brackets it: the source's authored near/far, variance and group ride to the play shim on this thread.</summary>
    [Fn("void(CExoSoundInternal this, CExoSoundSourceInternal source, C3DVoice voice)")]
    public const string SoundPlayOn3DVoice = "_ZN17CExoSoundInternal19PlaySourceOn3DVoiceEP23CExoSoundSourceInternalP8C3DVoice";
    /// <summary><c>CExoSoundInternal::PlaySourceOn2DVoice(CExoSoundSourceInternal*, C2DVoice*)</c> @0x5780e0 -- the
    /// same shape for a non-positional source. A placed sound object that is not Positional plays here (group 2,
    /// Looping_AreaWide_Ambients, when it loops) and, being 2D, is never range-culled: it plays area-wide at
    /// constant volume. It still carries the object's position and its authored min/max distance.</summary>
    [Fn("void(CExoSoundInternal this, CExoSoundSourceInternal source, C2DVoice voice)")]
    public const string SoundPlayOn2DVoice = "_ZN17CExoSoundInternal19PlaySourceOn2DVoiceEP23CExoSoundSourceInternalP8C2DVoice";
    /// <summary><c>CExoSoundSourceInternal::SetPosition(Vector)</c> @0x576860 -- stores the world position and, for a
    /// playing 3D voice, forwards it to AL with z NEGATED (<c>xorps</c> with the sign mask @0x5768b4) while the play
    /// path forwards it as is: the stored vector is the one to trust.</summary>
        [Fn("void(CExoSoundSourceInternal this, VectorArg pos)")]
    public const string SoundSourceSetPosition = "_ZN23CExoSoundSourceInternal11SetPositionE6Vector";
    /// <summary><c>CExoSound::SetEnvironment(unsigned char)</c> @0x574ea0 -- the area's <c>EnvAudio</c> row of
    /// soundeax.2da, once per area from <c>CNWCArea::StartSounds</c> (its only caller); the OpenAL backend drops it.</summary>
    [Fn("void(IntPtr sound, byte row)")]
    public const string SoundSetEnvironment = "_ZN9CExoSound14SetEnvironmentEh";
    /// <summary><c>CExoSoundInternal::Initialize(CExoString, unsigned char n2D, unsigned char n3D)</c> @0x57c4c0 -- the
    /// voice budget (16 + 16 from <c>InitializeSoundOptions</c>, clamped to 8..64 inside). The by-value
    /// <c>CExoString</c> crosses as a pointer on both ABIs (Itanium: non-trivial, so by invisible reference; Win64:
    /// over 8 bytes, so a caller-made copy the callee destroys) -- forwarded untouched, never read.</summary>
    [Fn("int(IntPtr sound, IntPtr provider, byte n2d, byte n3d)")]
    public const string SoundInitialize = "_ZN17CExoSoundInternal10InitializeE10CExoStringhh";
    /// <summary><c>CExoSoundSourceInternal::Play(int, int)</c> (Linux @0x579590, Windows rva 0x1df2e0) -- demands the
    /// wave resource and starts voice playback; hooked by <c>WaveAsync</c> to defer looping/out-of-range BMU MP3
    /// sources until background decoding completes.</summary>
    [Fn("uint(IntPtr src, int fromList, int resume)")]
    public const string SoundSrcInternalPlay = "_ZN23CExoSoundSourceInternal4PlayEii";
    /// <summary><c>CExoSoundSourceInternal::GetWithinRangeOfListener()</c> (Linux @0x5766f0, Windows rva 0x1dc500).</summary>
    [Fn("int(IntPtr src)")]
    public const string SoundSrcInternalWithinRange = "_ZN23CExoSoundSourceInternal24GetWithinRangeOfListenerEv";
    /// <summary><c>CExoSoundInternal::AddToNonPlayingLoopingList(CExoSoundSourceInternal*)</c> (Linux @0x578e50, Windows rva 0x1db2d0).</summary>
    [Fn("void(IntPtr sound, IntPtr src)")]
    public const string SoundAddNonPlayingLooping = "_ZN17CExoSoundInternal26AddToNonPlayingLoopingListEP23CExoSoundSourceInternal";
    /// <summary><c>CExoSoundSource::SetResRef(CResRef const&amp;, int)</c> (Linux @0x575000, Windows rva 0x1da1c0) --
    /// binds a wave resref to a sound source; hooked by <c>WaveAsync</c> to start background BMU MP3 prefetching.</summary>
    [Fn("void(IntPtr src, ResRef* resref, int setAuto)")]
    public const string SoundSourceSetResRef = "_ZN15CExoSoundSource9SetResRefERK7CResRefi";
    /// <summary>Stateless OpenMP3 decoder routines exported by both clients, invoked on <c>WaveAsync</c>'s worker
    /// thread to decode <c>BMU V1.0</c> MP3 audio into standard RIFF/WAVE PCM off the main thread.</summary>
    [Fn("void(IntPtr lib)")]
    public const string OpenMp3LibCtor = "_ZN15OpenMP3_LibraryC1Ev";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("void(IntPtr iter, IntPtr lib, byte* data, uint size)")]
    public const string OpenMp3IterCtor = "_ZN16OpenMP3_IteratorC1ERK15OpenMP3_LibraryPKhj";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("byte(IntPtr iter, IntPtr frame)")]
    public const string OpenMp3IterGetNext = "_ZN16OpenMP3_Iterator7GetNextER13OpenMP3_Frame";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("void(IntPtr dec, IntPtr lib)")]
    public const string OpenMp3DecCtor = "_ZN15OpenMP3_DecoderC1ERK15OpenMP3_Library";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("uint(IntPtr dec, IntPtr frame, float* samples)")]
    public const string OpenMp3DecProcess = "_ZN15OpenMP3_Decoder12ProcessFrameERK13OpenMP3_FramePA1152_f";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("void(IntPtr frame)")]
    public const string OpenMp3FrameCtor = "_ZN13OpenMP3_FrameC1Ev";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("uint(IntPtr frame)")]
    public const string OpenMp3FrameGetMode = "_ZNK13OpenMP3_Frame7GetModeEv";
    /// <inheritdoc cref="OpenMp3LibCtor"/>
    [Fn("uint(IntPtr frame)")]
    public const string OpenMp3FrameGetSampleRate = "_ZNK13OpenMP3_Frame13GetSampleRateEv";
    /// <summary><c>CExoStreamingSoundSource::FadeAndStop(unsigned int ms)</c> @0x574450 -- every music/ambient track
    /// change goes through it (PlayMusic(0), PlayAmbientSound(0), battle, truncated, day/night): the fade-out that the
    /// next track waits on, since <c>PlayX(1)</c> only starts once <c>IsPlaying()</c> is 0. Main thread.</summary>
    [Fn("void(CExoStreamingSoundSource this, uint ms)")]
    public const string StreamFadeAndStop = "_ZN24CExoStreamingSoundSource11FadeAndStopEj";
    /// <summary><c>CExoStreamingSoundSource::CExoStreamingSoundSource(Type)</c> @0x574240 -- the 8-byte handle; it
    /// makes its Internal through <c>Reset(type)</c>. CNWCAmbientSound builds both of its streams as Type 0.</summary>
    [Fn("void(CExoStreamingSoundSource this, int type)")]
    public const string StreamCtor = "_ZN24CExoStreamingSoundSourceC1ENS_4TypeE";
    /// <summary><c>CExoStreamingSoundSource::Reset(Type)</c> @0x5741c0 -- deletes the Internal (and the whole file it
    /// holds) and makes a virgin one.</summary>
    [Fn("void(CExoStreamingSoundSource this, int type)")]
    public const string StreamReset = "_ZN24CExoStreamingSoundSource5ResetENS_4TypeE";
    /// <summary><c>CExoStreamingSoundSource::StartFade(FadeType, unsigned int ms, u8 from, u8 to)</c> @0x5744c0 --
    /// type 1 ramps and keeps playing; <c>CExoSoundInternal::Render</c> ticks it on the main thread.</summary>
    [Fn("void(CExoStreamingSoundSource this, int type, uint ms, byte from, byte to)")]
    public const string StreamStartFade = "_ZN24CExoStreamingSoundSource9StartFadeENS_8FadeTypeEjhh";
    /// <summary><c>CExoStreamingSoundSource::IsPlaying()</c> @0x5742b0 -- nonzero while its AL source plays,
    /// including through a fade-out.</summary>
    [Fn("int(CExoStreamingSoundSource this)")]
    public const string StreamIsPlaying = "_ZN24CExoStreamingSoundSource9IsPlayingEv";
    /// <summary><c>CExoStreamingSoundSource::Stop()</c> @0x574430.</summary>
    [Fn("void(CExoStreamingSoundSource this)")]
    public const string StreamStop = "_ZN24CExoStreamingSoundSource4StopEv";
    /// <summary><c>CExoStreamingSoundSource::GetVolume()</c> @0x574410 -- the set volume (0..127), not the faded one.</summary>
    [Fn("byte(CExoStreamingSoundSource this)")]
    public const string StreamGetVolume = "_ZN24CExoStreamingSoundSource9GetVolumeEv";
    /// <summary><c>CExoStreamingSoundSource::SetVolume(u8)</c> @0x5743e0 -- the set volume (0..127); the gain it gives OpenAL
    /// is that times the volume of the stream's own category.</summary>
    [Fn("void(CExoStreamingSoundSource this, byte volume)")]
    public const string StreamSetVolume = "_ZN24CExoStreamingSoundSource9SetVolumeEh";
    /// <summary><c>CExoStreamingSoundSource::SetLooping(int)</c> @0x5743a0 -- per Internal, and CNWCAmbientSound sets
    /// it once at construction (music 0, ambient 1), so a swapped-in Internal needs it again.</summary>
    [Fn("void(CExoStreamingSoundSource this, int loop)")]
    public const string StreamSetLooping = "_ZN24CExoStreamingSoundSource10SetLoopingEi";
    /// <summary><c>CExoSoundInternal::ShutDown()</c> @0x677a80 -- the engine's sound teardown: it destroys every
    /// voice and then <c>alcDestroyContext</c>, so it is the last moment AL still works. Its only caller is
    /// <c>~CExoSoundInternal</c>, itself only reached from <c>CExoSound::~CExoSound</c>, so it fires once.</summary>
    [Fn("void(CExoSoundInternal this)")]
    public const string SoundShutDown = "_ZN17CExoSoundInternal8ShutDownEv";
    /// <summary><c>g_ExoSoundStreamThread</c> @0x19e75e0 -- the <c>CExoSoundStreamThread</c> OBJECT (not a pointer),
    /// constructed at static init. Its detached thread runs while <see cref="EngineLayout.StreamThreadStop"/> is
    /// zero, and nothing writes that flag before the destructor <c>atexit</c> runs.</summary>
    public const string ExoSoundStreamThread = "g_ExoSoundStreamThread";

    // ---- the CX inventory screen. Every client
    //      GUI / CNWCMessage class here is unexported on Windows -> At() + an `rva` line; only
    //      CNWBaseItemArray (shared engine) is a name export. Each RVA below was read from the Windows body,
    //      not pattern-matched: the addresses in the decompiled bodies cross-check each other. ----
    /// <summary><c>CPanelInventory::SetInventoryVisible(int show, int notifyServer, uint oid)</c> @0x68e760 (Windows rva
    /// 0x857cd0) -- the one funnel every inventory open and close goes through: <c>show == 0</c> tears the container
    /// sub-panel down first, <c>show != 0</c> registers the popup and fills the labels. A skip must still do the
    /// <c>notifyServer</c> tail, <see cref="SendGuiInvStatus"/>, or the server stops pushing repository updates.</summary>
    [Fn("void(CPanelInventory this, int show, int notifyServer, uint oid)")]
    public const string InvSetInventoryVisible = "_ZN15CPanelInventory19SetInventoryVisibleEiij";
    /// <summary><c>CPanelInventory::ToggleDisplay()</c> @0x68e8e0 (Windows rva 0x858050) -- the inventory toggle the key, store
    /// setup, level-up and possessing a familiar call: hides a shown panel, else refuses a possessed familiar or shows it.
    /// Windows inlines <see cref="InvSetInventoryVisible"/> into it, so none of them reaches that hook there.</summary>
    [Fn("void(CPanelInventory this)")]
    public const string InvToggleDisplay = "_ZN15CPanelInventory13ToggleDisplayEv";
    /// <summary><c>CGuiInGame::HandleInvButton()</c> @0x66fea0 (Windows rva 0x6f8310) -- the inventory key, from
    /// <c>HandleInputEvent</c> alone: a container open sends <c>UseObject</c>, else it calls <see cref="InvToggleDisplay"/>,
    /// whose other callers (store setup, level-up, possessing a familiar) are not the key.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string InvHandleInvButton = "_ZN10CGuiInGame15HandleInvButtonEv";
    /// <summary><c>CGuiInGame::CloseGUIsForLevelup()</c> @0x672090 (Windows rva 0x6f6ea0) -- from <c>BeginLevelUp</c>: toggles
    /// each inventory panel registered as a popup (+0xa8, Windows +0xa0) shut, then the spell book.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string InvCloseForLevelup = "_ZN10CGuiInGame19CloseGUIsForLevelupEv";
    /// <summary><c>CNWCMessage::SendPlayerToServerInput_PossessFamiliar()</c> @0x804290 (Windows rva 0x7bff40), major 6 minor
    /// 0x13 -- toggles a shown inventory panel shut before it sends.</summary>
    [Fn("void(IntPtr msg)")]
    public const string SendPossessFamiliar = "_ZN11CNWCMessage39SendPlayerToServerInput_PossessFamiliarEv";
    /// <summary><c>CNWRules::GetRulesetIntEntry(ulong key, int fallback)</c> @0x11b02e0 -- a ruleset.2da entry by the
    /// FNV-1a-64 hash of its name, or <c>fallback</c>.</summary>
    [Fn("int(CNWRules this, ulong key, int fallback)")]
    public const string RulesetIntEntry = "_ZN8CNWRules18GetRulesetIntEntryEmi";
    /// <summary><c>CPanelInventory::SetCharacterData(uint oid)</c> @0x68d810 (Windows rva 0x856fa0) -- fills the five
    /// labels (name, gold, weight, max weight, AC) from the creature. Safe on a HIDDEN panel: it reads no visibility
    /// field, registers no popup, sends nothing and allocates no widget. Pass ONLY the player's own id -- a FOREIGN
    /// oid clears the panel's "this is mine" flag and permanently strips the gold widgets off it.</summary>
    [Fn("void(CPanelInventory this, uint oid)")]
    public const string InvSetCharacterData = "_ZN15CPanelInventory16SetCharacterDataEj";
    /// <summary><c>CPanelInventory::GetEquipSlot(int slotMask)</c> @0x78d6f0 (Windows rva 0x855b10) -- the paper doll's box
    /// for one slot mask, null for a mask none of the 14 boxes takes. Only the server's slot update fills or empties a
    /// box, and closing the inventory clears them all.</summary>
    [Fn("CGuiInvbox(CPanelInventory this, int slotMask)")]
    public const string InvGetEquipSlot = "_ZN15CPanelInventory12GetEquipSlotEi";
    /// <summary><c>PlayGuiSound(CResRef, uint)</c> @0x57fe00 -- a one-shot interface sound (group 9), the one the stock
    /// inventory plays for <c>gui_cannotequip</c> with 0. The resref crosses by value: <see cref="CX.Engine.ResRefArg"/>.</summary>
    [Fn("void(ResRefArg sound, uint arg)")]
    public const string PlayGuiSound = "_Z12PlayGuiSound7CResRefj";
    /// <summary><c>CGuiMultiInvbox::HandleDoubleClick(CNWCItem*)</c> @0x690300 (Windows rva 0x8801b0) -- the stock grid's
    /// double-click: a container base item is <c>UseObject</c>ed, else the player's item opens the target cursor of its
    /// first cast-spell property. The body reads nothing of the box.</summary>
    [Fn("void(CGuiContainer this, CNWCItem item)")]
    public const string InvboxHandleDoubleClick = "_ZN15CGuiMultiInvbox17HandleDoubleClickEP8CNWCItem";
    /// <summary><c>GameCameraHitCheck(int x, int y, Vector* out, CHitInfo* info)</c> @0x63a270 (Windows rva 0x6d7f50) -- the
    /// world under a GUI-space point (SDL x, <c>GuiManVpH - y</c>) through the module camera: what
    /// <c>CGuiDragSource::HandleLMouseUp</c> asks when a drag ends over no GUI object. Sets <c>info+0x20 = 1</c>, then
    /// the camera's pick fills the kind (1 ground, 2 gob), the point and the gob. The return is unused (void on Windows).</summary>
    [Fn("void(int x, int y, IntPtr outPoint, CHitInfo info)")]
    public const string GameCameraHitCheck = "_Z18GameCameraHitCheckiiP6VectorP8CHitInfo";
    /// <summary><c>int GetGameobjectHit(CHitInfo&amp;, CNWCObject**)</c> @0x65dfd0 (Windows rva 0x6ed4e0) -- the game object
    /// behind a gob hit, and its type: 2 for ground (no object), 6 an item (the object is <c>item+0x48</c>, its
    /// <c>CNWCObject</c> base), 5 a creature, 9 a placeable, 0 nothing.</summary>
    [Fn("int(CHitInfo info, IntPtr* obj)")]
    public const string GetGameobjectHit = "_Z16GetGameobjectHitR8CHitInfoPP10CNWCObject";
    /// <summary><c>..._BarterStartBarter(uint creature, uint item)</c> @0x806400 (rva 0x7ba3f0), major 35 minor 1 -- a
    /// backpack item dropped on another creature (<c>CGuiInvbox::HandleDropAsSource</c>).</summary>
    [Fn("void(IntPtr msg, uint creature, uint item)")]
    public const string SendBarterStart = "_ZN11CNWCMessage35SendPlayerToServerBarterStartBarterEjj";
    /// <summary><c>..._BarterAddItem(uint item, uchar x, uchar y)</c> @0x806530 (rva 0x7ba0f0), major 35 minor 5 -- a
    /// backpack item offered at a cell of the player's side, 0xff, 0xff for the server to pick.</summary>
    [Fn("void(IntPtr msg, uint item, byte x, byte y)")]
    public const string SendBarterAddItem = "_ZN11CNWCMessage31SendPlayerToServerBarterAddItemEjhh";
    /// <summary><c>..._BarterRemoveItem(uint item, uchar x, uchar y)</c> @0x806600 (rva 0x7ba340), major 35 minor 6 -- an
    /// offered item taken back to a backpack cell (<c>CGuiInvRepository::ProcessItemDrop</c>'s 'Bart' source); the server
    /// finds another cell when it does not fit there, and 0xff, 0xff asks it to.</summary>
    [Fn("void(IntPtr msg, uint item, byte x, byte y)")]
    public const string SendBarterRemoveItem = "_ZN11CNWCMessage34SendPlayerToServerBarterRemoveItemEjhh";
    /// <summary><c>..._Input_UseItem(uint item, uchar, uchar, uint target, Vector)</c> @0x7ffa10 (rva 0x7c0610), major 6
    /// minor 9 -- a potion dropped on the player (vanilla passes 0, 0xff, the creature, a zero vector).</summary>
    [Fn("void(IntPtr msg, uint item, byte a, byte b, uint target, VectorArg pos)")]
    public const string SendInputUseItem = "_ZN11CNWCMessage31SendPlayerToServerInput_UseItemEjhhj6Vector";
    /// <summary><c>..._Gold_TransferGold(uint target, Vector pos, int amount, int, uchar, uchar)</c> @0x804a50 (rva
    /// 0x7bdc70), major 8 -- minor 0x16 with the point when <c>target</c> is INVALID (the ground), else minor 0x0a to
    /// the object. The stock gold drop passes 0, 0, 0 for the tail.</summary>
    [Fn("void(IntPtr msg, uint target, VectorArg pos, int amount, int flag, byte a, byte b)")]
    public const string SendGoldTransfer = "_ZN11CNWCMessage35SendPlayerToServerGold_TransferGoldEj6Vectoriihh";
    /// <summary><c>CGuiQuickButton::SetButtonItem(uint item, int, int)</c> @0x6b1270 (Windows rva 0x867760) -- what the
    /// quick button's own drop handler does with an item dragged from the backpack or a slot: <c>(item, 0xff00ff, 0)</c>. It
    /// refuses with the engine's own feedback, pairs two dual-wieldable weapons, and sends
    /// <c>SendButtonUpdateToServer</c> itself.</summary>
    [Fn("void(IntPtr button, uint item, int prop, int force)")]
    public const string QuickButtonSetItem = "_ZN15CGuiQuickButton13SetButtonItemEjii";
    /// <summary><c>CPanelQuickBar::ClickButton(uchar slot)</c> @0x6aeab0 (Windows rva 0x85c3b0): the quickbar keybinds'
    /// one funnel from <c>HandleInputEvent</c>, a left click on the active set's button <c>slot</c> (0..11).</summary>
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarClickButton = "_ZN14CPanelQuickBar11ClickButtonEh";
    /// <summary>The quickbar's per-type setters, as the server's own <c>HandleServerToPlayerGuiQuickbar_SetButton</c> calls them
    /// (its jump table: Windows rva 0x79ec04), and the one send they end in; every <c>SetButton_*</c> clears the slot first and
    /// sends unless <see cref="EngineLayout.QuickbarSendGate"/> is 0. A CX slot swap sets both with the gate shut, then sends each.</summary>
    [Fn("void(IntPtr panel, IntPtr button)")]
    public const string QuickbarSendButton = "_ZN14CPanelQuickBar24SendButtonUpdateToServerEP15CGuiQuickButton";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetEmpty = "_ZN14CPanelQuickBar15SetButton_EmptyEh";
    [Fn("void(IntPtr panel, byte slot, uint item, int prop, uint item2)")]
    public const string QuickbarSetItem = "_ZN14CPanelQuickBar14SetButton_ItemEhjij";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetSkill = "_ZN14CPanelQuickBar15SetButton_SkillEhi";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetFeat = "_ZN14CPanelQuickBar14SetButton_FeatEhi";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetDialog = "_ZN14CPanelQuickBar16SetButton_DialogEh";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetAttack = "_ZN14CPanelQuickBar16SetButton_AttackEh";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetEmote = "_ZN14CPanelQuickBar15SetButton_EmoteEhi";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetModeToggle = "_ZN14CPanelQuickBar20SetButton_ModeToggleEhi";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetQuickChat = "_ZN14CPanelQuickBar19SetButton_QuickChatEhi";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetCancelPoly = "_ZN14CPanelQuickBar25SetButton_CancelPolymorphEhi";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetFamiliar = "_ZN14CPanelQuickBar25SetButton_PossessFamiliarEh";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetExamine = "_ZN14CPanelQuickBar17SetButton_ExamineEh";
    [Fn("void(IntPtr panel, byte slot)")]
    public const string QuickbarSetBarter = "_ZN14CPanelQuickBar16SetButton_BarterEh";
    [Fn("void(IntPtr panel, byte slot, int v)")]
    public const string QuickbarSetRollDie = "_ZN14CPanelQuickBar16SetButtonRollDieEhi";
    [Fn("void(IntPtr panel, byte slot, int cmd, ushort sub, uint target)")]
    public const string QuickbarSetAssociate = "_ZN14CPanelQuickBar26SetButton_AssociateCommandEhitj";
    [Fn("void(IntPtr button, long spell)")]
    public const string QuickButtonSetSpell = "_ZN15CGuiQuickButton20SetButtonSpellMenuIDEl";
    [Fn("void(IntPtr button, long spell)")]
    public const string QuickButtonSetSla = "_ZN15CGuiQuickButton25SetButtonSpellLikeAbilityEl";
    /// <summary><c>CGuiQuickButton::SetButtonCommandFinal(CExoString const&amp; label, CExoString const&amp; command)</c>
    /// @0x6aaae0 (Windows rva 0x861570): clears the button, sets type 0x12, copies both strings, updates the count label,
    /// and forwards to <c>SendButtonUpdateToServer</c> (suppressed while <see cref="EngineLayout.QuickbarSendGate"/> is 0).</summary>
    [Fn("void(IntPtr button, IntPtr label, IntPtr command)")]
    public const string QuickButtonSetCommand = "_ZN15CGuiQuickButton21SetButtonCommandFinalERK10CExoStringS2_";
    /// <summary><c>CGuiQuickButton::HandleLeftButton()</c> @0x6ae7b0 (Windows rva 0x85c8f0, <c>ClickButton</c>'s one call): the button's action.</summary>
    [Fn("void(IntPtr button)")]
    public const string QuickButtonHandleLeftButton = "_ZN15CGuiQuickButton16HandleLeftButtonEv";
    /// <summary><c>CGuiDragSource::HandleMouseMoveCaptured(int,int)</c> @0x596040 (Windows rva 0x1eea60): compared, not called --
    /// every drag source's vtable carries it unchanged, so it tells a captured drag source from any other captor.</summary>
    public const string DragSourceMoveCaptured = "_ZN14CGuiDragSource23HandleMouseMoveCapturedEii";
    /// <summary><c>CNWCItem::PlayDropSound()</c> @0x7cd960 (Windows rva 0x83ea00) -- the quick-button drop's second step.</summary>
    [Fn("void(CNWCItem this)")]
    public const string ItemPlayDropSound = "_ZN8CNWCItem13PlayDropSoundEv";
    /// <summary><c>CClientExoApp::GetInventoryPanel()</c> @0x637c90 (Windows rva 0x6abbe0) -- MY inventory panel, a
    /// one-line forward to <c>CClientExoAppInternal::GetInventoryPanel</c>. Someone else's is
    /// <c>GetOtherInventoryPanel</c>, which CX does not take over. The player's creature id needs no symbol: it is
    /// <see cref="EngineLayout.InternalPlayerCreatureId"/>, the field <c>GetPlayerCreatureId</c> returns.</summary>
    [Fn("CPanelInventory(CClientExoApp this)")]
    public const string GetInventoryPanel = "_ZN13CClientExoApp17GetInventoryPanelEv";
    /// <summary><c>CGuiMultiPageMultiInvbox::AddItem(uint oid, int x, int globalY, int ghost)</c> @0x6943f0 (Windows rva
    /// 0x87f970) -- the seam that sees EVERY backpack item the server sends, on every page: the page test and the
    /// <c>globalY % rows</c> fold are INSIDE the callee, so a chain hook observes the off-page items the widget drops.
    /// <c>globalY</c> is page-major; Windows takes the 5th argument on the stack, which its call sites do pass.</summary>
    [Fn("void(IntPtr box, uint oid, int x, int globalY, int ghost)")]
    public const string InvboxAddItem = "_ZN24CGuiMultiPageMultiInvbox7AddItemEjiii";
    /// <summary><c>CGuiMultiInvbox::AddItem(uint oid, int x, int y, int ghost)</c> @0x692f70 (Windows rva 0x87f640) -- one
    /// grid's add, which the barter box's drop calls with ghost 1 on the player's side of a trade.</summary>
    [Fn("void(IntPtr box, uint oid, int x, int y, int ghost)")]
    public const string MultiInvboxAddItem = "_ZN15CGuiMultiInvbox7AddItemEjiii";
    /// <summary><c>CGuiMultiInvbox::CheckIfIconPositionEmpty(int w, int h, int x, int y, uint oid)</c> @0x692140 (Windows rva
    /// 0x87fbb0) -- 1 when a <c>w</c> by <c>h</c> icon fits at (x, y), cells <c>oid</c> holds counting as free.</summary>
    [Fn("int(IntPtr box, int w, int h, int x, int y, uint oid)")]
    public const string MultiInvboxCellFree = "_ZN15CGuiMultiInvbox24CheckIfIconPositionEmptyEiiiij";
    /// <summary><c>CPanelInventory::SetContainerGUIVisible(int show, int notifyServer, int isItem, uint graphicOid)</c>
    /// @0x68e5d0 (Windows rva 0x8575f0; MSVC also inlined its <c>show == 0</c> half into <c>SetInventoryVisible</c>).
    /// <c>show == 0</c> is the stock container teardown -- mode off, grid emptied, sub-panel back to "Equip", oid
    /// INVALID -- plus, with <c>notifyServer</c>, <c>GuiContainer_Status(0)</c> (25 / 1), which closes it server-side.</summary>
    [Fn("void(CPanelInventory this, int show, int notifyServer, int isItem, uint graphicOid)")]
    public const string InvSetContainerGuiVisible = "_ZN15CPanelInventory22SetContainerGUIVisibleEiiij";
    /// <summary><c>CPanelInventory::HandleContainerPageUp()</c> @0x68c520 (Windows rva 0x855d00) -- the container's
    /// right-arrow: empties the container grid, sends <c>SelectNextPage</c> (25 / 2) and steps the grid's page, wrapping
    /// to 0 past <see cref="EngineLayout.InvContainerPages"/> as the server does. The server streams that page only.</summary>
    [Fn("void(CPanelInventory this)")]
    public const string InvContainerPageUp = "_ZN15CPanelInventory21HandleContainerPageUpEv";
    /// <summary><c>CPanelInventory::HandleContainerPageDown()</c> @0x68c3d0 (Windows rva 0x855be0) -- the left arrow:
    /// <see cref="InvContainerPageUp"/> backwards (<c>SelectPreviousPage</c>, 25 / 3; page 0 wraps to the last).</summary>
    [Fn("void(CPanelInventory this)")]
    public const string InvContainerPageDown = "_ZN15CPanelInventory23HandleContainerPageDownEv";
    /// <summary><c>CPanelInventory::SetContainerPagenumVisible(int show, uchar count)</c> @0x68e100 (Windows rva
    /// 0x857ad0) -- stores the page count (<c>+0x2f60</c>) and clamps the grid's page (<c>+0x2680</c>) to it. The
    /// <c>Update_GuiContainer</c> <c>'P'</c> caller is the one "that page arrived" signal: the server writes it ahead
    /// of every resend of a multi-page container's page.</summary>
    [Fn("void(CPanelInventory this, int show, byte count)")]
    public const string InvContainerPagenum = "_ZN15CPanelInventory26SetContainerPagenumVisibleEih";
    /// <summary><c>CNWCItem::ActivateRadialMenu(int flags)</c> @0x7cb8f0 (Windows rva 0x83ce30) -- <c>new</c>s a
    /// <c>CGuiItemMenu</c> (0x888 Linux / 0x808 Windows) and hands it <c>(flags, this-&gt;oid, null)</c>. The flags pick
    /// the leaf set: bit 0 (1) possessed, bit 1 (2) equipped, bit 4 (0x10) quickbar, none = on the ground, bit 3 (8)
    /// drops the "put into" submenu. So 1 = a backpack cell and 3 = an equip slot. The menu places itself.</summary>
    [Fn("void(CNWCItem this, int flags)")]
    public const string ItemActivateRadialMenu = "_ZN8CNWCItem18ActivateRadialMenuEi";
    /// <summary><c>CNWCItem::GetName(int useCustom)</c> @0x7ce810 (Windows rva 0x83d8a0) -- the item's custom
    /// name on an identified item, else TLK[<c>baseItem-&gt;nameStrRef</c>],
    /// prefixed with TLK[0x15ac] when unidentified. Returns a <c>CExoString</c> BY VALUE, so <b>sret</b>: Itanium
    /// <c>(out, this, int)</c>, Win64 <c>(this, out, int)</c>, buffer the CALLER's (<see cref="ExoStringDtor"/>).</summary>
    [Fn("sret(CNWCItem this, int useCustom)")]
    public const string ItemGetName = "_ZN8CNWCItem7GetNameEi";
    /// <summary><c>CNWBaseItemArray::GetBaseItem(int baseItem) const</c> @0x11a9440 -- bounds-checked
    /// <c>records + baseItem * 200</c>, null when out of range; name-exported on Windows. The array itself is
    /// <see cref="EngineLayout.RulesBaseItems"/> off <see cref="Rules"/>, how every client body reaches it.</summary>
    [Fn("CNWBaseItem(IntPtr array, int baseItem)")]
    public const string GetBaseItem = "_ZNK16CNWBaseItemArray11GetBaseItemEi";

    // The senders. All are CNWCMessage instance methods (`this` = CClientExoApp::GetNWCMessage()), all take
    // plain scalars, all return void, none crosses a class by value -- directly callable, no new opcode.
    // Parameter types are the Linux mangling's; the Windows bodies were read and every (major, minor) pair
    // below is the immediate at that body's SendPlayerToServerMessage (rva 0x7c25c0) call.
    /// <summary><c>CNWCMessage::SendPlayerToServerInventory_Equip(uint item, uint slotBitmask, uint targetCreature)</c>
    /// @0x800c20 (Windows rva 0x7c0d70), major 12 minor 1.</summary>
    [Fn("void(IntPtr msg, uint item, uint slotBitmask, uint target)")]
    public const string SendInvEquip = "_ZN11CNWCMessage33SendPlayerToServerInventory_EquipEjjj";
    /// <summary><c>..._Unequip(uint item, uchar x, uchar globalY, uint target)</c> @0x800f80 (rva 0x7c1100),
    /// major 12 minor 7. <c>globalY = page * rows + localY</c>.</summary>
    [Fn("void(IntPtr msg, uint item, byte x, byte globalY, uint target)")]
    public const string SendInvUnequip = "_ZN11CNWCMessage35SendPlayerToServerInventory_UnequipEjhhj";
    /// <summary><c>..._RepositoryMove(uint item, uchar x, uchar globalY, uint target)</c> @0x800dc0 (rva 0x7c1030),
    /// major 12 minor 9 -- a move inside the backpack or between backpack and container.</summary>
    [Fn("void(IntPtr msg, uint item, byte x, byte globalY, uint target)")]
    public const string SendInvRepositoryMove = "_ZN11CNWCMessage42SendPlayerToServerInventory_RepositoryMoveEjhhj";
    /// <summary><c>..._Store_RequestSell(uint item)</c> @0x804790 (rva 0x7c3d00), major 7 minor 2 -- what the stock store box
    /// sends for an inventory item dropped on it (<c>CGuiStoreInvBox::ProcessItemDrop</c>), with no confirm.</summary>
    [Fn("void(IntPtr msg, uint item)")]
    public const string SendStoreRequestSell = "_ZN11CNWCMessage35SendPlayerToServerStore_RequestSellEj";
    /// <summary><c>..._Store_RequestBuy(uint item, uchar x, uchar y, uint owner)</c> @0x8045e0 (rva 0x7c3c10), major 7 minor 1 --
    /// what the stock repository drop sends for a store item (<c>CGuiInvbox::RequestBuyNoConfirm</c>), with no confirm.</summary>
    [Fn("void(IntPtr msg, uint item, byte x, byte globalY, uint owner)")]
    public const string SendStoreRequestBuy = "_ZN11CNWCMessage34SendPlayerToServerStore_RequestBuyEjhhj";
    /// <summary><c>CPanelStore::s_pActiveStorePanel</c>: the open store's panel, null when none. <c>OnActivate</c> stores
    /// <c>this</c> and <c>OnDeactivate</c> zeroes it on both builds (Windows rva 0x1428d58, beside the store's own two clears).</summary>
    public const string ActiveStorePanel = "_ZN11CPanelStore19s_pActiveStorePanelE";
    /// <summary><c>CPanelStore::HandleMouseoverInventoryItem(uint item)</c> @0x9c5a20 (rva 0x97bc20): the store panel's line
    /// for an inventory item, its name and sell price (TLK 61619), or blank for an id that is no item.</summary>
    [Fn("void(IntPtr panel, uint item)")]
    public const string StoreMouseoverInventoryItem = "_ZN11CPanelStore28HandleMouseoverInventoryItemEj";
    /// <summary><c>CClientExoApp::GetWorldStore()</c> @0x6371e0 (Windows rva 0x6ac320): the client's active <c>CNWCStore*</c>.</summary>
    [Fn("CNWCStore(CClientExoApp this)")]
    public const string GetWorldStore = "_ZN13CClientExoApp13GetWorldStoreEv";
    /// <summary><c>CNWCStore::InitializeStorePanel()</c> @0x80b9c0 (Windows rva 0x8418f0): makes and shows the store panel, once
    /// per opening. It first runs <c>ResetGuiState(0x800)</c> twice, which deactivates the top popups, the stock dialog among them.</summary>
    [Fn("void(CNWCStore this)")]
    public const string StoreInitializePanel = "_ZN9CNWCStore20InitializeStorePanelEv";
    /// <summary><c>CClientExoApp::GetOtherInventoryPanel()</c> @0x637ca0 (Windows rva 0x6abfd0): henchman/associate inventory panel.</summary>
    [Fn("CPanelInventory(CClientExoApp this)")]
    public const string GetOtherInventoryPanel = "_ZN13CClientExoApp22GetOtherInventoryPanelEv";
    /// <summary><c>CNWCStore::GetIsRestrictedBuyItem(int baseItem)</c> @0x80bb20 (Windows rva 0x841890): non-zero when the store refuses to buy items of this base type.</summary>
    [Fn("int(CNWCStore this, int baseItem)")]
    public const string StoreIsRestrictedBuyItem = "_ZN9CNWCStore22GetIsRestrictedBuyItemEi";
    /// <summary><c>CGuiStoreInvBox::HandleInventorySingleClick(CNWCItem*)</c> @0x9c5200 (Windows rva 0x97bb90): called by <c>CGuiMultiInvbox::HandleLMouseUp</c> on an undragged click in the store grid; opens the buy confirm modal in vanilla.</summary>
    [Fn("int(IntPtr box, CNWCItem item)")]
    public const string StoreBoxSingleClick = "_ZN15CGuiStoreInvBox26HandleInventorySingleClickEP8CNWCItem";
    /// <summary><c>CGuiMultiInvbox::HandleLMouseUp()</c> @0x690940 (Windows rva 0x881ec0): ends drag or invokes <c>HandleInventorySingleClick</c> when undragged.</summary>
    [Fn("void(IntPtr box)")]
    public const string MultiInvboxLMouseUp = "_ZN15CGuiMultiInvbox14HandleLMouseUpEv";
    /// <summary><c>CGuiDragSource::CancelDrag()</c> @0x596c30 (Windows name-exported): cancels click-drag capture cleanly after an instant quick-sell click.</summary>
    [Fn("void(CGuiDragSource this)")]
    public const string DragSourceCancelDrag = "_ZN14CGuiDragSource10CancelDragEv";
    /// <summary><c>CGuiItemMenu::RadialMenuItemBuy(long)</c> @0x7d0ae0 (Windows rva 0x9a8240): compared against <c>RadialSlot.Fn</c> to detect the Buy row independent of TLK language.</summary>
    public const string ItemMenuBuy = "_ZN12CGuiItemMenu17RadialMenuItemBuyEl";
    /// <summary><c>CGuiItemMenu::RadialMenuItemSell(long)</c> @0x7d0b80 (Windows rva 0x9a84a0): compared against <c>RadialSlot.Fn</c> to detect the Sell row independent of TLK language.</summary>
    public const string ItemMenuSell = "_ZN12CGuiItemMenu18RadialMenuItemSellEl";
    /// <summary><c>..._Drop(uint item, float x, float y, float z)</c> @0x800b20 (rva 0x7c0c90), major 12 minor 3.
    /// The world point for "at my feet" is the player creature's own position,
    /// <see cref="EngineLayout.ObjPosition"/> (<c>new CNWCObject(playerCreature).Position</c>).</summary>
    [Fn("void(IntPtr msg, uint item, float x, float y, float z)")]
    public const string SendInvDrop = "_ZN11CNWCMessage32SendPlayerToServerInventory_DropEjfff";
    /// <summary><c>CNWCMessage::SendPlayerToServerGuiInventory_Status(int visible, uint oid)</c> @0x7ff3f0
    /// (rva 0x7be110), major 13 minor 1 -- what <c>SetInventoryVisible</c>'s notify tail sends. A CX panel MUST keep
    /// sending it or <c>ComputeInventoryUpdateRequired</c> server-side stops pushing repository updates.</summary>
    [Fn("void(IntPtr msg, int visible, uint oid)")]
    public const string SendGuiInvStatus = "_ZN11CNWCMessage37SendPlayerToServerGuiInventory_StatusEij";
    /// <summary><c>..._SelectPanel(uchar page, int isMine)</c> @0x7ff340 (rva 0x7be060), major 13 minor 2 -- the page
    /// change; the other half of the same gate.</summary>
    [Fn("void(IntPtr msg, byte page, int isMine)")]
    public const string SendGuiInvSelectPanel = "_ZN11CNWCMessage42SendPlayerToServerGuiInventory_SelectPanelEhi";
    /// <summary><c>..._UseObject(uint oid, int, int)</c> @0x7ffe50 (rva 0x7c07c0), major 6 minor 11 -- double-click on
    /// a container item (<see cref="EngineLayout.BaseItemContainer"/> non-zero), and also how the X button closes a
    /// container. Vanilla passes 0 for both ints.</summary>
    [Fn("void(IntPtr msg, uint oid, int a, int b)")]
    public const string SendInputUseObject = "_ZN11CNWCMessage33SendPlayerToServerInput_UseObjectEjii";
    /// <summary><c>..._SplitItem(uint item, int count)</c> @0x804900 (rva 0x7c0050), major 6 minor 23. The count goes
    /// on the wire as a WORD, so it is a 16-bit quantity in an <c>int</c> parameter.</summary>
    [Fn("void(IntPtr msg, uint item, int count)")]
    public const string SendInputSplitItem = "_ZN11CNWCMessage33SendPlayerToServerInput_SplitItemEji";
    /// <summary><c>..._MergeItem(uint dst, uint src)</c> @0x804850 (rva 0x7bfd90), major 6 minor 22.</summary>
    [Fn("void(IntPtr msg, uint dst, uint src)")]
    public const string SendInputMergeItem = "_ZN11CNWCMessage33SendPlayerToServerInput_MergeItemEjj";
    /// <summary><c>..._CancelAction(ushort actionType, ushort groupId)</c> @0x8042f0 (rva 0x7bf390), major 6 minor 20.
    /// What <c>CPanelActionQueue::HandleActionClick</c> sends when a player cancels an action-queue icon.</summary>
    [Fn("void(IntPtr msg, ushort actionType, ushort groupId)")]
    public const string SendInputCancelAction = "_ZN11CNWCMessage36SendPlayerToServerInput_CancelActionEtt";
    /// <summary><c>CPanelActionQueue::AddAction(ushort type, ushort group, uint target, Vector pos, CGuiIcon* icon)</c>
    /// @0x6761b0 (rva 0x873df0). Only the PlayerInfo update's 'A' block calls it, and for types 4 and 19 the last read
    /// before the call is the spell id DWORD, so a hook reads it at the message cursor minus 4.</summary>
    [Fn("void(IntPtr panel, ushort actionType, ushort groupId, uint target, VectorArg pos, IntPtr icon)")]
    public const string ActionQueueAddAction = "_ZN17CPanelActionQueue9AddActionEttj6VectorP8CGuiIcon";
    /// <summary><c>CPanelActionQueueButton::ShowFeedbackVisualEffect()</c> @0x675020: puts a queued action's marker in the
    /// world, the shared walk ring for a move and a <c>gui_hostile*</c> / <c>gui_nonhostile*</c> ring round a target.
    /// Windows: the only function naming "gui_hostilem" (StringRefs); <c>AddAction</c> calls it on both builds.</summary>
    [Fn("void(CPanelActionQueueButton this)")]
    public const string ActionQueueShowMarker = "_ZN23CPanelActionQueueButton24ShowFeedbackVisualEffectEv";
    /// <summary><c>CPanelActionQueue::RefreshFeedbackVisuals()</c> @0x675f20: takes every queued action's marker out of the
    /// world and shows it again. The game calls it when the player pauses or changes the action feedback option.
    /// Windows: the other caller of <see cref="ActionQueueShowMarker"/>, walking the same current and queued buttons.</summary>
    [Fn("void(CPanelActionQueue this)")]
    public const string ActionQueueRefreshMarkers = "_ZN17CPanelActionQueue22RefreshFeedbackVisualsEv";
    /// <summary><c>CClientExoAppInternal::ShowWalkToRingVFX(float, float, float, int show)</c> @0x663750: moves the walk ring
    /// to a clicked point and puts it in the area's scene; <c>show</c> 0 only notes that no ring is wanted. Windows: called
    /// by <see cref="WalkPlayerToPoint"/> first thing, and names "gui_walkto".</summary>
    [Fn("void(CClientExoAppInternal this, float x, float y, float z, int show)")]
    public const string ShowWalkRing = "_ZN21CClientExoAppInternal17ShowWalkToRingVFXEfffi";
    /// <summary><c>CNWCDoor::ToggleDoorState()</c> @0x754a90 (rva 0x86e810) -- sends <c>ChangeDoorState</c>
    /// (open or close) directly without walking through an open area-transition door.</summary>
    [Fn("void(CNWCDoor this)")]
    public const string DoorToggleState = "_ZN8CNWCDoor15ToggleDoorStateEv";
    /// <summary><c>..._Attack(uint oid)</c> @0x7ff5f0 (rva 0x7bf180), major 6 minor 2. What
    /// <c>CNWCCreature::PerformAttack</c> and <c>PerformDefaultActionOnCreature</c> send to attack a target.</summary>
    [Fn("void(IntPtr msg, uint oid)")]
    public const string SendInputAttack = "_ZN11CNWCMessage30SendPlayerToServerInput_AttackEj";
    /// <summary><c>CPanelPartyMember::HandlePortraitClick()</c> @0x699820 (rva 0x852390) -- left-click callback on a
    /// party bar portrait; without Ctrl notifies the server and opens a /tell prompt for PCs.</summary>
    [Fn("void(CPanelPartyMember this)")]
    public const string PartyMemberPortraitClick = "_ZN17CPanelPartyMember19HandlePortraitClickEv";

    // ---- area map & map-pin messaging ----
    /// <summary><c>CGuiInGame::ToggleMap()</c> (Linux nm @0x671880, Windows rva 0x6fc5a0): opens or closes the stock
    /// area map panel. Hooked directly by <c>MapService</c> so the M key, HUD map button, and radial open CX Map.</summary>
    [Fn("void(CGuiInGame this)")]
    public const string GuiInGameToggleMap = "_ZN10CGuiInGame9ToggleMapEv";
    /// <summary><c>CGuiInGame::PopUpGuiPanel(int panel)</c> (Linux nm @0x6723b0, Windows rva 0x6f9c40): server-driven
    /// popup of a GUI panel (panel 2 = area map), bypassing the disabled gate without toggling an open map closed.</summary>
    [Fn("void(CGuiInGame this, int panel)")]
    public const string GuiInGamePopUpGuiPanel = "_ZN10CGuiInGame13PopUpGuiPanelEi";
    /// <summary><c>CNWCArea::RemoveMapPin(uint pinId)</c> (Linux nm @0x704c10, Windows rva 0x7e4b00): removes a
    /// client-side player map pin locally after sending the removal packet.</summary>
    [Fn("void(CNWCArea this, uint pinId)")]
    public const string AreaRemoveMapPin = "_ZN8CNWCArea12RemoveMapPinEj";
    /// <summary><c>CNetLayer::GetGameMasterPermision()</c> (exported on both OSes): non-zero when the connected
    /// client holds Dungeon Master permissions (gates DM map click-to-jump).</summary>
    [Fn("int(CNetLayer this)")]
    public const string NetLayerGetGameMasterPermision = "_ZNK9CNetLayer22GetGameMasterPermisionEv";
    /// <summary><c>CNWMessage::CreateWriteMessage(uint len, uint recipient, int clear)</c> (exported both OSes):
    /// prepares the engine message writer before packing map-pin or DM-jump payloads.</summary>
    [Fn("void(IntPtr msg, uint len, uint recipient, int clear)")]
    public const string MsgCreateWriteMessage = "_ZN10CNWMessage18CreateWriteMessageEjji";
    /// <summary><c>CNWMessage::WriteFLOAT(float val, float scale, int bits)</c> (exported both OSes).</summary>
    [Fn("void(IntPtr msg, float val, float scale, int bits)")]
    public const string MsgWriteFloat = "_ZN10CNWMessage10WriteFLOATEffi";
    /// <summary><c>CNWMessage::WriteINT(int val, int bits)</c> (exported both OSes).</summary>
    [Fn("void(IntPtr msg, int val, int bits)")]
    public const string MsgWriteInt = "_ZN10CNWMessage8WriteINTEii";
    /// <summary><c>CNWMessage::WriteCExoString(CExoString text, int bits)</c> (exported both OSes). Note ABI:
    /// by-value <c>CExoString</c> is passed by pointer on both SysV and Win64, but Win64 callee frees the buffer
    /// while Linux caller owns and destroys it.</summary>
    [Fn("void(IntPtr msg, IntPtr text, int bits)")]
    public const string MsgWriteCExoString = "_ZN10CNWMessage15WriteCExoStringE10CExoStringi";
    /// <summary><c>CNWMessage::GetWriteMessage(byte** dataOut, uint* sizeOut)</c> (exported both OSes): returns
    /// non-zero and yields the packed message buffer for <see cref="SendPlayerToServerMessage"/>.</summary>
    [Fn("int(IntPtr msg, IntPtr dataOut, IntPtr sizeOut)")]
    public const string MsgGetWriteMessage = "_ZN10CNWMessage15GetWriteMessageEPPhPj";
    /// <summary><c>CNWCMessage::WriteOBJECTIDClient(uint oid)</c> (Linux nm @0x7d78a0, Windows rva 0x9737f0):
    /// writes a raw 4-byte object ID for DM GotoPoint messages.</summary>
    [Fn("void(IntPtr msg, uint oid)")]
    public const string MsgWriteObjectIdClient = "_ZN11CNWCMessage19WriteOBJECTIDClientEj";

    // ---- the engine's debug string layer ----
    /// <summary><c>AurPrintString(const char* text, int col, int row, float r, float g, float b, float a, const char*
    /// font)</c> @0x435f30 -- the ONE draw primitive of the <c>AurPostString</c> / <c>AurPrintString</c> layer: the
    /// viewport read, the 10x14 character grid, the <c>StringGob</c> build and its render. Swallowing it leaves the
    /// list walk, the expiry (which lives in <c>Post</c>) and two CPU-side caches running. A free function.</summary>
    [Fn("void(byte* text, int col, int row, float r, float g, float b, float a, byte* font)")]
    public const string AurPrintString = "_Z14AurPrintStringPKciiffffS0_";

    // ---- the per-view camera seam ----
    /// <summary><c>Camera::RenderScene()</c> @0x4a7920 -- the per-view loop: viewport and upscale, the
    /// perspective/ortho and view transforms, the world-space frustum planes, the <c>CurrentCamera</c> latch, the GUI
    /// depth range and clear, then <c>Scene::Render</c> through the Scene's vtable +0x20. Every view goes through it
    /// (world and each <c>CGuiPanel</c> 3D view), and world is told from GUI by <c>Scene+0x188</c>.</summary>
    [Fn("void(Camera this)")]
    public const string CameraRenderScene = "_ZN6Camera11RenderSceneEv";
    /// <summary><c>CNWTileSet::GetEnvMapResRef()</c> @0x5e10a0 -- the tileset's environment-map name, a 17-byte
    /// <c>CResRef</c> copied out of <c>CNWTileSet+0x32</c> and returned BY VALUE, so the hidden buffer is ordered per
    /// OS by the <c>sret</c> declaration. Called by <c>Scene::Render</c> and by <see cref="CX.Alloy.AlloyEnvMap"/>.</summary>
    [Fn("sret(CNWTileSet this)")]
    public const string TileSetGetEnvMapResRef = "_ZN10CNWTileSet15GetEnvMapResRefEv";
    /// <summary><c>Camera::UpscaleViewport(float* screenViewport, float* cameraRect, float* out)</c> @0x5a44b0 -- the
    /// GUI-scale rewrite of a panel view's viewport, a pure QUERY writing only its 10-float <c>out</c> (rect 0..3, mode
    /// 4, offsets 5/6, centring 7/8, scale 9). It is a table of ~20 named <c>sceneGUI_*</c> panels behind
    /// <c>|CAurora::GetGUIScale() - 1| &gt;= 0.09</c>, so it answers false for the WORLD view on every client.</summary>
    [Fn("byte(Camera this, float* screenViewport, float* cameraRect, float* into)")]
    public const string CameraUpscaleViewport = "_ZN6Camera15UpscaleViewportEPfS0_S0_";
    /// <summary><c>WindManager::updateTimer(float dt)</c> @0x491200 -- the engine's own wind clock: advance the blend,
    /// swap and refill the noise field pair at the period, age the point sources out. Called from <c>Scene::Render</c>
    /// and nowhere else, once per world frame whatever the renderer is doing, which is why
    /// <see cref="CX.Alloy.AlloyWind"/> hooks it: its own clock then advances on a vanilla frame too.</summary>
    [Fn("void(WindManager this, float dt)")]
    public const string WindUpdateTimer = "_ZN11WindManager11updateTimerEf";

    // ---- the engine camera behaviours ----
    // The 13 CAurBehavior::Control implementations Alloy replaces, plus the four leaf engine calls the
    // ports make. Every one is NAME-EXPORTED on nwmain.exe (`?Control@<Class>@@UEAAHM@Z`), so the port
    // needed no RVA anchoring at all; the MSVC mangling also settles the declared signature as
    // `virtual int Control(float)` for all thirteen.
    // CameraFollowControl is declared above and is the one of the thirteen that already existed.

    /// <summary><c>CAurBehavior::Control(float)</c> @0x4a0510 -- the base solve: walk the dependency list
    /// backwards calling each dependency's <c>CAurObject::Animate(dt)</c>, prune dead ones, then answer
    /// "am I still the owner's behaviour". Nothing constructs a bare <c>CAurBehavior</c>; hooked anyway so
    /// that if one ever exists, the port runs.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string BehaviorControl = "_ZN12CAurBehavior7ControlEf";
    /// <summary><c>CAurBehaviorAttach::Control(float)</c> @0x4a2810 -- snaps the owner's position and
    /// orientation to the parent part's world transform (<c>Part::GetWorld</c> straight into
    /// <c>Gob+0xa8</c>/<c>+0xb4</c>), or detaches/deletes the owner when the parent has died. The base of
    /// the whole VFX-on-a-hand family.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string AttachControl = "_ZN18CAurBehaviorAttach7ControlEf";
    /// <summary><c>CAurBehaviorAttachTranslate::Control(float)</c> @0x4a2960 -- attach, then offset the
    /// owner by <c>orientation * m_vTranslation</c> (<c>+0x70</c>).</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string AttachTranslateControl = "_ZN27CAurBehaviorAttachTranslate7ControlEf";
    /// <summary><c>CAurBehaviorAttachRotate::Control(float)</c> @0x4a2ad0 -- attach, then post-multiply the
    /// owner's orientation by <c>YawPitchRoll(m_vRotation.z, .x, .y)</c> (<c>+0x70</c>).</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string AttachRotateControl = "_ZN24CAurBehaviorAttachRotate7ControlEf";
    /// <summary><c>CAurBehaviorAttachNoOrientation::Control(float)</c> @0x4a2bd0 -- attach position only:
    /// the orientation is read before the snap and written back after.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string AttachNoOrientationControl = "_ZN31CAurBehaviorAttachNoOrientation7ControlEf";
    /// <summary><c>CAurBehaviorAttachGUIScale::Control(float)</c> @0x4a2c80 -- attach, then divide the
    /// owner's x and y (not z) by <c>CAurora::GetGUIScale()</c>.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string AttachGuiScaleControl = "_ZN26CAurBehaviorAttachGUIScale7ControlEf";
    /// <summary><c>CAurBehaviorCrossSceneAttach::Control(float)</c> @0x58b5d0 -- the GUI's attach
    /// (<c>GuiAurAttachToObject</c>): the same snap with the base walk flattened to the single parent, and
    /// it always returns 1.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string CrossSceneAttachControl = "_ZN28CAurBehaviorCrossSceneAttach7ControlEf";
    /// <summary><c>CAurBehaviorCrossSceneAttachWithOffset::Control(float)</c> @0x58c280 -- as above plus a
    /// constant world offset at <c>+0x84</c>.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string CrossSceneAttachOffsetControl = "_ZN38CAurBehaviorCrossSceneAttachWithOffset7ControlEf";
    /// <summary><c>CAurBehaviorSubwindow::Control(float)</c> @0x58b720 -- maps two dummy parts of a GUI
    /// panel to the owning camera's viewport (<c>Camera::SetViewPort</c>). The GUI-scale surface of the 3D
    /// panels (character appearance, the chat portraits).</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string SubwindowControl = "_ZN21CAurBehaviorSubwindow7ControlEf";
    /// <summary><c>CAurBehaviorNavigate::Control(float)</c> @0x4a0660 -- the <c>navigate</c> console
    /// function's free-fly: yaw/pitch rates and forward/strafe speeds, each consumed and cleared per
    /// frame.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string NavigateControl = "_ZN20CAurBehaviorNavigate7ControlEf";
    /// <summary><c>CAurBehaviorCameraLooseFollow::Control(float)</c> @0x4a1010 -- UNREACHABLE in this
    /// build (no constructor call site anywhere) and unfinished: its body posts on-screen debug strings
    /// every frame. Hooked so the stand-down is visible, not ported.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string CameraLooseFollowControl = "_ZN29CAurBehaviorCameraLooseFollow7ControlEf";
    /// <summary><c>CAurBehaviorCameraOnAStick::Control(float)</c> @0x4a0c70 -- UNREACHABLE in this build
    /// (no constructor call site); ported, but the port can never be exercised.</summary>
    [Fn("int(IntPtr self, float dt)")]
    public const string CameraOnAStickControl = "_ZN26CAurBehaviorCameraOnAStick7ControlEf";

    // ---- the seam's three scene-shaped free functions CX answers for ----

    /// <summary><c>NewCAurScene(char const*)</c> @0x472df0 (Windows <c>?NewCAurScene@@YAPEAVCAurScene@@PEBD@Z</c>) --
    /// the engine's scene factory, one of the four creation points ADR 0028 replaces. Four game callers:
    /// <c>CGuiPanel::CreateSceneView</c>, <c>CGuiMan::Initialize</c>, <c>CGuiViewport</c>'s ctor, the area load.</summary>
    [Fn("IntPtr(byte* name)")]
    public const string NewCAurScene = "_Z12NewCAurScenePKc";
    /// <summary><c>NewCAurCamera(char const*)</c> @0x4a62d0 (Windows
    /// <c>?NewCAurCamera@@YAPEAVCAurCamera@@PEBD@Z</c>) -- the camera factory. Four game callers.</summary>
    [Fn("IntPtr(byte* name)")]
    public const string NewCAurCamera = "_Z13NewCAurCameraPKc";
    /// <summary><c>CAurScene::SetAmbient(Vector)</c> @0x461ab0 -- an out-of-line INTERFACE member the game links
    /// non-virtually, writing <c>Scene+0x168</c>/<c>+0x170</c> by field. It has no vtable slot, so a facade cannot
    /// answer it and it is hooked. The <c>Vector</c> is BY VALUE: SysV passes it in xmm0:xmm1, Win64 a pointer to the
    /// caller's copy, which is what <see cref="CX.Engine.VectorArg"/> names once for both.</summary>
    [Fn("void(IntPtr scene, VectorArg colour)")]
    public const string CAurSceneSetAmbient = "_ZN9CAurScene10SetAmbientE6Vector";

    /// <summary><c>FindScene(char const*)</c> @0x45f670 -- the engine's scene REGISTRY lookup (array base at
    /// <c>Scenes+0</c>, count at <c>+8</c>, <c>strcasecmp</c> against <c>Scene+0xf0</c>), the one way the game layer
    /// reaches a scene it holds no pointer to. CX answers it from its own scene table: the engine's registry is empty,
    /// because every <c>NewCAurScene</c> is answered by a CX shell and the factory that appends to it never runs.</summary>
    [Fn("IntPtr(byte* name)")]
    public const string FindScene = "_Z9FindScenePKc";

    /// <summary><c>WindManager::WindManager()</c> @0x491b90 -- the default ctor, run over a CX-owned block so a scene
    /// shell can carry a real <c>WindManager</c> at <c>+0x160</c>. Called rather than transcribed because it seeds two
    /// 0x400-byte noise fields and then stores POINTERS INTO ITSELF at <c>+0x838</c>/<c>+0x840</c>.</summary>
    [Fn("void(IntPtr self)")]
    public const string WindManagerCtor = "_ZN11WindManagerC2Ev";

    /// <summary><c>AuroraSetTileFoggedByWar(Vector&amp;, bool)</c> @0x453320 -- the fog of war's one entry into the tile
    /// layer. A FREE function with no scene argument: it works on the current scene, so CX answers it for the world
    /// scene (<c>TileBuild.SetFoggedByWar</c>). The <c>Vector</c> is by REFERENCE on both OSes, so one signature serves.</summary>
    [Fn("void(IntPtr pos, bool fogged)")]
    public const string AuroraSetTileFoggedByWar = "_Z24AuroraSetTileFoggedByWarR6Vectorb";

    /// <summary><c>setalpha(CAurObject*, float)</c> @0x4524d0 -- a thin out-of-line helper the game layer links
    /// NON-virtually (11 callers, from <c>CPanelScreenFade::SetFade</c> to <c>CGuiQuickButton::SetGhosting</c>) that
    /// RECURSES the part tree (children at <c>Part+0x38</c>, count at <c>+0x40</c>) and writes each part's alpha at
    /// <c>Part+0xa0</c>. Walking engine Parts, so without the seam the first module load segfaults.</summary>
    [Fn("void(IntPtr obj, float alpha)")]
    public const string SetAlphaObject = "_Z8setalphaP10CAurObjectf";

    // ---- the Aurora object seam. Every one is name-exported on Windows (the whole Aurora layer
    // is), so each has an Nm row below and none needs a build-locked RVA. ----
    /// <summary><c>NewCAurObject(char const* model, char const* name, FILE* stream)</c> @0x4412c0 -- the game
    /// layer's one object factory, 72 call sites. Arg 2 is a NAME OVERRIDE (empty = the model's own name), arg
    /// 3 an already-open stream to parse the model from instead of the resref; neither is a flag word. Returns
    /// NULL when the model does not resolve, with no log of its own.</summary>
    public const string NewCAurObject = "_Z13NewCAurObjectPKcS0_P8_IO_FILE";
    /// <summary><c>NewCAurString(int)</c> @0x494050 -- allocates a <c>StringGob</c> (0x558) and returns its
    /// <c>CAurString</c> sub-object at +0x4c0.</summary>
    public const string NewCAurString = "_Z13NewCAurStringi";
    /// <summary><c>SetShadows(Part*, int)</c> @0x460c90 -- a FREE function, not a <c>Part</c> member: it
    /// recurses a part tree and writes the shadow flag on every light node. <c>AurEnable/DisableShadowing</c>
    /// read <c>Gob</c>+0x90 and call it, so hooking this one answers both without hooking either.</summary>
    public const string SetShadowsPart = "_Z10SetShadowsP4Parti";
    /// <summary><c>AurSetDynamicProjectionLight(CAurObject*)</c> @0x461b10 -- walks the object's collected
    /// light list and filters it on each element's +0x74/+0x80, i.e. engine <c>Part</c> memory.</summary>
    public const string AurSetDynamicProjectionLight = "_Z28AurSetDynamicProjectionLightP10CAurObject";
    /// <summary><c>LerpFloat::Refresh()</c> @0x4f8d20 -- run after a raw write of the 0x40-byte record, which
    /// is what <c>Gob::SetVisualTransformData</c> @0x439bd0 does for each of the ten.</summary>
    [Fn("void(IntPtr lerp)")]
    public const string LerpFloatRefresh = "_ZN9LerpFloat7RefreshEv";
    /// <summary><c>YawPitchRoll(float, float, float)</c> @0x4b6690 -- returns a <c>Quaternion</c> BY VALUE, so
    /// its declaration differs per OS (SysV xmm0:xmm1, Win64 a buffer in rcx with the floats one register
    /// right). Called rather than reimplemented because the visual transform's axis convention is the
    /// engine's, and a guess there silently tilts every server-driven transform.</summary>
    public const string YawPitchRoll = "_Z12YawPitchRollfff";
    /// <summary><c>AurSetPalette(int, char const*)</c> @0x485190 -- the object-free palette setter;
    /// <c>PltPalettes</c> answers it from a CPU row buffer and builds the texture in Alloy's bracket.</summary>
    [Fn("int(int slot, byte* resref)")]
    public const string AurSetPalette = "_Z13AurSetPaletteiPKc";
    /// <summary><c>controlpart(char*)</c> @0x5437b0 -- the console function <c>CNWCArea::SetGlobalLightAmbient</c>
    /// @0x8022d0 and <c>SetGlobalLightDiffuse</c> @0x802510 drive the area light through
    /// (<c>FuncInterp("controlpart sun gidy_sun_amb|gidy_sun_diff color r g b")</c>); it finds the sun by
    /// <c>FindGob</c>, whose <c>gobs</c> table only <c>Gob::Gob</c> fills, so in DB mode the seam answers it.</summary>
    public const string ControlPart = "_Z11controlpartPc";
    /// <summary><c>AurClearPalette()</c> @0x485090.</summary>
    public const string AurClearPalette = "_Z15AurClearPalettev";
    /// <summary><c>AurCreatePaletteTexture()</c> @0x4874d0 -- the engine built a GL texture inline; the seam
    /// defers it to the frame, because CX's build has to run inside Alloy's bracket.</summary>
    public const string AurCreatePaletteTexture = "_Z23AurCreatePaletteTexturev";
    /// <summary><c>CExoArrayList&lt;CAurObject*&gt;::Add</c> @0x4b3540 -- how the seam appends to a
    /// <c>List&lt;CAurObject*&gt;</c> the GAME owns (<c>Gob::GetAttachedGobs</c>). Calling the engine's own
    /// list code keeps the array on the engine's heap, which is the only arrangement that is correct on
    /// Windows: nwmain statically links its CRT and exports no <c>free</c>/<c>realloc</c>.</summary>
    [Fn("void(IntPtr list, IntPtr item)")]
    public const string ListAddCAurObject = "_ZN13CExoArrayListIP10CAurObjectE3AddES1_";
    /// <summary><c>CExoArrayList&lt;CAurPart*&gt;::Add</c> @0x445a50 -- the same for <c>Gob::EnumParts</c>.</summary>
    [Fn("void(IntPtr list, IntPtr item)")]
    public const string ListAddCAurPart = "_ZN13CExoArrayListIP8CAurPartE3AddES1_";

    // ---- engine performance acceleration seams (Tier 1 & Tier 2) ----
    // C2DA
    [Fn("int(IntPtr twoda, int allowMissing)")]
    public const string C2DALoad2DArray = "_ZN4C2DA11Load2DArrayEi";
    [Fn("void(IntPtr twoda)")]
    public const string C2DAUnload2DArray = "_ZN4C2DA13Unload2DArrayEv";
    [Fn("void(IntPtr twoda)")]
    public const string C2DADtor = "_ZN4C2DAD2Ev";
    [Fn("int(IntPtr twoda, IntPtr col)")]
    public const string C2DAGetColumnIndex = "_ZN4C2DA14GetColumnIndexERK10CExoString";
    [Fn("int(IntPtr twoda, IntPtr row)")]
    public const string C2DAGetRowIndex = "_ZN4C2DA11GetRowIndexERK10CExoString";
    [Fn("int(IntPtr twoda, int row, int col, int* outVal)")]
    public const string C2DAGetINTEntryByIndex = "_ZN4C2DA11GetINTEntryEiiPi";
    [Fn("int(IntPtr twoda, IntPtr row, int col, int* outVal)")]
    public const string C2DAGetINTEntryByRowLabel = "_ZN4C2DA11GetINTEntryERK10CExoStringiPi";
    [Fn("int(IntPtr twoda, int row, int col, float* outVal)")]
    public const string C2DAGetFLOATEntryByIndex = "_ZN4C2DA13GetFLOATEntryEiiPf";
    [Fn("int(IntPtr twoda, int row, IntPtr col, float* outVal)")]
    public const string C2DAGetFLOATEntry = "_ZN4C2DA13GetFLOATEntryEiRK10CExoStringPf";
    [Fn("int(IntPtr twoda, IntPtr row, IntPtr col, float* outVal)")]
    public const string C2DAGetFLOATEntryByLabel = "_ZN4C2DA13GetFLOATEntryERK10CExoStringS2_Pf";
    [Fn("int(IntPtr twoda, IntPtr row, int col, float* outVal)")]
    public const string C2DAGetFLOATEntryByRowLabel = "_ZN4C2DA13GetFLOATEntryERK10CExoStringiPf";
    [Fn("int(IntPtr twoda, int row, int col, IntPtr outStr)")]
    public const string C2DAGetCExoStringEntryByIndex = "_ZN4C2DA18GetCExoStringEntryEiiP10CExoString";
    [Fn("int(IntPtr twoda, IntPtr row, IntPtr col, IntPtr outStr)")]
    public const string C2DAGetCExoStringEntryByLabel = "_ZN4C2DA18GetCExoStringEntryERK10CExoStringS2_PS0_";
    [Fn("int(IntPtr twoda, IntPtr row, int col, IntPtr outStr)")]
    public const string C2DAGetCExoStringEntryByRowLabel = "_ZN4C2DA18GetCExoStringEntryERK10CExoStringiPS0_";

    // CExoResMan / CExoKeyTable / CExoEncapsulatedFile / sqlite3
    /// <summary><c>CExoResMan::GetOverride(CResRef const&amp;, ushort)</c> returns <c>CResRef</c> by value (sret);
    /// platform-split handlers live in <c>rust/cx_host/src/services/perf_resman.rs</c>.</summary>
    public const string ResManGetOverride = "_ZN10CExoResMan11GetOverrideERK7CResReft";
    [Fn("void(IntPtr resman, IntPtr orig, IntPtr repl, ushort resType)")]
    public const string ResManAddOverride = "_ZN10CExoResMan11AddOverrideERK7CResRefS2_t";
    [Fn("void(IntPtr resman, IntPtr orig, ushort resType)")]
    public const string ResManRemoveOverride = "_ZN10CExoResMan14RemoveOverrideERK7CResReft";
    [Fn("void(IntPtr resman)")]
    public const string ResManClearOverrides = "_ZN10CExoResMan14ClearOverridesEv";
    [Fn("IntPtr(IntPtr table, IntPtr resref, ushort resType)")]
    public const string KeyTableFindKey = "_ZN12CExoKeyTable7FindKeyERK7CResReft";
    [Fn("void(IntPtr table)")]
    public const string KeyTableRebuildTable = "_ZN12CExoKeyTable12RebuildTableEv";
    [Fn("int(IntPtr table, uint kind, IntPtr name, uint priority, int isDir, IntPtr filter)")]
    public const string KeyTableBuildNewTable = "_ZN12CExoKeyTable13BuildNewTableEjRK10CExoStringjiPFbPS_RK7CResReftE";
    [Fn("void(IntPtr table)")]
    public const string KeyTableDestroyTable = "_ZN12CExoKeyTable12DestroyTableEv";
    /// <summary>Takes 16-byte <c>RESID</c> by value (2 registers on SysV, hidden pointer on Win64);
    /// platform-split hooks live in <c>rust/cx_host/src/services/perf_resman.rs</c>.</summary>
    public const string KeyTableAddKey = "_ZN12CExoKeyTable6AddKeyERK7CResReft5RESIDi";
    /// <summary>Takes 16-byte <c>RESID</c> by value; platform-split hooks live in <c>perf_resman.rs</c>.</summary>
    public const string EncapReadResource = "_ZN20CExoEncapsulatedFile12ReadResourceE5RESIDPvjj";
    [Fn("long(IntPtr stmt, int col)")]
    public const string Sqlite3ColumnInt64 = "sqlite3_column_int64";

    // Client AI leaves
    [Fn("void(CNWCCreature this, uint targetOid, float maxDist)")]
    public const string CreatureLookAt = "_ZN12CNWCCreature6LookAtEjf";
    [Fn("void(CNWCObject this, int enabled, float intensity)")]
    public const string ObjSetWind = "_ZN10CNWCObject7SetWindEif";

    // CTlkTable / CExoFile / CGameObjectArray / CResGFF
    [Fn("int(IntPtr self, uint strref, IntPtr outRes, int parse)")]
    public const string TlkFetchInternal = "_ZN9CTlkTable13FetchInternalEjR7STR_RESi";
    [Fn("void(IntPtr self, IntPtr text)")]
    public const string TlkParseStr = "_ZN9CTlkTable8ParseStrER10CExoString";
    [Fn("int(IntPtr self, IntPtr file)")]
    public const string TlkOpenFile = "_ZN9CTlkTable8OpenFileE10CExoString";
    [Fn("int(IntPtr self, IntPtr file, IntPtr* pair)")]
    public const string TlkOpenFileInternal = "_ZN9CTlkTable8OpenFileERK10CExoStringPP8CTlkFile";
    [Fn("void(IntPtr self, IntPtr* pair)")]
    public const string TlkCloseFile = "_ZN9CTlkTable9CloseFileEPP8CTlkFile";
    [Fn("void(IntPtr self)")]
    public const string TlkDtor = "_ZN9CTlkTableD2Ev";
    [Fn("int(IntPtr self)")]
    public const string ExoFileGetSize = "_ZN8CExoFile7GetSizeEv";
    [Fn("int(IntPtr self)")]
    public const string ExoFileSeekBeginning = "_ZN8CExoFile13SeekBeginningEv";
    [Fn("uint(IntPtr self, void* dst, uint elemSize, uint count)")]
    public const string ExoFileRead = "_ZN8CExoFile4ReadEPvjj";
    [Fn("byte(IntPtr self, uint id, IntPtr* outObj)")]
    public const string GameObjectArrayGetGameObject = "_ZN16CGameObjectArray13GetGameObjectEjPP11CGameObject";
    [Fn("byte(IntPtr self, uint* id, IntPtr obj, int isChar)")]
    public const string GameObjectArrayAddExternal = "_ZN16CGameObjectArray17AddExternalObjectERjP11CGameObjecti";
    [Fn("byte(IntPtr self, uint id, IntPtr obj)")]
    public const string GameObjectArrayAddAtPos = "_ZN16CGameObjectArray14AddObjectAtPosEjP11CGameObject";
    [Fn("byte(IntPtr self, uint id, IntPtr obj)")]
    public const string GameObjectArrayAddCharAtPos = "_ZN16CGameObjectArray23AddCharacterObjectAtPosEjP11CGameObject";
    [Fn("byte(IntPtr self, uint id)")]
    public const string GameObjectArrayDeleteId = "_ZN16CGameObjectArray6DeleteEj";
    [Fn("void(IntPtr self, ushort count)")]
    public const string GameObjectArrayClean = "_ZN16CGameObjectArray5CleanEt";
    [Fn("IntPtr(IntPtr self, int clientMode)")]
    public const string GameObjectArrayCtor = "_ZN16CGameObjectArrayC1Ei";
    [Fn("void(IntPtr self)")]
    public const string GameObjectArrayDtor = "_ZN16CGameObjectArrayD1Ev";
    [Fn("uint(IntPtr self, IntPtr s, byte* label)")]
    public const string ResGffGetFieldByLabel = "_ZN7CResGFF15GetFieldByLabelEP10CResStructPKc";
    [Fn("void(IntPtr self)")]
    public const string ResGffReleaseResource = "_ZN7CResGFF15ReleaseResourceEv";
    [Fn("int(IntPtr self)")]
    public const string ResGffOnResourceFreed = "_ZN7CResGFF15OnResourceFreedEv";
    [Fn("int(IntPtr self)")]
    public const string ResGffOnResourceServiced = "_ZN7CResGFF18OnResourceServicedEv";
    [Fn("int(IntPtr self, byte* path)")]
    public const string ResGffGetDataFromFile = "_ZN7CResGFF15GetDataFromFileEPKc";
    [Fn("int(IntPtr self, void* ptr, int size, byte takeOwnership)")]
    public const string ResGffGetDataFromPointer = "_ZN7CResGFF18GetDataFromPointerEPvib";
    [Fn("void(IntPtr self)")]
    public const string ResGffInitializeForWriting = "_ZN7CResGFF20InitializeForWritingEv";
    [Fn("void(IntPtr self)")]
    public const string ResGffDtor = "_ZN7CResGFFD1Ev";

    // Walkmesh / Area load
    [Fn("float(IntPtr mesh, VectorArg pt)")]
    public const string WalkMeshComputeHeight = "_ZN18CNWTileSurfaceMesh13ComputeHeightE6Vector";
    [Fn("int(IntPtr mesh, int level, int depth, float x, float y, int startTri)")]
    public const string WalkMeshFindTriangle = "_ZN18CNWTileSurfaceMesh12FindTriangleEiiffi";
    [Fn("int(IntPtr mesh, int flags, IntPtr node, IntPtr start, IntPtr end)")]
    public const string WalkMeshCheckAabbOneWay = "_ZN18CNWTileSurfaceMesh19CheckAABBNodeOneWayEiP26CNWTileSurfaceMeshAABBNodeRK6VectorRS2_";
    [Fn("long()")]
    public const string WalkMeshGetLosMaterials = "_ZN18CNWTileSurfaceMesh15GetLOSMaterialsEv";
    [Fn("int(IntPtr mesh)")]
    public const string WalkMeshLoad = "_ZN18CNWTileSurfaceMesh12LoadWalkMeshEv";
    [Fn("void(IntPtr mesh)")]
    public const string WalkMeshLoadDefault = "_ZN18CNWTileSurfaceMesh19LoadDefaultWalkMeshEv";
    [Fn("void(IntPtr mesh)")]
    public const string WalkMeshDtor = "_ZN18CNWTileSurfaceMeshD1Ev";
    [Fn("void(IntPtr panel, int x, int y, IntPtr resref)")]
    public const string PanelAreaMapLoadIcons = "_ZN13CPanelAreaMap9LoadIconsEiiRK7CResRef";
    [Fn("void(IntPtr panel, int flags)")]
    public const string PanelAreaMapRefreshDisplay = "_ZN13CPanelAreaMap14RefreshDisplayEi";

    // Examine panels
    /// <summary><c>CGuiExaminePanel::s_pCurrentPanel</c>: the open examine panel, null when none.</summary>
    public const string ExamineCurrentPanel = "_ZN16CGuiExaminePanel15s_pCurrentPanelE";
    /// <summary><c>CNWCMessage::HandleServerToPlayerGuiInfoPopupMessage(byte minor)</c>: fills the open examine panel from
    /// the server's answer (2 item, 3 creature, 4 placeable, 5 trap, 6 door).</summary>
    [Fn("int(IntPtr msg, byte minor)")]
    public const string ExaminePopupMessage = "_ZN11CNWCMessage39HandleServerToPlayerGuiInfoPopupMessageEh";
    /// <summary><c>CGuiExamineGeneric::AddEffectList(ushort* icons, ushort count)</c>: adds one line and one icon per effect.</summary>
    [Fn("void(IntPtr panel, ushort* icons, ushort count)")]
    public const string ExamineAddEffects = "_ZN18CGuiExamineGeneric13AddEffectListEPtt";
    /// <summary><c>CGuiExamineItem::SortProperties()</c>: adds the item's properties as lines, the last the
    /// panel gets, and empties its list of them.</summary>
    [Fn("void(IntPtr panel)")]
    public const string ExamineSortProperties = "_ZN15CGuiExamineItem14SortPropertiesEv";
    /// <summary><c>CNWCMessage::SendPlayerToServerInput_Examine(uint oid)</c>: what every examine in the client sends.</summary>
    [Fn("void(IntPtr msg, uint oid)")]
    public const string SendInputExamine = "_ZN11CNWCMessage31SendPlayerToServerInput_ExamineEj";
    /// <summary><c>CNWCMessage::SendPlayerToServerStore_Identify(uint item)</c>: what the item panel's Identify button sends.</summary>
    [Fn("void(IntPtr msg, uint item)")]
    public const string SendStoreIdentify = "_ZN11CNWCMessage32SendPlayerToServerStore_IdentifyEj";
    /// <summary>Vtables of the spell and feat panels, which tell them from the other modal panels.</summary>
    public const string VtSpellInfoPanel = "_ZTV15CSpellInfoPanel";
    /// <inheritdoc cref="VtSpellInfoPanel"/>
    public const string VtFeatInfoPanel = "_ZTV14CFeatInfoPanel";

    // Net CRC / Uncompress / GUI bubbles / picking
    [Fn("uint(IntPtr net, byte* data, uint len)")]
    public const string NetCrcBlock = "_ZN17CNetLayerInternal8CRCBlockEPhj";
    [Fn("int(IntPtr net, uint playerId, byte* data, uint len)")]
    public const string NetUncompressMessage = "_ZN17CNetLayerInternal17UncompressMessageEjPhj";
    [Fn("void()")]
    public const string BubbleBumpAll = "_ZN21CGuiInGamePopUpBubble14BumpAllBubblesEv";
    public const string ChatBubbleModeGlobal = "_ZN21CGuiInGamePopUpBubble17s_nChatBubbleModeE";
    public const string DoBubbleBumpGlobal = "g_bDoBubbleBump";
    public const string AllInGameBubblesList = "_ZN21CGuiInGamePopUpBubble21s_lstAllInGameBubblesE";
    [Fn("void(IntPtr panel, VectorArg pos)")]
    public const string GuiPanelSetPosScreenVec = "_ZN9CGuiPanel23SetPositionScreenVectorE6Vector";
    [Fn("void(IntPtr guiMan, IntPtr obj)")]
    public const string GuiManCleanupDangling = "_ZN7CGuiMan23CleanupDanglingPointersEP10CGuiObject";
    [Fn("void(IntPtr guiMan, IntPtr panel)")]
    public const string GuiManAddPanel = "_ZN7CGuiMan8AddPanelEP9CGuiPanel";
    [Fn("void(IntPtr guiMan, IntPtr panel)")]
    public const string GuiManRemovePanel = "_ZN7CGuiMan11RemovePanelEP9CGuiPanel";
    [Fn("void(IntPtr intern, IntPtr* objOut, IntPtr posOut, int* kindOut, int flag)")]
    public const string FeedbackHitCheck = "_ZN21CClientExoAppInternal16FeedbackHitCheckEPP10CNWCObjectP6VectorPii";

    /// <summary>A symbol's Windows resolution, in four forms and no fifth: every constant has a row, so an absence is
    /// never both "never looked" and "deliberately Linux-only". <see cref="Nm"/>/<see cref="At"/> resolve,
    /// <see cref="LinuxOnly"/> is a decision, and <see cref="Hole"/> is the only form that counts against the port.</summary>
    private readonly record struct Win(string? Name, bool At, string? Why, bool Counted);

    /// <summary>Name-exported on Windows: resolve the MSVC mangling the way Linux resolves Itanium.</summary>
    private static Win Nm(string msvc) => new(msvc, false, null, false);
    /// <summary>Not exported: absolute = runtime module base + the running build's RVA for it (its
    /// <c>rva</c> line in <c>Framework/Builds/*.tsv</c>), build-locked by the PE stamp.</summary>
    private static Win At() => new(null, true, null, false);
    /// <summary>A decision: this symbol is not wanted on Windows, and <paramref name="why"/> says why. Does
    /// not count -- AGENTS.md's rule is that the absence be DECLARED, not that it be filled.</summary>
    private static Win LinuxOnly(string why) => new(null, false, why, false);
    /// <summary>Not yet anchored. Counts, and is printed by <c>/knobs</c> beside EngineLayout's unresolved
    /// offsets: parity is the constraint, so a named instrument is a waypoint, never an exit.</summary>
    private static Win Hole(string why) => new(null, false, why, true);

    /// <summary>Linux name -> Windows resolution. Only symbols that DO resolve on Windows are listed: a
    /// missing key and an explicit <c>default</c> entry take the same branch in <see cref="Resolve"/> and emit
    /// the same log line, so the Linux-only majority is listed once, as its constant, and nowhere else.
    /// See docs/windows-symbols.md for how each anchor was derived.</summary>
    private static readonly Dictionary<string, Win> _win = new()
    {
        // --- exported on Windows (shared engine): resolve by MSVC name ---
        [HandleWMKeyDown]   = Nm("?HandleWMKeyDownMessage@@YAHII@Z"),
        [WinMessageHandler] = Nm("?WinMessageHandler@@YAHPEATSDL_Event@@@Z"),
        [SwapBuffers]       = Nm("?SwapBuffers@GLRender@@CAXPEAUSDL_Window@@@Z"),
        [MovieShowFrame]    = Nm("?ShowFrame@CExoMoviePlayerInternal@@AEAAXHHHH@Z"),   // rva 0x233b20
        [ExoStringInit]     = Nm("?InitFromCharArray@CExoString@@AEAAAEAV1@PEBDI@Z"),
        [C2DAGetCExoStringEntry] = Nm("?GetCExoStringEntry@C2DA@@QEAAHHAEBVCExoString@@PEAV2@@Z"),
        [C2DAGetINTEntry]   = Nm("?GetINTEntry@C2DA@@QEAAHHAEBVCExoString@@PEAH@Z"),
        [C2DAGetINTEntryByLabel] = Nm("?GetINTEntry@C2DA@@QEAAHAEBVCExoString@@0PEAH@Z"),
        [TwoDimGetCached2DA] = Nm("?GetCached2DA@CTwoDimArrays@@QEAAPEAVC2DA@@VCExoString@@H@Z"),
        [SoundPlay3DOneShot] = Nm("?Play3DOneShotSound@CExoSound@@QEAAXAEBVCResRef@@VVector@@MEIE@Z"),
        [SoundPlayOneShot]  = Nm("?PlayOneShotSound@CExoSound@@QEAAXAEBVCResRef@@EIE@Z"),
        [ExoSound]          = Nm("?g_pExoSound@@3PEAVCExoSound@@EA"),
        [AreaGetSurfaceMaterial] = At(),
        [Rules]             = Nm("?g_pRules@@3PEAVCNWRules@@EA"),
        [ExoStringDtor]     = Nm("??1CExoString@@QEAA@XZ"),
        [AppManager]        = Nm("?g_pAppManager@@3PEAVCAppManager@@EA"),
        [ExoBase]           = Nm("?g_pExoBase@@3PEAVCExoBase@@EA"),   // userdir CExoString@0x38 identical on both builds
        [ExoConfigGetBool]   = Nm("??$Get@_N@CExoConfig@@QEAA_NAEBV?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@_N@Z"),
        [ExoConfigGetLong]   = Nm("??$Get@_J@CExoConfig@@QEAA_JAEBV?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@_N@Z"),
        [ExoConfigGetDouble] = Nm("??$Get@N@CExoConfig@@QEAANAEBV?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@_N@Z"),
        [AurPrintString]     = Nm("?AurPrintString@@YAXPEBDHHMMMM0@Z"),   // the whole Aurora layer is name-exported

    // ---- the engine camera behaviours ----
        // Read straight off nwmain.exe's export table.
        // All thirteen Controls are `?Control@<Class>@@UEAAHM@Z`: `H` return, `M` (float) argument, no
        // by-value crossing, so one declared signature covers both platforms.
        [BehaviorControl]               = Nm("?Control@CAurBehavior@@UEAAHM@Z"),
        [AttachControl]                 = Nm("?Control@CAurBehaviorAttach@@UEAAHM@Z"),
        [AttachTranslateControl]        = Nm("?Control@CAurBehaviorAttachTranslate@@UEAAHM@Z"),
        [AttachRotateControl]           = Nm("?Control@CAurBehaviorAttachRotate@@UEAAHM@Z"),
        [AttachNoOrientationControl]    = Nm("?Control@CAurBehaviorAttachNoOrientation@@UEAAHM@Z"),
        [AttachGuiScaleControl]         = Nm("?Control@CAurBehaviorAttachGUIScale@@UEAAHM@Z"),
        [CrossSceneAttachControl]       = Nm("?Control@CAurBehaviorCrossSceneAttach@@UEAAHM@Z"),
        [CrossSceneAttachOffsetControl] = Nm("?Control@CAurBehaviorCrossSceneAttachWithOffset@@UEAAHM@Z"),
        [SubwindowControl]              = Nm("?Control@CAurBehaviorSubwindow@@UEAAHM@Z"),
        [NavigateControl]               = Nm("?Control@CAurBehaviorNavigate@@UEAAHM@Z"),
        [CameraLooseFollowControl]      = Nm("?Control@CAurBehaviorCameraLooseFollow@@UEAAHM@Z"),
        [CameraOnAStickControl]         = Nm("?Control@CAurBehaviorCameraOnAStick@@UEAAHM@Z"),

        // --- not exported (client GUI / CNWCMessage): Windows RVA, one per build in Framework/Builds/*.tsv.
        //     Anchored on build 0x68e408bc; see docs/windows-symbols.md for how each was. ---
        [HandleServerToPlayerMessage] = At(),
        [HandleServerToPlayerLogin]   = At(),
        [SendPlayerToServerMessage]   = At(),
        [SendDeviceAdvertiseProperty] = At(),
        // the area-loaded hold; none returns a class by value. Anchors in docs/windows-symbols.md.
        [SendAreaLoaded]              = At(),
        [AreaSetTile]                 = At(),
        [StartLoadBar]                = At(),
        [AreaLoadArea]                = At(),
        [AreaAddPlaceableStatic]      = At(),
        [GetNWCMessage]               = At(),
        [SetFocusChatPrompt]          = At(),
        [ChatHandleEnter]             = At(),
        [ChatHandleEsc]               = At(),
        [ChatHandleLMouseDown]        = At(),   // Notify event enum 1
        [ChatHandleLoseFocus]         = At(),   // Notify event enum 2
        [TurnOffKeyboardModal]        = At(),   // anchored via CGuiEdit::SetFocus (call after KeyboardModeOn)
        [UpdateQuickBarAppearance]    = At(),   // anchored via a caller of CExoInput::GetModalKeys that sets the bar's row
        // Footgun: nwmain.exe statically links the CRT, so the panel frees via the game's own
        // operator delete -- allocate from the game's own operator new (build-locked RVA) or the
        // cross-heap free corrupts. Scalar operator new(size_t), VS2017/2019 release.
        [OperatorNew]                 = At(),
        [OperatorDelete]              = At(),   // void thunk to _free_base; pairs with the operator new above
        [EncodingFromUtf8] = Nm("?FromUTF8@Encoding@@YA?AV?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@std@@PEBDW4Locale@1@@Z"),

        // --- consent modal + input, name-exported on Windows (verified in nwmain.exe's export table) ---
        [OkCancelCtor]    = Nm("??0CPanelOkCancel@@QEAA@XZ"),
        [OkCancelActivate]= Nm("?Activate@CPanelOkCancel@@QEAAXVCExoString@@II@Z"),
        [GuiMan]          = Nm("?g_pGuiMan@@3PEAVCGuiMan@@EA"),
        [GetGuiScale]     = Nm("?GetGUIScale@CAurora@@SAMXZ"),   // CAurora shared-engine class -> name-exported
        [SdlGetKeyName]   = Nm("SDL_GetKeyName"),
        [SdlGetKeyFromName] = Nm("SDL_GetKeyFromName"),
        [SdlGetScancodeFromKey] = Nm("SDL_GetScancodeFromKey"),
        [WalkPlayerToPoint] = At(),          // action camera: "gui_nowalk" string, unique on both builds
        [FeedbackHitCheckHostile] = At(),    // action camera: the picker with GetHeightTransition (Callees)
        [FeedbackHitCheckNonHostile] = At(), // action camera: the other picker, same caller cluster
        [SetHitcheckIgnoreList] = At(),      // called from FeedbackHitCheckHostile right before raycast (0x458 ignore list)
        [SdlGetModState]  = Nm("SDL_GetModState"),
        [SdlGetKeyboardFocus] = Nm("SDL_GetKeyboardFocus"),
        [SdlShowSimpleMessageBox] = Nm("SDL_ShowSimpleMessageBox"),
        // head tracking: the three Gob/Part/LookAtAnimation symbols are shared-engine exports; only the
        // CNWC* chooser needs an anchor (its Windows caller-of-"HEADTRACK" chain, docs/windows-symbols.md).
        [UpdateLookAt]       = At(),
        [PlayFootstep]       = At(),
        [BeginLookAtAnimate] = Nm("?BeginLookAtAnimate@Gob@@UEAAXPEAVCAurObject@@PEBD1MMMM@Z"),
        [GobAnimate] = Nm("?Animate@Gob@@UEAAXM@Z"),
        [AnimateHierarchy] = Nm("?AnimateHierarchy@@YAXPEAVPart@@PEAVMdlNode@@MMM@Z"),
        [CtrlGetQuaternion] = Nm("?GetQuaternionValue@NewController@@QEAAHMPEAVMdlNode@@AEAVQuaternion@@@Z"),
        [CtrlGetVector] = Nm("?GetVectorValue@NewController@@QEAAHMPEAVMdlNode@@AEAVVector@@@Z"),
        [PositionScaleFactor] = Nm("?position_scale_factor@@3MA"),
        [AnimGetName] = At(),   // the only user of "pausewalkfl" and "runfr" (and every "CustomNN" name)
        [SpawnHitVisuals] = At(),   // anchor: its own "SpawnHitVisuals" log tag, 5 refs all inside it
        [LookAtControl]      = Nm("?Control@LookAtAnimation@@UEAAXXZ"),
        // ---- the anim runtime ----
        // auto-target: CActionTarget is client-side (not name-exported on Windows). Both anchored by the
        // 'AcTg' GetGuiObjType tag cluster and confirmed by decompile -- ActivateTargetMode is the same
        // CaptureMouse/CaptureKeyboard/RegisterUpdate/RegisterActionTargetGUI body, HandleLMouseDown the
        // same GetMousePos -> hit-check -> allowed-list scan -> fire.
        [ActivateTargetMode]      = At(),
        [ActionTargetLMouseDown]  = At(),
        [ActionTargetUpdate]      = At(),   // GetMousePos -> hit-check (mask 0xf) -> pick -> allowed scan -> SetMouseCursor
        [UpdateSpellTargetingStaticData] = At(), // called by CGui{Spell,Creature,Item}ActionTarget and CActionTargetCommandLine right before ActivateTargetMode
        // tab-target: the click seam is the callee PerformLButtonDownAction (rva 0x6f02c0, the one caller
        // of WalkPlayerToPoint) runs on a verdict-2 pick, same type-byte switch as Linux @0x660830; the colour
        // globals are the DAT_ refs of the Windows HiliteAreaObjects (rva 0x7db2f0), per attitude branch.
        [PerformDefaultActionOnObject] = At(),
        [SdlGetKeyboardState] = Nm("SDL_GetKeyboardState"),
        [HiliteEnemy]     = At(),
        [HiliteFriend]    = At(),
        [HiliteNeutral]   = At(),
        [HilitePlaceable] = At(),
        [HiliteDoor]      = At(),
        // hotkey suppression while any vanilla text field captures keys (console etc.) -- shared-engine
        // CExoInput, name-exported on Windows. (Chat also uses ExoInput but stays Linux-only for now.)
        [ExoInput]        = Nm("?g_pExoInput@@3PEAVCExoInput@@EA"),
        [GetKeyboardMode] = Nm("?GetKeyboardMode@CExoInput@@QEAAHXZ"),
        [GetMouseMode]    = Nm("?GetMouseMode@CExoInput@@QEAAEXZ"),
        // The framework keyboard gate (UiInputService.KbGate): without these the engine mode never toggles, so
        // typed letters drive WASD and a stuck-on mode eats the Enter that reopens the box.
        [KeyboardModeOn]  = Nm("?KeyboardModeOn@CExoInput@@QEAAXXZ"),
        [KeyboardModeOff] = Nm("?KeyboardModeOff@CExoInput@@QEAAXXZ"),
        [GuiObjectHitCheck] = Nm("?GuiObjectHitCheck@CGuiMan@@QEAAPEAVCGuiObject@@HHHH@Z"),
        [GuiManHandleGuiTimer] = Nm("?HandleGuiTimer@CGuiMan@@QEAAXH@Z"),
        [GuiManShowTooltipText] = Nm("?ShowTooltipText@CGuiMan@@QEAAXAEBVCExoString@@H@Z"),
        [GuiManHideTooltipText] = Nm("?HideTooltipText@CGuiMan@@QEAAXXZ"),
        [AurPartTriggerCreate] = Nm("?AurPartTriggerCreate@@YAPEAVPartTrigger@@PEAVCAurScene@@PEAVVector@@HHPEAMPEAX@Z"),
        [AurPartTriggerDelete] = Nm("?AurPartTriggerDelete@@YAXPEAVCAurScene@@PEAVPartTrigger@@@Z"),
        [AurPartTriggerReleaseMemory] = Nm("?AurPartTriggerReleaseMemory@@YAXPEAVPartTrigger@@@Z"),
        [AurPartTriggerSetHighlight] = Nm("?AurPartTriggerSetHighlight@@YAXPEAVPartTrigger@@_NM1@Z"),
        [AurPartTriggerSetHighlightParams] = Nm("?AurPartTriggerSetHighlightParams@@YAXPEAVPartTrigger@@AEBVVector@@M_NM@Z"),
        [GuiManHandleKeyPress] = Nm("?HandleKeyPress@CGuiMan@@QEAAHH@Z"),
        [GuiManHandleMouseMove] = Nm("?HandleMouseMove@CGuiMan@@QEAAXHH@Z"),
        [GuiManHandleLMouseDown] = Nm("?HandleLMouseDown@CGuiMan@@QEAAHH@Z"),
        [GuiManHandleLMouseUp] = Nm("?HandleLMouseUp@CGuiMan@@QEAAXXZ"),
        [GuiManReleaseMouse] = Nm("?ReleaseMouse@CGuiMan@@QEAAXPEAVCGuiObject@@@Z"),
        [GuiDragBarHandleLMouseDown] = Nm("?HandleLMouseDown@CGuiDragBar@@MEAAXXZ"),
        [GuiDragBarHandleMouseMoveCaptured] = Nm("?HandleMouseMoveCaptured@CGuiDragBar@@MEAAXHH@Z"),
        [GuiDragBarHandleLMouseUp] = Nm("?HandleLMouseUp@CGuiDragBar@@MEAAXXZ"),
        [GuiObjectHandleLMouseDown] = Nm("?HandleLMouseDown@CGuiObject@@MEAAXXZ"),
        [GuiManRefreshMouseModel] = Nm("?RefreshMouseModel@CGuiMan@@QEAAXXZ"),
        [GuiEditHandleLMouseDown] = Nm("?HandleLMouseDown@CGuiEdit@@MEAAXXZ"),
        [GuiEditSetFocus] = Nm("?SetFocus@CGuiEdit@@QEAAXXZ"),
        // the vanilla prompt's own text read; sret order branches at the call site (PromptCommandService).
        [GuiEditGetText]  = Nm("?GetText@CGuiEdit@@QEAA?AVCExoString@@XZ"),

        // --- the CX window rig: glyph bake, GL loader, engine state hand-back, SDL text/clipboard.
        //     All extern "C" or shared-engine statics, name-exported. Portraits stay Linux-only: the CAurTexture
        //     vtables AurTex keys on resolve by RVA below. ---
        [StbttInitFont]              = Nm("stbtt_InitFont"),
        [StbttGetFontOffsetForIndex] = Nm("stbtt_GetFontOffsetForIndex"),
        [StbttScaleForPixelHeight]   = Nm("stbtt_ScaleForPixelHeight"),
        [StbttGetFontVMetrics]       = Nm("stbtt_GetFontVMetrics"),
        [StbttGetCodepointHMetrics]  = Nm("stbtt_GetCodepointHMetrics"),
        [StbttFindGlyphIndex]        = Nm("stbtt_FindGlyphIndex"),
        [StbttGetCodepointBitmapBox] = Nm("stbtt_GetCodepointBitmapBox"),
        [StbttMakeCodepointBitmap]   = Nm("stbtt_MakeCodepointBitmap"),
        [StbttGetCodepointSDF]       = Nm("stbtt_GetCodepointSDF"),
        [StbttFreeSDF]               = Nm("stbtt_FreeSDF"),
        // the engine's own stb_truetype pack API + codepage mapper, name-exported on both OSes.
        [StbttPackBegin]             = Nm("stbtt_PackBegin"),
        [StbttPackEnd]               = Nm("stbtt_PackEnd"),
        [StbttPackSetOversampling]   = Nm("stbtt_PackSetOversampling"),
        [StbttPackFontRanges]        = Nm("stbtt_PackFontRanges"),
        [AuroraTtfLoad]              = Nm("?Load@CAuroraTTFTexture@@QEAAXMPEAHHMMMPEAUAurTTFData@@@Z"),
        [EncodingSingleCharToUtf8]   = Nm("?SingleCharToUTF8@Encoding@@YAHDW4Locale@1@@Z"),
        [SdlGlGetProcAddress]        = Nm("SDL_GL_GetProcAddress"),
        [SdlGetMouseState]           = Nm("SDL_GetMouseState"),
        [SdlCaptureMouse]            = Nm("SDL_CaptureMouse"),
        [SdlSetWindowSize]           = Nm("SDL_SetWindowSize"),
        [SdlGetWindowSize]           = Nm("SDL_GetWindowSize"),
        [SdlGetWindowFlags]          = Nm("SDL_GetWindowFlags"),
        [MainWindow]                 = Nm("?g_pWindow@@3PEAUSDL_Window@@EA"),
        [SdlStartTextInput]          = Nm("SDL_StartTextInput"),
        [SdlGetClipboardText]        = Nm("SDL_GetClipboardText"),
        [SdlSetClipboardText]        = Nm("SDL_SetClipboardText"),
        [SdlFree]                    = Nm("SDL_free"),
        [RiResetRenderStates]        = Nm("?ResetRenderStates@RenderInterface@@SAXXZ"),
        [RiCheckUniformData]         = Nm("?CheckAndUpdateUniformDirtyDataForFrame@RenderInterface@@SAXM@Z"),
        [RiBindBuffer]               = Nm("?BindBuffer@RenderInterface@@SAXII@Z"),
        [GuiPanelDeactivate]         = Nm("?Deactivate@CGuiPanel@@QEAAXH@Z"),
        [GuiPanelHide]               = Nm("?Hide@CGuiPanel@@QEAAXXZ"),
        [GuiManFindInActivePanels]   = Nm("?FindInActivePanels@CGuiMan@@QEAA_NPEAVCGuiPanel@@@Z"),
        [GuiPanelUnHide]             = Nm("?UnHide@CGuiPanel@@QEAAXXZ"),
        [GuiModalPanelDeactivate]    = Nm("?Deactivate@CGuiModalPanel@@QEAAXH@Z"),
        [GuiPanelUnToggleOff]        = Nm("?UnToggleOff@CGuiPanel@@QEAAXXZ"),
        // Portraits: the texture guard keys on the two vftables. Not exported; RVAs from the RTTI type descriptors
        // (`.?AVCAurTexture@@` / `.?AVCAurTextureBasic@@` -> complete-object locator -> vftable). MSVC's symbol
        // IS the object's first word (no Itanium +0x10 RTTI skew) -- AurTex.Attach knows.
        [AurTextureGet]              = Nm("?AurTextureGet@@YAPEAVCAurTexture@@PEBDPEAV1@0PEAHH_N@Z"),
        [AurTextureGetTID]           = Nm("?AurTextureGetTID@@YAIPEAVCAurTexture@@@Z"),
        [AurTextureVtbl]             = At(),
        [AurTextureBasicVtbl]        = At(),

        // --- chat: client GUI + CNWCMessage senders, RVA, build 0x68e408bc. Anchors in docs/windows-symbols.md.
        //     Win64 ABI notes: every by-value CExoString arrives as a pointer the CALLEE destroys; CResRef too. ---
        [AppendToMsgBuffer]      = At(),
        [AppendToChatBuffer]     = At(),
        [ChatWindowSetFilter]    = At(),
        [ChatWindowShow]         = At(),   // shown flag +0xaf0 (Linux +0xc68)
        [ChatPromptShow]         = At(),   // shown flag +0x200 (Linux +0x230)
        [ChatPromptSetFocus]     = At(),
        [ChatPromptCtor]         = At(),
        [ChatWindowDoSplitScreen]= At(),
        [QuickChatActivate]      = At(),   // not exported; CQuickChat is client-only (CX-780)
        [QuickChatUnHide]        = At(),
        [QuickChatMouseSelect]   = At(),
        [ShowChatPrompt]         = At(),
        [PrepChatPromptForTell]  = At(),
        [NotifyServerGuiEvent]   = At(),
        [GetPlayerByPlayerName]  = At(),
        [GetPlayerByCreatureName]= At(),
        [AddFeedbackMessage]     = At(),
        [SendPartyAction]        = At(),
        [GetDebugMode]           = At(),
        [GetModule]              = At(),
        [SendChatTalk]           = At(),   // major 9 minor 1
        [SendChatShout]          = At(),   // minor 2
        [SendChatWhisper]        = At(),   // minor 3
        [SendChatTell]           = At(),   // minor 4, WriteBOOL(1) + two strings (TellName)
        [SendChatTellId]         = At(),   // minor 4, WriteBOOL(0) + WriteDWORD(id)
        [SendChatParty]          = At(),   // minor 6
        [SendChatDM]             = At(),   // minor 0xe
        [FuncInterp]             = Nm("?FuncInterp@@YAPEBDPEAD@Z"),

        // --- nameplates / combat text / dialog, build 0x68e408bc. Anchors in docs/windows-symbols.md.
        //     Win64 ABI: sret comes AFTER `this` (GetSimpleString, the GetPortrait virtual); a by-value Vector
        //     arrives as a pointer; a by-value CExoString is the callee's to destroy. ---
        [TlkTable]           = Nm("?g_pTlkTable@@3PEAVCTlkTable@@EA"),
        [TlkGetSimpleString] = Nm("?GetSimpleString@CTlkTable@@QEAA?AVCExoString@@I@Z"),
        [TlkSetOverride]     = Nm("?SetOverride@CTlkTable@@QEAAXIAEBVCExoString@@@Z"),
        [TlkClearOverrides]  = Nm("?ClearOverrides@CTlkTable@@QEAAXXZ"),
        [TlkOpenFileAlternate] = Nm("?OpenFileAlternate@CTlkTable@@QEAAHAEBVCExoString@@@Z"),
        [TlkCloseFileAlternate] = Nm("?CloseFileAlternate@CTlkTable@@QEAAXXZ"),
        [TlkReload]          = Nm("?Reload@CTlkTable@@QEAAHXZ"),
        [RulesReloadAll]     = Nm("?ReloadAll@CNWRules@@QEAAXXZ"),
        [GetViewPort]        = Nm("?GetViewPort@RenderInterface@@SAXPEAM@Z"),
        [GetGameObject]      = At(),
        [GetObjectName]      = At(),
        [ShowDialogEntry]    = At(),
        [ShowDialogReplies]  = At(),
        [ShowReplyChosen]    = At(),   // destroys its by-value CExoString: a skip must too
        [CloseDialog]        = At(),
        [SendDialogReply]    = At(),
        [SetChatBubbleMode]  = At(),
        [CreatureShowFeedbackBubbleText]  = At(),   // plated flag +0x448
        [PlaceableShowFeedbackBubbleText] = At(),   // +0x1f8
        [ItemShowFeedbackBubbleText]      = At(),   // `this` = the CNWCObject subobject, flag +0x264
        [SetPopUpBubbleText] = At(),
        [HandleServerToPlayerChat] = At(),   // major 9
        [HiliteAreaObjects]  = At(),   // the callee of HandleTooltip (rva 0x6ef7d0, anchored by "graphics.keyholing.with-tooltip")
        [PlaceableUpdateDelete] = At(),   // __FUNCSIG__ "int __cdecl CNWCMessage::HandleServerToPlayerPlaceableUpdate_Delete(void)"
        [ShowFloatyText]     = At(),

        // --- the three CNWC* anchors Alloy's highlight and border ring hook. No CNWC* class is
        //     name-exported on Windows, so each was anchored by a compiler-invariant string and confirmed
        //     against the named Linux original (docs/windows-symbols.md).
        [RefreshHilite]    = At(),   // its own ExoLog nwcanimbase.cpp:0x123a; channels +0x9c/+0xb0/+0xc8
        [AreaLoadBorder]   = At(),   // __FUNCSIG__ "int __cdecl CNWCArea::LoadBorder(class CGuiAreaLoadscreen *,float)"
        [AreaReloadBorder] = At(),   // HandleServerToPlayerArea's flag-bit-2 branch; deletes (vt+0x50) + respawns (vt+0x30)
        // SetWeather anchored by its own "weatherlight"/"ModelLightning" strings (the only user of either);
        //       Start/Stop are the two callees of HandleServerToPlayerArea's case 4 (ReadBOOL ? Start : Stop), bodies
        //       identical to Linux (+0x2f1, +0x2ec = 6000, CNWCAmbientSound::Rain). All field offsets Same.
        [TileSetGet]       = Nm("?GetTileSet@CNWTileSetManager@@QEAAPEAVCNWTileSet@@AEBVCResRef@@@Z"),
        [AreaSetWeather]      = At(),
        [AreaStartWeather]    = At(),
        [AreaStopWeather]     = At(),
        [AmbientSoundThunder] = At(),

        // --- the day/night machine. Anchor chain, all confirmed body-for-body against the Linux originals
        //     and all field displacements identical: the two global-light setters by their unique
        //     "controlpart sun gidy_sun_amb|gidy_sun_diff color %f %f %f" strings; SetFog / SetFogAmount by
        //     "mainscene.fogcolor %f %f %f" (the only two users); SetTimeOfDayState from the anchored
        //     ModuleMinutesPerHour read, and the four SetAs* as its state-1/2/3/4 callees; SetGlobalLightDirection
        //     as SetAsDay's direction callee; UpdateDayNightCycle and CNWCArea::Update as its only caller pair
        //     ("flash0%i" + "PNL_LIGHTNING" are unique to Update); HandleServerToPlayerArea as the sole caller of
        //     LoadArea, SetAsDawn, SetAsDusk, SetAreaLightColor and SetFogColors, which also anchors those three.
        [ModuleSetTimeOfDayState]     = At(),
        [AreaSetAsDawn]               = At(),
        [AreaSetAsDusk]               = At(),
        [AreaSetAsDay]                = At(),
        [AreaSetAsNight]              = At(),
        [AreaUpdateDayNightCycle]     = At(),
        [AreaUpdate]                  = At(),
        [AreaSetGlobalLightAmbient]   = At(),
        [AreaSetGlobalLightDiffuse]   = At(),
        [AreaSetGlobalLightDirection] = At(),
        [AreaSetAreaLightColor]       = At(),
        [AreaSetAreaLightDirection]   = At(),
        [AreaSetFogColors]            = At(),
        [AreaSetFogAmount]            = At(),
        [AreaSetFog]                  = At(),
        [HandleServerToPlayerArea]    = At(),
        [ShadowAlpha]                 = Nm("?shadowalpha@@3MA"),

        // --- the rest of the table. The 142 Nm rows below are MECHANICAL -- MSVC mangling carries the
        // return type Itanium drops, so llvm-undname over nwmain.exe's 18237 exports pairs on
        //     (qualified name + parameter list) with nothing left ambiguous; the pass reproduces all 39
        //     hand-derived Nm rows above exactly, which is what licenses the other 142. The At rows and the
        //     two declared absences are per-row measurements or decisions; see the ticket.
        [AddPartsToDrawBuckets] = Nm("?AddPartsToDrawBuckets@Scene@@QEAAXXZ"),
        [AurResFree] = Nm("?AurResFree@@YAXPEAX@Z"),
        [AurResGet] = Nm("?AurResGet@@YAPEAXPEBD0PEAH_N@Z"),
        // all five name-exported; GetResource/ReleaseResource are statics, so the 10-byte header
        // and the (name, ext, size) order are the same on both builds (Windows rva 0xf63d0 / 0xf7620).
        [AuroraGetResource] = Nm("?GetResource@CAuroraInterface@@SAPEAXPEBD0PEAH@Z"),
        [AuroraReleaseResource] = Nm("?ReleaseResource@CAuroraInterface@@SAXPEAX@Z"),
        [BinaryFindModel] = Nm("?BinaryFindModel@@YAPEAVModel@@PEBD@Z"),
        [ExoLogEmitStartupInfo] = Nm("?EmitStartupInfo@ExoLog@@YAXXZ"),
        [ModelTable] = Nm("?Models@@3V?$List@PEAVModel@@@@A"),
        [FindAnimation] = Nm("?FindAnimation@@YAPEAVAnimation@@PEAVModel@@PEBD@Z"),
        [FindAnimScale] = Nm("?FindAnimScale@@YAMPEAVModel@@PEAVAnimation@@@Z"),
        [TileSetGetTileData] = Nm("?GetTileData@CNWTileSet@@QEAAPEAVCNWTileData@@H@Z"),
        [TileDataGetModelResRef] = Nm("?GetModelResRef@CNWTileData@@QEAA?AVCResRef@@XZ"),
        [AurResGetData] = Nm("?AurResGetData@@YAPEADH@Z"),
        // the model load funnel. All four name-exported; the MSVC names carry the return types
        // (Model*, MaxTree*, Gob*) Itanium drops, and GetResource's `SA` says it is static -- no `this`.
        [FindModel] = Nm("?FindModel@@YAPEAVModel@@PEBD@Z"),
        [IoReadSync] = Nm("?ReadSync@IODispatcher@@QEAAPEAVMaxTree@@PEBD@Z"),
        [SpawnPartsForTile] = Nm("?SpawnPartsForTile@@YAPEAVGob@@PEBDAEBVVector@@AEBVQuaternion@@HHAEAV?$List@PEAVPart@@@@@Z"),
        [AurTextureBindInUnit] = Nm("?BindInUnit@CAurTexture@@UEAAXIH@Z"),
        [AurTextureBuildAndStoreTexture] = Nm("?BuildAndStoreTexture@CAurTextureBasic@@QEAAXXZ"),
        [AurTextureBuildAndStoreAll] = Nm("?AurTextureBuildAndStoreAll@@YAXXZ"),
        [AurResetTexture] = Nm("?AurResetTexture@@YAXPEBD@Z"),
        [AurTextureRefreshAll] = Nm("?AurTextureRefreshAll@@YAXXZ"),
        [RefreshTextures] = Nm("?RefreshTextures@@3V?$List@PEAVCAurTextureBasic@@@@A"),
        [MaterialInitializeTextures] = Nm("?InitializeTextures@Material@@QEAAXPEBD000@Z"),
        [AurTextureConstructImage] = Nm("?ConstructImage@CAurTextureBasic@@QEAAXXZ"),
        [AurTextureGlImageBasic] = Nm("?glImageBasic@CAurTextureBasic@@QEAAH_N@Z"),
        [OperatorNewArray] = Nm("??2MaxTree@@SAPEAX_K@Z"),
        [LerpFloatLerped] = Nm("?Lerped@LerpFloat@@QEBAMXZ"),
        [LodScaleFactor] = Nm("?g_fLODScaleFactor@@3MA"),
        [BinBucket] = Nm("?binbucket@@3V?$List@PEAVCAurTriangleBin@@@@A"),
        [CapBuckets] = Nm("?capbuckets@@3PAVBucket@@A"),
        [FadeBuckets] = Nm("?fadebuckets@@3V?$List@VBucket@@@@A"),
        [MeshShadowBucket] = Nm("?meshshadowbucket@@3V?$List@PEAVPartTriMesh@@@@A"),
        [StaticShadowBucket] = Nm("?staticshadowbucket@@3V?$List@PEAVPartShadow@@@@A"),
        [CResCtor] = Nm("??0CRes@@QEAA@XZ"),
        [CResDump] = Nm("?Dump@CRes@@QEAAXH@Z"),
        [ClientAiUpdateState] = Hole("CClientAIMaster is not exported (only CServerAIMaster is)"),
        [CurrentCamera] = Nm("?CurrentCamera@@3PEAVCamera@@EA"),
        [CameraFollowControl] = Nm("?Control@CAurBehaviorCameraFollow@@UEAAHM@Z"),
        // verified against the shipped PE's export table, not derived.
        [CameraFollowCtor] = Nm("??0CAurBehaviorCameraFollow@@QEAA@PEAVCAurObject@@0@Z"),
        // CNWCModule has 0 exports; both found by offset signature (+0x2bc flag, +0x134, +0x88/+0x8c impulse,
        // +0x280) with tools/ghidra/ScanOffsets.java -- bodies decompile identical to Linux, vtable slots -8.
        [TurnCamera] = At(),
        [TiltCamera] = At(),
        [SetDialogCamera] = At(),   // dialog message handler (0x7962f0) callee; writes CNWCModule+0x258 (EngineLayout)
        [UpdateDriveMode] = At(),   // the one function carrying both 499999 and 250000 (ScanOffsets)
        [WalkUpdateLocation] = At(),   // the one function with both "RUNDIST" and "WALKDIST" (StringRefs)
        [TestDirectLine] = At(),       // WalkPlayerToPoint's 7-slot line-test callee (docs/windows-symbols.md)
        [AreaNoNonWalkPolysInDoors] = Nm("?NoNonWalkPolysInDoors@CNWArea@@QEAAHMMMMMMMIAEAIHPEAV?$CExoArrayList@PEAVCGameObject@@@@H@Z"),
        [CreatureSetWayPoints] = At(), // EvaluateNewWayPoints's and CreatureUpdate_Update's waypoint array writer (+0x298/+0x2a0/+0x2d0)
        [ObjSetAnimation] = At(),      // WalkUpdateLocation arrival tail callee (writes CNWCObject+0x5c and calls animBase+0x80)
        [HandleServerToPlayerCreatureUpdate_Update] = At(), // creature update message handler citing "HandleServerToPlayerCreatureUpdate_Update"
        [ObjFadeObject] = At(),         // CNWCObject::FadeObject (+0xa8/+0xa9/+0xac/+0xb0 fade machine, verified in nwmain.exe)
        [PlaceableUpdateWalkMesh] = At(), // CNWCPlaceable vtable slot 38 (+0x130): calls GetPlaceMeshManager + AddStaticObject/ReplaceStaticObject
        [AreaRemoveStaticObject] = Nm("?RemoveStaticObject@CNWArea@@QEAAXH@Z"),
        [AiMasterNoCreaturesOnLine] = At(), // CNWCArea::TestDirectLine's creature-list line callee (walks CClientAIList +0x08/+0x10/+0x18)
        [ClearLineOfSightOneWay] = At(),   // the client area's (from*, to*, hit*) sight test; body matched to Linux's
        [SdlSetRelativeMouseMode] = Nm("SDL_SetRelativeMouseMode"),
        [SdlWarpMouseInWindow] = Nm("SDL_WarpMouseInWindow"),
        [SdlShowCursor] = Nm("SDL_ShowCursor"),
        [SdlSetWindowGrab] = Nm("SDL_SetWindowGrab"),
        [SdlGetWindowGrab] = Nm("SDL_GetWindowGrab"),
        // CGuiInGame is not exported; both reached from the anchored HandleServerToPlayerMessage (0x7a41a0)
        // case 0x33 -> cutscene handler 0x786450 -> minor 7's ToggleOff / UnToggleOff arms, bodies identical to Linux.
        [GuiInGameToggleOff] = At(),
        [GuiInGameUnToggleOff] = At(),
        [CurrentScene] = Nm("?currentscene@@3PEAVScene@@EA"),
        [HitcheckStaticTrimesh] = Nm("?hitcheck_static_trimesh_parts@@3HA"),
        [HitCheckBspNodeCount] = Nm("?counthitcheckscenebspnode@@3HA"),
        [ComputeZValue] = LinuxOnly("CX-118 diagnostic behind alloy.hitcheck; CNWC* is not name-exported"),
        [AreaGetTile] = LinuxOnly("CX-118 diagnostic behind alloy.hitcheck; CNWC* is not name-exported"),
        [SafePointerObjectAssign] = Nm("??4?$SafePointer@VCAurObject@@@@QEAAAEAV0@QEAVCAurObject@@@Z"),
        [HitcheckStaticBsp] = Nm("?hitcheck_static_bsp_parts@@3HA"),
        [EnableNonBspGroundHit] = Nm("?enablenonbspgroundhit@@3HA"),
        [DeltaT] = Nm("?DeltaT@@3MA"),
        [GobHighlightAmplitude] = Nm("?m_fGobHighlightAmplitude@Scene@@0MA"),
        [GobHighlightFrequency] = Nm("?m_fGobHighlightFrequency@Scene@@0MA"),
        [GobHighlightIntensity] = Nm("?m_fGobHighlightIntensity@Scene@@0MA"),
        [GobHighlightSize] = Nm("?m_fGobHighlightSize@Scene@@0MA"),
        [EmitterGetGobAlpha] = Nm("?GetGobAlpha@PartEmitter@@AEAAMXZ"),
        [EmitterGetTileAlpha] = Nm("?GetTileAlpha@PartEmitter@@AEAAMXZ"),
        [EmitterIsSplat] = Nm("?IsSplat@MdlNodeEmitter@@QEAA_NXZ"),
        [EmitterIsTinted] = Nm("?IsTinted@MdlNodeEmitter@@QEAA_NXZ"),
        [EnableBeams] = Nm("?enablebeams@@3HA"),
        [EnableBumpyWater] = Nm("?g_nEnableBumpyWater@@3HA"),
        [EnableFBEffects] = Nm("?enableFBeffects@@3HA"),
        [ExoResMan] = Nm("?g_pExoResMan@@3PEAVCExoResMan@@EA"),
        [FbEffectsMask] = Nm("?m_nFramebufferEffectsEnabled@Camera@@1IA"),
        [ForceDialogVisible] = LinuxOnly("empty body on both builds; nothing to skip"),
        [FullDynamicLighting] = Nm("?g_bFullDynamicLighting@@3HA"),
        [GetServerNetworkAddress] = Nm("?GetServerNetworkAddress@CNetLayer@@QEAA?AVCExoString@@XZ"),
        [GetSessionName] = Nm("?GetSessionName@CNetLayer@@QEAA?AVCExoString@@XZ"),
        [GlActiveTextureStage] = Nm("?m_activeTextureStage@GLRender@@0IA"),
        [GlBoundTextures] = Nm("?m_boundTextures@GLRender@@0PAUBoundTexture@1@A"),
        [GlEnabledTextureStages] = Nm("?m_bEnabledTextureStages@GLRender@@0IA"),
        [GlViewport] = Nm("?m_viewport@GLRender@@0PAHA"),
        [SceneRenderOnlyGobs] = Nm("?RenderOnlyGobs@Scene@@UEAAXXZ"),
        [ScreenWidth] = Nm("?g_nScreenWidth@@3HA"),
        [ScreenHeight] = Nm("?g_nScreenHeight@@3HA"),
        [StatusBarSetStatus] = Nm("?SetStatus@CGuiStatusBar@@QEAAXM@Z"),
        [SdlGlSwapWindow] = Nm("SDL_GL_SwapWindow"),
        [SdlGlGetSwapInterval] = Nm("SDL_GL_GetSwapInterval"),
        [SdlGetVersion] = Nm("SDL_GetVersion"),
        [SdlGetWindowWmInfo] = Nm("SDL_GetWindowWMInfo"),
        [SdlCreateWindow] = Nm("SDL_CreateWindow"),
        [RiShutdown] = Nm("?Shutdown@RenderInterface@@SAXH@Z"),
        [ClientQuit] = Nm("?Quit@@YAXXZ"),
        [CrashHandlerLinux] = LinuxOnly("a signal handler: the Windows client crashes through its unhandled-exception filter instead"),
        [SdlGlCreateContext] = Nm("SDL_GL_CreateContext"),
        [SdlGlSetSwapInterval] = Nm("SDL_GL_SetSwapInterval"),
        [SdlGlGetDrawableSize] = Nm("SDL_GL_GetDrawableSize"),
        [SdlVulkanGetDrawableSize] = Nm("SDL_Vulkan_GetDrawableSize"),
        [AurSnapshot] = Nm("?AurSnapshot@@YAXPEBD_N@Z"),
        [RiReadPixelsFromBuffer] = Nm("?ReadPixelsFromBuffer@RenderInterface@@SAXIHHHHW4AuroraTextureFormats@Aurora@@PEAX@Z"),
        [RiClear] = Nm("?Clear@RenderInterface@@SAXI@Z"),
        [RiSetClearColor] = Nm("?SetClearColor@RenderInterface@@SAXMMMM@Z"),
        [GlDefaultFramebuffer] = Nm("?cm_nDefaultFramebuffer@GLRender@@0IA"),
        [GlDrawFramebufferBound] = Nm("?m_nDrawFrameBufferBound@GLRender@@0IA"),
        [GlReadFramebufferBound] = Nm("?m_nReadFrameBufferBound@GLRender@@0IA"),
        [GlGlobalShaderConstantsF] = Nm("?m_globalShaderConstantsf@GLRender@@0PAMA"),
        [GlGlobalShaderConstantsI] = Nm("?m_globalShaderConstantsi@GLRender@@0PAHA"),
        [GlGlobalShaderConstantsV] = Nm("?m_globalShaderConstantsv@GLRender@@0PAVVector@@A"),
        [GlGlobalShaderConstantsV4] = Nm("?m_globalShaderConstantsv4@GLRender@@0PAVVector4@@A"),
        [GlMaxElementIndices] = Nm("?GetVertexBufferMaxElementIndices@GLRender@@CAHXZ"),
        [GlMaxElementVertices] = Nm("?GetVertexBufferMaxElementVertices@GLRender@@CAHXZ"),
        [GlRenderVertexData] = Nm("?RenderVertexData@GLRender@@CAXPEAVVertexDataObject@@IW4AuroraPrimitiveTypes@Aurora@@II@Z"),
        [GlRenderVertexStreamData] = Nm("?RenderVertexStreamData@GLRender@@CAXPEAVVertexStreamDataObject@@W4AuroraPrimitiveTypes@Aurora@@II@Z"),
        [GlSetVertexDataObject] = Nm("?SetVertexDataObject@GLRender@@CAXPEAVVertexDataObject@@@Z"),
        [GlShaderRuntimeData] = Nm("?m_shaderExposedRuntimeData@GLRender@@0UShaderExposedRuntimeData@1@A"),
        [AnimateParticles] = Nm("?AnimateParticles@PartEmitter@@QEAAXM@Z"),
        [EmitterBucket] = Nm("?emitterbucket@@3V?$List@PEAVPartEmitter@@@@A"),
        [RenderNothing] = Nm("?RenderNothing@PartEmitter@@QEAAXXZ"),
        [AddPointSourceWind] = Nm("?AddPointSourceWind@WindManager@@QEAAXVVector@@MMM@Z"),
        [GobGetAdjustedScale] = Nm("?GetAdjustedScale@Gob@@UEBAMXZ"),
        [GrassEnabled] = Nm("?m_bGrassIsEnabled@Scene@@0_NA"),
        [GrassFarDistance] = Nm("?m_fGrassFarRenderDistance@Scene@@0MA"),
        [GrassInfo] = Nm("?g_GrassInfo@@3V?$List@VCAurGrassInfo@@@@A"),
        [GrassNearRadius] = Nm("?m_fNearRadiusSquared@CAurTriangleBin@@2MA"),
        [GuiUpdateAndRender] = Nm("?UpdateAndRender@CGuiMan@@QEAAXM@Z"),
        [HideCompass] = At(),
        [LightAreaAmbient] = Nm("?m_lightAreaAmbient@GLRender@@0VVector@@A"),
        [LightAreaDiffuse] = Nm("?m_lightAreaDiffuse@GLRender@@0VVector@@A"),
        [LightAreaDiffuseDir] = Nm("?m_lightAreaDiffuseDirection@GLRender@@0VVector@@A"),
        [MAurMtxStack] = Nm("?m_aurMtxStack@@3PAVaurMatrixStack@@A"),
        [ManageSceneBSP] = Nm("?ManageSceneBSP@@YAXPEAVScene@@@Z"),
        [MatHasBumpyShinyMap] = Nm("?HasBumpyShinyMap@Material@@QEAA_NXZ"),
        [MeshBuckets] = Nm("?meshbuckets@@3V?$List@VBucket@@@@A"),
        [MinDoorAlpha] = Nm("?mindooralpha@@3MA"),
        [NetProcessReceivedFrames] = Nm("?ProcessReceivedFrames@CNetLayer@@QEAAXH@Z"),
        [NkSdlCopyEvent] = Hole("nuklear is not exported by nwmain.exe"),
        // nuklear is unexported on Windows, but nk_sdl_render's Tracy SourceLocationData anchors it and
        // its BODY names the other four call for call.
        [NkSdlRender] = At(),             // Tracy "void __cdecl nk_sdl_render(float)"; body identical to Linux @0xe07bb0
        [NkSdlRefreshConfig] = At(),      // the first call in that body
        [NkConvert] = At(),               // its rcx/rdx are the ctx and the cmds buffer
        [NkClear] = At(),                 // the call right after the draw-command walk
        [NkCmds] = At(),                  // DATA: the `lea rdx` of the nk_convert call
        [NuiJsonWindowRender] = At(),     // the vftable slot whose body is the "m_id" profiler zone around one Window::Render call (docs/windows-symbols.md)
        [NuiWindowRenderWindow] = At(),   // reads the collapsed byte (+0x134) and the flags (+0x178), then begins the nuklear window named at +0xc0
        [NuiGetImageWithCache] = At(),    // the caller of CExoTimers::GetMillisecondTimer that hashes a string key into the window's cache at +0x180; its one caller builds the "<resref>.<type>" key
        [NkLayoutWidgetSpace] = At(),     // the one function with the row-type switch (cases 0..8) and the +0x41e4/+0x41e8 spacing reads; Windows takes the window as a third argument, Linux reads it from ctx
        [NuiArrayIndex] = At(),           // DATA: the global the inlined Set/GetArrayIndex touch; the list draw at rva 0x73e9d0 writes first+i, then -1
        [NkTexNull] = At(),               // DATA: the `movaps xmm0,[rip]` into the convert config at +0x18
        [NkWindowIsAnyHovered] = Hole("nuklear is not exported by nwmain.exe"),
        [NkTooltip] = At(),
        [NuiStatefulWidgetVtbl] = At(),   // RTTI type descriptor -> COL -> vftable
        [NuiWidgetRender] = At(),         // Widget / StatefulWidget RTTI vftable slot 4 (docs/windows-symbols.md)
        [Nuklear] = At(),                 // DATA: the `mov rax,[rip]` whose +0x5088 takes the frame's delta time
        [OnGainFocus] = LinuxOnly("empty stub reached by indirect dispatch; OS focus handling covers it"),
        [OnLostFocus] = LinuxOnly("empty stub reached by indirect dispatch; OS focus handling covers it"),
        [GobSetScene] = Nm("?SetScene@Gob@@QEAAXPEAVScene@@@Z"),
        // ParseField and Init are called (not inlined) on Windows -- CreateSharedMaterial/GetSharedMaterial.
        [SharedMaterialParseField] = Nm("?ParseField@SharedMaterial@@QEAAXPEBD@Z"),
        [SharedMaterialInit] = Nm("?Init@SharedMaterial@@QEAAXPEBD@Z"),
        // The exported ??1SharedMaterial has NO callers: MSVC inlined it into the scalar deleting destructor
        // (this, flags), which RemoveRef and RefreshSharedMaterial call -- the same two callers as Linux D2.
        [SharedMaterialDtor] = At(),
        [LoadTexture] = Nm("?LoadTexture@@YAPEAVCAurTexture@@PEBD@Z"),
        [AurTextureRelease] = Nm("?AurTextureRelease@@YAXPEAVCAurTexture@@@Z"),
        [PartGetIsOpaque] = Nm("?GetIsOpaque@PartTriMesh@@QEAA_NXZ"),
        [PartGetWorld] = Nm("?GetWorld@Part@@UEAAXAEAVVector@@AEAVQuaternion@@@Z"),
        [PltOnGpu] = Nm("?g_bGeneratePLTOnGPU@@3HA"),
        [HitCheckBoxExpansion] = Nm("?g_HitCheckBoxExpansion@@3VVector@@A"),
        [PrimTypeTranslationTable] = At(),   // the {0,1,3,4,5,6,2} run in .rdata; RenderVertexData leas it three times
        [ProjectionAlpha] = Nm("?projectionalpha@@3MA"),
        [QuickbarReposition] = At(),
        [ReloadGrass] = Nm("?ReloadGrass@Scene@@UEAAXXZ"),
        [RenderDrawBucket] = Nm("?RenderDrawBucket@Scene@@QEAAXH@Z"),
        [LightManagerGetLensFlareLights] = Nm("?GetLensFlareLights@LightManager@@QEAAAEAV?$List@PEAVPartLight@@@@XZ"),
        [ComputeStaticLighting] = Nm("?ComputeStaticLighting@CAurScene@@UEAAXXZ"),
        [ResManDemand] = Nm("?Demand@CExoResMan@@QEAAPEAXPEAVCRes@@@Z"),
        [ResManServiceFromManifest] = Nm("?ServiceFromManifest@CExoResMan@@AEAAHPEAVCRes@@@Z"),
        [ResManMalloc] = Nm("?Malloc@CExoResMan@@AEAAHPEAVCRes@@@Z"),
        [AurGetCompressedImage] = Nm("?AurGetCompressedImage@@3P6APEAEPEBDPEAH1111PEAM@ZEA"),
        [AurReleaseRaster] = Nm("?AurReleaseRaster@@3P6AXPEAXHHHHH@ZEA"),
        [AurGetRaster] = Nm("?AurGetRaster@@3P6APEAEPEBDPEAH11@ZEA"),
        [AurGetImageWrapper] = Nm("?AurGetImageWrapper@@YAPEAEPEBDPEAH111PEAW4AuroraContainerFormats@Aurora@@PEAW4AuroraTextureFormats@2@PEAMH@Z"),
        [TgaServiced] = Nm("?OnResourceServiced@CResTGA@@UEAAHXZ"),
        [ImageDecode] = Nm("?ImageDecode@@YAPEAEPEAEHH0HPEAHH@Z"),
        [AurGetLayeredRasterWrapper] = Nm("?AurGetLayeredRasterWrapper@@YAPEAEPEBDPEAH11@Z"),
        [AurReleaseLayeredRaster] = Nm("?AurReleaseLayeredRaster@@3P6AXPEAXHH@ZEA"),
        [PaletteImage] = Nm("?paletteimage@@3PEAEEA"),
        [PaletteHeight] = Nm("?paletteheight@@3HA"),
        [NkScrollbarBehavior] = At(),   // callee of nk_do_scrollbarv/h (0xa65d10 / 0xa65700) that owns clicked_pos
        [NkDrawScrollbar] = At(),       // their other private callee: style items 0/0x50/0xa0 by state bit
        [NkDoScrollbarV] = At(),        // nk_panel_end's callee whose result is stored through panel+0x20 (offset_y)
        [NkDoScrollbarH] = At(),        // ... and through panel+0x18 (offset_x)
        [NkFontTextWidth] = At(),     // the width pointer nk_font_atlas_bake (0xa82f20) stores into every baked font
        [NkTextClamp] = At(),         // nk_do_edit's (0xa62c70) callee handed edit+0x1508, the wrap width, in xmm3 and a separator count on the stack
        [NkDrawListAddText] = At(),   // nk_convert's case 0x10: font, rect, cmd+0x30 text, length, height, fg
        [NkEditBuffer] = At(),        // nk_edit_string's one callee that reads ctx->current and calls nk_widget and nk_do_edit
        [NuiTextWidgetDraw] = At(),   // the lambda _Func_impl vftable 0xe6e490 slot 2 tail-jumps to; the one NUI caller of nk_text and nk_text_colored
        [NkLoadImg] = At(),   // the only function citing "nk_image: failed to load texture '%s' with ANY..." (docs/windows-symbols.md)
        [ExoResManGet] = Nm("?Get@CExoResMan@@QEAA?AV?$shared_ptr@VDataBlock@@@std@@AEBVCResRef@@G@Z"),
        [DataBlockFromBase64] = Nm("?FromBase64@DataBlock@@SA?AV?$shared_ptr@VDataBlock@@@std@@AEBV?$basic_string@DU?$char_traits@D@std@@V?$allocator@D@2@@3@@Z"),
        [NwcCreateItem] = At(),   // its own .pdata entry; the only function citing "gifp" and "gi_armor01" (docs/windows-symbols.md)
        [IdentityVisualTransform] = Nm("?s_IdentityVisualTransformData@ObjectVisualTransformData@@0U1@B"),
        [ObjAddVisualEffect] = At(),   // CNWCObject vtable slot 47 (Linux 48): news a 0x138-byte effect, AddTails it on the list at this+0x80, tests 0x163 and 0x77
        [ObjKillAllVisualEffects] = At(),   // the slot two on (Linux 50): drains the list at this+0x80 with the effect's kill, dtor and a 0x138 free
        [TransformCopy] = Nm("??$?0V?$allocator@U?$_Tree_node@U?$pair@$$CBHUCAurObjectVisualTransformData@@@std@@PEAX@std@@@std@@@?$_Tree@V?$_Tmap_traits@HUCAurObjectVisualTransformData@@U?$less@H@std@@V?$allocator@U?$pair@$$CBHUCAurObjectVisualTransformData@@@std@@@3@$0A@@std@@@std@@QEAA@AEBV01@$$QEAV?$allocator@U?$_Tree_node@U?$pair@$$CBHUCAurObjectVisualTransformData@@@std@@PEAX@std@@@1@@Z"),
        [ExoSoundPlay3DOneShot] = Nm("?Play3DOneShotSound@CExoSound@@QEAAXAEBVCResRef@@VVector@@MEIE@Z"),
        [ExoSoundSourcePlay] = Nm("?Play@CExoSoundSource@@QEAAIXZ"),
        [ObjSetFadeState] = At(),   // the function that tests +0x104 == 1, writes the state byte at +0xa8, and runs the show/hide virtuals; the Windows twin of 0x7e7ba0
        [ObjSetMaterialParamList] = At(),   // the caller of the exported CExoArrayList<MaterialShaderParam>::Allocate that sizes its list at +0x150 from its argument's count; the Windows twin of 0x7e9b90
        [NwcCreatureCtor] = At(),   // the callee CCharacterGenerationPanel::CreateCharacterObject (the one citing "GUI_PO_NWNLOGO_" beside AddInternalObject) news 0x480 bytes for
        [NwcCreatureSetAppearance] = At(),   // a callee of the appearance update handler (the "HandleServerToPlayerCreatureUpdate_Appearance" string)
        [NwcCreatureEquip] = At(),   // the callee the appearance update handler calls with (creature, 2, item) beside CreateItem; it stores the slot's item id at creature+0x318 (right hand) and +0x31c (left)
        [GetGameObjectArray] = At(),   // the first call CreateCharacterObject makes, its result is AddInternalObject's `this`
        [GetClientAIMaster] = At(),    // the second: its result is AddObject's `this`
        [AiMasterAddObject] = At(),    // the call after AddInternalObject succeeds, with the new creature
        [GameObjectArrayAdd] = Nm("?AddInternalObject@CGameObjectArray@@QEAAEAEAIPEAVCGameObject@@H@Z"),
        [GameObjectArrayDelete] = Nm("?Delete@CGameObjectArray@@QEAAEIPEAPEAVCGameObject@@@Z"),
        [GuiViewportCtor] = Nm("??0CGuiViewport@@QEAA@PEBD@Z"),
        [GuiViewportDtor] = Nm("??1CGuiViewport@@UEAA@XZ"),
        [GuiViewportEnable] = Nm("?Enable@CGuiViewport@@QEAAXXZ"),
        [GuiViewportDisable] = Nm("?Disable@CGuiViewport@@QEAAXXZ"),
        [GuiViewportSetViewport] = Nm("?SetViewport@CGuiViewport@@QEAAXHHHH@Z"),
        [GuiViewportTakeModel] = Nm("?TakeModel@CGuiViewport@@QEAAXPEAVCAurObject@@@Z"),
        [GuiViewportGetCamera] = Nm("?GetCamera@CGuiViewport@@QEAAPEAVCAurCamera@@XZ"),
        [NewAurObject] = Nm("?NewCAurObject@@YAPEAVCAurObject@@PEBD0PEAU_iobuf@@@Z"),
        [ItemLoadModel] = At(),   // not exported; the one function that tests the base item's model type and builds an item animation base
        [KiwiSubstitute] = Nm("?substitute@SolverImpl@impl@kiwi@@AEAAXAEBVSymbol@23@AEBVRow@23@@Z"),
        [KiwiOptimize] = Nm("?optimize@SolverImpl@impl@kiwi@@AEAAXAEBVRow@23@@Z"),
        [KiwiAddConstraint] = Nm("?addConstraint@SolverImpl@impl@kiwi@@QEAAXAEBVConstraint@3@@Z"),
        [KiwiRemoveConstraint] = Nm("?removeConstraint@SolverImpl@impl@kiwi@@QEAAXAEBVConstraint@3@@Z"),
        [KiwiAddEditVariable] = Nm("?addEditVariable@SolverImpl@impl@kiwi@@QEAAXAEBVVariable@3@N@Z"),
        [KiwiRemoveEditVariable] = Nm("?removeEditVariable@SolverImpl@impl@kiwi@@QEAAXAEBVVariable@3@@Z"),
        [KiwiSuggestValue] = Nm("?suggestValue@SolverImpl@impl@kiwi@@QEAAXAEBVVariable@3@N@Z"),
        [KiwiSolverDtor] = Nm("??1SolverImpl@impl@kiwi@@QEAA@XZ"),
        [NuiLayoutableDtor] = LinuxOnly("GCC inlines ~SolverImpl into LayoutGroup/SingleGroup dtors on Linux; MSVC calls ??1SolverImpl directly"),
        [ReportCrashToUser] = Nm("?ReportCrashToUser@CrashReporter_Windows@@UEAAXPEBD0@Z"),
        [CrashHandlerExpose] = Nm("?CrashHandlerExpose@@YAXPEBD0_N@Z"),
        [KiwiCreateRow] = Nm("?createRow@SolverImpl@impl@kiwi@@AEAA?AV?$unique_ptr@VRow@impl@kiwi@@U?$default_delete@VRow@impl@kiwi@@@std@@@std@@AEBVConstraint@3@AEAUTag@123@@Z"),
        [NuiHandleError] = At(),   // its own .pdata entry holding the "Error " reference; its 3 callers match Linux's
        [NuiJsonWindowCtor] = At(),   // the one function storing the JsonWindow vtable with an id, a name and the window JSON at +0x230/+0x238/+0x258
        [NuiJsonWindowUpdate] = At(), // "unknown-bind" and "bind update for unknown bind %s, value discarded"; the layout-update path calls LayoutableJ::Construct
        [NuiEventPush] = At(),        // the helper Update calls for "unknown-bind"; builds the 0x60-byte event record and queues it at rva 0x1423bc8
        [NuiJsonWindowBind] = At(),   // "bind", "number_flags", "number_precision", "text_flags"; the map is window+0x268
        [NuiDynamicBindingDtor] = At(), // the destructor Bind runs on its own temporary after copying it into the return slot
        [NuiLayoutGroupVtbl] = At(),   // RTTI type descriptor -> COL -> vftable
        [NuiSingleGroupVtbl] = At(),   // RTTI type descriptor -> COL -> vftable
        [NuiSpanVtbl] = At(),   // RTTI type descriptor -> COL -> vftable
        [ResManExists] = Nm("?Exists@CExoResMan@@QEAAHAEBVCResRef@@GPEAI@Z"),
        [ResManGetKeyEntry] = Nm("?GetKeyEntry@CExoResMan@@QEAAHAEBVCResRef@@GPEAPEAVCExoKeyTable@@PEAPEAVCKeyTableEntry@@_N@Z"),
        [ResManGetResOfType] = Nm("?GetResOfType@CExoResMan@@QEAAPEAVCExoStringList@@GH@Z"),
        [ExoStringListCount] = Nm("?GetCount@CExoStringList@@QEAAHXZ"),
        [ExoStringListGet] = Nm("?GetString@CExoStringList@@QEAAPEAVCExoString@@H@Z"),
        [ExoStringListDtor] = Nm("??1CExoStringList@@QEAA@XZ"),
        [AliasResolveFileName] = Nm("?ResolveFileName@CExoAliasList@@QEBA?AVCExoString@@AEBV2@G@Z"),
        [AliasGetPath] = Nm("?GetAliasPath@CExoAliasList@@QEBAAEBVCExoString@@AEBV2@H@Z"),
        [ExoSteam] = Nm("?g_pSteam@@3PEAVCSteam@@EA"),
        [AliasAdd] = Nm("?Add@CExoAliasList@@QEAAXVCExoString@@0@Z"),
        [AliasDelete] = Nm("?Delete@CExoAliasList@@QEAAXVCExoString@@@Z"),
        [ExoBaseGetDirAndWorkshopList] = Nm("?GetDirectoryAndWorkshopList@CExoBase@@QEAAHPEAV?$CExoArrayList@VCExoString@@@@VCExoString@@GHH@Z"),
        [ExoBaseGetResourceExtension] = Nm("?GetResourceExtension@CExoBase@@QEAAAEBVCExoString@@G@Z"),
        [ResManAddResourceDirectory] = Nm("?AddResourceDirectory@CExoResMan@@QEAAHAEBVCExoString@@IHQ6A_NPEAVCExoKeyTable@@AEBVCResRef@@G@Z@Z"),
        [ResManRemoveResourceDirectory] = Nm("?RemoveResourceDirectory@CExoResMan@@QEAAHAEBVCExoString@@@Z"),
        [ResManUpdateResourceDirectory] = Nm("?UpdateResourceDirectory@CExoResMan@@QEAAHAEBVCExoString@@@Z"),
        [ResManAddEncapsulatedResourceFile] = Nm("?AddEncapsulatedResourceFile@CExoResMan@@QEAAHAEBVCExoString@@I@Z"),
        [ResManAddKeyTable] = Nm("?AddKeyTable@CExoResMan@@QEAAHIAEBVCExoString@@IHQ6A_NPEAVCExoKeyTable@@AEBVCResRef@@G@Z@Z"),
        [ResManRemoveEncapsulatedResourceFile] = Nm("?RemoveEncapsulatedResourceFile@CExoResMan@@QEAAHAEBVCExoString@@H@Z"),
        [ResManUpdateEncapsulatedResourceFile] = Nm("?UpdateEncapsulatedResourceFile@CExoResMan@@QEAAHAEBVCExoString@@@Z"),
        [ResManSetupDefaultSearchPath] = Nm("?SetupDefaultSearchPath@CExoResMan@@QEAAXXZ"),
        [ExoStringListAdd] = Nm("?Add@?$CExoArrayList@VCExoString@@@@QEAAXVCExoString@@@Z"),
        [InstalledModListSetSize] = Nm("?SetSize@?$CExoArrayList@UInstalledMod@CSteam@@@@QEAAXH@Z"),
        [SteamUgcLoad] = Nm("?UGCLoad@CSteamInternal@@QEAAXXZ"),
        [SteamResolveWorkshopFilename] = Nm("?ResolveWorkshopFilename@CSteamInternal@@QEAAHAEBVCExoString@@GAEAV2@@Z"),
        [SteamGetWorkshopPathsForAlias] = Nm("?GetWorkshopPathsForAlias@CSteamInternal@@QEAA?AV?$CExoArrayList@VCExoString@@@@AEBVCExoString@@@Z"),
        [SteamGetSubscribedWorkshopItems] = Nm("?GetSubscribedWorkshopItems@CSteam@@QEAA?AV?$CExoArrayList@UInstalledMod@CSteam@@@@XZ"),
        [ResManGetResObject] = Nm("?GetResObject@CExoResMan@@QEAAPEAVCRes@@AEBVCResRef@@G@Z"),
        [ResManRelease] = Nm("?Release@CExoResMan@@QEAAHPEAVCRes@@@Z"),
        [ResManReleaseObj] = Nm("?ReleaseResObject@CExoResMan@@QEAAHPEAVCRes@@_N@Z"),
        [ResManSetResObject] = Nm("?SetResObject@CExoResMan@@QEAAXAEBVCResRef@@GPEAVCRes@@@Z"),
        [ResManUpdate] = Nm("?Update@CExoResMan@@QEAAXI@Z"),
        [GlDirectCreateSubTexture] = Nm("?DirectCreateSubTexture@GLRender@@CAXHW4AuroraTextureFormats@Aurora@@HH0PEAXHHH@Z"),
        [RiCreateTexture] = Nm("?CreateTexture@RenderInterface@@SAXPEAVCAurTexture@@_NH@Z"),
        [RiCreateCubeTexture] = Nm("?CreateCubeTexture@RenderInterface@@SAXPEAVCAurTexture@@_NH@Z"),
        [RiDeleteTextures] = Nm("?DeleteTextures@RenderInterface@@SAXIPEBI@Z"),
        [RiDisable] = Nm("?Disable@RenderInterface@@SAXW4AuroraEnableEnums@Aurora@@@Z"),
        [RiEnable] = Nm("?Enable@RenderInterface@@SAXW4AuroraEnableEnums@Aurora@@@Z"),
        [RiGetGlobalShaderParamf] = Nm("?GetGlobalShaderParamf@RenderInterface@@SAMW4AurGlobalShaderParamf_t@Aurora@@@Z"),
        [RiGetGlobalShaderParami] = Nm("?GetGlobalShaderParami@RenderInterface@@SAHW4AurGlobalShaderParami_t@Aurora@@@Z"),
        [RiIsEnabled] = Nm("?IsEnabled@RenderInterface@@SAEW4AuroraEnableEnums@Aurora@@@Z"),
        [SceneGetWindVector] = Nm("?GetWindVector@Scene@@QEAA?AVVector@@AEBV2@M@Z"),
        [SceneHitCheck] = Nm("?HitCheck@Scene@@UEAAHVVector@@0PEAV2@PEAVCHitInfo@@@Z"),
        [HitInfoReset] = Nm("?Reset@CHitInfo@@QEAAXH_JH@Z"),
        [SetMouseCursor] = At(),
        [SetPositionScreen] = Nm("?SetPositionScreen@CGuiPanel@@QEAAXHH@Z"),
        [ShowCompass] = At(),
        [SsaoIntensity] = Nm("?ssao_intensity@@3MA"),
        [ToonColorEdge] = Nm("?toon_color_edge_threshold@@3MA"),
        [ToonDepthEdge] = Nm("?toon_depth_edge_threshold@@3MA"),
        [ToonEdgeHardness] = Nm("?toon_edge_hardness@@3MA"),
        [UpdateMouseCursorAppearance] = At(),
        [VdoRepack] = Nm("?Repack@VertexDataObject@@QEAAXXZ"),

        // --- the radial seam. CRadialMenu is name-exported; the root vftables are the MSVC `vftable`
        //     labels (the object's vptr points AT the label, no +0x10 as on Itanium). FindSym.java, build 0x68e408bc.
        [RadialActivateInternal]   = Nm("?ActivateInternal@CRadialMenu@@IEAAXXZ"),
        [RadialCreateSubMenu]      = Nm("?CreateSubMenu@CRadialMenu@@IEAAHH@Z"),
        [RadialRecursiveAutoDelete] = Nm("?RecursiveAutoDelete@CRadialMenu@@IEAAHXZ"),
        [RadialMenuDepth]          = Nm("?static_nMenuDepth@CRadialMenu@@1HA"),
        [GuiCurrentEventObject]    = Nm("?s_pCurrentEventObject@CGuiObject@@1PEAV1@EA"),
        [RadialCtorCounter]        = Nm("?g_nCRadialMenu_ctorCounter@@3HA"),
        [VtCRadialMenu]            = At(),
        [VtCGuiCreatureMenu]       = At(),
        [VtCClientSpellMenu]       = At(),
        [VtCRadialSpellMenu]       = At(),
        [VtCClientTrapMenu]        = At(),
        [VtCGuiItemMenu]           = At(),
        [VtCGuiPlaceableMenu]      = At(),
        [VtCGuiDoorMenu]           = At(),
        [VtCGuiQuickbarMenu]       = At(),
        [VtCGuiChatWindowMenu]     = At(),
        // --- self pins: unexported handlers, paired by SetEntryx tuple + body (docs/windows-symbols.md).
        [CreatureMenuUseFeat]      = At(),
        [CreatureMenuEmote]        = At(),
        [CreatureMenuToggleMode]   = At(),
        [CreatureMenuQuickChat]    = At(),
        [CreatureMenuUseSkill]     = At(),
        [CreatureMenuRest]         = At(),
        [CreatureMenuCharacterSheet] = At(),
        [SpellMenuCast]            = At(),
        [SpellMenuCastSla]         = At(),
        [SpellMenuUseFeat]         = At(),
        [SpellMenuTargetIsValid]   = At(),
        [CreatureMenuCtor]         = At(),
        [SpellMenuCtor]            = At(),
        [ToggleSpellBook]          = At(),
        [SendSpellMemorize]        = At(),
        [SendSpellUnmemorize]      = At(),
        [PerformCastSpell]         = At(),
        [PerformCastSla]           = At(),
        [PerformFeat]              = At(),
        [RulesMetaMagicCost]       = Nm("?GetMetaMagicLevelCost@CNWRules@@QEAAEE@Z"),
        [RulesGetFeat]             = Nm("?GetFeat@CNWRules@@QEAAPEAVCNWFeat@@G@Z"),
        [ClassLoadFeatsTable]      = Nm("?LoadFeatsTable@CNWClass@@QEAAXVCExoString@@PEAVCNWRules@@@Z"),
        [SpellGetLevel]            = Nm("?GetSpellLevel@CNWSpell@@QEAAEE@Z"),
        [StatsSpellMinAbilityMet]  = At(),
        [StatsSpellGainWithBonus]  = At(),
        [SpellActionTargetCtor]    = At(),
        [SpellActionTargetActivate] = At(),
        [SpellInfoPanelCtor]       = At(),
        [ModalPanelActivate]       = At(),
        // --- AurTextureFind is a name export; the icon vftables are MSVC labels (FindSym.java, build 0x68e408bc).
        [AurTextureFind]           = Nm("?AurTextureFind@@YAPEAVCAurTexture@@PEBD0PEAHH_N@Z"),
        [VtCLayeredIcon]           = At(),
        [VtCCompositeIcon]         = At(),
        [VtCArmorIcon]             = At(),
        [GuiIconGetIconModel]      = Nm("?GetIconModel@CGuiIcon@@QEAAPEAVCAurObject@@XZ"),
        // --- NWSync read. The manifest edges are shared-engine exports; the sqlite3 C API is
        //     exported UNMANGLED on nwmain.exe (311 sqlite3_* names, verified against the build 0x68e408bc
        //     export table), so it resolves by its own name on both platforms.
        [ResManAddManifest]    = Nm("?AddManifest@CExoResMan@@QEAAHAEBUSHA1@Hash@@I@Z"),
        [ResManRemoveManifest] = Nm("?RemoveManifest@CExoResMan@@QEAAHAEBUSHA1@Hash@@@Z"),
        [Sqlite3OpenV2]      = Nm("sqlite3_open_v2"),
        [Sqlite3CloseV2]     = Nm("sqlite3_close_v2"),
        [Sqlite3PrepareV2]   = Nm("sqlite3_prepare_v2"),
        [Sqlite3Exec]        = Nm("sqlite3_exec"),
        [Sqlite3BusyTimeout] = Nm("sqlite3_busy_timeout"),
        [Sqlite3BindText]    = Nm("sqlite3_bind_text"),
        [Sqlite3BindInt]     = Nm("sqlite3_bind_int"),
        [Sqlite3Step]        = Nm("sqlite3_step"),
        [Sqlite3Reset]       = Nm("sqlite3_reset"),
        [Sqlite3Finalize]    = Nm("sqlite3_finalize"),
        [Sqlite3ColumnText]  = Nm("sqlite3_column_text"),
        [Sqlite3ColumnBlob]  = Nm("sqlite3_column_blob"),
        [Sqlite3ColumnBytes] = Nm("sqlite3_column_bytes"),
        [Sqlite3ThreadSafe]  = Nm("sqlite3_threadsafe"),
        [Sqlite3ErrMsg]      = Nm("sqlite3_errmsg"),
        // zstd is statically linked but NOT exported on Windows (0 ZSTD_* names in the export table), so both
        // rows are anchored inside the exported `?DecompressBuffer@ZstdCompressionProvider@...` @rva 0x1aa230,
        // whose body is the Linux @0x649270 one call for call: the zero-argument factory whose result is
        // stashed in TLS and handed to the five-argument decompressor is ZSTD_createDCtx.
        [ZstdCreateDCtx]     = At(),
        [ZstdDecompressDCtx] = At(),
        [SoundPlayOn3DVoice]     = Nm("?PlaySourceOn3DVoice@CExoSoundInternal@@QEAAXPEAVCExoSoundSourceInternal@@PEAVC3DVoice@@@Z"),
        [SoundPlayOn2DVoice]     = Nm("?PlaySourceOn2DVoice@CExoSoundInternal@@QEAAXPEAVCExoSoundSourceInternal@@PEAVC2DVoice@@@Z"),
        [SoundSourceSetPosition] = Nm("?SetPosition@CExoSoundSourceInternal@@QEAAXVVector@@@Z"),
        [SoundSetEnvironment]    = Nm("?SetEnvironment@CExoSound@@QEAAXE@Z"),
        [SoundInitialize]        = Nm("?Initialize@CExoSoundInternal@@QEAAHVCExoString@@EE@Z"),
        [SoundSrcInternalPlay]   = Nm("?Play@CExoSoundSourceInternal@@QEAAIHH@Z"),
        [SoundSrcInternalWithinRange] = Nm("?GetWithinRangeOfListener@CExoSoundSourceInternal@@QEAAHXZ"),
        [SoundAddNonPlayingLooping]   = Nm("?AddToNonPlayingLoopingList@CExoSoundInternal@@QEAAXPEAVCExoSoundSourceInternal@@@Z"),
        [SoundSourceSetResRef]        = Nm("?SetResRef@CExoSoundSource@@QEAAXAEBVCResRef@@H@Z"),
        [OpenMp3LibCtor]              = Nm("??0OpenMP3_Library@@QEAA@XZ"),
        [OpenMp3IterCtor]             = Nm("??0OpenMP3_Iterator@@QEAA@AEBVOpenMP3_Library@@PEBEI@Z"),
        [OpenMp3IterGetNext]          = Nm("?GetNext@OpenMP3_Iterator@@QEAA_NAEAVOpenMP3_Frame@@@Z"),
        [OpenMp3DecCtor]              = Nm("??0OpenMP3_Decoder@@QEAA@AEBVOpenMP3_Library@@@Z"),
        [OpenMp3DecProcess]           = Nm("?ProcessFrame@OpenMP3_Decoder@@QEAAIAEBVOpenMP3_Frame@@QEAY0EIA@M@Z"),
        [OpenMp3FrameCtor]            = Nm("??0OpenMP3_Frame@@QEAA@XZ"),
        [OpenMp3FrameGetMode]         = Nm("?GetMode@OpenMP3_Frame@@QEBA?AW4OpenMP3_Mode@@XZ"),
        [OpenMp3FrameGetSampleRate]   = Nm("?GetSampleRate@OpenMP3_Frame@@QEBAIXZ"),
        [StreamFadeAndStop]      = Nm("?FadeAndStop@CExoStreamingSoundSource@@QEAAXI@Z"),
        [StreamCtor]             = Nm("??0CExoStreamingSoundSource@@QEAA@W4Type@0@@Z"),
        [StreamReset]            = Nm("?Reset@CExoStreamingSoundSource@@QEAAXW4Type@1@@Z"),
        [StreamStartFade]        = Nm("?StartFade@CExoStreamingSoundSource@@QEAAXW4FadeType@1@IEE@Z"),
        [StreamIsPlaying]        = Nm("?IsPlaying@CExoStreamingSoundSource@@QEAAHXZ"),
        [StreamStop]             = Nm("?Stop@CExoStreamingSoundSource@@QEAAXXZ"),
        [StreamGetVolume]        = Nm("?GetVolume@CExoStreamingSoundSource@@QEAAEXZ"),
        [StreamSetVolume]        = Nm("?SetVolume@CExoStreamingSoundSource@@QEAAXE@Z"),
        [StreamSetLooping]       = Nm("?SetLooping@CExoStreamingSoundSource@@QEAAXH@Z"),
        [SoundShutDown]          = Nm("?ShutDown@CExoSoundInternal@@QEAAXXZ"),
        [ExoSoundStreamThread]   = Nm("?g_ExoSoundStreamThread@@3VCExoSoundStreamThread@@A"),
        // --- the CX inventory screen. CPanelInventory, CGuiInvbox,
        //     CGuiMulti*Invbox, CNWCItem and CNWCMessage are all unexported on nwmain.exe, so each row is an
        //     RVA read out of the Windows BODY (not a caller-shape guess): SetInventoryVisible's own body names
        //     SetCharacterData / GetNWCMessage / the Status sender, Update_GuiRepository's names AddItem and
        //     GetEquipSlot, and each sender was confirmed by its (major, minor) immediate at rva 0x7c25c0.
        //     Only CNWBaseItemArray is shared engine and therefore a name export.
        [InvSetInventoryVisible] = At(),   // container flag +0x2f64, shown oid +0x2f68 (Linux +0x319c / +0x31a0)
        [InvToggleDisplay]       = At(),   // HandleInvButton's tail jump at rva 0x6f838f; panel state +0xb0, no call to 0x857cd0
        [InvHandleInvButton]     = At(),   // body read: panel-disabled check (panel 4), container flag +0x2f64, UseObject 0x7c07c0 or jmp 0x858050
        [InvCloseForLevelup]     = At(),   // body read: panels +0x48 / +0x50, popup +0xa0, call 0x858050 each, spell book +0x98
        [SendPossessFamiliar]    = At(),   // body read: GetInventoryPanel, state +0xb0 == 1 then call 0x858050, send 6 / 0x13
        [RulesetIntEntry]        = Nm("?GetRulesetIntEntry@CNWRules@@QEAAH_KH@Z"),
        [InvSetCharacterData]    = At(),   // gold creature+0x1b8, weight +0x28c; label m_pString at label+0x90
        [GetInventoryPanel]      = At(),
        [InvGetEquipSlot]        = At(),   // body read: 14-entry mask table at 0xe4ffc0, box = this+0x528 + i*400
        [PlayGuiSound]           = Nm("?PlayGuiSound@@YAXVCResRef@@I@Z"),
        [InvboxHandleDoubleClick] = At(),   // body read: base+0x80 -> UseObject, else possessor +0x264 == player, props +0x1f4/+0x1f8
        [GameCameraHitCheck]     = At(),   // body read: GetModuleCamera, info+0x20 = 1, camera vtbl +0x60
        [GetGameobjectHit]       = At(),   // body read: kind +0x24, gob +0x48, item -> +0x48
        // ---- the scene seam ----
        [NewCAurScene]           = Nm("?NewCAurScene@@YAPEAVCAurScene@@PEBD@Z"),
        [NewCAurCamera]          = Nm("?NewCAurCamera@@YAPEAVCAurCamera@@PEBD@Z"),
        [CAurSceneSetAmbient]    = Nm("?SetAmbient@CAurScene@@QEAAXVVector@@@Z"),
        [FindScene]              = Nm("?FindScene@@YAPEAVScene@@PEBD@Z"),
        [WindManagerCtor]        = Nm("??0WindManager@@QEAA@XZ"),
        [AuroraSetTileFoggedByWar] = Nm("?AuroraSetTileFoggedByWar@@YAXAEAVVector@@_N@Z"),
        [SetAlphaObject]         = Nm("?setalpha@@YAXPEAVCAurObject@@M@Z"),
        [SendBarterStart]        = At(),   // 35 / 1
        [SendBarterAddItem]      = At(),   // 35 / 5, the barter box drop's 'InvR' source
        [SendBarterRemoveItem]   = At(),   // 35 / 6, the backpack drop's 'Bart' source
        [SendInputUseItem]       = At(),   // 6 / 9; the Vector by pointer
        [SendGoldTransfer]       = At(),   // 8 / 1, minor 0x0a / 0x16; the Vector by pointer
        [QuickButtonSetItem]     = At(),   // body read: CGuiQuickButton drop handler (vtbl +0xe8) calls it with 0xff00ff, 0
        [QuickbarClickButton]    = At(),   // strings "ClickButton" + "nButton < CPANELQUICKBAR_SLOTS_NUM_VISIBLE"
        [QuickbarSendButton] = At(),   // cmp [rcx+0x6518],0 gate, slot*0x2c8 scan; the server handler's jump table gives the setters
        [QuickbarSetEmpty] = At(),
        [QuickbarSetItem] = At(),
        [QuickbarSetSkill] = At(),
        [QuickbarSetFeat] = At(),
        [QuickbarSetDialog] = At(),
        [QuickbarSetAttack] = At(),
        [QuickbarSetEmote] = At(),
        [QuickbarSetModeToggle] = At(),
        [QuickbarSetQuickChat] = At(),
        [QuickbarSetCancelPoly] = At(),
        [QuickbarSetFamiliar] = At(),
        [QuickbarSetExamine] = At(),
        [QuickbarSetBarter] = At(),
        [QuickbarSetRollDie] = At(),
        [QuickbarSetAssociate] = At(),
        [QuickButtonSetSpell] = At(),
        [QuickButtonSetSla] = At(),
        [QuickButtonSetCommand] = At(),   // called by CPanelQuickBar::SetButton_Command (rva 0x869610, jump table case 0x12)
        [QuickButtonHandleLeftButton] = At(),   // ClickButton's callee on the active set's slot
        [DragSourceMoveCaptured] = At(),   // the CGuiDragSource vftable's slot 0x88
        [ItemPlayDropSound]      = At(),   // the same handler's next call
        [InvboxAddItem]          = At(),   // page +0x1d0, rows +0x194 on the Windows CGuiMultiInvbox
        [MultiInvboxAddItem]     = At(),   // the barter box drop's last call, ghost 1
        [MultiInvboxCellFree]    = At(),   // cols +0x190, rows +0x194, cell array +0x1b0
        [InvSetContainerGuiVisible] = At(), // body read: mode +0x2f64, grid +0x24b0, isItem +0x2690, oid +0x268c, Status 0x7bdeb0
        [InvContainerPageUp]     = At(),   // body read: grid +0x24b0, SelectNextPage 0x7bde70 (25 / 2), page +0x2680, count +0x2f60
        [InvContainerPageDown]   = At(),   // body read: the same, SelectPreviousPage 0x7bde90 (25 / 3)
        [InvContainerPagenum]    = At(),   // body read: count +0x2f60, page clamp +0x2680; called from 0x79ceb0 (twice) and the 'P' of 0x7b3790
        [ItemActivateRadialMenu] = At(),
        [ItemGetName]            = At(),   // sret: Win64 (this, out, int) -- measured in the body
        [GetBaseItem]            = Nm("?GetBaseItem@CNWBaseItemArray@@QEBAPEAVCNWBaseItem@@H@Z"),
        [SendInvEquip]           = At(),   // 12 / 1
        [SendInvUnequip]         = At(),   // 12 / 7
        [SendInvRepositoryMove]  = At(),   // 12 / 9
        [SendStoreRequestBuy]    = At(),   // 7 / 1: writes item, x, y, owner and flags the item (+0x240), as Linux
        [SendStoreRequestSell]   = At(),   // 7 / 2: the one 7 / 2 send; sets the item's sell flag (+0x240) first, as Linux (+0x260)
        [ActiveStorePanel]       = At(),   // OnDeactivate zeroes it, then the store's +0x178 and panel +0x170 (Linux +0x198, +0x190)
        [StoreMouseoverInventoryItem] = At(), // TLK 61619, the 33-char name cut, markup +0x17c/+0x180, cap +0x18c, label +0x468
        [GetWorldStore]          = At(),   // called by HandleMouseoverInventoryItem, HandleMouseoverStoreItem, and OnDeactivate
        [StoreInitializePanel]   = At(),   // news the panel into +0x170 when null, ResetGuiState(0x800) twice (rva 0x6fa7b0), as Linux
        [GetOtherInventoryPanel] = At(),   // called by RadialMenuItemBuy, HandleInventorySingleClick, and OnActivate
        [StoreIsRestrictedBuyItem] = At(), // called by HandleMouseoverInventoryItem (rva 0x97bc20)
        [StoreBoxSingleClick]    = At(),   // CGuiStoreInvBox::HandleInventorySingleClick: calls RequestBuy (rva 0x882cc0)
        [MultiInvboxLMouseUp]    = At(),   // CGuiMultiInvbox::HandleLMouseUp: checks +0x118, calls DragSource::HandleLMouseUp + slot +0x100
        [DragSourceCancelDrag]   = Nm("?CancelDrag@CGuiDragSource@@IEAAXXZ"),
        [ItemMenuBuy]            = At(),   // CGuiItemMenu::RadialMenuItemBuy: calls SendStoreRequestBuy (rva 0x7c3c10)
        [ItemMenuSell]           = At(),   // CGuiItemMenu::RadialMenuItemSell: calls SendStoreRequestSell (rva 0x7c3d00)
        [SendInvDrop]            = At(),   // 12 / 3
        [SendGuiInvStatus]       = At(),   // 13 / 1
        [SendGuiInvSelectPanel]  = At(),   // 13 / 2
        [SendInputUseObject]     = At(),   // 6 / 11
        [SendInputSplitItem]     = At(),   // 6 / 23
        [SendInputMergeItem]     = At(),   // 6 / 22
        [SendInputCancelAction]  = At(),   // 6 / 20
        [ActionQueueAddAction]   = At(),   // PlayerInfo 'A' block (rva 0x7b4f70) calls it; writes +0xec/+0xee/+0xd8
        [ActionQueueShowMarker]     = At(), // "gui_hostilem" string, unique; called by AddAction (rva 0x873df0)
        [ActionQueueRefreshMarkers] = At(), // the only other caller of ActionQueueShowMarker: current (+0x150), then the list (+0xf0)
        [ShowWalkRing]              = At(), // "gui_walkto" string; WalkPlayerToPoint (rva 0x6f3650) calls it
        [DoorToggleState]        = At(),   // CNWCDoor::ToggleDoorState (PerformDefaultActionOnDoor & CGuiDoorMenu)
        [SendInputAttack]        = At(),   // 6 / 2
        [PartyMemberPortraitClick] = At(), // PB_PNL_MEMBER ctor +0x120 callback; member oid at +0x328

        // ---- area map & map-pin messaging ----
        [GuiInGameToggleMap]       = At(), // HandleMapButton & PopUpGuiPanel case 2 target (not inlined on Win)
        [GuiInGamePopUpGuiPanel]   = At(), // sets disable override, dispatches panel switch (case 2 -> ToggleMap)
        [AreaRemoveMapPin]         = At(), // removes pin by id from CNWCArea +0x2b8/+0x2c0 list
        [NetLayerGetGameMasterPermision] = Nm("?GetGameMasterPermision@CNetLayer@@QEBAHXZ"),
        [MsgCreateWriteMessage]    = Nm("?CreateWriteMessage@CNWMessage@@QEAAXIIH@Z"),
        [MsgWriteFloat]            = Nm("?WriteFLOAT@CNWMessage@@QEAAXMMH@Z"),
        [MsgWriteInt]              = Nm("?WriteINT@CNWMessage@@QEAAXHH@Z"),
        [MsgWriteCExoString]       = Nm("?WriteCExoString@CNWMessage@@QEAAXVCExoString@@H@Z"),
        [MsgGetWriteMessage]       = Nm("?GetWriteMessage@CNWMessage@@QEAAHPEAPEAEPEAI@Z"),
        [MsgWriteObjectIdClient]   = At(), // writes raw 4-byte OID (no WriteType tag) for DM GotoPoint 0x1f/0x50 & 0x83

        // ---- the camera seam ---- both name-exported (Camera and CNWTileSet are in nwmain.exe's export table,
        // confirmed against it: ?RenderScene@Camera@@UEAAXXZ and ?GetEnvMapResRef@CNWTileSet@@QEAA?AVCResRef@@XZ).
        [CameraRenderScene]      = Nm("?RenderScene@Camera@@UEAAXXZ"),
        [TileSetGetEnvMapResRef] = Nm("?GetEnvMapResRef@CNWTileSet@@QEAA?AVCResRef@@XZ"),
        [CameraUpscaleViewport]  = Nm("?UpscaleViewport@Camera@@QEAA_NPEAM00@Z"),
        [WindUpdateTimer]        = Nm("?updateTimer@WindManager@@QEAAXM@Z"),

        // ---- the object seam ---- read straight off nwmain.exe's export table.
        [NewCAurObject]    = Nm("?NewCAurObject@@YAPEAVCAurObject@@PEBD0PEAU_iobuf@@@Z"),
        [NewCAurString]    = Nm("?NewCAurString@@YAPEAVCAurString@@H@Z"),
        [SetShadowsPart]   = Nm("?SetShadows@@YAXPEAVPart@@H@Z"),
        [AurSetDynamicProjectionLight] = Nm("?AurSetDynamicProjectionLight@@YAXPEAVCAurObject@@@Z"),
        [LerpFloatRefresh] = Nm("?Refresh@LerpFloat@@AEAAXXZ"),
        [YawPitchRoll]     = Nm("?YawPitchRoll@@YA?AVQuaternion@@MMM@Z"),
        [AurSetPalette]           = Nm("?AurSetPalette@@YAHHPEBD@Z"),
        [ControlPart]             = Nm("?controlpart@@YAPEBDPEAD@Z"),
        [AurClearPalette]         = Nm("?AurClearPalette@@YAXXZ"),
        [AurCreatePaletteTexture] = Nm("?AurCreatePaletteTexture@@YAXXZ"),
        [ListAddCAurObject] = Nm("?Add@?$CExoArrayList@PEAVCAurObject@@@@QEAAXPEAVCAurObject@@@Z"),
        [ListAddCAurPart]   = Nm("?Add@?$CExoArrayList@PEAVCAurPart@@@@QEAAXPEAVCAurPart@@@Z"),

        // ---- engine performance acceleration seams (Tier 1 & Tier 2) ----
        // C2DA
        [C2DALoad2DArray]                   = Nm("?Load2DArray@C2DA@@QEAAHH@Z"),
        [C2DAUnload2DArray]                 = Nm("?Unload2DArray@C2DA@@QEAAXXZ"),
        [C2DADtor]                          = Nm("??1C2DA@@UEAA@XZ"),
        [C2DAGetColumnIndex]                = Nm("?GetColumnIndex@C2DA@@QEAAHAEBVCExoString@@@Z"),
        [C2DAGetRowIndex]                   = Nm("?GetRowIndex@C2DA@@IEAAHAEBVCExoString@@@Z"),
        [C2DAGetINTEntryByIndex]            = Nm("?GetINTEntry@C2DA@@QEAAHHHPEAH@Z"),
        [C2DAGetINTEntryByRowLabel]         = Nm("?GetINTEntry@C2DA@@QEAAHAEBVCExoString@@HPEAH@Z"),
        [C2DAGetFLOATEntryByIndex]          = Nm("?GetFLOATEntry@C2DA@@QEAAHHHPEAM@Z"),
        [C2DAGetFLOATEntry]                 = Nm("?GetFLOATEntry@C2DA@@QEAAHHAEBVCExoString@@PEAM@Z"),
        [C2DAGetFLOATEntryByLabel]          = Nm("?GetFLOATEntry@C2DA@@QEAAHAEBVCExoString@@0PEAM@Z"),
        [C2DAGetFLOATEntryByRowLabel]       = Nm("?GetFLOATEntry@C2DA@@QEAAHAEBVCExoString@@HPEAM@Z"),
        [C2DAGetCExoStringEntryByIndex]     = Nm("?GetCExoStringEntry@C2DA@@QEAAHHHPEAVCExoString@@@Z"),
        [C2DAGetCExoStringEntryByLabel]     = Nm("?GetCExoStringEntry@C2DA@@QEAAHAEBVCExoString@@0PEAV2@@Z"),
        [C2DAGetCExoStringEntryByRowLabel]  = Nm("?GetCExoStringEntry@C2DA@@QEAAHAEBVCExoString@@HPEAV2@@Z"),

        // CExoResMan / CExoKeyTable / CExoEncapsulatedFile / sqlite3
        [ResManGetOverride]                 = Nm("?GetOverride@CExoResMan@@AEAA?AVCResRef@@AEBV2@G@Z"),
        [ResManAddOverride]                 = Nm("?AddOverride@CExoResMan@@QEAAXAEBVCResRef@@0G@Z"),
        [ResManRemoveOverride]              = Nm("?RemoveOverride@CExoResMan@@QEAAXAEBVCResRef@@G@Z"),
        [ResManClearOverrides]              = Nm("?ClearOverrides@CExoResMan@@QEAAXXZ"),
        [KeyTableFindKey]                   = Nm("?FindKey@CExoKeyTable@@QEAAPEAVCKeyTableEntry@@AEBVCResRef@@G@Z"),
        [KeyTableRebuildTable]              = Nm("?RebuildTable@CExoKeyTable@@QEAAXXZ"),
        [KeyTableBuildNewTable]             = Nm("?BuildNewTable@CExoKeyTable@@QEAAHIAEBVCExoString@@IHQ6A_NPEAV1@AEBVCResRef@@G@Z@Z"),
        [KeyTableDestroyTable]              = Nm("?DestroyTable@CExoKeyTable@@QEAAXXZ"),
        [KeyTableAddKey]                    = Nm("?AddKey@CExoKeyTable@@QEAAPEAVCKeyTableEntry@@AEBVCResRef@@GURESID@@H@Z"),
        [EncapReadResource]                 = Nm("?ReadResource@CExoEncapsulatedFile@@UEAAIURESID@@PEAXII@Z"),
        [Sqlite3ColumnInt64]                = Nm("sqlite3_column_int64"),

        // Client AI leaves
        [CreatureLookAt]                    = At(), // CNWCCreature::LookAt called by UpdateLookAt
        [ObjSetWind]                        = At(), // CNWCObject::SetWind called by CNWCCreature::AIUpdate

        // CTlkTable / CExoFile / CGameObjectArray / CResGFF
        [TlkFetchInternal]                  = Nm("?FetchInternal@CTlkTable@@IEAAHIAEAUSTR_RES@@H@Z"),
        [TlkParseStr]                       = Nm("?ParseStr@CTlkTable@@QEAAXAEAVCExoString@@@Z"),
        [TlkOpenFile]                       = Nm("?OpenFile@CTlkTable@@QEAAHVCExoString@@@Z"),
        [TlkOpenFileInternal]               = Nm("?OpenFile@CTlkTable@@IEAAHAEBVCExoString@@QEAPEAVCTlkFile@@@Z"),
        [TlkCloseFile]                      = Nm("?CloseFile@CTlkTable@@IEAAXQEAPEAVCTlkFile@@@Z"),
        [TlkDtor]                           = Nm("??1CTlkTable@@UEAA@XZ"),
        [ExoFileGetSize]                    = Nm("?GetSize@CExoFile@@QEAAHXZ"),
        [ExoFileSeekBeginning]              = Nm("?SeekBeginning@CExoFile@@QEAAHXZ"),
        [ExoFileRead]                       = Nm("?Read@CExoFile@@QEAAIPEAXII@Z"),
        [GameObjectArrayGetGameObject]      = Nm("?GetGameObject@CGameObjectArray@@QEAAEIPEAPEAVCGameObject@@@Z"),
        [GameObjectArrayAddExternal]        = Nm("?AddExternalObject@CGameObjectArray@@QEAAEAEAIPEAVCGameObject@@H@Z"),
        [GameObjectArrayAddAtPos]           = Nm("?AddObjectAtPos@CGameObjectArray@@QEAAEIPEAVCGameObject@@@Z"),
        [GameObjectArrayAddCharAtPos]       = Nm("?AddCharacterObjectAtPos@CGameObjectArray@@QEAAEIPEAVCGameObject@@@Z"),
        [GameObjectArrayDeleteId]           = Nm("?Delete@CGameObjectArray@@QEAAEI@Z"),
        [GameObjectArrayClean]              = Nm("?Clean@CGameObjectArray@@QEAAXG@Z"),
        [GameObjectArrayCtor]               = Nm("??0CGameObjectArray@@QEAA@H@Z"),
        [GameObjectArrayDtor]               = Nm("??1CGameObjectArray@@QEAA@XZ"),
        [ResGffGetFieldByLabel]             = Nm("?GetFieldByLabel@CResGFF@@IEAAIPEAVCResStruct@@PEBD@Z"),
        [ResGffReleaseResource]             = Nm("?ReleaseResource@CResGFF@@IEAAXXZ"),
        [ResGffOnResourceFreed]             = Nm("?OnResourceFreed@CResGFF@@UEAAHXZ"),
        [ResGffOnResourceServiced]          = Nm("?OnResourceServiced@CResGFF@@UEAAHXZ"),
        [ResGffGetDataFromFile]             = Nm("?GetDataFromFile@CResGFF@@QEAAHPEBD@Z"),
        [ResGffGetDataFromPointer]          = Nm("?GetDataFromPointer@CResGFF@@QEAAHPEAXH_N@Z"),
        [ResGffInitializeForWriting]        = Nm("?InitializeForWriting@CResGFF@@QEAAXXZ"),
        [ResGffDtor]                        = Nm("??1CResGFF@@UEAA@XZ"),

        // Walkmesh / Area load
        [WalkMeshComputeHeight]             = Nm("?ComputeHeight@CNWTileSurfaceMesh@@QEAAMVVector@@@Z"),
        [WalkMeshFindTriangle]              = Nm("?FindTriangle@CNWTileSurfaceMesh@@QEAAHHHMMH@Z"),
        [WalkMeshCheckAabbOneWay]           = Nm("?CheckAABBNodeOneWay@CNWTileSurfaceMesh@@QEAAHHPEAVCNWTileSurfaceMeshAABBNode@@AEBVVector@@AEAV3@@Z"),
        [WalkMeshGetLosMaterials]           = Nm("?GetLOSMaterials@CNWTileSurfaceMesh@@SA_JXZ"),
        [WalkMeshLoad]                      = Nm("?LoadWalkMesh@CNWTileSurfaceMesh@@QEAAHXZ"),
        [WalkMeshLoadDefault]               = Nm("?LoadDefaultWalkMesh@CNWTileSurfaceMesh@@QEAAXXZ"),
        [WalkMeshDtor]                      = Nm("??1CNWTileSurfaceMesh@@UEAA@XZ"),
        [PanelAreaMapLoadIcons]             = At(), // CPanelAreaMap::LoadIcons called from CNWCArea::LoadArea
        [PanelAreaMapRefreshDisplay]        = At(), // CPanelAreaMap::RefreshDisplay called from CGuiInGame::ToggleMap

        // Examine panels
        [ExamineCurrentPanel]               = At(), // written by CGuiExaminePanel's OnActivate / OnDeactivate
        [ExaminePopupMessage]               = At(), // the five-way switch over the message minor (2..6)
        [ExamineAddEffects]                 = At(), // called from the creature branch of ExaminePopupMessage
        [ExamineSortProperties]             = At(), // called from the item branch of ExaminePopupMessage
        [SendInputExamine]                  = At(),
        [SendStoreIdentify]                 = At(), // called from CGuiExamineItem::HandleIdentifyButton
        [VtSpellInfoPanel]                  = At(),
        [VtFeatInfoPanel]                   = At(),

        // Net CRC / Uncompress / GUI bubbles / picking
        [NetCrcBlock]                       = Nm("?CRCBlock@CNetLayerInternal@@QEAAIPEAEI@Z"),
        [NetUncompressMessage]              = Nm("?UncompressMessage@CNetLayerInternal@@QEAAHIPEAEI@Z"),
        [BubbleBumpAll]                     = At(), // CGuiInGamePopUpBubble::BumpAllBubbles called from CGuiMan::UpdateAndRender
        [ChatBubbleModeGlobal]              = At(), // s_nChatBubbleMode read by SetChatBubbleMode and BumpAllBubbles
        [DoBubbleBumpGlobal]                = At(), // g_bDoBubbleBump read by BumpAllBubbles
        [AllInGameBubblesList]              = At(), // s_lstAllInGameBubbles read by SetChatBubbleMode and BumpAllBubbles
        [GuiPanelSetPosScreenVec]           = Nm("?SetPositionScreenVector@CGuiPanel@@QEAAXVVector@@@Z"),
        [GuiManCleanupDangling]             = Nm("?CleanupDanglingPointers@CGuiMan@@QEAAXPEAVCGuiObject@@@Z"),
        [GuiManAddPanel]                    = Nm("?AddPanel@CGuiMan@@QEAAXPEAVCGuiPanel@@@Z"),
        [GuiManRemovePanel]                 = Nm("?RemovePanel@CGuiMan@@QEAAXPEAVCGuiPanel@@@Z"),
        [FeedbackHitCheck]                  = At(), // CClientExoAppInternal::FeedbackHitCheck dispatcher above Hostile/NonHostile
    };

    /// <summary>Why a symbol does not resolve on Windows, in the words of its own row. A key that is missing
    /// entirely is the form <c>build.sh</c> forbids, so it reads as the bug it is rather than as a decision.</summary>
    private static string Why(Win w) =>
        w.Why is null ? "no row in the Windows table -- undeclared (build.sh gate)"
        : w.Counted ? $"not yet anchored: {w.Why}"
        : $"Linux-only by design: {w.Why}";

    /// <summary>Symbols declared as holes: an absence that is counted, not decided. The finish line is zero,
    /// exactly as <see cref="EngineLayout.UnresolvedCount"/> is for offsets.</summary>
    public static int HoleCount
    {
        get
        {
            int n = 0;
            foreach (Win w in _win.Values) if (w.Counted) n++;
            return n;
        }
    }

    /// <summary>Every symbol carried by address on Windows -- what a later build's file must re-anchor.</summary>
    internal static IEnumerable<string> Anchored
    {
        get
        {
            foreach (var kv in _win)
                if (kv.Value.At) yield return kv.Key;
        }
    }

    /// <summary>Join <c>/knobs</c>, beside the layout counter. Once, from the host.</summary>
    public static void Register() => KnobSurface.Note(() =>
    {
        int nm = 0, at = 0, only = 0;
        foreach (Win w in _win.Values)
        {
            if (w.Name is not null) nm++;
            else if (w.At) at++;
            else if (!w.Counted) only++;
        }
        return $"windows symbols: {_win.Count} row(s), {nm} exported + {at} anchored, " +
               $"{only} Linux-only by design, {HoleCount} not yet anchored";
    });

    // Runtime base of nwmain (ASLR-relocated); RVAs are added to this, never the static file base.
    private static readonly IntPtr Base = NativeLibrary.GetMainProgramHandle();
    private static bool? _buildOk;

    /// <summary>
    /// Resolve a Linux mangled symbol to an absolute address for the running client.
    /// Linux: the Itanium name directly. Windows: name export, build-locked RVA, or skip.
    /// Zero = unresolved (already logged).
    /// </summary>
    public static IntPtr Resolve(string linux, ExtenderLog? log)
    {
        if (!OperatingSystem.IsWindows())
            return RustHost.ResolveSymbol(linux);

        if (!_win.TryGetValue(linux, out Win w) || (w.Name is null && !w.At))
        {
            log?.Info($"symbol: no Windows resolution for {linux} ({Why(w)}); skipping");
            return IntPtr.Zero;
        }
        if (w.Name is not null)
        {
            IntPtr p = RustHost.ResolveSymbol(linux);
            if (p != IntPtr.Zero) return p;
            log?.Info($"symbol: Windows export not found: {w.Name}");
            return IntPtr.Zero;
        }
        return BuildMatches(log) ? RustHost.ResolveSymbol(linux) : IntPtr.Zero;   // RVA path is build-locked
    }

    /// <summary>
    /// Unit gate: a feature names the symbols it cannot run without, and if any fails to resolve the WHOLE feature
    /// stands down, logging the first missing symbol and the cause (no Windows anchor is by design, a stamp mismatch
    /// is rot). Call it at the top of <c>Initialize</c>, before the first <c>Install</c> -- a per-symbol skip after
    /// that is the half-live feature (input hooked, render not) this exists to prevent.
    /// </summary>
    public static bool Require(ExtenderLog log, string feature, params string[] symbols)
    {
        foreach (string sym in symbols)
        {
            if (Resolve(sym, log) != IntPtr.Zero) continue;
            string why = !OperatingSystem.IsWindows()
                ? LinuxAnchored.Contains(sym) ? "no lva line for this build, or its address is outside the loaded image" : "not exported by this client build"
                : !_win.TryGetValue(sym, out Win w) || (w.Name is null && !w.At) ? Why(w)
                : w.Name is not null ? $"Windows export {w.Name} missing"
                : BuildMatches(null) ? $"build file {ClientBuilds.Current?.Name} carries no RVA for it (docs/update-day.md)"
                : $"nwmain.exe build 0x{_stamp:x8} != expected 0x{ClientBuilds.Current?.Stamp ?? 0:x8} (rot: docs/update-day.md)";
            log.Always($"{feature}: standing down as a unit -- {sym}: {why}");
            return false;
        }
        return true;
    }

    /// <summary>
    /// The loaded module's PE TimeDateStamp must equal the running <see cref="ClientBuilds.Current"/>'s, else the
    /// RVAs address a different build. Checked once; on mismatch all RVA hooks skip.
    /// </summary>
    private static bool BuildMatches(ExtenderLog? log)
    {
        if (_buildOk is bool cached) return cached;
        _ = EngineLayout.BuildKey;
        _stamp = RustHost.PeStamp;
        uint want = ClientBuilds.Current?.Stamp ?? 0;
        bool ok = _stamp == want;
        if (!ok)
        {
            log?.Info($"symbol: nwmain.exe build 0x{_stamp:x8} != expected 0x{want:x8}; " +
                      "RVA hooks disabled (docs/update-day.md)");
            // no RotNotice here. The key gate in ServiceHost.Run refuses the same client before a
            // symbol is ever resolved, so this branch can no longer be the first to notice rot -- the popup
            // belongs where the policy is.
        }
        _buildOk = ok;
        return ok;
    }

    /// <summary>The observed PE TimeDateStamp, so the unit-gate line can name the build even when the first
    /// resolver ran without a log.</summary>
    private static uint _stamp;

    /// <summary>
    /// How a player finds out. Under rot the whole extender stands down, so there is no chatbox and no engine chat
    /// path (AppendToMsgBuffer is itself an RVA) to put a line on; the one surface that survives is user32. Once per
    /// session, on its own thread -- a modal parks the thread that raised it, and boot must not wait for a click.
    /// </summary>
    internal static void RotNotice(string text)
    {
        if (!OperatingSystem.IsWindows()) return;
        // An escaping exception on a bare thread kills the process -- the one outcome the build lock exists
        // to prevent. Nothing here is worth a crash.
        new System.Threading.Thread(() =>
        {
            try
            {
                MessageBoxW(IntPtr.Zero, text, "NWNCX:EE", MB_ICONWARNING);
            }
            catch { }
        }) { IsBackground = true, Name = "cx-rot-notice" }.Start();
    }

    private const uint MB_ICONWARNING = 0x30;  // not-an-offset: a Win32 MessageBox flag

    [DllImport("user32", CharSet = CharSet.Unicode)]
    private static extern int MessageBoxW(IntPtr owner, string text, string caption, uint type);

}
