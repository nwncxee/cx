using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>One UI window's persisted screen placement (<c>&lt;prefix&gt;x</c>, <c>&lt;prefix&gt;y</c>,
/// <c>&lt;prefix&gt;placed</c>, and optional <c>&lt;prefix&gt;w</c>/<c>&lt;prefix&gt;h</c>) declared into its
/// <see cref="KnobGroup"/> as <see cref="Tier.Hidden"/> knobs. Every movable/resizable CX window routes saves and
/// viewport-clamped restores through here so position and size always arm <see cref="KnobFile"/> and never jump to
/// <c>(0, 0)</c> when resized before being moved.</summary>
public sealed class WindowPlacement
{
    public const float RectMax = 16384f;

    public readonly Knob<float> X;
    public readonly Knob<float> Y;
    public readonly Knob<float>? W;
    public readonly Knob<float>? H;
    public readonly Knob<bool> Placed;

    /// <summary>Declare placement knobs in <paramref name="g"/> with optional key <paramref name="prefix"/>.
    /// Pass <paramref name="sized"/> for width+height persistence, or <paramref name="hasW"/> for width-only.</summary>
    public WindowPlacement(
        KnobGroup g,
        string prefix = "",
        bool sized = false,
        bool hasW = false,
        float defaultW = 0f,
        float defaultH = 0f,
        float minW = 50f,
        float minH = 50f)
    {
        X = g.Slider(prefix + "x", prefix + "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = g.Slider(prefix + "y", prefix + "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        if (sized || hasW)
            W = g.Slider(prefix + "w", prefix + "w", minW, RectMax, 1f, defaultW, tier: Tier.Hidden);
        if (sized)
            H = g.Slider(prefix + "h", prefix + "h", minH, RectMax, 1f, defaultH, tier: Tier.Hidden);
        Placed = g.Toggle(prefix + "placed", prefix + "placed", false, Tier.Hidden);
    }

    /// <summary>True once the player has explicitly moved or bounds-saved this window.</summary>
    public bool IsPlaced => Placed.V;

    /// <summary>Persist a completed move (clamps and arms <see cref="KnobFile"/>).</summary>
    public void SavePosition(float x, float y)
    {
        X.Set(x);
        Y.Set(y);
        Placed.Set(true);
    }

    /// <summary>Persist a completed resize without marking an unplaced window as placed at <c>(0, 0)</c>.</summary>
    public void SaveSize(float w, float h)
    {
        W?.Set(w);
        H?.Set(h);
    }

    /// <summary>Persist a completed width-only resize.</summary>
    public void SaveWidth(float w) => W?.Set(w);

    /// <summary>Persist both position and size atomically (clamps and arms <see cref="KnobFile"/>).</summary>
    public void SaveBounds(float x, float y, float w, float h)
    {
        X.Set(x);
        Y.Set(y);
        W?.Set(w);
        H?.Set(h);
        Placed.Set(true);
    }

    /// <summary>Resolve clamped size for a <paramref name="vw"/>x<paramref name="vh"/> viewport.</summary>
    public void ResolveSize(int vw, int vh, float minW, float minH, float margin, out float w, out float h)
    {
        float maxW = MathF.Max(80f, vw - margin);
        float maxH = MathF.Max(80f, vh - margin);
        float loW = MathF.Min(minW, maxW);
        float loH = MathF.Min(minH, maxH);
        w = Math.Clamp(W?.V ?? loW, loW, maxW);
        h = Math.Clamp(H?.V ?? loH, loH, maxH);
    }

    /// <summary>Resolve clamped screen position: stored when <see cref="IsPlaced"/>, else the supplied default.</summary>
    public void ResolvePosition(int vw, int vh, float w, float h, float defaultX, float defaultY, out float x, out float y)
    {
        float rx = Placed.V ? X.V : defaultX;
        float ry = Placed.V ? Y.V : defaultY;
        x = Window.ClampAxis(rx, w, vw);
        y = Window.ClampAxis(ry, h, vh);
    }

    /// <summary>Reset saved placement so the next layout returns to the default spot and size.</summary>
    public void Reset()
    {
        Placed.Set(false);
        X.Reset();
        Y.Reset();
        W?.Reset();
        H?.Reset();
    }
}
