using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct PolicyLineSpan
    {
        public uint LineStart, LineLen, KeyStart, KeyLen, ValStart, ValLen;
        public byte HasEq, Pad0, Pad1, Pad2;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_epoch();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_session();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_bump_epoch();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_bump_session();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_allow_knobs(byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_forbid_knobs(byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_is_holdable(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_set_prop(byte* keyPtr, nuint keyLen, byte* valPtr, nuint valLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_release_prefix(byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_clear();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_reset_props_and_epoch();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_policy_prop_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_policy_stamp_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_has_prefix(byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_try_get_prop(byte* keyPtr, nuint keyLen, byte* outBuf, nuint cap, nuint* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_prop_at(nuint idx, byte* keyBuf, nuint keyCap, nuint* outKLen, byte* valBuf, nuint valCap, nuint* outVLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_stamp(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_get_bool(byte* keyPtr, nuint keyLen, byte def);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_parse_route(byte* valPtr, nuint valLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_scan_lines(byte* payloadPtr, nuint payloadLen, PolicyLineSpan* outSpans, nuint cap, nuint* outTotal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_policy_refusal_last_seq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_policy_refusal_dropped();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_policy_refusal_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_refusal_kind_of(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_refusal_add(byte kind, byte* keyPtr, nuint keyLen, byte* valPtr, nuint valLen, byte* reasonPtr, nuint reasonLen, byte localOnly);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_refusal_forget(byte* keyPtr, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_policy_refusal_forget_prefix(byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_policy_refusal_at(nuint idx, int* outSeq, byte* outKind, byte* keyBuf, nuint keyCap, nuint* outKLen, byte* valBuf, nuint valCap, nuint* outVLen, byte* reasonBuf, nuint reasonCap, nuint* outRLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_prefix_build(byte* packedPtr, nuint packedLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prefix_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_prefix_find(nint h, byte* idPtr, nuint idLen);

    private static int EncodeTruncated(string s, int maxChars, Span<byte> dst)
    {
        ReadOnlySpan<char> slice = s.AsSpan(0, Math.Min(s.Length, maxChars));
        return slice.IsEmpty ? 0 : Encoding.UTF8.GetBytes(slice, dst);
    }

    internal static int PolicyEpoch => cxrs_policy_epoch();
    internal static int PolicySession => cxrs_policy_session();
    internal static int PolicyBumpEpoch() => cxrs_policy_bump_epoch();
    internal static int PolicyBumpSession() => cxrs_policy_bump_session();
    internal static int PolicyPropCount => (int)cxrs_policy_prop_count();
    internal static int PolicyStampCount => (int)cxrs_policy_stamp_count();

    internal static void PolicyAllowKnobs(string prefix)
    {
        Span<byte> buf = stackalloc byte[512];
        int n = Encoding.UTF8.GetByteCount(prefix) <= 512 ? Encoding.UTF8.GetBytes(prefix, buf) : -1;
        if (n >= 0) { fixed (byte* p = buf) cxrs_policy_allow_knobs(p, (nuint)n); return; }
        byte[] a = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* p = a) cxrs_policy_allow_knobs(p, (nuint)a.Length);
    }

    internal static void PolicyForbidKnobs(string prefix)
    {
        Span<byte> buf = stackalloc byte[512];
        int n = Encoding.UTF8.GetByteCount(prefix) <= 512 ? Encoding.UTF8.GetBytes(prefix, buf) : -1;
        if (n >= 0) { fixed (byte* p = buf) cxrs_policy_forbid_knobs(p, (nuint)n); return; }
        byte[] a = Encoding.UTF8.GetBytes(prefix);
        fixed (byte* p = a) cxrs_policy_forbid_knobs(p, (nuint)a.Length);
    }

    internal static bool PolicyIsHoldable(string key)
    {
        byte[] a = Encoding.UTF8.GetBytes(key);
        fixed (byte* p = a) return cxrs_policy_is_holdable(p, (nuint)a.Length) != 0;
    }

    internal static bool PolicySetProp(string key, string value)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        byte[] vb = value.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(value);
        fixed (byte* kp = kb, vp = vb)
            return cxrs_policy_set_prop(kp, (nuint)kb.Length, vp, (nuint)vb.Length) != 0;
    }

    internal static void PolicyReleasePrefix(string prefix)
    {
        byte[] pb = prefix.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(prefix);
        fixed (byte* p = pb) cxrs_policy_release_prefix(p, (nuint)pb.Length);
    }

    internal static void PolicyClear() => cxrs_policy_clear();
    internal static void PolicyResetPropsAndEpoch() => cxrs_policy_reset_props_and_epoch();

    internal static bool PolicyHasPrefix(string prefix)
    {
        byte[] pb = prefix.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(prefix);
        fixed (byte* p = pb) return cxrs_policy_has_prefix(p, (nuint)pb.Length) != 0;
    }

    internal static bool PolicyTryGetProp(string key, out string value)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        Span<byte> stk = stackalloc byte[512];
        nuint need = 0;
        byte found;
        fixed (byte* kp = kb, sp = stk)
            found = cxrs_policy_try_get_prop(kp, (nuint)kb.Length, sp, 512, &need);
        if (found == 0) { value = ""; return false; }
        int len = (int)need;
        if (len <= 512) { value = Encoding.UTF8.GetString(stk[..len]); return true; }
        byte[] big = new byte[len];
        fixed (byte* kp = kb, bp = big)
            cxrs_policy_try_get_prop(kp, (nuint)kb.Length, bp, (nuint)len, &need);
        value = Encoding.UTF8.GetString(big);
        return true;
    }

    internal static void PolicyAppendPropsReport(StringBuilder sb)
    {
        int count = PolicyPropCount;
        Span<byte> kstk = stackalloc byte[512];
        Span<byte> vstk = stackalloc byte[512];
        for (int i = 0; i < count; i++)
        {
            nuint kl = 0, vl = 0;
            byte ok;
            fixed (byte* kp = kstk, vp = vstk)
                ok = cxrs_policy_prop_at((nuint)i, kp, 512, &kl, vp, 512, &vl);
            if (ok == 0) break;
            string ks = kl <= 512 ? Encoding.UTF8.GetString(kstk[..(int)kl]) : ReadLargePropPart(i, true, (int)kl);
            string vs = vl <= 512 ? Encoding.UTF8.GetString(vstk[..(int)vl]) : ReadLargePropPart(i, false, (int)vl);
            sb.Append('\n').Append("  ").Append(ks).Append('=').Append(vs);
        }
    }

    private static string ReadLargePropPart(int i, bool keyPart, int len)
    {
        byte[] buf = new byte[len];
        nuint outLen = 0;
        fixed (byte* p = buf)
        {
            if (keyPart) cxrs_policy_prop_at((nuint)i, p, (nuint)len, &outLen, null, 0, null);
            else cxrs_policy_prop_at((nuint)i, null, 0, null, p, (nuint)len, &outLen);
        }
        return Encoding.UTF8.GetString(buf, 0, Math.Min(len, (int)outLen));
    }

    internal static int PolicyStamp(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* kp = kb) return cxrs_policy_stamp(kp, (nuint)kb.Length);
    }

    internal static bool PolicyBool(string key, bool def)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* kp = kb) return cxrs_policy_get_bool(kp, (nuint)kb.Length, def ? (byte)1 : (byte)0) != 0;
    }

    internal static PolicyRoute PolicyParseRoute(string val)
    {
        byte[] vb = val.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(val);
        fixed (byte* vp = vb)
        {
            return cxrs_policy_parse_route(vp, (nuint)vb.Length) switch
            {
                1 => PolicyRoute.Deny,
                2 => PolicyRoute.Server,
                _ => PolicyRoute.Engine,
            };
        }
    }

    internal static bool PolicyScanLines(byte[] utf8, out PolicyLineSpan[] spans, out int total)
    {
        nuint t = 0;
        var tmp = new PolicyLineSpan[ServerPolicy.MaxLines];
        byte ok;
        fixed (byte* p = utf8)
        fixed (PolicyLineSpan* sp = tmp)
            ok = cxrs_policy_scan_lines(p, (nuint)utf8.Length, sp, (nuint)tmp.Length, &t);
        total = (int)t;
        if (ok == 0) { spans = Array.Empty<PolicyLineSpan>(); return false; }
        spans = total == tmp.Length ? tmp : tmp[..total];
        return true;
    }

    internal static int PolicyRefusalLastSeq => cxrs_policy_refusal_last_seq();
    internal static int PolicyRefusalDropped => (int)cxrs_policy_refusal_dropped();

    internal static RefusalKind PolicyRefusalKindOf(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* p = kb) return (RefusalKind)cxrs_policy_refusal_kind_of(p, (nuint)kb.Length);
    }

    /// <summary>UTF-8 encodes into stack buffers so duplicate refusals allocate zero managed bytes.</summary>
    internal static bool PolicyRefusalAdd(RefusalKind kind, string key, string value, string reason, bool localOnly = false)
    {
        Span<byte> kb = stackalloc byte[300];
        Span<byte> vb = stackalloc byte[200];
        Span<byte> rb = stackalloc byte[490];
        int kl = EncodeTruncated(key, PolicyRefusals.MaxKey, kb);
        int vl = EncodeTruncated(value, PolicyRefusals.MaxValue, vb);
        int rl = EncodeTruncated(reason, PolicyRefusals.MaxReason, rb);
        fixed (byte* kp = kb, vp = vb, rp = rb)
            return cxrs_policy_refusal_add((byte)kind, kp, (nuint)kl, vp, (nuint)vl, rp, (nuint)rl, localOnly ? (byte)1 : (byte)0) != 0;
    }

    internal static void PolicyRefusalForget(string key)
    {
        byte[] kb = Encoding.UTF8.GetBytes(key);
        fixed (byte* p = kb) cxrs_policy_refusal_forget(p, (nuint)kb.Length);
    }

    internal static void PolicyRefusalForgetPrefix(string prefix)
    {
        byte[] pb = prefix.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(prefix);
        fixed (byte* p = pb) cxrs_policy_refusal_forget_prefix(p, (nuint)pb.Length);
    }

    internal static PolicyRefusal[] PolicyRefusalAll()
    {
        int n = (int)cxrs_policy_refusal_count();
        if (n == 0) return Array.Empty<PolicyRefusal>();
        var list = new List<PolicyRefusal>(n);
        Span<byte> kbuf = stackalloc byte[384];
        Span<byte> vbuf = stackalloc byte[256];
        Span<byte> rbuf = stackalloc byte[640];
        for (int i = 0; i < n; i++)
        {
            int seq = 0;
            byte kind = 0;
            nuint kl = 0, vl = 0, rl = 0;
            byte ok;
            fixed (byte* kp = kbuf, vp = vbuf, rp = rbuf)
                ok = cxrs_policy_refusal_at((nuint)i, &seq, &kind, kp, 384, &kl, vp, 256, &vl, rp, 640, &rl);
            if (ok == 0) break;
            list.Add(new PolicyRefusal(
                seq,
                (RefusalKind)kind,
                Encoding.UTF8.GetString(kbuf[..(int)Math.Min(kl, 384)]),
                Encoding.UTF8.GetString(vbuf[..(int)Math.Min(vl, 256)]),
                Encoding.UTF8.GetString(rbuf[..(int)Math.Min(rl, 640)])));
        }
        return list.ToArray();
    }

    internal static nint PrefixBuild(IReadOnlyList<string> keys)
    {
        if (keys.Count == 0) return 0;
        var packed = new List<byte>(keys.Count * 16);
        Span<byte> lenBytes = stackalloc byte[4];
        foreach (string k in keys)
        {
            byte[] kb = Encoding.UTF8.GetBytes(k);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(lenBytes, (uint)kb.Length);
            packed.Add(lenBytes[0]);
            packed.Add(lenBytes[1]);
            packed.Add(lenBytes[2]);
            packed.Add(lenBytes[3]);
            packed.AddRange(kb);
        }
        byte[] arr = packed.ToArray();
        fixed (byte* p = arr) return cxrs_prefix_build(p, (nuint)arr.Length);
    }

    internal static void PrefixFree(nint h)
    {
        if (h != 0) cxrs_prefix_free(h);
    }

    internal static int PrefixFind(nint h, ReadOnlySpan<char> id)
    {
        if (h == 0) return -1;
        int n = Encoding.UTF8.GetByteCount(id);
        if (n <= 512)
        {
            Span<byte> stk = stackalloc byte[512];
            Encoding.UTF8.GetBytes(id, stk);
            fixed (byte* p = stk) return cxrs_prefix_find(h, p, (nuint)n);
        }
        byte[] heap = Encoding.UTF8.GetBytes(id.ToString());
        fixed (byte* p = heap) return cxrs_prefix_find(h, p, (nuint)heap.Length);
    }
}
