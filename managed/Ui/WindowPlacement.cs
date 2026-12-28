using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>One UI window's persisted screen placement (<c>&lt;prefix&gt;x</c>, <c>&lt;prefix&gt;y</c>,
/// <c>&lt;prefix&gt;placed</c>, optional <c>&lt;prefix&gt;w</c>/<c>&lt;prefix&gt;h</c>, and 9-point anchor
/// <c>&lt;prefix&gt;anchor</c>/<c>&lt;prefix&gt;ap</c>/<c>&lt;prefix&gt;ox</c>/<c>&lt;prefix&gt;oy</c>) declared into
/// its <see cref="KnobGroup"/>. Every movable/resizable CX window routes saves and viewport-clamped restores through
/// here so position and size always arm <see cref="KnobFile"/>, stay anchored across window resizes, and never jump
/// to <c>(0, 0)</c> when resized before being moved.</summary>
public sealed class WindowPlacement
{
    public const float RectMax = 16384f;

    public readonly Knob<float> X;
    public readonly Knob<float> Y;
    public readonly Knob<float>? W;
    public readonly Knob<float>? H;
    public readonly Knob<bool> Placed;
    public readonly Knob<string> AnchorMode;
    public readonly Knob<string> AnchorPoint;
    public readonly Knob<float> OffX;
    public readonly Knob<float> OffY;

    /// <summary>Declare placement knobs in <paramref name="g"/> with optional key <paramref name="prefix"/>.
    /// Pass <paramref name="sized"/> for width+height persistence, <paramref name="hasW"/> for width-only, or
    /// <paramref name="anchor"/> to reuse a player-visible anchor dropdown declared in a specific settings section.</summary>
    public WindowPlacement(
        KnobGroup g,
        string prefix = "",
        bool sized = false,
        bool hasW = false,
        float defaultW = 0f,
        float defaultH = 0f,
        float minW = 50f,
        float minH = 50f,
        Knob<string>? anchor = null)
    {
        X = g.Slider(prefix + "x", prefix + "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = g.Slider(prefix + "y", prefix + "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        if (sized || hasW)
            W = g.Slider(prefix + "w", prefix + "w", minW, RectMax, 1f, defaultW, tier: Tier.Hidden);
        if (sized)
            H = g.Slider(prefix + "h", prefix + "h", minH, RectMax, 1f, defaultH, tier: Tier.Hidden);
        Placed = g.Toggle(prefix + "placed", prefix + "placed", false, Tier.Hidden);
        AnchorMode = anchor ?? g.Dropdown(
            prefix + "anchor", prefix + "anchor", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
            tier: Tier.Hidden, help: UiAnchor.AnchorHelp);
        AnchorPoint = g.Text(prefix + "ap", prefix + "ap", "", Tier.Hidden);
        OffX = g.Slider(prefix + "ox", prefix + "ox", -RectMax, RectMax, 1f, 0f, tier: Tier.Hidden);
        OffY = g.Slider(prefix + "oy", prefix + "oy", -RectMax, RectMax, 1f, 0f, tier: Tier.Hidden);
        foreach (Knob? k in new Knob?[] { X, Y, W, H, Placed, AnchorMode, AnchorPoint, OffX, OffY })
            k?.Share(Sharing.Always);
    }

    /// <summary>True once the player has explicitly moved or bounds-saved this window.</summary>
    public bool IsPlaced => Placed.V;

    /// <summary>The player-selected anchor mode (<see cref="UiAnchorMode.Auto"/> when unset or invalid).</summary>
    public UiAnchorMode Mode => UiAnchor.TryParseMode(AnchorMode.V, out UiAnchorMode m) ? m : UiAnchorMode.Auto;

    /// <summary>True when a concrete resolved anchor point has been captured.</summary>
    public bool HasAnchor => UiAnchor.TryParsePoint(AnchorPoint.V, out _);

    /// <summary>Persist a completed move without viewport anchor data (clears any previous anchor).</summary>
    public void SavePosition(float x, float y)
    {
        X.Set(x);
        Y.Set(y);
        Placed.Set(true);
        AnchorPoint.Reset();
        OffX.Reset();
        OffY.Reset();
    }

    /// <summary>Persist a completed move and capture its anchor offset relative to <paramref name="vw"/>x<paramref name="vh"/>.</summary>
    public void SavePosition(float x, float y, float w, float h, int vw, int vh)
    {
        X.Set(x);
        Y.Set(y);
        Placed.Set(true);
        SaveAnchor(x, y, w, h, vw, vh);
    }

    /// <summary>Persist a completed resize without marking an unplaced window as placed at <c>(0, 0)</c>.</summary>
    public void SaveSize(float w, float h)
    {
        W?.Set(w);
        H?.Set(h);
    }

    /// <summary>Persist a completed width-only resize.</summary>
    public void SaveWidth(float w) => W?.Set(w);

    /// <summary>Persist both position and size atomically without viewport anchor data (clears any previous anchor).</summary>
    public void SaveBounds(float x, float y, float w, float h)
    {
        X.Set(x);
        Y.Set(y);
        W?.Set(w);
        H?.Set(h);
        Placed.Set(true);
        AnchorPoint.Reset();
        OffX.Reset();
        OffY.Reset();
    }

    /// <summary>Persist position, size, and anchor offset atomically relative to <paramref name="vw"/>x<paramref name="vh"/>.</summary>
    public void SaveBounds(float x, float y, float w, float h, int vw, int vh)
    {
        X.Set(x);
        Y.Set(y);
        W?.Set(w);
        H?.Set(h);
        Placed.Set(true);
        SaveAnchor(x, y, w, h, vw, vh);
    }

    /// <summary>Re-capture the anchor offset for the window's live rect when the player changes the anchor mode.</summary>
    public void Reanchor(float x, float y, float w, float h, int vw, int vh)
    {
        if (vw <= 0 || vh <= 0) return;
        if (!Placed.V && Mode == UiAnchorMode.Auto) return;
        SavePosition(x, y, w, h, vw, vh);
    }

    /// <summary>Lazily capture a transient anchor in memory for legacy <c>cx.cfg</c> placements that lack
    /// <c>ap</c>/<c>ox</c>/<c>oy</c>, so existing installs track window resizes without dirtying <c>cx.cfg</c>.</summary>
    public void EnsureAnchored(int vw, int vh, float w, float h)
    {
        if (!Placed.V || HasAnchor || vw <= 0 || vh <= 0) return;
        float cx = Window.ClampAxis(X.V, w, vw);
        float cy = Window.ClampAxis(Y.V, h, vh);
        RustHost.UiAnchorCapture((byte)Mode, cx, cy, w, h, vw, vh, out byte pt, out float ox, out float oy);
        AnchorPoint.SetTransient(UiAnchor.PointToKey(pt));
        OffX.SetTransient(ox);
        OffY.SetTransient(oy);
    }

    private void SaveAnchor(float x, float y, float w, float h, int vw, int vh)
    {
        if (vw <= 0 || vh <= 0)
        {
            AnchorPoint.Reset();
            OffX.Reset();
            OffY.Reset();
            return;
        }
        RustHost.UiAnchorCapture((byte)Mode, x, y, w, h, vw, vh, out byte pt, out float ox, out float oy);
        AnchorPoint.Set(UiAnchor.PointToKey(pt));
        OffX.Set(ox);
        OffY.Set(oy);
    }

    /// <summary>Resolve clamped size for a <paramref name="vw"/>x<paramref name="vh"/> viewport.</summary>
    public void ResolveSize(int vw, int vh, float minW, float minH, float margin, out float w, out float h)
        => RustHost.UiHostPlacementResolveSize(vw, vh, minW, minH, margin, W?.V, H?.V, out w, out h);

    /// <summary>Resolve clamped screen position: anchored offset when <see cref="IsPlaced"/> and <see cref="HasAnchor"/>,
    /// stored top-left when <see cref="IsPlaced"/> without an anchor, else the supplied default.</summary>
    public void ResolvePosition(int vw, int vh, float w, float h, float defaultX, float defaultY, out float x, out float y)
    {
        if (Placed.V && vw > 0 && vh > 0 && UiAnchor.TryParsePoint(AnchorPoint.V, out byte pt))
        {
            RustHost.UiAnchorResolve(pt, OffX.V, OffY.V, w, h, vw, vh, clamp: true, out x, out y);
            return;
        }
        RustHost.UiHostPlacementResolvePos(vw, vh, w, h, Placed.V, X.V, Y.V, defaultX, defaultY, out x, out y);
    }

    /// <summary>Resolve screen position without clamping against <paramref name="vh"/>/<paramref name="vw"/>
    /// (used by dynamic-height windows that clamp against their own live height).</summary>
    public void ResolvePositionUnclamped(int vw, int vh, float w, float h, float defaultX, float defaultY, out float x, out float y)
    {
        if (Placed.V && vw > 0 && vh > 0 && UiAnchor.TryParsePoint(AnchorPoint.V, out byte pt))
        {
            RustHost.UiAnchorResolve(pt, OffX.V, OffY.V, w, h, vw, vh, clamp: false, out x, out y);
            return;
        }
        x = Placed.V ? X.V : defaultX;
        y = Placed.V ? Y.V : defaultY;
    }

    /// <summary>Reset saved placement and anchor so the next layout returns to the default spot and size.</summary>
    public void Reset()
    {
        Placed.Set(false);
        X.Reset();
        Y.Reset();
        W?.Reset();
        H?.Reset();
        AnchorMode.Reset();
        AnchorPoint.Reset();
        OffX.Reset();
        OffY.Reset();
    }
}
