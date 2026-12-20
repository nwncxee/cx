using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The post chain's pure sizes (<c>rust/cx_ffi/src/alloy/post.rs</c>).</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern int cxrs_alloy_post_render_size(int display, float scale);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern float cxrs_alloy_post_lod_bias(float scale);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_post_jitter(int seq, int w, int h, int phases, float* jx, float* jy);
}
