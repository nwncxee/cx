using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>NV hardware latency timing accumulator matching <c>cx_core::graphics::vk::backend::NvTimingAccum</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkNvTimingAccum
{
    public ulong LastPresentId;
    public ulong RenderUsSum;
    public ulong QueueUsSum;
    public int SampleCount;
    private int _pad;
}

/// <summary>Top-down flipped scissor rows matching <c>cx_core::graphics::vk::backend::FlipRowsResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkFlipRowsResult
{
    public int Y;
    public int H;
}

/// <summary>Image copy region bounds check matching <c>cx_core::graphics::vk::backend::ImageRegionCheck</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkImageRegionCheck
{
    public int Lw;
    public int Lh;
    public int Ld;
    public int EffLayers;
    public byte Code;
    private byte _p0, _p1, _p2;
}

/// <summary>
/// Bridge to the pure Vulkan backend rules in <c>cx_core::graphics::vk::backend</c> that managed code still asks
/// for: latency present ids and timing sums, the present mode of a swap interval, the scissor row flip, and the
/// image size and copy-region checks (<c>rust/cx_ffi/src/graphics/vk_backend.rs</c>).
/// </summary>
public static unsafe partial class RustHost
{
    // ---- Result codes mirroring cx_core::graphics::vk::backend ----

    internal const byte P16VkCopySizeOk = 0;
    internal const byte P16VkCopySizeBlockVsTexel = 1;
    internal const byte P16VkCopySizeDiffBlocks = 2;
    internal const byte P16VkCopySizeDiffTexels = 3;

    internal const byte P16VkRegionOk = 0;
    internal const byte P16VkRegionBadMip = 1;
    internal const byte P16VkRegionBadSlice = 2;
    internal const byte P16VkRegionBadLayer = 3;
    internal const byte P16VkRegionBadXy = 4;

    // ---- Latency ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pick_low_latency(
        uint vendorId, byte hasNvExt, byte hasPresentIdExt, byte hasPresentIdFeature, byte hasAmdExt, byte hasAmdFeature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_next_present_id(ulong frameId, ulong lastPresentId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_next_submit_present_id(ulong frameId, ulong lastSubmitId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_accumulate_nv_timing(
        ulong presentId, ulong simStartUs, ulong renderSubmitEndUs, ulong gpuStartUs, ulong gpuEndUs,
        ulong minPresentId, RustP16VkNvTimingAccum* acc);

    internal static byte P16VkPickLowLatency(uint vendorId, bool hasNvExt, bool hasPresentIdExt, bool hasPresentIdFeature, bool hasAmdExt, bool hasAmdFeature)
        => cxrs_p16_vk_pick_low_latency(vendorId, hasNvExt ? (byte)1 : (byte)0, hasPresentIdExt ? (byte)1 : (byte)0,
            hasPresentIdFeature ? (byte)1 : (byte)0, hasAmdExt ? (byte)1 : (byte)0, hasAmdFeature ? (byte)1 : (byte)0);

    internal static ulong P16VkNextPresentId(ulong frameId, ulong lastPresentId)
        => cxrs_p16_vk_next_present_id(frameId, lastPresentId);

    internal static ulong P16VkNextSubmitPresentId(ulong frameId, ulong lastSubmitId)
        => cxrs_p16_vk_next_submit_present_id(frameId, lastSubmitId);

    internal static bool P16VkAccumulateNvTiming(
        ulong presentId, ulong simStartUs, ulong renderSubmitEndUs, ulong gpuStartUs, ulong gpuEndUs,
        ulong minPresentId, ref RustP16VkNvTimingAccum acc)
    {
        fixed (RustP16VkNvTimingAccum* p = &acc)
            return cxrs_p16_vk_accumulate_nv_timing(presentId, simStartUs, renderSubmitEndUs, gpuStartUs, gpuEndUs, minPresentId, p) != 0;
    }

    // ---- Present and screen ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_present_mode_for_interval(int interval);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_flip_rows(int height, int y, int h, RustP16VkFlipRowsResult* outRes);

    internal static int P16VkPresentModeForInterval(int interval) => cxrs_p16_vk_present_mode_for_interval(interval);

    internal static RustP16VkFlipRowsResult P16VkFlipRows(int height, int y, int h)
    {
        RustP16VkFlipRowsResult res = default;
        cxrs_p16_vk_flip_rows(height, y, h, &res);
        return res;
    }

    // ---- Image size and copy checks ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p16_vk_image_bytes(byte kind, byte fmt, int w, int h, int d, int mips, int layers, int samples);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_copy_size_mismatch(byte srcFmt, byte dstFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_image_region_inside(
        byte kind, int imgW, int imgH, int imgD, int mips, int layers, int mip, int x, int y, int z, int w, int h, int d,
        RustP16VkImageRegionCheck* outCheck);

    internal static long P16VkImageBytes(byte kind, byte fmt, int w, int h, int d, int mips, int layers, int samples)
        => cxrs_p16_vk_image_bytes(kind, fmt, w, h, d, mips, layers, samples);

    internal static byte P16VkCopySizeMismatch(byte srcFmt, byte dstFmt) => cxrs_p16_vk_copy_size_mismatch(srcFmt, dstFmt);

    internal static RustP16VkImageRegionCheck P16VkImageRegionInside(
        byte kind, int imgW, int imgH, int imgD, int mips, int layers, int mip, int x, int y, int z, int w, int h, int d)
    {
        RustP16VkImageRegionCheck chk = default;
        cxrs_p16_vk_image_region_inside(kind, imgW, imgH, imgD, mips, layers, mip, x, y, z, w, h, d, &chk);
        return chk;
    }
}
