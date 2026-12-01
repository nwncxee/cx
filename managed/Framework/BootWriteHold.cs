using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>
/// The boot hold on the <c>cx.cfg</c> writer. Boot sets real knobs -- a self-check moves one and restores it --
/// and nobody chose those values, so every arm boot raises is counted and dropped. A first run has no text to
/// keep, and its arm is the one that outlives the hold. Backed by Rust atomic operations.
/// </summary>
public sealed unsafe class BootWriteHold
{
    [StructLayout(LayoutKind.Sequential)]
    private struct RawState
    {
        public byte Holding;
        public byte FirstRunPending;
        public ushort Pad;
        public int HeldArms;
    }

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_boot_hold_arm(RawState* s);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_boot_hold_arm_first_run(RawState* s);

    [DllImport("cxrs", CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_boot_hold_end(RawState* s);

    private RawState _raw = new() { Holding = 1 };

    /// <summary>True until <see cref="End"/>.</summary>
    public bool Holding { get { fixed (RawState* p = &_raw) return System.Threading.Volatile.Read(ref p->Holding) != 0; } }

    /// <summary>Arms this hold took and dropped.</summary>
    public int HeldArms { get { fixed (RawState* p = &_raw) return System.Threading.Volatile.Read(ref p->HeldArms); } }

    /// <summary>True once <see cref="ArmFirstRun"/> has run: the file was missing when it was read.</summary>
    public bool FirstRunPending { get { fixed (RawState* p = &_raw) return System.Threading.Volatile.Read(ref p->FirstRunPending) != 0; } }

    /// <summary>An arm. True when the caller should schedule its debounce, false when the hold took it.</summary>
    public bool Arm() { fixed (RawState* p = &_raw) return cxrs_boot_hold_arm(p) != 0; }

    /// <summary>The file was missing: one write is owed once every group has declared.</summary>
    public void ArmFirstRun() { fixed (RawState* p = &_raw) cxrs_boot_hold_arm_first_run(p); }

    /// <summary>Lift the hold. True when a first run's one write is still owed; false on a later call.</summary>
    public bool End() { fixed (RawState* p = &_raw) return cxrs_boot_hold_end(p) != 0; }
}
