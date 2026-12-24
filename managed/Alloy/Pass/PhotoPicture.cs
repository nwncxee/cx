using CX.Framework;

namespace CX.Alloy;

/// <summary>Photo mode's picture as the passes read it (<c>cx_core::camera::film::PicState</c>): the timeline may move it
/// each frame. Outside photo mode it is the game's own. Allocates nothing.</summary>
internal static unsafe class PhotoPicture
{
    /// <summary>The values' places (Rust's <c>PIC_*</c>).</summary>
    internal const int Focus = 0, Range = 1, Blur = 2, LookSlot = 3, Bars = 4, Fade = 5, Slots = 6;

    /// <summary>This frame's values into <paramref name="v6"/>; false outside photo mode.</summary>
    internal static bool Read(float* v6) => RustHost.cxrs_photo_picture(v6) != 0;

    /// <summary>The picture has a focus and a blur of its own.</summary>
    internal static bool Blurs
    {
        get
        {
            float* v = stackalloc float[Slots];
            return RustHost.cxrs_photo_picture(v) == 2;
        }
    }

    /// <summary>How much of the LUT in play is mixed in, 1 outside photo mode.</summary>
    internal static float Look
    {
        get
        {
            float* v = stackalloc float[Slots];
            return Read(v) ? v[LookSlot] : 1f;
        }
    }
}
