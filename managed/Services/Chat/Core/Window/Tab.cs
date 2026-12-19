namespace CX.Services.Chat.Core;

/// <summary>
/// One chat tab: a pure <em>receive</em> filter into the shared <see cref="ChatStore"/> plus its own
/// scrollback offset. The send channel is window-level (a dropdown, not a tab). A <c>class</c>:
/// <see cref="ScrollPx"/> mutates as the user scrolls.
/// </summary>
public sealed class Tab
{
    public string Label;
    public uint ChannelMask;      // bit i set => show channel i (channel value masked to <32, see ChatStore)
    public uint? PlayerId;        // when set, only this player's lines
    public float ScrollPx;        // pixels scrolled up from the bottom of the content; 0 = pinned to newest

    /// <summary>The per-channel text filters (the gear's "only matching" boxes), or null for none. Swapped whole on an
    /// edit; persisted with the tab.</summary>
    public TabFilters? Filters;

    /// <summary>PLAYER (account) name this tab is pinned to for Tell auto-targeting (ADR 0002), never a character
    /// name: several players can share one of those. Empty = unpinned. The name is stable across relogs; the
    /// live PlayerId is resolved fresh on each send.</summary>
    public string PinnedName = "";

    /// <summary>A received tell landed here while this tab was not showing (<see cref="TellRouter.MarkUnread"/>): the tab
    /// flashes until it is selected.</summary>
    public bool Unread;

    /// <summary>The channel last used while this tab was active, written through by
    /// <see cref="ChatWindow.SendChannel"/> and given back by <see cref="ChatWindow.SelectTab"/>; null until the
    /// tab is first active this session. Session memory: the shell clears it on relog and it is not persisted.</summary>
    public Channel? SendChannel;

    /// <summary>The last sticky channel active on this tab (default <see cref="Channel.Talk"/>): what a non-sticky
    /// send reverts to. Session memory: the shell clears it on relog and it is not persisted.</summary>
    public Channel StickyChannel = Channel.Talk;

    /// <summary>The unsent input line parked on this tab (<c>chat.drafts</c>): set when chat closes unsent or the
    /// typing moves to another tab, taken back when typing returns here. Session memory, not persisted.</summary>
    public string Draft = "";

    /// <summary>A Tell tab (Tell-only or player-pinned). Always ephemeral: shows a close-X when not the lone
    /// tab, hidden from settings, and excluded from the persisted layout.</summary>
    public bool Ephemeral => ChannelMask == 0x002 || PinnedName.Length > 0;

    public Tab(string label, uint channelMask, uint? playerId = null)
    { Label = label; ChannelMask = channelMask; PlayerId = playerId; }

    /// <summary>Does a line show in this tab? Includes outbound Tell echoes whose recipient matches
    /// <see cref="PinnedName"/> (two-sided conversation), and lines its sender sent under an id from before a relog.
    /// A pinned tab with no resolved <see cref="PlayerId"/> matches only by <see cref="PinnedName"/>. A line on a
    /// channel with a text filter must also pass it (<see cref="Filters"/>).</summary>
    public bool Matches(ChatLine line)
        => ChatStore.MatchesLine(ChannelMask, PlayerId, PinnedName, line) && (Filters?.Passes(ChannelMask, line) ?? true);
}
