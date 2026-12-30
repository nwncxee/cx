using System;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Framework;
using CX.Services.Setup;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Effects;

/// <summary>
/// The CX active effects panel: the C# window over <c>cx_host::services::hud::effects</c>. Rust reads the engine's
/// effect buttons, learns each effect's lifetime and warning lead, sorts and lays the rows out and hides the stock
/// icons while snapshots keep arriving; this side declares the window, draws a snapshot with the shared UI chrome, and
/// forwards pointer, menu and key input back. Stands down (the stock icons stay) when the Rust side does not arm.
/// </summary>
public sealed class EffectsService : IExtenderService
{
    private const int RowCap = 128;
    /// <summary>Link-cursor regions kept on the window: one per live row drawn, overwritten in place.</summary>
    private const int RegionCap = 50;
    private const int RightButton = 3;
    private const int TagSend = 1, TagHide = 2, TagModeMenu = 3, TagSortMenu = 4, TagShowHidden = 5, TagForget = 6,
                      TagLock = 7, TagSettings = 8, TagDirMenu = 9, TagAnimMenu = 10, TagOverflowMenu = 11, TagPreview = 12,
                      TagMode = 100, TagDir = 200, TagSort = 300, TagAnim = 400, TagOverflow = 500;

    internal static readonly string[] ModeNames = { "Icons", "List", "Bars", "Text" };
    internal static readonly string[] SortNames = { "Oldest first", "Newest first", "By name", "Expiring first" };
    internal static readonly string[] DirectionNames = { "Right", "Left", "Down", "Up" };

    private sealed class EffectsState
    {
        public ExtenderLog? Log;
        public bool Armed, SessionHidden, Live;
        public Window? Win, CtxWin;
        public WindowFrame? Frame;
        public readonly ThemedSkin Skin = new(), TipSkin = new();
        public VertexBatch? Under, Over, TipBatch;
        public readonly RustEfRow[] Rows = new RustEfRow[RowCap];
        public byte[] Str = new byte[4096];
        public RustEfFrame F;
        public RustEfLayout Layout;
        public int N;
        public float Ax, Ay, MinX, MinY, Pad, FootH;
        public PanelHead Head;
        public int Mx = -1, My = -1;
        /// <summary>The preview Rust was last told to show.</summary>
        public bool Previewing;
        public int Vw, Vh;
        public uint HoverId, TipId;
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
        public readonly char[] Name = new char[160], Line = new char[96];
    }

    private static readonly EffectsState _s = new();

    private static bool Live => _s.Live && !RustHost.UiHostLiveHudHidden();
    /// <summary>Drawn this frame: the panel has rows or hidden effects, or the settings are open so it can be placed.</summary>
    private static bool Showing => Live && (_s.N > 0 || _s.F.Hidden > 0 || KnobPanelService.IsOpen);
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
        _ = EffectsKnobs.G;
        ServerPolicy.AllowKnobs(EffectsKnobs.G.Name + ".");
        if (!RustHost.EffectsInit(hooks))
        {
            log.Info("EffectsService: stood down (the Rust panel did not arm) -- the stock effect icons draw");
            return;
        }
        _s.Armed = true;
        HiddenChanged();
        _s.Win = NewWindow();
        _s.CtxWin = NewCtxWindow();
        _s.Frame = new WindowFrame(_s.Win)
        {
            Locked = static () => HudPanelDraw.Locked(EffectsKnobs.Locked),
            Margins = static _ => _s.Head.DragMargins,
            CancelOnLock = true,
            MoveHandle = static (px, py) => OnGrip(px, py),
            SnapOrder = WindowSnap.Order.Effects,
            OnPlaced = static _ => SaveAnchor(),
        };
        _s.Frame.RegisterSnapTarget(WindowSnap.Order.Effects, static () => Showing);
        UiHost.AddChordConsumer(new Chords());
        FrameRegistry.Global.Register(FramePhase.Start, 61, Snapshot, "Effects.snapshot", log);
        log.Info($"EffectsService: armed ({(EffectsKnobs.Enabled.V ? "on" : "off")}; activeeffects.enabled)");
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
            RaiseAboveNui = static () => EffectsKnobs.AboveNui.V,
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
        EffectsKnobs.Placement.Reset();
    }

    /// <summary>The <c>forget</c> button: drop every learned lifetime and warning lead.</summary>
    internal static void ForgetLearned()
    {
        RustHost.EffectsForgetLearned();
        _s.TipStamp = -1;
        _s.Log?.Info("EffectsService: learned timings forgotten");
    }

    /// <summary>The <c>hidden</c> text changed: hand Rust the new list (it parses the ids).</summary>
    internal static void HiddenChanged()
    {
        if (!_s.Armed) return;
        string list = EffectsKnobs.Hidden.V ?? "";
        uint kept = RustHost.EffectsSetHidden(Encoding.UTF8.GetBytes(list));
        _s.Log?.Info($"EffectsService: {kept} effect icon(s) hidden");
    }

    /// <summary>Effect names come from the TLK and 2DAs: drop the cached ones after a content reload.</summary>
    internal static void InvalidateText()
    {
        if (_s.Armed) RustHost.EffectsInvalidateText();
    }

    private static void SaveAnchor()
    {
        if (_s.Win is not Window w) return;
        EffectsKnobs.Placement.SavePosition(w.X - _s.MinX + _s.Pad, w.Y - _s.MinY + _s.Pad + _s.Head.Above, 0f, 0f, _s.Vw, _s.Vh);
    }

    /// <summary>The <c>anchor</c> knob changed: re-capture the anchor's offset from where the panel's growth corner sits now
    /// (a panel at home stays there under Auto; a picked point pins it).</summary>
    internal static void Reanchor()
    {
        if (_s.Win != null && _s.Vw > 0 && _s.Vh > 0) EffectsKnobs.Placement.Reanchor(_s.Ax, _s.Ay, 0f, 0f, _s.Vw, _s.Vh);
    }

    // ---- the frame ----

    /// <summary>Frame start: take this frame's snapshot while the panel is on (it keeps the stock icons hidden, so it
    /// runs under a hidden HUD too), and grow the text buffer when Rust asked for more.</summary>
    private static void Snapshot()
    {
        _s.N = 0;
        _s.Live = false;
        SyncPreview();
        if (!_s.Armed || !EffectsKnobs.Enabled.V || _s.SessionHidden || !GameGate.InGame) return;
        _s.Layout = RustHost.EffectsDefaultLayout(Metrics.Scale, EffectsKnobs.Text.Px);
        FitRoom();
        int n = RustHost.EffectsSnapshot(in _s.Layout, UiMotion.DurationScale, _s.Rows, _s.Str, out _s.F, out uint need);
        _s.Str = HudPanelDraw.Grown(_s.Str, need);
        _s.N = Math.Clamp(n, 0, RowCap);
        _s.Live = true;
    }

/// <summary>Tells Rust how much room the rows have (the screen short of the quickbar, from where last frame put the
    /// anchor, or the home band), so the panel caps what it shows instead of running off the screen.</summary>
    private static void FitRoom()
    {
        bool held = _s.Frame is { Active: true }, placed = EffectsKnobs.Placement.IsPlaced;
        bool home = !held && !placed && !SetupKnobs.LikeGame;
        float ax = _s.Ax, ay = _s.Ay, sx0 = 0f, sx1 = 0f;
        if (!held && placed)
        {
            EffectsKnobs.Placement.EnsureAnchored(_s.Vw, _s.Vh, 0f, 0f);
            EffectsKnobs.Placement.ResolvePosition(_s.Vw, _s.Vh, 0f, 0f, 0f, 0f, out ax, out ay);
        }
        if (_s.Win is Window { W: > 0f } w) { sx0 = w.X; sx1 = w.X + w.W; }
        HudPanelDraw.Room(_s.Vw, _s.Vh, home, false, ax, ay, _s.Pad, _s.Head.Above, _s.FootH + _s.Head.Under, sx0, sx1,
                          out _s.Layout.RoomX0, out _s.Layout.RoomY0, out _s.Layout.RoomX1, out _s.Layout.RoomY1);
    }

    /// <summary>Keeps Rust's preview in step with the session-only <c>preview</c> knob; see the action queue's.</summary>
    private static void SyncPreview()
    {
        if (!_s.Armed) return;
        Knob<bool> k = EffectsKnobs.Preview;
        if (k.V && !GameGate.InGame) k.SetTransient(false);
        bool want = k.V && EffectsKnobs.Enabled.V;
        if (want && !RustHost.EffectsSetPreview(true))
        {
            k.SetTransient(false);
            want = false;
            Notice.Show(_s.Log, "Effects panel preview: no usable rows in effecticons.2da");
        }
        if (!want && _s.Previewing) RustHost.EffectsSetPreview(false);
        _s.Previewing = want;
    }

    private static void Draw()
    {
        if (_s.Win is not Window win) return;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        GlyphAtlas? atlas = EffectsKnobs.Text.Face(TextRig.Atlas);
        if (!Showing || atlas == null || vw <= 0 || vh <= 0)
        {
            Hide(win);
            return;
        }
        _s.Vw = vw; _s.Vh = vh;
        float s = Metrics.Scale;
        int mode = (int)_s.Layout.Mode, backdrop = EffectsKnobs.Backdrop.V;
        float pad = (backdrop > 0 ? 4f : 2f) * s;
        float foot = _s.F.Hidden > 0 ? atlas.LineHeight + 2f * s : 0f;
        float tag = _s.Previewing ? HudPanelDraw.PreviewTagH(atlas) : 0f;
        bool locked = HudPanelDraw.Locked(EffectsKnobs.Locked);
        float minX, minY, maxX, maxY;
        if (_s.N == 0) PlaceholderBounds(out minX, out minY, out maxX, out maxY);
        else { minX = _s.F.MinX; minY = _s.F.MinY; maxX = _s.F.MaxX; maxY = _s.F.MaxY; }
        if (foot > 0f) maxX = MathF.Max(maxX, minX + UiText.Measure(atlas, "99 hidden") + 2f * s);
        if (tag > 0f) maxX = MathF.Max(maxX, minX + HudPanelDraw.PreviewTagW(atlas) - 2f * pad);
        float w = maxX - minX + 2f * pad, bodyH = maxY - minY + 2f * pad + foot;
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
                                      false, out float dx, out float dy, foot);
            if (SetupKnobs.LikeGame) HudPanelDraw.GameAnchor(vw, minX, minY, maxX, effects: true, out dx, out dy);
            EffectsKnobs.Placement.EnsureAnchored(vw, vh, 0f, 0f);
            EffectsKnobs.Placement.ResolvePosition(vw, vh, 0f, 0f, dx, dy, out ax, out float at);
            ax = Window.ClampAxis(ax + minX - pad, w, vw) - minX + pad;
            bodyY = at + minY - pad;
        }
        PanelHead head = HudPanelDraw.PlaceHead(bodyY, bodyH, tag, locked, vh, held);
        float ay = head.BodyY - minY + pad;
        win.X = ax + minX - pad; win.Y = head.WindowY; win.W = w; win.H = head.WindowH;
        _s.Ax = ax; _s.Ay = ay; _s.MinX = minX; _s.MinY = minY; _s.Pad = pad; _s.FootH = foot; _s.Head = head;

        Skin? skin = _s.Skin.Begin(_s.Log, "");
        VertexBatch under = _s.Under ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        VertexBatch over = _s.Over ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        under.Reset(atlas.SolidU, atlas.SolidV);
        over.Reset(atlas.SolidU, atlas.SolidV);
        over.Outline = TextStyle.HaloOf(EffectsKnobs.Text.Outline.V, EffectsKnobs.Text.Px);
        HudPanelDraw.Backdrop(under, skin, backdrop, win.X, head.BodyY, win.X + w, head.BodyBottom, 1f);
        if (tag > 0f) HudPanelDraw.PreviewTag(over, atlas, win.X, head.TagY, tag);
        if (head.Grip > 0f)
            HudPanelDraw.Grip(over, win.X, head.GripY, win.X + w, head.GripY + head.Grip, _s.GripHot || _s.Frame is { Active: true }, 1f);
        if (_s.N == 0 && _s.F.Hidden == 0) DrawPlaceholder(over, atlas, ax + minX, ay + minY, ax + maxX, ay + maxY);

        bool cells = mode == RustHost.EfModeIcons;
        int region = 0;
        ref RustEfFrame f = ref _s.F;
        HudPanelDraw.ClipRows(under, over, ax, ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
        for (int i = 0; i < _s.N; i++)
        {
            ref RustEfRow r = ref _s.Rows[i];
            if ((r.Flags & RustHost.EfVisible) == 0 || r.Alpha <= 0.01f) continue;
            float rw = r.RectW * r.Scale, rh = r.RectH * r.Scale, off = UiChrome.PressOffset(true) * r.Press;
            float x0 = ax + r.RectX + (r.RectW - rw) / 2f + off, y0 = ay + r.RectY + (r.RectH - rh) / 2f + off;
            if (region < RegionCap && (r.Flags & RustHost.EfExpired) == 0)
                win.Regions[region++] = HudPanelDraw.ClippedRegion(x0, y0, rw, rh, ax, ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
            if (cells) DrawCell(under, over, atlas, ref r, x0, y0, x0 + rw, y0 + rh);
            else DrawRow(under, over, atlas, ref r, mode, x0, y0, x0 + rw, y0 + rh);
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
        if (foot > 0f)
        {
            int n = HudPanelDraw.Put(_s.Line, HudPanelDraw.Put(_s.Line, 0, _s.F.Hidden), " hidden");
            HudPanelDraw.DrawFit(over, atlas, _s.Line.AsSpan(0, n), win.X + pad, head.BodyBottom - pad - foot + 2f * s + atlas.Ascent,
                                 w - 2f * pad, Tx3, 1f);
        }

        skin?.Flush();
        TextRig.DrawBatch(under.AsSpan(), under.VertexCount);
        if (_s.N > 0 && mode != RustHost.EfModeText) DrawIcons(cells);
        TextRig.DrawBatch(over.AsSpan(), over.VertexCount);
    }

    /// <summary>The width a full line of icons takes in Icons growing left or right, so an unplaced panel centres on it
    /// and holds still as effects come and go; 0 (centre the rows themselves) for anything else.</summary>
    private static float NominalSpan()
    {
        ref RustEfLayout l = ref _s.Layout;
        if (l.Mode != RustHost.EfModeIcons || l.Direction is not (RustHost.HudDirRight or RustHost.HudDirLeft)) return 0f;
        int n = l.Wrap > 0 ? (int)l.Wrap : l.MaxVisible > 0 ? (int)l.MaxVisible : 8;
        if (l.MaxVisible > 0) n = Math.Min(n, (int)l.MaxVisible);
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
        if (_s.HoverId != 0) { _s.HoverId = 0; if (_s.Armed) RustHost.EffectsHover(0); }
        _s.Head = _s.Head with { Tag = 0f };
    }

    /// <summary>An empty panel's stand-in while the settings are open: one cell (or one row) growing the way the rows
    /// would.</summary>
    private static void PlaceholderBounds(out float minX, out float minY, out float maxX, out float maxY)
    {
        bool rows = _s.Layout.Mode != RustHost.EfModeIcons;
        float w = rows ? _s.Layout.Width : _s.Layout.CellPx, h = rows ? _s.Layout.RowH : _s.Layout.CellPx;
        minX = _s.Layout.Direction == RustHost.HudDirLeft ? -w : 0f;
        minY = _s.Layout.Direction == RustHost.HudDirUp ? -h : 0f;
        maxX = minX + w; maxY = minY + h;
    }

    private static void DrawPlaceholder(VertexBatch b, GlyphAtlas atlas, float x0, float y0, float x1, float y1)
    {
        Fill(b, x0, y0, x1, y1, ListBg, 0.35f);
        Outline(b, x0, y0, x1, y1, Accent, 0.8f);
        HudPanelDraw.DrawFit(b, atlas, "Effects", x0 + 3f * Metrics.Scale, (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent,
                             x1 - x0 - 6f * Metrics.Scale, Tx2, 1f);
    }

    /// <summary>Icons mode: a tile with the flashing pulse, a thin remaining bar and the refresh count.</summary>
    private static void DrawCell(VertexBatch under, VertexBatch over, GlyphAtlas atlas, ref RustEfRow r,
                                 float x0, float y0, float x1, float y1)
    {
        float a = r.Alpha, s = Metrics.Scale;
        int nameLen = HudPanelDraw.Decode(_s.Str, r.Name.Off, r.Name.Len, _s.Name);
        bool noIcon = HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len).IsEmpty;
        HudPanelDraw.Tile(under, atlas, x0, y0, x1, y1, a, noIcon, _s.Name.AsSpan(0, nameLen));
        if (r.Hover > 0.01f) Fill(over, x0, y0, x1, y1, Hi, 0.18f * r.Hover * a);
        if ((r.Flags & RustHost.EfFlashing) != 0) HudPanelDraw.Glow(over, x0, y0, x1, y1, 0.35f + 0.65f * r.Pulse, Warn, a);
        HudPanelDraw.Glow(over, x0, y0, x1, y1, r.Glow, Ok, a);
        if ((r.Flags & RustHost.EfHasEstimate) != 0)
            HudPanelDraw.Bar(over, x0 + 2f, y1 - 2f - 3f * s, x1 - 2f, y1 - 2f, r.Progress,
                             (r.Flags & RustHost.EfOverdue) != 0 ? Warn : Accent2, a);
        if (r.Refreshes > 0 && y1 - y0 >= atlas.LineHeight * 1.2f)
        {
            int n = HudPanelDraw.Put(_s.Line, HudPanelDraw.Put(_s.Line, 0, "x"), r.Refreshes);
            HudPanelDraw.DrawRight(over, atlas, _s.Line.AsSpan(0, n), x1 - 2f * s, y0 + 1f * s + atlas.Ascent, Tx, a);
        }
    }

    /// <summary>List, Bars and Text: a line with the icon (not in Text), the name, the time column and, in Bars, a
    /// bar for the time left.</summary>
    private static void DrawRow(VertexBatch under, VertexBatch over, GlyphAtlas atlas, ref RustEfRow r, int mode,
                                float x0, float y0, float x1, float y1)
    {
        float a = r.Alpha, s = Metrics.Scale, h = y1 - y0;
        bool gone = (r.Flags & RustHost.EfExpired) != 0;
        if (r.Hover > 0.01f) Fill(over, x0, y0, x1, y1, Hi, 0.14f * r.Hover * a);
        if ((r.Flags & RustHost.EfFlashing) != 0) Fill(under, x0, y0, x1, y1, Warn, (0.08f + 0.17f * r.Pulse) * a);
        HudPanelDraw.Glow(over, x0, y0, x1, y1, r.Glow, Ok, a);
        int nameLen = HudPanelDraw.Decode(_s.Str, r.Name.Off, r.Name.Len, _s.Name);
        float textX = x0 + 3f * s;
        if (mode != RustHost.EfModeText)
        {
            float side = h - 4f * s;
            bool noIcon = HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len).IsEmpty;
            HudPanelDraw.Tile(under, atlas, x0 + 2f * s, y0 + 2f * s, x0 + 2f * s + side, y0 + 2f * s + side, a, noIcon,
                              _s.Name.AsSpan(0, nameLen));
            textX = x0 + 4f * s + side + 4f * s;
        }
        if (mode == RustHost.EfModeBars && (r.Flags & RustHost.EfHasEstimate) != 0)
            HudPanelDraw.Bar(under, textX, y0 + 2f * s, x1 - 2f * s, y1 - 2f * s, r.Progress,
                             (r.Flags & RustHost.EfOverdue) != 0 ? Warn : Accent2, 0.45f * a);
        float baseline = (y0 + y1) / 2f - atlas.LineHeight / 2f + atlas.Ascent;
        int n = TimeText(ref r, _s.Line, out int mark, out bool warn);
        float right = x1 - 4f * s, timeX = right;
        if (n > 0)
        {
            ReadOnlySpan<char> all = _s.Line.AsSpan(0, n);
            timeX = right - UiText.MeasureFigures(atlas, all);
            float pen = timeX;
            if (mark > 0) pen = UiText.DrawFigures(over, atlas, all[..mark], pen, baseline, Accent2, float.MaxValue, a);
            UiText.DrawFigures(over, atlas, all[mark..], pen, baseline, warn ? Warn : Tx2, float.MaxValue, a);
        }
        float penX = HudPanelDraw.DrawFit(over, atlas, _s.Name.AsSpan(0, nameLen), textX, baseline, timeX - 6f * s - textX,
                                          gone ? Tx3 : Tx, a);
        if (r.Refreshes > 0 && penX + 6f * s < timeX - 6f * s)
        {
            int k = HudPanelDraw.Put(_s.Line, HudPanelDraw.Put(_s.Line, 0, "x"), r.Refreshes);
            HudPanelDraw.DrawFit(over, atlas, _s.Line.AsSpan(0, k), penX + 6f * s, baseline, timeX - 12f * s - penX, Tx3, a);
        }
    }

    /// <summary>What the time column says: "~1:20" left when learned (a leading "~" marks the estimate), "+5s" past
    /// it, else how long it has been on, with "≥"-style "&gt;=" when the panel missed its start; "gone" for a ghost.
    /// <paramref name="mark"/> is the length of the leading marker drawn in the accent colour.</summary>
    private static int TimeText(ref RustEfRow r, Span<char> dst, out int mark, out bool warn)
    {
        mark = 0; warn = false;
        if ((r.Flags & RustHost.EfExpired) != 0) return HudPanelDraw.Put(dst, 0, "gone");
        if ((r.Flags & RustHost.EfHasEstimate) != 0)
        {
            if ((r.Flags & RustHost.EfOverdue) != 0)
            {
                warn = true;
                return HudPanelDraw.Duration(dst, HudPanelDraw.Put(dst, 0, "+"), r.AgeMs > r.ExpectedMs && (r.Flags & RustHost.EfEstFromFlash) == 0
                    ? r.AgeMs - r.ExpectedMs : 0);
            }
            mark = 1;
            return HudPanelDraw.Duration(dst, HudPanelDraw.Put(dst, 0, "~"), r.RemainingMs);
        }
        int at = 0;
        if ((r.Flags & RustHost.EfSinceKnown) == 0) { at = HudPanelDraw.Put(dst, 0, ">="); mark = at; }
        return HudPanelDraw.Duration(dst, at, r.AgeMs);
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

    /// <summary>The icons, between the tiles and the text.</summary>
    private static void DrawIcons(bool cells)
    {
        float s = Metrics.Scale;
        for (int i = 0; i < _s.N; i++)
        {
            ref RustEfRow r = ref _s.Rows[i];
            if ((r.Flags & RustHost.EfVisible) == 0 || r.Alpha <= 0.01f) continue;
            if (_s.Icons.Get(HudPanelDraw.Bytes(_s.Str, r.Icon.Off, r.Icon.Len)) is not string icon) continue;
            float rw = r.RectW * r.Scale, rh = r.RectH * r.Scale, off = UiChrome.PressOffset(true) * r.Press;
            float x0 = _s.Ax + r.RectX + (r.RectW - rw) / 2f + off, y0 = _s.Ay + r.RectY + (r.RectH - rh) / 2f + off;
            float alpha = r.Alpha * ((r.Flags & RustHost.EfExpired) != 0 ? 0.5f : 1f);
            ref RustEfFrame f = ref _s.F;
            if (cells) HudPanelDraw.Icon(icon, x0 + 2f, y0 + 2f, rw - 4f, rh - 4f, alpha, _s.Ax, _s.Ay, f.ClipX, f.ClipY, f.ClipW, f.ClipH);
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
        if (!Showing || _s.Ctx.Open || _s.Frame is { Active: true }) _s.Tip.Leave();
        else UpdateTip();
        GlyphAtlas? atlas = EffectsKnobs.Text.Face(TextRig.Atlas);
        if (atlas == null || _s.Tip.Alpha <= 0f) return;
        Skin? skin = _s.TipSkin.Begin(_s.Log, "");
        VertexBatch b = _s.TipBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _s.Tip.Draw(b, atlas, atlas.Ascent, C(PanelBg, 0xe6 / 255f), Hi, _s.Vw, _s.Vh, skin,
                    maxW: MathF.Max(Tooltip.MaxW, 300f * Metrics.Scale));
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>Points the tooltip at the hovered row; see the action queue's for the two-key text swap.</summary>
    private static void UpdateTip()
    {
        int at = IndexOf(_s.HoverId);
        if (at < 0) { _s.Tip.Leave(); _s.TipId = 0; return; }
        ref RustEfRow r = ref _s.Rows[at];
        long stamp = ((long)r.Flags << 40) ^ ((long)(r.AgeMs / 1000) << 20) ^ (r.RemainingMs / 1000) ^ ((long)r.Refreshes << 32)
                     ^ (EffectsKnobs.ShowIds.V ? 1L << 62 : 0L);
        if (r.Id != _s.TipId || stamp != _s.TipStamp || _s.TipKey == null)
        {
            _s.TipId = r.Id;
            _s.TipStamp = stamp;
            _s.TipKey = ReferenceEquals(_s.TipKey, _s.TipKeyA) ? _s.TipKeyB : _s.TipKeyA;
            string text = BuildTip(ref r);
            if (text.Length == 0) { _s.Tip.Leave(); return; }
            _s.Tip.Hover(_s.TipKey, text, _s.Ax + r.RectX, _s.Ay + r.RectY, _s.Ay + r.RectY + r.RectH);
            return;
        }
        _s.Tip.Hover(_s.TipKey, _s.Tip.Text, _s.Ax + r.RectX, _s.Ay + r.RectY, _s.Ay + r.RectY + r.RectH);
    }

    /// <summary>The tooltip, data only: the effect, how long it has been on ("≥" when the panel missed its start),
    /// refreshes, how long it has been flashing, time left or over with the runs and range it was learned from, and
    /// the row under <c>showids</c>. What ~ and ≥ mean lives in the wiki, not here.</summary>
    private static string BuildTip(ref RustEfRow row)
    {
        if (!RustHost.EffectsDetail(row.Id, out RustEfDetail d)) return "";
        ref RustEfRow r = ref d.Row;
        StringBuilder sb = _s.TipText.Clear();
        int name = HudPanelDraw.Decode(_s.Str, row.Name.Off, row.Name.Len, _s.Name);
        if (name > 0) sb.Append(_s.Name.AsSpan(0, name));
        else sb.Append("Effect ").Append(r.IconId);
        if ((r.Flags & RustHost.EfExpired) != 0) sb.Append("\nRan out");
        else HudPanelDraw.Duration(sb.Append((r.Flags & RustHost.EfSinceKnown) != 0 ? "\nOn " : "\nOn >="), r.AgeMs);
        if (r.Refreshes > 0) sb.Append("\nRefreshed ×").Append(r.Refreshes);
        if ((r.Flags & RustHost.EfFlashing) != 0)
        {
            sb.Append("\nFlashing");
            if ((r.Flags & RustHost.EfFlashStartSeen) != 0) HudPanelDraw.Duration(sb.Append(' '), r.FlashMs);
        }
        if ((r.Flags & RustHost.EfHasEstimate) != 0 && (r.Flags & RustHost.EfExpired) == 0)
        {
            bool flash = (r.Flags & RustHost.EfEstFromFlash) != 0;
            if ((r.Flags & RustHost.EfOverdue) == 0) HudPanelDraw.Duration(sb.Append("\n~"), r.RemainingMs).Append(" left");
            else if (!flash && r.AgeMs > r.ExpectedMs) HudPanelDraw.Duration(sb.Append("\n+"), r.AgeMs - r.ExpectedMs).Append(" over");
            else sb.Append("\nOverdue");
            if (flash && d.FlashLead.Count > 0) Basis(sb.Append(" ("), d.FlashLead);
            else if (!flash && d.Lifetime.Count > 0) Basis(HudPanelDraw.Duration(sb.Append(" (~"), r.ExpectedMs).Append(", "), d.Lifetime);
        }
        if (EffectsKnobs.ShowIds.V)
            sb.Append("\nids: effecticons.2da row ").Append(r.IconId).Append(", entry ").Append(r.Id).Append(", flags 0x").Append(r.Flags.ToString("X"));
        return sb.ToString();
    }

    private static void Basis(StringBuilder sb, in RustHudDurationStats st)
    {
        sb.Append(st.Count).Append(st.Count == 1 ? " run" : " runs");
        if (st.Count > 1) HudPanelDraw.Duration(HudPanelDraw.Duration(sb.Append(", "), st.MinMs).Append('–'), st.MaxMs);
        sb.Append(')');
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
        => _s.Armed && _s.N > 0 ? RustHost.EffectsHitTest(px - _s.Ax, py - _s.Ay) : 0;

    /// <summary>On the drag strip, or the preview tag past it (the header moves the panel unless it is locked).</summary>
    private static bool OnGrip(float px, float py)
        => _s.Head.Grip > 0f && _s.Win is Window w && px >= w.X && px < w.X + w.W && _s.Head.Holds(py);

    private static bool OnMouseButton(bool down, int button, int mx, int my)
    {
        if (_s.Frame is not WindowFrame frame || _s.Win is not Window win) return false;
        if (!down)
        {
            if (button != UiInputService.SdlButtonLeft) return false;
            return frame.Active && frame.Release();
        }
        if (!Showing) return false;
        uint id = RowAt(mx, my);
        if (button == UiInputService.SdlButtonLeft)
        {
            if (IsPager(id))
            {
                if (RustHost.EffectsPage(id == RustHost.HudHitPageNext ? 1 : -1) && EffectsKnobs.Sounds.V) UiSound.PlayButton();
                return true;
            }
            if (id != 0)
            {
                _s.Tip.Cut();
                if (RustHost.EffectsPress(id) != 0 && EffectsKnobs.Sounds.V) UiSound.PlayButton();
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
            if (_s.Armed && now != was) RustHost.EffectsHover(now);
            _s.HoverId = id;
        }
        _s.GripHot = Showing && OnGrip(mx, my);
        return false;
    }

    /// <summary>The wheel over a panel that scrolls or pages is the panel's; anywhere else, or on a panel that fits, it
    /// goes on to the game.</summary>
    private static bool OnMouseWheel(int dy)
    {
        if (!Showing || !Scrolls || _s.Ctx.Open || _s.Win is not Window w || !w.Contains(_s.Mx, _s.My)) return false;
        RustHost.EffectsWheel(-dy);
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
        _s.Tip.Cut();
    }

    // ---- the menu ----

    private static void OpenMenu(uint row, int mx, int my)
    {
        _s.Tip.Cut();
        _s.CtxRow = row;
        int at = IndexOf(row);
        // A preview row is a stand-in: it has no click to send and nothing worth hiding for real.
        bool live = at >= 0 && (_s.Rows[at].Flags & RustHost.EfExpired) == 0 && !_s.Previewing;
        var items = new System.Collections.Generic.List<CascadeItem>(12);
        if (live)
        {
            items.Add(new CascadeItem("Send click to server", tag: TagSend));
            items.Add(new CascadeItem("Hide this effect", tag: TagHide));
        }
        items.Add(new CascadeItem("Display mode", hasChildren: true, count: ModeNames[Math.Clamp(EffectsKnobs.Mode.V, 0, 3)], tag: TagModeMenu) { RuleAbove = live });
        items.Add(new CascadeItem("Order", hasChildren: true, count: SortNames[Math.Clamp(EffectsKnobs.Sort.V, 0, 3)], tag: TagSortMenu));
        items.Add(new CascadeItem("Direction", hasChildren: true, count: DirectionNames[Math.Clamp(EffectsKnobs.Direction.V, 0, 3)], tag: TagDirMenu));
        items.Add(new CascadeItem("Animation", hasChildren: true, count: HudPanelKnobs.AnimNames[Math.Clamp(EffectsKnobs.Motion.AnimStyle.V, 0, 4)], tag: TagAnimMenu));
        items.Add(new CascadeItem("When there are too many", hasChildren: true,
                                  count: HudPanelKnobs.OverflowNames[Math.Clamp(EffectsKnobs.Overflow.V, 0, 3)], tag: TagOverflowMenu));
        items.Add(new CascadeItem(EffectsKnobs.Preview.V ? "Stop preview" : "Preview", tag: TagPreview));
        items.Add(new CascadeItem("Show all hidden effects", disabled: string.IsNullOrWhiteSpace(EffectsKnobs.Hidden.V),
                                  count: _s.F.Hidden > 0 ? _s.F.Hidden.ToString() : "", tag: TagShowHidden));
        items.Add(new CascadeItem("Forget learned timings", tag: TagForget));
        items.Add(new CascadeItem(EffectsKnobs.Locked.V ? "Unlock position" : "Lock position", tag: TagLock));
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
        if (tag is TagModeMenu) _s.Ctx.OpenChild(level, row, Choices(ModeNames, EffectsKnobs.Mode.V, TagMode));
        else if (tag is TagSortMenu) _s.Ctx.OpenChild(level, row, Choices(SortNames, EffectsKnobs.Sort.V, TagSort));
        else if (tag is TagDirMenu) _s.Ctx.OpenChild(level, row, Choices(DirectionNames, EffectsKnobs.Direction.V, TagDir));
        else if (tag is TagAnimMenu) _s.Ctx.OpenChild(level, row, Choices(HudPanelKnobs.AnimNames, EffectsKnobs.Motion.AnimStyle.V, TagAnim));
        else if (tag is TagOverflowMenu) _s.Ctx.OpenChild(level, row, Choices(HudPanelKnobs.OverflowNames, EffectsKnobs.Overflow.V, TagOverflow));
    }

    private static CascadeItem[] Choices(string[] names, int current, int tagBase)
    {
        var items = new CascadeItem[names.Length];
        for (int i = 0; i < names.Length; i++)
            items[i] = new CascadeItem(i == current ? "• " + names[i] : names[i], tag: tagBase + i);
        return items;
    }

    private static void OnPick(object? tag)
    {
        if (tag is not int t) return;
        if (EffectsKnobs.Sounds.V) UiSound.PlaySelect();
        switch (t)
        {
            case TagSend: if (_s.CtxRow != 0) RustHost.EffectsPress(_s.CtxRow); break;
            case TagHide: HideRow(_s.CtxRow); break;
            case TagShowHidden: EffectsKnobs.Hidden.Set(""); break;
            case TagForget: ForgetLearned(); break;
            case TagLock: EffectsKnobs.Locked.Set(!EffectsKnobs.Locked.Own); break;
            case TagSettings: KnobPanelService.Open(EffectsKnobs.G); break;
            case TagPreview: EffectsKnobs.Preview.Set(!EffectsKnobs.Preview.V); break;
            case >= TagOverflow and < TagOverflow + 4: EffectsKnobs.Overflow.Set(t - TagOverflow); break;
            case >= TagAnim and < TagAnim + 5: EffectsKnobs.Motion.AnimStyle.Set(t - TagAnim); break;
            case >= TagSort and < TagSort + 4: EffectsKnobs.Sort.Set(t - TagSort); break;
            case >= TagDir and < TagDir + 4: EffectsKnobs.Direction.Set(t - TagDir); break;
            case >= TagMode and < TagMode + 4: EffectsKnobs.Mode.Set(t - TagMode); break;
        }
    }

    /// <summary>Appends the row's effecticons.2da id to <c>activeeffects.hidden</c>; the knob's change hook hands it to Rust.</summary>
    private static void HideRow(uint row)
    {
        int at = IndexOf(row);
        if (at < 0) return;
        uint icon = _s.Rows[at].IconId;
        string now = (EffectsKnobs.Hidden.V ?? "").Trim();
        EffectsKnobs.Hidden.Set(now.Length == 0 ? icon.ToString() : now + "," + icon);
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

        public bool WantsKey(int key) => _s.Armed && EffectsKnobs.Enabled.V && GameGate.InGame && KeyCode() == key;

        public void Fire(uint key, int sdlMods)
        {
            if (!_s.Armed || !GameGate.InGame || KeyCode() != (int)key || !KeyNames.ModsMatch(sdlMods, _s.KeyMods)) return;
            Toggle();
        }

        public void FireMouse(int button, int sdlMods) { }
    }

    private static int KeyCode()
    {
        string spec = EffectsKnobs.Key.V;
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
        string said = _s.SessionHidden ? "Effects panel hidden for this session" : "Effects panel shown";
        Notice.Show(_s.Log, said);
        return said;
    }
}
