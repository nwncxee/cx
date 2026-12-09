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
        => UiChrome.Frame(b, skin, x0, y0, x1, y1, alpha);

    public static void DrawHeader(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
        => UiChrome.Header(b, skin, x0, y0, x1, y1, alpha);

    public static void DrawPanel(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
        => UiChrome.Panel(b, skin, x0, y0, x1, y1, alpha, listGround: true);

    public static void DrawTab(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                               bool active, bool hot, float alpha = 1f, bool pressed = false)
        => UiChrome.Tab(b, skin, x0, y0, x1, y1, active, hot, alpha, pressed);

    public static void DrawButton(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                  bool active, bool hot, float alpha = 1f, bool pressed = false)
        => UiChrome.Button(b, skin, x0, y0, x1, y1, active, hot, danger: false, alpha: alpha, pressed: pressed);

    public static void DrawClose(VertexBatch b, Skin? skin, GlyphAtlas font, float x0, float y0, float x1, float y1,
                                 bool hot, float alpha = 1f, bool pressed = false)
        => UiChrome.Close(b, skin, font, x0, y0, x1, y1, hot, alpha, pressed);

    public static void DrawEdit(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                bool focused, float alpha = 1f)
        => UiChrome.Edit(b, skin, x0, y0, x1, y1, focused, alpha);

    public static void DrawScrollbar(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                     float top, float view, float total, bool hot, float alpha = 1f)
        => UiChrome.Scrollbar(b, skin, x0, y0, x1, y1, top, view, total, hot, alpha);

    // ---- Command-center HUD primitives & easing ----

    public static float EaseOutCubic(float t)
    {
        float u = 1f - Math.Clamp(t, 0f, 1f);
        return 1f - u * u * u;
    }

    public static float EaseOutBack(float t, float overshoot = 1.35f)
    {
        float c = Math.Clamp(t, 0f, 1f) - 1f;
        return 1f + (overshoot + 1f) * c * c * c + overshoot * c * c;
    }

    /// <summary>Draw crisp tactical corner brackets around a rect (Jarvis HUD targeting reticle).</summary>
    public static void DrawBrackets(VertexBatch b, float x0, float y0, float x1, float y1,
                                    float armLen, float thick, ChromeCol col, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        float len = MathF.Min(armLen, MathF.Min(x1 - x0, y1 - y0) * 0.45f);
        float t = MathF.Max(1f, thick);
        // Top-left
        Fill(b, x0, y0, x0 + len, y0 + t, col, alpha);
        Fill(b, x0, y0, x0 + t, y0 + len, col, alpha);
        // Top-right
        Fill(b, x1 - len, y0, x1, y0 + t, col, alpha);
        Fill(b, x1 - t, y0, x1, y0 + len, col, alpha);
        // Bottom-left
        Fill(b, x0, y1 - t, x0 + len, y1, col, alpha);
        Fill(b, x0, y1 - len, x0 + t, y1, col, alpha);
        // Bottom-right
        Fill(b, x1 - len, y1 - t, x1, y1, col, alpha);
        Fill(b, x1 - t, y1 - len, x1, y1, col, alpha);
    }

    /// <summary>Draw a segmented thin HUD ring of <paramref name="segments"/> ticks around (<paramref name="cx"/>, <paramref name="cy"/>).</summary>
    public static void DrawHudRing(VertexBatch b, float cx, float cy, float radius, int segments,
                                   float dotSize, ChromeCol col, float alpha = 1f, float phaseRad = 0f)
    {
        if (alpha <= 0.005f || segments <= 0 || radius <= 1f) return;
        float half = MathF.Max(1f, dotSize * 0.5f);
        float step = MathF.Tau / segments;
        for (int i = 0; i < segments; i++)
        {
            float a = phaseRad + i * step;
            float px = cx + MathF.Sin(a) * radius;
            float py = cy - MathF.Cos(a) * radius;
            Fill(b, px - half, py - half, px + half, py + half, col, alpha);
        }
    }

    /// <summary>Draw a dotted tactical telemetry beam from (<paramref name="x0"/>, <paramref name="y0"/>) to (<paramref name="x1"/>, <paramref name="y1"/>).</summary>
    public static void DrawTelemetryBeam(VertexBatch b, float x0, float y0, float x1, float y1,
                                         int steps, float dotSize, ChromeCol col, float alpha = 1f)
    {
        if (alpha <= 0.005f || steps <= 0) return;
        float half = MathF.Max(1f, dotSize * 0.5f);
        for (int i = 1; i <= steps; i++)
        {
            float f = (float)i / (steps + 1);
            float px = x0 + (x1 - x0) * f;
            float py = y0 + (y1 - y0) * f;
            float a = alpha * (0.35f + 0.65f * f);
            Fill(b, px - half, py - half, px + half, py + half, col, a);
        }
    }
}
