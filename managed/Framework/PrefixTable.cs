using System;
using System.Collections.Generic;

namespace CX.Framework;

/// <summary>
/// The wildcard keys of a policy family: a key ending in <c>*</c> declares a prefix, and a lookup takes the longest declared
/// prefix of an id. Immutable once built, so a reader holds one reference and never sees it half-made. Lookups allocate nothing.
/// </summary>
internal sealed class PrefixTable<T> where T : class
{
    private readonly nint _rust;
    private readonly T[] _values;

    /// <summary>A table with no prefixes.</summary>
    public static readonly PrefixTable<T> Empty = new(0, []);

    private PrefixTable(nint rust, T[] values) { _rust = rust; _values = values; }

    ~PrefixTable()
    {
        if (_rust != 0) RustHost.PrefixFree(_rust);
    }

    /// <summary>The prefixes among <paramref name="map"/>'s keys (those ending in <c>*</c>, longer than the star alone), longest first.</summary>
    public static PrefixTable<T> Build(Dictionary<string, T> map)
    {
        var keys = new List<string>();
        var vals = new List<T>();
        foreach (var kv in map)
        {
            if (kv.Key.Length > 1 && kv.Key[^1] == '*')
            {
                keys.Add(kv.Key);
                vals.Add(kv.Value);
            }
        }
        if (keys.Count == 0) return Empty;
        nint rust = RustHost.PrefixBuild(keys);
        return rust == 0 ? Empty : new PrefixTable<T>(rust, vals.ToArray());
    }

    /// <summary>The value of the longest declared prefix of <paramref name="id"/>, ignoring case; null when none is.</summary>
    public T? Find(ReadOnlySpan<char> id)
    {
        if (_rust == 0) return null;
        int slot = RustHost.PrefixFind(_rust, id);
        return (uint)slot < (uint)_values.Length ? _values[slot] : null;
    }
}
