using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The still model views' pictures (<c>NuiModelView.Still.cs</c>). A picture is the colour image of the doll's view it was drawn
/// in, taken from that view, and a still's texture is a name that points at one. The numbers are the still book's; all of this
/// runs where the GUI draws.</summary>
internal static partial class GuiPassVk
{
    /// <summary>Moves with each device state: pictures made under another value are gone.</summary>
    internal static int PictureGeneration => _s.Generation;

    /// <summary>What doll slot <paramref name="slot"/> drew becomes picture <paramref name="picture"/>.</summary>
    internal static void KeepPicture(int slot, uint picture)
    {
        GuiVkState s = _s;
        View v = s.Views[slot];
        if (v.Colour.IsNull) return;
        s.Pictures[picture] = v.Colour;
        v.Colour = default;
    }

    /// <summary>Picture <paramref name="picture"/> out of <paramref name="w"/> x <paramref name="h"/> RGBA pixels.</summary>
    internal static void PaintPicture(uint picture, uint[] px, int w, int h, ExtenderLog log)
    {
        if (AlloyDevice.Vulkan(log) is not VkBackend vk || _s.Dev != vk || px.Length != w * h) return;
        ImageId image = ViewColour(vk, w, h, "vk gui still stand-in");
        if (image.IsNull) return;
        if (vk.Upload(image, 0, 0, MemoryMarshal.AsBytes(px.AsSpan()))) _s.Pictures[picture] = image;
        else vk.Destroy(image);
    }

    /// <summary>Texture <paramref name="tex"/> shows picture <paramref name="picture"/>, or with 0 what it holds itself.</summary>
    internal static void ShowPicture(uint tex, uint picture)
    {
        if (picture == 0) _s.PictureOf.Remove(tex);
        else _s.PictureOf[tex] = picture;
    }

    /// <summary>Frees picture <paramref name="picture"/>.</summary>
    internal static void DropPicture(uint picture)
    {
        GuiVkState s = _s;
        if (!s.Pictures.Remove(picture, out ImageId image)) return;
        s.Dev?.Destroy(image);
    }

    /// <summary>Frees every picture, and every texture shows its own again.</summary>
    internal static void DropPictures()
    {
        GuiVkState s = _s;
        foreach (ImageId image in s.Pictures.Values) s.Dev?.Destroy(image);
        s.Pictures.Clear();
        s.PictureOf.Clear();
    }

    /// <summary>The image of the picture texture <paramref name="tex"/> shows; the null id when it shows none.</summary>
    private static ImageId StillImage(uint tex)
        => _s.PictureOf.Count != 0 && _s.PictureOf.TryGetValue(tex, out uint picture) && _s.Pictures.TryGetValue(picture, out ImageId image) ? image : default;

    /// <summary>A picture was last drawn into, and no pass of this flush hands it over. Every flush names every picture shown: a list
    /// that never runs leaves its pictures as they were, and one handed over already costs a lookup and no barrier.</summary>
    private static void HandOverPictures(CommandList cl) => cl.ReadImages(ShownPictures());

    /// <summary>The images of the pictures textures show, one shown twice named twice. Allocates only while it grows.</summary>
    private static ReadOnlySpan<ImageId> ShownPictures()
    {
        GuiVkState s = _s;
        s.HandOver.Clear();
        foreach (uint picture in s.PictureOf.Values)
            if (s.Pictures.TryGetValue(picture, out ImageId image)) s.HandOver.Add(image);
        return CollectionsMarshal.AsSpan(s.HandOver);
    }

    /// <summary>Oracle: hand-written names. A picture leaves its view, and a texture shows the picture it was last given.</summary>
    private static void CheckPictures(Checker check)
    {
        GuiVkState previous = _s;
        try
        {
            _s = new GuiVkState();
            check.Expect(RustHost.GuiMaxViews == CX.Services.Nui.NuiModelDoll.Dolls && _s.Views.Length == RustHost.GuiMaxViews, "the pass has a view for every doll's slot");
            _s.Views[9].Colour = new ImageId(5);
            KeepPicture(9, 3);
            check.Expect(_s.Views[9].Colour.IsNull && ViewImage(80).IsNull, "a picture is taken from the view it was drawn in, and no texture shows it yet");
            ShowPicture(80, 3);
            ShowPicture(81, 3);
            check.Expect(ViewImage(80).Value == 5 && ViewImage(81).Value == 5 && ViewImage(82).IsNull, "two stills can show one picture");
            check.Expect(ShownPictures() is [{ Value: 5 }, { Value: 5 }], "each flush hands over the pictures shown, those of the flush before too");
            _s.Views[9].Colour = new ImageId(6);
            KeepPicture(9, 4);
            ShowPicture(80, 4);
            check.Expect(ViewImage(80).Value == 6 && ViewImage(81).Value == 5, "the next picture of the same doll is another image");
            DropPicture(3);
            ShowPicture(80, 0);
            check.Expect(ViewImage(80).IsNull && ViewImage(81).IsNull && _s.Pictures.Count == 1, "a dropped picture and a name that shows none leave the texture its own");
            DropPictures();
            check.Expect(_s.Pictures.Count == 0 && ShownPictures().IsEmpty, "all of them can go at once");
        }
        finally { _s = previous; }
    }
}
