using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    private const uint Mail = 0x601, Shield = 0x602, Ring = 0x603;   // not-an-offset: object ids
    /// <summary>The Move page button of the loot pane, from the pane's left edge.</summary>
    private const float LootMoveAt = 138f;

    /// <summary>The server's side of a group's moves: each is answered a tenth of a second later, and an item sent to a taken
    /// cell lands in another one, as the real server does.</summary>
    private sealed class GroupServer
    {
        private readonly Bench _b;
        private readonly long _step = Stopwatch.Frequency / 20;
        private InvAction? _asked;
        private long _due;
        public readonly List<(long At, InvAction A)> Sent = new();
        public readonly HashSet<uint> Refuses = new();
        public byte Answer;
        public bool Deaf;
        /// <summary>No two stacks are the same item to it.</summary>
        public bool KeepsApart;
        /// <summary>Moves that did not land on the cell they named.</summary>
        public int Strays;

        public GroupServer(Bench b)
        {
            _b = b;
            b.W.MoveAnswer = () => Answer;
            b.W.MovePace = static () => 500;
            b.W.Act = a =>
            {
                b.Acts.Add(a);
                if (a.Kind is not (InvActKind.Move or InvActKind.Take or InvActKind.Put or InvActKind.Merge)) return;
                Sent.Add((b.Now, a));
                _asked = a; _due = b.Now + 2 * _step; Answer = RustHost.InvAnswerNone;
            };
        }

        public void Run(float sec)
        {
            for (int i = 0; i < (int)MathF.Round(sec * 20f); i++)
            {
                _b.Now += _step;
                if (_asked is { } a && _b.Now >= _due && !Deaf) { _asked = null; Serve(a); }
                InventoryWindow w = _b.W;
                w.BagView(out int first, out int last);
                if (w.Model.Want(first, last, _b.Now, 0) is int want and >= 0) { w.Model.Ask(want, _b.Now); w.Model.Arrived(want); }
                if (w.Open) w.Tick(); else w.Settle();
            }
        }

        private void Serve(InvAction a)
        {
            InventoryWindow w = _b.W;
            if (a.Kind == InvActKind.Merge)
            {
                // As the real server: no answer to one it does not do; what the first cannot take stays in the other.
                int into = w.Model.Find(a.Oid), from = w.Model.Find(a.Other);
                if (KeepsApart || into < 0 || from < 0) return;
                int poured = Math.Min(w.Model.Items[from].Stack, SortStackMax - w.Model.Items[into].Stack);
                w.Model.Items[into].Stack += poured;
                if ((w.Model.Items[from].Stack -= poured) == 0) Remove(w.Model, a.Other);
                w.Model.Epoch++;
                return;
            }
            // As the real server: into a chest goes only what the player holds outside a bag.
            bool intoChest = a.Kind == InvActKind.Put && a.Other == LootChest;
            if (Refuses.Contains(a.Oid) || intoChest && w.Model.Find(a.Oid) < 0 && w.Loot.Find(a.Oid) < 0)
            {
                Answer = RustHost.InvAnswerRefused;
                return;
            }
            InvItem it = w.Info(a.Oid);
            Remove(_b.W.Model, a.Oid);
            Remove(_b.W.Loot, a.Oid);
            ItemGrid? to = a.Kind != InvActKind.Put ? _b.W.Model : _b.W.Loot.Oid == a.Other ? _b.W.Loot : null;
            if (to != null)
            {
                if (!to.Fits(a.X, a.Y, it.W, it.H, InventoryModel.Invalid, 6)) Strays++;
                to.Items[to.Count++] = it with { X = a.X, Y = a.Y };
                to.Epoch++;
            }
            Answer = RustHost.InvAnswerMoved;
        }

        private static void Remove(ItemGrid g, uint oid)
        {
            int i = g.Find(oid);
            if (i >= 0) { g.Items[i] = g.Items[--g.Count]; g.Epoch++; }
        }

        /// <summary>The moves sent, of kind <paramref name="kind"/> only when it is given.</summary>
        public string Moves(InvActKind? kind = null) => string.Join(" ", Sent.Where(s => kind == null || s.A.Kind == kind).Select(s => $"{s.A.Kind}:{s.A.Oid:x}@{s.A.X},{s.A.Y}>{s.A.Other:x}"));
        public string Said() => string.Join(" | ", _b.Acts.Where(a => a.Kind == InvActKind.Refused).Select(a => a.Text));
        public void Clear() { Sent.Clear(); _b.Acts.Clear(); Strays = 0; }
    }

    /// <summary>A chest of one page with mail (2x3) top left, a shield (2x2) beside it and a ring in the far corner.</summary>
    private static void GroupChest(Bench b, uint oid = LootChest)
    {
        LootModel l = b.W.Loot;
        l.Reset(oid, b.Now); l.Fresh[0] = true;
        l.Items[0] = new InvItem { Oid = Mail, X = 0, Y = 0, W = 2, H = 3 };
        l.Items[1] = new InvItem { Oid = Shield, X = 3, Y = 0, W = 2, H = 2 };
        l.Items[2] = new InvItem { Oid = Ring, X = 6, Y = 4, W = 1, H = 1 };
        l.Count = 3;
        b.W.Tick();
        b.W.X = 0f; b.W.Y = 0f;
    }

    private static void GroupClick(Bench b, float x, float y, int mods = 0)
    {
        b.W.MouseMove(x, y);
        b.W.MouseButton(true, 1, x, y, mods); b.W.MouseButton(false, 1, x, y, mods);
        b.Now += Stopwatch.Frequency;
    }

    private static float GroupLootX(Bench b, int x) => b.W.W + 6f + 33f * x + 10f;
    private static float GroupLootY(int y) => 30f + 33f * y + 10f;
    private static float GroupTabY(int page) => 234f + 33f * page + 16f;

    /// <summary>A page moves between a chest and the backpack with its layout kept, one move at a time, and what does not fit
    /// stays. Oracle: the cells written by hand below.</summary>
    private static void GroupPages(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        const float tabX = 353f;

        // Given an open chest with three items and an empty second backpack page
        // When the player presses Move page on the chest, turns to page II and clicks the cell in its middle
        // Then the three items arrive with the same places to one another, one move at a time and no two within half a second
        GroupChest(b);
        GroupClick(b, w.W + LootMoveAt, 12f);
        bool held = w.Holding;
        GroupClick(b, tabX, GroupTabY(1));
        bool turned = w.Holding && w.Page == 1;
        GroupClick(b, b.Cx(3), b.Cy(2));
        server.Run(4f);
        long gap = long.MaxValue;
        for (int i = 1; i < server.Sent.Count; i++) gap = Math.Min(gap, server.Sent[i].At - server.Sent[i - 1].At);
        check.Expect(held && turned && !w.Holding && server.Moves() == "Take:601@0,6>500 Take:602@3,6>500 Take:603@6,10>500",
                     $"a chest's page lands on page II with its layout (held {held}, turned {turned}; {server.Moves()})");
        check.Expect(gap >= Stopwatch.Frequency / 2 && server.Strays == 0 && !w.GroupsMoving && server.Said() == "",
                     $"one move at a time, half a second apart, and nothing is said when all moved (closest {gap / (double)Stopwatch.Frequency:0.00} s; '{server.Said()}')");

        // Given those items on page II and the chest empty
        // When the player presses the backpack's Move page and clicks the chest
        // Then they return to the places they had
        server.Clear();
        GroupClick(b, (w._movePage.X0 + w._movePage.X1) / 2f, (w._movePage.Y0 + w._movePage.Y1) / 2f);
        GroupClick(b, GroupLootX(b, 0), GroupLootY(0));
        server.Run(4f);
        check.Expect(server.Moves() == "Put:601@0,0>500 Put:602@3,0>500 Put:603@6,4>500" && server.Strays == 0,
                     $"and back into the chest where they were ({server.Moves()})");

        // Given a first backpack page with a sword, a helmet and more along its top
        // When the player puts the chest's page down on it
        // Then only the ring, whose cell is free, moves; the others stay in the chest and the player is told why
        server.Clear();
        w.SetPage(0);
        GroupClick(b, w.W + LootMoveAt, 12f);
        GroupClick(b, b.Cx(3), b.Cy(2));
        server.Run(4f);
        check.Expect(server.Moves() == "Take:603@6,4>500" && w.Loot.Count == 2 && server.Said() == "1 moved, 2 stayed: no free place there.",
                     $"items whose places are taken stay ({server.Moves()}; '{server.Said()}')");

        // Given a held page
        // When every place under it is taken
        // Then nothing moves and the page stays held; Escape lets it go
        server.Clear();
        GroupClick(b, w.W + LootMoveAt, 12f);
        w.Model.Items[w.Model.Count++] = new InvItem { Oid = Gem, X = 0, Y = 0, W = 10, H = 6 };
        GroupClick(b, b.Cx(3), b.Cy(2));
        bool still = w.Holding;
        w.Model.Count--;
        bool esc = w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        check.Expect(still && esc && !w.Holding && w.Open && w.LootShown && server.Sent.Count == 0 && server.Said() == "None of them fit there.",
                     $"a drop where nothing fits keeps the page held, Escape lets go (held {still}, esc {esc}; '{server.Said()}')");
    }

    /// <summary>A box round items picks up those alone, and a group goes into and out of a closed bag whose contents are
    /// known. Oracle: the cells written by hand below.</summary>
    private static void GroupBags(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);

        // Given a potion, a bag and a belt side by side on the backpack's first row
        // When the player drags a box round them from the empty cell beside, then drags one of them onto the chest
        // Then the three go there and keep their order, and the rest of the page stays
        GroupChest(b);
        w.Loot.Count = 0;
        w.MouseButton(true, 1, b.Cx(8), b.Cy(0), 0);
        w.MouseMove(b.Cx(4), b.Cy(0)); w.MouseButton(false, 1, b.Cx(4), b.Cy(0), 0);
        int picked = w._pickedCount;
        w.MouseButton(true, 1, b.Cx(4), b.Cy(0), 0);
        w.MouseMove(GroupLootX(b, 0), GroupLootY(1));
        bool held = w.Holding;
        w.MouseButton(false, 1, GroupLootX(b, 0), GroupLootY(1), 0);
        server.Run(4f);
        check.Expect(picked == 3 && held && server.Moves() == "Put:6a@0,1>500 Put:6b@1,1>500 Put:6d@3,1>500" && w.Model.Count == 3,
                     $"a box round three items moves the three (picked {picked}, held {held}; {server.Moves()})");

        // Given a bag never opened since login
        // When the player puts a held page down on it
        // Then nothing moves: its free places are not known
        w.Model.Items[w.Model.Count++] = new InvItem { Oid = Bag, X = 5, Y = 0, W = 2, H = 2, Container = true };
        GroupChest(b);
        server.Clear();
        GroupClick(b, w.W + LootMoveAt, 12f);
        GroupClick(b, b.Cx(5), b.Cy(0));
        check.Expect(w.Holding && server.Sent.Count == 0 && server.Said() == BagUnknown, $"a bag never opened takes no group ('{server.Said()}')");
        w.CancelHold();

        // Given the bag opened once, with a gem where the mail would go, and closed by opening the chest
        // When the player puts the chest's page down on the closed bag
        // Then the shield and the ring go into it at their places, and the mail stays
        w.Loot.Reset(Bag, b.Now); w.Loot.IsItem = true; w.Loot.Fresh[0] = true;
        w.Loot.Items[0] = new InvItem { Oid = Gem, X = 1, Y = 1, W = 1, H = 1 };
        w.Loot.Count = 1;
        w.Tick();
        GroupChest(b);
        server.Clear();
        GroupClick(b, w.W + LootMoveAt, 12f);
        GroupClick(b, b.Cx(5), b.Cy(0));
        server.Run(4f);
        check.Expect(server.Moves() == "Put:602@3,0>6b Put:603@6,4>6b" && w.Loot.Count == 1 && server.Said() == "2 moved, 1 stayed: no free place there.",
                     $"a closed bag takes what fits beside what it held ({server.Moves()}; '{server.Said()}')");

        // Given that bag, closed, now with the gem, the shield and the ring
        // When the player shift-clicks it and puts it down on the empty chest
        // Then all three come out at their places in the bag, each by way of the backpack, which keeps none
        w.Loot.Count = 0; w.Loot.Epoch++;
        int pack = w.Model.Count;
        server.Clear();
        GroupClick(b, b.Cx(5), b.Cy(0), SdlKeymod.Shift);
        bool lifted = w.Holding;
        GroupClick(b, GroupLootX(b, 3), GroupLootY(2));
        server.Run(6f);
        check.Expect(lifted && server.Moves(InvActKind.Put) == "Put:602@3,0>500 Put:c9@1,1>500 Put:603@6,4>500" && server.Sent.Count == 6
                     && w._bags.Of(Bag).Length == 0 && w.Model.Count == pack && server.Said() == "",
                     $"shift-click empties a closed bag into the chest (lifted {lifted}; {server.Moves()}; {w._bags.Of(Bag).Length} left, backpack {pack} -> {w.Model.Count}; '{server.Said()}')");

        // Given a group of a closed bag on its way into a chest, with one item in the backpack
        // When the chest closes
        // Then that item goes back to its place in the bag
        w.Loot.Reset(Bag, b.Now); w.Loot.IsItem = true; w.Loot.Fresh[0] = true;
        w.Loot.Items[0] = new InvItem { Oid = Gem, X = 1, Y = 1, W = 1, H = 1 };
        w.Loot.Items[1] = new InvItem { Oid = Ring, X = 6, Y = 4, W = 1, H = 1 };
        w.Loot.Count = 2;
        w.Tick();
        GroupChest(b);
        w.Loot.Count = 0;
        server.Clear();
        GroupClick(b, b.Cx(5), b.Cy(0), SdlKeymod.Shift);
        GroupClick(b, GroupLootX(b, 3), GroupLootY(2));
        server.Run(0.3f);
        bool out1 = w.Model.Find(Gem) >= 0;
        w.Loot.Reset(InventoryModel.Invalid, b.Now);
        server.Run(3f);
        check.Expect(out1 && server.Moves(InvActKind.Put) == "Put:c9@1,1>6b" && w._bags.Of(Bag).Length == 2 && w.Model.Find(Gem) < 0 && !w.GroupsMoving
                     && server.Said() == "0 moved, 2 stayed: the container closed.",
                     $"a chest closed midway sends the item in the backpack home (out {out1}; {server.Moves()}; {w._bags.Of(Bag).Length} in the bag; '{server.Said()}')");
    }

    /// <summary>The bag, open and then closed by the chest opening, holds <paramref name="items"/>.</summary>
    private static void GroupBag(Bench b, params InvItem[] items)
    {
        LootModel l = b.W.Loot;
        l.Reset(Bag, b.Now); l.IsItem = true; l.Fresh[0] = true;
        items.CopyTo(l.Items, 0);
        l.Count = items.Length;
        b.W.Tick();
        GroupChest(b);
    }

    /// <summary>A move cut short in flight: what is known of a closed bag stays right, or the bag is forgotten. Oracle: where
    /// the stand-in server left each item.</summary>
    private static void GroupCuts(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        var gem = new InvItem { Oid = Gem, X = 1, Y = 1, W = 1, H = 1 };
        var potions = new InvItem { Oid = Gem, X = 6, Y = 0, W = 1, H = 1, BaseId = 49, Stackable = true, Stack = 5 };
        void Pack() { GroupClick(b, w.W + LootMoveAt, 12f); GroupClick(b, b.Cx(5), b.Cy(0)); }

        // Given a chest's page on its way into a closed bag, its first item not answered yet
        // When the player presses Escape
        // Then that item is seen into the bag, no other follows, and a second Escape is free to close the chest
        GroupBag(b);
        Pack();
        server.Run(0.05f);
        bool esc = w.Key(0x1B), again = w.StopGroups();   // not-an-offset: SDLK_ESCAPE
        server.Run(2f);
        check.Expect(esc && !again && server.Sent.Count == 1 && w._bags.Of(Bag).Length == 1 && w._bags.Of(Bag)[0].Oid == Mail && server.Said() == "Stopped: 1 of 3 moved.",
                     $"a stop sees the move in flight through (esc {esc}, again {again}; {server.Moves()}; {w._bags.Of(Bag).Length} in the bag; '{server.Said()}')");

        // Given a group of a closed bag on its way into a chest, one item in the backpack
        // When the inventory window closes
        // Then that item still goes back to its place in the bag
        GroupBag(b, gem);
        w.Loot.Count = 0;
        server.Clear();
        GroupClick(b, b.Cx(5), b.Cy(0), SdlKeymod.Shift);
        GroupClick(b, GroupLootX(b, 3), GroupLootY(2));
        server.Run(0.3f);
        bool out1 = w.Model.Find(Gem) >= 0;
        w.Hide();
        server.Run(2f);
        check.Expect(out1 && server.Moves(InvActKind.Put) == "Put:c9@1,1>6b" && w._bags.Of(Bag).Length == 1 && w.Model.Find(Gem) < 0 && !w.GroupsMoving,
                     $"a closed window still sends the item home (out {out1}; {server.Moves()}; {w._bags.Of(Bag).Length} in the bag)");
        w.Show();

        // Given a closed bag with a stack of potions, and a chest with more of the same
        // When the chest's page goes into the bag
        // Then the bag has to be opened again: the server may have made one stack of the two
        GroupBag(b, potions);
        w.Loot.Items[0] = potions with { Oid = Ring, X = 0 }; w.Loot.Count = 1;
        server.Clear();
        Pack();
        server.Run(2f);
        check.Expect(server.Moves() == "Put:603@0,0>6b" && !w._bags.Knows(Bag), $"a stack that may have joined another leaves the bag unknown ({server.Moves()})");

        // Given a bag whose contents are known, and an open one
        // When the player moves an item into it by hand and it closes at once, and later when it stays open
        // Then it is not known at first, and known again once it has shown what came of the move
        GroupBag(b, gem);
        bool before = w._bags.Knows(Bag);
        w.Loot.Reset(Bag, b.Now); w.Loot.IsItem = true; w.Loot.Fresh[0] = true; w.Loot.Count = 0;
        w.MarkPending(new InvAction(InvActKind.Put, Belt, X: 0, Y: 0, Other: Bag));
        w.Tick();
        bool at = w._bags.Knows(Bag);
        server.Run(1.2f);
        check.Expect(before && !at && w._bags.Knows(Bag), $"a move by hand leaves an open bag unknown until it settles (before {before}, at once {at}, later {w._bags.Knows(Bag)})");

        // Given a known bag
        // When it leaves the backpack
        // Then it is not known any more
        w.Loot.Reset(InventoryModel.Invalid, b.Now);
        int i = w.Model.Find(Bag);
        InvItem bag = w.Model.Items[i];
        w.Model.Items[i] = w.Model.Items[--w.Model.Count]; w.Model.Epoch++;
        w.Tick();
        w.Model.Items[w.Model.Count++] = bag; w.Model.Epoch++;
        check.Expect(!w._bags.Knows(Bag), "a bag that left the backpack is not known when it comes back");

        // Given a server that never answers
        // When a page goes into a closed bag
        // Then the queue gives up, and the bag has to be opened again
        GroupBag(b, gem);
        w.Loot.Count = 1; w.Loot.Items[0] = new InvItem { Oid = Ring, X = 6, Y = 4, W = 1, H = 1 };
        server.Clear();
        server.Deaf = true;
        Pack();
        server.Run(22f);
        check.Expect(server.Sent.Count == 1 && !w.GroupsMoving && !w._bags.Knows(Bag), $"an unanswered move leaves the bag unknown ({server.Sent.Count} sent)");
    }

    /// <summary>Items picked with a box: only where they were picked, and only until Escape. Oracle: the stock drag, which moves
    /// the one item under the pointer.</summary>
    private static void GroupPicks(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        void Box()
        {
            w.MouseButton(true, 1, b.Cx(8), b.Cy(0), 0);
            w.MouseMove(b.Cx(4), b.Cy(0)); w.MouseButton(false, 1, b.Cx(4), b.Cy(0), 0);
        }

        // Given a potion, a bag and a belt side by side, and an open chest with a mail and a shield
        // When the player drags with Alt from the potion to the belt, and then from the mail to the shield
        // Then each time a box picks what it touches; no item is lifted, moved or locked
        GroupChest(b);
        b.Acts.Clear();
        w.MouseButton(true, 1, b.Cx(4), b.Cy(0), SdlKeymod.LAlt); w.MouseMove(b.Cx(7), b.Cy(0));
        bool boxes = w._band && !w.Carrying;
        w.MouseButton(false, 1, b.Cx(7), b.Cy(0), SdlKeymod.LAlt);
        int here = w._pickedCount;
        w.MouseButton(true, 1, GroupLootX(b, 0), GroupLootY(0), SdlKeymod.LAlt); w.MouseMove(GroupLootX(b, 3), GroupLootY(0));
        w.MouseButton(false, 1, GroupLootX(b, 3), GroupLootY(0), SdlKeymod.LAlt);
        check.Expect(boxes && here == 3 && w._pickedCount == 2 && w._pickedLoot && !w.Carrying && w._sort.HomeCount == 0 && b.Acts.Count == 0,
                     $"with Alt a box starts on an item (box {boxes}, picked {here} and {w._pickedCount}, locked {w._sort.HomeCount}; {Said(b.Acts)})");

        // Given three items picked with a box, one of which has since gone into the open chest
        // When the player drags that one
        // Then it alone moves, and the others stay
        GroupChest(b);
        Box();
        int picked = w._pickedCount, at = w.Model.Find(Potion);
        w.Loot.Items[0] = w.Model.Items[at] with { X = 0, Y = 0 }; w.Loot.Count = 1;
        w.Model.Items[at] = w.Model.Items[--w.Model.Count];
        b.Drag(GroupLootX(b, 0), GroupLootY(0), b.Cx(4), b.Cy(3));
        check.Expect(picked == 3 && !w.Holding && b.Acts.Count == 1 && b.Acts[0] is { Kind: InvActKind.Take, Oid: Potion },
                     $"a picked item that moved on drags alone (picked {picked}; {Said(b.Acts)})");

        // Given a worn helmet that was picked with a box while it was in the backpack
        // When the player drags it off its slot
        // Then it is taken off, and nothing else moves
        Box();
        w._picked[w._pickedCount++] = WornHelm;
        b.Drag(b.SlotX("head"), b.SlotY("head"), b.Cx(8), b.Cy(3));
        check.Expect(b.Acts.Count == 1 && b.Acts[0] is { Kind: InvActKind.Unequip, Oid: WornHelm }, $"a worn item drags alone ({Said(b.Acts)})");

        // Given a box being dragged beside an open chest
        // When the player presses Escape
        // Then the box ends with nothing picked, and the chest and the window stay open
        b.Acts.Clear();
        w.MouseButton(true, 1, b.Cx(9), b.Cy(5), 0);
        w.MouseMove(b.Cx(4), b.Cy(0));
        bool mid = w.MidGesture, esc = w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        w.MouseButton(false, 1, b.Cx(4), b.Cy(0), 0);
        check.Expect(mid && esc && !w.MidGesture && w._pickedCount == 0 && w.Open && w.LootShown && b.Acts.Count == 0,
                     $"Escape ends the box alone (mid {mid}, esc {esc}; {Said(b.Acts)})");
    }

    /// <summary>What ends or refuses a group's moves. Oracle: the server's own rules, as each Given states them.</summary>
    private static void GroupEnds(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        var server = new GroupServer(b);
        void MoveChest(int page) { w.SetPage(page); server.Run(0.1f); GroupClick(b, w.W + LootMoveAt, 12f); GroupClick(b, b.Cx(3), b.Cy(2)); }

        // Given a shield the server lets nobody move
        // When a page with it moves
        // Then the other items still do, and the player is told
        GroupChest(b);
        server.Refuses.Add(Shield);
        MoveChest(1);
        server.Run(4f);
        check.Expect(server.Sent.Count == 3 && w.Loot.Count == 1 && server.Said() == "2 moved, 1 stayed: refused by the server.",
                     $"a refused item does not hold up the rest ({server.Moves()}; '{server.Said()}')");
        server.Refuses.Clear();

        // Given a page on its way
        // When the player presses Escape after the first move
        // Then no more are sent, and the window and the chest stay open
        GroupChest(b);
        server.Clear();
        MoveChest(2);
        server.Run(0.3f);
        bool esc = w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        server.Run(3f);
        check.Expect(esc && server.Sent.Count == 1 && !w.GroupsMoving && w.Open && w.LootShown && server.Said() == "Stopped: 1 of 3 moved.",
                     $"Escape stops the moves ({server.Sent.Count} sent; '{server.Said()}')");

        // Given a page on its way out of a chest
        // When the chest closes
        // Then the moves stop
        GroupChest(b);
        server.Clear();
        MoveChest(3);
        server.Run(0.3f);
        w.Loot.Reset(InventoryModel.Invalid, b.Now);
        server.Run(3f);
        check.Expect(server.Sent.Count == 1 && !w.GroupsMoving && server.Said().EndsWith("the container closed."),
                     $"a closed chest stops the moves ({server.Sent.Count} sent; '{server.Said()}')");

        // Given a server that answers nothing
        // When a page moves
        // Then the queue gives up after one move rather than sending the rest
        GroupChest(b);
        server.Clear();
        server.Deaf = true;
        MoveChest(4);
        server.Run(15f);
        bool waits = w.GroupsMoving;
        server.Run(10f);
        check.Expect(waits && server.Sent.Count == 1 && !w.GroupsMoving && server.Said().EndsWith("the server does not answer."),
                     $"an unanswering server is asked once (waits {waits}; {server.Sent.Count} sent; '{server.Said()}')");
        server.Deaf = false;

        // Given a held page
        // When the player clicks in the world, then right-clicks in the window
        // Then the world gets the first click with the page still held, and the second lets it go
        GroupChest(b);
        server.Clear();
        GroupClick(b, w.W + LootMoveAt, 12f);
        bool world = !w.MouseButton(true, 1, 3000f, 3000f, 0) && w.Holding;
        bool right = w.MouseButton(true, 3, b.Cx(9), b.Cy(5), 0) && w.MouseButton(false, 3, b.Cx(9), b.Cy(5), 0) && !w.Holding;
        check.Expect(world && right && b.Acts.Count == 0, $"a held page does not catch the world's clicks (world {world}, right {right}; {Said(b.Acts)})");

        // Given the setting off
        // When the player presses where the button was, or drags a box
        // Then nothing is picked up
        bool knob = InventoryKnobs.MovePage.V;
        try
        {
            InventoryKnobs.MovePage.SetTransient(false);
            w.Layout(1f, false, true, 4000, 4000);
            w.X = 0f; w.Y = 0f;
            GroupClick(b, w.W + LootMoveAt, 12f);
            w.MouseButton(true, 1, b.Cx(9), b.Cy(5), 0); w.MouseMove(b.Cx(0), b.Cy(0)); w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            check.Expect(!w.Holding && !w._movePage.On && w._pickedCount == 0, "with inventory.movepage off nothing is picked up");
        }
        finally { InventoryKnobs.MovePage.SetTransient(knob); w.Layout(1f, false, true, 4000, 4000); }
    }
}
