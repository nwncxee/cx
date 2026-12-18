using System;
using System.Globalization;
using System.Threading;
using CX.Engine;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Mode of the shared modal <see cref="QuantityPrompt"/> dialog.</summary>
internal enum QuantityPromptMode : byte
{
    Buy = 0,
    Sell = 1,
    Gold = 2,
}

/// <summary>
/// Shared modal quantity picker used across CX for buying stackable store items, selling partial or full
/// inventory stacks, and dropping gold. Built directly on <see cref="CX.Ui"/> primitives: <see cref="UiChrome"/>,
/// <see cref="WindowFrame"/> (with alignment-grid, screen-edge, and neighbour snapping plus title-bar move cursor),
/// and Verus-verified Rust cores (<c>cx_core::services::store</c> and <c>cx_core::services::inventory</c>).
/// GL- and engine-free; warm <see cref="Emit"/> allocates nothing.
/// </summary>
internal sealed class QuantityPrompt
{
    private const float WDesign = 408f, HDesign = 324f, TitleH = 32f, Pad = 14f, CloseW = 24f,
                        IconWell = 50f, IconInset = 5f, QtyH = 34f, Btn = 30f, ChipH = 30f, ChipGap = 6f,
                        SummaryH = 24f, ActionH = 34f, CancelW = 104f, ActionW = 136f;
    private const int ButtonLeft = 1;
    private const uint KeyEscape = 0x1B, KeyReturn = 0x0D, KeyBackspace = 0x08, KeyDelete = 0x7F;          // not-an-offset: SDL keycodes
    private const uint KeyUp = 0x40000052, KeyDown = 0x40000051, KeyPageUp = 0x4000004B, KeyPageDown = 0x4000004E; // not-an-offset: SDL keycodes
    private const uint KeyHome = 0x4000004A, KeyEnd = 0x4000004D, KeyKpEnter = 0x40000058;                  // not-an-offset: SDL keycodes
    private const uint KeyKp1 = 0x40000059, KeyKp0 = 0x40000062;                                            // not-an-offset: SDL keycodes
    private const uint CancelStrRef = 67, DropStrRef = 553;
    private const float BarH = 8f;

    /// <summary>Standard design pixel heights for <see cref="QuantityPrompt"/> text and secondary labels.</summary>
    public const float TextDesignPx = 18f, SmallDesignPx = 15f;

    private static readonly string[] TradeChipText = { "1", "5", "10", "20", "50", "Max" };
    private static readonly string[] GoldChipText = { "1", "10", "100", "1000", "Half", "All" };

    public bool Open { get; private set; }
    public QuantityPromptMode Mode { get; private set; }
    public uint Oid { get; private set; }
    public uint TargetOwner { get; private set; }
    public string ItemName { get; private set; } = "";
    public int Max => Mode == QuantityPromptMode.Gold ? _goldCore.Max : _tradeCore.MaxQty;
    public int Qty => Mode == QuantityPromptMode.Gold ? _goldCore.Amount : _tradeCore.Qty;
    public uint UnitPrice => _tradeCore.UnitPrice;
    public uint PlayerGold => _tradeCore.PlayerGold;
    public byte CapReason { get; private set; }
    public int MaxStack { get; private set; } = 1;
    public int StackSize { get; private set; } = 1;
    public float X, Y, S = 1f;
    public float W => WDesign * S;
    public float H => HDesign * S;
    public bool Placing => _frame.Placing;

    /// <summary>Invoked when the player confirms a buy: <c>(oid, qty, targetOwner)</c>.</summary>
    public Action<uint, int, uint>? ConfirmBuy;
    /// <summary>Invoked when the player confirms a sell: <c>(oid, qty)</c>.</summary>
    public Action<uint, int>? ConfirmSell;
    /// <summary>Invoked when the player confirms a gold drop: <c>(amount)</c>.</summary>
    public Action<int>? ConfirmGold;

    private RustStoreBuyPromptCore _tradeCore;
    private RustInvGoldCore _goldCore;
    private uint _sellBaseCost;
    private int _storeGold = -1, _maxBuyPrice = -1;
    private byte _markDown, _bmMarkDown;
    private bool _stolen;
    private bool _sliding;
    private int _pressId;
    private float _mx = -1f, _my = -1f, _vw, _vh;
    private readonly WindowFrame _frame;
    private Window? _hostWindow;

    private string _cancelWord = "Cancel", _dropWord = "Drop";
    private string _qtyText = "", _maxText = "", _unitText = "", _totalText = "", _remainText = "", _actBtnText = "Buy";
    private int _qtyFor = -1, _maxFor = -1, _storeGoldFor = int.MinValue, _stackFor = -1, _maxStackFor = -1;
    private uint _unitFor = uint.MaxValue, _goldFor = uint.MaxValue;
    private byte _reasonFor = byte.MaxValue, _modeFor = byte.MaxValue;

    public QuantityPrompt()
    {
        _frame = new WindowFrame(() => (X, Y, W, H), (x, y, _, _) => { X = x; Y = y; SyncHostRect(); })
        {
            Snap = true,
            SnapNeighbours = true,
            ShowsGrid = true,
            Clamp = true,
            Viewport = () => _vw > 0f && _vh > 0f ? (_vw, _vh) : WindowSnap.Viewport,
            Cursor = FrameCursor.Zones,
            MoveHandle = (px, py) => Open && In(0f, 0f, WDesign, TitleH, px, py),
            CursorVeto = (px, py) => Open && In(CloseX0, CloseY0, CloseX1, CloseY1, px, py),
        };
    }

    /// <summary>Bind this prompt's <see cref="WindowFrame"/> to <paramref name="win"/> so the UI framework supplies
    /// its move cursor over the title bar (vetoed on the close button) and keeps <paramref name="win"/>'s rect in sync.</summary>
    public void AttachWindow(Window win)
    {
        _hostWindow = win;
        win.Frame = _frame;
        SyncHostRect();
    }

    private void SyncHostRect()
    {
        if (_hostWindow is not { } w) return;
        w.X = X;
        w.Y = Y;
        w.W = W;
        w.H = H;
    }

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

    private void ResetCacheAndPlace(float scale, float cx, float cy, float vw, float vh)
    {
        S = FitScale(scale, vw, vh);
        Open = true;
        _sliding = false;
        _pressId = 0;
        _frame.Cancel();
        _qtyFor = -1; _maxFor = -1; _unitFor = uint.MaxValue; _goldFor = uint.MaxValue;
        _storeGoldFor = int.MinValue; _stackFor = -1; _maxStackFor = -1;
        _reasonFor = byte.MaxValue; _modeFor = byte.MaxValue;
        X = MathF.Round(cx - W * 0.5f);
        Y = MathF.Round(cy - H * 0.5f);
        _vw = vw;
        _vh = vh;
        Clamp(vw, vh);
    }

    /// <summary>Open in Buy mode for store item <paramref name="oid"/> centred around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public void ShowBuy(uint oid, uint targetOwner, string name, in RustStoreBuyQuote q,
                        float scale, float cx, float cy, float vw, float vh)
    {
        int clampedMax = Math.Clamp(q.AffordableMax, 0, RustHost.MultiBuyMaxQty);
        Mode = QuantityPromptMode.Buy;
        Oid = oid;
        TargetOwner = targetOwner;
        ItemName = string.IsNullOrEmpty(name) ? "Item" : name;
        CapReason = q.CapReason;
        MaxStack = Math.Max(1, q.MaxStack);
        StackSize = Math.Max(1, q.StoreStack);
        _cancelWord = "Cancel";
        _tradeCore = new RustStoreBuyPromptCore
        {
            MaxQty = clampedMax,
            Qty = clampedMax > 0 ? 1 : 0,
            UnitPrice = q.UnitPrice,
            PlayerGold = q.PlayerGold,
            Replace = 1,
        };
        ResetCacheAndPlace(scale, cx, cy, vw, vh);
    }

    /// <summary>Open in Sell mode for player stack <paramref name="oid"/> centred around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public void ShowSell(uint oid, string name, in RustStoreSellQuote q,
                         float scale, float cx, float cy, float vw, float vh)
    {
        int stack = Math.Max(1, q.StackSize);
        int clampedMax = Math.Clamp(q.SellMax, 0, Math.Min(stack, RustHost.MultiBuyMaxQty));
        Mode = QuantityPromptMode.Sell;
        Oid = oid;
        TargetOwner = 0;
        ItemName = string.IsNullOrEmpty(name) ? "Item" : name;
        CapReason = q.CapReason;
        MaxStack = Math.Max(1, q.MaxStack);
        StackSize = stack;
        _cancelWord = "Cancel";
        _sellBaseCost = q.BaseCost;
        _storeGold = q.StoreGold;
        _maxBuyPrice = q.MaxBuyPrice;
        _markDown = q.MarkDown;
        _bmMarkDown = q.BmMarkDown;
        _stolen = q.Stolen != 0;
        _tradeCore = new RustStoreBuyPromptCore
        {
            MaxQty = clampedMax,
            Qty = clampedMax > 0 ? 1 : 0,
            UnitPrice = RustHost.StoreSellStackPrice(1, stack, _sellBaseCost, _stolen, _markDown, _bmMarkDown, _maxBuyPrice),
            PlayerGold = 0,
            Replace = 1,
        };
        ResetCacheAndPlace(scale, cx, cy, vw, vh);
    }

    /// <summary>Open in Drop Gold mode with the full purse preselected (matching the stock panel's default),
    /// centred around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public void ShowGold(int maxGold, float scale, float cx, float cy, float vw, float vh)
    {
        int clamped = Math.Max(0, maxGold);
        Mode = QuantityPromptMode.Gold;
        Oid = 0;
        TargetOwner = 0;
        ItemName = "Gold";
        CapReason = 0;
        MaxStack = 1;
        StackSize = 1;
        string cancel = Native.TlkText(CancelStrRef);
        string drop = Native.TlkText(DropStrRef);
        _cancelWord = string.IsNullOrWhiteSpace(cancel) ? "Cancel" : cancel;
        _dropWord = string.IsNullOrWhiteSpace(drop) ? "Drop" : drop;
        _goldCore = new RustInvGoldCore { Max = clamped, Amount = clamped, Replace = 1 };
        ResetCacheAndPlace(scale, cx, cy, vw, vh);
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

    /// <summary>Refresh player gold &amp; buy cap if gold changes while open in Buy mode.</summary>
    public void RefreshBuy(in RustStoreBuyQuote q)
    {
        if (Mode != QuantityPromptMode.Buy) return;
        if (q.PlayerGold == _tradeCore.PlayerGold && q.AffordableMax == _tradeCore.MaxQty && q.CapReason == CapReason) return;
        _tradeCore.PlayerGold = q.PlayerGold;
        int max = Math.Clamp(q.AffordableMax, 0, RustHost.MultiBuyMaxQty);
        _tradeCore.MaxQty = max;
        CapReason = q.CapReason;
        if (_tradeCore.Qty > max) _tradeCore.Qty = max;
    }

    /// <summary>Refresh merchant gold &amp; stack size if either changes while open in Sell mode.</summary>
    public void RefreshSell(in RustStoreSellQuote q)
    {
        if (Mode != QuantityPromptMode.Sell) return;
        int stack = Math.Max(1, q.StackSize);
        int max = Math.Clamp(q.SellMax, 0, Math.Min(stack, RustHost.MultiBuyMaxQty));
        if (q.StoreGold == _storeGold && stack == StackSize && max == _tradeCore.MaxQty && q.CapReason == CapReason) return;
        _storeGold = q.StoreGold;
        _sellBaseCost = q.BaseCost;
        StackSize = stack;
        _tradeCore.MaxQty = max;
        CapReason = q.CapReason;
        if (_tradeCore.Qty > max) _tradeCore.Qty = max;
    }

    /// <summary>Refresh purse ceiling if gold arrives or leaves while open in Gold mode.</summary>
    public void SetGoldMax(int maxGold)
    {
        if (Mode != QuantityPromptMode.Gold) return;
        int clamped = Math.Max(0, maxGold);
        if (clamped == _goldCore.Max) return;
        _goldCore.Max = clamped;
        _goldCore.Amount = Math.Min(_goldCore.Amount, clamped);
    }

    public void Clamp(float vw, float vh)
    {
        if (vw > 0) { _vw = vw; X = MathF.Round(Window.ClampAxis(X, W, vw)); }
        if (vh > 0) { _vh = vh; Y = MathF.Round(Window.ClampAxis(Y, H, vh)); }
        SyncHostRect();
    }

    public bool Contains(float px, float py) => Open && px >= X && py >= Y && px < X + W && py < Y + H;

    private bool IsReplacing => Mode == QuantityPromptMode.Gold ? _goldCore.Replace != 0 : _tradeCore.Replace != 0;

    private void Set(int v)
    {
        if (Mode == QuantityPromptMode.Gold)
        {
            _goldCore.Amount = RustHost.InvGoldClampSet(_goldCore.Max, v);
            _goldCore.Replace = 0;
        }
        else
        {
            _tradeCore.Qty = RustHost.StoreBuyClampQty(_tradeCore.MaxQty, v);
            _tradeCore.Replace = 0;
        }
    }

    private uint SellPayout(int qty)
        => RustHost.StoreSellStackPrice(qty, StackSize, _sellBaseCost, _stolen, _markDown, _bmMarkDown, _maxBuyPrice);

    private bool CanCommit()
    {
        if (Qty < 1 || Max < 1) return false;
        if (Mode == QuantityPromptMode.Gold) return Qty <= Max;
        if (Mode == QuantityPromptMode.Buy)
            return RustHost.StoreBuyTotalCost(Qty, UnitPrice) <= PlayerGold;
        uint payout = SellPayout(Qty);
        return payout > 0 && (_storeGold < 0 || payout <= (uint)_storeGold);
    }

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
    private const float ConfirmX1 = WDesign - Pad, ConfirmX0 = ConfirmX1 - ActionW, CancelX1 = ConfirmX0 - 10f, CancelX0 = CancelX1 - CancelW;
    private const int ChipCount = 6;
    private static float ChipW => (WDesign - 2f * Pad - (ChipCount - 1) * ChipGap) / ChipCount;
    private static float ChipX0(int i) => Pad + i * (ChipW + ChipGap);

    private int ChipQty(int i)
        => Mode == QuantityPromptMode.Gold
            ? RustHost.InvGoldChipAmount(i, _goldCore.Max)
            : RustHost.StoreBuyChipQty(i, _tradeCore.MaxQty);

    private float Frac => Max <= 1 ? 1f : (Qty - 1f) / (Max - 1f);

    private void SlideTo(float px)
    {
        float t = Math.Clamp((px - Sx(TrackX0)) / ((TrackX1 - TrackX0) * S), 0f, 1f);
        Set(Max <= 1 ? Max : 1 + (int)MathF.Round(t * (Max - 1)));
    }

    private int Step(int mods)
        => Mode == QuantityPromptMode.Gold
            ? RustHost.InvGoldStepMods(mods)
            : RustHost.StoreBuyStepMods(mods);

    // ---- input ----

    public bool MouseButton(bool down, int button, float px, float py, int mods)
    {
        if (!Open) return false;
        _mx = px; _my = py;
        if (!down) { _sliding = false; _pressId = 0; _frame.Release(px, py); return true; }
        if (!Contains(px, py)) { Hide(); return true; }
        if (button != ButtonLeft) return true;
        if (In(CloseX0, CloseY0, CloseX1, CloseY1, px, py)) { UiSound.PlayButton(); Hide(); return true; }
        if (_frame.Press(px, py)) return true;
        if (In(MinusX0, SliderY, MinusX1, SliderY + Btn, px, py)) { _pressId = 1; if (Max > 0 && Qty > 1) UiSound.PlayButton(); Set(Qty - Step(mods)); return true; }
        if (In(PlusX0, SliderY, PlusX1, SliderY + Btn, px, py)) { _pressId = 2; if (Max > 0 && Qty < Max) UiSound.PlayButton(); Set(Qty + Step(mods)); return true; }
        if (In(TrackX0 - 8f, SliderY, TrackX1 + 8f, SliderY + Btn, px, py) && Max > 0) { _sliding = true; SlideTo(px); return true; }
        for (int i = 0; i < ChipCount; i++)
        {
            if (In(ChipX0(i), ChipY, ChipX0(i) + ChipW, ChipY + ChipH, px, py))
            {
                int q = ChipQty(i);
                if (q >= 1 && q <= Max) { _pressId = 10 + i; UiSound.PlayButton(); Set(q); }
                return true;
            }
        }
        if (In(CancelX0, ActionY, CancelX1, ActionY + ActionH, px, py)) { UiSound.PlayButton(); Hide(); return true; }
        if (In(ConfirmX0, ActionY, ConfirmX1, ActionY + ActionH, px, py)) { if (CanCommit()) UiSound.PlayButton(); Commit(); return true; }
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
        if (dy != 0 && Contains(_mx, _my))
        {
            int delta = Mode == QuantityPromptMode.Gold ? Math.Max(1, Max / 100) : Step(mods);
            Set(Qty + Math.Sign(dy) * delta);
        }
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
            if (Mode == QuantityPromptMode.Gold) RustHost.InvGoldApplyDigit(ref _goldCore, digit);
            else RustHost.StoreBuyApplyDigit(ref _tradeCore, digit);
            return true;
        }
        switch (key)
        {
            case KeyEscape: Hide(); break;
            case KeyReturn or KeyKpEnter: Commit(); break;
            case KeyBackspace:
                if (Mode == QuantityPromptMode.Gold) RustHost.InvGoldApplyBackspace(ref _goldCore);
                else RustHost.StoreBuyApplyBackspace(ref _tradeCore);
                break;
            case KeyDelete:
                if (Mode == QuantityPromptMode.Gold) { _goldCore.Amount = 0; _goldCore.Replace = 0; }
                else { _tradeCore.Qty = 0; _tradeCore.Replace = 0; }
                break;
            case KeyUp: Set(Qty + Step(mods)); break;
            case KeyDown: Set(Qty - Step(mods)); break;
            case KeyPageUp: Set(Qty + (Mode == QuantityPromptMode.Gold ? Math.Max(1, Max / 10) : 10)); break;
            case KeyPageDown: Set(Qty - (Mode == QuantityPromptMode.Gold ? Math.Max(1, Max / 10) : 10)); break;
            case KeyHome: Set(1); break;
            case KeyEnd: Set(Max); break;
        }
        return true;
    }

    private void Commit()
    {
        if (!CanCommit()) return;
        QuantityPromptMode mode = Mode;
        uint oid = Oid, owner = TargetOwner;
        int n = Qty;
        Hide();
        if (mode == QuantityPromptMode.Gold) ConfirmGold?.Invoke(n);
        else if (mode == QuantityPromptMode.Sell) ConfirmSell?.Invoke(oid, n);
        else ConfirmBuy?.Invoke(oid, n, owner);
    }

    // ---- draw ----

    private string FormatCapHint()
    {
        if (Mode == QuantityPromptMode.Gold)
            return $"of {Max.ToString("N0", CultureInfo.CurrentCulture)} gp";
        if (Mode == QuantityPromptMode.Sell)
        {
            if (Max <= 0)
                return CapReason == RustHost.CapReasonMerchantGold ? "Merchant lacks gold" : "Can't sell";
            string maxStr = Max.ToString("N0", CultureInfo.CurrentCulture);
            return CapReason switch
            {
                RustHost.CapReasonMerchantGold => $"max {maxStr} (merchant gold)",
                RustHost.CapReasonInStack => $"max {maxStr} (in stack)",
                _ => $"max {maxStr}",
            };
        }
        if (Max <= 0) return "Can't afford";
        string buyMax = Max.ToString("N0", CultureInfo.CurrentCulture);
        return CapReason switch
        {
            RustHost.CapReasonGold => $"max {buyMax} (gold)",
            RustHost.CapReasonBagLimit => $"max {buyMax} (bag limit)",
            RustHost.CapReasonBatchCap => $"max {buyMax} (batch cap)",
            _ => $"max {buyMax}",
        };
    }

    private string FormatSubtitle()
    {
        if (Mode == QuantityPromptMode.Gold)
            return $"Purse: {Max.ToString("N0", CultureInfo.CurrentCulture)} gp";
        if (Mode == QuantityPromptMode.Sell)
        {
            uint unit = SellPayout(1);
            if (unit > 0)
                return $"{unit.ToString("N0", CultureInfo.CurrentCulture)} gp each  ·  Stack of {StackSize.ToString("N0", CultureInfo.CurrentCulture)}";
            uint full = SellPayout(StackSize);
            return $"Stack of {StackSize.ToString("N0", CultureInfo.CurrentCulture)}  ·  {full.ToString("N0", CultureInfo.CurrentCulture)} gp full";
        }
        string pricePart = UnitPrice == 0
            ? (StackSize > 1 ? $"Free / {StackSize}x" : "Free")
            : (StackSize > 1
                ? $"{UnitPrice.ToString("N0", CultureInfo.CurrentCulture)} gp / {StackSize}x"
                : $"{UnitPrice.ToString("N0", CultureInfo.CurrentCulture)} gp each");
        return $"{pricePart}  ·  Stacks to {MaxStack.ToString("N0", CultureInfo.CurrentCulture)}";
    }

    /// <summary>Emit one frame into <paramref name="under"/> using <see cref="UiChrome"/> (zero-alloc once warm).
    /// Returns the icon art rect inside the icon well so the caller can paint the live item or gold icon after flushing chrome.</summary>
    public void Emit(VertexBatch under, Skin? skin, GlyphAtlas text, GlyphAtlas small,
                     out float iconX, out float iconY, out float iconSize, float bgAlpha = 0.97f)
    {
        iconX = Sx(Pad + IconInset);
        iconY = Sy(HeaderY + IconInset);
        iconSize = (IconWell - 2f * IconInset) * S;
        if (!Open) return;

        float s = S, lh = text.LineHeight, slh = small.LineHeight;
        bool gold = Mode == QuantityPromptMode.Gold;
        bool sell = Mode == QuantityPromptMode.Sell;
        bool modeChanged = _modeFor != (byte)Mode;
        bool dirtySummary = modeChanged || _qtyFor != Qty || _maxFor != Max || _unitFor != UnitPrice
                         || _goldFor != PlayerGold || _storeGoldFor != _storeGold || _stackFor != StackSize;

        if (modeChanged || _qtyFor != Qty)
        {
            _qtyFor = Qty;
            _qtyText = Qty.ToString("N0", CultureInfo.CurrentCulture);
            _actBtnText = gold ? _dropWord
                : sell ? (Qty >= 1 ? $"Sell x{Qty}" : "Sell")
                : (Qty >= 1 ? $"Buy x{Qty}" : "Buy");
        }
        if (modeChanged || _maxFor != Max || _reasonFor != CapReason)
        {
            _maxFor = Max;
            _reasonFor = CapReason;
            _maxText = FormatCapHint();
            if (gold) _unitText = FormatSubtitle();
        }
        if (modeChanged || _unitFor != UnitPrice || _stackFor != StackSize || _maxStackFor != MaxStack)
        {
            _unitFor = UnitPrice;
            _stackFor = StackSize;
            _maxStackFor = MaxStack;
            _unitText = FormatSubtitle();
        }
        if (dirtySummary)
        {
            _modeFor = (byte)Mode;
            _goldFor = PlayerGold;
            _storeGoldFor = _storeGold;
            if (gold)
            {
                int rem = Math.Max(0, Max - Qty);
                _totalText = $"Drop: {Qty.ToString("N0", CultureInfo.CurrentCulture)} gp";
                _remainText = $"Left: {rem.ToString("N0", CultureInfo.CurrentCulture)} gp";
            }
            else if (sell)
            {
                uint payout = SellPayout(Qty);
                _totalText = payout > 0
                    ? $"Receive: +{payout.ToString("N0", CultureInfo.CurrentCulture)} gp"
                    : "Worth 0 gp (can't sell)";
                if (_storeGold < 0)
                    _remainText = "Merchant: unlimited";
                else if (payout <= (uint)_storeGold)
                    _remainText = $"Merchant: {(_storeGold - (long)payout).ToString("N0", CultureInfo.CurrentCulture)} gp left";
                else
                    _remainText = "Merchant lacks gold";
            }
            else
            {
                ulong total = RustHost.StoreBuyTotalCost(Qty, UnitPrice);
                _totalText = StackSize > 1 && Qty > 0
                    ? $"Total: {total.ToString("N0", CultureInfo.CurrentCulture)} gp ({((long)Qty * StackSize).ToString("N0", CultureInfo.CurrentCulture)}x)"
                    : $"Total: {total.ToString("N0", CultureInfo.CurrentCulture)} gp";
                _remainText = total <= PlayerGold
                    ? $"Left: {(PlayerGold - total).ToString("N0", CultureInfo.CurrentCulture)} gp"
                    : "Not enough gold";
            }
        }

        float x0 = X, y0 = Y, x1 = X + W, y1 = Y + H;
        float alpha = Math.Clamp(bgAlpha, 0.75f, 1f);
        UiChrome.Frame(under, skin, x0, y0, x1, y1, alpha);
        UiChrome.Header(under, skin, x0, y0, x1, Sy(TitleH), alpha);
        string title = gold ? "Drop gold" : sell ? "Sell multiple" : "Buy multiple";
        UiText.Draw(under, text, title, Sx(Pad), y0 + (TitleH * s - lh) * 0.5f + text.Ascent, Hi, Sx(CloseX0 - 6f));
        bool closeHot = In(CloseX0, CloseY0, CloseX1, CloseY1, _mx, _my);
        UiChrome.Close(under, skin, small, Sx(CloseX0), Sy(CloseY0), Sx(CloseX1), Sy(CloseY1), closeHot);

        // Header: recessed icon well + item/gold name & subtitle
        UiChrome.Panel(under, skin, Sx(Pad), Sy(HeaderY), Sx(Pad + IconWell), Sy(HeaderY + IconWell), alpha: alpha);
        float nameX = Sx(Pad + IconWell + 12f);
        float nameMax = Sx(WDesign - Pad);
        UiText.Draw(under, text, ItemName, nameX, Sy(HeaderY + 4f) + text.Ascent, Hi, nameMax);
        UiText.Draw(under, small, _unitText, nameX, Sy(HeaderY + 29f) + small.Ascent, Warn, nameMax);

        // Full-width editable quantity box: left muted cap hint, right editable quantity
        float bx0 = Sx(BoxX0), by0 = Sy(QtyY), bx1 = Sx(BoxX1), by1 = Sy(QtyY + QtyH);
        UiChrome.Edit(under, skin, bx0, by0, bx1, by1, focused: true, alpha: alpha);
        float qw = UiText.Measure(text, _qtyText);
        float qx = bx1 - 10f * s - qw;
        float qbase = by0 + (by1 - by0 - lh) * 0.5f + text.Ascent;
        bool replacing = IsReplacing;
        if (replacing && Qty > 0)
            Fill(under, qx - 3f * s, by0 + 4f * s, qx + qw + 3f * s, by1 - 4f * s, Selected, 0.72f);
        UiText.Draw(under, text, _qtyText, qx, qbase, Max > 0 ? (gold ? Warn : Hi) : Off, bx1 - 4f * s);
        if (!replacing)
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
            skin.Draw(NativeChrome.Slider, knobX - kw2, ty - kh, knobX + kw2, ty + kh, Theme.Rgba(knobHot ? Role.Hi : Role.Tx2));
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

        // Quick preset chips
        string[] chips = gold ? GoldChipText : TradeChipText;
        for (int i = 0; i < ChipCount; i++)
        {
            float cx0 = ChipX0(i), cx1 = cx0 + ChipW;
            int q = ChipQty(i);
            bool enabled = q >= 1 && q <= Max;
            bool selected = enabled && Qty == q && (gold || i < ChipCount - 1 || (Max != 1 && Max != 5 && Max != 10 && Max != 20 && Max != 50));
            string lbl = !gold && i == ChipCount - 1 && sell && Max > 0 && Max == StackSize ? "All" : chips[i];
            DrawButton(under, skin, small, cx0, ChipY, cx1, ChipY + ChipH, lbl, enabled, primary: selected, pressed: _pressId == 10 + i);
        }

        // Subtle divider + gold summary
        Fill(under, Sx(Pad), Sy(DividerY), Sx(WDesign - Pad), Sy(DividerY) + 1f, Border, 0.6f);
        float sumBase = Sy(SummaryY) + (SummaryH * s - slh) * 0.5f + small.Ascent;
        bool okCommit = CanCommit();
        bool leftOk = gold ? Qty >= 1 : (!sell || SellPayout(Qty) > 0);
        bool rightOk = gold ? Qty <= Max
            : sell ? (_storeGold < 0 || SellPayout(Qty) <= (uint)_storeGold)
            : (RustHost.StoreBuyTotalCost(Qty, UnitPrice) <= PlayerGold && Max > 0);
        float remW = UiText.Measure(small, _remainText);
        float remX = Sx(WDesign - Pad) - remW;
        UiText.Draw(under, small, _totalText, Sx(Pad), sumBase, leftOk ? Warn : Off, remX - 10f * s);
        UiText.Draw(under, small, _remainText, remX, sumBase, rightOk ? Tx2 : Off, Sx(WDesign - Pad));

        // Cancel & primary action buttons
        DrawButton(under, skin, text, CancelX0, ActionY, CancelX1, ActionY + ActionH, _cancelWord, true, primary: false, pressed: false);
        DrawButton(under, skin, text, ConfirmX0, ActionY, ConfirmX1, ActionY + ActionH, _actBtnText, okCommit, primary: true, pressed: false);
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

    // ---- shared face cache for prompt owners ----

    /// <summary>Holds the standard 18px / 15px UI-scaled faces for a <see cref="QuantityPrompt"/> owner without
    /// duplicating deferred-bake and release bookkeeping across services.</summary>
    public sealed class FacePair
    {
        private readonly string _owner;
        private string _typeface = FontRegistry.DefaultName;
        private float _textPx, _smallPx;
        private int _atlasEpoch = -1;
        public GlyphAtlas? Text { get; private set; }
        public GlyphAtlas? Small { get; private set; }
        public float TextPx => _textPx;

        public FacePair(string owner) => _owner = owner;

        private static float FacePx(float designPx, float scale)
            => MathF.Round(Math.Clamp(designPx * scale, TextRig.MinFontPx, TextRig.AtlasMaxPx));

        public void DeferInitial(string typeface)
        {
            float s = MathF.Max(0.5f, Metrics.Scale);
            float tp = FacePx(TextDesignPx, s), sp = FacePx(SmallDesignPx, s);
            TextRig.DeferFace(typeface, tp, _owner);
            TextRig.DeferFace(typeface, sp, _owner);
            _textPx = tp; _smallPx = sp; _typeface = typeface;
        }

        public bool Ensure(string typeface)
        {
            float s = MathF.Max(0.5f, Metrics.Scale);
            float tp = FacePx(TextDesignPx, s), sp = FacePx(SmallDesignPx, s);
            if (tp != _textPx || sp != _smallPx || typeface != _typeface)
            {
                string oldFace = _typeface;
                float oldTp = _textPx, oldSp = _smallPx;
                _typeface = typeface; _textPx = tp; _smallPx = sp;
                _atlasEpoch = -1;
                if (oldTp > 0f && (oldFace != typeface || (oldTp != tp && oldTp != sp))) TextRig.ReleaseFace(oldFace, oldTp, _owner);
                if (oldSp > 0f && oldSp != oldTp && (oldFace != typeface || (oldSp != tp && oldSp != sp))) TextRig.ReleaseFace(oldFace, oldSp, _owner);
                ThreadPool.QueueUserWorkItem(static a => TextRig.Faces(a.Face, a.Tp, a.Sp, a.Owner), (Face: typeface, Tp: tp, Sp: sp, Owner: _owner), preferLocal: false);
            }
            if (Text == null || Small == null || _atlasEpoch != TextRig.AtlasEpoch)
            {
                _atlasEpoch = TextRig.AtlasEpoch;
                Text = TextRig.BakedFace(typeface, tp) ?? TextRig.Atlas;
                Small = TextRig.BakedFace(typeface, sp) ?? Text;
            }
            return Text != null && Small != null;
        }
    }

    // ---- self-check ----

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "QuantityPrompt.SelfCheck");
        var p = new QuantityPrompt();
        uint gotOid = 0, gotOwner = 0, gotSellOid = 0;
        int gotQty = -1, gotSellQty = -1, dropped = -1;
        p.ConfirmBuy = (oid, qty, owner) => { gotOid = oid; gotQty = qty; gotOwner = owner; };
        p.ConfirmSell = (oid, qty) => { gotSellOid = oid; gotSellQty = qty; };
        p.ConfirmGold = n => dropped = n;

        float Cx(float d) => p.X + d * p.S;
        float Cy(float d) => p.Y + d * p.S;

        // 1. Buy mode
        var buyQ = new RustStoreBuyQuote
        {
            Ok = 1, CapReason = RustHost.CapReasonGold, Stackable = 1,
            UnitPrice = 50, BaseCost = 50, PlayerGold = 1250, AffordableMax = 25,
            MaxStack = 10, StoreStack = 1, InvW = 1, InvH = 1,
        };
        p.ShowBuy(0x1234, 0x7f000000, "Healing Potion", in buyQ, 1f, 500f, 400f, 1920f, 1080f);
        check.Expect(p.Open && p.Mode == QuantityPromptMode.Buy && p.Qty == 1 && p.Max == 25, "buy mode opens on qty 1 with max 25");

        p.Key('1', 0); p.Key('5', 0);
        check.Expect(p.Qty == 15, "buy: first digit replaces 1, second appends -> 15");
        p.Key('9', 0);
        check.Expect(p.Qty == 25, "buy: typing past affordable max clamps to 25");
        p.Key(KeyBackspace, 0);
        check.Expect(p.Qty == 2, "buy: Backspace drops last digit -> 2");
        p.Key(KeyUp, SdlKeymod.Shift);
        check.Expect(p.Qty == 7, "buy: Shift+Up adds 5 -> 7");
        p.Key(KeyUp, SdlKeymod.Ctrl);
        check.Expect(p.Qty == 17, "buy: Ctrl+Up adds 10 -> 17");
        p.Key(KeyDown, 0);
        check.Expect(p.Qty == 16, "buy: Down subtracts 1 -> 16");

        p.MouseButton(true, ButtonLeft, Cx(ChipX0(2) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 10, "buy: chip 10 sets qty=10");
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(4) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 10, "buy: chip above max does nothing");
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(5) + 4f), Cy(ChipY + 4f), 0);
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 25, "buy: Max chip sets qty=25");

        p.Key(KeyReturn, 0);
        check.Expect(!p.Open && gotOid == 0x1234 && gotQty == 25 && gotOwner == 0x7f000000, "buy: Enter confirms and closes");

        // 2. Sell mode (merchant gold cap + 0-gp partial refusal)
        var sellQ = new RustStoreSellQuote
        {
            Ok = 1, Status = RustHost.SellStatusOk, Equipped = 0, CapReason = RustHost.CapReasonMerchantGold,
            Price = 1250, BaseCost = 2500, StoreGold = 310, MaxBuyPrice = -1,
            StackSize = 50, MaxStack = 99, SellMax = 12, MarkDown = 50, BmMarkDown = 25, Stolen = 0,
        };
        p.ShowSell(0x4321, "Healing Potion", in sellQ, 1f, 500f, 400f, 1920f, 1080f);
        check.Expect(p.Open && p.Mode == QuantityPromptMode.Sell && p.Qty == 1 && p.Max == 12, "sell: opens capped by merchant gold (12)");
        p.Key(KeyEnd, 0);
        p.Key(KeyReturn, 0);
        check.Expect(!p.Open && gotSellOid == 0x4321 && gotSellQty == 12, "sell: End + Enter confirms 12");

        gotSellQty = -1;
        var arrowQ = new RustStoreSellQuote
        {
            Ok = 1, Status = RustHost.SellStatusOk, Equipped = 0, CapReason = RustHost.CapReasonInStack,
            Price = 1, BaseCost = 1, StoreGold = -1, MaxBuyPrice = -1,
            StackSize = 99, MaxStack = 99, SellMax = 99, MarkDown = 50, BmMarkDown = 25, Stolen = 0,
        };
        p.ShowSell(0x4322, "Arrows", in arrowQ, 1f, 500f, 400f, 1920f, 1080f);
        p.Key('5', 0); p.Key('0', 0);
        p.Key(KeyReturn, 0);
        check.Expect(p.Open && gotSellQty == -1, "sell: 0-gp partial stack refuses commit");
        p.Key(KeyEnd, 0);
        p.Key(KeyReturn, 0);
        check.Expect(!p.Open && gotSellOid == 0x4322 && gotSellQty == 99, "sell: full stack worth 1 gp commits");

        // 3. Drop Gold mode (replaces GoldPrompt: preselected purse, Shift/Ctrl x10/x100, Half/1000 chips, slider, Esc, focus loss)
        p.ShowGold(1234, 1f, 500f, 400f, 1920f, 1080f);
        check.Expect(p.Open && p.Mode == QuantityPromptMode.Gold && p.Qty == 1234 && MathF.Abs(p.X + p.W * 0.5f - 500f) <= 1f,
            "gold: opens on full purse centred on anchor");
        p.Key('5', 0); p.Key('0', 0);
        check.Expect(p.Qty == 50, "gold: first digit replaces preselected purse, second appends -> 50");
        p.Key('9', 0); p.Key('9', 0);
        check.Expect(p.Qty == 1234, "gold: typing past purse clamps to purse");
        p.Key(KeyBackspace, 0);
        check.Expect(p.Qty == 123, "gold: Backspace -> 123");
        p.Key(KeyUp, 0); p.Key(KeyUp, SdlKeymod.Shift); p.Key(KeyDown, SdlKeymod.Ctrl);
        check.Expect(p.Qty == 34, "gold: Up +1, Shift+Up +10, Ctrl+Down -100");
        p.Key(KeyEnd, 0);
        check.Expect(p.Qty == 1234, "gold: End = all");
        p.Key(KeyHome, 0); p.Key(KeyDown, 0);
        check.Expect(p.Qty == 1, "gold: Home = 1, floor at 1");

        p.MouseButton(true, ButtonLeft, Cx(ChipX0(4) + 4f), Cy(ChipY + 4f), 0); p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 617, "gold: Half chip -> 617");
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(3) + 4f), Cy(ChipY + 4f), 0); p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 1000, "gold: 1000 chip -> 1000");
        p.MouseButton(true, ButtonLeft, Cx(TrackX1 + 3f), Cy(SliderY + Btn * 0.5f), 0);
        check.Expect(p.Qty == 1234, "gold: slider right end = purse");
        p.MouseMove(Cx(TrackX0 - 50f), Cy(SliderY));
        check.Expect(p.Qty == 1, "gold: sliding past left end = 1");
        p.MouseButton(false, ButtonLeft, 0, 0, 0);
        p.MouseButton(true, ButtonLeft, Cx(PlusX0 + 4f), Cy(SliderY + 4f), SdlKeymod.Shift); p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 11, "gold: Shift+click + steps 10 -> 11");
        p.MouseButton(true, ButtonLeft, Cx(ConfirmX0 + 4f), Cy(ActionY + 4f), 0);
        check.Expect(dropped == 11 && !p.Open, "gold: Drop confirms and closes");

        dropped = -1;
        p.ShowGold(40, 1f, 500f, 400f, 1920f, 1080f);
        p.MouseButton(true, ButtonLeft, Cx(ChipX0(3) + 4f), Cy(ChipY + 4f), 0); p.MouseButton(false, ButtonLeft, 0, 0, 0);
        check.Expect(p.Qty == 40, "gold: chip beyond purse does nothing");
        p.Key(KeyEscape, 0);
        check.Expect(!p.Open && dropped == -1, "gold: Esc cancels without dropping");
        p.ShowGold(0, 1f, 500f, 400f, 1920f, 1080f);
        p.Key(KeyReturn, 0);
        check.Expect(p.Open && dropped == -1, "gold: empty purse cannot drop");
        p.Hide();

        // 4. UI Framework integration: WindowFrame snapping (grid + neighbour + edge), AnyPlacing, and title-bar Move cursor
        RustUiSnapSettings savedSnap = WindowSnap.Settings;
        try
        {
            UiHost.Alone(() =>
            {
                var win = new Window(0, 0, 0, 0) { Layer = UiLayer.Popup, Focusable = false, CapturesPointer = true };
                p.AttachWindow(win);
                p.ShowBuy(0x1234, 0x7f000000, "Healing Potion", in buyQ, 1f, 500f, 400f, 1920f, 1080f);

                check.Expect(win.CursorAt(Cx(Pad + 10f), Cy(TitleH * 0.5f)) == CursorKind.Move,
                    "title bar reports Move cursor through attached WindowFrame");
                check.Expect(win.CursorAt(Cx(CloseX0 + 4f), Cy(CloseY0 + 4f)) == CursorKind.Default,
                    "close button vetoes Move cursor");

                // Snap to alignment grid (20px) and neighbour right edge (x = 300)
                WindowSnap.Settings = new RustUiSnapSettings { GridPx = 20f, CentreX = 0f, CentreY = 0f, EdgeThresh = 12f, VpW = 1920f, VpH = 1080f };
                WindowSnap.Inject(new[] { new NuiSnapRect { X = 100f, Y = 200f, W = 200f, H = 300f } }, (1920f, 1080f));
                try
                {
                    float startX = p.X, startY = p.Y;
                    float grabX = Cx(Pad + 10f), grabY = Cy(TitleH * 0.5f);
                    p.MouseButton(true, ButtonLeft, grabX, grabY, 0);
                    check.Expect(p.Placing && WindowFrame.AnyPlacing, "title drag marks WindowFrame.AnyPlacing so alignment grid shows");
                    // Drag near neighbour's right edge (300) -> snaps flush to 300
                    p.MouseMove(grabX + (305f - startX), grabY + (203f - startY));
                    check.Expect(MathF.Abs(p.X - 300f) < 0.01f && MathF.Abs(p.Y - 200f) < 0.01f,
                        $"title drag snaps to neighbour & grid (got {p.X},{p.Y})");
                    // Drag near screen left edge (4px) -> snaps flush to 0
                    p.MouseMove(grabX + (4f - startX), grabY + (4f - startY));
                    check.Expect(p.X == 0f && p.Y == 0f, $"title drag snaps to screen edge (got {p.X},{p.Y})");
                    p.MouseButton(false, ButtonLeft, 0, 0, 0);
                    check.Expect(!p.Placing && !WindowFrame.AnyPlacing, "release ends placing and hides alignment grid");

                    // Focus loss cancels title & slider drags while keeping prompt open
                    p.MouseButton(true, ButtonLeft, Cx(Pad + 10f), Cy(TitleH * 0.5f), 0);
                    float heldX = p.X, heldY = p.Y;
                    p.CancelGestures();
                    p.MouseMove(Cx(Pad + 10f) + 120f, Cy(TitleH * 0.5f) + 80f);
                    check.Expect(p.Open && p.X == heldX && p.Y == heldY && !WindowFrame.AnyPlacing,
                        "focus loss cancels title drag cleanly");
                }
                finally
                {
                    WindowSnap.EndInject();
                }
                p.Hide();
            });
        }
        finally
        {
            WindowSnap.Settings = savedSnap;
        }

        // 5. Large scale shrink-to-fit & zero-alloc warm Emit in all three modes
        p.ShowBuy(0x1234, 0x7f000000, "Healing Potion", in buyQ, 3f, 640f, 360f, 1280f, 720f);
        check.Expect(p.W <= 1280f && p.H <= 720f && p.X >= 0f && p.Y >= 0f, "3x scale fits cleanly inside 1280x720");

        var b = new VertexBatch(0f, 0f);
        var atlas = new GlyphAtlas { LineHeight = 20f, Ascent = 15f };
        p.ShowBuy(0x1234, 0x7f000000, "Healing Potion", in buyQ, 1f, 500f, 400f, 1920f, 1080f);
        p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _);
        AllocMark beforeBuy = AllocMark.Start();
        for (int i = 0; i < 50; i++) { b.Clear(); p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _); }
        check.Expect(beforeBuy.Delta() == 0, "warm Buy Emit allocates nothing");

        p.ShowSell(0x4321, "Healing Potion", in sellQ, 1f, 500f, 400f, 1920f, 1080f);
        p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _);
        AllocMark beforeSell = AllocMark.Start();
        for (int i = 0; i < 50; i++) { b.Clear(); p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _); }
        check.Expect(beforeSell.Delta() == 0, "warm Sell Emit allocates nothing");

        p.ShowGold(5000, 1f, 500f, 400f, 1920f, 1080f);
        p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _);
        AllocMark beforeGold = AllocMark.Start();
        for (int i = 0; i < 50; i++) { b.Clear(); p.Emit(b, UiChrome.FlatOnly, atlas, atlas, out _, out _, out _); }
        check.Expect(beforeGold.Delta() == 0, "warm Gold Emit allocates nothing");

        p.Hide();
        log.Info(check.Ok ? "QuantityPrompt.SelfCheck: passed" : "QuantityPrompt.SelfCheck: FAILED");
    }
}
