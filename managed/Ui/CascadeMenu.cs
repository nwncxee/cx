using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>One row of a cascade level: a label, an optional engine-texture icon (resref, "" for none, or an owner-
/// minted <see cref="IconHandle"/> for an icon the owner resolves itself, such as a composite item icon), a
/// uses-left count ("" for none), a submenu mark, and the owner's handle. The owner builds and owns the arrays.</summary>
public struct CascadeItem
{
    public string Label;
    public string Icon;
    /// <summary>Opaque to the widget: non-zero means the row has an icon the owner draws from this handle (reported
    /// back as <see cref="IconQuad.Handle"/>) instead of from <see cref="Icon"/>.</summary>
    public IntPtr IconHandle;
    public bool Disabled;
    public bool HasChildren;
    /// <summary>The row starts a group: under a <see cref="CascadeStyle.Rows"/> look, a rule is drawn along its top.</summary>
    public bool RuleAbove;
    public string Count;
    public object? Tag;

    public CascadeItem(string label, string icon = "", bool disabled = false, bool hasChildren = false, string count = "", object? tag = null)
    { Label = label; Icon = icon; Disabled = disabled; HasChildren = hasChildren; Count = count; Tag = tag; }
}

/// <summary>A list row's geometry, in px: the stripe down its left, where its icon starts (<see cref="Lead"/>), how far the
/// icon stands in from the row's top and bottom, the gap before the label, and the room left after the longest label.</summary>
public readonly record struct CascadeRowLayout(float Stripe, float Lead, float IconInset, float Gap, float Trail);

public enum CascadeActionKind { None, Activate, RequestChildren, Context, CloseAll, Drop }

/// <summary>What an input did: nothing; a leaf picked (on the release of an undragged left press); a submenu row
/// wants its children (the owner materializes them and calls <see cref="CascadeMenu.OpenChild"/>); a right-button
/// press on a row; the menu closed itself; or a row was dragged and dropped -- <see cref="Level"/>/<see cref="Row"/>
/// the source, <see cref="ToLevel"/>/<see cref="ToIndex"/> the gap it landed in (0..n, before row ToIndex).</summary>
public readonly struct CascadeAction
{
    public readonly CascadeActionKind Kind;
    public readonly int Level, Row, ToLevel, ToIndex;
    private CascadeAction(CascadeActionKind kind, int level, int row, int toLevel = -1, int toIndex = -1)
    { Kind = kind; Level = level; Row = row; ToLevel = toLevel; ToIndex = toIndex; }
    public static readonly CascadeAction None = default;
    public static readonly CascadeAction CloseAll = new(CascadeActionKind.CloseAll, -1, -1);
    public static CascadeAction Activate(int level, int row) => new(CascadeActionKind.Activate, level, row);
    public static CascadeAction RequestChildren(int level, int row) => new(CascadeActionKind.RequestChildren, level, row);
    public static CascadeAction Context(int level, int row) => new(CascadeActionKind.Context, level, row);
    public static CascadeAction Drop(int level, int row, int toLevel, int toIndex) => new(CascadeActionKind.Drop, level, row, toLevel, toIndex);
}

/// <summary>A visible icon square for the owner's texture pass (the widget draws no textures itself).</summary>
public readonly struct IconQuad
{
    public readonly string Resref;
    /// <summary>The row's <see cref="CascadeItem.IconHandle"/>, carried through untouched; zero = draw <see cref="Resref"/>.</summary>
    public readonly IntPtr Handle;
    public readonly float X, Y, Size, Alpha;
    public IconQuad(string resref, float x, float y, float size, float alpha, IntPtr handle = default)
    { Resref = resref; Handle = handle; X = x; Y = y; Size = size; Alpha = alpha; }
}

/// <summary>The cascade's look for one draw: the fills as RGBA, the text colour (RGB + alpha, as
/// <see cref="UiText.Draw"/> takes them), and the open animation (<see cref="AnimMs"/> 0 = none) against the
/// owner's clock.</summary>
public struct CascadeStyle
{
    public (float r, float g, float b, float a) Bg, Frame, Hover;
    public uint TextRgb;
    public float TextAlpha;
    /// <summary>Whole-menu multiplier on every alpha.</summary>
    public float Alpha;
    public int AnimMs;
    public long NowMs;
    /// <summary>Each row drawn as a list row of its own: <see cref="RowFill"/> with a <see cref="StripePx"/> stripe of
    /// <see cref="RowStripe"/> down its left and a <see cref="RowEdge"/> outline; a hovered one takes <see cref="Hover"/>
    /// and <see cref="HoverEdge"/>, and a group's first row a <see cref="Rule"/> along its top.</summary>
    public bool Rows;
    public (float r, float g, float b, float a) RowFill, RowEdge, RowStripe, HoverEdge, Rule;
    public float StripePx;

    /// <summary>A knob swatch (RRGGBBAA) as the fill tuple.</summary>
    public static (float r, float g, float b, float a) Rgba(uint c)
        => (((c >> 24) & 0xFF) / 255f, ((c >> 16) & 0xFF) / 255f, ((c >> 8) & 0xFF) / 255f, (c & 0xFF) / 255f);

    /// <summary>The current <see cref="Theme"/>, no animation.</summary>
    public static CascadeStyle Current => new()
    {
        Bg = Rgba(Theme.Rgba(Role.ListBg, 0xfa)), Frame = Rgba(Theme.Rgba(Role.Tx2)), Hover = Rgba(Theme.Rgba(Role.Selected)),
        TextRgb = Theme.Rgb(Role.Tx), TextAlpha = Theme.AlphaF(Role.Tx), Alpha = 1f,
    };
}

/// <summary>An owner's draw calls for a <see cref="CascadeMenu"/>: its skin pass opened, then one batch and the icons
/// that go over it painted.</summary>
public interface ICascadeSink
{
    void Begin();
    void Paint(VertexBatch b, ReadOnlySpan<IconQuad> icons);
}

/// <summary>One open list of the cascade: its rows, its viewport (<see cref="List"/> is the rect), the hovered
/// row, the parent row it hangs off (-1 at the root), and when it first drew (-1 until then).</summary>
public sealed class CascadeLevel
{
    public long OpenedMs = -1;
    public CascadeItem[] Items = Array.Empty<CascadeItem>();
    public readonly ScrollColumn List = new();
    public int Hover = -1;
    public int ParentRow = -1;
    /// <summary>Any row carries an icon, so the icon column is laid out.</summary>
    public bool HasIcons;
    /// <summary>Submenu mark codepoint: U+203A, or '&gt;' when the face lacks it.</summary>
    public int Mark = '>';
    /// <summary>Drill mode (<see cref="CascadeMenu.Drill"/>): the level carries a Back band above its rows, labelled
    /// with the parent row it came from; the band's height is the row height.</summary>
    public bool HasBack;
    public string BackLabel = "";
    public bool BackHover;
    /// <summary>A drag from another level may drop into this one (the host sets it on a level it owns the rows of,
    /// e.g. a folder list); the root always accepts outside drill mode.</summary>
    public bool DropTarget;
    public float X => List.X;
    public float Y => List.Y;
    public float W => List.W;
    public float H => List.H;
    /// <summary>Top of the whole level: the Back band's when it has one, else the rows'.</summary>
    public float Top(float itemH) => HasBack ? List.Y - itemH : List.Y;
    public bool InBack(float mx, float my, float itemH) => HasBack && mx >= List.X && mx < List.X + List.W && my >= List.Y - itemH && my < List.Y;
}

/// <summary>
/// A nested dropdown with an icon column: a root list opened at a point, then child lists opened beside the
/// parent row that owns them, flipped to the parent's left and clamped at the viewport edge. Children are lazy --
/// a submenu row yields <see cref="CascadeActionKind.RequestChildren"/> and the owner answers with
/// <see cref="OpenChild"/>. Pure: pixels and keys in, actions out; icons come back as rects for the owner to draw.
/// </summary>
public sealed partial class CascadeMenu
{
    /// <summary>Rows a level shows at most before it scrolls.</summary>
    public const int MaxVisible = 12;
    /// <summary>Nesting ceiling; a deeper <see cref="OpenChild"/> is refused. ponytail: vanilla's radial is 3 deep;
    /// the level pool and the icon buffer size off this one const, so raising it is the whole upgrade.</summary>
    public const int MaxDepth = 8;
    /// <summary>Default hover dwell before a submenu row asks for its children.</summary>
    public const long DefaultDwellMs = 250;
    /// <summary>Hover dwell before a submenu row asks for its children; 0 = the first Tick after the hover.</summary>
    public long DwellMs = DefaultDwellMs;
    /// <summary>Alpha multiplier of a disabled row.</summary>
    public const float DisabledAlpha = 0.4f;
    /// <summary>Alpha multipliers of the row being dragged and of its ghost label at the pointer.</summary>
    public const float DragSourceAlpha = 0.5f, GhostAlpha = 0.85f;
    /// <summary>Half-thickness of the drop-gap line, in design px.</summary>
    private const float GapLinePx = 1f;
    private const int LeftButton = 1;
    /// <summary>How far a list slides as it fades in: the root from above, a child from its parent's edge.</summary>
    public float SlidePx => 8f * S;
    private const uint KeyRight = 0x4000004F, KeyLeft = 0x40000050, KeyDown = 0x40000051, KeyUp = 0x40000052;  // not-an-offset: SDL key/event code
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeyKpEnter = 0x40000058;  // not-an-offset: SDL key/event code
    /// <summary>Back mark: U+2039, or '&lt;' when the face lacks it.</summary>
    private const int BackMark = 0x2039;  // not-an-offset: a Unicode codepoint
    private const int RightButton = 3;

    /// <summary>This menu's size over the UI scale (the radial menu's Size setting); 1 for every other menu. Set before
    /// <see cref="OpenAt"/>: it scales the pads, insets, widths and travel, and the face it is handed carries the text.</summary>
    public float Scale = 1f;
    /// <summary>The design px multiplier: the UI scale times <see cref="Scale"/>.</summary>
    private float S => Metrics.Scale * Scale;

    public float Pad => 4f * S;
    /// <summary>Pointer travel from a left press that turns it into a row drag.</summary>
    public float DragPx => 4f * S;
    /// <summary>The dragged row's ghost label sits this far right of the pointer.</summary>
    private float GhostDx => 12f * S;
    /// <summary>Widest level; longer labels clip.</summary>
    public float MaxW => 360f * S;
    /// <summary>Inset of the icon square inside its row-height cell.</summary>
    public float IconInset => 2f * S;
    /// <summary>Keycap badge box size (homogeneous linear in <see cref="S"/> and <see cref="ItemH"/> so radial scaling stays exact while framing the digit cleanly at any font size).</summary>
    private float BadgeSize => MathF.Max(16f * S, ItemH - 4f * S);
    private static readonly string[] HotkeyLabels = { "1", "2", "3", "4", "5", "6", "7", "8", "9" };
    /// <summary>Narrowest level, in row heights, so a list of one-letter labels still reads as a menu.</summary>
    private const float MinWRows = 4f;

    private readonly CascadeLevel[] _lv = new CascadeLevel[MaxDepth];
    private readonly IconQuad[] _icons = new IconQuad[MaxDepth * (MaxVisible + 1)];
    private int _iconN;
    private GlyphAtlas? _atlas;
    private float _vpW, _vpH, _mx, _my;
    private RustCascadeDwellState _dwell = RustCascadeDwellState.Initial;
    private int _pressLevel = -1, _pressRow = -1;
    private float _pressX, _pressY;

    /// <summary>Off, a left press never becomes a row drag (the owner's layout is locked); a click still activates.</summary>
    public bool DragEnabled = true;
    /// <summary>Number-key activation mode (<see cref="RustHost.RadialHotkeysOff"/>, <see cref="RustHost.RadialHotkeysAll"/>,
    /// or <see cref="RustHost.RadialHotkeysNumpad"/>). Set by <see cref="ContextMenu"/> / <c>ConfigureCascade</c> so every
    /// CX context menu shares the same 1-9 keycap badges and keyboard hotkeys automatically.</summary>
    public byte HotkeyMode;
    /// <summary>Show subtle 1-9 keycap badges on actionable rows of the menu (true whenever <see cref="HotkeyMode"/> is enabled).</summary>
    public bool ShowHotkeys
    {
        get => HotkeyMode != RustHost.RadialHotkeysOff;
        set => HotkeyMode = value ? RustHost.RadialHotkeysAll : RustHost.RadialHotkeysOff;
    }
    /// <summary>Drill-down mode: a child replaces its parent in place, under a Back band that returns to it (rows,
    /// scroll and hover kept); only the deepest level shows, takes input and reports icons. Submenu rows open on the
    /// click's release, never on the dwell (the pointer would land on the new list and descend again), and a drag
    /// drops in the row's own list only. Set before <see cref="OpenAt"/>.</summary>
    public bool Drill;
    /// <summary>A row drag is in progress (not the scroll thumb: that is <see cref="Dragging"/>). Hover, the dwell
    /// and level closes all hold while it runs.</summary>
    public bool RowDrag { get; private set; }
    /// <summary>The drop target while <see cref="RowDrag"/>: the level under the pointer (-1 = none, a release
    /// cancels) and the gap index in it, 0..n.</summary>
    public int DropLevel { get; private set; } = -1;
    public int DropIndex { get; private set; }

    public CascadeMenu() { for (int i = 0; i < MaxDepth; i++) _lv[i] = new CascadeLevel(); }

    /// <summary>Open levels; 0 when closed.</summary>
    public int Depth { get; private set; }
    public bool Open => Depth > 0;
    /// <summary>Row height, set at <see cref="OpenAt"/>: the face's line height plus <see cref="Pad"/> each side.</summary>
    public float ItemH { get; private set; }
    /// <summary>A row height the owner sets, in px; 0 sizes rows to the face.</summary>
    public float FixedItemH;
    /// <summary>A list row's geometry the owner sets, in px; null lays rows out from the face.</summary>
    public CascadeRowLayout? Row;
    /// <summary>Labels drawn with every glyph on a whole pixel, as a NUI skin's <c>pixel_snap</c> draws them.</summary>
    public bool SnapText;
    /// <summary>Extra px between a label's glyphs, as a NUI skin's <c>spacing_h</c> puts them.</summary>
    public float TextSpacing;
    public CascadeLevel Level(int i) => _lv[i];
    /// <summary>Icon squares fully inside their level band as of the last <see cref="Draw"/>.</summary>
    public ReadOnlySpan<IconQuad> Icons => new(_icons, 0, _iconN);

    /// <summary>Open the root at a point (the cursor), clamped into the viewport; the face sizes every level.</summary>
    public void OpenAt(CascadeItem[] items, float x, float y, GlyphAtlas atlas, float viewportW, float viewportH)
    {
        _atlas = atlas; _vpW = viewportW; _vpH = viewportH;
        ItemH = FixedItemH > 0f ? FixedItemH : atlas.LineHeight + 2f * Pad;
        long opened = Depth > 0 ? _lv[0].OpenedMs : -1;   // a re-layout of an open root does not re-animate
        Depth = 0;
        Place(_lv[0], Layout(_lv[0], items), x, y, -1);
        _lv[0].OpenedMs = opened;
        Depth = 1;
        ResetDwell();
    }

    /// <summary>The owner's answer to a RequestChildren: open <paramref name="items"/> beside row
    /// <paramref name="row"/> of <paramref name="level"/>, closing every deeper level first (a sibling's child
    /// closes when another opens). False when refused (closed, bad row, or at <see cref="MaxDepth"/>).</summary>
    public bool OpenChild(int level, int row, CascadeItem[] items)
    {
        if (!Open || (uint)level >= (uint)Depth || !RustHost.UiCascadeCanOpenChild(Depth, level, row, _lv[level].Items.Length)) return false;
        long opened = level + 1 < Depth && _lv[level + 1].ParentRow == row ? _lv[level + 1].OpenedMs : -1;
        CloseTo(level);
        var parent = _lv[level];
        parent.Hover = row;
        var child = _lv[level + 1];
        float w = Layout(child, items, Drill);
        if (Drill)
        {
            string back = parent.Items[row].Label ?? "";
            float bw = Pad + (_atlas!.TryGet(BackMarkOf(_atlas), out Glyph bg) ? bg.Advance : 0f) + Pad + UiText.Measure(_atlas, back) + Pad;
            if (bw > w) w = bw > MaxW ? MaxW : bw;
            if (_vpW > 0f && w > _vpW) w = _vpW;
            Place(child, w, parent.X, parent.Top(ItemH), row, back);
        }
        else
        {
            float x = RustHost.UiCascadePlaceChildX(parent.X, parent.W, w, _vpW);
            Place(child, w, x, RowTop(level, row), row);
        }
        child.OpenedMs = opened;
        Depth = level + 2;
        ResetDwell();
        return true;
    }

    private int MaxVisibleFor(bool hasBack)
        => RustHost.UiCascadeMaxVisible(_vpH, ItemH, hasBack);

    /// <summary>Place a laid-out level with its top-left at the point, clamped into the viewport; a
    /// <paramref name="back"/> label puts a Back band above the rows.</summary>
    private void Place(CascadeLevel lv, float w, float x, float y, int parentRow, string? back = null)
    {
        int n = lv.Items.Length;
        RustUiRectF rect = RustHost.UiCascadePlaceLevel(x, y, w, n, ItemH, _vpW, _vpH, back != null);
        lv.List.Reset();
        lv.List.SetRect(rect.X, rect.Y, rect.W, rect.H);
        lv.List.ContentH = n * ItemH;
        lv.Hover = -1; lv.ParentRow = parentRow; lv.OpenedMs = -1;
        lv.HasBack = back != null; lv.BackLabel = back ?? ""; lv.BackHover = false; lv.DropTarget = false;
    }

    private static int BackMarkOf(GlyphAtlas atlas) => atlas.TryGet(BackMark, out _) ? BackMark : '<';

    private static bool HasIcon(in CascadeItem it) => it.IconHandle != IntPtr.Zero || !string.IsNullOrEmpty(it.Icon);

    private static int LeadOf(CascadeItem[] items)
    {
        int n = 0;
        while (n < items.Length && items[n].Tag == null) n++;
        return n;
    }

    private float BadgeCol(CascadeItem[] items)
        => ShowHotkeys && Row == null && LeadOf(items) < items.Length ? BadgeSize + Pad : 0f;

    /// <summary>Measure a level: optional hotkey badge, icon column, widest label + count + mark, the gutter when it scrolls. Cold.</summary>
    private float Layout(CascadeLevel lv, CascadeItem[] items, bool hasBack = false)
    {
        var atlas = _atlas!;
        lv.Items = items;
        lv.HasIcons = false;
        for (int i = 0; i < items.Length; i++) if (HasIcon(in items[i])) { lv.HasIcons = true; break; }
        lv.Mark = atlas.TryGet(0x203A, out Glyph mg) ? 0x203A : '>';
        float markW = atlas.TryGet(lv.Mark, out mg) ? mg.Advance : 0f;
        float w = 0f, iconCol = lv.HasIcons ? ItemH : 0f, badgeCol = BadgeCol(items);
        int lead = ShowHotkeys && Row == null ? LeadOf(items) : 0;
        for (int i = 0; i < items.Length; i++)
        {
            ref CascadeItem it = ref items[i];
            float bCol = i >= lead ? badgeCol : 0f;
            float rw = Row is { } row
                ? row.Lead + (lv.HasIcons ? ItemH - 2f * row.IconInset + row.Gap : 0f) + UiText.Measure(atlas, it.Label ?? "", TextSpacing) + row.Trail
                : bCol + iconCol + Pad + UiText.Measure(atlas, it.Label ?? "") + Pad;
            if (!string.IsNullOrEmpty(it.Count)) rw += UiText.Measure(atlas, it.Count) + Pad;
            if (it.HasChildren) rw += markW + Pad;
            if (rw > w) w = rw;
        }
        if (items.Length > MaxVisibleFor(hasBack)) w += Theme.IsNative ? NativeChrome.BarWidth(Metrics.Scale) : ScrollColumn.BarW;
        if (Row == null && w < MinWRows * ItemH) w = MinWRows * ItemH;
        if (Row != null) w = MathF.Ceiling(w);
        float cap = _vpW > 0f ? MathF.Min(MaxW, _vpW) : MaxW;
        return w > cap ? cap : w;
    }

    /// <summary>Keep levels 0..<paramref name="level"/>, close the rest.</summary>
    public void CloseTo(int level)
    {
        int keep = RustHost.UiCascadeCloseTo(Depth, level);
        for (int i = keep; i < Depth; i++) { _lv[i].List.MouseUp(); _lv[i].Hover = -1; _lv[i].BackHover = false; _lv[i].Items = Array.Empty<CascadeItem>(); }
        if (keep < Depth) Depth = keep;
        if (_dwell.Level >= Depth) ResetDwell();
    }

    /// <summary>Close every level. The widget calls this itself only for
    /// <see cref="CascadeActionKind.CloseAll"/>; after Activate or Context the owner decides.</summary>
    public void Close() { CloseTo(-1); _iconN = 0; ResetDwell(); ResetPress(); }

    private void ResetPress() { _pressLevel = -1; _pressRow = -1; RowDrag = false; DropLevel = -1; }

    private void ResetDwell() => RustHost.UiCascadeDwellReset(ref _dwell);

    /// <summary>Screen top of a row (may lie outside its level while scrolled).</summary>
    public float RowTop(int level, int row) => _lv[level].List.ToScreen(row * ItemH);

    public bool Contains(float mx, float my) => LevelAt(mx, my) >= 0;

    /// <summary>Deepest open level under the point, or -1. In drill mode only the deepest level (its Back band
    /// included) is under anything.</summary>
    public int LevelAt(float mx, float my)
    {
        if (!Open) return -1;
        if (Drill) { var top = _lv[Depth - 1]; return top.List.Contains(mx, my) || top.InBack(mx, my, ItemH) ? Depth - 1 : -1; }
        for (int i = Depth - 1; i >= 0; i--) if (_lv[i].List.Contains(mx, my)) return i;
        return -1;
    }

    /// <summary>The deepest level's Back band is under the point (drill mode).</summary>
    private bool BackAt(float mx, float my) => Drill && Open && _lv[Depth - 1].InBack(mx, my, ItemH);

    /// <summary>Row of <paramref name="level"/> under the point (the gutter excluded), or -1.</summary>
    public int ItemAt(int level, float mx, float my)
    {
        var lv = _lv[level];
        if (!lv.List.Contains(mx, my) || lv.List.OverBar(mx, my)) return -1;
        return RustHost.UiCascadeItemAt(lv.List.ToContent(my), ItemH, lv.Items.Length);
    }

    /// <summary>Motion: a thumb drag, a row drag (armed by a left press, started past <see cref="DragPx"/>: the drop
    /// gap tracks the pointer, nothing else moves), else hover in the level under the pointer (deeper hovers clear,
    /// shallower ones keep, so the row owning an open child stays lit). True when something to redraw changed.</summary>
    public bool MouseMove(float mx, float my)
    {
        if (!Open) return false;
        _mx = mx; _my = my;
        for (int i = 0; i < Depth; i++) if (_lv[i].List.MouseMove(mx, my)) return true;
        if (_pressLevel >= 0 && _pressRow != BackRow && !RowDrag && DragEnabled && (MathF.Abs(mx - _pressX) > DragPx || MathF.Abs(my - _pressY) > DragPx)) RowDrag = true;
        if (RowDrag)
        {
            int at = LevelAt(mx, my);
            bool isTarget = at > 0 && _lv[at].DropTarget;
            DropLevel = RustHost.UiCascadeDropTarget(at, _pressLevel, Drill, isTarget);
            if (DropLevel >= 0)
            {
                var dl = _lv[DropLevel];
                DropIndex = RustHost.UiCascadeDropGap(dl.List.ToContent(my), ItemH, dl.Items.Length);
            }
            return true;
        }
        int l = LevelAt(mx, my);
        if (l < 0) { ResetDwell(); return SetBackHover(false); }
        int row = ItemAt(l, mx, my);
        bool changed = SetBackHover(BackAt(mx, my));
        for (int i = l + 1; i < Depth; i++) if (_lv[i].Hover != -1) { _lv[i].Hover = -1; changed = true; }
        if (_lv[l].Hover != row) { _lv[l].Hover = row; changed = true; }
        RustHost.UiCascadeDwellHover(ref _dwell, l, row);
        return changed;
    }

    private bool SetBackHover(bool on)
    {
        if (!Open) return false;
        var top = _lv[Depth - 1];
        if (top.BackHover == on) return false;
        top.BackHover = on;
        return true;
    }

    /// <summary>Release: the thumb lets go; a row drag drops into the gap under the pointer (None when over no
    /// level); an undragged left press released on the leaf it pressed activates it (in drill mode a submenu row
    /// released the same way asks for its children, and the Back band goes up a level).</summary>
    public CascadeAction MouseUp()
    {
        for (int i = 0; i < Depth; i++) _lv[i].List.MouseUp();
        if (!Open || _pressLevel < 0) return CascadeAction.None;
        int l = _pressLevel, row = _pressRow;
        bool drag = RowDrag;
        int toL = DropLevel, toI = DropIndex;
        ResetPress();
        if (drag) return toL >= 0 ? CascadeAction.Drop(l, row, toL, toI) : CascadeAction.None;
        if (row == BackRow) { if (l == Depth - 1 && BackAt(_mx, _my)) { UiSound.PlayButton(); CloseTo(l - 1); } return CascadeAction.None; }
        if (l >= Depth || (uint)row >= (uint)_lv[l].Items.Length || LevelAt(_mx, _my) != l || ItemAt(l, _mx, _my) != row) return CascadeAction.None;
        ref CascadeItem it = ref _lv[l].Items[row];
        if (it.Disabled) return CascadeAction.None;
        if (it.HasChildren) { if (Drill) { UiSound.PlayButton(); return CascadeAction.RequestChildren(l, row); } return CascadeAction.None; }
        UiSound.PlayRadialSelect();
        return CascadeAction.Activate(l, row);
    }

    /// <summary>The pressed-row value that stands for the Back band (never a row index).</summary>
    private const int BackRow = -2;

    /// <summary>Wheel scrolls the level under the last pointer position (else the deepest) one row per notch.</summary>
    public bool MouseWheel(int dy)
    {
        if (!Open) return false;
        int l = LevelAt(_mx, _my);
        if (l < 0) l = Depth - 1;
        bool moved = _lv[l].List.MouseWheel(dy, ItemH);
        _lv[l].Hover = -1;   // the rows moved under a still pointer; the next motion re-hovers
        if (_dwell.Level == l) ResetDwell();
        return moved;
    }

    /// <summary>Press: outside every level closes (CloseAll); the gutter scrolls; a row yields Context for the
    /// right button, RequestChildren for an enabled submenu row, else None -- a left press arms the row for a
    /// drag, and a leaf activates on its release (<see cref="MouseUp"/>). A press on a row other than the one owning
    /// an open child closes that child, unless it is a <see cref="CascadeLevel.DropTarget"/> to drag into.</summary>
    public CascadeAction MouseDown(float mx, float my, int button)
    {
        if (!Open) return CascadeAction.None;
        _mx = mx; _my = my;
        int l = LevelAt(mx, my);
        if (l < 0) { Close(); return CascadeAction.CloseAll; }
        var lv = _lv[l];
        if (lv.List.MouseDown(mx, my)) return CascadeAction.None;
        if (BackAt(mx, my))
        {
            if (button == LeftButton) { _pressLevel = l; _pressRow = BackRow; _pressX = mx; _pressY = my; RowDrag = false; DropLevel = -1; }
            return CascadeAction.None;
        }
        int row = ItemAt(l, mx, my);
        if (row < 0) return CascadeAction.None;
        _dwell.Done = 1;
        bool childHere = l + 1 < Depth && _lv[l + 1].ParentRow == row;
        if (l + 1 < Depth && !childHere && !_lv[l + 1].DropTarget) CloseTo(l);   // a drop-target child stays for the drag this press may start
        if (button == RightButton) return CascadeAction.Context(l, row);
        if (button == LeftButton) { _pressLevel = l; _pressRow = row; _pressX = mx; _pressY = my; RowDrag = false; DropLevel = -1; }
        ref CascadeItem it = ref lv.Items[row];
        if (it.Disabled || !it.HasChildren || Drill) return CascadeAction.None;
        return childHere ? CascadeAction.None : CascadeAction.RequestChildren(l, row);
    }

    /// <summary>Per-frame poll with the owner's clock: once the hovered row has rested <see cref="DwellMs"/> (0 = at once)
    /// (timed from the first Tick after the hover changed), a sibling child closes and a submenu row asks for
    /// its children, once. Zero-alloc.</summary>
    public CascadeAction Tick(long nowMs)
    {
        if (!RustHost.UiCascadeDwellTick(ref _dwell, nowMs, DwellMs, Open, Drill, RowDrag))
            return CascadeAction.None;
        int l = _dwell.Level, row = _dwell.Row;
        if (l >= Depth || row >= _lv[l].Items.Length) return CascadeAction.None;
        if (l + 1 < Depth && _lv[l + 1].ParentRow == row) return CascadeAction.None;
        ref CascadeItem it = ref _lv[l].Items[row];
        bool opens = !it.Disabled && it.HasChildren;
        if (l + 1 < Depth && _lv[l + 1].DropTarget && !opens) return CascadeAction.None;   // resting on a leaf beside a drop target keeps it for the drag
        if (l + 1 < Depth) CloseTo(l);
        return opens ? CascadeAction.RequestChildren(l, row) : CascadeAction.None;
    }

    /// <summary>True for the keys a menu keeps while it is open: Enter, keypad Enter and Escape. Every other key is the
    /// game's, as it is with the game's own radial menu open.</summary>
    public static bool Takes(uint sdlKey) => RustHost.UiCascadeTakesKey(sdlKey);

    /// <summary>True when this open menu consumes (<paramref name="sdlKey"/>, <paramref name="mods"/>): either the
    /// built-in navigation keys (<see cref="Takes"/>) or an enabled 1-9 / Numpad 1-9 row hotkey.</summary>
    public bool TakesKey(uint sdlKey, int mods = 0)
    {
        if (!Open) return false;
        if (Takes(sdlKey)) return true;
        return !RowDrag && HotkeyMode != RustHost.RadialHotkeysOff
            && RustHost.RadialHotkeyDigit(sdlKey, mods, HotkeyMode) > 0;
    }

    /// <summary>Keys act on the deepest level: enabled 1-9 / Numpad hotkeys trigger the matching actionable row directly;
    /// Up/Down move the hover (wrapping, scrolled into view); Right/Enter open a submenu row or activate a leaf;
    /// Left closes one level; Esc closes one level, or the menu at the root (CloseAll). While a row drags, Esc cancels
    /// the drag and every other key is inert.</summary>
    public CascadeAction Key(uint sdlKey, int mods = 0)
    {
        if (!Open) return CascadeAction.None;
        if (RowDrag) { if (sdlKey == KeyEscape) ResetPress(); return CascadeAction.None; }
        int l = Depth - 1;
        var lv = _lv[l];
        int n = lv.Items.Length;
        if (HotkeyMode != RustHost.RadialHotkeysOff)
        {
            int digit = RustHost.RadialHotkeyDigit(sdlKey, mods, HotkeyMode);
            if (digit > 0)
            {
                int row = RustHost.RadialHotkeyRow(digit, LeadOf(lv.Items), n);
                return row >= 0 ? HotkeyRow(row) : CascadeAction.None;
            }
        }
        switch (sdlKey)
        {
            case KeyDown:
            case KeyUp:
                if (n == 0) return CascadeAction.None;
                int h = RustHost.UiCascadeStepHover(lv.Hover, n, sdlKey == KeyDown);
                lv.Hover = h;
                lv.List.Offset = RustHost.UiCascadeScrollHover(h, ItemH, lv.List.Offset, lv.List.H, lv.List.ContentH);
                lv.List.Clamp();
                ResetDwell();
                return CascadeAction.None;
            case KeyRight:
            case KeyReturn:
            case KeyKpEnter:
                if ((uint)lv.Hover >= (uint)n) return CascadeAction.None;
                ref CascadeItem it = ref lv.Items[lv.Hover];
                if (it.Disabled) return CascadeAction.None;
                return it.HasChildren ? CascadeAction.RequestChildren(l, lv.Hover) : CascadeAction.Activate(l, lv.Hover);
            case KeyLeft:
                if (l > 0) CloseTo(l - 1);
                return CascadeAction.None;
            case KeyEscape:
                if (l > 0) { CloseTo(l - 1); return CascadeAction.None; }
                Close();
                return CascadeAction.CloseAll;
        }
        return CascadeAction.None;
    }

    /// <summary>Trigger row <paramref name="row"/> on the deepest open level via a number hotkey (leaf activates,
    /// submenu opens its children, disabled row is inert).</summary>
    public CascadeAction HotkeyRow(int row)
    {
        if (!Open || RowDrag) return CascadeAction.None;
        int l = Depth - 1;
        var lv = _lv[l];
        if ((uint)row >= (uint)lv.Items.Length) return CascadeAction.None;
        ref CascadeItem it = ref lv.Items[row];
        if (it.Disabled) return CascadeAction.None;
        if (it.HasChildren)
        {
            UiSound.PlayButton();
            return CascadeAction.RequestChildren(l, row);
        }
        UiSound.PlayRadialSelect();
        return CascadeAction.Activate(l, row);
    }

    /// <summary>One row under a <see cref="CascadeStyle.Rows"/> look: its fill, stripe and outline, the hover's fill and
    /// outline over them when <paramref name="lit"/>, and a group's rule along the top, inset by <paramref name="pad"/>.</summary>
    private void DrawRow(VertexBatch b, in CascadeStyle st, in CascadeItem it, float x0, float top, float x1, bool lit, float pad, float alpha)
    {
        float y1 = top + ItemH, stripe = Row?.Stripe ?? st.StripePx;
        var fill = lit ? st.Hover : st.RowFill;
        var edge = lit ? st.HoverEdge : st.RowEdge;
        b.Rect(x0 + stripe, top, x1, y1, fill.r, fill.g, fill.b, fill.a * alpha);
        b.Rect(x0, top, x0 + stripe, y1, st.RowStripe.r, st.RowStripe.g, st.RowStripe.b, st.RowStripe.a * alpha);
        Outline(b, x0, top, x1, y1, edge, alpha);
        if (it.RuleAbove) b.Rect(x0 + pad, top, x1 - pad, top + 1f, st.Rule.r, st.Rule.g, st.Rule.b, st.Rule.a * alpha);
    }

    /// <summary>A 1 px frame just inside the rect, as four strips: a filled rect under the bg would tint a
    /// translucent bg with the frame colour.</summary>
    private static void Outline(VertexBatch b, float x0, float y0, float x1, float y1, (float r, float g, float b, float a) c, float alpha)
    {
        float a = c.a * alpha;
        b.Rect(x0, y0, x1, y0 + 1f, c.r, c.g, c.b, a); b.Rect(x0, y1 - 1f, x1, y1, c.r, c.g, c.b, a);
        b.Rect(x0, y0 + 1f, x0 + 1f, y1 - 1f, c.r, c.g, c.b, a); b.Rect(x1 - 1f, y0 + 1f, x1, y1 - 1f, c.r, c.g, c.b, a);
    }

    /// <summary>Draw every open level, deepest last: body, frame, the owning-row and hover fills, icons noted for
    /// the owner, labels, counts, submenu marks and the scrollbar, each level fading and sliding in over
    /// <see cref="CascadeStyle.AnimMs"/>. With <paramref name="skin"/> a level is the game's own window art
    /// instead of the body fill and frame (<paramref name="skin"/> is required; pass <see cref="UiChrome.FlatOnly"/>
    /// only when deliberately flat-only). Zero-alloc.</summary>
    public void Draw(VertexBatch b, GlyphAtlas atlas, float baseDrop, in CascadeStyle st, Skin? skin)
    {
        _iconN = 0;
        if (!Open) return;
        for (int i = Drill ? Depth - 1 : 0; i < Depth; i++) DrawLevel(i, b, atlas, baseDrop, in st, skin);
        DrawGhost(b, atlas, baseDrop, in st);
    }

    /// <summary>Paint the menu through <paramref name="sink"/>, the owner's draw calls, one level at a time, deepest
    /// last: each paint holds one whole level, so a deeper level hides what it overlaps (<paramref name="skin"/> is
    /// required; pass <see cref="UiChrome.FlatOnly"/> only when deliberately flat-only). Zero-alloc.</summary>
    public void Render<TSink>(ref TSink sink, VertexBatch b, GlyphAtlas atlas, float baseDrop, in CascadeStyle st, Skin? skin)
        where TSink : struct, ICascadeSink
    {
        _iconN = 0;
        if (!Open) return;
        float halo = b.Outline;
        for (int i = Drill ? Depth - 1 : 0; i < Depth; i++)
        {
            b.Reset(atlas.SolidU, atlas.SolidV);
            b.Outline = halo;
            int from = _iconN;
            sink.Begin();
            DrawLevel(i, b, atlas, baseDrop, in st, skin);
            if (i == Depth - 1) DrawGhost(b, atlas, baseDrop, in st);
            sink.Paint(b, _icons.AsSpan(from, _iconN - from));
        }
    }

    /// <summary>One open level: body, frame, the owning-row and hover fills, icons noted for the owner, labels, counts,
    /// submenu marks and the scrollbar.</summary>
    private void DrawLevel(int i, VertexBatch b, GlyphAtlas atlas, float baseDrop, in CascadeStyle st, Skin? skin)
    {
        var bg = st.Bg; var active = st.Hover; var frame = st.Frame;
        uint textRgb = st.TextRgb;
        float tr = ((textRgb >> 16) & 0xFF) / 255f, tg = ((textRgb >> 8) & 0xFF) / 255f, tb = (textRgb & 0xFF) / 255f;
        float vpad = (ItemH - atlas.LineHeight) / 2f, inset = IconInset, pad = Pad;
        {
            var lv = _lv[i];
            if (lv.OpenedMs < 0) lv.OpenedMs = st.NowMs;
            RustHost.UiCascadeAnim(st.NowMs, lv.OpenedMs, st.AnimMs, UiMotion.Enabled, i == 0, Drill, SlidePx, st.Alpha, out float alpha, out float ox, out float oy);
            float x0 = lv.X + ox, y0 = lv.Y + oy, x1 = x0 + lv.W, y1 = y0 + lv.H, band = lv.HasBack ? ItemH : 0f;
            lv.List.Native = skin != null;
            lv.List.Scale = Scale;
            if (skin != null) skin.Draw(NativeChrome.Frame, x0 - 1f, y0 - band - 1f, x1 + 1f, y1 + 1f, NativeChrome.White(alpha));
            else
            {
                b.Rect(x0, y0 - band, x1, y1, bg.r, bg.g, bg.b, bg.a * alpha);
                Outline(b, x0 - 1f, y0 - band - 1f, x1 + 1f, y1 + 1f, frame, alpha);
                if (!st.Rows) PanelChrome.Bevel(b, x0 - 1f, y0 - band - 1f, x1 + 1f, y1 + 1f, raised: true, alpha);
            }
            if (!st.Rows) PanelChrome.DropShadow(b, x0 - 1f, y0 - band - 1f, x1 + 1f, y1 + 1f, alpha);
            float fillR = x1 - (lv.List.Overflows ? lv.List.Width : 0f), textClip = fillR - pad;
            float iconCol = lv.HasIcons ? ItemH : 0f;
            bool hasMark = atlas.TryGet(lv.Mark, out Glyph mg);
            float markW = hasMark ? mg.Advance : 0f;
            if (lv.HasBack)
            {
                if (lv.BackHover) b.Rect(x0, y0 - band, x1, y0, active.r, active.g, active.b, active.a * 0.55f * alpha);
                float bl = y0 - band + baseDrop + vpad, a = st.TextAlpha * alpha, bx = x0 + pad;
                if (atlas.TryGet(BackMarkOf(atlas), out Glyph bm)) { b.Glyph(bm, bx, bl, tr, tg, tb, a); bx += bm.Advance + pad; }
                UiText.Draw(b, atlas, lv.BackLabel, bx, bl, textRgb, textClip, a);
                b.Rect(x0, y0 - 1f, x1, y0, frame.r, frame.g, frame.b, frame.a * alpha);
            }
            int owning = i + 1 < Depth ? _lv[i + 1].ParentRow : -1;
            int lead = ShowHotkeys && Row == null ? LeadOf(lv.Items) : 0;
            float badgeCol = BadgeCol(lv.Items);
            float badgeSize = BadgeSize;
            bool activeLevel = i == Depth - 1;
            b.ClipY(y0, y1);
            for (int r = 0; r < lv.Items.Length; r++)
            {
                float top = lv.List.ToScreen(r * ItemH) + oy;
                if (top + ItemH <= y0 || top >= y1) continue;
                ref CascadeItem it = ref lv.Items[r];
                bool rowPressed = !RowDrag && i == _pressLevel && r == _pressRow && !it.Disabled;
                float po = UiChrome.PressOffset(rowPressed);
                if (st.Rows) DrawRow(b, in st, in it, x0, top, fillR, r == owning || r == lv.Hover || rowPressed, pad, alpha);
                else if (rowPressed) b.Rect(x0, top, fillR, top + ItemH, active.r * 0.8f, active.g * 0.8f, active.b * 0.8f, active.a * 0.85f * alpha);
                else if (r == owning) b.Rect(x0, top, fillR, top + ItemH, active.r, active.g, active.b, active.a * alpha);
                else if (r == lv.Hover) b.Rect(x0, top, fillR, top + ItemH, active.r, active.g, active.b, active.a * 0.55f * alpha);
                float a = (it.Disabled ? DisabledAlpha : 1f) * st.TextAlpha * alpha;
                if (RowDrag && i == _pressLevel && r == _pressRow) a *= DragSourceAlpha;
                float rowBadge = badgeCol > 0f && r >= lead ? badgeCol : 0f;
                int hkDigit = rowBadge > 0f ? RustHost.RadialRowHotkeyDigit(r, lead) : 0;
                if (hkDigit > 0)
                {
                    float bx0 = x0 + pad + po;
                    float by0 = top + (ItemH - badgeSize) / 2f + po;
                    float bx1 = bx0 + badgeSize, by1 = by0 + badgeSize;
                    bool lit = activeLevel && (r == lv.Hover || rowPressed);
                    float keyMul = activeLevel ? 1f : 0.35f;
                    float ka = (it.Disabled ? DisabledAlpha : 1f) * alpha * keyMul;
                    if (lit) b.Rect(bx0, by0, bx1, by1, tr, tg, tb, 0.22f * ka);
                    else b.Rect(bx0, by0, bx1, by1, tr, tg, tb, 0.10f * ka);
                    Outline(b, bx0, by0, bx1, by1, (tr, tg, tb, lit ? 0.55f : 0.28f), ka);
                    string kstr = HotkeyLabels[hkDigit - 1];
                    float kw = UiText.Measure(atlas, kstr);
                    float kx = bx0 + (badgeSize - kw) / 2f;
                    float kbase = top + baseDrop + vpad + po;
                    UiText.Draw(b, atlas, kstr, kx, kbase, textRgb, bx1, (lit ? 1f : 0.82f) * a * keyMul);
                }
                // Icons draw unclipped in the owner's pass, so only a square wholly inside the band is reported.
                float iconX = (Row is { } rl ? x0 + rl.Lead : x0 + rowBadge + inset) + po, iconY = Row is { } rt ? rt.IconInset : inset;
                float iconSize = ItemH - 2f * iconY;
                if (iconCol > 0f && HasIcon(in it) && top >= y0 && top + ItemH <= y1 && _iconN < _icons.Length)
                    _icons[_iconN++] = new IconQuad(it.Icon, iconX, top + iconY + po, iconSize, a, it.IconHandle);
                float baseline = top + baseDrop + vpad + po, right = textClip;
                if (it.HasChildren && hasMark) { right -= markW; b.Glyph(mg, right + po, baseline, tr, tg, tb, a); right -= pad; }
                float labelX = (Row is { } lr ? x0 + lr.Lead + (iconCol > 0f ? iconSize + lr.Gap : 0f) : x0 + rowBadge + iconCol + pad) + po;
                if (!string.IsNullOrEmpty(it.Count))
                {
                    float cw = UiText.Measure(atlas, it.Count);
                    if (cw + pad <= right - labelX - UiText.Measure(atlas, it.Label ?? ""))   // the count never eats the label: dropped when it would
                    {
                        right -= cw;
                        UiText.Draw(b, atlas, it.Count, right, baseline, textRgb, textClip, a);
                        right -= pad;
                    }
                }
                if (it.Label != null)
                {
                    if (SnapText || TextSpacing != 0f) UiText.Draw(b, atlas, it.Label, labelX, baseline, textRgb, right, a, SnapText, TextSpacing);
                    else UiText.Draw(b, atlas, it.Label, labelX, baseline, textRgb, right, a);
                }
            }
            if (RowDrag && i == DropLevel)
            {
                float gy = lv.List.ToScreen(DropIndex * ItemH) + oy, line = GapLinePx * S;
                if (gy >= y0 - line && gy <= y1 + line) b.Rect(x0, gy - line, fillR, gy + line, tr, tg, tb, st.TextAlpha * alpha);
            }
            b.ClearClip();
            lv.List.Draw(b, active, skin);
        }
    }

    /// <summary>The dragged row's label under the pointer, over every level.</summary>
    private void DrawGhost(VertexBatch b, GlyphAtlas atlas, float baseDrop, in CascadeStyle st)
    {
        uint textRgb = st.TextRgb;
        if (RowDrag && _pressLevel < Depth && (uint)_pressRow < (uint)_lv[_pressLevel].Items.Length)
        {
            string? ghost = _lv[_pressLevel].Items[_pressRow].Label;
            if (ghost != null) UiText.Draw(b, atlas, ghost, _mx + GhostDx, _my + baseDrop - atlas.LineHeight / 2f, textRgb, _vpW, GhostAlpha * st.TextAlpha * st.Alpha);
        }
    }
}
