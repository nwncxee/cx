using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Ui;

/// <summary>Rows that show only while another knob allows: <see cref="Knob.ShowIf"/>.</summary>
public sealed partial class KnobPanel
{
    /// <summary>The knob's <see cref="Knob.ShowIf"/> says no: the layout skips its row.</summary>
    private static bool Hides(Knob k)
        => !RustHost.KpShowIfAllows(k.ShowIf != null, k.ShowIf == null || k.ShowIf());

    /// <summary>Which of the group's conditional rows show, one character each: part of the status signature, so a
    /// press that shows or hides a row lays the panel out again.</summary>
    private static string ShowSig(KnobGroup g)
    {
        IReadOnlyList<Knob> ks = g.Knobs;
        int n = ks.Count;
        if (n == 0) return "";
        byte[]? flagHeap = n > 128 ? new byte[n] : null;
        byte[]? outHeap = n > 128 ? new byte[n] : null;
        Span<byte> flags = flagHeap != null ? flagHeap : stackalloc byte[n];
        Span<byte> sig = outHeap != null ? outHeap : stackalloc byte[n];
        for (int i = 0; i < n; i++)
        {
            Knob k = ks[i];
            flags[i] = k.ShowIf == null ? (byte)0 : (Hides(k) ? (byte)1 : (byte)2);
        }
        int written = RustHost.KpBuildShowSig(flags, sig);
        return written > 0 ? Encoding.ASCII.GetString(sig[..written]) : "";
    }
}
