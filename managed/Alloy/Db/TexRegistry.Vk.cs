using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

/// <summary>The registry's uploads into <see cref="VkTextures"/>, off the decoded job: every level a scene
/// part's texture has, under the sampler the job asks for. No texel is read back off the device.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>A job's sampler as <see cref="Upload"/> asks for it: a PLT is always nearest and mipped.</summary>
    private static SamplerDesc VkSampler(bool clamp, bool nearest, bool mip)
    {
        Filter f = nearest ? Filter.Nearest : Filter.Linear;
        return new SamplerDesc(f, f, !mip ? MipMode.None : nearest ? MipMode.Nearest : MipMode.Linear,
                               clamp ? Wrap.Clamp : Wrap.Repeat, Aniso: mip && !nearest ? Aniso : 1);
    }

    /// <summary>A job's picture as Rust lays it out (<c>PictureView</c>).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct UploadPicture
    {
        public long Bytes;
        public int W, H, Levels, Channels, Row;
        public uint GlFmt;
        /// <summary>One level for the device to mip, or a chain of blocks (1), of a PLT's pairs (2), of texels (3).</summary>
        public byte Texels, GenMips;
    }

    [DllImport("cxrs")] private static extern byte cxrs_tex_upload_whole(UploadPicture* picture);

    private static UploadPicture PictureOf(Job j) => new()
    {
        Bytes = j.DataLen, W = j.W, H = j.H, Levels = j.Levels, Channels = j.Channels, Row = j.FullW, GlFmt = j.GlFmt,
        Texels = (byte)(j.Compressed ? 1 : j.Kind == TexKind.Plt ? 2 : j.Chained ? 3 : 0), GenMips = j.GenMips ? (byte)1 : (byte)0,
    };

    private static SamplerDesc VkSampler(Job j)
    {
        bool plt = j.Kind == TexKind.Plt;
        return VkSampler(j.Clamp, plt || j.Nearest, plt || j.Mip);
    }

    /// <summary><paramref name="j"/>'s texels on the device under owned name <paramref name="dst"/>: the levels it
    /// brings, and the rest mipped on the device. Null when they are there; otherwise why not.</summary>
    private static string? MirrorJob(uint dst, Job j)
    {
        if (VkTextures.Device(_log) is not VkBackend vk) return NoDevice();
        UploadPicture p = PictureOf(j);
        return Why(j, VkTextures.Put(vk, dst, in p, j.Data, VkSampler(j), $"tex {j.Resref}", out int level), level);
    }

    /// <summary>True when <paramref name="j"/> carries all mip levels needed for a zero-blit async transfer-queue
    /// upload (DDS, PLT, pre-mipped TGA chain, or single-level raw TGA with no cycle/ripple controller).</summary>
    private static bool AsyncTransferEligible(Job j)
    {
        if (!j.Sheet.IsNull || !j.Ripple.IsNull) return false;
        UploadPicture p = PictureOf(j);
        return cxrs_tex_upload_whole(&p) != 0;
    }

    /// <summary>Stage <paramref name="j"/> onto <paramref name="vk"/>'s asynchronous transfer lane under
    /// <paramref name="tag"/>, without a bindless descriptor yet. Null when staged; <paramref name="parked"/>
    /// true when VRAM was full and texels were saved to RAM; <paramref name="noStaging"/> true when the non-blocking
    /// staging lane had no room right now; or a refusal message on hard failure.</summary>
    private static string? MirrorJobAsync(VkBackend vk, uint dst, Job j, uint tag, out bool parked, out bool noStaging)
    {
        UploadPicture p = PictureOf(j);
        VkTextures.Went went = VkTextures.PutLater(vk, dst, in p, j.Data, VkSampler(j), $"tex {j.Resref}", tag, out int level);
        (parked, noStaging) = (went == VkTextures.Went.Up, went == VkTextures.Went.NoStaging);
        return Why(j, went, level);
    }

    private static string? Why(Job j, VkTextures.Went went, int level)
    {
        if (went is VkTextures.Went.NoFormat or VkTextures.Went.Short) j.Failure = LoadFailure.ForGood;
        return Said(j, went, level);
    }

    private static string? Said(Job j, VkTextures.Went went, int level) => went switch
    {
        VkTextures.Went.NoFormat => $"GL format 0x{j.GlFmt:x} has no Vulkan format",
        VkTextures.Went.Short => $"{j.DataLen} decoded bytes do not hold a {j.W}x{j.H} {j.Levels}-level image",
        VkTextures.Went.Refused => $"Vulkan refused a {j.W}x{j.H} {j.Levels}-level 0x{j.GlFmt:x} image",
        VkTextures.Went.Level => $"Vulkan refused level {level} of a {j.W}x{j.H} 0x{j.GlFmt:x} image",
        _ => null,
    };

    /// <summary>The reason an upload found no device, written to cx.log once per condition whatever the log setting.</summary>
    private static string NoDevice()
    {
        string absent = VkTextures.Absent(_log);
        if (LoudOnce($"nodevice:{absent}"))
            _log?.Always($"TexRegistry: no Vulkan device for textures -- {absent}. A texture that loads meanwhile draws "
                + "the white stand-in until it is loaded again");
        return $"no Vulkan device for textures: {absent}";
    }
}
