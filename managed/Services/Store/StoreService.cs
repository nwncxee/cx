using System;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Engine;
using CX.Framework;
using CX.Services.Inventory;
using CX.Services.Nameplate;
using CX.Services.Radial;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Store;

/// <summary>
/// Fast-trade service: wires <see cref="StoreKnobs"/>, Rust's store/inventory hooks, the <see cref="BuyPrompt"/>
/// quantity picker (for both buying stackable items and selling stacks), the non-blocking progress pill,
/// and live sell-price tooltips for CX Inventory.
/// </summary>
public sealed unsafe class StoreService : IExtenderService
{
    private const uint KeyEscape = 0x1B;   // not-an-offset: SDLK_ESCAPE
    private const float TextPx = 18f, SmallPx = 15f;
    private const string FaceOwner = "store";

    private sealed class RuntimeState
    {
        public ExtenderLog? Log;
        public Window? Win;
        public readonly BuyPrompt Prompt = new();
        public readonly ThemedSkin Skin = new();
        public VertexBatch? Batch;
        public GlyphAtlas? Text, Small;
        public float TextPx, SmallPx;
        public string Typeface = FontRegistry.DefaultName;
        public int AtlasEpoch = -1;
        public string BatchItemName = "Item";
        public string ProgressText = "";
        public int ProgressDone = -1, ProgressTotal = -1;
        public bool ProgressIsSell;
        public bool Ready;
    }

    private static readonly RuntimeState S = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        UiCategory.Declare();
        _ = StoreKnobs.G;
        ServerPolicy.AllowKnobs(StoreKnobs.G.Name + ".");

        SelfCheckGuard.Run("StoreService", log, () =>
        {
            BuyPrompt.SelfCheck(log);
            SelfCheck(log);
        });

        SyncModes();
        byte wired = RustHost.StoreInit(
            hooks,
            (nuint)(delegate* unmanaged[Cdecl]<uint, uint, void>)&OnRustOpenBuyPrompt,
            (nuint)(delegate* unmanaged[Cdecl]<uint, void>)&OnRustOpenSellPrompt,
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnRustNotice);
        S.Ready = wired != 0;
        if (!S.Ready)
        {
            log.Info("StoreService: stood down (required store symbols unavailable)");
            return;
        }

        RadialIcons.Init(log);
        {
            float s = MathF.Max(0.5f, Metrics.Scale);
            string face = InventoryKnobs.Text.Typeface.V;
            float tp = FacePx(TextPx, s), sp = FacePx(SmallPx, s);
            TextRig.DeferFace(face, tp, FaceOwner);
            TextRig.DeferFace(face, sp, FaceOwner);
            S.TextPx = tp; S.SmallPx = sp; S.Typeface = face;
        }
        S.Prompt.Confirm = StartMultiBuy;
        S.Prompt.ConfirmSell = StartBulkSell;
        S.Win = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            RaiseOnPress = true,
            DropUnderGui = Native.ModalPanelUp,
            DrawContent = Draw,
            OnMouseButton = OnMouseButton,
            OnMouseMotion = (x, y) => S.Prompt.Open && S.Prompt.MouseMove(x, y),
            OnMouseWheel = dy => S.Prompt.Open && S.Prompt.MouseWheel(dy, InventoryNative.Mods()),
            OnKey = OnKey,
            HitTestOverride = (px, py) => S.Prompt.Contains(px, py) && !Native.ModalPanelUp(),
            EscArea = () => S.Prompt.Open ? (S.Prompt.X, S.Prompt.Y, S.Prompt.W, S.Prompt.H) : null,
            OnFocusLost = static () => S.Prompt.CancelGestures(),
        };
        FrameRegistry.Global.Register(FramePhase.Start, 52, Tick, "Store.tick", log);
        log.Info($"StoreService: armed hooks=0x{wired:x} (store.enabled={(StoreKnobs.Enabled.V ? "on" : "off")}, " +
                 $"fastbuy={StoreKnobs.FastBuy.V}, quicksell={StoreKnobs.QuickSell.V}, multisell={(StoreKnobs.MultiSell.V ? "on" : "off")})");
    }

    /// <summary>Push live dropdown mode enums to Rust whenever settings load or change.</summary>
    internal static void SyncModes()
        => RustHost.StoreSetModes(StoreKnobs.FastBuyMode, StoreKnobs.QuickSellMode);

    private static void SyncModal()
    {
        if (S.Win != null) S.Win.SuppressChords = S.Prompt.Open;
    }

    // ---- Rust callbacks ----

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustOpenBuyPrompt(uint oid, uint targetOwner)
    {
        try
        {
            OpenBuyPrompt(oid, targetOwner);
        }
        catch (Exception e)
        {
            S.Log?.Info($"[store] open buy prompt threw: {e.GetType().Name}: {e.Message}");
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustOpenSellPrompt(uint oid)
    {
        try
        {
            OpenSellPrompt(oid);
        }
        catch (Exception e)
        {
            S.Log?.Info($"[store] open sell prompt threw: {e.GetType().Name}: {e.Message}");
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustNotice(byte* msg, nuint len)
    {
        if (msg == null || len == 0) return;
        string text = Encoding.UTF8.GetString(msg, (int)Math.Min(len, 256));
        Notice.Show(S.Log, text);
    }

    private static string CleanItemName(uint oid)
    {
        string rawName = InventoryNative.Name(oid);
        string cleanName = PlateLayout.StripColours(ColorTokens.DecodeEngineText(rawName), out _);
        return string.IsNullOrWhiteSpace(cleanName) ? "Item" : cleanName;
    }

    private static void PromptAnchor(out float cx, out float cy, out int vw, out int vh)
    {
        vw = TextRig.ViewportW;
        vh = TextRig.ViewportH;
        cx = vw > 0 ? vw / 2f : 500f;
        cy = vh > 0 ? vh / 2f : 400f;
        if (RustHost.UiMouseState(out int mx, out int my) && mx > 0 && my > 0)
        {
            cx = mx;
            cy = my;
        }
    }

    private static void OpenBuyPrompt(uint oid, uint targetOwner)
    {
        if (!RustHost.StoreBuyQuote(oid, out RustStoreBuyQuote q)) return;
        string cleanName = CleanItemName(oid);
        if (q.Stackable == 0)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            Notice.Show(S.Log, $"{cleanName} doesn't stack (max stack 1) — buy individually.");
            return;
        }

        PromptAnchor(out float cx, out float cy, out int vw, out int vh);
        S.Prompt.ShowBuy(oid, targetOwner, cleanName, in q, Metrics.Scale, cx, cy, vw, vh);
        if (S.Win != null) UiHost.BringToFront(S.Win);
        UiSound.PlayOpen();
        SyncModal();
    }

    /// <summary>Open the bulk-sell prompt for stacked player item <paramref name="oid"/> (called from stock hooks and CX Inventory).</summary>
    internal static void OpenSellPrompt(uint oid)
    {
        if (!S.Ready || !RustHost.StoreIsOpen()) return;
        if (!RustHost.StoreSellQuote(oid, out RustStoreSellQuote q)) return;
        string cleanName = CleanItemName(oid);

        if (q.Equipped != 0 && StoreKnobs.GuardEquipped.V)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            Notice.Show(S.Log, "Unequip this item before selling.");
            return;
        }
        if (q.Status == RustHost.SellStatusStolenRefused)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            Notice.Show(S.Log, "Merchant refuses stolen items.");
            return;
        }
        if (q.Status == RustHost.SellStatusRestricted)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            Notice.Show(S.Log, "Merchant won't buy this item type.");
            return;
        }
        if (q.Status == RustHost.SellStatusZeroValue)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            Notice.Show(S.Log, $"{cleanName} has no value to this merchant.");
            return;
        }
        if (q.StackSize <= 1)
        {
            UiSound.Play(InventoryWindow.CannotEquip);
            string hint = StoreKnobs.QuickSellHint;
            Notice.Show(S.Log, string.IsNullOrEmpty(hint)
                ? $"{cleanName} is a single item — drag or right-click to sell it."
                : $"{cleanName} is a single item — use {hint} to sell it.");
            return;
        }

        PromptAnchor(out float cx, out float cy, out int vw, out int vh);
        S.Prompt.ShowSell(oid, cleanName, in q, Metrics.Scale, cx, cy, vw, vh);
        if (S.Win != null) UiHost.BringToFront(S.Win);
        UiSound.PlayOpen();
        SyncModal();
    }

    private static void StartMultiBuy(uint oid, int qty, uint targetOwner)
    {
        SyncModal();
        if (qty <= 0) return;
        S.BatchItemName = CleanItemName(oid);
        S.ProgressDone = -1;
        S.ProgressTotal = -1;
        S.ProgressIsSell = false;
        if (RustHost.StoreStartMultiBuy(oid, qty, targetOwner))
            S.Log?.Info($"[store] multi-buy started oid=0x{oid:x} qty={qty} owner=0x{targetOwner:x}");
    }

    private static void StartBulkSell(uint oid, int qty)
    {
        SyncModal();
        if (qty <= 0) return;
        S.BatchItemName = CleanItemName(oid);
        S.ProgressDone = -1;
        S.ProgressTotal = -1;
        S.ProgressIsSell = true;
        if (RustHost.StoreStartBulkSell(oid, qty))
            S.Log?.Info($"[store] bulk-sell started oid=0x{oid:x} qty={qty}");
    }

    private static string DescribeStopReason(byte stopReason, ushort failFeedback, bool isSell)
    {
        if (stopReason == RustHost.StopOutOfStock) return "merchant out of stock";
        if (stopReason == RustHost.StopStoreClosed) return "store closed";
        if (stopReason == RustHost.StopTimeout) return "server timed out";
        if (stopReason == RustHost.StopDeclined)
        {
            return failFeedback switch
            {
                RustHost.FeedbackNotEnoughGold => "not enough gold",
                RustHost.FeedbackMerchantNotEnoughGold => "merchant ran out of gold",
                RustHost.FeedbackContainerNotEmpty => "container not empty",
                RustHost.FeedbackPlotItem => "plot item cannot be sold",
                RustHost.FeedbackStolenRefused => "merchant refuses stolen items",
                RustHost.FeedbackRestrictedItem => "merchant won't buy this item type",
                RustHost.FeedbackCantBuyItem => "merchant declined item",
                _ => isSell ? "merchant declined" : "inventory full",
            };
        }
        return "stopped";
    }

    // ---- frame tick ----

    private static void Tick()
    {
        if (!S.Ready) return;
        if (S.Prompt.Open)
        {
            if (!GameGate.InGame || !RustHost.StoreIsOpen() || Native.ModalPanelUp())
            {
                S.Prompt.Hide();
                SyncModal();
            }
            else if (S.Prompt.Mode == TradePromptMode.Buy)
            {
                if (RustHost.StoreBuyQuote(S.Prompt.Oid, out RustStoreBuyQuote q))
                    S.Prompt.RefreshBuy(in q);
            }
            else if (RustHost.StoreSellQuote(S.Prompt.Oid, out RustStoreSellQuote sq))
            {
                S.Prompt.RefreshSell(in sq);
            }
            else
            {
                S.Prompt.Hide();
                SyncModal();
            }
        }

        long now = Environment.TickCount64;
        RustStoreMultiBuyStatus st = RustHost.StoreTickMultiBuy(now);
        if (st.Act == RustHost.QueueStepDone)
        {
            string msg = st.Total == 1
                ? $"Bought {S.BatchItemName}."
                : $"Bought {st.Total}x {S.BatchItemName}.";
            Notice.Show(S.Log, msg);
        }
        else if (st.Act == RustHost.QueueStepStopped)
        {
            string reason = DescribeStopReason(st.StopReason, st.FailFeedback, isSell: false);
            Notice.Show(S.Log, $"Stopped after {st.Bought}/{st.Total}x {S.BatchItemName} ({reason}).");
        }

        RustStoreBulkSellStatus sst = RustHost.StoreTickBulkSell(now);
        if (sst.Act == RustHost.SellStepDone)
        {
            string msg = sst.SellQty == 1
                ? $"Sold {S.BatchItemName}."
                : $"Sold {sst.SellQty}x {S.BatchItemName}.";
            Notice.Show(S.Log, msg);
        }
        else if (sst.Act == RustHost.SellStepStopped)
        {
            string reason = DescribeStopReason(sst.StopReason, sst.FailFeedback, isSell: true);
            Notice.Show(S.Log, $"Couldn't sell {sst.SellQty}x {S.BatchItemName} ({reason}).");
        }
    }

    // ---- input ----

    private static bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (!S.Prompt.Open) return false;
        bool r = S.Prompt.MouseButton(down, button, x, y, InventoryNative.Mods());
        SyncModal();
        return r;
    }

    private static bool OnKey(uint key, int mods)
    {
        if (S.Prompt.Open)
        {
            S.Prompt.Key(key, mods);
            SyncModal();
            return true;
        }
        if (key == KeyEscape)
        {
            RustStoreMultiBuyStatus prog = RustHost.StoreMultiBuyProgress();
            if (prog.Active != 0 && RustHost.StoreCancelMultiBuy())
            {
                Notice.Show(S.Log, $"Cancelled buying {S.BatchItemName} ({prog.Bought}/{prog.Total} bought).");
                return true;
            }
            RustStoreBulkSellStatus sprog = RustHost.StoreBulkSellProgress();
            if (sprog.Active != 0 && RustHost.StoreCancelBulkSell())
            {
                Notice.Show(S.Log, $"Cancelled selling {sprog.SellQty}x {S.BatchItemName}.");
                return true;
            }
        }
        return false;
    }

    // ---- tooltip helper for CX Inventory ----

    /// <summary>Build a concise sell-price + shortcut suffix for a CX Inventory tooltip while a store is open,
    /// or empty when the store is closed or tooltips are disabled.</summary>
    internal static string SellTooltipLine(uint oid)
    {
        if (!StoreKnobs.Tooltips.V || !RustHost.StoreIsOpen()) return "";
        if (!RustHost.StoreSellQuote(oid, out RustStoreSellQuote q)) return "";
        return FormatSellTooltip(in q, StoreKnobs.Enabled.V, StoreKnobs.GuardEquipped.V,
                                 StoreKnobs.QuickSellHint, StoreKnobs.MultiSell.V ? StoreKnobs.MultiSellHint : "");
    }

    internal static string FormatSellTooltip(in RustStoreSellQuote q, bool fastTradeEnabled, bool guardEquipped,
                                             string quickHint, string bulkHint = "")
    {
        string priceLine = q.Status switch
        {
            RustHost.SellStatusStolenRefused => "Stolen (merchant won't buy)",
            RustHost.SellStatusRestricted => "Merchant won't buy this item type",
            RustHost.SellStatusMerchantCantAfford => $"Sell: {q.Price.ToString("N0", CultureInfo.CurrentCulture)} gp (merchant lacks gold)",
            RustHost.SellStatusZeroValue => "Sell: 0 gp",
            _ => $"Sell: {q.Price.ToString("N0", CultureInfo.CurrentCulture)} gp",
        };
        if (!fastTradeEnabled) return priceLine;
        bool canPartial = q.StackSize > 1 && !string.IsNullOrEmpty(bulkHint)
                       && (q.Status == RustHost.SellStatusOk || (q.Status == RustHost.SellStatusMerchantCantAfford && q.SellMax > 0));
        bool canWhole = !string.IsNullOrEmpty(quickHint)
                     && (q.Status == RustHost.SellStatusOk || q.Status == RustHost.SellStatusZeroValue);
        if (!canWhole && !canPartial) return priceLine;
        if (q.Equipped != 0 && guardEquipped) return $"{priceLine}\nEquipped (protected from quick-sell)";
        if (canWhole && canPartial) return $"{priceLine}\n{quickHint} to sell · {bulkHint} to sell part";
        if (canPartial) return $"{priceLine}\n{bulkHint} to sell part";
        return $"{priceLine}\n{quickHint} to sell";
    }

    // ---- draw ----

    private static float FacePx(float designPx, float scale)
        => MathF.Round(Math.Clamp(designPx * scale, TextRig.MinFontPx, TextRig.AtlasMaxPx));

    private static bool EnsureFaces()
    {
        float s = MathF.Max(0.5f, Metrics.Scale);
        float tp = FacePx(TextPx, s), sp = FacePx(SmallPx, s);
        string face = InventoryKnobs.Text.Typeface.V;
        if (tp != S.TextPx || sp != S.SmallPx || face != S.Typeface)
        {
            string oldFace = S.Typeface;
            float oldTp = S.TextPx, oldSp = S.SmallPx;
            S.TextPx = tp; S.SmallPx = sp; S.Typeface = face;
            S.AtlasEpoch = -1;
            if (oldTp > 0f && (oldFace != face || (oldTp != tp && oldTp != sp))) TextRig.ReleaseFace(oldFace, oldTp, FaceOwner);
            if (oldSp > 0f && oldSp != oldTp && (oldFace != face || (oldSp != tp && oldSp != sp))) TextRig.ReleaseFace(oldFace, oldSp, FaceOwner);
            ThreadPool.QueueUserWorkItem(static a => TextRig.Faces(a.Face, a.Tp, a.Sp, FaceOwner), (Face: face, Tp: tp, Sp: sp), preferLocal: false);
        }
        if (S.Text == null || S.Small == null || S.AtlasEpoch != TextRig.AtlasEpoch)
        {
            S.AtlasEpoch = TextRig.AtlasEpoch;
            S.Text = TextRig.BakedFace(face, tp) ?? TextRig.Atlas;
            S.Small = TextRig.BakedFace(face, sp) ?? S.Text;
        }
        return S.Text != null && S.Small != null;
    }

    private static void Draw()
    {
        if (!GameGate.InGame) return;
        RustStoreMultiBuyStatus prog = RustHost.StoreMultiBuyProgress();
        RustStoreBulkSellStatus sprog = RustHost.StoreBulkSellProgress();
        if (!S.Prompt.Open && prog.Active == 0 && sprog.Active == 0) return;
        if (!EnsureFaces()) return;

        GlyphAtlas text = S.Text!, small = S.Small!;
        S.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        S.Batch.Reset(text.SolidU, text.SolidV);
        S.Batch.Outline = TextStyle.HaloOf(InventoryKnobs.Text.Outline.V, S.TextPx);

        Skin? skin = S.Skin.Begin(S.Log, "");
        float iconX = 0f, iconY = 0f, iconSize = 0f;
        if (S.Prompt.Open)
        {
            S.Prompt.SyncScale(Metrics.Scale, TextRig.ViewportW, TextRig.ViewportH);
            S.Prompt.Emit(S.Batch, skin, text, small, out iconX, out iconY, out iconSize);
        }
        if (prog.Active != 0 && prog.Total > 0)
        {
            EmitProgressPill(S.Batch, skin, small, isSell: false, prog.Bought, prog.Total);
        }
        else if (sprog.Active != 0 && sprog.SellQty > 0)
        {
            EmitProgressPill(S.Batch, skin, small, isSell: true, 0, sprog.SellQty);
        }
        skin?.Flush();
        TextRig.DrawBatch(S.Batch.AsSpan(), S.Batch.VertexCount);

        if (S.Prompt.Open && iconSize > 0f)
        {
            if (RustHost.StoreItemGuiIcon(S.Prompt.Oid) != IntPtr.Zero)
                RadialIcons.Draw((IntPtr)S.Prompt.Oid, iconX, iconY, iconSize, 1f);
            else
                TextRig.DrawIcon(S.Prompt.Mode == TradePromptMode.Sell ? "ir_sell" : "ir_buy", iconX, iconY, iconSize, iconSize, 1f);
        }
    }

    private static void EmitProgressPill(VertexBatch b, Skin? skin, GlyphAtlas small, bool isSell, int done, int total)
    {
        if (S.ProgressIsSell != isSell || S.ProgressDone != done || S.ProgressTotal != total)
        {
            S.ProgressIsSell = isSell;
            S.ProgressDone = done;
            S.ProgressTotal = total;
            S.ProgressText = isSell
                ? $"Selling {total}x {S.BatchItemName}...  -  Esc to cancel"
                : $"Buying {S.BatchItemName} ({done}/{total})  -  Esc to cancel";
        }
        float s = MathF.Max(0.5f, Metrics.Scale);
        float padX = 14f * s, padY = 8f * s, barH = 4f * s;
        float tw = UiText.Measure(small, S.ProgressText);
        float w = MathF.Max(220f * s, tw + 2f * padX);
        float h = small.LineHeight + 2f * padY + barH + 5f * s;
        int vw = TextRig.ViewportW;
        float x0 = vw > 0 ? MathF.Round((vw - w) / 2f) : 200f;
        float y0 = MathF.Round(18f * s);
        float x1 = x0 + w, y1 = y0 + h;

        UiChrome.Frame(b, skin, x0, y0, x1, y1, 0.95f);
        UiText.Draw(b, small, S.ProgressText, x0 + padX, y0 + padY + small.Ascent, Hi, x1 - padX);
        float frac = isSell ? 0.5f : Math.Clamp((float)done / Math.Max(1, total), 0f, 1f);
        float bx0 = x0 + padX, bx1 = x1 - padX, by0 = y1 - padY - barH, by1 = y1 - padY;
        Fill(b, bx0, by0, bx1, by1, Track);
        if (frac > 0f) Fill(b, bx0, by0, bx0 + (bx1 - bx0) * frac, by1, Accent);
    }

    // ---- self-check ----

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "StoreService.SelfCheck");
        check.Expect(StoreKnobs.FastBuy.Default == StoreKnobs.FastBuyOff && !StoreKnobs.MultiBuy.Default,
            "fast buying options default to off so plain clicks never surprise players");
        check.Expect(StoreKnobs.MultiSell.Default, "bulk sell prompt defaults to on");

        var okQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusOk, Equipped = 0, Price = 250, StoreGold = -1, StackSize = 1 };
        string line = FormatSellTooltip(in okQuote, true, true, "Shift+Right-click", "Shift+Click");
        check.Expect(line.Contains("250 gp") && line.Contains("Shift+Right-click to sell") && !line.Contains("sell part"),
            $"single item tooltip omits sell-part hint ({line})");

        var stackQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusOk, Equipped = 0, Price = 500, StoreGold = -1, StackSize = 10, SellMax = 10 };
        string stackLine = FormatSellTooltip(in stackQuote, true, true, "Shift+Right-click", "Shift+Click");
        check.Expect(stackLine.Contains("Shift+Right-click to sell") && stackLine.Contains("Shift+Click to sell part"),
            $"stacked item tooltip includes bulk-sell hint ({stackLine})");

        var partialPoorQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusMerchantCantAfford, Equipped = 0, Price = 1250, StoreGold = 310, StackSize = 50, SellMax = 12 };
        string partialPoorLine = FormatSellTooltip(in partialPoorQuote, true, true, "Shift+Right-click", "Shift+Click");
        check.Expect(partialPoorLine.Contains("lacks gold") && partialPoorLine.Contains("Shift+Click to sell part"),
            $"partially affordable stack suggests bulk-sell ({partialPoorLine})");

        var eqQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusOk, Equipped = 1, Price = 500, StoreGold = -1, StackSize = 1 };
        string eqLine = FormatSellTooltip(in eqQuote, true, true, "Shift+Right-click", "Shift+Click");
        check.Expect(eqLine.Contains("protected from quick-sell"), $"equipped guard tooltip ({eqLine})");

        var stolenQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusStolenRefused, Equipped = 0, Price = 50, StoreGold = -1, StackSize = 1 };
        string stLine = FormatSellTooltip(in stolenQuote, true, true, "Shift+Right-click", "Shift+Click");
        check.Expect(stLine.Contains("Stolen") && !stLine.Contains("to sell"), $"stolen tooltip omits sell hint ({stLine})");

        var poorQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusMerchantCantAfford, Equipped = 0, Price = 900, StoreGold = 100, StackSize = 1, SellMax = 0 };
        string poorLine = FormatSellTooltip(in poorQuote, false, true, "Shift+Right-click", "Shift+Click");
        check.Expect(poorLine.Contains("lacks gold") && !poorLine.Contains("to sell"), $"merchant lacks gold tooltip ({poorLine})");

        log.Info(check.Ok ? "StoreService.SelfCheck: passed" : "StoreService.SelfCheck: FAILED");
    }
}
