using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

internal static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_client_api_advertise_prop(nint msg, byte* namePtr, nuint nameLen, int value);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_knob_file_compose(
        byte* headerPtr, nuint headerLen,
        byte* declaredPtr, nuint declaredLen,
        byte* offDefaultPtr, nuint offDefaultLen,
        byte* bagPrefixesPtr, nuint bagPrefixesLen,
        byte* bagPairsPtr, nuint bagPairsLen,
        byte* settingsPtr, nuint settingsLen,
        byte* outBuf, nuint cap,
        nuint* outKeys);

    internal static bool ClientApiAdvertiseProp(nint msg, string name, int value)
    {
        if (msg == 0) return false;
        byte[] nb = name.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(name);
        fixed (byte* np = nb)
            return cxrs_client_api_advertise_prop(msg, np, (nuint)nb.Length, value) != 0;
    }

    internal static string KnobFileCompose(
        string header,
        List<string> declared,
        List<(string Key, string Value)> offDefault,
        List<string> bagPrefixes,
        List<(string Key, string Value)> bagPairs,
        List<(string Key, string Value)> settings,
        out int keys)
    {
        byte[] hdrBytes = header.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(header);
        byte[] declBytes = PackStrings(declared);
        byte[] offBytes = PackPairs(offDefault);
        byte[] prefBytes = PackStrings(bagPrefixes);
        byte[] bagBytes = PackPairs(bagPairs);
        byte[] setBytes = PackPairs(settings);

        int cap = Math.Max(hdrBytes.Length + offBytes.Length + bagBytes.Length + setBytes.Length + 64, 512);
        byte[] outBuf = new byte[cap];
        nuint keyCount = 0;
        nuint need;
        fixed (byte* hp = hdrBytes, dp = declBytes, op = offBytes, pp = prefBytes, bp = bagBytes, sp = setBytes, ob = outBuf)
            need = cxrs_knob_file_compose(
                hp, (nuint)hdrBytes.Length,
                dp, (nuint)declBytes.Length,
                op, (nuint)offBytes.Length,
                pp, (nuint)prefBytes.Length,
                bp, (nuint)bagBytes.Length,
                sp, (nuint)setBytes.Length,
                ob, (nuint)cap,
                &keyCount);

        int total = checked((int)need);
        if (total > cap)
        {
            outBuf = new byte[total];
            fixed (byte* hp = hdrBytes, dp = declBytes, op = offBytes, pp = prefBytes, bp = bagBytes, sp = setBytes, ob = outBuf)
                _ = cxrs_knob_file_compose(
                    hp, (nuint)hdrBytes.Length,
                    dp, (nuint)declBytes.Length,
                    op, (nuint)offBytes.Length,
                    pp, (nuint)prefBytes.Length,
                    bp, (nuint)bagBytes.Length,
                    sp, (nuint)setBytes.Length,
                    ob, (nuint)total,
                    &keyCount);
        }

        keys = checked((int)keyCount);
        return Encoding.UTF8.GetString(outBuf, 0, total);
    }
}
