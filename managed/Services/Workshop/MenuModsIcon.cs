using System;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>
/// The Mod &amp; Asset Manager quick-launch icon (<c>❖</c>) placed immediately to the right of
/// <see cref="MenuGear"/> on the main menu and in-game Options panel. Pure layout/hover/emit, 0-alloc.
/// </summary>
public sealed class MenuModsIcon
{
    public const int Codepoint = 0x2756; // not-an-offset: a Unicode codepoint
    public const float GapPx = 14f;
    public const float Settle = MenuGear.Settle;
    public const float IdleR = MenuGear.IdleR, IdleG = MenuGear.IdleG, IdleB = MenuGear.IdleB, IdleA = MenuGear.IdleA;
    public const float BadgeFrac = 0.28f;

    public float X, Y, W, H;
    public volatile bool Hovered;
    public float Bright;

    public void PlaceBeside(float gearX, float gearY, float gearW, float gearH, float scale, in Glyph g, float vpW = 0f)
    {
        float s = scale < 1f ? 1f : scale;
        float gap = MathF.Round(GapPx * s);
        W = g.W;
        H = g.H;
        float x = gearX + gearW + gap;
        if (vpW > 0f && x + W > vpW)
            x = MathF.Max(0f, vpW - W);
        X = x;
        Y = gearY + (gearH - H) * 0.5f;
    }

    public bool Contains(float px, float py) => px >= X && px < X + W && py >= Y && py < Y + H;

    public void Tick(float dt)
    {
        if (dt > 0.1f) dt = 0.1f;
        float k = 1f - MathF.Exp(-Settle * dt);
        float target = Hovered ? 1f : 0f;
        Bright += (target - Bright) * k;
    }

    public void Emit(
        VertexBatch b,
        in Glyph g,
        in Glyph disc,
        GlyphAtlas? tipFace,
        float vpW,
        float vpH,
        bool hasAttention,
        string tipText,
        Tooltip tip)
    {
        float t = Bright;
        float scale = 1f + 0.08f * t;
        float cx = X + W * 0.5f;
        float cy = Y + H * 0.5f;
        float hw = W * 0.5f * scale;
        float hh = H * 0.5f * scale;
        b.Tex(
            cx - hw, cy - hh, cx + hw, cy + hh,
            g.U0, g.V0, g.U1, g.V1,
            IdleR + (1f - IdleR) * t,
            IdleG + (1f - IdleG) * t,
            IdleB + (1f - IdleB) * t,
            IdleA + (1f - IdleA) * t);

        if (hasAttention && disc.H > 0f)
        {
            float r = W * BadgeFrac * 0.5f;
            float bx = X + W * MenuGear.BadgeAtX;
            float by = Y + H * MenuGear.BadgeAtY;
            b.Tex(bx - r, by - r, bx + r, by + r, disc.U0, disc.V0, disc.U1, disc.V1, 0.96f, 0.70f, 0.20f, 1f);
        }

        if (tipFace != null)
        {
            if (Hovered && !string.IsNullOrEmpty(tipText))
                tip.Hover(tipText, tipText, X, Y, Y + H);
            else
                tip.Leave();
            if (tip.Alpha > 0f)
                tip.Draw(b, tipFace, tipFace.Ascent, PanelChrome.C(PanelChrome.ListBg), PanelChrome.Tx, vpW, vpH);
        }
    }
}
