using System;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- the search box: its clear button, and a search through every page of an open container ----

    /// <summary>The loot view still has to show the search's first match. Set when the text changes or a container opens
    /// under it, cleared once a match is in view or the player scrolls the pane.</summary>
    private bool _lootSeek;
    /// <summary>The container opening (<see cref="LootModel.OpenedAt"/>) the last search ran over.</summary>
    private long _searchedOpening;
    /// <summary>The search asked for container pages, so the server streams the last of them rather than one in view.</summary>
    private bool _searchPaged;

    /// <summary>The clear button's left edge (design px): a square at the right end of the search box.</summary>
    private float SearchClearX0 => _search.X1 - (_search.Y1 - _search.Y0);

    /// <summary>Is (<paramref name="px"/>, <paramref name="py"/>) on the clear button? It shows only while there is text.</summary>
    private bool OnSearchClear(float px, float py) => SearchOn && Search.Length > 0 && In(_search, px, py) && px >= Sx(SearchClearX0);

    /// <summary>A press on the clear button: the text goes, and a box being typed in stays focused.</summary>
    private void PressSearchClear()
    {
        UiSound.PlayButton();
        Search = "";
    }

    /// <summary>Per frame while a search is on: ask for the open container's pages the server has not sent yet, one at a time,
    /// since an item on an unsent page cannot match. Afterwards the pages in view are asked for again, so the server streams
    /// what the player is looking at.</summary>
    private void SearchPagesTick()
    {
        if (!LootShown || Loot.Awaiting >= 0 || Loot.Focus >= 0) return;
        if (Search.Length > 0)
            for (int p = 0; p < Loot.Pages; p++)
                if (Loot.Blank(p)) { Loot.Touch(p); _searchPaged = true; return; }
        if (!_searchPaged) return;
        _searchPaged = false;
        Loot.Stale();
    }

    /// <summary>Scroll the loot pane to the search's first match in reading order, unless a match is in view already. With no
    /// match yet it stays due, for the pages still to come.</summary>
    private void SeekLootMatch()
    {
        if (!_lootSeek || !LootShown || Dragging) return;
        int best = -1;
        for (int i = 0; i < Loot.Count; i++)
        {
            ref InvItem it = ref Loot.Items[i];
            if (_dim.Contains(it.Oid)) continue;
            if (it.Y >= _lootTarget && it.Y + it.H <= _lootTarget + LootViewRows) { _lootSeek = false; return; }
            if (best < 0 || it.Y < Loot.Items[best].Y || it.Y == Loot.Items[best].Y && it.X < Loot.Items[best].X) best = i;
        }
        if (best < 0) return;
        _lootSeek = false;
        _lootTarget = Math.Clamp(Loot.Items[best].Y - (LootViewRows - Loot.Items[best].H) / 2, 0f, LootMaxTop);
    }
}
