using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct RustConsentRect
    {
        public float X0, Y0, X1, Y1;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustConsentTextWidths
    {
        public float CardW, BodyW, KeyW;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustConsentLayout
    {
        public RustConsentRect Card, Header, Well, Footer, YesBtn, NoBtn, CloseBtn;
        public float PadX, PadY, WellPadX, WellPadY, IntroY, IntroStep, KeyY, KeyStep, QuestionY;
        public uint VisibleKeyLines;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct RustConsentModalState
    {
        public byte Open, HoverBtn, PressBtn, Pad;
    }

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
    private static extern byte cxrs_halos_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_halos_set_enabled(byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_halos_is_enabled();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_halos_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_areasettings_read_git(byte* rawPtr, nuint rawLen, byte* outPacked, nuint cap, byte* outErr, nuint errCap, nuint* outErrLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_areasettings_expand_holds(byte* namedPtr, nuint namedLen, byte* dialsPtr, nuint dialsLen, byte* outPacked, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_areasettings_replace_held(byte* newKeysPtr, nuint newKeysLen, byte* outStalePtr, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_areasettings_record_held(byte* heldKeysPtr, nuint heldKeysLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_handshake_init(nint hooks, nint frames, nint acceptedCb, byte* contactPtr, nuint contactLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_is_token(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_parse_cfg(byte* ptr, nuint len, byte* outPacked, nuint cap, nuint* outLegacy, nuint* outMalformed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_load_cfg(byte* ptr, nuint len, nuint* outSections, nuint* outLegacy, nuint* outMalformed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_begin_session();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_activate(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_capture(int* keysPtr, nuint keysLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_grant(int* keysPtr, nuint keysLen, byte* mintedPtr, nuint mintedLen, byte* outTok, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_set_active(int* keysPtr, nuint keysLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_forget_all();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_has_active_token();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_consented(int* outKeys, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_armed(int* outKeys, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_format_cfg(byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hotkey_parse_arm_set(byte* ptr, nuint len, int* outKeys, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_plan_arm_set(
        int* consPtr, nuint consLen, int* propPtr, nuint propLen, nuint capMax,
        int* outCap, nuint capCap, nuint* outCapLen, int* outAdd, nuint addCap, nuint* outAddLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_consent_open(RustConsentModalState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_consent_close(RustConsentModalState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_consent_focus_lost(RustConsentModalState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_consent_text_widths(float vpW, float scale, float lineH, RustConsentTextWidths* outWidths);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hotkey_consent_layout(
        float vpW, float vpH, float scale, float lineH,
        uint introLines, uint keyLines, float yesTextW, float noTextW,
        RustConsentLayout* outLayout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_consent_hit_button(RustConsentLayout* layout, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_consent_step_motion(RustConsentModalState* state, byte hitBtn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_consent_step_button(RustConsentModalState* state, byte down, int button, byte hitBtn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_consent_step_key(RustConsentModalState* state, uint sdlKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_update_parse3(byte* ptr, nuint len, int* outA, int* outB, int* outC);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_update_newer(byte* foundPtr, nuint foundLen, byte* runPtr, nuint runLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_update_pack_cap_version(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_update_parse_manifest(byte* ptr, nuint len, byte* outPacked, nuint cap);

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

    internal static bool HalosInit(HookService hooks)
        => cxrs_halos_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void HalosSetEnabled(bool enabled)
        => cxrs_halos_set_enabled(enabled ? (byte)1 : (byte)0);

    internal static bool HalosIsEnabled()
        => cxrs_halos_is_enabled() != 0;

    internal static bool HalosIsArmed()
        => cxrs_halos_is_armed() != 0;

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

    internal static bool HotkeyHandshakeInit(HookService hooks, nint acceptedCb, string contact)
    {
        byte[] cb = Encoding.UTF8.GetBytes(contact);
        fixed (byte* p = cb)
            return cxrs_hotkey_handshake_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, acceptedCb, p, (nuint)cb.Length) != 0;
    }

    internal static bool HotkeyIsToken(string tok)
    {
        if (tok.Length == 0) return false;
        byte[] b = Encoding.UTF8.GetBytes(tok);
        fixed (byte* p = b) return cxrs_hotkey_is_token(p, (nuint)b.Length) != 0;
    }

    internal static int HotkeyParseCfg(string cfgText, Dictionary<string, HashSet<int>> into, out int malformed)
    {
        byte[] b = Encoding.UTF8.GetBytes(cfgText);
        int cap = Math.Max(b.Length * 2 + 128, 512);
        byte[] outBuf = new byte[cap];
        nuint leg = 0, mal = 0, need;
        fixed (byte* ip = b, op = outBuf)
            need = cxrs_hotkey_parse_cfg(ip, (nuint)b.Length, op, (nuint)cap, &leg, &mal);
        int total = (int)need;
        if (total > cap)
        {
            outBuf = new byte[total];
            fixed (byte* ip = b, op = outBuf)
                cxrs_hotkey_parse_cfg(ip, (nuint)b.Length, op, (nuint)total, &leg, &mal);
        }
        int pos = 0;
        while (pos + 4 <= total)
        {
            int kl = (int)BinaryPrimitives.ReadUInt32LittleEndian(outBuf.AsSpan(pos, 4));
            pos += 4;
            if (pos + kl + 4 > total) break;
            string tok = Encoding.ASCII.GetString(outBuf, pos, kl);
            pos += kl;
            int cnt = (int)BinaryPrimitives.ReadUInt32LittleEndian(outBuf.AsSpan(pos, 4));
            pos += 4;
            var set = into[tok] = new HashSet<int>();
            for (int k = 0; k < cnt && pos + 4 <= total; k++, pos += 4)
                set.Add(BinaryPrimitives.ReadInt32LittleEndian(outBuf.AsSpan(pos, 4)));
        }
        malformed = (int)mal;
        return (int)leg;
    }

    internal static (int Sections, int Legacy, int Malformed) HotkeyLoadCfg(string cfgText)
    {
        byte[] b = cfgText.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(cfgText);
        nuint sec = 0, leg = 0, mal = 0;
        fixed (byte* ip = b)
            cxrs_hotkey_load_cfg(ip, (nuint)b.Length, &sec, &leg, &mal);
        return ((int)sec, (int)leg, (int)mal);
    }

    internal static void HotkeyBeginSession() => cxrs_hotkey_begin_session();

    internal static byte HotkeyActivate(string tok)
    {
        byte[] b = tok.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(tok);
        fixed (byte* p = b) return cxrs_hotkey_activate(p, (nuint)b.Length);
    }

    internal static void HotkeyCapture(HashSet<int> keys)
    {
        int[] arr = SetToArray(keys);
        fixed (int* p = arr) cxrs_hotkey_capture(p, (nuint)arr.Length);
    }

    internal static string HotkeyGrant(HashSet<int> keys, string mintedTok)
    {
        int[] arr = SetToArray(keys);
        byte[] mint = mintedTok.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(mintedTok);
        byte[] outTok = new byte[64];
        nuint n;
        fixed (int* kp = arr)
        fixed (byte* mp = mint, op = outTok)
            n = cxrs_hotkey_grant(kp, (nuint)arr.Length, mp, (nuint)mint.Length, op, (nuint)outTok.Length);
        return n == 0 ? "" : Encoding.ASCII.GetString(outTok, 0, (int)Math.Min(n, (nuint)outTok.Length));
    }

    internal static void HotkeySetActive(HashSet<int> keys)
    {
        int[] arr = SetToArray(keys);
        fixed (int* p = arr) cxrs_hotkey_set_active(p, (nuint)arr.Length);
    }

    internal static void HotkeyForgetAll() => cxrs_hotkey_forget_all();
    internal static bool HotkeyHasActiveToken() => cxrs_hotkey_has_active_token() != 0;
    internal static HashSet<int> HotkeyConsented() => ReadKeySet(isConsented: true);
    internal static HashSet<int> HotkeyArmed() => ReadKeySet(isConsented: false);

    internal static string HotkeyFormatCfg()
    {
        int cap = 1024;
        byte[] buf = new byte[cap];
        nuint need;
        fixed (byte* p = buf) need = cxrs_hotkey_format_cfg(p, (nuint)cap);
        int total = (int)need;
        if (total > cap)
        {
            buf = new byte[total];
            fixed (byte* p = buf) cxrs_hotkey_format_cfg(p, (nuint)total);
        }
        return Encoding.UTF8.GetString(buf, 0, total);
    }

    internal static HashSet<int> HotkeyParseArmSet(string payload)
    {
        byte[] b = payload.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(payload);
        int cap = 64;
        int[] buf = new int[cap];
        nuint need;
        fixed (byte* bp = b)
        fixed (int* op = buf)
            need = cxrs_hotkey_parse_arm_set(bp, (nuint)b.Length, op, (nuint)cap);
        int total = (int)need;
        if (total > cap)
        {
            buf = new int[total];
            fixed (byte* bp = b)
            fixed (int* op = buf)
                cxrs_hotkey_parse_arm_set(bp, (nuint)b.Length, op, (nuint)total);
        }
        var set = new HashSet<int>(total);
        for (int i = 0; i < total; i++) set.Add(buf[i]);
        return set;
    }

    internal static (int, int, int)? UpdateParse3(string v)
    {
        if (v.Length == 0) return null;
        byte[] b = Encoding.UTF8.GetBytes(v);
        int a = 0, bv = 0, c = 0;
        fixed (byte* p = b)
            if (cxrs_update_parse3(p, (nuint)b.Length, &a, &bv, &c) == 0) return null;
        return (a, bv, c);
    }

    internal static bool UpdateNewer(string found, string running)
    {
        byte[] fb = found.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(found);
        byte[] rb = running.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(running);
        fixed (byte* fp = fb, rp = rb)
            return cxrs_update_newer(fp, (nuint)fb.Length, rp, (nuint)rb.Length) != 0;
    }

    internal static int CapabilitiesPackVersion(string v)
    {
        if (v.Length == 0) return 0;
        byte[] b = Encoding.UTF8.GetBytes(v);
        fixed (byte* p = b) return cxrs_update_pack_cap_version(p, (nuint)b.Length);
    }

    internal static (string Version, string[] Changes, Dictionary<string, string> Sums)? UpdateParseManifest(string text)
    {
        byte[] b = text.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(text);
        int cap = Math.Max(b.Length + 256, 512);
        byte[] outBuf = new byte[cap];
        nint need;
        fixed (byte* ip = b, op = outBuf)
            need = cxrs_update_parse_manifest(ip, (nuint)b.Length, op, (nuint)cap);
        if (need < 0) return null;
        int total = (int)need;
        if (total > cap)
        {
            outBuf = new byte[total];
            fixed (byte* ip = b, op = outBuf)
                cxrs_update_parse_manifest(ip, (nuint)b.Length, op, (nuint)total);
        }
        int pos = 0;
        string? ver = ReadUtf8LenString(outBuf, total, ref pos);
        if (ver == null || pos + 4 > total) return null;
        int chgCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(outBuf.AsSpan(pos, 4));
        pos += 4;
        var changes = new string[chgCount];
        for (int i = 0; i < chgCount; i++)
            changes[i] = ReadUtf8LenString(outBuf, total, ref pos) ?? "";
        if (pos + 4 > total) return null;
        int sumCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(outBuf.AsSpan(pos, 4));
        pos += 4;
        var sums = new Dictionary<string, string>(sumCount, StringComparer.Ordinal);
        for (int i = 0; i < sumCount; i++)
        {
            string? zip = ReadUtf8LenString(outBuf, total, ref pos);
            string? sum = ReadUtf8LenString(outBuf, total, ref pos);
            if (zip != null && sum != null) sums.TryAdd(zip, sum);
        }
        return (ver, changes, sums);
    }

    private static string? ReadUtf8LenString(byte[] buf, int total, ref int pos)
    {
        if (pos + 4 > total) return null;
        int len = (int)BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
        pos += 4;
        if (pos + len > total) return null;
        string s = Encoding.UTF8.GetString(buf, pos, len);
        pos += len;
        return s;
    }

    internal static (bool Rejected, HashSet<int> Capture, HashSet<int> Additions) HotkeyPlanArmSet(
        HashSet<int> consented, HashSet<int> proposed, int cap)
    {
        int[] cArr = SetToArray(consented);
        int[] pArr = SetToArray(proposed);
        int outSize = Math.Max(pArr.Length, 1);
        int[] capBuf = new int[outSize];
        int[] addBuf = new int[outSize];
        nuint cl = 0, al = 0;
        byte rej;
        fixed (int* cp = cArr, pp = pArr, ocp = capBuf, oap = addBuf)
            rej = cxrs_hotkey_plan_arm_set(cp, (nuint)cArr.Length, pp, (nuint)pArr.Length, (nuint)Math.Max(cap, 0),
                ocp, (nuint)outSize, &cl, oap, (nuint)outSize, &al);
        var capSet = new HashSet<int>((int)cl);
        for (int i = 0; i < (int)cl; i++) capSet.Add(capBuf[i]);
        var addSet = new HashSet<int>((int)al);
        for (int i = 0; i < (int)al; i++) addSet.Add(addBuf[i]);
        return (rej != 0, capSet, addSet);
    }

    internal static void HotkeyConsentOpen(ref RustConsentModalState state)
    {
        fixed (RustConsentModalState* p = &state) cxrs_hotkey_consent_open(p);
    }

    internal static void HotkeyConsentClose(ref RustConsentModalState state)
    {
        fixed (RustConsentModalState* p = &state) cxrs_hotkey_consent_close(p);
    }

    internal static void HotkeyConsentFocusLost(ref RustConsentModalState state)
    {
        fixed (RustConsentModalState* p = &state) cxrs_hotkey_consent_focus_lost(p);
    }

    internal static RustConsentTextWidths HotkeyConsentTextWidths(float vpW, float scale, float lineH)
    {
        RustConsentTextWidths w = default;
        cxrs_hotkey_consent_text_widths(vpW, scale, lineH, &w);
        return w;
    }

    internal static RustConsentLayout HotkeyConsentLayout(
        float vpW, float vpH, float scale, float lineH,
        uint introLines, uint keyLines, float yesTextW, float noTextW)
    {
        RustConsentLayout l = default;
        cxrs_hotkey_consent_layout(vpW, vpH, scale, lineH, introLines, keyLines, yesTextW, noTextW, &l);
        return l;
    }

    internal static byte HotkeyConsentHitButton(in RustConsentLayout layout, float px, float py)
    {
        fixed (RustConsentLayout* p = &layout) return cxrs_hotkey_consent_hit_button(p, px, py);
    }

    internal static bool HotkeyConsentStepMotion(ref RustConsentModalState state, byte hitBtn)
    {
        fixed (RustConsentModalState* p = &state) return cxrs_hotkey_consent_step_motion(p, hitBtn) != 0;
    }

    internal static byte HotkeyConsentStepButton(ref RustConsentModalState state, bool down, int button, byte hitBtn)
    {
        fixed (RustConsentModalState* p = &state) return cxrs_hotkey_consent_step_button(p, down ? (byte)1 : (byte)0, button, hitBtn);
    }

    internal static byte HotkeyConsentStepKey(ref RustConsentModalState state, uint sdlKey)
    {
        fixed (RustConsentModalState* p = &state) return cxrs_hotkey_consent_step_key(p, sdlKey);
    }

    private static int[] SetToArray(HashSet<int> set)
    {
        if (set.Count == 0) return Array.Empty<int>();
        var arr = new int[set.Count];
        set.CopyTo(arr);
        return arr;
    }

    private static HashSet<int> ReadKeySet(bool isConsented)
    {
        int cap = 64;
        int[] buf = new int[cap];
        nuint need;
        fixed (int* p = buf)
            need = isConsented ? cxrs_hotkey_consented(p, (nuint)cap) : cxrs_hotkey_armed(p, (nuint)cap);
        int total = (int)need;
        if (total > cap)
        {
            buf = new int[total];
            fixed (int* p = buf)
                _ = isConsented ? cxrs_hotkey_consented(p, (nuint)total) : cxrs_hotkey_armed(p, (nuint)total);
        }
        var set = new HashSet<int>(total);
        for (int i = 0; i < total; i++) set.Add(buf[i]);
        return set;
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
