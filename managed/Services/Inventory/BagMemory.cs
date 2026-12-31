using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>What each bag of the backpack held when it was last open. The server shows a bag's contents only while it is open
/// and puts an item sent to a taken cell into another one, so a group goes into a closed bag, or comes out of one, only when
/// this knows the bag. What is not certain is forgotten: the bag then has to be opened again.</summary>
internal sealed class BagMemory
{
    /// <summary>Bags remembered at most; past it every one is forgotten.</summary>
    private const int MaxBags = 64;

    private sealed class Bag
    {
        public readonly RustInvRect[] Rects = new RustInvRect[LootModel.Cols * LootModel.Rows];
        /// <summary>Each item's base item when it stacks, else -1.</summary>
        public readonly int[] Stacks = new int[LootModel.Cols * LootModel.Rows];
        public int Count;
        /// <summary>The backpack page the bag was last seen on.</summary>
        public int Page = -1;
    }

    private readonly Dictionary<uint, Bag> _bags = new();
    private uint _lastOid = InventoryModel.Invalid;
    private int _lastEpoch = -1, _packEpoch = -1;
    private long _noteFrom;

    /// <summary>A new module session: object ids mean other things.</summary>
    public void Clear() { _bags.Clear(); _lastOid = InventoryModel.Invalid; }

    /// <summary>Forget one bag. An open one is read again no sooner than <paramref name="until"/>, once what the server makes
    /// of the action that changed it shows.</summary>
    public void Forget(uint oid, long until = 0)
    {
        _bags.Remove(oid);
        _lastOid = InventoryModel.Invalid;
        _noteFrom = Math.Max(_noteFrom, until);
    }

    /// <summary>Forget the bags that are no longer in the backpack: someone else may change them. One is gone when the page it
    /// was last seen on is known and it is on none. Costs a compare unless the backpack changed.</summary>
    public void Prune(ItemGrid pack)
    {
        if (_bags.Count == 0 || pack.Epoch == _packEpoch) return;
        _packEpoch = pack.Epoch;
        foreach ((uint oid, Bag b) in _bags)
        {
            int i = pack.Find(oid);
            if (i >= 0) b.Page = pack.Items[i].Y / pack.GridRows;
            else if (b.Page >= 0 && !pack.Blank(b.Page)) _bags.Remove(oid);
        }
    }

    public bool Knows(uint oid) => _bags.ContainsKey(oid);

    /// <summary>The items of bag <paramref name="oid"/>, empty when it is not known.</summary>
    public ReadOnlySpan<RustInvRect> Of(uint oid) => _bags.TryGetValue(oid, out Bag? b) ? b.Rects.AsSpan(0, b.Count) : default;

    /// <summary>Item <paramref name="i"/> of <see cref="Of"/>: its base item when it stacks, else -1.</summary>
    public int StackOf(uint oid, int i) => _bags[oid].Stacks[i];

    /// <summary>Remember the open bag's items once the server has sent them; a frame without a change costs a compare.</summary>
    public void Note(LootModel loot, long now)
    {
        if (!loot.Open || !loot.IsItem || now < _noteFrom || loot.Blank(0) || loot.Oid == _lastOid && loot.Epoch == _lastEpoch) return;
        _lastOid = loot.Oid; _lastEpoch = loot.Epoch;
        if (!_bags.TryGetValue(loot.Oid, out Bag? b))
        {
            if (_bags.Count >= MaxBags) _bags.Clear();
            _bags[loot.Oid] = b = new Bag();
            _packEpoch = -1;
        }
        ReadOnlySpan<RustInvRect> rects = loot.FillRects();
        b.Count = Math.Min(rects.Length, b.Rects.Length);
        rects[..b.Count].CopyTo(b.Rects);
        for (int i = 0; i < b.Count; i++) b.Stacks[i] = StackOf(loot.Items[i]);
    }

    public static int StackOf(in InvItem it) => it.Stackable ? it.BaseId : -1;

    /// <summary>An item went into the closed bag <paramref name="oid"/>, at a cell of it. False when the server may have
    /// joined it to a stack there instead (<paramref name="stack"/>: its base item when it stacks, else -1).</summary>
    public bool Add(uint oid, in RustGroupItem it, int stack, int x, int y)
    {
        if (!_bags.TryGetValue(oid, out Bag? b) || b.Count >= b.Rects.Length) return true;
        bool alone = stack < 0 || Array.IndexOf(b.Stacks, stack, 0, b.Count) < 0;
        b.Stacks[b.Count] = stack;
        b.Rects[b.Count++] = new RustInvRect { Oid = it.Oid, X = x, Y = y, W = it.W, H = it.H };
        return alone;
    }

    /// <summary>An item left the closed bag <paramref name="oid"/>.</summary>
    public void Remove(uint oid, uint item)
    {
        if (!_bags.TryGetValue(oid, out Bag? b)) return;
        for (int i = 0; i < b.Count; i++)
            if (b.Rects[i].Oid == item) { b.Rects[i] = b.Rects[--b.Count]; b.Stacks[i] = b.Stacks[b.Count]; return; }
    }
}
