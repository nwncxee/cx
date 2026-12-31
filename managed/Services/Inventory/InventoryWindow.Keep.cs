using System;
using System.Diagnostics;
using CX.Framework;
using CX.Services.Radial;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- locked items: which one belongs in an empty place, its way back there once it is gained again, and no sale of one ----

    /// <summary>What an item's icon is drawn from, its base item and a number for its properties; false when it is gone.</summary>
    internal delegate bool LooksReader(uint oid, ref RustGhost look, out uint baseItem, out ulong props);

    private sealed class KeepState
    {
        public readonly RustKeep Core = new();
        public readonly RustInvRect[] Rects = new RustInvRect[InventoryModel.MaxItems];
        public readonly uint[] Worn = new uint[InventoryModel.Slots.Length];
        public readonly byte[] Here = new byte[RustHost.InvSortMax];
        /// <summary>When each page last came to be up to date, 0 while it is not. In the frame it does, the items the server did not
        /// send again are still in the model.</summary>
        public readonly long[] FreshAt = new long[InventoryModel.Pages];
        /// <summary>The pages, a bit each, whose items were all seen since the login: one that is new there was gained.</summary>
        public int Met;
        public long NextLook;
        public int Turn;
        public bool Unsaved;
        public string Tip = "";
        public ulong TipFor;
    }

    /// <summary>How long a page has to be there before what is new on it counts as gained, how often the items in their places
    /// are looked at, and how long after a split or a buy into a chosen cell what is new counts as the player's own doing.</summary>
    private const float KeepMetSec = 1.5f, KeepLookSec = 0.25f, KeepQuietSec = 5f;
    /// <summary>The most items looked at in one frame: each is a few engine calls.</summary>
    private const int KeepLooksPerFrame = 8;
    private const float GhostAlpha = 0.35f;
    internal const string UnlockHow = "To unlock it, press Sort in the inventory, pick Lock or unlock single items and click its place.";

    private readonly KeepState _keep = new();

    /// <summary>A gained item goes back to its place: <c>inventory.sortreturn</c> on, and the server lets items be moved.</summary>
    public bool ReturnOn { get; private set; }
    /// <summary>An item is on its way back to its place.</summary>
    public bool Returning => RustHost.InvKeepMoving(_keep.Core) != 0;
    /// <summary>A trade or a sale is under way.</summary>
    public Func<bool> Trading = static () => false;
    /// <summary>How an item looks; the self-check sets its own.</summary>
    public LooksReader LooksOf = static (uint oid, ref RustGhost look, out uint baseItem, out ulong props) =>
    {
        RadialIcons.Describe(oid, ref look);
        return RustHost.InvItemFacts(oid, out baseItem, out props);
    };
    /// <summary>What the places remember changed: the service saves <see cref="GhostsText"/>.</summary>
    public Action? GhostsSaved;

    public string GhostsText => RustHost.InvKeepText(_keep.Core);

    /// <summary>Take what this character saved, after <see cref="LoadSort"/>.</summary>
    public void LoadGhosts(string text)
    {
        ForgetGains();
        RustHost.InvKeepRead(_keep.Core, text);
        RustHost.InvKeepAlign(_keep.Core, _sort.Places);
    }

    /// <summary>An item's name as the player reads it, in the font's characters.</summary>
    internal string ShownName(uint oid) => Nameplate.PlateLayout.StripColours(ColorTokens.DecodeEngineText(NameOf?.Invoke(oid) ?? ""), out _);

    // ---- sales ----

    /// <summary>Whether <paramref name="oid"/> is an item the player locked, wherever it is now. A place whose own item is not with
    /// the player, or not met since the login, speaks for every item of its type and name: a new login gives all items new ids.
    /// Cold.</summary>
    internal bool KeepsItem(uint oid)
    {
        ReadOnlySpan<RustHome> homes = _sort.Places;
        if (homes.Length == 0 || oid == InventoryModel.Invalid) return false;
        for (int i = 0; i < homes.Length; i++)
            _keep.Here[i] = homes[i].Oid != 0 && (Model.Find(homes[i].Oid) >= 0 || Model.SlotOf(homes[i].Oid) >= 0) ? (byte)1 : (byte)0;
        RustGhost look = default;
        if (!LooksOf(oid, ref look, out uint baseItem, out _)) return false;
        return RustHost.InvKept(homes, _keep.Here.AsSpan(0, homes.Length), oid, baseItem, NameHash(PlainName(oid)));
    }

    /// <summary>What a place knows the name of its item by (<see cref="RustHome.NameHash"/>).</summary>
    private static uint NameHash(string name)
    {
        var item = new RustSortItem();
        RustHost.InvSortName(ref item, name);
        return item.NameHash;
    }

    // ---- gained items ----

    /// <summary>A new login, or nothing to bring back: no item is known.</summary>
    private void ForgetGains()
    {
        if (_keep.Met == 0 && !Returning && _keep.FreshAt.AsSpan().IndexOfAnyExcept(0) < 0) return;
        RustHost.InvKeepForget(_keep.Core);
        _keep.Met = 0;
        Array.Clear(_keep.FreshAt);
    }

    /// <summary>The server told the player of an item gained, by its name: where it went shows only on the page it streams, so
    /// a place that waits for one of that name has the others read, now or when the window opens.</summary>
    internal void ItemGained(string name)
    {
        if (_sort.HomeCount == 0 || !InventoryKnobs.SortReturn.V) return;
        RustHost.InvKeepAlign(_keep.Core, _sort.Places);
        RustHost.InvKeepAnnounce(_keep.Core, NameHash(Nameplate.PlateLayout.StripColours(name, out _)), KeepMs(Clock()));
    }

    /// <summary>A request puts an item into a cell of the player's choice, or makes a new one of their own: neither is gained.</summary>
    private void NoteNamed(in InvAction a)
    {
        bool splits = a.Kind == InvActKind.Split, buys = a.Kind == InvActKind.Buy;
        if (!splits && (a.X == AutoCell || !buys && a.Kind is not (InvActKind.Move or InvActKind.Unequip or InvActKind.Take or InvActKind.Reclaim))) return;
        RustHost.InvKeepNamed(_keep.Core, a.Oid, KeepMs(Clock()), splits || buys ? (long)(KeepQuietSec * 1000f) : 0);
    }

    /// <summary>The place that waits for the worn or loose item <paramref name="oid"/>, when it is free: a quick move goes there at
    /// once.</summary>
    private bool WaitingCell(uint oid, out int x, out int y)
    {
        x = y = -1;
        if (!ReturnOn) return false;
        foreach (RustHome h in _sort.Places)
            if (h.Oid == oid && !Model.Blank(h.Y / InventoryModel.Rows) && Model.Fits(h.X, h.Y, h.W, h.H, oid, PageLimit)) { x = h.X; y = h.Y; return true; }
        return false;
    }

    private static long KeepMs(long now) => (long)(now * 1000.0 / Stopwatch.Frequency);

    private ReadOnlySpan<uint> WornIds()
    {
        int n = 0;
        foreach (ref readonly InvItem it in Model.Equipped.AsSpan()) if (it.Oid != InventoryModel.Invalid) _keep.Worn[n++] = it.Oid;
        return _keep.Worn.AsSpan(0, n);
    }

    /// <summary>Per frame: learn how the items in their places look, tell which items were gained, and send at most one of them
    /// back. While the window is closed only the one in flight is seen through.</summary>
    private void KeepTick(long now)
    {
        KeepState k = _keep;
        if (!Open) { if (Returning) KeepStep(now, busy: true); return; }
        if (!SortOn || _sort.HomeCount == 0 && !Returning) { ForgetGains(); return; }
        if (RustHost.InvKeepAlign(k.Core, _sort.Places)) k.Unsaved = true;
        LookAtPlaces(now);
        if (!ReturnOn && !Returning) { ForgetGains(); return; }
        ReadOnlySpan<RustInvRect> items = Model.FillRects();
        for (int i = 0; i < items.Length; i++) k.Rects[i] = items[i] with { Y = Model.Items[i].Ghost ? -1 : items[i].Y };
        RustHost.InvKeepNote(k.Core, k.Rects.AsSpan(0, items.Length), (byte)k.Met, KeepMs(now));
        for (int p = 0; p < k.FreshAt.Length; p++)
        {
            if (!Model.Fresh[p] || Model.Awaiting == p) k.FreshAt[p] = 0;
            else if (k.FreshAt[p] == 0) k.FreshAt[p] = now;
            else if (now - k.FreshAt[p] >= (long)(KeepMetSec * Stopwatch.Frequency)) k.Met |= 1 << p;
        }
        KeepStep(now, busy: Sorting || GroupsMoving || TakingHere || Carrying || _band || Locking || _pendingCount > 0 || Targeting() || EngineDragging() || Trading());
    }

    private void KeepStep(long now, bool busy)
    {
        int known = 0, fresh = 0;
        for (int p = 0; p < PageLimit; p++)
        {
            if (!Model.Blank(p)) known |= 1 << p;
            if (_keep.FreshAt[p] != 0 && _keep.FreshAt[p] != now) fresh |= 1 << p;
        }
        var view = new RustKeepView
        {
            NowMs = KeepMs(now), PaceMs = MovePace(), Pages = PageLimit, Known = (byte)known, Fresh = (byte)fresh, Busy = busy ? (byte)1 : (byte)0, Answer = MoveAnswer(),
            Streamed = Model.Awaiting < 0 && Model.Selected >= 0 && Model.Fresh[Model.Selected] ? Model.Selected : -1,
        };
        for (int asked = 0; asked < KeepLooksPerFrame; asked++)
        {
            byte act = RustHost.InvKeepStep(_keep.Core, _sort.Places, Model.FillRects(), WornIds(), view, out uint oid, out int x, out int y);
            switch (act)
            {
                case RustHost.InvKeepAskPrint:
                    RustGhost look = Looks(oid, out uint baseItem, out ulong props);
                    RustHost.InvKeepPrint(_keep.Core, oid, look, baseItem, props);
                    continue;
                case RustHost.InvStepSend: Send(InvActKind.Move, oid, x, y, 0); break;
                case RustHost.InvStepPage: if (Model.Awaiting < 0) { if (Model.Selected == y) Model.Again(y); else Model.Touch(y); } break;
                case RustHost.InvKeepPaused: Refuse($"{ShownName(oid)} keeps coming and going, so it is left where it is for a few minutes."); break;
                case RustHost.InvStepDone: Model.Stale(now); break;
            }
            return;
        }
    }

    private RustGhost Looks(uint oid, out uint baseItem, out ulong props)
    {
        RustGhost look = default;
        LooksOf(oid, ref look, out baseItem, out props);
        look.NameText = ShownName(oid);
        return look;
    }

    /// <summary>A few times a second: have the places not seen with their item yet remember it, and one other look again, since an
    /// item may be identified, renamed or dyed in its place.</summary>
    private void LookAtPlaces(long now)
    {
        KeepState k = _keep;
        if (now < k.NextLook || _sort.HomeCount == 0) return;
        k.NextLook = now + (long)(KeepLookSec * Stopwatch.Frequency);
        k.Turn = (k.Turn + 1) % _sort.HomeCount;
        int looked = 0;
        for (int i = 0; i < _sort.HomeCount && looked < KeepLooksPerFrame; i++)
        {
            RustHome h = _sort.Homes[i];
            if (h.Oid == 0 || i != k.Turn && GhostAt(i).Print != 0) continue;
            int at = Model.Find(h.Oid);
            if (at < 0 || Model.Items[at] is not { Ghost: false } it || (it.X, it.Y) != (h.X, h.Y)) continue;
            looked++;
            RustGhost look = Looks(h.Oid, out uint baseItem, out ulong props);
            k.Unsaved |= RustHost.InvKeepSee(k.Core, i, look, baseItem, props);
        }
        if (!k.Unsaved || looked == KeepLooksPerFrame) return;
        k.Unsaved = false;
        GhostsSaved?.Invoke();
    }

    /// <summary>What place <paramref name="index"/> remembers, empty for one that remembers nothing.</summary>
    internal unsafe RustGhost GhostAt(int index)
    {
        RustGhost* g = RustHost.InvKeepGhost(_keep.Core, index);
        return g == null ? default : *g;
    }

    // ---- what is drawn ----

    /// <summary>Whether place <paramref name="h"/> is on a page in reach and nothing stands in it.</summary>
    private bool Waits(in RustHome h)
    {
        if (h.Y / InventoryModel.Rows >= PageLimit || Model.Blank(h.Y / InventoryModel.Rows)) return false;
        for (int i = 0; i < Model.Count; i++)
        {
            ref InvItem it = ref Model.Items[i];
            if (it.X < h.X + h.W && h.X < it.X + it.W && it.Y < h.Y + h.H && h.Y < it.Y + it.H) return false;
        }
        return true;
    }

    /// <summary>The empty places in view that know their item, each with its index for <see cref="GhostAt"/> as the id; returns how
    /// many.</summary>
    internal int EmitGhosts(Span<InvIcon> icons)
    {
        if (!SortOn || !_grid.On) return 0;
        int n = 0;
        float c = Cell * S;
        for (int i = 0; i < _sort.HomeCount && n < icons.Length; i++)
        {
            ref RustHome h = ref _sort.Homes[i];
            if (!CellRect(h.X, h.Y, out float x, out float y, h.H) || !Waits(h) || GhostAt(i).Print == 0) continue;
            icons[n++] = new InvIcon((uint)i, x, y, h.W * c, h.H * c, GhostAlpha, h.W, h.H, ClipGrid);
        }
        return n;
    }

    /// <summary>What an empty place under the pointer says, null for none.</summary>
    private string? PlaceTip(InvHit hit)
    {
        if (!SortOn || hit.Kind != InvHitKind.Cell) return null;
        for (int i = 0; i < _sort.HomeCount; i++)
        {
            ref RustHome h = ref _sort.Homes[i];
            if (hit.X < h.X || hit.X >= h.X + h.W || hit.Y < h.Y || hit.Y >= h.Y + h.H || !Waits(h)) continue;
            RustGhost g = GhostAt(i);
            if (g.Print == 0) return null;
            ulong of = g.Print ^ (ulong)(h.Y * InventoryModel.Cols + h.X + 1);
            if (_keep.TipFor != of) (_keep.TipFor, _keep.Tip) = (of, $"{g.NameText}\nThis place is locked for it. {UnlockHow}");
            return _keep.Tip;
        }
        return null;
    }
}
