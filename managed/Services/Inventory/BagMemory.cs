using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>What each bag of the backpack held when it was last open. The server shows a bag's contents only while it is open
/// and puts an item sent to a taken cell into another one, so a group goes into a closed bag, or comes out of one, only when
/// this knows the bag.</summary>
internal sealed class BagMemory
{
    /// <summary>Bags remembered at most; past it every one is forgotten.</summary>
    private const int MaxBags = 64;

    private sealed class Bag
    {
        public readonly RustInvRect[] Rects = new RustInvRect[LootModel.Cols * LootModel.Rows];
        public int Count;
    }

    private readonly Dictionary<uint, Bag> _bags = new();
    private uint _lastOid = InventoryModel.Invalid;
    private int _lastEpoch = -1;

    /// <summary>A new module session: object ids mean other things.</summary>
    public void Clear() { _bags.Clear(); _lastOid = InventoryModel.Invalid; }

    /// <summary>Forget one bag: something went into it at a place the server chose.</summary>
    public void Forget(uint oid) { _bags.Remove(oid); _lastOid = InventoryModel.Invalid; }

    public bool Knows(uint oid) => _bags.ContainsKey(oid);

    /// <summary>The items of bag <paramref name="oid"/>, empty when it is not known.</summary>
    public ReadOnlySpan<RustInvRect> Of(uint oid) => _bags.TryGetValue(oid, out Bag? b) ? b.Rects.AsSpan(0, b.Count) : default;

    /// <summary>Remember the open bag's items once the server has sent them; a frame without a change costs a compare.</summary>
    public void Note(LootModel loot)
    {
        if (!loot.Open || !loot.IsItem || loot.Blank(0) || loot.Oid == _lastOid && loot.Epoch == _lastEpoch) return;
        _lastOid = loot.Oid; _lastEpoch = loot.Epoch;
        if (!_bags.TryGetValue(loot.Oid, out Bag? b))
        {
            if (_bags.Count >= MaxBags) _bags.Clear();
            _bags[loot.Oid] = b = new Bag();
        }
        ReadOnlySpan<RustInvRect> rects = loot.FillRects();
        b.Count = Math.Min(rects.Length, b.Rects.Length);
        rects[..b.Count].CopyTo(b.Rects);
    }

    /// <summary>An item went into the closed bag <paramref name="oid"/>, at a cell of it.</summary>
    public void Add(uint oid, in RustGroupItem it, int x, int y)
    {
        if (_bags.TryGetValue(oid, out Bag? b) && b.Count < b.Rects.Length)
            b.Rects[b.Count++] = new RustInvRect { Oid = it.Oid, X = x, Y = y, W = it.W, H = it.H };
    }

    /// <summary>An item left the closed bag <paramref name="oid"/>.</summary>
    public void Remove(uint oid, uint item)
    {
        if (!_bags.TryGetValue(oid, out Bag? b)) return;
        for (int i = 0; i < b.Count; i++)
            if (b.Rects[i].Oid == item) { b.Rects[i] = b.Rects[--b.Count]; return; }
    }
}
