using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>
/// The session's chat backlog: a fixed ring of <see cref="ChatLine"/>s that overwrites its oldest, beside a list of
/// every tell, which is never overwritten. Tab views walk both newest-first in arrival order, skipping non-matching
/// lines, until the caller's buffer fills -- no per-tab buffers, no allocation in the walk.
/// </summary>
public sealed class ChatStore
{
    /// <summary>Backlog depth for every line but a tell; tells are kept on top of it until <see cref="Clear"/>.</summary>
    public const int Capacity = 2048;

    /// <summary>Room for tells before the list first doubles.</summary>
    private const int FirstTellRoom = 64;
    /// <summary>Session cap on retained tells so a tell flood cannot exhaust memory.</summary>
    public const int MaxTells = 4096;

    /// <summary>A kept tell, and how many lines the ring had taken when it arrived, which orders it among them.</summary>
    private readonly record struct Kept(ChatLine Line, long Mark);

    private readonly ChatLine[] _ring = new ChatLine[Capacity];
    private RustStoreRingState _state;
    private Kept[] _tells = new Kept[FirstTellRoom];
    private volatile int _version;
    private readonly List<Action<ChatLine>> _observers = new();

    /// <summary>Monotonic content version, bumped on every <see cref="Append"/> and <see cref="Clear"/>.
    /// The layout cache keys on this to detect stale wrap results.</summary>
    public int Version => _version;

    /// <summary>Register an ingest observer, invoked (in add order) for every <see cref="Append"/>.</summary>
    public void AddObserver(Action<ChatLine> observer) => _observers.Add(observer);

    /// <summary>Store <paramref name="line"/> (a tell for the session, anything else overwriting the oldest when
    /// full), then notify observers.</summary>
    public void Append(ChatLine line)
    {
        if ((line.Channel & InboundChannel.Tell) != 0) KeepTell(line);
        else
        {
            int slot = (int)_state.Next;
            _ring[slot] = line;
            _ = RustHost.ChatStoreAdvanceRing(ref _state);
        }
        _version = _state.Version;
        for (int i = 0; i < _observers.Count; i++) _observers[i](line);
    }

    /// <summary>Append a tell to the session's list, growing up to <see cref="MaxTells"/> and dropping the oldest
    /// once full; the array reference is published after writing so concurrent <see cref="View(uint,uint?,ChatLine[],int,string?)"/>
    /// never reads an uninitialized slot.</summary>
    private void KeepTell(ChatLine line)
    {
        int slot = (int)_state.TellCount;
        Kept[] tells = _tells;
        if (slot >= MaxTells)
        {
            var shifted = new Kept[MaxTells];
            Array.Copy(tells, 1, shifted, 0, MaxTells - 1);
            shifted[MaxTells - 1] = new Kept(line, _state.Written);
            _tells = shifted;
            _state.Version++;
            return;
        }
        if (slot == tells.Length) Array.Resize(ref tells, Math.Min(tells.Length * 2, MaxTells));
        tells[slot] = new Kept(line, _state.Written);
        _tells = tells;
        _ = RustHost.ChatStoreAddTell(ref _state);
    }

    /// <summary>Number of lines currently retained, tells included.</summary>
    public int Count => (int)_state.Size + (int)_state.TellCount;

    /// <summary>Drop all retained lines (a session boundary). Zero-alloc; drops the ChatLine refs so
    /// the GC can reclaim the prior session's lines.</summary>
    public void Clear()
    {
        Array.Clear(_ring, 0, _ring.Length);
        RustHost.ChatStoreClear(ref _state);
        Array.Clear(_tells, 0, _tells.Length);  // only lets the GC take the last session's tells
        _version = _state.Version;
    }

    /// <summary>Whether <paramref name="line"/> passes a tab's channel, player-id, and pinned-name filter.
    /// Delegates the boolean predicate to Rust (<c>cx_core::services::chat::line_matches_filter</c>).</summary>
    internal static bool MatchesLine(uint channelMask, uint? playerId, string? tellPinName, ChatLine line)
        => MatchesLine(channelMask, playerId.HasValue, playerId ?? 0u, !string.IsNullOrEmpty(tellPinName), tellPinName, line);

    private static bool MatchesLine(uint channelMask, bool hasPid, uint filterPid, bool hasPin, string? tellPinName, ChatLine line)
    {
        bool hasRecip = !string.IsNullOrEmpty(line.TellRecipient);
        bool hasSender = !string.IsNullOrEmpty(line.SenderName);
        bool recipMatch = hasPin && hasRecip && line.TellRecipient == tellPinName;
        bool senderMatch = hasPin && hasSender && line.SenderName == tellPinName;
        return RustHost.ChatStoreLineMatches(channelMask, line.Channel, hasPid, filterPid, line.PlayerId, hasPin, hasRecip, recipMatch, hasSender, senderMatch);
    }

    /// <summary>
    /// Fill <paramref name="dest"/> newest-first with lines matching the tab predicate, up to
    /// <c>dest.Length</c>; returns the count written. A line matches when its channel bit is set in
    /// <paramref name="channelMask"/> and (when <paramref name="playerId"/> or <paramref name="tellPinName"/>
    /// is given) matches that player, and it passes <paramref name="filters"/> when those are given.
    /// Zero-alloc: the only "slice" is the caller-owned <paramref name="dest"/>.
    /// </summary>
    public int View(uint channelMask, uint? playerId, ChatLine[] dest, string? tellPinName = null, TabFilters? filters = null)
        => View(channelMask, playerId, dest, 0, tellPinName, filters);

    /// <summary>
    /// As <see cref="View(uint,uint?,ChatLine[],string?)"/>, but first skips the <paramref name="skip"/> newest
    /// matching lines. A set <paramref name="tellPinName"/> filters to the player's tells to that name and that
    /// sender's lines (<see cref="ChatLine.TellRecipient"/>, <see cref="ChatLine.SenderName"/>), including when
    /// <paramref name="playerId"/> is null (unresolved or cleared across sessions). A set <paramref name="filters"/>
    /// also drops the lines its per-channel text filters do not pass.
    /// </summary>
    public int View(uint channelMask, uint? playerId, ChatLine[] dest, int skip, string? tellPinName = null, TabFilters? filters = null)
    {
        int n = 0, skipped = 0;
        bool hasPin = tellPinName != null && tellPinName.Length > 0;
        Kept[] tells = _tells;
        RustStoreRingState snap = _state;
        int t = Math.Min((int)snap.TellCount, tells.Length) - 1;  // a list grown after the read above is longer still
        int seen = 0;
        int next = (int)snap.Next;
        int size = (int)snap.Size;
        long written = snap.Written;
        bool hasPid = playerId.HasValue;
        uint filterPid = playerId ?? 0u;
        while (n < dest.Length)
        {
            long mark = t >= 0 ? tells[t].Mark : 0L;
            int src = RustHost.ChatStoreChooseSource(t, mark, seen, size, written);
            ChatLine line;
            if (src == 1) line = tells[t--].Line;
            else if (src == 2) { line = _ring[RustHost.ChatStoreRingSlotBack(next, seen)]; seen++; }
            else break;
            if (line is null) continue;  // only a Clear racing ingest leaves a counted slot empty

            if (!MatchesLine(channelMask, hasPid, filterPid, hasPin, tellPinName, line))
                continue;
            if (filters != null && !filters.Passes(channelMask, line)) continue;

            if (skipped < skip) { skipped++; continue; }
            dest[n++] = line;
        }
        return n;
    }

    /// <summary>Runnable self-check: ring wrap (oldest overwritten), backward filtered newest-first
    /// walk, and observer firing on Append.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        bool ok = true;
        var store = new ChatStore();

        int fired = 0;
        store.AddObserver(_ => fired++);

        // Fill past capacity so the ring wraps; encode ordinal in RawText/PlayerId.
        int total = Capacity + 5;
        for (int k = 0; k < total; k++)
            store.Append(Line(channel: 1u, playerId: (uint)k, raw: "line" + k));

        ok &= fired == total;                 // observer fired once per append
        ok &= store.Count == Capacity;        // saturated, not overgrown

        var buf = new ChatLine[Capacity];
        int got = store.View(0xffffffff, null, buf);
        ok &= got == Capacity;
        ok &= buf[0].RawText == "line" + (total - 1);   // newest first
        ok &= buf[Capacity - 1].RawText == "line" + (total - Capacity); // oldest surviving = line5 (0..4 overwritten)

        // Channel filter: mix TALK (0x01) and SHOUT (0x04), ask only for SHOUT.
        var s2 = new ChatStore();
        s2.Append(Line(0x01, 10, "a"));
        s2.Append(Line(0x04, 11, "b"));
        s2.Append(Line(0x01, 12, "c"));
        s2.Append(Line(0x04, 13, "d"));
        int n2 = s2.View(0x04, null, buf);               // SHOUT flag only
        ok &= n2 == 2 && buf[0].RawText == "d" && buf[1].RawText == "b";

        // PlayerId filter narrows within a channel mask.
        int np = s2.View(0xffffffff, 12u, buf);
        ok &= np == 1 && buf[0].RawText == "c";

        // Scroll offset skips the newest N matches; over-scroll returns 0 (caller clamps).
        int ns = s2.View(0xffffffff, null, buf, skip: 1);
        ok &= ns == 3 && buf[0].RawText == "c";          // "d" (newest) skipped
        ok &= s2.View(0xffffffff, null, buf, skip: 4) == 0;  // past the oldest

        // Clear drops the whole backlog (session boundary).
        s2.Clear();
        ok &= s2.Count == 0 && s2.View(0xffffffff, null, buf) == 0;

        // Two-sided Tell conversation: tellPinName includes outbound echoes whose TellRecipient matches.
        var s3 = new ChatStore();
        s3.Append(Line(0x002, 42, "from-alice"));                              // incoming from Alice (pid=42)
        s3.Append(Line(0x002, 1, "to-alice", tellRecip: "Alice"));             // outbound echo TO Alice (pid=1=you)
        s3.Append(Line(0x002, 99, "from-bob"));                                // incoming from Bob (pid=99)
        s3.Append(Line(0x002, 1, "to-bob", tellRecip: "Bob"));                 // outbound echo TO Bob (pid=1=you)
        // View with pid=42 (Alice) + tellPinName="Alice": gets incoming from Alice + outbound to Alice.
        int nt = s3.View(0x002, 42u, buf, "Alice");
        ok &= nt == 2 && buf[0].RawText == "to-alice" && buf[1].RawText == "from-alice";
        // Without tellPinName: only incoming from Alice (old behavior).
        int nt2 = s3.View(0x002, 42u, buf);
        ok &= nt2 == 1 && buf[0].RawText == "from-alice";
        // Bob's outbound echo doesn't leak into Alice's view.
        int nt3 = s3.View(0x002, 42u, buf, "Alice");
        ok &= nt3 == 2;  // still only 2 (from-alice + to-alice), not to-bob

        // Pinned named Tell tab with unresolved PlayerId (null) or stale recycled PlayerId:
        // must match only the pinned player's incoming/outgoing Tells, while unpinned Tell tabs still show all.
        var sPin = new ChatStore();
        var fromAlice = Line(0x002, 57, "from-alice", sender: "Alice");
        var toAlice = Line(0x002, 1, "to-alice", tellRecip: "Alice", sender: "Me");
        var fromBobReused = Line(0x002, 17, "from-bob-reused", sender: "Bob");
        var toBob = Line(0x002, 1, "to-bob", tellRecip: "Bob", sender: "Me");
        var unnamedTell = Line(0x002, 88, "unnamed-tell");
        sPin.Append(fromAlice);
        sPin.Append(toAlice);
        sPin.Append(fromBobReused);
        sPin.Append(toBob);
        sPin.Append(unnamedTell);

        // Unpinned Tell tab (null pid, no pin): shows all 5 tells.
        ok &= sPin.View(0x002, null, buf) == 5;
        ok &= sPin.View(0x002, null, buf, "") == 5;
        var unpinnedTellTab = new Tab("Tell", 0x002);
        ok &= unpinnedTellTab.Matches(fromAlice) && unpinnedTellTab.Matches(toAlice)
              && unpinnedTellTab.Matches(fromBobReused) && unpinnedTellTab.Matches(toBob)
              && unpinnedTellTab.Matches(unnamedTell);

        // Pinned named Tell tab with unresolved (null) PlayerId: shows only Alice's incoming + outgoing.
        int nu = sPin.View(0x002, null, buf, "Alice");
        ok &= nu == 2 && buf[0].RawText == "to-alice" && buf[1].RawText == "from-alice";
        var unresolvedAlice = new Tab("T:Alice", 0x002) { PinnedName = "Alice" };
        ok &= unresolvedAlice.Matches(fromAlice) && unresolvedAlice.Matches(toAlice)
              && !unresolvedAlice.Matches(fromBobReused) && !unresolvedAlice.Matches(toBob)
              && !unresolvedAlice.Matches(unnamedTell);

        // Pinned named Tell tab holding Alice's stale mid-session PlayerId 17 after Bob reuses 17:
        // Bob's Tell carries SenderName="Bob" so it must not leak into Alice's tab.
        int nsStale = sPin.View(0x002, 17u, buf, "Alice");
        ok &= nsStale == 2 && buf[0].RawText == "to-alice" && buf[1].RawText == "from-alice";
        var staleAlice = new Tab("T:Alice", 0x002, 17u) { PinnedName = "Alice" };
        ok &= staleAlice.Matches(fromAlice) && staleAlice.Matches(toAlice)
              && !staleAlice.Matches(fromBobReused) && !staleAlice.Matches(toBob);

        // Outbound Tell to Bob carries SenderName="Me", TellRecipient="Bob" -- must not match a tab pinned to "Me".
        ok &= sPin.View(0x002, null, buf, "Me") == 0;
        ok &= !new Tab("T:Me", 0x002, 1u) { PinnedName = "Me" }.Matches(toBob);

        // Per-channel text filters: Feedback (0x80) narrowed to one pattern, Talk (0x01) left alone.
        var sf = new ChatStore();
        sf.Append(Line(0x080, 0, "Experience Gained: 10"));
        sf.Append(Line(0x080, 0, "Acquired Item: Rope"));
        sf.Append(Line(0x001, 5, "Acquired Item: Rope"));
        sf.Append(Line(0x080, 0, "Experience Gained: 25"));
        TabFilters? xpOnly = TabFilters.With(null, 0x080, FilterKind.Regex, false, "^Experience Gained:");
        int nf = sf.View(0xffffffff, null, buf, null, xpOnly);
        ok &= nf == 3 && buf[0].RawText == "Experience Gained: 25" && buf[1].Channel == 0x001 && buf[2].RawText == "Experience Gained: 10";
        ok &= sf.View(0xffffffff, null, buf, null, xpOnly) == 3;                 // the remembered answers agree with the first walk
        ok &= sf.View(0x080, null, buf, skip: 1, null, xpOnly) == 1 && buf[0].RawText == "Experience Gained: 10";
        ok &= sf.View(0xffffffff, null, buf, null, TabFilters.With(xpOnly, 0x080, FilterKind.Contains, false, "")) == 4;   // filter removed
        ok &= TabFilters.With(xpOnly, 0x080, FilterKind.Contains, false, "") == null && TabFilters.With(null, 0x180, FilterKind.Regex, false, "x") == null;   // one channel flag a filter
        TabFilters? both = TabFilters.With(xpOnly, 0x001, FilterKind.Regex, false, "(?i)ROPE$");
        ok &= sf.View(0xffffffff, null, buf, null, both) == 3 && sf.View(0x001, null, buf, null, TabFilters.With(both, 0x001, FilterKind.Regex, false, "sword")) == 0;
        // A line on two channels shows when either lets it: DM|Tell (0x402) with only DM filtered still shows.
        var dmTell = Line(0x402, 9, "psst");
        ok &= TabFilters.With(null, 0x400, FilterKind.Regex, false, "^never$")!.Passes(0x402, dmTell) && !TabFilters.With(null, 0x400, FilterKind.Regex, false, "^never$")!.Passes(0x400, dmTell);
        // The filter reads the text as shown, colour tokens gone.
        var coloured = new ChatLine(0x080, "", 0, "", new[] { new ColorRun("Experience ", 1, 1, 1), new ColorRun("Gained: 5", 1, 0, 0) },
                                    DateTime.UtcNow, "Experience <cabc>Gained: 5</c>");
        ok &= xpOnly!.Passes(0x080, coloured) && !TabFilters.With(null, 0x080, FilterKind.Regex, false, "<c")!.Passes(0x080, coloured);

        // The plain kinds: literal text, capitals ignored, read on the message -- past the speaker's name on a speech channel.
        var talk = Line(0x001, 5, "Loxley: Test");
        var item = Line(0x080, 0, "Acquired Item: Rope (10)");
        ok &= !TabFilters.With(null, 0x001, FilterKind.Regex, false, "[lox]")!.Passes(0x001, talk);          // the name's letters are not the message's
        ok &= TabFilters.With(null, 0x001, FilterKind.Regex, false, "^Test$")!.Passes(0x001, talk);
        ok &= TabFilters.With(null, 0x001, FilterKind.StartsWith, false, "test")!.Passes(0x001, talk) && !TabFilters.With(null, 0x001, FilterKind.StartsWith, false, "lox")!.Passes(0x001, talk);
        ok &= TabFilters.With(null, 0x080, FilterKind.StartsWith, false, "acquired item")!.Passes(0x080, item) && !TabFilters.With(null, 0x080, FilterKind.StartsWith, false, "item")!.Passes(0x080, item);
        ok &= TabFilters.With(null, 0x080, FilterKind.Contains, false, "ROPE")!.Passes(0x080, item) && !TabFilters.With(null, 0x080, FilterKind.Contains, false, "R.pe")!.Passes(0x080, item);
        ok &= TabFilters.With(null, 0x080, FilterKind.EndsWith, false, "(10)")!.Passes(0x080, item) && !TabFilters.With(null, 0x080, FilterKind.EndsWith, false, "rope")!.Passes(0x080, item);
        // Told to read the name too, a filter sees the line as written; a channel with no speaker has no name to read.
        ok &= TabFilters.With(null, 0x001, FilterKind.Regex, true, "[lox]")!.Passes(0x001, talk) && TabFilters.With(null, 0x001, FilterKind.StartsWith, true, "loxley:")!.Passes(0x001, talk);
        ok &= TabFilters.With(null, 0x001, FilterKind.StartsWith, true, "")?.Of(0x001) is { WithName: true, Valid: false } && TabFilters.With(null, 0x080, FilterKind.Contains, true, "") == null;
        // A kind with no text yet is remembered and filters nothing; the default kind with no text is no filter at all.
        TabFilters? kindOnly = TabFilters.With(null, 0x080, FilterKind.EndsWith, false, "");
        ok &= kindOnly?.Of(0x080) is { Kind: FilterKind.EndsWith, Valid: false, Error: "" } && kindOnly.Passes(0x080, item);
        ok &= TabFilters.With(kindOnly, 0x080, FilterKind.Contains, false, "") == null && TabFilters.With(null, 0x080, (FilterKind)9, false, "x") == null;

        // Tell backlog caps cleanly at MaxTells, retaining the newest tells.
        var s4 = new ChatStore();
        for (int k = 0; k < MaxTells + 10; k++)
            s4.Append(Line(0x002, 7, "tell" + k));
        var tbuf = new ChatLine[4];
        int tn = s4.View(0x002, null, tbuf);
        ok &= s4.Count == MaxTells && tn == 4 && tbuf[0].RawText == "tell" + (MaxTells + 9);

        log.Info(ok ? "ChatStore.SelfCheck: passed" : "ChatStore.SelfCheck: FAILED");
    }

    private static ChatLine Line(uint channel, uint playerId, string raw, string tellRecip = "", string sender = "") =>
        new ChatLine(channel, sender, playerId, "", Array.Empty<ColorRun>(), DateTime.UtcNow, raw, default, tellRecip);
}
