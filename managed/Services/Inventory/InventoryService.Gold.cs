using System;
using System.Globalization;
using CX.Engine;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>
/// The gold button and the world drops. The button opens the shared <see cref="QuantityPrompt"/> in Gold mode; its
/// Drop puts the amount "on the cursor" (the stock <c>CGuiPlayerGoldSource</c> drag, drawn with the same <c>ir_buy</c>
/// icon) and the next left click in the world sends it where it lands, by the stock drop's rules
/// (<see cref="InventoryNative.GoldTarget"/>). Items dragged out land the same way; both run the
/// <c>inventory.gold</c> / <c>.drop</c> / <c>.barter</c> / <c>.use</c> routes.
/// </summary>
public sealed unsafe partial class InventoryService
{
    private sealed class GoldDropState
    {
        public Window? Win;
        public VertexBatch? Batch;
        /// <summary>Gold on the cursor, 0 when none.</summary>
        public int Carry;
        public string CarryText = "";
        /// <summary>Swallows the mouse release matching a gold-drop press so no unmatched <c>SDL_MOUSEBUTTONUP</c> leaks to the engine.</summary>
        public bool EatDropUp;
    }

    private static readonly QuantityPrompt _gold = new();
    private static readonly QuantityPrompt.FacePair _goldFaces = new("inventory.gold");
    private static readonly GoldDropState _goldState = new();

    private static void InitGold()
    {
        _gold.ConfirmGold = n => { _goldState.Carry = n; _goldState.CarryText = n.ToString("N0", CultureInfo.CurrentCulture) + " gp"; SyncGoldModal(); };
        _goldState.Win = NewGoldWindow();
        _gold.AttachWindow(_goldState.Win);
        if (InventoryKnobs.Enabled.V)
            _goldFaces.DeferInitial(InventoryKnobs.Text.Typeface.V);
    }

    /// <summary>The framework Window the gold prompt draws in, on <see cref="UiLayer.Popup"/> so opening it from a
    /// click inside the inventory window (whose <see cref="Window.RaiseOnPress"/> bumps its own Z on press) never
    /// buries the modal dialog behind the inventory or behind NUI.</summary>
    internal static Window NewGoldWindow() => new(0, 0, 0, 0)
    {
        Layer = UiLayer.Popup,
        Focusable = false,
        CapturesPointer = true,
        RaiseOnPress = true,
        DropUnderGui = Native.ModalPanelUp,
        DrawContent = DrawGold,
        OnMouseButton = GoldMouseButton,
        OnMouseMotion = (x, y) => _gold.Open && _gold.MouseMove(x, y),
        OnMouseWheel = dy => _gold.Open && _gold.MouseWheel(dy, InventoryNative.Mods()),
        OnKey = GoldKey,
        OnEscape = GoldEscape,
        HitTestOverride = (px, py) => _gold.Contains(px, py) && !Native.ModalPanelUp(),
        EscArea = () => _gold.Open ? (_gold.X, _gold.Y, _gold.W, _gold.H) : null,
        OnFocusLost = static () => { _gold.CancelGestures(); _goldState.EatDropUp = false; },
    };

    /// <summary>The gold window withholds chords (and wins presses ahead of the engine GUI) exactly while the prompt is up
    /// or gold is on the cursor.</summary>
    private static void SyncGoldModal()
    {
        if (_goldState.Win != null) _goldState.Win.SuppressChords = _gold.Open || _goldState.Carry > 0;
    }

    private static void EndCarry() { _goldState.Carry = 0; SyncGoldModal(); }

    /// <summary>The gold button: refused by the policy route, by the server's <c>GUI_PANEL_GOLD_INVENTORY</c> switch (which
    /// the stock gold button asks first, and tells the server of), or an empty purse; else the shared quantity prompt in
    /// Gold mode, centred on the inventory window.</summary>
    private static void OpenGold()
    {
        if (ServerPolicy.Route("inventory.gold") == PolicyRoute.Deny) { InventoryNative.Feedback("The server does not allow that here."); return; }
        if (GuiPanels.RefuseOpen(GuiPanel.GoldInventory)) { InventoryNative.Feedback("The server does not allow that here."); return; }
        int purse = InventoryNative.Gold();
        if (purse <= 0) { InventoryNative.Feedback("You have no gold to drop."); return; }
        SyncKeyboard();
        _inv.CancelGestures();
        _goldState.EatDropUp = false;
        EndCarry();
        _gold.ShowGold(purse, Metrics.Scale, _inv.X + _inv.W * 0.5f, _inv.Y + _inv.H * 0.5f, TextRig.ViewportW, TextRig.ViewportH);
        if (_goldState.Win != null) UiHost.BringToFront(_goldState.Win);
        SyncGoldModal();
    }

    private static bool GoldMouseButton(bool down, int button, int x, int y)
    {
        if (_gold.Open) { bool r = _gold.MouseButton(down, button, x, y, InventoryNative.Mods()); SyncGoldModal(); return r; }
        if (!down && _goldState.EatDropUp) { _goldState.EatDropUp = false; return true; }
        if (_goldState.Carry <= 0) return false;
        if (!down) return true;
        int amount = _goldState.Carry;
        _goldState.EatDropUp = true;
        EndCarry();
        if (button == 1) DropGold(amount, x, y);
        return true;
    }

    private static bool GoldKey(uint key, int mods)
    {
        if (_gold.Open) { _gold.Key(key, mods); SyncGoldModal(); return true; }
        if (_goldState.Carry > 0 && key == 0x1B) { EndCarry(); return true; }   // not-an-offset: SDLK_ESCAPE
        return false;
    }

    private static bool GoldEscape()
    {
        if (_gold.Open) { _gold.Hide(); SyncGoldModal(); return true; }
        if (_goldState.Carry > 0) { EndCarry(); return true; }
        return false;
    }

    /// <summary>Carried gold released at (<paramref name="x"/>, <paramref name="y"/>): over the grid of an open container it
    /// goes into that container (<see cref="DropGoldInLoot"/>), anywhere else over a CX window nothing happens (as the stock
    /// drag does over a panel); in the world it goes where <see cref="InventoryNative.GoldTarget"/> says.</summary>
    private static void DropGold(int amount, int x, int y)
    {
        Window? over = UiHost.HitTest(x, y);
        if (over != null)
        {
            if (over == _window && !over.CoveredByNui(UiInputService.NuiCovers(x, y))) DropGoldInLoot(amount, x, y);
            return;
        }
        WorldHit w = InventoryNative.PickWorld(x, y);
        if (!InventoryNative.GoldTarget(w, out uint target)) return;
        _log?.Info($"[inv] gold {amount} -> 0x{target:x} at {w.Point}");
        if (!Routed("inventory.gold", target, 0, amount, w)) return;
        InventoryNative.SendGold(target, amount, w);
    }

    /// <summary>Carried gold released over the CX inventory window: the loot grid of an open placeable takes it, by the transfer
    /// the stock container box sends (<c>CGuiMultiInvbox::HandleGoldDrop</c>, Linux nm @0x692590, Windows rva 0x881910), on the
    /// same <c>inventory.gold</c> route as gold released on that placeable in the world.</summary>
    private static void DropGoldInLoot(int amount, int x, int y)
    {
        uint target = _inv.GoldDropAt(x, y, out bool bag);
        if (bag) InventoryNative.Feedback("Gold cannot go inside a bag.");
        if (target == InventoryModel.Invalid) return;
        var w = new WorldHit(WorldKind.Object, target, InventoryNative.HitPlaceable, default);
        _log?.Info($"[inv] gold {amount} -> container 0x{target:x}");
        if (!Routed("inventory.gold", target, 0, amount, w)) return;
        InventoryNative.SendGold(target, amount, w);
        _inv.Loot.Stale(System.Diagnostics.Stopwatch.GetTimestamp());
    }

    /// <summary>An item dragged out of the window, released at the action's screen point: over another CX window, or the CX
    /// bar away from its buttons, nothing; over a quickbar button it is assigned there (route <c>inventory.quickbar</c>, the slot 0-35 in the amount field; allowed from backpack, worn slots and open item bags, refused from non-item containers); over the player's side of a trade it is offered (<c>inventory.offer</c>); over a store it is
    /// sold, ghosted until the server takes it; a potion over the party-bar portrait of the player or their associate is used on them; in the world the stock drop rules (<see cref="InventoryNative.DropVerb"/>) pick drop / use / barter.</summary>
    private static void DropInWorld(InvAction a)
    {
        Window? over = UiHost.HitTest(a.X, a.Y);
        if (over != null && !Quickbar.QuickbarService.IsBar(over)) return;
        int slot = -1;
        bool fromBag = _inv.Loot.Open && _inv.Loot.IsItem && a.Other == _inv.Loot.Oid;
        IntPtr button = InventoryWindow.AssignsQuickbar(a, fromBag) ? InventoryNative.QuickButtonAt(a.X, a.Y, out slot) : IntPtr.Zero;
        if (button != IntPtr.Zero)
        {
            if (Routed("inventory.quickbar", a.Oid, a.Mask, slot, default))
            {
                InventoryNative.AssignQuickButton(button, a.Oid);
                UiSound.Play(UiSound.QuickAdd);
            }
            return;
        }
        if (over != null || UiInputService.NuiCovers(a.X, a.Y)) return;   // CX bar grip or NUI window: not a drop on the world
        IntPtr box = InventoryNative.GuiObjectAt(a.X, a.Y, out int tag);
        if (InventoryWindow.OffersOn(a, tag))
        {
            if (Routed("inventory.offer", a.Oid, a.Mask, 0, default)) InventoryNative.Offer(box, a.Oid);
            return;
        }
        if (InventoryWindow.SellsOn(a, tag == InventoryNative.StoreBoxTag, fromBag))
        {
            if (RefusesSale(a.Oid)) return;
            if (!Routed("inventory.sell", a.Oid, a.Mask, 0, default)) return;
            InventoryNative.Sell(a.Oid);
            _inv.MarkPending(a);
            return;
        }
        if (!InventoryKnobs.DragDrop.V) return;
        string? verb = "use";
        if (!InventoryNative.PortraitTarget(box, a.Oid, out WorldHit w))
        {
            w = InventoryNative.PickWorld(a.X, a.Y);
            verb = InventoryNative.DropVerb(a.Oid, a.Mask != 0 || a.Other != 0, w);
        }
        if (verb == null) return;
        if (!Routed("inventory." + verb, a.Oid, a.Mask, 0, w)) return;
        InventoryNative.DropOn(verb, a.Oid, w);
        if (verb == "drop") _inv.MarkPending(a);
        else if (verb == "use") _inv.Model.Stale(System.Diagnostics.Stopwatch.GetTimestamp());
    }

    /// <summary>The policy route of a world action: true = send the engine's message. <c>server</c> emits
    /// <c>action;oid;mask;amount;0;target;x;y;z</c> (the world point last, invariant floats).</summary>
    private static bool Routed(string action, uint oid, uint mask, int amount, in WorldHit w)
    {
        switch (ServerPolicy.Route(action))
        {
            case PolicyRoute.Deny:
                InventoryNative.Feedback("The server does not allow that here.");
                return false;
            case PolicyRoute.Server:
                uint target = w.Kind == WorldKind.Object ? w.Oid : InventoryModel.Invalid;
                ServerPolicy.Emit(action, Hex(oid), Hex(mask), amount.ToString(CultureInfo.InvariantCulture), "0", Hex(target),
                                  F(w.Point.X), F(w.Point.Y), F(w.Point.Z));
                return false;
        }
        return true;
    }

    private static string F(float v) => v.ToString("0.###", CultureInfo.InvariantCulture);

    // ---- the frame ----

    private static void DrawGold()
    {
        if (!_gold.Open && _goldState.Carry <= 0) return;
        if (!GameGate.InGame) { _gold.Hide(); EndCarry(); return; }
        if (_gold.Open)
        {
            _gold.SetGoldMax(InventoryNative.Gold());
            _gold.SyncScale(Metrics.Scale, TextRig.ViewportW, TextRig.ViewportH);
        }
        if (!_goldFaces.Ensure(InventoryKnobs.Text.Typeface.V)) return;
        GlyphAtlas text = _goldFaces.Text!, small = _goldFaces.Small!;
        _goldState.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        VertexBatch batch = _goldState.Batch;
        batch.Reset(text.SolidU, text.SolidV);
        batch.Outline = TextStyle.HaloOf(InventoryKnobs.Text.Outline.V, _goldFaces.TextPx);
        Skin? skin = _skin.Begin(_log, "");
        float iconX = 0f, iconY = 0f, iconSize = 0f;
        if (_gold.Open)
            _gold.Emit(batch, skin, text, small, out iconX, out iconY, out iconSize, InventoryKnobs.Opacity.V);
        if (_goldState.Carry > 0 && EngineFn.SdlGetMouseState != null)
        {
            int mx = 0, my = 0;
            EngineFn.SdlGetMouseState(&mx, &my);
            float s = _inv.S, size = 32f * s, ix = mx + 10f * s, iy = my + 10f * s;
            if (skin != null) skin.Draw(InventoryWindow.KGoldCursor, ix, iy, ix + size, iy + size);
            UiText.Draw(batch, small, _goldState.CarryText, ix + size + 4f * s, iy + size - small.LineHeight + small.Ascent, PanelChrome.Warn, float.MaxValue);
        }
        skin?.Flush();
        TextRig.DrawBatch(batch.AsSpan(), batch.VertexCount);
        if (_gold.Open && iconSize > 0f)
            TextRig.DrawIcon("ir_buy", iconX, iconY, iconSize, iconSize, 1f);
    }
}
