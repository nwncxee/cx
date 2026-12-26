using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;
using CX.Services.Nui;
using CX.Ui;
using CX.Services.Panels;

namespace CX.Services.Cards;

/// <summary>
/// The cards one key holds, in the order they draw. <see cref="Views"/> is the render thread's cache of their layout: it
/// is rebuilt when the card is shown, and when the font atlas, the UI scale or the player's look changes under it.
/// </summary>
internal sealed class CardSet
{
    public readonly string Key;
    public readonly PanelDecl[] Cards;
    /// <summary>The line as sent, kept so a new <c>cardstyle</c> can lay it out again.</summary>
    public readonly string Raw;
    /// <summary>A stand-in (<c>"fetch":1</c>): the server is asked for the element's own card once the pointer rests on it.</summary>
    public readonly bool Fetch;
    /// <summary>The server sent it for an element it was asked about, or one a stand-in covers, so it is held in the pool that evicts.</summary>
    public readonly bool Fetched;
    /// <summary>The timers its text names, whose texts it is laid out with.</summary>
    public readonly string[] Timers;
    public PanelView[]? Views;
    public int ViewEpoch;
    public float ViewScale;
    /// <summary>The <see cref="Theme.Epoch"/> the cached layout baked its role colours at.</summary>
    public int ViewTheme;
    /// <summary>Whether the cached layout wears the game's GUI art.</summary>
    public bool ViewNative;

    public CardSet(string key, PanelDecl[] cards, string raw = "", bool fetch = false, bool fetched = false)
    {
        Key = key; Cards = cards; Raw = raw; Fetch = fetch; Fetched = fetched;
        Timers = CardTimers.IdsIn(raw);
    }
}

/// <summary>The limits on the keys a client holds.</summary>
internal static class CardLimits
{
    public const int MaxKeyBytes = PolicyIndex<CardSet>.MaxKeyBytes, MaxKeys = PolicyIndex<CardSet>.MaxKeys;
    /// <summary>The most distinct <c>@look:</c> images the held cards name at once; each is a throwaway item the engine makes.</summary>
    public const int MaxLooks = 64;
}

/// <summary>
/// The cards the server has declared this session, by key (<c>card.&lt;key&gt;</c> policy lines). A declaration parses when its
/// line arrives, and the index is replaced whole, so the render thread reads one reference and never a half-built one. A
/// refused declaration leaves its key with no card. Keys compare without regard to case, as every policy key does.
/// A card the server sent because the client asked for it (<see cref="Ask"/>), or under a stand-in, is held apart, in a pool of
/// <see cref="RustHost.CardFetchSlots"/> that evicts the one unused the longest, so it takes no key from the declared ones.
/// </summary>
internal static class CardRegistry
{
    /// <summary>The <see cref="ServerPolicy"/> prefix every card key carries.</summary>
    public const string Prefix = "card.";
    /// <summary>The policy key whose value is the style every card starts from.</summary>
    public const string StyleKey = "cardstyle";
    /// <summary>The <see cref="ServerPolicy.EventMinor"/> action that asks for an element's card.</summary>
    internal const string FetchAction = "cardfetch";

    private sealed class RegistryState
    {
        public volatile PanelStyle Style = new();
        public string StyleRaw = "";
        public ExtenderLog? Log;
        /// <summary>The fetched cards by pool slot, how many there are, and a count that bumps whenever one is set or dropped.</summary>
        public readonly CardSet?[] Fetched = new CardSet?[RustHost.CardFetchSlots];
        public int FetchedCount;
        public volatile int FetchGen;
    }

    private static RegistryState _s = new();
    private static readonly PolicyIndex<CardSet> Index = new();

    /// <summary>Bumps whenever a key is set, replaced or released; a reader that cached a lookup compares it.</summary>
    public static int Gen => Index.Gen + _s.FetchGen;
    public static int Count => Index.Count + _s.FetchedCount;

    /// <summary>Hooks the registry into <see cref="ServerPolicy"/> and keeps the log for refusals.</summary>
    public static void Init(ExtenderLog log)
    {
        _s.Log = log;
        ServerPolicy.Handle(Prefix, Set, Release, () => $"cards: {Count} key(s)");
        ServerPolicy.Handle(StyleKey, SetStyle, ReleaseStyle, () => $"card style: {(_s.StyleRaw.Length == 0 ? "default" : "set")}");
    }

    /// <summary>The <c>cardstyle</c> line: the style every card starts from. An empty value restores the defaults. Cards already held are laid out again against it. False when refused (the defaults then apply).</summary>
    public static bool SetStyle(string rest, string value)
    {
        if (rest.Length != 0) { PolicyRefusals.Add(RefusalKind.Style, StyleKey + rest, value, "the style line takes no key after it"); return false; }
        PanelStyle style = new();
        bool ok = value.Length == 0 || PanelParser.TryParseStyle(value, out style, out string why) || Refused(value, why);
        _s.Style = ok ? style : new PanelStyle();
        _s.StyleRaw = ok ? value : "";
        Restyle();
        return ok;
    }

    private static bool Refused(string value, string why)
    {
        PolicyRefusals.Add(RefusalKind.Style, StyleKey, value, why);
        _s.Log?.Info($"Cards: refused the card style: {why}; the defaults apply");
        return false;
    }

    private static void ReleaseStyle(string prefix)
    {
        if (StyleKey.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) SetStyle("", "");
    }

    /// <summary>Parses every held card line again against the current style. A fetched card that no longer fits is dropped, to be
    /// asked for again; a declared one is refused.</summary>
    private static void Restyle()
    {
        var sizes = new HashSet<float>();
        CardSet? Again(CardSet old)
        {
            if (!PanelParser.TryParse(old.Raw, out PanelDecl[] cards, out _, _s.Style)) return null;
            HashSet<float> used = SizesUsed(cards);
            if (!RustHost.CardsFacesWithinLimit(sizes.Union(used).Count(), PanelFonts.MaxFaces))
            {
                if (!old.Fetched) PolicyRefusals.Add(RefusalKind.Card, Prefix + old.Key, old.Raw, FacesWhy);
                return null;
            }
            sizes.UnionWith(used);
            return new CardSet(old.Key, cards, old.Raw, old.Fetch, old.Fetched);
        }
        Index.Rebuild(Again);
        for (int i = 0; i < _s.Fetched.Length; i++)
        {
            if (_s.Fetched[i] is not { } old) continue;
            if (Again(old) is { } again) File(i, again);
            else ReleaseFetched("", old.Key);
        }
        PanelFonts.TryHold(sizes);
    }

    /// <summary>One <c>card.&lt;key&gt;</c> line: <paramref name="key"/> is what follows the prefix. An empty value releases it. False when refused.</summary>
    public static bool Set(string key, string value)
    {
        key = key.Trim();
        if (!PolicyIndex<CardSet>.KeyOk(key))
        {
            PolicyRefusals.Add(RefusalKind.Card, Prefix + key, value, $"the key must be 1-{CardLimits.MaxKeyBytes} bytes");
            _s.Log?.Info($"Cards: refusing a key of {key.Length} characters (1-{CardLimits.MaxKeyBytes} bytes allowed)");
            return false;
        }
        if (value.Length == 0)
        {
            ReleaseFetched("", key);
            Drop(key);
            return true;
        }
        if (!PanelParser.TryParse(value, out PanelDecl[] cards, out string why, _s.Style))
        {
            Drop(key);
            PolicyRefusals.Add(RefusalKind.Card, Prefix + key, value, why);
            _s.Log?.Info($"Cards: refused '{key}': {why}; it keeps no card");
            return false;
        }
        byte fetch = RustHost.CardsFetch(value);
        if (fetch == RustHost.FetchBad)
        {
            Drop(key);
            PolicyRefusals.Add(RefusalKind.Card, Prefix + key, value, FetchWhy);
            _s.Log?.Info($"Cards: refused '{key}': {FetchWhy}; it keeps no card");
            return false;
        }
        bool answer = fetch == RustHost.FetchNo && Index.Find(key) == null && (RustHost.CardFetchAnswers(key) || StandInCovers(key));
        if (!answer && Index.IsFull(key))
        {
            PolicyRefusals.Add(RefusalKind.Card, Prefix + key, value, $"{CardLimits.MaxKeys} card keys are held already");
            _s.Log?.Info($"Cards: refused '{key}': {CardLimits.MaxKeys} keys held already");
            return false;
        }
        // Against the declared cards alone: a line they leave no room for is refused before a fetched card makes way for it.
        string? past = LooksPast(key, cards, Index.Values) ? LooksWhy
            : !RustHost.CardsFacesWithinLimit(SizesHeld(key, cards, Index.Values).Count, PanelFonts.MaxFaces) ? FacesWhy : null;
        if (past != null)
        {
            Drop(key);
            PolicyRefusals.Add(RefusalKind.Card, Prefix + key, value, past);
            _s.Log?.Info($"Cards: refused '{key}': {past}; it keeps no card");
            return false;
        }
        // A stand-in sent again asks again: what it was answered with goes.
        if (fetch == RustHost.FetchYes) ReleaseFetched("", key);
        while ((LooksPast(key, cards, Sets()) || !PanelFonts.TryHold(SizesHeld(key, cards, Sets()))) && EvictFetched(key)) { }
        if (answer && RustHost.CardFetchPut(key) is >= 0 and var slot) File(slot, new CardSet(key, cards, value, fetched: true));
        else Index.Put(key, new CardSet(key, cards, value, fetch == RustHost.FetchYes));
        return true;
    }

    private const string FetchWhy = "fetch is 0 or 1, on a single card object";

    /// <summary>True while a stand-in is held for the element <paramref name="key"/> is the own key of. Cold: it walks the index.</summary>
    private static bool StandInCovers(string key)
    {
        foreach (CardSet set in Index.Values)
            if (set.Fetch && RustHost.CardFetchCovers(set.Key, key)) return true;
        return false;
    }

    /// <summary>Asks the server for the card of the element under <paramref name="hit"/>, whose window's id is
    /// <paramref name="window"/>: <c>cardfetch;&lt;window id&gt;;&lt;element id&gt;;&lt;row or empty&gt;</c>, once until its card is evicted or
    /// released. An element with no id cannot be named, so it is never asked for.</summary>
    public static void Ask(in NuiHit hit, ReadOnlySpan<byte> window)
    {
        Span<byte> image = stackalloc byte[NuiHit.ImageCap];
        int n = 0;
        if (ImageNames.TryItem(hit.Image(), out uint oid)) n = Encoding.UTF8.GetBytes($"{ImageNames.Item}{oid:x}", image);
        else if (hit.Image().StartsWith("@look:"u8)) { hit.Image().CopyTo(image); n = hit.ImageLen; }
        if (!RustHost.CardFetchAsk(window, hit.Token(), hit.Row, image[..n])) return;
        string row = hit.Row < 0 ? "" : hit.Row.ToString(System.Globalization.CultureInfo.InvariantCulture);
        ServerPolicy.Emit(FetchAction, Encoding.UTF8.GetString(window), Encoding.UTF8.GetString(hit.Token()), row);
    }

    /// <summary>Files a fetched card, or null for one that is gone, under its pool slot.</summary>
    private static void File(int slot, CardSet? set)
    {
        var s = _s;
        if (s.Fetched[slot] != null) s.FetchedCount--;
        if (set != null) s.FetchedCount++;
        s.Fetched[slot] = set;
        s.FetchGen++;
    }

    /// <summary>Makes room by dropping the fetched card unused the longest, never the one under <paramref name="keep"/>. False when there is none.</summary>
    private static bool EvictFetched(string keep)
    {
        int slot = RustHost.CardFetchEvict(keep);
        if (slot < 0) return false;
        File(slot, null);
        return true;
    }

    /// <summary>The server released <paramref name="key"/> or sent a stand-in for it, or with a <paramref name="family"/> released
    /// all of its keys that start so: the elements it names may be asked for again, and the cards fetched for them go.</summary>
    private static void ReleaseFetched(string family, string key)
    {
        Span<byte> held = stackalloc byte[RustHost.CardFetchSlots];
        held.Fill(1);
        if (RustHost.CardFetchRelease(family, key, held) == 0) return;
        for (int i = 0; i < held.Length; i++)
            if (held[i] == 0) File(i, null);
    }

    private static readonly string LooksWhy = $"more than {CardLimits.MaxLooks} distinct @look: images across the cards held";
    private static readonly string FacesWhy = $"more than {PanelFonts.MaxFaces} distinct text sizes across the cards held";

    /// <summary>Stops holding <paramref name="key"/>, and the faces only its cards used.</summary>
    private static void Drop(string key)
    {
        Index.Put(key, null);
        int slot = RustHost.CardFetchDrop(key);
        if (slot >= 0) File(slot, null);
        PanelFonts.TryHold(SizesHeld(key, [], Sets()));
    }

    /// <summary>Every distinct text size of the cards <paramref name="held"/>, with <paramref name="cards"/> standing in for those under <paramref name="key"/>.</summary>
    private static HashSet<float> SizesHeld(string key, PanelDecl[] cards, IEnumerable<CardSet> held)
    {
        HashSet<float> sizes = SizesUsed(cards);
        foreach (CardSet set in held)
            if (!string.Equals(set.Key, key, StringComparison.OrdinalIgnoreCase)) sizes.UnionWith(SizesUsed(set.Cards));
        return sizes;
    }

    /// <summary>True when <paramref name="cards"/>, put under <paramref name="key"/> among <paramref name="held"/>, would take the distinct <c>@look:</c> images past <see cref="CardLimits.MaxLooks"/>.</summary>
    private static bool LooksPast(string key, PanelDecl[] cards, IEnumerable<CardSet> held)
    {
        var looks = new HashSet<string>();
        foreach (PanelDecl c in cards) CardLooks.Collect(c, looks);
        foreach (CardSet set in held)
            if (!string.Equals(set.Key, key, StringComparison.OrdinalIgnoreCase))
                foreach (PanelDecl c in set.Cards) CardLooks.Collect(c, looks);
        return !RustHost.CardsLooksWithinLimit(looks.Count);
    }

    /// <summary>Drops every key whose full policy key (<c>card.&lt;key&gt;</c>) starts with <paramref name="prefix"/>; an empty prefix drops all.</summary>
    public static void Release(string prefix)
    {
        Index.Release(Prefix, prefix);
        ReleaseFetched(Prefix, prefix);
        PanelFonts.TryHold(SizesHeld("", [], Sets()));
    }

    /// <summary>The cards held under <paramref name="key"/>, or null. Allocation-free.</summary>
    public static CardSet? Find(ReadOnlySpan<char> key)
    {
        if (Index.Find(key) is { } set) return set;
        if (_s.FetchedCount == 0) return null;
        int slot = RustHost.CardFetchFind(key);
        return slot >= 0 ? _s.Fetched[slot] : null;
    }

    /// <summary>The cards of the longest declared <c>prefix*</c> key that starts <paramref name="id"/>, or null. Allocation-free.</summary>
    public static CardSet? FindPrefix(ReadOnlySpan<char> id) => Index.FindPrefix(id);

    /// <summary>What parts a window's id from the element's in a key; no element id holds it.</summary>
    internal const char WindowMark = '!';

    /// <summary>The same for an id written <c>&lt;window id&gt;!&lt;id&gt;</c>, whose first <paramref name="scope"/> characters are the window's and
    /// the mark: only a prefix declared for that window answers, never an element prefix that its id happens to start with.</summary>
    public static CardSet? FindPrefix(ReadOnlySpan<char> id, int scope)
        => Index.FindPrefix(id) is { } set && set.Key.Length > scope ? set : null;

    /// <summary>Every card set held now, declared and fetched. Cold: it walks the index.</summary>
    internal static IEnumerable<CardSet> Sets()
    {
        foreach (CardSet set in Index.Values) yield return set;
        foreach (CardSet? set in _s.Fetched)
            if (set != null) yield return set;
    }

    /// <summary>Forgets everything and the log. For the self-check only.</summary>
    internal static void Reset() { ReleaseFetched(Prefix, ""); _s = new(); Index.Reset(); PanelFonts.Reset(); }

    /// <summary>Every distinct non-1 text size the cards use, so their faces are baked when the declaration arrives and never while one is drawn.</summary>
    internal static HashSet<float> SizesUsed(PanelDecl[] cards)
    {
        var seen = new HashSet<float>();
        void Walk(Block[] blocks)
        {
            foreach (Block b in blocks)
            {
                seen.Add(b.Size);
                foreach (Run r in b.Runs) if (r.Size > 0f) seen.Add(r.Size);
                foreach (Run r in b.Right) if (r.Size > 0f) seen.Add(r.Size);
                Walk(b.Kids);
            }
        }
        foreach (PanelDecl c in cards) Walk(c.Blocks);
        seen.Remove(1f);
        return seen;
    }
}
