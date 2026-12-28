using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>What <c>cx_core::framework::settings_share</c> made of a pasted text.</summary>
internal enum ShareVerdict : byte { Whole, Foreign, Cut, TooLong }

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_settings_share_compose(
        byte* offDefaultPtr, nuint offDefaultLen,
        byte* bagPairsPtr, nuint bagPairsLen,
        byte* outBuf, nuint cap,
        nuint* outCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_settings_share_take(
        byte* textPtr, nuint textLen,
        byte* sharedPtr, nuint sharedLen,
        byte* bagPrefixesPtr, nuint bagPrefixesLen,
        byte* renamesPtr, nuint renamesLen,
        byte* outBuf, nuint cap,
        byte* outVerdict, nuint* outUnused);

    /// <summary>The settings text for these pairs, and how many of them it holds.</summary>
    internal static string SettingsShareCompose(
        List<(string Key, string Value)> offDefault, List<(string Key, string Value)> bagPairs, out int count)
    {
        byte[] offBytes = PackPairs(offDefault), bagBytes = PackPairs(bagPairs);
        nuint n = 0;
        fixed (byte* op = offBytes, bp = bagBytes)
        {
            byte[] buf = new byte[checked((int)cxrs_settings_share_compose(
                op, (nuint)offBytes.Length, bp, (nuint)bagBytes.Length, null, 0, &n))];
            fixed (byte* ob = buf)
                _ = cxrs_settings_share_compose(
                    op, (nuint)offBytes.Length, bp, (nuint)bagBytes.Length, ob, (nuint)buf.Length, &n);
            count = checked((int)n);
            return Encoding.UTF8.GetString(buf);
        }
    }

    /// <summary>The settings a pasted text may change, by key: those in <paramref name="shared"/> or under a
    /// <paramref name="bagPrefixes"/> prefix. <paramref name="unused"/> counts the other keys it names.</summary>
    internal static ShareVerdict SettingsShareTake(
        string text, List<string> shared, List<string> bagPrefixes, List<(string From, string To)> renames,
        out Dictionary<string, string> taken, out int unused)
    {
        byte[] textBytes = Encoding.UTF8.GetBytes(text), sharedBytes = PackStrings(shared);
        byte[] prefixBytes = PackStrings(bagPrefixes), renameBytes = PackPairs(renames);
        byte verdict = 0;
        nuint rest = 0;
        byte[] buf;
        fixed (byte* tp = textBytes, sp = sharedBytes, pp = prefixBytes, rp = renameBytes)
        {
            buf = new byte[checked((int)cxrs_settings_share_take(
                tp, (nuint)textBytes.Length, sp, (nuint)sharedBytes.Length, pp, (nuint)prefixBytes.Length,
                rp, (nuint)renameBytes.Length, null, 0, &verdict, &rest))];
            fixed (byte* ob = buf)
                _ = cxrs_settings_share_take(
                    tp, (nuint)textBytes.Length, sp, (nuint)sharedBytes.Length, pp, (nuint)prefixBytes.Length,
                    rp, (nuint)renameBytes.Length, ob, (nuint)buf.Length, &verdict, &rest);
        }
        var pairs = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        ConfigFile.ForEachPair(Encoding.UTF8.GetString(buf), (k, v) => pairs[k] = v);
        taken = pairs;
        unused = checked((int)rest);
        return (ShareVerdict)verdict;
    }
}
