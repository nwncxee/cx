using System;
using System.Diagnostics;
using CX.Framework;
using CX.Ui;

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

    private static void UnusableAndLayout(Checker check, Bench b)
    {
        InventoryWindow w = b.W;
        w.Model.Items[0].Unusable = true;
        var under = new VertexBatch(0f, 0f); var over = new VertexBatch(0f, 0f);
        var gu = new VertexBatch(0f, 0f); var go = new VertexBatch(0f, 0f);
        var lu = new VertexBatch(0f, 0f); var lo = new VertexBatch(0f, 0f);
        var face = new GlyphAtlas();
        var icons = new InvIcon[32];

        w.Emit(under, over, gu, go, lu, lo, null, face, face, icons);
        bool redBg = HasQuad(gu, 7f, 235f, 'r');
        check.Expect(redBg, "an unusable backpack item draws a red background behind its icon");

        w.Model.Items[0].Unidentified = true;
        under.Clear(); over.Clear(); gu.Clear(); go.Clear(); lu.Clear(); lo.Clear();
        w.Emit(under, over, gu, go, lu, lo, null, face, face, icons);
        bool blueBg = HasQuad(gu, 7f, 235f, 'b');
        w.Model.Items[0].Unidentified = false;
        check.Expect(blueBg, "an unidentified backpack item draws a blue background ahead of the unusable tint");

        w.MarkPending(new InvAction(InvActKind.Equip, Sword, Mask: 0x10));   // not-an-offset: right-hand slot mask
        w.ApplyPending();
        check.Expect(!w.Info(Sword).Ghost, "attempting to equip an unusable item does not ghost or lock it");

        w.MouseButton(true, ButtonLeft, b.Cx(0), b.Cy(0), 0);
        w.MouseMove(b.SlotX("righthand"), b.SlotY("righthand"));
        under.Clear(); over.Clear(); gu.Clear(); go.Clear(); lu.Clear(); lo.Clear();
        w.Emit(under, over, gu, go, lu, lo, null, face, face, icons);
        bool redSlot = HasQuad(over, b.SlotX("righthand"), b.SlotY("righthand"), 'r');
        w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE

        w.MouseButton(true, ButtonLeft, b.Cx(2), b.Cy(0), 0);
        w.MouseMove(b.SlotX("head"), b.SlotY("head"));
        under.Clear(); over.Clear(); gu.Clear(); go.Clear(); lu.Clear(); lo.Clear();
        w.Emit(under, over, gu, go, lu, lo, null, face, face, icons);
        bool greenSlot = HasQuad(over, b.SlotX("head"), b.SlotY("head"), 'g');
        w.Key(0x1B);   // not-an-offset: SDLK_ESCAPE
        check.Expect(redSlot && greenSlot, $"dragging an unusable weapon tints its slot red, while a usable helm tints green (red {redSlot}, green {greenSlot})");

        check.Expect(SilhouetteCrop("inv_slot_right") == (64, 172) && SilhouetteCrop("inv_slot_helm") == (0, 0),
                     "main-hand silhouette crops its bottom padding to 64x172; a centred silhouette stays whole");

        bool modal = false;
        var win = new Window(0, 0, 10, 10) { RaiseAboveNui = static () => true, DropUnderGui = () => modal };
        try
        {
            UiLayer open = win.Layer;
            modal = true;
            UiLayer behind = win.Layer;
            check.Expect(open == UiLayer.AboveNui && behind == UiLayer.UnderGui,
                         $"DropUnderGui moves a window under native modals without hiding it ({open} -> {behind})");
        }
        finally { UiHost.Unregister(win); }
    }

    private static bool HasQuad(VertexBatch b, float px, float py, char channel)
    {
        ReadOnlySpan<float> v = b.AsSpan();
        const int Q = 6 * VertexBatch.Floats;
        for (int q = 0; q + Q <= v.Length; q += Q)
        {
            float x0 = MathF.Min(v[q], v[q + 2 * VertexBatch.Floats]), x1 = MathF.Max(v[q], v[q + 2 * VertexBatch.Floats]);
            float y0 = MathF.Min(v[q + 1], v[q + 2 * VertexBatch.Floats + 1]), y1 = MathF.Max(v[q + 1], v[q + 2 * VertexBatch.Floats + 1]);
            if (px < x0 || px > x1 || py < y0 || py > y1) continue;
            float r = v[q + 4], g = v[q + 5], bl = v[q + 6];
            if (channel == 'r' ? r > 0.7f && g < 0.3f && bl < 0.3f
              : channel == 'b' ? bl > 0.7f && r < 0.3f
              : g > 0.5f && g > r) return true;
        }
        return false;
    }
}
