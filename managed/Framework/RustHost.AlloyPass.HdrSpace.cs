using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What an HDR colour-space bracket call answers, matching <c>cx_alloy::hdr_space::HdrSpaceOut</c> (12 bytes;
/// checked against <c>cxrs_alloy_hdr_space_abi_size</c> by <c>AlloyRenderer.VkDeferredSelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyHdrSpaceOut
{
    public byte Status;
    private byte _pad0, _pad1, _pad2;
    /// <summary>The square group side the text compiles at (its <c>CX_HDRSPACE_GROUP</c>).</summary>
    public int Group;
    /// <summary>The bytes pending for <c>CommandList.AppendRust</c> after a record.</summary>
    public int Bytes;
}

/// <summary>The HDR colour-space bracket's exports (<c>rust/cx_ffi/src/alloy/pass_hdr_space.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_HDR_SPACE</c>: one compute slot, <see cref="HdrSpaceSlot"/>.</summary>
    internal const byte PassHdrSpace = 63;
    /// <summary><c>cx_core::alloy::pass::hdr_space::SLOT_SPACE</c>.</summary>
    internal const byte HdrSpaceSlot = 0;

    // these read the pass's lock and record through the shared encoder, so they keep the GC transition
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_hdr_space_arm(nint dev, uint maxInvocations, RustAlloyHdrSpaceOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_hdr_space_record(nint dev, uint hdr, int w, int h, byte toDisplay, RustAlloyHdrSpaceOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern int cxrs_alloy_hdr_space_group(uint maxInvocations);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_hdr_space_abi_size();
}
