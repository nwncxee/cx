using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;

namespace CX.Alloy;

/// <summary>The game's loading picture, kept for the cover (<c>LightmapBake.Hold</c>). The game takes its loading screen away as soon
/// as the player is in the area, and tells the server so, whatever CX still waits for; from then on the cover shows this. It is the
/// loading screen's own scene drawn once more, off screen, without what lies over it and without the game's bar, which would stand
/// still in it. When it is kept is <c>cx_core::ui::load_picture</c>'s.</summary>
internal static unsafe partial class GuiPassVk
{
    private sealed class LoadPictureState
    {
        public RustLoadPicture Rust;
        public ImageId Image;
        public int W, H;
        public Format Fmt;
        /// <summary>The image holds a picture: it was drawn, and that was submitted.</summary>
        public bool Whole;
    }

    /// <summary>One frame, once its screen is recorded: the loading picture kept anew, or let go.</summary>
    private static void LoadPictureStep(VkBackend vk, CommandList cl, int front, int to, ExtenderLog log)
    {
        LoadPictureState p = _s.LoadPicture;
        byte what = RustHost.LoadPictureFrame(ref p.Rust, LoadScreen.Bar(), LoadScreen.Waiting, LightmapBake.HoldHooked,
                                              LightmapBake.Held || LoadProgress.WaitOwed);
        if (what == RustHost.LoadPictureKeep && vk.DescOf(vk.Screen(), out ImageDesc sd)) KeepLoadPicture(vk, cl, front, to, in sd, log);
        else if (what == RustHost.LoadPictureDrop)
        {
            vk.Destroy(p.Image);
            (p.Image, p.Whole) = (default, false);
        }
    }

    /// <summary>The load screen's layers of this flush, drawn over black into an image like <paramref name="like"/>. The picture of
    /// the frame before is gone either way.</summary>
    private static bool KeepLoadPicture(VkBackend vk, CommandList cl, int front, int to, in ImageDesc like, ExtenderLog log)
    {
        GuiVkState s = _s;
        LoadPictureState p = s.LoadPicture;
        p.Whole = false;
        if (p.Image.IsNull || p.W != like.W || p.H != like.H || p.Fmt != like.Fmt)
        {
            vk.Destroy(p.Image);
            p.Image = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, like.Fmt, like.W, like.H, 1, 1, 1, 1,
                                                   ImageUse.ColorTarget | ImageUse.CopySrc, "vk gui load picture"));
            (p.W, p.H, p.Fmt) = (like.W, like.H, like.Fmt);
        }
        if (p.Image.IsNull || !BeginFrame(vk, p.Image)) return false;
        float* black = stackalloc float[4] { 0f, 0f, 0f, 1f };
        RustAlloyGuiOut o;
        RustHost.cxrs_alloy_gui_clear(vk.Handle, black, &o);
        if (!Took(cl, in o, log)) return false;
        RustAlloyGuiLayer* parts = stackalloc RustAlloyGuiLayer[2];
        for (int li = front; li < to; li++)
        {
            ref GuiCapture.Layer l = ref GuiCapture.Layers[li];
            if (!l.LoadScreen) continue;
            // what the scene draws before its bar, then what it draws after it
            int end = l.First + l.Count, bar = l.BarCount > 0 ? l.BarFirst : end, past = bar + l.BarCount;
            parts[0] = s.Layers[li] with { Count = bar - l.First };
            parts[1] = s.Layers[li] with { First = past, Count = end - past, Clear = 0 };
            o = RecordList(vk, parts, 2, 0, 2);
            if (!Took(cl, in o, log)) return false;
        }
        return p.Whole = true;
    }

    /// <summary>The kept picture over the whole screen, at the present. False where there is none of the screen's size: the cover has
    /// its own backdrop then.</summary>
    internal static bool ShowLoadPicture(ExtenderLog? log)
        => _s.LoadPicture.Whole && log != null && TakeNow(log, out VkBackend? vk, out CommandList? cl) && ShowLoadPicture(vk!, cl!);

    private static bool ShowLoadPicture(VkBackend vk, CommandList cl)
    {
        LoadPictureState p = _s.LoadPicture;
        ImageId screen = vk.Screen();
        if (!p.Whole || !vk.DescOf(screen, out ImageDesc sd) || sd.W != p.W || sd.H != p.H || sd.Fmt != p.Fmt) return false;
        var all = new Rect(0, 0, p.W, p.H);
        cl.BlitImage(new BlitImageCmd(p.Image, all, screen, all, Filter.Nearest));
        return vk.Submit(cl);
    }

    /// <summary>Headless: the load screen the last flush drew, kept, then put on the screen in its place.</summary>
    internal static bool LoadPictureForCheck(VkBackend vk, int front, int to, ExtenderLog log)
    {
        CommandList cl = _s.Now ??= new CommandList("vulkan ui now", 1 << 14, log);
        cl.Reset();
        return vk.DescOf(vk.Screen(), out ImageDesc sd) && KeepLoadPicture(vk, cl, front, to, in sd, log) && ShowLoadPicture(vk, cl);
    }
}
