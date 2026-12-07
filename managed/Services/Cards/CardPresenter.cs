using System;
using System.Text;
using CX.Framework;
using CX.Services.Nui;
using CX.Ui;
using CX.Services.Panels;

namespace CX.Services.Cards;

/// <summary>Where cards go: beside the element, never over it, and on screen.</summary>
internal static class CardPlacer
{
    /// <summary>
    /// Puts the cards side by side with their tops level, against the element (<paramref name="ex"/>, <paramref name="ey"/>, <paramref name="ew"/>,
    /// <paramref name="eh"/>) on the side <paramref name="place"/> names, or the opposite side when it has no room and the style flips.
    /// Shifts by the style's <c>dx</c>, <c>dy</c>, then clamps inside <paramref name="vw"/> by <paramref name="vh"/>; a tab counts above the top.
    /// </summary>
    public static void Place(PanelView[] views, float ex, float ey, float ew, float eh, float vw, float vh, float scale, PanelStyle place, Span<float> xs, Span<float> ys)
    {
        int n = views.Length;
        if (n <= 0) return;
        Span<RustCardSize> sizes = n <= PanelLimits.MaxPanels ? stackalloc RustCardSize[n] : new RustCardSize[n];
        for (int i = 0; i < n; i++) sizes[i] = new RustCardSize { W = views[i].W, H = views[i].H, TabH = views[i].TabH };
        var style = new RustCardPlaceStyle
        {
            CardGap = place.CardGap,
            Offset = place.Offset,
            Dx = place.Dx,
            Dy = place.Dy,
            Side = (byte)place.Side,
            Align = (byte)place.Align,
            Flip = place.Flip ? (byte)1 : (byte)0,
        };
        RustHost.CardsPlace(sizes, ex, ey, ew, eh, vw, vh, scale, style, xs, ys);
    }
}

/// <summary>
/// The hover card's state, with no drawing: which declared cards the pointer rests on, when they show and fade, and where
/// they sit. Looking a hit up costs nothing while the element, row and image stay the same, and a lookup allocates nothing.
/// The show and fade timing is <see cref="Tooltip"/>'s, so <c>ui.tipdelay</c> and the fades set it, and moving to a
/// neighbouring card skips the wait.
/// </summary>
internal sealed class CardPresenter
{
    /// <summary>Atlas, stretch and subject come through these so a self-check can supply its own.</summary>
    internal Func<float, (GlyphAtlas A, float K)> Face = PanelFonts.Resolve;
    internal Func<uint, PanelSubject> SubjectOf = static _ => default;

    private static readonly PanelStyle Fallback = new();
    private readonly Tooltip _tip = new();
    private CardSet? _set, _found;
    private IntPtr _el;
    private int _row = -2, _imgLen, _imgHash, _gen = -1;
    private float _ex, _ey, _ew, _eh;
    private uint _subject;
    private bool _rebuild;
    private readonly float[] _xs = new float[PanelLimits.MaxPanels], _ys = new float[PanelLimits.MaxPanels];

    public PanelView[]? Views => _set?.Views;
    public float X(int i) => _xs[i];
    public float Y(int i) => _ys[i];
    public float Alpha => _set == null ? 0f : _tip.Alpha;
    public bool Hovering => _tip.Hovering;
    public CardSet? Set => _set;

    /// <summary>The pointer is over <paramref name="hit"/> (<paramref name="has"/>), or over nothing declared. A hit that no key matches hides a shown card.</summary>
    public void Update(bool has, in NuiHit hit)
    {
        CardSet? found = null;
        if (has)
        {
            ReadOnlySpan<byte> image = hit.Image();
            int h = Hash(image);
            bool sameTarget = hit.Element == _el && hit.Row == _row && h == _imgHash && image.Length == _imgLen;
            if (sameTarget && CardRegistry.Gen == _gen) found = _found;
            else
            {
                found = Lookup(in hit);
                bool declaredEmpty = found is { Cards.Length: 0 };
                if (declaredEmpty) found = null;
                if (sameTarget && found != null && found != _set) _tip.Retarget(found);
                _el = hit.Element; _row = hit.Row; _imgHash = h; _imgLen = image.Length; _gen = CardRegistry.Gen; _found = found;
                _subject = ImageNames.TryItem(image, out uint drawn) ? drawn : 0u;
                _rebuild = found != null;
            }
        }
        else { _el = IntPtr.Zero; _row = -2; _found = null; _gen = -1; }
        if (found == null) { _tip.Leave(); return; }
        _set = found;
        _ex = hit.X; _ey = hit.Y; _ew = hit.W; _eh = hit.H;
        PanelStyle st = found.Cards.Length > 0 ? found.Cards[0].St : Fallback;
        _tip.DelayOverride = st.Delay; _tip.FadeInOverride = st.FadeIn; _tip.FadeOutOverride = st.FadeOut;
        _tip.Hover(found, "", hit.X, hit.Y, hit.Y + hit.H);
    }

    /// <summary>True while a card on screen asks for the game's GUI art, so the owner arms its skin only then.</summary>
    public bool WantsNative(bool playerNative)
    {
        if (_set == null) return false;
        foreach (PanelDecl c in _set.Cards) if (c.St.WantsNative(playerNative)) return true;
        return false;
    }

    /// <summary>A press or a closed window: hide at once, no fade.</summary>
    public void Cut() { _tip.Cut(); _found = null; _gen = -1; }

    /// <summary>
    /// Builds the layout when the card has just become visible, the font or scale moved, or the look changed, and places it.
    /// <paramref name="armed"/> is the owner's skin: native cards fall back to flat without it. False when nothing is visible.
    /// A frame that changes nothing allocates nothing.
    /// </summary>
    public bool Prepare(float vw, float vh, bool armed = false)
    {
        CardSet? set = _set;
        if (set == null || _tip.Alpha <= 0f) return false;
        float scale = Metrics.Scale;
        int epoch = TextRig.AtlasEpoch, theme = Theme.Epoch;
        bool playerNative = Theme.IsNative, native = armed && WantsNative(playerNative);
        if (RustHost.CardsNeedsViewRebuild(_tip.Tick(), _rebuild, set.Views != null, set.ViewEpoch, epoch, set.ViewScale == scale, set.ViewTheme, theme, set.ViewNative, native))
        {
            var views = new PanelView[set.Cards.Length];
            for (int i = 0; i < views.Length; i++)
            {
                string own = set.Cards[i].Item;
                uint oid = own.Length > 0 && uint.TryParse(own, System.Globalization.NumberStyles.AllowHexSpecifier, System.Globalization.CultureInfo.InvariantCulture, out uint d) ? d : _subject;
                views[i] = PanelLayout.Build(set.Cards[i], scale, Face, oid == 0 ? default : SubjectOf(oid), armed && set.Cards[i].St.WantsNative(playerNative));
            }
            _rebuild = false;
            set.Views = views;
            set.ViewEpoch = epoch;
            set.ViewScale = scale;
            set.ViewTheme = theme;
            set.ViewNative = native;
        }
        CardPlacer.Place(set.Views!, _ex, _ey, _ew, _eh, vw, vh, scale, set.Cards.Length > 0 ? set.Cards[0].St : Fallback, _xs, _ys);
        return true;
    }

    private static int Hash(ReadOnlySpan<byte> s) => RustHost.CardsHashBytes(s);

    /// <summary>Matches in order: <c>token#row</c>, <c>token</c>, the image the element drew (<c>@item:hex</c>, <c>@look:...</c>), then the longest declared <c>prefix*</c> of the token. A key declared with no cards ends the search and is returned as it is.</summary>
    internal static CardSet? Lookup(in NuiHit hit)
    {
        Span<char> buf = stackalloc char[CardLimits.MaxKeyBytes + 16];
        ReadOnlySpan<byte> token = hit.Token();
        if (token.Length > 0)
        {
            int n = Encoding.UTF8.GetChars(token, buf);
            if (hit.Row >= 0 && n < buf.Length - 12)
            {
                buf[n] = '#';
                hit.Row.TryFormat(buf[(n + 1)..], out int w);
                if (CardRegistry.Find(buf[..(n + 1 + w)]) is { } byRow) return byRow;
            }
            if (CardRegistry.Find(buf[..n]) is { } byToken) return byToken;
        }
        ReadOnlySpan<byte> img = hit.Image();
        if (img.Length > 0)
        {
            CardSet? byImage = null;
            if (ImageNames.TryItem(img, out uint oid))
            {
                ImageNames.Item.AsSpan().CopyTo(buf);
                oid.TryFormat(buf[ImageNames.Item.Length..], out int w, "x");
                ReadOnlySpan<char> key = buf[..(ImageNames.Item.Length + w)];
                byImage = CardRegistry.Find(key) ?? CardRegistry.FindPrefix(key);
            }
            else if (img.StartsWith("@look:"u8))
            {
                int n = Encoding.UTF8.GetChars(img, buf);
                byImage = CardRegistry.Find(buf[..n]);
            }
            if (byImage != null) return byImage;
        }
        if (token.Length > 0) return CardRegistry.FindPrefix(buf[..Encoding.UTF8.GetChars(token, buf)]);
        return null;
    }
}
