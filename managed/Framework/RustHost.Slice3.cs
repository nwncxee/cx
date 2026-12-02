using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySample
{
    internal byte HasAreaPtr;
    internal byte HasAmbient;
    internal byte HasDiffuse;
    internal byte HasSun;
    internal float Amb0, Amb1, Amb2;
    internal float Dif0, Dif1, Dif2;
    internal float Sun0, Sun1, Sun2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCameraDriveCtx
{
    internal byte FreeActive;
    internal int Mode;
    internal byte ModeEnabled;
    internal byte ModeDrive;
    internal byte ModeFace;
    internal byte ModeSideRun;
    internal byte LockedOn;
    internal byte GateUp;
    internal float TurnRate;
    internal float Hz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCameraDriveStats
{
    internal byte Live;
    internal byte ProbeOk;
    internal byte NoForward;
    internal byte Held;
    internal byte Why;
    internal int TurnAxis;
    internal int Tenths;
    internal int Sends;
    internal int Latches;
    internal int Aborts;
}

internal static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_step_guard_init(nint hooks, nint frames, nint stepLogCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_step_guard_is_step(float ax, float ay, float bx, float by);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_step_guard_stats(
        byte* outLive, byte* outProbeOk, ulong* outSteps, ulong* outWalk, ulong* outDrive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_init(nint hooks, nint frames, byte enabled, nint readAlloyCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_light_trace_set_enabled(byte on, byte logEdge);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_light_trace_status(
        byte* outArmed, ulong* outLines, byte* whyBuf, nuint whyCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_minor_code(byte minor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_due_triple(long nowMs, long lastMs, float* last9f, float* next9f);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_due_scalar(long nowMs, long lastMs, float last, float next, float eps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_due_fog(
        long nowMs, long lastMs, float lastN, float nextN,
        float lr, float lg, float lb, float nr, float ng, float nb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_moved(
        float ax, float ay, float az, float bx, float by, float bz, float eps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_light_trace_fog_kept(float x, float y, float z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_camera_drive_init(nint hooks, nint frames, nint readCtxCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_drive_stats(RustCameraDriveStats* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_camera_drive_heading(float rx, float ry, float f, float s);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_camera_drive_slew(float from, float to, float rate, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_camera_drive_tenths(float deg);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_camera_drive_forward_slots(
        byte face, byte fPos, int run, int walk, int* outRun, int* outWalk);

    internal static bool StepGuardInit(HookService hooks, nint stepLogCb)
        => cxrs_step_guard_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, stepLogCb) != 0;

    internal static bool StepGuardIsStep(in Vector3 a, in Vector3 b)
        => cxrs_step_guard_is_step(a.X, a.Y, b.X, b.Y) != 0;

    internal static void StepGuardStats(
        out bool live, out bool probeOk, out ulong steps, out ulong walkRefusals, out ulong driveRefusals)
    {
        byte l = 0, p = 0;
        ulong s = 0, w = 0, d = 0;
        cxrs_step_guard_stats(&l, &p, &s, &w, &d);
        live = l != 0;
        probeOk = p != 0;
        steps = s;
        walkRefusals = w;
        driveRefusals = d;
    }

    internal static bool LightTraceInit(HookService hooks, bool enabled, nint readAlloyCb)
        => cxrs_light_trace_init(
               hooks.RustHandle, FrameRegistry.Global.RustHandle,
               enabled ? (byte)1 : (byte)0, readAlloyCb) != 0;

    internal static void LightTraceSetEnabled(bool on, bool logEdge)
        => cxrs_light_trace_set_enabled(on ? (byte)1 : (byte)0, logEdge ? (byte)1 : (byte)0);

    internal static void LightTraceStatus(out bool armed, out ulong lines, out string why)
    {
        byte a = 0;
        ulong n = 0;
        byte[] buf = new byte[128];
        nuint need;
        fixed (byte* p = buf) need = cxrs_light_trace_status(&a, &n, p, (nuint)buf.Length);
        int len = checked((int)need);
        if (len > buf.Length)
        {
            buf = new byte[len];
            fixed (byte* p = buf) _ = cxrs_light_trace_status(&a, &n, p, (nuint)buf.Length);
        }
        armed = a != 0;
        lines = n;
        why = len == 0 ? "" : Encoding.UTF8.GetString(buf, 0, len);
    }

    internal static byte LightTraceMinorCode(byte minor) => cxrs_light_trace_minor_code(minor);

    internal static bool LightTraceDueTriple(
        long nowMs, long lastMs,
        in Vector3 la, in Vector3 ld, in Vector3 ldir,
        in Vector3 na, in Vector3 nd, in Vector3 ndir)
    {
        float* a = stackalloc float[9];
        float* b = stackalloc float[9];
        a[0] = la.X; a[1] = la.Y; a[2] = la.Z;
        a[3] = ld.X; a[4] = ld.Y; a[5] = ld.Z;
        a[6] = ldir.X; a[7] = ldir.Y; a[8] = ldir.Z;
        b[0] = na.X; b[1] = na.Y; b[2] = na.Z;
        b[3] = nd.X; b[4] = nd.Y; b[5] = nd.Z;
        b[6] = ndir.X; b[7] = ndir.Y; b[8] = ndir.Z;
        return cxrs_light_trace_due_triple(nowMs, lastMs, a, b) != 0;
    }

    internal static bool LightTraceDueScalar(long nowMs, long lastMs, float last, float next, float eps)
        => cxrs_light_trace_due_scalar(nowMs, lastMs, last, next, eps) != 0;

    internal static bool LightTraceDueFog(
        long nowMs, long lastMs, float lastN, float nextN, Vector3 lastRgb, Vector3 nextRgb)
        => cxrs_light_trace_due_fog(
               nowMs, lastMs, lastN, nextN,
               lastRgb.X, lastRgb.Y, lastRgb.Z, nextRgb.X, nextRgb.Y, nextRgb.Z) != 0;

    internal static bool LightTraceMoved(Vector3 a, Vector3 b, float eps)
        => cxrs_light_trace_moved(a.X, a.Y, a.Z, b.X, b.Y, b.Z, eps) != 0;

    internal static bool LightTraceFogKept(Vector3 v) => cxrs_light_trace_fog_kept(v.X, v.Y, v.Z) != 0;

    internal static bool CameraDriveInit(HookService hooks, nint readCtxCb)
        => cxrs_camera_drive_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, readCtxCb) != 0;

    internal static RustCameraDriveStats CameraDriveStats()
    {
        RustCameraDriveStats s = default;
        cxrs_camera_drive_stats(&s);
        return s;
    }

    internal static float CameraDriveHeading(float rx, float ry, float f, float s)
        => cxrs_camera_drive_heading(rx, ry, f, s);

    internal static float CameraDriveSlew(float from, float to, float rate, float dt)
        => cxrs_camera_drive_slew(from, to, rate, dt);

    internal static int CameraDriveTenths(float deg) => cxrs_camera_drive_tenths(deg);

    internal static (int run, int walk) CameraDriveForwardSlots(bool face, float f, int run, int walk)
    {
        int r = 0, w = 0;
        cxrs_camera_drive_forward_slots(
            face ? (byte)1 : (byte)0,
            f > 0f ? (byte)1 : (byte)0,
            run, walk, &r, &w);
        return (r, w);
    }
}
