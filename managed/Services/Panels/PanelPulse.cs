using CX.Framework;

namespace CX.Services.Panels;

/// <summary>The animation of a <c>pulse</c> text block: its text fades between a floor and full opacity along a wave.</summary>
internal static class PanelPulse
{
    /// <summary>The share of its own opacity the text has at <paramref name="ms"/>: <paramref name="min"/> plus the wave over
    /// <paramref name="periodMs"/>. A sine and a triangle start half way up and rise first; a square holds full for the first half of the period, then the floor.</summary>
    public static float Alpha(long ms, float min, float periodMs, PulseShape shape = PulseShape.Sine)
        => RustHost.PanelPulseAlpha(ms, min, periodMs, (byte)shape);
}
