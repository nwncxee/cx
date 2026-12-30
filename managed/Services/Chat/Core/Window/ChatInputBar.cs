using CX.Framework;
using CX.Ui;

namespace CX.Services.Chat.Core;

/// <summary>The chat's input line as a bar of its own (<see cref="InputMode.Bar"/>): where the game has its own until the
/// player drags it by the handle at its right end or makes it narrower by that end's edge, then where
/// <see cref="ChatKnobs.InputPlacement"/> says.</summary>
internal sealed class ChatInputBar
{
    /// <summary>The narrowest the bar gets, in GUI px.</summary>
    private const float MinPx = 240f;

    private readonly WindowFrame _frame;
    private float _vw, _vh, _scale = 1f, _homeW;

    /// <summary>Where the bar is on this screen.</summary>
    public CxRect Rect;

    public ChatInputBar()
    {
        _frame = new WindowFrame(() => (Rect.X, Rect.Y, Rect.W, Rect.H), (x, y, w, h) => Rect = new CxRect(x, y, w, h))
        {
            ResizeEdges = RustHost.FrameEdgeRight,
            MinSize = () => (System.MathF.Min(MinPx * _scale, _vw), Rect.H),
            MaxSize = () => (_vw - Rect.X, Rect.H),
            Viewport = () => (_vw, _vh),
            SnapExclude = this,
            ShowsGrid = false,
            Cursor = FrameCursor.None,
            OnPlaced = Save,
        };
    }

    public bool Active => _frame.Active;
    public bool Placing => _frame.Placing;

    private static WindowPlacement Place => ChatKnobs.InputPlacement;

    /// <summary>The bar's place on this screen, the game's at the GUI scale, <paramref name="lift"/> pixels higher; true when it
    /// moved. Allocates nothing.</summary>
    public bool Sync(float vw, float vh, float scale, float lift = 0f)
        => Sync(vw, vh, scale, RustHost.ChatStockStrip(vw, vh - lift, scale));

    /// <summary>The bar's place on this screen: <paramref name="r"/> until the player moves it. True when it moved. Allocates
    /// nothing.</summary>
    public bool Sync(float vw, float vh, float scale, CxRect r)
    {
        _vw = vw; _vh = vh; _scale = scale; _homeW = r.W;
        if (_frame.Active || vw <= 0f || vh <= 0f) return false;
        if (Place.IsPlaced)
        {
            float w = Place.W!.V;
            if (w > 0f) r.W = System.Math.Clamp(w, System.MathF.Min(MinPx * scale, vw), vw);
            Place.ResolvePosition((int)vw, (int)vh, r.W, r.H, r.X, r.Y, out r.X, out r.Y);
        }
        if (r.X == Rect.X && r.Y == Rect.Y && r.W == Rect.W && r.H == Rect.H) return false;
        Rect = r;
        return true;
    }

    /// <summary>A press on the bar's handle or right edge.</summary>
    public bool Press(ChatStripZone zone, float mx, float my) => zone switch
    {
        ChatStripZone.Move => _frame.Grab(mx, my, 0),
        ChatStripZone.Width => _frame.Grab(mx, my, RustHost.FrameEdgeRight),
        _ => false,
    };

    public bool Motion(float mx, float my) => _frame.Motion(mx, my);
    public bool Release(float mx, float my) => _frame.Release(mx, my);

    /// <summary>The press ends with no release: the bar stays, and is saved, where the last motion left it.</summary>
    public bool Cancel()
    {
        bool placed = _frame.Placing, resized = _frame.Resizing, moved = _frame.Moved;
        bool had = _frame.Cancel();
        if (placed && moved) Save(resized);
        return had;
    }

    private void Save(bool resized)
    {
        if (resized) Place.SaveWidth(System.MathF.Abs(Rect.W - _homeW) < 0.5f ? 0f : Rect.W);
        Place.SavePosition(Rect.X, Rect.Y, Rect.W, Rect.H, (int)_vw, (int)_vh);
    }
}
