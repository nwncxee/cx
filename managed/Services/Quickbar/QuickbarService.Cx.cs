using System;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Radial;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Quickbar;

/// <summary>The CX quickbar: a <see cref="Window"/> drawing the engine's 36 buttons in up to three rows, moved by its
/// grip, with its own key bindings (a chord consumer). What a button does stays the engine's (<see cref="QuickbarNative"/>).</summary>
public sealed unsafe partial class QuickbarService
{
    /// <summary>The CX bar's state, one lifetime: the session.</summary>
    private sealed class QuickbarBarState
    {
        public bool Armed, LayoutDirty = true, FacesMissing, Binding;
        public int Vw, Vh, AtlasEpoch = -1, Held;
        public float TextPx, AppliedScale = float.NaN;
        public string Typeface = FontRegistry.DefaultName;
        public GlyphAtlas? Text;
        public Window? Window;
        /// <summary>The bar's move, a framework frame over this state's layout; built where the window is. Null in a self-check's own state.</summary>
        public WindowFrame? Mover;
        public VertexBatch? Under, Over, TipBatch, DragBatch;
        /// <summary>CX's tooltip over the bar, the button it was fetched for (-1 none) and that button's content then.</summary>
        public readonly Tooltip Tip = new();
        public int TipButton = -1;
        /// <summary>The text fetched for <see cref="TipButton"/> ("" when that button has none).</summary>
        public string TipText = "";
        /// <summary>A left press on a filled slot (-1 none), where it landed, and whether it has moved far enough to be a drag.</summary>
        public int SlotFrom = -1;
        public float PressX, PressY;
        public bool SlotDrag, WasDown;
        public (byte Type, uint First, uint Second, int Param, long Spell, ulong CommandSig) TipSig;
        /// <summary>One stable key per engine button: <see cref="Tooltip"/> compares keys by reference.</summary>
        public readonly object[] TipKeys = NewKeys();
        public readonly QuickbarLayout Layout = new();
        public bool LooseMode;
        public int LooseCount = 1;
        public readonly QuickbarLayout[] Loose = { new(), new(), new() };
        public readonly WindowFrame?[] LooseMovers = new WindowFrame?[QuickbarLayout.Sets];
        public readonly int[] LooseOrder = { 0, 1, 2 };
        public WindowFrame? ActiveMover;
        public readonly QuickbarKeys Keys = new();
        public readonly ThemedSkin Skin = new(
            new SkinPart("slot", "gui_inv_bkgnd2", 4, 4, 4, 4),
            new SkinPart("grip", "nui_windowv", 3, 3, 3, 3));
        public readonly ThemedSkin TipSkin = new();
        /// <summary>Item currently hovered on the CX quickbar (for rich cards), and its slot screen rect.</summary>
        public uint HoveredItem = Inventory.InventoryModel.Invalid;
        public float HoverX, HoverY, HoverW, HoverH;
    }

    private static QuickbarBarState _cx = new();

    private static object[] NewKeys()
    {
        var k = new object[QuickbarNative.Buttons];
        for (int i = 0; i < k.Length; i++) k[i] = new object();
        return k;
    }

    /// <summary>Design px of the corner labels and counts, × the bar's scale.</summary>
    private const float LabelPx = 11f;
    private const string FaceOwner = "quickbar";
    /// <summary>GUI px of one cell of an engine drag icon.</summary>
    private const float DragCellPx = 32f;
    /// <summary>The engine's own ghosting alpha (<c>CGuiQuickButton::SetGhosting</c>).</summary>
    private const float GhostAlpha = 0.4f;
    /// <summary>Screen px a press moves before it is a slot drag rather than a click.</summary>
    private const float DragSlopPx = 5f;
    /// <summary>SDL_BUTTON_LMASK.</summary>
    private const uint SdlLeftMask = 1;  // not-an-offset: SDL key/event code
    /// <summary>The stock button outlines, the engine's own meanings: green for an equipped item, gold for a mode
    /// that is on.</summary>
    private const uint EquipLine = 0x5fd35f, ModeLine = 0xe8c060;  // not-an-offset: a colour
    /// <summary>The alpha of the wash over a hovered button.</summary>
    private const byte HoverAlpha = 0x26;  // not-an-offset: an alpha
    /// <summary>SDL keycodes the bind mode reads: Esc finishes, Backspace / Delete clear; the modifier keys alone bind nothing.</summary>
    private const int SdlkEscape = 27, SdlkBackspace = 8, SdlkDelete = 127;  // not-an-offset: SDL key/event code
    private const string BindHelp = "Hover a button and press a key to bind it  -  Backspace clears  -  Esc or a click elsewhere finishes";
    /// <summary>The bar's own skin parts, after <see cref="NativeChrome"/>'s common chrome.</summary>
    private const int KSlot = NativeChrome.Count, KGrip = KSlot + 1;
    /// <summary>The window art's nine-slice border, drawn 1:1: what a part inside the frame insets by.</summary>
    private const float FrameInset = 3f;

    /// <summary>The CX bar owns the quickbar: the master and <c>quickbar.replace</c> on, and its hooks armed. The stock bar
    /// moves off-screen and its keys stand down; the CX bar's keys work even while it is hidden.</summary>
    internal static bool CxActive => _cx.Armed && QuickbarKnobs.Cx;

    /// <summary>The CX bar is on screen: active, not hidden, in game.</summary>
    internal static bool CxShowing => CxActive && !QuickbarKnobs.Hidden.V && GameGate.InGame;

    internal static void Relayout() => _cx.LayoutDirty = true;

    internal static void Reanchor()
    {
        QuickbarKnobs.Placement.Reanchor(_cx.Layout.X, _cx.Layout.Y, _cx.Layout.W, _cx.Layout.H, _cx.Vw, _cx.Vh);
        Relayout();
    }

    internal static void ReanchorLoose(int k)
    {
        if ((uint)k >= (uint)QuickbarLayout.Sets) return;
        QuickbarLayout l = _cx.Loose[k];
        QuickbarKnobs.LoosePlacements[k].Reanchor(l.X, l.Y, l.W, l.H, _cx.Vw, _cx.Vh);
        Relayout();
    }

    /// <summary>True while the CX quickbar (or any loose row) is being dragged by its grip, so the alignment grid shows.</summary>
    internal static bool Placing
    {
        get
        {
            if (_cx.Mover?.Placing == true) return true;
            for (int k = 0; k < _cx.LooseMovers.Length; k++)
                if (_cx.LooseMovers[k]?.Placing == true) return true;
            return false;
        }
    }

    /// <summary>One slot is being dragged onto another: the engine hit-test gives the bar nothing meanwhile.</summary>
    internal static bool SlotDragging => _cx.SlotDrag;

    /// <summary>SDL point (<paramref name="px"/>, <paramref name="py"/>) is on the bar (or any visible loose row).</summary>
    internal static bool OverBar(float px, float py) => _cx.LooseMode ? HitLooseBar(px, py) >= 0 : _cx.Layout.Contains(px, py);

    private static QuickbarLayout PrimaryLayout() => _cx.LooseMode ? _cx.Loose[0] : _cx.Layout;

    private static QuickbarLayout SlotBarLayout(int button)
    {
        if (!_cx.LooseMode) return _cx.Layout;
        int set = button / QuickbarLayout.Slots;
        return _cx.Loose[set >= 0 && set < _cx.LooseCount ? set : 0];
    }

    private static void CancelMovers()
    {
        _cx.Mover?.Cancel();
        for (int k = 0; k < _cx.LooseMovers.Length; k++) _cx.LooseMovers[k]?.Cancel();
        _cx.ActiveMover = null;
    }

    internal static object SnapshotBarStateForCheck() => _cx;

    internal static void RestoreBarStateForCheck(object state) => _cx = (QuickbarBarState)state;

    internal static (QuickbarLayout Bar0, QuickbarLayout Bar1) SetTwoLooseBarsForCheck(
        float x0, float y0, float w0, float h0, float x1, float y1, float w1, float h1)
    {
        _cx = new QuickbarBarState { Armed = true, LooseMode = true, LooseCount = 2 };
        _cx.Loose[0].X = x0; _cx.Loose[0].Y = y0; _cx.Loose[0].W = w0; _cx.Loose[0].H = h0;
        _cx.Loose[1].X = x1; _cx.Loose[1].Y = y1; _cx.Loose[1].W = w1; _cx.Loose[1].H = h1;
        return (_cx.Loose[0], _cx.Loose[1]);
    }

    private static void FillLooseRust(Span<RustQuickbarLayoutState> dst)
    {
        for (int k = 0; k < QuickbarLayout.Sets; k++) dst[k] = _cx.Loose[k].ToRust();
    }

    private static int HitLooseBar(float px, float py)
    {
        Span<RustQuickbarLayoutState> bars = stackalloc RustQuickbarLayoutState[QuickbarLayout.Sets];
        FillLooseRust(bars);
        return RustHost.QuickbarLooseHitBar(bars, _cx.LooseOrder, _cx.LooseCount, px, py);
    }

    private static int SlotAtAnyBar(float px, float py, int held)
    {
        if (!_cx.LooseMode) return _cx.Layout.SlotAt(px, py, held);
        Span<RustQuickbarLayoutState> bars = stackalloc RustQuickbarLayoutState[QuickbarLayout.Sets];
        FillLooseRust(bars);
        return RustHost.QuickbarLooseSlotAt(bars, _cx.LooseOrder, _cx.LooseCount, px, py, held);
    }

    private static void RaiseLooseBar(int k)
        => RustHost.QuickbarLooseOrderRaise(_cx.LooseOrder[0], _cx.LooseOrder[1], _cx.LooseOrder[2], k,
                                            out _cx.LooseOrder[0], out _cx.LooseOrder[1], out _cx.LooseOrder[2]);

    /// <summary>The settings row's press: restore combined and loose quickbar placements to their defaults. Cold.</summary>
    internal static void ResetPositions()
    {
        QuickbarKnobs.Placement.Reset();
        for (int k = 0; k < QuickbarKnobs.LoosePlacements.Length; k++) QuickbarKnobs.LoosePlacements[k].Reset();
        CancelMovers();
        _cx.LooseOrder[0] = 0; _cx.LooseOrder[1] = 1; _cx.LooseOrder[2] = 2;
        _cx.LayoutDirty = true;
        UiSound.Play(UiSound.QuickErase);
    }

    /// <summary>Is <paramref name="w"/> the CX bar's window (a drop over it is the bar's, not "another CX window").</summary>
    internal static bool IsBar(Window w) => w == _cx.Window;

    /// <summary>The item currently hovered on the CX quickbar and its slot screen rect (for rich cards). Zero-alloc.</summary>
    internal static bool TryGetHoveredItem(out uint oid, out float x, out float y, out float w, out float h)
    {
        oid = Inventory.InventoryModel.Invalid; x = y = w = h = 0f;
        if (!CxShowing || _cx.HoveredItem == Inventory.InventoryModel.Invalid) return false;
        oid = _cx.HoveredItem; x = _cx.HoverX; y = _cx.HoverY; w = _cx.HoverW; h = _cx.HoverH;
        return true;
    }

    /// <summary>Re-parse the three key rows through SDL's key-name table; a refused chord is said once per change.</summary>
    internal static void KeysChanged()
    {
        int bad = 0;
        for (int set = 0; set < QuickbarLayout.Sets; set++) bad += _cx.Keys.Parse(set, QuickbarKnobs.Keys[set].V, KeyOf);
        if (bad > 0) Notice.Show(_log, $"quickbar: {bad} key(s) in the key rows are not SDL key names and stay unbound");
    }

    /// <summary>A key row's key: no mouse button, which the bar's chords never fire.</summary>
    private static int KeyOf(string name) => Math.Max(KeyNames.Code(name), 0);

    /// <summary>The CX quickbar's window, registered at the back of the UI host on creation; the self-checks build one
    /// of their own.</summary>
    internal static Window NewWindow()
    {
        var w = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            RaiseAboveNui = static () => QuickbarKnobs.AboveNui.V,
            CapturesPointer = true,
            DrawContent = DrawBar,
            DrawOver = DrawOverBar,
            OnMouseButton = BarButton,
            OnMouseMotion = BarMotion,
            OnKey = BindKey,
            OnEscape = BarEscape,
            OnFocusLost = BarFocusLost,
            HitTestOverride = (px, py) => CxShowing && OverBar(px, py),
        };
        UiHost.SendToBack(w);   // a HUD element: every other CX window, and what it drags, paints over it
        return w;
    }

    private static void InitCx(ExtenderLog log, HookService hooks)
    {
        if (!QuickbarNative.Attach(log, hooks)) return;
        RadialIcons.Init(log);
        KeysChanged();
        UiHost.AddChordConsumer(new Chords());
        _cx.Window = NewWindow();
        _cx.Mover = NewBarFrame(_cx.Layout, static (x, y) => QuickbarKnobs.Placement.SavePosition(x, y, _cx.Layout.W, _cx.Layout.H, _cx.Vw, _cx.Vh));
        for (int k = 0; k < QuickbarLayout.Sets; k++)
        {
            int bar = k;
            _cx.LooseMovers[k] = NewBarFrame(_cx.Loose[bar], (x, y) =>
                QuickbarKnobs.LoosePlacements[bar].SavePosition(x, y, _cx.Loose[bar].W, _cx.Loose[bar].H, _cx.Vw, _cx.Vh));
        }
        FrameRegistry.Global.Register(FramePhase.Start, 51, BuildModels, "Quickbar.models", log);
        _cx.Armed = true;
        SettingsShare.Applied += static _ => Relayout();
        RustHost.QuickbarSetCxArmed(true);
        log.Info($"QuickbarService: CX quickbar armed ({(QuickbarKnobs.Cx ? "drawing the quickbar" : "off -- quickbar.replace")})");
    }

    // ---- the engine hit-test's view ----

    /// <summary>The engine button under SDL point (<paramref name="x"/>, <paramref name="y"/>) when the CX bar is the topmost
    /// thing there, else -1: a NUI window, another CX window over the bar or an engine modal keeps the point.</summary>
    internal static int SlotAt(int x, int y) => OverBar(x, y) ? SlotAt(x, y, UiInputService.NuiCovers(x, y)) : -1;

    /// <summary><see cref="SlotAt(int, int)"/> where <paramref name="nuiCovers"/> says whether a NUI window covers the point.</summary>
    internal static int SlotAt(int x, int y, bool nuiCovers)
    {
        if (_cx.Binding || _cx.Window == null || _cx.Window.CoveredByNui(nuiCovers) || Native.ModalPanelUp()) return -1;
        if (!_cx.LooseMode)
        {
            QuickbarLayout l = _cx.Layout;
            if (!l.Contains(x, y)) return -1;
            if (l.GripAt(x, y) && !QuickbarNative.EngineDragging()) return -1;   // the grip's press is the bar's own, a drop on it a button's
            if (UiHost.HitTest(x, y) != _cx.Window) return -1;
            return l.SlotAt(x, y, _cx.Held);
        }
        int k = HitLooseBar(x, y);
        if (k < 0) return -1;
        QuickbarLayout bar = _cx.Loose[k];
        if (bar.GripAt(x, y) && !QuickbarNative.EngineDragging()) return -1;
        if (UiHost.HitTest(x, y) != _cx.Window) return -1;
        return bar.SlotAt(x, y, RustHost.QuickbarLooseBarSet(k, _cx.LooseCount, _cx.Held));
    }

    private static bool CxRect(out (float X, float Y, float W, float H) r)
    {
        QuickbarLayout l = PrimaryLayout();
        r = (l.X, l.Y, l.W, l.H);
        return CxShowing && l.W > 0f;
    }

    /// <summary>How many screen pixels the chat stands above the game's place for it, which is made for the game's lower
    /// quickbar: clear of CX's where that first stands, and with the input line level with the compass. 0 with the game's
    /// quickbar. Per frame: allocates nothing.</summary>
    internal static float ChatLift(float vw, float vh, float guiScale)
    {
        if (!CxShowing || vw <= 0f || vh <= 0f) return 0f;
        float top = vh;
        int loose = QuickbarKnobs.IsVertical || !_cx.LooseMode ? 0 : Math.Clamp(_cx.LooseCount, 1, QuickbarLayout.Sets);
        for (int k = 0; k < loose; k++) HomeTop(_cx.Loose[k], k, QuickbarKnobs.GapY.V, QuickbarKnobs.LoosePlacements[k], vw, vh, ref top);
        if (!QuickbarKnobs.IsVertical && !_cx.LooseMode) HomeTop(_cx.Layout, 0, 0f, QuickbarKnobs.Placement, vw, vh, ref top);
        return ChatLift(vw, vh, guiScale, top, CompassShows);
    }

    /// <summary>The lift over a quickbar whose top is at <paramref name="top"/>. The game's chat window and its compass end at
    /// the same height, over its input line; CX's line is not under the compass but beside it, so it ends there too.</summary>
    internal static float ChatLift(float vw, float vh, float guiScale, float top, bool compass)
    {
        float foot = RustHost.ChatStockStrip(vw, vh, guiScale).Bottom;
        if (compass) top = Math.Min(top, RustHost.ChatStockWindow(vw, vh, guiScale, ChatPane.Whole, 0f).Bottom);
        return Math.Max(0f, foot - top);
    }

    private static void HomeTop(QuickbarLayout l, int bar, float gap, WindowPlacement place, float vw, float vh, ref float top)
    {
        if (place.IsPlaced || l.W <= 0f) return;
        RustHost.QuickbarLooseDefaultPos(bar, false, vw, vh, l.W, l.H, gap, l.S, out _, out float y);
        top = Math.Min(top, y);
    }

    private static void WriteCxSnapRects(ref SnapRectSink sink)
    {
        if (!CxShowing) return;
        if (!_cx.LooseMode)
        {
            QuickbarLayout l = _cx.Layout;
            if (l.W > 0f && !ReferenceEquals(l, sink.Exclude)) sink.Add(l.X, l.Y, l.W, l.H);
            return;
        }
        int count = Math.Clamp(_cx.LooseCount, 1, QuickbarLayout.Sets);
        for (int k = 0; k < count; k++)
        {
            QuickbarLayout l = _cx.Loose[k];
            if (l.W > 0f && !ReferenceEquals(l, sink.Exclude)) sink.Add(l.X, l.Y, l.W, l.H);
        }
    }

    // ---- input ----

    /// <summary>The grip's left press starts a move: the hit-test leaves the grip to the engine's own answer (nothing), so
    /// the press reaches here. In bind mode every press on the bar is eaten and one anywhere else finishes it.</summary>
    private static bool BarButton(bool down, int button, int x, int y)
    {
        if (_cx.Binding)
        {
            if (!down) return OverBar(x, y);
            if (OverBar(x, y) && UiHost.HitTest(x, y) == _cx.Window) return true;
            StopBinding();
            return false;
        }
        if (!down)
        {
            bool released = _cx.ActiveMover?.Release() ?? false;
            _cx.ActiveMover = null;
            return released;
        }
        if (!CxShowing || button != 1 || UiHost.HitTest(x, y) != _cx.Window) return false;
        if (!_cx.LooseMode)
        {
            if (!_cx.Layout.GripAt(x, y)) return false;
            _cx.ActiveMover = _cx.Mover;
            return _cx.Mover?.Press(x, y) ?? false;
        }
        int k = HitLooseBar(x, y);
        if (k < 0 || !_cx.Loose[k].GripAt(x, y)) return false;
        RaiseLooseBar(k);
        _cx.ActiveMover = _cx.LooseMovers[k];
        return _cx.ActiveMover?.Press(x, y) ?? false;
    }

    /// <summary>The CX bar's move, on the framework's <see cref="WindowFrame"/> over the layout's rect (the bar's own window stays
    /// zero-sized and hit-tested by the layout). The grip's hit test stays the owner's; from a press on it the bar follows the
    /// pointer at once, snapped to the grid, the screen edges and the other windows, and kept on screen, and the release saves
    /// where it landed.</summary>
    internal static WindowFrame NewBarFrame(QuickbarLayout l, Action<float, float> save) => new(
        () => (l.X, l.Y, l.W, l.H),
        (x, y, _, _) => { l.X = x; l.Y = y; })
    {
        MoveAnywhere = true,
        SnapExclude = l,
        OnPlaced = _ => save(l.X, l.Y),
    };

    private static bool BarMotion(int x, int y) => _cx.ActiveMover?.Motion(x, y) ?? false;

    /// <summary>The game lost focus: a drag in flight would never see its release, so drop it (the bar stays where the
    /// last motion put it). The bind mode stays on: Esc or a press elsewhere ends it.</summary>
    private static void BarFocusLost() => CancelMovers();

    /// <summary>Esc ends the bind mode, as the keyboard owner and as a selective window alike; with no bind mode it is not the bar's.</summary>
    private static bool BarEscape()
    {
        if (!_cx.Binding) return false;
        StopBinding();
        return true;
    }

    // ---- bind mode ----

    /// <summary>The settings row's press: close the panel and bind on the bar, every set shown. Cold.</summary>
    internal static void StartBinding()
    {
        if (!CxShowing || _cx.Window == null) { Notice.Show(_log, "quickbar: turn on \"Use the CX quickbar\" and be in game to bind its keys"); return; }
        KnobPanelService.Close();
        _cx.Binding = true; _cx.LayoutDirty = true;
        UiSound.PlayButton();
        UiHost.RequestKeyboard(_cx.Window, true);
    }

    private static void StopBinding()
    {
        if (!_cx.Binding) return;
        _cx.Binding = false; _cx.LayoutDirty = true;
        UiSound.PlayClose();
        if (_cx.Window != null) UiHost.RequestKeyboard(_cx.Window, false);
    }

    /// <summary>The bind mode's keys, as the keyboard owner: bind the hovered button to the chord, write its set's row.</summary>
    private static bool BindKey(uint key, int sdlMods)
    {
        if (!_cx.Binding) return false;
        if (key == SdlkEscape) return BarEscape();
        if (KeyNames.IsModifier(key)) return true;
        int mx = -1, my = -1;
        if (EngineFn.SdlGetMouseState != null) EngineFn.SdlGetMouseState(&mx, &my);
        int b = SlotAtAnyBar(mx, my, 0);
        if (b < 0) return true;
        if (key == SdlkBackspace || key == SdlkDelete)
        {
            _cx.Keys.Clear(b);
            UiSound.Play(UiSound.QuickErase);
        }
        else
        {
            string name = KeyNames.Name((int)key);
            if (name.Length == 0) return true;
            _cx.Keys.Bind(b, (int)key, ModsOf(sdlMods), name);
            UiSound.Play(UiSound.QuickAdd);
        }
        // Every row first: a row's write re-parses all three from their knobs, so the later rows must already hold the edit.
        string[] rows = new string[QuickbarLayout.Sets];
        for (int set = 0; set < rows.Length; set++) rows[set] = _cx.Keys.Row(set);
        for (int set = 0; set < rows.Length; set++)
            if (!QuickbarKnobs.Keys[set].Enforced) QuickbarKnobs.Keys[set].Set(rows[set]);
        return true;
    }

    private static int ModsOf(int sdlMods) => ((sdlMods & SdlKeymod.Ctrl) != 0 ? QuickbarKeys.Ctrl : 0) | ((sdlMods & SdlKeymod.Shift) != 0 ? QuickbarKeys.Shift : 0)
                                            | ((sdlMods & SdlKeymod.LAlt) != 0 ? QuickbarKeys.Alt : 0);

    /// <summary>The settings row's press: every set back to the game's F1..F12. Cold.</summary>
    internal static void ResetKeys()
    {
        for (int set = 0; set < QuickbarLayout.Sets; set++) QuickbarKnobs.Keys[set].Set(QuickbarKnobs.DefaultKeys[set]);
        UiSound.Play(UiSound.QuickErase);
    }

    /// <summary>The bar's keys as a tier-2 chord consumer: the framework has already withheld a typing, modal or unfocused
    /// key and an auto-repeat; this matches the exact chord and presses the engine button.</summary>
    private sealed class Chords : IChordConsumer
    {
        public int Priority => 1;
        public bool WantsKey(int key) => CxActive && GameGate.InGame && _cx.Keys.Wants(key);

        public void Fire(uint key, int sdlMods)
        {
            if (!CxActive || !GameGate.InGame) return;
            int b = _cx.Keys.Match((int)key, ModsOf(sdlMods));
            if (b >= 0) QuickbarNative.Press(b);
        }

        public void FireMouse(int button, int sdlMods) { }
    }

    // ---- the frame ----

    /// <summary>Before the window roll-call: every item button's PLT icon gets its engine model, as the inventory's do.</summary>
    private static void BuildModels()
    {
        if (!CxShowing) return;
        IntPtr panel = QuickbarNative.Panel();
        for (int b = 0; b < QuickbarNative.Buttons; b++)
        {
            QuickSlot q = QuickbarNative.Read(panel, b);
            if (q.Type == QuickbarNative.TypeItem)
            {
                RadialIcons.BuildModel(q.Item);
                if (QuickbarNative.HasItem(q.Item2)) RadialIcons.BuildModel(q.Item2);
            }
        }
    }

    /// <summary>The held modifier's set as the stock bar picks it (<c>UpdateQuickBarAppearance</c>): Shift, else Ctrl, else plain.</summary>
    private static int HeldSet()
    {
        int m = EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;
        return (m & SdlKeymod.Shift) != 0 ? 1 : (m & SdlKeymod.Ctrl) != 0 ? 2 : 0;
    }

    private static void DrawBar()
    {
        if (!CxShowing) { CancelMovers(); _cx.SlotDrag = false; _cx.SlotFrom = -1; _cx.Tip.Cut(); _cx.TipButton = -1; _cx.HoveredItem = Inventory.InventoryModel.Invalid; if (_cx.Binding) StopBinding(); return; }
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw != _cx.Vw || vh != _cx.Vh || _cx.LayoutDirty || Metrics.Scale != _cx.AppliedScale) LayoutBar(vw, vh);
        if (!Faces()) return;
        _cx.Held = HeldSet();

        GlyphAtlas text = _cx.Text!;
        Skin? skin = _cx.Skin.Begin(_log, "");
        VertexBatch under = _cx.Under ??= new VertexBatch(text.SolidU, text.SolidV), over = _cx.Over ??= new VertexBatch(text.SolidU, text.SolidV);

        int mx = -1, my = -1;
        uint mouse = EngineFn.SdlGetMouseState != null ? EngineFn.SdlGetMouseState(&mx, &my) : 0;
        int hover = _cx.Binding ? SlotAtAnyBar(mx, my, _cx.Held) : SlotAt(mx, my);
        TrackSlotDrag(mx, my, (mouse & SdlLeftMask) != 0, hover);
        IntPtr panel = QuickbarNative.Panel();
        float hx0 = 0f, hy0 = 0f, hx1 = 0f, hy1 = 0f;

        if (!_cx.LooseMode)
            DrawSingleBar(_cx.Layout, _cx.Held, panel, text, skin, under, over, hover, ref hx0, ref hy0, ref hx1, ref hy1);
        else
        {
            for (int oi = 0; oi < QuickbarLayout.Sets; oi++)
            {
                int k = _cx.LooseOrder[oi];
                if (k < 0 || k >= _cx.LooseCount) continue;
                int set = RustHost.QuickbarLooseBarSet(k, _cx.LooseCount, _cx.Held);
                DrawSingleBar(_cx.Loose[k], set, panel, text, skin, under, over, hover, ref hx0, ref hy0, ref hx1, ref hy1);
            }
        }

        if (_cx.Binding)
        {
            over.Reset(text.SolidU, text.SolidV);
            over.Outline = TextStyle.HaloOf(QuickbarKnobs.Text.Outline.V, _cx.TextPx);
            DrawBindBanner(over, text);
            TextRig.DrawBatch(over.AsSpan(), over.VertexCount);
        }
        HoverTip(hover, panel, hx0, hy0, hx1, hy1);
        DrawEngineDrag(mx, my);
    }

    private static void DrawSingleBar(QuickbarLayout l, int heldOrSet, IntPtr panel, GlyphAtlas text, Skin? skin,
                                      VertexBatch under, VertexBatch over, int hover,
                                      ref float hx0, ref float hy0, ref float hx1, ref float hy1)
    {
        skin?.ClearBatches();
        under.Reset(text.SolidU, text.SolidV); over.Reset(text.SolidU, text.SolidV);
        under.Outline = over.Outline = TextStyle.HaloOf(QuickbarKnobs.Text.Outline.V, _cx.TextPx);

        float s = l.S;
        float bgAlpha = QuickbarKnobs.Opacity.V;
        uint bgTint = NativeChrome.White(bgAlpha);
        DropShadow(under, l.X, l.Y, l.X + l.W, l.Y + l.H, bgAlpha);
        if (skin != null) skin.Draw(NativeChrome.Frame, l.X, l.Y, l.X + l.W, l.Y + l.H, bgTint);
        else
        {
            Fill(under, l.X, l.Y, l.X + l.W, l.Y + l.H, PanelBg, bgAlpha);
            OutlineRgba(under, l.X, l.Y, l.X + l.W, l.Y + l.H, Theme.Rgba(Role.Border));
            Bevel(under, l.X, l.Y, l.X + l.W, l.Y + l.H, raised: true, bgAlpha);
        }
        if (l.Grip > 0f)
        {
            if (l.Vertical)
            {
                float gy1 = l.Y + (QuickbarLayout.PadPx + l.Grip) * s, gcy = (l.Y + gy1) / 2f;
                skin?.Draw(KGrip, l.X + FrameInset, l.Y + FrameInset, l.X + l.W - FrameInset, gy1 - 1f * s, bgTint);
                for (float gx = l.X + l.W / 2f - 6f * s; gx <= l.X + l.W / 2f + 6f * s; gx += 4f * s)
                    Fill(over, gx, gcy - s, gx + 2f * s, gcy + s, Tx2);
            }
            else
            {
                float gx1 = l.X + (QuickbarLayout.PadPx + l.Grip) * s, gcx = (l.X + gx1) / 2f;
                skin?.Draw(KGrip, l.X + FrameInset, l.Y + FrameInset, gx1 - 1f * s, l.Y + l.H - FrameInset, bgTint);
                for (float gy = l.Y + l.H / 2f - 6f * s; gy <= l.Y + l.H / 2f + 6f * s; gy += 4f * s)
                    Fill(over, gcx - s, gy, gcx + s, gy + 2f * s, Tx2);
            }
        }

        uint labelCol = Tx2, countCol = Hi;
        for (int i = 0; i < l.Count; i++)
        {
            int b = l.ButtonOf(i, heldOrSet);
            l.SlotRect(i, out float x0, out float y0, out float x1, out float y1);
            if (skin != null) skin.Draw(KSlot, x0, y0, x1, y1, bgTint);
            else
            {
                Fill(under, x0, y0, x1, y1, ListBg, bgAlpha);
                OutlineRgba(under, x0, y0, x1, y1, Theme.Rgba(Role.Frame));
                Bevel(under, x0, y0, x1, y1, raised: false, bgAlpha);
            }
            QuickSlot q = QuickbarNative.Read(panel, b);
            float labelClipX = x1 - 1f * s;
            if (q.Type != 0)
            {
                if (q.Outline != QuickbarNative.OutlineNone)
                {
                    uint c = q.Outline == QuickbarNative.OutlineEquip ? EquipLine : ModeLine;
                    Outline(over, x0, y0, x1, y1, c); Outline(over, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, c);
                }
                string metaBadge = SpellMetaBadge(q);
                if (metaBadge.Length > 0)
                {
                    float mw = UiText.Measure(text, metaBadge) + 3f * s;
                    float mh = text.LineHeight + 1f * s;
                    float mx0 = Math.Max(x0 + 1f, x1 - 1f - mw);
                    float my1 = Math.Min(y1 - 1f, y0 + 1f + mh);
                    float alpha = q.Disabled ? GhostAlpha : 1f;
                    Fill(over, mx0, y0 + 1f, x1 - 1f, my1, PanelBg, 0.82f * alpha);
                    UiText.Draw(over, text, metaBadge, mx0 + 1.5f * s, y0 + 1f * s + text.Ascent, Accent2, x1 - 1f, alpha);
                    labelClipX = Math.Min(labelClipX, mx0 - 1f * s);
                }
                if (q.Count.Length > 0)
                {
                    float w = UiText.Measure(text, q.Count);
                    float countAlpha = q.Disabled || (_cx.SlotDrag && b == _cx.SlotFrom) ? GhostAlpha : 1f;
                    UiText.Draw(over, text, q.Count, Math.Max(x0 + 2f * s, x1 - 3f * s - w), y1 - 3f * s - text.LineHeight + text.Ascent, countCol, x1, countAlpha);
                }
            }
            if (QuickbarKnobs.Labels.V || _cx.Binding)
            {
                string label = _cx.Keys.Label(b);
                if (label.Length > 0 && labelClipX > x0 + 2f * s) UiText.Draw(over, text, label, x0 + 2f * s, y0 + 1f * s + text.Ascent, _cx.Binding ? Hi : labelCol, labelClipX);
            }
            if (b == hover) { FillRgba(over, x0, y0, x1, y1, Theme.Rgba(Role.Hi, HoverAlpha)); hx0 = x0; hy0 = y0; hx1 = x1; hy1 = y1; }
            if (_cx.Binding && b == hover) { Outline(over, x0, y0, x1, y1, Accent2); Outline(over, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, Accent2); }
        }

        skin?.Flush();
        TextRig.DrawBatch(under.AsSpan(), under.VertexCount);
        for (int i = 0; i < l.Count; i++)
        {
            int b = l.ButtonOf(i, heldOrSet);
            QuickSlot q = QuickbarNative.Read(panel, b);
            if (q.Type == 0) continue;
            l.SlotRect(i, out float x0, out float y0, out float x1, out float y1);
            float alpha = q.Disabled || (_cx.SlotDrag && b == _cx.SlotFrom) ? GhostAlpha : 1f, inset = 2f * s;
            if (q.Type == QuickbarNative.TypeItem) DrawItemSlot(q, x0 + inset, y0 + inset, x1 - inset, y1 - inset, alpha);
            else DrawSquareIcon(q.Icon, x0 + inset, y0 + inset, x1 - inset, y1 - inset, alpha);
        }
        TextRig.DrawBatch(over.AsSpan(), over.VertexCount);
    }

    /// <summary>Point the tooltip at the hovered button; its text is fetched from the engine only when the button or its
    /// content changes. Nothing shows while binding, moving the bar or dragging, or when a rich card covers an item slot.</summary>
    private static void HoverTip(int hover, IntPtr panel, float x0, float y0, float x1, float y1)
    {
        _cx.HoveredItem = Inventory.InventoryModel.Invalid;
        QuickSlot q = hover < 0 ? default : QuickbarNative.Read(panel, hover);
        if (q.Type == 0 || _cx.Binding || Placing || _cx.SlotDrag || QuickbarNative.EngineDragging()) { _cx.TipButton = -1; _cx.Tip.Leave(); return; }
        if (q.Type == QuickbarNative.TypeItem && QuickbarNative.HasItem(q.Item))
        {
            _cx.HoveredItem = q.Item;
            _cx.HoverX = x0; _cx.HoverY = y0; _cx.HoverW = x1 - x0; _cx.HoverH = y1 - y0;
            if (Cards.CardService.CoversItem(q.Item)) { _cx.Tip.Cut(); return; }
        }
        (byte Type, uint First, uint Second, int Param, long Spell, ulong CommandSig) sig = TipSignature(q);
        if (hover != _cx.TipButton || sig != _cx.TipSig)
        {
            _cx.TipButton = hover; _cx.TipSig = sig;
            _cx.TipText = QuickbarNative.TipText(hover);
        }
        if (_cx.TipText.Length == 0) _cx.Tip.Leave();
        else _cx.Tip.Hover(_cx.TipKeys[hover], _cx.TipText, x0, y0, y1);
    }

    /// <summary>A left press on a filled slot that moves <see cref="DragSlopPx"/> becomes a slot drag; its release on another
    /// slot swaps the two (the engine's setters, then one update each to the server). Polled per frame from SDL's own state.</summary>
    private static void TrackSlotDrag(int mx, int my, bool down, int hover)
    {
        if (!down)
        {
            if (_cx.SlotDrag)
            {
                int to = OverBar(mx, my) && UiHost.HitTest(mx, my) == _cx.Window ? SlotAtAnyBar(mx, my, _cx.Held) : -1;
                if (to >= 0 && to != _cx.SlotFrom)
                {
                    if (QuickbarNative.Swap(_cx.SlotFrom, to, _log)) UiSound.Play(UiSound.QuickAdd);
                    else { UiSound.PlayError(); Notice.Show(_log, "quickbar: DM buttons cannot be moved by dragging"); }
                }
                _cx.TipButton = -1;
            }
            _cx.SlotDrag = _cx.WasDown = false; _cx.SlotFrom = -1;
            return;
        }
        if (!_cx.WasDown)
        {
            _cx.WasDown = true;
            if (hover >= 0 && !_cx.Binding && !QuickbarKnobs.LockSlots.V && QuickbarNative.SwapReady && QuickbarNative.TypeOf(hover) != 0)
            { _cx.SlotFrom = hover; _cx.PressX = mx; _cx.PressY = my; }
            return;
        }
        if (_cx.SlotFrom >= 0 && !_cx.SlotDrag && Math.Abs(mx - _cx.PressX) + Math.Abs(my - _cx.PressY) > DragSlopPx) { _cx.SlotDrag = true; _cx.Tip.Cut(); }
    }

    /// <summary>Over every CX window: the dragged slot's icon at the pointer, and the tooltip. The bar sits under them all; these must not.</summary>
    private static void DrawOverBar()
    {
        if (!CxShowing) return;
        if (_cx.SlotDrag) DrawSlotDrag();
        if (_cx.HoveredItem != Inventory.InventoryModel.Invalid && Cards.CardService.CoversItem(_cx.HoveredItem)) { _cx.Tip.Cut(); return; }
        GlyphAtlas? text = _cx.Text;
        if (text == null || _cx.Tip.Alpha <= 0f) return;
        Skin? skin = _cx.TipSkin.Begin(_log, "");
        VertexBatch b = _cx.TipBatch ??= new VertexBatch(text.SolidU, text.SolidV);
        b.Reset(text.SolidU, text.SolidV);
        _cx.Tip.Draw(b, text, text.Ascent, C(PanelBg, 0xe6 / 255f), Hi, _cx.Vw, _cx.Vh, skin,
                     maxW: MathF.Max(Tooltip.MaxW, 300f * Metrics.Scale), centered: true);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void DrawSlotDrag()
    {
        int mx = -1, my = -1;
        if (EngineFn.SdlGetMouseState != null) EngineFn.SdlGetMouseState(&mx, &my);
        QuickSlot q = QuickbarNative.Read(QuickbarNative.Panel(), _cx.SlotFrom);
        if (q.Type == 0) return;
        QuickbarLayout pl = SlotBarLayout(_cx.SlotFrom);
        float halfW = pl.CellW / 2f, halfH = pl.Cell / 2f;
        if (q.Type == QuickbarNative.TypeItem) DrawItemSlot(q, mx - halfW, my - halfH, mx + halfW, my + halfH, 1f);
        else if (q.Icon.Length > 0) DrawSquareIcon(q.Icon, mx - halfW, my - halfH, mx + halfW, my + halfH, 1f);
        else DrawTextSlotDrag(q, mx - halfW, my - halfH, mx + halfW, my + halfH);
    }

    private static void DrawTextSlotDrag(in QuickSlot q, float x0, float y0, float x1, float y1)
    {
        GlyphAtlas? text = _cx.Text;
        if (text == null) return;
        VertexBatch b = _cx.DragBatch ??= new VertexBatch(text.SolidU, text.SolidV);
        b.Reset(text.SolidU, text.SolidV);
        b.Outline = TextStyle.HaloOf(QuickbarKnobs.Text.Outline.V, _cx.TextPx);
        Fill(b, x0, y0, x1, y1, ListBg, 0.88f);
        Outline(b, x0, y0, x1, y1, Accent2);
        if (q.Count.Length > 0)
        {
            float pad = 2f * SlotBarLayout(_cx.SlotFrom).S;
            float w = UiText.Measure(text, q.Count);
            float tx = Math.Max(x0 + pad, (x0 + x1 - w) / 2f);
            float ty = (y0 + y1 - text.LineHeight) / 2f + text.Ascent;
            UiText.Draw(b, text, q.Count, tx, ty, Hi, x1 - pad);
        }
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>The engine's dragged icon again, over the bar: the engine draws it in its GUI scene, under every CX window.
    /// The same rect: 32 GUI px a cell, centred on the pointer (the <c>gui_icon_NxNl</c> quads about the mouse model).</summary>
    private static void DrawEngineDrag(int mx, int my)
    {
        if (!QuickbarNative.EngineDrag(out IntPtr icon) || icon == IntPtr.Zero) return;
        var gi = new CGuiIcon(icon);
        int cw = Math.Max(1, gi.Cols), ch = Math.Max(1, gi.Rows);
        float w = DragCellPx * cw * Metrics.GameUiScale, h = DragCellPx * ch * Metrics.GameUiScale;
        float x0 = mx - w / 2f, y0 = my - h / 2f, x1 = mx + w / 2f, y1 = my + h / 2f;
        if (!_cx.LooseMode)
        {
            QuickbarLayout l = _cx.Layout;
            if (x1 < l.X || x0 > l.X + l.W || y1 < l.Y || y0 > l.Y + l.H) return;
        }
        else
        {
            Span<RustQuickbarLayoutState> bars = stackalloc RustQuickbarLayoutState[QuickbarLayout.Sets];
            FillLooseRust(bars);
            if (!RustHost.QuickbarLooseOverlapsRect(bars, _cx.LooseCount, x0, y0, x1, y1)) return;
        }
        RadialIcons.DrawGuiIcon(icon, x0, y0, w, h, 1f, cw, ch);
    }


    private static void FillRgba(VertexBatch b, float x0, float y0, float x1, float y1, uint rgba) => Fill(b, x0, y0, x1, y1, rgba >> 8, (rgba & 0xFF) / 255f);
    private static void OutlineRgba(VertexBatch b, float x0, float y0, float x1, float y1, uint rgba) => Outline(b, x0, y0, x1, y1, rgba >> 8, (rgba & 0xFF) / 255f);

    /// <summary>The bind mode's one-line help, above the bar (or union of visible loose bars; below when at the top).</summary>
    private static void DrawBindBanner(VertexBatch b, GlyphAtlas text)
    {
        float s = PrimaryLayout().S, w = UiText.Measure(text, BindHelp), pad = 4f * s;
        float bw = w + 2f * pad, bh = text.LineHeight + 2f * pad, gap = 2f * s;
        float ax, ay, aw, ah;
        if (!_cx.LooseMode)
        {
            QuickbarLayout l = _cx.Layout;
            ax = l.X; ay = l.Y; aw = l.W; ah = l.H;
        }
        else
        {
            float ux0 = float.PositiveInfinity, uy0 = float.PositiveInfinity;
            float ux1 = float.NegativeInfinity, uy1 = float.NegativeInfinity;
            for (int k = 0; k < _cx.LooseCount; k++)
            {
                QuickbarLayout bar = _cx.Loose[k];
                if (bar.X < ux0) ux0 = bar.X;
                if (bar.Y < uy0) uy0 = bar.Y;
                if (bar.X + bar.W > ux1) ux1 = bar.X + bar.W;
                if (bar.Y + bar.H > uy1) uy1 = bar.Y + bar.H;
            }
            float uh = uy1 - uy0;
            if (uy0 - bh - gap < 0f && _cx.Vh > 0 && uy0 + uh + gap + bh > _cx.Vh)
            {
                QuickbarLayout p = _cx.Loose[0];
                ax = p.X; ay = p.Y; aw = p.W; ah = p.H;
            }
            else
            {
                ax = ux0; ay = uy0; aw = ux1 - ux0; ah = uh;
            }
        }
        RustHost.QuickbarBindBannerPos(ax, ay, aw, ah, bw, bh, gap, _cx.Vw, _cx.Vh, out float x0, out float y0);
        Fill(b, x0, y0, x0 + bw, y0 + bh, PanelBg, 0.95f);
        Outline(b, x0, y0, x0 + bw, y0 + bh, Accent2);
        UiText.Draw(b, text, BindHelp, x0 + pad, y0 + pad + text.Ascent, Hi, x0 + w + pad + 1f);
    }

    /// <summary>Content signature of a quickbar slot for tooltip cache invalidation.</summary>
    internal static (byte Type, uint First, uint Second, int Param, long Spell, ulong CommandSig) TipSignature(in QuickSlot q) =>
        (q.Type, q.Item, q.Item2, q.Param, q.Spell, q.CommandSig);

    /// <summary>Single-letter metamagic corner badge (E/X/M/Q/S/T) for a spell quickbar slot, or empty when none.</summary>
    internal static string SpellMetaBadge(in QuickSlot q)
    {
        if (q.Type != QuickbarNative.TypeSpell || q.Spell == 0) return "";
        RustHost.SpellUnpackId(q.Spell, out _, out _, out _, out byte meta, out _);
        return Spellbook.MetaMagicDef.ShortLetter(meta);
    }

    /// <summary>Vertical draw bands for a paired item slot: an unrotated offhand (shields, daggers) fits the centred 2:1
    /// band matching vanilla's quickbar proportions over the mainhand, while two horizontally rotated weapons split slightly
    /// so the upper blade does not obscure the lower one.</summary>
    internal static void DualSlotBands(float y0, float y1, float bw, bool rot1, bool rot2,
                                       out float a0, out float a1, out float b0, out float b1)
        => RustHost.QuickbarDualSlotBands(y0, y1, bw, rot1, rot2, out a0, out a1, out b0, out b1);

    private static void DrawSquareIcon(string icon, float x0, float y0, float x1, float y1, float alpha)
    {
        float side = Math.Min(x1 - x0, y1 - y0);
        TextRig.DrawIcon(icon, (x0 + x1 - side) / 2f, (y0 + y1 - side) / 2f, side, side, alpha);
    }

    private static void DrawItemSlot(in QuickSlot q, float x0, float y0, float x1, float y1, float alpha)
    {
        bool rot1 = RadialIcons.CanRotate((IntPtr)q.Item);
        if (!QuickbarNative.HasItem(q.Item2))
        {
            if (!string.IsNullOrEmpty(q.Icon)) DrawSquareIcon(q.Icon, x0, y0, x1, y1, alpha);
            DrawItem(q.Item, x0, y0, x1, y1, alpha, rot1);
            return;
        }
        bool rot2 = RadialIcons.CanRotate((IntPtr)q.Item2);
        DualSlotBands(y0, y1, x1 - x0, rot1, rot2, out float a0, out float a1, out float b0, out float b1);
        DrawItem(q.Item, x0, a0, x1, a1, alpha, rot1);
        DrawItem(q.Item2, x0, b0, x1, b1, alpha, rot2);
    }

    /// <summary>An item's icon fitted into the cell, cropped to its inventory cells and rotated 90 deg CW when its base item asks.</summary>
    private static void DrawItem(uint oid, float x0, float y0, float x1, float y1, float alpha, bool rotate)
    {
        QuickbarNative.ItemCells(oid, out int cw, out int ch);
        int dw = rotate ? ch : cw, dh = rotate ? cw : ch;
        float bw = x1 - x0, bh = y1 - y0;
        float scale = Math.Min(bw / dw, bh / dh), w = dw * scale, h = dh * scale;
        RadialIcons.Draw((IntPtr)oid, (x0 + x1 - w) / 2f, (y0 + y1 - h) / 2f, w, h, alpha, cw, ch, rotate: rotate);
    }

    /// <summary>The bar's face at its scale, re-fetched when the atlas re-baked; falls back to the UI atlas when unbaked.</summary>
    private static bool Faces()
    {
        if (_cx.Text != null && _cx.AtlasEpoch == TextRig.AtlasEpoch) return true;
        _cx.AtlasEpoch = TextRig.AtlasEpoch;
        _cx.Text = TextRig.BakedFace(_cx.Typeface, _cx.TextPx) ?? TextRig.Atlas;
        if (_cx.Text != null) return true;
        if (!_cx.FacesMissing) { _cx.FacesMissing = true; Notice.Show(_log, $"quickbar: the {_cx.TextPx} px face is not baked -- the CX quickbar cannot draw"); }
        return false;
    }

    /// <summary>Size the bar (or each loose row), place it (bottom centre until first moved, clamped on screen) and bake its face. Cold.</summary>
    private static void LayoutBar(int vw, int vh)
    {
        _cx.Vw = vw; _cx.Vh = vh; _cx.LayoutDirty = false;
        _cx.AppliedScale = Metrics.Scale;
        bool loose = QuickbarKnobs.IsLoose;
        int rows = _cx.Binding ? QuickbarLayout.Sets : Math.Clamp(QuickbarKnobs.Rows.V, 1, QuickbarLayout.Sets);
        bool grip = !QuickbarKnobs.Locked.V && !UiKnobs.LockWindows.V;
        if (loose != _cx.LooseMode || (loose && rows < _cx.LooseCount) || !grip) CancelMovers();
        _cx.LooseMode = loose;
        _cx.LooseCount = rows;
        float size = Metrics.Scale * QuickbarKnobs.Size.V;
        float gapX = QuickbarKnobs.GapX.V, gapY = QuickbarKnobs.GapY.V, cellW = QuickbarKnobs.CellWidth.V;
        float maxW = vw > 0 ? vw - 8f : 0f, maxH = vh > 0 ? vh - 8f : 0f;
        float fontScale;
        if (!loose)
        {
            bool vert = QuickbarKnobs.IsVertical;
            QuickbarLayout l = _cx.Layout;
            if (vert != l.Vertical) CancelMovers();
            l.Layout(size, rows, QuickbarKnobs.Arrange.V == QuickbarKnobs.SideBySide, grip: grip,
                     gapX, gapY, maxW: maxW, maxH: maxH, cellWidth: cellW, vertical: vert);
            RustHost.QuickbarLooseDefaultPos(0, vert, vw, vh, l.W, l.H, 0f, l.S, out float defX, out float defY);
            QuickbarKnobs.Placement.EnsureAnchored(vw, vh, l.W, l.H);
            QuickbarKnobs.Placement.ResolvePosition(vw, vh, l.W, l.H, defX, defY, out l.X, out l.Y);
            fontScale = l.S;
        }
        else
        {
            fontScale = float.PositiveInfinity;
            for (int k = 0; k < QuickbarLayout.Sets; k++)
            {
                bool vert = QuickbarKnobs.IsLooseVertical(k);
                QuickbarLayout l = _cx.Loose[k];
                l.Layout(size, 1, sideBySide: false, grip: grip, gapX, gapY, maxW: maxW, maxH: maxH, cellWidth: cellW, vertical: vert);
                RustHost.QuickbarLooseDefaultPos(k, vert, vw, vh, l.W, l.H, vert ? gapX : gapY, l.S, out float defX, out float defY);
                QuickbarKnobs.LoosePlacements[k].EnsureAnchored(vw, vh, l.W, l.H);
                QuickbarKnobs.LoosePlacements[k].ResolvePosition(vw, vh, l.W, l.H, defX, defY, out l.X, out l.Y);
                if (k < rows && l.S < fontScale) fontScale = l.S;
            }
            if (!float.IsFinite(fontScale)) fontScale = _cx.Loose[0].S;
        }
        float px = MathF.Round(Math.Clamp(LabelPx * fontScale, TextRig.MinFontPx, TextRig.AtlasMaxPx));
        string face = QuickbarKnobs.Text.Typeface.V;
        if (px != _cx.TextPx || face != _cx.Typeface)
        {
            if (_cx.TextPx > 0f) TextRig.ReleaseFace(_cx.Typeface, _cx.TextPx, FaceOwner);
            _cx.TextPx = px; _cx.Typeface = face;
            TextRig.Face(face, px, FaceOwner);
            _cx.AtlasEpoch = -1;
        }
        ChatService.RequestRebuild();
    }
}
