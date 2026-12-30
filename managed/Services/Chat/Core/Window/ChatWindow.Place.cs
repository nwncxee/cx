using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>How a main window's input line shows (saved by name, <see cref="WindowConfig"/>).</summary>
public enum InputMode
{
    /// <summary>Only while typing.</summary>
    Typing,
    /// <summary>Always, under the window.</summary>
    Attached,
    /// <summary>Always, as a bar of its own, by default where the game has its own.</summary>
    Bar,
}

/// <summary>Where a chat window stands while it is where the game has its chat (<see cref="Pane"/>), and the input line in its
/// three modes. The game's places are <c>cx_core::services::chat_place</c>'s.</summary>
public sealed partial class ChatWindow
{
    /// <summary>While set, the window sits where the game puts this part of its chat, at any scale and resolution
    /// (<see cref="Follow"/>). Moving or widening the window clears it.</summary>
    internal ChatPane? Pane;
    /// <summary>The height a <see cref="Pane"/> window was dragged to, in GUI px; 0 = the game's.</summary>
    public float PaneH;

    /// <summary>How the input line shows; only Main's is ever other than <see cref="Core.InputMode.Typing"/>.</summary>
    public InputMode InputMode;
    /// <summary>Where the input line of <see cref="Core.InputMode.Bar"/> is; the shell places it.</summary>
    internal CxRect BarRect;

    /// <summary>The game's GUI scale times the window's own.</summary>
    public float GameScale => Metrics.GameUiScale * ClampedScale;

    /// <summary>The input line can be dragged and made narrower.</summary>
    internal bool StripMovable => InputMode == InputMode.Bar && !ChatKnobs.InputLocked.V;

    /// <summary>The input line's rect. Only live while <see cref="FooterVisible"/>.</summary>
    internal CxRect Strip => InputMode == InputMode.Bar ? BarRect : new CxRect(X, StripTop, W, WinFooterH);

    internal CxStripHandles StripHandles => RustHost.ChatStripHandles(Strip, ChromeScale);

    /// <summary>Where the text of the input line ends: short of the handles, when it has them.</summary>
    internal float StripTextRight => (StripMovable ? StripHandles.Move.X : Strip.Right) - WinPad;

    /// <summary>The piece of the visible input line at a point.</summary>
    internal ChatStripZone StripZoneAt(float mx, float my)
    {
        if (!FooterVisible || ClickThrough) return ChatStripZone.None;
        CxRect r = Strip;
        if (!r.Has(mx, my)) return ChatStripZone.None;
        if (StripMovable && StripHandles is var h && mx >= h.Move.X) return mx >= h.Edge.X ? ChatStripZone.Width : ChatStripZone.Move;
        return mx < r.X + WinDropdownW ? ChatStripZone.Button : ChatStripZone.Field;
    }

    /// <summary>The piece of the input line under the pointer, as the motion path last saw it.</summary>
    internal ChatStripZone StripHover;

    /// <summary>Records what of the input line the pointer is on; true when that changed. NaN = the pointer is elsewhere.</summary>
    internal bool TrackStrip(float mx, float my)
    {
        ChatStripZone zone = StripZoneAt(mx, my);
        if (zone == StripHover) return false;
        StripHover = zone;
        return true;
    }

    private int SelectableRows
    {
        get { int n = 0; foreach (Channel ch in SendChannels) if (CanSelect(ch)) n++; return n; }
    }

    /// <summary>The channel list hangs down from the input line instead of standing on it: under a line on top, or where the
    /// screen ends over a line of its own.</summary>
    private bool ListDown => InputMode == InputMode.Bar ? Strip.Y < WinFooterH * SelectableRows : InputOnTop;

    /// <summary>The channel picked in the list stays after a line is sent, as in the game: on an input line that always
    /// shows. A slash command is for one line there too.</summary>
    internal bool PickStays => InputMode != InputMode.Typing;
    internal bool Stays(Channel ch) => ChatKnobs.IsSticky(ch) || (PickStays && ch == Active.StickyChannel);

    /// <summary>How much higher than the game's a chat in its place stands for this window's input line: CX's is taller, and
    /// inside the window when it is no bar.</summary>
    internal float StripRise(float vpW, float vpH)
        => (InputMode == InputMode.Bar ? WinFooterH : 0f) - RustHost.ChatStockStrip(vpW, vpH, GameScale).H;

    /// <summary>Where this window's <see cref="Core.InputMode.Bar"/> is until the player moves it, <paramref name="lift"/> pixels
    /// up: where the game has its own, as wide as the game's chat windows.</summary>
    internal CxRect BarHome(float vpW, float vpH, float lift)
    {
        CxRect r = RustHost.ChatStockStrip(vpW, vpH - lift, GameScale);
        return new CxRect(r.X, r.Bottom - WinFooterH, System.MathF.Min(RustHost.ChatStockWindow(vpW, vpH, GameScale).W, r.W), WinFooterH);
    }

    /// <summary>Puts a <see cref="Pane"/> window where the game has it on this screen, its height the one it was dragged to or
    /// <paramref name="gameH"/> GUI px (0 = the default), and <paramref name="lift"/> pixels higher. True when the rect
    /// changed. Allocates nothing.</summary>
    internal bool Follow(float vpW, float vpH, float gameH, float lift = 0f)
    {
        if (Pane is not ChatPane pane || Dragging) return false;
        CxRect r = RustHost.ChatStockWindow(vpW, vpH - lift, GameScale, pane, PaneH > 0f ? PaneH : gameH);
        if (r.H < WinMinH)   // CX's frame needs more than the game's four lines
        {
            float bottom = r.Bottom;
            r.H = System.MathF.Min(WinMinH, bottom);
            r.Y = bottom - r.H;
        }
        SavedW = r.W; SavedH = r.H;
        if (r.X == X && r.Y == Y && r.W == W && r.H == H) return false;
        X = r.X; Y = r.Y; W = r.W; H = r.H;
        Dirty = true;
        return true;
    }

    /// <summary>A drag moved or resized the window: it leaves the game's place, unless only the bar on top was dragged, which is
    /// a height.</summary>
    private void Dragged(bool resized)
    {
        if (Pane == null) return;
        if (resized && _frame.GrabEdges == RustHost.FrameEdgeTop) PaneH = H / GameScale;
        else Pane = null;
    }
}
