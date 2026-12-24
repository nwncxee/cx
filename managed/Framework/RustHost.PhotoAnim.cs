using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Photo mode's animation (<c>cx_core::alloy::sky::photo::animate</c>): the strip's state, the keys on its sky,
/// camera and picture tracks, its commands, and what the camera's path and the picture draw.</summary>
public static unsafe partial class RustHost
{
    /// <summary>What the strip shows (<c>AnimView</c>, 152 bytes): seconds of the timeline, speeds, the selected key
    /// (<see cref="Sel"/> -1 for none) of the track the controls act on (<see cref="Lane"/>), and the camera's path.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct PhotoAnimView
    {
        public double Head, Length, Speed, Run, Motion, SelTime;
        public uint On, State, Mode, Keys;
        public int Sel;
        public uint SelEase, SelDays, Running;
        public uint Lane, SkyKeys, CamKeys, PicKeys, CamFlags, CamHeld;
        public fixed float SelCurve[4];
        public fixed float Pic[6];
        public float Shake, CamMetres;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_anim_view(PhotoAnimView* @out);

    /// <summary>Track <paramref name="lane"/>'s keys' times and easings in time order, up to <paramref name="cap"/>; how
    /// many were written.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_photo_anim_keys(uint lane, double* times, byte* eases, nuint cap);

    /// <summary>The selected key's way to the next one becomes the curve with these two handles; 0 with no key selected.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_anim_set_curve(float x1, float y1, float x2, float y2);

    /// <summary>That curve's line at <paramref name="n"/> even steps of the time.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_curve_line(float x1, float y1, float x2, float y2, float* @out, nuint n);

    /// <summary>The picture's six values as this frame draws them: 0 outside photo mode, 1 inside it, 2 when the focus and
    /// blur are in use too.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_picture(float* out6);

    /// <summary>The camera's path as <paramref name="cap"/> x, y pairs in window pixels, NaN behind the camera; 0 for no path.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_photo_path_screen(System.Numerics.Vector2* @out, nuint cap);

    /// <summary>The camera's keys in the same terms; how many were written.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern uint cxrs_photo_path_keys(System.Numerics.Vector2* @out, nuint cap);

    /// <summary>The field of view (<paramref name="roll"/> 0) or roll (1) slider: the selected camera key's, else the camera's.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_free_cam_set_lens(byte roll, float deg);

    /// <summary>1 while the server holds <c>photo.fov</c>, so no path moves it.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_free_cam_set_fov_held(byte held);

    /// <summary>Binds <c>photo.pointkey</c>; 0 unbinds it.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_free_cam_set_point_key(int code);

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
