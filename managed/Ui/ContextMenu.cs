using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>Configures a <see cref="CascadeMenu"/> from the player's unified context-menu (<c>radial.*</c>)
/// settings and returns the resolved <see cref="GlyphAtlas"/> and text outline halo.</summary>
internal delegate GlyphAtlas? ContextMenuConfigure(CascadeMenu menu, int vpW, int vpH, out float halo);

/// <summary>
/// Standardized themed context menu for CX windows and services. Automatically inherits every player
/// context-menu setting (<c>radial.size</c>, <c>radial.mode</c> Cascade/Drill, <c>radial.dwell</c>,
/// <c>radial.opacity</c>, <c>radial.anim</c>, <c>radial.animms</c>, <c>radial.font</c>/<c>typeface</c>/<c>outline</c>),
/// the active <see cref="Theme"/> look (<see cref="NativeChrome"/> vs. flat palette), automatic skin re-arming
/// on module switches, and full keyboard navigation (<see cref="CascadeMenu.Takes"/>).
/// </summary>
public sealed class ContextMenu
{
    private sealed class ProviderState
    {
        public ContextMenuConfigure? Configure;
        public Func<CascadeStyle>? Style;
    }

    private static readonly ProviderState _provider = new();

    /// <summary>Wired once by <c>RadialService</c> so every <see cref="ContextMenu"/> across CX follows
    /// the player's <c>radial.*</c> settings automatically without manual per-service wiring.</summary>
    internal static void RegisterThemeProvider(ContextMenuConfigure configure, Func<CascadeStyle> style)
    {
        _provider.Configure = configure;
        _provider.Style = style;
    }

    private struct Painter : ICascadeSink
    {
        public Skin? Skin;
        public Action<IconQuad>? DrawIcon;

        public readonly void Begin() => Skin?.Begin();

        public readonly void Paint(VertexBatch b, ReadOnlySpan<IconQuad> icons)
        {
            Skin?.Flush();
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
            for (int i = 0; i < icons.Length; i++)
            {
                IconQuad q = icons[i];
                if (DrawIcon != null) DrawIcon(q);
                else if (!string.IsNullOrEmpty(q.Resref))
                    TextRig.DrawIcon(q.Resref, q.X, q.Y, q.Size, q.Size, q.Alpha);
            }
        }
    }

    private readonly CascadeMenu _menu = new() { DragEnabled = false };
    private readonly ThemedSkin _skin = new();
    private VertexBatch? _batch;
    private GlyphAtlas? _atlas;
    private float _halo;
    private int _atlasEpoch = -1;
    private Action<object?>? _onPick;
    private Action<int, int, object?>? _onExpand;
    private Action? _onClosed;
    private bool _active;

    /// <summary>Optional custom icon renderer for engine icon handles; defaults to <see cref="TextRig.DrawIcon"/>.</summary>
    public Action<IconQuad>? DrawIcon;

    public bool Open => _menu.Open;
    public bool Contains(float px, float py) => _menu.Open && _menu.Contains(px, py);

    /// <summary>Underlying menu geometry (for self-checks and tests).</summary>
    internal CascadeMenu Inner => _menu;

    /// <summary>Open the context menu at (<paramref name="x"/>, <paramref name="y"/>) with the player's
    /// live context-menu settings and theme applied automatically. Returns false if no font atlas is ready
    /// or <paramref name="items"/> is empty.</summary>
    public bool OpenAt(
        CascadeItem[] items,
        float x,
        float y,
        int vpW,
        int vpH,
        Action<object?> onPick,
        Action<int, int, object?>? onExpand = null,
        Action? onClosed = null)
    {
        if (items == null || items.Length == 0) return false;
        GlyphAtlas? atlas = ResolveConfigured(vpW, vpH, out float halo);
        if (atlas == null) return false;

        _atlas = atlas;
        _halo = halo;
        _atlasEpoch = TextRig.AtlasEpoch;
        _onPick = onPick;
        _onExpand = onExpand;
        _onClosed = onClosed;
        _active = true;
        _menu.DragEnabled = false;
        _menu.OpenAt(items, x, y, atlas, vpW, vpH);
        return true;
    }

    /// <summary>Answer a submenu expansion callback by opening <paramref name="items"/> beside
    /// (<paramref name="level"/>, <paramref name="row"/>).</summary>
    public bool OpenChild(int level, int row, CascadeItem[] items)
        => _menu.OpenChild(level, row, items);

    public void Close()
    {
        bool wasActive = _active || _menu.Open;
        _active = false;
        if (_menu.Open) _menu.Close();
        var closed = _onClosed;
        _onPick = null;
        _onExpand = null;
        _onClosed = null;
        if (wasActive) closed?.Invoke();
    }

    public void Rearm() => _skin.Rearm();

    public bool MouseMove(int x, int y)
    {
        if (!_menu.Open) return false;
        _menu.MouseMove(x, y);
        return _menu.Contains(x, y);
    }

    public bool MouseButton(bool down, int btn, int x, int y)
    {
        if (!_menu.Open) return false;
        CascadeAction act = down ? _menu.MouseDown(x, y, btn) : _menu.MouseUp();
        Handle(act);
        return true;
    }

    public bool MouseWheel(int dy)
    {
        if (!_menu.Open) return false;
        return _menu.MouseWheel(dy);
    }

    public bool Key(uint sdlKey, int mods = 0)
    {
        if (!_menu.Open || !_menu.TakesKey(sdlKey, mods)) return false;
        Handle(_menu.Key(sdlKey, mods));
        return true;
    }

    /// <summary>Tick dwell/animations and draw the open menu using the active <see cref="Theme"/> and
    /// live context-menu settings. Zero-alloc on steady frames.</summary>
    public void Draw(ExtenderLog? log, int vpW, int vpH)
    {
        if (!_menu.Open) return;

        // Re-resolve atlas & outline if the font sheet re-baked while open.
        if (_atlas == null || _atlasEpoch != TextRig.AtlasEpoch)
        {
            _atlas = ResolveConfigured(vpW, vpH, out _halo);
            _atlasEpoch = TextRig.AtlasEpoch;
            if (_atlas == null) { Close(); return; }
        }

        CascadeAction tick = _menu.Tick(Environment.TickCount64);
        if (tick.Kind != CascadeActionKind.None) Handle(tick);
        if (!_menu.Open) return;

        GlyphAtlas atlas = _atlas;
        _batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        _batch.Reset(atlas.SolidU, atlas.SolidV);
        _batch.Outline = _halo;

        CascadeStyle style = CurrentStyle();
        var paint = new Painter
        {
            Skin = _skin.ArmOnly(log),
            DrawIcon = DrawIcon,
        };
        _menu.Render(ref paint, _batch, atlas, atlas.Ascent, in style, paint.Skin);
    }

    private GlyphAtlas? ResolveConfigured(int vpW, int vpH, out float halo)
    {
        if (_provider.Configure is { } cfg)
            return cfg(_menu, vpW, vpH, out halo);
        _menu.Scale = 1f;
        _menu.DwellMs = CascadeMenu.DefaultDwellMs;
        _menu.Drill = false;
        _menu.HotkeyMode = RustHost.RadialHotkeysOff;
        halo = 0f;
        return TextRig.Atlas;
    }

    internal static CascadeStyle CurrentStyle()
    {
        if (_provider.Style is { } style) return style();
        CascadeStyle st = CascadeStyle.Current;
        st.NowMs = Environment.TickCount64;
        return st;
    }

    private void Handle(CascadeAction act)
    {
        int itemsLen = act.Level >= 0 && act.Level < _menu.Depth ? _menu.Level(act.Level).Items.Length : 0;
        var routed = (CascadeActionKind)RustHost.UiContextMenuRoute((byte)act.Kind, act.Level, _menu.Depth, act.Row, itemsLen);
        switch (routed)
        {
            case CascadeActionKind.CloseAll:
                Close();
                break;
            case CascadeActionKind.Activate:
            {
                CascadeItem item = _menu.Level(act.Level).Items[act.Row];
                var pick = _onPick;
                Close();
                pick?.Invoke(item.Tag);
                break;
            }
            case CascadeActionKind.RequestChildren:
            {
                CascadeItem item = _menu.Level(act.Level).Items[act.Row];
                _onExpand?.Invoke(act.Level, act.Row, item.Tag);
                break;
            }
        }
    }

    /// <summary>Off-device self-check verifying provider propagation (scale, drill mode, dwell, style,
    /// keyboard navigation, and pick dispatch).</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ContextMenu.SelfCheck");
        var prevCfg = _provider.Configure;
        var prevStyle = _provider.Style;
        try
        {
            var atlas = new GlyphAtlas { LineHeight = 20, Ascent = 15, SpaceAdvance = 4f };
            atlas.SetTestGlyph(' ', 4f);
            for (char ch = 'A'; ch <= 'z'; ch++) atlas.SetTestGlyph(ch, 8f);
            bool cfgCalled = false;
            RegisterThemeProvider(
                (CascadeMenu m, int w, int h, out float halo) =>
                {
                    cfgCalled = true;
                    m.Scale = 1.5f;
                    m.Drill = true;
                    m.DwellMs = 110;
                    m.HotkeyMode = RustHost.RadialHotkeysAll;
                    halo = 1.25f;
                    return atlas;
                },
                () =>
                {
                    CascadeStyle st = CascadeStyle.Current;
                    st.Alpha = 0.75f;
                    st.AnimMs = 80;
                    st.NowMs = 1234;
                    return st;
                });

            var cm = new ContextMenu();
            object? picked = null;
            bool closed = false;
            var items = new[] { new CascadeItem("First", tag: "a"), new CascadeItem("Second", tag: "b") };
            check.Expect(cm.OpenAt(items, 100f, 100f, 1920, 1080, t => picked = t, onClosed: () => closed = true),
                         "ContextMenu.OpenAt succeeds with registered theme provider");
            check.Expect(cfgCalled && MathF.Abs(cm.Inner.Scale - 1.5f) < 1e-4f && cm.Inner.Drill
                         && cm.Inner.DwellMs == 110 && !cm.Inner.DragEnabled,
                         "ContextMenu automatically applies provider scale, drill mode, dwell, and disables row drag");

            CascadeStyle st = CurrentStyle();
            check.Expect(MathF.Abs(st.Alpha - 0.75f) < 1e-4f && st.AnimMs == 80,
                         "ContextMenu.CurrentStyle reflects provider opacity and animation duration");

            // Matches RadialService: arrow keys pass through to the game (not swallowed); Enter/Esc are taken.
            check.Expect(!cm.Key(0x40000051), "arrow keys pass through to the game (matching RadialService)");
            float row1Y = cm.Inner.RowTop(0, 1) + 2f;
            cm.MouseMove((int)(cm.Inner.Level(0).X + 8f), (int)row1Y);
            check.Expect(cm.Key(0x0D), "Enter activates the hovered row");
            check.Expect(!cm.Open && Equals(picked, "b") && closed,
                         "Enter activation dispatches chosen tag and closes cleanly");

            // Escape closes without firing pick
            picked = null; closed = false;
            cm.OpenAt(items, 100f, 100f, 1920, 1080, t => picked = t, onClosed: () => closed = true);
            check.Expect(cm.Key(0x1B) && !cm.Open && picked == null && closed,
                         "Escape closes cleanly without firing pick");

            // Provider-propagated number hotkeys work globally across every ContextMenu consumer; Ctrl+1 passes through.
            picked = null; closed = false;
            cm.OpenAt(items, 100f, 100f, 1920, 1080, t => picked = t, onClosed: () => closed = true);
            check.Expect(cm.Inner.ShowHotkeys && !cm.Key('1', 0x40) && cm.Open,   // not-an-offset: KMOD_LCTRL
                         "Ctrl+1 passes through without closing ContextMenu");
            check.Expect(cm.Key('2', 0) && !cm.Open && Equals(picked, "b") && closed,
                         "Hotkey 2 activates the second row and closes ContextMenu");
        }
        finally
        {
            _provider.Configure = prevCfg;
            _provider.Style = prevStyle;
        }
        log.Info(check.Ok ? "ContextMenu.SelfCheck: passed" : "ContextMenu.SelfCheck: FAILED");
    }
}
