using System.Collections.Generic;
using System.Diagnostics;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>The search box's clear button, and the search through an open container's pages. Oracle: hand-written fixtures
/// -- an eight-page container of 5-row pages in a pane 13 rows tall, whose one scroll sits on the last page.</summary>
internal sealed partial class InventoryWindow
{
    private const uint FireScroll = 401, FireScroll2 = 402;
    private const int ScrollRow = 37;

    /// <summary>The bench's window with an eight-page container open: a gem on page 1, which alone has arrived.</summary>
    private static LootModel OpenPagedLoot(Bench b)
    {
        InventoryWindow w = b.W;
        w.NameOf = static oid => oid is FireScroll or FireScroll2 ? "Scroll of Fireball" : "Gem";
        LootModel l = w.Loot;
        l.Reset(LootChest, b.Now);
        l.Pages = 8;
        l.Items[0] = new InvItem { Oid = Gem, X = 0, Y = 0, W = 1, H = 1, BaseId = 30 };
        l.Count = 1;
        l.Arrived(0);
        NextFrame(b);
        return l;
    }

    /// <summary>One frame as the service runs it, long enough for a glide to end within a few.</summary>
    private static void NextFrame(Bench b)
    {
        b.Now += Stopwatch.Frequency / 10;
        b.W.Tick();
        b.W.RefreshSearch();
    }

    private static void SearchClears(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        float y = w.Sy((w._search.Y0 + w._search.Y1) / 2f), clearX = w.Sx(w._search.X1) - 5f * w.S, textX = w.Sx(w._search.X0) + 5f * w.S;

        // Given an empty search box
        // When the player clicks its right end
        // Then that is the box, since there is nothing to clear
        w.MouseButton(true, 1, clearX, y, 0); w.MouseButton(false, 1, clearX, y, 0);
        check.Expect(w.SearchFocused && w.HitTest(clearX, y).Kind == InvHitKind.Search, "an empty search box has no clear button");

        // Given a search being typed
        // When the player clicks the button
        // Then the text and the dimming are gone and typing goes on in the box
        w.Type("belt"); w.RefreshSearch();
        bool dimmed = w._dim.Contains(Sword);
        InvHitKind text = w.HitTest(textX, y).Kind;
        w.MouseButton(true, 1, clearX, y, 0); w.MouseButton(false, 1, clearX, y, 0);
        w.RefreshSearch();
        check.Expect(dimmed && text == InvHitKind.Search && w.Search == "" && w._dim.Count == 0 && w.SearchFocused,
                     $"the clear button empties a search being typed and keeps the box focused (dimmed {dimmed}, over the text {text}, left '{w.Search}', {w._dim.Count} dim, focused {w.SearchFocused})");

        // Given a search left on with Enter
        // When the player clicks the button
        // Then the text is gone and the keyboard stays with the game
        w.Type("belt"); w.Key(KeyReturn);
        bool kept = w.Search == "belt" && !w.SearchFocused;
        w.MouseButton(true, 1, clearX, y, 0); w.MouseButton(false, 1, clearX, y, 0);
        check.Expect(kept && w.Search == "" && !w.SearchFocused, "Enter keeps the search; the clear button then empties it without taking the keyboard");

        // Given a search being typed
        // When the player presses Escape
        // Then the text is cleared and the box left, and the window stays open
        w.Key(KeyF, SdlKeymod.Ctrl); w.Type("belt");
        b.Acts.Clear();
        check.Expect(w.Key(KeyEscape) && w.Search == "" && !w.SearchFocused && w.Open && b.Acts.Count == 0, "Esc clears the search and leaves the box");
    }

    private static void SearchLoadsPages(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        LootModel l = OpenPagedLoot(b);
        NextFrame(b);
        check.Expect(l.Focus < 0, $"with no search, no page out of view is asked for (page {l.Focus})");

        // Given an open container with pages the server has not sent
        // When the player searches
        // Then each is asked for once, one at a time, and at the end the page in view again
        w.Search = "fireball";
        var asked = new List<int>();
        for (int i = 0; i < 20; i++)
        {
            NextFrame(b);
            int want = l.Want(0, 0, b.Now, 0);
            if (want < 0) continue;
            asked.Add(want);
            l.Ask(want, b.Now);
            NextFrame(b);
            int early = l.Want(0, 0, b.Now, 0);
            if (early >= 0) asked.Add(-early);
            l.Arrived(want);
        }
        check.Expect(string.Join(" ", asked) == "1 2 3 4 5 6 7 0", $"a search asks for each unsent page once, one at a time, then the page in view (asked {string.Join(" ", asked)})");

        // Given a search that has begun to load pages
        // When the player clears it
        // Then no further page is asked for
        l.Reset(LootChest, b.Now); l.Pages = 8; l.Arrived(0);
        NextFrame(b);
        int first = l.Want(0, 0, b.Now, 0);
        l.Ask(first, b.Now);
        w.Search = "";
        l.Arrived(first);
        NextFrame(b);
        int after = l.Want(0, 0, b.Now, 0);
        check.Expect(first == 1 && after == 0, $"a cleared search stops loading and returns to the page in view (asked {first}, then {after})");
    }

    private static void SearchFindsMatch(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        LootModel l = OpenPagedLoot(b);
        bool InView() => ScrollRow >= w._lootTop && ScrollRow + 1 <= w._lootTop + w.LootViewRows;
        void Settle() { for (int i = 0; i < 30; i++) NextFrame(b); }

        // Given a search whose match is on a page still to come
        // When that page arrives
        // Then the pane scrolls to the match, which alone is not dimmed
        w.Search = "fireball";
        Settle();
        float before = w._lootTop;
        l.Items[1] = new InvItem { Oid = FireScroll, X = 2, Y = ScrollRow, W = 1, H = 1, BaseId = 75 };
        l.Count = 2; l.Epoch++;
        Settle();
        check.Expect(before == 0f && InView() && w._dim.Contains(Gem) && !w._dim.Contains(FireScroll),
                     $"the container scrolls to a match once its page arrives (top {before} before, {w._lootTop} after)");

        // Given the match was shown
        // When the player scrolls away and the container changes
        // Then the pane stays where the player put it
        w.MouseMove(w.LootX + 20f * w.S, w.Y + 60f * w.S);
        for (int i = 0; i < 20; i++) w.MouseWheel(1);
        Settle();
        l.Items[2] = new InvItem { Oid = FireScroll2, X = 3, Y = ScrollRow, W = 1, H = 1, BaseId = 75 };
        l.Count = 3; l.Epoch++;
        Settle();
        check.Expect(w._lootTop == 0f, $"after the player scrolls, a change in the container moves nothing (top {w._lootTop})");

        // Given a match in view
        // When the search text changes
        // Then the pane does not move
        w.Search = "gem";
        Settle();
        float gem = w._lootTop;
        w.Search = "scroll of";
        Settle();
        check.Expect(gem == 0f && InView(), $"a match in view moves nothing, a new search scrolls again (top {gem}, then {w._lootTop})");
    }
}
