using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Framework;

/// <summary>Owned Rust byte buffer returned by Phase 16 Slice 3 FFI entry points.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustP16GlslBuf
{
    public byte* Ptr;
    public nuint Len;
    public nuint Cap;
}

/// <summary>Where one member of a reflected block sits (<c>MemberLayout</c>, <c>cx_core::graphics::vk::spirv</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSpirvMember
{
    public int Offset, Size;
}

/// <summary>A reflected block (<c>BlockReflectResult</c>, <c>cx_core::graphics::vk::spirv</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSpirvBlock
{
    public byte Found;
    public uint MemberCount;
    public int BlockBytes;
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
    private static extern int cxrs_p16_loose_block_align(int bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_loose_member_span(
        int offset, int bytes, int stride, int elem, int writeBytes, int blockLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_loose_is_int_kind(byte* tyPtr, nuint tyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_loose_array_stride(int size, int count);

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

    // ---- 3. The GLSL translator (cx_core::graphics::vk::glsl) ----

    /// <summary>What the field that fills a push member is, which the translator holds against the member's GLSL type.</summary>
    internal const byte P16PushFillOther = 0;
    internal const byte P16PushFillInt = 1;
    internal const byte P16PushFillFloat = 3;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p16_glsl_scan_opaques(byte* srcPtr, nuint srcLen, RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_translate(
        byte* vsPtr, nuint vsLen, byte* fsPtr, nuint fsLen,
        byte* unitsPtr, nuint unitsLen, byte* tailPtr, nuint tailLen,
        int tailBytes, byte glDepth, byte pull, byte scalarBlocks, byte exact,
        RustP16GlslBuf* outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_glsl_compute(
        byte* csPtr, nuint csLen, byte* unitsPtr, nuint unitsLen, byte scalarBlocks, RustP16GlslBuf* outBuf);

    /// <summary>Every sampler, image and texture <paramref name="src"/> declares at file scope, in order: its type,
    /// name, the literal <c>binding</c> its layout names (null when it names none or names a non-literal) and what it
    /// binds as. Comments are not read, and a caller that asks the kind need not match the type as text.</summary>
    internal static List<(string Type, string Name, uint? Binding, VkBindKind Kind)> GlslOpaques(string src)
    {
        var list = new List<(string, string, uint?, VkBindKind)>();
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
            uint binding = BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos + 20, 4));
            byte hasBinding = packed[pos + 29];
            byte bindKind = packed[pos + 30];
            pos += 32;
            string ty = Encoding.UTF8.GetString(srcBytes, (int)tStart, (int)tLen);
            string nm = Encoding.UTF8.GetString(srcBytes, (int)nStart, (int)nLen);
            list.Add((ty, nm, hasBinding != 0 ? binding : null, (VkBindKind)bindKind));
        }
        return list;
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

    private static uint ReadPackU32(byte[] buf, ref int pos)
    {
        if (pos + 4 > buf.Length) return 0;
        uint v = BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(pos, 4));
        pos += 4;
        return v;
    }

    private static VkProgramText UnpackProgram(byte[] packed)
    {
        var r = new VkProgramText();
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
                r.Loose.Add(new VkLoose(ty, nm, arr));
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
                r.Opaques.Add(new VkOpaque(nm, ty, set, binding, (VkBindKind)kind));
            }
        }
        if (pos + 4 <= packed.Length)
        {
            int initCount = (int)BinaryPrimitives.ReadUInt32LittleEndian(packed.AsSpan(pos, 4));
            pos += 4;
            for (int i = 0; i < initCount && pos < packed.Length; i++)
                r.Initializers.Add(ReadPackStr(packed, ref pos));
        }
        int reads = Unsafe.SizeOf<RustAlloyReads>();
        if (pos + reads + 4 <= packed.Length)
        {
            r.Reads = MemoryMarshal.Read<RustAlloyReads>(packed.AsSpan(pos));
            pos += reads;
            int len = (int)ReadPackU32(packed, ref pos) * Unsafe.SizeOf<RustAlloyPlanEntry>();
            if (len <= packed.Length - pos) r.Plan = MemoryMarshal.Cast<byte, RustAlloyPlanEntry>(packed.AsSpan(pos, len)).ToArray();
        }
        return r;
    }

    /// <summary>Both stages of a pair C# composed as Vulkan GLSL, by the translator every program of Rust's goes through.
    /// <paramref name="units"/> names the binding of every sampler or image declared without one; a declaration it does not
    /// name is an error. <paramref name="tail"/> names the scalars the pair takes from the push block instead of its loose
    /// one, <paramref name="tailBytes"/> the size of the struct that fills them; <paramref name="glDepth"/> moves GL's clip
    /// depth to Vulkan's; <paramref name="pull"/> adds the push block's <c>uPull</c> to clip z after the stage's own main;
    /// <paramref name="exact"/> has the fragment stage compiled with exact float arithmetic, as a server's own is. Its blocks are
    /// laid out as the session's are (<see cref="VulkanToolchain.ScalarBlocks"/>).</summary>
    internal static VkProgramText GlslPair(
        string vs, string fs, IReadOnlyDictionary<string, uint> units, bool glDepth = true, bool pull = false, bool exact = false,
        ReadOnlySpan<(string Type, string Name, int At, byte FillKind, string FillName)> tail = default, int tailBytes = 0)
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
                VulkanToolchain.ScalarBlocks ? (byte)1 : (byte)0, exact ? (byte)1 : (byte)0, &outBuf);
        }
        return UnpackProgram(TakeP16GlslBytes(outBuf));
    }

    /// <summary>One compute stage C# composed as Vulkan GLSL, by the rules of <see cref="GlslPair"/>; the text lands in
    /// <see cref="VkProgramText.Cs"/>.</summary>
    internal static VkProgramText GlslCompute(string cs, IReadOnlyDictionary<string, uint> units)
    {
        byte[] cb = string.IsNullOrEmpty(cs) ? [] : Encoding.UTF8.GetBytes(cs);
        byte[] ub = PackUnits(units);
        RustP16GlslBuf outBuf = default;
        fixed (byte* cp = cb)
        fixed (byte* up = ub)
            _ = cxrs_p16_glsl_compute(cp, (nuint)cb.Length, up, (nuint)ub.Length, VulkanToolchain.ScalarBlocks ? (byte)1 : (byte)0, &outBuf);
        return UnpackProgram(TakeP16GlslBytes(outBuf));
    }

    // ---- 4. What a compiled module lays out (cx_core::graphics::vk::spirv) ----

    private const uint SpirvUniform = 2, SpirvPushConstant = 9;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spirv_reflect_block(
        byte* bytes, nuint bytesLen, uint storage, uint set, uint binding, nuint expectedCount, RustSpirvMember* outMembers, RustSpirvBlock* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_vk_spirv_writable_storage_mask(byte* bytes, nuint bytesLen, uint storageBase);

    /// <summary>The set-0 storage buffer slots (<c>binding - storageBase</c>) <paramref name="spirv"/> may write to, a bit each;
    /// every bit for a malformed module.</summary>
    internal static uint SpirvWrites(byte[] spirv, uint storageBase)
    {
        fixed (byte* src = spirv)
            return cxrs_vk_spirv_writable_storage_mask(src, (nuint)spirv.Length, storageBase);
    }

    /// <summary>The uniform block on (<paramref name="set"/>, <paramref name="binding"/>): its members (offset, byte
    /// size) under <paramref name="names"/> in declaration order, and its size rounded to 16; null when the module
    /// binds no block there or it has a different member count.</summary>
    internal static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? SpirvUniformBlock(byte[] spirv, uint set, uint binding,
                                                                                                     IReadOnlyList<string> names)
        => SpirvFind(spirv, SpirvUniform, set, binding, names);

    /// <summary>The push-constant block, as <see cref="SpirvUniformBlock"/> reads a uniform one.</summary>
    internal static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? SpirvPushBlock(byte[] spirv, IReadOnlyList<string> names)
        => SpirvFind(spirv, SpirvPushConstant, 0, 0, names);

    private static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? SpirvFind(byte[] spirv, uint storage, uint set,
                                                                                            uint binding, IReadOnlyList<string> names)
    {
        var at = new RustSpirvMember[names.Count];
        RustSpirvBlock res;
        byte found;
        fixed (byte* src = spirv)
        fixed (RustSpirvMember* dst = at)
            found = cxrs_spirv_reflect_block(src, (nuint)spirv.Length, storage, set, binding, (nuint)at.Length, dst, &res);
        if (found == 0) return null;
        var members = new Dictionary<string, (int, int)>(StringComparer.Ordinal);
        for (int m = 0; m < at.Length; m++) members[names[m]] = (at[m].Offset, at[m].Size);
        return (members, res.BlockBytes);
    }
}
