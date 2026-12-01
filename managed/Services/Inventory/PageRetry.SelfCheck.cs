using System;
using System.Diagnostics;
using CX.Framework;

namespace CX.Services.Inventory;

/// <summary>Pages asked for again: the refresh button, a move or sale the server never answered, a buy's page, a container
/// page that never arrived. Oracle: hand-written fixtures and the design-px button rect written as literals.</summary>
internal sealed partial class InventoryWindow
{
    private static void RefreshButton(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        float y = 12f * w.S;
        b.Acts.Clear();
        w.MouseButton(true, ButtonLeft, 300f * w.S, y, 0); w.MouseButton(false, ButtonLeft, 300f * w.S, y, 0);
        bool first = b.Acts.Count == 1 && b.Acts[0].Kind == InvActKind.Refresh;
        b.Acts.Clear();
        w.MouseButton(true, ButtonLeft, 300f * w.S, y, 0); w.MouseButton(false, ButtonLeft, 300f * w.S, y, 0);
        bool held = b.Acts.Count == 0;
        b.Now += 2 * Stopwatch.Frequency;
        w.MouseButton(true, ButtonLeft, 300f * w.S, y, 0); w.MouseButton(false, ButtonLeft, 300f * w.S, y, 0);
        bool again = b.Acts.Count == 1 && b.Acts[0].Kind == InvActKind.Refresh;
        check.Expect(first && held && again,
                     $"the title bar's refresh button at design x 280-340 refreshes once a second (first {first}, a second press inside it ignored {held}, after 2 s {again})");
        check.Expect(w.HitTest(270f * w.S, y).Kind == InvHitKind.Search && w.HitTest(350f * w.S, y).Kind == InvHitKind.Close,
                     $"the search box ends left of the refresh button and the close button stays right of it ({w.HitTest(270f * w.S, y).Kind}, {w.HitTest(350f * w.S, y).Kind})");

        ServerPolicy.Apply("inventory.refresh.visible=0");
        w.Layout(1f, false, true, 4000, 4000);
        check.Expect(w.HitTest(300f * w.S, y).Kind == InvHitKind.Search,
                     $"a server hiding the refresh button gives its room back to the search box ({w.HitTest(300f * w.S, y).Kind})");
    }

    private static void ForgetStreamed(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Ask(0, b.Now); m.Arrived(0);
        bool quiet = m.Want(0, 0, b.Now, 0) == -1;
        w.ForgetPages();
        int asked = m.Want(0, 0, b.Now, 0);
        check.Expect(quiet && asked == 0,
                     $"a refresh asks again for the page the server is already streaming (quiet before {quiet}, asked {asked})");
        m.Ask(0, b.Now); m.Arrived(0);
        check.Expect(m.Want(0, 0, b.Now, 0) == -1, "once that page arrives again nothing more is asked");

        w.Loot.Reset(LootChest, b.Now); w.Loot.Pages = 3;
        w.Loot.Ask(1, b.Now); w.Loot.Arrived(1);
        w.ForgetPages();
        int loot = w.Loot.Want(1, 1, b.Now, 0);
        check.Expect(loot == 1, $"a refresh asks again for the container page in view (asked {loot})");
    }

    private static void UnansweredMove(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Ask(0, b.Now); m.Arrived(0);
        w.MarkPending(new InvAction(InvActKind.Move, Sword, X: 9, Y: 0));
        w.ApplyPending();
        m.Items[0].X = 0; m.Items[0].Y = 0;
        bool waits = m.Want(0, 0, b.Now, 0) == -1;
        b.Now += 4 * Stopwatch.Frequency;
        w.ApplyPending();
        int asked = m.Want(0, 0, b.Now, 0);
        check.Expect(waits && asked == 0,
                     $"a move the server leaves unanswered for 4 s asks for its page again, though the server streams it (waited {waits}, asked {asked})");

        m.Ask(0, b.Now); m.Arrived(0);
        w.MarkPending(new InvAction(InvActKind.Move, Sword, X: 9, Y: 0));
        m.Items[0].X = 9;
        w.ApplyPending();
        b.Now += 4 * Stopwatch.Frequency;
        w.ApplyPending();
        check.Expect(m.Want(0, 0, b.Now, 0) == -1, "a move the server answered asks for nothing");
    }

    private static void UnansweredSale(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Ask(0, b.Now); m.Arrived(0);
        w.MarkPending(new InvAction(InvActKind.Drop, Helm, X: 900, Y: 400));
        w.ApplyPending();
        bool ghost = w.Info(Helm).Ghost;
        m.Items[1].Ghost = false;
        b.Now += 4 * Stopwatch.Frequency;
        w.ApplyPending();
        int asked = m.Want(0, 0, b.Now, 0);
        check.Expect(ghost && asked == 0,
                     $"a helmet sold to a store ghosts, and still there after 4 s its page is asked again (ghosted {ghost}, asked {asked})");
    }

    private static void BuyPage(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        InventoryModel m = w.Model;
        m.Ask(0, b.Now); m.Arrived(0);
        w.MarkPending(new InvAction(InvActKind.Buy, StoreHelm, X: 0, Y: 6));
        int asked = m.Want(0, 0, b.Now, 0);
        check.Expect(asked == 1 && !m.Fresh[3],
                     $"a buy onto page 2 while page 1 streams asks for page 2 next and stales the rest (asked {asked}, page 4 fresh {m.Fresh[3]})");
    }

    private static void LootRetry(Checker check, Bench b)
    {
        LootModel l = b.W.Loot;
        l.Reset(LootChest, b.Now); l.Pages = 3;
        l.Ask(2, b.Now);
        bool waits = l.Want(2, 2, b.Now, 0) == -1;
        l.Again(2);
        int asked = l.Want(2, 2, b.Now, 0);
        check.Expect(waits && l.Awaiting == -1 && asked == 2,
                     $"a container page that never arrived is given up and asked for again (waited {waits}, awaiting {l.Awaiting}, asked {asked})");
    }
}
