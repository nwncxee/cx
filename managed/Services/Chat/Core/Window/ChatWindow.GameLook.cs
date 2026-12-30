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

/// <summary>The game's own look on a chat window (<see cref="GameLook"/>): the bar on top that stretches and folds it, the
/// header that shows over the bar only while the pointer is there, the always visible scrollbar, and the input line in its
/// three modes. Geometry and hit tests are <c>cx_core::services::chat_look</c>'s.</summary>
public sealed partial class ChatWindow
{
    /// <summary>The background opacity of the game's chat; the game's own art draws at it.</summary>
    public const float GameBgOpacity = 0.4f;

    private bool _gameLook;
    /// <summary>The window looks and works as the game's own chat.</summary>
    public bool GameLook
    {
        get => _gameLook;
        set
        {
            _gameLook = value;
            _frame.GripCorners = value ? RustHost.FrameGripTopRight : RustHost.FrameGripBottomRight;
            _frame.ThresholdResizes = value;
            WrapCache = null;
        }
    }

    /// <summary>While set, the window sits where the game puts this part of its chat, at any scale and resolution
    /// (<see cref="Follow"/>). Moving or widening the window clears it.</summary>
    internal ChatPane? Pane;
    /// <summary>The height a <see cref="Pane"/> window was dragged to, in GUI px; 0 = the game's.</summary>
    public float PaneH;
    /// <summary>The height a window folded down to its bar opens to again; 0 while it is open.</summary>
    public float OpenH;

    /// <summary>How the input line shows; only Main's is ever other than <see cref="Core.InputMode.Typing"/>.</summary>
    public InputMode InputMode;
    /// <summary>Where the input line of <see cref="Core.InputMode.Bar"/> is; the shell places it.</summary>
    internal CxRect BarRect;

    /// <summary>The game's GUI scale times the window's own.</summary>
    public float GameScale => Metrics.GameUiScale * ClampedScale;

    private CxChatSizes _sizes;
    private float _sizesAt, _sizesText;
    /// <summary>The game look's lengths at <see cref="GameScale"/>.</summary>
    internal CxChatSizes Sizes
    {
        get
        {
            float s = GameScale, text = FontRegistry.StockChatPx;
            if (s == _sizesAt && text == _sizesText) return _sizes;
            CxChatSizes z = RustHost.ChatSizes(s, text);
            _sizes = z; _sizesAt = s; _sizesText = text;
            return z;
        }
    }

    /// <summary>The input line draws and measures as the game's.</summary>
    internal bool StripIsGame => GameLook;
    /// <summary>What the input line's handles are measured in.</summary>
    internal float StripScale => StripIsGame ? GameScale : ChromeScale;
    internal float StripH => StripIsGame ? Sizes.Strip : WinFooterH;
    /// <summary>The input line can be dragged and made narrower.</summary>
    internal bool StripMovable => InputMode == InputMode.Bar && !Locked;

    private float _screenH;
    /// <summary>The input line is inside the window's rect: always in CX's look; in the game's it hangs under the window
    /// unless the screen ends there.</summary>
    internal bool StripInside => InputMode != InputMode.Bar && (!GameLook || (_screenH > 0f && Y + H + StripH > _screenH + 0.5f));

    /// <summary>The input line's rect. Only live while <see cref="FooterVisible"/>.</summary>
    internal CxRect Strip => InputMode == InputMode.Bar ? BarRect : new CxRect(X, StripTop, W, StripH);

    internal CxStripParts StripParts => RustHost.ChatStripParts(Strip, StripScale, FontRegistry.StockChatPx, StripMovable);

    /// <summary>Where the text of CX's input line ends: short of the handles, when it has them.</summary>
    internal float StripTextRight => (StripMovable ? StripParts.Handle.X : Strip.Right) - WinPad;

    /// <summary>The piece of the visible input line at a point.</summary>
    internal ChatStripZone StripZoneAt(float mx, float my)
    {
        if (!FooterVisible || ClickThrough) return ChatStripZone.None;
        CxRect r = Strip;
        if (StripIsGame) return RustHost.ChatStripZoneAt(r, GameScale, StripMovable, mx, my);
        if (!r.Has(mx, my)) return ChatStripZone.None;
        if (StripMovable && StripParts is var p && mx >= p.Handle.X) return mx >= p.Edge.X ? ChatStripZone.Width : ChatStripZone.Move;
        return mx < r.X + WinDropdownW ? ChatStripZone.Button : ChatStripZone.Field;
    }

    /// <summary>The piece of the input line, and the listed channel, under the pointer, as the motion path last saw them.</summary>
    internal ChatStripZone StripHover;
    internal Channel? ListHover;

    /// <summary>Records what of the input line the pointer is on; true when that changed. NaN = the pointer is elsewhere.</summary>
    internal bool TrackStrip(float mx, float my)
    {
        ChatStripZone zone = StripZoneAt(mx, my);
        int item = FooterVisible && ChannelListOpen ? ChannelItemAt(mx, my) : -1;
        Channel? ch = item >= 0 ? SendChannels[item] : null;
        if (zone == StripHover && ch == ListHover) return false;
        StripHover = zone; ListHover = ch;
        return true;
    }

    /// <summary>The order of the game's channel list, top down.</summary>
    private static readonly Channel[] _gameOrder =
        { Channel.Shout, Channel.Whisper, Channel.Talk, Channel.Tell, Channel.Party, Channel.DM };
    /// <summary>The channels in the order the list stacks them.</summary>
    internal Channel[] ListOrder => StripIsGame ? _gameOrder : SendChannels;

    private int SelectableRows
    {
        get { int n = 0; foreach (Channel ch in SendChannels) if (CanSelect(ch)) n++; return n; }
    }

    /// <summary>The game's channel list: up from the input line, or down where the screen ends above it.</summary>
    internal CxRect GameList => RustHost.ChatList(Strip, GameScale, SelectableRows);

    /// <summary>The channel picked in the list stays after a line is sent, as in the game: on an input line that always
    /// shows. A slash command is for one line there too.</summary>
    internal bool PickStays => InputMode != InputMode.Typing;

    /// <summary>The channel list of CX's look hangs down from the input line instead of standing on it: under a line on top,
    /// or where the screen ends over a line of its own.</summary>
    private bool ListDown => InputMode == InputMode.Bar ? Strip.Y < WinFooterH * SelectableRows : InputOnTop;

    /// <summary>How much higher than the game's a chat in its place stands for this window's input line: CX's is taller, and
    /// inside the window when it is no bar.</summary>
    internal float StripRise(float vpW, float vpH)
        => GameLook ? 0f : (InputMode == InputMode.Bar ? StripH : 0f) - RustHost.ChatStockStrip(vpW, vpH, GameScale).H;

    /// <summary>Where this window's <see cref="Core.InputMode.Bar"/> is until the player moves it, <paramref name="lift"/> pixels
    /// up: where the game has its own, in CX's look only as wide as the game's chat.</summary>
    internal CxRect BarHome(float vpW, float vpH, float lift)
    {
        CxRect r = RustHost.ChatStockStrip(vpW, vpH - lift, GameScale);
        if (GameLook) return r;
        return new CxRect(r.X, r.Bottom - StripH, System.MathF.Min(RustHost.ChatStockWindow(vpW, vpH, GameScale).W, r.W), StripH);
    }
    internal bool Stays(Channel ch) => ChatKnobs.IsSticky(ch) || (PickStays && ch == Active.StickyChannel);

    /// <summary>The input line is where the game has its own, over the quickbar.</summary>
    internal bool StripOverQuickbar => InputMode == InputMode.Bar && !Lifted && !ChatKnobs.InputPlacement.IsPlaced;
    /// <summary>The input line is over CX's quickbar, which is taller than the game's and hides none of it.</summary>
    internal bool Lifted;

    // ---- the header over the bar ----

    /// <summary>The header shows since the pointer reached the bar.</summary>
    private bool _headOpen;
    internal bool HeadOpen => _headOpen;

    /// <summary>Top of the header: over the bar, or under it where the screen ends.</summary>
    internal float HeadTop => RustHost.ChatHeaderTop(Y, WinTabBarH, Sizes.Bar);

    private bool OverHead(float mx, float my)
        => GameLook && (_headOpen || HeaderShown) && mx >= X && mx <= X + W && my >= HeadTop && my <= HeadTop + WinTabBarH;

    private bool OverBar(float mx, float my) => GameLook && Contains(mx, my) && my < Y + Sizes.Bar;

    private bool TrackHead(float mx, float my)
    {
        bool was = _headOpen;
        _headOpen = GameLook && !ClickThrough && RustHost.ChatHeaderShows(was, OverBar(mx, my), OverHead(mx, my), _frame.Placing || _grab != Grab.None);
        return was != _headOpen;
    }

    // ---- folding and following ----

    private bool _barPress;

    /// <summary>A click on the bar: down to the bar alone, or back to the height before.</summary>
    internal void ToggleFold()
    {
        bool folded = OpenH > 0f;
        CxFold f = RustHost.ChatFold(new CxFold { Y = Y, H = H, OpenH = OpenH }, Sizes.Folded, Sizes.Window);
        if (!folded && f.OpenH <= 0f) { PaneH = 0f; SavedH = f.H; }   // was dragged shut: opens to the game's height
        Y = f.Y; H = f.H; OpenH = f.OpenH;
        Dirty = true;
    }

    /// <summary>Puts a <see cref="Pane"/> window where the game has it on this screen, its height the one it was dragged to or
    /// <paramref name="gameH"/> GUI px (0 = the default), and <paramref name="lift"/> pixels higher. True when the rect
    /// changed. Allocates nothing.</summary>
    internal bool Follow(float vpW, float vpH, float gameH, float lift = 0f)
    {
        _screenH = vpH;
        if (Pane is not ChatPane pane || Dragging) return false;
        CxRect r = RustHost.ChatStockWindow(vpW, vpH - lift, GameScale, pane, PaneH > 0f ? PaneH : gameH);
        if (!GameLook && r.H < WinMinH)   // CX's frame needs more than the game's four lines
        {
            float bottom = r.Bottom;
            r.H = System.MathF.Min(WinMinH, bottom);
            r.Y = bottom - r.H;
        }
        SavedW = r.W; SavedH = r.H;
        Fold(ref r.Y, ref r.H);
        if (r.X == X && r.Y == Y && r.W == W && r.H == H) return false;
        X = r.X; Y = r.Y; W = r.W; H = r.H;
        Dirty = true;
        return true;
    }

    /// <summary>A folded window's open extent down to its bar, the bottom still.</summary>
    private void Fold(ref float y, ref float h)
    {
        if (OpenH <= 0f) return;
        OpenH = h;
        y += h - Sizes.Folded;
        h = Sizes.Folded;
    }

    /// <summary>A drag moved or resized the window: it leaves the game's place, unless only the bar was dragged, which is a
    /// height.</summary>
    private void Dragged(bool resized)
    {
        if (!resized) { Pane = null; return; }
        OpenH = 0f;
        if (Pane == null) return;
        if (_frame.GrabEdges == RustHost.FrameEdgeTop) PaneH = H / GameScale;
        else Pane = null;
    }

    /// <summary>Turns the game's look on or off, the bottom edge still where the CX look needs more height.</summary>
    internal void SetGameLook(bool on)
    {
        if (on == GameLook) return;
        if (!on)
        {
            float bottom = Y + H;
            if (OpenH > 0f) H = OpenH;
            OpenH = 0f;
            GameLook = false;
            H = System.Math.Max(H, WinMinH);
            Y = System.Math.Max(0f, bottom - H);
        }
        else GameLook = true;
        Dirty = true;
    }

    // ---- the scrollbar ----

    private bool _thumbDrag;
    private float _thumbGrab;
    /// <summary>What an arrow press or a wheel notch scrolls: one line of the text as last laid out.</summary>
    internal float LineStep = 16f;

    /// <summary>What the window's art and scrollbar are laid out from, as the last build measured it.</summary>
    internal CxWindowArt Art => new()
    {
        Rect = new CxRect(X, Y, W, H), Scale = GameScale, StripH = FooterVisible && StripInside ? StripH : 0f,
        View = ViewH, Total = ContentH, Top = System.Math.Max(0f, MaxScroll - Active.ScrollPx),
    };

    private bool GameBarDown(float mx, float my)
    {
        CxRect c = RustHost.ChatScrollbar(Art, out float top, out float h);
        if (!c.Has(mx, my)) return false;
        if (my < c.Y + c.W) { ScrollByPx(LineStep); UiSound.PlayButton(); }
        else if (my >= c.Bottom - c.W) { ScrollByPx(-LineStep); UiSound.PlayButton(); }
        else if (my >= top && my < top + h) { _thumbDrag = true; _thumbGrab = my - top; }
        else ScrollByPx(my < top ? ViewH : -ViewH);
        return true;
    }

    private void DragThumb(float my)
    {
        CxRect c = RustHost.ChatScrollbar(Art, out _, out float h);
        float travel = c.H - 2f * c.W - h;
        if (travel <= 0f) return;
        float at = System.Math.Clamp((my - _thumbGrab - c.Y - c.W) / travel, 0f, 1f);
        Active.ScrollPx = (1f - at) * MaxScroll;
    }
}
