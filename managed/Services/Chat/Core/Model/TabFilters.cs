using System;
using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>One channel's text filter on a tab: the pattern as typed and, when it compiled, the Rust handle that
/// tests a line (<c>cx_host::services::hud::chat_filter</c>, a <c>regex</c> crate regular expression). A pattern
/// that did not compile is kept, with <see cref="Error"/> saying why, and filters nothing.</summary>
public sealed class ChannelFilter
{
    /// <summary>The channel flag this filter narrows (one <see cref="FilterChannel"/> bit).</summary>
    public readonly uint Bit;
    public readonly string Pattern;
    /// <summary>Why <see cref="Pattern"/> did not compile; "" when it did.</summary>
    public readonly string Error;
    private readonly nint _handle;

    public bool Valid => _handle != 0;

    internal ChannelFilter(uint bit, string pattern)
    {
        Bit = bit; Pattern = pattern;
        _handle = RustHost.ChatFilterNew(pattern, out Error);
    }

    ~ChannelFilter()
    {
        if (_handle != 0) RustHost.ChatFilterFree(_handle);
    }

    /// <summary>Whether the pattern matches anywhere in <paramref name="text"/>; false when it did not compile.</summary>
    internal bool Matches(string text)
    {
        bool hit = _handle != 0 && RustHost.ChatFilterMatches(_handle, text);
        GC.KeepAlive(this);   // the finalizer frees the handle: not while the call above reads it
        return hit;
    }
}

/// <summary>
/// A tab's text filters, one per channel at most: a line on a filtered channel shows only when its text matches that
/// channel's pattern, and a channel with no filter shows every line as before. Immutable: an edit swaps in a new
/// instance (<see cref="With"/>), so the render and ingest threads read one whole snapshot and the layout cache
/// can tell a changed filter by reference. Each line's answer is remembered, so a pattern runs once per line and
/// the per-frame view walk allocates nothing.
/// </summary>
public sealed class TabFilters
{
    /// <summary>Longest pattern kept: the settings panel's text limit.</summary>
    public const int MaxPattern = CX.Ui.KnobPanel.EditMax;

    /// <summary>The channel flags a filter may sit on: every <see cref="FilterChannel.Editable"/> bit, and what the
    /// remembered answer has room for.</summary>
    private const uint FilterableBits = 0xFFF; // not-an-offset: channel flag mask, the low MemoBits bits
    private const int MemoBits = 12;
    /// <summary>Remembered lines; a power of two past the backlog (<see cref="ChatStore.Capacity"/> and its tells).</summary>
    private const int MemoSize = 8192;

    private readonly ChannelFilter[] _items;
    /// <summary>The channels holding a filter that compiled.</summary>
    private readonly uint _bits;
    /// <summary>Per line, <c>Seq &lt;&lt; MemoBits | matched channel bits</c> at <c>Seq % MemoSize</c>; 0 = empty. A slot
    /// names its line, so a stale or racing write is only ever a miss.</summary>
    private readonly long[] _memo;

    private TabFilters(ChannelFilter[] items)
    {
        _items = items;
        foreach (ChannelFilter f in items) if (f.Valid) _bits |= f.Bit;
        _memo = _bits != 0 ? new long[MemoSize] : Array.Empty<long>();
    }

    /// <summary>Every filter held, compiled or not, in the order they were set.</summary>
    public ReadOnlySpan<ChannelFilter> Items => _items;

    /// <summary>The filter on channel <paramref name="bit"/>, or null.</summary>
    public ChannelFilter? Of(uint bit)
    {
        foreach (ChannelFilter f in _items) if (f.Bit == bit) return f;
        return null;
    }

    /// <summary><paramref name="current"/> with channel <paramref name="bit"/>'s pattern set to
    /// <paramref name="pattern"/> (trimmed, line breaks dropped, cut to <see cref="MaxPattern"/>); an empty pattern
    /// removes that channel's filter. Null when no filter is left. A <paramref name="bit"/> that is not one
    /// filterable channel flag changes nothing.</summary>
    public static TabFilters? With(TabFilters? current, uint bit, string pattern)
    {
        if (bit == 0 || (bit & (bit - 1)) != 0 || (bit & FilterableBits) == 0) return current;
        pattern = pattern.Replace("\n", "").Replace("\r", "").Trim();
        if (pattern.Length > MaxPattern) pattern = pattern[..MaxPattern];
        ReadOnlySpan<ChannelFilter> old = current != null ? current._items : default;
        var next = new System.Collections.Generic.List<ChannelFilter>(old.Length + 1);
        foreach (ChannelFilter f in old) if (f.Bit != bit) next.Add(f);
        if (pattern.Length > 0) next.Add(new ChannelFilter(bit, pattern));
        return next.Count == 0 ? null : new TabFilters(next.ToArray());
    }

    /// <summary>Whether <paramref name="line"/>, already known to be on a channel <paramref name="channelMask"/>
    /// shows, passes the text filters: it does when any of its shown channels has no filter, or has one its text
    /// matches. Hot (the per-frame view walk): allocates nothing once the line's answer is remembered.</summary>
    public bool Passes(uint channelMask, ChatLine line)
    {
        uint shown = line.Channel & channelMask;
        uint filtered = shown & _bits;
        if (filtered == 0 || (shown & ~_bits) != 0) return true;
        return (filtered & Matched(line)) != 0;
    }

    /// <summary>The filtered channels of <paramref name="line"/> whose pattern its text matches.</summary>
    private uint Matched(ChatLine line)
    {
        long seq = line.Seq;
        ref long slot = ref _memo[seq & (MemoSize - 1)];
        long kept = slot;
        if (kept >> MemoBits == seq) return (uint)kept & FilterableBits;
        uint matched = 0;
        string text = line.PlainText;
        foreach (ChannelFilter f in _items)
            if ((f.Bit & line.Channel) != 0 && f.Matches(text)) matched |= f.Bit;
        slot = seq << MemoBits | matched;
        return matched;
    }
}
