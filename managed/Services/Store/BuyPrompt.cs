using System;
using System.Globalization;
using CX.Engine;
using CX.Framework;
using CX.Services.Inventory;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Store;

/// <summary>
/// Quantity picker for buying multiple copies of a store item (<c>Shift+Left-click</c> in a merchant store).
/// Uses CX's standard <see cref="UiChrome"/> primitives at the UI design scale (<c>18px</c>/<c>15px</c>):
/// item icon &amp; name, unit price, full-width editable quantity box, slider with <c>-</c>/<c>+</c>, quick
/// preset chips (<c>1, 5, 10, 20, 50, Max</c>), live total &amp; remaining gold, and <c>Cancel</c> / <c>Buy</c>.
/// GL- and engine-free: all state transitions run through <c>cx_core::services::store</c>.
/// </summary>
internal sealed class BuyPrompt
{
    private const float WDesign = 408f, HDesign = 324f, TitleH = 32f, Pad = 14f, CloseW = 24f,
                        IconWell = 50f, IconInset = 5f, QtyH = 34f, Btn = 30f, ChipH = 30f, ChipGap = 6f,
                        SummaryH = 24f, ActionH = 34f, CancelW = 104f, ActionW = 136f;
    private const int ButtonLeft = 1;
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeyBackspace = 0x08, KeyDelete = 0x7F;          // not-an-offset: SDL keycodes
    private const uint KeyUp = 0x40000052, KeyDown = 0x40000051, KeyPageUp = 0x4000004B, KeyPageDown = 0x4000004E; // not-an-offset: SDL keycodes
    private const uint KeyHome = 0x4000004A, KeyEnd = 0x4000004D, KeyKpEnter = 0x40000058;                  // not-an-offset: SDL keycodes
    private const uint KeyKp1 = 0x40000059, KeyKp0 = 0x40000062;                                            // not-an-offset: SDL keycodes
    private const float BarH = 8f;

    private static readonly string[] ChipText = { "1", "5", "10", "20", "50", "Max" };

    public bool Open { get; private set; }
    public uint Oid { get; private set; }
    public uint TargetOwner { get; private set; }
    public string ItemName { get; private set; } = "";
    public int Max => _core.MaxQty;
    public int Qty => _core.Qty;
    public uint UnitPrice => _core.UnitPrice;
    public uint PlayerGold => _core.PlayerGold;
    public float X, Y, S = 1f;
    public float W => WDesign * S;
    public float H => HDesign * S;
    /// <summary>Invoked when the player confirms with <see cref="Qty"/> &gt;= 1: <c>(oid, qty, targetOwner)</c>.</summary>
    public Action<uint, int, uint>? Confirm;

    private RustStoreBuyPromptCore _core;
    private bool _sliding;
    private int _pressId;
    private float _mx = -1f, _my = -1f, _vw, _vh;
    private readonly WindowFrame _frame;

    private string _qtyText = "", _maxText = "", _unitText = "", _totalText = "", _remainText = "", _buyBtnText = "Buy";
    private int _qtyFor = -1, _maxFor = -1;
    private uint _unitFor = uint.MaxValue, _goldFor = uint.MaxValue;

    public BuyPrompt() => _frame = new WindowFrame(() => (X, Y, W, H), (x, y, _, _) => { X = x; Y = y; })
    {
        Snap = false,
        ShowsGrid = false,
        Viewport = () => (_vw, _vh),
        Cursor = FrameCursor.None,
    };

    private static float FitScale(float want, float vw, float vh)
    {
        float s = MathF.Max(0.5f, want);
        if (vw > 0f && vh > 0f)
        {
            float maxS = MathF.Min((vw - 24f) / WDesign, (vh - 24f) / HDesign);
            if (maxS > 0.4f && s > maxS) s = maxS;
        }
        return s;
    }

    /// <summary>Open the prompt for store item <paramref name="oid"/> centred around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public void Show(uint oid, uint targetOwner, string name, uint unitPrice, uint playerGold, int maxQty,
                     float scale, float cx, float cy, float vw, float vh)
    {
        int clampedMax = Math.Clamp(maxQty, 0, RustHost.MultiBuyMaxQty);
        int initial = clampedMax > 0 ? 1 : 0;
        Oid = oid;
        TargetOwner = targetOwner;
        ItemName = string.IsNullOrEmpty(name) ? "Item" : name;
        _core = new RustStoreBuyPromptCore
        {
            MaxQty = clampedMax,
            Qty = initial,
            UnitPrice = unitPrice,
            PlayerGold = playerGold,
            Replace = 1,
        };
        S = FitScale(scale, vw, vh);
        Open = true;
        _sliding = false;
        _pressId = 0;
        _frame.Cancel();
        _qtyFor = -1; _maxFor = -1; _unitFor = uint.MaxValue; _goldFor = uint.MaxValue;
        X = MathF.Round(cx - W / 2f);
        Y = MathF.Round(cy - H / 2f);
        _vw = vw;
        _vh = vh;
        Clamp(vw, vh);
    }

    public void Hide() { Open = false; _sliding = false; _pressId = 0; _frame.Cancel(); }

    public void CancelGestures() { _sliding = false; _pressId = 0; _frame.Cancel(); }

    /// <summary>Keep the prompt fitted and inside the screen if UI scale or viewport size changes while open.</summary>
    public void SyncScale(float scale, float vw, float vh)
    {
        if (!Open) return;
        float want = FitScale(scale, vw, vh);
        if (MathF.Abs(want - S) > 0.005f)
        {
            float cx = X + W * 0.5f, cy = Y + H * 0.5f;
            S = want;
            X = MathF.Round(cx - W * 0.5f);
            Y = MathF.Round(cy - H * 0.5f);
        }
        Clamp(vw, vh);
    }

    /// <summary>Refresh player gold / affordable max if gold changes while the prompt is open.</summary>
    public void RefreshGold(uint playerGold)
    {
        if (playerGold == _core.PlayerGold) return;
        _core.PlayerGold = playerGold;
        int max = RustHost.StoreBuyAffordableMax(_core.UnitPrice, playerGold);
        _core.MaxQty = max;
        if (_core.Qty > max) _core.Qty = max;
    }

    public void Clamp(float vw, float vh)
    {
        if (vw > 0) { _vw = vw; X = MathF.Round(Window.ClampAxis(X, W, vw)); }
        if (vh > 0) { _vh = vh; Y = MathF.Round(Window.ClampAxis(Y, H, vh)); }
    }

    public bool Contains(float px, float py) => Open && px >= X && py >= Y && px < X + W && py < Y + H;

    private void Set(int v) { _core.Qty = RustHost.StoreBuyClampQty(_core.MaxQty, v); _core.Replace = 0; }

    // ---- geometry (design px from top-left) ----

    private float Sx(float d) => X + d * S;
    private float Sy(float d) => Y + d * S;
    private bool In(float x0, float y0, float x1, float y1, float px, float py)
        => px >= Sx(x0) && px < Sx(x1) && py >= Sy(y0) && py < Sy(y1);

    private const float CloseY0 = (TitleH - CloseW) * 0.5f, CloseY1 = CloseY0 + CloseW;
    private const float CloseX1 = WDesign - 6f, CloseX0 = CloseX1 - CloseW;
    private const float HeaderY = TitleH + Pad;
    private const float QtyY = HeaderY + IconWell + 12f;
    private const float SliderY = QtyY + QtyH + 12f;
    private const float ChipY = SliderY + Btn + 12f;
    private const float DividerY = ChipY + ChipH + 9f;
    private const float SummaryY = ChipY + ChipH + 16f;
    private const float ActionY = SummaryY + SummaryH + 12f;

    private const float BoxX0 = Pad, BoxX1 = WDesign - Pad;
    private const float MinusX0 = Pad, MinusX1 = Pad + Btn, PlusX0 = WDesign - Pad - Btn, PlusX1 = WDesign - Pad;
    private const float TrackX0 = MinusX1 + 12f, TrackX1 = PlusX0 - 12f;
    private const float BuyX1 = WDesign - Pad, BuyX0 = BuyX1 - ActionW, CancelX1 = BuyX0 - 10f, CancelX0 = CancelX1 - CancelW;
    private static float ChipW => (WDesign - 2f * Pad - (ChipText.Length - 1) * ChipGap) / ChipText.Length;
    private static float ChipX0(int i) => Pad + i * (ChipW + ChipGap);

    private int ChipQty(int i) => RustHost.StoreBuyChipQty(i, _core.MaxQty);
    private float Frac => Max <= 1 ? 1f : (Qty - 1f) / (Max - 1f);

    private void SlideTo(float px)
    {
        float t = Math.Clamp((px - Sx(TrackX0)) / ((TrackX1 - TrackX0) * S), 0f, 1f);
        Set(Max <= 1 ? Max : 1 + (int)MathF.Round(t * (Max - 1)));
    }

    private static int Step(int mods) => RustHost.StoreBuyStepMods(mods);

    // ---- input ----

    public bool MouseButton(bool down, int button, float px, float py, int mods)
    {
        if (!Open) return false;
        _mx = px; _my = py;
        if (!down) { _sliding = false; _pressId = 0; _frame.Release(px, py); return true; }
        if (!Contains(px, py)) { Hide(); return true; }
        if (button != ButtonLeft) return true;
        if (In(CloseX0, CloseY0, CloseX1, CloseY1, px, py)) { UiSound.PlayButton(); Hide(); return true; }
        if (In(0f, 0f, WDesign, TitleH, px, py)) { _frame.Grab(px, py, 0); return true; }
        if (In(MinusX0, SliderY, MinusX1, SliderY + Btn, px, py)) { _pressId = 1; if (Max > 0 && Qty > 1) UiSound.PlayButton(); Set(Qty - Step(mods)); return true; }
        if (In(PlusX0, SliderY, PlusX1, SliderY + Btn, px, py)) { _pressId = 2; if (Max > 0 && Qty < Max) UiSound.PlayButton(); Set(Qty + Step(mods)); return true; }
        if (In(TrackX0 - 8f, SliderY, TrackX1 + 8f, SliderY + Btn, px, py) && Max > 0) { _sliding = true; SlideTo(px); return true; }
        for (int i = 0; i < ChipText.Length; i++)
        {
            if (In(ChipX0(i), ChipY, ChipX0(i) + ChipW, ChipY + ChipH, px, py))
            {
                int q = ChipQty(i);
                if (q >= 1 && q <= Max) { _pressId = 10 + i; UiSound.PlayButton(); Set(q); }
                return true;
            }
        }
        if (In(CancelX0, ActionY, CancelX1, ActionY + ActionH, px, py)) { UiSound.PlayButton(); Hide(); return true; }
        if (In(BuyX0, ActionY, BuyX1, ActionY + ActionH, px, py)) { if (Qty >= 1 && Max >= 1) UiSound.PlayButton(); Commit(); return true; }
        return true;
    }

    public bool MouseMove(float px, float py)
    {
        if (!Open) return false;
        _mx = px; _my = py;
        if (_frame.Motion(px, py)) return true;
        if (_sliding) { SlideTo(px); return true; }
        return Contains(px, py);
    }

    public bool MouseWheel(int dy, int mods = 0)
    {
        if (!Open) return false;
        if (dy != 0 && Contains(_mx, _my)) Set(Qty + Math.Sign(dy) * Step(mods));
        return true;
    }

    public bool Key(uint key, int mods)
    {
        if (!Open) return false;
        int digit = key >= '0' && key <= '9' ? (int)(key - '0')
                  : key >= KeyKp1 && key < KeyKp0 ? (int)(key - KeyKp1) + 1
                  : key == KeyKp0 ? 0 : -1;
        if (digit >= 0)
        {
            RustHost.StoreBuyApplyDigit(ref _core, digit);
            return true;
        }
        switch (key)
        {
            case KeyEscape: Hide(); break;
            case KeyReturn or KeyKpEnter: Commit(); break;
            case KeyBackspace: RustHost.StoreBuyApplyBackspace(ref _core); break;
            case KeyDelete: _core.Qty = 0; _core.Replace = 0; break;
            case KeyUp: Set(Qty + Step(mods)); break;
            case KeyDown: Set(Qty - Step(mods)); break;
            case KeyPageUp: Set(Qty + 10); break;
            case KeyPageDown: Set(Qty - 10); break;
            case KeyHome: Set(1); break;
            case KeyEnd: Set(Max); break;
        }
        return true;
    }

    private void Commit()
    {
        if (Qty < 1 || Max < 1) return;
        uint oid = Oid, owner = TargetOwner;
        int n = Qty;
        Hide();
        Confirm?.Invoke(oid, n, owner);
    }

    // ---- draw ----

    /// <summary>Emit one frame into <paramref name="under"/> using <see cref="UiChrome"/> (zero-alloc once warm).
    /// Returns the icon art rect inside the icon well so the caller can paint the live item icon after flushing chrome.</summary>
    public void Emit(VertexBatch under, Skin? skin, GlyphAtlas text, GlyphAtlas small,
                     out float iconX, out float iconY, out float iconSize)
    {
        iconX = Sx(Pad + IconInset);
        iconY = Sy(HeaderY + IconInset);
        iconSize = (IconWell - 2f * IconInset) * S;
        if (!Open) return;

        float s = S, lh = text.LineHeight, slh = small.LineHeight;
        bool dirtySummary = _qtyFor != Qty || _unitFor != UnitPrice || _goldFor != PlayerGold;
        if (_qtyFor != Qty)
        {
            _qtyFor = Qty;
            _qtyText = Qty.ToString("N0", CultureInfo.CurrentCulture);
            _buyBtnText = Qty >= 1 ? $"Buy x{Qty}" : "Buy";
        }
        if (_maxFor != Max)
        {
            _maxFor = Max;
            _maxText = Max > 0 ? $"max {Max.ToString("N0", CultureInfo.CurrentCulture)}" : "Can't afford";
        }
        if (_unitFor != UnitPrice)
        {
            _unitFor = UnitPrice;
            _unitText = UnitPrice == 0 ? "Free" : $"{UnitPrice.ToString("N0", CultureInfo.CurrentCulture)} gp each";
        }
        if (dirtySummary)
        {
            _goldFor = PlayerGold;
            ulong total = RustHost.StoreBuyTotalCost(Qty, UnitPrice);
            _totalText = $"Total: {total.ToString("N0", CultureInfo.CurrentCulture)} gp";
            if (total <= PlayerGold)
                _remainText = $"Left: {(PlayerGold - total).ToString("N0", CultureInfo.CurrentCulture)} gp";
            else
                _remainText = "Not enough gold";
        }

        float x0 = X, y0 = Y, x1 = X + W, y1 = Y + H;
        float bgAlpha = Math.Clamp(InventoryKnobs.Opacity.V, 0.75f, 1f);
        UiChrome.Frame(under, skin, x0, y0, x1, y1, bgAlpha);
        UiChrome.Header(under, skin, x0, y0, x1, Sy(TitleH), bgAlpha);
        UiText.Draw(under, text, "Buy multiple", Sx(Pad), y0 + (TitleH * s - lh) * 0.5f + text.Ascent, Hi, Sx(CloseX0 - 6f));
        bool closeHot = In(CloseX0, CloseY0, CloseX1, CloseY1, _mx, _my);
        UiChrome.Close(under, skin, small, Sx(CloseX0), Sy(CloseY0), Sx(CloseX1), Sy(CloseY1), closeHot);

        // Item header: recessed icon well + item name & unit price
        UiChrome.Panel(under, skin, Sx(Pad), Sy(HeaderY), Sx(Pad + IconWell), Sy(HeaderY + IconWell), alpha: bgAlpha);
        float nameX = Sx(Pad + IconWell + 12f);
        float nameMax = Sx(WDesign - Pad);
        UiText.Draw(under, text, ItemName, nameX, Sy(HeaderY + 4f) + text.Ascent, Hi, nameMax);
        UiText.Draw(under, small, _unitText, nameX, Sy(HeaderY + 29f) + small.Ascent, Warn, nameMax);

        // Full-width quantity input box: left muted max hint, right editable quantity
        float bx0 = Sx(BoxX0), by0 = Sy(QtyY), bx1 = Sx(BoxX1), by1 = Sy(QtyY + QtyH);
        UiChrome.Edit(under, skin, bx0, by0, bx1, by1, focused: true, alpha: bgAlpha);
        float qw = UiText.Measure(text, _qtyText);
        float qx = bx1 - 10f * s - qw;
        float qbase = by0 + (by1 - by0 - lh) * 0.5f + text.Ascent;
        if (_core.Replace != 0 && Qty > 0)
            Fill(under, qx - 3f * s, by0 + 4f * s, qx + qw + 3f * s, by1 - 4f * s, Selected, 0.72f);
        UiText.Draw(under, text, _qtyText, qx, qbase, Max > 0 ? Hi : Off, bx1 - 4f * s);
        if (_core.Replace == 0)
            Fill(under, bx1 - 8f * s, qbase - text.Ascent, bx1 - 7f * s, qbase - text.Ascent + lh, Hi);
        UiText.Draw(under, small, _maxText, bx0 + 10f * s, by0 + (by1 - by0 - slh) * 0.5f + small.Ascent,
                    Max > 0 ? Tx2 : Off, qx - 10f * s);

        // Slider row: - button, track (split around native thumb so it never draws through it), + button
        DrawButton(under, skin, text, MinusX0, SliderY, MinusX1, SliderY + Btn, "-", Max > 0 && Qty > 1, primary: false, pressed: _pressId == 1);
        DrawButton(under, skin, text, PlusX0, SliderY, PlusX1, SliderY + Btn, "+", Max > 0 && Qty < Max, primary: false, pressed: _pressId == 2);
        float tx0 = Sx(TrackX0), tx1 = Sx(TrackX1), ty = Sy(SliderY + Btn * 0.5f), th = BarH * s;
        float knobX = tx0 + Frac * (tx1 - tx0);
        bool knobHot = _sliding || In(TrackX0 - 8f, SliderY, TrackX1 + 8f, SliderY + Btn, _mx, _my);
        float kh = 13f * s, aspect = skin?.Aspect(NativeChrome.Slider) ?? 0f;
        float kw2 = aspect > 0f ? kh * aspect : 8f * s;
        if (skin != null)
        {
            float leftEnd = MathF.Min(tx1, knobX - kw2);
            float rightStart = MathF.Max(tx0, knobX + kw2);
            if (leftEnd > tx0 + 0.5f)
            {
                Fill(under, tx0, ty - th * 0.5f, leftEnd, ty + th * 0.5f, Track, 0.9f);
                Fill(under, tx0 + 1f, ty - th * 0.5f + 1f, leftEnd, ty + th * 0.5f - 1f, Accent, 0.85f);
            }
            if (tx1 > rightStart + 0.5f)
                Fill(under, rightStart, ty - th * 0.5f, tx1, ty + th * 0.5f, Track, 0.9f);
            skin.Draw(NativeChrome.Slider, knobX - kw2, ty - kh, knobX + kw2, ty + kh, InventoryWindow.ArtTint(knobHot));
        }
        else
        {
            Fill(under, tx0, ty - th * 0.5f, tx1, ty + th * 0.5f, Track);
            Bevel(under, tx0, ty - th * 0.5f, tx1, ty + th * 0.5f, raised: false, 0.8f);
            if (knobX > tx0 + 1f)
                Fill(under, tx0 + 1f, ty - th * 0.5f + 1f, knobX, ty + th * 0.5f - 1f, Accent, 0.85f);
            Fill(under, knobX - kw2, ty - kh, knobX + kw2, ty + kh, knobHot ? Accent2 : Accent);
            Bevel(under, knobX - kw2, ty - kh, knobX + kw2, ty + kh, raised: !_sliding);
        }

        // Quick preset chips: 1, 5, 10, 20, 50, Max
        for (int i = 0; i < ChipText.Length; i++)
        {
            float cx0 = ChipX0(i), cx1 = cx0 + ChipW;
            int q = ChipQty(i);
            bool enabled = q >= 1 && q <= Max;
            bool selected = enabled && Qty == q && (i < ChipText.Length - 1 || (Max != 1 && Max != 5 && Max != 10 && Max != 20 && Max != 50));
            DrawButton(under, skin, small, cx0, ChipY, cx1, ChipY + ChipH, ChipText[i], enabled, primary: selected, pressed: _pressId == 10 + i);
        }

        // Subtle divider + total cost & remaining gold summary
        Fill(under, Sx(Pad), Sy(DividerY), Sx(WDesign - Pad), Sy(DividerY) + 1f, Border, 0.6f);
        float sumBase = Sy(SummaryY) + (SummaryH * s - slh) * 0.5f + small.Ascent;
        bool affordable = RustHost.StoreBuyTotalCost(Qty, UnitPrice) <= PlayerGold && Max > 0;
        float remW = UiText.Measure(small, _remainText);
        float remX = Sx(WDesign - Pad) - remW;
        UiText.Draw(under, small, _totalText, Sx(Pad), sumBase, Warn, remX - 10f * s);
        UiText.Draw(under, small, _remainText, remX, sumBase, affordable ? Tx2 : Off, Sx(WDesign - Pad));

        // Cancel & Buy buttons
        DrawButton(under, skin, text, CancelX0, ActionY, CancelX1, ActionY + ActionH, "Cancel", true, primary: false, pressed: false);
        DrawButton(under, skin, text, BuyX0, ActionY, BuyX1, ActionY + ActionH, _buyBtnText, Qty >= 1 && Max >= 1, primary: true, pressed: false);
    }

    private void DrawButton(VertexBatch under, Skin? skin, GlyphAtlas font, float x0, float y0, float x1, float y1,
                            string label, bool enabled, bool primary, bool pressed)
    {
        float rx0 = Sx(x0), ry0 = Sy(y0), rx1 = Sx(x1), ry1 = Sy(y1);
        bool hot = enabled && In(x0, y0, x1, y1, _mx, _my);
        bool down = enabled && pressed && hot;
        UiChrome.Button(under, skin, rx0, ry0, rx1, ry1, active: primary, hot: hot, alpha: enabled ? 1f : 0.5f, pressed: down);
        float po = UiChrome.PressOffset(down);
        float tw = UiText.Measure(font, label);
        float tx = rx0 + (rx1 - rx0 - tw) * 0.5f + po;
        float ty = ry0 + (ry1 - ry0 - font.LineHeight) * 0.5f + font.Ascent + po;
        UiText.Draw(under, font, label, tx, ty, !enabled ? Tx3 : primary || hot ? Hi : Tx, rx1 - 2f);
    }

    // ---- self-check ----

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BuyPrompt.SelfCheck");
        var p = new BuyPrompt();
        uint gotOid = 0, gotOwner = 0;
        int gotQty = -1;
        p.Confirm = (oid, qty, owner) => { gotOid = oid; gotQty = qty; gotOwner = owner; };

        p.Show(0x1234, 0x7f000000, "Healing Potion", 50, 1250, 25, 1f, 500f, 400f, 1920f, 1080f);
        check.Expect(p.Open && p.Qty == 1 && p.Max == 25, "opens on qty 1 with max 25");

        p.Key('1', 0); p.Key('5', 0);
        check.Expect(p.Qty == 15, "first digit replaces 1, second appends -> 15");
        p.Key('9', 0);
        check.Expect(p.Qty == 25, "typing past affordable max clamps to 25");
        p.Key(KeyBackspace, 0);
        check.Expect(p.Qty == 2, "Backspace drops last digit -> 2");
        p.Key(KeyUp, SdlKeymod.Shift);
        check.Expect(p.Qty == 7, "Shift+Up adds 5 -> 7");
        p.Key(KeyUp, SdlKeymod.Ctrl);
        check.Expect(p.Qty == 17, "Ctrl+Up adds 10 -> 17");
        p.Key(KeyDown, 0);
        check.Expect(p.Qty == 16, "Down subtracts 1 -> 16");

        float Cx(float d) => p.X + d * p.S;
        float Cy(float d) => p.Y + d * p.S;
        // Click "10" chip (index 2)
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(2) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 10, "chip 10 sets qty=10");
        // Click "50" chip (index 4) exceeds max=25 -> inert
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(4) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 10, "chip above max does nothing");
        // Click "Max" chip (index 5) -> 25
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(5) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 25, "Max chip sets qty=25");

        // Confirm via Enter
        p.Key(KeyReturn, 0);
        check.Expect(!p.Open && gotOid == 0x1234 && gotQty == 25 && gotOwner == 0x7f000000, "Enter confirms oid/qty/owner and closes");

        // Esc cancels without firing Confirm
        gotQty = -1;
        p.Show(0x5555, 0x7f000000, "Arrow", 10, 500, 50, 1f, 500f, 400f, 1920f, 1080f);
        p.Key(KeyEscape, 0);
        check.Expect(!p.Open && gotQty == -1, "Esc cancels without buying");

        // Cannot confirm when max == 0 (unaffordable)
        p.Show(0x5555, 0x7f000000, "Expensive Armor", 5000, 100, 0, 1f, 500f, 400f, 1920f, 1080f);
        p.Key(KeyReturn, 0);
        check.Expect(p.Open && gotQty == -1, "unaffordable prompt cannot confirm");

        // Large UI scale fits inside a 1280x720 viewport
        p.Show(0x1234, 0x7f000000, "Healing Potion", 50, 1250, 25, 3f, 640f, 360f, 1280f, 720f);
        check.Expect(p.W <= 1280f && p.H <= 720f && p.X >= 0f && p.Y >= 0f, "3x scale fits cleanly inside 1280x720");

        // Warm emit is zero-alloc
        p.Show(0x1234, 0x7f000000, "Healing Potion", 50, 1250, 25, 1f, 500f, 400f, 1920f, 1080f);
        var b = new VertexBatch(0f, 0f);
        var atlas = new GlyphAtlas { LineHeight = 20f, Ascent = 15f };
        p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _);
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 50; i++) { b.Clear(); p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _); }
        check.Expect(before.Delta() == 0, "warm Emit allocates nothing");
        p.Hide();
        log.Info(check.Ok ? "BuyPrompt.SelfCheck: passed" : "BuyPrompt.SelfCheck: FAILED");
    }
}
