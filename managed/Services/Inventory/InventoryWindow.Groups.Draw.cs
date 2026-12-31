using System;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    /// <summary>The Move page button's design width, and the backpack one's left edge: between the weight and the gold.</summary>
    private const float MoveW = 62f, MoveX0 = 148f;
    private const string MovePageText = "Move page";
    private const string MovePageTip = "Pick up everything on this page. Then click where it goes: a page, or a bag in your backpack. Items keep their places.";
    private const string MoveStopTip = "Items are being moved one at a time. Click to stop.";

    private string _moveText = "", _heldText = "";
    private int _moveFor = -1, _heldFor = -1;

    private bool PickedShown(bool loot, in InvItem it) => _band ? _bandLoot == loot && InBand(it, loot ? LootModel.Rows : InventoryModel.Rows)
                                                                : _pickedCount > 0 && _pickedLoot == loot && Picked(it.Oid);

    /// <summary>A Move page button's text: how far the groups on their way are, on the button of the side they come from, else
    /// <paramref name="idle"/>. <paramref name="on"/>: it draws pressed.</summary>
    private string MoveLabel(bool loot, string idle, out bool on)
    {
        on = _held is { } h && !h.From.InPack == loot;
        if (_moving.Count == 0 || (LootShown && !_moving[0].From.InPack) != loot) return idle;
        on = true;
        int moved = 0, all = 0;
        foreach (ItemGroup g in _moving) { moved += g.Run.Moved; all += g.Landing; }
        if (_moveFor != moved * 1000 + all) { _moveFor = moved * 1000 + all; _moveText = $"{moved} / {all}"; }
        return _moveText;
    }

    /// <summary>The page a Move page button under the pointer would pick up, the box being dragged, and a held group where it
    /// would land: each item at its cell, green, or red where it stays behind. Returns the icon count.</summary>
    private int EmitGroups(VertexBatch over, VertexBatch gridOver, VertexBatch lootOver, InvIcon[] icons, int n)
    {
        InvHit h = HitTest(_mx, _my);
        if (_band)
            RowsOutline(_bandLoot, _bandLoot ? lootOver : gridOver, Math.Min(_bandX0, _bandX1), _bandPage, Math.Min(_bandY0, _bandY1),
                        Math.Abs(_bandX1 - _bandX0) + 1, Math.Abs(_bandY1 - _bandY0) + 1, fill: true);
        else if (_held == null && !GroupsMoving && h.Kind == InvHitKind.MovePage)
            RowsOutline(false, gridOver, 0, Page, 0, InventoryModel.Cols, InventoryModel.Rows, fill: false);
        else if (_held == null && !GroupsMoving && h.Kind == InvHitKind.LootMovePage)
            RowsOutline(true, lootOver, 0, LootPage, 0, LootModel.Cols, LootModel.Rows, fill: false);
        if (_held is not { } g) return n;
        if (!TargetAt(h, out GroupTarget t)) { g.Landing = -1; return n; }
        g.Landing = PlaceHeld(g, t);
        bool loot = h.Kind == InvHitKind.LootCell;
        if (h.Kind == InvHitKind.Tab)
        {
            Fill(over, Sx(_tabs.X0), Sy(_tabs.Y0 + h.Index * Cell), Sx(_tabs.X1), Sy(_tabs.Y0 + (h.Index + 1) * Cell) - 1f, g.Landing > 0 ? Ok : Warn, 0.35f);
            return n;
        }
        if (!loot && !t.To.InPack)
        {
            ref InvItem bag = ref Model.Items[Model.ItemAt(h.X, h.Y)];
            FootprintFill(gridOver, bag.X, bag.Y, Math.Max(1, bag.W), Math.Max(1, bag.H), g.Landing > 0 ? Ok : Warn);
            return n;
        }
        if (t.No != null) return n;
        float c = Cell * S;
        foreach (RustGroupItem it in g.All)
        {
            bool lands = it.State == RustGroupItem.Lands;
            GroupFill(loot, loot ? lootOver : gridOver, it, t.Page, lands ? Ok : Warn);
            if (!lands || n >= icons.Length) continue;
            if (loot ? LootCellRect(it.ToX, it.ToY, out float x, out float y, it.H) : CellRect(it.ToX, it.ToY, out x, out y, it.H))
                icons[n++] = new InvIcon(it.Oid, x, y, it.W * c, it.H * c, 0.85f, it.W, it.H, loot ? ClipLoot : ClipGrid);
        }
        return n;
    }

    /// <summary>The cells of a held item's place that are on page <paramref name="page"/> and in view.</summary>
    private void GroupFill(bool loot, VertexBatch b, in RustGroupItem it, int page, ChromeCol col)
    {
        int cols = loot ? LootModel.Cols : InventoryModel.Cols, rows = loot ? LootModel.Rows : InventoryModel.Rows;
        for (int y = Math.Max(it.ToY, page * rows); y < Math.Min(it.ToY + it.H, (page + 1) * rows); y++)
            for (int x = Math.Max(0, it.ToX); x < Math.Min(it.ToX + it.W, cols); x++)
                if (loot ? LootCellRect(x, y, out float x0, out float y0) : CellRect(x, y, out x0, out y0))
                    Fill(b, x0 + 1f, y0 + 1f, x0 + Cell * S, y0 + Cell * S, col, 0.35f);
    }

    /// <summary>An outline round <paramref name="w"/>x<paramref name="h"/> cells of a page, clipped by the owner to its grid.</summary>
    private void RowsOutline(bool loot, VertexBatch b, int x, int page, int y, int w, int h, bool fill)
    {
        float c = Cell * S, top = loot ? _lootTop : Top;
        float x0 = (loot ? Lx(Pad) : Sx(_grid.X0)) + x * c;
        float y0 = (loot ? Ly(LootGridY) : Sy(_grid.Y0)) + (page * (loot ? LootModel.Rows : InventoryModel.Rows) + y - top) * c;
        if (fill) Fill(b, x0, y0, x0 + w * c, y0 + h * c, Accent, 0.18f);
        Outline(b, x0, y0, x0 + w * c, y0 + h * c, Accent2);
    }

    /// <summary>A plate beside the pointer while a group is held: how many items it is, or how many of them fit where the
    /// pointer is.</summary>
    private void HeldBadge(VertexBatch b, GlyphAtlas small, float clampRight, float clampBottom)
    {
        if (_held is not { } g) return;
        int key = g.Landing * 100 + g.Count;
        if (_heldFor != key || _heldText.Length == 0)
        {
            _heldFor = key;
            string items = g.Count == 1 ? "1 item" : $"{g.Count} items";
            _heldText = g.Landing < 0 ? $"{items}: click where to put them, Esc to cancel" : g.Landing == g.Count ? items : $"{g.Landing} of {items} fit";
        }
        float w = UiText.Measure(small, _heldText) + 12f * S, h = small.LineHeight + 8f * S;
        float x = Math.Min(_mx + 16f * S, clampRight - w), y = Math.Min(_my + 18f * S, clampBottom - h);
        Fill(b, x, y, x + w, y + h, PanelBg, 0.94f);
        Outline(b, x, y, x + w, y + h, Border);
        UiText.Draw(b, small, _heldText, x + 6f * S, y + 4f * S + small.Ascent, Tx, float.MaxValue);
    }
}
