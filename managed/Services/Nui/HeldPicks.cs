using System;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// The images a server declared for a press on a NUI element (<c>held.pick.&lt;id&gt;=&lt;image&gt;</c> policy lines), by element id.
/// A key ending in <c>*</c> is a prefix, and one starting <c>&lt;window id&gt;!</c> holds for that window alone. Backed by the synchronized Rust <c>HeldPickStore</c>.
/// </summary>
internal static class HeldPicks
{
    /// <summary>The <see cref="ServerPolicy"/> prefix every pick key carries.</summary>
    public const string Prefix = "held.pick.";

    public static int Count => RustHost.HeldPicksCount();

    /// <summary>Hooks the picks into <see cref="ServerPolicy"/>.</summary>
    public static void Init() => ServerPolicy.Handle(Prefix, Set, Release, static () => $"held picks: {Count} key(s)");

    /// <summary>One <c>held.pick.&lt;key&gt;</c> line; an empty value releases it. False when refused.</summary>
    public static bool Set(string key, string value)
    {
        string trimmed = key.Trim();
        byte rc = RustHost.HeldPicksSet(trimmed, value);
        if (rc == 0) return true;
        if (rc == 1)
        {
            PolicyRefusals.Add(RefusalKind.Held, Prefix + trimmed, value, $"the key must be 1-{PolicyIndex<string>.MaxKeyBytes} bytes");
            return false;
        }
        PolicyRefusals.Add(RefusalKind.Held, Prefix + trimmed, value, $"{PolicyIndex<string>.MaxKeys} pick keys are held already");
        return false;
    }

    /// <summary>Drops every key whose full policy key starts with <paramref name="prefix"/>.</summary>
    public static void Release(string prefix) => RustHost.HeldPicksRelease(Prefix, prefix);

    /// <summary>The image a press on the element with id <paramref name="id"/> picks up: its own key, else the longest declared
    /// prefix, those written for its <paramref name="window"/> (<c>&lt;window id&gt;!&lt;id&gt;</c>) first.</summary>
    public static string? Find(ReadOnlySpan<char> id, ReadOnlySpan<char> window = default) => RustHost.HeldPicksFind(window, id);

    /// <summary>Forgets everything. For the self-check only.</summary>
    internal static void Reset() => RustHost.HeldPicksReset();
}
