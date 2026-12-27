using System;
using System.Collections.Generic;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Every owned texture on the device. Rust makes, evicts and restores them (<c>cx_alloy::tex_device</c>) and keeps the
/// tables of names (<c>cx_host::services::alloy::owned_textures</c>); this knows which device that is.
/// </summary>
internal static unsafe partial class VkTextures
{
    /// <summary>The first Vulkan-only name: far past any name GL hands out, so the two ranges never meet.</summary>
    internal const uint FirstName = 0x40000000;   // not-an-offset: a texture-name range

    /// <summary>One device's Vulkan API glue, replaced whole with the device (context loss drops both).</summary>
    private sealed class VkTexState : VkBackend.IResidents
    {
        public VkBackend? Dev;
        /// <summary><see cref="Dev"/> is a check's, and <see cref="Device"/> answers it whatever the session draws with.</summary>
        public bool Lent;

        public bool Evict(long bytes) => VkTextures.Evict(bytes);
        public void FrameEnd() => Restore();
    }

    private static VkTexState _s = new();

    /// <summary>The marker of the line that names a texture refused for room, with its size, the first time it is.</summary>
    internal const string WaitsForRoomTag = "[vram] texture waits for room";

    /// <summary>The seam's format behind Rust's <c>VK_FMT_*</c>.</summary>
    internal static Format FromVkFmt(byte code) => code switch
    {
        RustHost.P19TexVkFmtR8 => Format.R8,
        RustHost.P19TexVkFmtRg8 => Format.Rg8,
        RustHost.P19TexVkFmtRgba8 => Format.Rgba8,
        RustHost.P19TexVkFmtBc1 => Format.Bc1,
        RustHost.P19TexVkFmtBc1A => Format.Bc1A,
        RustHost.P19TexVkFmtBc2 => Format.Bc2,
        RustHost.P19TexVkFmtBc3 => Format.Bc3,
        RustHost.P19TexVkFmtBc4 => Format.Bc4,
        RustHost.P19TexVkFmtBc4S => Format.Bc4S,
        RustHost.P19TexVkFmtBc5 => Format.Bc5,
        RustHost.P19TexVkFmtBc5S => Format.Bc5S,
        RustHost.P19TexVkFmtBc6U => Format.Bc6U,
        RustHost.P19TexVkFmtBc6S => Format.Bc6S,
        RustHost.P19TexVkFmtBc7 => Format.Bc7,
        _ => Format.Unknown,
    };

    private static SamplerDesc FromSamplerPod(in RustVkSamplerDescPod p) => new(
        p.Min != 0 ? Filter.Linear : Filter.Nearest,
        p.Mag != 0 ? Filter.Linear : Filter.Nearest,
        p.Mip == 2 ? MipMode.Linear : p.Mip == 1 ? MipMode.Nearest : MipMode.None,
        p.WrapS != 0 ? Wrap.Clamp : Wrap.Repeat,
        Aniso: p.Aniso,
        WrapT: p.WrapT != 0 ? Wrap.Clamp : Wrap.Repeat);

    /// <summary>The device the mirror writes to, or null.</summary>
    internal static VkBackend? Device(ExtenderLog? log)
    {
        if (_s.Lent) return _s.Dev;
        if (!Renderer.OnVulkan || log == null || !OwnedTextures.Armed || AlloyGate.Failed) return null;
        if (AlloyDevice.Vulkan(log) is not VkBackend vk) return null;
        if (_s.Dev != vk) Attach(vk);
        return vk;
    }

    /// <summary>Why <see cref="Device"/> answers null.</summary>
    internal static string Absent(ExtenderLog? log)
        => !Renderer.OnVulkan ? "Alloy is not drawing on Vulkan"
         : log == null ? "the texture mirror has no log yet"
         : !OwnedTextures.Armed ? "Alloy does not own the textures"
         : AlloyGate.Failed ? "Alloy's gate failed"
         : AlloyDevice.Vulkan(log) is null ? "the Vulkan device does not exist"
         : "the device came back since it was asked for";

    /// <summary>A golden's device for the mirror, which it drops again with null.</summary>
    internal static void DeviceForCheck(VkBackend? vk) => Attach(vk);

    /// <summary><see cref="DeviceForCheck"/>, and <see cref="Device"/> answers it too until null is lent.</summary>
    internal static void LendForCheck(VkBackend? vk)
    {
        Attach(vk);
        _s.Lent = vk != null;
    }

    /// <summary>Bytes of texels kept in system memory for textures that wait for room, and how many names they are kept under.</summary>
    internal static (long Bytes, int Names) ParkedForCheck() => RustHost.P19TexVkKeptSums();

    private static void Attach(VkBackend? vk)
    {
        VkBackend? was = _s.Dev;
        if (was?.Residents == _s) was.Residents = null;
        _s = new VkTexState { Dev = vk };
        AttachRust(was, vk);
        if (vk != null) vk.Residents = _s;
    }

    /// <summary>Output bytes per texel and Vulkan format for <see cref="Pack"/> / <see cref="PackInto"/>.</summary>
    internal static int PackStride(int channels, bool nibbles, out Format f)
    {
        int outPx = RustHost.P19TexVkPackStride(channels, nibbles, out byte vkFmt);
        f = FromVkFmt(vkFmt);
        return outPx;
    }

    /// <summary>One cell of an uncompressed sheet, tightly packed into caller-provided <paramref name="dst"/>.
    /// Allocates nothing; bounds-verified by Rust.</summary>
    internal static void PackInto(ReadOnlySpan<byte> src, int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, Span<byte> dst, out Format f)
    {
        byte vkFmt = RustHost.P19TexVkPackCell(src, rowPixels, x0, y0, w, h, channels, nibbles, dst);
        if (vkFmt == RustHost.P19TexVkFmtUnknown)
            PackStride(channels, nibbles, out f);
        else
            f = FromVkFmt(vkFmt);
    }

    /// <summary>One cell of an uncompressed sheet, tightly packed for Vulkan; null sheet packs zeros.</summary>
    internal static unsafe byte[] Pack(byte* sheet, int rowPixels, int x0, int y0, int w, int h, int channels, bool nibbles, out Format f)
    {
        RustPackCheckOut chk = RustHost.P19TexVkValidatePack(
            rowPixels, x0, y0, w, h, channels, nibbles, hasSrc: false, srcLen: 0, dstLen: int.MaxValue);
        f = FromVkFmt(chk.VkFmt);
        if (chk.Ok == 0) return Array.Empty<byte>();
        byte[] px = new byte[chk.DstBytes];
        if (sheet == null) return px;
        var src = new ReadOnlySpan<byte>(sheet, chk.SrcMinBytes);
        PackInto(src, rowPixels, x0, y0, w, h, channels, nibbles, px, out f);
        return px;
    }

    /// <summary>A name for a texture that lives on Vulkan only.</summary>
    internal static uint NewName() => RustHost.P19TexVkAllocName();

    /// <summary>Does <paramref name="gl"/> hold an image?</summary>
    internal static bool Has(uint gl) => RustHost.P19TexVkHas(gl);

    /// <summary>Owned name <paramref name="gl"/>'s image is on the device now, not waiting for room.</summary>
    internal static bool Resident(uint gl) => RustHost.P19TexVkResident(gl);

    /// <summary>The bytes <paramref name="gl"/>'s image holds over every level; 0 when it has none.</summary>
    internal static long Bytes(uint gl) => RustHost.P19TexVkBytes(gl);

    /// <summary>The sampler <paramref name="gl"/>'s mirror was made with.</summary>
    internal static SamplerDesc? SamplerOf(uint gl)
    {
        if (!RustHost.P19TexVkGetMeta(gl, out RustVkTexEntryMetaPod m)) return null;
        return FromSamplerPod(new RustVkSamplerDescPod
        {
            Aniso = m.Aniso, Min = m.Min, Mag = m.Mag, Mip = m.Mip, WrapS = m.WrapS, WrapT = m.WrapT,
        });
    }

    /// <summary>A live record holds owned name <paramref name="gl"/>: marked drawn this frame.</summary>
    internal static void Held(uint gl)
    {
        if (_s.Dev is VkBackend vk) RustHost.P19TexVkMarkHeld(gl, vk.Frame);
    }

    /// <summary>The device the mirrors are on, or null before there is one.</summary>
    internal static VkBackend? Seated => _s.Dev;

    /// <summary>The bindless index of <paramref name="gl"/>'s mirror; 0 when it has none or waits for room.</summary>
    internal static uint Index(int gl)
    {
        VkBackend? dev = _s.Dev;
        return RustHost.P19TexVkMarkDrawn((uint)gl, dev != null, dev?.Frame ?? 0, out _, out uint handle) ? handle : 0;
    }

    /// <summary>The mirror's image, for a bound (not bindless) read; null id when it has none or waits for room.</summary>
    internal static ImageId Image(int gl)
    {
        VkBackend? dev = _s.Dev;
        return RustHost.P19TexVkMarkDrawn((uint)gl, dev != null, dev?.Frame ?? 0, out uint imageId, out _) ? new ImageId(imageId) : default;
    }

    /// <summary>The mirror's currently seated image without marking it drawn or requesting restore when parked.</summary>
    internal static ImageId ResidentImage(uint gl) => new(RustHost.P19TexVkResidentImage(gl));

    /// <summary>Off-device self-check: register a parked mirror entry with <c>Wanted == false</c>.</summary>
    internal static void ParkForCheck(uint gl) => RustHost.P19TexVkParkSynthetic(gl);

    /// <summary>Off-device self-check: whether <paramref name="gl"/>'s mirror entry has been marked wanted for restore.</summary>
    internal static bool IsWantedForCheck(uint gl) => RustHost.P19TexVkIsWanted(gl);

    /// <summary>Off-device self-check: remove a synthetic entry added by <see cref="ParkForCheck"/>.</summary>
    internal static void UnparkForCheck(uint gl) => RustHost.P19TexVkUnparkSynthetic(gl);

    /// <summary>The sampler a bound read of <paramref name="gl"/>'s mirror goes through; null id when it has none.</summary>
    internal static SamplerId SamplerId(int gl) => new(RustHost.P19TexVkSamplerIdOf((uint)gl));

    /// <summary>The handle the record tables carry for owned name <paramref name="gl"/> on Vulkan.</summary>
    internal static ulong HandleOf(uint gl) => RustHost.P19TexVkHandleOf(gl);

    /// <summary>The mirror's generation: unchanged means every handle resolves to the index it did.</summary>
    internal static long Generation => RustHost.P19TexVkStatsSnap().Gen;

    /// <summary>Mutation generation: unchanged means no existing mirrored handle changed.</summary>
    internal static long MutateGen => RustHost.P19TexVkStatsSnap().MutateGen;

    /// <summary>World-only mutation generation: unchanged means no world texture name mutated.</summary>
    internal static long WorldMutateGen => RustHost.P19TexVkStatsSnap().WorldMutateGen;

    /// <summary>The bindless index of the mirror behind <see cref="HandleOf"/>'s <paramref name="handle"/>; 0 when none.</summary>
    internal static uint IndexOfHandle(ulong handle)
    {
        uint gl = RustHost.P19TexVkGlOfHandle(handle);
        return gl != 0 ? Index((int)gl) : 0;
    }

    /// <summary>The engine's sampler state (GL enums) translated via Rust.</summary>
    internal static SamplerDesc Sampler(int min, int mag, int wrapS, int wrapT, float aniso)
    {
        RustVkSamplerDescPod p = RustHost.P19TexVkTranslateSampler(min, mag, wrapS, wrapT, aniso);
        return FromSamplerPod(in p);
    }

    /// <summary>The seam's twin of a GL compressed internal format via Verus-verified Rust.</summary>
    internal static Format Compressed(uint gl) => FromVkFmt(RustHost.P19TexVkCompressedFormat(gl));

    /// <summary>The textures refused for room that wait to be placed again.</summary>
    internal static int Waiting => RustHost.P19TexVkParkedLen();

    /// <summary>Oracle: the GL tokens glcorearb.h assigns, hand-written, against the seam formats they are.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkTextures.SelfCheck");
        check.Expect(LayoutsMatch(), "the structs handed to cx_alloy::tex_device have its sizes");
        check.Expect(Compressed(0x83F0) == Format.Bc1 && Compressed(0x83F3) == Format.Bc3 && Compressed(0x8DBD) == Format.Bc5   // not-an-offset: GL compressed format tokens
                  && Compressed(0x8E8C) == Format.Bc7 && Compressed(0x9274) == Format.Unknown,   // not-an-offset: GL compressed format tokens
            "DXT1 0x83F0 is BC1, DXT5 0x83F3 BC3, RG_RGTC2 0x8DBD BC5, RGBA_BPTC 0x8E8C BC7; ETC2 0x9274 has no Vulkan twin");
        SamplerDesc s = Sampler(0x2703, 0x2601, 0x812F, 0x2901, aniso: 1f);   // not-an-offset: GL sampler tokens
        check.Expect(s.Min == Filter.Linear && s.Mip == MipMode.Linear && s.Mag == Filter.Linear && s.Wrap == Wrap.Clamp && s.WrapT == Wrap.Repeat,
            "LINEAR_MIPMAP_LINEAR 0x2703 / LINEAR 0x2601 / CLAMP_TO_EDGE 0x812F on S / REPEAT 0x2901 on T read as trilinear, clamped on S only");
        check.Expect(Sampler(0x2700, 0x2600, 0x2901, 0x2901, 1f).Mip == MipMode.Nearest && Sampler(0x2600, 0x2600, 0x2901, 0x2901, 1f).Mip == MipMode.None,   // not-an-offset: GL sampler tokens
            "NEAREST_MIPMAP_NEAREST 0x2700 picks the nearest mip; plain NEAREST 0x2600 reads the base level only");
        check.Expect(Post.Aniso.Default == 16 && string.Join(' ', Post.Aniso.Values) == "1 2 4 8 16",
            $"post.aniso offers 1, 2, 4, 8 and 16 and defaults to 16x, so today's image is unchanged (offers: {string.Join(' ', Post.Aniso.Values)}, default {Post.Aniso.Default}x)");
        check.Expect(Math.Abs(Sampler(0x2703, 0x2601, 0x2901, 0x2901, aniso: 4f).Aniso - 4f) < 1e-6f   // not-an-offset: GL sampler tokens
                  && Math.Abs(s.Aniso - 1f) < 1e-6f,
            "the sampler asks for the level its caller named -- four samples for 4, and one where the caller takes no anisotropy");
        check.Expect(!Clone(0x7FFFFFFEu, 0x7FFFFFFFu, s) && !Has(0x7FFFFFFFu),   // not-an-offset: synthetic GL texture names for self-check
            "cloning a missing or unseated source returns false and registers no broken target");

        const uint parkedGl = 0x7FFFFFFDu, seatedGl = 0x7FFFFFFCu, missingGl = 0x7FFFFFFBu;   // not-an-offset: synthetic GL texture names for self-check
        RustHost.P19TexVkParkSynthetic(parkedGl);
        RustHost.P19TexVkSeatSynthetic(seatedGl, 7);
        try
        {
            check.Expect(ResidentImage(missingGl).IsNull, "ResidentImage of an unknown name returns null");
            RustHost.P19TexVkGetMeta(parkedGl, out RustVkTexEntryMetaPod pm);
            RustHost.P19TexVkGetMeta(seatedGl, out RustVkTexEntryMetaPod sm);
            check.Expect(ResidentImage(parkedGl).IsNull && !IsWantedForCheck(parkedGl) && pm.Drawn == long.MinValue,
                "ResidentImage on a parked entry returns null without marking it wanted or drawn");
            check.Expect(ResidentImage(seatedGl) == new ImageId(7) && !IsWantedForCheck(seatedGl) && sm.Drawn == long.MinValue,
                "ResidentImage on a seated entry returns its ImageId without mutating Drawn or Wanted");
        }
        finally
        {
            RustHost.P19TexVkUnparkSynthetic(parkedGl);
            RustHost.P19TexVkUnparkSynthetic(seatedGl);
        }

        byte[] rgbSheet = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
        byte[] cellDst = new byte[4];
        PackInto(rgbSheet, rowPixels: 2, x0: 1, y0: 1, w: 1, h: 1, channels: 3, nibbles: false, cellDst, out Format packFmt);
        AllocMark packMark = AllocMark.Start();
        PackInto(rgbSheet, rowPixels: 2, x0: 1, y0: 1, w: 1, h: 1, channels: 3, nibbles: false, cellDst, out packFmt);
        long packAlloc = packMark.Delta();
        check.Expect(packFmt == Format.Rgba8 && cellDst[0] == 100 && cellDst[1] == 110 && cellDst[2] == 120 && cellDst[3] == 255 && packAlloc == 0,
            $"PackInto wrote ({cellDst[0]},{cellDst[1]},{cellDst[2]},{cellDst[3]}) fmt {packFmt} alloc {packAlloc} B, expected (100,110,120,255) Rgba8 0 B");

        log.Info(check.Ok ? "VkTextures.SelfCheck: passed" : "VkTextures.SelfCheck: FAILED");
        return check.Ok;
    }
}
