using System;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>
/// Per-surface owner for a native <see cref="Skin"/> that stays synchronized with <see cref="Theme.IsNative"/>
/// and automatically re-arms across module load/unload edges (so server/hak skin overrides never go stale).
/// </summary>
public sealed class ThemedSkin
{
    private readonly Skin _skin;
    private bool _wasInModule;

    public ThemedSkin(params SkinPart[] extra)
    {
        _skin = NativeChrome.NewSkin(extra);
        _wasInModule = GameGate.InModule;
    }

    /// <summary>Underlying skin instance (for callers needing <see cref="Skin.Aspect"/> or extra parts).</summary>
    public Skin Raw => _skin;

    /// <summary>Force the next <see cref="Begin"/> to re-probe texture existence.</summary>
    public void Rearm() => _skin.Rearm();

    /// <summary>
    /// Prepare the skin for this frame when <see cref="Theme.IsNative"/> is active. Returns the begun
    /// <see cref="Skin"/> to pass into <see cref="UiChrome"/>, <see cref="Tooltip"/>, or <see cref="CascadeMenu"/>
    /// (caller must call <see cref="Skin.Flush"/> before flushing foreground text/vector batches), or
    /// <c>null</c> when flat palette look is active or skin art is unavailable.
    /// </summary>
    public Skin? Begin(ExtenderLog? log, string context = "")
    {
        bool inMod = GameGate.InModule;
        if (inMod != _wasInModule)
        {
            _wasInModule = inMod;
            _skin.Rearm();
        }
        if (!Theme.IsNative || !_skin.Arm(log, context))
            return null;
        _skin.Begin();
        return _skin;
    }

    /// <summary>Arm the skin for a caller that calls <see cref="Skin.Begin"/> inside a multi-pass sink
    /// (such as <see cref="CascadeMenu.Render{TSink}"/>).</summary>
    public Skin? ArmOnly(ExtenderLog? log, string context = "")
    {
        bool inMod = GameGate.InModule;
        if (inMod != _wasInModule)
        {
            _wasInModule = inMod;
            _skin.Rearm();
        }
        return Theme.IsNative && _skin.Arm(log, context) ? _skin : null;
    }
}

/// <summary>
/// Standardized native-or-flat chrome drawing primitives for every CX window, dialog, overlay, and tooltip.
/// Every primitive takes <c>Skin? skin</c> as a <strong>required</strong> parameter (never defaulted to <c>null</c>)
/// so callers cannot accidentally skip the player's selected <see cref="Theme"/> / <see cref="NativeChrome"/> look.
/// Code that deliberately requires flat-only rendering must pass <see cref="FlatOnly"/> explicitly.
/// </summary>
public static class UiChrome
{
    /// <summary>Explicit opt-out token for surfaces that deliberately render flat-only (never native NUI art),
    /// such as headless self-checks or custom server-styled surfaces.</summary>
    public const Skin? FlatOnly = null;

    public const float FrameInset = 3f;

    /// <summary>Tactile down-right pixel shift applied to button labels and icons while a control is held down.</summary>
    public static float PressOffset(bool pressed) => pressed ? MathF.Max(1f, MathF.Round(Metrics.Scale * 0.75f)) : 0f;

    public static void Frame(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 0.97f, bool shadow = true)
    {
        if (alpha <= 0.005f) return;
        if (shadow) DropShadow(b, x0, y0, x1, y1, alpha);
        if (skin != null)
        {
            skin.Draw(NativeChrome.Frame, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0, y0, x1, y1, PanelBg, alpha);
        Outline(b, x0, y0, x1, y1, Border, alpha);
        Bevel(b, x0, y0, x1, y1, raised: true, alpha);
    }

    public static void Header(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Header, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y1, HeaderBg, alpha);
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y0 + 2f, 0xFFFFFF, 0.09f * alpha);
        Fill(b, x0 + 1f, y1 - 1f, x1 - 1f, y1, Border, alpha);
    }

    public static void Footer(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Header, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0 + 1f, y0, x1 - 1f, y0 + 1f, Border, alpha);
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y1 - 1f, CatBg, alpha);
        Fill(b, x0 + 1f, y0 + 1f, x1 - 1f, y0 + 2f, 0xFFFFFF, 0.05f * alpha);
    }

    public static void Panel(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, float alpha = 1f, bool listGround = false)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Trough, x0, y0, x1, y1, NativeChrome.White(alpha));
            return;
        }
        Fill(b, x0, y0, x1, y1, listGround ? ListBg : SubBg, listGround ? 0.92f * alpha : alpha);
        Outline(b, x0, y0, x1, y1, ColBorder, alpha);
        Bevel(b, x0, y0, x1, y1, raised: false, alpha);
    }

    public static void Edit(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1, bool focused, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            skin.Draw(NativeChrome.Edit, x0, y0, x1, y1, NativeChrome.White(alpha));
            if (focused) Outline(b, x0, y0, x1, y1, Accent2, alpha);
            return;
        }
        Fill(b, x0, y0, x1, y1, Input, alpha);
        Outline(b, x0, y0, x1, y1, focused ? Accent2 : PanelChrome.Frame, alpha);
        Bevel(b, x0, y0, x1, y1, raised: false, alpha);
    }

    public static void Button(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                              bool active, bool hot, bool danger = false, float alpha = 1f, bool pressed = false)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            int part = pressed ? NativeChrome.ButtonOn
                     : active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn)
                     : hot ? NativeChrome.ButtonHot : NativeChrome.Button;
            byte a = (byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255);
            uint tint = danger && (hot || pressed)
                ? Theme.Rgba(Role.Warn, a)
                : pressed ? (0xd0d0d000u | a)  // not-an-offset: darkened press tint
                : NativeChrome.White(alpha);
            skin.Draw(part, x0, y0, x1, y1, tint);
            if (pressed) Bevel(b, x0, y0, x1, y1, raised: false, alpha * 0.85f);
            return;
        }
        ChromeCol bg = danger ? (pressed || hot ? Warn : SubBg)
                     : pressed ? Input
                     : active ? (hot ? Accent2 : NavOn)
                     : hot ? Selected : CatBg;
        ChromeCol bd = danger ? (hot || pressed ? Hi : Warn)
                     : pressed ? Accent2
                     : active ? Accent
                     : hot ? Accent2 : PanelChrome.Frame;
        Fill(b, x0, y0, x1, y1, bg, danger && (hot || pressed) ? (pressed ? 0.60f : 0.45f) * alpha : alpha);
        Outline(b, x0, y0, x1, y1, bd, alpha);
        Bevel(b, x0, y0, x1, y1, raised: !pressed, alpha);
    }

    public static void Tab(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                           bool active, bool hot, float alpha = 1f, bool pressed = false)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            int part = pressed ? NativeChrome.ButtonOn
                     : active ? (hot ? NativeChrome.ButtonOnHot : NativeChrome.ButtonOn)
                     : hot ? NativeChrome.ButtonHot : NativeChrome.Button;
            byte a = (byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255);
            uint tint = pressed ? (0xd0d0d000u | a) : NativeChrome.White(alpha);  // not-an-offset: darkened press tint
            skin.Draw(part, x0, y0, x1, y1, tint);
            if (pressed) Bevel(b, x0, y0, x1, y1, raised: false, alpha * 0.85f);
            return;
        }
        ChromeCol bg = pressed ? Input : active ? Selected : hot ? HeaderBg : CatBg;
        ChromeCol bd = pressed ? Accent2 : active ? Accent : hot ? Accent2 : Border;
        Fill(b, x0, y0, x1, y1, bg, alpha);
        Outline(b, x0, y0, x1, y1, bd, alpha);
        Bevel(b, x0, y0, x1, y1, raised: !pressed, alpha);
    }

    public static void Close(VertexBatch b, Skin? skin, GlyphAtlas font,
                             float x0, float y0, float x1, float y1, bool hot, float alpha = 1f, bool pressed = false)
    {
        if (alpha <= 0.005f) return;
        float po = PressOffset(pressed);
        if (skin != null)
        {
            float inset = MathF.Min(FrameInset, MathF.Min(x1 - x0, y1 - y0) * 0.2f);
            byte a = (byte)Math.Clamp((int)(alpha * 255f + 0.5f), 0, 255);
            skin.Draw(NativeChrome.Close, x0 + inset + po, y0 + inset + po, x1 - inset + po, y1 - inset + po,
                      Theme.Rgba(hot || pressed ? Role.Hi : Role.Tx2, a));
            return;
        }
        if (hot || pressed)
        {
            Fill(b, x0, y0, x1, y1, pressed ? Warn : Accent, alpha);
            Bevel(b, x0, y0, x1, y1, raised: !pressed, alpha);
        }
        float xw = UiText.Measure(font, "x");
        float by = y0 + (y1 - y0 - font.LineHeight) * 0.5f + font.Ascent;
        UiText.Draw(b, font, "x", x0 + (x1 - x0 - xw) * 0.5f + po, by + po, hot || pressed ? Hi : Tx, x1, alpha);
    }

    public static void Scrollbar(VertexBatch b, Skin? skin, float x0, float y0, float x1, float y1,
                                 float top, float view, float total, bool hot, float alpha = 1f)
    {
        if (alpha <= 0.005f) return;
        if (skin != null)
        {
            NativeChrome.Scrollbar(skin, x0, y0, x1, y1, top, view, total, hot, alpha);
            return;
        }
        Fill(b, x0, y0, x1, y1, Track, 0.7f * alpha);
        Bevel(b, x0, y0, x1, y1, raised: false, 0.8f * alpha);
        if (total <= view || view <= 0f) return;
        float h = y1 - y0;
        float th = MathF.Max(14f, h * (view / total));
        float maxScroll = MathF.Max(1f, total - view);
        float ty0 = y0 + (h - th) * Math.Clamp(top / maxScroll, 0f, 1f);
        Fill(b, x0 + 1f, ty0, x1 - 1f, ty0 + th, hot ? Accent : Frame2, alpha);
        Bevel(b, x0 + 1f, ty0, x1 - 1f, ty0 + th, raised: true, alpha);
    }

    /// <summary>Chatbox-style corner resize grabber: three nested parallel diagonal grip lines.
    /// <paramref name="left"/> and <paramref name="top"/> orient the diagonal into any of the four corners
    /// (default <c>false, false</c> = bottom-right, matching the chatbox).</summary>
    public static void ResizeGrip(VertexBatch b, float cornerX, float cornerY, bool hot, float alpha = 1f,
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

    /// <summary>Draw a <see cref="Tooltip"/> using the active <see cref="Theme"/> (<see cref="SubBg"/> +
    /// <see cref="Tx"/>) and required <paramref name="skin"/>.</summary>
    public static void Tooltip(Tooltip tip, VertexBatch b, Skin? skin, GlyphAtlas atlas,
                               float clampRight = float.MaxValue, float clampBottom = float.MaxValue,
                               float maxW = 0f, bool centered = false)
        => tip.DrawThemed(b, atlas, skin, clampRight, clampBottom, maxW, centered);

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
