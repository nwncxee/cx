using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Photo mode's Sky tab (<c>cx_host::services::alloy::sky_engine</c>'s photo owner): the player's edits over a
/// look, kept for the session and sent through the same local lines <c>/sky</c> uses.</summary>
public static unsafe partial class RustHost
{
    /// <summary>One row of the Sky tab's generated table (<c>PhotoUiRow</c>, 32 bytes).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct PhotoUiRow
    {
        public uint Field, Offset, Width, Group, Kind;
        public float Lo, Hi;
        /// <summary>1: the slider's value grows with the square of its position.</summary>
        public uint Tapered;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_enter();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_leave(double nowSec);

    /// <summary>Bring the local lines to what the tab says; cheap when nothing changed. 1 when a line moved.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_flush(double nowSec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_set_sky(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_photo_sky();

    /// <summary>Draw over look <paramref name="ptr"/> (UTF-8; empty: the server's sky). 1 when taken.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_set_base(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_base(byte* buf, nuint cap);

    /// <summary>Every shown value (block-shaped) and, per schema field, 1 where the player moved it. Allocates nothing.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_view(float* vals, nuint valsLen, byte* touched, nuint touchedLen);

    /// <summary>Component <paramref name="comp"/> of schema field <paramref name="field"/>, clamped to its range.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_set(uint field, uint comp, float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_reset(uint field);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_reset_all();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_scene_view(float* vals, byte* touched, nuint len);

    /// <summary>Scene slot <paramref name="slot"/>'s low, high and untouched value into <paramref name="out3"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_scene_range(uint slot, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_set_scene(uint slot, float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_reset_scene(uint slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_set_place(byte place);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_photo_place();

    /// <summary>0 a flash, 1 a comet; 1 when taken.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_event(byte kind);
    /// <summary>1 while photo mode's Hold freezes the storm's strike at its brightest.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_photo_hold();


    /// <summary>1 when Selune draws by what the tab says.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_moon();

    /// <summary>The Moon switch: 1 on (her phase held), 0 off (no moon, no Tears).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_set_moon(byte on);

    /// <summary>1 when the Tears draw by what the tab says.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_tears();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_set_tears(byte on);

    /// <summary>"Shuffle": the Tears on, scattered anew.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_photo_shuffle_tears();

    /// <summary>Why Selune, switched on, does not show: a code, 0 when she shows or is off.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_moon_hint();

    /// <summary>Hint <paramref name="code"/>'s line; empty for 0.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_moon_hint_text(byte code, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_photo_touched_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_error(byte* buf, nuint cap);

    /// <summary>"Copy as 2DA row": a header of the changed columns, then one row.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_export(byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_photo_look_count();

    /// <summary>Look <paramref name="i"/>'s id (<paramref name="which"/> 0) or description (1).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_look_text(uint i, byte which, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_photo_field_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_photo_ui_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_ui_row(uint i, PhotoUiRow* @out);

    /// <summary>Row <paramref name="i"/>'s field name (0), description (1) or section title (2).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_ui_text(uint i, byte which, byte* buf, nuint cap);

    /// <summary>The skies saved in the folder at <paramref name="dir"/>, read again: how many.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_photo_saved_open(byte* dir, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_saved_name(uint i, byte* buf, nuint cap);

    /// <summary>Save (<paramref name="cmd"/> 0), load (1) or delete (2) the sky of that name: 1 done, 0 refused, 2 when
    /// it would lose something and <paramref name="sure"/> is 0.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_saved_do(byte cmd, byte* name, nuint len, byte sure);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_photo_saved_said(byte* buf, nuint cap);

    /// <summary>The names of the skies saved in <paramref name="dir"/>. Allocates: read when the list is opened and
    /// after a command.</summary>
    internal static string[] PhotoSavedNames(string dir)
    {
        byte[] b = System.Text.Encoding.UTF8.GetBytes(dir);
        uint n;
        fixed (byte* p = b) n = cxrs_photo_saved_open(p, (nuint)b.Length);
        var names = new string[n];
        for (uint i = 0; i < n; i++)
        {
            byte[] buf = new byte[(int)cxrs_photo_saved_name(i, null, 0)];
            fixed (byte* p = buf) cxrs_photo_saved_name(i, p, (nuint)buf.Length);
            names[i] = System.Text.Encoding.UTF8.GetString(buf);
        }
        return names;
    }

    internal static byte PhotoSavedDo(byte cmd, string name, bool sure, out string said)
    {
        byte[] b = System.Text.Encoding.UTF8.GetBytes(name);
        byte r;
        fixed (byte* p = b) r = cxrs_photo_saved_do(cmd, p, (nuint)b.Length, sure ? (byte)1 : (byte)0);
        byte[] buf = new byte[(int)cxrs_photo_saved_said(null, 0)];
        fixed (byte* p = buf) cxrs_photo_saved_said(p, (nuint)buf.Length);
        said = System.Text.Encoding.UTF8.GetString(buf);
        return r;
    }

    /// <summary>The look the tab draws over; empty for the server's sky. Allocates: read on entry.</summary>
    internal static string PhotoBase()
    {
        nuint n = cxrs_photo_base(null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_base(p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    /// <summary>Why the last edit was refused; empty when none. Allocates: read when its length moves.</summary>
    internal static string PhotoError()
    {
        nuint n = cxrs_photo_error(null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_error(p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    /// <summary>"Copy as 2DA row"'s text; empty when nothing changed. Allocates: read on the press.</summary>
    internal static string PhotoExport()
    {
        nuint n = cxrs_photo_export(null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_export(p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    /// <summary>Hint <paramref name="code"/>'s line; empty for 0. Allocates: read once per code.</summary>
    internal static string PhotoMoonHintText(byte code)
    {
        nuint n = cxrs_photo_moon_hint_text(code, null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_moon_hint_text(code, p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    internal static string PhotoUiText(uint i, byte which)
    {
        nuint n = cxrs_photo_ui_text(i, which, null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_ui_text(i, which, p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    internal static string PhotoLookText(uint i, byte which)
    {
        nuint n = cxrs_photo_look_text(i, which, null, 0);
        if (n == 0) return "";
        byte[] buf = new byte[(int)n];
        fixed (byte* p = buf) cxrs_photo_look_text(i, which, p, n);
        return System.Text.Encoding.UTF8.GetString(buf);
    }

    internal static bool PhotoSetBase(string id)
    {
        byte[] b = System.Text.Encoding.UTF8.GetBytes(id);
        fixed (byte* p = b) return cxrs_photo_set_base(p, (nuint)b.Length) != 0;
    }
}