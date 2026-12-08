using System;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Map;

/// <summary>
/// Unified native-or-flat chrome drawing helpers for CX Area Map, HUD Minimap, and Map Pin Editor.
/// When <paramref name="skin"/> is non-null (<c>ui.look = native</c>), draws nine-slice NWN GUI art
/// through <see cref="NativeChrome"/>; otherwise draws flat <see cref="Theme"/> palette geometry via
/// <see cref="PanelChrome"/>, preserving user-defined custom role RGB and alpha values.
/// </summary>
internal static class MapChrome
{
    public const float FrameInset = 3f;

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

    public static void DrawFooter(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Header, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0 + 1f, y0, x1 - 1f, y0 + 1f, Border, alpha);
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, CatBg, alpha);
    }

    public static void DrawPanel(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Trough, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0, y0, x1, y1, SubBg, alpha);
        Outline(b, x0, y0, x1, y1, ColBorder, alpha);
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

    public static void DrawButton(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                  bool active, bool hot, bool danger = false, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            int part = active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn)
                     : hot ? NativeChrome.ButtonHot : NativeChrome.Button;
            uint tint = danger && hot ? Theme.Rgba(Role.Warn, (byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255))
                      : NativeChrome.White(alpha);
            skin.Draw(part, x0, y0, x1, y1, tint);
            return;
        }
        ChromeCol bg = danger ? (hot ? Warn : SubBg)
                     : active ? (hot ? Accent2 : NavOn)
                     : hot ? Selected : CatBg;
        ChromeCol bd = danger ? (hot ? Hi : Warn)
                     : active ? Accent
                     : hot ? Accent2 : Frame;
        Fill(b, x0, y0, x1, y1, bg, danger && hot ? 0.45f * alpha : alpha);
        Outline(b, x0, y0, x1, y1, bd, alpha);
    }

    public static void DrawClose(VertexBatch b, Skin? skin, GlyphAtlas font,
                                 float x0, float y0, float x1, float y1, bool hot, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            float inset = MathF.Min(FrameInset, MathF.Min(x1 - x0, y1 - y0) * 0.2f);
            byte a = (byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255);
            skin.Draw(NativeChrome.Close, x0 + inset, y0 + inset, x1 - inset, y1 - inset,
                      Theme.Rgba(hot ? Role.Hi : Role.Tx2, a));
            return;
        }
        if (hot) Fill(b, x0, y0, x1, y1, Accent, alpha);
        float xw = UiText.Measure(font, "x");
        float by = y0 + (y1 - y0 - font.LineHeight) * 0.5f + font.Ascent;
        UiText.Draw(b, font, "x", x0 + (x1 - x0 - xw) * 0.5f, by, hot ? Hi : Tx, x1, alpha);
    }

    /// <summary>Chatbox-style corner resize grabber: three nested parallel diagonal grip lines.
    /// <paramref name="left"/> and <paramref name="top"/> orient the diagonal into any of the four corners
    /// (default <c>false, false</c> = bottom-right, matching the chatbox).</summary>
    public static void DrawResizeGrip(VertexBatch b, float cornerX, float cornerY, bool hot, float alpha = 1f,
                                      bool left = false, bool top = false)
    {
        if (alpha <= 0.005f) return;
        float s = Metrics.Scale;
        var g = C(hot ? Hi : Grip, (hot ? 0.92f : 0.60f) * alpha);
        float step = MathF.Max(1.5f, 2f * s);
        GripLine(b, cornerX, cornerY, 6f * s, step, left, top, g.r, g.g, g.b, g.a);
        GripLine(b, cornerX, cornerY, 11f * s, step, left, top, g.r, g.g, g.b, g.a);
        GripLine(b, cornerX, cornerY, 16f * s, step, left, top, g.r, g.g, g.b, g.a);
    }

    private static void GripLine(VertexBatch b, float cx, float cy, float len, float dot, bool left, bool top,
                                 float r, float g, float bl, float a)
    {
        float sx = left ? 1f : -1f;
        float sy = top ? 1f : -1f;
        for (float t = 0f; t <= len; t += dot)
        {
            float px = cx + sx * (len - t);
            float py = cy + sy * t;
            float x0 = left ? px : px - dot;
            float y0 = top ? py : py - dot;
            b.Rect(x0, y0, x0 + dot, y0 + dot, r, g, bl, a);
        }
    }
}
