using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Cards;
using CX.Ui;

namespace CX.Services.Tooltips;

/// <summary>
/// Hosts CX's stock-tooltip overlay over the live Rust <c>StockTooltipRustService</c> hook chain
/// (<c>CGuiMan::ShowTooltipText</c> / <c>HideTooltipText</c> at priority 5). Suppresses stock tooltips
/// when a CX rich card covers the hovered item, and when <c>ui.stocktips</c> is enabled renders stock
/// game-window tooltips using <see cref="CX.Ui.Tooltip"/> with CX's font, colour decoding, and fade timings.
/// </summary>
public sealed unsafe class StockTooltipService : IExtenderService
{
    private sealed class StockTooltipState
    {
        public ExtenderLog? Log;
        public readonly CX.Ui.Tooltip Tip = new() { DelayOverride = 0f };
        public readonly ThemedSkin Skin = new();
        public VertexBatch? Batch;
    }

    private static readonly StockTooltipState _s = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        UiCategory.Declare();
        _s.Log = log;
        var cbs = new RustStockTooltipCallbacks
        {
            QueryFlags = (nuint)(delegate* unmanaged[Cdecl]<byte>)&QueryFlagsCb,
            ShowCx = (nuint)(delegate* unmanaged[Cdecl]<nint, int, int, void>)&OnShowCxCb,
            CutCx = (nuint)(delegate* unmanaged[Cdecl]<void>)&OnCutCxCb,
            LeaveCx = (nuint)(delegate* unmanaged[Cdecl]<void>)&OnLeaveCxCb,
        };
        if (!RustHost.StockTooltipInit(hooks, in cbs))
        {
            log.Info("StockTooltipService: stood down -- stock tooltip hooks unavailable");
            return;
        }
        new Window(0, 0, 0, 0)
        {
            Focusable = false,
            Layer = UiLayer.Popup,
            DrawContent = Draw,
        };
        log.Info($"StockTooltipService: armed via Rust host (ui.stocktips={(UiKnobs.StockTips.V ? "on" : "off")})");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte QueryFlagsCb()
    {
        byte flags = 0;
        if (CardService.SuppressesStockTooltip) flags |= RustHost.StockTipFlagCardSuppresses;
        if (UiKnobs.StockTips.V) flags |= RustHost.StockTipFlagStockTipsOn;
        if (GameGate.InGame) flags |= RustHost.StockTipFlagInGame;
        if (LoadScreen.PanelUp) flags |= RustHost.StockTipFlagLoadPanelUp;
        if (TextRig.Atlas != null) flags |= RustHost.StockTipFlagHasAtlas;
        return flags;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnShowCxCb(nint textPtr, int sx, int sy)
    {
        string decoded = RustHost.StockTooltipTrimAndBound(ColorTokens.DecodeEngineText(Native.ReadExo(textPtr)));
        if (string.IsNullOrWhiteSpace(decoded))
        {
            _s.Tip.Leave();
            return;
        }
        float scale = Metrics.Scale;
        _s.Tip.DelayOverride = 0f;
        object key = _s.Tip.Hovering && string.Equals(_s.Tip.Text, decoded, StringComparison.Ordinal)
            ? _s.Tip.Key!
            : decoded;
        _s.Tip.Hover(key, decoded, sx + 12f * scale, sy - 16f * scale, sy + 16f * scale);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCutCxCb()
    {
        if (_s.Tip.Hovering || _s.Tip.Alpha > 0f) _s.Tip.Cut();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnLeaveCxCb() => _s.Tip.Leave();

    private static void Draw()
    {
        GlyphAtlas? atlas = TextRig.Atlas;
        bool covered = _s.Tip.Hovering && RustHost.UiMouseState(out int mx, out int my)
            && (UiHost.HitTest(mx, my) != null || UiInputService.NuiCovers(mx, my));
        byte act = RustHost.StockTooltipDecideDraw(
            CardService.SuppressesStockTooltip,
            UiKnobs.StockTips.V,
            GameGate.InGame,
            LoadScreen.PanelUp,
            atlas != null,
            _s.Tip.Hovering,
            covered,
            _s.Tip.Alpha > 0f);
        if (act == RustHost.StockTipDrawCut)
        {
            if (_s.Tip.Hovering || _s.Tip.Alpha > 0f) _s.Tip.Cut();
            return;
        }
        if (act == RustHost.StockTipDrawLeave)
        {
            _s.Tip.Leave();
            if (_s.Tip.Alpha <= 0f || atlas == null) return;
        }
        else if (act != RustHost.StockTipDrawPaint || atlas == null)
        {
            return;
        }
        Skin? skin = _s.Skin.Begin(_s.Log);
        VertexBatch b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _s.Tip.Draw(b, atlas, atlas.Ascent, PanelChrome.C(PanelChrome.SubBg), PanelChrome.Tx,
                    TextRig.ViewportW, TextRig.ViewportH, skin,
                    maxW: MathF.Max(CX.Ui.Tooltip.MaxW, 300f * Metrics.Scale), centered: true);
        skin?.Flush();
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
