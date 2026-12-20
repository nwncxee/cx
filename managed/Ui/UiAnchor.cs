using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>User-selectable screen anchor mode for a window (<c>0</c> = auto-detect from position,
/// <c>1..9</c> = explicit 9-point corner, edge, or centre).</summary>
public enum UiAnchorMode : byte
{
    Auto = RustHost.UiAnchorModeAuto,
    TopLeft = RustHost.UiAnchorModeTopLeft,
    TopCenter = RustHost.UiAnchorModeTopCenter,
    TopRight = RustHost.UiAnchorModeTopRight,
    MiddleLeft = RustHost.UiAnchorModeMiddleLeft,
    Center = RustHost.UiAnchorModeCenter,
    MiddleRight = RustHost.UiAnchorModeMiddleRight,
    BottomLeft = RustHost.UiAnchorModeBottomLeft,
    BottomCenter = RustHost.UiAnchorModeBottomCenter,
    BottomRight = RustHost.UiAnchorModeBottomRight,
}

/// <summary>Shared keys, labels, help text, and parsing helpers for 9-point screen anchors backed by
/// <c>cx_core::ui::anchor</c>.</summary>
public static class UiAnchor
{
    public const string ModeAuto = "auto";

    public static readonly string[] ModeKeys =
        { "auto", "tl", "tc", "tr", "ml", "c", "mr", "bl", "bc", "br" };

    public static readonly string[] ModeLabels =
    {
        "Auto",
        "Top-left", "Top-centre", "Top-right",
        "Middle-left", "Centre", "Middle-right",
        "Bottom-left", "Bottom-centre", "Bottom-right",
    };

    private static readonly string[] PointKeys =
        { "tl", "tc", "tr", "ml", "c", "mr", "bl", "bc", "br" };

    public const string AnchorHelp =
        "Screen point this window stays relative to when the game window resizes. Auto picks the nearest corner, edge, or centre whenever you move or resize it.";

    public static string ModeToKey(UiAnchorMode mode)
        => (uint)mode < (uint)ModeKeys.Length ? ModeKeys[(int)mode] : ModeAuto;

    public static string PointToKey(byte point)
        => point < PointKeys.Length ? PointKeys[point] : "";

    public static bool TryParsePoint(string? text, out byte point)
    {
        point = RustHost.UiAnchorNone;
        if (string.IsNullOrWhiteSpace(text)) return false;
        string s = text.Trim();
        if (s.Equals("tl", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top-left", StringComparison.OrdinalIgnoreCase)
            || s.Equals("topleft", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top_left", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorTopLeft; return true; }
        if (s.Equals("tc", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top-center", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top-centre", StringComparison.OrdinalIgnoreCase)
            || s.Equals("topcenter", StringComparison.OrdinalIgnoreCase)
            || s.Equals("topcentre", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top_center", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top_centre", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorTopCenter; return true; }
        if (s.Equals("tr", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top-right", StringComparison.OrdinalIgnoreCase)
            || s.Equals("topright", StringComparison.OrdinalIgnoreCase)
            || s.Equals("top_right", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorTopRight; return true; }
        if (s.Equals("ml", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middle-left", StringComparison.OrdinalIgnoreCase)
            || s.Equals("mid-left", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middleleft", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middle_left", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorMiddleLeft; return true; }
        if (s.Equals("c", StringComparison.OrdinalIgnoreCase)
            || s.Equals("center", StringComparison.OrdinalIgnoreCase)
            || s.Equals("centre", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middle", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorCenter; return true; }
        if (s.Equals("mr", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middle-right", StringComparison.OrdinalIgnoreCase)
            || s.Equals("mid-right", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middleright", StringComparison.OrdinalIgnoreCase)
            || s.Equals("middle_right", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorMiddleRight; return true; }
        if (s.Equals("bl", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom-left", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottomleft", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom_left", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorBottomLeft; return true; }
        if (s.Equals("bc", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom-center", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom-centre", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottomcenter", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottomcentre", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom_center", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom_centre", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorBottomCenter; return true; }
        if (s.Equals("br", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom-right", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottomright", StringComparison.OrdinalIgnoreCase)
            || s.Equals("bottom_right", StringComparison.OrdinalIgnoreCase))
        { point = RustHost.UiAnchorBottomRight; return true; }
        return false;
    }

    public static bool TryParseMode(string? text, out UiAnchorMode mode)
    {
        mode = UiAnchorMode.Auto;
        if (string.IsNullOrWhiteSpace(text)) return false;
        string s = text.Trim();
        if (s.Equals(ModeAuto, StringComparison.OrdinalIgnoreCase))
        { mode = UiAnchorMode.Auto; return true; }
        if (TryParsePoint(s, out byte pt))
        { mode = (UiAnchorMode)(pt + 1); return true; }
        return false;
    }
}
