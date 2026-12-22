using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Photo mode's sky animation (<c>cx_core::alloy::sky::photo::animate</c>): the strip's state, its keys and its
/// commands.</summary>
public static unsafe partial class RustHost
{
    /// <summary>What the strip shows (<c>AnimView</c>, 80 bytes): seconds of the timeline, speeds, and the selected key
    /// (<see cref="Sel"/> -1 for none).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct PhotoAnimView
    {
        public double Head, Length, Speed, Run, Motion, SelTime;
        public uint On, State, Mode, Keys;
        public int Sel;
        public uint SelEase, SelDays, Running;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_anim_view(PhotoAnimView* @out);

    /// <summary>The keys' times and easings in time order, up to <paramref name="cap"/>; how many there are.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_photo_anim_keys(double* times, byte* eases, nuint cap);

    /// <summary>One command (Rust's <c>DO_*</c>): 1 done, 0 refused, 2 when the bodies are placed by hand and run time
    /// has nothing to move.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_anim_do(uint cmd, int arg, double v);

    /// <summary>The index of the look the tab draws over, -1 for the server's sky.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_photo_base_index();

    /// <summary>Binds <c>photo.playkey</c>; 0 unbinds it.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_free_cam_set_play_key(int code);
}
