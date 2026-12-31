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
    private const uint Copy = 0x701;   // not-an-offset: an object id

    /// <summary>The bench's looks: the base item, and properties by <paramref name="props"/>, so that a copy can look the same.
    /// One that is nowhere in the window is gone.</summary>
    private static LooksReader KeepLooks(InventoryWindow w, Dictionary<uint, (uint Base, ulong Props)> props)
        => (uint oid, ref RustGhost look, out uint baseItem, out ulong p) =>
        {
            InvItem it = w.Info(oid);
            (baseItem, p) = props.TryGetValue(oid, out var known) ? known : ((uint)it.BaseId, (ulong)oid);
            look.LayerCount = 1;
            return it.Oid == oid || known != default;
        };

    /// <summary>A server that moves what the window asks to be moved, a window that has seen every page, and the bench's six items
    /// locked in their places.</summary>
    private static GroupServer KeepStart(Bench b, Dictionary<uint, (uint, ulong)> props)
    {
        InventoryWindow w = b.W;
        if (!w.Open) w.Show();
        b.Build();
        w._sort.HomeCount = 0;
        w.ForgetSort(); w.LoadGhosts("");
        var server = new GroupServer(b);
        Action<InvAction> act = w.Act!;
        // The service notes each request it sent; here nothing draws the items on their way.
        w.Act = a => { act(a); if (a.Kind is not (InvActKind.Refused or InvActKind.SortMenu)) { w.MarkPending(a); w._pendingCount = 0; } };
        w.FactsOf = SortFacts(w);
        w.LooksOf = KeepLooks(w, props);
        SortPick(b, TagLock);
        server.Run(2.5f);
        server.Clear();
        return server;
    }

    private static InvItem KeepTake(Bench b, uint oid)
    {
        InventoryModel m = b.W.Model;
        int i = m.Find(oid);
        InvItem it = m.Items[i];
        m.Items[i] = m.Items[--m.Count];
        m.Epoch++;
        return it;
    }

    private static void KeepGive(Bench b, in InvItem it, int x, int y)
    {
        InventoryModel m = b.W.Model;
        m.Items[m.Count++] = it with { X = x, Y = y };
        m.Epoch++;
    }

    /// <summary>A locked item that left shows faintly in its place and goes back there once it is gained; one the player moved does
    /// not. Oracle: the moves the server was sent, by hand.</summary>
    private static void KeepReturns(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var props = new Dictionary<uint, (uint, ulong)> { [Sword] = (1, 7), [Copy] = (1, 7) };
        int saved = 0;
        w.GhostsSaved = () => saved++;
        GroupServer server = KeepStart(b, props);
        var icons = new InvIcon[8];

        // Given six locked items in their places
        // When the sword leaves the backpack
        // Then its place shows it, says its name and how to unlock it, and nothing is sent
        int before = w.EmitGhosts(icons);
        InvItem sword = KeepTake(b, Sword);
        server.Run(1f);
        int shown = w.EmitGhosts(icons);
        w.MouseMove(b.Cx(0), b.Cy(1));
        string tip = w._tip.Text;
        w.MouseMove(5000f, 5000f);
        check.Expect(before == 0 && shown == 1 && icons[0] is { CellsW: 1, CellsH: 3, Alpha: GhostAlpha } && w.GhostAt((int)icons[0].Oid).NameText == "Item"
                     && tip == $"Item\nThis place is locked for it. {UnlockHow}" && server.Sent.Count == 0 && saved == 1,
                     $"an empty place shows its item (before {before}, shown {shown}, saved {saved} times; '{tip}'; {server.Moves()})");

        // Given the sword gone
        // When it is gained and the server puts it in the first free cell
        // Then one move brings it back, and nothing is said
        KeepGive(b, sword, 9, 3);
        server.Run(2f);
        check.Expect(server.Moves() == "Move:65@0,0>0" && server.Strays == 0 && server.Said() == "" && w.EmitGhosts(icons) == 0,
                     $"a gained item goes back to its place ({server.Moves()}; '{server.Said()}')");

        // Given the sword in its place
        // When the player drags it elsewhere, by hand
        // Then it stays there; a Ctrl+click on it once it is worn takes it back to its place
        server.Clear();
        b.Drag(b.Cx(0), b.Cy(0), b.Cx(9), b.Cy(2));
        server.Run(30f);
        string dragged = server.Moves();
        InvItem worn = w.Model.Equipped[Slot("righthand")];
        w.Model.Equipped[Slot("righthand")] = KeepTake(b, Sword) with { X = -1, Y = -1 };
        server.Run(1f);
        b.Acts.Clear();
        w.MouseButton(true, 1, b.SlotX("righthand"), b.SlotY("righthand"), SdlKeymod.LCtrl); w.MouseButton(false, 1, b.SlotX("righthand"), b.SlotY("righthand"), SdlKeymod.LCtrl);
        bool direct = b.Acts.Count == 1 && b.Acts[0] == new InvAction(InvActKind.Unequip, Sword, X: 0, Y: 0);
        w.Model.Equipped[Slot("righthand")] = worn;
        KeepGive(b, sword, 0, 0);
        server.Run(1f);
        check.Expect(dragged == "Move:65@9,2>0" && direct, $"what the player moves stays ({dragged}), and a quick unequip names the waiting place ({Said(b.Acts)})");

        // Given the sword gone for good
        // When a copy with another id is gained, and before it an item that only shares the name
        // Then only the copy takes the place, and is its item from then on
        server.Clear();
        KeepTake(b, Sword);
        server.Run(1f);
        KeepGive(b, sword with { Oid = Gem }, 9, 0);
        server.Run(2f);
        string other = server.Moves();
        KeepGive(b, sword with { Oid = Copy }, 8, 0);
        server.Run(2f);
        check.Expect(other == "" && server.Moves() == $"Move:{Copy:x}@0,0>0" && w._sort.Places.ToArray().Any(h => h.Oid == Copy),
                     $"only an identical item takes a place ('{other}', {server.Moves()})");

        // Given what the places remember, saved
        // When another window reads it
        // Then it shows the same
        string text = w.GhostsText;
        var next = new InventoryWindow();
        next.LoadSort(w.HomesText, w.RolesText);
        next.LoadGhosts(text);
        bool same = next.GhostsText == text && text.Length > 0;
        next.LoadSort("", ""); next.LoadGhosts("");
        check.Expect(same && next.GhostsText == "", $"what the places remember reads back ('{text}')");
    }

    /// <summary>When nothing may be sent. Oracle: the moves the server was sent.</summary>
    private static void KeepWaits(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var props = new Dictionary<uint, (uint, ulong)>();
        GroupServer server = null!;
        InvItem sword = default;
        void Anew() { server = KeepStart(b, props); sword = KeepTake(b, Sword); server.Run(0.5f); }
        void Gain() { KeepGive(b, sword, 9, 3); server.Run(2f); }

        // Given the setting off, a server that denies moves, and a server that switched the setting off
        // When the sword is gained
        // Then nothing is sent
        bool knob = InventoryKnobs.SortReturn.V;
        Anew();
        InventoryKnobs.SortReturn.Set(false);
        w.Layout(1f, false, true, 4000, 4000);
        Gain();
        string off = server.Moves();
        InventoryKnobs.SortReturn.Set(knob);
        Anew();
        ServerPolicy.Apply("inventory.move.route=deny");
        w.Layout(1f, false, true, 4000, 4000);
        Gain();
        string denied = server.Moves();
        ServerPolicy.Clear();
        w.Layout(1f, false, true, 4000, 4000);
        check.Expect(off == "" && denied == "" && server.Said() == "", $"off, or denied by the server, nothing is sent ('{off}', '{denied}', '{server.Said()}')");

        // Given a sale or trade under way, single items being locked, a held page, and something in the place
        // When the sword is gained
        // Then it waits, and goes back once that is over
        foreach (string what in new[] { "trade", "locking", "held", "taken" })
        {
            Anew();
            bool busy = what == "trade";
            w.Trading = () => busy;
            if (what == "locking") w.StartLocking();
            if (what == "held") w.PressMovePage(loot: false);
            if (what == "taken") KeepGive(b, new InvItem { Oid = Gem, W = 1, H = 1 }, 0, 2);
            Gain();
            string waits = server.Moves();
            busy = false;
            w.EndLocking(); w.CancelHold();
            if (what == "taken") KeepTake(b, Gem);
            server.Run(2f);
            check.Expect(waits == "" && server.Moves() == "Move:65@0,0>0", $"{what}: a gained item waits its turn ('{waits}', then {server.Moves()})");
        }
        w.Trading = static () => false;

        // Given a script that gives and takes the sword once a second
        // When it does so for four minutes
        // Then three moves are sent, and the player is told once that the place pauses
        Anew();
        for (int i = 0; i < 240; i++)
        {
            if (w.Model.Find(Sword) >= 0) KeepTake(b, Sword);
            server.Run(0.2f);
            KeepGive(b, sword, 9, 3);
            server.Run(0.8f);
        }
        check.Expect(server.Sent.Count == 3 && server.Said() == "Item keeps coming and going, so it is left where it is for a few minutes.",
                     $"giving and taking in a loop is not answered in a loop ({server.Sent.Count} moves in four minutes; '{server.Said()}')");

        // Given the sword on its way back
        // When the player starts a sort, and the window closes
        // Then the sort is refused, and the move is seen through while the window is closed
        Anew();
        KeepGive(b, sword, 9, 3);
        for (int i = 0; i < 20 && !w.Returning; i++) server.Run(0.05f);
        SortPick(b, TagPage);
        bool refused = !w.Sorting && server.Said() == ItemsOnTheWay;
        w.Hide();
        bool flies = w.Returning;
        server.Run(1f);
        check.Expect(refused && flies && !w.Returning && server.Sent.Count == 1, $"one thing at a time (refused {refused}, in flight {flies}, {server.Sent.Count} sent; '{server.Said()}')");

        // Given the sword gone from page I and page III in view
        // When the server says the player acquired an item of another name, then one of that name, which lies on page I
        // Then page I is read for the second only, the sword goes back, and page III is in view again
        Anew();
        w.SetPage(2);
        server.Run(1f);
        w.Model.Stale();
        var asked = new List<int> { 2 };
        void Watch(float sec)
        {
            for (int i = 0; i < (int)(sec * 20f); i++)
            {
                server.Run(0.05f);
                if (w.Model.Selected == asked[^1]) continue;
                asked.Add(w.Model.Selected);
                if (w.Model.Selected == 0 && w.Model.Find(Sword) < 0) KeepGive(b, sword, 9, 3);
            }
        }
        w.ItemGained("Another");
        Watch(4f);
        int idle = asked.Count;
        w.ItemGained("Item");
        Watch(8f);
        string own = server.Moves();

        // Given a copy that took the sword's place in the backpack while page III was in view
        // When page I is read, and the sword the server no longer sends leaves the window a frame later
        // Then the copy goes to the place
        Anew();
        KeepGive(b, sword, 0, 0);
        w.SetPage(2);
        server.Run(1f);
        server.Clear();
        w.Model.Stale();
        props[Copy] = props[Sword] = (1, 7);
        w.ItemGained("Item");
        for (int i = 0; i < 40 && w.Model.Selected != 0; i++)
        {
            KeepGive(b, sword with { Oid = Copy }, 9, 3);
            server.Run(0.05f);
            KeepTake(b, w.Model.Selected == 0 ? Sword : Copy);
        }
        server.Run(4f);
        string late = server.Moves();
        check.Expect(late == $"Move:{Copy:x}@0,0>0", $"a page counts once what it held before is gone ({late})");
        check.Expect(idle == 1 && own == "Move:65@0,0>0" && asked.Count == 3 && asked[1] == 0 && asked[^1] == 2,
                     $"an acquired item is looked for (pages {string.Join(",", asked)}; {own})");
    }

    /// <summary>Which items are not sold. Oracle: by hand.</summary>
    private static void KeepSales(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        GroupServer server = KeepStart(b, new Dictionary<uint, (uint, ulong)> { [Copy] = (1, 7) });

        // Given a locked sword and a loose copy of it
        // When the sword is in its place, moved elsewhere, and worn
        // Then the sword is protected each time and the copy never
        InvItem sword = w.Info(Sword);
        KeepGive(b, sword with { Oid = Copy }, 9, 0);
        bool home = w.KeepsItem(Sword) && !w.KeepsItem(Copy);
        KeepTake(b, Sword); KeepGive(b, sword, 8, 9);
        bool moved = w.KeepsItem(Sword) && !w.KeepsItem(Copy);
        w.Model.Equipped[Slot("lefthand")] = KeepTake(b, Sword) with { X = -1, Y = -1 };
        bool worn = w.KeepsItem(Sword) && !w.KeepsItem(Copy);
        w.Model.Equipped[Slot("lefthand")] = new InvItem { Oid = InventoryModel.Invalid };
        check.Expect(home && moved && worn, $"a locked item is known wherever it is (in place {home}, moved {moved}, worn {worn})");

        // Given the sword gone, or a new login in which no page was read
        // When the copy is asked for
        // Then it is protected, as the one the place waits for
        bool stands = w.KeepsItem(Copy);
        KeepGive(b, sword, 0, 0);
        w.ForgetSort();
        bool login = w.KeepsItem(Copy) && w.KeepsItem(Sword);
        server.Run(0.5f);
        check.Expect(stands && login && !w.KeepsItem(Copy), $"a waiting place protects what may be its item (gone {stands}, new login {login}, met again {!w.KeepsItem(Copy)})");

        // Given a store open and single items being locked
        // When the player Shift+right-clicks a loose item, clicks the locked sword, and Shift+right-clicks that once they are done
        // Then the first sells nothing, the second unlocks the sword, and the third sells
        w.StoreOpen = static () => true;
        string mode = Store.StoreKnobs.QuickSell.V;
        Store.StoreKnobs.QuickSell.Set(Store.StoreKnobs.QuickSellShiftRight);
        SortPick(b, TagSingle);
        b.Acts.Clear();
        w.MouseButton(true, 3, b.Cx(9), b.Cy(0), SdlKeymod.Shift); w.MouseButton(false, 3, b.Cx(9), b.Cy(0), 0);
        string first = Said(b.Acts);
        GroupClick(b, b.Cx(0), b.Cy(0));
        bool open = !w.KeepsItem(Sword);
        w.EndLocking();
        b.Acts.Clear();
        w.MouseButton(true, 3, b.Cx(0), b.Cy(0), SdlKeymod.Shift); w.MouseButton(false, 3, b.Cx(0), b.Cy(0), 0);
        bool sells = b.Acts.Any(a => a is { Kind: InvActKind.Sell, Oid: Sword });
        Store.StoreKnobs.QuickSell.Set(mode);
        w.StoreOpen = static () => false;
        check.Expect(!first.Contains("Sell") && open && sells, $"items unlock with a store open (first '{first}', unlocked {open}, then sells {sells})");
    }
}
