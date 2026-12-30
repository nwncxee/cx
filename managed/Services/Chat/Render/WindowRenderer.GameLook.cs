using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Core.Model;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Chat.Render;

/// <summary>The game's own look (<see cref="ChatWindow.GameLook"/>): line metrics, the window's art, the input line and the
/// channel list as the stock chat has them.</summary>
public static partial class WindowRenderer
{
    /// <summary>The stock colours: a portrait's frame, the channel button's label, the typed text, the caret.</summary>
    private const uint GameFrameRgb = 0x646464, GameLabelRgb = 0xa6a6a6, GameEditRgb = 0xffffff, GameCaretRgb = 0x80ffff;  // not-an-offset: rgb colours

    /// <summary>Lengths the message lines are laid out with: from the face in CX's look, from the stock chat in the game's.</summary>
    internal readonly struct LineLayout
    {
        public readonly bool Game;
        /// <summary>Line height, and the baseline within it.</summary>
        public readonly float Row, Base;
        public readonly float PortraitW, PortraitH, PortraitDx, PortraitDy, Frame;
        /// <summary>Where a line starts in the body, less a portrait's <see cref="Indent"/>, and the width text may take.</summary>
        public readonly float Left, MaxTextW;
        /// <summary>Space over the first line and under the last.</summary>
        public readonly float TopPad, BottomPad;
        private readonly float _gutter, _gap, _portraitGap;

        public LineLayout(ChatWindow win, GlyphAtlas atlas, float bodyW)
        {
            Game = win.GameLook;
            float lh = atlas.LineHeight;
            if (Game)
            {
                CxChatSizes z = win.Sizes;
                Row = win.FontPx <= 0 && win.Typeface == FontRegistry.ChatName ? System.MathF.Round(FontRegistry.StockChatPx * win.GameScale) : lh;
                Base = System.MathF.Round((Row - lh) * 0.5f + atlas.Ascent) - 1f;   // the stock chat's lines sit a pixel high
                PortraitW = z.PortraitW; PortraitH = z.PortraitH; PortraitDx = z.PortraitX; PortraitDy = z.PortraitY; Frame = z.Frame;
                Left = z.TextX; MaxTextW = bodyW - z.TextX - z.TextEnd;
                TopPad = BottomPad = z.BottomPad;
                _gutter = 0f; _gap = z.LineGap; _portraitGap = z.PortraitGap;
                return;
            }
            // CX's look: a portrait one line wide, grown tall to the portrait's own shape, in a gutter only its lines have.
            // The scrollbar's column is kept free even when the content fits, so lines do not reflow the moment it grows.
            Row = lh; Base = atlas.Ascent;
            PortraitW = lh; PortraitH = lh / PortraitAspect; PortraitDx = win.WinPad; PortraitDy = lh - atlas.Ascent; Frame = PortraitFrameW;
            Left = win.WinPad; MaxTextW = bodyW - 2 * win.WinPad - win.WinScrollbarW;
            BottomPad = WindowRenderer.BottomPad;
            _gutter = PortraitW + win.WinPad; _gap = _portraitGap = MsgGap;
        }

        public float Indent(bool portrait) => portrait ? _gutter : 0f;

        /// <summary>Height of a message: at least its portrait, and in the game's look two lines beside one.</summary>
        public float Block(int rows, bool portrait)
            => !portrait ? rows * Row : System.Math.Max((Game ? System.Math.Max(rows, 2) : rows) * Row, PortraitDy + PortraitH + (Game ? Frame : 0f));

        /// <summary>Space under a message.</summary>
        public float Gap(bool portrait) => portrait ? _portraitGap : _gap;
    }

    /// <summary>What a new line pushes the text above it up by, its gap included (<see cref="MeasureBlock"/>).</summary>
    public static float MeasureGrowth(ChatWindow win, ChatLine line, GlyphAtlas atlas)
        => MeasureBlock(win, line, atlas)
           + (win.GameLook ? new LineLayout(win, atlas, win.W).Gap((win.Toggles & ChatToggle.Portrait) != 0 && !string.IsNullOrEmpty(line.PortraitResref)) : MsgGap);

    /// <summary>The window's art. A background opacity other than the game's draws as a flat black in place of its art.</summary>
    private static void EmitGameWindow(VertexBatch b, ChatWindow win, List<CxArtQuad> art, byte bgA)
    {
        int at = art.Count;
        System.Span<CxArtQuad> q = ChatArt.Open(art);
        int n = RustHost.ChatWindowArt(win.Art, q);
        CxArtQuad body = q[0];
        ChatArt.Close(art, q, n);
        if (n == 0 || bgA == OpacityByte(ChatWindow.GameBgOpacity) || body.Y0 < win.Y + win.Sizes.Bar) return;
        art.RemoveAt(at);
        b.Rect(body.X0, body.Y0, body.X1, body.Y1, 0f, 0f, 0f, bgA / 255f);
    }

    /// <summary>The input line as the game's prompt: its band, the channel button, the text and the caret, whose vertices the
    /// draw pulses. <paramref name="caret"/> below 0: nobody types here, so no caret and no selection. Under the pointer the
    /// handles of a line that can be moved show at its right end.</summary>
    private static void EmitGameStrip(VertexBatch b, GlyphAtlas atlas, ChatWindow win, string editText, int caret,
                                      (int start, int end)? selection, in Pal p, List<CxArtQuad> art, bool counter,
                                      out int caretStart, out int caretEnd)
    {
        CxRect r = win.Strip;
        CxStripParts parts = win.StripParts;
        float s = win.GameScale;
        System.Span<CxArtQuad> q = ChatArt.Open(art);
        bool hot = win.StripHover == ChatStripZone.Button && !win.ChannelListOpen;
        ChatArt.Close(art, q, RustHost.ChatStripArt(r, s, hot, win.StripOverQuickbar, q));

        float row = System.MathF.Round(FontRegistry.StockChatPx * s);
        float drop = System.MathF.Round((row - atlas.LineHeight) * 0.5f + atlas.Ascent), baseline = parts.TextY + drop;
        UiText.Draw(b, atlas, win.SendChannel + ":", parts.LabelX, parts.LabelY + drop, GameLabelRgb, parts.Button.Right);

        List<Rune> runes = _runesScratch ??= new List<Rune>();
        InputStripLayout.Layout(win, atlas, editText, runes, counter, out float startX, out float editW);
        int caretR = InputStripLayout.RuneIndex(runes, System.Math.Max(0, caret));
        float penX = startX - InputStripLayout.Follow(win, atlas, runes, caretR, editW);
        float y0 = parts.Button.Y, y1 = parts.Button.Bottom;
        b.ClipX(startX, startX + editW);
        if (caret >= 0 && selection is (int from, int to))
        {
            int a = InputStripLayout.RuneIndex(runes, from), z = InputStripLayout.RuneIndex(runes, to);
            if (z > a) b.Rect(RowAlign.Measure(atlas, runes, 0, a, penX), y0, RowAlign.Measure(atlas, runes, 0, z, penX), y1, p.SelBg.r, p.SelBg.g, p.SelBg.b, p.SelBg.a);
        }
        var line = new TextWrapper.LineSpan(0, runes.Count);
        if (ChatKnobs.Markup.V && runes.Count > 0) EmitRow(b, atlas, runes, MarkupColors(editText, runes), line, penX, baseline);
        else EmitRunes(b, atlas, runes, line, penX, baseline, GameEditRgb);
        b.ClearClip();

        if (counter)
        {
            bool near = editText.Length >= InputStripLayout.CounterWarn;
            string txt = near ? $"{editText.Length}/{EditBuffer.MaxLength}" : editText.Length.ToString();
            UiText.Draw(b, atlas, txt, parts.TextX1 - UiText.Measure(atlas, txt), baseline, near ? Warn : Tx2, parts.TextX1);
        }
        if (win.StripMovable && win.StripHover != ChatStripZone.None) EmitStripHandles(b, parts, s, win.StripHover);

        caretStart = b.VertexCount;
        if (caret >= 0)
        {
            float cx = RowAlign.Measure(atlas, runes, 0, caretR, penX), w = System.MathF.Max(1f, System.MathF.Round(s));
            var c = C(GameCaretRgb);
            if (atlas.TryGet('|', out Glyph bar)) b.Glyph(bar, RustHost.ChatCaretX(cx, s), baseline, c.r, c.g, c.b, 1f);
            else Fill(b, System.MathF.Round(cx), y0 + 3f * w, System.MathF.Round(cx) + w, y1 - w, GameCaretRgb);
        }
        caretEnd = b.VertexCount;
    }

    /// <summary>The grip at the bar's right end, which changes the window's width.</summary>
    private static void EmitGameGrip(VertexBatch b, ChatWindow win)
    {
        var c = C(GripRgb);
        float cx = win.X + win.W - 2f, cy = win.Y + win.Sizes.Bar - 1f;
        for (float len = 5f; len <= 9f; len += 4f) GripLine(b, cx, cy, len * win.GameScale, c.r, c.g, c.b);
    }

    /// <summary>Three ridges that move the bar, and the edge that makes it narrower.</summary>
    private static void EmitStripHandles(VertexBatch b, in CxStripParts parts, float s, ChatStripZone hot)
    {
        float w = System.MathF.Max(1f, System.MathF.Round(s)), inset = System.MathF.Round(5f * s);
        CxRect h = parts.Handle, e = parts.Edge;
        for (int i = -1; i <= 1; i++)
        {
            float x = System.MathF.Round(h.X + h.W * 0.5f + i * 4f * s);
            Fill(b, x, h.Y + inset, x + w, h.Bottom - inset, hot == ChatStripZone.Move ? Hi : GripRgb);
        }
        Fill(b, e.Right - 2f * w, e.Y + inset, e.Right, e.Bottom - inset, hot == ChatStripZone.Width ? Hi : GripRgb);
    }

    /// <summary>The opened channel list as the game's own.</summary>
    private static void EmitGameList(VertexBatch b, GlyphAtlas atlas, ChatWindow win, List<CxArtQuad> art)
    {
        CxRect r = win.GameList;
        CxChatSizes z = win.Sizes;
        System.Span<CxArtQuad> q = ChatArt.Open(art);
        ChatArt.Close(art, q, RustHost.ChatListArt(r, win.GameScale, q));
        int row = 0;
        foreach (Channel ch in win.ListOrder)
        {
            if (!win.CanSelect(ch)) continue;
            float top = win.ChannelItemTop(row++);
            float baseline = top + System.MathF.Round((z.ListRow - atlas.LineHeight) * 0.5f + atlas.Ascent) - 1f;
            UiText.Draw(b, atlas, ch.ToString(), win.Strip.X + z.ListText, baseline, ch == win.ListHover ? GameEditRgb : GameLabelRgb, r.Right);
        }
    }
}
