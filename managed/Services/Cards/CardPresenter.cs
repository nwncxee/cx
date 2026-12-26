using System;
using System.Diagnostics;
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
    internal readonly CardTimers Timers = new();

    private static readonly PanelStyle Fallback = new();
    private readonly Tooltip _tip = new();
    private CardSet? _set, _found;
    private IntPtr _el;
    private int _row = -2, _imgLen, _imgHash, _gen = -1;
    private float _ex, _ey, _ew, _eh;
    private uint _subject;
    private bool _rebuild;
    /// <summary>When the pointer came to rest on the element, and whether its stand-in still has to ask for the real card.</summary>
    private long _restedAt;
    private bool _askDue;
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
                if (!sameTarget) _restedAt = Tooltip.Clock();
                _askDue = found is { Fetch: true };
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
        // Its own wait, not the card's: moving between neighbours skips that one, and a sweep over a grid must not ask for it all.
        if (_askDue && Tooltip.Clock() - _restedAt >= (long)(_tip.Delay * Stopwatch.Frequency))
        {
            _askDue = false;
            Span<byte> window = stackalloc byte[NuiHit.TokenCap];
            CardRegistry.Ask(in hit, NuiOverlayKeys<CardSet>.WindowOf(in hit, window));
        }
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
        if (set.Timers.Length > 0 && Timers.Read(set.Timers)) _rebuild = true;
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
                PanelSubject item = oid == 0 ? default : SubjectOf(oid);
                views[i] = PanelLayout.Build(set.Cards[i], scale, Face, new PanelSubject(item.Name, item.Stack, Timers.Expand), armed && set.Cards[i].St.WantsNative(playerNative));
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

    /// <summary>The longest key looked up: a window's id, the mark, an element's id, and a row after its <c>#</c>.</summary>
    private const int MaxLookupChars = 2 * NuiHit.TokenCap + 16;

    /// <summary><see cref="Lookup(in NuiHit, ReadOnlySpan{byte})"/> in the window the hit is on.</summary>
    internal static CardSet? Lookup(in NuiHit hit)
    {
        Span<byte> window = stackalloc byte[NuiHit.TokenCap];
        return Lookup(in hit, NuiOverlayKeys<CardSet>.WindowOf(in hit, window));
    }

    /// <summary>Matches in order: the keys scoped to <paramref name="window"/> (<c>window!token#row</c>, <c>window!token</c>, the longest
    /// <c>window!prefix*</c>), then <c>token#row</c>, <c>token</c>, the image the element drew (<c>@item:hex</c>, <c>@look:...</c>), and the
    /// longest <c>prefix*</c> of the token. A key declared with no cards ends the search and is returned as it is. A stand-in
    /// that fetches does not end it: a card the server sent for the element under any later key is shown in its place.</summary>
    internal static CardSet? Lookup(in NuiHit hit, ReadOnlySpan<byte> window)
    {
        Span<char> buf = stackalloc char[MaxLookupChars];
        ReadOnlySpan<byte> token = hit.Token();
        CardSet? standIn = null;
        if (token.Length > 0 && window.Length > 0)
        {
            int scope = Encoding.UTF8.GetChars(window, buf);
            buf[scope++] = CardRegistry.WindowMark;
            int n = scope + Encoding.UTF8.GetChars(token, buf[scope..]);
            CardSet? scoped = ByToken(buf, n, hit.Row) ?? CardRegistry.FindPrefix(buf[..n], scope);
            if (Settles(scoped, ref standIn)) return scoped;
        }
        if (token.Length > 0)
        {
            CardSet? byToken = ByToken(buf, Encoding.UTF8.GetChars(token, buf), hit.Row);
            if (Settles(byToken, ref standIn)) return byToken;
        }
        CardSet? byImage = ByImage(hit.Image(), buf);
        if (Settles(byImage, ref standIn)) return byImage;
        if (standIn != null || token.Length == 0) return standIn;
        return CardRegistry.FindPrefix(buf[..Encoding.UTF8.GetChars(token, buf)]);
    }

    /// <summary>True when <paramref name="found"/> is the card to show. A stand-in that fetches is kept in <paramref name="standIn"/> instead,
    /// and from then on only a fetched card settles it.</summary>
    private static bool Settles(CardSet? found, ref CardSet? standIn)
    {
        if (found == null) return false;
        if (standIn != null) return found.Fetched;
        if (!found.Fetch) return true;
        standIn = found;
        return false;
    }

    /// <summary>The cards of the id in the first <paramref name="n"/> characters of <paramref name="buf"/>, its row's own first.</summary>
    private static CardSet? ByToken(Span<char> buf, int n, int row)
    {
        if (row >= 0)
        {
            buf[n] = '#';
            if (row.TryFormat(buf[(n + 1)..], out int w) && CardRegistry.Find(buf[..(n + 1 + w)]) is { } byRow) return byRow;
        }
        return CardRegistry.Find(buf[..n]);
    }

    /// <summary>The cards of the image an element drew, looked up in <paramref name="buf"/>.</summary>
    private static CardSet? ByImage(ReadOnlySpan<byte> img, Span<char> buf)
    {
        if (img.Length == 0) return null;
        if (ImageNames.TryItem(img, out uint oid))
        {
            ImageNames.Item.AsSpan().CopyTo(buf);
            oid.TryFormat(buf[ImageNames.Item.Length..], out int w, "x");
            ReadOnlySpan<char> key = buf[..(ImageNames.Item.Length + w)];
            return CardRegistry.Find(key) ?? CardRegistry.FindPrefix(key);
        }
        return img.StartsWith("@look:"u8) ? CardRegistry.Find(buf[..Encoding.UTF8.GetChars(img, buf)]) : null;
    }
}
