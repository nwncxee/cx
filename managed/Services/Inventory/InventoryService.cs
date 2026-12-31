using System;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Radial;
using CX.Services.Setup;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>
/// The CX inventory screen. <c>CPanelInventory::SetInventoryVisible</c> is the one funnel every open and close of the
/// player's own panel goes through -- the key, the quick button, the radial, a server push -- so it is hooked: with
/// <c>inventory.enabled</c> on the vanilla panel never activates and the CX window opens instead. Actions are the
/// engine's own senders, each routed through <see cref="ServerPolicy"/> first (<c>inventory.&lt;action&gt;.route</c>).
/// </summary>
public sealed unsafe partial class InventoryService : IExtenderService
{
    private static ExtenderLog? _log;
    private static Window? _window;
    private static readonly InventoryWindow _inv = new();
    private static readonly WornWarmup _warmup = new();
    private static readonly ThemedSkin _skin = new(InventoryWindow.ExtraSkinParts());
    private static VertexBatch? _under, _over, _gridUnder, _gridOver, _lootUnder, _lootOver;
    /// <summary>Icons a frame draws at most: every backpack item and slot, and the loot pane's visible cells.</summary>
    private static readonly InvIcon[] _icons = new InvIcon[InventoryModel.MaxItems + InventoryModel.Slots.Length + 256];
    private static GlyphAtlas? _text, _small;
    private static float _textPx, _smallPx;
    /// <summary>The typeface the two faces were baked in (<c>inventory.typeface</c>).</summary>
    private static string _typeface = FontRegistry.DefaultName;
    private static int _atlasEpoch = -1, _vw, _vh;
    private static bool _layoutDirty = true, _ready, _masterOff, _facesMissing;
    private const string FaceOwner = "inventory";

    private sealed class ScaleState
    {
        public float AppliedScale = float.NaN;
        public bool ModalWas, PositionDirty;
        public int EquipSeq, ServerPanelSeq, ExternalSeq;
        /// <summary>The server opened the window itself while it had the inventory disabled (<see cref="GuiPanels.OpenedOverDisable"/>).</summary>
        public bool OpenedByServer;
    }
    private static readonly ScaleState _scale = new();
    private sealed class CarryState { public Window? Win; }
    private static readonly CarryState _carry = new();

    /// <summary>Design px of the window's two faces, × the window scale.</summary>
    private const float TextPx = 15f, SmallPx = 12f;
    /// <summary>How long a scrolled view rests on pages before the ones not sent yet are asked for: a view sweeping past costs
    /// the server nothing.</summary>
    private const float DwellSec = 0.3f;
    /// <summary>How long an off-stream refresh waits after an action, dialog node, store confirmation, or server-forced panel
    /// switch before sending <c>SelectPanel</c>: exceeds one 200 ms server <c>GameObjUpdate</c> interval plus RTT so the
    /// currently streamed page receives its delta and short scripted <c>DelayCommand</c> mutations settle before switching.</summary>
    private const float SettleSec = 0.35f;
    /// <summary>How long an asked-for page may send nothing before it counts as arrived: an empty backpack page or container
    /// sends nothing at all. The server's pass for a player is 200 or 20 ms (<c>GetGameObjectUpdateInterval</c>), doubled for
    /// a client behind, and skipped when that update is over budget -- a page that comes later still draws, only late.</summary>
    private const float QuietSec = 1f;
    private static long Ticks(float sec) => (long)(sec * System.Diagnostics.Stopwatch.Frequency);
    /// <summary><see cref="InventoryNative.BagSeq"/> when the backpack page in flight was asked for.</summary>
    private static int _bagSeqAt;
    /// <summary>A container page asked for and still not arrived after this is asked for again (a turn away and back), and
    /// the first time a session it is said, since its loader would spin on with no other sign.</summary>
    private const float StuckSec = 5f;
    private static bool _stuckSaid;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        UiCategory.Declare();
        SelfCheckGuard.Run("InventoryService", log, () =>
        {
            ServerPolicy.SelfCheck(log);
            Skin.SelfCheck(log);
            InventoryWindow.SelfCheck(log);
            WornSlotCheck.SelfCheck(log);
            WornIdsCheck.SelfCheck(log);
            WornWarmup.SelfCheck(log);
            InventoryLabelState.SelfCheck(log);
            InventoryWindow.StockActsSelfCheck(log);
        });
        if (!InventoryNative.Attach(log, hooks)) { log.Info("InventoryService: stood down -- the stock inventory runs"); return; }
        RadialIcons.Init(log);

        _inv.Act = OnAction;
        _inv.NameOf = InventoryNative.Name;
        _inv.TipOf = InventoryNative.ItemTooltip;
        _inv.SuppressItemTip = Cards.CardService.CoversItem;
        _inv.Targeting = static () => TargetFire.Live() != IntPtr.Zero;
        _inv.HoverItem = InventoryNative.PriceInStore;
        _inv.StoreDrag = InventoryNative.StoreDrag;
        _inv.BarterDrag = InventoryNative.BarterDrag;
        _inv.StoreOpen = RustHost.StoreIsOpen;
        _inv.StoreTipOf = Store.StoreService.SellTooltipLine;
        _inv.EngineDragging = Quickbar.QuickbarNative.EngineDragging;
        _inv.Mover.SnapNeighbours = true;
        InventorySort.Init(log, _inv);
        InitKeep(log, hooks);
        TargetFire.SetCover(static (out IntPtr obj) => InventoryNative.Cover(_inv, out obj));
        ServerPolicy.AllowKnobs(InventoryKnobs.G.Name + ".");
        _window = NewWindow();
        _carry.Win = NewCarryWindow(_inv);
        WindowSnap.Register(WindowSnap.Order.Inventory, SnapRectOut);
        WindowSnap.RegisterPlacing(PlacingFn);
        InitGold();
        FrameRegistry.Global.Register(FramePhase.Start, 50, BuildModels, "Inventory.models", log);
        if (InventoryKnobs.Enabled.V)
        {
            float s = Metrics.Scale * InventoryKnobs.Size.V;
            string face = InventoryKnobs.Text.Typeface.V;
            float tp = FacePx(TextPx, s), sp = FacePx(SmallPx, s);
            TextRig.DeferFace(face, tp, FaceOwner);
            TextRig.DeferFace(face, sp, FaceOwner);
            _textPx = tp; _smallPx = sp; _typeface = face;
        }
        _ready = true;
        RustHost.InvSetArmed(true);
        log.Info($"InventoryService: armed ({(InventoryKnobs.Enabled.V ? "replacing the stock panel" : "off -- inventory.enabled")})");
    }

    /// <summary>The framework Window the inventory draws in: its routed input, withheld while an engine modal is up.</summary>
    internal static Window NewWindow() => NewWindow(_inv);

    /// <summary>The framework Window for the inventory model <paramref name="inv"/>; the service's own is
    /// <see cref="NewWindow()"/>. Esc closes its rect while it is open.</summary>
    internal static Window NewWindow(InventoryWindow inv) => new(0, 0, 0, 0)
    {
        // The stock inventory key already asks the engine whether the server has the panel disabled, and a disable
        // closes the panel through the hooked SetInventoryVisible. Naming the panel covers any other way in.
        StandsFor = GuiPanel.Inventory,
        ServerOpened = static () => _scale.OpenedByServer,
        OnPanelDisabled = () => { if (inv != _inv) inv.Hide(); else if (_inv.Open) Close(notify: true); },
        Focusable = false,
        CapturesPointer = true,
        RaiseOnPress = true,
        DropUnderGui = Native.ModalPanelUp,
        RaiseAboveNui = static () => InventoryKnobs.AboveNui.V,
        DrawContent = Draw,
        DrawOver = DrawTip,
        OnMouseButton = (down, button, x, y) => !Native.ModalPanelUp() && Input(inv.MouseButton(down, button, x, y, InventoryNative.Mods(), UiHost.Clicks)),
        OnMouseMotion = (x, y) => !Native.ModalPanelUp() && Input(inv.MouseMove(x, y)),
        OnMouseWheel = dy => !Native.ModalPanelUp() && Input(inv.MouseWheel(dy)),
        OnKey = (key, mods) => !Native.ModalPanelUp() && Input(inv.Key(key, mods)),
        OnText = p => { inv.Type(Marshal.PtrToStringUTF8(p) ?? ""); SyncKeyboard(); },
        HitTestOverride = (px, py) => inv.Contains(px, py) && !Native.ModalPanelUp(),
        EscArea = () => inv.Open ? (inv.X, inv.Y, inv.W, inv.H) : null,
        EscAreaSecondary = () => inv.LootShown ? inv.LootRect() : null,
        OnFocusLost = () => { inv.CancelGestures(); Input(false); },   // a cut title drag still saves where it stopped
    };

    /// <summary>The companion popup-band capture window active only while an item is sticky-carried via
    /// <c>inventory.clickgrab</c>. Intercepts the second click anywhere (ahead of NUI, stock panels, and other CX windows),
    /// tracks pointer motion across other windows, and cancels on Escape before closing NUI or the inventory.</summary>
    internal static Window NewCarryWindow(InventoryWindow inv)
    {
        Window carry = new(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            DropUnderGui = Native.ModalPanelUp,
            HitTestOverride = static (_, _) => false,
            OnMouseButton = (down, button, x, y) =>
                !Native.ModalPanelUp()
                && (inv.StickyDragging || (!down && inv.NeedsStickyRelease(button)))
                && Input(inv.MouseButton(down, button, x, y, InventoryNative.Mods(), UiHost.Clicks)),
            OnMouseMotion = (x, y) =>
                !Native.ModalPanelUp() && inv.StickyDragging && Input(inv.MouseMove(x, y)),
            OnMouseWheel = dy =>
                !Native.ModalPanelUp() && inv.StickyDragging && Input(inv.MouseWheel(dy)),
            OnEscape = () =>
                !Native.ModalPanelUp() && inv.StickyDragging && Input(inv.CancelStickyGrab()),
            OnKey = (key, mods) =>
                !Native.ModalPanelUp() && inv.StickyDragging && Input(inv.Key(key, mods)),
            OnFocusLost = () => { inv.CancelGestures(); Input(false); },
        };
        carry.SuppressChords = inv.Open && inv.StickyDragging;
        inv.StickyChanged = active => carry.SuppressChords = active;
        return carry;
    }

    /// <summary>Knob hooks: a size / pages / search change re-lays out on the next frame.</summary>
    internal static void Relayout() => _layoutDirty = true;

    /// <summary>True while the inventory window is being dragged, so the alignment grid shows.</summary>
    internal static bool Placing => _inv.Open && _inv.Moving;
    private static readonly Func<bool> PlacingFn = static () => Placing;

    /// <summary>The open window's rect, for the other CX windows to snap to.</summary>
    internal static bool SnapRectOut(out (float X, float Y, float W, float H) r)
    {
        r = (_inv.X, _inv.Y, _inv.W, _inv.H);
        return _inv.Open && !_inv.Moving;
    }

    /// <summary>Check whether splitting <paramref name="oid"/> for a partial bulk-sell has room in its repository,
    /// and return the expected landing backpack page (<c>0..5</c>) or <c>-1</c> if unknown.</summary>
    internal static bool CheckSplitSpace(uint oid, out int hintPage) => _inv.CheckSplitSpace(oid, out hintPage);

    /// <summary>The item currently hovered in the CX inventory or loot pane and its screen rect (for rich cards). Zero-alloc.</summary>
    internal static bool TryGetHoveredItem(out uint oid, out float x, out float y, out float w, out float h)
    {
        oid = InventoryModel.Invalid; x = y = w = h = 0f;
        if (!GameGate.InGame || Native.ModalPanelUp() || _window == null) return false;
        if (!RustHost.UiMouseState(out int mx, out int my)) return false;
        if (UiHost.HitTest(mx, my) != _window || _window.CoveredByNui(UiInputService.NuiCovers(mx, my))) return false;
        return _inv.TryGetHoveredItem(mx, my, out oid, out x, out y, out w, out h);
    }

    /// <summary>The master flipped: an open CX window closes (and tells the server) on its next frame, so the stock panel
    /// owns the next open. Deferred: a server policy flips knobs from inside the inbound message handler, where a send
    /// would re-enter the live <c>CNWCMessage</c>.</summary>
    internal static void MasterChanged() => _masterOff = !InventoryKnobs.Enabled.V;

    // ---- the funnel ----

    /// <summary>Should this call be ours: the master is on, it is the player's own panel, and about the player. A container
    /// open is one of these (the container message shows the panel before it turns container mode on). Anything else is
    /// the stock panel's.</summary>
    internal static bool Ours(IntPtr panel, int show, uint oid)
        => _ready && RustHost.InvOurs(panel, show, oid);

    /// <summary><c>SetInventoryVisible(show, notify, oid)</c> on the player's panel. A player-initiated open (notify set)
    /// while the CX window is up is the key pressed again -- <c>ToggleDisplay</c> reads the stock panel's visible flag,
    /// which stays down -- so it closes.</summary>
    internal static void OnSetVisible(bool show, bool notify)
    {
        if (!show) { if (_inv.Open) Close(notify); return; }
        if (_inv.Open) { if (notify) Close(notify: true); return; }
        Open();
    }

    /// <summary>A panel call that is not ours: the stock panel is about to show, so ours steps aside (without telling the
    /// server, which the stock panel does).</summary>
    internal static void Yield()
    {
        if (_inv.Open) Close(notify: false);
    }

    /// <summary>Where the player put the window; else the middle of the screen, or the top left corner as the game has it.</summary>
    private static void PlaceWindow(int vw, int vh)
    {
        (float x, float y) = SetupKnobs.LikeGame ? (0f, 0f) : ((vw - _inv.W) / 2f, (vh - _inv.H) / 2f);
        InventoryKnobs.Placement.EnsureAnchored(vw, vh, _inv.W, _inv.H);
        InventoryKnobs.Placement.ResolvePosition(vw, vh, _inv.W, _inv.H, x, y, out _inv.X, out _inv.Y);
        _inv.ClampOnScreen(vw, vh);
    }

    private static void Open()
    {
        _scale.OpenedByServer = GuiPanels.OpenedOverDisable(GuiPanel.Inventory);
        _warmup.Abort();
        InventorySort.Load();
        _layoutDirty = true;
        _scale.PositionDirty = true;
        _skin.Rearm();
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw > 0 && vh > 0 && _inv.W > 0f && _inv.H > 0f)
        {
            PlaceWindow(vw, vh);
        }
        else if (!InventoryKnobs.Placement.IsPlaced) { _inv.X = -1f; _inv.Y = -1f; }
        else { _inv.X = InventoryKnobs.Placement.X.V; _inv.Y = InventoryKnobs.Placement.Y.V; }
        _inv.Show(_inv.Page);
        if (_window != null) UiHost.BringToFront(_window);
        UiSound.PlayOpen();
        InventoryNative.Adopt();
        InventoryNative.RefreshLabels(_inv.Model, force: true);
        InventoryNative.Status(true);
        _inv.Model.Restart(-1);
        _scale.EquipSeq = InventoryNative.EquipSeq;
        InventoryNative.ServerEvents(out _scale.ServerPanelSeq, out _, out _scale.ExternalSeq);
        AskBag(_inv.Page, System.Diagnostics.Stopwatch.GetTimestamp());
    }

    /// <summary>Ask the server for backpack page <paramref name="page"/>: <c>SelectPanel</c>, which the server answers
    /// by resending that page whole (<c>CNWSPlayerInventoryGUI::SetPanel</c> clears what it sent) -- but only when the
    /// page changes, so a page it may already be on is selected away and back. The open itself is only
    /// <c>Status(true)</c>: a <c>Status(false)</c> reaches <c>SetOpen(0, 1)</c>, which closes an open container.</summary>
    private static void AskBag(int page, long now)
    {
        if (page == _inv.Model.Selected || _inv.Model.Selected < 0) InventoryNative.SelectPanel(page == 0 ? 1 : 0);
        InventoryNative.SelectPanel(page);
        _bagSeqAt = InventoryNative.BagSeq;
        _inv.Model.Ask(page, now);
    }

    /// <summary>The backpack's stream: the page asked for arrives when the server sends an item on it (the whole page
    /// comes in one update pass) or after <see cref="QuietSec"/> of nothing, whatever it held before and did not send
    /// again is dropped (<see cref="InventoryNative.PruneBagPage"/>), and the next page the window wants is asked for.
    /// ponytail: a page shows what it held when last sent; a periodic re-ask if that bites.</summary>
    private static void BagStream(long now)
    {
        ItemGrid m = _inv.Model;
        if (m.Awaiting >= 0 && (InventoryNative.BagArrived(m.Awaiting, _bagSeqAt) || now - m.AskedAt >= Ticks(QuietSec)))
        {
            InventoryNative.PruneBagPage(m.Awaiting, _bagSeqAt);
            m.Arrived(m.Awaiting);
        }
        _inv.BagView(out int first, out int last);
        int want = m.Want(first, last, now, _inv.Scrolled ? Ticks(DwellSec) : 0, Ticks(SettleSec));
        if (want < 0) return;
        _log?.Info($"[inv] bag page {m.Selected} -> {want}");
        AskBag(want, now);
    }

    /// <summary>Close the window. An open container closes with it, as the stock panel's hide tears its container down.</summary>
    private static void Close(bool notify)
    {
        bool wasOpen = _inv.Open;
        InventorySort.CloseMenu();
        _inv.Hide();
        if (wasOpen && GameGate.InGame) UiSound.PlayClose();
        SyncKeyboard();
        if (GameGate.InGame) InventoryNative.CloseContainer(InventoryNative.MyPanel());
        if (notify) InventoryNative.Status(false);
    }

    // ---- input ----

    private static bool _wasMoving;

    /// <summary>After every input: the keyboard follows the search box, and a finished title-bar drag persists the
    /// position (Hidden knobs, one debounced write).</summary>
    private static bool Input(bool consumed)
    {
        SyncKeyboard();
        if (_wasMoving && !_inv.Moving)
        {
            InventoryKnobs.Placement.SavePosition(_inv.X, _inv.Y, _inv.W, _inv.H, _vw, _vh);
        }
        _wasMoving = _inv.Moving;
        return consumed;
    }

    /// <summary>The search box owns the keyboard exactly while it is focused.</summary>
    private static void SyncKeyboard()
    {
        if (_window == null) return;
        bool want = _inv.Open && _inv.SearchFocused;
        if (want != _window.WantsKeyboard) UiHost.RequestKeyboard(_window, want);
    }

    // ---- actions ----

    /// <summary>A request from the window: Close / CloseLoot / Refused / Gold / Drop are local; every item action first asks
    /// the policy route (<c>inventory.&lt;action&gt;.route</c>): the engine's sender, nothing, or a
    /// <see cref="ServerPolicy.EventMinor"/> event the server handles itself.</summary>
    private static void OnAction(InvAction a)
    {
        _log?.Info($"[inv] act {a.Kind} oid=0x{a.Oid:x} mask=0x{a.Mask:x} x={a.X} y={a.Y} other=0x{a.Other:x}");
        switch (a.Kind)
        {
            case InvActKind.Close: Close(notify: true); return;
            case InvActKind.Sell or InvActKind.SellMulti when RefusesSale(a.Oid): return;
            case InvActKind.CloseLoot:
                InventoryNative.CloseContainer(InventoryNative.MyPanel());
                _inv.Loot.Reset(InventoryModel.Invalid, System.Diagnostics.Stopwatch.GetTimestamp());
                _layoutDirty = true;
                return;
            case InvActKind.Aim:
                InventoryNative.DoubleClick(a.Oid);
                _inv.MarkPending(a);
                return;
            case InvActKind.Refused:
                if (a.Text.Length > 0) InventoryNative.Feedback(a.Text);
                if (a.Sound.Length > 0) InventoryNative.GuiSound(a.Sound);
                return;
            case InvActKind.Gold: OpenGold(); return;
            case InvActKind.Drop: DropInWorld(a); return;
            case InvActKind.Target:
                _log?.Info($"[inv] target fire: {InventoryNative.FireTarget(a.Oid)}");
                _inv.MarkPending(a);
                return;
            case InvActKind.Refresh: Refresh(); return;
            case InvActKind.SortMenu: InventorySort.OpenMenu(a.X, a.Y); return;
            case InvActKind.EditGroups: ItemGroupsPanel.Open(); return;
            case InvActKind.SellMulti:
                if (ServerPolicy.Route("inventory.sell") == PolicyRoute.Deny)
                {
                    InventoryNative.Feedback("The server does not allow that here.");
                    return;
                }
                Store.StoreService.OpenSellPrompt(a.Oid);
                return;
        }
        string name = a.Kind.ToString().ToLowerInvariant();
        int h = Math.Max(1, a.Kind is InvActKind.Buy or InvActKind.Reclaim ? _inv.BoxDrag(out _).H : _inv.Info(a.Oid).H);
        int wireY = a.Kind switch
        {
            _ when a.X == InventoryWindow.AutoCell => a.Y,
            InvActKind.Move or InvActKind.Unequip or InvActKind.Take or InvActKind.Buy or InvActKind.Reclaim => InventoryModel.Flip(a.Y, h),
            InvActKind.Put => ItemGrid.Flip(a.Y, h, LootModel.Rows),
            _ => a.Y,
        };
        switch (ServerPolicy.Route("inventory." + name))
        {
            case PolicyRoute.Deny:
                InventoryNative.Feedback("The server does not allow that here.");
                return;
            case PolicyRoute.Server:
                ServerPolicy.Emit("inventory." + name, Hex(a.Oid), Hex(a.Mask), a.X.ToString(), wireY.ToString(), Hex(a.Other));
                return;
        }
        switch (a.Kind)
        {
            case InvActKind.Equip: InventoryNative.Equip(a.Oid, a.Mask); break;
            case InvActKind.Unequip: InventoryNative.Unequip(a.Oid, a.X, wireY, a.Other != 0 ? a.Other : InventoryNative.PlayerId()); break;
            case InvActKind.Move: InventoryNative.Move(a.Oid, a.X, wireY, InventoryNative.PlayerId()); break;
            case InvActKind.Take:
                InventoryNative.Move(a.Oid, a.X, wireY, a.X == InventoryWindow.AutoCell ? InventoryModel.Invalid : InventoryNative.PlayerId());
                break;
            case InvActKind.Put: InventoryNative.Move(a.Oid, a.X, wireY, a.Other); break;
            case InvActKind.Buy: InventoryNative.Buy(a.Oid, a.X, wireY); break;
            case InvActKind.Reclaim: InventoryNative.Reclaim(a.Oid, a.X, wireY); break;
            case InvActKind.Sell: InventoryNative.Sell(a.Oid); break;
            case InvActKind.Merge: InventoryNative.Merge(a.Oid, a.Other); break;
            case InvActKind.Split: InventoryNative.Split(a.Oid, a.X); break;
            case InvActKind.Use: InventoryNative.DoubleClick(a.Oid); break;
            case InvActKind.Radial:
                InventoryNative.Radial(a.Oid, a.X, a.Y, _inv.Loot.Find(a.Oid) < 0 ? -1
                                                     : _inv.Loot.IsItem ? InventoryNative.RadialPossessed : InventoryNative.RadialGround);
                break;
        }
        _inv.MarkPending(a);
    }

    private static string Hex(uint v) => v.ToString("x");

    /// <summary>The refresh button: every backpack and container page in view is asked for again, labels are
    /// invalidated for re-read, and with no container open the worn slots too -- a <c>Status</c> close and open, whose
    /// <c>SetOpen(0)</c> makes the server forget what it sent. Never with a container open: that close would close it.</summary>
    private static void Refresh()
    {
        bool worn = !InventoryNative.ContainerMode(InventoryNative.MyPanel());
        _log?.Info($"[inv] refresh: pages in view and labels asked again{(worn ? ", worn slots resent" : "")}");
        _inv.ForgetPages();
        InventoryNative.InvalidateLabels();
        if (!worn) return;
        InventoryNative.Status(false);
        InventoryNative.Status(true);
    }

    // ---- the frame ----

    /// <summary>New PLT/armour icon models built at most per frame, so opening a full inventory never stalls.</summary>
    private const int MaxBuildsPerFrame = 4;

    /// <summary>Before the window roll-call, while the window is open: every held and looted item's PLT icon gets its engine
    /// model, budgeted per frame, so cloaks and armour draw on every page without a first-open hitch.</summary>
    private static void BuildModels()
    {
        if (!_inv.Open) return;
        int built = 0;
        InventoryModel m = _inv.Model;
        for (int i = 0; i < m.Equipped.Length && built < MaxBuildsPerFrame; i++)
            if (RadialIcons.BuildModel(m.Equipped[i].Oid)) built++;
        for (int i = 0; i < m.Count && built < MaxBuildsPerFrame; i++)
            if (RadialIcons.BuildModel(m.Items[i].Oid)) built++;
        LootModel l = _inv.Loot;
        for (int i = 0; i < l.Count && built < MaxBuildsPerFrame; i++)
            if (RadialIcons.BuildModel(l.Items[i].Oid)) built++;
    }

    /// <summary>The loot stream: the server streams only the container's current page and turns it a page at a time
    /// (next / previous, wrapping), so the stock view is turned by its own arrow handlers, which keep the stock grid's
    /// page in step, the shorter way round to the page the window wants, all turns in one burst (only the last page is
    /// written), once the page asked for last has arrived. A page the server is already on is turned away and back.</summary>
    private static void LootStream(IntPtr panel, long now)
    {
        LootModel m = _inv.Loot;
        if (!m.Open || m.Pages < 2) return;
        if (m.Awaiting >= 0 && now - m.AskedAt >= Ticks(StuckSec))
        {
            if (!_stuckSaid)
            {
                _stuckSaid = true;
                Notice.Show(_log, $"inventory: container page {m.Awaiting + 1} has not arrived in {StuckSec:0} s -- asking for it again");
            }
            _log?.Info($"[inv] loot page {m.Awaiting} not arrived, asked again");
            m.Again(m.Awaiting);
        }
        _inv.LootView(out int first, out int last);
        int want = m.Want(first, last, now, Ticks(DwellSec), Ticks(SettleSec));
        if (want < 0) return;
        RustHost.InvLootStepPlan(m.EnginePage, want, m.Pages, out bool bounce, out bool forward, out int steps);
        _log?.Info($"[inv] loot page {m.EnginePage} -> {want}");
        if (bounce) { InventoryNative.LootStep(panel, true); InventoryNative.LootStep(panel, false); }
        else for (int i = 0; i < steps; i++) InventoryNative.LootStep(panel, forward);
        m.Ask(want, now);
    }

    /// <summary>Advance the silent worn-slot warm-up while the CX window is closed so equipped slots arrive before
    /// the player opens a container.</summary>
    private static void WarmupTick()
    {
        IntPtr panel = InventoryNative.MyPanel();
        bool inGame = GameGate.InGame;
        bool container = inGame && InventoryNative.ContainerMode(panel);
        bool canStart = inGame && InventoryKnobs.Enabled.V && InventoryNative.CanWarmup(panel);
        bool arrived = InventoryNative.EquipSeq > _warmup.EquipSeqAt || InventoryNative.BagSeq > _warmup.BagSeqAt;
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        switch (_warmup.Step(canStart, inGame, _inv.Open, container, _inv.WornSent, arrived, now, Ticks(QuietSec)))
        {
            case WarmupAction.Start:
                _warmup.EquipSeqAt = InventoryNative.EquipSeq;
                _warmup.BagSeqAt = InventoryNative.BagSeq;
                InventoryNative.Adopt();
                InventoryNative.Status(true);
                _log?.Info("[inv] worn warmup: requested slots");
                break;
            case WarmupAction.Finish:
                _inv.MarkWornSent();
                InventoryNative.Status(false);
                _log?.Info($"[inv] worn warmup: done (arrived={arrived})");
                break;
            case WarmupAction.CancelAndClose:
                InventoryNative.Status(false);
                break;
        }
    }

    private static void Draw()
    {
        if (!GameGate.InModule) { _inv.WornUnsent(); InventorySort.Forget(); RustHost.InvTradingForget(); _warmup.Reset(); InventoryNative.ResetLabels(); }
        if (!_inv.Open) { WarmupTick(); if (GameGate.InGame) { InventorySort.LoadEarly(); _inv.Settle(); } return; }
        if (!GameGate.InGame) { Close(notify: false); return; }
        if (_masterOff) { _masterOff = false; Close(notify: true); return; }
        IntPtr panel = InventoryNative.MyPanel();
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        if (vw != _vw || vh != _vh || _layoutDirty || _inv.PolicyStale || Metrics.Scale != _scale.AppliedScale) Layout(vw, vh);
        if (!Faces()) return;

        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        bool modal = Native.ModalPanelUp();
        if (modal && (_inv.Dragging || _inv.MidGesture)) _inv.CancelGestures();
        if (_scale.ModalWas && !modal) _inv.Model.Stale(now);
        _scale.ModalWas = modal;
        InventoryNative.ServerEvents(out int serverPanelSeq, out int serverPanelPage, out int externalSeq);
        if (serverPanelSeq != _scale.ServerPanelSeq)
        {
            _scale.ServerPanelSeq = serverPanelSeq;
            _log?.Info($"[inv] server selected bag page {serverPanelPage}");
            _inv.Model.OnServerSelectPanel(serverPanelPage, now);
        }
        if (externalSeq != _scale.ExternalSeq)
        {
            _scale.ExternalSeq = externalSeq;
            _inv.Model.Stale(now);
        }
        InventoryNative.Fill(_inv.Model);
        bool lootWas = _inv.LootShown;
        InventoryNative.FillLoot(_inv.Loot, panel, now, Ticks(QuietSec));
        if (lootWas != _inv.LootShown)
        {
            Layout(vw, vh);
            if (_inv.LootShown && _window != null) UiHost.BringToFront(_window);
        }
        int equipSeq = InventoryNative.EquipSeq;
        if (_inv.Model.Awaiting < 0 && equipSeq != _scale.EquipSeq)
        {
            _scale.EquipSeq = equipSeq;
            _inv.RefreshBackpackForEquip();
        }
        if (RustHost.StoreBulkSellProgress().Active == 0)
        {
            BagStream(now);
            LootStream(panel, now);
        }
        _inv.ApplyPending();
        if (_inv.Holding && RustHost.UiMouseState(out int mx, out int my)) _inv.PointerAt(mx, my);
        _inv.Tick();
        InventoryNative.RefreshLabels(_inv.Model);
        _inv.RefreshSearch();

        Skin? skin = _skin.Begin(_log, "");
        _inv.NativeArt = skin != null;
        _under ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _over ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _gridUnder ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _gridOver ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _lootUnder ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _lootOver ??= new VertexBatch(_text.SolidU, _text.SolidV);
        _under.Reset(_text.SolidU, _text.SolidV);
        _over.Reset(_text.SolidU, _text.SolidV);
        _gridUnder.Reset(_text.SolidU, _text.SolidV);
        _gridOver.Reset(_text.SolidU, _text.SolidV);
        _lootUnder.Reset(_text.SolidU, _text.SolidV);
        _lootOver.Reset(_text.SolidU, _text.SolidV);
        _under.Outline = _over.Outline = _gridUnder.Outline = _gridOver.Outline = _lootUnder.Outline = _lootOver.Outline = Halo;
        int n = _inv.Emit(_under, _over, _gridUnder, _gridOver, _lootUnder, _lootOver, skin, _text, _small, _icons);
        _inv.GridClip(out int gx, out int gy, out int gw, out int gh);
        _inv.LootClip(out int lx, out int ly, out int lw, out int lh);

        skin?.Flush(skip: InventoryWindow.KCell, skip2: InventoryWindow.KLootCell);
        skin?.FlushClipped(InventoryWindow.KCell, gx, gy, gw, gh);
        skin?.FlushClipped(InventoryWindow.KLootCell, lx, ly, lw, lh);
        TextRig.DrawBatch(_under.AsSpan(), _under.VertexCount);
        TextRig.DrawBatch(_gridUnder.AsSpan(), _gridUnder.VertexCount, clip: true, cx: gx, cy: gy, cw: gw, ch: gh);
        TextRig.DrawBatch(_lootUnder.AsSpan(), _lootUnder.VertexCount, clip: true, cx: lx, cy: ly, cw: lw, ch: lh);
        DrawGhosts(gx, gy, gw, gh);
        for (int i = 0; i < n; i++)
        {
            InvIcon q = _icons[i];
            bool loot = q.Clip == InventoryWindow.ClipLoot;
            RadialIcons.Draw((IntPtr)q.Oid, q.X, q.Y, q.W, q.H, q.Alpha, q.CellsW, q.CellsH, q.Clip != 0,
                             loot ? lx : gx, loot ? ly : gy, loot ? lw : gw, loot ? lh : gh);
        }
        TextRig.DrawBatch(_gridOver.AsSpan(), _gridOver.VertexCount, clip: true, cx: gx, cy: gy, cw: gw, ch: gh);
        TextRig.DrawBatch(_lootOver.AsSpan(), _lootOver.VertexCount, clip: true, cx: lx, cy: ly, cw: lw, ch: lh);
        TextRig.DrawBatch(_over.AsSpan(), _over.VertexCount);
    }

    /// <summary>Over every window and NUI: the item tooltip and dragged/carried item icon, which must not stay in the inventory's own band.</summary>
    private static void DrawTip()
    {
        if (!_inv.Open || !GameGate.InGame || _text == null || _small == null || Native.ModalPanelUp()) return;
        Skin? skin = _skin.Begin(_log, "");
        VertexBatch b = _inv.TipBatch ??= new VertexBatch(_text.SolidU, _text.SolidV);
        b.Reset(_text.SolidU, _text.SolidV);
        b.Outline = Halo;
        _inv.DrawTip(b, _small, TextRig.ViewportW, TextRig.ViewportH, skin);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
        if (_inv.DragIcon(out InvIcon d)) RadialIcons.Draw((IntPtr)d.Oid, d.X, d.Y, d.W, d.H, d.Alpha, d.CellsW, d.CellsH);
    }

    /// <summary>The <c>inventory.outline</c> halo radius at the window's text size.</summary>
    private static float Halo => TextStyle.HaloOf(InventoryKnobs.Text.Outline.V, _textPx);

    /// <summary>The window's two faces at its scale, re-fetched when the atlas re-baked; falls back to the UI atlas while a
    /// background bake is in flight, and false (with one notice) only when no atlas exists.</summary>
    private static bool Faces()
    {
        if (_text != null && _small != null && _atlasEpoch == TextRig.AtlasEpoch) return true;
        _atlasEpoch = TextRig.AtlasEpoch;
        _text = TextRig.BakedFace(_typeface, _textPx) ?? TextRig.Atlas;
        _small = TextRig.BakedFace(_typeface, _smallPx) ?? _text;
        if (_text != null && _small != null) return true;
        if (!_facesMissing) { _facesMissing = true; Notice.Show(_log, $"inventory: the {_textPx}/{_smallPx} px faces are not baked -- the window cannot draw"); }
        return false;
    }

    private static float FacePx(float designPx, float scale)
        => MathF.Round(Math.Clamp(designPx * scale, TextRig.MinFontPx, TextRig.AtlasMaxPx));

    /// <summary>Re-lay out for the viewport, queue any missing face pair on the thread pool (never baking on the present
    /// thread), and centre a never-placed window. Cold.</summary>
    private static void Layout(int vw, int vh)
    {
        bool vpChanged = vw != _vw || vh != _vh;
        _vw = vw; _vh = vh; _layoutDirty = false;
        _scale.AppliedScale = Metrics.Scale;
        bool needsPos = _scale.PositionDirty || _inv.X < 0f || !InventoryKnobs.Placement.IsPlaced || (vpChanged && !_inv.Moving);
        _inv.Layout(Metrics.Scale * InventoryKnobs.Size.V, InventoryKnobs.Mode.V == InventoryKnobs.ModeScrolled, InventoryKnobs.Search.V, vw, vh);
        if (needsPos)
        {
            _scale.PositionDirty = false;
            PlaceWindow(vw, vh);
        }
        float tp = FacePx(TextPx, _inv.S), sp = FacePx(SmallPx, _inv.S);
        string face = InventoryKnobs.Text.Typeface.V;
        if (tp != _textPx || sp != _smallPx || face != _typeface)
        {
            string oldFace = _typeface; float oldTp = _textPx, oldSp = _smallPx;
            _textPx = tp; _smallPx = sp; _typeface = face;
            _atlasEpoch = -1;
            if (oldTp > 0f && (oldFace != face || (oldTp != tp && oldTp != sp))) TextRig.ReleaseFace(oldFace, oldTp, FaceOwner);
            if (oldSp > 0f && oldSp != oldTp && (oldFace != face || (oldSp != tp && oldSp != sp))) TextRig.ReleaseFace(oldFace, oldSp, FaceOwner);
            ThreadPool.QueueUserWorkItem(static a => TextRig.Faces(a.Face, a.Tp, a.Sp, FaceOwner), (Face: face, Tp: tp, Sp: sp), preferLocal: false);
        }
    }
}
