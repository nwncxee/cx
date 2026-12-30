using System;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Framework;
using CX.Services.Setup;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.ActionQueue;

/// <summary>
/// The CX action queue panel: the C# window over <c>cx_host::services::hud::action_queue</c>. Rust polls the engine's
/// queue, learns how long each action and spell takes, lays the rows out and hides the stock queue while snapshots
/// keep arriving; this side declares the window, draws a snapshot with the shared UI chrome, and forwards pointer,
/// menu and key input back. Stands down (the stock queue stays) when the Rust side does not arm.
/// </summary>
public sealed class ActionQueueService : IExtenderService
{
    private const int RowCap = 128;
    /// <summary>Link-cursor regions kept on the window: one per live row drawn, overwritten in place.</summary>
    private const int RegionCap = 34;
    private const int RightButton = 3;
    private const int TagCancel = 1, TagCancelAfter = 2, TagCancelAll = 3, TagModeMenu = 4, TagDirMenu = 5, TagLock = 6,
                      TagSettings = 7, TagForget = 8, TagAnimMenu = 9, TagOverflowMenu = 10, TagPreview = 11,
                      TagMode = 100, TagDir = 200, TagAnim = 300, TagOverflow = 400;

    internal static readonly string[] ModeNames = { "Icon strip", "List", "Focus", "Ticker" };
    internal static readonly string[] DirectionNames = { "Right", "Left", "Down", "Up" };

    private sealed class ActionQueueState
    {
        public ExtenderLog? Log;
        public bool Armed, SessionHidden, Live;
        public Window? Win, CtxWin;
        public WindowFrame? Frame;
        public readonly ThemedSkin Skin = new(), TipSkin = new();
        public VertexBatch? Under, Over, TipBatch;
        public readonly RustAqRow[] Rows = new RustAqRow[RowCap];
        public byte[] Str = new byte[4096];
        public RustAqFrame F;
        public RustAqLayout Layout;
        public int N;
        public float Ax, Ay, MinX, MinY, Pad;
        public PanelHead Head;
        public int Mx = -1, My = -1;
        /// <summary>The preview Rust was last told to show.</summary>
        public bool Previewing;
        public int Vw, Vh;
        public uint HoverId, PressId, TipId;
        public long TipStamp = -1;
        public bool GripHot;
        public readonly Tooltip Tip = new();
        public readonly object TipKeyA = new(), TipKeyB = new();
        public object? TipKey;
        public readonly StringBuilder TipText = new(512);
        public readonly ContextMenu Ctx = new();
        public uint CtxRow;
        public string? KeySpec;
        public int KeyCode, KeyMods;
        public readonly HudPanelDraw.ResrefCache Icons = new();
        public readonly char[] Name = new char[160], Spell = new char[160], Target = new char[160], Line = new char[96];
    }

    private static readonly ActionQueueState _s = new();

    private static bool Live => _s.Live && !RustHost.UiHostLiveHudHidden();
    /// <summary>Drawn this frame: the panel has rows, or the settings are open so it can be placed.</summary>
    private static bool Showing => Live && (_s.N > 0 || KnobPanelService.IsOpen);
    /// <summary>The panel scrolls or pages, so the wheel over it is the panel's.</summary>
    private static bool Scrolls => _s.F.ScrollMax > 0f || _s.F.Pages > 1;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        // First, before anything touches this type's statics: the state's tooltip, menu and skins read ui.* and would
        // declare that group ahead of the others (this service initializes early).
        UiCategory.Declare();
        Start(log, hooks);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void Start(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        _ = ActionQueueKnobs.G;
        ServerPolicy.AllowKnobs(ActionQueueKnobs.G.Name + ".");
        if (!RustHost.ActionQueueInit(hooks))
        {
            log.Info("ActionQueueService: stood down (the Rust panel did not arm) -- the stock action queue draws");
            return;
        }
        _s.Armed = true;
        _s.Win = NewWindow();
        _s.CtxWin = NewCtxWindow();
        _s.Frame = new WindowFrame(_s.Win)
        {
            Locked = static () => HudPanelDraw.Locked(ActionQueueKnobs.Locked),
            Margins = static _ => _s.Head.DragMargins,
            CancelOnLock = true,
            MoveHandle = static (px, py) => OnGrip(px, py),
            SnapOrder = WindowSnap.Order.ActionQueue,
            OnPlaced = static _ => SaveAnchor(),
        };
        _s.Frame.RegisterSnapTarget(WindowSnap.Order.ActionQueue, static () => Showing);
        UiHost.AddChordConsumer(new Chords());
        FrameRegistry.Global.Register(FramePhase.Start, 60, Snapshot, "ActionQueue.snapshot", log);
        log.Info($"ActionQueueService: armed ({(ActionQueueKnobs.Enabled.V ? "on" : "off")}; actionqueue.enabled)");
    }

    // ---- the window ----

    /// <summary>The panel's window: below NUI unless <c>abovenui</c>, under a modal, under the screen fade; only rows
    /// and the grip take the pointer.</summary>
    internal static Window NewWindow()
    {
        var w = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.BelowNui,
            Focusable = false,
            CapturesPointer = true,
            RaiseAboveNui = static () => ActionQueueKnobs.AboveNui.V,
            DropUnderGui = Native.ModalPanelUp,
            AboveScreenFade = false,
            DrawContent = Draw,
            DrawOver = DrawOver,
            OnMouseButton = OnMouseButton,
            OnMouseMotion = OnMouseMotion,
            OnMouseWheel = OnMouseWheel,
            OnEscape = OnEscape,
            OnFocusLost = OnFocusLost,
            HitTestOverride = static (px, py) => Showing && (RowAt(px, py) != 0 || OnGrip(px, py)),
        };
        for (int i = 0; i < RegionCap; i++) w.Regions.Add(default);
        UiHost.SendToBack(w);
        return w;
    }

    /// <summary>The right-click menu's window, in the popup band.</summary>
    internal static Window NewCtxWindow() => new(0, 0, 0, 0)
    {
        Layer = UiLayer.Popup,
        Focusable = false,
        CapturesPointer = true,
        DropUnderGui = Native.ModalPanelUp,
        DrawContent = static () => { if (_s.Ctx.Open) _s.Ctx.Draw(_s.Log, _s.Vw, _s.Vh); },
        OnMouseButton = static (down, btn, x, y) => !Native.ModalPanelUp() && _s.Ctx.MouseButton(down, btn, x, y),
        OnMouseMotion = static (x, y) => !Native.ModalPanelUp() && _s.Ctx.MouseMove(x, y),
        OnMouseWheel = static dy => !Native.ModalPanelUp() && _s.Ctx.MouseWheel(dy),
        OnKey = static (k, m) => !Native.ModalPanelUp() && _s.Ctx.Key(k, m),
        HitTestOverride = static (px, py) => _s.Ctx.Open && !Native.ModalPanelUp(),
    };

    /// <summary>The <c>resetpos</c> button: back to the default spot.</summary>
    internal static void ResetPosition()
    {
        _s.Frame?.Cancel();
        ActionQueueKnobs.Placement.Reset();
    }

    /// <summary>The <c>forget</c> button: drop every learned duration.</summary>
    internal static void ForgetLearned()
    {
        RustHost.ActionQueueForgetLearned();
        _s.TipStamp = -1;
        _s.Log?.Info("ActionQueueService: learned durations forgotten");
    }

    /// <summary>The panel's names come from the TLK and 2DAs: drop the cached ones after a content reload.</summary>
    internal static void InvalidateText()
    {
        if (_s.Armed) RustHost.ActionQueueInvalidateText();
    }

    private static void SaveAnchor()
    {
        if (_s.Win is not Window w) return;
        ActionQueueKnobs.Placement.SavePosition(w.X - _s.MinX + _s.Pad, w.Y - _s.MinY + _s.Pad + _s.Head.Above, 0f, 0f, _s.Vw, _s.Vh);
    }

    /// <summary>The <c>anchor</c> knob changed: re-capture the anchor's offset from where the panel's growth corner sits now
    /// (a panel at home stays there under Auto; a picked point pins it).</summary>
    internal static void Reanchor()
    {
        if (_s.Win != null && _s.Vw > 0 && _s.Vh > 0) ActionQueueKnobs.Placement.Reanchor(_s.Ax, _s.Ay, 0f, 0f, _s.Vw, _s.Vh);
    }

    // ---- the frame ----

    /// <summary>Frame start: take this frame's snapshot while the panel is on (it keeps the stock queue hidden, so it runs
    /// under a hidden HUD too), and grow the text buffer when Rust asked for more.</summary>
    private static void Snapshot()
    {
        _s.N = 0;
        _s.Live = false;
        SyncPreview();
        if (!_s.Armed || !ActionQueueKnobs.Enabled.V || _s.SessionHidden || !GameGate.InGame) return;
        _s.Layout = RustHost.ActionQueueDefaultLayout(Metrics.Scale, ActionQueueKnobs.Text.Px);
        FitRoom();
        int n = RustHost.ActionQueueSnapshot(in _s.Layout, UiMotion.DurationScale, _s.Rows, _s.Str, out _s.F, out uint need);
        _s.Str = HudPanelDraw.Grown(_s.Str, need);
        _s.N = Math.Clamp(n, 0, RowCap);
        _s.Live = true;
    }

/// <summary>Tells Rust how much room the rows have (the screen short of the quickbar, from where last frame put the
    /// anchor, or the home band), so the panel caps what it shows instead of running off the screen.</summary>
    private static void FitRoom()
    {
        bool held = _s.Frame is { Active: true }, placed = ActionQueueKnobs.Placement.IsPlaced;
        bool home = !held && !placed && !SetupKnobs.LikeGame;
        float ax = _s.Ax, ay = _s.Ay, sx0 = 0f, sx1 = 0f;
        if (!held && placed)
        {
            ActionQueueKnobs.Placement.EnsureAnchored(_s.Vw, _s.Vh, 0f, 0f);
            ActionQueueKnobs.Placement.ResolvePosition(_s.Vw, _s.Vh, 0f, 0f, 0f, 0f, out ax, out ay);
        }
        if (_s.Win is Window { W: > 0f } w) { sx0 = w.X; sx1 = w.X + w.W; }
        HudPanelDraw.Room(_s.Vw, _s.Vh, home, true, ax, ay, _s.Pad, _s.Head.Above, _s.Head.Under, sx0, sx1,
                          out _s.Layout.RoomX0, out _s.Layout.RoomY0, out _s.Layout.RoomX1, out _s.Layout.RoomY1);
    }

    /// <summary>Keeps Rust's preview in step with the session-only <c>preview</c> knob: off outside the game (the knob
    /// too), re-asserted every frame while wanted (Rust drops it when the panel stops), and turned back off with a
    /// notice when the tables offer no rows to show.</summary>
    private static void SyncPreview()
    {
        if (!_s.Armed) return;
        Knob<bool> k = ActionQueueKnobs.Preview;
        if (k.V && !GameGate.InGame) k.SetTransient(false);
        bool want = k.V && ActionQueueKnobs.Enabled.V;
        if (want && !RustHost.ActionQueueSetPreview(true))
        {
            k.SetTransient(false);
            want = false;
            Notice.Show(_s.Log, "Action queue preview: no usable rows in actions.2da or the spell table");
        }
        if (!want && _s.Previewing) RustHost.ActionQueueSetPreview(false);
        _s.Previewing = want;
    }

    private static void Draw()
    {
        if (_s.Win is not Window win) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        GlyphAtlas? atlas = ActionQueueKnobs.Text.Face(TextRig.Atlas);
        if (!Showing || atlas == null || vw <= 0 || vh <= 0)
        {
            Hide(win);
            return;
        }
        _s.Vw = vw; _s.Vh = vh;
        float s = Metrics.Scale;
        int mode = (int)_s.Layout.Mode, backdrop = ActionQueueKnobs.Backdrop.V;
        float pad = (backdrop > 0 ? 4f : 2f) * s;
        float tag = _s.Previewing ? HudPanelDraw.PreviewTagH(atlas) : 0f;
        bool locked = HudPanelDraw.Locked(ActionQueueKnobs.Locked);
        float minX, minY, maxX, maxY;
        if (_s.N == 0) PlaceholderBounds(out minX, out minY, out maxX, out maxY);
        else { minX = _s.F.MinX; minY = _s.F.MinY; maxX = _s.F.MaxX; maxY = _s.F.MaxY; }
        if (tag > 0f) maxX = MathF.Max(maxX, minX + HudPanelDraw.PreviewTagW(atlas) - 2f * pad);
        float w = maxX - minX + 2f * pad, bodyH = maxY - minY + 2f * pad;
        float ax, bodyY;
        PanelHead? held = null;
        if (_s.Frame is { Active: true })
        {
            held = _s.Head;
            ax = win.X - minX + pad;
            bodyY = win.Y + _s.Head.Above;
        }
        else
        {
            HudPanelDraw.CentreAnchor(vw, vh, minX, minY, maxX, maxY, NominalSpan(), (int)_s.Layout.Direction, pad,
                                      HudPanelDraw.HeadH(tag, locked),
                                      true, out float dx, out float dy);
            if (SetupKnobs.LikeGame) HudPanelDraw.GameAnchor(vw, minX, minY, maxX, effects: false, out dx, out dy);
            ActionQueueKnobs.Placement.EnsureAnchored(vw, vh, 0f, 0f);
            ActionQueueKnobs.Placement.ResolvePosition(vw, vh, 0f, 0f, dx, dy, out ax, out float at);
            ax = Window.ClampAxis(ax + minX - pad, w, vw) - minX + pad;
            bodyY = at + minY - pad;
        }
        PanelHead head = HudPanelDraw.PlaceHead(bodyY, bodyH, tag, locked, vh, held);
        float ay = head.BodyY - minY + pad;
        win.X = ax + minX - pad; win.Y = head.WindowY; win.W = w; win.H = head.WindowH;
        _s.Ax = ax; _s.Ay = ay; _s.MinX = minX; _s.MinY = minY; _s.Pad = pad; _s.Head = head;

        Skin? skin = _s.Skin.Begin(_s.Log, "");
        VertexBatch under = _s.Under ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        VertexBatch over = _s.Over ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        under.Reset(atlas.SolidU, atlas.SolidV);
        over.Reset(atlas.SolidU, atlas.SolidV);
        over.Outline = TextStyle.HaloOf(ActionQueueKnobs.Text.Outline.V, ActionQueueKnobs.Text.Px);
        HudPanelDraw.Backdrop(under, skin, backdrop, win.X, head.BodyY, win.X + w, head.BodyBottom, 1f);
        if (tag > 0f) HudPanelDraw.PreviewTag(over, atlas, win.X, head.TagY, tag);
        if (head.Grip > 0f)
            HudPanelDraw.Grip(over, win.X, head.GripY, win.X + w, head.GripY + head.Grip, _s.GripHot || _s.Frame is { Active: true }, 1f);
        if (_s.N == 0) DrawPlaceholder(over, atlas, ax + minX, ay + minY, ax + maxX, ay + maxY);

        bool cells = mode is RustHost.AqModeStrip or RustHost.AqModeFocus;
        int region = 0;
        ref RustAqFrame f = ref _s.F;
        HudPanelDraw.ClipRows(under, over, ax, ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
        for (int i = 0; i < _s.N; i++)
        {
            ref RustAqRow r = ref _s.Rows[i];
            if ((r.Flags & RustHost.AqVisible) == 0 || r.Alpha <= 0.01f) continue;
            float rw = r.RectW * r.Scale, rh = r.RectH * r.Scale, off = UiChrome.PressOffset(true) * r.Press;
            float x0 = ax + r.RectX + (r.RectW - rw) / 2f + off, y0 = ay + r.RectY + (r.RectH - rh) / 2f + off;
            if (region < RegionCap && (r.Flags & (RustHost.AqLeaving | RustHost.AqHistory)) == 0)
                win.Regions[region++] = HudPanelDraw.ClippedRegion(x0, y0, rw, rh, ax, ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
            if (cells) DrawCell(under, over, atlas, ref r, x0, y0, x0 + rw, y0 + rh);
            else DrawRow(under, over, atlas, ref r, x0, y0, x0 + rw, y0 + rh);
        }
        HudPanelDraw.ClipRows(under, over, 0f, 0f, 0f, 0f, 0f, 0f);
        if (_s.F.Pages > 1 && _s.F.PagerW > 0f)
        {
            float px0 = ax + _s.F.PagerX, py0 = ay + _s.F.PagerY;
            if (region < RegionCap) win.Regions[region++] = new HitRegion(px0, py0, _s.F.PagerW, _s.F.PagerH, CursorKind.Link);
            HudPanelDraw.Pager(over, atlas, _s.Line, px0, py0, px0 + _s.F.PagerW, py0 + _s.F.PagerH, _s.F.Page, _s.F.Pages,
                               PagerHot(), 1f);
        }
        for (int i = region; i < RegionCap; i++) win.Regions[i] = default;
        if (_s.F.Overflow > 0 && _s.F.MoreW > 0f)
            DrawMore(over, atlas, ax + _s.F.MoreX, ay + _s.F.MoreY, ax + _s.F.MoreX + _s.F.MoreW, ay + _s.F.MoreY + _s.F.MoreH, _s.F.Overflow);

        skin?.Flush();
        TextRig.DrawBatch(under.AsSpan(), under.VertexCount);
        if (_s.N > 0) DrawIcons(cells);
        TextRig.DrawBatch(over.AsSpan(), over.VertexCount);
    }

    /// <summary>The width a horizontal strip's line takes when full, so an unplaced panel centres on it and holds still
    /// as actions come and go; 0 (centre the rows themselves) for anything else.</summary>
    private static float NominalSpan()
    {
        ref RustAqLayout l = ref _s.Layout;
        if (l.Mode is not (RustHost.AqModeStrip or RustHost.AqModeFocus) || l.Direction is not (RustHost.HudDirRight or RustHost.HudDirLeft))
            return 0f;
        int n = l.Wrap > 0 ? (int)l.Wrap : Math.Clamp(l.MaxVisible > 0 ? (int)l.MaxVisible + 1 : 8, 1, 11);
        return n * l.CellPx + (n - 1) * l.Gap;
    }

    /// <summary>Which half of the page indicator the pointer is over: -1 back, 1 on, 0 neither.</summary>
    private static int PagerHot() => _s.HoverId switch
    {
        RustHost.HudHitPagePrev => -1,
        RustHost.HudHitPageNext => 1,
        _ => 0,
    };

    private static bool IsPager(uint id) => id is RustHost.HudHitPagePrev or RustHost.HudHitPageNext;

    private static void Hide(Window win)
    {
        if (win.W != 0f || win.H != 0f)
        {
            win.W = 0f; win.H = 0f;
            for (int i = 0; i < RegionCap; i++) win.Regions[i] = default;
        }
        if (_s.Frame is { Active: true } f) f.Cancel();
        _s.Tip.Cut();
        _s.PressId = 0;
        if (_s.HoverId != 0) { _s.HoverId = 0; if (_s.Armed) RustHost.ActionQueueHover(0); }
        _s.Head = _s.Head with { Tag = 0f };
    }

    /// <summary>An empty panel's stand-in while the settings are open: one cell (or one list row) growing the way the
    /// rows would.</summary>
    private static void PlaceholderBounds(out float minX, out float minY, out float maxX, out float maxY)
    {
        bool rows = _s.Layout.Mode is RustHost.AqModeList or RustHost.AqModeTicker;
        float w = rows ? _s.Layout.Width : _s.Layout.CellPx, h = rows ? _s.Layout.RowH : _s.Layout.CellPx;
        minX = _s.Layout.Direction == RustHost.HudDirLeft ? -w : 0f;
        minY = _s.Layout.Direction == RustHost.HudDirUp ? -h : 0f;
        maxX = minX + w; maxY = minY + h;
    }

    private static void DrawPlaceholder(VertexBatch b, GlyphAtlas atlas, float x0, float y0, float x1, float y1)
    {
        Fill(b, x0, y0, x1, y1, ListBg, 0.35f);
        Outline(b, x0, y0, x1, y1, Accent, 0.8f);
        HudPanelDraw.DrawFit(b, atlas, "Queue", x0 + 3f * Metrics.Scale, (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent,
                             x1 - x0 - 6f * Metrics.Scale, Tx2, 1f);
    }

    /// <summary>Strip and Focus: an icon cell with its progress bar, flags and the current action's time.</summary>
    private static void DrawCell(VertexBatch under, VertexBatch over, GlyphAtlas atlas, ref RustAqRow r,
                                 float x0, float y0, float x1, float y1)
    {
        float a = r.Alpha, s = Metrics.Scale;
        int nameLen = RowName(ref r, _s.Name);
        bool noIcon = HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len).IsEmpty;
        HudPanelDraw.Tile(under, atlas, x0, y0, x1, y1, a, noIcon, _s.Name.AsSpan(0, nameLen));
        if ((r.Flags & RustHost.AqCurrent) != 0) HudPanelDraw.Ring(over, x0, y0, x1, y1, MathF.Max(2f, MathF.Round(2f * s)), a);
        if (r.Hover > 0.01f) Fill(over, x0, y0, x1, y1, Hi, 0.18f * r.Hover * a);
        if ((r.Flags & RustHost.AqSpecial) != 0) Fill(over, x0 + 1f, y0 + 1f, x0 + 1f + 5f * s, y0 + 1f + 5f * s, Accent2, a);
        if ((r.Flags & RustHost.AqPendingCancel) != 0)
        {
            Fill(over, x0, y0, x1, y1, Warn, 0.28f * a);
            Outline(over, x0, y0, x1, y1, Warn, a);
        }
        HudPanelDraw.Glow(over, x0, y0, x1, y1, r.Glow, Ok, a);
        if ((r.Flags & RustHost.AqHasEstimate) != 0 && (r.Flags & RustHost.AqStarted) != 0)
            HudPanelDraw.Bar(over, x0 + 2f, y1 - 2f - 3f * s, x1 - 2f, y1 - 2f, r.Progress,
                             (r.Flags & RustHost.AqOverdue) != 0 ? Warn : Accent2, a);
        if ((r.Flags & RustHost.AqCurrent) != 0 && y1 - y0 >= atlas.LineHeight * 1.4f)
        {
            int n = TimeText(ref r, _s.Line, out int tilde, out bool warn);
            float baseline = y1 - 4f * s - atlas.LineHeight + atlas.Ascent;
            DrawTime(over, atlas, n, tilde, warn, x1 - 2f * s, baseline, a);
        }
    }

    /// <summary>List and Ticker: a row with its icon, its name and target, the time column and a progress line.</summary>
    private static void DrawRow(VertexBatch under, VertexBatch over, GlyphAtlas atlas, ref RustAqRow r,
                                float x0, float y0, float x1, float y1)
    {
        float a = r.Alpha, s = Metrics.Scale, h = y1 - y0;
        bool history = (r.Flags & RustHost.AqHistory) != 0;
        if ((r.Flags & RustHost.AqCurrent) != 0) Fill(under, x0, y0, x1, y1, Selected, 0.35f * a);
        if (r.Hover > 0.01f) Fill(over, x0, y0, x1, y1, Hi, 0.14f * r.Hover * a);
        if ((r.Flags & RustHost.AqPendingCancel) != 0) Outline(over, x0, y0, x1, y1, Warn, a);
        HudPanelDraw.Glow(over, x0, y0, x1, y1, r.Glow, Ok, a);
        float side = h - 4f * s;
        int nameLen = RowName(ref r, _s.Name);
        bool noIcon = HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len).IsEmpty;
        HudPanelDraw.Tile(under, atlas, x0 + 2f * s, y0 + 2f * s, x0 + 2f * s + side, y0 + 2f * s + side, a, noIcon,
                          _s.Name.AsSpan(0, nameLen));
        if ((r.Flags & RustHost.AqSpecial) != 0) Fill(over, x0, y0, x0 + 3f * s, y1, Accent2, a);
        float baseline = (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent;
        int n = TimeText(ref r, _s.Line, out int tilde, out bool warn);
        float right = x1 - 4f * s;
        float timeX = DrawTime(over, atlas, n, tilde, warn, right, baseline, a * (history ? 0.7f : 1f));
        float textX = x0 + 4f * s + side + 4f * s, room = timeX - 6f * s - textX;
        float pen = HudPanelDraw.DrawFit(over, atlas, _s.Name.AsSpan(0, nameLen), textX, baseline, room, history ? Tx3 : Tx, a);
        int t = TargetText(ref r, _s.Target);
        if (t > 0 && pen + 8f * s < timeX - 6f * s)
            HudPanelDraw.DrawFit(over, atlas, _s.Target.AsSpan(0, t), pen + 8f * s, baseline, timeX - 6f * s - pen - 8f * s, Tx2, a);
        if ((r.Flags & RustHost.AqHasEstimate) != 0 && (r.Flags & RustHost.AqStarted) != 0 && !history)
            HudPanelDraw.Bar(over, textX, y1 - 3f * s, right, y1 - 1f * s, r.Progress,
                             (r.Flags & RustHost.AqOverdue) != 0 ? Warn : Accent2, a);
    }

    /// <summary>The time column, right-aligned to <paramref name="right"/>: a leading "~" (an estimate) in the accent
    /// colour, the rest in text colour or the warning colour. Returns its left edge.</summary>
    private static float DrawTime(VertexBatch b, GlyphAtlas atlas, int n, int tilde, bool warn, float right, float baseline, float a)
    {
        if (n <= 0) return right;
        ReadOnlySpan<char> all = _s.Line.AsSpan(0, n);
        float x = right - UiText.MeasureFigures(atlas, all);
        float pen = x;
        if (tilde > 0) pen = UiText.DrawFigures(b, atlas, all[..tilde], pen, baseline, Accent2, float.MaxValue, a);
        UiText.DrawFigures(b, atlas, all[tilde..], pen, baseline, warn ? Warn : tilde > 0 ? Accent2 : Tx2, float.MaxValue, a);
        return x;
    }

    /// <summary>What the time column says: time left as an estimate ("~3.1s", "+2.0s" past it), the time running,
    /// the time waiting, a pending cancel, or how a history row ended.</summary>
    private static int TimeText(ref RustAqRow r, Span<char> dst, out int tilde, out bool warn)
    {
        tilde = 0; warn = false;
        if ((r.Flags & RustHost.AqPendingCancel) != 0) { warn = true; return HudPanelDraw.Put(dst, 0, "cancel"); }
        if ((r.Flags & (RustHost.AqHistory | RustHost.AqLeaving)) != 0)
        {
            int at = HudPanelDraw.Put(dst, 0, ExitWord(r.Exit));
            if ((r.Flags & RustHost.AqStarted) != 0) at = HudPanelDraw.Duration(dst, HudPanelDraw.Put(dst, at, " "), r.ActiveMs);
            return at;
        }
        if ((r.Flags & RustHost.AqStarted) == 0) return HudPanelDraw.Duration(dst, 0, r.QueuedForMs);
        if ((r.Flags & RustHost.AqHasEstimate) != 0 && r.ExpectedMs > 0)
        {
            if (r.ActiveMs > r.ExpectedMs)
            {
                warn = true;
                return HudPanelDraw.Duration(dst, HudPanelDraw.Put(dst, 0, "+"), r.ActiveMs - r.ExpectedMs);
            }
            tilde = 1;
            return HudPanelDraw.Duration(dst, HudPanelDraw.Put(dst, 0, "~"), r.ExpectedMs - r.ActiveMs);
        }
        return HudPanelDraw.Duration(dst, 0, r.ActiveMs);
    }

    internal static string ExitWord(byte exit) => exit switch
    {
        RustHost.AqExitCompleted => "done",
        RustHost.AqExitCancelled => "cancelled",
        RustHost.AqExitCleared => "cleared",
        RustHost.AqExitDropped => "dropped",
        _ => "",
    };

    /// <summary>The row's label: the spell when it carries one, else the action.</summary>
    private static int RowName(ref RustAqRow r, Span<char> dst)
    {
        int n = (r.Flags & RustHost.AqHasSpell) != 0 ? HudPanelDraw.Decode(_s.Str, r.SpellName.Off, r.SpellName.Len, dst) : 0;
        return n > 0 ? n : HudPanelDraw.Decode(_s.Str, r.Name.Off, r.Name.Len, dst);
    }

    /// <summary>The row's target and distance ("Goblin 12m"), its ids under <c>showids</c>.</summary>
    private static int TargetText(ref RustAqRow r, Span<char> dst)
    {
        int at = HudPanelDraw.Decode(_s.Str, r.TargetName.Off, r.TargetName.Len, dst);
        if ((r.Flags & RustHost.AqTargetGone) != 0) at = HudPanelDraw.Put(dst, at, at > 0 ? " (gone)" : "gone");
        if ((r.Flags & RustHost.AqHasDistance) != 0)
        {
            if (at > 0) at = HudPanelDraw.Put(dst, at, " ");
            at = HudPanelDraw.Put(dst, at, (uint)MathF.Round(MathF.Max(0f, r.DistanceM)));
            at = HudPanelDraw.Put(dst, at, "m");
        }
        if (ActionQueueKnobs.ShowIds.V)
        {
            at = HudPanelDraw.Put(dst, at, at > 0 ? " #" : "#");
            at = HudPanelDraw.Put(dst, at, r.Kind);
            at = HudPanelDraw.Put(dst, at, "/");
            at = HudPanelDraw.Put(dst, at, r.Group);
        }
        return at;
    }

    private static void DrawMore(VertexBatch b, GlyphAtlas atlas, float x0, float y0, float x1, float y1, uint more)
    {
        Fill(b, x0, y0, x1, y1, StripBg, 0.85f);
        Outline(b, x0, y0, x1, y1, BadgeFrame, 1f);
        int n = HudPanelDraw.Put(_s.Line, HudPanelDraw.Put(_s.Line, 0, "+"), more);
        ReadOnlySpan<char> t = _s.Line.AsSpan(0, n);
        float w = UiText.Measure(atlas, t);
        UiText.DrawTyped(b, atlas, t, (x0 + x1 - w) / 2f, (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent, Tx, float.MaxValue, 1f);
    }

    /// <summary>The icons, between the tiles and the text: a cell's fills its tile, a row's sits in its square.</summary>
    private static void DrawIcons(bool cells)
    {
        float s = Metrics.Scale;
        for (int i = 0; i < _s.N; i++)
        {
            ref RustAqRow r = ref _s.Rows[i];
            if ((r.Flags & RustHost.AqVisible) == 0 || r.Alpha <= 0.01f) continue;
            if (_s.Icons.Get(HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len)) is not string icon) continue;
            float rw = r.RectW * r.Scale, rh = r.RectH * r.Scale, off = UiChrome.PressOffset(true) * r.Press;
            float x0 = _s.Ax + r.RectX + (r.RectW - rw) / 2f + off, y0 = _s.Ay + r.RectY + (r.RectH - rh) / 2f + off;
            float alpha = r.Alpha * ((r.Flags & RustHost.AqHistory) != 0 ? 0.6f : 1f);
            ref RustAqFrame f = ref _s.F;
            if (cells)
            {
                // Inside the current action's ring, so the ring frames the icon instead of covering its edge.
                float inset = (r.Flags & RustHost.AqCurrent) != 0 ? MathF.Max(2f, MathF.Round(2f * s)) + 1f : 2f;
                HudPanelDraw.Icon(icon, x0 + inset, y0 + inset, rw - 2f * inset, rh - 2f * inset, alpha, _s.Ax, _s.Ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
            }
            else
            {
                float side = rh - 4f * s;
                HudPanelDraw.Icon(icon, x0 + 2f * s + 1f, y0 + 2f * s + 1f, side - 2f, side - 2f, alpha, _s.Ax, _s.Ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
            }
        }
    }

    // ---- the tooltip ----

    private static void DrawOver()
    {
        if (!Showing || _s.Ctx.Open || _s.PressId != 0 || _s.Frame is { Active: true }) _s.Tip.Leave();
        else UpdateTip();
        GlyphAtlas? atlas = ActionQueueKnobs.Text.Face(TextRig.Atlas);
        if (atlas == null || _s.Tip.Alpha <= 0f) return;
        Skin? skin = _s.TipSkin.Begin(_s.Log, "");
        VertexBatch b = _s.TipBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _s.Tip.Draw(b, atlas, atlas.Ascent, C(PanelBg, 0xe6 / 255f), Hi, _s.Vw, _s.Vh, skin,
                    maxW: MathF.Max(Tooltip.MaxW, 300f * Metrics.Scale));
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>Points the tooltip at the hovered row. Its text is rebuilt only when the row or a shown second
    /// changes; a rebuild hands the tooltip the other of two keys, so a box already showing just takes the new text.</summary>
    private static void UpdateTip()
    {
        int at = IndexOf(_s.HoverId);
        if (at < 0) { _s.Tip.Leave(); _s.TipId = 0; return; }
        ref RustAqRow r = ref _s.Rows[at];
        long stamp = ((long)r.Flags << 40) ^ ((long)(r.ActiveMs / 1000) << 20) ^ (r.QueuedForMs / 1000)
                     ^ (ActionQueueKnobs.ShowIds.V ? 1L << 62 : 0L);
        if (r.Id != _s.TipId || stamp != _s.TipStamp || _s.TipKey == null)
        {
            _s.TipId = r.Id;
            _s.TipStamp = stamp;
            _s.TipKey = ReferenceEquals(_s.TipKey, _s.TipKeyA) ? _s.TipKeyB : _s.TipKeyA;
            string text = BuildTip(ref r);
            if (text.Length == 0) { _s.Tip.Leave(); return; }
            _s.Tip.Leave();
            _s.Tip.Hover(_s.TipKey, text, _s.Ax + r.RectX, _s.Ay + r.RectY, _s.Ay + r.RectY + r.RectH);
            return;
        }
        _s.Tip.Hover(_s.TipKey, _s.Tip.Text, _s.Ax + r.RectX, _s.Ay + r.RectY, _s.Ay + r.RectY + r.RectH);
    }

    /// <summary>The tooltip, data only: the action and spell, the target and its distance, how long it has waited and
    /// run (or how it ended), the learned estimate with its runs and range, time left or over, its flags, and the raw
    /// ids under <c>showids</c>. What ~ means lives in the wiki, not here.</summary>
    private static string BuildTip(ref RustAqRow row)
    {
        if (!RustHost.ActionQueueDetail(row.Id, out RustAqDetail d)) return "";
        ref RustAqRow r = ref d.Row;
        StringBuilder sb = _s.TipText.Clear();
        int name = HudPanelDraw.Decode(_s.Str, row.Name.Off, row.Name.Len, _s.Name);
        int spell = (r.Flags & RustHost.AqHasSpell) != 0 ? HudPanelDraw.Decode(_s.Str, row.SpellName.Off, row.SpellName.Len, _s.Spell) : 0;
        int target = HudPanelDraw.Decode(_s.Str, row.TargetName.Off, row.TargetName.Len, _s.Target);
        sb.Append(name > 0 ? _s.Name.AsSpan(0, name) : "Action");
        if (spell > 0) sb.Append(": ").Append(_s.Spell.AsSpan(0, spell));
        if (target > 0 || (r.Flags & RustHost.AqHasPos) != 0)
        {
            sb.Append('\n');
            if (target > 0) sb.Append(_s.Target.AsSpan(0, target));
            else sb.Append("Location");
            if ((r.Flags & RustHost.AqTargetGone) != 0) sb.Append(" (gone)");
            if ((row.Flags & RustHost.AqHasDistance) != 0) sb.Append(" · ").Append(row.DistanceM.ToString("0.0")).Append(" m");
        }
        sb.Append('\n');
        if ((r.Flags & (RustHost.AqHistory | RustHost.AqLeaving)) != 0)
        {
            sb.Append(ExitWord(r.Exit));
            if ((r.Flags & RustHost.AqStarted) != 0) HudPanelDraw.Duration(sb.Append(" after "), r.ActiveMs);
        }
        else if ((r.Flags & RustHost.AqStarted) != 0)
        {
            HudPanelDraw.Duration(sb.Append("Running "), r.ActiveMs);
            if (r.QueuedForMs > 0) HudPanelDraw.Duration(sb.Append(" · waited "), r.QueuedForMs);
        }
        else HudPanelDraw.Duration(sb.Append("Waiting "), r.QueuedForMs);
        if ((r.Flags & RustHost.AqHasEstimate) != 0 && d.Stats.Count > 0)
        {
            HudPanelDraw.Duration(sb.Append("\n~"), r.ExpectedMs).Append(" (").Append(d.Stats.Count)
                .Append(d.Stats.Count == 1 ? " run" : " runs");
            if (d.Stats.Count > 1) HudPanelDraw.Duration(HudPanelDraw.Duration(sb.Append(", "), d.Stats.MinMs).Append('–'), d.Stats.MaxMs);
            sb.Append(')');
            if ((r.Flags & RustHost.AqStarted) != 0 && (r.Flags & (RustHost.AqHistory | RustHost.AqLeaving)) == 0)
            {
                if (r.ActiveMs > r.ExpectedMs) HudPanelDraw.Duration(sb.Append("\n+"), r.ActiveMs - r.ExpectedMs).Append(" over");
                else HudPanelDraw.Duration(sb.Append("\n~"), r.ExpectedMs - r.ActiveMs).Append(" left");
            }
        }
        if ((r.Flags & RustHost.AqSpecial) != 0) sb.Append("\nSpecial attack");
        if ((r.Flags & RustHost.AqPendingCancel) != 0) sb.Append("\nCancelling");
        if (ActionQueueKnobs.ShowIds.V)
        {
            sb.Append("\nids: row ").Append(r.Id).Append(", kind ").Append(r.Kind).Append(", group ").Append(r.Group);
            if ((r.Flags & RustHost.AqHasTarget) != 0) sb.Append(", target 0x").Append(r.Target.ToString("X8"));
            if ((r.Flags & RustHost.AqHasSpell) != 0) sb.Append(", spell ").Append(r.Spell);
            sb.Append(", flags 0x").Append(r.Flags.ToString("X"));
        }
        return sb.ToString();
    }

    private static int IndexOf(uint id)
    {
        if (id == 0) return -1;
        for (int i = 0; i < _s.N; i++)
            if (_s.Rows[i].Id == id) return i;
        return -1;
    }

    // ---- input ----

    private static uint RowAt(float px, float py)
        => _s.Armed && _s.N > 0 ? RustHost.ActionQueueHitTest(px - _s.Ax, py - _s.Ay) : 0;

    /// <summary>On the drag strip, or the preview tag past it (the header moves the panel unless it is locked).</summary>
    private static bool OnGrip(float px, float py)
        => _s.Head.Grip > 0f && _s.Win is Window w && px >= w.X && px < w.X + w.W && _s.Head.Holds(py);

    private static bool OnMouseButton(bool down, int button, int mx, int my)
    {
        if (_s.Frame is not WindowFrame frame || _s.Win is not Window win) return false;
        if (!down)
        {
            if (button != UiInputService.SdlButtonLeft) return false;
            if (frame.Active) return frame.Release();
            uint pressed = _s.PressId;
            _s.PressId = 0;
            if (pressed == 0) return false;
            if (RowAt(mx, my) == pressed && !IsPager(pressed)) Cancel(pressed);
            return true;
        }
        if (!Showing) return false;
        uint id = RowAt(mx, my);
        if (button == UiInputService.SdlButtonLeft)
        {
            if (IsPager(id))
            {
                if (RustHost.ActionQueuePage(id == RustHost.HudHitPageNext ? 1 : -1) && ActionQueueKnobs.Sounds.V) UiSound.PlayButton();
                _s.PressId = id;
                return true;
            }
            if (id != 0)
            {
                RustHost.ActionQueuePress(id);
                _s.PressId = id;
                _s.Tip.Cut();
                return true;
            }
            return OnGrip(mx, my) && frame.Press(mx, my);
        }
        if (button == RightButton && (id != 0 || win.Contains(mx, my)))
        {
            OpenMenu(IsPager(id) ? 0 : id, mx, my);
            return true;
        }
        return false;
    }

    private static bool OnMouseMotion(int mx, int my)
    {
        _s.Mx = mx; _s.My = my;
        if (_s.Frame is { Active: true } f) return f.Motion(mx, my);
        uint id = Showing ? RowAt(mx, my) : 0;
        if (id != _s.HoverId)
        {
            // The page indicator lights in C#; Rust hears only rows.
            uint now = IsPager(id) ? 0 : id, was = IsPager(_s.HoverId) ? 0 : _s.HoverId;
            if (_s.Armed && now != was) RustHost.ActionQueueHover(now);
            _s.HoverId = id;
        }
        _s.GripHot = Showing && OnGrip(mx, my);
        return false;
    }

    /// <summary>The wheel over a panel that scrolls or pages is the panel's: a notch toward you shows later rows. Anywhere
    /// else, or on a panel that fits, it goes on to the game.</summary>
    private static bool OnMouseWheel(int dy)
    {
        if (!Showing || !Scrolls || _s.Ctx.Open || _s.Win is not Window w || !w.Contains(_s.Mx, _s.My)) return false;
        RustHost.ActionQueueWheel(-dy);
        _s.Tip.Cut();
        return true;
    }

    private static bool OnEscape()
    {
        bool did = _s.Ctx.Open || _s.Tip.Hovering;
        if (_s.Ctx.Open) _s.Ctx.Close();
        _s.Tip.Cut();
        return did;
    }

    private static void OnFocusLost()
    {
        _s.Frame?.Cancel();
        _s.PressId = 0;
        _s.Tip.Cut();
    }

    private static void Cancel(uint id)
    {
        RustHost.ActionQueueCancel(id);
        if (ActionQueueKnobs.Sounds.V) UiSound.PlayButton();
    }

    // ---- the menu ----

    private static void OpenMenu(uint row, int mx, int my)
    {
        _s.Tip.Cut();
        _s.CtxRow = row;
        int at = IndexOf(row);
        bool live = at >= 0 && (_s.Rows[at].Flags & (RustHost.AqHistory | RustHost.AqLeaving)) == 0;
        var items = new System.Collections.Generic.List<CascadeItem>(10);
        if (live)
        {
            items.Add(new CascadeItem("Cancel this", tag: TagCancel));
            items.Add(new CascadeItem("Cancel everything after this", tag: TagCancelAfter));
        }
        items.Add(new CascadeItem("Cancel all", disabled: _s.F.Live == 0, tag: TagCancelAll));
        items.Add(new CascadeItem("Display mode", hasChildren: true, count: ModeNames[Math.Clamp(ActionQueueKnobs.Mode.V, 0, 3)], tag: TagModeMenu) { RuleAbove = true });
        items.Add(new CascadeItem("Direction", hasChildren: true, count: DirectionNames[Math.Clamp(ActionQueueKnobs.Direction.V, 0, 3)], tag: TagDirMenu));
        items.Add(new CascadeItem("Animation", hasChildren: true, count: HudPanelKnobs.AnimNames[Math.Clamp(ActionQueueKnobs.Motion.AnimStyle.V, 0, 4)], tag: TagAnimMenu));
        items.Add(new CascadeItem("When there are too many", hasChildren: true,
                                  count: HudPanelKnobs.OverflowNames[Math.Clamp(ActionQueueKnobs.Overflow.V, 0, 3)], tag: TagOverflowMenu));
        items.Add(new CascadeItem(ActionQueueKnobs.Preview.V ? "Stop preview" : "Preview", tag: TagPreview));
        items.Add(new CascadeItem(ActionQueueKnobs.Locked.V ? "Unlock position" : "Lock position", tag: TagLock));
        items.Add(new CascadeItem("Forget learned timings", tag: TagForget));
        items.Add(new CascadeItem("Open settings", tag: TagSettings));
        if (!_s.Ctx.OpenAt(items.ToArray(), mx, my, _s.Vw, _s.Vh, OnPick, OnExpand, OnMenuClosed)) return;
        if (_s.CtxWin is Window cw)
        {
            cw.SuppressChords = true;
            UiHost.BringToFront(cw);
        }
    }

    private static void OnExpand(int level, int row, object? tag)
    {
        if (tag is TagModeMenu) _s.Ctx.OpenChild(level, row, Choices(ModeNames, ActionQueueKnobs.Mode.V, TagMode));
        else if (tag is TagDirMenu) _s.Ctx.OpenChild(level, row, Choices(DirectionNames, ActionQueueKnobs.Direction.V, TagDir));
        else if (tag is TagAnimMenu) _s.Ctx.OpenChild(level, row, Choices(HudPanelKnobs.AnimNames, ActionQueueKnobs.Motion.AnimStyle.V, TagAnim));
        else if (tag is TagOverflowMenu) _s.Ctx.OpenChild(level, row, Choices(HudPanelKnobs.OverflowNames, ActionQueueKnobs.Overflow.V, TagOverflow));
    }

    internal static CascadeItem[] Choices(string[] names, int current, int tagBase)
    {
        var items = new CascadeItem[names.Length];
        for (int i = 0; i < names.Length; i++)
            items[i] = new CascadeItem(i == current ? "• " + names[i] : names[i], tag: tagBase + i);
        return items;
    }

    private static void OnPick(object? tag)
    {
        if (tag is not int t) return;
        if (ActionQueueKnobs.Sounds.V) UiSound.PlaySelect();
        switch (t)
        {
            case TagCancel: if (_s.CtxRow != 0) RustHost.ActionQueueCancel(_s.CtxRow); break;
            case TagCancelAfter: if (_s.CtxRow != 0) RustHost.ActionQueueCancelAfter(_s.CtxRow); break;
            case TagCancelAll: RustHost.ActionQueueCancelAll(); break;
            case TagLock: ActionQueueKnobs.Locked.Set(!ActionQueueKnobs.Locked.Own); break;
            case TagForget: ForgetLearned(); break;
            case TagSettings: KnobPanelService.Open(ActionQueueKnobs.G); break;
            case TagPreview: ActionQueueKnobs.Preview.Set(!ActionQueueKnobs.Preview.V); break;
            case >= TagOverflow and < TagOverflow + 4: ActionQueueKnobs.Overflow.Set(t - TagOverflow); break;
            case >= TagAnim and < TagAnim + 5: ActionQueueKnobs.Motion.AnimStyle.Set(t - TagAnim); break;
            case >= TagDir and < TagDir + 4: ActionQueueKnobs.Direction.Set(t - TagDir); break;
            case >= TagMode and < TagMode + 4: ActionQueueKnobs.Mode.Set(t - TagMode); break;
        }
    }

    private static void OnMenuClosed()
    {
        if (_s.CtxWin is Window cw) cw.SuppressChords = false;
    }

    // ---- the hotkey and the command ----

    /// <summary>The <c>key</c> chord: hides or shows the panel for this session.</summary>
    private sealed class Chords : IChordConsumer
    {
        public int Priority => 1;

        public bool WantsKey(int key) => _s.Armed && ActionQueueKnobs.Enabled.V && GameGate.InGame && KeyCode() == key;

        public void Fire(uint key, int sdlMods)
        {
            if (!_s.Armed || !GameGate.InGame || KeyCode() != (int)key || !KeyNames.ModsMatch(sdlMods, _s.KeyMods)) return;
            Toggle();
        }

        public void FireMouse(int button, int sdlMods) { }
    }

    private static int KeyCode()
    {
        string spec = ActionQueueKnobs.Key.V;
        if (!ReferenceEquals(spec, _s.KeySpec))
        {
            KeyNames.ParseChord(spec, out _s.KeyCode, out _s.KeyMods);
            _s.KeySpec = spec;
        }
        return _s.KeyCode > 0 ? _s.KeyCode : -1;
    }

    private static string Toggle()
    {
        _s.SessionHidden = !_s.SessionHidden;
        string said = _s.SessionHidden ? "Action queue hidden for this session" : "Action queue shown";
        Notice.Show(_s.Log, said);
        return said;
    }
}
