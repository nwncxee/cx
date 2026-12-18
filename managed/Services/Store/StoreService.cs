using System;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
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
/// quantity picker, the non-blocking multi-buy progress pill, and live sell-price tooltips for CX Inventory.
/// </summary>
public sealed unsafe class StoreService : IExtenderService
{
    private const uint KeyEscape = 0x1B;   // not-an-offset: SDLK_ESCAPE
    private const float TextPx = 15f, SmallPx = 12f;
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
        public int ProgressBought = -1, ProgressTotal = -1;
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
            (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnRustNotice);
        S.Ready = wired != 0;
        if (!S.Ready)
        {
            log.Info("StoreService: stood down (required store symbols unavailable)");
            return;
        }

        RadialIcons.Init(log);
        S.Prompt.Confirm = StartMultiBuy;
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
                 $"fastbuy={StoreKnobs.FastBuy.V}, quicksell={StoreKnobs.QuickSell.V})");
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
    private static void OnRustNotice(byte* msg, nuint len)
    {
        if (msg == null || len == 0) return;
        string text = Encoding.UTF8.GetString(msg, (int)Math.Min(len, 256));
        Notice.Show(S.Log, text);
    }

    private static void OpenBuyPrompt(uint oid, uint targetOwner)
    {
        if (!RustHost.StoreBuyQuote(oid, out RustStoreBuyQuote q)) return;
        string rawName = InventoryNative.Name(oid);
        string cleanName = PlateLayout.StripColours(ColorTokens.DecodeEngineText(rawName), out _);
        if (string.IsNullOrWhiteSpace(cleanName)) cleanName = "Item";

        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        float cx = vw > 0 ? vw / 2f : 500f, cy = vh > 0 ? vh / 2f : 400f;
        if (RustHost.UiMouseState(out int mx, out int my) && mx > 0 && my > 0)
        {
            cx = mx;
            cy = my;
        }
        S.Prompt.Show(oid, targetOwner, cleanName, q.UnitPrice, q.PlayerGold, q.AffordableMax,
                      Metrics.Scale, cx, cy, vw, vh);
        if (S.Win != null) UiHost.BringToFront(S.Win);
        UiSound.PlayOpen();
        SyncModal();
    }

    private static void StartMultiBuy(uint oid, int qty, uint targetOwner)
    {
        SyncModal();
        if (qty <= 0) return;
        string rawName = InventoryNative.Name(oid);
        string cleanName = PlateLayout.StripColours(ColorTokens.DecodeEngineText(rawName), out _);
        S.BatchItemName = string.IsNullOrWhiteSpace(cleanName) ? "Item" : cleanName;
        S.ProgressBought = -1;
        S.ProgressTotal = -1;
        if (RustHost.StoreStartMultiBuy(oid, qty, targetOwner))
            S.Log?.Info($"[store] multi-buy started oid=0x{oid:x} qty={qty} owner=0x{targetOwner:x}");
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
            else if (RustHost.StoreBuyQuote(S.Prompt.Oid, out RustStoreBuyQuote q))
            {
                S.Prompt.RefreshGold(q.PlayerGold);
            }
        }

        RustStoreMultiBuyStatus st = RustHost.StoreTickMultiBuy(Environment.TickCount64);
        if (st.Act == RustHost.QueueStepDone)
        {
            string msg = st.Total == 1
                ? $"Bought {S.BatchItemName}."
                : $"Bought {st.Total}x {S.BatchItemName}.";
            Notice.Show(S.Log, msg);
        }
        else if (st.Act == RustHost.QueueStepStopped)
        {
            string reason = st.StopReason switch
            {
                RustHost.StopOutOfStock => "out of stock",
                RustHost.StopDeclined => "inventory full or not enough gold",
                RustHost.StopStoreClosed => "store closed",
                RustHost.StopTimeout => "server timed out",
                _ => "stopped",
            };
            Notice.Show(S.Log, $"Stopped after {st.Bought}/{st.Total}x {S.BatchItemName} ({reason}).");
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
        return FormatSellTooltip(in q, StoreKnobs.Enabled.V, StoreKnobs.GuardEquipped.V, StoreKnobs.QuickSellHint);
    }

    internal static string FormatSellTooltip(in RustStoreSellQuote q, bool fastTradeEnabled, bool guardEquipped, string hint)
    {
        string priceLine = q.Status switch
        {
            RustHost.SellStatusStolenRefused => "Stolen (merchant won't buy)",
            RustHost.SellStatusRestricted => "Merchant won't buy this item type",
            RustHost.SellStatusMerchantCantAfford => $"Sell: {q.Price.ToString("N0", CultureInfo.CurrentCulture)} gp (merchant lacks gold)",
            RustHost.SellStatusZeroValue => "Sell: 0 gp",
            _ => $"Sell: {q.Price.ToString("N0", CultureInfo.CurrentCulture)} gp",
        };
        if (!fastTradeEnabled || string.IsNullOrEmpty(hint)) return priceLine;
        if (q.Status != RustHost.SellStatusOk && q.Status != RustHost.SellStatusZeroValue) return priceLine;
        if (q.Equipped != 0 && guardEquipped) return $"{priceLine}\nEquipped (protected from quick-sell)";
        return $"{priceLine}\n{hint} to sell";
    }

    // ---- draw ----

    private static bool EnsureFaces()
    {
        float s = Math.Max(0.5f, Metrics.Scale);
        float tp = Math.Clamp(MathF.Round(TextPx * s), TextRig.MinFontPx, TextRig.AtlasMaxPx);
        float sp = Math.Clamp(MathF.Round(SmallPx * s), TextRig.MinFontPx, TextRig.AtlasMaxPx);
        string face = InventoryKnobs.Text.Typeface.V;
        if (S.Text == null || S.Small == null || S.AtlasEpoch != TextRig.AtlasEpoch
            || S.TextPx != tp || S.SmallPx != sp || S.Typeface != face)
        {
            if (S.TextPx > 0f) TextRig.ReleaseFace(S.Typeface, S.TextPx, FaceOwner);
            if (S.SmallPx > 0f) TextRig.ReleaseFace(S.Typeface, S.SmallPx, FaceOwner);
            S.Text = TextRig.Face(face, tp, FaceOwner) ?? TextRig.Atlas;
            S.Small = TextRig.Face(face, sp, FaceOwner) ?? TextRig.Atlas;
            S.TextPx = tp; S.SmallPx = sp; S.Typeface = face;
            S.AtlasEpoch = TextRig.AtlasEpoch;
        }
        return S.Text != null && S.Small != null;
    }

    private static void Draw()
    {
        if (!GameGate.InGame) return;
        RustStoreMultiBuyStatus prog = RustHost.StoreMultiBuyProgress();
        if (!S.Prompt.Open && prog.Active == 0) return;
        if (!EnsureFaces()) return;

        GlyphAtlas text = S.Text!, small = S.Small!;
        S.Batch ??= new VertexBatch(text.SolidU, text.SolidV);
        S.Batch.Reset(text.SolidU, text.SolidV);
        S.Batch.Outline = TextStyle.HaloOf(InventoryKnobs.Text.Outline.V, S.TextPx);

        Skin? skin = S.Skin.Begin(S.Log, "");
        float iconX = 0f, iconY = 0f, iconSize = 0f;
        if (S.Prompt.Open)
        {
            S.Prompt.Emit(S.Batch, skin, text, small, out iconX, out iconY, out iconSize);
        }
        if (prog.Active != 0 && prog.Total > 0)
        {
            EmitProgressPill(S.Batch, skin, small, prog.Bought, prog.Total);
        }
        skin?.Flush();
        TextRig.DrawBatch(S.Batch.AsSpan(), S.Batch.VertexCount);

        if (S.Prompt.Open && iconSize > 0f)
        {
            IntPtr guiIcon = RustHost.StoreItemGuiIcon(S.Prompt.Oid);
            if (guiIcon != IntPtr.Zero) RadialIcons.Draw(guiIcon, iconX, iconY, iconSize, 1f);
            else TextRig.DrawIcon("ir_buy", iconX, iconY, iconSize, iconSize, 1f);
        }
    }

    private static void EmitProgressPill(VertexBatch b, Skin? skin, GlyphAtlas small, int bought, int total)
    {
        if (S.ProgressBought != bought || S.ProgressTotal != total)
        {
            S.ProgressBought = bought;
            S.ProgressTotal = total;
            S.ProgressText = $"Buying {S.BatchItemName} ({bought}/{total})  -  Esc to cancel";
        }
        float s = Math.Max(0.5f, Metrics.Scale);
        float padX = 12f * s, padY = 6f * s, barH = 3f * s;
        float tw = UiText.Measure(small, S.ProgressText);
        float w = MathF.Max(180f * s, tw + 2f * padX);
        float h = small.LineHeight + 2f * padY + barH + 3f * s;
        int vw = TextRig.ViewportW;
        float x0 = vw > 0 ? MathF.Round((vw - w) / 2f) : 200f;
        float y0 = MathF.Round(18f * s);
        float x1 = x0 + w, y1 = y0 + h;

        DropShadow(b, x0, y0, x1, y1, 0.9f);
        if (skin != null)
        {
            skin.Draw(NativeChrome.Frame, x0, y0, x1, y1, NativeChrome.White(0.95f));
        }
        else
        {
            Fill(b, x0, y0, x1, y1, PanelBg, 0.94f);
            Outline(b, x0, y0, x1, y1, Border);
        }
        UiText.Draw(b, small, S.ProgressText, x0 + padX, y0 + padY + small.Ascent, Hi, x1 - padX);
        float frac = Math.Clamp((float)bought / Math.Max(1, total), 0f, 1f);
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
        var okQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusOk, Equipped = 0, Price = 250, StoreGold = -1 };
        string line = FormatSellTooltip(in okQuote, true, true, "Shift+Right-click");
        check.Expect(line.Contains("250 gp") && line.Contains("Shift+Right-click to sell"), $"ok tooltip ({line})");

        var eqQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusOk, Equipped = 1, Price = 500, StoreGold = -1 };
        string eqLine = FormatSellTooltip(in eqQuote, true, true, "Shift+Right-click");
        check.Expect(eqLine.Contains("protected from quick-sell"), $"equipped guard tooltip ({eqLine})");

        var stolenQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusStolenRefused, Equipped = 0, Price = 50, StoreGold = -1 };
        string stLine = FormatSellTooltip(in stolenQuote, true, true, "Shift+Right-click");
        check.Expect(stLine.Contains("Stolen") && !stLine.Contains("to sell"), $"stolen tooltip omits sell hint ({stLine})");

        var poorQuote = new RustStoreSellQuote { Ok = 1, Status = RustHost.SellStatusMerchantCantAfford, Equipped = 0, Price = 900, StoreGold = 100 };
        string poorLine = FormatSellTooltip(in poorQuote, false, true, "Shift+Right-click");
        check.Expect(poorLine.Contains("lacks gold") && !poorLine.Contains("to sell"), $"merchant lacks gold tooltip ({poorLine})");

        log.Info(check.Ok ? "StoreService.SelfCheck: passed" : "StoreService.SelfCheck: FAILED");
    }
}
