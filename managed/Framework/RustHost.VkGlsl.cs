using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Owned Rust byte buffer returned by Phase 16 Slice 3 FFI entry points.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP16GlslBuf
{
    public byte* Ptr;
    public nuint Len;
    public nuint Cap;
}

/// <summary>Device capability &amp; limit probe struct matching <c>cx_core::vk_glsl_core::TcDeviceRequirements</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16TcDeviceReq
{
    public uint ApiVersion;
    public uint MaxPushConstantsSize;
    public uint MaxBindlessSamplers;
    public byte HasSwapchain;
    public byte HasVk13Core;
    public byte HasDrawParameters;
    public byte HasDrawIndirectCount;
    public byte HasTimelineSemaphore;
    public byte HasShaderOutputLayer;
    public byte HasDescriptorIndexing;
    public byte HasMultiDrawIndirect;
    public byte HasDrawIndirectFirstInstance;
    public byte HasTextureCompressionBc;
    public byte HasImageCubeArray;
    public byte HasIndependentBlend;
    public byte HasRobustBufferAccess;
    public byte HasGeometryShader;
    public byte HasGraphicsComputeQueue;
    private byte _pad;
}

/// <summary>One opaque declaration scanned by Rust <c>glsl_scan_opaques</c>.</summary>
internal readonly record struct RustP16GlslOpaqueSpan(
    string Type, string Name, uint? Binding, uint? Set, byte BindKind, int ArrayLen);

/// <summary>One loose uniform member reported by the Rust GLSL translator.</summary>
internal readonly record struct RustP16GlslLoose(string Type, string Name, string Array);

/// <summary>One opaque/block declaration reported by the Rust GLSL translator.</summary>
internal readonly record struct RustP16GlslOpaque(string Name, string Type, uint Set, uint Binding, byte Kind);

/// <summary>Decoded result of a Rust GLSL graphics, compute, or mesh program translation.</summary>
internal sealed class RustP16GlslProgram
{
    public string Vs = "", Fs = "", Cs = "", Ts = "", Ms = "";
    public readonly List<RustP16GlslLoose> Loose = new();
    public readonly List<RustP16GlslOpaque> Opaques = new();
    public readonly List<string> Initializers = new();
    public string? Error;
}

public static unsafe partial class RustHost
{
    // ---- Shared buffer free ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_glsl_buf_free(byte* ptr, nuint len, nuint cap);

    private static byte[] TakeP16GlslBytes(RustP16GlslBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return [];
            var dst = new byte[(int)buf.Len];
            new ReadOnlySpan<byte>(buf.Ptr, (int)buf.Len).CopyTo(dst);
            return dst;
        }
        finally
        {
            cxrs_p16_glsl_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    private static string TakeP16GlslString(RustP16GlslBuf buf)
    {
        try
        {
            if (buf.Ptr == null || buf.Len == 0) return "";
            return Encoding.UTF8.GetString(buf.Ptr, (int)buf.Len);
        }
        finally
        {
            cxrs_p16_glsl_buf_free(buf.Ptr, buf.Len, buf.Cap);
        }
    }

    // ---- 1. Rhi/Bounds ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_bounds_inside(ulong at, ulong n, ulong size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_bounds_inside_i64(long at, long n, long size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_bounds_in_words(ulong at, ulong n, ulong size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_bounds_in_words_i64(long at, long n, long size);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P16BoundsInside(ulong at, ulong n, ulong size)
        => cxrs_p16_bounds_inside(at, n, size) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P16BoundsInside(long at, long n, long size)
        => cxrs_p16_bounds_inside_i64(at, n, size) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P16BoundsInWords(ulong at, ulong n, ulong size)
        => cxrs_p16_bounds_in_words(at, n, size) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P16BoundsInWords(long at, long bytes, long size)
        => cxrs_p16_bounds_in_words_i64(at, bytes, size) != 0;

    // ---- 2. LooseBlock ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_loose_align_up(nuint offset, nuint align, nuint* outAligned);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_loose_ring_capacity(nuint current, nuint needed, nuint* outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_loose_block_align(int bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_loose_member_span(
        int offset, int bytes, int stride, int elem, int writeBytes, int blockLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_loose_is_int_kind(byte* tyPtr, nuint tyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_loose_array_stride(int size, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_loose_std140_type(
        byte* tyPtr, nuint tyLen, uint arrayLen, uint* outAlign, uint* outSize, uint* outStride);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_loose_std140_pack(
        nuint curOffset, nuint baseAlign, nuint byteSize, nuint* outOff, nuint* outNext);

    internal static bool P16LooseAlignUp(nuint offset, nuint align, out nuint aligned)
    {
        nuint v = 0;
        bool ok = cxrs_p16_loose_align_up(offset, align, &v) != 0;
        aligned = v;
        return ok;
    }

    internal static bool P16LooseRingCapacity(nuint current, nuint needed, out nuint cap)
    {
        nuint v = 0;
        bool ok = cxrs_p16_loose_ring_capacity(current, needed, &v) != 0;
        cap = v;
        return ok;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P16LooseBlockAlign(int bytes) => cxrs_p16_loose_block_align(bytes);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P16LooseMemberSpan(int offset, int bytes, int stride, int elem, int writeBytes, int blockLen)
        => cxrs_p16_loose_member_span(offset, bytes, stride, elem, writeBytes, blockLen);

    internal static bool P16LooseIsIntKind(string type)
    {
        if (string.IsNullOrEmpty(type)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(type);
        fixed (byte* p = bytes)
            return cxrs_p16_loose_is_int_kind(p, (nuint)bytes.Length) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P16LooseArrayStride(int size, int count) => cxrs_p16_loose_array_stride(size, count);

    internal static bool P16LooseStd140Type(string type, uint arrayLen, out uint align, out uint size, out uint stride)
    {
        align = 0; size = 0; stride = 0;
        if (string.IsNullOrEmpty(type)) return false;
        byte[] bytes = Encoding.UTF8.GetBytes(type);
        uint al = 0, sz = 0, st = 0;
        bool ok;
        fixed (byte* p = bytes)
            ok = cxrs_p16_loose_std140_type(p, (nuint)bytes.Length, arrayLen, &al, &sz, &st) != 0;
        align = al; size = sz; stride = st;
        return ok;
    }

    internal static bool P16LooseStd140Pack(nuint curOffset, nuint baseAlign, nuint byteSize, out nuint aligned, out nuint next)
    {
        nuint a = 0, n = 0;
        bool ok = cxrs_p16_loose_std140_pack(curOffset, baseAlign, byteSize, &a, &n) != 0;
        aligned = a; next = n;
        return ok;
    }

    // ---- 3. VkGlsl ----

    internal const byte P16PushFillOther = 0;
    internal const byte P16PushFillInt = 1;
    internal const byte P16PushFillUint = 2;
    internal const byte P16PushFillFloat = 3;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_mask(byte* srcPtr, nuint srcLen, RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_resolve_int(
        byte* exprPtr, nuint exprLen, byte* srcPtr, nuint srcLen, int* outVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p16_glsl_scan_opaques(byte* srcPtr, nuint srcLen, RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_bindless_cap(
        byte* srcPtr, nuint srcLen, byte* outUsed, RustP16GlslBuf* outBuf, RustP16GlslBuf* outErr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_translate(
        byte* vsPtr, nuint vsLen, byte* fsPtr, nuint fsLen,
        byte* unitsPtr, nuint unitsLen, byte* tailPtr, nuint tailLen,
        int tailBytes, byte glDepth, byte pull, byte scalarBlocks,
        RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_compute(
        byte* csPtr, nuint csLen,
        byte* unitsPtr, nuint unitsLen, byte* tailPtr, nuint tailLen,
        int tailBytes, byte scalarBlocks,
        RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_mesh(
        byte* tsPtr, nuint tsLen, byte* msPtr, nuint msLen, byte* fsPtr, nuint fsLen,
        byte* unitsPtr, nuint unitsLen, byte scalarBlocks,
        RustP16GlslBuf* outBuf);

    internal static string P16GlslMask(string src)
    {
        if (string.IsNullOrEmpty(src)) return "";
        byte[] bytes = Encoding.UTF8.GetBytes(src);
        RustP16GlslBuf buf = default;
        fixed (byte* p = bytes)
            _ = cxrs_p16_glsl_mask(p, (nuint)bytes.Length, &buf);
        return TakeP16GlslString(buf);
    }

    internal static int? P16GlslResolveInt(string expr, string src)
    {
        byte[] eb = string.IsNullOrEmpty(expr) ? [] : Encoding.UTF8.GetBytes(expr);
        byte[] sb = string.IsNullOrEmpty(src) ? [] : Encoding.UTF8.GetBytes(src);
        int val = 0;
        fixed (byte* ep = eb)
        fixed (byte* sp = sb)
        {
            if (cxrs_p16_glsl_resolve_int(ep, (nuint)eb.Length, sp, (nuint)sb.Length, &val) != 0)
                return val;
        }
        return null;
    }

    internal static List<RustP16GlslOpaqueSpan> P16GlslScanOpaques(string src)
    {
        var list = new List<RustP16GlslOpaqueSpan>();
        if (string.IsNullOrEmpty(src)) return list;
        byte[] srcBytes = Encoding.UTF8.GetBytes(src);
        RustP16GlslBuf buf = default;
        fixed (byte* p = srcBytes)
            _ = cxrs_p16_glsl_scan_opaques(p, (nuint)srcBytes.Length, &buf);
        byte[] packed = TakeP16GlslBytes(buf);
        if (packed.Length < 4) return list;
        int count = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(0, 4));
        int pos = 4;
        for (int i = 0; i < count && pos + 32 <= packed.Length; i++)
        {
            uint tStart = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            uint tLen = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 4, 4));
            uint nStart = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 8, 4));
            uint nLen = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 12, 4));
            uint set = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 16, 4));
            uint binding = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 20, 4));
            int arrLen = BinaryPrimitives.ReadInt32LittleEndian(packed.AsSpan(pos + 24, 4));
            byte hasSet = packed[pos + 28];
            byte hasBinding = packed[pos + 29];
            byte bindKind = packed[pos + 30];
            pos += 32;
            string ty = Encoding.UTF8.GetString(srcBytes, (int)tStart, (int)tLen);
            string nm = Encoding.UTF8.GetString(srcBytes, (int)nStart, (int)nLen);
            list.Add(new RustP16GlslOpaqueSpan(
                ty, nm, hasBinding != 0 ? binding : null, hasSet != 0 ? set : null, bindKind, arrLen));
        }
        return list;
    }

    internal static bool P16GlslBindlessCap(string src, out string rewritten, out bool used, out string? error)
    {
        byte[] sb = string.IsNullOrEmpty(src) ? [] : Encoding.UTF8.GetBytes(src);
        byte u = 0;
        RustP16GlslBuf outBuf = default, errBuf = default;
        byte ok;
        fixed (byte* p = sb)
            ok = cxrs_p16_glsl_bindless_cap(p, (nuint)sb.Length, &u, &outBuf, &errBuf);
        bool errTaken = false;
        try
        {
            rewritten = TakeP16GlslString(outBuf);
            errTaken = true;
            string errStr = TakeP16GlslString(errBuf);
            used = u != 0;
            error = errStr.Length > 0 ? errStr : null;
            return ok != 0;
        }
        finally
        {
            if (!errTaken)
                cxrs_p16_glsl_buf_free(errBuf.Ptr, errBuf.Len, errBuf.Cap);
        }
    }

    private static byte[] PackUnits(IReadOnlyDictionary<string, uint> units)
    {
        if (units.Count == 0) return [];
        int cap = 4;
        foreach (var kv in units) cap += 4 + Encoding.UTF8.GetByteCount(kv.Key) + 4;
        byte[] buf = new byte[cap];
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(0, 4), (uint)units.Count);
        int pos = 4;
        foreach (var kv in units)
        {
            int n = Encoding.UTF8.GetBytes(kv.Key, buf.AsSpan(pos + 4));
            BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(pos, 4), (uint)n);
            pos += 4 + n;
            BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(pos, 4), kv.Value);
            pos += 4;
        }
        return buf;
    }

    private static byte[] PackTail(ReadOnlySpan<(string Type, string Name, int At, byte FillKind, string FillName)> tail)
    {
        if (tail.Length == 0) return [];
        int cap = 4;
        for (int i = 0; i < tail.Length; i++)
            cap += 4 + Encoding.UTF8.GetByteCount(tail[i].Type)
                 + 4 + Encoding.UTF8.GetByteCount(tail[i].Name)
                 + 4 + 1
                 + 4 + Encoding.UTF8.GetByteCount(tail[i].FillName);
        byte[] buf = new byte[cap];
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(0, 4), (uint)tail.Length);
        int pos = 4;
        for (int i = 0; i < tail.Length; i++)
        {
            var m = tail[i];
            int tn = Encoding.UTF8.GetBytes(m.Type, buf.AsSpan(pos + 4));
            BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(pos, 4), (uint)tn);
            pos += 4 + tn;
            int nn = Encoding.UTF8.GetBytes(m.Name, buf.AsSpan(pos + 4));
            BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(pos, 4), (uint)nn);
            pos += 4 + nn;
            BinaryPrimitives.WriteInt32LittleEndian(buf.AsSpan(pos, 4), m.At);
            pos += 4;
            buf[pos++] = m.FillKind;
            int fn = Encoding.UTF8.GetBytes(m.FillName, buf.AsSpan(pos + 4));
            BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(pos, 4), (uint)fn);
            pos += 4 + fn;
        }
        return buf;
    }

    private static string ReadPackStr(byte[] buf, ref int pos)
    {
        if (pos + 4 > buf.Length) return "";
        int len = (int)BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
        pos += 4;
        if (len <= 0 || pos + len > buf.Length) return "";
        string s = Encoding.UTF8.GetString(buf, pos, len);
        pos += len;
        return s;
    }

    private static RustP16GlslProgram UnpackProgram(byte[] packed)
    {
        var r = new RustP16GlslProgram();
        if (packed.Length < 1) return r;
        int pos = 0;
        byte hasErr = packed[pos++];
        string errText = ReadPackStr(packed, ref pos);
        if (hasErr != 0) r.Error = errText;
        r.Vs = ReadPackStr(packed, ref pos);
        r.Fs = ReadPackStr(packed, ref pos);
        r.Cs = ReadPackStr(packed, ref pos);
        r.Ts = ReadPackStr(packed, ref pos);
        r.Ms = ReadPackStr(packed, ref pos);

        if (pos + 4 <= packed.Length)
        {
            int looseCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            for (int i = 0; i < looseCount && pos < packed.Length; i++)
            {
                string ty = ReadPackStr(packed, ref pos);
                string nm = ReadPackStr(packed, ref pos);
                string arr = ReadPackStr(packed, ref pos);
                r.Loose.Add(new RustP16GlslLoose(ty, nm, arr));
            }
        }
        if (pos + 4 <= packed.Length)
        {
            int opCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            for (int i = 0; i < opCount && pos < packed.Length; i++)
            {
                string nm = ReadPackStr(packed, ref pos);
                string ty = ReadPackStr(packed, ref pos);
                if (pos + 9 > packed.Length) break;
                uint set = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
                uint binding = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 4, 4));
                byte kind = packed[pos + 8];
                pos += 9;
                r.Opaques.Add(new RustP16GlslOpaque(nm, ty, set, binding, kind));
            }
        }
        if (pos + 4 <= packed.Length)
        {
            int initCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            for (int i = 0; i < initCount && pos < packed.Length; i++)
                r.Initializers.Add(ReadPackStr(packed, ref pos));
        }
        return r;
    }

    internal static RustP16GlslProgram P16GlslTranslate(
        string vs, string fs, IReadOnlyDictionary<string, uint> units,
        ReadOnlySpan<(string Type, string Name, int At, byte FillKind, string FillName)> tail,
        int tailBytes, bool glDepth, bool pull, bool scalarBlocks)
    {
        byte[] vb = string.IsNullOrEmpty(vs) ? [] : Encoding.UTF8.GetBytes(vs);
        byte[] fb = string.IsNullOrEmpty(fs) ? [] : Encoding.UTF8.GetBytes(fs);
        byte[] ub = PackUnits(units);
        byte[] tb = PackTail(tail);
        RustP16GlslBuf outBuf = default;
        fixed (byte* vp = vb)
        fixed (byte* fp = fb)
        fixed (byte* up = ub)
        fixed (byte* tp = tb)
        {
            _ = cxrs_p16_glsl_translate(
                vp, (nuint)vb.Length, fp, (nuint)fb.Length,
                up, (nuint)ub.Length, tp, (nuint)tb.Length,
                tailBytes, glDepth ? (byte)1 : (byte)0, pull ? (byte)1 : (byte)0,
                scalarBlocks ? (byte)1 : (byte)0, &outBuf);
        }
        return UnpackProgram(TakeP16GlslBytes(outBuf));
    }

    internal static RustP16GlslProgram P16GlslCompute(
        string cs, IReadOnlyDictionary<string, uint> units,
        ReadOnlySpan<(string Type, string Name, int At, byte FillKind, string FillName)> tail,
        int tailBytes, bool scalarBlocks)
    {
        byte[] cb = string.IsNullOrEmpty(cs) ? [] : Encoding.UTF8.GetBytes(cs);
        byte[] ub = PackUnits(units);
        byte[] tb = PackTail(tail);
        RustP16GlslBuf outBuf = default;
        fixed (byte* cp = cb)
        fixed (byte* up = ub)
        fixed (byte* tp = tb)
        {
            _ = cxrs_p16_glsl_compute(
                cp, (nuint)cb.Length,
                up, (nuint)ub.Length, tp, (nuint)tb.Length,
                tailBytes, scalarBlocks ? (byte)1 : (byte)0, &outBuf);
        }
        return UnpackProgram(TakeP16GlslBytes(outBuf));
    }

    internal static RustP16GlslProgram P16GlslMesh(
        string ts, string ms, string fs, IReadOnlyDictionary<string, uint> units, bool scalarBlocks)
    {
        byte[] tb = string.IsNullOrEmpty(ts) ? [] : Encoding.UTF8.GetBytes(ts);
        byte[] mb = string.IsNullOrEmpty(ms) ? [] : Encoding.UTF8.GetBytes(ms);
        byte[] fb = string.IsNullOrEmpty(fs) ? [] : Encoding.UTF8.GetBytes(fs);
        byte[] ub = PackUnits(units);
        RustP16GlslBuf outBuf = default;
        fixed (byte* tp = tb)
        fixed (byte* mp = mb)
        fixed (byte* fp = fb)
        fixed (byte* up = ub)
        {
            _ = cxrs_p16_glsl_mesh(
                tp, (nuint)tb.Length, mp, (nuint)mb.Length, fp, (nuint)fb.Length,
                up, (nuint)ub.Length, scalarBlocks ? (byte)1 : (byte)0, &outBuf);
        }
        return UnpackProgram(TakeP16GlslBytes(outBuf));
    }

    // ---- 4. VulkanToolchain ----

    internal const byte P16TcVendorNone = 0;
    internal const byte P16TcVendorNvidia = 1;
    internal const byte P16TcVendorAmd = 2;
    internal const byte P16TcVendorIntel = 3;
    internal const byte P16TcVendorOther = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p16_tc_version_pack(uint variant, uint major, uint minor, uint patch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_tc_version_at_least(uint api, uint minMajor, uint minMinor, uint minPatch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_tc_classify_vendor(uint vendorId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_tc_device_rank(uint devType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_tc_uuid_matches(byte* aPtr, nuint aLen, byte* bPtr, nuint bLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_tc_score_device(uint devType, uint apiVersion, byte uuidMatched, byte hasRequired);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_tc_check_refusal(RustP16TcDeviceReq* req);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_tc_is_no_usable_driver(int vkResult);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_tc_has_unresolved_include(byte* srcPtr, nuint srcLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_tc_sanitize_ascii(byte* buf, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p16_tc_precompile_workers(nuint misses, nuint cpuCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_tc_spirv_header_valid(byte* bytes, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_tc_cache_key_header(uint cacheVersion, uint shaderKind, byte* out8, nuint outCap);

    internal static uint P16TcVersionPack(uint variant, uint major, uint minor, uint patch)
        => cxrs_p16_tc_version_pack(variant, major, minor, patch);

    internal static bool P16TcVersionAtLeast(uint api, uint minMajor, uint minMinor, uint minPatch)
        => cxrs_p16_tc_version_at_least(api, minMajor, minMinor, minPatch) != 0;

    internal static byte P16TcClassifyVendor(uint vendorId)
        => cxrs_p16_tc_classify_vendor(vendorId);

    internal static string P16TcVendorLabel(uint vendorId)
        => cxrs_p16_tc_classify_vendor(vendorId) switch
        {
            P16TcVendorNone => "",
            P16TcVendorNvidia => "NVIDIA Corporation",
            P16TcVendorAmd => "AMD",
            P16TcVendorIntel => "Intel",
            _ => $"Vulkan vendor 0x{vendorId:x4}",
        };

    internal static int P16TcDeviceRank(uint devType) => cxrs_p16_tc_device_rank(devType);

    internal static bool P16TcUuidMatches(ReadOnlySpan<byte> a, ReadOnlySpan<byte> b)
    {
        fixed (byte* ap = a)
        fixed (byte* bp = b)
            return cxrs_p16_tc_uuid_matches(ap, (nuint)a.Length, bp, (nuint)b.Length) != 0;
    }

    internal static int P16TcScoreDevice(uint devType, uint apiVersion, bool uuidMatched, bool hasRequired)
        => cxrs_p16_tc_score_device(devType, apiVersion, uuidMatched ? (byte)1 : (byte)0, hasRequired ? (byte)1 : (byte)0);

    internal static byte P16TcCheckRefusal(in RustP16TcDeviceReq req)
    {
        fixed (RustP16TcDeviceReq* p = &req)
            return cxrs_p16_tc_check_refusal(p);
    }

    internal static bool P16TcIsNoUsableDriver(int vkResult)
        => cxrs_p16_tc_is_no_usable_driver(vkResult) != 0;

    internal static bool P16TcHasUnresolvedInclude(ReadOnlySpan<char> source)
    {
        if (source.Length < 8) return false;
        int byteCount = Encoding.UTF8.GetByteCount(source);
        byte[] bytes = new byte[byteCount];
        Encoding.UTF8.GetBytes(source, bytes);
        fixed (byte* p = bytes)
            return cxrs_p16_tc_has_unresolved_include(p, (nuint)bytes.Length) != 0;
    }

    internal static void P16TcSanitizeAscii(Span<byte> utf8)
    {
        if (utf8.IsEmpty) return;
        fixed (byte* p = utf8)
            cxrs_p16_tc_sanitize_ascii(p, (nuint)utf8.Length);
    }

    internal static int P16TcPrecompileWorkers(int misses, int cpuCount)
        => (int)cxrs_p16_tc_precompile_workers((nuint)Math.Max(0, misses), (nuint)Math.Max(0, cpuCount));

    internal static bool P16TcSpirvHeaderValid(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes)
            return cxrs_p16_tc_spirv_header_valid(p, (nuint)bytes.Length) != 0;
    }

    internal static bool P16TcWriteCacheKeyHeader(uint cacheVersion, uint shaderKind, Span<byte> dst)
    {
        fixed (byte* p = dst)
            return cxrs_p16_tc_cache_key_header(cacheVersion, shaderKind, p, (nuint)dst.Length) != 0;
    }
}
