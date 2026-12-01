using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct RustVec3
    {
        public float X, Y, Z;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustLightSet
    {
        public RustVec3 Ambient, Diffuse, Fog;
        public float FogAmount;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustLightFrame
    {
        public RustLightSet Light;
        public float ShadowAlpha, ProjectionAlpha;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustDayNightReading
    {
        public nint Area;
        public RustLightSet Night, Day;
        public RustVec3 MoonDir, SunDir;
        public float T;
        public byte Running, Edge, IsNight, Opacity;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustDayNightMemory
    {
        public nint Area;
        public float TSeen, T0, CutLeft;
        public RustLightFrame From;
        public RustVec3 FromDir;
        public RustLightFrame Applied;
        public RustVec3 Direction;
        public byte Running, IsNight, Have, Done;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustDayNightStep
    {
        public RustLightFrame Frame;
        public RustVec3 Direction;
        public float HoldT;
        public byte Push, Aim, Shade, Cut, Restart, Flip, Pad0, Pad1;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_daynight_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_daynight_steady(RustLightSet* live, byte isNight, byte opacity, RustLightFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_daynight_mix(RustLightFrame* from, RustLightFrame* to, float t, RustLightFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_daynight_vanilla(RustLightSet* from, RustLightSet* to, float t, byte phase, byte opacity, RustLightFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_daynight_turn(RustVec3* from, RustVec3* to, float t, RustVec3* outVec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_daynight_progress(float t, float t0);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_daynight_advance(RustDayNightReading* reading, RustDayNightMemory* mem, float dt, RustDayNightStep* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_areasettings_init(nint hooks, nint frames, nint enterCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_areasettings_read_git(byte* rawPtr, nuint rawLen, byte* outPacked, nuint cap, byte* outErr, nuint errCap, nuint* outErrLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_areasettings_expand_holds(byte* namedPtr, nuint namedLen, byte* dialsPtr, nuint dialsLen, byte* outPacked, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_areasettings_replace_held(byte* newKeysPtr, nuint newKeysLen, byte* outStalePtr, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_areasettings_record_held(byte* heldKeysPtr, nuint heldKeysLen);

    internal static void LogInfo(string msg) => _log?.Info(msg);
    internal static void LogAlways(string msg) => _log?.Always(msg);

    internal static bool DayNightInit(HookService hooks)
        => cxrs_daynight_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void DayNightSteady(RustLightSet* live, bool isNight, byte opacity, RustLightFrame* outFrame)
        => cxrs_daynight_steady(live, isNight ? (byte)1 : (byte)0, opacity, outFrame);

    internal static void DayNightMix(RustLightFrame* from, RustLightFrame* to, float t, RustLightFrame* outFrame)
        => cxrs_daynight_mix(from, to, t, outFrame);

    internal static void DayNightVanilla(RustLightSet* from, RustLightSet* to, float t, byte phase, byte opacity, RustLightFrame* outFrame)
        => cxrs_daynight_vanilla(from, to, t, phase, opacity, outFrame);

    internal static void DayNightTurn(RustVec3* from, RustVec3* to, float t, RustVec3* outVec)
        => cxrs_daynight_turn(from, to, t, outVec);

    internal static float DayNightProgress(float t, float t0)
        => cxrs_daynight_progress(t, t0);

    internal static void DayNightAdvance(RustDayNightReading* reading, RustDayNightMemory* mem, float dt, RustDayNightStep* outStep)
        => cxrs_daynight_advance(reading, mem, dt, outStep);

    internal static bool AreaSettingsInit(HookService hooks, nint enterCb)
        => cxrs_areasettings_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, enterCb) != 0;

    internal static List<(string Key, string Value)> AreaSettingsReadGit(byte[] raw)
    {
        int initCap = Math.Max(raw.Length, 512);
        byte[] outBuf = new byte[initCap];
        byte[] errBuf = new byte[256];
        nuint errLen = 0;
        nint need;
        fixed (byte* rp = raw, op = outBuf, ep = errBuf)
            need = cxrs_areasettings_read_git(rp, (nuint)raw.Length, op, (nuint)initCap, ep, (nuint)errBuf.Length, &errLen);
        if (need < 0)
        {
            string why = errLen <= (nuint)errBuf.Length ? Encoding.UTF8.GetString(errBuf, 0, (int)errLen) : "invalid GFF";
            throw new FormatException(why);
        }
        int total = (int)need;
        if (total > initCap)
        {
            outBuf = new byte[total];
            fixed (byte* rp = raw, op = outBuf, ep = errBuf)
                cxrs_areasettings_read_git(rp, (nuint)raw.Length, op, (nuint)total, ep, (nuint)errBuf.Length, &errLen);
        }
        return UnpackPairs(outBuf, total);
    }

    internal static List<(string Key, string Value)> AreaSettingsExpandHolds(
        List<(string Key, string Value)> named,
        List<(string Key, string DefaultVal, bool Persisted, bool OnLadder, bool IsMaster)> dials)
    {
        byte[] namedBytes = PackPairs(named);
        var dialBytesList = new List<byte>(dials.Count * 24);
        foreach (var d in dials)
        {
            AppendLenString(dialBytesList, d.Key);
            AppendLenString(dialBytesList, d.DefaultVal);
            dialBytesList.Add(d.Persisted ? (byte)1 : (byte)0);
            dialBytesList.Add(d.OnLadder ? (byte)1 : (byte)0);
            dialBytesList.Add(d.IsMaster ? (byte)1 : (byte)0);
        }
        byte[] dialBytes = dialBytesList.ToArray();
        int cap = Math.Max(namedBytes.Length + dialBytes.Length + 256, 512);
        byte[] outBuf = new byte[cap];
        nuint need;
        fixed (byte* np = namedBytes, dp = dialBytes, op = outBuf)
            need = cxrs_areasettings_expand_holds(np, (nuint)namedBytes.Length, dp, (nuint)dialBytes.Length, op, (nuint)cap);
        int total = (int)need;
        if (total > cap)
        {
            outBuf = new byte[total];
            fixed (byte* np = namedBytes, dp = dialBytes, op = outBuf)
                cxrs_areasettings_expand_holds(np, (nuint)namedBytes.Length, dp, (nuint)dialBytes.Length, op, (nuint)total);
        }
        return UnpackPairs(outBuf, total);
    }

    internal static List<string> AreaSettingsReplaceHeld(List<string> newKeys)
    {
        byte[] packed = PackStrings(newKeys);
        int cap = 512;
        byte[] outBuf = new byte[cap];
        nuint need;
        fixed (byte* np = packed, op = outBuf)
            need = cxrs_areasettings_replace_held(np, (nuint)packed.Length, op, (nuint)cap);
        int total = (int)need;
        if (total > cap)
        {
            outBuf = new byte[total];
            fixed (byte* np = packed, op = outBuf)
                cxrs_areasettings_replace_held(np, (nuint)packed.Length, op, (nuint)total);
        }
        return UnpackStrings(outBuf, total);
    }

    internal static void AreaSettingsRecordHeld(List<string> heldKeys)
    {
        byte[] packed = PackStrings(heldKeys);
        fixed (byte* p = packed) cxrs_areasettings_record_held(p, (nuint)packed.Length);
    }

    private static void AppendLenString(List<byte> dst, string s)
    {
        byte[] b = s.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(s);
        Span<byte> lb = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(lb, (uint)b.Length);
        dst.Add(lb[0]); dst.Add(lb[1]); dst.Add(lb[2]); dst.Add(lb[3]);
        dst.AddRange(b);
    }

    private static byte[] PackStrings(List<string> items)
    {
        if (items.Count == 0) return Array.Empty<byte>();
        var list = new List<byte>(items.Count * 16);
        foreach (string s in items) AppendLenString(list, s);
        return list.ToArray();
    }

    private static byte[] PackPairs(List<(string Key, string Value)> pairs)
    {
        if (pairs.Count == 0) return Array.Empty<byte>();
        var list = new List<byte>(pairs.Count * 24);
        foreach (var (k, v) in pairs) { AppendLenString(list, k); AppendLenString(list, v); }
        return list.ToArray();
    }

    private static List<string> UnpackStrings(byte[] buf, int total)
    {
        var list = new List<string>();
        int pos = 0;
        while (pos + 4 <= total)
        {
            int len = (int)BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
            pos += 4;
            if (pos + len > total) break;
            list.Add(Encoding.UTF8.GetString(buf, pos, len));
            pos += len;
        }
        return list;
    }

    private static List<(string Key, string Value)> UnpackPairs(byte[] buf, int total)
    {
        var list = new List<(string, string)>();
        int pos = 0;
        while (pos + 4 <= total)
        {
            int kl = (int)BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
            pos += 4;
            if (pos + kl + 4 > total) break;
            string k = Encoding.Latin1.GetString(buf, pos, kl);
            pos += kl;
            int vl = (int)BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
            pos += 4;
            if (pos + vl > total) break;
            string v = Encoding.Latin1.GetString(buf, pos, vl);
            pos += vl;
            list.Add((k, v));
        }
        return list;
    }
}
