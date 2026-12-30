using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>Per-window persisted state: rect, render toggles, input side, send channel, look settings
/// (animation, outline, timestamps, background opacity and shape), and an ordered tab list. A null look field means "not
/// set": the window keeps its hardcoded default rather than a stale zero.</summary>
public sealed class WindowConfig
{
    public float X, Y, W, H;
    public uint Toggles = ChatToggle.Timestamp | ChatToggle.MessageBody | ChatToggle.Portrait;
    public bool InputOnTop;
    public int SendChannel;

    /// <summary>Per-window look settings. Null = the window's hardcoded default.</summary>
    public bool? AnimEnabled;
    public float? HoldSec, FadeSec, TauMs;
    public int? Outline;
    /// <summary>Per-window font: absent = follow the UI knobs.</summary>
    public int? FontPx;
    public string? Typeface;
    /// <summary>Per-window Default weight and Default style: absent = follow the UI rows.</summary>
    public int? Weight, Style;
    public int? TimeFormat, TimeSource;
    public int? Align;
    public int? BgMode;
    /// <summary>Per-window chrome scale multiplier (0.5..2.0); null = <see cref="ChatWindow.DefaultScale"/>.</summary>
    public float? Scale;
    /// <summary>Background opacity (0..1); null = <see cref="ChatWindow.DefaultBgOpacity"/>.</summary>
    public float? BgOpacity;
    /// <summary>Gradient direction (deg) and stops (0..1); null = the window defaults.</summary>
    public float? BgAngle, BgStart, BgEnd;
    public bool? AutoHideFrame;
    public bool? AutoHideHeader;
    public bool? Locked;
    public bool? TellsHere;
    /// <summary>The pointer goes through the window; never set on Main (window 0).</summary>
    public bool ClickThrough;
    /// <summary>The window draws above NUI; off unless the player switched it on.</summary>
    public bool AboveNui;
    /// <summary>User-selected anchor mode (<see cref="UiAnchorMode"/>); null = default (<see cref="UiAnchorMode.Auto"/>).</summary>
    public int? Anchor;
    /// <summary>Resolved concrete anchor point (<c>0..8</c>) and signed pixel offsets from its reference point.</summary>
    public byte? AnchorPoint;
    public float? AnchorX, AnchorY;

    /// <summary>The game's own look, and how Main's input line shows.</summary>
    public bool GameLook;
    public InputMode InputMode;
    /// <summary>The part of the game's chat the window stands in for, and the height in GUI px it was dragged to.</summary>
    internal ChatPane? Pane;
    public float PaneH;

    /// <summary>Persisted tabs: (label, channel mask as hex). Empty = use the hardcoded defaults.</summary>
    public readonly List<(string Label, uint Mask)> Tabs = new();

    /// <summary>Persisted per-channel text filters: the index into <see cref="Tabs"/>, the channel flag, how the text is read, whether the speaker's name is read too, the text.</summary>
    public readonly List<(int Tab, uint Bit, FilterKind Kind, bool WithName, string Pattern)> Filters = new();

    /// <summary>The window's persisted fields, tabs aside: the caller adds the tabs it keeps.</summary>
    public static WindowConfig Capture(ChatWindow win)
    {
        var wc = new WindowConfig
        {
            X = win.X,
            Y = win.OpenH > 0f ? win.Y + win.H - win.OpenH : win.Y,
            W = win.SavedW > 0f ? win.SavedW : win.W,
            H = win.SavedH > 0f ? win.SavedH : win.H,
        };
        wc.Toggles = win.Toggles; wc.InputOnTop = win.InputOnTop;
        wc.SendChannel = (int)win.SendChannel;
        wc.AnimEnabled = win.AnimEnabled; wc.HoldSec = win.HoldSec;
        wc.FadeSec = win.FadeSec; wc.TauMs = win.TauMs;
        wc.Outline = win.Outline;
        wc.FontPx = win.FontPx; wc.Typeface = win.Typeface; wc.Weight = win.Weight; wc.Style = win.Style;
        wc.Scale = win.Scale;
        wc.TimeFormat = (int)win.TimeFormat; wc.TimeSource = (int)win.TimeSource;
        wc.Align = (int)win.Align;
        wc.BgMode = (int)win.BgMode; wc.BgOpacity = win.BgOpacity; wc.BgAngle = win.BgAngle; wc.BgStart = win.BgStart; wc.BgEnd = win.BgEnd;
        wc.AutoHideHeader = win.AutoHideHeader; wc.AutoHideFrame = win.AutoHideFrame;
        wc.Locked = win.Locked;
        wc.TellsHere = win.TellsHere;
        wc.ClickThrough = win.ClickThrough;
        wc.AboveNui = win.AboveNui;
        wc.GameLook = win.GameLook; wc.InputMode = win.InputMode; wc.Pane = win.Pane; wc.PaneH = win.PaneH;
        wc.Anchor = (int)win.AnchorMode;
        if (win.ResolvedAnchor <= RustHost.UiAnchorBottomRight)
        {
            wc.AnchorPoint = win.ResolvedAnchor;
            wc.AnchorX = win.AnchorOffX;
            wc.AnchorY = win.AnchorOffY;
        }
        return wc;
    }

    /// <summary>Put the persisted look and behaviour back on <paramref name="win"/>; a null field leaves its default.</summary>
    public void ApplyTo(ChatWindow win)
    {
        win.Toggles = Toggles;
        win.InputOnTop = InputOnTop;
        if (SendChannel >= 0 && SendChannel <= 5) win.SendChannel = (Channel)SendChannel;
        if (AnimEnabled is bool ae) win.AnimEnabled = ae;
        if (HoldSec is float hs) win.HoldSec = hs;
        if (FadeSec is float fs) win.FadeSec = fs;
        if (TauMs is float tm) win.TauMs = tm;
        if (Outline is int ol) win.Outline = ol;
        if (FontPx is int fp && fp >= TextRig.MinFontPx && fp <= TextRig.MaxFontPx) win.FontPx = fp;
        if (Typeface is { Length: > 0 } tfn) win.Typeface = tfn;
        if (Weight is int fw && (fw == 0 || Array.IndexOf(TextStyle.Weights, fw) >= 0)) win.Weight = fw;
        if (Style is int fst && fst is >= FontRegistry.StyleAsUi and <= FontRegistry.StyleItalic) win.Style = fst;
        if (Scale is float sc && float.IsFinite(sc)) win.Scale = Math.Clamp(sc, ChatWindow.MinScale, ChatWindow.MaxScale);
        if (TimeFormat is int tf) win.TimeFormat = (TsFormat)tf;
        if (TimeSource is int ts) win.TimeSource = (TsSource)ts;
        if (Align is int al && al >= 0 && al <= 3) win.Align = (TextAlign)al;
        if (BgMode is int bgm && bgm >= 0 && bgm <= 3) win.BgMode = (BgMode)bgm;
        if (BgOpacity is float bgo && float.IsFinite(bgo)) win.BgOpacity = Math.Clamp(bgo, 0f, 1f);
        if (BgAngle is float ba) win.BgAngle = Math.Clamp(ba, 0f, 360f);
        if (BgStart is float bs) win.BgStart = Math.Clamp(bs, 0f, 1f);
        if (BgEnd is float be) win.BgEnd = Math.Clamp(be, 0f, 1f);
        if (AutoHideHeader is bool ahh) win.AutoHideHeader = ahh;
        if (AutoHideFrame is bool ahf) win.AutoHideFrame = ahf;
        if (Locked is bool lk) win.Locked = lk;
        if (TellsHere is bool th) win.TellsHere = th;
        win.ClickThrough = ClickThrough;
        win.AboveNui = AboveNui;
        win.GameLook = GameLook; win.InputMode = InputMode;
        win.Pane = GameLook ? Pane : null; win.PaneH = PaneH;
        if (Anchor is int am && am >= 0 && am <= (int)UiAnchorMode.BottomRight)
            win.AnchorMode = (UiAnchorMode)am;
        if (AnchorPoint is byte ap && ap <= RustHost.UiAnchorBottomRight)
        {
            win.ResolvedAnchor = ap;
            win.AnchorOffX = AnchorX is float ax && float.IsFinite(ax) ? ax : 0f;
            win.AnchorOffY = AnchorY is float ay && float.IsFinite(ay) ? ay : 0f;
        }
    }
}
