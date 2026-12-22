using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The movie frame on Vulkan: the decode's rows uploaded into a Vulkan image and drawn letterboxed over a
/// black screen, which Vulkan's present then shows. No GL and no hand-back blit.</summary>
public sealed unsafe partial class MovieService
{
    /// <summary>The plate's image at the frame's size and its command list, on one device.</summary>
    private sealed class MovieVkState
    {
        public VkBackend? Dev;
        public ImageId Img;
        public int W, H;
        public CommandList? Cmds;
        public bool Announced;
    }

    private static MovieVkState _vk = new();

    /// <summary><see cref="Draw"/> on Vulkan. False = the engine's own quad draws this frame.</summary>
    private static bool DrawVk(int frameW, int frameH, int w, int h)
    {
        if (AlloyDevice.Vulkan(_log!) is not VkBackend vk || !vk.OnOwnThread)
            return NotYet(ref _s.SaidNoContext, "the Vulkan device is not up on the game thread");
        if (!vk.HasScreen) return NotYet(ref _s.SaidNoScreen, "Vulkan's screen is not sized yet");
        MovieVkState s = _vk;
        if (s.Dev != vk) _vk = s = new MovieVkState { Dev = vk };
        ReadOnlySpan<byte> rgba = MovieFrame.RgbaVk(frameW, frameH);
        if (rgba.IsEmpty) return false;
        if (s.Img.IsNull || s.W != frameW || s.H != frameH)
        {
            vk.Destroy(s.Img);
            s.Img = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, frameW, frameH, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.CopyDst, "vk movie frame"));
            s.W = frameW; s.H = frameH;
            if (s.Img.IsNull) return Stand($"the {frameW}x{frameH} Vulkan movie image was refused");
        }
        if (!vk.Upload(s.Img, 0, 0, rgba)) return Stand("the movie frame's upload was refused (logged above)");
        MoviePlate p = MoviePlate.Fit(frameW, frameH, w, h);
        int pw = (int)MathF.Round(p.Sx * w), ph = (int)MathF.Round(p.Sy * h);
        CommandList cl = s.Cmds ??= new CommandList("vulkan movie", 1 << 12, _log!);
        cl.Reset();
        if (!PostStack.MovieVk(vk, cl, s.Img, new Rect((w - pw) / 2, (h - ph) / 2, pw, ph), _log!))
            return Stand("the Vulkan movie program was refused (logged above)");
        if (!vk.Submit(cl)) return Stand("the movie submit was refused (logged above)");
        if (!s.Announced)
        {
            s.Announced = true;
            _log?.Info($"Movies: first frame drawn by Vulkan -- {frameW}x{frameH} from the decode, letterboxed at {pw}x{ph} "
                     + $"into the {w}x{h} screen Vulkan presents; the engine's ShowFrame quad is swallowed from here on");
        }
        return true;
    }
}
