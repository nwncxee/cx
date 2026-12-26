using System;
using CX.Framework;
using CX.Services.Nui;

namespace CX.Services.NuiItems;

/// <summary>
/// The NUI elements a server declared draggable (<c>drag.&lt;id&gt;=1</c> policy lines), by element id. A key ending in
/// <c>*</c> is a prefix, and one starting <c>&lt;window id&gt;!</c> holds for that window alone. The index is replaced whole, so the input thread reads one reference.
/// </summary>
internal static class ItemDragPolicy
{
    /// <summary>The <see cref="ServerPolicy"/> prefix every drag key carries.</summary>
    public const string Prefix = "drag.";

    /// <summary>What parts a window's id from the element's in a key; no element id holds it.</summary>
    private const char WindowMark = '!';
    /// <summary>The longest window and element ids looked up, and the mark between them.</summary>
    private const int MaxScopedChars = 2 * NuiHit.TokenCap + 1;

    /// <summary>The keys declared, each its own value, so a prefix found says which it was.</summary>
    private static readonly PolicyIndex<string> Index = new();

    public static int Count => Index.Count;

    /// <summary>Hooks the declarations into <see cref="ServerPolicy"/>.</summary>
    public static void Init() => ServerPolicy.Handle(Prefix, Set, Release, static () => $"drag: {Count} element(s) declared");

    /// <summary>One <c>drag.&lt;key&gt;</c> line; an empty value releases it. False when refused.</summary>
    public static bool Set(string key, string value)
    {
        key = key.Trim();
        if (!PolicyIndex<string>.KeyOk(key))
        {
            PolicyRefusals.Add(RefusalKind.Held, Prefix + key, value, $"the key must be 1-{PolicyIndex<string>.MaxKeyBytes} bytes");
            return false;
        }
        if (value.Length != 0 && Index.IsFull(key))
        {
            PolicyRefusals.Add(RefusalKind.Held, Prefix + key, value, $"{PolicyIndex<string>.MaxKeys} drag keys are declared already");
            return false;
        }
        Index.Put(key, value.Length == 0 ? null : key);
        return true;
    }

    /// <summary>Drops every key whose full policy key starts with <paramref name="prefix"/>.</summary>
    public static void Release(string prefix) => Index.Release(Prefix, prefix);

    /// <summary>May the element <paramref name="id"/> of <paramref name="window"/> (empty when unknown) be dragged: does a key,
    /// exact or prefix, for every window or for that one, name it? Allocation-free.</summary>
    public static bool Draggable(ReadOnlySpan<char> id, ReadOnlySpan<char> window = default)
    {
        if (id.Length == 0) return false;
        if ((Index.Find(id) ?? Index.FindPrefix(id)) != null) return true;
        if (window.Length == 0 || window.Length + 1 + id.Length > MaxScopedChars) return false;
        Span<char> scoped = stackalloc char[MaxScopedChars];
        window.CopyTo(scoped);
        scoped[window.Length] = WindowMark;
        int from = window.Length + 1;
        id.CopyTo(scoped[from..]);
        ReadOnlySpan<char> key = scoped[..(from + id.Length)];
        // A prefix that ends inside the window's id is an element prefix, not one of this window's.
        return Index.Find(key) != null || Index.FindPrefix(key) is { } prefix && prefix.Length > from;
    }

    /// <summary>Forgets everything. For the self-check only.</summary>
    internal static void Reset() => Index.Reset();
}
