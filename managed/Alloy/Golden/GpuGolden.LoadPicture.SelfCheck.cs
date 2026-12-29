using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class GpuGolden
{
    /// <summary>The loading picture the cover shows once the game's own screen is gone, from a fixed capture of such a screen: its art
    /// (red, x 0..96), its bar (green, 32..64), a label over both (blue, 48..80), a title in the upper half alone (yellow, 0..16) and,
    /// in the scene after them, the cursor (white, 96..112). Oracle: the window's colours by hand, its upper and its lower half. The
    /// game's screen shows all five; the picture put in its place has the art where the bar was, the label whole, the title still on
    /// top and no cursor.</summary>
    private static void LoadPictureSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        VkTextures.DeviceForCheck(vk);
        uint red = GuiTwinTexture(vk, [255, 0, 0, 255], 1, "load picture red"), green = GuiTwinTexture(vk, [0, 255, 0, 255], 1, "load picture green"),
             blue = GuiTwinTexture(vk, [0, 0, 255, 255], 1, "load picture blue"), white = GuiTwinTexture(vk, [255, 255, 255, 255], 1, "load picture white"),
             yellow = GuiTwinTexture(vk, [255, 255, 0, 255], 1, "load picture yellow");
        (int W, int H) keepScreen = vk.FrameSize;
        BufferId rb = vk.CreateBuffer(new BufferDesc(GuiFlushW * GuiFlushH * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden load picture read"));
        try
        {
            GuiCapture.Reset();
            Span<GuiFlushVert> v = stackalloc GuiFlushVert[6];
            GuiCapture.BeginRawLayer(0, 0, GuiFlushW, GuiFlushH, 0, 0, GuiFlushW, GuiFlushH);
            GuiCapture.Layers[GuiCapture.LayerN - 1].LoadScreen = true;
            GuiFlushRaw(v, 0, 96, (int)red, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            int bar = GuiCapture.DrawN;
            GuiFlushRaw(v, 32, 64, (int)green, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            GuiCapture.BarDrawn(bar);
            GuiFlushRaw(v, 48, 80, (int)blue, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            // a scissor counts its rows from the bottom
            GuiCapture.BeginRawLayer(0, 0, GuiFlushW, GuiFlushH, 0, GuiFlushH / 2, GuiFlushW, GuiFlushH / 2);
            GuiCapture.Layers[GuiCapture.LayerN - 1].LoadScreen = true;
            GuiFlushRaw(v, 0, 16, (int)yellow, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            GuiCapture.BeginRawLayer(0, 0, GuiFlushW, GuiFlushH, 0, 0, GuiFlushW, GuiFlushH);
            GuiCapture.Layers[GuiCapture.LayerN - 1].Cursor = true;
            GuiFlushRaw(v, 96, 112, (int)white, AlloyRenderer.GlOne, AlloyRenderer.GlZero);

            bool sized = vk.Resize(GuiFlushW, GuiFlushH);
            check.Expect(sized && vk.FlipHeight(vk.Screen()) == GuiFlushH, "the load picture golden has a screen that holds its rows as the window does");
            bool flushed = sized && GuiPassVk.FlushOn(vk, 0, 0, 0, GuiCapture.LayerN, false, log, vk.Screen(), clearBlack: true);
            byte[]? game = flushed ? PostRead(vk, log, vk.Screen(), GuiFlushW, GuiFlushH, 4, rb) : null;
            bool kept = game != null && GuiPassVk.LoadPictureForCheck(vk, 0, GuiCapture.LayerN, log);
            byte[]? cover = kept ? PostRead(vk, log, vk.Screen(), GuiFlushW, GuiFlushH, 4, rb) : null;
            check.Expect(cover != null, $"the load picture golden drew its screen ({flushed}) and put its picture there ({kept})");
            if (game == null || cover == null) return;
            const string Below = "green 32..48, blue 48..80, red 80..96, white 96..112, black 112..128";
            string top = LoadPictureBands(vk, game, upper: true), foot = LoadPictureBands(vk, game, upper: false);
            check.Expect(top == "yellow 0..16, red 16..32, " + Below && foot == "red 0..32, " + Below, $"the game's load screen is whole: {top} over {foot}");
            const string Kept = "blue 48..80, red 80..96, black 96..128";
            (top, foot) = (LoadPictureBands(vk, cover, upper: true), LoadPictureBands(vk, cover, upper: false));
            check.Expect(top == "yellow 0..16, red 16..48, " + Kept && foot == "red 0..48, " + Kept,
                $"the picture in its place is the art, the label and the title, the same way up: {top} over {foot}");
        }
        finally
        {
            GuiCapture.Reset();
            if (keepScreen.W > 0) vk.Resize(keepScreen.W, keepScreen.H);
            vk.Destroy(rb);
            GuiPassVk.ContextLost();
            VkTextures.DeviceForCheck(null);
        }
    }

    /// <summary>The bands of one colour from left to right in one half of the window, whose rows come top first; "mixed" where a column
    /// of that half is not of one colour.</summary>
    private static string LoadPictureBands(VkBackend vk, byte[] window, bool upper)
    {
        // a texel read as one number: alpha, then blue, green, red for RGBA, or red, green, blue for BGRA
        bool bgra = vk.ScreenFormat == Format.Bgra8;
        ReadOnlySpan<uint> half = MemoryMarshal.Cast<byte, uint>(window).Slice(upper ? 0 : GuiFlushW * GuiFlushH / 2, GuiFlushW * GuiFlushH / 2);
        var bands = new List<string>();
        for (int x = 1, from = 0; x <= GuiFlushW; x++)
        {
            string now = Column(half, from);
            if (x < GuiFlushW && Column(half, x) == now) continue;
            bands.Add($"{now} {from}..{x}");
            from = x;
        }
        return string.Join(", ", bands);

        string Column(ReadOnlySpan<uint> px, int x)
        {
            for (int y = 1; y < GuiFlushH / 2; y++) if (px.Slice(y * GuiFlushW, GuiFlushW)[x] != px[x]) return "mixed";
            return (px[x] & 0xFFFFFF) switch
            {
                0x000000 => "black", 0xFFFFFF => "white", 0x00FF00 => "green",
                0x0000FF => bgra ? "blue" : "red", 0xFF0000 => bgra ? "red" : "blue",
                0x00FFFF => bgra ? "cyan" : "yellow", 0xFFFF00 => bgra ? "yellow" : "cyan",
                uint other => $"{other:x6}",
            };
        }
    }
}
