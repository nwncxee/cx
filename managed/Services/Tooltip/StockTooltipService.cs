using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Services.Cards;
using CX.Ui;

namespace CX.Services.Tooltips;

/// <summary>
/// Intercepts <c>CGuiMan::ShowTooltipText</c> / <c>HideTooltipText</c> at chain priority 5 (after
/// <c>QuickbarNative</c> at 10, before <c>TooltipProbe</c> at 0). Suppresses stock tooltips when a CX rich card
/// covers the hovered stock item, and when <c>ui.stocktips</c> is enabled renders stock game-window tooltips using
/// CX's <see cref="CX.Ui.Tooltip"/> with CX's font, inline colour decoding, look, and fade timings.
/// </summary>
public sealed unsafe class StockTooltipService : IExtenderService
{
    private const int HookPriority = 5;

    private sealed unsafe class StockTooltipState
    {
        public ExtenderLog? Log;
        public GuiManShowTooltipTextFn* ShowNext;
        public GuiManHideTooltipTextFn* HideNext;
        public readonly CX.Ui.Tooltip Tip = new() { DelayOverride = 0f };
        public readonly Skin Skin = NativeChrome.NewSkin();
        public VertexBatch? Batch;
    }

    private static readonly StockTooltipState _s = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        UiCategory.Declare();
        _s.Log = log;
        if (!SymbolMap.Require(log, "StockTooltipService", SymbolMap.GuiManShowTooltipText, SymbolMap.GuiManHideTooltipText)
            || !EngineLayout.Require(log, "StockTooltipService", "CGuiMan"))
        {
            log.Info("StockTooltipService: stood down -- stock tooltip hooks unavailable");
            return;
        }
        _s.ShowNext = hooks.ChainGuiManShowTooltipText(&OnShow, HookPriority);
        _s.HideNext = hooks.ChainGuiManHideTooltipText(&OnHide, HookPriority);
        if (_s.ShowNext == null || _s.HideNext == null)
        {
            log.Info("StockTooltipService: stood down -- a tooltip chain hook did not install");
            return;
        }
        new Window(0, 0, 0, 0)
        {
            Focusable = false,
            Layer = UiLayer.Popup,
            DrawContent = Draw,
        };
        log.Info($"StockTooltipService: armed (ui.stocktips={(UiKnobs.StockTips.V ? "on" : "off")})");
    }

    private static bool Active => UiKnobs.StockTips.V && GameGate.InGame && !LoadScreen.PanelUp && TextRig.Atlas != null;

    private static void HideVanillaBubble(nint gm)
    {
        if (gm != 0 && EngineLayout.GuiManTipBubble != 0 && new CGuiMan(gm).TooltipBubble != IntPtr.Zero
            && _s.HideNext != null && *_s.HideNext != null)
        {
            (*_s.HideNext)(gm);
        }
    }

    [UnmanagedCallersOnly]
    private static void OnShow(nint gm, nint textPtr, int instant)
    {
        if (CardService.SuppressesStockTooltip)
        {
            HideVanillaBubble(gm);
            _s.Tip.Cut();
            return;
        }
        if (!Active)
        {
            if (_s.Tip.Hovering || _s.Tip.Alpha > 0f) _s.Tip.Cut();
            if (_s.ShowNext != null && *_s.ShowNext != null) (*_s.ShowNext)(gm, textPtr, instant);
            return;
        }
        HideVanillaBubble(gm);
        string decoded = ColorTokens.DecodeEngineText(Native.ReadExo(textPtr)).Trim();
        if (string.IsNullOrWhiteSpace(decoded))
        {
            _s.Tip.Leave();
            return;
        }
        float scale = Metrics.Scale;
        float sx = 0f, sy = 0f;
        if (gm != 0 && EngineLayout.GuiManMouseX != 0 && EngineLayout.GuiManMouseY != 0 && EngineLayout.GuiManVpH != 0)
        {
            var man = new CGuiMan(gm);
            sx = man.MouseX;
            sy = man.VpHeight - man.MouseY;
        }
        _s.Tip.DelayOverride = 0f;
        object key = _s.Tip.Hovering && string.Equals(_s.Tip.Text, decoded, StringComparison.Ordinal)
            ? _s.Tip.Key!
            : decoded;
        _s.Tip.Hover(key, decoded, sx + 12f * scale, sy - 16f * scale, sy + 16f * scale);
    }

    [UnmanagedCallersOnly]
    private static void OnHide(nint gm)
    {
        _s.Tip.Leave();
        if (_s.HideNext != null && *_s.HideNext != null) (*_s.HideNext)(gm);
    }

    private static void Draw()
    {
        if (!Active || CardService.SuppressesStockTooltip)
        {
            if (_s.Tip.Hovering || _s.Tip.Alpha > 0f) _s.Tip.Cut();
            return;
        }
        if (_s.Tip.Hovering && RustHost.UiMouseState(out int mx, out int my)
            && (UiHost.HitTest(mx, my) != null || UiInputService.NuiCovers(mx, my)))
        {
            _s.Tip.Leave();
        }
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || _s.Tip.Alpha <= 0f) return;
        Skin? skin = null;
        if (Theme.IsNative && _s.Skin.Arm(_s.Log, ""))
        {
            _s.Skin.Begin();
            skin = _s.Skin;
        }
        VertexBatch b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _s.Tip.Draw(b, atlas, atlas.Ascent, PanelChrome.C(PanelChrome.SubBg), PanelChrome.Tx,
                    TextRig.ViewportW, TextRig.ViewportH, skin,
                    maxW: MathF.Max(CX.Ui.Tooltip.MaxW, 300f * Metrics.Scale), centered: true);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
