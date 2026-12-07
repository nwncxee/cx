using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Panels;

/// <summary>
/// Reads one policy value, a JSON card or array of cards (<c>docs/ui-policy-contract.md</c>), into <see cref="PanelDecl"/>s.
/// Parsing and validation run in Rust (<c>cx_core::panels_core</c>); this shim decodes the binary wire result into managed models.
/// Cold: it allocates.
/// </summary>
internal static class PanelParser
{
    /// <summary>The cards in <paramref name="json"/> (none for an empty array, which declares that the key has no card), or false with the reason the declaration was refused.</summary>
    public static bool TryParse(string json, out PanelDecl[] cards, out string error, PanelStyle? style = null)
    {
        byte[]? styleWire = style != null ? EncodeStyle(style) : null;
        if (!RustHost.PanelParseCards(json, styleWire, out byte[] wire, out error))
        {
            cards = [];
            return false;
        }
        int pos = 0;
        cards = DecodeCards(wire, ref pos);
        return true;
    }

    /// <summary>The style in <paramref name="json"/> (one object of the card style fields) laid over the defaults, or false with the reason it was refused.</summary>
    public static bool TryParseStyle(string json, out PanelStyle style, out string error)
    {
        if (!RustHost.PanelParseStyle(json, out byte[] wire, out error))
        {
            style = new PanelStyle();
            return false;
        }
        int pos = 0;
        style = DecodeStyle(wire, ref pos);
        return true;
    }

    private static byte[] EncodeStyle(PanelStyle st)
    {
        var buf = new List<byte>(384);
        void PutU8(byte v) => buf.Add(v);
        void PutU16(ushort v) { buf.Add((byte)v); buf.Add((byte)(v >> 8)); }
        void PutU32(uint v) { buf.Add((byte)v); buf.Add((byte)(v >> 8)); buf.Add((byte)(v >> 16)); buf.Add((byte)(v >> 24)); }
        void PutF32(float v) => PutU32(BitConverter.SingleToUInt32Bits(v));
        void PutPaint(Paint p)
        {
            if (p.IsRole) { PutU32(p.Alpha); PutU16((ushort)((int)p.Role + 1)); }
            else { PutU32((uint)p); PutU16(0); }
        }
        void PutStr(string s)
        {
            byte[] b = Encoding.UTF8.GetBytes(s);
            PutU32((uint)b.Length);
            buf.AddRange(b);
        }

        PutU32((uint)st.Sizes.Length);
        foreach (float s in st.Sizes) PutF32(s);

        PutF32(st.Width); PutF32(st.MinWidth); PutF32(st.MaxWidth);
        PutF32(st.Pad); PutF32(st.Gap); PutF32(st.TextGap); PutF32(st.StatusGap);
        PutF32(st.IconGap); PutF32(st.FrameInset); PutF32(st.DividerMargin); PutF32(st.DividerThick);
        PutF32(st.SectionPad); PutF32(st.FooterPad); PutF32(st.FooterSplit); PutF32(st.StatusPx);
        PutF32(st.IconsPx); PutF32(st.ImageSize); PutF32(st.Leading); PutF32(st.Slant);
        PutF32(st.TabX); PutF32(st.TabPad); PutF32(st.TabExtra); PutF32(st.TabDrop);
        PutF32(st.BorderW); PutF32(st.FrameW); PutF32(st.Border2W); PutF32(st.Border2Inset);
        PutF32(st.ShadowDx); PutF32(st.ShadowDy); PutF32(st.GlowSpread); PutF32(st.GlowAlpha);
        PutF32(st.CornerLen); PutF32(st.CornerW); PutF32(st.PulseMin); PutF32(st.PulsePeriodMs);
        PutF32(st.GlowFalloff); PutF32(st.GlowStep); PutF32(st.DiagMix); PutF32(st.Offset); PutF32(st.CardGap);
        PutF32(st.Dx); PutF32(st.Dy); PutF32(st.Delay); PutF32(st.FadeIn); PutF32(st.FadeOut);

        PutPaint(st.Text); PutPaint(st.BgFrom); PutPaint(st.Border); PutPaint(st.FrameLine);
        PutPaint(st.TabBg); PutPaint(st.Divider); PutPaint(st.FooterBand); PutPaint(st.FrameFill);
        PutPaint(st.TabText); PutPaint(st.Shadow); PutPaint(st.Border2); PutPaint(st.Glow);
        PutPaint(st.Corners); PutPaint(st.DimColor);

        if (st.BgTo is { } far) { PutU8(1); PutPaint(far); }
        else PutU8(0);

        PutU8(st.DimAlpha);
        PutU8((byte)st.Dir);
        PutU8((byte)st.Look);
        PutU8((byte)st.PulseWave);
        PutU8((byte)st.Side);
        PutU8((byte)st.Align);
        PutU8(st.Flip ? (byte)1 : (byte)0);
        PutStr(st.Sides);
        return buf.ToArray();
    }

    private static PanelStyle DecodeStyle(ReadOnlySpan<byte> b, ref int p)
    {
        var st = new PanelStyle();
        int nSizes = (int)PanelMarkup.ReadU32(b, ref p);
        var sizes = new float[nSizes];
        for (int i = 0; i < nSizes; i++) sizes[i] = PanelMarkup.ReadF32(b, ref p);
        st.Sizes = sizes;

        st.Width = PanelMarkup.ReadF32(b, ref p);
        st.MinWidth = PanelMarkup.ReadF32(b, ref p);
        st.MaxWidth = PanelMarkup.ReadF32(b, ref p);
        st.Pad = PanelMarkup.ReadF32(b, ref p);
        st.Gap = PanelMarkup.ReadF32(b, ref p);
        st.TextGap = PanelMarkup.ReadF32(b, ref p);
        st.StatusGap = PanelMarkup.ReadF32(b, ref p);
        st.IconGap = PanelMarkup.ReadF32(b, ref p);
        st.FrameInset = PanelMarkup.ReadF32(b, ref p);
        st.DividerMargin = PanelMarkup.ReadF32(b, ref p);
        st.DividerThick = PanelMarkup.ReadF32(b, ref p);
        st.SectionPad = PanelMarkup.ReadF32(b, ref p);
        st.FooterPad = PanelMarkup.ReadF32(b, ref p);
        st.FooterSplit = PanelMarkup.ReadF32(b, ref p);
        st.StatusPx = PanelMarkup.ReadF32(b, ref p);
        st.IconsPx = PanelMarkup.ReadF32(b, ref p);
        st.ImageSize = PanelMarkup.ReadF32(b, ref p);
        st.Leading = PanelMarkup.ReadF32(b, ref p);
        st.Slant = PanelMarkup.ReadF32(b, ref p);
        st.TabX = PanelMarkup.ReadF32(b, ref p);
        st.TabPad = PanelMarkup.ReadF32(b, ref p);
        st.TabExtra = PanelMarkup.ReadF32(b, ref p);
        st.TabDrop = PanelMarkup.ReadF32(b, ref p);
        st.BorderW = PanelMarkup.ReadF32(b, ref p);
        st.FrameW = PanelMarkup.ReadF32(b, ref p);
        st.Border2W = PanelMarkup.ReadF32(b, ref p);
        st.Border2Inset = PanelMarkup.ReadF32(b, ref p);
        st.ShadowDx = PanelMarkup.ReadF32(b, ref p);
        st.ShadowDy = PanelMarkup.ReadF32(b, ref p);
        st.GlowSpread = PanelMarkup.ReadF32(b, ref p);
        st.GlowAlpha = PanelMarkup.ReadF32(b, ref p);
        st.CornerLen = PanelMarkup.ReadF32(b, ref p);
        st.CornerW = PanelMarkup.ReadF32(b, ref p);
        st.PulseMin = PanelMarkup.ReadF32(b, ref p);
        st.PulsePeriodMs = PanelMarkup.ReadF32(b, ref p);
        st.GlowFalloff = PanelMarkup.ReadF32(b, ref p);
        st.GlowStep = PanelMarkup.ReadF32(b, ref p);
        st.DiagMix = PanelMarkup.ReadF32(b, ref p);
        st.Offset = PanelMarkup.ReadF32(b, ref p);
        st.CardGap = PanelMarkup.ReadF32(b, ref p);
        st.Dx = PanelMarkup.ReadF32(b, ref p);
        st.Dy = PanelMarkup.ReadF32(b, ref p);
        st.Delay = PanelMarkup.ReadF32(b, ref p);
        st.FadeIn = PanelMarkup.ReadF32(b, ref p);
        st.FadeOut = PanelMarkup.ReadF32(b, ref p);

        st.Text = PanelMarkup.ReadPaint(b, ref p);
        st.BgFrom = PanelMarkup.ReadPaint(b, ref p);
        st.Border = PanelMarkup.ReadPaint(b, ref p);
        st.FrameLine = PanelMarkup.ReadPaint(b, ref p);
        st.TabBg = PanelMarkup.ReadPaint(b, ref p);
        st.Divider = PanelMarkup.ReadPaint(b, ref p);
        st.FooterBand = PanelMarkup.ReadPaint(b, ref p);
        st.FrameFill = PanelMarkup.ReadPaint(b, ref p);
        st.TabText = PanelMarkup.ReadPaint(b, ref p);
        st.Shadow = PanelMarkup.ReadPaint(b, ref p);
        st.Border2 = PanelMarkup.ReadPaint(b, ref p);
        st.Glow = PanelMarkup.ReadPaint(b, ref p);
        st.Corners = PanelMarkup.ReadPaint(b, ref p);
        st.DimColor = PanelMarkup.ReadPaint(b, ref p);

        st.BgTo = b[p++] != 0 ? PanelMarkup.ReadPaint(b, ref p) : null;
        st.DimAlpha = b[p++];
        st.Dir = (BgDir)b[p++];
        st.Look = (CardLook)b[p++];
        st.PulseWave = (PulseShape)b[p++];
        st.Side = (Side)b[p++];
        st.Align = (Align)b[p++];
        st.Flip = b[p++] != 0;
        st.Sides = PanelMarkup.ReadStr(b, ref p);
        return st;
    }

    private static Block[] DecodeBlocks(ReadOnlySpan<byte> b, ref int p)
    {
        int count = (int)PanelMarkup.ReadU32(b, ref p);
        if (count == 0) return [];
        var arr = new Block[count];
        for (int i = 0; i < count; i++)
        {
            var blk = new Block
            {
                Kind = (BlockKind)b[p++],
                Runs = PanelMarkup.DecodeRuns(b, ref p),
                Right = PanelMarkup.DecodeRuns(b, ref p),
                Icon = PanelMarkup.ReadStr(b, ref p),
            };
            byte flags = b[p++];
            blk.Frame = (flags & 1) != 0;
            blk.Pulse = (flags & 2) != 0;
            blk.Color = PanelMarkup.ReadPaint(b, ref p);
            blk.Tint = PanelMarkup.ReadPaint(b, ref p);
            blk.FrameFill = PanelMarkup.ReadPaint(b, ref p);
            blk.FrameLine = PanelMarkup.ReadPaint(b, ref p);
            blk.Size = PanelMarkup.ReadF32(b, ref p);
            blk.Align = PanelMarkup.ReadI32(b, ref p);
            byte optMask = b[p++];
            if ((optMask & 1) != 0) blk.After = PanelMarkup.ReadF32(b, ref p);
            if ((optMask & 2) != 0) blk.Pad = PanelMarkup.ReadF32(b, ref p);
            if ((optMask & 4) != 0) blk.Margin = PanelMarkup.ReadF32(b, ref p);
            if ((optMask & 8) != 0) blk.Thick = PanelMarkup.ReadF32(b, ref p);
            if ((optMask & 16) != 0) blk.Spacing = PanelMarkup.ReadF32(b, ref p);
            if ((optMask & 32) != 0) blk.Inset = PanelMarkup.ReadF32(b, ref p);
            int nIcons = (int)PanelMarkup.ReadU32(b, ref p);
            if (nIcons > 0)
            {
                var icons = new string[nIcons];
                for (int k = 0; k < nIcons; k++) icons[k] = PanelMarkup.ReadStr(b, ref p);
                blk.Icons = icons;
            }
            blk.IconPx = PanelMarkup.ReadF32(b, ref p);
            blk.Kids = DecodeBlocks(b, ref p);
            arr[i] = blk;
        }
        return arr;
    }

    private static PanelDecl[] DecodeCards(ReadOnlySpan<byte> b, ref int p)
    {
        int count = (int)PanelMarkup.ReadU32(b, ref p);
        if (count == 0) return [];
        var cards = new PanelDecl[count];
        for (int i = 0; i < count; i++)
        {
            var decl = new PanelDecl
            {
                St = DecodeStyle(b, ref p),
                Tab = PanelMarkup.ReadStr(b, ref p),
                Item = PanelMarkup.ReadStr(b, ref p),
                Blocks = DecodeBlocks(b, ref p),
            };
            int nImg = (int)PanelMarkup.ReadU32(b, ref p);
            if (nImg > 0)
            {
                var imgs = new PanelImage[nImg];
                for (int k = 0; k < nImg; k++)
                {
                    imgs[k] = new PanelImage
                    {
                        Src = PanelMarkup.ReadStr(b, ref p),
                        W = PanelMarkup.ReadF32(b, ref p),
                        H = PanelMarkup.ReadF32(b, ref p),
                        Dx = PanelMarkup.ReadF32(b, ref p),
                        Dy = PanelMarkup.ReadF32(b, ref p),
                        Alpha = PanelMarkup.ReadF32(b, ref p),
                        At = (Anchor)b[p++],
                        Crop = new CropRect(
                            PanelMarkup.ReadF32(b, ref p),
                            PanelMarkup.ReadF32(b, ref p),
                            PanelMarkup.ReadF32(b, ref p),
                            PanelMarkup.ReadF32(b, ref p)),
                    };
                }
                decl.Images = imgs;
            }
            cards[i] = decl;
        }
        return cards;
    }
}
