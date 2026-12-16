using System;
using System.Collections.Generic;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>One installed mod or local folder that provides the affected tileset's <c>.set</c> file or tileset assets.</summary>
internal readonly record struct TilesetCulprit(
    bool ProvidesSet,
    string Badge,
    string Uid,
    string Title,
    string Detail);

/// <summary>Snapshot of a prevented tileset crash shown in <see cref="TilesetWarningModal"/>.</summary>
internal sealed class TilesetMismatchReport
{
    public required string Tileset { get; init; }
    public required int TileCount { get; init; }
    public required int MinBadTileId { get; init; }
    public required int MaxBadTileId { get; init; }
    public required int BadTileHits { get; init; }
    public required string WinningSource { get; init; }
    public required bool CanOpenModManager { get; init; }
    public required List<TilesetCulprit> Culprits { get; init; }
}

/// <summary>
/// Centered warning modal shown when <see cref="TilesetGuardService"/> intercepts an out-of-range
/// <c>CNWTileSet::GetTileData</c> lookup that would otherwise crash the client.
/// Explains what happened, names the active <c>.set</c> source, and lists installed mods touching that tileset.
/// </summary>
internal sealed class TilesetWarningModal
{
    private const uint WarnAccent = 0xE6A23Cu; // not-an-offset: 24-bit RGB warning amber
    private const uint SetBadgeRgb = 0xEB5757u; // not-an-offset: 24-bit RGB red highlight for .set providers
    private const uint SdlkEscape = 27u;        // not-an-offset: SDLK_ESCAPE
    private const uint SdlkReturn = 13u;        // not-an-offset: SDLK_RETURN
    private const int MaxListedCulprits = 8;

    private readonly struct Rect
    {
        public readonly float X0, Y0, X1, Y1;
        public Rect(float x0, float y0, float x1, float y1) { X0 = x0; Y0 = y0; X1 = x1; Y1 = y1; }
        public bool Contains(float x, float y) => x >= X0 && x <= X1 && y >= Y0 && y <= Y1;
    }

    private readonly List<string> _wrapped = new(8);
    private TilesetMismatchReport? _report;
    private Rect _card, _dismissBtn, _modsBtn;
    private bool _hasModsBtn;
    private float _hoverX = float.MinValue, _hoverY = float.MinValue;
    private int _pressedBtn;

    internal bool Open => _report != null;
    internal float X => _card.X0;
    internal float Y => _card.Y0;
    internal float W => MathF.Max(0f, _card.X1 - _card.X0);
    internal float H => MathF.Max(0f, _card.Y1 - _card.Y0);

    internal Action? OnOpenModManager;

    internal void Show(TilesetMismatchReport report)
    {
        _report = report;
        _pressedBtn = 0;
    }

    internal void Close()
    {
        _report = null;
        _pressedBtn = 0;
        _hasModsBtn = false;
        _card = default;
        _dismissBtn = default;
        _modsBtn = default;
    }

    /// <summary>The game window lost focus: a press it saw no release of is forgotten.</summary>
    internal void FocusLost() => _pressedBtn = 0;

    internal bool OnMouseMotion(int x, int y)
    {
        _hoverX = x;
        _hoverY = y;
        return Open;
    }

    internal bool OnMouseButton(bool down, int button, int x, int y)
    {
        if (!Open) return false;
        _hoverX = x;
        _hoverY = y;
        if (down)
        {
            _pressedBtn = button;
            return true;
        }
        if (_pressedBtn != button) return true;
        _pressedBtn = 0;
        if (button != 1) return true;

        if (_dismissBtn.Contains(x, y))
        {
            Close();
            return true;
        }
        if (_hasModsBtn && _modsBtn.Contains(x, y))
        {
            Action? open = OnOpenModManager;
            Close();
            open?.Invoke();
            return true;
        }
        return true;
    }

    internal bool OnKey(uint sdlKey)
    {
        if (!Open) return false;
        if (sdlKey == SdlkEscape || sdlKey == SdlkReturn)
        {
            Close();
            return true;
        }
        return true;
    }

    /// <summary>Emit the modal backdrop, card, diagnostic details, and action buttons into <paramref name="b"/>.</summary>
    internal void Emit(VertexBatch b, GlyphAtlas body, GlyphAtlas small, float vpW, float vpH, float scale)
    {
        TilesetMismatchReport? r = _report;
        if (r == null || vpW <= 0f || vpH <= 0f) return;

        float sc = scale < 1f ? 1f : scale;
        float em = body.LineHeight > 0f ? body.LineHeight : 18f * sc;
        float smallLh = small.LineHeight > 0f ? small.LineHeight : em * 0.82f;
        float padX = MathF.Round(1.1f * em);
        float padY = MathF.Round(0.9f * em);
        float margin = MathF.Round(24f * sc);
        float maxW = MathF.Max(280f, MathF.Min(640f * sc, vpW - 2f * margin));
        float cardW = MathF.Round(Math.Clamp(vpW * 0.50f, MathF.Min(420f * sc, maxW), maxW));
        float textW = MathF.Max(120f, cardW - 2f * padX);
        float stripeW = MathF.Round(4f * sc);
        float btnH = MathF.Round(1.85f * em);
        float rowH = MathF.Round(smallLh + 0.35f * em);

        string tileRange = r.MinBadTileId == r.MaxBadTileId
            ? $"TileID {r.MinBadTileId}"
            : $"TileIDs {r.MinBadTileId}-{r.MaxBadTileId}";
        string summary =
            $"The area requested {tileRange} from tileset '{r.Tileset}', but the loaded {r.Tileset}.set "
            + $"only defines {r.TileCount} tiles. CX substituted a fallback tile for {r.BadTileHits} "
            + (r.BadTileHits == 1 ? "tile" : "tiles")
            + " to prevent a crash (some terrain tiles may look wrong).";

        WrapText(body, summary, textW, _wrapped);

        int shownCulprits = Math.Min(r.Culprits.Count, MaxListedCulprits);
        bool hasOverflow = r.Culprits.Count > shownCulprits;

        float headerH = MathF.Round(em + 0.9f * em);
        float contentH =
            _wrapped.Count * (em + 0.15f * em)
            + 0.55f * em
            + smallLh + 0.35f * em                                      // active .set source line
            + 0.45f * em
            + smallLh + 0.30f * em                                      // culprits heading
            + (shownCulprits > 0 ? shownCulprits * rowH : smallLh + 0.25f * em)
            + (hasOverflow ? smallLh + 0.20f * em : 0f)
            + 0.55f * em
            + smallLh + 0.35f * em                                      // hint line
            + 0.65f * em
            + btnH;

        float cardH = MathF.Round(Math.Min(vpH - 2f * margin, headerH + padY * 2f + contentH));
        float x0 = MathF.Round((vpW - cardW) * 0.5f);
        float y0 = MathF.Round((vpH - cardH) * 0.5f);
        float x1 = x0 + cardW;
        float y1 = y0 + cardH;
        _card = new Rect(x0, y0, x1, y1);

        // Full-viewport dimmed modal backdrop.
        PanelChrome.Fill(b, 0f, 0f, vpW, vpH, 0x000000u, 0.58f);

        // Card frame + header bar + warning accent stripe.
        PanelChrome.Fill(b, x0, y0, x1, y1, PanelChrome.PanelBg, 0.97f);
        PanelChrome.Fill(b, x0, y0, x1, y0 + headerH, PanelChrome.HeaderBg, 0.98f);
        PanelChrome.Fill(b, x0, y0, x0 + stripeW, y1, WarnAccent, 0.98f);
        PanelChrome.Outline(b, x0, y0, x1, y1, WarnAccent, 0.85f);

        float left = x0 + stripeW + padX;
        float right = x1 - padX;
        float y = y0 + MathF.Round((headerH - em) * 0.5f);
        UiText.Draw(b, body, "Tileset Mismatch Prevented Crash", left, y + body.Ascent, WarnAccent, right, 1f);

        y = y0 + headerH + padY;
        for (int i = 0; i < _wrapped.Count; i++)
        {
            UiText.Draw(b, body, _wrapped[i], left, y + body.Ascent, PanelChrome.Hi, right, 1f);
            y += em + 0.15f * em;
        }

        y += 0.45f * em;
        string sourceLine = $"Active {r.Tileset}.set source: {r.WinningSource}";
        UiText.Draw(b, small, sourceLine, left, y + small.Ascent, WarnAccent, right, 0.98f);
        y += smallLh + 0.55f * em;

        string culpritsHead = r.Culprits.Count > 0
            ? $"Installed mods / overrides affecting '{r.Tileset}':"
            : $"No CX-managed mods list '{r.Tileset}' files (check override/ or module HAKs):";
        UiText.Draw(b, small, culpritsHead, left, y + small.Ascent, PanelChrome.Tx2, right, 1f);
        y += smallLh + 0.30f * em;

        float footerTop = y1 - padY - btnH - smallLh - 0.80f * em;
        if (shownCulprits > 0)
        {
            for (int i = 0; i < shownCulprits && y + rowH <= footerTop + 2f; i++)
            {
                TilesetCulprit c = r.Culprits[i];
                uint badgeRgb = c.ProvidesSet ? SetBadgeRgb : PanelChrome.Tx2;
                string tag = $"[{c.Badge}]";
                float tagW = UiText.Measure(small, tag);
                UiText.Draw(b, small, tag, left, y + small.Ascent, badgeRgb, right, 1f);
                float nameX = left + tagW + 0.45f * em;
                string rowText = string.IsNullOrEmpty(c.Detail) ? c.Title : $"{c.Title}  --  {c.Detail}";
                uint rowRgb = c.ProvidesSet ? PanelChrome.Hi : PanelChrome.Tx2;
                UiText.Draw(b, small, rowText, nameX, y + small.Ascent, rowRgb, right, 1f);
                y += rowH;
            }
            if (hasOverflow && y + smallLh <= footerTop + 2f)
            {
                UiText.Draw(b, small, $"...and {r.Culprits.Count - shownCulprits} more", left, y + small.Ascent, PanelChrome.Tx2, right, 0.9f);
            }
        }
        else
        {
            UiText.Draw(b, small, $"Look for an outdated {r.Tileset}.set in Documents\\Neverwinter Nights\\override\\ or module HAKs.",
                left, y + small.Ascent, PanelChrome.Hi, right, 0.95f);
        }

        float hintY = y1 - padY - btnH - smallLh - 0.55f * em;
        UiText.Draw(b, small, "Disable or update the conflicting mod/override, then restart to restore missing tiles.",
            left, hintY + small.Ascent, PanelChrome.Tx2, right, 0.95f);

        // Action buttons (right-aligned at bottom).
        float btnY0 = y1 - padY - btnH;
        float btnY1 = y1 - padY;
        float btnPad = MathF.Round(0.85f * em);
        float dismissW = MathF.Round(MathF.Max(92f * sc, UiText.Measure(body, "Dismiss") + btnPad * 2f));
        _dismissBtn = new Rect(right - dismissW, btnY0, right, btnY1);
        DrawButton(b, body, _dismissBtn, "Dismiss", _dismissBtn.Contains(_hoverX, _hoverY), PanelChrome.Border);

        _hasModsBtn = r.CanOpenModManager && OnOpenModManager != null;
        if (_hasModsBtn)
        {
            const string modsLabel = "Open Mod Manager (/mods)";
            float modsW = MathF.Round(MathF.Max(150f * sc, UiText.Measure(body, modsLabel) + btnPad * 2f));
            float gap = MathF.Round(0.6f * em);
            _modsBtn = new Rect(_dismissBtn.X0 - gap - modsW, btnY0, _dismissBtn.X0 - gap, btnY1);
            DrawButton(b, body, _modsBtn, modsLabel, _modsBtn.Contains(_hoverX, _hoverY), WarnAccent);
        }
        else
        {
            _modsBtn = default;
        }
    }

    private static void DrawButton(VertexBatch b, GlyphAtlas font, Rect r, string label, bool hovered, uint borderRgb)
    {
        PanelChrome.Fill(b, r.X0, r.Y0, r.X1, r.Y1, hovered ? PanelChrome.HeaderBg : PanelChrome.PanelBg, 0.98f);
        PanelChrome.Outline(b, r.X0, r.Y0, r.X1, r.Y1, hovered ? WarnAccent : borderRgb, 0.95f);
        float tw = UiText.Measure(font, label);
        float tx = MathF.Round(r.X0 + (r.X1 - r.X0 - tw) * 0.5f);
        float ty = MathF.Round(r.Y0 + (r.Y1 - r.Y0 - font.LineHeight) * 0.5f);
        UiText.Draw(b, font, label, tx, ty + font.Ascent, PanelChrome.Hi, r.X1 - 4f, 1f);
    }

    internal static void WrapText(GlyphAtlas font, string text, float maxWidth, List<string> dst)
    {
        dst.Clear();
        if (string.IsNullOrEmpty(text)) return;
        if (maxWidth <= 0f || font.LineHeight <= 0f)
        {
            dst.Add(text);
            return;
        }
        int start = 0;
        int len = text.Length;
        while (start < len)
        {
            while (start < len && text[start] == ' ') start++;
            if (start >= len) break;
            int end = start;
            int lastBreak = -1;
            while (end < len)
            {
                if (text[end] == ' ') lastBreak = end;
                float w = UiText.Measure(font, text.Substring(start, end - start + 1));
                if (w > maxWidth && end > start)
                {
                    if (lastBreak > start) end = lastBreak;
                    break;
                }
                end++;
            }
            dst.Add(text.Substring(start, end - start).TrimEnd());
            start = end;
        }
    }
}
