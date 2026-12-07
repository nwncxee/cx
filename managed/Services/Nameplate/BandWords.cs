using System;
using CX.Framework;

namespace CX.Services.Nameplate;

/// <summary>The band captions: each <c>damagelevels.2da</c> row's <c>STRING_REF</c>, as the hak table, a custom TLK
/// or a server override resolves it. Cached; the Rust TLK/rules hooks and the module edge invalidate it,
/// and the next frame re-resolves. Cold work only: the draw path reads <see cref="Current"/>.</summary>
internal static class BandWords
{
    /// <summary>The rows a damage level can name: the server sends it as one byte.</summary>
    private const int MaxRows = 256;

    /// <summary>The cache and the last generation resolved; one object, so nothing here is a loose static.</summary>
    private sealed class BandWordsState
    {
        public string[] Words = [];
        public BandCaption[] Captions = [];
        public int SeenGeneration = -1;
    }

    private static readonly BandWordsState _state = new();

    /// <summary>The captions to draw, one per table row. Empty until the first resolve succeeds.</summary>
    public static string[] Current => _state.Words;

    /// <summary>The stripped captions with per-char colour arrays, one per table row.</summary>
    public static BandCaption[] CurrentCaptions => _state.Captions;

    /// <summary>Install all six TLK/rules invalidation hooks in the Rust host. False when any hook did not take.</summary>
    public static bool Install(HookService hooks) => RustHost.BandWordsInit(hooks);

    /// <summary>Marks the cache stale: the next <see cref="Refresh"/> resolves again.</summary>
    internal static void Stale() => RustHost.BandWordsStale();

    /// <summary>Re-resolve the captions when the cache is stale. One int compare when nothing changed; the
    /// resolve itself is one table read in Rust and one TLK lookup per row. If the tables are not reachable yet
    /// the cache stays stale and the next call tries again.</summary>
    public static void Refresh()
    {
        int gen = RustHost.BandWordsGeneration();
        if (_state.SeenGeneration == gen) return;
        string?[]? resolved = Read();
        if (resolved == null) return;
        BandCaption[] captions = PlateLayout.BandCaptionEntries(resolved);
        var words = new string[captions.Length];
        for (int i = 0; i < captions.Length; i++) words[i] = captions[i].Text;
        _state.Captions = captions;
        _state.Words = words;
        _state.SeenGeneration = gen;
    }

    /// <summary>Each band's resolved text, null where its cell does not parse; null overall when the rules, the TLK or
    /// the table itself is not reachable yet.</summary>
    private static string?[]? Read()
    {
        Span<int> strrefs = stackalloc int[MaxRows];
        int rows = RustHost.BandWordsReadStrrefs(strrefs);
        if (rows < 0) return null;
        var words = new string?[rows];
        for (int row = 0; row < rows; row++)
        {
            int strref = strrefs[row];
            if (strref == -1) continue;
            words[row] = Native.TlkText((uint)strref);
        }
        return words;
    }
}
