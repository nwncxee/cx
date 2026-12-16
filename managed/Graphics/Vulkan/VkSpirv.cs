using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace CX.Graphics.Rhi;

/// <summary>The layout a compiled SPIR-V module gives one block, backed by the Verus-verified Rust reflection parser
/// so cyclic type graphs and malformed word streams always terminate safely. Cold: once per program.</summary>
internal static unsafe class VkSpirv
{
    private const uint StorageUniform = 2, StoragePushConstant = 9;

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeMemberLayout
    {
        public int Offset;
        public int Size;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeBlockReflectResult
    {
        public byte Found;
        public uint MemberCount;
        public int BlockBytes;
    }

    [DllImport("cxrs")]
    private static extern byte cxrs_spirv_reflect_block(
        byte* bytes, nuint bytesLen, uint storage, uint set, uint binding,
        nuint expectedCount, NativeMemberLayout* outMembers, NativeBlockReflectResult* outRes);

    [DllImport("cxrs")]
    private static extern uint cxrs_vk_spirv_writable_storage_mask(byte* bytes, nuint bytesLen, uint storageBase);

    /// <summary>32-bit bitmask of set-0 storage buffer slots (<c>binding - storageBase</c>) that <paramref name="spirv"/>
    /// may write to. Fails safe to <c>uint.MaxValue</c> on malformed or unrecognized SPIR-V.</summary>
    internal static uint WritableStorageMask(byte[] spirv, uint storageBase)
    {
        if (spirv == null || spirv.Length < 20) return uint.MaxValue;
        fixed (byte* src = spirv)
            return cxrs_vk_spirv_writable_storage_mask(src, (nuint)spirv.Length, storageBase);
    }

    /// <summary>The uniform block on (<paramref name="set"/>, <paramref name="binding"/>): its members (offset, byte
    /// size) under <paramref name="names"/> in declaration order, and its size rounded to 16; null when the module
    /// binds no block there or it has a different member count.</summary>
    internal static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? Block(byte[] spirv, uint set, uint binding,
                                                                                         IReadOnlyList<string> names)
        => Find(spirv, StorageUniform, set, binding, names);

    /// <summary>The push-constant block, as <see cref="Block"/> reads a uniform one.</summary>
    internal static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? Push(byte[] spirv, IReadOnlyList<string> names)
        => Find(spirv, StoragePushConstant, 0, 0, names);

    private static (Dictionary<string, (int Offset, int Size)> Members, int Bytes)? Find(byte[] spirv, uint storage, uint set,
                                                                                       uint binding, IReadOnlyList<string> names)
    {
        int n = names.Count;
        NativeMemberLayout[] layouts = n > 0 ? new NativeMemberLayout[n] : Array.Empty<NativeMemberLayout>();
        NativeBlockReflectResult res;
        byte found;
        fixed (byte* src = spirv)
        fixed (NativeMemberLayout* dst = layouts)
            found = cxrs_spirv_reflect_block(src, (nuint)spirv.Length, storage, set, binding, (nuint)n, dst, &res);
        if (found == 0) return null;
        var outMembers = new Dictionary<string, (int, int)>(StringComparer.Ordinal);
        for (int m = 0; m < n; m++)
            outMembers[names[m]] = (layouts[m].Offset, layouts[m].Size);
        return (outMembers, res.BlockBytes);
    }
}
