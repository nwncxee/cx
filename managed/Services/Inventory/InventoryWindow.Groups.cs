using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- groups: several items picked up together and put down with their layout kept ----

    /// <summary>An end of a group's move: the backpack, or the container <see cref="Oid"/>, a bag of the backpack or not.</summary>
    private readonly record struct GroupEnd(uint Oid, bool IsBag)
    {
        public static readonly GroupEnd Backpack = new(InventoryModel.Invalid, false);
        public bool InPack => Oid == InventoryModel.Invalid;
    }

    /// <summary>Items of one page, held or on their way. <see cref="FromOpened"/> / <see cref="ToOpened"/>: which opening of a
    /// chest it is about, since a chest is out of reach once closed.</summary>
    private sealed class ItemGroup
    {
        public readonly RustGroupItem[] Items = new RustGroupItem[RustHost.InvGroupMax];
        /// <summary>Each item's base item when it stacks, else -1; and that one may have joined a stack in a closed bag.</summary>
        public readonly int[] Stacks = new int[RustHost.InvGroupMax];
        public bool Joined;
        public int Count, ToPage, Landing;
        /// <summary>What cut the group short, "" for nothing; and that the player stopped it.</summary>
        public string Why = "";
        public bool Stopped;
        public RustGroupHold Hold;
        public RustGroupRun Run;
        public GroupEnd From, To;
        public long FromOpened, ToOpened, WaitFrom;

        public Span<RustGroupItem> All => Items.AsSpan(0, Count);
        /// <summary>Out of a bag into a chest: the server takes into a chest only what the player holds outside a bag, so
        /// each item goes by way of the backpack.</summary>
        public bool Hop => From.IsBag && !To.InPack && !To.IsBag;

        public void Add(in RustGroupItem it, int stack) { Stacks[Count] = stack; Items[Count++] = it; }

        public bool Has(uint oid)
        {
            for (int i = 0; i < Count; i++) if (Items[i].Oid == oid) return true;
            return false;
        }
    }

    /// <summary>Where a held group would go: a page, the page cell under the pointer (negative for none), and why it cannot.</summary>
    private struct GroupTarget { public GroupEnd To; public int Page, OverX, OverY; public string? No; }

    /// <summary>How long the queue waits for the page it moves to before it gives up.</summary>
    private const float GroupPageSec = 5f;
    private const string BagUnknown = "Open that bag once first, so its free places are known.";
    private const string PolicyDenied = "The server does not allow that here.";
    /// <summary>How long after a move by hand the open bag is taken to show what came of it.</summary>
    private const float BagSettleSec = 1f;

    /// <summary>Groups can be picked up: <c>inventory.movepage</c> on and the window not read-only.</summary>
    public bool GroupsOn { get; private set; }
    /// <summary>A group is on the pointer.</summary>
    public bool Holding => _held != null;
    /// <summary>Groups are being moved.</summary>
    public bool GroupsMoving => _moving.Count > 0;
    /// <summary>The server's answer to the move in flight, and the least time between two moves in ms; the self-check sets its
    /// own.</summary>
    public Func<byte> MoveAnswer = RustHost.InvMoveAnswer;
    public Func<long> MovePace = static () => RustHost.InvMovePaceMs((long)(InventoryKnobs.MovePace.V * 1000f));

    private ItemGroup? _held;
    /// <summary>The held group hangs on the pressed button, and is put down by its release.</summary>
    private bool _heldByDrag;
    private readonly List<ItemGroup> _moving = new();
    private readonly BagMemory _bags = new();

    /// <summary>The items a box was dragged round, on one page of one grid.</summary>
    private readonly uint[] _picked = new uint[RustHost.InvGroupMax];
    private int _pickedCount, _pickedPage;
    private bool _pickedLoot, _pressedPicked;
    /// <summary>The button is down on a box or a held group.</summary>
    public bool MidGesture => _band || _heldByDrag;
    /// <summary>The box being dragged: its page and two corner cells (page rows).</summary>
    private bool _band, _bandLoot;
    private int _bandPage, _bandX0, _bandY0, _bandX1, _bandY1;

    private bool Picked(uint oid)
    {
        for (int i = 0; i < _pickedCount; i++) if (_picked[i] == oid) return true;
        return false;
    }

    /// <summary>One of the picked items, still on the page it was picked on.</summary>
    private bool PickedAt(bool loot, in InvItem it)
        => _pickedCount > 0 && _pickedLoot == loot && it.Y / (loot ? LootModel.Rows : InventoryModel.Rows) == _pickedPage && Picked(it.Oid);

    private bool OnTheMove(uint oid)
    {
        if (_sort.Run is { Phase: RustHost.InvSortRuns, Current: >= 0 and int at } && _sort.Items[at].Oid == oid) return true;
        foreach (ItemGroup g in _moving) if (g.Has(oid)) return true;
        return false;
    }

    /// <summary>The loot page with the most rows in view, the upper of two alike: the one its Move page button takes.</summary>
    private int LootPage
    {
        get
        {
            LootView(out int first, out int last);
            int best = first;
            float most = 0f;
            for (int p = first; p <= last; p++)
            {
                float rows = Math.Min(_lootTop + LootViewRows, (p + 1) * LootModel.Rows) - Math.Max(_lootTop, p * LootModel.Rows);
                if (rows > most + 0.01f) { most = rows; best = p; }
            }
            return best;
        }
    }

    // ---- picking up ----

    /// <summary>The Move page button of the backpack or the open container: pick up everything on the page in view, put a held
    /// group back, or stop the moves under way.</summary>
    private void PressMovePage(bool loot)
    {
        UiSound.PlayButton();
        if (GroupsMoving) { StopGroups(); return; }
        if (CancelHold()) return;
        int page = loot ? LootPage : Page;
        ItemGrid g = loot ? Loot : Model;
        if (g.Blank(page)) { Refuse(Loading); return; }
        if (!Lift(loot, page, whole: true, (g.GridCols - 1) / 2, (g.GridRows - 1) / 2, byDrag: false)) Refuse("There is nothing on that page to move.");
    }

    /// <summary>Hold the items of page <paramref name="page"/>, all of them or the ones a box was dragged round, by page cell
    /// (<paramref name="grabX"/>, <paramref name="grabY"/>); false when there are none.</summary>
    private bool Lift(bool loot, int page, bool whole, int grabX, int grabY, bool byDrag)
    {
        ItemGrid grid = loot ? Loot : Model;
        var g = new ItemGroup { From = loot ? new GroupEnd(Loot.Oid, Loot.IsItem) : GroupEnd.Backpack, FromOpened = loot ? Loot.OpenedAt : 0 };
        for (int i = 0; i < grid.Count && g.Count < g.Items.Length; i++)
        {
            ref InvItem it = ref grid.Items[i];
            if (it.Y / grid.GridRows != page || it.Ghost || !whole && !Picked(it.Oid) || OnTheMove(it.Oid)) continue;
            g.Add(new RustGroupItem
            {
                Oid = it.Oid, X = it.X, Y = it.Y, W = Math.Max(1, it.W), H = Math.Max(1, it.H),
                Flags = it.Container ? RustGroupItem.FlagBag : (byte)0,
            }, BagMemory.StackOf(it));
        }
        return Hold(g, page, grid.GridCols, grid.GridRows, whole, grabX, grabY, byDrag);
    }

    /// <summary>Shift+click on a bag: hold what is in it, open or closed, so that it can go into the open chest.</summary>
    private void LiftBag(uint bag)
    {
        if (Loot.Open && Loot.Oid == bag)
        {
            if (Loot.Blank(0)) Refuse(Loading);
            else if (!Lift(loot: true, 0, whole: true, (LootModel.Cols - 1) / 2, (LootModel.Rows - 1) / 2, byDrag: false)) Refuse("That bag is empty.");
            return;
        }
        if (!_bags.Knows(bag)) { Refuse(BagUnknown); return; }
        var g = new ItemGroup { From = new GroupEnd(bag, true) };
        ReadOnlySpan<RustInvRect> held = _bags.Of(bag);
        for (int i = 0; i < held.Length; i++)
            if (!OnTheMove(held[i].Oid))
                g.Add(new RustGroupItem { Oid = held[i].Oid, X = held[i].X, Y = held[i].Y, W = Math.Max(1, held[i].W), H = Math.Max(1, held[i].H) }, _bags.StackOf(bag, i));
        if (!Hold(g, 0, LootModel.Cols, LootModel.Rows, whole: true, (LootModel.Cols - 1) / 2, (LootModel.Rows - 1) / 2, byDrag: false))
            Refuse("That bag is empty.");
    }

    private bool Hold(ItemGroup g, int page, int cols, int rows, bool whole, int grabX, int grabY, bool byDrag)
    {
        _pickedCount = 0;
        if (g.Count == 0) return false;
        g.All.Sort(g.Stacks.AsSpan(0, g.Count), static (a, b) => a.Y != b.Y ? a.Y.CompareTo(b.Y) : a.X.CompareTo(b.X));
        g.Hold = new RustGroupHold { FromPage = page, FromCols = cols, FromRows = rows, GrabX = grabX, GrabY = grabY, WholePage = whole ? (byte)1 : (byte)0 };
        _held = g; _heldByDrag = byDrag;
        _tip.Cut();
        return true;
    }

    /// <summary>The pointer, each frame while a group is held: over the world no motion reaches the window.</summary>
    public void PointerAt(float px, float py) { _mx = px; _my = py; }

    /// <summary>Let go of the held group: nothing moves. False when none is held.</summary>
    internal bool CancelHold()
    {
        if (_held == null) return false;
        _held = null; _heldByDrag = false;
        return true;
    }

    private void Refuse(string why) => Act?.Invoke(new InvAction(InvActKind.Refused, Text: why));

    // ---- the box ----

    /// <summary>A press on an empty cell, or a drag with Alt from an item, starts a box round items; <see cref="BandEnd"/> picks
    /// the ones it touches.</summary>
    private void BandStart(InvHit h)
    {
        _band = true; _bandLoot = h.Kind == InvHitKind.LootCell;
        int rows = _bandLoot ? LootModel.Rows : InventoryModel.Rows;
        _bandPage = h.Y / rows;
        _bandX0 = _bandX1 = h.X; _bandY0 = _bandY1 = h.Y % rows;
    }

    /// <summary>The box's far corner follows the pointer, held on the page it started on.</summary>
    private void BandTo(float px, float py)
    {
        float c = Cell * S;
        int cols = _bandLoot ? LootModel.Cols : InventoryModel.Cols, rows = _bandLoot ? LootModel.Rows : InventoryModel.Rows;
        float gx = _bandLoot ? Lx(Pad) : Sx(_grid.X0), gy = _bandLoot ? Ly(LootGridY) : Sy(_grid.Y0), top = _bandLoot ? _lootTop : Top;
        _bandX1 = Math.Clamp((int)MathF.Floor((px - gx) / c), 0, cols - 1);
        _bandY1 = Math.Clamp((int)MathF.Floor(top + (py - gy) / c) - _bandPage * rows, 0, rows - 1);
    }

    private void BandEnd()
    {
        _band = false;
        _pickedCount = 0; _pickedLoot = _bandLoot; _pickedPage = _bandPage;
        ItemGrid g = _bandLoot ? Loot : Model;
        for (int i = 0; i < g.Count && _pickedCount < _picked.Length; i++)
            if (InBand(g.Items[i], g.GridRows)) _picked[_pickedCount++] = g.Items[i].Oid;
    }

    private bool InBand(in InvItem it, int rows)
    {
        int y = it.Y - _bandPage * rows;
        return it.X <= Math.Max(_bandX0, _bandX1) && it.X + it.W > Math.Min(_bandX0, _bandX1)
            && y <= Math.Max(_bandY0, _bandY1) && y + it.H > Math.Min(_bandY0, _bandY1) && it.Y / rows == _bandPage;
    }

    /// <summary>The picked items go onto the pointer, held by the cell under (<paramref name="px"/>, <paramref name="py"/>).</summary>
    private void LiftPicked(float px, float py, bool byDrag)
    {
        InvHit h = HitTest(px, py);
        int rows = _pickedLoot ? LootModel.Rows : InventoryModel.Rows;
        CancelGrab();
        _pressedPicked = false;
        Lift(_pickedLoot, _pickedPage, whole: false, h.X, h.Y % rows, byDrag);
    }

    // ---- putting down ----

    /// <summary>A press inside the window while a group is held. False where the press does what it always does: turning a
    /// page, scrolling, moving or closing a window.</summary>
    private bool HeldPress(int button, float px, float py, int clicks)
    {
        if (button != ButtonLeft) { CancelHold(); OwnButton(button); return true; }
        InvHit h = HitTest(px, py);
        if (h.Kind is InvHitKind.Cell or InvHitKind.LootCell)
        {
            if (clicks >= 2 && ItemUnder(h) is uint oid && oid == _lastClickOid && oid != InventoryModel.Invalid) { CancelHold(); return false; }
            DropHeld(h);
            return true;
        }
        return h.Kind is InvHitKind.Slot or InvHitKind.Gold or InvHitKind.LootTakeAll or InvHitKind.Chrome or InvHitKind.Loot;
    }

    /// <summary>What a held group over <paramref name="h"/> goes to: the page under the pointer; a bag of the backpack that is
    /// not one of the held items; the page of a tab. False over anything else.</summary>
    private bool TargetAt(InvHit h, out GroupTarget t)
    {
        t = new GroupTarget { To = GroupEnd.Backpack, OverX = -1 };
        switch (h.Kind)
        {
            case InvHitKind.Tab: t.Page = h.Index; break;
            case InvHitKind.Cell:
                if (Model.ItemAt(h.X, h.Y) is int i and >= 0 && Model.Items[i] is { Container: true, Oid: var bag } && bag != _held!.From.Oid && !_held.Has(bag))
                {
                    t.To = new GroupEnd(bag, true);
                    if (Loot.Open && Loot.Oid == bag) { if (Loot.Blank(0)) t.No = Loading; }
                    else if (!_bags.Knows(bag)) t.No = BagUnknown;
                    return true;
                }
                t.Page = h.Y / InventoryModel.Rows; t.OverX = h.X; t.OverY = h.Y % InventoryModel.Rows;
                break;
            case InvHitKind.LootCell:
                t.To = new GroupEnd(Loot.Oid, Loot.IsItem);
                t.Page = h.Y / LootModel.Rows; t.OverX = h.X; t.OverY = h.Y % LootModel.Rows;
                if (Loot.Blank(t.Page)) t.No = Loading;
                return true;
            default: return false;
        }
        if (Model.Blank(t.Page)) t.No = Loading;
        return true;
    }

    /// <summary>One end of a move as the queue sees it; false when it is out of reach: a chest not open, a bag that is gone or
    /// whose contents are not known.</summary>
    private bool View(GroupEnd e, out GroupGrid g)
    {
        if (e.InPack) { g = new GroupGrid(Model.FillRects(), InventoryModel.Cols, InventoryModel.Rows, PageLimit, seen: true, isBag: false); return true; }
        if (LootShown && Loot.Oid == e.Oid)
        {
            g = new GroupGrid(Loot.FillRects(), LootModel.Cols, LootModel.Rows, Loot.Pages, seen: !Loot.IsItem || !Loot.Blank(0), Loot.IsItem);
            return true;
        }
        bool known = e.IsBag && _bags.Knows(e.Oid) && Model.Find(e.Oid) >= 0;
        g = known ? new GroupGrid(_bags.Of(e.Oid), LootModel.Cols, LootModel.Rows, 1, seen: false, isBag: true) : default;
        return known;
    }

    /// <summary>Work out where each held item lands at <paramref name="t"/>; returns how many do.</summary>
    private int PlaceHeld(ItemGroup g, in GroupTarget t)
    {
        if (t.No != null || !View(t.To, out GroupGrid dest)) return 0;
        return RustHost.InvGroupPlace(g.All, g.Hold, t.OverX, t.OverY, dest, t.Page, same: g.From.Oid == t.To.Oid);
    }

    /// <summary>Put the held group down at <paramref name="h"/>: the items that land are queued to move, the others stay where
    /// they are. Where none lands the group stays held.</summary>
    private void DropHeld(InvHit h)
    {
        ItemGroup g = _held!;
        if (!TargetAt(h, out GroupTarget t)) { CancelHold(); return; }
        g.Landing = PlaceHeld(g, t);
        if (t.No != null) { Refuse(t.No); return; }
        if (g.Landing == 0) { Refuse("None of them fit there."); return; }
        if (Sorting || Returning) { Refuse(ItemsOnTheWay); return; }
        if (g.From.Oid == t.To.Oid && g.Items[0].ToX == g.Items[0].X && g.Items[0].ToY == g.Items[0].Y) { CancelHold(); return; }
        g.To = t.To; g.ToPage = t.Page; g.ToOpened = t.To.InPack ? 0 : Loot.OpenedAt;
        CancelHold();
        if (ServerPolicy.Route(g.From.InPack && g.To.InPack ? "inventory.move" : g.To.InPack ? "inventory.take" : "inventory.put") == PolicyRoute.Deny
            || g.Hop && ServerPolicy.Route("inventory.take") == PolicyRoute.Deny)
        {
            Refuse(PolicyDenied);
            return;
        }
        RustHost.InvGroupStart(ref g.Run, g.Hop);
        _moving.Add(g);
    }

    // ---- the queue ----

    /// <summary>Per frame: remember an open bag's contents, let go of a held group whose source is out of reach, and move the
    /// first queued group on by at most one item.</summary>
    private void GroupsTick(long now)
    {
        _bags.Note(Loot, now);
        _bags.Prune(Model);
        if (_held is { } h && (!GroupsOn || Targeting() || !Reachable(h.From, h.FromOpened))) CancelHold();
        MoveGroups(now);
    }

    /// <summary>Per frame while the window is closed: see the move in flight through, so that an item on its way through the
    /// backpack goes back to its bag, and a sort knows its last one was answered.</summary>
    public void Settle()
    {
        long now = Clock();
        MoveGroups(now);
        SortTick(now);
        KeepTick(now);
    }

    /// <summary>What stands in the way of the rest of a group, null for nothing.</summary>
    private string? Blocked(ItemGroup g)
        => !GroupsOn ? "moving several items was turned off"
         : !Reachable(g.From, g.FromOpened) ? Lost(g.From)
         : !Reachable(g.To, g.ToOpened) ? Lost(g.To) : null;

    private static string Lost(GroupEnd e) => e.IsBag ? "the bag is out of reach" : "the container closed";

    private void MoveGroups(long now)
    {
        if (_moving.Count == 0) return;
        ItemGroup g = _moving[0];
        if (Blocked(g) is { } no)
        {
            if (g.Why.Length == 0) g.Why = no;
            if (!Halt(g)) { EndGroup(g, now, g.Why); return; }
        }
        else if (g.Run.Current < 0 && !PageReady(g))
        {
            if (g.WaitFrom == 0) g.WaitFrom = now;
            if (now - g.WaitFrom > (long)(GroupPageSec * Stopwatch.Frequency)) EndGroup(g, now, "that page did not arrive");
            return;
        }
        g.WaitFrom = 0;
        if (!View(g.From, out GroupGrid src)) src = new GroupGrid(default, LootModel.Cols, LootModel.Rows, 1, seen: false, isBag: false);
        if (!View(g.To, out GroupGrid dst)) dst = new GroupGrid(default, LootModel.Cols, LootModel.Rows, 1, seen: false, isBag: false);
        int was = g.Run.Current;
        byte act = RustHost.InvGroupStep(ref g.Run, g.All, src, dst, same: g.From.Oid == g.To.Oid, MoveAnswer(),
                                         (long)(now * 1000.0 / Stopwatch.Frequency), MovePace(), out int i);
        if (g.Run.Note != 0) Remember(g, was, src.Seen, dst.Seen);
        switch (act)
        {
            case RustHost.InvStepSend: SendMove(g, g.Items[i]); break;
            case RustHost.InvStepLift: SendLift(g, g.Items[i]); break;
            case RustHost.InvStepBack: Send(InvActKind.Put, g.Items[i].Oid, g.Items[i].X, g.Items[i].Y, g.From.Oid); break;
            case RustHost.InvStepDone: EndGroup(g, now, g.Why); break;
            case RustHost.InvStepStopped: EndGroup(g, now, "the server does not answer"); break;
        }
    }

    /// <summary>Keep what is known of a closed bag right by what the queue learned of item <paramref name="i"/>.</summary>
    private void Remember(ItemGroup g, int i, bool srcSeen, bool dstSeen)
    {
        ref RustGroupItem it = ref g.Items[i];
        byte note = g.Run.Note;
        if ((note & RustGroupRun.NoteUnsure) != 0) { _bags.Forget(g.From.Oid); _bags.Forget(g.To.Oid); return; }
        if (!srcSeen && (note & RustGroupRun.NoteLeft) != 0) _bags.Remove(g.From.Oid, it.Oid);
        if (!srcSeen && (note & RustGroupRun.NoteBack) != 0) g.Joined |= !_bags.Add(g.From.Oid, it, g.Stacks[i], it.X, it.Y);
        if (!dstSeen && (note & RustGroupRun.NoteEntered) != 0) g.Joined |= !_bags.Add(g.To.Oid, it, g.Stacks[i], it.ToX, it.ToY);
    }

    private void Send(InvActKind kind, uint oid, int x, int y, uint other)
    {
        RustHost.InvMoveWatch(oid);
        var a = new InvAction(kind, oid, X: x, Y: y, Other: other);
        NoteNamed(a);
        Act?.Invoke(a);
    }

    /// <summary>Ask for an item to be moved to the place it was shown at.</summary>
    private void SendMove(ItemGroup g, in RustGroupItem it)
    {
        if (!g.To.InPack) Send(InvActKind.Put, it.Oid, it.ToX, it.ToY, g.To.Oid);
        else if (g.From.InPack) Send(InvActKind.Move, it.Oid, it.ToX, it.ToY, 0);
        else Send(InvActKind.Take, it.Oid, it.ToX, it.ToY, g.From.Oid);
    }

    /// <summary>Ask for an item of a bag to be put down in the backpack, on the page the server streams if it has room there; the
    /// server picks the cell when no page known here has.</summary>
    private void SendLift(ItemGroup g, in RustGroupItem it)
    {
        if (!Model.FirstFree(it.W, it.H, Math.Max(0, Model.Selected), PageLimit, out int x, out int y)) x = y = AutoCell;
        Send(InvActKind.Take, it.Oid, x, y, g.From.Oid);
    }

    /// <summary>Send no more of a group. True while a move is still in flight, or its item has to be brought back from the
    /// backpack; false when there is nothing to wait for.</summary>
    private static bool Halt(ItemGroup g)
    {
        if (g.Run.Current < 0) return false;
        if (g.Run.Halted == 0) RustHost.InvGroupHalt(ref g.Run, g.All);
        return true;
    }

    private bool Reachable(GroupEnd e, long opened)
        => e.InPack || (e.IsBag ? View(e, out _) : LootShown && Loot.Oid == e.Oid && Loot.OpenedAt == opened);

    /// <summary>The page a group moves to is the one the server streams, so that what it holds is up to date before each move
    /// and the move shows; asked for when it is not. A closed bag has no page to wait for.</summary>
    private bool PageReady(ItemGroup g)
    {
        ItemGrid? grid = g.To.InPack ? Model : Loot.Open && Loot.Oid == g.To.Oid ? Loot : null;
        if (grid == null) return true;
        if (grid == Loot && Loot.Pages < 2) return !Loot.Blank(0);
        if (grid.Selected == g.ToPage && grid.Awaiting < 0) return true;
        grid.Touch(g.ToPage);
        return false;
    }

    /// <summary>A group is done, or cut short by <paramref name="why"/>: say what stayed behind, and have the pages the moves
    /// did not show asked for again.</summary>
    private void EndGroup(ItemGroup g, long now, string why)
    {
        _moving.Remove(g);
        if (g.Joined) { _bags.Forget(g.From.Oid); _bags.Forget(g.To.Oid); }
        Model.Stale(now);
        if (Loot.Open) Loot.Stale(now);
        if (g.Stopped) { Refuse($"Stopped: {g.Run.Moved} of {g.Landing} moved."); return; }
        int stayed = g.Count - g.Run.Moved;
        if (stayed > 0) Refuse($"{g.Run.Moved} moved, {stayed} stayed: {(why.Length > 0 ? why : StayedWhy(g))}.");
    }

    /// <summary>What kept the most items of a finished group from moving.</summary>
    private static string StayedWhy(ItemGroup g)
    {
        int most = 0;
        string why = "moved elsewhere meanwhile";
        void Count(byte state, byte alike, string say)
        {
            int n = 0;
            for (int i = 0; i < g.Count; i++) if (g.Items[i].State == state || g.Items[i].State == alike) n++;
            if (n > most) { most = n; why = say; }
        }
        Count(RustGroupItem.Taken, RustGroupItem.Taken, "no free place there");
        Count(RustGroupItem.Outside, RustGroupItem.Outside, "outside that page");
        Count(RustGroupItem.BagInBag, RustGroupItem.BagInBag, "a bag cannot go inside a bag");
        Count(RustGroupItem.NoRoom, RustGroupItem.NoRoom, "no room in the backpack to pass through");
        Count(RustGroupItem.Refused, RustGroupItem.Refused, "refused by the server");
        return why;
    }

    /// <summary>Stop every group on its way once the move in flight is answered; what has moved stays moved. False when none
    /// is, or all are stopping already.</summary>
    internal bool StopGroups()
    {
        int all = 0;
        bool any = false;
        foreach (ItemGroup g in _moving) { all += g.Landing; any |= !g.Stopped; }
        if (!any) return false;
        ItemGroup first = _moving[0];
        _moving.RemoveRange(1, _moving.Count - 1);
        first.Stopped = true; first.Landing = all;
        if (!Halt(first)) EndGroup(first, Clock(), "");
        return true;
    }

    /// <summary>The size of an item the queue moves out of a closed bag, which no grid shows.</summary>
    private InvItem MovingInfo(uint oid)
    {
        if (_moving.Count > 0)
            foreach (RustGroupItem it in _moving[0].All)
                if (it.Oid == oid) return new InvItem { Oid = oid, X = it.X, Y = it.Y, W = it.W, H = it.H };
        return default;
    }
}
