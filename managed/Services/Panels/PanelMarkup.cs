using System;
using System.Buffers.Binary;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Panels;

/// <summary>
/// The inline markup of a panel's text: <c>&lt;c=#RRGGBB[AA]&gt;</c> or <c>&lt;c=@role[/aa]&gt;</c>, <c>&lt;s=N&gt;</c> (snapped to the size ladder),
/// <c>&lt;i&gt;</c>, <c>&lt;b&gt;</c> (weight 700), <c>&lt;w=N&gt;</c> (weight 100 to 900), <c>&lt;n&gt;</c> (upright), their closing tags, <c>&lt;icon=NAME&gt;</c> and <c>&lt;br&gt;</c>; a newline in the string breaks the line
/// too, and <c>&lt;&lt;</c> is a literal <c>&lt;</c>. A tag it does not know, or a bad value, stays in the text as typed.
/// Cold: parses once, when a declaration arrives.
/// </summary>
internal static class PanelMarkup
{
    /// <summary>The style a text snaps its sizes with when the caller names none; only read.</summary>
    private static readonly PanelStyle Default = new();

    /// <summary>The runs of <paramref name="s"/>, or false with the reason when it is over the text or run limit.</summary>
    public static bool TryParse(string s, out Run[] runs, out string error, PanelStyle? style = null)
    {
        style ??= Default;
        if (!RustHost.PanelMarkupParse(s, style.Sizes, out byte[] wire, out error))
        {
            runs = [];
            return false;
        }
        int pos = 0;
        runs = DecodeRuns(wire, ref pos);
        return true;
    }

    /// <summary>True when <paramref name="s"/> is a weight a card may ask for: a whole number from 100 to 900.</summary>
    internal static bool IsWeight(string s) => RustHost.PanelMarkupIsWeight(s);

    internal static Run[] DecodeRuns(ReadOnlySpan<byte> buf, ref int pos)
    {
        int count = (int)ReadU32(buf, ref pos);
        if (count == 0) return [];
        var arr = new Run[count];
        for (int i = 0; i < count; i++)
        {
            string text = ReadStr(buf, ref pos);
            string icon = ReadStr(buf, ref pos);
            Paint rgba = ReadPaint(buf, ref pos);
            float size = ReadF32(buf, ref pos);
            byte flags = buf[pos++];
            int weight = ReadI32(buf, ref pos);
            int style = ReadI32(buf, ref pos);
            arr[i] = new Run(text, icon, rgba, size, (flags & 1) != 0, (flags & 2) != 0, weight, style);
        }
        return arr;
    }

    internal static ushort ReadU16(ReadOnlySpan<byte> b, ref int p)
    {
        ushort v = BinaryPrimitives.ReadUInt16LittleEndian(b.Slice(p, 2));
        p += 2;
        return v;
    }

    internal static uint ReadU32(ReadOnlySpan<byte> b, ref int p)
    {
        uint v = BinaryPrimitives.ReadUInt32LittleEndian(b.Slice(p, 4));
        p += 4;
        return v;
    }

    internal static int ReadI32(ReadOnlySpan<byte> b, ref int p)
    {
        int v = BinaryPrimitives.ReadInt32LittleEndian(b.Slice(p, 4));
        p += 4;
        return v;
    }

    internal static float ReadF32(ReadOnlySpan<byte> b, ref int p)
    {
        float v = BinaryPrimitives.ReadSingleLittleEndian(b.Slice(p, 4));
        p += 4;
        return v;
    }

    internal static string ReadStr(ReadOnlySpan<byte> b, ref int p)
    {
        int len = (int)ReadU32(b, ref p);
        if (len == 0) return "";
        string s = Encoding.UTF8.GetString(b.Slice(p, len));
        p += len;
        return s;
    }

    internal static Paint ReadPaint(ReadOnlySpan<byte> b, ref int p)
    {
        uint v = ReadU32(b, ref p);
        ushort role = ReadU16(b, ref p);
        return role == 0 ? Paint.Literal(v) : Paint.Of((Role)(role - 1), (byte)v);
    }
}
