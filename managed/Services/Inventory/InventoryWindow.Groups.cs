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
        public int Count, ToPage, Landing;
        /// <summary>What cut the group short, "" for nothing; and that the player has been told.</summary>
        public string Why = "";
        public bool Quiet;
        public RustGroupHold Hold;
        public RustGroupRun Run;
        public GroupEnd From, To;
        public long FromOpened, ToOpened, WaitFrom;

        public Span<RustGroupItem> All => Items.AsSpan(0, Count);
        /// <summary>Out of a bag into a chest: the server takes into a chest only what the player holds outside a bag, so
        /// each item goes by way of the backpack.</summary>
        public bool Hop => From.IsBag && !To.InPack && !To.IsBag;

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

    /// <summary>Groups can be picked up: <c>inventory.movepage</c> on and the window not read-only.</summary>
    public bool GroupsOn { get; private set; }
    /// <summary>A group is on the pointer.</summary>
    public bool Holding => _held != null;
    /// <summary>Groups are being moved.</summary>
    public bool GroupsMoving => _moving.Count > 0;
    /// <summary>The server's answer to the move in flight, and the least time between two moves in ms; the self-check sets its
    /// own.</summary>
    public Func<byte> MoveAnswer = RustHost.InvMoveAnswer;
    public Func<long> MovePace = RustHost.InvMovePaceMs;

    private ItemGroup? _held;
    /// <summary>The held group hangs on the pressed button, and is put down by its release.</summary>
    private bool _heldByDrag;
    private readonly List<ItemGroup> _moving = new();
    private readonly BagMemory _bags = new();

    /// <summary>The items a box was dragged round, on one page of one grid.</summary>
    private readonly uint[] _picked = new uint[RustHost.InvGroupMax];
    private int _pickedCount, _pickedPage;
    private bool _pickedLoot, _pressedPicked;
    /// <summary>The box being dragged: its page and two corner cells (page rows).</summary>
    private bool _band, _bandLoot;
    private int _bandPage, _bandX0, _bandY0, _bandX1, _bandY1;

    private bool Picked(uint oid)
    {
        for (int i = 0; i < _pickedCount; i++) if (_picked[i] == oid) return true;
        return false;
    }

    private bool OnTheMove(uint oid)
    {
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
            g.Items[g.Count++] = new RustGroupItem
            {
                Oid = it.Oid, X = it.X, Y = it.Y, W = Math.Max(1, it.W), H = Math.Max(1, it.H),
                Flags = it.Container ? RustGroupItem.FlagBag : (byte)0,
            };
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
        foreach (RustInvRect r in _bags.Of(bag))
            if (!OnTheMove(r.Oid))
                g.Items[g.Count++] = new RustGroupItem { Oid = r.Oid, X = r.X, Y = r.Y, W = Math.Max(1, r.W), H = Math.Max(1, r.H) };
        if (!Hold(g, 0, LootModel.Cols, LootModel.Rows, whole: true, (LootModel.Cols - 1) / 2, (LootModel.Rows - 1) / 2, byDrag: false))
            Refuse("That bag is empty.");
    }

    private bool Hold(ItemGroup g, int page, int cols, int rows, bool whole, int grabX, int grabY, bool byDrag)
    {
        if (g.Count == 0) return false;
        g.All.Sort(static (a, b) => a.Y != b.Y ? a.Y.CompareTo(b.Y) : a.X.CompareTo(b.X));
        g.Hold = new RustGroupHold { FromPage = page, FromCols = cols, FromRows = rows, GrabX = grabX, GrabY = grabY, WholePage = whole ? (byte)1 : (byte)0 };
        _held = g; _heldByDrag = byDrag; _pickedCount = 0;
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

    /// <summary>A press on an empty cell starts a box round items; <see cref="BandEnd"/> picks the ones it touches.</summary>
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
        if (Loot.Open && Loot.Oid == e.Oid)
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
        _bags.Note(Loot);
        if (_held is { } h && (!GroupsOn || Targeting() || !Reachable(h.From, h.FromOpened))) CancelHold();
        if (_moving.Count == 0) return;
        ItemGroup g = _moving[0];
        bool from = Reachable(g.From, g.FromOpened), to = Reachable(g.To, g.ToOpened);
        if (!(GroupsOn && from && to))
        {
            if (!from || !Halt(g)) { EndGroup(g, now, "the container closed"); return; }
            if (g.Why.Length == 0) g.Why = "the container closed";
        }
        else if (g.Run.Current < 0 && !PageReady(g))
        {
            if (g.WaitFrom == 0) g.WaitFrom = now;
            if (now - g.WaitFrom > (long)(GroupPageSec * Stopwatch.Frequency)) EndGroup(g, now, "that page did not arrive");
            return;
        }
        g.WaitFrom = 0;
        View(g.From, out GroupGrid src);
        if (!View(g.To, out GroupGrid dst)) dst = new GroupGrid(default, LootModel.Cols, LootModel.Rows, 1, seen: false, isBag: false);
        int was = g.Run.Current;
        byte leg = g.Run.Leg, answer = MoveAnswer();
        byte act = RustHost.InvGroupStep(ref g.Run, g.All, src, dst, same: g.From.Oid == g.To.Oid, answer,
                                         (long)(now * 1000.0 / Stopwatch.Frequency), MovePace(), out int i);
        if (was >= 0) RememberMove(g, g.Items[was], leg, answer, src.Seen, dst.Seen, ended: g.Run.Current != was);
        switch (act)
        {
            case RustHost.InvStepSend: SendMove(g, g.Items[i]); break;
            case RustHost.InvStepLift: SendLift(g, g.Items[i]); break;
            case RustHost.InvStepBack: Send(InvActKind.Put, g.Items[i].Oid, g.Items[i].X, g.Items[i].Y, g.From.Oid); break;
            case RustHost.InvStepDone: EndGroup(g, now, g.Why); break;
            case RustHost.InvStepStopped: EndGroup(g, now, "the server does not answer"); break;
        }
    }

    /// <summary>Keep what is known of a closed bag right as a move out of it or into it goes through.</summary>
    private void RememberMove(ItemGroup g, in RustGroupItem it, byte leg, byte answer, bool srcSeen, bool dstSeen, bool ended)
    {
        if (!srcSeen && (g.Hop ? leg == RustGroupRun.LegOut && g.Run.Leg == RustGroupRun.LegOn : ended && it.State == RustGroupItem.Moved))
            _bags.Remove(g.From.Oid, it.Oid);
        if (!srcSeen && leg == RustGroupRun.LegBack && ended && answer == RustHost.InvAnswerMoved) _bags.Add(g.From.Oid, it, it.X, it.Y);
        if (!dstSeen && !g.Hop && ended && it.State == RustGroupItem.Moved) _bags.Add(g.To.Oid, it, it.ToX, it.ToY);
    }

    private void Send(InvActKind kind, uint oid, int x, int y, uint other)
    {
        RustHost.InvMoveWatch(oid);
        Act?.Invoke(new InvAction(kind, oid, X: x, Y: y, Other: other));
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

    /// <summary>Send no more of a group. True while its current item still has to be brought back from the backpack; false when
    /// there is nothing to wait for.</summary>
    private static bool Halt(ItemGroup g)
    {
        if (!g.Hop || g.Run.Current < 0) return false;
        if (g.Run.Halted == 0) RustHost.InvGroupHalt(ref g.Run, g.All);
        return true;
    }

    private bool Reachable(GroupEnd e, long opened)
        => e.InPack || (e.IsBag ? View(e, out _) : Loot.Open && Loot.Oid == e.Oid && Loot.OpenedAt == opened);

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
        GroupsStale(now);
        int stayed = g.Count - g.Run.Moved;
        if (stayed == 0 || g.Quiet) return;
        Refuse($"{g.Run.Moved} moved, {stayed} stayed: {(why.Length > 0 ? why : StayedWhy(g))}.");
    }

    private void GroupsStale(long now)
    {
        Model.Stale(now);
        if (Loot.Open) Loot.Stale(now);
    }

    /// <summary>What kept the most items of a finished group from moving.</summary>
    private static string StayedWhy(ItemGroup g)
    {
        int most = 0;
        string why = "they were moved elsewhere";
        void Count(byte state, byte alike, string say)
        {
            int n = 0;
            for (int i = 0; i < g.Count; i++) if (g.Items[i].State == state || g.Items[i].State == alike) n++;
            if (n > most) { most = n; why = say; }
        }
        Count(RustGroupItem.Taken, RustGroupItem.Taken, "their places are taken");
        Count(RustGroupItem.Outside, RustGroupItem.Outside, "that page is too small for them");
        Count(RustGroupItem.BagInBag, RustGroupItem.BagInBag, "a bag cannot go inside a bag");
        Count(RustGroupItem.NoRoom, RustGroupItem.NoRoom, "the backpack has no room to pass them through");
        Count(RustGroupItem.Refused, RustGroupItem.Silent, "the server refused them");
        return why;
    }

    /// <summary>Stop every group on its way; what has moved stays moved. False when none is.</summary>
    internal bool StopGroups()
    {
        int moved = 0, all = 0;
        bool any = false;
        foreach (ItemGroup g in _moving) { moved += g.Run.Moved; all += g.Landing; any |= !g.Quiet; }
        if (!any) return false;
        for (int i = _moving.Count - 1; i >= 0; i--)
            if (Halt(_moving[i])) _moving[i].Quiet = true;
            else _moving.RemoveAt(i);
        GroupsStale(Clock());
        Refuse($"Stopped: {moved} of {all} moved.");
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
