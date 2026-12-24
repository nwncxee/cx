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
    private struct UploadPicture
    {
        public long Bytes;
        public int W, H, Levels, Channels, Row;
        public uint GlFmt;
        /// <summary>One level for the device to mip, or a chain of blocks (1), of a PLT's pairs (2), of texels (3).</summary>
        public byte Texels, GenMips;
    }

    /// <summary>What to make on the device and what to put in it (<c>PlanView</c>).</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct UploadPlan
    {
        /// <summary>Level <c>l</c> of the <see cref="Given"/> the job brings is the bytes <c>At[l]</c> to <c>At[l + 1]</c>.</summary>
        public fixed long At[33];
        /// <summary>The image's levels.</summary>
        public int Mips;
        public int Given;
        public byte Fmt;
        public bool Grey;
        /// <summary>Its one level is packed first: a sheet's first cell, or three bytes to the texel.</summary>
        public bool Pack;
        /// <summary>The job's bytes hold all of that.</summary>
        public bool Fits;
        /// <summary>Every level goes up as it is.</summary>
        public bool Whole;
    }

    [DllImport("cxrs")] private static extern void cxrs_tex_upload_plan(UploadPicture* picture, UploadPlan* o);

    private static UploadPlan PlanOf(Job j)
    {
        UploadPicture p = new()
        {
            Bytes = j.DataLen, W = j.W, H = j.H, Levels = j.Levels, Channels = j.Channels, Row = j.FullW, GlFmt = j.GlFmt,
            Texels = (byte)(j.Compressed ? 1 : j.Kind == TexKind.Plt ? 2 : j.Chained ? 3 : 0), GenMips = j.GenMips ? (byte)1 : (byte)0,
        };
        UploadPlan o;
        cxrs_tex_upload_plan(&p, &o);
        return o;
    }

    /// <summary>One level of a job's decoded chain.</summary>
    private static ReadOnlySpan<byte> Level(Job j, in UploadPlan p, int l) => Native.Bytes((nint)(j.Data + p.At[l]), checked((int)(p.At[l + 1] - p.At[l])));

    /// <summary>Why <paramref name="j"/> cannot go up as planned; null when it can.</summary>
    private static string? Unfit(Job j, in UploadPlan p, string label)
    {
        if (p.Fmt == RustHost.P19TexVkFmtUnknown) { VkTextures.Refuse($"{label}: GL format 0x{j.GlFmt:x}"); return $"GL format 0x{j.GlFmt:x} has no Vulkan format"; }
        if (!p.Fits) { VkTextures.Refuse($"{label}: {j.DataLen} bytes"); return $"{j.DataLen} decoded bytes do not hold a {j.W}x{j.H} {j.Levels}-level image"; }
        return null;
    }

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
        SamplerDesc s = VkSampler(j);
        string label = $"tex {j.Resref}";
        UploadPlan p = PlanOf(j);
        if (Unfit(j, in p, label) is string unfit) return unfit;
        byte[]? packed = p.Pack ? VkTextures.Pack(j.Data, j.FullW > 0 ? j.FullW : j.W, 0, 0, j.W, j.H, j.Channels, nibbles: false, out _) : null;
        ImageId id = VkTextures.Create(vk, dst, VkTextures.FromVkFmt(p.Fmt), j.W, j.H, p.Mips, p.Grey, s, label);
        if (id.IsNull && !VkTextures.Has(dst)) return Refused(j);
        for (int l = 0; l < p.Given; l++)
            if (!VkTextures.Upload(vk, dst, l, packed ?? Level(j, in p, l))) { VkTextures.Forget(dst); return LevelRefused(j, l); }
        if (p.Mips > p.Given) VkTextures.GenerateMips(vk, dst);
        return null;
    }

    /// <summary>True when <paramref name="j"/> carries all mip levels needed for a zero-blit async transfer-queue
    /// upload (DDS, PLT, pre-mipped TGA chain, or single-level raw TGA with no cycle/ripple controller).</summary>
    private static bool AsyncTransferEligible(Job j) => j.Sheet.IsNull && j.Ripple.IsNull && PlanOf(j).Whole;

    /// <summary>Stage <paramref name="j"/> onto <paramref name="vk"/>'s asynchronous transfer lane without writing
    /// a bindless descriptor yet. Returns null with <paramref name="img"/> non-null when staged; <paramref name="parked"/>
    /// true when VRAM was full and texels were saved to RAM; <paramref name="noStaging"/> true when the non-blocking
    /// staging lane had no room right now; or a refusal message on hard failure.</summary>
    private static string? MirrorJobAsync(VkBackend vk, uint dst, Job j, out ImageId img, out SamplerId sid,
                                          out Format fmt, out int levels, out bool grey, out SamplerDesc sampler,
                                          out string label, out long imgBytes, out bool parked, out bool noStaging)
    {
        img = default; sid = default; imgBytes = 0; parked = false; noStaging = false;
        label = $"tex {j.Resref}";
        sampler = VkSampler(j);
        UploadPlan p = PlanOf(j);
        fmt = VkTextures.FromVkFmt(p.Fmt); levels = p.Mips; grey = p.Grey;
        if (Unfit(j, in p, label) is string unfit) return unfit;

        img = VkTextures.BeginAsync(vk, dst, fmt, j.W, j.H, levels, grey, sampler, label, out sid, out imgBytes, out parked);
        if (img.IsNull && !parked) return Refused(j);
        for (int l = 0; l < levels; l++)
        {
            ReadOnlySpan<byte> level = Level(j, in p, l);
            if (parked)
            {
                if (VkTextures.Upload(vk, dst, l, level)) continue;
                VkTextures.Forget(dst);
                return LevelRefused(j, l);
            }
            if (vk.UploadAsync(img, l, 0, level)) continue;
            vk.CancelAsyncImage(img);
            vk.Destroy(img);
            img = default;
            noStaging = true;
            return null;
        }
        return null;
    }

    /// <summary>The reason an upload found no device, written to cx.log once per condition whatever the log setting.</summary>
    private static string NoDevice()
    {
        string absent = VkTextures.Absent(_log);
        if (LoudOnce($"nodevice:{absent}"))
            _log?.Always($"TexRegistry: no Vulkan device for textures -- {absent}. A texture that loads meanwhile draws "
                + "the white stand-in until it is asked for again");
        return $"no Vulkan device for textures: {absent}";
    }

    private static string Refused(Job j) => $"Vulkan refused a {j.W}x{j.H} {j.Levels}-level 0x{j.GlFmt:x} image";

    private static string LevelRefused(Job j, int level) => $"Vulkan refused level {level} of a {j.W}x{j.H} 0x{j.GlFmt:x} image";
}
