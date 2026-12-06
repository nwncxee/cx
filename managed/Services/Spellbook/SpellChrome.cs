using System;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Spellbook;

/// <summary>
/// Unified native-or-flat chrome drawing helpers for the CX Spellbook, Quickcast widget, and Spell Radial.
/// When <paramref name="skin"/> is non-null (<c>ui.look = native</c>), emits nine-slice NWN GUI art through
/// <see cref="NativeChrome"/>; otherwise draws flat palette-themed geometry through <see cref="PanelChrome"/>.
/// </summary>
internal static class SpellChrome
{
    public static void DrawFrame(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 0.97f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Frame, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0, y0, x1, y1, PanelBg, alpha);
        Outline(b, x0, y0, x1, y1, Border, alpha);
    }

    public static void DrawHeader(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Header, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y1, HeaderBg, alpha);
        Fill(b, x0 + 1f, y1 - 1f, x1 - 1f, y1, Border, alpha);
    }

    public static void DrawPanel(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Trough, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0, y0, x1, y1, ListBg, 0.92f * alpha);
        Outline(b, x0, y0, x1, y1, ColBorder, alpha);
    }

    public static void DrawTab(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                               bool active, bool hot, float alpha = 1f)
    {
        if (skin != null)
        {
            int part = active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn)
                     : hot ? NativeChrome.ButtonHot : NativeChrome.Tab;
            skin.Draw(part, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        ChromeCol bg = active ? Selected : hot ? HeaderBg : CatBg;
        ChromeCol bd = active ? Accent : hot ? Accent2 : Border;
        Fill(b, x0, y0, x1, y1, bg, alpha);
        Outline(b, x0, y0, x1, y1, bd, alpha);
    }

    public static void DrawButton(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                  bool active, bool hot, float alpha = 1f)
    {
        if (skin != null)
        {
            int part = active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn)
                     : (hot ? NativeChrome.ButtonHot : NativeChrome.Button);
            skin.Draw(part, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        ChromeCol bg = active ? Selected : hot ? HeaderBg : SubBg;
        ChromeCol bd = active ? Accent : hot ? Accent2 : Frame;
        Fill(b, x0, y0, x1, y1, bg, alpha);
        Outline(b, x0, y0, x1, y1, bd, alpha);
    }

    public static void DrawClose(VertexBatch b, Skin? skin, GlyphAtlas font, float x0, float y0, float x1, float y1, bool hot)
    {
        if (skin != null)
        {
            skin.Draw(NativeChrome.Close, x0, y0, x1, y1, hot ? NativeChrome.White(1f) : NativeChrome.White(0.85f));
            return;
        }
        Fill(b, x0, y0, x1, y1, hot ? Warn : SubBg, hot ? 0.65f : 0.9f);
        Outline(b, x0, y0, x1, y1, hot ? Warn : Frame);
        float w = UiText.Measure(font, "x");
        float baseY = y0 + (y1 - y0 - font.LineHeight) * 0.5f + font.Ascent;
        UiText.Draw(b, font, "x", x0 + (x1 - x0 - w) * 0.5f, baseY, Tx, x1);
    }

    public static void DrawEdit(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, bool focused)
    {
        if (skin != null)
        {
            skin.Draw(NativeChrome.Edit, x0, y0, x1, y1);
            if (focused) Outline(b, x0, y0, x1, y1, Accent2);
            return;
        }
        Fill(b, x0, y0, x1, y1, Input);
        Outline(b, x0, y0, x1, y1, focused ? Accent2 : Frame);
    }

    public static void DrawScrollbar(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                     float top, float view, float total, bool hot)
    {
        if (skin != null)
        {
            NativeChrome.Scrollbar(skin, x0, y0, x1, y1, top, view, total, hot);
            return;
        }
        Fill(b, x0, y0, x1, y1, Track, 0.7f);
        if (total <= view || view <= 0f) return;
        float h = y1 - y0;
        float th = MathF.Max(14f, h * (view / total));
        float maxScroll = MathF.Max(1f, total - view);
        float ty0 = y0 + (h - th) * Math.Clamp(top / maxScroll, 0f, 1f);
        Fill(b, x0 + 1f, ty0, x1 - 1f, ty0 + th, hot ? Accent : Frame2);
    }
}
