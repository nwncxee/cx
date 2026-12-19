namespace CX.Services.Chat.Core;

/// <summary>Immutable snapshot of pass-1 wrap results (block heights + content height). Swapped atomically
/// behind <see cref="ChatWindow.WrapCache"/> so concurrent builds (ingest, input) never see a torn state.</summary>
internal sealed class LayoutCache
{
    public readonly float[] BlockH;
    public readonly float ContentH;
    public readonly int Count;
    public readonly float MaxTextW;
    public readonly uint TabMask;
    public readonly uint? TabPlayerId;
    public readonly string PinnedName;
    public readonly uint Toggles;
    public readonly int StoreVer, TimeFormat, TimeSource;
    public readonly object AtlasRef;
    /// <summary>The tab's text filters the lines were picked through; a changed filter is a new instance.</summary>
    public readonly TabFilters? Filters;

    public LayoutCache(float[] blockH, float contentH, int count, float maxTextW, uint tabMask,
                       uint? tabPlayerId, string pinnedName, uint toggles, int storeVer, int timeFormat,
                       int timeSource, object atlasRef, TabFilters? filters = null)
    {
        BlockH = blockH; ContentH = contentH; Count = count; MaxTextW = maxTextW;
        TabMask = tabMask; TabPlayerId = tabPlayerId; PinnedName = pinnedName; Toggles = toggles;
        StoreVer = storeVer; TimeFormat = timeFormat; TimeSource = timeSource; AtlasRef = atlasRef;
        Filters = filters;
    }

    public bool Hit(float maxTextW, uint tabMask, uint? tabPlayerId, string pinnedName, uint toggles,
                    int storeVer, int timeFormat, int timeSource, object atlasRef, int count, TabFilters? filters = null)
        => Count == count && MaxTextW == maxTextW && TabMask == tabMask
           && TabPlayerId == tabPlayerId && PinnedName == pinnedName && Toggles == toggles
           && StoreVer == storeVer && TimeFormat == timeFormat && TimeSource == timeSource
           && AtlasRef == atlasRef && ReferenceEquals(Filters, filters);
}
