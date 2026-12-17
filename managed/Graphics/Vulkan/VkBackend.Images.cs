using System;
using System.Numerics;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>One host-visible buffer uploads are copied into ahead of the submit that moves them to the device: one
    /// whole block of the staging pool, or an upload too large for a block in an allocation of its own.</summary>
    private sealed class UploadBlock
    {
        public VkBuffer Buffer;
        public VmaAllocation Alloc;
        public nint Mapped;
        public bool Coherent;
        public ulong Size, Used;
        /// <summary>The timeline value of the submit that last copied out of it; reusable once the timeline passes it.</summary>
        public long At;
        /// <summary>Larger than a pool block, so it holds memory of its own rather than one of the pool's.</summary>
        public bool Own => Size > UploadBlockBytes;
    }

    /// <summary>A copy waiting for the next submit: staged bytes into a buffer range, into one mip and layer of an
    /// image, or (<see cref="Mips"/>) an image's chain blitted down from its base level.</summary>
    private readonly record struct PendingCopy(ImageId Image, BufferId Buffer, int Mip, int Layer, long DstOffset,
                                               VkBuffer Src, ulong SrcOffset, ulong Bytes, bool Mips,
                                               int X = 0, int Y = 0, int W = 0, int H = 0, int RowTexels = 0);

    /// <summary>Uploads made between submits: their staging and their copies, recorded at the head of the next
    /// submit; a block goes to <see cref="Spare"/> after it, is reused once that submit is past, and is freed
    /// once it sits there <see cref="StagingIdleSubmits"/> submits unused.</summary>
    private sealed class UploadState
    {
        public readonly List<UploadBlock> Blocks = new();
        public readonly List<UploadBlock> Spare = new();
        public readonly List<PendingCopy> Copies = new();
        /// <summary>Buffers made since the last submit, filled with zeros at its head ahead of every copy.</summary>
        public readonly List<BufferId> Zero = new();
        public readonly HashSet<uint> Touched = new();
        /// <summary>Images the transfer queue filled and released, each acquired at the next graphics submit's head.</summary>
        public readonly List<ImageId> Acquire = new();
        /// <summary><see cref="Ship"/>'s scratch: the copies it sends, the ones it leaves, the images it releases.</summary>
        public readonly List<PendingCopy> Sent = new(), Left = new();
        public readonly HashSet<uint> Mipped = new(), Seen = new();
        public readonly List<(ImageId Id, VkImg Img)> Released = new();
        public VkImageMemoryBarrier2[] Bars = new VkImageMemoryBarrier2[16];
        /// <summary>Copies or zero fills wait for a graphics submit's head.</summary>
        public bool Pending => Copies.Count > 0 || Zero.Count > 0;
    }

    private readonly UploadState _upload = new();
    /// <summary>The VMA pool every staging block comes out of, made with the device.</summary>
    private readonly VmaPool _stagePool;

    /// <summary>One block of the staging pool, which every upload that fits one is copied into: sized so a single area
    /// load's blocks fit comfortably under <see cref="StagingBudget"/> and release back to VMA quickly when idle.</summary>
    internal const ulong UploadBlockBytes = 8ul << 20;
    /// <summary>Staging held at once -- the pool's blocks and the allocations of uploads too large for one: past it the
    /// uploads so far go in a submit of their own and their staging is waited out and reused, so an area load (one long
    /// frame) stays inside it.</summary>
    private const ulong StagingBudget = 256ul << 20;
    /// <summary>Submits a spare staging block sits unused before <see cref="TrimStaging"/> returns it to the OS
    /// (the pool's floor block stays): ~2-4 s in play so LoadArea's 200+ MiB upload burst does not stay pinned
    /// in host-visible RAM while walking.</summary>
    private const long StagingIdleSubmits = 120;
    /// <summary>Maximum idle staging blocks destroyed per submit in <see cref="TrimStaging"/> so post-load
    /// bulk <c>vkFreeMemory</c>/unmap bursts are paced across frames instead of stalling one frame.</summary>
    private const int MaxTrimBlocksPerSubmit = 1;
    /// <summary>Each staged copy starts on this boundary: a BC block, a texel of every format, and the device's
    /// optimalBufferCopyOffsetAlignment floor.</summary>
    private const ulong UploadAlign = 16;
    /// <summary>VK_WHOLE_SIZE: a fill to the end of the buffer.</summary>
    private const ulong WholeSize = ~0ul;

    /// <summary>Bindless descriptors the table holds at most, clamped to the device's update-after-bind limit.</summary>
    private const uint BindlessWant = 65536;
    private readonly uint _bindlessCap, _maxDrawIndirect;

    /// <summary>The bindless table's free indices, and indices released but still visible to submits in flight.
    /// Index 0 is never handed out: a zero handle means "none" to every reader.</summary>
    private sealed class BindlessState
    {
        public readonly Stack<uint> Free = new();
        public readonly List<(long At, uint Index)> Dying = new();
        /// <summary>Images and samplers destroyed, waiting for the submit that points the indices released before them
        /// at the zero texel: until it runs, a released index still reads them.</summary>
        public readonly List<(long At, Action Free)> Behind = new();
        public uint Next = 1;
        public VkImageView Zero;
    }

    private readonly BindlessState _bindless = new();

    /// <summary>The seam's format as Vulkan's; Undefined for one the backend does not carry.</summary>
    internal static VkFormat Of(Format f) => f switch
    {
        Format.R8 => VkFormat.R8Unorm,
        Format.Rg8 => VkFormat.R8G8Unorm,
        Format.Rgba8 => VkFormat.R8G8B8A8Unorm,
        Format.Rgba8Srgb => VkFormat.R8G8B8A8Srgb,
        Format.Bgra8 => VkFormat.B8G8R8A8Unorm,
        Format.R16F => VkFormat.R16Sfloat,
        Format.Rg16F => VkFormat.R16G16Sfloat,
        Format.Rgba16F => VkFormat.R16G16B16A16Sfloat,
        Format.R32F => VkFormat.R32Sfloat,
        Format.Rg32F => VkFormat.R32G32Sfloat,
        Format.Rgba32F => VkFormat.R32G32B32A32Sfloat,
        Format.R8Ui => VkFormat.R8Uint,
        Format.R32Ui => VkFormat.R32Uint,
        Format.Rg32Ui => VkFormat.R32G32Uint,
        Format.Rgba32Ui => VkFormat.R32G32B32A32Uint,
        Format.R11G11B10F => VkFormat.B10G11R11UfloatPack32,
        Format.D16 => VkFormat.D16Unorm,
        Format.D24 => VkFormat.X8D24UnormPack32,
        Format.D24S8 => VkFormat.D24UnormS8Uint,
        Format.D32F => VkFormat.D32Sfloat,
        Format.D32FS8 => VkFormat.D32SfloatS8Uint,
        Format.Bc1 => VkFormat.Bc1RgbUnormBlock,
        Format.Bc1A => VkFormat.Bc1RgbaUnormBlock,
        Format.Bc2 => VkFormat.Bc2UnormBlock,
        Format.Bc3 => VkFormat.Bc3UnormBlock,
        Format.Bc4 => VkFormat.Bc4UnormBlock,
        Format.Bc4S => VkFormat.Bc4SnormBlock,
        Format.Bc5 => VkFormat.Bc5UnormBlock,
        Format.Bc5S => VkFormat.Bc5SnormBlock,
        Format.Bc6U => VkFormat.Bc6hUfloatBlock,
        Format.Bc6S => VkFormat.Bc6hSfloatBlock,
        Format.Bc7 => VkFormat.Bc7UnormBlock,
        _ => VkFormat.Undefined,
    };

    private static VkImageAspectFlags Aspect(Format f)
        => !f.IsDepth() ? VkImageAspectFlags.Color
         : f.HasStencil() ? VkImageAspectFlags.Depth | VkImageAspectFlags.Stencil : VkImageAspectFlags.Depth;

    /// <summary>The format features <paramref name="use"/> asks of a format. A sampled image is filtered somewhere,
    /// a colour target is blended into by some pass, and one copy flag stands for both a copy and a blit, which is
    /// how <see cref="CopyMissing"/> reads it -- so each of those asks for the pair. A storage image asks for the
    /// storage feature alone: the capability a packed format's qualifier declares is core Vulkan, not a device feature.</summary>
    private static VkFormatFeatureFlags Needs(ImageUse use)
    {
        VkFormatFeatureFlags n = 0;
        if ((use & (ImageUse.Sampled | ImageUse.Grey)) != 0)
            n |= VkFormatFeatureFlags.SampledImage | VkFormatFeatureFlags.SampledImageFilterLinear;
        if ((use & ImageUse.ColorTarget) != 0) n |= VkFormatFeatureFlags.ColorAttachment | VkFormatFeatureFlags.ColorAttachmentBlend;
        if ((use & ImageUse.DepthTarget) != 0) n |= VkFormatFeatureFlags.DepthStencilAttachment;
        if ((use & ImageUse.Storage) != 0) n |= VkFormatFeatureFlags.StorageImage;
        if ((use & ImageUse.CopySrc) != 0) n |= VkFormatFeatureFlags.BlitSrc | VkFormatFeatureFlags.TransferSrc;
        if ((use & ImageUse.CopyDst) != 0) n |= VkFormatFeatureFlags.BlitDst | VkFormatFeatureFlags.TransferDst;
        return n;
    }

    /// <summary>The uses <see cref="Needs"/> maps to a format feature, and those it answers with none because none
    /// names a way a texel is read or written: one is a queue the image is reached from, the others are where its
    /// memory comes from.</summary>
    private const ImageUse FeatureBound = ImageUse.Sampled | ImageUse.Grey | ImageUse.ColorTarget | ImageUse.DepthTarget
                                        | ImageUse.Storage | ImageUse.CopySrc | ImageUse.CopyDst;
    /// <inheritdoc cref="FeatureBound"/>
    private const ImageUse FeatureFree = ImageUse.Async | ImageUse.Transient | ImageUse.NoSpill;

    /// <summary>The uses in <paramref name="use"/> that <see cref="Needs"/> maps to no format feature and
    /// <see cref="FeatureFree"/> does not excuse, named; null when every one of them is answered.</summary>
    private static string? UnmappedUse(ImageUse use)
        => (use & ~(FeatureBound | FeatureFree)) is var loose and not ImageUse.None
         ? $"{loose} is reached in a way no format feature here stands for" : null;

    /// <summary>What this device does not offer <paramref name="f"/> for every way <paramref name="use"/> reaches an
    /// image of it, or null when it offers them all. A use mapped to no feature is itself the answer, so one added
    /// later falls back rather than passing as offered. <paramref name="unneeded"/> is what the caller's own image
    /// asks of no format though its use stands for it -- a target nothing filters or blends into.</summary>
    internal string? FormatMissing(Format f, ImageUse use, VkFormatFeatureFlags unneeded = 0)
    {
        if (UnmappedUse(use) is string loose) return $"{loose}, so {f} is not settled for it";
        VkFormatProperties p;
        _vki.vkGetPhysicalDeviceFormatProperties(_phys, Of(f), &p);
        VkFormatFeatureFlags missing = Needs(use) & ~unneeded & ~p.optimalTilingFeatures;
        return missing == 0 ? null : $"this device offers {f} as {p.optimalTilingFeatures}, which lacks {missing}";
    }

    /// <summary>An image of any kind the seam names: 2D, arrays, cubes and cube arrays, 3D; any mip count; colour,
    /// depth or block-compressed. Its contents are undefined until a render pass or an <see cref="Upload"/> writes them.</summary>
    public ImageId CreateImage(in ImageDesc d)
    {
        if (!OnThread("CreateImage")) return default;
        bool ms = d.Samples > 1;
        if (ms && (d.Kind != ImageKind.Tex2D || d.Mips != 1 || d.Layers != 1 || (d.Use & ImageUse.Storage) != 0 || d.Samples > Caps.MaxSamples
                   || !BitOperations.IsPow2(d.Samples))
            || Of(d.Fmt) == VkFormat.Undefined || d.W <= 0 || d.H <= 0 || d.Mips < 1 || d.Layers < 1)
            return Refused<ImageId>($"image {d.Label}: {d.Kind} {d.Fmt} {d.W}x{d.H} x{d.Samples} with {d.Mips} mips, {d.Layers} layers");
        if (UseRefusal(d) is { } bad) return Refused<ImageId>($"image {d.Label} {bad} ({d.Use})");
        if (d.Alias is string group) return CreateAliased(d, group);
        VkImageCreateInfo ici = ImageInfo(d, null);
        uint* fams = stackalloc uint[3];
        if ((d.Use & ImageUse.Async) != 0) Share(ref ici.sharingMode, ref ici.queueFamilyIndexCount, ref ici.pQueueFamilyIndices, fams, transfer: false);
        var aci = new VmaAllocationCreateInfo { usage = VmaMemoryUsage.AutoPreferDevice, priority = PriorityOf(d.Use) };
        // a device with no lazily allocated type gives this image ordinary device memory, which is what it had before
        if ((d.Use & ImageUse.Transient) != 0) aci.preferredFlags = VkMemoryPropertyFlags.LazilyAllocated;
        VkImage image;
        VmaAllocation a;
        Overflow o = OverflowOf(d.Use);
        VkResult r = PlaceImage(&ici, &aci, ImageBytes(d), o, &image, &a, out bool spilled);
        if (r != VkResult.Success && NoRoom(r) && o == Overflow.Refuse) return Unplaced<ImageId>($"image {d.Label}: {NoRoomTag}: {d.Kind} {d.Fmt} {d.W}x{d.H}");
        if (NoRoom(r)) return RefusedForRoom<ImageId>($"image {d.Label}: {NoRoomTag}: VMA refused {d.Kind} {d.Fmt} {d.W}x{d.H} ({r})");
        if (r != VkResult.Success) return Refused<ImageId>($"image {d.Label}: VMA refused {d.Kind} {d.Fmt} {d.W}x{d.H} ({r})");
        Name(VkObjectType.Image, image.Handle, d.Label);
        Vma.vmaSetAllocationName(_vma, a, d.Label);
        uint id = _images.Add(new VkImg { Image = image, Alloc = a, View = View(image, d, -1), Desc = d });
        if (spilled) _spilled.Add(id);
        return new ImageId(id);
    }

    /// <summary>The description image <paramref name="i"/> was made with; false for a stale or null id.</summary>
    internal bool DescOf(ImageId i, out ImageDesc d)
    {
        bool ok = _images.TryGet(i.Value, out VkImg img);
        d = ok ? img.Desc : default;
        return ok;
    }

    /// <summary><paramref name="d"/> as Vulkan creates it, optimally tiled. A cube's layers are its faces, six per cube.
    /// Aliased images carry <c>VK_IMAGE_CREATE_ALIAS_BIT</c> so drivers (notably RADV GFX11 DCC) disable incompatible
    /// compression and fast-clear metadata across differently-formatted lane members.</summary>
    private static VkImageCreateInfo ImageInfo(in ImageDesc d, void* next)
    {
        bool cube = d.Kind is ImageKind.Cube or ImageKind.CubeArray;
        VkImageCreateFlags flags = cube ? VkImageCreateFlags.CubeCompatible : VkImageCreateFlags.None;
        if (d.Alias != null) flags |= VkImageCreateFlags.Alias;
        return new VkImageCreateInfo
        {
            pNext = next, imageType = d.Kind == ImageKind.Tex3D ? VkImageType.Image3D : VkImageType.Image2D,
            flags = flags, format = Of(d.Fmt),
            extent = new VkExtent3D { width = (uint)d.W, height = (uint)d.H, depth = d.Kind == ImageKind.Tex3D ? (uint)Math.Max(d.D, 1) : 1 },
            mipLevels = (uint)d.Mips, arrayLayers = (uint)(d.Kind == ImageKind.Tex3D ? 1 : cube ? d.Layers * 6 : d.Layers),
            samples = (VkSampleCountFlags)Math.Max(d.Samples, 1), tiling = VkImageTiling.Optimal,
            usage = Usage(d.Use, d.Fmt), sharingMode = VkSharingMode.Exclusive, initialLayout = VkImageLayout.Undefined,
        };
    }

    /// <summary>The usage mask <paramref name="use"/> declares and no more: a flag the device cannot rule out can
    /// cost a target its framebuffer compression. A depth format attaches at the depth point whatever it names.</summary>
    internal static VkImageUsageFlags Usage(ImageUse use, Format f)
    {
        VkImageUsageFlags u = VkImageUsageFlags.None;
        if ((use & (ImageUse.Sampled | ImageUse.Grey)) != 0) u |= VkImageUsageFlags.Sampled;
        if ((use & ImageUse.CopySrc) != 0) u |= VkImageUsageFlags.TransferSrc;
        if ((use & ImageUse.CopyDst) != 0) u |= VkImageUsageFlags.TransferDst;
        if ((use & ImageUse.ColorTarget) != 0 && !f.IsDepth()) u |= VkImageUsageFlags.ColorAttachment;
        if ((use & ImageUse.DepthTarget) != 0 || f.IsDepth()) u |= VkImageUsageFlags.DepthStencilAttachment;
        if ((use & ImageUse.Storage) != 0) u |= VkImageUsageFlags.Storage;
        if ((use & ImageUse.Transient) != 0) u |= VkImageUsageFlags.TransientAttachment;
        return u;
    }

    /// <summary>Why <paramref name="d"/>'s uses cannot be one image's, or null: no use at all, or a transient
    /// attachment that is reached outside its pass, is not an attachment, or shares an alias lane.</summary>
    internal static string? UseRefusal(in ImageDesc d)
    {
        if (Usage(d.Use, d.Fmt) == VkImageUsageFlags.None) return "names no use at all";
        if ((d.Use & ImageUse.Transient) == 0) return null;
        if (d.Use.LeavesItsPass()) return "is transient and also reached outside its pass";
        if (!d.Use.IsTarget()) return "is transient and no attachment";
        return d.Alias != null ? "is transient and in an alias lane, whose memory outlives a pass" : null;
    }

    /// <summary>A view of every mip (<paramref name="mip"/> -1) or of one, typed as the shader declares the kind:
    /// a single-layer 2D image as 2D, more layers as an array, a cube as a cube. A grey image reads red into all
    /// three colours and alpha as 1. A non-negative <paramref name="layer"/> is one layer of an array or cube array,
    /// typed 2D: the attachment of one cascade or one cube face.</summary>
    private VkImageView View(VkImage image, in ImageDesc d, int mip, int layer = -1, bool array = false)
    {
        VkImageViewType type = layer >= 0 ? VkImageViewType.Image2D
                             : array ? VkImageViewType.Image2DArray : d.Kind switch
        {
            ImageKind.Tex3D => VkImageViewType.Image3D,
            ImageKind.Cube when d.Layers == 1 => VkImageViewType.ImageCube,
            ImageKind.Cube or ImageKind.CubeArray => VkImageViewType.ImageCubeArray,
            ImageKind.Tex2D when d.Layers == 1 => VkImageViewType.Image2D,
            _ => VkImageViewType.Image2DArray,
        };
        bool cube = d.Kind is ImageKind.Cube or ImageKind.CubeArray;
        var grey = new VkComponentMapping { r = VkComponentSwizzle.R, g = VkComponentSwizzle.R, b = VkComponentSwizzle.R, a = VkComponentSwizzle.One };
        var vci = new VkImageViewCreateInfo
        {
            image = image, viewType = type, format = Of(d.Fmt), components = (d.Use & ImageUse.Grey) != 0 ? grey : default,
            subresourceRange = new VkImageSubresourceRange
            {
                aspectMask = d.Fmt.IsDepth() ? VkImageAspectFlags.Depth : VkImageAspectFlags.Color,
                baseMipLevel = (uint)Math.Max(mip, 0), levelCount = mip < 0 ? (uint)d.Mips : 1,
                baseArrayLayer = (uint)Math.Max(layer, 0),
                layerCount = layer >= 0 ? 1 : d.Kind == ImageKind.Tex3D ? 1 : (uint)(cube ? d.Layers * 6 : d.Layers),
            },
        };
        VkImageView view;
        _vkd.vkCreateImageView(&vci, &view);
        return view;
    }

    /// <summary>The view binding one mip alone, made on first ask; mip -1 or a single-mip image is the whole view.
    /// Null for an image the device refused one, which every caller refuses to bind.</summary>
    private VkImageView ViewOf(VkImg img, int mip)
    {
        if (img.Image.IsNull) return default;
        if (mip < 0 || img.Desc.Mips == 1) return img.View;
        img.MipViews ??= new VkImageView[img.Desc.Mips];
        if (img.MipViews[mip].IsNull) img.MipViews[mip] = View(img.Image, img.Desc, mip);
        return img.MipViews[mip];
    }

    /// <summary>The attachment view of mip 0: every layer for <paramref name="layer"/> -1 (a layered pass, which a
    /// stage routes into with <c>gl_Layer</c>), one layer alone otherwise, made on first ask. Null when the layer is
    /// past the image. A cube's own view is typed as a cube, which no attachment may be, so a layered pass over one
    /// gets a 2D-array view of the same faces.</summary>
    private VkImageView AttachView(VkImg img, int layer)
    {
        int layers = Layers(img.Desc);
        if (LayerOutside(layer, layers)) return default;
        if (layers == 1) return img.View;
        // index `layers` holds the whole-array view, past the per-layer ones
        img.LayerViews ??= new VkImageView[layers + 1];
        int at = layer < 0 ? layers : layer;
        if (img.LayerViews[at].IsNull) img.LayerViews[at] = View(img.Image, img.Desc, 0, layer, array: true);
        return img.LayerViews[at];
    }

    /// <summary>Array layers an image holds, counting a cube's six faces each.</summary>
    /// <summary>The limits a pass plans against, from the device's table.</summary>
    internal static DeviceCaps CapsOf(in VkPhysicalDeviceLimits l, bool aniso)
        => new(Limit(l.maxImageDimension2D), Limit(l.maxImageArrayLayers), Limit(l.maxColorAttachments),
            MaxCount(l.framebufferColorSampleCounts & l.framebufferDepthSampleCounts),
            Limit(l.maxPerStageDescriptorSampledImages), Limit(l.maxDescriptorSetSampledImages),
            Limit(l.maxPerStageDescriptorStorageBuffers), Limit(l.maxPerStageDescriptorStorageBuffers),
            Limit(l.maxComputeWorkGroupInvocations),
            Limit(l.minUniformBufferOffsetAlignment), Limit(l.minStorageBufferOffsetAlignment), aniso ? l.maxSamplerAnisotropy : 1f);

    /// <summary>A device limit as an int: UINT32_MAX, which some drivers report for "unbounded", reads as int.MaxValue.</summary>
    private static int Limit(ulong v) => (int)Math.Min(v, int.MaxValue);

    /// <summary>The largest sample count in <paramref name="counts"/>, at most 8 -- what a multisampled target may ask for.</summary>
    private static int MaxCount(VkSampleCountFlags counts)
    {
        uint c = (uint)counts & 15u;
        return c == 0 ? 1 : 1 << BitOperations.Log2(c);
    }

    private static int Layers(in ImageDesc d)
        => d.Kind == ImageKind.Tex3D ? 1 : d.Kind is ImageKind.Cube or ImageKind.CubeArray ? d.Layers * 6 : d.Layers;

    /// <summary>Bytes one mip of one layer holds tightly packed: block rows for a compressed format.</summary>
    internal static long LevelBytes(in ImageDesc d, int mip)
    {
        int w = Math.Max(d.W >> mip, 1), h = Math.Max(d.H >> mip, 1), z = d.Kind == ImageKind.Tex3D ? Math.Max(d.D >> mip, 1) : 1;
        if (d.Fmt.IsCompressed()) return (long)((w + 3) / 4) * ((h + 3) / 4) * d.Fmt.BlockBytes();
        return (long)w * h * z * TexelBytes(d.Fmt);
    }

    private static int TexelBytes(Format f) => f switch
    {
        Format.R8 or Format.R8Ui => 1,
        Format.Rg8 or Format.R16F or Format.D16 => 2,
        Format.Rg16F or Format.R32F or Format.R32Ui or Format.Rgba8 or Format.Rgba8Srgb or Format.Bgra8 or Format.R11G11B10F
            or Format.D24 or Format.D24S8 or Format.D32F => 4,
        Format.Rgba16F or Format.Rg32F or Format.Rg32Ui or Format.D32FS8 => 8,
        _ => 16,
    };

    /// <summary>Copy <paramref name="bytes"/> -- one mip of one layer, tightly packed -- into <paramref name="i"/> at
    /// the head of the next submit. Cold: an area load. False (logged) when the size is wrong or staging is refused.</summary>
    internal bool Upload(ImageId i, int mip, int layer, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("Upload") || !_images.TryGet(i.Value, out VkImg img)) return Fault("Upload: stale image");
        if (img.Group != null) return Fault($"Upload into {img.Desc.Label}: an alias group's image keeps no contents past another member's use");
        if (CopyMissing(img.Desc.Use, false) is { } why) return Fault($"Upload into {img.Desc.Label}: it {why}");
        if (mip < 0 || mip >= img.Desc.Mips || bytes.Length != LevelBytes(img.Desc, mip))
            return Fault($"Upload into {img.Desc.Label}: {bytes.Length} bytes for mip {mip}, which holds {LevelBytes(img.Desc, Math.Clamp(mip, 0, img.Desc.Mips - 1))}");
        if (!Stage(bytes, out VkBuffer src, out ulong at)) return false;
        _upload.Copies.Add(new PendingCopy(i, default, mip, layer, 0, src, at, (ulong)bytes.Length, false));
        return true;
    }

    /// <summary>Fill <paramref name="i"/>'s mips past the base from it, linearly downsampled, after the uploads before it.</summary>
    internal void GenerateMips(ImageId i)
    {
        if (!OnThread("GenerateMips")) return;
        if (!_images.TryGet(i.Value, out VkImg img)) { Fault("GenerateMips: stale image"); return; }
        if (img.Desc.Mips == 1) return;
        if (MipsMissing(img) is { } why) { Fault($"GenerateMips: {img.Desc.Label} {why}"); return; }
        _upload.Copies.Add(new PendingCopy(i, default, 0, 0, 0, default, 0, 0, true));
    }

    /// <summary>Why <paramref name="img"/>'s chain cannot be blitted down from its base, or null: the blit reads the
    /// image and writes it, so it has to be both ends of a copy.</summary>
    private static string? MipsMissing(VkImg img)
        => CopyMissing(img.Desc.Use, true) ?? CopyMissing(img.Desc.Use, false);

    /// <summary>The layout a filled image settles in: shader-readable where anything samples it, and the transfer
    /// destination it was filled in otherwise -- that layout asks for the sampled usage an upload alone does not.</summary>
    internal static VkImageLayout Settled(ImageUse use)
        => (use & (ImageUse.Sampled | ImageUse.Grey)) != 0
            ? VkImageLayout.ShaderReadOnlyOptimal : VkImageLayout.TransferDstOptimal;

    /// <summary>Copy <paramref name="bytes"/> into <paramref name="b"/> at <paramref name="offset"/> at the head of the
    /// next submit: a large, cold write (a mesh arena's vertices) that a recorded update would carry inline. Staged a block
    /// at a time, so a write past the staging budget waits out its earlier pieces rather than being refused.</summary>
    internal bool Upload(BufferId b, long offset, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("Upload") || !_buffers.TryGet(b.Value, out VkBuf buf)) return Fault("Upload: stale buffer");
        if (!Bounds.Inside(offset, bytes.Length, buf.Desc.Bytes)) return Fault($"Upload of {bytes.Length} bytes at {offset} into {buf.Desc.Label}'s {buf.Desc.Bytes}");
        if (bytes.IsEmpty) return true;
        for (int sent = 0; sent < bytes.Length;)
        {
            int n = Math.Min(bytes.Length - sent, (int)UploadBlockBytes);
            if (!Stage(bytes.Slice(sent, n), out VkBuffer src, out ulong at)) return false;
            _upload.Copies.Add(new PendingCopy(default, b, 0, 0, offset + sent, src, at, (ulong)n, false));
            sent += n;
        }
        return true;
    }

    /// <summary>The pool every staging block that fits one comes out of: host-visible memory in whole blocks, bump
    /// allocated (the linear algorithm, which hands out of the newest block alone), with one block kept once the loads
    /// stop. How much a load may hold is <see cref="Make"/>'s budget check, the one that says so when it refuses.</summary>
    private VmaPool MakeStagePool()
    {
        VkBufferCreateInfo bci = StageInfo();
        var aci = new VmaAllocationCreateInfo
        {
            usage = VmaMemoryUsage.Auto,
            flags = VmaAllocationCreateFlags.HostAccessSequentialWrite | VmaAllocationCreateFlags.Mapped,
        };
        uint type;
        Check(Vma.vmaFindMemoryTypeIndexForBufferInfo(_vma, &bci, &aci, &type), "vmaFindMemoryTypeIndexForBufferInfo (upload staging)");
        var pci = new VmaPoolCreateInfo
        {
            memoryTypeIndex = type, flags = VmaPoolCreateFlags.LinearAlgorithm, blockSize = UploadBlockBytes,
            minBlockCount = 1,
        };
        Check(Vma.vmaCreatePool(_vma, &pci, out VmaPool p), "vmaCreatePool (upload staging)");
        return p;
    }

    /// <summary>A buffer over one whole block, which is what a block of the pool is handed out as.</summary>
    private static VkBufferCreateInfo StageInfo()
        => new() { size = UploadBlockBytes, usage = VkBufferUsageFlags.TransferSrc, sharingMode = VkSharingMode.Exclusive };

    /// <summary>Copy <paramref name="bytes"/> into the open staging block, opening one when it is full.</summary>
    private bool Stage(ReadOnlySpan<byte> bytes, out VkBuffer src, out ulong at)
    {
        src = default; at = 0;
        ulong len = (ulong)bytes.Length;
        UploadBlock? b = _upload.Blocks.Count > 0 ? _upload.Blocks[^1] : null;
        if (b == null || !Bounds.Inside(b.Used, len, b.Size))
        {
            b = Open(len);
            if (b == null) return false;
            b.Used = 0;
            _upload.Blocks.Add(b);
        }
        src = b.Buffer; at = b.Used;
        if (!CopyIntoUploadBlock(b, at, bytes)) return false;
        b.Used = (at + len + UploadAlign - 1) & ~(UploadAlign - 1);
        return true;
    }

    private bool CopyIntoUploadBlock(UploadBlock b, ulong at, ReadOnlySpan<byte> bytes)
    {
        ulong len = (ulong)bytes.Length;
        fixed (byte* p = bytes)
        {
            if (b.Mapped != 0 && b.Coherent)
                Buffer.MemoryCopy(p, (void*)((nuint)b.Mapped + (nuint)at), len, len);
            else if (Vma.vmaCopyMemoryToAllocation(_vma, p, b.Alloc, at, len) != VkResult.Success)
                return Fault("upload staging: the copy into the mapped allocation was refused");
        }
        return true;
    }

    /// <summary>A block to stage <paramref name="len"/> bytes in: a spare one whose submit is past, else a new one the
    /// budget has room for, else the uploads so far go out in a submit of their own and the oldest spare that fits is
    /// waited out and reused, giving up the spares too small for this one when the budget needs them. Null (logged)
    /// when none came.</summary>
    private UploadBlock? Open(ulong len)
    {
        UploadBlock? b = Reuse(len, wait: false) ?? Make(len);
        if (b != null) return b;
        if (!UploadsAhead()) return null;
        b = Reuse(len, wait: true);
        while (b == null && GiveUp()) b = Make(len);
        if (b == null) Fault($"upload staging: no block for {len >> 20} MiB inside the {StagingBudget >> 20} MiB budget");
        return b;
    }

    /// <summary>A block of the pool for <paramref name="len"/> bytes, or its own allocation when no block holds that
    /// much; null when the budget has no room for it, or (logged) when VMA refuses it.</summary>
    private UploadBlock? Make(ulong len)
    {
        ulong size = Math.Max(len, UploadBlockBytes);
        if (!Bounds.Inside(Staging.Bytes, size, StagingBudget)) return null;
        var b = new UploadBlock { Size = size };
        bool made = b.Own
                  ? HostBuffer(size, VkBufferUsageFlags.TransferSrc, VmaAllocationCreateFlags.HostAccessSequentialWrite | VmaAllocationCreateFlags.Mapped, out b.Buffer, out b.Alloc, out b.Mapped, out b.Coherent)
                  : PoolBlock(out b.Buffer, out b.Alloc, out b.Mapped, out b.Coherent);
        if (made) { Vma.vmaSetAllocationName(_vma, b.Alloc, "upload staging"); return b; }
        Fault($"upload staging: VMA refused {size >> 20} MiB");
        return null;
    }

    /// <summary>One block of the pool as a buffer over the whole of it, so a block costs one Vulkan buffer however many
    /// uploads it carries; false when the device refused the memory.</summary>
    private bool PoolBlock(out VkBuffer b, out VmaAllocation a, out nint mapped, out bool coherent)
    {
        VkBufferCreateInfo bci = StageInfo();
        var aci = new VmaAllocationCreateInfo
        {
            pool = _stagePool,
            flags = VmaAllocationCreateFlags.HostAccessSequentialWrite | VmaAllocationCreateFlags.Mapped,
        };
        VkBuffer nb;
        VmaAllocation na;
        VmaAllocationInfo info;
        bool ok = Vma.vmaCreateBuffer(_vma, &bci, &aci, &nb, &na, &info) == VkResult.Success;
        b = ok ? nb : default;
        a = ok ? na : default;
        mapped = ok ? (nint)info.pMappedData : 0;
        coherent = ok && IsHostCoherent(info.memoryType);
        return ok;
    }

    /// <summary>The most recently used spare block of at least <paramref name="len"/> bytes whose submit is past, taken
    /// off the list -- the newest first, so the rest age toward the idle trim; <paramref name="wait"/> blocks on the
    /// oldest such block when none is past yet. Null when the list has none that fits.</summary>
    private UploadBlock? Reuse(ulong len, bool wait)
    {
        List<UploadBlock> spare = _upload.Spare;
        int oldest = -1;
        for (int k = spare.Count - 1; k >= 0; k--)
        {
            if (spare[k].Size < len) continue;
            if (PassedNow(spare[k].At)) { UploadBlock got = spare[k]; spare.RemoveAt(k); return got; }
            if (oldest < 0 || spare[k].At < spare[oldest].At) oldest = k;
        }
        if (!wait || oldest < 0) return null;
        VkResult r = WaitFor(spare[oldest].At);
        if (r != VkResult.Success) { Fault($"upload staging: waiting out a staging block's submit returned {r}"); return null; }
        UploadBlock w = spare[oldest];
        spare.RemoveAt(oldest);
        return w;
    }

    /// <summary>Give up the longest-idle spare block whose submit is past, so the budget has room for a larger one;
    /// false when every spare is still in flight, or there are none.</summary>
    private bool GiveUp()
    {
        List<UploadBlock> spare = _upload.Spare;
        int oldest = -1;
        for (int k = 0; k < spare.Count; k++)
            if (PassedNow(spare[k].At) && (oldest < 0 || spare[k].At < spare[oldest].At)) oldest = k;
        if (oldest < 0) return false;
        Vma.vmaDestroyBuffer(_vma, spare[oldest].Buffer, spare[oldest].Alloc);
        spare.RemoveAt(oldest);
        return true;
    }

    /// <summary>Free spare blocks unused for <see cref="StagingIdleSubmits"/> submits, paced to at most
    /// <see cref="MaxTrimBlocksPerSubmit"/> per submit so bulk <c>vkFreeMemory</c>/unmap bursts cannot hitch one frame.</summary>
    private void TrimStaging()
    {
        List<UploadBlock> spare = _upload.Spare;
        int freed = 0;
        for (int k = spare.Count - 1; k >= 0 && freed < MaxTrimBlocksPerSubmit; k--)
        {
            if (_submits - spare[k].At < StagingIdleSubmits || !Passed(spare[k].At)) continue;
            Vma.vmaDestroyBuffer(_vma, spare[k].Buffer, spare[k].Alloc);
            spare.RemoveAt(k);
            freed++;
        }
        if (freed == 0)
            TrimAsyncStaging(MaxTrimBlocksPerSubmit);
    }

    /// <summary>The staging blocks held and their bytes: the pool's blocks as VMA counts them, plus the allocations of
    /// the uploads too large for one, in use and spare. The budget is measured against this.</summary>
    internal (int Blocks, ulong Bytes) Staging
    {
        get
        {
            Vma.vmaGetPoolStatistics(_vma, _stagePool, out VmaStatistics s);
            int blocks = (int)s.blockCount;
            ulong bytes = s.blockBytes;
            foreach (UploadBlock b in _upload.Blocks) if (b.Own) { blocks++; bytes += b.Size; }
            foreach (UploadBlock b in _upload.Spare) if (b.Own) { blocks++; bytes += b.Size; }
            AddAsyncOwnStaging(ref blocks, ref bytes);
            return (blocks, bytes);
        }
    }

    /// <summary>Send the first fills on the transfer queue, then record every other pending upload and the acquire of
    /// what the transfer queue released at the head of the submit, each image left readable, and hand the staging
    /// to the deaths queue. An image or buffer destroyed since its upload is skipped.</summary>
    private void FlushUploads()
    {
        Ship();
        UploadState u = _upload;
        if (u.Acquire.Count > 0)
        {
            foreach (ImageId id in u.Acquire)
            {
                if (!_images.TryGet(id.Value, out VkImg img)) continue;
                Remember(img);
                Queue(Handover(img, acquire: true));
                img.Layout = Settled(img.Desc.Use);
                img.Written = false;
            }
            // its own batch: a transition merged into an acquire would no longer match the release
            Flush();
        }
        if (u.Zero.Count > 0)
        {
            foreach (BufferId z in u.Zero) if (_buffers.TryGet(z.Value, out VkBuf? b)) Use(b, VkPipelineStageFlags2.AllTransfer, VkAccessFlags2.TransferWrite);
            Flush();
            foreach (BufferId z in u.Zero) if (_buffers.TryGet(z.Value, out VkBuf? b)) _vkd.vkCmdFillBuffer(_cmd, b.Buffer, 0, WholeSize, 0);
        }
        if (u.Copies.Count == 0) return;
        // every destination's barrier first, so they record as one call ahead of all the copies
        foreach (PendingCopy p in u.Copies)
        {
            if (!p.Buffer.IsNull) { if (_buffers.TryGet(p.Buffer.Value, out VkBuf? b)) Use(b, VkPipelineStageFlags2.AllTransfer, VkAccessFlags2.TransferWrite); }
            else if (!p.Mips && _images.TryGet(p.Image.Value, out VkImg img)) Transition(img, VkImageLayout.TransferDstOptimal);
        }
        Flush();
        u.Seen.Clear();
        foreach (PendingCopy p in u.Copies)
        {
            if (!p.Buffer.IsNull)
            {
                if (!_buffers.TryGet(p.Buffer.Value, out VkBuf? b)) continue;
                if (!u.Seen.Add(p.Buffer.Value)) { CopyOrder(_cmd); u.Seen.Clear(); u.Seen.Add(p.Buffer.Value); }
                var region = new VkBufferCopy { srcOffset = p.SrcOffset, dstOffset = (ulong)p.DstOffset, size = p.Bytes };
                _vkd.vkCmdCopyBuffer(_cmd, p.Src, b.Buffer, 1, &region);
                continue;
            }
            if (!_images.TryGet(p.Image.Value, out VkImg img)) continue;
            if (p.Mips) { BlitMips(img); continue; }
            if (img.Layout != VkImageLayout.TransferDstOptimal) { Transition(img, VkImageLayout.TransferDstOptimal); Flush(); }
            u.Touched.Add(p.Image.Value);
            VkBufferImageCopy r = Region(p, img);
            _vkd.vkCmdCopyBufferToImage(_cmd, p.Src, img.Image, VkImageLayout.TransferDstOptimal, 1, &r);
            img.Written = true;
        }
        foreach (uint id in u.Touched)
            if (_images.TryGet(id, out VkImg img)) Transition(img, Settled(img.Desc.Use));
    }

    /// <summary>The staged bytes of <paramref name="p"/> as one copy into its mip and layer of <paramref name="img"/>.</summary>
    private static VkBufferImageCopy Region(in PendingCopy p, VkImg img) => new()
    {
        bufferOffset = p.SrcOffset, bufferRowLength = (uint)p.RowTexels,
        imageSubresource = new VkImageSubresourceLayers { aspectMask = Aspect(img.Desc.Fmt), mipLevel = (uint)p.Mip, baseArrayLayer = (uint)p.Layer, layerCount = 1 },
        imageOffset = new VkOffset3D { x = p.X, y = p.Y },
        imageExtent = p.W > 0 ? new VkExtent3D { width = (uint)p.W, height = (uint)p.H, depth = 1 } : new VkExtent3D
        {
            width = (uint)Math.Max(img.Desc.W >> p.Mip, 1), height = (uint)Math.Max(img.Desc.H >> p.Mip, 1),
            depth = img.Desc.Kind == ImageKind.Tex3D ? (uint)Math.Max(img.Desc.D >> p.Mip, 1) : 1,
        },
    };

    /// <summary>The flushed uploads ran in a submitted recording: their blocks go to the spare list once it is done, and
    /// the queue empties. A refused recording skips this, and the same copies flush again into the next.</summary>
    private void CommitUploads()
    {
        UploadState u = _upload;
        foreach (UploadBlock b in u.Blocks) { b.At = Next; u.Spare.Add(b); }
        u.Blocks.Clear();
        long tTrim = System.Diagnostics.Stopwatch.GetTimestamp();
        TrimStaging();
        _lastHold.Trim += System.Diagnostics.Stopwatch.GetTimestamp() - tTrim;
        u.Copies.Clear();
        u.Zero.Clear();
        u.Touched.Clear();
        u.Acquire.Clear();
    }

    /// <summary>Each mip from the one above it by a linear blit, every layer at once, with one barrier per level -- the
    /// level the next blit reads into its source layout -- and one more for the whole chain at the end. False (logged)
    /// when it was not created as both ends of a copy, which the blit of itself onto itself needs.</summary>
    private bool BlitMips(VkImg img)
    {
        if (MipsMissing(img) is { } why) return Fault($"GenerateMips: {img.Desc.Label} {why}");
        Transition(img, VkImageLayout.TransferDstOptimal);
        Flush();
        uint layers = (uint)(img.Desc.Kind is ImageKind.Cube or ImageKind.CubeArray ? img.Desc.Layers * 6 : img.Desc.Layers);
        for (int m = 1; m < img.Desc.Mips; m++)
        {
            MipBarrier(img, m - 1);
            var b = new VkImageBlit
            {
                srcSubresource = new VkImageSubresourceLayers { aspectMask = VkImageAspectFlags.Color, mipLevel = (uint)(m - 1), layerCount = layers },
                dstSubresource = new VkImageSubresourceLayers { aspectMask = VkImageAspectFlags.Color, mipLevel = (uint)m, layerCount = layers },
            };
            bool vol = img.Desc.Kind == ImageKind.Tex3D;
            b.srcOffsets[1] = new VkOffset3D { x = Math.Max(img.Desc.W >> (m - 1), 1), y = Math.Max(img.Desc.H >> (m - 1), 1), z = vol ? Math.Max(img.Desc.D >> (m - 1), 1) : 1 };
            b.dstOffsets[1] = new VkOffset3D { x = Math.Max(img.Desc.W >> m, 1), y = Math.Max(img.Desc.H >> m, 1), z = vol ? Math.Max(img.Desc.D >> m, 1) : 1 };
            _vkd.vkCmdBlitImage(_cmd, img.Image, VkImageLayout.TransferSrcOptimal, img.Image, VkImageLayout.TransferDstOptimal, 1, &b, VkFilter.Linear);
        }
        MipsSettled(img);
        return true;
    }

    /// <summary>The whole chain into the layout a filled image settles in, as one call: the levels the blits read from
    /// the transfer-source layout each left them in, and the last level -- which nothing read -- from the destination.
    /// Each level is written once, so nothing but this needs to put it back.</summary>
    private void MipsSettled(VkImg img)
    {
        VkImageLayout to = Settled(img.Desc.Use);
        // the chain claimed an alias member at its first barrier; this closes that member's write, nothing more
        Claim(img, to, writes: false);
        (VkPipelineStageFlags2 ds, VkAccessFlags2 da) = MeshScope(Scope(to));
        VkImageMemoryBarrier2 b = Whole(img);
        b.srcStageMask = VkPipelineStageFlags2.AllTransfer;
        b.srcAccessMask = VkAccessFlags2.TransferWrite;
        b.dstStageMask = ds;
        b.dstAccessMask = da;
        b.newLayout = to;
        uint last = (uint)(img.Desc.Mips - 1);
        if (last > 0)
        {
            b.oldLayout = VkImageLayout.TransferSrcOptimal;
            b.subresourceRange.baseMipLevel = 0;
            b.subresourceRange.levelCount = last;
            Queue(b);
        }
        b.oldLayout = VkImageLayout.TransferDstOptimal;
        b.subresourceRange.baseMipLevel = last;
        b.subresourceRange.levelCount = 1;
        Queue(b);
        Flush();
        img.Layout = to;
        img.Written = false;
    }

    /// <summary><paramref name="mip"/> of <paramref name="img"/>, every layer, from the fill or blit that wrote it into
    /// the source of the blit that reads it next.</summary>
    private void MipBarrier(VkImg img, int mip)
    {
        const VkImageLayout from = VkImageLayout.TransferDstOptimal, to = VkImageLayout.TransferSrcOptimal;
        (VkPipelineStageFlags2 ss, VkAccessFlags2 sa) = MeshScope(Scope(from));
        (VkPipelineStageFlags2 ds, VkAccessFlags2 da) = MeshScope(Scope(to));
        var b = new VkImageMemoryBarrier2
        {
            srcStageMask = ss, srcAccessMask = sa & WriteAccess, dstStageMask = ds, dstAccessMask = da,
            oldLayout = from, newLayout = to, srcQueueFamilyIndex = QueueFamilyIgnored, dstQueueFamilyIndex = QueueFamilyIgnored,
            image = img.Image,
            subresourceRange = new VkImageSubresourceRange
            {
                aspectMask = VkImageAspectFlags.Color, baseMipLevel = (uint)mip, levelCount = 1,
                layerCount = Vortice.Vulkan.Vulkan.VK_REMAINING_ARRAY_LAYERS,
            },
        };
        var di = new VkDependencyInfo { imageMemoryBarrierCount = 1, pImageMemoryBarriers = &b };
        _vkd.vkCmdPipelineBarrier2(_cmd, &di);
        _barrierN++;
    }

    /// <summary>The bindless table's layout, pool and one set: a variable-length, partially bound, update-after-bind
    /// array of combined samplers, so a texture joins or leaves it between submits without a rebind.</summary>
    private (VkDescriptorSetLayout, VkDescriptorPool, VkDescriptorSet, uint) MakeBindless()
    {
        var v12 = new VkPhysicalDeviceVulkan12Properties();
        var props = new VkPhysicalDeviceProperties2 { pNext = &v12 };
        _vki.vkGetPhysicalDeviceProperties2(_phys, &props);
        uint cap = Math.Min(BindlessWant, Math.Min(v12.maxDescriptorSetUpdateAfterBindSampledImages,
                                                   v12.maxPerStageDescriptorUpdateAfterBindSampledImages));
        var binding = new VkDescriptorSetLayoutBinding
        {
            binding = 0, descriptorType = VkDescriptorType.CombinedImageSampler, descriptorCount = cap, stageFlags = VkShaderStageFlags.All,
        };
        VkDescriptorBindingFlags flags = VkDescriptorBindingFlags.PartiallyBound | VkDescriptorBindingFlags.UpdateAfterBind
                                       | VkDescriptorBindingFlags.VariableDescriptorCount;
        var bf = new VkDescriptorSetLayoutBindingFlagsCreateInfo { bindingCount = 1, pBindingFlags = &flags };
        var lci = new VkDescriptorSetLayoutCreateInfo
        {
            pNext = &bf, flags = VkDescriptorSetLayoutCreateFlags.UpdateAfterBindPool, bindingCount = 1, pBindings = &binding,
        };
        VkDescriptorSetLayout layout;
        Check(_vkd.vkCreateDescriptorSetLayout(&lci, &layout), "vkCreateDescriptorSetLayout (bindless)");
        var size = new VkDescriptorPoolSize { type = VkDescriptorType.CombinedImageSampler, descriptorCount = cap };
        var pci = new VkDescriptorPoolCreateInfo { flags = VkDescriptorPoolCreateFlags.UpdateAfterBind, maxSets = 1, poolSizeCount = 1, pPoolSizes = &size };
        VkDescriptorPool pool;
        Check(_vkd.vkCreateDescriptorPool(&pci, &pool), "vkCreateDescriptorPool (bindless)");
        var count = new VkDescriptorSetVariableDescriptorCountAllocateInfo { descriptorSetCount = 1, pDescriptorCounts = &cap };
        var ai = new VkDescriptorSetAllocateInfo { pNext = &count, descriptorPool = pool, descriptorSetCount = 1, pSetLayouts = &layout };
        VkDescriptorSet set;
        Check(_vkd.vkAllocateDescriptorSets(&ai, &set), "vkAllocateDescriptorSets (bindless)");
        return (layout, pool, set, cap);
    }

    /// <summary>A bindless handle for <paramref name="i"/> sampled through <paramref name="s"/> (null: nearest), the
    /// descriptor index in the low word; the null handle (logged) when the table is full. The image must be readable
    /// by the time a draw indexes it -- an upload leaves it so.</summary>
    internal BindlessHandle Bindless(ImageId i, SamplerId s)
    {
        if (!OnThread("Bindless") || !_images.TryGet(i.Value, out VkImg img)) return Refused<BindlessHandle>("Bindless: stale image");
        if (img.Group != null) return Refused<BindlessHandle>($"Bindless: {img.Desc.Label} is in an alias group, whose images a rebind remakes");
        VkSampler sampler = _nearest;
        if (!s.IsNull && !_samplers.TryGet(s.Value, out sampler)) return Refused<BindlessHandle>("Bindless: stale sampler");
        BindlessState t = _bindless;
        uint index = t.Free.Count > 0 ? t.Free.Pop() : t.Next < _bindlessCap ? t.Next++ : 0;
        if (index == 0) return Refused<BindlessHandle>($"Bindless: all {_bindlessCap} descriptors are in use");
        WriteBindless(index, img.View, sampler);
        return new BindlessHandle(index);
    }

    private void WriteBindless(uint index, VkImageView view, VkSampler sampler)
    {
        var info = new VkDescriptorImageInfo { sampler = sampler, imageView = view, imageLayout = VkImageLayout.ShaderReadOnlyOptimal };
        var w = new VkWriteDescriptorSet
        {
            dstSet = _bindlessSet, dstBinding = 0, dstArrayElement = index, descriptorCount = 1,
            descriptorType = VkDescriptorType.CombinedImageSampler, pImageInfo = &info,
        };
        _vkd.vkUpdateDescriptorSets(1, &w, 0, null);
    }

    /// <summary>Index 0's texel: a stage reading a handle nobody filled reads <c>(0, 0, 0, 1)</c> rather than an
    /// unwritten descriptor, matching OpenGL's unbound <c>GL_TEXTURE_2D</c> sample so custom shaders reading an
    /// unloading or missing map's alpha (e.g. <c>fs_plt_hair</c>) do not discard the whole part.</summary>
    private void MakeBindlessZero()
    {
        ImageId zero = CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1, 1, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "bindless zero"));
        if (!_images.TryGet(zero.Value, out VkImg img)) throw new InvalidOperationException("the bindless zero texel was refused");
        ReadOnlySpan<byte> texel = [0, 0, 0, 255];
        Upload(zero, 0, 0, texel);
        _bindless.Zero = img.View;
        WriteBindless(0, img.View, _nearest);
    }

    /// <summary>Indices released before a finished submit go back to the free list, each pointed at the zero texel
    /// first: its image may be gone, and a record that still names it must read something. At the head of every
    /// graphics submit, and a frame that reaches the screen always makes one (the present's blit records there), so
    /// an async-only stretch holds the deaths longer and changes nothing else. In the order they were queued.</summary>
    private void RecycleBindless()
    {
        BindlessState t = _bindless;
        int n = 0;
        while (n < t.Dying.Count && Passed(t.Dying[n].At)) n++;
        if (n > 0)
        {
            var info = new VkDescriptorImageInfo { sampler = _nearest, imageView = t.Zero, imageLayout = VkImageLayout.ShaderReadOnlyOptimal };
            const int Chunk = 64;
            VkWriteDescriptorSet* writes = stackalloc VkWriteDescriptorSet[Chunk];
            for (int at = 0; at < n;)
            {
                int batch = Math.Min(Chunk, n - at);
                for (int k = 0; k < batch; k++)
                {
                    uint index = t.Dying[at + k].Index;
                    writes[k] = new VkWriteDescriptorSet
                    {
                        dstSet = _bindlessSet, dstBinding = 0, dstArrayElement = index, descriptorCount = 1,
                        descriptorType = VkDescriptorType.CombinedImageSampler, pImageInfo = &info,
                    };
                    t.Free.Push(index);
                }
                _vkd.vkUpdateDescriptorSets((uint)batch, writes, 0, null);
                at += batch;
            }
            t.Dying.RemoveRange(0, n);
        }
        n = 0;
        while (n < t.Behind.Count && Passed(t.Behind[n].At)) Later(t.Behind[n++].Free);
        if (n > 0) t.Behind.RemoveRange(0, n);
    }

    /// <summary>Free an image or a sampler once the indices released before it read the zero texel and no submit in
    /// flight can still reach it: <see cref="RecycleBindless"/> hands it to the deaths queue at the rewriting submit.</summary>
    private void LaterThanBindless(Action free) => _bindless.Behind.Add((Next, free));

    /// <summary>Give <paramref name="h"/>'s index back once no submit in flight can still index it. The null handle
    /// names the zero texel and is nobody's to give back; one past the table never came from it.</summary>
    internal void Unbind(BindlessHandle h)
    {
        if (!OnThread("Unbind") || h.Value == 0) return;
        if (h.Value >= _bindlessCap) { Fault($"Unbind: handle {h.Value} is past the table's {_bindlessCap} descriptors"); return; }
        _bindless.Dying.Add((Next, (uint)h.Value));
    }

    /// <summary>The bindless table on set 1 of both bind points (the compute one alone on the async queue), once at the
    /// head of a submit: every pipeline shares the layout, so no later bind disturbs it.</summary>
    private void BindBindless()
    {
        VkDescriptorSet set = _bindlessSet;
        if (!_onAsync) _vkd.vkCmdBindDescriptorSets(_cmd, VkPipelineBindPoint.Graphics, _pipeLayout, VulkanToolchain.BindlessSet, 1, &set, 0, null);
        _vkd.vkCmdBindDescriptorSets(_cmd, VkPipelineBindPoint.Compute, _pipeLayout, VulkanToolchain.BindlessSet, 1, &set, 0, null);
    }

    /// <summary>An attachment layer past an image's last one has no view.</summary>
    internal static bool LayerOutside(int layer, int layers) => layer >= layers;
}
