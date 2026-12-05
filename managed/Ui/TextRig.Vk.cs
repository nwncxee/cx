using System;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Ui;

public static partial class TextRig
{
    /// <summary>The glyph sheet's Vulkan copy on one device, and the epoch and append seq it was uploaded from.</summary>
    private sealed class RigVkState
    {
        public VkBackend? Dev;
        public ImageId Atlas;
        public SamplerId Sampler;
        public int Epoch = -1;
        public int PatchSeq;
    }

    private static volatile RigVkState _vk = new();

    /// <summary>The replay's vertex stage, for the Vulkan replay to translate as GL compiles it.</summary>
    internal static string VertexText => VSrc;

    /// <summary>Kind <paramref name="k"/>'s fragment stage, as <see cref="VertexText"/>.</summary>
    internal static string FragmentText(UiDrawKind k) => FragmentSource(k);

    /// <summary>The occlusion opacity of a command anchored to nothing: the scene test returns 1.</summary>
    internal const float NoSceneTest = NoTest;

    /// <summary>The glyph sheet on <paramref name="vk"/>: uploaded on level 0 from <see cref="AtlasSheet.Rg8"/> with
    /// GPU-generated mips on epoch change, or row-region patched on incremental shelf-append, sampled trilinear and
    /// clamped as GL's atlas texture is. Null id before a sheet exists or when the device refused the image.</summary>
    internal static ImageId VkAtlas(VkBackend vk, out SamplerId sampler)
    {
        if (_vk.Dev != vk) _vk = new RigVkState { Dev = vk };
        RigVkState s = _vk;
        int epoch = AtlasEpoch;
        AtlasSheet? a = System.Threading.Volatile.Read(ref _sheet);
        if (s.Sampler.IsNull) s.Sampler = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Clamp));
        sampler = s.Sampler;
        if (a == null) return s.Atlas;
        int patch = a.PatchSeq;
        if (s.Epoch == epoch && !s.Atlas.IsNull)
        {
            if (patch != s.PatchSeq)
            {
                if (a.DirtyBandSince(s.PatchSeq, out int y0, out int y1))
                {
                    int rowBytes = a.Side * 2;
                    int offset = y0 * rowBytes;
                    int length = (y1 - y0) * rowBytes;
                    vk.UploadRegion(s.Atlas, 0, 0, y0, a.Side, y1 - y0, a.Side, a.Rg8.AsSpan(offset, length));
                    vk.GenerateMips(s.Atlas);
                    _log?.Info($"TextRig: atlas patched on Vulkan (rows {y0}..{y1} of {a.Side}² RG8, patch {patch})");
                }
                s.PatchSeq = patch;
            }
            return s.Atlas;
        }
        vk.Destroy(s.Atlas);
        int levels = AtlasSheet.MipLevels;
        s.Atlas = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg8, a.Side, a.Side, 1, levels, 1, 1,
                                               ImageUse.Sampled | ImageUse.CopySrc | ImageUse.CopyDst, "vk ui atlas"));
        s.Epoch = epoch;
        if (s.Atlas.IsNull) return s.Atlas;
        s.PatchSeq = patch;
        vk.Upload(s.Atlas, 0, 0, a.Rg8);
        vk.GenerateMips(s.Atlas);
        _log?.Info($"TextRig: atlas uploaded to Vulkan ({a.Side}², {levels} levels RG8, GPU mips)");
        return s.Atlas;
    }

    /// <summary>The device went with the context, and the atlas copy with it.</summary>
    internal static void VkContextLost() => _vk = new RigVkState();
}
