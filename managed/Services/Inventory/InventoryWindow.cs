using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Inventory;

/// <summary>What the player asked the inventory to do; the service turns each into an engine send (or a
/// <see cref="ServerPolicy"/> route).</summary>
internal enum InvActKind { Equip, Unequip, Move, Merge, Split, Drop, Use, Radial, Close, Refused, Gold, Take, Put, CloseLoot, Target, Aim, Buy, Sell, SellMulti, Refresh, Reclaim, SortMenu, EditGroups }

/// <summary>One request out of the window. <see cref="Mask"/>: an equip-slot bitmask (a Drop's source slot, 0 from the
/// backpack); <see cref="X"/>/<see cref="Y"/>: a cell (global row; <see cref="InventoryWindow.AutoCell"/> when the server
/// picks), a split's count, or a Use / Radial / Drop's screen point; <see cref="Other"/>: a merge's second object or the
/// destination container; <see cref="Text"/> / <see cref="Sound"/>: a refusal's reason and interface sound.</summary>
internal readonly record struct InvAction(InvActKind Kind, uint Oid = 0, uint Mask = 0, int X = 0, int Y = 0, uint Other = 0, string Text = "", string Sound = "");

/// <summary>An item icon the owner draws after the chrome batch (the <c>CascadeMenu.Icons</c> pattern): object id, rect,
/// alpha, the item's footprint in cells (which part of its padded sheet is art), and the grid it sits in, if any
/// (<see cref="InventoryWindow.ClipGrid"/> / <see cref="InventoryWindow.ClipLoot"/>: clipped to that grid's rect).</summary>
internal readonly record struct InvIcon(uint Oid, float X, float Y, float W, float H, float Alpha, int CellsW, int CellsH, int Clip);

/// <summary>What a point in the window is. The <c>Loot*</c> kinds are the loot pane's.</summary>
internal enum InvHitKind { None, Title, Close, Search, SearchClear, Tab, Scroll, Cell, Slot, Gold, Chrome, Loot, LootTitle, LootClose, LootTakeAll, LootCell, LootScroll, Refresh, MovePage, LootMovePage, Sort }

internal readonly record struct InvHit(InvHitKind Kind, int Index = -1, int X = -1, int Y = -1);

/// <summary>
/// The CX inventory window, GL- and engine-free: the vanilla panel's layout in design px scaled for the screen, the
/// drag-and-drop rules of <c>ProcessItemDrop</c> / <c>CGuiInvbox::HandleDragDropAsDest</c>, and the emit into a chrome
/// batch, a skin and an icon list. Every component carries a policy id: a server may hide it, move it or relabel it
/// (<c>inventory.&lt;id&gt;.visible|dx|dy|label</c>), limit the pages or make the window read-only; see <c>docs/ui-policy-contract.md</c>.
/// </summary>
internal sealed partial class InventoryWindow
{
    // ---- design metrics (vanilla px; × Scale on screen) ----
    private const float Pad = 6f, TitleH = 24f, EquipW = 360f, EquipH = 198f, Gap = 6f, Cell = 33f, TabW = 26f,
                        TabGap = 4f, ScrollW = 18f, BarH = 22f, CloseW = 20f, AcH = 16f;
    /// <summary>Rows one wheel notch scrolls in the scrolled view.</summary>
    private const float WheelRows = 2f;
    /// <summary>Rows a second the scrolled view runs while a drag hovers its top or bottom edge.</summary>
    private const float EdgeRowsPerSec = 8f;
    /// <summary>The scrolled view's glide toward its target (1/s; ~95 % in 3/rate).</summary>
    private const float GlideRate = 18f;
    /// <summary>The interface sound the stock panel plays when a slot refuses an item.</summary>
    internal const string CannotEquip = "gui_cannotequip";
    /// <summary>Pointer travel before a press becomes a drag (design px).</summary>
    private const float DragSlop = 4f;
    /// <summary>How long a drag rests on a page tab before the view turns to that page. A drag that only crosses the tab
    /// strip, as every drag between the grid and a container beside the window does, turns nothing.</summary>
    private const float TabDwellSec = 0.35f;
    private const int ButtonLeft = 1, ButtonRight = 3;
    /// <summary>The refusal of a drop onto a page the server has not sent yet.</summary>
    private const string Loading = "That page is still loading.";
    /// <summary>A move the server has not answered within this is forgotten (the item draws where the engine says).</summary>
    private const float PendingSec = 3f;
    private const int MaxPending = 16;
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeyBackspace = 0x08;                   // not-an-offset: SDL keycodes
    private const uint KeyPageUp = 0x4000004B, KeyPageDown = 0x4000004E, KeyF = 0x66;             // not-an-offset: SDL keycodes

    internal static Func<long> Clock = Stopwatch.GetTimestamp;

    public readonly InventoryModel Model = new();
    /// <summary>Where requests go (the service; the self-check's recorder).</summary>
    public Action<InvAction>? Act;
    /// <summary>Whether the engine's target cursor is up (a spell, power or item waiting for its target). The service asks the
    /// engine; the self-check sets its own.</summary>
    public Func<bool> Targeting = static () => false;
    /// <summary>The store item the engine is dragging and its size in cells (<c>W</c> 0 when none). The service asks the
    /// engine's mouse captor; the self-check sets its own.</summary>
    public Func<(uint Oid, int W, int H)> StoreDrag = static () => default;
    /// <summary>The same for an item dragged off the player's own side of a trade.</summary>
    public Func<(uint Oid, int W, int H)> BarterDrag = static () => default;
    /// <summary>Whether the engine is dragging anything (a store item, a quickbar button, a stock panel's item). The service
    /// asks the engine; the self-check sets its own.</summary>
    public Func<bool> EngineDragging = static () => false;
    /// <summary>The player's own item under the pointer changed, a backpack or worn one (<see cref="InventoryModel.Invalid"/>
    /// when none): an open store prices it, as the stock inventory's hover has it do.</summary>
    public Action<uint>? HoverItem;
    /// <summary>An item's display name, cold (search, tooltip fallback). The service asks the engine.</summary>
    public Func<uint, string>? NameOf;
    /// <summary>An item's tooltip text, cold (name plus any text-bubble override). Falls back to <see cref="NameOf"/>.</summary>
    public Func<uint, string>? TipOf;
    /// <summary>True when a richer card covers item <c>oid</c>, so the plain tooltip stands down.</summary>
    public Func<uint, bool>? SuppressItemTip;
    /// <summary>True while a merchant store is open (enables quick-sell shortcuts and sell-price tooltips).</summary>
    public Func<bool> StoreOpen = static () => false;
    /// <summary>Extra sell-price / shortcut line appended to item tooltips while a merchant store is open.</summary>
    public Func<uint, string>? StoreTipOf;
    /// <summary>The title-bar mover (<see cref="NewFrame"/>). Its neighbour snap starts off, so a self-check's window snaps
    /// to nothing; the service's window turns it on.</summary>
    public readonly WindowFrame Mover;
    /// <summary>A strref's TLK text, cold (the layout's words). The self-check supplies its own.</summary>
    public Func<uint, string> Word = Native.TlkText;
    /// <summary>TLK strrefs: the quickbar's Inventory; the toolset find dialog's Search, the one entry that means a text
    /// search in every shipped language (284 is the skill); the stock panel's Container.</summary>
    private const uint InventoryStrRef = 3731, SearchStrRef = 7260, ContainerStrRef = 6685;

    public bool Open { get; private set; }
    /// <summary>Set by the owner each frame: the game-art skin drew it, so its scrollbars are laid out and hit-tested as
    /// the native bar is drawn rather than as the flat one.</summary>
    public bool NativeArt;
    /// <summary>Screen origin and the effective scale.</summary>
    public float X, Y, S = 1f;
    public float W => _wDesign * S;
    public float H => _hDesign * S;
    /// <summary>The view's first row (global). Tabbed, a whole page; scrolled, fractional while the view glides through
    /// the pages -- which stay pages underneath (a footprint never crosses one; dividers show where they meet).</summary>
    public float Top { get; private set; }
    /// <summary>One page tall, as the vanilla grid.</summary>
    public const int ViewRows = InventoryModel.Rows;
    /// <summary>The scrolled mode: a scrollbar where the tabs were.</summary>
    public bool Scrolled { get; private set; }
    /// <summary>The page mostly on screen: the tab lit, and where Ctrl+click and a tab drop look for room first.</summary>
    public int Page => Math.Min(PageLimit - 1, (int)(Top + (Scrolled ? ViewRows / 2f : 0f)) / InventoryModel.Rows);
    private float MaxTop => (PageLimit - 1) * InventoryModel.Rows;
    private float _target;
    private long _tickAt;
    /// <summary>A server's page ceiling (<c>inventory.backpack.pages</c>).</summary>
    public int PageLimit { get; private set; } = InventoryModel.Pages;
    public bool ReadOnly { get; private set; }
    public bool SearchOn { get; private set; } = true;
    public bool Dragging => _grab.Phase is RustHost.InvGrabDragging or RustHost.InvGrabSticky;
    /// <summary>An item or a group is on the pointer.</summary>
    private bool Carrying => Dragging || Holding;
    /// <summary>True while an item was picked up by a single click (<see cref="ClickGrab"/>) and is following the pointer
    /// with the button up until the next click places/drops it or Escape/right-click cancels it.</summary>
    public bool StickyDragging => _grab.Phase == RustHost.InvGrabSticky;
    public bool Moving => Mover.Placing;
    public string Search { get; private set; } = "";
    public bool SearchFocused { get; private set; }
    /// <summary>A drag held at the top or bottom edge of a scrolled grid scrolls it (<c>inventory.dragscroll</c>); off, only
    /// the wheel moves the view mid-drag.</summary>
    public bool DragScroll { get; set; }
    /// <summary>Clicking an item once picks it up onto the cursor so a second click places or drops it
    /// (<c>inventory.clickgrab</c>); holding and dragging still works either way.</summary>
    public bool ClickGrab { get; set; } = true;
    /// <summary>Notified when <see cref="StickyDragging"/> (while <see cref="Open"/>) transitions on or off.</summary>
    internal Action<bool>? StickyChanged;

    private float _hDesign, _wDesign = Pad + EquipW + Pad;
    private int _policyEpoch = -1;

    // ---- components (design rects before scale; policy-adjusted) ----
    private struct Box { public float X0, Y0, X1, Y1; public bool On; public string Label; }
    private Box _title, _close, _refresh, _search, _equip, _grid, _tabs, _scroll, _ac, _gold, _goldButton, _weight, _movePage, _sortButton;
    private static readonly int Chest = Array.FindIndex(InventoryModel.Slots, d => d.Id == "chest");
    private readonly Box[] _slots = new Box[InventoryModel.Slots.Length];

    // ---- interaction ----
    private RustInvGrabState _grab;
    private bool _stickyWas, _scrolling, _dragFromLoot, _passedRight;
    private uint _ownedButtons;
    private float _pressX, _pressY;
    private int _pressMods;
    private uint _dragOid;
    private int _dragFromSlot = -1, _dragW = 1, _dragH = 1, _grabCx, _grabCy;
    private float _mx = -1f, _my = -1f;
    private int _tabHover = -1;
    private long _tabHoverAt;
    private uint _lastClickOid = InventoryModel.Invalid, _hovered = InventoryModel.Invalid;
    private readonly Tooltip _tip = new();
    private bool _tipHasStore;
    /// <summary>The service's batch for <see cref="DrawTip"/>, kept across frames.</summary>
    internal VertexBatch? TipBatch;
    private readonly HashSet<uint> _dim = new();
    private int _dimEpoch = -1, _dimLootEpoch = -1, _lootEpoch = -1;
    private string _dimFor = "";

    public InventoryWindow() => Mover = NewFrame();

    /// <summary>The mover of the window's origin: a title (or loot title) press moves it at once, with the grid,
    /// screen-edge and neighbour snap on the window's own size, then <see cref="ClampOnScreen"/> keeps it and the loot
    /// pane on screen. The alignment grid follows <see cref="InventoryService.Placing"/>, the service's window only.</summary>
    private WindowFrame NewFrame() => new(() => (X, Y, W, H), (x, y, _, _) => { X = x; Y = y; })
    {
        SnapNeighbours = false,
        SnapOrder = WindowSnap.Order.Inventory,
        Clamp = false,
        ShowsGrid = false,
        Cursor = FrameCursor.None,
        OnApplied = _ => ClampOnScreen(_vw, _vh),
    };

    // ---- open / layout ----

    private void SyncSticky()
    {
        bool s = Open && StickyDragging;
        if (s == _stickyWas) return;
        _stickyWas = s;
        StickyChanged?.Invoke(s);
    }

    private bool CancelGrab()
    {
        bool active = RustHost.InvGrabCancel(ref _grab);
        SyncSticky();
        return active;
    }

    /// <summary>Cancel an active one-click sticky carry without disturbing normal idle state.</summary>
    internal bool CancelStickyGrab() => StickyDragging && CancelGrab();

    /// <summary>True when a button release belongs to a sticky drop/double-click or a right/other-button sticky cancel.</summary>
    internal bool NeedsStickyRelease(int button)
        => (button == ButtonLeft && _grab.Phase == RustHost.InvGrabEatUp)
        || ((uint)button < 32u && (_ownedButtons & (1u << button)) != 0);

    /// <summary>Show the window, first visible page <paramref name="page"/>. Cold.</summary>
    public void Show(int page = 0) { Open = true; SetPage(page); SyncSticky(); }

    /// <summary>Hide it and drop any gesture in progress.</summary>
    public void Hide()
    {
        Open = false;
        CancelGrab();
        CancelHold();
        StopGroups();
        StopSort();
        EndLocking();
        _band = _pressedPicked = false; _pickedCount = 0;
        _scrolling = _lootScrolling = _passedRight = false; _ownedButtons = 0; SearchFocused = false; _tip.Cut();
        Mover.Cancel();
        _takeFrom = _takeOid = InventoryModel.Invalid;
        Hovered(InventoryModel.Invalid);
    }

    /// <summary>Focus loss (alt-tab, minimise) mid-gesture, whose release never comes: end every gesture as Esc does
    /// (an item drag drops nothing; a group held with the button up stays held) and leave the search box as a click away does. A title drag stops where the last
    /// motion put it; the window stays open.</summary>
    public void CancelGestures()
    {
        CancelGrab();
        if (_heldByDrag) CancelHold();
        _band = _pressedPicked = false;
        _scrolling = _lootScrolling = _passedRight = false; _ownedButtons = 0; SearchFocused = false;
        Mover.Cancel();
    }

    private void Hovered(uint oid)
    {
        if (oid == _hovered) return;
        _hovered = oid;
        HoverItem?.Invoke(oid);
    }

    /// <summary>Recompute every rect: <paramref name="scale"/> = UI scale × the size knob, shrunk so the window fits
    /// <paramref name="vw"/>×<paramref name="vh"/>; the origin is clamped on screen. Reads the server policy. Cold.</summary>
    public void Layout(float scale, bool scrolled, bool search, float vw, float vh)
    {
        _policyEpoch = ServerPolicy.Epoch;
        _vw = vw;
        _vh = vh;
        _lootLabel = ServerPolicy.Str("inventory.loot.label", "");
        _containerWord = Word(ContainerStrRef);
        int page = Page;
        PageLimit = Math.Clamp((int)ServerPolicy.Float("inventory.backpack.pages", InventoryModel.Pages), 1, InventoryModel.Pages);
        Scrolled = scrolled && PageLimit > 1;
        ReadOnly = ServerPolicy.Bool("inventory.readonly", false);
        SearchOn = search && ServerPolicy.Bool("inventory.search.visible", true);
        TakeAllOn = InventoryKnobs.TakeAll.V && !ReadOnly;
        GroupsOn = InventoryKnobs.MovePage.V && !ReadOnly;
        SortOn = InventoryKnobs.Sort.V && !ReadOnly;
        ReturnOn = SortOn && InventoryKnobs.SortReturn.V && ServerPolicy.Route("inventory.move") != PolicyRoute.Deny;
        DragScroll = InventoryKnobs.DragScroll.V;
        ClickGrab = InventoryKnobs.ClickGrab.V;
        if (ReadOnly || (!ClickGrab && StickyDragging)) CancelGrab();
        if (!SearchOn) { Search = ""; SearchFocused = false; }

        float gridW = Cell * InventoryModel.Cols, gridH = ViewRows * Cell;
        float gridY = TitleH + Pad + EquipH + Gap;
        float barY = gridY + gridH + Gap;
        float sideX = Pad + gridW + TabGap;
        _wDesign = Math.Max(Pad + EquipW + Pad, sideX + TabW + Pad);
        _hDesign = barY + BarH + Pad;
        _lootMaxRows = (int)((_hDesign - LootGridY - Pad) / Cell);

        _title = Comp("title", 0f, 0f, _wDesign, TitleH, Word(InventoryStrRef));
        _close = Comp("close", _wDesign - Pad - CloseW, 2f, _wDesign - Pad, 2f + CloseW, "");
        float refreshX1 = _wDesign - Pad - CloseW - Gap;
        _refresh = Comp("refresh", refreshX1 - RefreshW, 2f, refreshX1, 2f + CloseW, RefreshText);
        _search = SearchOn ? Comp("search", 120f, 3f, _refresh.On ? _refresh.X0 - Gap : refreshX1, TitleH - 3f, Word(SearchStrRef)) : default;
        _equip = Comp("equip", Pad, TitleH + Pad, Pad + EquipW, TitleH + Pad + EquipH, "");
        for (int i = 0; i < _slots.Length; i++)
        {
            SlotDef d = InventoryModel.Slots[i];
            Box b = Comp("slot." + d.Id, _equip.X0 + d.X, _equip.Y0 + d.Y, _equip.X0 + d.X + d.W, _equip.Y0 + d.Y + d.H, d.StrRef != 0 ? Word(d.StrRef) : d.Label);
            b.On &= _equip.On;
            _slots[i] = b;
        }
        ref Box chest = ref _slots[Chest];
        _ac = Comp("ac", chest.X0, chest.Y1 - AcH, chest.X1, chest.Y1, "");
        _ac.On &= chest.On;
        _grid = Comp("backpack", Pad, gridY, Pad + gridW, gridY + gridH, "");
        _scroll = Scrolled ? Comp("scroll", sideX, gridY, sideX + ScrollW, gridY + gridH, "") : default;
        _tabs = Comp("tabs", sideX, gridY, sideX + TabW, gridY + gridH, "");
        _tabs.On &= !Scrolled && PageLimit > 1;
        _weight = Comp("weight", Pad, barY, _wDesign / 2f, barY + BarH, "lb");
        _goldButton = Comp("goldbutton", _wDesign - Pad - BarH, barY, _wDesign - Pad, barY + BarH, "Drop gold");
        _gold = Comp("gold", _wDesign / 2f, barY, _goldButton.X0 - Gap, barY + BarH, "gp");
        _goldButton.On &= _gold.On;
        _movePage = Comp("movepage", MoveX0, barY, MoveX0 + MoveW, barY + BarH, MovePageText);
        _movePage.On &= GroupsOn;
        _sortButton = Comp("sort", SortX0, barY, SortX0 + SortW, barY + BarH, SortText);
        _sortButton.On &= SortOn;

        float fitW = Loot.Open ? _wDesign + LootWDesign : _wDesign;
        float fit = Math.Min(vw > 0 ? (vw - 8f) / fitW : scale, vh > 0 ? (vh - 8f) / _hDesign : scale);
        S = Math.Max(0.25f, Math.Min(scale, fit));
        ClampOnScreen(vw, vh);
        Top = _target = Scrolled ? Math.Clamp(_target, 0f, MaxTop) : Math.Min(page, PageLimit - 1) * InventoryModel.Rows;
    }

    /// <summary>Has the server policy moved since <see cref="Layout"/> read it.</summary>
    public bool PolicyStale => _policyEpoch != ServerPolicy.Epoch;

    private static Box Comp(string id, float x0, float y0, float x1, float y1, string label)
    {
        string k = "inventory." + id;
        float dx = ServerPolicy.Float(k + ".dx", 0f), dy = ServerPolicy.Float(k + ".dy", 0f);
        return new Box { X0 = x0 + dx, Y0 = y0 + dy, X1 = x1 + dx, Y1 = y1 + dy, On = ServerPolicy.Bool(k + ".visible", true),
                         Label = ServerPolicy.Str(k + ".label", label) };
    }

    public void ClampOnScreen(float vw, float vh)
    {
        if (vw > 0) { _vw = vw; X = Window.ClampAxis(X, W, vw); }
        if (vh > 0) { _vh = vh; Y = Window.ClampAxis(Y, H, vh); }
        if (LootShown && vw > 0)
        {
            if (LootRight && X + W + LootW > vw) X = MathF.Max(0f, vw - W - LootW);
            else if (!LootRight && X - LootW < 0f) X = MathF.Min(MathF.Max(0f, vw - W), LootW);
        }
    }

    public bool Contains(float px, float py) => Open && (px >= X && py >= Y && px < X + W && py < Y + H || InLootPane(px, py));

    // ---- geometry ----

    private float Sx(float d) => X + d * S;
    private float Sy(float d) => Y + d * S;

    /// <summary>A scrollbar's width on screen: the native bar's whole-px 18, else the design width scaled.</summary>
    private float BarW => NativeArt ? NativeChrome.BarWidth(S) : ScrollW * S;

    /// <summary>The row step a press at <paramref name="py"/> on the native bar's arrows asks for; 0 off them or flat.</summary>
    private int ArrowAt(float py, float y0, float y1) => NativeArt ? NativeChrome.Arrow(y0, y1, BarW, py) : 0;

    /// <summary>The view's first row for the pointer at <paramref name="py"/>, its thumb centred on the pointer: over the
    /// native bar's own track (arrows and padding, read back from <see cref="NativeChrome.ThumbRect"/>) between
    /// <paramref name="y0"/> and <paramref name="y1"/>, or the flat bar's whole height.</summary>
    private float ScrollAt(float py, float y0, float y1, float view, float total)
    {
        float max = Math.Max(0f, total - view);
        if (!NativeArt) return Math.Clamp((py - y0) / Math.Max(1f, y1 - y0) * total - view / 2f, 0f, max);
        NativeChrome.ThumbRect(0f, y0, BarW, y1, 0f, view, total, out _, out float t0, out _, out float t1);
        NativeChrome.ThumbRect(0f, y0, BarW, y1, max, view, total, out _, out float tEnd, out _, out _);
        float travel = tEnd - t0;
        return travel <= 0f ? 0f : Math.Clamp((py - (t1 - t0) / 2f - t0) / travel * max, 0f, max);
    }

    /// <summary>Screen origin of cell (<paramref name="cx"/>, global <paramref name="gy"/>), false when all
    /// <paramref name="h"/> rows from it are scrolled out of view (an item's origin may sit above the view).</summary>
    private bool CellRect(int cx, int gy, out float x0, out float y0, int h = 1)
    {
        float r = gy - Top;
        x0 = y0 = 0f;
        if (r <= -Math.Max(1, h) || r >= ViewRows) return false;
        x0 = Sx(_grid.X0 + cx * Cell);
        y0 = Sy(_grid.Y0 + r * Cell);
        return true;
    }

    private bool In(in Box b, float px, float py) => b.On && px >= Sx(b.X0) && px < Sx(b.X1) && py >= Sy(b.Y0) && py < Sy(b.Y1);

    /// <summary>What is under (<paramref name="px"/>, <paramref name="py"/>). While a sort runs the pages and items are its own,
    /// and only what closes, moves or stops answers; the worn slots do not while single items are being locked.</summary>
    public InvHit HitTest(float px, float py)
    {
        InvHit h = Under(px, py);
        if (Locking && h.Kind == InvHitKind.Slot) return new(InvHitKind.Chrome);
        return !Sorting || h.Kind is InvHitKind.None or InvHitKind.Title or InvHitKind.Close or InvHitKind.Sort or InvHitKind.LootTitle or InvHitKind.LootClose
            ? h : new(InvHitKind.Chrome);
    }

    private InvHit Under(float px, float py)
    {
        if (InLootPane(px, py)) return LootHit(px, py);
        if (!Open || px < X || py < Y || px >= X + W || py >= Y + H) return default;
        if (In(_close, px, py)) return new(InvHitKind.Close);
        if (In(_refresh, px, py)) return new(InvHitKind.Refresh);
        if (SearchOn && In(_search, px, py)) return new(OnSearchClear(px, py) ? InvHitKind.SearchClear : InvHitKind.Search);
        if (In(_title, px, py)) return new(InvHitKind.Title);
        if (In(_goldButton, px, py)) return new(InvHitKind.Gold);
        if (In(_movePage, px, py)) return new(InvHitKind.MovePage);
        if (In(_sortButton, px, py)) return new(InvHitKind.Sort);
        for (int i = 0; i < _slots.Length; i++) if (In(_slots[i], px, py)) return new(InvHitKind.Slot, i);
        if (In(_grid, px, py))
            return new(InvHitKind.Cell, -1, Math.Min(InventoryModel.Cols - 1, (int)((px - Sx(_grid.X0)) / (Cell * S))),
                       Math.Min(PageLimit * InventoryModel.Rows - 1, (int)MathF.Floor(Top + (py - Sy(_grid.Y0)) / (Cell * S))));
        if (Scrolled && _scroll.On && px >= Sx(_scroll.X0) && px < Sx(_scroll.X0) + BarW && py >= Sy(_scroll.Y0) && py < Sy(_scroll.Y1))
            return new(InvHitKind.Scroll);
        if (In(_tabs, px, py))
        {
            int t = (int)((py - Sy(_tabs.Y0)) / (Cell * S));
            if (t >= 0 && t < PageLimit) return new(InvHitKind.Tab, t);
        }
        return new(InvHitKind.Chrome);
    }

    // ---- pages ----

    /// <summary>Bring page <paramref name="p"/> into the view (scrolled: glide to it). The server hears of it only when the
    /// page is asked for (<see cref="ItemGrid.Want"/>).</summary>
    public void SetPage(int p)
    {
        p = Math.Clamp(p, 0, PageLimit - 1);
        _target = p * InventoryModel.Rows;
        if (!Scrolled) Top = _target;
    }

    /// <summary>Whether the server has sent the worn slots this login: it sends them only while the window is open with no
    /// container, so until then an empty slot is one not sent yet and draws the loader.</summary>
    private bool _wornSent;

    /// <summary>A new login: the worn slots wait for the server again, and no bag's contents are known.</summary>
    public void WornUnsent() { _wornSent = false; _bags.Clear(); _moving.Clear(); ForgetSort(); ForgetGains(); CancelHold(); }

    /// <summary>Whether the server has sent the worn slots this module session.</summary>
    public bool WornSent => _wornSent;

    /// <summary>Record that the server has sent the worn slots (from the silent warm-up).</summary>
    public void MarkWornSent() => _wornSent = true;

    /// <summary>The backpack pages with a row on screen; while a sort runs, only the one it has the server stream, so that no
    /// other is asked for.</summary>
    public void BagView(out int first, out int last)
    {
        if (Sorting && Model.Selected >= 0) { first = last = Model.Selected; return; }
        first = (int)Top / InventoryModel.Rows;
        last = Math.Min(PageLimit - 1, ((int)MathF.Ceiling(Top + ViewRows) - 1) / InventoryModel.Rows);
    }

    /// <summary>The scrollbar thumb follows the pointer, centred on it, without the glide.</summary>
    private void ScrollTo(float py)
        => Top = _target = ScrollAt(py, Sy(_scroll.Y0), Sy(_scroll.Y1), ViewRows, PageLimit * InventoryModel.Rows);

    /// <summary>An equipment change (scripted loadout swap, equip, or unequip) happened: stale off-stream backpack pages,
    /// and if the currently streamed page is visible and idle, ask for it again once so scripted moves on that page show.</summary>
    public void RefreshBackpackForEquip()
    {
        Model.Stale(Clock());
        if (Model.Awaiting < 0 && Model.Selected >= 0)
        {
            BagView(out int first, out int last);
            if (Model.Selected >= first && Model.Selected <= last) Model.Again(Model.Selected);
        }
    }

    /// <summary>Turn to the page whose tab a drag has rested on for <see cref="TabDwellSec"/>; moving to another tab, or
    /// off the strip, starts the wait again.</summary>
    private void TabDwellTick(long now)
    {
        int over = Carrying && _tabs.On && HitTest(_mx, _my) is { Kind: InvHitKind.Tab } t ? t.Index : -1;
        if (over != _tabHover) { _tabHover = over; _tabHoverAt = now; return; }
        if (over >= 0 && over != Page && now - _tabHoverAt >= (long)(TabDwellSec * Stopwatch.Frequency)) SetPage(over);
    }

    /// <summary>Per frame, before the emit: the scrolled view glides toward its target and, with <see cref="DragScroll"/>, runs
    /// while a drag hovers its top or bottom edge; the loot pane's view does the same (<see cref="LootTick"/>). Alloc-free.</summary>
    public void Tick()
    {
        long now = Clock();
        float dt = _tickAt == 0 ? 0f : Math.Min(0.1f, (now - _tickAt) / (float)Stopwatch.Frequency);
        _tickAt = now;
        if (!Open) return;
        if (Targeting()) { _tip.Cut(); Hovered(InventoryModel.Invalid); if (StickyDragging) CancelGrab(); }
        if (StickyDragging && ((_dragFromLoot && !LootShown) || Info(_dragOid) is var carried && (carried.Oid != _dragOid || carried.Ghost)))
            CancelGrab();
        if (!Loot.Open) _wornSent = true;
        if (Model.BackpackChanged(out bool equipChanged))
        {
            if (equipChanged) RefreshBackpackForEquip();
            else if (!GroupsMoving && !Sorting) Model.Stale(now);
        }
        if (Loot.Open)
        {
            if (_lootEpoch >= 0 && _lootEpoch != Loot.Epoch && !GroupsMoving && !Sorting) Model.Stale(now);
            _lootEpoch = Loot.Epoch;
        }
        else _lootEpoch = -1;
        GroupsTick(now);
        SortTick(now);
        MeetTick();
        KeepTick(now);
        TakeAllTick(now);
        SearchPagesTick();
        LootTick(dt);
        TabDwellTick(now);
        if (!Scrolled) return;
        if (DragScroll && Carrying && _mx >= Sx(_grid.X0) && _mx < Sx(_grid.X1) && _my >= Sy(_grid.Y0) && _my < Sy(_grid.Y1))
        {
            float edge = Cell * S / 2f;
            int run = _my < Sy(_grid.Y0) + edge ? -1 : _my > Sy(_grid.Y1) - edge ? 1 : 0;
            if (run != 0) Top = _target = Math.Clamp(Top + run * EdgeRowsPerSec * dt, 0f, MaxTop);
        }
        if (!UiMotion.SmoothScroll)
        {
            Top = _target;
        }
        else
        {
            float rate = UiMotion.ScaleRate(GlideRate);
            Top += (_target - Top) * (1f - MathF.Exp(-rate * dt));
            if (MathF.Abs(_target - Top) < 0.005f) Top = _target;
        }
    }

    // ---- input ----

    /// <summary>A drop released over an open store's item box sells, as the stock box's <c>ProcessItemDrop</c> does with no
    /// confirm. Backpack items and open player bags (<paramref name="fromItemBag"/>) sell; worn slots stay protected.</summary>
    internal static bool SellsOn(in InvAction drop, bool overStoreBox, bool fromItemBag = false)
        => overStoreBox && drop.Mask == 0 && (drop.Other == 0 || fromItemBag);

    /// <summary><c>CGuiBarterInvBox::GetGuiObjType</c>'s tag: the player's own side of an open trade.</summary>
    internal const int BarterBoxTag = 0x42617274;   // not-an-offset: 'Bart'

    /// <summary>A drop released over the engine GUI box tagged <paramref name="boxTag"/> offers the item in the trade: on the
    /// player's own side, from the backpack, as the stock <c>HandleDragDropAsDest</c> refuses any other source there.</summary>
    internal static bool OffersOn(in InvAction drop, int boxTag)
        => boxTag == BarterBoxTag && drop.Mask == 0 && drop.Other == 0;

    /// <summary>A drop released over a quickbar button assigns there: from the backpack, a worn slot or an open item bag
    /// (<paramref name="fromItemBag"/>), refusing non-item containers as <c>CGuiQuickButton::HandleDragDropAsDest</c> does.</summary>
    internal static bool AssignsQuickbar(in InvAction drop, bool fromItemBag)
        => drop.Other == 0 || fromItemBag;

    /// <summary>One axis of the cell a drop lands in, as <c>CGuiMultiInvbox::CalculateDropPosition</c> works it in single
    /// precision: the <paramref name="size"/>-cell item centred on the hit, 33-pixel cells of 0.01 GUI units, kept inside.</summary>
    internal static int DropCell(float hit, float origin, int size, int count) => RustHost.InvDropCell(hit, origin, size, count);

    /// <summary>The first cell of a <paramref name="size"/>-cell footprint centred on a point <paramref name="px"/> pixels into a
    /// line of <paramref name="count"/> 33-pixel cells, rounded and kept inside, as <c>CalculateDropPosition</c> works it.</summary>
    private static int CentredCell(float px, int size, int count) => RustHost.InvCentredCell(px, size, count);

    /// <summary>The stock grid's double-click on a backpack item: a bag is used, a cast-spell item raises its target
    /// cursor, anything else does nothing. The worn slots have no double-click in the stock panel.</summary>
    private void DoubleClick(uint oid, float px, float py)
    {
        int i = Model.Find(oid);
        if (i < 0) return;
        ref InvItem it = ref Model.Items[i];
        if (it.Container) Act?.Invoke(new InvAction(InvActKind.Use, oid, X: (int)px, Y: (int)py));
        else if (it.CastSpell) Act?.Invoke(new InvAction(InvActKind.Aim, oid));
    }

    /// <summary>A press or release. <paramref name="mods"/> is the SDL modifier state and <paramref name="clicks"/> SDL's
    /// click count. Consumed when over the window, or while a gesture it started is live.</summary>
    public bool MouseButton(bool down, int button, float px, float py, int mods, int clicks = 1)
    {
        if (!Open) return false;
        _mx = px; _my = py;
        if (!down) return Release(button, px, py, mods);
        if (Targeting() && StickyDragging) CancelGrab();
        if (StickyDragging)
        {
            _tip.Cut();
            if (button != ButtonLeft)
            {
                RustHost.InvGrabPressOther(ref _grab);
                SyncSticky();
                OwnButton(button);
                return true;
            }
            InvHit sh = HitTest(px, py);
            uint soid = ItemUnder(sh);
            byte sact = RustHost.InvGrabPressLeft(
                ref _grab,
                onItem: soid != InventoryModel.Invalid,
                sameItem: soid == _dragOid && soid != InventoryModel.Invalid,
                clicks: clicks);
            SyncSticky();
            if (sact == RustHost.InvGrabActDoubleClick)
            {
                _lastClickOid = InventoryModel.Invalid;
                if (_dragFromLoot) TakeAuto(_dragOid);
                else if (_dragFromSlot < 0) DoubleClick(_dragOid, px, py);
                return true;
            }
            if (sact == RustHost.InvGrabActDrop)
            {
                InvAction? a = Drop(sh, Contains(px, py));
                if (a is { } act) Act?.Invoke(act);
                return true;
            }
            return true;
        }
        if (!Contains(px, py)) { if (SearchFocused) SearchFocused = false; return false; }
        _tip.Cut();
        if (Holding && HeldPress(button, px, py, clicks)) return true;
        InvHit h = HitTest(px, py);
        if (h.Kind is not (InvHitKind.Search or InvHitKind.SearchClear)) SearchFocused = false;
        if (h.Kind != InvHitKind.LootTakeAll) _takeFrom = InventoryModel.Invalid;
        uint oid = ItemUnder(h);

        if (Targeting())
        {
            if (button == ButtonRight) { _passedRight = true; return false; }
            if (button == ButtonLeft && oid != InventoryModel.Invalid)
            {
                Act?.Invoke(new InvAction(InvActKind.Target, oid));
                return true;
            }
        }

        if (button == ButtonRight)
        {
            OwnButton(button);
            if (RustHost.InvGrabPressOther(ref _grab) == RustHost.InvGrabActCancel) { SyncSticky(); return true; }
            if (oid != InventoryModel.Invalid)
            {
                byte tradeAct = ClassifyQuickSell(h, oid, rightClick: true, mods);
                if (tradeAct == RustHost.StoreActRefuseEquipped)
                {
                    Act?.Invoke(new InvAction(InvActKind.Refused, oid, Text: "Unequip this item before quick-selling.", Sound: CannotEquip));
                    return true;
                }
                if (tradeAct == RustHost.StoreActSell)
                {
                    if (!ReadOnly && !Info(oid).Ghost) Act?.Invoke(new InvAction(InvActKind.Sell, oid));
                    return true;
                }
                if (tradeAct == RustHost.StoreActSellMulti)
                {
                    if (!ReadOnly && !Info(oid).Ghost) Act?.Invoke(new InvAction(InvActKind.SellMulti, oid));
                    return true;
                }
                Act?.Invoke(new InvAction(InvActKind.Radial, oid, X: (int)px, Y: (int)py));
            }
            return true;
        }
        if (button != ButtonLeft) { RustHost.InvGrabPressOther(ref _grab); SyncSticky(); OwnButton(button); return true; }

        switch (h.Kind)
        {
            case InvHitKind.Close: UiSound.PlayButton(); Act?.Invoke(new InvAction(InvActKind.Close)); return true;
            case InvHitKind.LootClose: UiSound.PlayButton(); Act?.Invoke(new InvAction(InvActKind.CloseLoot, Other: Loot.Oid)); return true;
            case InvHitKind.LootTakeAll: StartTakeAll(); return true;
            case InvHitKind.Refresh: PressRefresh(); return true;
            case InvHitKind.MovePage or InvHitKind.LootMovePage: PressMovePage(h.Kind == InvHitKind.LootMovePage); return true;
            case InvHitKind.Sort: PressSort(px, py); return true;
            case InvHitKind.Search: SearchFocused = true; return true;
            case InvHitKind.SearchClear: PressSearchClear(); return true;
            case InvHitKind.Tab: if (h.Index != Page) UiSound.PlaySelect(); SetPage(h.Index); return true;
            case InvHitKind.Scroll:
                if (ArrowAt(py, Sy(_scroll.Y0), Sy(_scroll.Y1)) is int step and not 0)
                    _target = Math.Clamp(_target + step, 0f, Math.Max(0f, PageLimit * InventoryModel.Rows - ViewRows));
                else { _scrolling = true; ScrollTo(py); }
                return true;
            case InvHitKind.LootScroll:
                if (ArrowAt(py, Ly(LootGridY), Ly(LootGridY + LootViewRows * Cell)) is int lstep and not 0)
                    LootNudge(lstep);
                else { _lootScrolling = true; LootScrollTo(py); }
                return true;
            case InvHitKind.Gold: if (!ReadOnly) { UiSound.PlayButton(); Act?.Invoke(new InvAction(InvActKind.Gold)); } return true;
            case InvHitKind.Title or InvHitKind.LootTitle:
                Mover.Grab(px, py, 0);
                return true;
        }
        // With Alt the release decides: a click locks, a drag is a box, so neither may happen on the press.
        bool locks = h.Kind == InvHitKind.Cell && LocksAt(mods);
        if (locks && (Locking || !GroupsOn)) { ToggleLock(h, oid); return true; }
        if (oid == InventoryModel.Invalid)
        {
            _pickedCount = 0; _pressMods = mods;
            if (GroupsOn && !Targeting() && h.Kind is InvHitKind.Cell or InvHitKind.LootCell) BandStart(h);
            return true;
        }
        bool loot = h.Kind == InvHitKind.LootCell;
        if (locks) { mods = SdlKeymod.LAlt; clicks = 1; }   // not a split, a quick move or a double-click too

        if ((mods & (SdlKeymod.Shift | SdlKeymod.Ctrl)) != 0)
        {
            byte tradeAct = ClassifyQuickSell(h, oid, rightClick: false, mods);
            if (tradeAct == RustHost.StoreActRefuseEquipped)
            {
                Act?.Invoke(new InvAction(InvActKind.Refused, oid, Text: "Unequip this item before quick-selling.", Sound: CannotEquip));
                return true;
            }
            if (tradeAct == RustHost.StoreActSell)
            {
                if (!ReadOnly && !Info(oid).Ghost) Act?.Invoke(new InvAction(InvActKind.Sell, oid));
                return true;
            }
            if (tradeAct == RustHost.StoreActSellMulti)
            {
                if (!ReadOnly && !Info(oid).Ghost) Act?.Invoke(new InvAction(InvActKind.SellMulti, oid));
                return true;
            }
        }

        if (clicks >= 2 && oid == _lastClickOid)
        {
            _lastClickOid = InventoryModel.Invalid;
            if (loot) TakeAuto(oid);
            else DoubleClick(oid, px, py);
            return true;
        }
        if ((mods & SdlKeymod.Ctrl) != 0)
        {
            if (loot) TakeAuto(oid);
            else QuickMove(oid);
            return true;
        }
        if (ReadOnly) return true;
        if (!loot && (mods & SdlKeymod.Shift) != 0 && Info(oid) is { Stackable: true, Stack: > 1 } stack)
        {
            Act?.Invoke(new InvAction(InvActKind.Split, oid, X: stack.Stack / 2));
            return true;
        }
        if (GroupsOn && h.Kind == InvHitKind.Cell && (mods & SdlKeymod.Shift) != 0 && Info(oid).Container) { LiftBag(oid); return true; }
        _pressedPicked = GroupsOn && h.Kind != InvHitKind.Slot && (mods & SdlKeymod.LAlt) == 0 && PickedAt(loot, Info(oid));
        if (!_pressedPicked) _pickedCount = 0;

        RustHost.InvGrabPressLeft(ref _grab, onItem: true, sameItem: false, clicks: clicks);
        _pressX = px; _pressY = py; _pressMods = mods; _dragOid = oid;
        _dragFromLoot = loot;
        _dragFromSlot = h.Kind == InvHitKind.Slot ? h.Index : -1;
        InvItem it = Info(oid);
        _dragW = Math.Max(1, it.W); _dragH = Math.Max(1, it.H);
        if (_dragFromSlot < 0) { _grabCx = h.X - it.X; _grabCy = h.Y - it.Y; }
        else { _grabCx = (_dragW - 1) / 2; _grabCy = (_dragH - 1) / 2; }
        SyncSticky();
        return true;
    }

    /// <summary>Pointer motion; true when consumed. A drag keeps its state everywhere but consumes motion only over the
    /// window, so outside it the engine's own hover highlights the drop target.</summary>
    public bool MouseMove(float px, float py)
    {
        if (!Open) return false;
        _mx = px; _my = py;
        if (Mover.Motion(px, py)) return true;   // a title drag: the frame places the window (NewFrame)
        if (_scrolling) { ScrollTo(py); return true; }
        if (_lootScrolling) { LootScrollTo(py); return true; }
        if (_band) { BandTo(px, py); return true; }
        if (_grab.Phase == RustHost.InvGrabPressed
            && (MathF.Abs(px - _pressX) > DragSlop * S || MathF.Abs(py - _pressY) > DragSlop * S))
        {
            if (_pressedPicked) { LiftPicked(_pressX, _pressY, byDrag: true); return true; }
            if (GroupsOn && _dragFromSlot < 0 && (_pressMods & SdlKeymod.LAlt) != 0)
            {
                CancelGrab();
                BandStart(HitTest(_pressX, _pressY));
                BandTo(px, py);
                return true;
            }
            RustHost.InvGrabMotion(ref _grab, crossedSlop: true, isGhost: Info(_dragOid).Ghost);
            SyncSticky();
        }
        if (Carrying)
        {
            return Contains(px, py);   // outside, the engine hovers as usual: the quickbar button and world object light up
        }
        if (!Contains(px, py)) { _tip.Leave(); Hovered(InventoryModel.Invalid); return false; }
        if (EngineDragging()) { _tip.Leave(); return false; }   // the engine moves the icon it drags on this motion
        HoverTip(px, py);
        return true;
    }

    /// <summary>Wheel over the grid, scrollbar or tabs: a page per notch tabbed, <see cref="WheelRows"/> rows scrolled; over
    /// the loot pane's grid or scrollbar, <see cref="WheelRows"/> rows of it. SDL sign: + = away from the player = up.</summary>
    public bool MouseWheel(int dy)
    {
        if (!Open || !Contains(_mx, _my)) return false;
        InvHit h = HitTest(_mx, _my);
        if (h.Kind is InvHitKind.LootCell or InvHitKind.LootScroll && dy != 0)
            LootNudge(dy > 0 ? -WheelRows : WheelRows);
        else if (h.Kind is InvHitKind.Cell or InvHitKind.Tab or InvHitKind.Scroll && dy != 0)
        {
            if (!Scrolled) SetPage(Page + (dy > 0 ? -1 : 1));
            else _target = Math.Clamp(_target + (dy > 0 ? -WheelRows : WheelRows), 0f, MaxTop);
        }
        return true;
    }

    /// <summary>Keys: typing into a focused search box; Ctrl+F focuses it; Esc closes (or clears and leaves the box,
    /// or ends a drag, a group's moves, a sort or the locking of single items, or closes the open container, as its X does);
    /// PageUp/PageDown turn a page. A sort takes the rest. <paramref name="mods"/> is the SDL modifier state. Returns consumed.</summary>
    public bool Key(uint key, int mods = 0)
    {
        if (!Open) return false;
        if (key == KeyEscape && Targeting() && !SearchFocused) return false;
        if (key == KeyEscape)
        {
            if (CancelGrab() || CancelHold() || StopGroups() || StopSort() || EndLocking()) return true;
            if (_band || _pickedCount > 0) { _band = false; _pickedCount = 0; return true; }
            if (SearchFocused) { Search = ""; SearchFocused = false; return true; }
            if (LootShown && InventoryKnobs.EscClosesContainerFirst.V) { Act?.Invoke(new InvAction(InvActKind.CloseLoot, Other: Loot.Oid)); return true; }
            Act?.Invoke(new InvAction(InvActKind.Close));
            return true;
        }
        if (Sorting) return key is KeyPageUp or KeyPageDown || key == KeyF && (mods & SdlKeymod.Ctrl) != 0;
        if (!Dragging && key == KeyF && (mods & SdlKeymod.Ctrl) != 0 && SearchOn && _search.On) { SearchFocused = true; return true; }
        if (SearchFocused)
        {
            if (key == KeyReturn) SearchFocused = false;
            else if (key == KeyBackspace && Search.Length > 0) Search = Search[..^1];
            return true;
        }
        if (key == KeyPageUp) { SetPage(Page - 1); return true; }
        if (key == KeyPageDown) { SetPage(Page + 1); return true; }
        return false;
    }

    /// <summary>Typed text into the focused search box.</summary>
    public void Type(string s)
    {
        if (SearchFocused && Search.Length < 32) Search += s;
    }

    private void OwnButton(int button)
    {
        if ((uint)button < 32u) _ownedButtons |= 1u << button;
    }

    private bool TryQuickSellClick(float px, float py, int effMods)
    {
        if (!StoreOpen() || Store.StoreKnobs.QuickSellMode != RustHost.QuickSellClick) return false;
        InvHit rh = HitTest(px, py);
        uint roid = ItemUnder(rh);
        if (roid != _dragOid || roid == InventoryModel.Invalid) return false;
        byte tradeAct = ClassifyQuickSell(rh, roid, rightClick: false, effMods);
        if (tradeAct == RustHost.StoreActRefuseEquipped)
        {
            Act?.Invoke(new InvAction(InvActKind.Refused, roid, Text: "Unequip this item before quick-selling.", Sound: CannotEquip));
            return true;
        }
        if (tradeAct == RustHost.StoreActSell && !ReadOnly && !Info(roid).Ghost)
        {
            Act?.Invoke(new InvAction(InvActKind.Sell, roid));
            return true;
        }
        return false;
    }

    private bool Release(int button, float px, float py, int mods)
    {
        if (button == ButtonRight && _passedRight) { _passedRight = false; return false; }
        if (button != ButtonLeft)
        {
            uint bit = (uint)button < 32u ? 1u << button : 0u;
            if ((_ownedButtons & bit) == 0) return false;
            _ownedButtons &= ~bit;
            return true;
        }
        if (Mover.Active) { Mover.Release(px, py); return true; }
        if (_scrolling) { _scrolling = false; return true; }
        if (_lootScrolling) { _lootScrolling = false; return true; }
        if (_band) { BandEnd(); if (LocksAt(_pressMods)) UnlockWaiting(); return true; }
        if (_heldByDrag)
        {
            InvHit held = HitTest(px, py);
            if (held.Kind is InvHitKind.Cell or InvHitKind.LootCell or InvHitKind.Tab) DropHeld(held);
            CancelHold();
            return true;
        }
        int pressMods = _pressMods, effMods = pressMods | mods;
        _pressMods = 0;
        if (_grab.Phase == RustHost.InvGrabPressed)
        {
            if (!_dragFromLoot && _dragFromSlot < 0 && LocksAt(pressMods))
            {
                uint oid = _dragOid;
                CancelGrab();
                ToggleLock(default, oid);
                return true;
            }
            _lastClickOid = _dragOid;
            bool quickSellHandled = TryQuickSellClick(px, py, effMods);
            if (_pressedPicked && ClickGrab && !quickSellHandled) { LiftPicked(px, py, byDrag: false); return true; }
            InvItem cur = Info(_dragOid);
            bool canSticky = !ReadOnly && cur.Oid == _dragOid && !cur.Ghost;
            byte ract = RustHost.InvGrabReleaseLeft(ref _grab, ClickGrab, canSticky, quickSellHandled);
            SyncSticky();
            if (ract == RustHost.InvGrabActPickUp) _tip.Cut();
            return true;
        }
        byte act = RustHost.InvGrabReleaseLeft(ref _grab, ClickGrab, canSticky: false, quickSellHandled: false);
        SyncSticky();
        if (act == RustHost.InvGrabActEat) return true;
        if (act == RustHost.InvGrabActDrop)
        {
            InvAction? a = Drop(HitTest(px, py), Contains(px, py));
            if (a is { } dropAct) Act?.Invoke(dropAct);
            return true;
        }
        if (StickyDragging) return false;
        return StoreRelease(px, py);
    }

    /// <summary>The engine's drag the backpack takes: a store item (<paramref name="kind"/> Buy), else one dragged off the
    /// player's own side of a trade (Reclaim). <c>W</c> 0 when neither.</summary>
    internal (uint Oid, int W, int H) BoxDrag(out InvActKind kind)
    {
        kind = InvActKind.Buy;
        (uint Oid, int W, int H) d = StoreDrag();
        if (d.W > 0) return d;
        kind = InvActKind.Reclaim;
        return BarterDrag();
    }

    /// <summary>A release with no press of the window's own: over the window during the engine's store or trade drag, a Buy
    /// or a Reclaim at the free cell under the centred footprint, or for the server to place. The release passes on, so the
    /// engine's drag ends.</summary>
    private bool StoreRelease(float px, float py)
    {
        (uint oid, int w, int h) = BoxDrag(out InvActKind kind);
        if (w <= 0) return false;
        if (!Contains(px, py)) return false;
        if (!StoreCell(px, py, oid, w, h, out int x, out int y)) x = y = AutoCell;
        Act?.Invoke(new InvAction(kind, oid, X: x, Y: y));
        return false;
    }

    /// <summary>The free cell a <paramref name="w"/>x<paramref name="h"/> store item let go at (<paramref name="px"/>,
    /// <paramref name="py"/>) lands in, its footprint centred on the pointer; false where the server places it, as for an
    /// item bigger than a page.</summary>
    private bool StoreCell(float px, float py, uint oid, int w, int h, out int x, out int y)
    {
        x = y = 0;
        InvHit hit = HitTest(px, py);
        if (hit.Kind != InvHitKind.Cell || w > InventoryModel.Cols || h > InventoryModel.Rows) return false;
        int page = hit.Y / InventoryModel.Rows;
        x = CentredCell((px - Sx(_grid.X0)) / S, w, InventoryModel.Cols);
        y = page * InventoryModel.Rows + CentredCell(Top * Cell + (py - Sy(_grid.Y0)) / S - page * InventoryModel.Rows * Cell, h, InventoryModel.Rows);
        return !Model.Blank(page) && Model.Fits(x, y, w, h, oid, PageLimit);
    }

    /// <summary>The drop rules for the dragged item over <paramref name="h"/>: a cell -> Move / Unequip / Take / Merge / into a
    /// bag, to a cell the server picks when a slot or loot item does not fit there; a tab -> the first free cell from that
    /// page on; a slot -> Equip (the server swaps the worn one out) / Merge; a loot cell -> <see cref="LootDrop"/>; outside
    /// -> Drop at the release point. The per-frame preview passes <paramref name="describe"/> false: a refusal builds no text.</summary>
    internal InvAction? Drop(InvHit h, bool inside, bool describe = true)
    {
        uint oid = _dragOid;
        InvItem it = Info(oid);
        if (!inside)
            return new InvAction(InvActKind.Drop, oid, _dragFromSlot >= 0 ? InventoryModel.Slots[_dragFromSlot].Mask : 0u, (int)_mx, (int)_my,
                                 Other: _dragFromLoot ? Loot.Oid : 0u);
        if (h.Kind == InvHitKind.LootCell) return LootDrop(h, describe);
        InvActKind toBag = _dragFromSlot >= 0 ? InvActKind.Unequip : _dragFromLoot ? InvActKind.Take : InvActKind.Move;
        uint from = _dragFromLoot ? Loot.Oid : 0u;
        bool inBag = _dragFromSlot < 0 && !_dragFromLoot;
        if (h.Kind == InvHitKind.Cell)
        {
            Footprint(h, InventoryModel.Cols, InventoryModel.Rows, out int x, out int y);
            int under = Model.ItemAt(h.X, h.Y);
            InvItem below = under >= 0 ? Model.Items[under] : default;
            bool other = under >= 0 && below.Oid != oid;
            if (other && Mergeable(below, it)) return new InvAction(InvActKind.Merge, below.Oid, Other: oid);
            if (Model.Blank(y / InventoryModel.Rows)) return new InvAction(InvActKind.Refused, oid, Text: describe ? Loading : "");
            if (other && below.Container && !it.Container)
            {
                if (_dragFromLoot && below.Oid == Loot.Oid)
                    return new InvAction(InvActKind.Refused, oid, Text: describe ? "Already in that container." : "");
                return new InvAction(_dragFromSlot >= 0 ? InvActKind.Unequip : InvActKind.Put, oid, X: AutoCell, Y: AutoCell, Other: below.Oid);
            }
            if (!Model.Fits(x, y, _dragW, _dragH, oid, PageLimit))
                return inBag ? new InvAction(InvActKind.Refused, oid, Text: describe ? "No room there." : "")
                             : new InvAction(toBag, oid, X: AutoCell, Y: AutoCell, Other: from);
            if (inBag && it.X == x && it.Y == y) return null;
            return new InvAction(toBag, oid, X: x, Y: y, Other: from);
        }
        if (h.Kind == InvHitKind.Tab)
        {
            if (inBag && it.Y / InventoryModel.Rows == h.Index) return null;
            if (!Model.FirstFree(_dragW, _dragH, h.Index, PageLimit, out int x, out int y))
                return new InvAction(InvActKind.Refused, oid, Text: describe ? "Your backpack is full." : "");
            return new InvAction(toBag, oid, X: x, Y: y, Other: from);
        }
        if (h.Kind == InvHitKind.Slot)
        {
            if (h.Index == _dragFromSlot) return null;
            SlotDef d = InventoryModel.Slots[h.Index];
            InvItem held = Model.Equipped[h.Index];
            if (held.Oid != InventoryModel.Invalid && Mergeable(held, it))
                return new InvAction(InvActKind.Merge, held.Oid, Other: oid);
            if ((it.SlotMask & d.Mask) == 0)
                return new InvAction(InvActKind.Refused, oid, Text: describe ? $"That can't be worn in the {_slots[h.Index].Label.ToLowerInvariant()} slot." : "",
                                     Sound: CannotEquip);
            return new InvAction(InvActKind.Equip, oid, d.Mask);
        }
        return null;
    }

    /// <summary>Where the dragged footprint lands for a pointer over cell <paramref name="h"/> of a
    /// <paramref name="cols"/>-wide grid of <paramref name="rows"/>-row pages: the grabbed cell under the pointer, clamped
    /// into the pointer's page as the stock <c>CalculateDropPosition</c> clamps into the grid.</summary>
    private void Footprint(InvHit h, int cols, int rows, out int x, out int y)
        => RustHost.InvFootprintClamp(h.X, h.Y, _grabCx, _grabCy, _dragW, _dragH, cols, rows, out x, out y);

    private static bool Mergeable(in InvItem dst, in InvItem src)
        => dst.Stackable && src.Stackable && dst.BaseId == src.BaseId && dst.Oid != src.Oid;

    /// <summary>Ctrl+click: a backpack item goes to the first empty slot that takes it; a worn one to the first free cell
    /// from the current page on.</summary>
    private void QuickMove(uint oid)
    {
        if (ReadOnly) return;
        int slot = Model.SlotOf(oid);
        InvItem it = Info(oid);
        if (slot >= 0)
        {
            if (WaitingCell(oid, out int x, out int y) || Model.FirstFree(Math.Max(1, it.W), Math.Max(1, it.H), Page, PageLimit, out x, out y))
                Act?.Invoke(new InvAction(InvActKind.Unequip, oid, X: x, Y: y));
            else Act?.Invoke(new InvAction(InvActKind.Refused, oid, Text: "Your backpack is full."));
            return;
        }
        for (int i = 0; i < InventoryModel.Slots.Length; i++)
            if ((it.SlotMask & InventoryModel.Slots[i].Mask) != 0 && Model.Equipped[i].Oid == InventoryModel.Invalid && _slots[i].On)
            {
                Act?.Invoke(new InvAction(InvActKind.Equip, oid, InventoryModel.Slots[i].Mask));
                return;
            }
        Act?.Invoke(new InvAction(InvActKind.Refused, oid, Text: it.SlotMask == 0 ? "That can't be equipped." : "No free slot takes that."));
    }

    /// <summary>The engine's target cursor is up and the pointer is over the window, which then grades the cursor in place of
    /// the world behind it: <paramref name="oid"/> is the item under the pointer, <see cref="InventoryModel.Invalid"/> when none.</summary>
    public bool Aim(out uint oid)
    {
        oid = InventoryModel.Invalid;
        if (!Contains(_mx, _my) || !Targeting()) return false;
        oid = ItemUnder(HitTest(_mx, _my));
        return true;
    }

    private byte ClassifyQuickSell(InvHit h, uint oid, bool rightClick, int mods)
    {
        if (oid == InventoryModel.Invalid || Locking) return RustHost.StoreActNone;
        bool isEquipped = h.Kind == InvHitKind.Slot;
        if (!isEquipped && h.Kind != InvHitKind.Cell && !(h.Kind == InvHitKind.LootCell && Loot.IsItem))
            return RustHost.StoreActNone;
        bool isContainer = !isEquipped && Info(oid).Container;
        return RustHost.StoreClassifyInvClick(
            Store.StoreKnobs.Enabled.V,
            StoreOpen(),
            Store.StoreKnobs.QuickSellMode,
            Store.StoreKnobs.MultiSell.V,
            Store.StoreKnobs.GuardEquipped.V,
            isEquipped,
            isContainer,
            rightClick,
            (mods & SdlKeymod.Shift) != 0,
            (mods & SdlKeymod.Ctrl) != 0,
            (mods & (SdlKeymod.LAlt | SdlKeymod.RAlt)) != 0);
    }

    /// <summary>The item under a hit, from the backpack, a slot or the loot.</summary>
    private uint ItemUnder(InvHit h)
    {
        if (h.Kind == InvHitKind.Cell) { int i = Model.ItemAt(h.X, h.Y); return i >= 0 ? Model.Items[i].Oid : InventoryModel.Invalid; }
        if (h.Kind == InvHitKind.LootCell) { int i = Loot.ItemAt(h.X, h.Y); return i >= 0 ? Loot.Items[i].Oid : InventoryModel.Invalid; }
        if (h.Kind == InvHitKind.Slot) return Model.Equipped[h.Index].Oid;
        return InventoryModel.Invalid;
    }

    /// <summary>The backpack, worn or loot item <paramref name="oid"/>, or one on its way out of a closed bag; default when none.</summary>
    internal InvItem Info(uint oid)
    {
        int i = Model.Find(oid);
        if (i >= 0) return Model.Items[i];
        int s = Model.SlotOf(oid);
        if (s >= 0) return Model.Equipped[s];
        i = Loot.Find(oid);
        return i >= 0 ? Loot.Items[i] : MovingInfo(oid);
    }

    /// <summary>The item currently under (<paramref name="px"/>, <paramref name="py"/>) and its screen rectangle (for rich cards). Zero-alloc.</summary>
    public bool TryGetHoveredItem(float px, float py, out uint oid, out float x, out float y, out float w, out float h)
    {
        oid = InventoryModel.Invalid; x = y = w = h = 0f;
        if (!Open || Carrying || _band || Mover.Active || _scrolling || _lootScrolling || Targeting() || EngineDragging() || !Contains(px, py))
            return false;
        InvHit hit = HitTest(px, py);
        if (hit.Kind == InvHitKind.Cell && Model.ItemAt(hit.X, hit.Y) is int i and >= 0)
        {
            ref InvItem it = ref Model.Items[i];
            if (!CellRect(it.X, it.Y, out x, out y, it.H)) return false;
            oid = it.Oid; w = Math.Max(1, it.W) * Cell * S; h = Math.Max(1, it.H) * Cell * S;
            return true;
        }
        if (hit.Kind == InvHitKind.LootCell && Loot.ItemAt(hit.X, hit.Y) is int li and >= 0)
        {
            ref InvItem it = ref Loot.Items[li];
            if (!LootCellRect(it.X, it.Y, out x, out y, it.H)) return false;
            oid = it.Oid; w = Math.Max(1, it.W) * Cell * S; h = Math.Max(1, it.H) * Cell * S;
            return true;
        }
        if (hit.Kind == InvHitKind.Slot && Model.Equipped[hit.Index].Oid != InventoryModel.Invalid)
        {
            ref Box b = ref _slots[hit.Index];
            oid = Model.Equipped[hit.Index].Oid;
            x = Sx(b.X0); y = Sy(b.Y0); w = (b.X1 - b.X0) * S; h = (b.Y1 - b.Y0) * S;
            return true;
        }
        return false;
    }

    /// <summary>Insert <c> (stack)</c> at the end of the first line (before the first newline) when <paramref name="stack"/> &gt; 1.</summary>
    internal static string InsertStack(string text, int stack)
    {
        if (stack <= 1 || text.Length == 0) return text;
        int nl = -1;
        for (int i = 0; i < text.Length;)
        {
            int tok = ColorTokens.At(text, i, out _, out _);
            if (tok > 0) { i += tok; continue; }
            if (text[i] is '\r' or '\n') { nl = i; break; }
            i++;
        }
        return nl < 0 ? $"{text} ({stack})" : $"{text[..nl]} ({stack}){text[nl..]}";
    }

    private void HoverTip(float px, float py)
    {
        if (Targeting()) { _tip.Cut(); Hovered(InventoryModel.Invalid); return; }
        InvHit h = HitTest(px, py);
        uint oid = ItemUnder(h);
        bool playerOwnedHit = h.Kind is InvHitKind.Cell or InvHitKind.Slot || (h.Kind == InvHitKind.LootCell && Loot.IsItem);
        Hovered(playerOwnedHit ? oid : InventoryModel.Invalid);
        if (oid != InventoryModel.Invalid)
        {
            if (SuppressItemTip != null && SuppressItemTip(oid)) { _tip.Cut(); return; }
            bool showStore = playerOwnedHit && StoreOpen() && Store.StoreKnobs.Tooltips.V && StoreTipOf != null;
            if (_tip.Key is uint k && k == oid && _tipHasStore == showStore) return;
            _tipHasStore = showStore;
            InvItem it = Info(oid);
            string raw = (TipOf ?? NameOf)?.Invoke(oid) ?? "";
            string text = InsertStack(ColorTokens.DecodeEngineText(raw), it.Stack);
            if (showStore)
            {
                string extra = StoreTipOf!(oid);
                if (extra.Length > 0) text = text.Length > 0 ? $"{text}\n{extra}" : extra;
            }
            _tip.Hover(oid, text, px, py, py + 16f * S);
            return;
        }
        if (h.Kind == InvHitKind.Slot) { _tip.Hover(_slots[h.Index].Label, _slots[h.Index].Label, px, py, py + 16f * S); return; }
        if (h.Kind is InvHitKind.MovePage or InvHitKind.LootMovePage)
        {
            string say = GroupsMoving ? MoveStopTip : MovePageTip;
            _tip.Hover(say, say, px, py, py + 16f * S);
            return;
        }
        if (h.Kind == InvHitKind.Sort)
        {
            string say = Sorting ? SortStopTip : Locking ? LockDoneTip : SortTip;
            _tip.Hover(say, say, px, py, py + 16f * S);
            return;
        }
        if (h.Kind == InvHitKind.Gold) { _tip.Hover(_goldButton.Label, _goldButton.Label, px, py, py + 16f * S); return; }
        if (InventoryKnobs.Kilograms.V && In(_weight, px, py))
        {
            string kg = WeightText(Model.WeightTenths, Model.MaxWeight, true, "");
            if (_tip.Key is string k && k == kg) return;
            _tip.Hover(kg, kg, px, py, py + 16f * S);
            return;
        }
        if (PlaceTip(h) is { } place) { _tip.Hover(place, place, px, py, py + 16f * S); return; }
        _tip.Leave();
    }

    // ---- in-flight moves ----

    /// <summary>Where an in-flight item sits and where it is headed: the backpack, a slot, the loot pane, or out of view.</summary>
    private const byte AtBag = 0, AtSlot = 1, AtLoot = 2, AtNone = 3;
    private struct Pending { public uint Oid; public int FromX, FromY, FromStack, ToX, ToY; public byte From, To; public long At; }
    private readonly Pending[] _pending = new Pending[MaxPending];
    private int _pendingCount;

    /// <summary>An item action went to the engine: until the server answers (the item's confirmed cell changes, it leaves
    /// the backpack, slot or loot, or <see cref="PendingSec"/> passes) the item draws ghosted -- at its destination when that
    /// is in the same grid -- and cannot be dragged again: the stock panel's ghost (§5.1), kept here because CX does not
    /// write the engine's pending fields. The pages the action lands on are touched (<see cref="Touch"/>).</summary>
    public void MarkPending(in InvAction a)
    {
        NoteNamed(a);
        // The sort watches its own merge, and asks for pages at its own pace.
        if (Sorting && a.Kind == InvActKind.Merge) return;
        Touch(a);
        if (a.Kind is not (InvActKind.Move or InvActKind.Unequip or InvActKind.Equip or InvActKind.Merge or InvActKind.Split
                           or InvActKind.Drop or InvActKind.Take or InvActKind.Put or InvActKind.Sell)) return;
        uint oid = a.Kind == InvActKind.Merge ? a.Other : a.Oid;
        InvItem it = Info(oid);
        if (a.Kind == InvActKind.Equip && it.Unusable) return;
        byte to = a.Kind switch
        {
            _ when a.X == AutoCell || OnTheMove(oid) => AtNone,
            InvActKind.Move or InvActKind.Unequip or InvActKind.Take => AtBag,
            InvActKind.Put when a.Other == Loot.Oid => AtLoot,
            InvActKind.Equip => AtSlot,
            _ => AtNone,
        };
        if (_pendingCount == MaxPending) Array.Copy(_pending, 1, _pending, 0, --_pendingCount);
        _pending[_pendingCount++] = new Pending { Oid = oid, FromX = it.X, FromY = it.Y, FromStack = it.Stack, From = Where(oid), To = to, ToX = a.X, ToY = a.Y, At = Clock() };
    }

    /// <summary>The server sends each grid's streamed page only, so an action whose result shows on another page touches that
    /// page (asked for next): a move's or a buy's target, the loot page a take empties, the stack a merge grows, the page a
    /// use, split, drop, aim, target or radial changes. An item the server places or removes itself (a Take it picks the cell
    /// for, the new half of a split, a store's buy, a container use, radial or target script) may touch any page, so every
    /// other backpack page goes stale. A group's moves and a sort's name every cell they change, so while they run only the page they go
    /// to is asked for, and the others once at the end (<see cref="EndGroup"/>, <see cref="EndSort"/>).</summary>
    private void Touch(in InvAction a)
    {
        long now = Clock();
        if (OnTheMove(a.Oid)) return;
        if (a.Kind is InvActKind.Take or InvActKind.Put or InvActKind.Merge or InvActKind.Split or InvActKind.Equip or InvActKind.Unequip
                   or InvActKind.Drop or InvActKind.Sell or InvActKind.SellMulti)
        {
            // By hand, the server's to place: a bag it takes from or puts into, and a bag that itself goes, is not known any more.
            _bags.Forget(a.Oid);
            _bags.Forget(a.Other);
            if (LootShown) _bags.Forget(Loot.Oid, now + (long)(BagSettleSec * Stopwatch.Frequency));
        }
        switch (a.Kind)
        {
            case InvActKind.Move or InvActKind.Unequip or InvActKind.Take or InvActKind.Put when a.X == AutoCell:
                TouchAt(a.Oid); Model.Stale(now);
                if (a.Kind is InvActKind.Take or InvActKind.Put || (Loot.Open && a.Other == Loot.Oid)) Loot.Stale(now);
                return;
            case InvActKind.Buy or InvActKind.Reclaim when a.X == AutoCell: Model.Stale(now); return;
            case InvActKind.Buy or InvActKind.Reclaim: Model.Touch(a.Y / InventoryModel.Rows); Model.Stale(now); return;
            case InvActKind.Move or InvActKind.Unequip: Model.Touch(a.Y / InventoryModel.Rows); Model.Defer(now); return;
            case InvActKind.Put: TouchAt(a.Oid); Model.Defer(now); Loot.Touch(a.Y / LootModel.Rows); Loot.Stale(now); return;
            case InvActKind.Take: TouchAt(a.Oid); Model.Touch(a.Y / InventoryModel.Rows); Model.Defer(now); Loot.Stale(now); return;
            case InvActKind.Split or InvActKind.Merge or InvActKind.Use or InvActKind.Radial or InvActKind.Aim or InvActKind.Target:
                TouchAt(a.Oid); Model.Stale(now); return;
            case InvActKind.Drop: TouchAt(a.Oid); Model.Stale(now); return;
            case InvActKind.Sell:
                TouchAt(a.Oid); Model.Stale(now);
                if (Loot.Open) Loot.Stale(now);
                return;
        }
    }

    /// <summary>Touch the page item <paramref name="oid"/> sits on, in whichever grid holds it.</summary>
    private void TouchAt(uint oid)
    {
        int i = Model.Find(oid);
        if (i >= 0) { Model.Touch(Model.Items[i].Y / InventoryModel.Rows); return; }
        i = Loot.Find(oid);
        if (i >= 0) Loot.Touch(Loot.Items[i].Y / LootModel.Rows);
    }

    private byte Where(uint oid) => Model.Find(oid) >= 0 ? AtBag : Model.SlotOf(oid) >= 0 ? AtSlot : Loot.Find(oid) >= 0 ? AtLoot : AtNone;

    /// <summary>Lay the in-flight moves over freshly filled models. A move the server leaves unanswered past
    /// <see cref="PendingSec"/> asks for its item's page again, the streamed one too: the page's truth replaces the guess.
    /// Render thread, alloc-free.</summary>
    public void ApplyPending()
    {
        long now = Clock(), ttl = (long)(PendingSec * Stopwatch.Frequency);
        for (int i = _pendingCount - 1; i >= 0; i--)
        {
            ref Pending p = ref _pending[i];
            ItemGrid? g = p.From == AtBag ? Model : p.From == AtLoot ? Loot : null;
            int gi = g?.Find(p.Oid) ?? -1, si = p.From == AtSlot ? Model.SlotOf(p.Oid) : -1;
            bool settled = p.From == AtSlot ? si < 0
                         : gi < 0 || g!.Items[gi].X != p.FromX || g.Items[gi].Y != p.FromY || g.Items[gi].Stack != p.FromStack;
            if (settled || now - p.At > ttl)
            {
                if (!settled && gi >= 0) g!.Again(p.FromY / g.GridRows);
                Array.Copy(_pending, i + 1, _pending, i, --_pendingCount - i);
                continue;
            }
            if (si >= 0) { Model.Equipped[si].Ghost = true; continue; }
            ref InvItem it = ref g!.Items[gi];
            it.Ghost = true;
            if (p.To == p.From) { it.X = p.ToX; it.Y = p.ToY; }
        }
    }

    // ---- search ----

    /// <summary>Recompute which items the search dims -- the loot's too -- when the text or an item set moved, and bring the
    /// loot's first match into view. Cold (names are an engine call); the draw only asks the set.</summary>
    public void RefreshSearch()
    {
        if (_dimEpoch == Model.Epoch && _dimLootEpoch == Loot.Epoch && _dimFor == Search) return;
        if (_dimFor != Search || _searchedOpening != Loot.OpenedAt) _lootSeek = Search.Length > 0;
        _dimEpoch = Model.Epoch; _dimLootEpoch = Loot.Epoch; _dimFor = Search; _searchedOpening = Loot.OpenedAt;
        _dim.Clear();
        if (Search.Length == 0 || NameOf == null) return;
        for (int i = 0; i < Model.Count; i++)
            if (!Matches(Model.Items[i].Oid)) _dim.Add(Model.Items[i].Oid);
        for (int i = 0; i < Model.Equipped.Length; i++)
            if (Model.Equipped[i].Oid != InventoryModel.Invalid && !Matches(Model.Equipped[i].Oid)) _dim.Add(Model.Equipped[i].Oid);
        for (int i = 0; i < Loot.Count; i++)
            if (!Matches(Loot.Items[i].Oid)) _dim.Add(Loot.Items[i].Oid);
        SeekLootMatch();
    }

    private bool Matches(uint oid) => PlainName(oid).Contains(Search, StringComparison.OrdinalIgnoreCase);

    /// <summary>An item's name as the player reads it, its colour codes stripped, for search matching. Cold: allocates.</summary>
    private string PlainName(uint oid) => Nameplate.PlateLayout.StripColours(NameOf?.Invoke(oid) ?? "", out _);
}
