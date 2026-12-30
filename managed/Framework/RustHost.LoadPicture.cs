using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The kept loading picture between frames, matching <c>cx_core::ui::load_picture::LoadPicture</c> (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLoadPicture
{
    public ulong Panel;
    public byte Waited, Kept;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

/// <summary>When the game's loading picture is kept (<c>rust/cx_ffi/src/ui/load_picture.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_core::ui::load_picture</c>'s answers.</summary>
    internal const byte LoadPictureNothing = 0, LoadPictureKeep = 1, LoadPictureDrop = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_ui_load_picture_frame(RustLoadPicture* st, ulong panel, byte waiting, byte canFollow, byte covered);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_ui_load_picture_abi_size();

    /// <summary>One frame: what to do with the picture of the load screen <paramref name="panel"/>, zero for none.</summary>
    internal static byte LoadPictureFrame(ref RustLoadPicture st, nint panel, bool waiting, bool canFollow, bool covered)
    {
        fixed (RustLoadPicture* s = &st)
            return cxrs_ui_load_picture_frame(s, (ulong)panel, (byte)(waiting ? 1 : 0), (byte)(canFollow ? 1 : 0), (byte)(covered ? 1 : 0));
    }

    /// <summary>The mirror above is Rust's size.</summary>
    internal static bool LoadPictureAbiMatches => cxrs_ui_load_picture_abi_size() == (nuint)sizeof(RustLoadPicture);
}
