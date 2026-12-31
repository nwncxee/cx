using System.Runtime.CompilerServices;
using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Chat;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Services.Interact;
using CX.Ui;

namespace CX.Services.Dialog;

/// <summary>
/// Native-C# NPC conversation UI, the chatbox pattern applied to dialogs: SkipOriginal the GUI-layer entry
/// points so the vanilla <c>CGuiInGameChatDialog</c> panel is never created, capture the already-decoded
/// text/replies the message layer hands them, and draw an owned overlay in ChatService's SwapBuffers pass. The
/// message layer runs unmodified (voice-over, camera, speaker tracking stay); layout is cold, the draw hot.
/// </summary>
public sealed unsafe partial class DialogService : IExtenderService
{
    private static ExtenderLog? _log;

    /// <summary>The rect-less framework Window the conversation draws in, whose input delegates are its modal handlers.</summary>
    internal static Window NewWindow() => new(0, 0, 0, 0)
    {
        Focusable = false,
        AllowsActionCamera = true,
        CapturesPointer = true,
        RaiseOnPress = true,
        AboveScreenFade = true,
        RaiseAboveNui = static () => DialogKnobs.AboveNui.V,
        DrawContent = Draw,
        OnMouseButton = OnMouseButton,
        OnMouseMotion = OnMouseMotion,
        OnMouseWheel = OnMouseWheel,
        OnKey = HandleKey,
        HitTestOverride = (px, py) => MouseOverUi((int)px, (int)py),
        EscArea = static () => SnapRectOut(out var r) ? r : null,
        OnFocusLost = CancelGestures,
    };

    private const string EndDialogLabel = "[End Dialog]";

    // ---- captured content (written cold in the hooks, read cold in Rebuild) ----
    private static bool _engineOwns
    {
        get => RustHost.DialogEngineOwns();
        set => RustHost.DialogSetEngineOwns(value);
    }
    private static volatile bool _open;                 // input-modal: keys/clicks captured while true

    private static uint _dialogId, _pageId;
    private static NodeKind _node;

    /// <summary>What the node up asks of Escape: an abort, its first reply (the server's continue flag), or a plain
    /// close (End Dialog, which has no reply to send).</summary>
    private enum NodeKind { Replies, Continue, EndDialog }

    private static string _npcText = "";
    private static string _speakerName = "";            // creature/object name for the title band ("" = none)
    private static string _portraitResref = "";
    private static Reply[] _replies = System.Array.Empty<Reply>();

    // Rebuild's parse cache: parsed runs reused across re-layouts until the content reference changes.
    private static string? _cachedNpcText;
    private static Reply[]? _cachedReplies;
    private static ColorRun[] _npcRuns = System.Array.Empty<ColorRun>();
    private static ColorRun[][] _replyRuns = System.Array.Empty<ColorRun[]>();

    private static int _hover = -1;                     // hovered reply display index (-1 = none)
    /// <summary>Px scrolled from the content top: the body's scroll column's offset (<see cref="PointerState.Scroll"/>).
    /// Both threads move it under <c>_built.Sync</c> only, the input thread by the wheel, the arrows and the thumb, the
    /// render thread by its clamp to the eased body; a set here takes the same lock.</summary>
    private static float _scroll
    {
        get { lock (_built.Sync) return _ptr.Scroll.Offset; }
        set { lock (_built.Sync) _ptr.Scroll.Offset = value; }
    }

    // Text selection over the NPC body block (replies stay clickable), via the framework's opt-in selectable-text
    // capability. Dialog turns it on for its NPC body; Ctrl+C copies the selected runes, else the whole node.
    private static readonly SelectableText _sel = new();

    // ---- window rect: DialogKnobs.X/Y/W once Placed, else derived from the viewport each Rebuild ----
    private const float MinWPx = 320f;
    private const string ScaledFaceOwner = "dialog.scale";
    private static float EffectiveScale => Metrics.Scale * DialogKnobs.Size.V;
    private static float MinW => TextRig.ViewportW > 0 ? System.Math.Min(TextRig.ViewportW, MinWPx * EffectiveScale) : MinWPx * EffectiveScale;

    private sealed class BuildScaleState
    {
        public readonly object Sync = new();
        public volatile bool NeedsRebuild;
        public GlyphAtlas? TestFace;
        public VertexBatch? ChromeBatch;
        public string? ScaledFaceName;
        public float ScaledFacePx;
    }
    private static readonly BuildScaleState _built = new();

    // ---- animation ----
    private static volatile bool _visible;              // logical open state (drives the window fade)
    private static volatile float _winAlphaTarget;      // 1 = open, 0 = closing
    private static volatile float _contentAlphaTarget = 1f;  // 1 = shown, 0 = fading out (a reply was picked)
    private static volatile int _openGen, _contentGen;  // bumped on open / on each new node
    // hot-thread only:
    private static float _windowAlpha, _contentAlpha = 1f, _bodyH;
    private static long _animClockMs; private static bool _animPrimed;
    private static int _lastOpenGen, _lastContentGen;
    private static volatile float _bodyHPub;            // last eased body height, for input-thread geometry

    // ---- grab / pointer (input thread) ----
    private enum Grab { None, Move, Resize, Scroll, SelectText, PressReply }

    /// <summary>The pointer's lifetime owner: the reply a press holds down, the framework mover of the window rect the
    /// knobs keep (<see cref="NewFrame"/>), and the body's scroll column, whose offset both threads move under
    /// <c>_built.Sync</c> (<see cref="SyncScroll"/>).</summary>
    private sealed class PointerState
    {
        public int PressedReply = -1;
        public readonly WindowFrame Frame = NewFrame();
        public readonly ScrollColumn Scroll = new()
        {
            BarWidthPx = FlatBarPx,
            MinThumbPx = SbMinThumbPx,
            TrackPress = ScrollColumn.TrackPressMode.Ignore,   // a bare-track press falls through to the right band and the body
            ArrowSound = ScrollColumn.ArrowSoundMode.Never,
            HoldOnZeroTravel = true,
            TrackAlpha = 0.7f,
            TrackBevelAlpha = 0.8f,
            ThumbBevelAlpha = 0.95f,
        };
    }
    private static Grab _grab;
    private static readonly PointerState _ptr = new();

    /// <summary>True while the dialog window is being moved or resized, the drags that snap to the grid. Read off
    /// <see cref="_grab"/>, not the frame, so a close on another thread hides the grid at once.</summary>
    internal static bool Placing => _grab is Grab.Move or Grab.Resize;
    private static readonly Func<bool> PlacingFn = static () => Placing;
    private static bool _pressConsumed;
    private static int _lastMx, _lastMy;

    private readonly record struct Reply(string Text, uint ServerIndex, bool Selectable);

    /// <summary>Hot-drawable snapshot. Content geometry is <em>content-relative</em> (y=0 at the content top);
    /// Draw offsets it by <c>bodyTop - scroll</c> and scissors it to the body. Chrome (bg/border/scrollbar/grip)
    /// is emitted per-frame in Draw at the eased height; only the fixed title glyphs (the name) are baked here.</summary>
    private sealed class DialogFrame
    {
        public float[] ContentVerts = System.Array.Empty<float>();
        public int ContentCount;
        public HitRect[] Hits = System.Array.Empty<HitRect>();   // reply rows, in content coords
        public string PortraitResref = "";
        public float Pcx, Pcy, Pw, Ph;                           // portrait rect: x screen, y content-relative
        public float[] TitleVerts = System.Array.Empty<float>(); // name glyphs, screen coords
        public int TitleCount;
        public float ContentH;
        public float PanelX, PanelY, PanelW, TitleH;
        public Block NpcBlock;                                   // the laid-out npc body, for text-selection hit-testing
        public float NpcX, NpcTop, NpcW;                         // npc column: screen x, content-relative top, wrap width
        public bool NpcJustify;                                  // justify state baked into this layout (affects glyph x)
        public float Scale;
        public int Vw, Vh, ThemeEpoch, AtlasEpoch, SheetPatchSeq;
    }
    private readonly record struct HitRect(float X, float Y, float W, float H, int Index);
    private static volatile DialogFrame? _frame;

    /// <summary>The window's art for the native look; one window, one skin (auto-rearms across module changes).</summary>
    private static readonly ThemedSkin _skin = new();

    private static Window? _window;   // the framework Window Dialog draws through

    private static RustDialogCallbacks MakeCallbacks() => new()
    {
        OnConvOpened = (nuint)(delegate* unmanaged[Cdecl]<uint, void>)&OnRustConvOpened,
        HasAtlas = (nuint)(delegate* unmanaged[Cdecl]<byte>)&OnRustHasAtlas,
        IsVisible = (nuint)(delegate* unmanaged[Cdecl]<byte>)&OnRustIsVisible,
        OnSoftClose = (nuint)(delegate* unmanaged[Cdecl]<void>)&OnRustSoftClose,
        OnEntry = (nuint)(delegate* unmanaged[Cdecl]<nint, byte*, nuint, uint, uint, void>)&OnRustShowEntry,
        OnReplies = (nuint)(delegate* unmanaged[Cdecl]<nint, int, nint, nint, int, uint, int, void>)&OnRustShowReplies,
        OnLeave = (nuint)(delegate* unmanaged[Cdecl]<void>)&OnRustLeave,
    };

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        SelfCheckGuard.Run("DialogService", log, () =>
        {
            SelfCheck(log);
            SelectableText.SelfCheck(log);
        });
        UiCategory.Declare();   // the UI groups declare in panel order whether or not the hooks arm
        // Snap target and grid source at init, hooks or not: SnapRectOut answers false until a conversation is up.
        WindowSnap.Register(WindowSnap.Order.Dialog, SnapRectOut);
        WindowSnap.RegisterPlacing(PlacingFn);

        RustDialogCallbacks cbs = MakeCallbacks();
        if (!RustHost.DialogInit(hooks, in cbs)) return;

        _window = NewWindow();
    }

    // Direct entry points kept for off-device EscapeSelfCheck/DialogApprovedExamples (no C# hook installed).
    [UnmanagedCallersOnly]
    private static long OnShowEntry(IntPtr self, IntPtr text, uint dialogId, uint speakerId)
        => RustHost.DialogDispatchShowEntry(self, text, dialogId, speakerId);

    [UnmanagedCallersOnly]
    private static long OnShowReplies(IntPtr self, int numReplies, IntPtr replies, IntPtr indices,
                                      int numOldReplies, uint pageId, int continueFlag)
        => RustHost.DialogDispatchShowReplies(self, numReplies, replies, indices, numOldReplies, pageId, continueFlag);

    // ---- Rust hook callbacks (cold: the message thread) --------------------------------------

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustConvOpened(uint dialogId)
    {
        try
        {
            InteractInput.ConversationOpened(dialogId);
            CX.Alloy.LightmapBake.StepAside("a conversation opened");
        }
        catch (System.Exception e) { _log?.Info($"[dialog] conv-opened fault: {e.Message}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnRustHasAtlas() => TextRig.Atlas != null ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnRustIsVisible() => _visible ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustSoftClose()
    {
        try { SoftClose(); }
        catch (System.Exception e) { _log?.Info($"[dialog] soft-close fault: {e.Message}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustLeave()
    {
        try { Leave(); }
        catch (System.Exception e) { _log?.Info($"[dialog] leave fault: {e.Message}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustShowEntry(nint self, byte* textPtr, nuint textLen, uint dialogId, uint speakerId)
    {
        try
        {
            string npcText = RustHost.DecodeLatin1Bytes(textPtr, textLen);
            string portraitResref = ResolvePortrait(speakerId);   // same thread ShowDialogEntry ran on -> safe
            string speakerName = Native.EngineText(Native.ObjectName(speakerId));   // message thread, as the hook ran on
            bool opening;
            lock (_built.Sync)
            {
                _npcText = npcText;
                _dialogId = dialogId;
                _portraitResref = portraitResref;
                _speakerName = speakerName;
                _replies = System.Array.Empty<Reply>();
                _node = NodeKind.Replies;
                _hover = -1;
                _ptr.PressedReply = -1;
                _sel.Clear();                                    // new node -> drop any selection into stale text
                _scroll = 0f;                                    // new node -> top
                opening = !_visible;
                _open = true;
                _visible = true;
                if (_window != null)
                {
                    _window.SuppressChords = true;   // withhold chords immediately (no first-key leak)
                    if (opening) UiHost.BringToFront(_window);
                }
                _winAlphaTarget = 1f;
                _contentAlphaTarget = 1f;
                if (opening) _openGen++;                         // closed -> open: Draw restarts the window fade + stretch
                _contentGen++;                                   // any new node: cross-fade the text in
                RebuildLocked();
            }
            if (opening) UiSound.PlayOpen();
            _log?.Info($"[dialog] entry dlg={dialogId} spk={speakerId} name=\"{Trunc(speakerName)}\" portrait={portraitResref} text=\"{Trunc(npcText)}\"");
        }
        catch (System.Exception e) { _log?.Info($"[dialog] entry hook fault: {e.Message}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustShowReplies(nint self, int numReplies, nint replies, nint indices,
                                          int numOldReplies, uint pageId, int continueFlag)
    {
        try
        {
            int n = numReplies < 0 ? 0 : numReplies;
            var texts = new string[n];
            var idx = new uint[n];
            for (int i = 0; i < n; i++)
                RustHost.DialogReadReply(replies, indices, i, out texts[i], out idx[i]);
            Reply[] nextReplies = MakeReplies(texts, idx, numOldReplies);
            NodeKind node = (NodeKind)RustHost.DialogClassifyNode(n, continueFlag);
            lock (_built.Sync)
            {
                _replies = nextReplies;
                _node = node;
                _pageId = pageId;
                _hover = -1;
                _ptr.PressedReply = -1;
                _open = true;
                _contentAlphaTarget = 1f;   // defensive: a replies-only refresh mustn't leave content faded to 0
                // Replies belong to the current entry -- do NOT bump _contentGen (would restart the cross-fade).
                RebuildLocked();
            }
            _log?.Info($"[dialog] replies n={numReplies} old={numOldReplies} page={pageId} cont={continueFlag}" +
                       (n > 0 ? $" first=\"{Trunc(texts[0])}\"" : " (End Dialog)"));
        }
        catch (System.Exception e) { _log?.Info($"[dialog] replies hook fault: {e.Message}"); }
    }

    /// <summary>Why CX's window would draw nothing for the node arriving, or null when it can draw it.
    /// <c>CGuiInGame::ToggleOff</c> (the H key or cutscene mode) does NOT block CX's dialog -- just like the
    /// stock conversation panel, <see cref="Draw"/> stays active while <see cref="GameGate.InWorld"/> is true.
    /// Read live off the panel's <c>CGuiInGame</c>: the gate is a frame behind.</summary>
    private static string? PaintBlocked(IntPtr self) => RustHost.DialogPaintBlocked(self, TextRig.Atlas != null) switch
    {
        1 => "no in-game GUI",
        2 => "no module loaded",
        3 => "no glyph sheet baked",
        _ => null,
    };

    /// <summary>Whether CX's conversation window may draw this frame. Stays active when the HUD is toggled off
    /// with <c>H</c> (<see cref="GameGate.InWorld"/> stays true), while yielding to the ESC/options menu and
    /// main-menu / loading boundaries.</summary>
    internal static bool ShouldDraw(bool inGame, bool inWorld, bool optionsOpen)
        => (inGame || inWorld) && !optionsOpen;
    private static Reply[] MakeReplies(string[] texts, uint[] indices, int numOld)
    {
        int n = texts.Length;
        if (n == 0) return new[] { new Reply(EndDialogLabel, uint.MaxValue, true) };
        int fresh = RustHost.DialogSelectableReplyCount(n, numOld);
        var reps = new Reply[n];
        for (int i = 0; i < n; i++)
            reps[i] = new Reply(texts[i], i < indices.Length ? indices[i] : uint.MaxValue, i < fresh);
        return reps;
    }

    // ---- input (cold: the SDL input thread, dispatched from HotkeyInputService) ----------------

    /// <summary>Pointer moved. Consumed (true) only while the settings panel is modal or a window/slider/scroll
    /// drag is in progress -- otherwise non-consuming so camera edge-scroll still works under an open dialog.</summary>
    public static bool OnMouseMotion(int x, int y)
    {
        _lastMx = x; _lastMy = y;
        if (!_open) return false;
        if (MouseLookService.ActionHeld)
        {
            lock (_built.Sync) { if (_hover != -1) { _hover = -1; RebuildLocked(); } }
            return false;
        }
        Grab grab;
        lock (_built.Sync) grab = _grab;
        switch (grab)
        {
            case Grab.Move:
            case Grab.Resize:
                _ptr.Frame.Motion(x, y);   // the frame writes the knobs (NewFrame) and re-lays the window
                return true;
            case Grab.SelectText:
            {
                DialogFrame? f = _frame;
                if (f != null)
                {
                    int idx = NpcHitIndex(f, x, y);
                    lock (_built.Sync) { _sel.Cursor = idx; RebuildLocked(); }
                }
                return true;
            }
            case Grab.PressReply:
            {
                int h = HitTestContent(_frame, x, y);
                lock (_built.Sync) { if (h != _hover) { _hover = h; RebuildLocked(); } }
                return true;
            }
            case Grab.Scroll:
            {
                DialogFrame? f = _frame;
                if (f != null) lock (_built.Sync) SyncScroll(f, _bodyHPub).MouseMove(x, y);
                return true;
            }
        }
        // A grab a close on another thread ended (Select, SoftClose, Close clear _grab under the lock): drop the
        // frame's side of it here, on the thread that drives the frame.
        if (_ptr.Frame.Active) _ptr.Frame.Cancel();
        int hit = HitTestContent(_frame, x, y);
        lock (_built.Sync) { if (hit != _hover) { _hover = hit; RebuildLocked(); } }
        return false;
    }

    /// <summary>Pointer button. While a dialog is open, the left button is consumed (modal): it grabs the
    /// scrollbar/grip/title (unless locked), or picks the reply under it. Owns the button pair via
    /// <see cref="_pressConsumed"/> so a matching up is never dropped; a finished move/resize is the rect's set.</summary>
    public static bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (MouseLookService.ActionHeld)
        {
            if (!down && _pressConsumed) { _pressConsumed = false; return true; }
            if (down && button == 1 && _visible) { _pressConsumed = true; return true; }
            return false;
        }
        if (!_open || button != 1)
        {
            // Await-node gap (window still visible + opaque after a pick): swallow left clicks that land ON the
            // panel so a double-click on a reply can't fall through. Clicks OUTSIDE the panel pass to native/other UI.
            if (_visible && button == 1 && MouseOverUi(x, y)) { _pressConsumed = down; return true; }
            if (!down && _pressConsumed) { _pressConsumed = false; return true; }
            return false;
        }

        if (down)
        {
            DialogFrame? f = _frame;
            if (f != null)
            {
                // The scrollbar first: the thumb grabs, an arrow steps; a bare-track press is not the bar's.
                bool onBar;
                lock (_built.Sync)
                {
                    if (!_open) return false;
                    ScrollColumn sc = SyncScroll(f, _bodyHPub);
                    onBar = sc.MouseDown(x, y);
                    if (onBar && sc.Dragging) _grab = Grab.Scroll;
                }
                if (onBar) { _pressConsumed = true; return true; }
                // Then the frame, unless locked: a grip corner or edge band resizes, the title moves.
                WindowFrame frame = _ptr.Frame;
                byte edges = DialogKnobs.Lock.V ? (byte)0 : frame.EdgesAt(x, y);
                if (edges != 0 || (!DialogKnobs.Lock.V && frame.MoveAt(x, y)))
                {
                    SeedRect(f);
                    frame.Cancel();   // a grab a close left behind (see OnMouseMotion)
                    if (frame.Grab(x, y, edges))
                    {
                        lock (_built.Sync)
                        {
                            if (!_open) { frame.Cancel(); return false; }
                            _grab = edges != 0 ? Grab.Resize : Grab.Move;
                        }
                        _pressConsumed = true;
                        return true;
                    }
                }
                int hit = HitTestContent(f, x, y);
                if (hit >= 0)
                {
                    lock (_built.Sync)
                    {
                        if (!_open) return false;
                        _grab = Grab.PressReply; _ptr.PressedReply = hit; _hover = hit; RebuildLocked();
                    }
                    _pressConsumed = true;
                    return true;
                }
                if (OverNpcText(f, x, y))
                {
                    int idx = NpcHitIndex(f, x, y);
                    lock (_built.Sync)
                    {
                        if (!_open) return false;
                        _grab = Grab.SelectText; _sel.Begin(idx); RebuildLocked();
                    }   // a bare click (no drag) collapses -> clears on up
                    _pressConsumed = true;
                    return true;
                }
            }
            // Not over any target: consume only if the point is on our panel; else let it fall through so
            // native screens and our other windows stay clickable. ponytail: world stays clickable during a dialog
            // (native conversation engine already ignores world clicks), fine unless a report says otherwise.
            if (MouseOverUi(x, y)) { _pressConsumed = true; return true; }
            return false;
        }

        bool wasWinDrag, wasSelect;
        int pressedReply;
        lock (_built.Sync)
        {
            wasWinDrag = _grab == Grab.Move || _grab == Grab.Resize;
            wasSelect = _grab == Grab.SelectText;
            pressedReply = _grab == Grab.PressReply ? _ptr.PressedReply : -1;
            _grab = Grab.None;
            _ptr.PressedReply = -1;
            _ptr.Scroll.MouseUp();
        }
        bool consumed = _pressConsumed; _pressConsumed = false;
        if (wasWinDrag) { _ptr.Frame.Release(); CommitRect(); }
        else _ptr.Frame.Cancel();
        if (wasSelect)
        {
            lock (_built.Sync)
            {
                if (_sel.Anchor == _sel.Cursor) { _sel.Clear(); RebuildLocked(); }   // click, not drag
            }
        }
        if (pressedReply >= 0)
        {
            if (HitTestContent(_frame, x, y) == pressedReply) Select(pressedReply);
            else Rebuild();
        }
        return consumed;
    }

    /// <summary>Focus loss (alt-tab, minimise) mid-gesture: the release never arrives because the pointer grab is
    /// dropped, so end the gesture here as that release would, minus a reply pick. A move or resize keeps the rect
    /// the last motion gave it and saves it; a select that never moved clears; a pressed reply un-presses.</summary>
    internal static void CancelGestures()
    {
        bool wasWinDrag, had;
        lock (_built.Sync)
        {
            had = _grab != Grab.None;
            wasWinDrag = _grab == Grab.Move || _grab == Grab.Resize;
            if (_grab == Grab.SelectText && _sel.Anchor == _sel.Cursor) _sel.Clear();
            _grab = Grab.None;
            _ptr.PressedReply = -1;
            _ptr.Scroll.MouseUp();
            _pressConsumed = false;
            if (had) RebuildLocked();
        }
        _ptr.Frame.Cancel();   // the window stays where the last motion put it
        if (wasWinDrag) CommitRect();
    }

    /// <summary>Wheel notch over the dialog body: scroll the content. Consumed only when the pointer is over the
    /// panel and there is something to scroll.</summary>
    public static bool OnMouseWheel(int dy)
    {
        if (!_open || MouseLookService.ActionHeld) return false;
        DialogFrame? f = _frame;
        if (f == null) return false;
        float bodyTop = f.PanelY + f.TitleH;
        if (!In(f.PanelX, bodyTop, f.PanelW, _bodyHPub, _lastMx, _lastMy)) return false;
        GlyphAtlas? atlas = Face();
        float step = (atlas?.LineHeight ?? 18f) * 3f;
        lock (_built.Sync) SyncScroll(f, _bodyHPub).MouseWheel(dy, step);
        return true;
    }

    /// <summary>The SDL keycode Escape arrives as.</summary>
    private const uint EscapeKey = 0x1B;   // not-an-offset: SDL key/event code

    /// <summary>Keyboard while a dialog is open: 1-9 pick that reply row, 0 picks row 10 (vanilla mapping),
    /// Escape sends the stock panel's escape reply and closes, Ctrl+C copies the selected/whole npc text. Returns
    /// true when consumed. Called before the gameplay-hotkey path.</summary>
    public static bool HandleKey(uint sdlKey, int mods)
    {
        RustDialogKeyAction act = RustHost.DialogClassifyKey(_visible, _open, sdlKey, (mods & SdlKeymod.Ctrl) != 0);
        switch (act.Kind)
        {
            case 1: Leave(); return true;
            case 2: Copy(); return true;
            case 3: return true;
            case 4: Select(act.ReplyDisplayIndex); return true;
            default: return false;
        }
    }

    /// <summary>True when the pointer is over the dialog window. Wired as the window's hit-test override
    /// so the framework cursor fold shows the UI pointer and click routing reaches us.</summary>
    public static bool MouseOverUi(int x, int y)
    {
        if (!_visible || MouseLookService.ActionHeld) return false;   // modal gate incl. the await-node gap; false during fade-out or action-cam look
        DialogFrame? f = _frame;
        if (f == null) return false;
        return In(f.PanelX, f.PanelY, f.PanelW, f.TitleH + _bodyHPub, x, y);
    }

    /// <summary>The dialog panel rect (title + visible body) for window snapping. False unless a dialog is up.</summary>
    public static bool SnapRectOut(out (float X, float Y, float W, float H) r)
    {
        DialogFrame? f = _frame;
        if (!_visible || f == null) { r = default; return false; }
        r = (f.PanelX, f.PanelY, f.PanelW, f.TitleH + _bodyHPub);
        return true;
    }

    /// <summary>A <c>dialog.justify</c> set while a node is up: re-lay the open window (cold, the setter's thread).</summary>
    internal static void Relayout() => Rebuild();

    /// <summary>A finished move/resize: the dragged rect becomes a set of each rect knob (clamped, the writer
    /// armed once) and the window counts as placed from now on.</summary>
    private static void CommitRect()
    {
        float refH = _frame is { } f ? f.TitleH + EffectiveMaxBodyH(TextRig.ViewportH, f.TitleH) : DialogKnobs.MaxHeight.V;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (!DialogKnobs.X.Enforced && !DialogKnobs.Y.Enforced && !DialogKnobs.W.Enforced && !DialogKnobs.Placed.Enforced)
        {
            DialogKnobs.Placement.SaveBounds(DialogKnobs.X.V, DialogKnobs.Y.V, DialogKnobs.W.V, refH, vw, vh);
        }
        else
        {
            if (!DialogKnobs.X.Enforced && !DialogKnobs.Y.Enforced && !DialogKnobs.Placed.Enforced)
                DialogKnobs.Placement.SavePosition(DialogKnobs.X.V, DialogKnobs.Y.V, DialogKnobs.W.V, refH, vw, vh);
            else
            {
                if (!DialogKnobs.X.Enforced) DialogKnobs.X.Set(DialogKnobs.X.V);
                if (!DialogKnobs.Y.Enforced) DialogKnobs.Y.Set(DialogKnobs.Y.V);
                if (!DialogKnobs.Placed.Enforced) DialogKnobs.Placed.Set(true);
            }
            if (!DialogKnobs.W.Enforced) DialogKnobs.Placement.SaveWidth(DialogKnobs.W.V);
        }
        if (!DialogKnobs.MaxHeight.Enforced) DialogKnobs.MaxHeight.Set(DialogKnobs.MaxHeight.V);
    }

    private static bool In(float x, float y, float w, float h, float px, float py)
        => px >= x && px < x + w && py >= y && py < y + h;

    /// <summary>True when the player has a valid saved placement; ignores a bare <c>dialog.placed=1</c> with no width.</summary>
    private static bool HasPlacement => DialogKnobs.Placed.V && DialogKnobs.W.V > 0f;

    /// <summary>On the first move/resize (window not yet placed), seed the user rect from the drawn panel so the
    /// drag starts exactly where the auto-laid panel is.</summary>
    private static void SeedRect(DialogFrame f)
    {
        if (HasPlacement) return;
        DialogKnobs.X.SetTransient(f.PanelX); DialogKnobs.Y.SetTransient(f.PanelY); DialogKnobs.W.SetTransient(f.PanelW);
        DialogKnobs.MaxHeight.SetTransient((int)MathF.Round(EffectiveMaxBodyH(TextRig.ViewportH, f.TitleH)));
        DialogKnobs.Placed.SetTransient(true);
    }

    /// <summary>Scrollbar track height: the full body when locked, else stopping one <see cref="ResizeGrip"/> above
    /// the bottom so the grip corner stays clear of the scrollbar thumb and down-arrow.</summary>
    private static float ScrollTrackH(float bodyH)
        => System.Math.Max(0f, bodyH - (DialogKnobs.Lock.V ? 0f : ResizeGrip));

    /// <summary>Points the body's scroll column at frame <paramref name="f"/> with a body <paramref name="bodyH"/> tall
    /// (the eased one on the render thread, the published one on the input thread) and clamps its offset there: the
    /// look's gutter, a track stopping one <see cref="ResizeGrip"/> short of the bottom unless locked (see
    /// <see cref="ScrollTrackH"/>), and no bar until the content passes the largest body. Call under
    /// <c>_built.Sync</c>; zero-alloc.</summary>
    private static ScrollColumn SyncScroll(DialogFrame f, float bodyH)
    {
        ScrollColumn sc = _ptr.Scroll;
        sc.Native = Theme.IsNative;
        sc.Scale = EffectiveScale;
        sc.TrackEndInset = DialogKnobs.Lock.V ? 0f : ResizeGrip;
        sc.OverflowAbove = EffectiveMaxBodyH(TextRig.ViewportH, f.TitleH) + 0.5f;   // only scroll past the breakpoint
        sc.ContentH = f.ContentH;
        sc.SetRect(f.PanelX, f.PanelY + f.TitleH, f.PanelW, bodyH);
        return sc;
    }

    /// <summary>Scrollbar thumb (screen px) at the published body height, or false when no bar shows.</summary>
    private static bool ScrollGeom(DialogFrame f, out float thumbTop, out float thumbH, out float maxScroll)
    {
        thumbTop = 0f; thumbH = 0f;
        lock (_built.Sync)
        {
            ScrollColumn sc = SyncScroll(f, _bodyHPub);
            bool shown = sc.Overflows && sc.ThumbRect(out thumbTop, out thumbH);
            maxScroll = shown ? sc.MaxOffset : 0f;
            return shown;
        }
    }

    /// <summary>The visible scrollbar's track (its right boundary counted), where the frame's right band gives way.</summary>
    private static bool OverScrollbarTrack(float x, float y)
    {
        DialogFrame? f = _frame;
        if (f == null) return false;
        lock (_built.Sync)
        {
            ScrollColumn sc = SyncScroll(f, _bodyHPub);
            float x1 = sc.X + sc.W;
            return sc.Overflows && x >= x1 - sc.Width && x <= x1 && y >= sc.Y && y < sc.Y + sc.TrackH;
        }
    }

    /// <summary>The mover of the rect the knobs keep (x, y, width, body cap). A title press moves the drawn panel with
    /// the grid, screen-edge and neighbour snap and no screen clamp. Over the body (its boundary counted) the bottom
    /// corners grip and the left, right and bottom bands resize, the right band giving way to a visible scrollbar; a
    /// resize lands either edge on the grid. The lock is gated at the press (<see cref="OnMouseButton"/>), and the
    /// alignment grid follows <see cref="Placing"/>. Plain knob writes while dragging; the release is the set
    /// (<see cref="CommitRect"/>).</summary>
    private static WindowFrame NewFrame() => new(
        static () => (DialogKnobs.X.V, DialogKnobs.Y.V, DialogKnobs.W.V, (float)DialogKnobs.MaxHeight.V),
        static (x, y, w, h) =>
        {
            if (_ptr.Frame.Resizing)
            {
                DialogKnobs.X.SetTransient(x); DialogKnobs.W.SetTransient(w);
                DialogKnobs.MaxHeight.SetTransient(System.Math.Min((int)MathF.Round(h), DialogKnobs.MaxHMax));
            }
            else
            {
                DialogKnobs.X.SetTransient(x); DialogKnobs.Y.SetTransient(y);
            }
        })
    {
        ResizeEdges = RustHost.FrameEdgeLeft | RustHost.FrameEdgeRight | RustHost.FrameEdgeBottom,
        GripCorners = RustHost.FrameGripBottomRight | RustHost.FrameGripBottomLeft,
        GripPx = ResizeGripPx,
        EdgePx = ResizeEdgePx,
        ZoneScale = static () => EffectiveScale,
        InclusiveZones = true,
        ZonesInside = true,
        ZoneRect = static () => _frame is { } f ? (f.PanelX, f.PanelY + f.TitleH, f.PanelW, _bodyHPub) : default,
        BandFilter = static (x, y, bands) => OverScrollbarTrack(x, y) ? (byte)(bands & ~RustHost.FrameEdgeRight) : bands,
        MoveHandle = static (x, y) => _frame is { } f && In(f.PanelX, f.PanelY, f.PanelW, f.TitleH, x, y),
        SizeRect = static () => (DialogKnobs.X.V, DialogKnobs.Y.V, DialogKnobs.W.V, (float)DialogKnobs.MaxHeight.V),
        MoveSize = static () => _frame is { } f ? (f.PanelW, f.TitleH + _bodyHPub) : (DialogKnobs.W.V, (float)DialogKnobs.MaxHeight.V),
        MinSize = static () => (MinW, (float)DialogKnobs.MaxHMin),
        ResizeSnap = FrameResizeSnap.Grid,
        Clamp = false,
        SnapOrder = WindowSnap.Order.Dialog,
        ShowsGrid = false,   // Placing, registered at init, shows it
        Cursor = FrameCursor.None,
        OnApplied = static _ => Rebuild(),
    };

    /// <summary>Reply row under the pointer, or -1. Transforms the screen pointer into content coords (the hit
    /// rects are content-relative) and rejects hits outside the visible body.</summary>
    private static int HitTestContent(DialogFrame? f, float x, float y)
    {
        if (f == null) return -1;
        float bodyTop = f.PanelY + f.TitleH;
        if (y < bodyTop || y > bodyTop + _bodyHPub) return -1;   // outside the body (scrolled off / chrome)
        if (x < f.PanelX || x > f.PanelX + f.PanelW) return -1;
        float cy = y - bodyTop + _scroll;
        HitRect[] hits = f.Hits;
        for (int i = 0; i < hits.Length; i++)
        {
            HitRect h = hits[i];
            if (x >= h.X && x < h.X + h.W && cy >= h.Y && cy < h.Y + h.H) return h.Index;
        }
        return -1;
    }

    /// <summary>True when the screen point falls on the npc body text (the selectable region): inside the visible
    /// body vertically, within the npc column horizontally, and over the block's laid-out lines. Reply rows and
    /// chrome are excluded so a left-press there still picks/drags as before.</summary>
    private static bool OverNpcText(DialogFrame? f, float x, float y)
    {
        if (f == null || f.NpcBlock.Runes == null || f.NpcBlock.Runes.Count == 0) return false;
        GlyphAtlas? atlas = Face(); if (atlas == null) return false;
        float bodyTop = f.PanelY + f.TitleH;
        if (y < bodyTop || y > bodyTop + _bodyHPub) return false;
        if (x < f.NpcX || x > f.NpcX + f.NpcW) return false;
        float cy = y - bodyTop + _scroll;
        return cy >= f.NpcTop && cy < f.NpcTop + f.NpcBlock.Lines.Count * atlas.LineHeight;
    }

    /// <summary>Screen point -> rune index into the npc block, clamped to [0, Runes.Count]. Above the block selects
    /// to the start, below it to the end (so dragging past an edge extends to the boundary). Within a line the
    /// index is chosen by the nearest glyph gap, measured with the same <see cref="RowEdges"/> walk the glyphs use.</summary>
    private static int NpcHitIndex(DialogFrame f, float x, float y)
    {
        GlyphAtlas? atlas = Face();
        Block blk = f.NpcBlock;
        if (atlas == null || blk.Runes == null || blk.Lines.Count == 0) return 0;
        float lh = atlas.LineHeight;
        float bodyTop = f.PanelY + f.TitleH;
        float cy = y - bodyTop + _scroll - f.NpcTop;
        if (cy < 0f) return 0;
        int li = (int)(cy / lh);
        if (li >= blk.Lines.Count) return blk.Runes.Count;
        TextWrapper.LineSpan span = blk.Lines[li];
        TextAlign align = f.NpcJustify ? TextAlign.Justify : TextAlign.Left;
        RowAlign.Compute(align, atlas, blk.Runes, span, f.NpcW, li == blk.Lines.Count - 1, out float xOff, out float extraPerGap);
        var edges = new List<float>();
        SelectableText.RowEdges(atlas, blk.Runes, span.Start, span.End, f.NpcX + xOff, extraPerGap, edges);
        return SelectableText.RowHitIndex(edges, span.Start, span.End - span.Start, x);
    }

    private static void Select(int displayIndex)
    {
        bool endDialog;
        uint dialogId, serverIndex, pageId;
        lock (_built.Sync)
        {
            Reply[] replies = _replies;
            if ((uint)displayIndex >= (uint)replies.Length) return;
            Reply r = replies[displayIndex];
            if (!r.Selectable) return;
            _ptr.PressedReply = -1;
            endDialog = _node == NodeKind.EndDialog;
            dialogId = _dialogId;
            serverIndex = r.ServerIndex;
            pageId = _pageId;
            if (!endDialog)
            {
                // Mid-conversation pick: the window stays; only the current content fades out (input released) while we
                // wait for the next node, which cross-fades its content in. The window fade is reserved for open/close.
                _open = false;
                _hover = -1;
                _grab = Grab.None;
                _ptr.Scroll.MouseUp();
                _contentAlphaTarget = 0f;
            }
        }
        if (endDialog) { SoftClose(); return; }        // End Dialog: ends the conversation -> window fades out
        UiSound.PlaySelect();
        SendReply(dialogId, serverIndex, 0, pageId);
    }

    /// <summary>Ctrl+C: copy the selected npc text to the clipboard; with no selection, the whole node's text.
    /// Source is the color-stripped npc runes, so the clipboard gets clean prose (no <c>&lt;cXXX&gt;</c> codes).</summary>
    private static void Copy()
    {
        DialogFrame? f = _frame;
        List<System.Text.Rune>? runes = f?.NpcBlock.Runes;
        string text;
        if (runes != null)
        {
            int a = 0, c = runes.Count;
            lock (_built.Sync)
            {
                if (_sel.Range(runes.Count, out int sa, out int sb)) { a = sa; c = sb; }
            }
            var acc = new StringBuilder(c - a);
            for (int i = a; i < c; i++) acc.Append(runes[i].ToString());
            text = acc.ToString();
        }
        else
        {
            lock (_built.Sync) text = _npcText;
        }
        SelectableText.Copy(text);   // framework clipboard capability; no-op on empty / unresolved symbol
    }

    /// <summary>Leave the conversation as the stock panel's Escape does, for the key and for a store that opens:
    /// its escape reply unless a pick is still unanswered, then the window fades out.</summary>
    private static void Leave()
    {
        if (_open) SendEscape();
        SoftClose();
    }

    /// <summary>The stock panel's Escape: the node's first reply on a continue node, else the abort reply; End Dialog
    /// sends nothing, as the server has already ended the conversation.</summary>
    private static void SendEscape()
    {
        NodeKind node;
        Reply[] reps;
        uint dialogId, pageId;
        lock (_built.Sync)
        {
            node = _node;
            reps = _replies;
            dialogId = _dialogId;
            pageId = _pageId;
        }
        RustDialogEscapeAction act = RustHost.DialogEscapeAction((byte)node, reps.Length > 0, reps.Length > 0 ? reps[0].ServerIndex : 0u);
        if (act.Send != 0) SendReply(dialogId, act.ReplyIndex, act.IsAbort, pageId);
    }

    /// <summary>Send a reply on the live <c>CNWCMessage</c> as <c>this</c> (major 0x14 / minor 0x03); refuses
    /// when the sender symbol or the message object is missing.</summary>
    private static void SendReply(uint dialogId, uint replyIndex, byte isAbort, uint pageId)
    {
        string reply = $"reply dlg={dialogId} idx={replyIndex} abort={isAbort} page={pageId}";
        int rc = RustHost.DialogSendReply(dialogId, replyIndex, isAbort, pageId);
        if (rc == -1) { _log?.Info($"[dialog] {reply}: sender unresolved; not sending"); return; }
        if (rc == -2) { _log?.Info($"[dialog] {reply}: no live CNWCMessage; not sending"); return; }
        _log?.Info($"[dialog] sent {reply}");
    }

    /// <summary>Soft close: release input (clicks fall through) and fade the whole window out. Draw retires the
    /// frame once the window alpha reaches 0. Used by every close path -- a chosen reply, ESC / End Dialog, and
    /// the server's CloseDialog.</summary>
    private static void SoftClose()
    {
        bool wasVisible;
        lock (_built.Sync)
        {
            wasVisible = _visible;
            _open = false;
            _visible = false;
            _node = NodeKind.Replies;
            _winAlphaTarget = 0f;
            _hover = -1;
            _sel.Clear();
            _grab = Grab.None;
            _ptr.PressedReply = -1;
            _ptr.Scroll.MouseUp();
            if (_window != null) _window.SuppressChords = false;
        }
        if (wasVisible) UiSound.PlayClose();
    }

    /// <summary>Hard close: drop all state and hide immediately (no fade). Called at a session boundary
    /// (mid-conversation disconnect) by ChatService, where a fade would linger past teardown.</summary>
    public static void Close()
    {
        lock (_built.Sync)
        {
            _open = false;
            _visible = false;
            _node = NodeKind.Replies;
            _replies = System.Array.Empty<Reply>();
            _npcText = ""; _speakerName = ""; _portraitResref = "";
            _cachedNpcText = null; _cachedReplies = null;
            _npcRuns = System.Array.Empty<ColorRun>(); _replyRuns = System.Array.Empty<ColorRun[]>();
            _hover = -1; _ptr.Scroll.Reset(); _sel.Clear();
            _grab = Grab.None; _ptr.PressedReply = -1; _pressConsumed = false;
            _frame = null;
            _built.NeedsRebuild = false;
            _windowAlpha = 0f; _winAlphaTarget = 0f; _contentAlpha = 1f; _contentAlphaTarget = 1f;
            _bodyH = 0f; _animPrimed = false;
            if (_window != null) _window.SuppressChords = false;
        }
    }

    // ---- animation (hot thread) ---------------------------------------------------------------

    /// <summary>Advance the three animated scalars toward their targets and publish the body height. Window alpha
    /// fades on open/close; content alpha cross-fades per node; body height eases toward <paramref name="bodyTarget"/>.
    /// Anim disabled -> everything snaps. Hot-thread only; volatile inputs are set by cold threads.</summary>
    private static void AdvanceAnim(long nowMs, float bodyTarget)
    {
        var st = new RustDialogAnimState
        {
            AnimClockMs = _animClockMs,
            WindowAlpha = _windowAlpha,
            ContentAlpha = _contentAlpha,
            BodyH = _bodyH,
            LastOpenGen = _lastOpenGen,
            LastContentGen = _lastContentGen,
            AnimPrimed = _animPrimed ? (byte)1 : (byte)0,
        };
        bool anim = DialogKnobs.Anim.V && UiMotion.Enabled;
        int fadeInMs = (int)MathF.Round(UiMotion.ScaleSec(DialogKnobs.FadeIn.V / 1000f) * 1000f);
        int fadeOutMs = (int)MathF.Round(UiMotion.ScaleSec(DialogKnobs.FadeOut.V / 1000f) * 1000f);
        RustHost.DialogAdvanceAnim(
            ref st, nowMs, bodyTarget, _openGen, _contentGen,
            _winAlphaTarget, _contentAlphaTarget, anim,
            fadeInMs, fadeOutMs);
        _animClockMs = st.AnimClockMs;
        _windowAlpha = st.WindowAlpha;
        _contentAlpha = st.ContentAlpha;
        _bodyH = st.BodyH;
        _lastOpenGen = st.LastOpenGen;
        _lastContentGen = st.LastContentGen;
        _animPrimed = st.AnimPrimed != 0;
        _bodyHPub = _bodyH;
    }

    // ---- render (Rebuild cold; Draw hot) ------------------------------------------------------

    /// <summary>Whether <paramref name="f"/>'s cached geometry went stale against live scale, viewport, theme, atlas
    /// epoch, sheet patch sequence, or a newly appended scaled face. Checked on the hot draw path without locking or allocating.</summary>
    private static bool NeedsFrameRebuild(DialogFrame f, float scale, int vw, int vh, int themeEpoch, int atlasEpoch, int sheetPatchSeq, bool dirty)
        => scale != f.Scale || vw != f.Vw || vh != f.Vh || themeEpoch != f.ThemeEpoch || atlasEpoch != f.AtlasEpoch || sheetPatchSeq != f.SheetPatchSeq || dirty;

    /// <summary>Hot: animate + draw the overlay. Chrome (bg/border/scrollbar/grip) is emitted per-frame at the
    /// eased height into a reused buffer (zero-alloc); content is drawn clipped + scrolled + faded; the title
    /// glyphs draw un-clipped on top. This is the framework Window's content-draw slot, driven by UiHostService
    /// once per frame; it paints only in-game, so a session boundary or the ESC menu suppresses the panel.</summary>
    private static void Draw()
    {
        // Keep the chord-withhold flag in lockstep with the modal gate each frame (the close paths clear _visible
        // off the render thread); the synchronous set on open covers the first-key race before this runs.
        if (_window != null) _window.SuppressChords = _visible;
        if (!ShouldDraw(GameGate.InGame, GameGate.InWorld, GameGate.OptionsOpen)) return;
        DialogFrame? f = _frame;
        if (f == null) return;
        if (_open && NeedsFrameRebuild(f, EffectiveScale, TextRig.ViewportW, TextRig.ViewportH, Theme.Epoch, TextRig.AtlasEpoch, TextRig.SheetPatchSeq, _built.NeedsRebuild))
        {
            Rebuild();
            f = _frame;
            if (f == null) return;
        }
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null) return;

        float bodyLimit = EffectiveMaxBodyH(TextRig.ViewportH, f.TitleH);
        float bodyTarget = System.Math.Min(f.ContentH, bodyLimit);
        AdvanceAnim(Environment.TickCount64, bodyTarget);

        if (_windowAlpha <= 0.001f && _winAlphaTarget <= 0f && !_open)
        {
            // Window fully faded out: retire. Re-check under _built.Sync so a concurrent OnRustShowEntry
            // cannot have its newly published frame or content wiped.
            lock (_built.Sync)
            {
                if (!_open && _winAlphaTarget <= 0f)
                {
                    _frame = null;
                    _replies = System.Array.Empty<Reply>(); _npcText = ""; _speakerName = ""; _portraitResref = "";
                    _cachedNpcText = null; _cachedReplies = null;
                    _npcRuns = System.Array.Empty<ColorRun>(); _replyRuns = System.Array.Empty<ColorRun[]>();
                    _node = NodeKind.Replies; _visible = false;
                    return;
                }
            }
        }
        if (_windowAlpha <= 0.001f) return;

        float chromeA = _windowAlpha;
        float contentA = _windowAlpha * _contentAlpha;

        float panelX = f.PanelX, panelY = f.PanelY, panelW = f.PanelW, titleH = f.TitleH;
        float bodyTop = panelY + titleH;
        float bodyH = _bodyH;
        float scroll;
        lock (_built.Sync) scroll = SyncScroll(f, bodyH).Offset;   // clamped to the eased body, under the input thread's lock
        bool scrollable = f.ContentH > bodyLimit + 0.5f;

        // 1. chrome (per-frame, reused batch) -> full window at the eased height.
        float su = atlas.SolidU, sv = atlas.SolidV;
        float panelH = titleH + bodyH;
        if (_window != null)
        {
            _window.X = panelX; _window.Y = panelY; _window.W = panelW; _window.H = panelH;
        }
        VertexBatch cb = _built.ChromeBatch ??= new VertexBatch(su, sv);
        cb.Reset(su, sv);
        float bgOp = DialogKnobs.Opacity.V;
        PanelChrome.DropShadow(cb, panelX, panelY, panelX + panelW, panelY + panelH, bgOp);
        Skin? skin = _skin.Begin(_log, "");
        if (skin != null)
        {
            uint bgTint = NativeChrome.White(chromeA * bgOp);
            skin.Draw(NativeChrome.Frame, panelX, panelY, panelX + panelW, panelY + panelH, bgTint);
            skin.Draw(NativeChrome.Header, panelX, panelY, panelX + panelW, panelY + titleH, bgTint);
        }
        else
        {
            PanelChrome.Fill(cb, panelX + BorderW, panelY + titleH, panelX + panelW - BorderW, panelY + panelH - BorderW, PanelChrome.PanelBg, bgOp);
            // title band + top catch-light + separator
            PanelChrome.Fill(cb, panelX + BorderW, panelY + BorderW, panelX + panelW - BorderW, panelY + titleH, PanelChrome.HeaderBg, MathF.Min(1f, bgOp + 0.03f));
            PanelChrome.Fill(cb, panelX + BorderW, panelY + BorderW, panelX + panelW - BorderW, panelY + BorderW + 1f, 0xFFFFFF, 0.09f * bgOp);
            PanelChrome.Fill(cb, panelX + BorderW, panelY + titleH - 0.5f, panelX + panelW - BorderW, panelY + titleH + 0.5f, PanelChrome.Frame, 0.8f);
            // outer border + raised frame bevel
            PanelChrome.Outline(cb, panelX, panelY, panelX + panelW, panelY + panelH, PanelChrome.Border, 0.95f);
            PanelChrome.Bevel(cb, panelX, panelY, panelX + panelW, panelY + panelH, raised: true, bgOp);
            // recessed body well
            float wellRight = scrollable ? panelX + panelW - ScrollbarW - 1f : panelX + panelW - BorderW - 1f;
            if (bodyH > 8f && wellRight > panelX + 8f)
                PanelChrome.Bevel(cb, panelX + BorderW + 1f, bodyTop + 1f, wellRight, panelY + panelH - BorderW - 1f, raised: false, 0.65f * bgOp);
        }
        // scrollbar: the game's art fades with the window; the flat bar goes into cb, which DrawBatch fades
        if (scrollable)
        {
            lock (_built.Sync)
            {
                ScrollColumn sc = SyncScroll(f, bodyH);
                sc.Draw(cb, PanelChrome.C(PanelChrome.Accent2, 0.95f), skin, hot: false, alpha: skin != null && sc.Native ? chromeA : 1f);
            }
        }
        // resize grip
        if (!DialogKnobs.Lock.V)
            EmitGrip(cb, panelX + panelW - 3f * EffectiveScale, panelY + panelH - 3f * EffectiveScale);
        skin?.Flush();
        TextRig.DrawBatch(cb.AsSpan(), cb.VertexCount, chromeA);

        // 2. content: clipped to the body, offset by (bodyTop - scroll), faded.
        int bx = (int)panelX, by = (int)bodyTop, bw = (int)System.Math.Ceiling(panelW), bh = (int)System.Math.Ceiling(bodyH);
        float offY = bodyTop - scroll;
        if (f.ContentCount > 0)
            TextRig.DrawBatch(f.ContentVerts, f.ContentCount, contentA, 0f, offY, true, bx, by, bw, bh);
        if (f.PortraitResref.Length > 0 && f.Pw > 0f)
            TextRig.DrawPortrait(f.PortraitResref, f.Pcx, f.Pcy + offY, f.Pw, f.Ph, contentA, true, bx, by, bw, bh);

        // 3. title glyphs (the name), fixed, chrome alpha.
        if (f.TitleCount > 0) TextRig.DrawBatch(f.TitleVerts, f.TitleCount, chromeA);
    }

    // ---- chrome emit (reused batch, zero-alloc after the first grow) ---------------------------

    /// <summary>Three nested 45° diagonal gripper lines in the bottom-right corner, kept inside the reserved grip box.</summary>
    private static void EmitGrip(VertexBatch cb, float cx, float cy)
    {
        float s = EffectiveScale, step = 2f * s;
        var g = GripCol;
        ReadOnlySpan<float> lens = [3f, 7f, 11f];
        for (int i = 0; i < lens.Length; i++)
        {
            float len = lens[i] * s;
            for (float t = 0f; t <= len; t += step)
            {
                float x = cx - len + t, y = cy - t;
                cb.Rect(x, y - step, x + step, y, g.r, g.g, g.b, g.a);
            }
        }
    }

    // Layout constants (design px; scaled by EffectiveScale for margins and chrome while glyphs scale via TextRig).
    private const float PanelPadPx = 14f, ReplyGapPx = 6f, SepGapPx = 10f, BottomMarginPx = 90f, BorderW = 1f;
    private const float ResizeGripPx = 16f, ResizeEdgePx = 6f, SbMinThumbPx = 24f, TitlePadYPx = 3f;
    private const float FlatBarPx = 9f;
    private const float PortraitRows = 4.2f;
    private static float PanelPad => PanelPadPx * EffectiveScale;
    private static float ReplyGap => ReplyGapPx * EffectiveScale;
    private static float SepGap => SepGapPx * EffectiveScale;
    private static float TitlePadY => TitlePadYPx * EffectiveScale;
    private static float ResizeGrip => ResizeGripPx * EffectiveScale;

    /// <summary>The scrollbar gutter: NUI's bar in the game-art look, else the flat one. Layout, draw and
    /// hit-test all read it, so the three never disagree.</summary>
    private static float ScrollbarW => Theme.IsNative ? NativeChrome.BarWidth(EffectiveScale) : FlatBarPx * EffectiveScale;

    private static float EffectiveMaxBodyH(int vpH, float titleH)
    {
        float target = DialogKnobs.MaxHeight.IsDefault && !HasPlacement
            ? DialogKnobs.MaxHeight.V * EffectiveScale
            : DialogKnobs.MaxHeight.V;
        if (vpH <= 0) return target;
        float cap = System.Math.Max(DialogKnobs.MaxHMin, vpH - titleH - 16f);
        return System.Math.Min(target, cap);
    }

    // The window's colours by role, re-read per frame so a look or palette change shows on the next one.
    private static (float r, float g, float b, float a) BorderCol => PanelChrome.C(PanelChrome.Border, 0.95f);
    private static (float r, float g, float b, float a) SepCol => PanelChrome.C(PanelChrome.Frame, 0.8f);
    private static (float r, float g, float b, float a) HoverCol => PanelChrome.C(PanelChrome.Accent, 0.55f);
    private static (float r, float g, float b, float a) PressCol => PanelChrome.C(PanelChrome.Selected, 0.82f);
    /// <summary>The text-selection highlight.</summary>
    private static (float r, float g, float b, float a) SelCol => PanelChrome.C(PanelChrome.Selected, 0.7f);
    private static (float r, float g, float b, float a) GripCol => PanelChrome.C(PanelChrome.Grip, 0.8f);
    private static uint NpcRgb => Theme.Rgb(Role.Hi);
    private static uint ReplyRgb => Theme.Rgb(Role.Tx);
    private static uint ReplyHoverRgb => Theme.Rgb(Role.Hi);
    private static uint DimRgb => Theme.Rgb(Role.Off);
    private static uint NameRgb => Theme.Rgb(Role.Hi);
    /// <summary>The reply numbering, vanilla's own gold whatever the look.</summary>
    private const uint NumRgb = 0xFFD200;  // not-an-offset: a colour

    private static float ScaledDefaultFacePx()
        => MathF.Round(Math.Clamp(TextRig.FacePx(0) * DialogKnobs.Size.V, TextRig.MinFontPx, TextRig.AtlasMaxPx));

    private static bool UsesScaledDefaultFace
        => MathF.Abs(DialogKnobs.Size.V - 1f) >= 0.001f && (DialogKnobs.Text.Size?.V ?? 0) <= 0;

    private static void ReleaseScaledFace()
    {
        string? prevName;
        float prevPx;
        lock (_built.Sync)
        {
            prevName = _built.ScaledFaceName;
            prevPx = _built.ScaledFacePx;
            if (prevName == null || prevPx <= 0f) return;
            _built.ScaledFaceName = null;
            _built.ScaledFacePx = 0f;
        }
        ThreadPool.QueueUserWorkItem(static a => TextRig.ReleaseFace(a.Name, a.Px, ScaledFaceOwner),
            (Name: prevName, Px: prevPx), preferLocal: false);
    }

    /// <summary>The window's text face: <c>dialog.font</c> / <c>dialog.typeface</c>, scaled by <c>dialog.size</c>
    /// when following the default UI size (a miss bakes on the pool, and the next <see cref="Draw"/> picks it up).</summary>
    private static GlyphAtlas? Face()
    {
        if (_built.TestFace != null) return _built.TestFace;
        if (!UsesScaledDefaultFace || !TextRig.Ready)
        {
            ReleaseScaledFace();
            return DialogKnobs.Text.Face(TextRig.Atlas);
        }
        float px = ScaledDefaultFacePx();
        string name = DialogKnobs.Text.FaceName;
        if (TextRig.BakedFace(name, px) is GlyphAtlas baked) return baked;
        bool queue = false;
        string? prevName = null;
        float prevPx = 0f;
        lock (_built.Sync)
        {
            if (name != _built.ScaledFaceName || px != _built.ScaledFacePx)
            {
                prevName = _built.ScaledFaceName;
                prevPx = _built.ScaledFacePx;
                _built.ScaledFaceName = name;
                _built.ScaledFacePx = px;
                queue = true;
            }
        }
        if (queue)
        {
            ThreadPool.QueueUserWorkItem(static a =>
            {
                if (a.PrevName != null && a.PrevPx > 0f) TextRig.ReleaseFace(a.PrevName, a.PrevPx, ScaledFaceOwner);
                if (TextRig.Face(a.Name, a.Px, ScaledFaceOwner) != null) _built.NeedsRebuild = true;
            }, (PrevName: prevName, PrevPx: prevPx, Name: name, Px: px), preferLocal: false);
        }
        return DialogKnobs.Text.Face(TextRig.Atlas);
    }

    /// <summary>Cold: rebuild the drawable snapshot from the captured content and publish it. Content geometry is
    /// content-relative (y=0 at content top); Draw offsets + clips it. Serialised under <see cref="BuildScaleState.Sync"/>
    /// so concurrent calls from the message, input, knob-setter, or render threads never race the parse cache or
    /// publish an older frame over a newer one.</summary>
    private static void Rebuild()
    {
        lock (_built.Sync) RebuildLocked();
    }

    private static void RebuildLocked()
    {
        if (!_open) return;                                    // fading out: keep the last frame for Draw to fade

        // Read epochs and clear NeedsRebuild before Face() so a concurrent sheet swap or face append can only leave
        // this snapshot older (never newer), letting the next Draw re-sync cleanly on the render thread.
        int atlasEpoch = TextRig.AtlasEpoch;
        int sheetPatchSeq = TextRig.SheetPatchSeq;
        int themeEpoch = Theme.Epoch;
        float builtScale = EffectiveScale;
        int rawVpW = TextRig.ViewportW, rawVpH = TextRig.ViewportH;
        _built.NeedsRebuild = false;

        GlyphAtlas? atlas = Face();
        if (atlas == null) { _frame = null; return; }

        Reply[] replies = _replies;
        string npcText = _npcText;
        string speakerName = _speakerName;
        string portraitResref = _portraitResref;
        int hover = _hover;

        int vpW = rawVpW, vpH = rawVpH;
        if (vpW <= 0 || vpH <= 0) { vpW = 1280; vpH = 720; }

        float lh = atlas.LineHeight;
        float titleH = lh + 2f * TitlePadY + 2f;

        bool placed = HasPlacement, justify = DialogKnobs.Justify.V;
        float maxBodyH = EffectiveMaxBodyH(vpH, titleH);
        float refH = titleH + maxBodyH;
        float panelW, panelX, rawPanelY = DialogKnobs.Y.V;
        if (placed)
        {
            panelW = System.Math.Clamp(DialogKnobs.W.V, MinW, vpW);
            float rawPanelX;
            if (_ptr.Frame.Active)
            {
                rawPanelX = DialogKnobs.X.V;
                rawPanelY = DialogKnobs.Y.V;
            }
            else
            {
                DialogKnobs.Placement.EnsureAnchored(rawVpW, rawVpH, panelW, refH);
                DialogKnobs.Placement.ResolvePositionUnclamped(
                    rawVpW, rawVpH, panelW, refH, DialogKnobs.X.V, DialogKnobs.Y.V,
                    out rawPanelX, out rawPanelY);
            }
            panelX = Window.ClampAxis(rawPanelX, panelW, vpW);   // framework on-screen clamp
        }
        else
        {
            float s = builtScale;
            panelW = System.Math.Clamp(vpW * 0.52f, System.Math.Min(vpW, 420f * s), System.Math.Min(vpW, 820f * s));
            panelX = Setup.SetupKnobs.LikeGame ? 0f : (vpW - panelW) * 0.5f;   // the game's own opens in the top left corner
        }

        float textX = panelX + PanelPad;
        float textW = panelW - 2f * PanelPad;
        float scrollGutter = ScrollbarW + 2f;                  // keep body text clear of the scrollbar track

        bool hasPortrait = portraitResref.Length > 0;
        float portraitH = hasPortrait ? PortraitRows * lh : 0f;
        float portraitW = portraitH * TextRig.PortraitAspect;
        float npcX = textX + (hasPortrait ? portraitW + PanelPad : 0f);
        float npcW = textW - (hasPortrait ? portraitW + PanelPad : 0f) - scrollGutter;

        float numGutter = lh * 1.6f;
        float replyTextW = textW - numGutter - scrollGutter;

        // Color-run parse is content-only (never changes while a page is shown); memoize on reference identity
        // so hover/drag Rebuilds re-wrap (width-dependent) without re-parsing. Fill locally before caching so a
        // partially filled array is never published.
        ColorRun[] npcRuns;
        if (ReferenceEquals(npcText, _cachedNpcText))
        {
            npcRuns = _npcRuns;
        }
        else
        {
            npcRuns = ColorRunParser.Parse(npcText);
            _npcRuns = npcRuns;
            _cachedNpcText = npcText;
        }

        ColorRun[][] replyRuns;
        if (ReferenceEquals(replies, _cachedReplies) && _replyRuns.Length == replies.Length)
        {
            replyRuns = _replyRuns;
        }
        else
        {
            replyRuns = new ColorRun[replies.Length][];
            for (int i = 0; i < replies.Length; i++) replyRuns[i] = ColorRunParser.Parse(replies[i].Text);
            _replyRuns = replyRuns;
            _cachedReplies = replies;
        }

        // Pass 1: wrap each block; content laid out in content-relative Y (0 = content top).
        var npc = LayoutBlock(atlas, npcRuns, npcW);
        float headerH = System.Math.Max(npc.Lines.Count * lh, portraitH);
        var replyBlocks = new Block[replies.Length];

        float haloPx = UsesScaledDefaultFace
            ? TextStyle.HaloOf(DialogKnobs.Text.Outline.V, ScaledDefaultFacePx())
            : DialogKnobs.Text.HaloPx;
        var b = new VertexBatch(atlas.SolidU, atlas.SolidV) { Outline = haloPx };
        var hits = new List<HitRect>();

        float cy = PanelPad;
        float pcx = textX, pcy = cy;
        if (hasPortrait)
            b.Rect(pcx - BorderW, pcy - BorderW, pcx + portraitW + BorderW, pcy + portraitH + BorderW,
                   BorderCol.r, BorderCol.g, BorderCol.b, BorderCol.a);
        float npcTop = cy;
        if (_sel.Range(npc.Runes.Count, out int selA, out int selB))
            EmitSelection(b, atlas, npc, npcX, npcTop, npcW, justify, selA, selB);
        EmitBlock(b, atlas, npc, npcX, cy, NpcRgb, npcW, justify);
        cy += headerH;

        if (replies.Length > 0)
        {
            b.Rect(textX, cy + SepGap * 0.5f - 0.5f, panelX + panelW - PanelPad - scrollGutter,
                   cy + SepGap * 0.5f + 0.5f, SepCol.r, SepCol.g, SepCol.b, SepCol.a);
            cy += SepGap;
        }

        int pressedReply = _ptr.PressedReply;
        for (int i = 0; i < replies.Length; i++)
        {
            replyBlocks[i] = LayoutBlock(atlas, replyRuns[i], replyTextW);
            Block rb = replyBlocks[i];
            float rowH = rb.Lines.Count * lh;
            bool selectable = replies[i].Selectable;
            bool hovered = selectable && hover == i;
            bool pressed = hovered && pressedReply == i;

            if (hovered)
            {
                float rx0 = panelX + PanelPad * 0.5f, ry0 = cy - ReplyGap * 0.5f;
                float rx1 = panelX + panelW - PanelPad * 0.5f - scrollGutter, ry1 = cy + rowH + ReplyGap * 0.5f;
                var hc = pressed ? PressCol : HoverCol;
                b.Rect(rx0, ry0, rx1, ry1, hc.r, hc.g, hc.b, hc.a);
                PanelChrome.Bevel(b, rx0, ry0, rx1, ry1, raised: !pressed, 0.85f);
            }

            float po = UiChrome.PressOffset(pressed);
            uint numCol = selectable ? NumRgb : DimRgb;
            DrawPlain(b, atlas, $"{i + 1}.", textX + po, cy + atlas.Ascent + po, numCol);
            uint bodyCol = !selectable ? DimRgb : hovered ? ReplyHoverRgb : ReplyRgb;
            EmitBlock(b, atlas, rb, textX + numGutter + po, cy + po, bodyCol, replyTextW, justify, forceRgb: !selectable || hovered);

            if (selectable)
                hits.Add(new HitRect(panelX + PanelPad * 0.5f, cy - ReplyGap * 0.5f,
                                     panelW - PanelPad - scrollGutter, rowH + ReplyGap, i));
            cy += rowH + ReplyGap;
        }
        float contentH = cy + PanelPad;

        // panelY: top-anchored. Placed = the user's y, clamped so the panel stays fully on-screen -- against the
        // ACTUAL rest height (content, capped at the breakpoint), NOT the full breakpoint, so it can be dragged
        // right to the top (y=0) and bottom (panel bottom at vpH). A taller next node re-clamps it up to stay on
        // screen. Default = a fixed slot above the bottom margin, sized for the breakpoint so the top never jumps, or
        // the top of the screen in a layout like the game's.
        float restPanelH = titleH + System.Math.Min(contentH, maxBodyH);
        float bottomMargin = System.Math.Min(BottomMarginPx * builtScale, vpH * 0.15f);
        float panelY = placed
            ? Window.ClampAxis(rawPanelY, restPanelH, vpH)   // framework on-screen clamp
            : Setup.SetupKnobs.LikeGame ? 0f : System.Math.Max(0f, vpH - bottomMargin - refH);

        // Title band: the speaker name only (nothing else), truncated at the right pad -- screen coords, fixed.
        var tb = new VertexBatch(atlas.SolidU, atlas.SolidV) { Outline = b.Outline };
        float titleBaseline = panelY + TitlePadY + atlas.Ascent + 1f;
        if (speakerName.Length > 0)
            DrawPlainClipped(tb, atlas, speakerName, panelX + PanelPad, titleBaseline, NameRgb,
                             panelX + panelW - PanelPad);

        _frame = new DialogFrame
        {
            ContentVerts = b.ToArray(), ContentCount = b.VertexCount, Hits = hits.ToArray(),
            PortraitResref = hasPortrait ? portraitResref : "",
            Pcx = pcx, Pcy = pcy, Pw = hasPortrait ? portraitW : 0f, Ph = portraitH,
            TitleVerts = tb.ToArray(), TitleCount = tb.VertexCount,
            ContentH = contentH,
            PanelX = panelX, PanelY = panelY, PanelW = panelW, TitleH = titleH,
            NpcBlock = npc, NpcX = npcX, NpcTop = npcTop, NpcW = npcW, NpcJustify = justify,
            Scale = builtScale, Vw = rawVpW, Vh = rawVpH, ThemeEpoch = themeEpoch,
            AtlasEpoch = atlasEpoch, SheetPatchSeq = sheetPatchSeq,
        };
    }

    private readonly struct Block
    {
        public readonly List<System.Text.Rune> Runes;
        public readonly List<uint> Cols;
        public readonly List<TextWrapper.LineSpan> Lines;
        public Block(List<System.Text.Rune> runes, List<uint> cols, List<TextWrapper.LineSpan> lines)
        { Runes = runes; Cols = cols; Lines = lines; }
    }

    private static Block LayoutBlock(GlyphAtlas atlas, ColorRun[] runs, float maxW)
    {
        var runes = new List<System.Text.Rune>();
        var cols = new List<uint>();
        foreach (ColorRun run in runs)
        {
            uint rgb = ((uint)(run.R * 255f) << 16) | ((uint)(run.G * 255f) << 8) | (uint)(run.B * 255f);
            foreach (System.Text.Rune r in run.Text.EnumerateRunes()) { runes.Add(r); cols.Add(rgb); }
        }
        var lines = TextWrapper.WrapRunes(runes, maxW, atlas.AdvanceOfCached);
        return new Block(runes, cols, lines);
    }

    private static void EmitBlock(VertexBatch b, GlyphAtlas atlas, Block blk, float x, float top, uint rgb,
                                  float maxW, bool justify, bool forceRgb = false)
    {
        float lh = atlas.LineHeight;
        float baseY = top + atlas.Ascent;
        TextAlign align = justify ? TextAlign.Justify : TextAlign.Left;
        int lastLine = blk.Lines.Count - 1;
        var edges = new List<float>();
        for (int li = 0; li < blk.Lines.Count; li++)
        {
            TextWrapper.LineSpan span = blk.Lines[li];
            RowAlign.Compute(align, atlas, blk.Runes, span, maxW, li == lastLine, out float xOff, out float extraPerGap);
            SelectableText.RowEdges(atlas, blk.Runes, span.Start, span.End, x + xOff, extraPerGap, edges);   // shared pen walk
            for (int k = span.Start; k < span.End; k++)
            {
                System.Text.Rune ru = blk.Runes[k];
                if (!atlas.TryGet(ru.Value, out Glyph g)) continue;
                uint c = forceRgb ? rgb : blk.Cols[k];
                b.Glyph(g, edges[k - span.Start], baseY, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f, 1f);
            }
            baseY += lh;
        }
    }

    /// <summary>Emit the text-selection highlight for the npc block into the content batch (behind the glyphs).
    /// <paramref name="selA"/>/<paramref name="selB"/> are normalized rune indices; the rect for each line's slice
    /// is measured with the same <see cref="SelectableText.RowEdges"/> walk the glyphs use. <paramref name="top"/> is the block's
    /// content-relative top (matches the <see cref="EmitBlock"/> call).</summary>
    private static void EmitSelection(VertexBatch b, GlyphAtlas atlas, Block blk, float x, float top,
                                      float maxW, bool justify, int selA, int selB)
    {
        if (selB <= selA) return;
        float lh = atlas.LineHeight;
        TextAlign align = justify ? TextAlign.Justify : TextAlign.Left;
        int lastLine = blk.Lines.Count - 1;
        var edges = new List<float>();
        for (int li = 0; li < blk.Lines.Count; li++)
        {
            TextWrapper.LineSpan span = blk.Lines[li];
            int a = System.Math.Max(selA, span.Start), c = System.Math.Min(selB, span.End);
            if (c <= a) continue;
            RowAlign.Compute(align, atlas, blk.Runes, span, maxW, li == lastLine, out float xOff, out float extraPerGap);
            SelectableText.RowEdges(atlas, blk.Runes, span.Start, span.End, x + xOff, extraPerGap, edges);
            float y = top + li * lh;
            b.Rect(edges[a - span.Start], y, edges[c - span.Start], y + lh, SelCol.r, SelCol.g, SelCol.b, SelCol.a);
        }
    }

    private static void DrawPlain(VertexBatch b, GlyphAtlas atlas, string s, float x, float baseline, uint rgb)
        => DrawPlainClipped(b, atlas, s, x, baseline, rgb, float.MaxValue);

    /// <summary>Draw one line, its colour tokens applied over <paramref name="rgb"/>, stopping (with an ellipsis) once
    /// the pen would pass <paramref name="maxX"/>.</summary>
    private static void DrawPlainClipped(VertexBatch b, GlyphAtlas atlas, string s, float x, float baseline,
                                         uint rgb, float maxX)
    {
        var pen = new ColorTokens.Pen(stackalloc uint[ColorTokens.MaxDepth], rgb);
        float penX = x;
        int i = 0;
        while (i < s.Length)
        {
            int token = pen.Step(s, i);
            if (token > 0) { i += token; continue; }
            System.Text.Rune.DecodeFromUtf16(s.AsSpan(i), out System.Text.Rune ru, out int used);
            i += used;
            uint c = pen.Rgb;
            float r = ((c >> 16) & 0xFF) / 255f, g = ((c >> 8) & 0xFF) / 255f, bl = (c & 0xFF) / 255f;
            float adv = atlas.TryGet(ru.Value, out Glyph gl) ? gl.Advance : atlas.AdvanceOf(ru);
            if (penX + adv > maxX)
            {
                if (atlas.TryGet('.', out Glyph dot))
                    for (int d = 0; d < 2 && penX + dot.Advance <= maxX + dot.Advance * 2f; d++)
                    { b.Glyph(dot, penX, baseline, r, g, bl, 1f); penX += dot.Advance; }
                break;
            }
            if (gl.W > 0) b.Glyph(gl, penX, baseline, r, g, bl, 1f);
            penX += adv;
        }
    }


    // ---- helpers ------------------------------------------------------------------------------

    private static string Trunc(string s) => s.Length <= 60 ? s : s.Substring(0, 60) + "...";

    private static string ResolvePortrait(uint speakerId)
        => RustHost.DialogResolvePortrait(speakerId);

    /// <summary>Off-device proof: reply gating (from the MVP), the animation scalars -- window fade open/close,
    /// per-node content cross-fade restart, body-height ease + snap -- and the stock-panel handover over a
    /// hand-built <c>CGuiInGame</c>. Oracles: hand-written expectations, and for the handover the two
    /// <see cref="EngineLayout"/> rows the hook reads.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        RustDialogCallbacks cbs = MakeCallbacks();
        RustHost.DialogRegisterCallbacks(in cbs);
        var check = new Checker(log);

        // The handover: a reason string is what OnShowEntry turns into the stock-panel call.
        check.Expect(EngineLayout.GuiInGameToggledOff > 0 && EngineLayout.InGameGuiChatWindow > 0,
          "the two CGuiInGame rows the handover checks have values on this build");
        byte[] fake = new byte[System.Math.Max(EngineLayout.GuiInGameToggledOff, EngineLayout.InGameGuiChatWindow) + sizeof(long)];
        fixed (byte* fp = fake)
        {
            var gui = new CGuiInGame((IntPtr)fp);
            // Each signal is read against the SAME fake with that one word cleared: what this host lacks
            // anyway (a glyph sheet) must not stand in for the signal under test.
            gui.ChatWindow = (IntPtr)1;
            gui.ToggledOff = 1;
            string? hudOff = PaintBlocked((IntPtr)fp);
            gui.ToggledOff = 0;
            string? clear = PaintBlocked((IntPtr)fp);
            check.Expect(hudOff == clear, "HUD hidden (ToggledOff=1) keeps the node in CX's conversation window");
            gui.ChatWindow = IntPtr.Zero;
            string? noModule = PaintBlocked((IntPtr)fp);
            check.Expect(noModule != null && noModule != clear, "a null chat window alone sends the node to the stock panel");
        }
        check.Expect(PaintBlocked(IntPtr.Zero) != null, "a node arriving with no in-game GUI goes to the stock panel");
        check.Expect(ShouldDraw(inGame: true, inWorld: true, optionsOpen: false), "draws normally in-game with HUD visible");
        check.Expect(ShouldDraw(inGame: false, inWorld: true, optionsOpen: false), "still draws when HUD is hidden via H (inGame=false, inWorld=true)");
        check.Expect(!ShouldDraw(inGame: false, inWorld: false, optionsOpen: false), "hidden on main menu / loading screen");
        check.Expect(!ShouldDraw(inGame: false, inWorld: true, optionsOpen: true), "hidden while ESC/options panel is open");

        // Dialog suppresses hotkey chords while still allowing Action Camera to stay active; other modals block both.
        Window dlgWin = NewWindow();
        Window modalWin = new(0, 0, 0, 0) { Focusable = false };
        try
        {
            dlgWin.SuppressChords = true;
            check.Expect(dlgWin.AllowsActionCamera && UiHost.AnySuppressChords && !UiHost.AnyBlocksActionCamera,
                "dialog window suppresses chords without blocking action camera");
            modalWin.SuppressChords = true;
            check.Expect(UiHost.AnySuppressChords && UiHost.AnyBlocksActionCamera,
                "ordinary modal window blocks both chords and action camera");
        }
        finally
        {
            UiHost.Unregister(modalWin);
            UiHost.Unregister(dlgWin);
        }

        Reply[] end = MakeReplies(System.Array.Empty<string>(), System.Array.Empty<uint>(), 0);
        check.Expect(end.Length == 1 && end[0].Selectable && end[0].Text == EndDialogLabel && end[0].ServerIndex == 0xffffffff,
          "zero replies synthesizes a selectable [End Dialog]");
        Reply[] r = MakeReplies(new[] { "a", "b", "c" }, new uint[] { 10, 20, 30 }, 1);
        check.Expect(r[0].Selectable && r[1].Selectable && !r[2].Selectable, "trailing numOld=1 marks the last reply non-selectable");
        check.Expect(r[0].ServerIndex == 10 && r[2].ServerIndex == 30, "server indices map straight through");
        Reply[] allOld = MakeReplies(new[] { "x", "y" }, new uint[] { 1, 2 }, 2);
        check.Expect(!allOld[0].Selectable && !allOld[1].Selectable, "numOld==count leaves nothing selectable");

        // ---- animation scalars (save/restore all the anim statics; the knobs by plain value writes, never a set) ----
        bool sEn = DialogKnobs.Anim.V; int sIn = DialogKnobs.FadeIn.V, sOut = DialogKnobs.FadeOut.V; float sWt = _winAlphaTarget, sCt = _contentAlphaTarget;
        float sWa = _windowAlpha, sCa = _contentAlpha, sBh = _bodyH; long sClk = _animClockMs; bool sPr = _animPrimed;
        int sOg = _openGen, sCg = _contentGen, sLo = _lastOpenGen, sLc = _lastContentGen;
        string sMo = UiKnobs.MotionKnob.V;

        try
        {
            UiKnobs.MotionKnob.SetTransient(UiMotion.Full);
            DialogKnobs.Anim.V = true; DialogKnobs.FadeIn.V = 100; DialogKnobs.FadeOut.V = 100;
            // Open: window fades from 0, body eases from 0, content fades from 0.
            _winAlphaTarget = 1f; _contentAlphaTarget = 1f; _openGen = 1; _lastOpenGen = 0; _contentGen = 1; _lastContentGen = 0;
            _windowAlpha = 1f; _contentAlpha = 1f; _bodyH = 999f; _animPrimed = false;
            AdvanceAnim(1000, 300f);
            check.Expect(_windowAlpha == 0f && _bodyH == 0f && _contentAlpha == 0f, "open (gen bump) restarts window+content fade and body stretch from 0");
            AdvanceAnim(1050, 300f);
            check.Expect(_windowAlpha > 0.4f && _windowAlpha < 0.6f, "window fades in ~half over half the duration");
            check.Expect(_bodyH > 50f && _bodyH < 300f, "body eases toward its target (rising)");
            AdvanceAnim(1400, 300f);
            check.Expect(_windowAlpha == 1f && _contentAlpha == 1f, "window + content fade-in clamp at 1");

            // Mid-conversation reply pick: content fades OUT, window stays up (no window fade on a pick).
            _contentAlphaTarget = 0f;
            AdvanceAnim(1450, 120f);
            check.Expect(_contentAlpha < 1f && _contentAlpha > 0f, "picking a reply fades the content out");
            check.Expect(_windowAlpha == 1f, "picking a reply does NOT fade the window");

            // Next node while open (only content gen bumps): content restarts from 0 toward 1, body re-eases, window stays.
            _contentGen = 2; _contentAlphaTarget = 1f; _bodyH = 300f;
            AdvanceAnim(1500, 120f);
            check.Expect(_contentAlpha < 1f, "a new node restarts the content cross-fade from 0");
            check.Expect(_windowAlpha == 1f, "a new node does NOT restart the window fade");
            check.Expect(_bodyH < 300f && _bodyH > 120f, "body eases down toward the shorter node");

            // End of conversation: window fades out.
            _winAlphaTarget = 0f;
            AdvanceAnim(1560, 120f); AdvanceAnim(1760, 120f);
            check.Expect(_windowAlpha == 0f, "close fades the window out to 0");

            // Global ui.motion=off -> snaps even while dialog.anim is enabled.
            UiKnobs.MotionKnob.SetTransient(UiMotion.Off);
            _windowAlpha = 0.25f; _winAlphaTarget = 1f; _contentAlphaTarget = 1f; _bodyH = 10f; _contentAlpha = 0.2f;
            AdvanceAnim(1900, 220f);
            check.Expect(_windowAlpha == 1f && _bodyH == 220f && _contentAlpha == 1f, "ui.motion=off snaps dialog fades immediately");

            // Disabled -> snap.
            UiKnobs.MotionKnob.SetTransient(UiMotion.Full);
            DialogKnobs.Anim.V = false; _windowAlpha = 0.3f; _winAlphaTarget = 1f; _contentAlphaTarget = 1f; _bodyH = 10f; _contentAlpha = 0.2f;
            AdvanceAnim(2000, 250f);
            check.Expect(_windowAlpha == 1f && _bodyH == 250f && _contentAlpha == 1f, "animations disabled -> everything snaps to target");
        }
        finally
        {
            UiKnobs.MotionKnob.SetTransient(sMo);
            DialogKnobs.Anim.V = sEn; DialogKnobs.FadeIn.V = sIn; DialogKnobs.FadeOut.V = sOut; _winAlphaTarget = sWt; _contentAlphaTarget = sCt;
            _windowAlpha = sWa; _contentAlpha = sCa; _bodyH = sBh; _animClockMs = sClk; _animPrimed = sPr;
            _openGen = sOg; _contentGen = sCg; _lastOpenGen = sLo; _lastContentGen = sLc;
        }

        // ---- on-screen clamping + scale invariance: Rebuild derives the panel rect via Window.ClampAxis
        // so it stays fully on-screen for any user X/Y. (Text-selection geometry moved to SelectableText.SelfCheck
        // alongside the lifted capability.)
        {
            const float vpW = 1280f, vpH = 720f, pw = 400f, ph = 300f;
            check.Expect(Window.ClampAxis(-50f, pw, vpW) == 0f, "panel pins to the left edge when x < 0");
            check.Expect(Window.ClampAxis(5000f, pw, vpW) == vpW - pw, "panel pins to the right edge when x overflows");
            check.Expect(Window.ClampAxis(100f, pw, vpW) == 100f, "an already on-screen x is left untouched");
            check.Expect(Window.ClampAxis(-10f, vpH + 200f, vpH) == 0f, "a panel taller than the viewport pins to the top");
            check.Expect(Window.ClampAxis(600f, ph, vpH) == vpH - ph, "y overflowing the bottom pins to keep the panel on-screen");

            // Scale invariance: clamping is screen-space and must NOT read the UI scale, so the result is identical
            // whatever Metrics.Scale is. Compute at 1x and 2x and assert equality -- a future scale-dependent
            // regression in ClampAxis (or a caller folding scale into the bound) flips this and fails the check.
            // Restore the global BEFORE asserting, so a failed check.Expect() can never leak a 2x scale into the process.
            float savedScale = Metrics.Scale;
            Metrics.Scale = 1f; float clampAt1 = Window.ClampAxis(600f, pw, vpW);
            Metrics.Scale = 2f; float clampAt2 = Window.ClampAxis(600f, pw, vpW);
            Metrics.Scale = savedScale;
            check.Expect(clampAt1 == 600f && clampAt2 == 600f,
              $"on-screen clamping is screen space at any UI scale: an x of 600 with a 400-wide panel in 1280 "
              + $"is left alone (1x {clampAt1}, 2x {clampAt2})");
        }

        log.Info(check.Ok ? "DialogService.SelfCheck: passed" : "DialogService.SelfCheck: FAILED");
        EscapeSelfCheck(log);
        StoreSelfCheck(log);
        EscapeApprovedExamples(log);
        RebuildConcurrencySelfCheck(log);
    }
}
