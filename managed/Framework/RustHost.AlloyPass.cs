using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One frame's SSAO inputs, matching <c>cx_alloy::ssao::SsaoFrame</c> (232 bytes; checked against
/// <c>cxrs_alloy_ssao_abi_size</c> by <c>SsaoPass.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsaoFrame
{
    public int Seq;
    public uint Depth;
    public byte DepthFilled, Active, LastTry;
    private byte _pad;
    public float Strength;
    public Vector2 Jitter;
    public int Vx, Vy, Vw, Vh;
    public Matrix4x4 Proj, Vp, VpClean;
}

/// <summary>What an SSAO record answers, matching <c>cx_alloy::ssao::SsaoOut</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsaoOut
{
    public byte Status, Need;
    private byte _p0, _p1;
    public int Bytes, Binds;
}

/// <summary>What the lit stage samples, matching <c>cx_alloy::ssao::SsaoView</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySsaoView
{
    public byte Live, Half;
    private byte _p0, _p1;
    public uint Visibility;
}

/// <summary>
/// Bridge to the Rust Alloy passes (<c>rust/cx_alloy</c>, exports in <c>rust/cx_ffi/src/alloy/pass.rs</c> and
/// <c>pass_ssao.rs</c>). A pass records into Rust's shared encoder and the shim splices the bytes into its
/// command list (<c>CommandList.AppendRust</c>); the device pointer is <c>VkBackend.Handle</c>. Game thread only.
/// </summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::status</c>.</summary>
    internal const byte PassRecorded = 0, PassIdle = 1, PassNeedPrograms = 2, PassNeedRoom = 3, PassFailed = 4;
    /// <summary><c>cx_alloy::PASS_SSAO</c>.</summary>
    internal const byte PassSsao = 1;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_take(byte* dst, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_program_load(nint dev, byte pass, byte slot, byte* a, nuint aLen, byte* b, nuint bLen, byte last);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_programs_drop(nint dev, byte pass);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssao_record(nint dev, RustAlloySsaoFrame* frame, RustAlloySsaoOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_ssao_view(int seq, RustAlloySsaoView* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_ssao_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_ssao_failed();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_ssao_stats(int frames, byte* buf, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_ssao_first_view(int prev, int seq);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_ssao_history_follow(nint dev, uint h0, uint h1, int* seen, byte* valid);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_alloy_ssao_build(nint dev, byte slot, byte* a, nuint aLen, byte* b, nuint bLen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_ssao_encode_stages(uint vis, uint blur, uint raw, uint target, uint depth,
                                                               int x, int y, int w, int h, uint ubo);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_ssao_encode_accum(uint accum, uint write, uint src, uint hist, uint depth, uint linear,
                                                              int x, int y, int w, int h, uint ubo);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_ssao_abi_size(byte which);
}
