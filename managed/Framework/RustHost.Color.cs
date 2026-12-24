using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>What to open on photo mode's Color tab, matching <c>cx_ffi::alloy::color_look::ColorLoad</c> (64 bytes; checked
/// against <c>cxrs_color_abi_size(1)</c> by <c>PhotoPanel.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustColorLoad
{
    public byte* Name;
    public nuint NameLen;
    /// <summary>The LUT's bytes; null for the folder's file of that name.</summary>
    public byte* Raw;
    public nuint RawLen;
    public byte* Start;
    public nuint StartLen;
    public float Strength;
    /// <summary><c>RustHost.LutKind*</c>.</summary>
    public byte Kind, StartKind;
    /// <summary>1: <see cref="Start"/> was looked for, whatever was found.</summary>
    public byte Looked;
    public byte Sure;
    /// <summary>1: only following the LUT the game draws.</summary>
    public byte Follow;
    private byte _pad0, _pad1, _pad2, _pad3, _pad4, _pad5, _pad6;
}

/// <summary>Photo mode's Color tab (<c>cx_host::services::alloy::color_look</c>): the look the player is building, its files
/// and its bake into the LUT pass. Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary>One slider of the Color tab (<c>ColorRow</c>, 20 bytes): its section, which tone or colour of it, its range
    /// and its neutral value.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct ColorRow
    {
        public uint Group, Sub;
        public float Lo, Hi, Def;
    }

    /// <summary><c>cx_core::alloy::pass::grade::G_*</c>: the sections.</summary>
    internal const uint ColorLight = 0, ColorColor = 1, ColorTones = 2, ColorHues = 3, ColorBase = 4;
    /// <summary><c>color_look::TEXT_*</c>: the tables <see cref="ColorText"/> reads.</summary>
    internal const byte ColorTextLabel = 0, ColorTextTip = 1, ColorTextGroup = 2, ColorTextTone = 3, ColorTextBand = 4, ColorTextPreset = 5,
                        ColorTextPresetTip = 6, ColorTextCurve = 7, ColorTextSaid = 8, ColorTextStart = 9, ColorTextWanted = 10,
                        ColorTextOpen = 11, ColorTextFile = 12;
    /// <summary><c>color_look::DO_*</c>.</summary>
    internal const byte ColorStartOver = 1, ColorDropStart = 2, ColorPreset = 3, ColorCurveReset = 4, ColorFollowNone = 5;
    /// <summary><c>color_look::STATE_*</c>; keyed: the look is the Color track's; a curve's bit is <see cref="ColorStateCurve"/> shifted left by its number.</summary>
    internal const uint ColorStateOwned = 1, ColorStateKeyed = 2, ColorStateUnfiled = 4, ColorStateCurve = 16;
    /// <summary>The answers of a save, a delete or a load.</summary>
    internal const byte ColorRefused = 0, ColorDone = 1, ColorAsks = 2, ColorNotHere = 3, ColorWantsStart = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_color_count();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_color_row(uint i, ColorRow* row);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_color_text(byte which, uint i, byte* buf, nuint cap);
    /// <summary>A tone's or a colour's swatch as 0xRRGGBB.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_color_swatch(uint group, uint sub, float hue);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_color_view(float* vals, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_set(uint i, float v);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_color_reset(uint i);
    /// <summary>The mouse button went up: the next change is one of its own to undo.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_color_settle();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_do(byte cmd, uint arg);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_color_state();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_color_curve(uint c, float* points, nuint pointsLen, float* line, nuint lineLen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_color_curve_add(uint c, float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_curve_move(uint c, uint i, float x, float y);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_curve_remove(uint c, uint i);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_color_files(byte* dir, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_file_ours(uint i);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_file_do(byte cmd, byte* name, nuint len, byte sure);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_color_load(RustColorLoad* q);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_color_read_file(byte* dir, nuint dirLen, byte* name, nuint nameLen, byte* buf, nuint cap);
    /// <summary>Bakes the look when it changed; what a LUT frame's <see cref="RustAlloyLutFrame.Want"/> names it by.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_color_bake();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_color_abi_size(uint which);

    /// <summary>Text <paramref name="i"/> of table <paramref name="which"/> (<c>ColorText*</c>); empty past its end. Allocates.</summary>
    internal static string ColorText(byte which, uint i = 0)
    {
        nuint n = cxrs_color_text(which, i, null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_color_text(which, i, p, n);
        return Encoding.UTF8.GetString(buf);
    }

    /// <summary>The names of the LUTs in <paramref name="dir"/>, and which were made on the Color tab. Allocates: read when the
    /// tab is opened and after a command.</summary>
    internal static string[] ColorFiles(string dir, out bool[] ours)
    {
        byte[] b = Encoding.UTF8.GetBytes(dir);
        uint n;
        fixed (byte* p = b) n = cxrs_color_files(p, (nuint)b.Length);
        var names = new string[n];
        ours = new bool[n];
        for (uint i = 0; i < n; i++)
        {
            names[i] = ColorText(ColorTextFile, i);
            ours[i] = cxrs_color_file_ours(i) != 0;
        }
        return names;
    }

    /// <summary>Save (<paramref name="cmd"/> 0) or delete (1) the look of that name.</summary>
    internal static byte ColorFileDo(byte cmd, string name, bool sure)
    {
        byte[] b = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = b) return cxrs_color_file_do(cmd, p, (nuint)b.Length, sure ? (byte)1 : (byte)0);
    }

    /// <summary><paramref name="dir"/>'s <c>name.txt</c> when it is a 3D <c>.cube</c>, as it is on disk now; else null. Cold.</summary>
    internal static byte[]? ColorReadFile(string dir, string name)
    {
        byte[] d = Encoding.UTF8.GetBytes(dir), n = Encoding.UTF8.GetBytes(name);
        fixed (byte* dp = d)
        fixed (byte* np = n)
        {
            nuint len = cxrs_color_read_file(dp, (nuint)d.Length, np, (nuint)n.Length, null, 0);
            if (len == 0) return null;
            byte[] buf = new byte[(int)len];
            fixed (byte* p = buf)
                return cxrs_color_read_file(dp, (nuint)d.Length, np, (nuint)n.Length, p, len) == len ? buf : null;
        }
    }
}
