using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Cards;

/// <summary>
/// The timers a shown card names with <c>{timer.&lt;id&gt;}</c> in its text (<c>docs/ui-policy-contract.md</c>). What they read is
/// taken once a frame, so every pass of one layout writes the same text, and a card is laid out again only when one moved.
/// </summary>
internal sealed class CardTimers
{
    /// <summary>The longest text of one timer, in UTF-8 bytes (<c>cx_core::nui::timers::LINE_BYTES</c>).</summary>
    internal const int MaxTextBytes = 96;

    /// <summary>Writes what the timer <paramref name="id"/> shows now into <paramref name="dst"/>: its bytes, 0 when it shows nothing or there is none.</summary>
    internal delegate int TextOf(string id, Span<byte> dst);

    /// <summary>Where the timers' texts come from; a self-check supplies its own.</summary>
    internal TextOf Source = Shown;

    private string[] _ids = [];
    private byte[] _text = [];
    private int[] _len = [];

    /// <summary>The distinct ids a card line names. Cold: it allocates.</summary>
    internal static string[] IdsIn(string line)
    {
        if (!line.Contains("{timer.", StringComparison.Ordinal)) return [];
        byte[] src = Encoding.UTF8.GetBytes(line);
        var ids = new List<string>();
        int from = 0;
        while (RustHost.CardNextTimer(src, from, out int start, out int end))
        {
            string id = Encoding.UTF8.GetString(src, start, end - start);
            if (!ids.Contains(id)) ids.Add(id);
            from = end;
        }
        return ids.ToArray();
    }

    /// <summary>The text of a declared <c>timer.&lt;id&gt;</c>. Allocation-free.</summary>
    private static int Shown(string id, Span<byte> dst)
    {
        Span<byte> key = stackalloc byte[128];
        return Encoding.UTF8.TryGetBytes(id, key, out int n) ? Math.Max(0, RustHost.NuiTimerText(key[..n], dst)) : 0;
    }

    /// <summary>Reads the timers <paramref name="ids"/>; true when one shows something else than at the last read. Allocates only
    /// for other ids than last time.</summary>
    public bool Read(string[] ids)
    {
        bool moved = false;
        if (!ReferenceEquals(ids, _ids))
        {
            _ids = ids;
            _text = new byte[ids.Length * MaxTextBytes];
            _len = new int[ids.Length];
            moved = true;
        }
        Span<byte> now = stackalloc byte[MaxTextBytes];
        for (int i = 0; i < ids.Length; i++)
        {
            int n = Source(ids[i], now);
            Span<byte> held = _text.AsSpan(i * MaxTextBytes, MaxTextBytes);
            if (n == _len[i] && now[..n].SequenceEqual(held[..n])) continue;
            now[..n].CopyTo(held);
            _len[i] = n;
            moved = true;
        }
        return moved;
    }

    /// <summary><paramref name="s"/> with each timer it names replaced by what that timer read last. Cold: it allocates.</summary>
    public string Expand(string s)
    {
        if (!s.Contains("{timer.", StringComparison.Ordinal)) return s;
        byte[] src = Encoding.UTF8.GetBytes(s);
        var text = new StringBuilder(s.Length);
        int done = 0;
        while (RustHost.CardNextTimer(src, done, out int start, out int end))
        {
            text.Append(Encoding.UTF8.GetString(src, done, start - "{timer.".Length - done));
            int i = Array.IndexOf(_ids, Encoding.UTF8.GetString(src, start, end - start));
            if (i >= 0) text.Append(Encoding.UTF8.GetString(_text, i * MaxTextBytes, _len[i]));
            done = end + 1;
        }
        return text.Append(Encoding.UTF8.GetString(src, done, src.Length - done)).ToString();
    }
}
