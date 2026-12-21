using System;
using System.Runtime.InteropServices;
using System.Threading;

namespace CX.Framework;

/// <summary>The main-thread pin (<c>pin=N</c> in cx.cfg, -1 = off): the load balancer migrates the game's main
/// thread between cores tens of times a second, each move a cold cache, and a pinned thread cannot be migrated.
/// Pinned at the FIRST FRAME, not at load -- a thread inherits its creator's mask and the engine spawns its own
/// between the two. ponytail: a later loader thread inherits the pin and shares the core; hook pthread_create.</summary>
public static unsafe partial class Affinity
{
    [DllImport("libc.so.6")] private static extern int sched_setaffinity(int pid, nuint size, byte* mask);
    [DllImport("libc.so.6")] private static extern int sched_getaffinity(int pid, nuint size, byte* mask);
    [DllImport("libc.so.6")] private static extern int sched_getcpu();
    private const int MaskBytes = 128;   // 1024 CPUs, glibc's cpu_set_t

    /// <summary>What the first pin replaced.</summary>
    private sealed class PinState
    {
        /// <summary>The CPUs the pinning thread was allowed before its first pin, null until then. The launch's own
        /// restriction (<c>taskset</c>, a cpuset) is in it, and its ids need not start at 0 or run without gaps.</summary>
        public byte[]? Allowed;
        /// <summary>1 once a refused <see cref="ClearThis"/> was said.</summary>
        public int Said;
    }

    private static readonly PinState _pin = new();

    /// <summary>Pin the calling thread to one CPU. False if the kernel refused, or would not say which CPUs the
    /// thread had: its workers could then never be given them back.</summary>
    public static bool PinThis(int cpu) => PinThis(_pin, cpu);

    private static bool PinThis(PinState s, int cpu)
    {
        if (OperatingSystem.IsWindows() || cpu < 0 || cpu >= MaskBytes * 8) return false;
        if (s.Allowed == null)
        {
            if (MaskOfThis() is not { } was) return false;
            Volatile.Write(ref s.Allowed, was);
        }
        byte* m = stackalloc byte[MaskBytes];
        for (int i = 0; i < MaskBytes; i++) m[i] = 0;
        m[cpu >> 3] = (byte)(1 << (cpu & 7));
        return sched_setaffinity(0, MaskBytes, m) == 0;
    }

    /// <summary>Give the calling thread the CPUs the main thread had before its pin: for a worker created by a pinned
    /// thread. With no pin yet the thread already has them. A refusal is said once a session.</summary>
    public static void ClearThis()
    {
        if (ClearThis(_pin) || Interlocked.Exchange(ref _pin.Said, 1) != 0) return;
        RustHost.ProcessLog?.Always("Affinity: the kernel refused to unpin a worker thread -- it shares the pinned main thread's core");
    }

    private static bool ClearThis(PinState s)
    {
        if (OperatingSystem.IsWindows() || Volatile.Read(ref s.Allowed) is not { } allowed) return true;
        fixed (byte* m = allowed) return sched_setaffinity(0, MaskBytes, m) == 0;
    }

    /// <summary>The calling thread's CPUs as the kernel holds them, or null when it would not say.</summary>
    private static byte[]? MaskOfThis()
    {
        var mask = new byte[MaskBytes];
        fixed (byte* m = mask) return sched_getaffinity(0, MaskBytes, m) == 0 ? mask : null;
    }

    public static int CurrentCpu => OperatingSystem.IsWindows() ? -1 : sched_getcpu();
}
