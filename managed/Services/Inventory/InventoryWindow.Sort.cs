using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- sorting: the backpack's items to their places, the locked ones to theirs, each page by what it is for ----

    /// <summary>Fills in what a sort orders each item by (<see cref="RustHost.InvSortFacts"/>).</summary>
    internal delegate void FactReader(ReadOnlySpan<uint> oids, Span<RustSortFacts> facts);

    /// <summary>What the player set (the places and the pages' roles), and the sort under way.</summary>
    private sealed class SortState
    {
        public readonly RustHome[] Homes = new RustHome[RustHost.InvSortMax];
        public readonly uint[] Roles = new uint[InventoryModel.Pages];
        public readonly RustSortItem[] Items = new RustSortItem[RustHost.InvSortMax];
        public int HomeCount, Count;
        /// <summary>The page the menu was opened for, and the pages shown when the sort began.</summary>
        public int MenuPage, Limit;
        /// <summary>The pages, a bit each, whose places know their items by id since the login.</summary>
        public int Met;
        public bool HomesOnly;
        /// <summary>Clicks lock and unlock single items until the player is done.</summary>
        public bool Locking;
        public RustSortRun Run;
        /// <summary>Stacks the server did not put together with others that look the same, by id
        /// (<see cref="RustSortItem.Apart"/>), so that the next sort does not ask for it again.</summary>
        public readonly Dictionary<uint, byte> Apart = new();

        public Span<RustHome> Places => Homes.AsSpan(0, HomeCount);
        public Span<RustSortItem> All => Items.AsSpan(0, Count);
    }

    /// <summary>The Sort button's design width and left edge, right of Move page.</summary>
    private const float SortW = 56f, SortX0 = MoveX0 + MoveW + 4f;
    private const string SortText = "Sort", StopText = "Stop", DoneText = "Done";
    private const string SortTip = "Sort this page or all of them, choose the order, lock items in their places, and set what each page is for. Alt+click an item to lock or unlock just that one.";
    private const string SortStopTip = "The backpack is being sorted, one item at a time. Click to stop.";
    private const string LockDoneTip = "Click when you have locked what you want.";
    private const string SortReads = "Sorting: reading the pages", SortStops = "Stopping",
                         SortWaits = "Clicks and scrolling wait until it is done.", SortLast = "One item is still on its way.",
                         SortHow = "Press Stop or Esc to end it.";
    private const string LockHead = "Locking items", LockClick = "Click an item to lock or unlock its place.",
                         LockHow = "Press Done or Esc when you are finished.";
    private const string ItemsOnTheWay = "Wait until the items on their way have moved.";
    /// <summary>The kinds of <see cref="RustHost.InvSortKinds"/>, as the menu names them.</summary>
    private static readonly string[] KindNames = { "Armor and clothing", "Weapons", "Potions and scrolls", "Jewelry and wands", "Everything else" };

    private const int TagPage = 1, TagAll = 2, TagBack = 3, TagLock = 4, TagUnlock = 5, TagUnlockAll = 6, TagRoles = 7,
                      TagAnything = 8, TagLeave = 9, TagSingle = 10, TagOrder = 11, TagFrom = 12, TagMerge = 13, TagEdit = 14, TagKind = 16,
                      TagBy = 32, TagUnusable = 40, TagUnknown = 41, TagCorner = 48, TagColumns = 56, TagGroup = 64;

    private readonly SortState _sort = new();
    private string _sortText = "";
    private int _sortFor = -1;

    /// <summary>The Sort button is there: <c>inventory.sort</c> on and the window not read-only.</summary>
    public bool SortOn { get; private set; }
    public bool Sorting => _sort.Run.Phase != 0;
    /// <summary>Clicks on the backpack lock and unlock items, one by one.</summary>
    public bool Locking => _sort.Locking && SortOn;
    /// <summary>What the items are ordered by; the self-check sets its own.</summary>
    public FactReader FactsOf = RustHost.InvSortFacts;
    /// <summary>The player changed a locked place or a page's role: the service saves <see cref="HomesText"/> and
    /// <see cref="RolesText"/>.</summary>
    public Action? SortSaved;
    /// <summary>The player's own groups of items, which a page can be for; and they were changed: the service saves them.</summary>
    public ItemGroups ItemGroups = new();
    public Action? GroupsSaved;

    public string HomesText => RustHost.InvHomesText(_sort.Places);
    public string RolesText => RustHost.InvRolesText(_sort.Roles);

    /// <summary>Take what this character saved.</summary>
    public void LoadSort(string homes, string roles)
    {
        _sort.HomeCount = RustHost.InvHomesRead(homes, _sort.Homes);
        RustHost.InvRolesRead(roles, _sort.Roles);
        ForgetGone();
        _sort.Met = 0;
    }

    /// <summary>A page that was for a group there is no longer is for what else it was for.</summary>
    private void ForgetGone()
    {
        foreach (ref uint role in _sort.Roles.AsSpan()) role = ItemGroups.Known(role);
    }

    /// <summary>The player changed the groups.</summary>
    internal void GroupsChanged()
    {
        ForgetGone();
        GroupsSaved?.Invoke();
    }

    internal bool PageTakes(int page, int group) => (_sort.Roles[page] & ItemGroups.Bit(group)) != 0;

    /// <summary>Make page <paramref name="page"/> one for the group, or no longer.</summary>
    internal void TogglePage(int page, int group)
    {
        _sort.Roles[page] = RustHost.InvRoleToggle(_sort.Roles[page], ItemGroups.Bit(group));
        SortSaved?.Invoke();
    }

    /// <summary>The names of the backpack's items that are in the group, each once, as far as the pages have been seen. Cold.</summary>
    internal List<string> NamesIn(int group)
    {
        var names = new List<string>();
        for (int i = 0; i < Model.Count; i++)
        {
            string name = PlainName(Model.Items[i].Oid).Trim();
            if (!names.Contains(name) && (ItemGroups.Bits(name) & ItemGroups.Bit(group)) != 0) names.Add(name);
        }
        return names;
    }

    // ---- the menu ----

    /// <summary>The button: open the menu, or stop the sort or the locking under way.</summary>
    private void PressSort(float px, float py)
    {
        UiSound.PlayButton();
        if (Sorting) { StopSort(); return; }
        if (EndLocking()) return;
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
            new CascadeItem("Lock or unlock single items", tag: TagSingle) { RuleAbove = true },
            new CascadeItem(PicksToLock ? picked == 1 ? "Lock the picked item in its place" : $"Lock the {picked} picked items in their places"
                                        : "Lock this page's items in their places", tag: TagLock),
            new CascadeItem("Unlock this page's places", disabled: here == 0, count: here > 0 ? here.ToString() : "", tag: TagUnlock),
            new CascadeItem("Unlock every place", disabled: _sort.HomeCount == 0, count: _sort.HomeCount > 0 ? _sort.HomeCount.ToString() : "", tag: TagUnlockAll),
            new CascadeItem($"Page {TabText[page]} is for", hasChildren: true, count: RoleText(_sort.Roles[page]), tag: TagRoles) { RuleAbove = true },
            new CascadeItem("Sort by", hasChildren: true, count: Chosen(InventoryKnobs.SortBy), tag: TagOrder) { RuleAbove = true },
            new CascadeItem("Sort from", hasChildren: true, count: Chosen(InventoryKnobs.SortFrom), tag: TagFrom),
            Tick("Merge stacks when sorting", InventoryKnobs.SortMerge, TagMerge),
        };
    }

    private static string Chosen(Knob<string> knob) => knob.FormatChoice().ToLowerInvariant();

    private static CascadeItem Row(string name, bool on, int tag, bool held = false) => new(on ? "• " + name : name, disabled: held, tag: tag);

    /// <summary>A row for a setting that is on or off; one the server holds cannot be picked.</summary>
    private static CascadeItem Tick(string name, Knob<bool> knob, int tag) => Row(name, knob.V, tag, knob.Enforced);

    private static List<CascadeItem> Choices(Knob<string> knob, string[] values, string[] names, int tag)
    {
        var rows = new List<CascadeItem>(values.Length + 2);
        for (int i = 0; i < values.Length; i++) rows.Add(Row(names[i], knob.V == values[i], tag + i, knob.Enforced));
        return rows;
    }

    /// <summary>What the menu's page is for: any number of kinds and of the player's groups, or anything, or not to be sorted; the
    /// orders; or the corners.</summary>
    internal CascadeItem[] SortSubmenu(object? tag)
    {
        if (tag is TagOrder)
        {
            List<CascadeItem> orders = Choices(InventoryKnobs.SortBy, InventoryKnobs.SortOrders, InventoryKnobs.SortOrderNames, TagBy);
            orders.Add(Tick("Unusable items last", InventoryKnobs.SortUnusableLast, TagUnusable) with { RuleAbove = true });
            orders.Add(Tick("Unidentified items together", InventoryKnobs.SortUnknownTogether, TagUnknown));
            return orders.ToArray();
        }
        if (tag is TagFrom)
        {
            List<CascadeItem> corners = Choices(InventoryKnobs.SortFrom, InventoryKnobs.SortCorners, InventoryKnobs.SortCornerNames, TagCorner);
            corners.Add(Tick("Down the columns", InventoryKnobs.SortColumns, TagColumns) with { RuleAbove = true });
            return corners.ToArray();
        }
        if (tag is not TagRoles) return Array.Empty<CascadeItem>();
        uint role = _sort.Roles[_sort.MenuPage];
        var rows = new List<CascadeItem>(KindNames.Length + 3) { Row("Anything", role == 0, TagAnything) };
        for (int k = 0; k < KindNames.Length; k++) rows.Add(Row(KindNames[k], role != RustHost.InvRoleLeave && (role & 1 << k) != 0, TagKind + k));
        int kinds = rows.Count;
        for (int g = 0; g < ItemGroups.Max; g++)
            if (ItemGroups.Name(g) is { Length: > 0 } name)
                rows.Add(Row(name, PageTakes(_sort.MenuPage, g), TagGroup + g) with { RuleAbove = rows.Count == kinds });
        rows.Add(Row("Leave it alone", role == RustHost.InvRoleLeave, TagLeave) with { RuleAbove = true });
        rows.Add(new CascadeItem("Edit item groups...", tag: TagEdit) { RuleAbove = true });
        return rows.ToArray();
    }

    private string RoleText(uint role)
    {
        if (role == 0) return "anything";
        if (role == RustHost.InvRoleLeave) return "left alone";
        if (!BitOperations.IsPow2(role)) return $"{BitOperations.PopCount(role)} kinds";
        int bit = BitOperations.TrailingZeroCount(role);
        return bit < KindNames.Length ? KindNames[bit] : ItemGroups.Name(bit - RustHost.InvRoleGroupBit);
    }

    /// <summary>A row of the menu, for the page it was opened for: the view may have turned since.</summary>
    internal void PickSort(object? tag)
    {
        int page = _sort.MenuPage;
        ref uint role = ref _sort.Roles[page];
        switch (tag)
        {
            case TagPage: StartSort(page, homesOnly: false); return;
            case TagAll: StartSort(-1, homesOnly: false); return;
            case TagBack: StartSort(-1, homesOnly: true); return;
            case TagSingle: StartLocking(); return;
            case TagLock: if (!LockItems(page)) return; break;
            case TagUnlock: _sort.HomeCount = RustHost.InvHomesUnlock(_sort.Places, page); break;
            case TagUnlockAll: _sort.HomeCount = 0; break;
            case TagAnything: role = 0; break;
            case TagLeave: role = RustHost.InvRoleLeave; break;
            case int kind and >= TagKind and < TagKind + RustHost.InvKinds: role = RustHost.InvRoleToggle(role, 1u << kind - TagKind); break;
            case int g and >= TagGroup and < TagGroup + ItemGroups.Max: TogglePage(page, g - TagGroup); return;
            case TagEdit: Act?.Invoke(new InvAction(InvActKind.EditGroups)); return;
            case int by and >= TagBy and < TagUnusable: InventoryKnobs.SortBy.Set(InventoryKnobs.SortOrders[by - TagBy]); return;
            case int at and >= TagCorner and < TagColumns: InventoryKnobs.SortFrom.Set(InventoryKnobs.SortCorners[at - TagCorner]); return;
            case TagUnusable: Flip(InventoryKnobs.SortUnusableLast); return;
            case TagUnknown: Flip(InventoryKnobs.SortUnknownTogether); return;
            case TagColumns: Flip(InventoryKnobs.SortColumns); return;
            case TagMerge: Flip(InventoryKnobs.SortMerge); return;
            default: return;
        }
        SortSaved?.Invoke();
    }

    private static void Flip(Knob<bool> knob) => knob.Set(!knob.V);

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

    private void StartLocking()
    {
        if (!SortOn || Sorting) return;
        CancelGrab(); CancelHold();
        _pickedCount = 0;
        _sort.Locking = true;
    }

    /// <summary>Clicks do what they always do again. False when they do already.</summary>
    private bool EndLocking()
    {
        bool was = Locking;
        _sort.Locking = false;
        return was;
    }

    /// <summary>Whether a click on a cell of the backpack locks or unlocks what is there: any while single items are being locked,
    /// else one with Alt.</summary>
    private bool LocksAt(int mods) => Locking || SortOn && (mods & SdlKeymod.LAlt) != 0;

    /// <summary>After a box: one of a single empty cell was a click there, which gives up the place that waits in it.</summary>
    private void UnlockWaiting()
    {
        if (_bandLoot || _pickedCount > 0 || _bandX0 != _bandX1 || _bandY0 != _bandY1) return;
        ToggleLock(new InvHit(InvHitKind.Cell, X: _bandX0, Y: _bandPage * InventoryModel.Rows + _bandY0), InventoryModel.Invalid);
    }

    /// <summary>Lock the item to the place it is in, or give that place up when it is locked there; on an empty cell, give up the
    /// place that waits there.</summary>
    private void ToggleLock(InvHit h, uint oid)
    {
        SortState s = _sort;
        int was = s.HomeCount;
        if (oid == InventoryModel.Invalid) s.HomeCount = RustHost.InvHomesUnlockAt(s.Places, h.X, h.Y);
        else
        {
            Gather(it => it.Oid == oid && !it.Ghost);
            if (s.Count == 0) return;
            s.HomeCount = RustHost.InvHomesToggle(s.Homes, s.HomeCount, s.Items[0]);
        }
        if (oid == InventoryModel.Invalid && s.HomeCount == was) return;
        UiSound.PlaySelect();
        SortSaved?.Invoke();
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
            int flags = Array.Find(was, o => o.Oid == oid).Flags & RustHost.InvSortOurs;
            if (it.Unusable) flags |= RustHost.InvSortUnusable;
            if (it.Unidentified) flags |= RustHost.InvSortUnknown;
            ref RustSortItem to = ref s.Items[s.Count++];
            to = new RustSortItem
            {
                Oid = oid, Base = (uint)Math.Max(0, it.BaseId), Stack = it.Stack, X = it.X, Y = it.Y, W = Math.Max(1, it.W), H = Math.Max(1, it.H),
                Flags = (byte)flags, Apart = s.Apart.GetValueOrDefault(oid),
            };
            string name = PlainName(oid);
            RustHost.InvSortName(ref to, name);
            to.Groups = ItemGroups.Bits(name);
        }
    }

    // ---- the sort ----

    /// <summary>Sort page <paramref name="only"/>, or every page when it is negative; <paramref name="homesOnly"/>: only bring
    /// the locked items back to their places.</summary>
    private void StartSort(int only, bool homesOnly)
    {
        if (!SortOn || Sorting) return;
        if (GroupsMoving || TakingHere || Returning) { Refuse(ItemsOnTheWay); return; }
        if (ServerPolicy.Route("inventory.move") == PolicyRoute.Deny) { Refuse(PolicyDenied); return; }
        CancelGrab(); CancelHold(); EndLocking();
        _pickedCount = 0; _sortFor = -1;
        _band = _scrolling = _lootScrolling = SearchFocused = false;
        _sort.Count = 0; _sort.HomesOnly = homesOnly; _sort.Limit = PageLimit;
        RustSortHow how = InventoryKnobs.SortHow();
        if (ServerPolicy.Route("inventory.merge") == PolicyRoute.Deny) how.Opts &= unchecked((byte)~RustHost.InvOptMerge);
        RustHost.InvSortStart(ref _sort.Run, only, PageLimit, _sort.Roles, homesOnly, how);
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
        int held = s.Run.Current >= 0 ? Model.Find(s.Items[s.Run.Current].Oid) : -1;
        byte act = RustHost.InvSortStep(ref s.Run, s.All, Model.FillRects(), streamed, (byte)seen, MoveAnswer(), held < 0 ? 0 : Model.Items[held].Stack,
                                        (long)(now * 1000.0 / Stopwatch.Frequency), MovePace(), out int at, out int x, out int y);
        switch (act)
        {
            case RustHost.InvStepSend:
                Send(InvActKind.Move, s.Items[at].Oid, x, y, 0);
                SetPage(y / InventoryModel.Rows);
                break;
            case RustHost.InvStepMerge:
                Send(InvActKind.Merge, s.Items[x].Oid, 0, 0, s.Items[at].Oid);
                SetPage(y / InventoryModel.Rows);
                break;
            case RustHost.InvStepPage:
                if (Model.Awaiting < 0) { if (Model.Selected == y) Model.Again(y); else Model.Touch(y); }
                if (s.Run.Phase is RustHost.InvSortRuns or RustHost.InvSortMerges) SetPage(y);
                break;
            case RustHost.InvStepPlan: if (PlanSort() == 0) EndSort(now); break;
            case RustHost.InvStepDone: EndSort(now); break;
        }
    }

    /// <summary>Work the sort out from the backpack as it is; returns how many items it has to move.</summary>
    private int PlanSort()
    {
        SortState s = _sort;
        KeepApart();
        RustSortItem[] was = s.All.ToArray();
        Gather(static _ => true);
        Span<uint> oids = stackalloc uint[RustHost.InvSortMax];
        Span<RustSortFacts> facts = stackalloc RustSortFacts[RustHost.InvSortMax];
        for (int i = 0; i < s.Count; i++) oids[i] = s.Items[i].Oid;
        if (s.Count > 0) FactsOf(oids[..s.Count], facts[..s.Count]);
        for (int i = 0; i < s.Count; i++)
        {
            ref RustSortItem it = ref s.Items[i];
            (it.Value, it.Weight, it.Alike, it.MaxStack, it.Kind) = (facts[i].Value, facts[i].Weight, facts[i].Alike, facts[i].MaxStack, facts[i].Kind);
        }
        // One the sort has moved and no page shows stays on the list, so that it is looked for.
        foreach (RustSortItem o in was)
            if ((o.Flags & RustHost.InvSortOurs) != 0 && s.Count < s.Items.Length && Model.Find(o.Oid) < 0) s.Items[s.Count++] = o with { X = -1, Y = -1 };
        string homes = HomesText;
        int far = RustHost.InvSortPlan(ref s.Run, s.All, s.Places);
        if (HomesText != homes) SortSaved?.Invoke();
        return far;
    }

    private void KeepApart()
    {
        foreach (ref RustSortItem it in _sort.All) if (it.Apart != 0) _sort.Apart[it.Oid] = it.Apart;
    }

    /// <summary>The sort is over: say why, unless all is in its place.</summary>
    private void EndSort(long now)
    {
        SortState s = _sort;
        KeepApart();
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
            _ when r.Tier == RustHost.InvTierGaps => "Sorted. The backpack is too full to keep the groups apart, so small items fill the gaps.",
            _ when r.Tier == RustHost.InvTierSize => "The backpack is too full for the order you chose, so it is packed by size.",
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
        _sort.Apart.Clear();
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

    private string SortLabel(string idle) => Sorting ? StopText : Locking ? DoneText : idle;

    /// <summary>How far the sort is, for its plate.</summary>
    private string SortHead()
    {
        ref RustSortRun r = ref _sort.Run;
        if (r.Halted != 0) return SortStops;
        if (r.Phase is not (RustHost.InvSortRuns or RustHost.InvSortMerges)) return SortReads;
        int done = Math.Max(0, r.Far - r.Left), now = (done * 1000 + r.Far) * 4 + r.Phase;
        if (_sortFor != now)
        {
            _sortFor = now;
            string what = r.Phase == RustHost.InvSortMerges ? "Merging stacks" : _sort.HomesOnly ? "Putting back" : "Sorting";
            _sortText = $"{what} {done} of {r.Far}";
        }
        return _sortText;
    }

    /// <summary>Dim what the sort has taken over, or what cannot be locked, and say so on a plate over the worn slots (over the
    /// grid without them), so that the moves below stay in sight.</summary>
    private void EmitTaken(VertexBatch over, GlyphAtlas text, GlyphAtlas small)
    {
        bool sorting = Sorting;
        if (!sorting && !Locking) return;
        const float Dark = 0.6f, Light = 0.3f;
        Dim(over, _equip, Dark);
        if (sorting)
        {
            Dim(over, _grid, Light); Dim(over, _tabs, Dark); Dim(over, _movePage, Dark); Dim(over, _goldButton, Dark);
            Dim(over, _refresh, Dark);
            if (SearchOn) Dim(over, _search, Dark);
            if (Scrolled && _scroll.On) Fill(over, Sx(_scroll.X0), Sy(_scroll.Y0), Sx(_scroll.X0) + BarW, Sy(_scroll.Y1), PanelBg, Dark);
            if (LootShown)
            {
                Fill(over, LootX, Ly(TitleH), LootX + LootW, Y + LootH, PanelBg, Dark);
                if (GroupsOn || TakeAllOn)
                    Fill(over, Lx(GroupsOn ? LootMoveX1 - MoveW : TakeAllX0), Ly(2f), Lx(TakeAllOn ? TakeAllX1 : LootMoveX1), Ly(2f + CloseW), PanelBg, Dark);
            }
        }

        Box at = _equip.On ? _equip : _grid;
        if (!at.On) return;
        ref RustSortRun r = ref _sort.Run;
        string head = sorting ? SortHead() : LockHead;
        string say = !sorting ? LockClick : r.Halted != 0 ? SortLast : SortWaits, how = !sorting ? LockHow : SortHow;
        float s = S, pad = 10f * s, bar = 4f * s;
        float w = Math.Max(UiText.Measure(text, head), Math.Max(UiText.Measure(small, say), UiText.Measure(small, how))) + 2f * pad;
        float h = text.LineHeight + 2f * small.LineHeight + bar + 2.5f * pad;
        float x0 = (Sx(at.X0) + Sx(at.X1) - w) / 2f, y0 = (Sy(at.Y0) + Sy(at.Y1) - h) / 2f, x1 = x0 + w, y1 = y0 + h, y = y0 + pad;
        Fill(over, x0, y0, x1, y1, PanelBg, 0.96f);
        Outline(over, x0, y0, x1, y1, Accent2);
        Centred(over, text, head, x0, x1, ref y, Hi);
        if (sorting && r.Far > 0)
        {
            float done = Math.Clamp((r.Far - r.Left) / (float)r.Far, 0f, 1f), bx0 = x0 + pad, bx1 = x1 - pad, by = y + pad / 4f;
            Fill(over, bx0, by, bx1, by + bar, Track);
            Fill(over, bx0, by, bx0 + (bx1 - bx0) * done, by + bar, Accent2);
        }
        y += bar + pad / 2f;
        Centred(over, small, say, x0, x1, ref y, Tx);
        if (r.Halted == 0) Centred(over, small, how, x0, x1, ref y, Tx2);
    }

    private void Dim(VertexBatch b, in Box at, float alpha)
    {
        if (at.On) Fill(b, Sx(at.X0), Sy(at.Y0), Sx(at.X1), Sy(at.Y1), PanelBg, alpha);
    }

    private static void Centred(VertexBatch b, GlyphAtlas atlas, string line, float x0, float x1, ref float y, ChromeCol col)
    {
        UiText.Draw(b, atlas, line, (x0 + x1 - UiText.Measure(atlas, line)) / 2f, y + atlas.Ascent, col, float.MaxValue);
        y += atlas.LineHeight;
    }

    /// <summary>The locked places in view: a padlock on each, and an outline round one that waits for its item; lit while single
    /// items are being locked.</summary>
    private void EmitHomes(VertexBatch b, float s)
    {
        if (!SortOn) return;
        float c = Cell * s, m = MathF.Max(7f, MathF.Round(9f * s)), t = MathF.Max(1f, MathF.Round(1.5f * s));
        foreach (RustHome h in _sort.Places)
        {
            if (h.Y / InventoryModel.Rows >= PageLimit || !CellRect(h.X, h.Y, out float x, out float y, h.H)) continue;
            if (Locking) Fill(b, x + 1f, y + 1f, x + h.W * c, y + h.H * c, Accent2, 0.18f);
            if (Locking || Model.ItemAt(h.X, h.Y) < 0) Outline(b, x + 1f, y + 1f, x + h.W * c, y + h.H * c, Accent2, 0.45f);
            // The padlock: a plate, the body, and a shackle of three bars.
            float lx = x + 1f + t, ly = y + 1f + t, mid = ly + MathF.Round(m * 0.45f), side = MathF.Round(m * 0.2f);
            Fill(b, lx - t, ly - t, lx + m + t, ly + m + t, PanelBg, 0.85f);
            Fill(b, lx, mid, lx + m, ly + m, Accent2);
            Fill(b, lx + side, ly, lx + m - side, ly + t, Accent2);
            Fill(b, lx + side, ly, lx + side + t, mid, Accent2);
            Fill(b, lx + m - side - t, ly, lx + m - side, mid, Accent2);
        }
    }
}
