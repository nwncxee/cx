using System;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static unsafe partial class GpuGolden
{
    /// <summary>Captured <c>stbtt_packedchar</c> boxes from <c>fnt_default_hr 16</c> (4096x32, baseline 13):
    /// each glyph carries the exact width, height, and vertical bearing that triggers uneven baseline rounding
    /// under <c>VK_FILTER_NEAREST</c> when a line lands near an integer pixel boundary (#524).</summary>
    private static readonly (char Ch, TextFontLoad.Packed Box)[] BaselineGlyphs =
    [
        ('A', new(1224, 3, 1234, 13, -1f, -10f, 10f, 9f, 0f)),
        ('H', new(1196, 3, 1207, 13,  0f, -10f, 11f, 11f, 0f)),
        ('M', new(1164, 3, 1177, 13,  0f, -10f, 13f, 13f, 0f)),
        ('V', new(1263, 3, 1273, 13, -1f, -10f, 10f, 9f, 0f)),
        ('W', new(1146, 3, 1161, 13, -1f, -10f, 15f, 14f, 0f)),
        ('f', new(1599, 3, 1605, 13,  0f, -10f,  6f,  6f, 0f)),
        ('h', new(1463, 3, 1471, 13,  0f, -10f,  8f,  8f, 0f)),
        ('i', new(1657, 3, 1661, 13,  0f, -10f,  4f,  4f, 0f)),
        ('l', new(1664, 3, 1668, 13,  0f, -10f,  4f,  4f, 0f)),
        ('a', new(1798, 3, 1805, 11,  0f,  -7f,  8f,  7f, 1f)),
        ('c', new(1808, 3, 1815, 11,  0f,  -7f,  8f,  7f, 1f)),
        ('e', new(1818, 3, 1825, 11,  0f,  -7f,  8f,  7f, 1f)),
        ('o', new(1765, 3, 1773, 11,  0f,  -7f,  8f,  8f, 1f)),
        ('s', new(1828, 3, 1834, 11,  0f,  -7f,  7f,  6f, 1f)),
        ('u', new(1776, 3, 1784, 11,  0f,  -7f,  8f,  8f, 1f)),
        ('m', new(1837, 3, 1849, 10,  0f,  -7f, 12f, 12f, 0f)),
        ('n', new(1867, 3, 1876, 10,  0f,  -7f,  9f,  9f, 0f)),
        ('r', new(1932, 3, 1938, 10,  0f,  -7f,  6f,  6f, 0f)),
        ('v', new(1879, 3, 1888, 10, -1f,  -7f,  9f,  8f, 0f)),
        ('w', new(1852, 3, 1864, 10, -1f,  -7f, 12f, 11f, 0f)),
        ('p', new(1485, 3, 1493, 13,  0f,  -7f,  8f,  8f, 3f)),
        ('t', new(1625, 3, 1630, 13,  0f,  -9f,  5f,  5f, 1f)),
        ('y', new( 740, 3,  749, 14, -1f,  -7f,  9f,  8f, 4f)),
    ];

    /// <summary>#524: every glyph on one line of a TTF <see cref="TextDoc"/> must land on the exact same
    /// pixel baseline under <c>VK_FILTER_NEAREST</c>, regardless of the text object's fractional Y position.</summary>
    private static void TextBaselineSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        const int AtlasW = 4096, AtlasH = 32, Baseline = 13, Px = 16;
        const int TargetW = 512, TargetH = 160;
        const float GridUnit = 0.01f;

        float savedGrid = TextObjects.GuiToPixel;
        TextObjects.SetGuiToPixel(GridUnit);
        VkTextures.DeviceForCheck(vk);

        var pixels = new byte[AtlasW * AtlasH * 4];
        var font = new TextFont
        {
            Name = "ttf fnt_default_hr 16",
            Ttf = true,
            NumChars = TextFontLoad.TtfGlyphs,
            FontHeight = Px * GridUnit,
            Epoch = 1,
        };
        var lineChars = new StringBuilder();
        foreach (var (ch, p) in BaselineGlyphs)
        {
            int idx = ch;
            TextFontLoad.GlyphCoords(p, AtlasW, AtlasH, Baseline, Px,
                out font.UlU[idx], out font.UlV[idx], out font.UlZ[idx],
                out font.LrU[idx], out font.LrV[idx], out font.LrZ[idx]);
            TextFontLoad.GlyphTrim(p, AtlasH, font.UlV[idx], font.LrV[idx], out float topTex, out float botTex);
            float unit = font.FontHeight / Px;
            font.TopTrim[idx] = topTex * unit;
            font.BotTrim[idx] = botTex * unit;
            font.UlV[idx] += topTex / AtlasH;
            font.LrV[idx] -= botTex / AtlasH;

            // Paint a 1-texel-high horizontal white marker one texel ABOVE the glyph's baseline (Y0 - YOff - 1).
            int markerRow = p.Y0 - (int)p.YOff - 1;
            for (int x = p.X0; x < p.X1; x++)
            {
                int off = (markerRow * AtlasW + x) * 4;
                pixels[off] = 255; pixels[off + 1] = 255; pixels[off + 2] = 255; pixels[off + 3] = 255;
            }
            lineChars.Append(ch);
            lineChars.Append(' ');
        }
        font.LrZ[' '] = 6f / AtlasW;
        TextFontLoad.Metrics(font, AtlasW, Baseline, 1f);

        uint atlasName = VkTextures.NewName();
        ImageId atlasImg = VkTextures.Create(vk, atlasName, Format.Rgba8, AtlasW, AtlasH, 1, false,
            new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp), "golden text baseline atlas");
        vk.Upload(atlasImg, 0, 0, pixels);
        font.Atlas = atlasName;

        var doc = new TextDoc { Font = font, MaxWidth = 5f, MaxHeight = 1.5f, Wrap = false };
        TextObjects.AddLine(doc, Encoding.Latin1.GetBytes(lineChars.ToString()));
        TextObjects.Relayout(doc);
        TextQuads.Build(doc);

        var glyphCenterX = new int[BaselineGlyphs.Length];
        float pen = 0f;
        for (int i = 0; i < BaselineGlyphs.Length; i++)
        {
            byte c = (byte)BaselineGlyphs[i].Ch;
            float xL = pen + font.UlZ[c] * font.TextureWidth;
            float xR = (font.LrU[c] - font.UlU[c]) * font.TextureWidth + xL;
            glyphCenterX[i] = (int)MathF.Round((0.20f + (xL + xR) * 0.5f) / GridUnit);
            pen = TextObjects.AlignToPixel(pen + font.LrZ[c] * font.TextureWidth);
            pen = TextObjects.AlignToPixel(pen + font.LrZ[' '] * font.TextureWidth);
        }

        ImageId target = PostImage(vk, Format.Rgba8, TargetW, TargetH, ImageUse.ColorTarget | ImageUse.CopySrc, "golden text baseline");
        BufferId rb = vk.CreateBuffer(new BufferDesc(TargetW * TargetH * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden text baseline read"));

        Matrix4x4 proj = AlloyCamera.Ortho(0f, TargetW * GridUnit, 0f, TargetH * GridUnit, 81.9f, 757.8f);
        Matrix4x4 view = AlloyCamera.ViewOf(new Vector3(0f, 0f, 742.40f), Quaternion.Identity, 1f, 1f);
        Matrix4x4 viewProj = view * proj;

        // Sweep fractional Y positions including 1.1990 (which hit the exact nearest-filter boundary before #524)
        // and fractional X positions so neither axis can wobble or drop columns.
        (float X, float Y)[] positions =
        [
            (0.2000f, 1.2000f),
            (0.2000f, 1.1990f),
            (0.2000f, 1.1985f),
            (0.2000f, 1.1995f),
            (0.2000f, 1.1950f),
            (0.2000f, 1.1949f),
            (0.2000f, 1.1900f),
            (0.2050f, 1.1990f),
            (0.2025f, 1.2000f),
        ];
        foreach (var (posX, posY) in positions)
        {
            GuiCapture.Reset();
            GuiCapture.BeginDbLayer(0, 0, TargetW, TargetH, 0.021f, 0.1f, clear: true, overlay: false);
            Matrix4x4 mvp = Matrix4x4.CreateTranslation(posX, posY, -2.95f) * viewProj;
            TextQuads.Issue(doc, in mvp, atlasName, 1f, depthTest: true, depthWrite: true);
            GuiCapture.EndDbLayer();

            bool flushed = GuiPassVk.FlushOn(vk, 0, GuiCapture.LayerN, GuiCapture.LayerN, GuiCapture.LayerN, false, log, target, clearBlack: true);
            byte[]? got = flushed ? PostRead(vk, log, target, TargetW, TargetH, 4, rb) : null;
            if (got == null) { check.Expect(false, $"text baseline flush at ({posX:F4}, {posY:F4}) failed"); continue; }

            int refRow = -1;
            var shifted = new StringBuilder();
            for (int i = 0; i < BaselineGlyphs.Length; i++)
            {
                int cx = glyphCenterX[i] + (int)MathF.Floor((posX - 0.20f) / GridUnit + 0.5f);
                int hitRow = -1;
                for (int y = 0; y < TargetH; y++)
                {
                    int off = (y * TargetW + cx) * 4;
                    if (got[off] > 128) { hitRow = y; break; }
                }
                if (i == 0) refRow = hitRow;
                if (hitRow != refRow)
                    shifted.Append($"{BaselineGlyphs[i].Ch}:{hitRow - refRow:+#;-#;0} ");
            }
            check.Expect(refRow >= 0 && shifted.Length == 0,
                $"#524 text baseline uneven at ({posX:F4}, {posY:F4}) (refRow={refRow}): {shifted}");
        }
        log.Info($"GpuGolden: text baseline, {positions.Length} positions across {BaselineGlyphs.Length} glyphs");

        GuiCapture.Reset();
        vk.Destroy(rb);
        vk.Destroy(target);
        GuiPassVk.ContextLost();
        VkTextures.DeviceForCheck(null);
        TextObjects.SetGuiToPixel(savedGrid);
    }
}
