using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The highlight glow through the world pass's highlight glow kind (<see cref="AlloyRenderer.VkGlowFixture"/>): three
/// quads in one instanced batch at a display rect offset inside the screen, under half an occluder mask. The warm quad in
/// front of the scene must add its colour times the flat texture, halved by the mask, over the grey; so must the cool
/// one; the quad behind the scene must add nothing, and no pixel outside the two quads -- the display's offset among
/// them -- may change, nor any alpha. Every pixel matched the C# glow recording (its side list and its own pipeline)
/// bit for bit before the glow stopped recording through it.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>A quad's pixels in the fixture screen (inclusive) and the colour it must leave there, in 8-bit lanes.</summary>
    private readonly record struct GlowPassQuad(int X0, int Y0, int X1, int Y1, string What, int R, int G, int B)
    {
        public bool Holds(int x, int y) => x >= X0 && x <= X1 && y >= Y0 && y <= Y1;
    }

    private static readonly GlowPassQuad[] GlowPassQuads =
    [
        // grey 0x40 plus (1, .5, .25) x (1, .75, .5) x the mask's half
        new(8, 13, 11, 18, "the warm quad", 0xc0, 0x70, 0x50),
        // grey 0x40 plus (.25, .5, 1) x (1, .75, .5) x the mask's half
        new(17, 22, 21, 26, "the cool quad", 0x60, 0x70, 0x80),
    ];

    private static void GlowPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a warm and a cool quad in front of the scene, one behind it, and an occluder mask at half
        // When Alloy draws the highlight glow over a grey screen at an offset display rect
        // Then the two in front add their colour, halved, and nothing else on the screen changes
        uint[]? px = AlloyRenderer.VkGlowFixture(vk, log, out string why);
        check.Expect(px != null, $"glow golden: the fixture recorded through the world pass ({why})");
        if (px == null) return;
        const int side = AlloyRenderer.GlowFixtureSide;
        const uint grey = 0xff40_4040u; // not-an-offset: an RGBA8 pixel word
        int off = 0, stray = 0;
        for (int y = 0; y < side; y++)
            for (int x = 0; x < side; x++)
            {
                int i = y * side + x;
                uint w = px[i];
                GlowPassQuad? q = null;
                foreach (GlowPassQuad k in GlowPassQuads)
                    if (k.Holds(x, y)) q = k;
                if (q is not { } c)
                {
                    if (w != grey) stray++;
                    continue;
                }
                int r = (int)(w & 0xff), g = (int)((w >> 8) & 0xff), b = (int)((w >> 16) & 0xff);
                if (Math.Abs(r - c.R) > 2 || Math.Abs(g - c.G) > 2 || Math.Abs(b - c.B) > 2 || w >> 24 != 0xff)
                {
                    if (off++ == 0) log.Always($"glow golden: {c.What} at ({x}, {y}) holds {w:x8}");
                }
            }
        check.Expect(off == 0, $"glow golden: {off} pixels of the two quads in front are not their colour over the grey, halved");
        check.Expect(stray == 0, $"glow golden: {stray} pixels outside the two quads in front changed");
    }
}
