using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Graphics;

public sealed unsafe partial class NullGl
{
    /// <summary>Aurora's texture-format enum the engine's snapshots read in: entry 1 of <c>textureFormatTranslationTable</c>,
    /// GL_RGB with unsigned bytes.</summary>
    private const int AuroraRgb = 1;

    /// <summary>Probed by <c>NullGlRustService</c>'s native <c>PrePresent</c> participant before replaying a queued
    /// <c>CAurora::Snapshot</c> call.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte HasVkScreen()
        => CX.Alloy.AlloyDevice.VulkanMade is VkBackend { ScreenNow.IsNull: false } ? (byte)1 : (byte)0;

    /// <summary>Screenshots and save thumbnails with no GL: invoked by <c>NullGlRustService</c>'s
    /// <c>RenderInterface::ReadPixelsFromBuffer</c> hook to read back Vulkan's screen in GL_RGB layout.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnReadPixelsVk(int x, int y, int w, int h, int format, byte* dst)
    {
        string? why = format != AuroraRgb ? $"format {format} is not the RGB the engine's snapshots ask for"
                    : dst == null || w <= 0 || h <= 0 ? "an empty read" : ReadScreen(_s.Log!, x, y, w, h, dst);
        if (why != null && Fresh(7L << 32)) Say($"a snapshot read was not answered ({why}) -- the screenshot or save thumbnail is blank");
        else if (why == null && Fresh(8L << 32)) Say($"snapshots read Vulkan's screen ({w}x{h})");
    }

    private static string? ReadScreen(ExtenderLog log, int x, int y, int w, int h, byte* dst)
    {
        if (CX.Alloy.AlloyDevice.VulkanMade is not VkBackend vk) return "no Vulkan device yet";
        if (!vk.OnOwnThread) return "the device lives on another thread";
        return ReadScreen(vk, log, x, y, w, h, dst);
    }

    /// <summary>Block <paramref name="x"/>, <paramref name="y"/> (GL's rows, from the bottom) of <paramref name="vk"/>'s
    /// screen into <paramref name="dst"/> as GL_RGB rows bottom-up; null when read, else why not.</summary>
    internal static string? ReadScreen(VkBackend vk, ExtenderLog log, int x, int y, int w, int h, byte* dst)
    {
        ImageId screen = vk.ScreenNow;
        if (screen.IsNull) return "nothing has drawn the screen this frame";
        if (!vk.DescOf(screen, out ImageDesc d)) return "the screen is stale";
        int cw = Math.Min(w, d.W - x), ch = Math.Min(h, d.H - y);
        if (x < 0 || y < 0 || cw <= 0 || ch <= 0) return $"the block is outside the {d.W}x{d.H} screen";
        (int top, _) = VkBackend.FlipRows(d.H, y, ch);
        BufferId buf = vk.CreateBuffer(new BufferDesc((long)cw * ch * 4, BufferUse.CopyDst, MemoryKind.Readback, "snapshot readback"));
        if (buf.IsNull) return "the readback buffer was refused";
        try
        {
            var cl = new CommandList("vulkan snapshot", 256, log);
            cl.CopyImageToBuffer(new CopyToBufferCmd(screen, new ImageRegion(0, x, top, 0), cw, ch, buf, 0));
            if (!vk.Submit(cl)) return "the copy's submit was refused";
            if (!vk.WaitSubmitted()) return "the copy did not land in time";
            byte[] rgba = new byte[cw * ch * 4];
            if (!vk.ReadMapped(buf, 0, rgba)) return "the readback was refused";
            if (!RustHost.P16NullGlSnapshotPackRgb(rgba, cw, ch, w, h, d.Fmt == Format.Bgra8, dst))
                return "the snapshot row pack was refused";
            return null;
        }
        finally { vk.Destroy(buf); }
    }
}
