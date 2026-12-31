using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- sorting: the backpack's items to their places, the locked ones to theirs, each page by what it is for ----

    /// <summary>Fills in the kind of each base item (<see cref="RustHost.InvSortKinds"/>).</summary>
    internal delegate void KindReader(ReadOnlySpan<uint> bases, Span<byte> kinds);

    /// <summary>What the player set (the places and the pages' roles), and the sort under way.</summary>
    private sealed class SortState
    {
        public readonly RustHome[] Homes = new RustHome[RustHost.InvSortMax];
        public readonly byte[] Roles = new byte[InventoryModel.Pages];
        public readonly RustSortItem[] Items = new RustSortItem[RustHost.InvSortMax];
        public int HomeCount, Count;
        /// <summary>The page the menu was opened for, and the pages shown when the sort began.</summary>
        public int MenuPage, Limit;
        /// <summary>The pages, a bit each, whose places know their items by id since the login.</summary>
        public int Met;
        public bool HomesOnly;
        public RustSortRun Run;

        public Span<RustHome> Places => Homes.AsSpan(0, HomeCount);
        public Span<RustSortItem> All => Items.AsSpan(0, Count);
    }

    /// <summary>The Sort button's design width and left edge, right of Move page.</summary>
    private const float SortW = 56f, SortX0 = MoveX0 + MoveW + 4f;
    private const string SortText = "Sort", SortReading = "Reading";
    private const string SortTip = "Sort this page or all of them, lock items in their places, and choose what each page is for.";
    private const string SortStopTip = "The backpack is being sorted, one item at a time. Click to stop.";
    private const string ItemsOnTheWay = "Wait until the items on their way have moved.";
    /// <summary>The kinds of <see cref="RustHost.InvSortKinds"/>, as the menu names them.</summary>
    private static readonly string[] KindNames = { "Armor and clothing", "Weapons", "Potions and scrolls", "Jewelry and wands", "Everything else" };

    private const int TagPage = 1, TagAll = 2, TagBack = 3, TagLock = 4, TagUnlock = 5, TagUnlockAll = 6, TagRoles = 7,
                      TagAnything = 8, TagLeave = 9, TagKind = 10;

    private readonly SortState _sort = new();
    private string _sortText = "";
    private int _sortFor = -1;

    /// <summary>The Sort button is there: <c>inventory.sort</c> on and the window not read-only.</summary>
    public bool SortOn { get; private set; }
    public bool Sorting => _sort.Run.Phase != 0;
    /// <summary>The kind of each base item; the self-check sets its own.</summary>
    public KindReader KindsOf = RustHost.InvSortKinds;
    /// <summary>The player changed a locked place or a page's role: the service saves <see cref="HomesText"/> and
    /// <see cref="RolesText"/>.</summary>
    public Action? SortSaved;

    public string HomesText => RustHost.InvHomesText(_sort.Places);
    public string RolesText => RustHost.InvRolesText(_sort.Roles);

    /// <summary>Take what this character saved.</summary>
    public void LoadSort(string homes, string roles)
    {
        _sort.HomeCount = RustHost.InvHomesRead(homes, _sort.Homes);
        RustHost.InvRolesRead(roles, _sort.Roles);
        _sort.Met = 0;
    }

    // ---- the menu ----

    /// <summary>The button: open the menu, or stop the sort under way.</summary>
    private void PressSort(float px, float py)
    {
        UiSound.PlayButton();
        if (Sorting) { StopSort(); return; }
        _sort.MenuPage = Page;
        Act?.Invoke(new InvAction(InvActKind.SortMenu, X: (int)px, Y: (int)py));
    }

    private int HomesOn(int page)
    {
        int n = 0;
        foreach (RustHome h in _sort.Places) if (h.Y / InventoryModel.Rows == page) n++;
        return n;
    }

    private bool PicksToLock => _pickedCount > 0 && !_pickedLoot;

    internal CascadeItem[] SortMenu()
    {
        int page = _sort.MenuPage, here = HomesOn(page), picked = _pickedCount;
        return new[]
        {
            new CascadeItem("Sort this page", tag: TagPage),
            new CascadeItem("Sort all pages", tag: TagAll),
            new CascadeItem("Put locked items back", disabled: _sort.HomeCount == 0, tag: TagBack),
            new CascadeItem(PicksToLock ? picked == 1 ? "Lock the picked item in its place" : $"Lock the {picked} picked items in their places"
                                        : "Lock this page's items in their places", tag: TagLock) { RuleAbove = true },
            new CascadeItem("Unlock this page's places", disabled: here == 0, count: here > 0 ? here.ToString() : "", tag: TagUnlock),
            new CascadeItem("Unlock every place", disabled: _sort.HomeCount == 0, count: _sort.HomeCount > 0 ? _sort.HomeCount.ToString() : "", tag: TagUnlockAll),
            new CascadeItem($"Page {TabText[page]} is for", hasChildren: true, count: RoleText(_sort.Roles[page]), tag: TagRoles) { RuleAbove = true },
        };
    }

    /// <summary>What the menu's page is for: any number of kinds, or anything, or not to be sorted.</summary>
    internal CascadeItem[] SortSubmenu(object? tag)
    {
        if (tag is not TagRoles) return Array.Empty<CascadeItem>();
        byte role = _sort.Roles[_sort.MenuPage];
        CascadeItem Row(string name, bool on, int t) => new(on ? "• " + name : name, tag: t);
        var rows = new List<CascadeItem>(KindNames.Length + 2) { Row("Anything", role == 0, TagAnything) };
        for (int k = 0; k < KindNames.Length; k++) rows.Add(Row(KindNames[k], role != RustHost.InvRoleLeave && (role & 1 << k) != 0, TagKind + k));
        rows.Add(Row("Leave it alone", role == RustHost.InvRoleLeave, TagLeave) with { RuleAbove = true });
        return rows.ToArray();
    }

    private static string RoleText(byte role)
    {
        if (role == 0) return "anything";
        if (role == RustHost.InvRoleLeave) return "left alone";
        return BitOperations.IsPow2(role) ? KindNames[BitOperations.TrailingZeroCount(role)] : $"{BitOperations.PopCount(role)} kinds";
    }

    /// <summary>A row of the menu, for the page it was opened for: the view may have turned since.</summary>
    internal void PickSort(object? tag)
    {
        int page = _sort.MenuPage;
        ref byte role = ref _sort.Roles[page];
        switch (tag)
        {
            case TagPage: StartSort(page, homesOnly: false); return;
            case TagAll: StartSort(-1, homesOnly: false); return;
            case TagBack: StartSort(-1, homesOnly: true); return;
            case TagLock: if (!LockItems(page)) return; break;
            case TagUnlock: _sort.HomeCount = RustHost.InvHomesUnlock(_sort.Places, page); break;
            case TagUnlockAll: _sort.HomeCount = 0; break;
            case TagAnything: role = 0; break;
            case TagLeave: role = RustHost.InvRoleLeave; break;
            case int kind and >= TagKind and < TagKind + RustHost.InvKinds: role = RustHost.InvRoleToggle(role, kind - TagKind); break;
            default: return;
        }
        SortSaved?.Invoke();
    }

    /// <summary>Lock the picked items of the backpack, or every item of page <paramref name="page"/>, to the places they are
    /// in. False when there is none.</summary>
    private bool LockItems(int page)
    {
        if (Sorting) return false;
        bool picks = PicksToLock;
        if (picks) page = _pickedPage;
        Gather(it => it.Y / InventoryModel.Rows == page && (!picks || Picked(it.Oid)));
        if (_sort.Count == 0) { Refuse("There is nothing on that page to lock."); return false; }
        _sort.HomeCount = RustHost.InvHomesLock(_sort.Homes, _sort.HomeCount, _sort.All);
        _pickedCount = 0;
        return true;
    }

    /// <summary>The backpack's items that <paramref name="wanted"/> takes, into the sort's list, each with the flags it had
    /// there. Cold: names are engine calls.</summary>
    private void Gather(Predicate<InvItem> wanted)
    {
        SortState s = _sort;
        RustSortItem[] was = s.All.ToArray();
        s.Count = 0;
        for (int i = 0; i < Model.Count && s.Count < s.Items.Length; i++)
        {
            ref InvItem it = ref Model.Items[i];
            if (it.Y < 0 || !wanted(it)) continue;
            uint oid = it.Oid;
            ulong name = RustHost.InvSortName(PlainName(oid), out uint hash);
            s.Items[s.Count++] = new RustSortItem
            {
                Name = name, NameHash = hash, Oid = oid, Base = (uint)Math.Max(0, it.BaseId), Stack = it.Stack,
                X = it.X, Y = it.Y, W = Math.Max(1, it.W), H = Math.Max(1, it.H), Flags = Array.Find(was, o => o.Oid == oid).Flags,
            };
        }
    }

    // ---- the sort ----

    /// <summary>Sort page <paramref name="only"/>, or every page when it is negative; <paramref name="homesOnly"/>: only bring
    /// the locked items back to their places.</summary>
    private void StartSort(int only, bool homesOnly)
    {
        if (!SortOn || Sorting) return;
        if (GroupsMoving || TakingHere) { Refuse(ItemsOnTheWay); return; }
        if (ServerPolicy.Route("inventory.move") == PolicyRoute.Deny) { Refuse(PolicyDenied); return; }
        CancelGrab(); CancelHold();
        _pickedCount = 0;
        _sort.Count = 0; _sort.HomesOnly = homesOnly; _sort.Limit = PageLimit;
        RustHost.InvSortStart(ref _sort.Run, only, PageLimit, _sort.Roles, homesOnly);
    }

    /// <summary>Per frame while sorting: read the pages first, then move at most one item on. The view follows, so that the
    /// server is not asked for its page and the sort's in turn.</summary>
    private void SortTick(long now)
    {
        SortState s = _sort;
        if (!Sorting) return;
        if (!SortOn || PageLimit != s.Limit) StopSort();
        int streamed = Model.Awaiting < 0 && Model.Selected >= 0 && Model.Fresh[Model.Selected] ? Model.Selected : -1;
        int seen = 0;
        for (int p = 0; p < PageLimit; p++) if (!Model.Blank(p)) seen |= 1 << p;
        byte act = RustHost.InvSortStep(ref s.Run, s.All, Model.FillRects(), streamed, (byte)seen, MoveAnswer(),
                                        (long)(now * 1000.0 / Stopwatch.Frequency), MovePace(), out int at, out int x, out int y);
        switch (act)
        {
            case RustHost.InvStepSend:
                Send(InvActKind.Move, s.Items[at].Oid, x, y, 0);
                SetPage(y / InventoryModel.Rows);
                break;
            case RustHost.InvStepPage:
                if (Model.Awaiting < 0) { if (Model.Selected == y) Model.Again(y); else Model.Touch(y); }
                if (s.Run.Phase == RustHost.InvSortRuns) SetPage(y);
                break;
            case RustHost.InvStepPlan: if (PlanSort() == 0) EndSort(now); break;
            case RustHost.InvStepDone: EndSort(now); break;
        }
    }

    /// <summary>Work the sort out from the backpack as it is; returns how many items it has to move.</summary>
    private int PlanSort()
    {
        SortState s = _sort;
        RustSortItem[] was = s.All.ToArray();
        Gather(static _ => true);
        // One the sort has moved and no page shows stays on the list, so that it is looked for.
        foreach (RustSortItem o in was)
            if (o.Flags != 0 && s.Count < s.Items.Length && Model.Find(o.Oid) < 0) s.Items[s.Count++] = o with { X = -1, Y = -1 };
        Span<uint> bases = stackalloc uint[RustHost.InvSortMax];
        Span<byte> kinds = stackalloc byte[RustHost.InvSortMax];
        for (int i = 0; i < s.Count; i++) bases[i] = s.Items[i].Base;
        if (s.Count > 0) KindsOf(bases[..s.Count], kinds[..s.Count]);
        for (int i = 0; i < s.Count; i++) s.Items[i].Kind = kinds[i];
        string homes = HomesText;
        int far = RustHost.InvSortPlan(ref s.Run, s.All, s.Places);
        if (HomesText != homes) SortSaved?.Invoke();
        return far;
    }

    /// <summary>The sort is over: say why, unless all is in its place.</summary>
    private void EndSort(long now)
    {
        SortState s = _sort;
        RustSortRun r = s.Run;
        if (r.Sends > 0) Model.Stale(now);
        string say = r.End switch
        {
            RustHost.InvSortNoRoom => $"Sorting stopped with {r.Left} not in place: there is no room to move things around. Free some space and sort again.",
            RustHost.InvSortChanged => $"Sorting stopped with {r.Left} not in place: the backpack keeps changing.",
            RustHost.InvSortSilent => "Sorting stopped: the server does not answer.",
            RustHost.InvSortNoPage => "Sorting stopped: a page did not arrive.",
            RustHost.InvSortHalted => "Sorting stopped. What has moved stays where it is.",
            _ when r.Refused > 0 => $"Sorted as far as possible: the server refused to move {r.Refused}."
                                    + (r.Left + r.Stuck > 0 ? $" Others not in place: {r.Left + r.Stuck}." : ""),
            _ when r.Stuck > 0 => s.HomesOnly ? $"Locked items that cannot go back: {r.Stuck}. There is no room for what is in their places."
                                              : $"Sorted, except for {r.Stuck} with no room on the pages for them.",
            _ when r.Sends == 0 => s.HomesOnly ? "Nothing to put back." : "Already sorted.",
            _ => "",
        };
        if (say.Length > 0) Refuse(say);
    }

    /// <summary>Send no further item; what has moved stays moved, and one in flight is seen through. False when none is under
    /// way, or it is stopping already.</summary>
    private bool StopSort()
    {
        if (!Sorting || _sort.Run.Halted != 0) return false;
        RustHost.InvSortHalt(ref _sort.Run);
        return true;
    }

    /// <summary>A new login: no sort is under way, and the places' items go by other ids.</summary>
    private void ForgetSort()
    {
        _sort.Run = default;
        _sort.Met = 0;
        foreach (ref RustHome h in _sort.Places) h.Oid = 0;
    }

    /// <summary>Per frame: the first time a page is there since the login, its places learn the ids of their items.</summary>
    private void MeetTick()
    {
        int page = Model.Selected;
        if (_sort.HomeCount == 0 || Sorting || Model.Awaiting >= 0 || page < 0 || !Model.Fresh[page] || (_sort.Met & 1 << page) != 0) return;
        _sort.Met |= 1 << page;
        if (HomesOn(page) == 0) return;
        Gather(static _ => true);
        RustHost.InvHomesMeet(_sort.Places, _sort.All);
    }

    // ---- what is drawn ----

    private string SortLabel(string idle)
    {
        RustSortRun r = _sort.Run;
        if (r.Phase == 0) return idle;
        if (r.Phase != RustHost.InvSortRuns) return SortReading;
        int done = Math.Max(0, r.Far - r.Left);
        if (_sortFor != done * 1000 + r.Far) { _sortFor = done * 1000 + r.Far; _sortText = $"{done} / {r.Far}"; }
        return _sortText;
    }

    /// <summary>The locked places in view: a corner mark on each, and an outline round one that waits for its item.</summary>
    private void EmitHomes(VertexBatch b)
    {
        if (!SortOn) return;
        float c = Cell * S, mark = MathF.Max(4f, 6f * S);
        foreach (RustHome h in _sort.Places)
        {
            if (h.Y / InventoryModel.Rows >= PageLimit || !CellRect(h.X, h.Y, out float x, out float y, h.H)) continue;
            Fill(b, x + 1f, y + 1f, x + mark + 2f, y + mark + 2f, Border);
            Fill(b, x + 2f, y + 2f, x + mark + 1f, y + mark + 1f, Accent2);
            if (Model.ItemAt(h.X, h.Y) < 0) Outline(b, x + 1f, y + 1f, x + h.W * c, y + h.H * c, Accent2, 0.45f);
        }
    }
}
