using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// The values of a policy family by the NUI element its keys name: <c>&lt;window id&gt;!&lt;id&gt;</c>, then
/// <c>&lt;window id&gt;!&lt;prefix&gt;*</c>, then <c>&lt;id&gt;</c>, then <c>&lt;prefix&gt;*</c>, the longest prefix first
/// (<c>cx_core::nui::element_key</c>). Immutable once built, so a reader holds one reference and never sees it half-made.
/// Lookups allocate nothing.
/// </summary>
internal sealed class NuiOverlayKeys<T> where T : class
{
    /// <summary>The longest window or element id looked up, in UTF-8 bytes.</summary>
    private const int MaxIdBytes = 256;

    private readonly nint _rust;
    private readonly T[] _values;

    /// <summary>A table with no keys.</summary>
    public static readonly NuiOverlayKeys<T> Empty = new(0, []);

    private NuiOverlayKeys(nint rust, T[] values) { _rust = rust; _values = values; }

    ~NuiOverlayKeys()
    {
        if (_rust != 0) RustHost.NuiKeysFree(_rust);
    }

    /// <summary>Every key of <paramref name="map"/>, written without its family's prefix.</summary>
    public static NuiOverlayKeys<T> Build(IReadOnlyDictionary<string, T> map)
    {
        if (map.Count == 0) return Empty;
        nint rust = RustHost.NuiKeysNew();
        if (rust == 0) return Empty;
        var values = new List<T>(map.Count);
        foreach (KeyValuePair<string, T> kv in map)
        {
            RustHost.NuiKeysAdd(rust, kv.Key, (uint)values.Count);
            values.Add(kv.Value);
        }
        return new NuiOverlayKeys<T>(rust, values.ToArray());
    }

    /// <summary>The value for the element <paramref name="id"/> of the window <paramref name="window"/> (empty when the window is
    /// not known, which leaves the unscoped keys), or null.</summary>
    public T? Find(ReadOnlySpan<byte> window, ReadOnlySpan<byte> id)
    {
        if (_rust == 0) return null;
        int slot = RustHost.NuiKeysFind(_rust, window, id);
        GC.KeepAlive(this);
        return (uint)slot < (uint)_values.Length ? _values[slot] : null;
    }

    /// <summary><see cref="Find(ReadOnlySpan{byte}, ReadOnlySpan{byte})"/> for ids held as text.</summary>
    public T? Find(ReadOnlySpan<char> window, ReadOnlySpan<char> id)
    {
        if (_rust == 0) return null;
        Span<byte> w = stackalloc byte[MaxIdBytes], i = stackalloc byte[MaxIdBytes];
        return Encoding.UTF8.TryGetBytes(window, w, out int wn) && Encoding.UTF8.TryGetBytes(id, i, out int n)
            ? Find(w[..wn], i[..n])
            : null;
    }

    /// <summary>The window id of a hit, written into <paramref name="dst"/>: its bytes, empty when there is none. Safe on a
    /// published hit whose window has since closed.</summary>
    public static ReadOnlySpan<byte> WindowOf(in NuiHit hit, Span<byte> dst) => dst[..RustHost.NuiHitWindowId(hit.Window, dst)];
}
