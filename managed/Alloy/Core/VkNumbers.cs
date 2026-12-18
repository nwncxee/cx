namespace CX.Alloy;

/// <summary>The few Vulkan enum and flag values Alloy names outside the backend, as the specification numbers and
/// names them, so a caller hands the backend a plain number rather than a binding's type.</summary>
internal static class VkNumbers
{
    /// <summary>A format whose colour attachment can blend.</summary>
    internal const uint VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT = 0x100; // not-an-offset: a Vulkan spec flag bit

    /// <summary>A format an image can be the source of a blit in.</summary>
    internal const uint VK_FORMAT_FEATURE_BLIT_SRC_BIT = 0x400; // not-an-offset: a Vulkan spec flag bit

    /// <summary>A format a sampled image can be read in through a linear filter.</summary>
    internal const uint VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT = 0x1000; // not-an-offset: a Vulkan spec flag bit

    /// <summary>An image whose contents are undefined.</summary>
    internal const int VK_IMAGE_LAYOUT_UNDEFINED = 0;

    /// <summary>An image laid out for shaders to read.</summary>
    internal const int VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL = 5;
}
