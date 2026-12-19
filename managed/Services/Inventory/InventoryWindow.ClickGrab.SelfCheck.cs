using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Engine;
using CX.Framework;
using CX.Services.Nui;
using CX.Ui;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    /// <summary>Off-device: <c>inventory.clickgrab</c> one-click item pickup and click-to-place, hold-drag coexistence,
    /// double-clicks, cancel paths, single-click quick-sell precedence, and popup carry-window routing through
    /// <see cref="UiHost"/> / <see cref="UiInputService"/>.</summary>
    private static void ClickGrabCheck(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        List<InvAction> acts = b.Acts;
        bool wasClickGrab = InventoryKnobs.ClickGrab.V;
        try
        {
            // Default on (vanilla parity): disabling inventory.clickgrab prevents sticky carry.
            check.Expect(InventoryKnobs.ClickGrab.V && w.ClickGrab,
                         "inventory.clickgrab defaults on for vanilla parity");

            InventoryKnobs.ClickGrab.SetTransient(false);
            w.Layout(1f, false, true, 4000, 4000);
            w.X = 0f; w.Y = 0f;
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(1), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(1), 0);
            check.Expect(!w.ClickGrab && !w.Dragging && !w.StickyDragging && acts.Count == 0,
                         "clickgrab off: single click neither grabs nor sends an action");

            // Enabling inventory.clickgrab propagates on Layout.
            InventoryKnobs.ClickGrab.SetTransient(true);
            w.Layout(1f, false, true, 4000, 4000);
            w.X = 0f; w.Y = 0f;
            check.Expect(w.ClickGrab, "inventory.clickgrab on enables one-click grab on Layout");

            // Backpack item: click once to grab, move with button up, click again to place, release eaten cleanly.
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(1), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(1), 0);
            bool hasIcon0 = w.DragIcon(out InvIcon icon0);
            bool grabbed = w.Dragging && w.StickyDragging && hasIcon0 && icon0.Oid == Sword;
            w.MouseMove(b.Cx(8), b.Cy(1));
            bool tracked = w.DragIcon(out InvIcon icon1) && icon1.X > icon0.X;
            bool downConsumed = w.MouseButton(true, 1, b.Cx(8), b.Cy(1), 0);
            bool upConsumed = w.MouseButton(false, 1, b.Cx(8), b.Cy(1), 0);
            check.Expect(grabbed && tracked && downConsumed && upConsumed && !w.Dragging && !w.StickyDragging
                         && acts.Count == 1 && acts[0] == new InvAction(InvActKind.Move, Sword, X: 8, Y: 0),
                         $"click-grab moves sword with two clicks keeping grab offset ({grabbed},{tracked},{downConsumed},{upConsumed},{Said(acts)})");

            // Hold-and-drag still drops on release when clickgrab is enabled.
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseMove(b.Cx(8), b.Cy(0));
            bool holdDrag = w.Dragging && !w.StickyDragging;
            w.MouseButton(false, 1, b.Cx(8), b.Cy(0), 0);
            check.Expect(holdDrag && !w.Dragging && !w.StickyDragging
                         && acts.Count == 1 && acts[0] == new InvAction(InvActKind.Move, Sword, X: 8, Y: 0),
                         $"hold-and-drag still drops immediately on release with clickgrab on ({holdDrag},{Said(acts)})");

            // Equip, unequip, tab drop, loot take/put, and world drop via one-click grab.
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(2), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(2), b.Cy(0), 0);
            w.MouseMove(b.SlotX("head"), b.SlotY("head"));
            w.MouseButton(true, 1, b.SlotX("head"), b.SlotY("head"), 0);
            w.MouseButton(false, 1, b.SlotX("head"), b.SlotY("head"), 0);
            check.Expect(acts.Count == 1 && acts[0] == new InvAction(InvActKind.Equip, Helm, 0x1),
                         $"click-grab equips helmet onto head slot ({Said(acts)})");

            acts.Clear();
            w.MouseButton(true, 1, b.SlotX("head"), b.SlotY("head"), 0);
            w.MouseButton(false, 1, b.SlotX("head"), b.SlotY("head"), 0);
            w.MouseMove(b.Cx(8), b.Cy(3));
            w.MouseButton(true, 1, b.Cx(8), b.Cy(3), 0);
            w.MouseButton(false, 1, b.Cx(8), b.Cy(3), 0);
            check.Expect(acts.Count == 1 && acts[0] == new InvAction(InvActKind.Unequip, WornHelm, X: 8, Y: 3),
                         $"click-grab unequips worn helmet to backpack cell ({Said(acts)})");

            float tabX = (6f + 330f + 4f + 13f) * w.S;
            float tabY2 = (234f + 33f * 2 + 16f) * w.S;
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(3), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(3), 0);
            w.MouseMove(tabX, tabY2);
            w.MouseButton(true, 1, tabX, tabY2, 0);
            w.MouseButton(false, 1, tabX, tabY2, 0);
            check.Expect(acts.Count == 1 && acts[0] == new InvAction(InvActKind.Move, Dagger, X: 0, Y: 16),
                         $"click-grab onto tab III places dagger in page 3's first free cell ({Said(acts)})");

            // Loot take & put via click-grab.
            LootModel l = w.Loot;
            l.Reset(LootChest, b.Now); l.Pages = 1; l.Fresh[0] = true;
            l.Items[0] = new InvItem { Oid = Gem, X = 0, Y = 0, W = 1, H = 1, BaseId = 30 };
            l.Count = 1;
            float lx = w.X + w.W + (6f + 10f) * w.S, ly = w.Y + (30f + 10f) * w.S;
            acts.Clear();
            w.MouseButton(true, 1, lx, ly, 0);
            w.MouseButton(false, 1, lx, ly, 0);
            w.MouseMove(b.Cx(8), b.Cy(4));
            w.MouseButton(true, 1, b.Cx(8), b.Cy(4), 0);
            w.MouseButton(false, 1, b.Cx(8), b.Cy(4), 0);
            check.Expect(acts.Count == 1 && acts[0] == new InvAction(InvActKind.Take, Gem, X: 8, Y: 4, Other: LootChest),
                         $"click-grab takes loot item into backpack cell ({Said(acts)})");

            acts.Clear();
            w.MouseButton(true, 1, b.Cx(4), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(4), b.Cy(0), 0);
            w.MouseMove(lx + 66f * w.S, ly + 66f * w.S);
            w.MouseButton(true, 1, lx + 66f * w.S, ly + 66f * w.S, 0);
            w.MouseButton(false, 1, lx + 66f * w.S, ly + 66f * w.S, 0);
            check.Expect(acts.Count == 1 && acts[0] == new InvAction(InvActKind.Put, Potion, X: 2, Y: 2, Other: LootChest),
                         $"click-grab puts backpack potion into loot cell ({Said(acts)})");

            // Double-click with clickgrab on: bag opens, cast-spell potion aims, loot item takes, normal sword puts down.
            b.DoubleClick(b.Cx(5), b.Cy(0), Stopwatch.Frequency / 10);
            check.Expect(!w.Dragging && acts.Count == 1 && acts[0].Kind == InvActKind.Use && acts[0].Oid == Bag,
                         $"clickgrab double-click on bag cancels carry and opens it ({Said(acts)})");

            b.DoubleClick(b.Cx(4), b.Cy(0), Stopwatch.Frequency / 10);
            check.Expect(!w.Dragging && acts.Count == 1 && acts[0].Kind == InvActKind.Aim && acts[0].Oid == Potion,
                         $"clickgrab double-click on potion cancels carry and raises target cursor ({Said(acts)})");

            b.DoubleClick(lx, ly, Stopwatch.Frequency / 10);
            check.Expect(!w.Dragging && acts.Count == 1 && acts[0] == new InvAction(InvActKind.Take, Gem, X: AutoCell, Y: AutoCell, Other: LootChest),
                         $"clickgrab double-click on loot gem cancels carry and takes auto ({Said(acts)})");

            b.DoubleClick(b.Cx(0), b.Cy(0), Stopwatch.Frequency / 10);
            check.Expect(!w.Dragging && acts.Count == 0,
                         $"clickgrab double-click on normal sword puts it down cleanly ({Said(acts)})");

            // World drop outside window: motion outside passes to engine, second click drops.
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            bool outsideMotionConsumed = w.MouseMove(5000f, 5000f);
            bool outsideClickConsumed = w.MouseButton(true, 1, 5000f, 5000f, 0);
            bool outsideReleaseConsumed = w.MouseButton(false, 1, 5000f, 5000f, 0);
            check.Expect(!outsideMotionConsumed && outsideClickConsumed && outsideReleaseConsumed && !w.Dragging
                         && acts.Count == 1 && acts[0] == new InvAction(InvActKind.Drop, Sword, 0, 5000, 5000),
                         $"click-grab outside window leaves motion to engine and drops on second click ({outsideMotionConsumed},{outsideClickConsumed},{outsideReleaseConsumed},{Said(acts)})");

            // Cancel paths: click same cell, click title bar, right-click (no radial), Escape, focus loss, ghost item,
            // knob toggle off, loot close, item vanish, targeting activation.
            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0, clicks: 1);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            check.Expect(!w.Dragging && acts.Count == 0, "slow second click on same cell puts item down without action");

            float oldX = w.X, oldY = w.Y;
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(true, 1, w.X + 40f * w.S, w.Y + 10f * w.S, 0);
            w.MouseMove(w.X + 100f, w.Y + 50f);
            w.MouseButton(false, 1, w.X + 100f, w.Y + 50f, 0);
            check.Expect(!w.Dragging && !w.Moving && w.X == oldX && w.Y == oldY && acts.Count == 0,
                         "clicking title bar while carrying puts item down without moving the window");

            acts.Clear();
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            bool rDown = w.MouseButton(true, 3, b.Cx(0), b.Cy(0), 0);
            bool rUp = w.MouseButton(false, 3, b.Cx(0), b.Cy(0), 0);
            check.Expect(rDown && rUp && !w.Dragging && acts.Count == 0,
                         $"right-click while carrying cancels carry cleanly without opening radial ({rDown},{rUp},{Said(acts)})");

            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            bool escConsumed = w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
            check.Expect(escConsumed && !w.Dragging && w.Open && w.LootShown && acts.Count == 0,
                         "Escape while carrying cancels carry and keeps window and container open");

            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            w.CancelGestures();
            check.Expect(!w.Dragging && !w.StickyDragging, "focus loss cancels sticky carry");

            // Ghost item cannot be sticky-grabbed.
            w.Model.Items[0].Ghost = true;
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            bool ghostBlocked = !w.Dragging && !w.StickyDragging;
            w.Model.Items[0].Ghost = false;
            check.Expect(ghostBlocked, "ghosted item cannot be picked up with click-grab");

            // Toggling clickgrab off or closing loot or item vanishing or targeting cancels active sticky carry.
            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            InventoryKnobs.ClickGrab.SetTransient(false);
            w.Layout(1f, false, true, 4000, 4000);
            bool cancelledOnKnobOff = !w.Dragging && !w.StickyDragging;
            InventoryKnobs.ClickGrab.SetTransient(true);
            w.Layout(1f, false, true, 4000, 4000);
            w.X = 0f; w.Y = 0f;

            w.MouseButton(true, 1, lx, ly, 0);
            w.MouseButton(false, 1, lx, ly, 0);
            bool lootGrabbed = w.StickyDragging;
            l.Reset(InventoryModel.Invalid, b.Now);
            w.Tick();
            bool cancelledOnLootClose = lootGrabbed && !w.StickyDragging;

            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            bool targeting = true;
            w.Targeting = () => targeting;
            w.Tick();
            bool cancelledOnTarget = !w.StickyDragging;
            targeting = false;
            w.Targeting = static () => false;

            w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
            w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
            uint savedOid = w.Model.Items[0].Oid;
            w.Model.Items[0].Oid = 9999;
            w.Tick();
            bool cancelledOnVanish = !w.StickyDragging;
            w.Model.Items[0].Oid = savedOid;

            check.Expect(cancelledOnKnobOff && cancelledOnLootClose && cancelledOnTarget && cancelledOnVanish,
                         $"safety cancels clear sticky carry (knobOff={cancelledOnKnobOff}, lootClose={cancelledOnLootClose}, target={cancelledOnTarget}, vanish={cancelledOnVanish})");

            // Interaction with StoreKnobs.QuickSellClick: single-click quick-sell sells without entering sticky carry,
            // while containers and Alt+click still sticky-grab and dragging still moves.
            bool wasStoreEn = Store.StoreKnobs.Enabled.V, wasGuard = Store.StoreKnobs.GuardEquipped.V;
            string wasSell = Store.StoreKnobs.QuickSell.V;
            var savedStoreOpen = w.StoreOpen;
            try
            {
                w.StoreOpen = static () => true;
                Store.StoreKnobs.Enabled.SetTransient(true);
                Store.StoreKnobs.GuardEquipped.SetTransient(true);
                Store.StoreKnobs.QuickSell.SetTransient(Store.StoreKnobs.QuickSellClick);

                acts.Clear();
                w.MouseButton(true, 1, b.Cx(0), b.Cy(0), 0);
                w.MouseButton(false, 1, b.Cx(0), b.Cy(0), 0);
                check.Expect(!w.StickyDragging && acts.Count == 1 && acts[0] == new InvAction(InvActKind.Sell, Sword),
                             $"quick-sell click mode sells without entering sticky carry ({w.StickyDragging},{Said(acts)})");

                acts.Clear();
                w.MouseButton(true, 1, b.SlotX("head"), b.SlotY("head"), 0);
                w.MouseButton(false, 1, b.SlotX("head"), b.SlotY("head"), 0);
                check.Expect(!w.StickyDragging && acts.Count == 1 && acts[0].Kind == InvActKind.Refused,
                             $"quick-sell click refusal on equipped item does not enter sticky carry ({w.StickyDragging},{Said(acts)})");

                acts.Clear();
                w.MouseButton(true, 1, b.Cx(5), b.Cy(0), 0);
                w.MouseButton(false, 1, b.Cx(5), b.Cy(0), 0);
                bool bagStillGrabs = w.StickyDragging && acts.Count == 0;
                w.CancelGestures();

                acts.Clear();
                w.MouseButton(true, 1, b.Cx(0), b.Cy(0), SdlKeymod.LAlt);
                w.MouseButton(false, 1, b.Cx(0), b.Cy(0), SdlKeymod.LAlt);
                bool altStillGrabs = w.StickyDragging && acts.Count == 0;
                w.CancelGestures();

                check.Expect(bagStillGrabs && altStillGrabs,
                             $"quick-sell click mode still lets containers and Alt+click sticky-grab (bag={bagStillGrabs}, alt={altStillGrabs})");
            }
            finally
            {
                Store.StoreKnobs.Enabled.SetTransient(wasStoreEn);
                Store.StoreKnobs.GuardEquipped.SetTransient(wasGuard);
                Store.StoreKnobs.QuickSell.SetTransient(wasSell);
                w.StoreOpen = savedStoreOpen;
            }

            // Full UiHost + UiInputService routing with NewWindow + NewCarryWindow:
            // - click 1 grabs and raises carry.SuppressChords
            // - motion tracks across higher-Z CX windows and NUI
            // - click 2 outside over vanilla GUI (store/barter/quickbar) beats engine GUI, drops, and swallows release
            // - right-click outside cancels and swallows release
            // - Escape cancels carry before closing an overlapping NUI window
            UiHost.Alone(() =>
            {
                var iw = new InventoryWindow();
                var iacts = new List<InvAction>();
                iw.Act = iacts.Add;
                iw.Word = static _ => "?";
                iw.Model.Items[0] = new InvItem { Oid = Sword, X = 0, Y = 0, W = 1, H = 3, SlotMask = 0x30, BaseId = 1 };
                iw.Model.Count = 1;
                Array.Fill(iw.Model.Fresh, true);
                iw.Layout(1f, false, true, 4000, 4000);
                iw.X = 100f; iw.Y = 100f;
                iw.Show();

                Window invWin = InventoryService.NewWindow(iw);
                invWin.RaiseAboveNui = static () => false;
                Window carryWin = InventoryService.NewCarryWindow(iw);
                int otherMotionCount = 0;
                Window otherWin = new(600, 100, 300, 200)
                {
                    Layer = UiLayer.AboveNui,
                    CapturesPointer = true,
                    OnMouseMotion = (x, y) => { if (x >= 600 && x < 900 && y >= 100 && y < 300) { otherMotionCount++; return true; } return false; },
                };

                int sx = (int)(iw.X + 6f + 10f), sy = (int)(iw.Y + 234f + 10f);
                var plain = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
                var overGui = new UiInputService.PointerUnder(Nui: false, Gui: true, MenuOurs: false);
                var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);

                bool idleClean = !carryWin.SuppressChords && UiHost.HitTest(sx, sy) == invWin;

                // Click 1 inside inventory -> sticky grab + carryWin becomes modal capture.
                var p1 = UiInputService.RoutePress(1, sx, sy, plain);
                var r1 = UiInputService.RouteRelease(1, sx, sy, plain);
                bool stickyUp = p1 == UiInputService.PointerOutcome.Taken && r1 == UiInputService.PointerOutcome.Taken
                                && iw.StickyDragging && carryWin.SuppressChords && UiHost.HitTest(700, 200) == otherWin;

                // Motion across higher-Z AboveNui window and across NUI still updates DragIcon coordinates.
                UiInputService.RouteMotion(720, 180, plain);
                bool trackedOverOther = iw.DragIcon(out InvIcon dOther) && MathF.Abs(dOther.X - (720f - 16.5f)) < 1f && otherMotionCount == 1;
                UiInputService.RouteMotion(820, 240, overNui);
                bool trackedOverNui = iw.DragIcon(out InvIcon dNui) && MathF.Abs(dNui.X - (820f - 16.5f)) < 1f;

                // Click 2 outside over vanilla GUI (store/barter/quickbar) is taken by carryWin, drops, clears modal, and eats release.
                iacts.Clear();
                var p2 = UiInputService.RoutePress(1, 1200, 400, overGui);
                var r2 = UiInputService.RouteRelease(1, 1200, 400, overGui);
                bool droppedOverGui = p2 == UiInputService.PointerOutcome.Taken && r2 == UiInputService.PointerOutcome.Taken
                                      && !iw.StickyDragging && !carryWin.SuppressChords
                                      && iacts.Count == 1 && iacts[0] == new InvAction(InvActKind.Drop, Sword, 0, 1200, 400);

                // Click 1 grab + right-click outside over world cancels and eats right-up.
                iacts.Clear();
                UiInputService.RoutePress(1, sx, sy, plain);
                UiInputService.RouteRelease(1, sx, sy, plain);
                var rp = UiInputService.RoutePress(3, 1200, 400, plain);
                var rr = UiInputService.RouteRelease(3, 1200, 400, plain);
                bool rmbCancelled = rp == UiInputService.PointerOutcome.Taken && rr == UiInputService.PointerOutcome.Taken
                                    && !iw.StickyDragging && !carryWin.SuppressChords && iacts.Count == 0;

                // Click 1 grab + Escape with overlapping NUI window cancels carry first without closing NUI or inventory.
                using var nk = new NuiScratch();
                IntPtr ctx = EscOrderApprovedExamples.NuiContext(nk);
                IntPtr nui = EscOrderApprovedExamples.NuiWindow(nk, ctx, EscOrderApprovedExamples.Json + "quest",
                                                                EscOrderApprovedExamples.Closable, 120, 120, 200, 200);
                UiInputService.RoutePress(1, sx, sy, plain);
                UiInputService.RouteRelease(1, sx, sy, plain);
                bool escTaken = EscOrderApprovedExamples.Press(ctx);
                uint nuiFlagsAfter = EscOrderApprovedExamples.Flags(nui);
                bool escBeatNui = escTaken && !iw.StickyDragging && !carryWin.SuppressChords
                                  && iw.Open && nuiFlagsAfter == EscOrderApprovedExamples.Closable;

                check.Expect(idleClean && stickyUp && trackedOverOther && trackedOverNui && droppedOverGui && rmbCancelled && escBeatNui,
                             $"UiHost carry routing (idle={idleClean}, sticky={stickyUp}, overOther={trackedOverOther}, overNui={trackedOverNui}, guiDrop={droppedOverGui}, rmb={rmbCancelled}, escNui={escBeatNui})");
            });
        }
        finally
        {
            InventoryKnobs.ClickGrab.SetTransient(wasClickGrab);
            w.Layout(1f, false, true, 4000, 4000);
            w.X = 0f; w.Y = 0f;
            w.Loot.Reset(InventoryModel.Invalid, b.Now);
        }
    }
}
