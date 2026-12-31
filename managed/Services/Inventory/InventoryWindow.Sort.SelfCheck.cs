using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    private const int SortStackMax = 10;

    /// <summary>The bench's items: helmet and belt armor, sword and dagger weapons, the potion, and the rest; the belt is worth the
    /// most and the bag the least; potions stack.</summary>
    private static FactReader SortFacts(InventoryWindow w) => (oids, facts) =>
    {
        for (int i = 0; i < oids.Length; i++)
        {
            int type = w.Info(oids[i]).BaseId;
            facts[i] = new RustSortFacts
            {
                Kind = type switch { 17 or 21 => 0, 1 or 22 => 1, 49 => 2, _ => 4 },
                Value = oids[i] switch { Belt => 400, Sword => 300, Dagger => 200, Helm => 100, Potion => 50, Bag => 10, _ => 0 },
                Alike = (uint)type, MaxStack = type == 49 ? SortStackMax : 1,
            };
        }
    };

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
        w.FactsOf = SortFacts(w);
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
        server.Run(8f);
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
        server.Run(25f);
        check.Expect(w._sort.HomeCount == 0 && w.RolesText == "0.2.0.0.0.0" && server.Strays == 0 && server.Said() == ""
                     && SortCells(w) == "101@0,6 105@0,0 106@5,0 107@2,0 108@1,6 109@4,0 201@6,0",
                     $"a page collects the kind it is for (roles {w.RolesText}; {SortCells(w)}; '{server.Said()}')");
    }

    /// <summary>However a sort is cut short, it stops sending at once and says so. Oracle: the moves the server was sent.</summary>
    private static void SortEnds(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        GroupServer server = null!;
        w.FactsOf = SortFacts(w);
        void Anew() { b.Build(); b.Acts.Clear(); server = new GroupServer(b); }

        // Given a sort with its first move sent
        // When the player presses the button again, or Escape
        // Then no further move is sent, the window stays open, and the menu does not open
        foreach (bool key in new[] { false, true })
        {
            Anew();
            SortPick(b, TagPage);
            server.Run(0.2f);
            string label = $"{w.SortHead()}|{w.SortLabel(SortText)}";
            bool busy = w.Sorting && label == "Sorting 1 of 5|Stop";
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
        // When the player sorts, or during a sort presses Move page
        // Then the sort is refused until the page is over, and Move page does nothing until the sort is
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
        check.Expect(refused && w.Sorting && !w.Holding && !w.GroupsMoving && server.Said() == "",
                     $"a sort and a group's moves take turns (refused {refused}, sorting {w.Sorting}; '{server.Said()}')");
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

    /// <summary>A click in the middle of <paramref name="at"/>.</summary>
    private static void BoxClick(Bench b, in Box at) => GroupClick(b, (at.X0 + at.X1) / 2f, (at.Y0 + at.Y1) / 2f);

    /// <summary>While a sort runs the backpack is its own. Oracle: the acts the window asked for, and the page it shows.</summary>
    private static void SortTakesOver(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        w.FactsOf = SortFacts(w);
        const float tabX = 353f;
        float x = b.Cx(0), y = b.Cy(0);

        // Given a sort with its first move sent
        // When the player turns the wheel over the grid and the tabs, clicks a tab, presses Page Down and Ctrl+F, drags an item,
        //   right-clicks it, Alt+clicks it, and presses Move page, Refresh and the gold button
        // Then the page stays, nothing is picked up, locked or asked for, and no item is named under the pointer
        SortPick(b, TagPage);
        server.Run(0.05f);
        b.Acts.Clear();
        w.MouseMove(x, y);
        bool wheel = w.MouseWheel(-1);
        w.MouseMove(tabX, GroupTabY(1));
        w.MouseWheel(-1);
        GroupClick(b, tabX, GroupTabY(1));
        bool keys = w.Key(KeyPageDown) && w.Key(KeyF, SdlKeymod.LCtrl);
        w.MouseButton(true, 1, x, y, 0); w.MouseMove(b.Cx(6), b.Cy(4));
        bool lifted = w.Carrying;
        w.MouseButton(false, 1, b.Cx(6), b.Cy(4), 0);
        w.MouseButton(true, 3, x, y, 0); w.MouseButton(false, 3, x, y, 0);
        GroupClick(b, x, y, SdlKeymod.LAlt);
        BoxClick(b, w._movePage); BoxClick(b, w._refresh); BoxClick(b, w._goldButton);
        lifted |= w.Carrying || w._band;
        bool named = w.TryGetHoveredItem(x, y, out _, out _, out _, out _, out _);
        check.Expect(w.Sorting && wheel && keys && w.Page == 0 && !lifted && !named && !w.SearchFocused && w._sort.HomeCount == 0 && b.Acts.Count == 0,
                     $"a sort takes the backpack over (sorting {w.Sorting}, page {w.Page}, wheel {wheel}, keys {keys}, lifted {lifted}, named {named}, asked {string.Join(" ", b.Acts.Select(a => a.Kind))})");

        // Given that sort
        // When it is drawn frame after frame
        // Then the plate and the dimming are there, and nothing is allocated for them
        var atlas = new GlyphAtlas { LineHeight = 18, Ascent = 14 };
        for (int cp = 32; cp < 127; cp++) atlas.SetTestGlyph(cp, 8f);
        VertexBatch under = new(0f, 0f), over = new(0f, 0f), gu = new(0f, 0f), go = new(0f, 0f), lu = new(0f, 0f), lo = new(0f, 0f);
        var icons = new InvIcon[64];
        void Frame() { under.Clear(); over.Clear(); gu.Clear(); go.Clear(); lu.Clear(); lo.Clear(); w.Emit(under, over, gu, go, lu, lo, null, atlas, atlas, icons); }
        Frame();
        int plate = over.VertexCount;
        AllocMark mark = AllocMark.Start();
        for (int i = 0; i < 20; i++) Frame();
        long bytes = mark.Delta();
        // Oracle: seven dimmed boxes (worn slots, grid, tabs, search, Refresh, Move page, gold), the plate and its four edges, and
        // the bar with its done part, six vertices each; the bench's glyphs have none.
        check.Expect(plate == 14 * 6 && bytes == 0, $"the takeover is drawn without garbage ({plate} vertices, {bytes} bytes)");

        // Given that sort
        // When the player presses the close button, then Escape
        // Then the window is asked to close, the sort ends, and the wheel turns pages again
        BoxClick(b, w._close);
        bool closes = b.Acts.Count == 1 && b.Acts[0].Kind == InvActKind.Close;
        w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        server.Run(1f);
        w.MouseMove(x, y);
        w.MouseWheel(-1);
        check.Expect(closes && !w.Sorting && w.Page == 1, $"it can be closed or stopped, and gives the backpack back (closes {closes}, sorting {w.Sorting}, page {w.Page})");
    }

    /// <summary>Items lock and unlock one at a time. Oracle: the ids clicked, and the cells worked out by hand below.</summary>
    private static void SortSingles(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        w.FactsOf = SortFacts(w);
        int saved = 0;
        w.SortSaved = () => saved++;
        string Locked() => string.Join(" ", w._sort.Places.ToArray().Select(p => p.Oid).Order());

        // Given a page with a sword, helmet, potion, bag, dagger and belt, none of them locked
        // When the player Alt+clicks the potion, the belt, and the potion again, and right-Alt+clicks the sword
        // Then only the belt is locked, and no item is on the pointer from the Alt+clicks
        GroupClick(b, b.Cx(4), b.Cy(0), SdlKeymod.LAlt);
        GroupClick(b, b.Cx(7), b.Cy(0), SdlKeymod.LAlt);
        string both = Locked();
        GroupClick(b, b.Cx(4), b.Cy(0), SdlKeymod.LAlt);
        bool lifted = w.Carrying;
        GroupClick(b, b.Cx(0), b.Cy(0), SdlKeymod.RAlt);
        w.CancelGrab();
        check.Expect(both == "106 109" && Locked() == "109" && saved == 3 && !lifted, $"Alt+click locks one item ({both}; {Locked()}; saved {saved}, lifted {lifted})");

        // Given a store open to which a plain click sells
        // When the player Alt+clicks the potion, and does so again at once, with a shaking hand, letting go of Alt first
        // Then it is locked and unlocked; nothing is sold, used or picked up
        string mode = Store.StoreKnobs.QuickSell.V;
        w.StoreOpen = static () => true;
        Store.StoreKnobs.QuickSell.Set(Store.StoreKnobs.QuickSellClick);
        b.Acts.Clear();
        GroupClick(b, b.Cx(4), b.Cy(0), SdlKeymod.LAlt);
        string trading = Locked();
        w.MouseButton(true, 1, b.Cx(4), b.Cy(0), SdlKeymod.LAlt, clicks: 2); w.MouseMove(b.Cx(4) + 2f, b.Cy(0));
        w.MouseButton(false, 1, b.Cx(4) + 2f, b.Cy(0), 0);
        Store.StoreKnobs.QuickSell.Set(mode);
        w.StoreOpen = static () => false;
        check.Expect(trading == "106 109" && Locked() == "109" && saved == 5 && b.Acts.Count == 0 && !w.Carrying,
                     $"Alt+click locks and unlocks with a store open ({trading}; {Locked()}; saved {saved}; {Said(b.Acts)})");

        // Given the belt locked where it is
        // When the player sorts the page
        // Then the belt is not touched and the rest is packed round it
        server.Clear();
        SortPick(b, TagPage);
        server.Run(8f);
        check.Expect(!server.Moves().Contains(":6d@") && SortCells(w) == "101@0,0 105@1,0 106@6,0 107@3,0 108@5,0 109@7,0" && server.Said() == "",
                     $"a locked item stays while the others are sorted ({SortCells(w)}; {server.Moves()}; '{server.Said()}')");

        // Given the belt dragged to a corner, so that its place is empty
        // When the player picks Lock or unlock single items, and clicks the sword, the belt's place and an empty cell
        // Then the sword is locked and the belt's place is given up, with nothing picked up; Escape ends it, and a click lifts the
        //   sword as before
        ref InvItem belt = ref w.Model.Items[w.Model.Find(Belt)];
        (belt.X, belt.Y) = (9, 5);
        w.Model.Epoch++;
        SortPick(b, TagSingle);
        string label = w.SortLabel(SortText);
        GroupClick(b, b.Cx(0), b.Cy(0));
        GroupClick(b, b.Cx(7), b.Cy(0));
        GroupClick(b, b.Cx(9), b.Cy(3));
        string singles = Locked();
        lifted = w.Carrying || w._band;
        w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        bool ended = !w.Locking && w.Open;
        GroupClick(b, b.Cx(0), b.Cy(0));
        bool lifts = w.StickyDragging;
        w.CancelGrab();
        check.Expect(label == DoneText && singles == "101" && saved == 7 && !lifted && ended && lifts,
                     $"clicks lock items one by one until Escape ('{label}', {singles}, saved {saved}, lifted {lifted}, ended {ended}, lifts {lifts})");

        // Given the menu's row picked again
        // When the player presses the button, now Done
        // Then it is over, and the menu does not open
        SortPick(b, TagSingle);
        b.Acts.Clear();
        SortClick(b);
        check.Expect(!w.Locking && b.Acts.Count == 0, $"the button ends it (locking {w.Locking}, {b.Acts.Count} acts)");

        // Given the locked sword dragged away from its place
        // When the player drags a box with Alt from that place to the helmet, and then Alt+clicks the place
        // Then the box only picks the helmet, and the click gives the place up
        ref InvItem sword = ref w.Model.Items[w.Model.Find(Sword)];
        (sword.X, sword.Y) = (8, 0);
        w.Model.Epoch++;
        w.MouseButton(true, 1, b.Cx(0), b.Cy(1), SdlKeymod.LAlt); w.MouseMove(b.Cx(1), b.Cy(1));
        w.MouseButton(false, 1, b.Cx(1), b.Cy(1), SdlKeymod.LAlt);
        string boxed = Locked();
        int picked = w._pickedCount;
        GroupClick(b, b.Cx(0), b.Cy(1), SdlKeymod.LAlt);
        check.Expect(boxed == "101" && picked == 1 && Locked() == "", $"Alt+click gives up an empty place ({boxed}, picked {picked}; '{Locked()}')");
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
        string offered = w.SortMenu()[4].Label;
        SortPick(b, TagLock);
        CascadeItem[] menu = w.SortMenu();
        check.Expect(offered == "Lock the 3 picked items in their places" && w._pickedCount == 0 && w._sort.HomeCount == 3 && menu[5].Count == "3"
                     && menu[4].Label == "Lock this page's items in their places" && !menu[2].Disabled,
                     $"the picked items lock ('{offered}', {w._sort.HomeCount} locked, page count '{menu[5].Count}')");

        // Given a page for anything
        // When the player ticks weapons and potions, then unticks weapons, then has it left alone
        // Then each choice shows in the submenu and in the row above it
        SortPick(b, TagKind + 1); SortPick(b, TagKind + 2);
        string two = w.SortMenu()[7].Count;
        string ticks = string.Join("|", w.SortSubmenu(TagRoles).Where(r => r.Label.StartsWith('•')).Select(r => r.Label));
        SortPick(b, TagKind + 1);
        string one = w.SortMenu()[7].Count;
        SortPick(b, TagLeave);
        string left = w.SortMenu()[7].Count;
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

    /// <summary>The player chooses the order and the corner in the menu. Oracle: the cells worked out by hand below.</summary>
    private static void SortOrders(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        GroupServer server = null!;
        void Anew() { b.Build(); b.Acts.Clear(); server = new GroupServer(b); w.FactsOf = SortFacts(w); }
        string Ticked(int tag) => string.Join("|", w.SortSubmenu(tag).Where(r => r.Label.StartsWith('•')).Select(r => r.Label));
        try
        {
            // Given a page with a sword, helmet, potion, bag, dagger and belt
            // When the player picks Value under Sort by, and sorts the page
            // Then the dearest stands top left and the others follow in that order; the menu says which order it is
            Anew();
            SortPick(b, TagBy + 2);
            string by = w.SortMenu()[8].Count, tick = Ticked(TagOrder);
            SortPick(b, TagPage);
            server.Run(25f);
            check.Expect(by == "value" && tick == "• Value" && SortCells(w) == "101@1,0 105@3,0 106@5,0 107@6,0 108@2,0 109@0,0" && server.Said() == "",
                         $"the dearest comes first ('{by}', '{tick}'; {SortCells(w)}; '{server.Said()}')");

            // Given that order
            // When the player has it start from the bottom right, down the columns, and sorts again
            // Then the belt stands in that corner, with the sword and dagger above it and the rest in the columns to the left
            SortPick(b, TagCorner + 3); SortPick(b, TagColumns);
            string from = w.SortMenu()[9].Count;
            tick = Ticked(TagFrom);
            SortPick(b, TagPage);
            server.Run(25f);
            check.Expect(from == "bottom right" && tick == "• Bottom right|• Down the columns" && SortCells(w) == "101@9,2 105@7,4 106@8,3 107@7,1 108@9,0 109@9,5",
                         $"a page fills from the corner chosen ('{from}', '{tick}'; {SortCells(w)})");

            // Given best fit from the top left, unusable items last, and a sword the character cannot use
            // When the player sorts the page
            // Then the sword, else the first, is the last
            Anew();
            w.Model.Items[w.Model.Find(Sword)].Unusable = true;
            SortPick(b, TagBy); SortPick(b, TagCorner); SortPick(b, TagColumns); SortPick(b, TagUnusable);
            SortPick(b, TagPage);
            server.Run(25f);
            check.Expect(SortCells(w) == "101@7,0 105@0,0 106@6,0 107@2,0 108@4,0 109@5,0", $"an unusable item comes last ({SortCells(w)})");

            // Given a backpack too full for the order chosen
            // When the sort is over
            // Then the player is told what was done in its place
            string Told(byte tier)
            {
                Anew();
                SortPick(b, TagPage);
                server.Run(0.2f);
                w._sort.Run.Tier = tier;
                server.Run(25f);
                return server.Said();
            }
            string gaps = Told(RustHost.InvTierGaps), size = Told(RustHost.InvTierSize);
            check.Expect(gaps == "Sorted. The backpack is too full to keep the groups apart, so small items fill the gaps."
                         && size == "The backpack is too full for the order you chose, so it is packed by size.", $"an order given up is said ('{gaps}'; '{size}')");

            // Given a server that holds the order at Weight
            // When the player opens the menu
            // Then Weight is ticked and none of the orders can be picked, while the corners can
            InventoryKnobs.SortBy.Enforce("weight");
            tick = Ticked(TagOrder);
            check.Expect(tick == "• Weight|• Unusable items last" && w.SortSubmenu(TagOrder).Take(5).All(r => r.Disabled) && !w.SortSubmenu(TagOrder)[5].Disabled
                         && !w.SortSubmenu(TagFrom)[0].Disabled, $"what the server holds cannot be picked ('{tick}')");
        }
        finally
        {
            InventoryKnobs.SortBy.Release();
            foreach (Knob k in new Knob[] { InventoryKnobs.SortBy, InventoryKnobs.SortFrom, InventoryKnobs.SortColumns, InventoryKnobs.SortUnusableLast }) k.Reset();
        }
    }

    /// <summary>Stacks are put together before a sort when the player wants it. Oracle: the requests and stacks written by hand
    /// below.</summary>
    private static void SortMerges(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        GroupServer server = null!;
        void Anew()
        {
            b.Build(); b.Acts.Clear(); server = new GroupServer(b); w.FactsOf = SortFacts(w);
            w.Model.Items[w.Model.Find(Potion)].Stack = 3;
            w.Model.Items[w.Model.Count++] = new InvItem { Oid = Gem, X = 0, Y = 8, W = 1, H = 1, BaseId = 49, Stack = 8 };
            w.Model.Epoch++;
        }
        string Merged() => $"{server.Moves(InvActKind.Merge)}: {w.Info(Gem).Stack}+{w.Info(Potion).Stack}";
        try
        {
            // Given 3 potions on page I and 8 on page II, ten to a stack
            // When the player sorts all pages with merging off, as it is by default
            // Then no stacks are put together
            Anew();
            SortPick(b, TagAll);
            server.Run(25f);
            check.Expect(Merged() == ": 8+3" && !w.Sorting, $"stacks are left alone by default ({Merged()})");

            // Given the same backpack
            // When the player turns merging on and sorts all pages
            // Then two potions go over in one request, before anything is moved, and the plate says so
            Anew();
            SortPick(b, TagMerge);
            string tick = w.SortMenu()[10].Label;
            SortPick(b, TagAll);
            string head = "";
            for (int i = 0; i < 500 && w.Sorting; i++) { server.Run(0.05f); if (head == "" && w._sort.Run.Phase == RustHost.InvSortMerges) head = w.SortHead(); }
            check.Expect(tick == "• Merge stacks when sorting" && head == "Merging stacks 0 of 1" && Merged() == "Merge:c9@0,0>6a: 10+1"
                         && server.Sent[0].A.Kind == InvActKind.Merge && server.Sent.Count > 1 && server.Said() == "",
                         $"stacks are put together first ('{tick}', '{head}', {Merged()}; {server.Moves()}; '{server.Said()}')");

            // Given a server that keeps the two stacks apart, which it does not say
            // When the player sorts, and sorts again
            // Then it is asked once, the rest is sorted, and the second sort does not ask again
            Anew();
            server.KeepsApart = true;
            SortPick(b, TagAll);
            server.Run(30f);
            bool done = !w.Sorting && server.Sent.Count > 1;
            string first = Merged();
            SortPick(b, TagAll);
            server.Run(30f);
            check.Expect(done && first == "Merge:c9@0,0>6a: 8+3" && Merged() == first && server.Said() == "Already sorted.",
                         $"a merge the server does not do is asked for once (done {done}, {first}; {Merged()}; '{server.Said()}')");

            // Given a server that denies merging
            // When the player sorts
            // Then it is not asked to merge, and the rest is sorted
            Anew();
            w.ForgetSort();
            ServerPolicy.Apply("inventory.merge.route=deny");
            SortPick(b, TagAll);
            server.Run(25f);
            ServerPolicy.Clear();
            check.Expect(Merged() == ": 8+3" && server.Sent.Count > 0 && server.Said() == "", $"a denied merge is left out ({Merged()}; '{server.Said()}')");
        }
        finally { InventoryKnobs.SortMerge.Reset(); }
    }
}
