using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    /// <summary>The bench's base items by kind: helmet and belt armor, sword and dagger weapons, the potion, and the rest.</summary>
    private static void SortKinds(ReadOnlySpan<uint> bases, Span<byte> kinds)
    {
        for (int i = 0; i < bases.Length; i++) kinds[i] = bases[i] switch { 17 or 21 => 0, 1 or 22 => 1, 49 => 2, _ => 4 };
    }

    /// <summary>Where the backpack's items are, by id.</summary>
    private static string SortCells(InventoryWindow w)
        => string.Join(" ", w.Model.Items.Take(w.Model.Count).OrderBy(i => i.Oid).Select(i => $"{i.Oid}@{i.X},{i.Y}"));

    private static void SortClick(Bench b)
        => GroupClick(b, (b.W._sortButton.X0 + b.W._sortButton.X1) / 2f, (b.W._sortButton.Y0 + b.W._sortButton.Y1) / 2f);

    /// <summary>Press the button and pick the menu's row <paramref name="tag"/>.</summary>
    private static void SortPick(Bench b, int tag) { SortClick(b); b.W.PickSort(tag); }

    /// <summary>A page is put in order one move at a time, its items lock to their places and come back to them, and a page set
    /// to one kind collects it. Oracle: the cells worked out by hand below, tall before short, then wide, then by kind.</summary>
    private static void SortPages(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        w.KindsOf = SortKinds;
        int saved = 0;
        w.SortSaved = () => saved++;

        // Given a page with a sword, helmet, potion, bag, dagger and belt left where they were dropped
        // When the player presses Sort and picks Sort this page
        // Then they stand packed from the top left; the belt steps aside once for the potion, and moves are half a second apart
        SortPick(b, TagPage);
        bool menu = b.Acts.Any(a => a.Kind == InvActKind.SortMenu);
        server.Run(6f);
        long gap = long.MaxValue;
        for (int i = 1; i < server.Sent.Count; i++) gap = Math.Min(gap, server.Sent[i].At - server.Sent[i - 1].At);
        check.Expect(menu && server.Moves() == "Move:69@1,0>0 Move:6d@8,0>0 Move:6a@7,0>0 Move:6b@3,0>0 Move:6c@5,0>0 Move:6d@6,0>0" && server.Strays == 0,
                     $"the page is packed, one item put aside for another (menu {menu}; {server.Moves()})");
        check.Expect(gap >= Stopwatch.Frequency / 2 && !w.Sorting && server.Said() == "" && w._sortButton.Label == SortText,
                     $"one move at a time, and nothing is said when all is in place (closest {gap / (double)Stopwatch.Frequency:0.00} s; '{server.Said()}')");

        // Given the page in order
        // When the player sorts it again
        // Then nothing is sent, and they are told
        server.Clear();
        SortPick(b, TagPage);
        server.Run(1f);
        check.Expect(server.Sent.Count == 0 && server.Said() == "Already sorted.", $"a sorted page sends nothing ({server.Moves()}; '{server.Said()}')");

        // Given the menu opened on page I
        // When the view turns to page II before a row is picked
        // Then the row is still about page I
        SortClick(b);
        w.SetPage(1);
        w.PickSort(TagLeave);
        string one = w.RolesText;
        w.PickSort(TagAnything);
        w.SetPage(0);
        check.Expect(one == "128.0.0.0.0.0" && w.RolesText == "0.0.0.0.0.0", $"a row is about the page the menu was opened for ({one}, {w.RolesText})");
        saved = 0;

        // Given the page's six items locked in their places, then the sword put on page II and a gem dropped in its place
        // When the player picks Put locked items back
        // Then the gem makes room on its own page and the sword returns; nothing else moves
        SortPick(b, TagLock);
        int locked = w._sort.HomeCount;
        ref InvItem sword = ref w.Model.Items[w.Model.Find(Sword)];
        (sword.X, sword.Y) = (4, 8);
        w.Model.Items[w.Model.Count++] = new InvItem { Oid = Gem, X = 0, Y = 1, W = 1, H = 1 };
        w.Model.Epoch++;
        server.Clear();
        SortPick(b, TagBack);
        server.Run(4f);
        check.Expect(locked == 6 && saved == 1 && server.Moves() == "Move:c9@8,0>0 Move:65@0,0>0" && server.Said() == "",
                     $"a locked item gets its place back (locked {locked}, saved {saved}; {server.Moves()}; '{server.Said()}')");

        // Given those places unlocked and page II set to weapons
        // When the player sorts all pages
        // Then the sword and dagger are on page II and the rest is packed on page I
        SortPick(b, TagUnlockAll);
        w.SetPage(1);
        SortPick(b, TagKind + 1);
        server.Clear();
        SortPick(b, TagAll);
        server.Run(12f);
        check.Expect(w._sort.HomeCount == 0 && w.RolesText == "0.2.0.0.0.0" && server.Strays == 0 && server.Said() == ""
                     && SortCells(w) == "101@0,6 105@0,0 106@5,0 107@2,0 108@1,6 109@4,0 201@6,0",
                     $"a page collects the kind it is for (roles {w.RolesText}; {SortCells(w)}; '{server.Said()}')");
    }

    /// <summary>However a sort is cut short, it stops sending at once and says so. Oracle: the moves the server was sent.</summary>
    private static void SortEnds(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        GroupServer server = null!;
        w.KindsOf = SortKinds;
        void Anew() { b.Build(); b.Acts.Clear(); server = new GroupServer(b); }

        // Given a sort with its first move sent
        // When the player presses the button again, or Escape
        // Then no further move is sent, the window stays open, and the menu does not open
        foreach (bool key in new[] { false, true })
        {
            Anew();
            SortPick(b, TagPage);
            server.Run(0.2f);
            string label = w.SortLabel(SortText);
            bool busy = w.Sorting && label == "1 / 5";
            b.Acts.Clear();
            if (key) w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
            else SortClick(b);
            bool menu = b.Acts.Any(a => a.Kind == InvActKind.SortMenu);
            server.Run(3f);
            check.Expect(busy && !w.Sorting && w.Open && !menu && server.Sent.Count == 1 && server.Said() == "Sorting stopped. What has moved stays where it is.",
                         $"{(key ? "Escape" : "the button")} stops a sort (busy {busy} '{label}', menu {menu}, {server.Sent.Count} sent; '{server.Said()}')");
        }

        // Given a server that never answers
        // When the player sorts
        // Then one move is sent, and twenty seconds later the sort gives up
        Anew();
        server.Deaf = true;
        SortPick(b, TagPage);
        server.Run(19f);
        bool waits = w.Sorting;
        server.Run(3f);
        check.Expect(waits && !w.Sorting && server.Sent.Count == 1 && server.Said() == "Sorting stopped: the server does not answer.",
                     $"a silent server gets one move (waits {waits}, {server.Sent.Count} sent; '{server.Said()}')");

        // Given a server that refuses to move the helmet
        // When the player sorts
        // Then the helmet is tried once and stays, and the player is told, of the bag too: its place is half under the helmet
        Anew();
        server.Refuses.Add(Helm);
        SortPick(b, TagPage);
        server.Run(8f);
        check.Expect(server.Sent.Count(s => s.A.Oid == Helm) == 1 && !w.Sorting && server.Said() == "Sorted as far as possible: the server refused to move 1. Others not in place: 1.",
                     $"a refused item is left where it is ({server.Moves()}; '{server.Said()}')");

        // Given a belt put aside during a sort, which then drops out of view
        // When it turns up on page III after the pages were read again without it
        // Then it is still brought to its place
        Anew();
        SortPick(b, TagPage);
        for (int i = 0; i < 100 && !SortCells(w).Contains($"{Belt}@8,0"); i++) server.Run(0.05f);
        InvItem belt = w.Info(Belt);
        int slot = w.Model.Find(Belt);
        w.Model.Items[slot] = w.Model.Items[--w.Model.Count];
        w.Model.Epoch++;
        bool gone = false;
        for (int i = 0; i < 400 && w.Sorting && !(gone && w._sort.Run.Phase == RustHost.InvSortRuns); i++) { gone |= w._sort.Run.Phase == 1; server.Run(0.05f); }
        bool looks = w.Sorting;
        w.Model.Items[w.Model.Count++] = belt with { X = 8, Y = 12 };
        w.Model.Epoch++;
        server.Run(6f);
        check.Expect(gone && looks && !w.Sorting && SortCells(w).Contains($"{Belt}@6,0") && server.Said() == "",
                     $"an item put aside is looked for (read again {gone}, still sorting {looks}; {SortCells(w)}; '{server.Said()}')");

        // Given a server that denies moving items inside the backpack
        // When the player sorts
        // Then nothing is asked of it, and the player is told
        Anew();
        ServerPolicy.Apply("inventory.move.route=deny");
        SortPick(b, TagPage);
        server.Run(1f);
        ServerPolicy.Clear();
        check.Expect(!w.Sorting && server.Sent.Count == 0 && server.Said() == PolicyDenied, $"a denied move denies the sort ('{server.Said()}')");

        // Given a page of a chest on its way into the backpack
        // When the player sorts, or during a sort takes a page
        // Then the second is refused until the first is over
        Anew();
        GroupChest(b);
        GroupClick(b, w.W + LootMoveAt, 12f);
        w.SetPage(2);
        server.Run(0.5f);
        GroupClick(b, b.Cx(3), b.Cy(2));
        SortPick(b, TagPage);
        bool refused = !w.Sorting && server.Said() == ItemsOnTheWay;
        w.StopGroups();
        server.Run(2f);
        w.SetPage(0);
        server.Run(0.5f);
        SortPick(b, TagPage);
        server.Run(0.2f);
        server.Clear();
        GroupClick(b, w.W + LootMoveAt, 12f);
        GroupClick(b, b.Cx(3), b.Cy(2));
        check.Expect(refused && w.Sorting && !w.GroupsMoving && server.Said().Contains(ItemsOnTheWay),
                     $"a sort and a group's moves take turns (refused {refused}, sorting {w.Sorting}; '{server.Said()}')");
        w.CancelHold();
        w.StopSort();
        server.Run(1f);

        // Given a sort under way
        // When the window closes with a move in flight
        // Then that one is seen through while it is closed, and no other is sent
        Anew();
        SortPick(b, TagPage);
        server.Run(0.1f);
        w.Hide();
        bool waits2 = w.Sorting;
        server.Run(2f);
        check.Expect(waits2 && !w.Sorting && server.Sent.Count == 1 && SortCells(w).Contains("105@1,0"), $"closing the window ends the sort (waits {waits2}; {server.Moves()})");
    }

    /// <summary>The menu says what the page is and holds, picked items lock alone, and what a character set reads back.
    /// Oracle: the texts and cells written by hand below.</summary>
    private static void SortSettings(Checker check, Bench b)
    {
        InventoryWindow w = b.W;

        // Given a potion, a bag and a belt picked with a box
        // When the player opens the menu and locks them
        // Then only those three are locked, and the menu counts them
        w.MouseButton(true, 1, b.Cx(8), b.Cy(0), 0);
        w.MouseMove(b.Cx(4), b.Cy(0)); w.MouseButton(false, 1, b.Cx(4), b.Cy(0), 0);
        SortClick(b);
        string offered = w.SortMenu()[3].Label;
        SortPick(b, TagLock);
        CascadeItem[] menu = w.SortMenu();
        check.Expect(offered == "Lock the 3 picked items in their places" && w._pickedCount == 0 && w._sort.HomeCount == 3 && menu[4].Count == "3"
                     && menu[3].Label == "Lock this page's items in their places" && !menu[2].Disabled,
                     $"the picked items lock ('{offered}', {w._sort.HomeCount} locked, page count '{menu[4].Count}')");

        // Given a page for anything
        // When the player ticks weapons and potions, then unticks weapons, then has it left alone
        // Then each choice shows in the submenu and in the row above it
        SortPick(b, TagKind + 1); SortPick(b, TagKind + 2);
        string two = w.SortMenu()[6].Count;
        string ticks = string.Join("|", w.SortSubmenu(TagRoles).Where(r => r.Label.StartsWith('•')).Select(r => r.Label));
        SortPick(b, TagKind + 1);
        string one = w.SortMenu()[6].Count;
        SortPick(b, TagLeave);
        string left = w.SortMenu()[6].Count;
        check.Expect(two == "2 kinds" && ticks == "• Weapons|• Potions and scrolls" && one == "Potions and scrolls" && left == "left alone",
                     $"a page's kinds are ticked one by one ('{two}', '{ticks}', '{one}', '{left}')");

        // Given those settings saved
        // When another window reads them
        // Then it has the same places and roles, and a character with none has none
        string homes = w.HomesText, roles = w.RolesText;
        var other = new InventoryWindow();
        other.LoadSort(homes, roles);
        bool same = other.HomesText == homes && other.RolesText == "128.0.0.0.0.0";
        // Oracle: cell, size and base item of the potion, the bag and the belt as the bench has them, by hand.
        bool kept = string.Join(" ", other._sort.Places.ToArray().Select(p => $"{p.X},{p.Y} {p.W}x{p.H} {p.Base}")) == "4,0 1x1 49 5,0 2x2 66 7,0 1x1 21";
        other.LoadSort("", "");
        check.Expect(same && kept && other._sort.HomeCount == 0 && other.RolesText == "0.0.0.0.0.0", $"settings read back ('{homes}', '{roles}')");

        // Given places read from the settings, which name no item by id
        // When their page is in view, and again after a new login
        // Then each knows the item that stands in it
        // Oracle: the bench's potion, bag and belt by hand.
        const string ids = "106 107 109";
        var server = new GroupServer(b);
        string Met() => string.Join(" ", w._sort.Places.ToArray().Select(p => p.Oid).Order());
        w.LoadSort(homes, roles);
        string first = Met();
        w.SetPage(0);
        server.Run(0.5f);
        string met = Met();
        w.ForgetSort();
        string forgot = Met();
        server.Run(0.5f);
        check.Expect(first == "0 0 0" && met == ids && forgot == "0 0 0" && Met() == ids, $"places learn their items by id ({first}; {met}; {forgot}; {Met()})");

        // Given two characters
        // When one of them changes a place, then clears everything
        // Then the other's settings stay, and a character with nothing set keeps none
        KeyValuePair<string, string>[] real = InventoryKnobs.Places.Pairs;
        try
        {
            InventoryKnobs.Places.Replace(Array.Empty<KeyValuePair<string, string>>());
            InventorySort.Save("ann", "a", "0.2.0.0.0.0");
            InventorySort.Save("bob", "b", "0.0.0.0.0.0");
            InventorySort.Save("ann", "c", "0.0.0.0.0.0");
            string Lines() => string.Join(" ", InventoryKnobs.Places.Pairs.OrderBy(p => p.Key).Select(p => p.Key + "=" + p.Value));
            string set = Lines();
            InventorySort.Save("ann", "", "0.0.0.0.0.0");
            InventorySort.Save("", "nobody", "0.2.0.0.0.0");
            check.Expect(set == "lock.ann.at=c lock.bob.at=b" && Lines() == "lock.bob.at=b" && InventorySort.Saved("bob") == ("b", "") && InventorySort.Saved("") == ("", ""),
                         $"each character keeps their own ('{set}', '{Lines()}')");
        }
        finally { InventoryKnobs.Places.Replace(real); }
    }
}
