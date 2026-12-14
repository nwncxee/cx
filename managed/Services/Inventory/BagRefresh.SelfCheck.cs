using System;
using System.Diagnostics;
using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>Regression tests for non-streamed backpack pages refreshing across tabs, scroll views, container actions,
/// stack splits and weightless buys.</summary>
internal sealed partial class InventoryWindow
{
    private const uint SplitHalf = 202, ScrollCase = 203;   // not-an-offset: object ids

    private static void WeightlessBuy(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        w.SetPage(0);
        BagServer server = PotionStack(b);
        server.Truth.Add(new InvItem { Oid = Gem, X = 6, Y = 4, W = 1, H = 1, BaseId = 77 });
        m.Gold -= 50;
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(m.Find(Gem) >= 0,
                     $"a weightless gem bought onto page 1 while page 2 streams shows, from the gold change alone (pages asked [{string.Join(" ", server.Asked)}])");
    }

    /// <summary>Tabbed mode: switching back to a previously visited tab always re-asks the server, so items stored into
    /// or taken out of a container on another tab (even with zero weight/gold change) update immediately, and an
    /// already-seen empty tab refreshes without flashing a blank loader.</summary>
    private static void CrossTabContainer(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Items[m.Count++] = new InvItem { Oid = ScrollCase, X = 0, Y = InventoryModel.Rows, W = 1, H = 1, BaseId = 66, Container = true };
        var server = new BagServer(m);
        m.Restart(-1);
        w.SetPage(0);
        server.Settle(b);
        w.SetPage(1);
        server.Settle(b);

        // Container on tab 2 stores Potion from tab 1 and spawns Gem onto tab 1 with no weight/gold/worn change.
        server.Truth.RemoveAll(it => it.Oid == Potion);
        server.Truth.Add(new InvItem { Oid = Gem, X = 6, Y = 4, W = 1, H = 1, BaseId = 77 });
        w.SetPage(0);
        server.Frame(b);
        int askedAfterSwitch = server.Asked.Count;
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(m.Find(Potion) < 0 && m.Find(Gem) >= 0 && askedAfterSwitch == 1 && server.Asked.Count == 1,
                     $"returning to tab 1 refreshes items stored/taken by a tab 2 container with no ping-pong (potion {m.Find(Potion)}, gem {m.Find(Gem)}, asked [{string.Join(" ", server.Asked)}])");

        // Visiting an empty tab (page 2), leaving, and returning re-asks it without turning Blank again.
        w.SetPage(2);
        server.Settle(b);
        w.SetPage(0);
        server.Settle(b);
        w.SetPage(2);
        w.BagView(out int f, out int l);
        int wantEmpty = m.Want(f, l, b.Now, 0);
        bool staysKnown = !m.Blank(2);
        check.Expect(wantEmpty == 2 && staysKnown,
                     $"returning to an already-seen empty tab re-asks it without marking it blank (want {wantEmpty}, staysKnown {staysKnown})");
    }

    /// <summary>Scrolled mode: scrolling away and back refreshes the returned-to page with zero weight change, and when
    /// two pages are visible together, container actions or loot-pane changes refresh the non-streamed page.</summary>
    private static void CrossTabScrolled(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Items[m.Count++] = new InvItem { Oid = ScrollCase, X = 0, Y = InventoryModel.Rows, W = 1, H = 1, BaseId = 66, Container = true };
        w.Layout(1f, true, true, 4000, 4000);
        var server = new BagServer(m);
        m.Restart(-1);
        w.Top = w._target = 0f;
        server.Settle(b);
        w.Top = w._target = InventoryModel.Rows;
        server.Settle(b);

        // Scroll away to page 2, mutate page 1 with zero weight change, scroll back to page 1.
        server.Truth.RemoveAll(it => it.Oid == Potion);
        server.Truth.Add(new InvItem { Oid = Gem, X = 6, Y = 4, W = 1, H = 1, BaseId = 77 });
        w.Top = w._target = 0f;
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(m.Find(Potion) < 0 && m.Find(Gem) >= 0 && server.Asked.Count == 1,
                     $"scrolling back to page 1 refreshes container changes with no ping-pong (potion {m.Find(Potion)}, gem {m.Find(Gem)}, asked [{string.Join(" ", server.Asked)}])");

        // Both page 1 and page 2 visible simultaneously (Top = 3, Selected = 1): using a container on page 2 refreshes page 1.
        w.Top = w._target = 3f;
        server.Settle(b);
        m.Ask(1, b.Now); m.Arrived(1);
        server.Settle(b);
        server.Truth.RemoveAll(it => it.Oid == Gem);
        w.MarkPending(new InvAction(InvActKind.Use, ScrollCase));
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(m.Find(Gem) < 0 && server.Asked.Count == 1,
                     $"using a container on page 2 while scrolled across pages 1-2 refreshes page 1 (gem {m.Find(Gem)}, asked [{string.Join(" ", server.Asked)}])");

        // Open container (Loot) whose contents change with zero weight change refreshes the non-streamed visible page.
        m.Ask(1, b.Now); m.Arrived(1);
        server.Settle(b);
        w.Loot.Reset(LootChest, b.Now);
        w.Loot.Fresh[0] = true;
        server.Frame(b);
        server.Asked.Clear();
        server.Truth.Add(new InvItem { Oid = Gem, X = 6, Y = 4, W = 1, H = 1, BaseId = 77 });
        w.Loot.Epoch++;
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(m.Find(Gem) >= 0 && server.Asked.Count == 1,
                     $"a loot-pane change with zero weight delta refreshes the non-streamed visible page (gem {m.Find(Gem)}, asked [{string.Join(" ", server.Asked)}])");
    }

    /// <summary>Cross-tab stack splits (Shift+click and radial) and explicit-cell Put into an open container stale/touch
    /// the affected backpack pages.</summary>
    private static void CrossTabSplitAndPut(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        BagServer server = PotionStack(b);
        w.SetPage(0);
        server.Settle(b);

        // Shift+click Split on page 1 while page 2 streams: Focus moves to page 1 AND page 2 goes stale so the split half on page 2 shows.
        w.MarkPending(new InvAction(InvActKind.Split, Potion, X: 2));
        server.Stack(Potion, 3);
        server.Truth.Add(new InvItem { Oid = SplitHalf, X = 0, Y = InventoryModel.Rows, W = 1, H = 1, Stack = 2, Stackable = true, BaseId = 49 });
        for (int i = 0; i < 4; i++) server.Frame(b);
        bool page1Updated = StackShown(m, Potion) == 3 && !m.Fresh[1];
        w.SetPage(1);
        for (int i = 0; i < 4; i++) server.Frame(b);
        bool page2Updated = m.Find(SplitHalf) >= 0;
        check.Expect(page1Updated && page2Updated,
                     $"splitting a stack on page 1 while page 2 streams updates page 1 and refreshes the split half on page 2 (p1 {page1Updated}, p2 {page2Updated})");

        // Radial menu action on page 2 while page 2 streams stales page 1.
        m.Ask(1, b.Now); m.Arrived(1);
        m.Fresh[0] = true;
        w.MarkPending(new InvAction(InvActKind.Radial, SplitHalf, X: 100, Y: 100));
        check.Expect(!m.Fresh[0], "a radial action on page 2 stales page 1 so a radial split or container use refreshes it");

        // Explicit-cell Put from page 1 into an open container while page 2 streams touches page 1.
        m.Ask(1, b.Now); m.Arrived(1);
        w.Loot.Reset(LootChest, b.Now);
        w.Loot.Pages = 2;
        w.Loot.Fresh[0] = w.Loot.Fresh[1] = true;
        w.MarkPending(new InvAction(InvActKind.Put, Potion, X: 0, Y: 0, Other: LootChest));
        check.Expect(m.Focus == 0 && !w.Loot.Fresh[1],
                     $"putting an item onto loot page 1 while bag page 2 streams touches bag page 1 and stales loot page 2 (focus {m.Focus}, loot p2 fresh {w.Loot.Fresh[1]})");

        // Explicit-cell Put onto loot page 2 (while loot page 2 streams) stales loot page 1, and putting onto page 2 while page 1 streams stales page 1 too.
        w.Loot.Ask(1, b.Now); w.Loot.Arrived(1);
        w.Loot.Fresh[0] = true;
        w.MarkPending(new InvAction(InvActKind.Put, Potion, X: 0, Y: LootModel.Rows, Other: LootChest));
        bool putPage2StalesPage1 = !w.Loot.Fresh[0];
        w.Loot.Ask(0, b.Now); w.Loot.Arrived(0);
        w.Loot.Fresh[1] = true;
        w.MarkPending(new InvAction(InvActKind.Put, Potion, X: 0, Y: LootModel.Rows, Other: LootChest));
        bool putCrossPageStalesBoth = w.Loot.Focus == 1 && !w.Loot.Fresh[0] && !w.Loot.Fresh[1];
        check.Expect(putPage2StalesPage1 && putCrossPageStalesBoth,
                     $"explicit-cell Put into a multi-page shop/container stales the other pages (p2->p1 {putPage2StalesPage1}, cross {putCrossPageStalesBoth})");

        // Both explicit-cell and AutoCell Take stale the other loot pages (e.g. a shop price-check returning the item).
        w.Loot.Ask(0, b.Now); w.Loot.Arrived(0);
        w.Loot.Fresh[1] = true;
        w.MarkPending(new InvAction(InvActKind.Take, Gem, X: 0, Y: 0, Other: LootChest));
        bool takeExplicitStalesLoot = !w.Loot.Fresh[1];
        w.Loot.Fresh[1] = true;
        w.MarkPending(new InvAction(InvActKind.Take, Gem, X: AutoCell, Y: AutoCell, Other: LootChest));
        bool takeAutoStalesLoot = !w.Loot.Fresh[1];
        check.Expect(takeExplicitStalesLoot && takeAutoStalesLoot,
                     $"explicit-cell and AutoCell Take stale other container pages (explicit {takeExplicitStalesLoot}, auto {takeAutoStalesLoot})");
        w.Loot.Reset(InventoryModel.Invalid, b.Now);

        // Scripted loadout swap while viewing the currently streamed page (page 1): re-asks page 1 once without looping.
        w.SetPage(0);
        m.Ask(0, b.Now); m.Arrived(0);
        server.Settle(b);
        server.Truth.Add(new InvItem { Oid = WornHelm, X = 7, Y = 4, W = 2, H = 2, SlotMask = 0x1 });   // not-an-offset: slot mask
        m.Equipped[Slot("head")].Oid = InventoryModel.Invalid;
        for (int i = 0; i < 4; i++) server.Frame(b);
        bool streamedLoadout = m.Find(WornHelm) >= 0 && server.Asked.Count == 1 && server.Asked[0] == 0;
        check.Expect(streamedLoadout,
                     $"a scripted loadout unequip onto the streamed visible page refreshes it once without looping (found {m.Find(WornHelm) >= 0}, asked [{string.Join(" ", server.Asked)}])");

        // External EquipSeq advance via RefreshBackpackForEquip while page 1 is streamed and visible asks page 1 once.
        server.Asked.Clear();
        w.RefreshBackpackForEquip();
        for (int i = 0; i < 4; i++) server.Frame(b);
        check.Expect(server.Asked.Count == 1 && server.Asked[0] == 0,
                     $"RefreshBackpackForEquip re-asks the streamed visible page once (asked [{string.Join(" ", server.Asked)}])");
    }

    /// <summary>Server-forced <c>SelectPanel</c> (external storage transfer / unequip / pickup): cancels any superseded
    /// in-flight request without pruning, clears <see cref="ItemGrid.Selected"/> so the next ask bounces, keeps seen
    /// pages non-blank, and refreshes the visible page once the settle window elapses.</summary>
    private static void ServerSelectPanelSync(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        long settle = (long)(0.35f * Stopwatch.Frequency);
        b.Now = Stopwatch.Frequency;
        var server = new BagServer(m);
        m.Restart(-1);
        w.SetPage(0);
        server.Settle(b);

        // Simulate an in-flight request for page 0 superseded by server-forced SelectPanel(1).
        m.Ask(0, b.Now);
        m.OnServerSelectPanel(1, b.Now);
        bool cancelled = m.Awaiting == -1 && m.Selected == -1 && !m.Fresh[0] && !m.Blank(0);
        w.BagView(out int f, out int l);
        int heldBeforeSettle = m.Want(f, l, b.Now + settle / 2, 0, settle);
        b.Now += settle;
        int wantAfterSettle = m.Want(f, l, b.Now, 0, settle);
        check.Expect(cancelled && heldBeforeSettle == -1 && wantAfterSettle == 0,
                     $"server SelectPanel cancels awaiting, clears Selected for bounce, waits settle, then asks visible page (cancelled {cancelled}, before {heldBeforeSettle}, after {wantAfterSettle})");

        // Refresh button (Forget) asks the visible page immediately even when Selected is an off-screen page or settle is active.
        m.Ask(5, b.Now); m.Arrived(5);
        m.Stale(b.Now);
        w.SetPage(0);
        w.ForgetPages();
        int refreshPage = m.Want(0, 0, b.Now, 0, settle);
        check.Expect(refreshPage == 0 && m.Selected == -1,
                     $"Refresh asks visible page 0 immediately instead of off-screen Selected page 5 (asked {refreshPage}, selected {m.Selected})");
    }

    /// <summary>Action and dialog/store settle window: defers switching <c>SelectPanel</c> away from the streamed page
    /// so split-stack deltas and delayed scripts complete first, debounces rapid events, then refreshes off-stream
    /// visible pages with zero weight/gold change.</summary>
    private static void SettleWindowSplitAndDialog(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        long settle = (long)(0.35f * Stopwatch.Frequency);
        b.Now = Stopwatch.Frequency;
        w.Layout(1f, true, true, 4000, 4000);
        w.Top = w._target = 3f;
        var server = new BagServer(m);
        m.Restart(-1);
        server.Settle(b);
        m.Ask(0, b.Now); m.Arrived(0);
        m.Fresh[1] = true;
        w.BagView(out int f, out int l);
        m.Want(f, l, b.Now, 0, settle);

        // Shift+click Split on page 0 while scrolled across pages 0..1: page 1 fetch waits for settle so page 0 stays streamed.
        w.MarkPending(new InvAction(InvActKind.Split, Potion, X: 2));
        int immediate = m.Want(f, l, b.Now + settle / 2, 0, settle);
        b.Now += settle;
        int afterSettle = m.Want(f, l, b.Now, 0, settle);
        check.Expect(immediate == -1 && afterSettle == 1,
                     $"split on streamed page 0 waits settle before switching SelectPanel to page 1 (immediate {immediate}, after {afterSettle})");

        // Dialog / store external event while scrolled across pages 0..1 with Selected=1 refreshes page 0 after debounce.
        m.Ask(1, b.Now); m.Arrived(1);
        m.Fresh[0] = true;
        m.Stale(b.Now);
        b.Now += settle / 2;
        // Second dialog entry mid-window debounces the fetch.
        m.Stale(b.Now);
        int debounced = m.Want(f, l, b.Now + settle / 2, 0, settle);
        b.Now += settle;
        int afterDebounce = m.Want(f, l, b.Now, 0, settle);
        check.Expect(debounced == -1 && afterDebounce == 0,
                     $"external dialog/store events debounce and then refresh non-streamed visible page 0 (debounced {debounced}, after {afterDebounce})");
    }
}
