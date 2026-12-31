using System;
using System.Diagnostics;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Inventory;

internal sealed partial class InventoryWindow
{
    // ---- the loot pane: an open container's contents, attached beside the window ----

    /// <summary>The open container, filled by the service; the pane shows while it is open.</summary>
    public readonly LootModel Loot = new();
    public bool LootShown => Open && Loot.Open;
    /// <summary>A <see cref="InvActKind.Take"/>'s cell when the server picks it: the stock container double-click sends
    /// <c>RepositoryMove(item, 0xff, 0xff, INVALID)</c> (<c>CGuiContainer::HandleDoubleClick</c> @0x68c1f0).</summary>
    public const int AutoCell = 0xff;   // not-an-offset: a wire cell
    /// <summary><see cref="InvIcon.Clip"/>: clipped to the backpack grid, or to the loot grid.</summary>
    internal const int ClipGrid = 1, ClipLoot = 2;

    private float _lootTop, _lootTarget;
    private bool _lootScrolling;
    private int _lootMaxRows = LootModel.Rows;
    private float _vw, _vh;
    /// <summary>A server's title for every container (<c>inventory.loot.label</c>), empty for the container's own name.</summary>
    private string _lootLabel = "";
    /// <summary>The TLK's Container: the title of a container with no name.</summary>
    private string _containerWord = "";

    private const float LootGridW = LootModel.Cols * Cell, LootGridY = TitleH + Pad;
    private const float LootWDesign = Pad + LootGridW + TabGap + ScrollW + Pad;

    /// <summary>The Take all button's design span in the loot title bar, left of the close button.</summary>
    private const float TakeAllX1 = LootWDesign - Pad - CloseW - Gap, TakeAllX0 = TakeAllX1 - 60f;
    /// <summary>The loot Move page button's design span, left of Take all or in its place.</summary>
    private float LootMoveX1 => TakeAllOn ? TakeAllX0 - TabGap : TakeAllX1;
    /// <summary>Take all's pace: no two takes closer than a player clicking.</summary>
    private const float TakePaceSec = 0.5f;
    /// <summary>How long Take all waits on the server's confirmation of a take before it stops.</summary>
    private const float TakeWaitSec = 3f;
    /// <summary>The Take all button shows: <c>inventory.takeall</c> on and the window not read-only.</summary>
    public bool TakeAllOn { get; private set; }
    /// <summary>The container Take all is emptying, INVALID when it is not running; the take in flight, INVALID for none.</summary>
    private uint _takeFrom = InventoryModel.Invalid, _takeOid = InventoryModel.Invalid;
    /// <summary>When <see cref="_takeFrom"/> opened: the same container closed and opened again is a new run.</summary>
    private long _takeOpened;
    private long _takeSentAt, _takeNext;
    private int _taken;

    private int LootRows => Loot.Pages * LootModel.Rows;
    /// <summary>Rows in view: all of them up to the window's height, one page at least.</summary>
    private int LootViewRows => Math.Clamp(LootRows, LootModel.Rows, Math.Max(LootModel.Rows, _lootMaxRows));
    private float LootMaxTop => Math.Max(0, LootRows - LootViewRows);
    private float LootW => LootWDesign * S;
    private float LootH => (LootGridY + LootViewRows * Cell + Pad) * S;
    /// <summary>Right of the window when the screen has room there, else left when that has, else whichever side has more.</summary>
    private bool LootRight => _vw <= 0f || X + W + LootW <= _vw || X < LootW && _vw - X - W >= X;
    private float LootX => LootRight ? X + W : X - LootW;
    private float Lx(float d) => LootX + d * S;
    private float Ly(float d) => Y + d * S;

    /// <summary>Screen bounds of the attached container/chest loot pane.</summary>
    public (float X, float Y, float W, float H) LootRect() => (LootX, Y, LootW, LootH);

    private bool InLootPane(float px, float py) => LootShown && px >= LootX && px < LootX + LootW && py >= Y && py < Y + LootH;

    private InvHit LootHit(float px, float py)
    {
        float dx = (px - LootX) / S, dy = (py - Y) / S;
        if (dy < TitleH)
        {
            if (dy < 2f || dy >= 2f + CloseW) return new(InvHitKind.LootTitle);
            if (dx >= LootWDesign - Pad - CloseW && dx < LootWDesign - Pad) return new(InvHitKind.LootClose);
            if (TakeAllOn && dx >= TakeAllX0 && dx < TakeAllX1) return new(InvHitKind.LootTakeAll);
            return GroupsOn && dx >= LootMoveX1 - MoveW && dx < LootMoveX1 ? new(InvHitKind.LootMovePage) : new(InvHitKind.LootTitle);
        }
        if (dy >= LootGridY && dy < LootGridY + LootViewRows * Cell)
        {
            if (dx >= Pad && dx < Pad + LootGridW)
                return new(InvHitKind.LootCell, -1, Math.Min(LootModel.Cols - 1, (int)((dx - Pad) / Cell)),
                           Math.Min(LootRows - 1, (int)MathF.Floor(_lootTop + (dy - LootGridY) / Cell)));
            if (dx >= Pad + LootGridW + TabGap && dx < Pad + LootGridW + TabGap + BarW / S) return new(InvHitKind.LootScroll);
        }
        return new(InvHitKind.Loot);
    }

    /// <summary>Screen origin of loot cell (<paramref name="cx"/>, global <paramref name="gy"/>), false when all
    /// <paramref name="h"/> rows from it are scrolled out of view.</summary>
    private bool LootCellRect(int cx, int gy, out float x0, out float y0, int h = 1)
    {
        float r = gy - _lootTop;
        x0 = y0 = 0f;
        if (r <= -Math.Max(1, h) || r >= LootViewRows) return false;
        x0 = Lx(Pad + cx * Cell);
        y0 = Ly(LootGridY + r * Cell);
        return true;
    }

    /// <summary>The loot grid's screen rect, in whole px, for the owner's scissor.</summary>
    public void LootClip(out int x, out int y, out int w, out int h)
    {
        x = (int)MathF.Floor(Lx(Pad)); y = (int)MathF.Floor(Ly(LootGridY));
        w = (int)MathF.Ceiling(Lx(Pad + LootGridW)) - x; h = (int)MathF.Ceiling(Ly(LootGridY + LootViewRows * Cell)) - y;
    }

    /// <summary>The loot scrollbar's thumb follows the pointer, centred on it, without the glide.</summary>
    private void LootScrollTo(float py)
    {
        _lootSeek = false;
        _lootTop = _lootTarget = ScrollAt(py, Ly(LootGridY), Ly(LootGridY + LootViewRows * Cell), LootViewRows, LootRows);
    }

    /// <summary>The wheel or a scrollbar arrow moves the loot view by <paramref name="rows"/>.</summary>
    private void LootNudge(float rows)
    {
        _lootSeek = false;
        _lootTarget = Math.Clamp(_lootTarget + rows, 0f, LootMaxTop);
    }

    /// <summary>From <see cref="Tick"/>: the loot view glides toward its target, runs while a drag hovers the grid's top or
    /// bottom edge, and stays inside the pages when their count drops.</summary>
    private void LootTick(float dt)
    {
        if (!LootShown) return;
        if (DragScroll && Carrying && _mx >= Lx(Pad) && _mx < Lx(Pad + LootGridW))
        {
            float edge = Cell * S / 2f, gy0 = Ly(LootGridY), gy1 = Ly(LootGridY + LootViewRows * Cell);
            int run = _my >= gy0 && _my < gy0 + edge ? -1 : _my > gy1 - edge && _my < gy1 ? 1 : 0;
            if (run != 0) _lootTarget = _lootTop = Math.Clamp(_lootTop + run * EdgeRowsPerSec * dt, 0f, LootMaxTop);
        }
        _lootTarget = Math.Clamp(_lootTarget, 0f, LootMaxTop);
        if (!UiMotion.SmoothScroll)
        {
            _lootTop = _lootTarget;
        }
        else
        {
            float rate = UiMotion.ScaleRate(GlideRate);
            _lootTop += (_lootTarget - _lootTop) * (1f - MathF.Exp(-rate * dt));
            if (MathF.Abs(_lootTarget - _lootTop) < 0.005f) _lootTop = _lootTarget;
        }
    }

    /// <summary>The loot pages with a row on screen.</summary>
    public void LootView(out int first, out int last)
    {
        first = (int)_lootTop / LootModel.Rows;
        last = Math.Min(Loot.Pages - 1, ((int)MathF.Ceiling(_lootTop + LootViewRows) - 1) / LootModel.Rows);
    }

    /// <summary>The drop rules over a loot cell, as the stock container grid has them: onto a like stack -> Merge (the grid's
    /// merge ignores the source); a free footprint on a page the server has sent -> Put (<c>CGuiContainer::ProcessItemDrop</c>'s
    /// <c>RepositoryMove</c> to the container); a backpack item dropped onto an occupied cell -> Put at <see cref="AutoCell"/>
    /// (matching <c>CGuiMultiInvbox::HandleDragDropAsDest</c>, so the server finds room or expands a placeable to a new page),
    /// unless the container is fixed-size and known full; a worn item or a bag into an item bag is refused.</summary>
    private InvAction? LootDrop(InvHit h, bool describe)
    {
        uint oid = _dragOid;
        InvItem it = Info(oid);
        if (_dragFromSlot >= 0) return new InvAction(InvActKind.Refused, oid, Text: describe ? "Unequip it first." : "");
        if (Loot.IsItem && it.Container) return new InvAction(InvActKind.Refused, oid, Text: describe ? "A bag cannot go inside a bag." : "");
        Footprint(h, LootModel.Cols, LootModel.Rows, out int x, out int y);
        int under = Loot.ItemAt(h.X, h.Y);
        if (under >= 0 && Loot.Items[under].Oid != oid && Mergeable(Loot.Items[under], it))
            return new InvAction(InvActKind.Merge, Loot.Items[under].Oid, Other: oid);
        if (Loot.Blank(y / LootModel.Rows)) return new InvAction(InvActKind.Refused, oid, Text: describe ? Loading : "");
        if (!Loot.Fits(x, y, _dragW, _dragH, oid, Loot.Pages))
            return _dragFromLoot || LootFull(_dragW, _dragH)
                ? new InvAction(InvActKind.Refused, oid, Text: describe ? "No room there." : "")
                : new InvAction(InvActKind.Put, oid, X: AutoCell, Y: AutoCell, Other: Loot.Oid);
        if (_dragFromLoot && it.X == x && it.Y == y) return null;
        return new InvAction(InvActKind.Put, oid, X: x, Y: y, Other: Loot.Oid);
    }

    /// <summary>The container that takes gold released at (<paramref name="px"/>, <paramref name="py"/>), INVALID for none: the open
    /// placeable, over its grid. An open item bag takes none, as the stock grid refuses it there (<paramref name="bag"/>).</summary>
    internal uint GoldDropAt(float px, float py, out bool bag)
    {
        bool grid = HitTest(px, py).Kind == InvHitKind.LootCell;
        bag = grid && Loot.IsItem;
        return grid && !bag ? Loot.Oid : InventoryModel.Invalid;
    }

    /// <summary>The loot pane's title: the server's label, else the container's name decoded with inline colour tokens
    /// intact (once per name: the draw asks every frame), else the TLK's word.</summary>
    private string LootTitle()
    {
        if (_lootLabel.Length > 0) return _lootLabel;
        if (Loot.Title.Length == 0) return _containerWord;
        if (!ReferenceEquals(Loot.Title, _titleRaw)) { _titleRaw = Loot.Title; _titleDecoded = ColorTokens.DecodeEngineText(_titleRaw); }
        return _titleDecoded;
    }

    private string _titleRaw = "", _titleDecoded = "";
    private const string TakeAllText = "Take all";

    /// <summary>Double-click or Ctrl+click on a loot item: into the backpack wherever the server finds room.</summary>
    private void TakeAuto(uint oid)
    {
        if (!ReadOnly) Act?.Invoke(new InvAction(InvActKind.Take, oid, X: AutoCell, Y: AutoCell, Other: Loot.Oid));
    }

    /// <summary>Take all runs on the container open now: the opening it started on (a tick no other opening shares).</summary>
    private bool TakingHere => _takeFrom != InventoryModel.Invalid && _takeOpened == Loot.OpenedAt;

    /// <summary>Start Take all on the open container; a press while it runs changes nothing.</summary>
    private void StartTakeAll()
    {
        if (TakingHere || GroupsMoving) return;
        UiSound.PlayButton();
        _takeFrom = Loot.Oid; _takeOpened = Loot.OpenedAt; _takeOid = InventoryModel.Invalid; _taken = 0; _takeNext = 0;
        TakeAllTick(Clock());
    }

    /// <summary>Per frame while Take all runs: count the take the server confirmed (the item left the container), then send
    /// the next once the pace allows, asking for a page not yet sent; stop on a close, a full backpack or a silent server.</summary>
    private void TakeAllTick(long now)
    {
        if (_takeFrom == InventoryModel.Invalid) return;
        if (!TakeAllOn || !TakingHere) { _takeFrom = InventoryModel.Invalid; return; }
        long freq = Stopwatch.Frequency;
        if (_takeOid != InventoryModel.Invalid)
        {
            if (Loot.Find(_takeOid) >= 0)
            {
                if (now - _takeSentAt >= (long)(TakeWaitSec * freq)) TakeAllStopped();
                return;
            }
            _taken++; _takeOid = InventoryModel.Invalid;
        }
        if (now < _takeNext) return;
        int next = RustHost.InvPickReadingOrder(Loot.FillRects());
        if (next < 0)
        {
            for (int p = 0; p < Loot.Pages; p++) if (Loot.Blank(p)) { Loot.Touch(p); return; }
            _takeFrom = InventoryModel.Invalid;
            return;
        }
        if (BackpackFull(Loot.Items[next].W, Loot.Items[next].H)) { TakeAllStopped(); return; }
        _takeOid = Loot.Items[next].Oid; _takeSentAt = now; _takeNext = now + (long)(TakePaceSec * freq);
        TakeAuto(_takeOid);
    }

    /// <summary>No backpack page has room for a <paramref name="w"/>x<paramref name="h"/> item, and every page is known.</summary>
    private bool BackpackFull(int w, int h)
    {
        if (Model.FirstFree(w, h, 0, PageLimit, out _, out _)) return false;
        for (int p = 0; p < PageLimit; p++) if (Model.Blank(p)) return false;
        return true;
    }

    /// <summary>No container page has room for a <paramref name="w"/>x<paramref name="h"/> item, every page is known,
    /// and the container cannot add another page (an item bag is fixed-size; a placeable expands up to
    /// <see cref="LootModel.MaxPages"/>).</summary>
    private bool LootFull(int w, int h)
    {
        if (!Loot.IsItem && Loot.Pages < LootModel.MaxPages) return false;
        if (Loot.FirstFree(w, h, 0, Loot.Pages, out _, out _)) return false;
        for (int p = 0; p < Loot.Pages; p++) if (Loot.Blank(p)) return false;
        return true;
    }

    /// <summary>Check whether splitting <paramref name="oid"/> into a temporary stack for a partial bulk-sell has room
    /// in its repository (preventing <c>CNWSCreature::SplitItem</c> from dropping the split item on the ground), and
    /// report the expected backpack landing page (<c>0..5</c>) or <c>-1</c> when unknown.</summary>
    internal bool CheckSplitSpace(uint oid, out int hintPage)
    {
        hintPage = -1;
        if (!Open) return true;
        int li = LootShown ? Loot.Find(oid) : -1;
        if (li >= 0)
        {
            ref InvItem it = ref Loot.Items[li];
            return !LootFull(it.W, it.H);
        }
        int bi = Model.Find(oid);
        if (bi >= 0)
        {
            ref InvItem it = ref Model.Items[bi];
            if (Model.FirstFree(it.W, it.H, 0, PageLimit, out _, out int freeY))
            {
                hintPage = freeY / InventoryModel.Rows;
                return true;
            }
            return !BackpackFull(it.W, it.H);
        }
        return true;
    }

    /// <summary>Take all stops short, and says how far it got.</summary>
    private void TakeAllStopped()
    {
        Act?.Invoke(new InvAction(InvActKind.Refused, Text: $"Take all stopped: {_taken} taken, the rest stay in the container."));
        _takeFrom = InventoryModel.Invalid;
    }

    /// <summary>The pane: frame, title (the container's name) and close button, the grid with a rule and number where each
    /// page begins (a page not sent yet dims under a loader), icons and stack counts, the scrollbar. The grid's geometry goes into
    /// <paramref name="lu"/> / <paramref name="lo"/> and the skin's <see cref="KLootCell"/>, which the owner draws clipped to
    /// <see cref="LootClip"/>. Returns the icon count.</summary>
    private int EmitLoot(VertexBatch under, VertexBatch lu, VertexBatch lo, Skin? skin, GlyphAtlas text, GlyphAtlas small, InvIcon[] icons, int n)
    {
        if (!LootShown) return n;
        float s = S, x0 = LootX, y0 = Y, x1 = x0 + LootW, y1 = y0 + LootH, lh = text.LineHeight;
        float bgAlpha = InventoryKnobs.Opacity.V;
        DropShadow(under, x0, y0, x1, y1, bgAlpha);
        if (skin != null)
        {
            uint tint = NativeChrome.White(bgAlpha);
            skin.Draw(NativeChrome.Frame, x0, y0, x1, y1, tint);
            skin.Draw(NativeChrome.Header, x0, y0, x1, Ly(TitleH), tint);
        }
        else
        {
            Fill(under, x0 + 1f, Ly(TitleH), x1 - 1f, y1 - 1f, PanelBg, bgAlpha);
            Outline(under, x0, y0, x1, y1, Border);
            Bevel(under, x0, y0, x1, y1, raised: true, bgAlpha);
            Fill(under, x0 + 1f, y0 + 1f, x1 - 1f, Ly(TitleH), HeaderBg, bgAlpha);
            Fill(under, x0 + 1f, y0 + 1f, x1 - 1f, y0 + 2f, 0xFFFFFF, 0.09f * bgAlpha);
            Fill(under, x0 + 1f, Ly(TitleH) - 1f, x1 - 1f, Ly(TitleH), Border, bgAlpha);
        }
        float bx0 = Lx(LootWDesign - Pad - CloseW);
        CloseButton(under, skin, text, bx0, Ly(2f), Lx(LootWDesign - Pad), Ly(2f + CloseW));
        if (TakeAllOn)
        {
            float tx0 = Lx(TakeAllX0);
            TextButton(under, skin, small, TakeAllText, tx0, Ly(2f), Lx(TakeAllX1), Ly(2f + CloseW), _takeFrom != InventoryModel.Invalid);
            bx0 = tx0;
        }
        if (GroupsOn)
        {
            bx0 = Lx(LootMoveX1 - MoveW);
            TextButton(under, skin, small, MoveLabel(loot: true, MovePageText, out bool on), bx0, Ly(2f), Lx(LootMoveX1), Ly(2f + CloseW), on);
        }
        string title = LootTitle();
        UiText.Draw(under, text, title, Lx(Pad), y0 + (TitleH * s - lh) / 2f + text.Ascent, Tx, bx0 - 2f * s);

        float c = Cell * s, lw = Math.Max(1f, MathF.Round(s)), gx0 = Lx(Pad), gx1 = Lx(Pad + LootGridW), gy0 = Ly(LootGridY);
        int first = (int)MathF.Floor(_lootTop), last = Math.Min(LootRows - 1, (int)MathF.Ceiling(_lootTop + LootViewRows) - 1);
        for (int gy = first; gy <= last; gy++)
        {
            bool read = !Loot.Blank(gy / LootModel.Rows);
            for (int cx = 0; cx < LootModel.Cols; cx++)
            {
                LootCellRect(cx, gy, out float qx, out float qy);
                if (skin != null) skin.Draw(KLootCell, qx, qy, qx + c, qy + c, read ? 0xffffffffu : BlankTint);   // not-an-offset: an rgba tint
                else
                {
                    Fill(lu, qx + 1f, qy + 1f, qx + c, qy + c, Input, read ? 1f : 0.35f);
                    Bevel(lu, qx, qy, qx + c, qy + c, raised: false, read ? 0.65f : 0.3f);
                }
            }
        }
        if (Loot.Pages > 1)
        {
            for (int gy = first; gy <= last; gy++)
            {
                if (gy % LootModel.Rows != 0 || gy == first && _lootTop == first) continue;
                LootCellRect(0, gy, out _, out float py0);
                Fill(lo, gx0, py0 - lw, gx1, py0 + lw, Accent, 0.85f);
                PageTag(lo, small, CountText(gy / LootModel.Rows + 1), gx0, py0 + lw, s);
            }
            PageTag(lo, small, CountText(first / LootModel.Rows + 1), gx0, gy0, s);
        }
        for (int i = 0; i < Loot.Count && n < icons.Length; i++)
        {
            ref InvItem it = ref Loot.Items[i];
            if (Dragging && it.Oid == _dragOid) continue;
            if (!LootCellRect(it.X, it.Y, out float ix, out float iy, it.H)) continue;
            float iw = Math.Max(1, it.W) * c, ih = Math.Max(1, it.H) * c;
            if (ItemTint(it) is uint tint and not 0) Fill(lu, ix + 1f, iy + 1f, ix + iw, iy + ih, tint, 0.32f);
            icons[n++] = new InvIcon(it.Oid, ix, iy, iw, ih, ItemAlpha(it), it.W, it.H, ClipLoot);
            StackCount(lo, small, it, ix + iw, iy + ih, s);
            if (PickedShown(loot: true, it)) Outline(lo, ix, iy, ix + iw, iy + ih, Accent2);
        }
        for (int p = first / LootModel.Rows; p <= last / LootModel.Rows; p++)
            if (Loot.Blank(p)) PageLoader(lo, p * LootModel.Rows, LootModel.Rows, _lootTop, LootViewRows, gx0, gx1, gy0, s);
        if (skin != null) EdgeRB(under, gx0, gy0, gx1, Ly(LootGridY + LootViewRows * Cell), s);
        float sx0 = Lx(Pad + LootGridW + TabGap);
        Scrollbar(under, skin, sx0, gy0, sx0 + BarW, Ly(LootGridY + LootViewRows * Cell), _lootTop, LootViewRows, LootRows, _lootScrolling);
        return n;
    }

    /// <summary>Drag feedback and the hover outline over the loot grid (the owner's <see cref="EmitOver"/> calls it for a
    /// <see cref="InvHitKind.LootCell"/> hit).</summary>
    private void LootOver(VertexBatch lo, InvHit h)
    {
        float s = S;
        if (Dragging)
        {
            InvAction? a = LootDrop(h, describe: false);
            Footprint(h, LootModel.Cols, LootModel.Rows, out int x, out int y);
            if (a is { Kind: InvActKind.Merge }) { int u = Loot.ItemAt(h.X, h.Y); x = Loot.Items[u].X; y = Loot.Items[u].Y; }
            ChromeCol col = a is { Kind: InvActKind.Refused } ? Warn : Ok;
            for (int dy = 0; dy < _dragH; dy++)
                for (int dx = 0; dx < _dragW; dx++)
                    if (x + dx < LootModel.Cols && (y + dy) / LootModel.Rows == y / LootModel.Rows && LootCellRect(x + dx, y + dy, out float cx0, out float cy0))
                        Fill(lo, cx0 + 1f, cy0 + 1f, cx0 + Cell * s, cy0 + Cell * s, col, 0.35f);
            return;
        }
        if (Loot.ItemAt(h.X, h.Y) is int i and >= 0 && LootCellRect(Loot.Items[i].X, Loot.Items[i].Y, out float ix, out float iy, Loot.Items[i].H))
            Outline(lo, ix, iy, ix + Math.Max(1, Loot.Items[i].W) * Cell * s, iy + Math.Max(1, Loot.Items[i].H) * Cell * s, Hi, 0.8f);
    }
}
