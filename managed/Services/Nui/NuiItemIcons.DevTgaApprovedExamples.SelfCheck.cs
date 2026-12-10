using CX.Framework;

namespace CX.Services.Nui;

/// <summary>A part icon shipped as a DDS with a 1x1 TGA stub of its name composites from the DDS (approved example E4).
/// Oracle: a hand-built BioWare DDS, 4x4 with one DXT5 block of opaque pure red, and the restype ids 0x7f1 DDS, 3 TGA.</summary>
internal static unsafe partial class NuiItemIcons
{
    internal static void SelfCheckDevTga(ExtenderLog log)
    {
        var check = new Checker(log, "NuiItemIcons.DevTgaApprovedExamples.SelfCheck");
        byte[] dds =
        [
            4, 0, 0, 0, 4, 0, 0, 0, 4, 0, 0, 0, 16, 0, 0, 0, 0, 0, 128, 63,
            255, 255, 0, 0, 0, 0, 0, 0, 0, 248, 0, 248, 0, 0, 0, 0,
        ];
        // Given a part icon shipped as a DDS with a 1x1 TGA stub of the same name
        bool fromDds = LayerFromDds(0x7f1) && !LayerFromDds(3);   // not-an-offset: the DDS restype id
        // When an @look: or @item: NUI icon composites its layers
        uint[]? px = DdsLayer(dds, out int w, out int h);
        // Then it draws the DDS's pixels, not the stub
        check.Expect(fromDds, "a layer whose name the race gives to a DDS is read from the DDS, and one it gives to a TGA is not");
        check.Expect(px != null && w == 4 && h == 4, $"the DDS layer decodes at its own size ({w}x{h})");
        bool red = px != null && px.Length == 16;
        for (int i = 0; red && i < 16; i++) red = px![i] == 0xFF0000FFu;   // not-an-offset: opaque red, R in the low byte
        check.Expect(red, "every texel of the DDS layer is the block's opaque red");
        // A DDS layer wider than MaxLayerSide is refused before its decode buffers are made: 8192x4 DXT5, 2048 blocks.
        const int WideW = 8192, WideH = 4, WideLevel = WideW / 4 * 16;   // not-an-offset: one row of 16-byte blocks
        byte[] wide = new byte[20 + WideLevel];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(wide, WideW);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(wide.AsSpan(4), WideH);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(wide.AsSpan(8), 4);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(wide.AsSpan(12), WideLevel);
        System.Buffers.Binary.BinaryPrimitives.WriteSingleLittleEndian(wide.AsSpan(16), 1f);
        bool wideParses = CX.Alloy.DdsReader.Parse(wide, out _, out string? wideWhy);
        check.Expect(wideParses && DdsLayer(wide, out _, out _) == null && !LayerFits(WideW, WideH) && LayerFits(256, 512),
            $"a {WideW}x{WideH} DDS layer is refused, a 256x512 one is not (parses: {wideParses} {wideWhy})");
        log.Info(check.Ok ? "NuiItemIcons.DevTgaApprovedExamples.SelfCheck: passed" : "NuiItemIcons.DevTgaApprovedExamples.SelfCheck: FAILED");
    }
}
