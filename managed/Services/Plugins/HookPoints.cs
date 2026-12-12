using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>Thin managed facade over Rust <c>cx_host::hook_points</c> / <c>cx_core::hook_points</c>
/// (ADR-0066): named BEFORE/REPLACE/AFTER seams with lock-free frozen dispatch and native frame wiring.</summary>
internal static unsafe class HookPoints
{
    internal const int PhaseBefore = 0, PhaseAfter = 1, PhaseReplace = 2;
    /// <summary>What a BEFORE returns to stop the rest of the BEFOREs, the REPLACE and the seam's own work.</summary>
    internal const int VerdictSkip = 1;
    /// <summary>The most points (built-in and declared) and the most callbacks one point holds per phase.</summary>
    internal const int MaxPoints = 128, MaxPerPhase = 16;
    /// <summary>The owner CX's own callbacks (and the self-check's) register under; extensions take ids from 1.</summary>
    internal const int OwnerHost = 0;

    /// <summary><see cref="On"/>'s refusals.</summary>
    internal const int RefusedPoint = -1, RefusedPhase = -2, RefusedFull = -3, RefusedReplaceTaken = -4, RefusedClosed = -5;

    // Built-in points, in the order Builtins names them; their ids never move, so a seam names them as constants.
    internal const int FrameStart = 0, FramePrePresent = 1, FramePostPresent = 2;
    /// <summary>The built-in points' names.</summary>
    internal static readonly string[] Builtins = ["frame.start", "frame.prepresent", "frame.postpresent"];

    /// <summary>The id of the point named <paramref name="name"/>, or -1.</summary>
    internal static int Find(string name) => RustHost.HpFind(name);

    /// <summary>Declares <paramref name="name"/> as a point an extension fires; its id, or -1 when taken, full or closed.</summary>
    internal static int Declare(string name) => RustHost.HpDeclare(name);

    /// <summary>Declares a point CX fires from a seam of its own; its id, or -1. Declaring the same host point twice
    /// returns the first id.</summary>
    internal static int DeclareHost(string name) => RustHost.HpDeclareHost(name);

    /// <summary>A point an extension may fire: declared, and not one CX fires itself.</summary>
    internal static bool ExtensionFires(int point) => RustHost.HpExtensionFires(point);

    /// <summary>Adds <paramref name="owner"/>'s callback; 0, or one of the Refused* reasons.</summary>
    internal static int On(int point, int phase, delegate* unmanaged[Cdecl]<void*, void*, int> fn, void* user, int owner)
        => RustHost.HpOn(point, phase, (nuint)fn, (nuint)user, owner);

    /// <summary>Takes out every callback <paramref name="owner"/> registered, keeping the others' order: an extension
    /// whose start failed leaves nothing behind. Only while registration is open; the count taken out.</summary>
    internal static int Revoke(int owner) => RustHost.HpRevoke(owner);

    /// <summary>Ends registration for good: from here on the frozen arrays are read-only and the fire paths need no lock.
    /// The frame points join the frame walk only now, and only when something hooked one.</summary>
    internal static void Close(ExtenderLog log)
    {
        _ = log;
        _ = RustHost.HpClose(FrameRegistry.Global);
    }

    internal static bool Closed => RustHost.HpClosed;

    /// <summary>Has anything hooked <paramref name="point"/>: a seam with nothing on it skips building its context.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Hooked(int point) => RustHost.HpHooked(point);

    /// <summary>Runs the BEFOREs, then the REPLACE; true when the seam must not do its own work (a BEFORE said skip,
    /// or a REPLACE stood in). A skip also skips the REPLACE.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Before(int point, void* ctx) => RustHost.HpBefore(point, ctx);

    /// <summary>Runs the AFTERs, in registration order.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void After(int point, void* ctx) => RustHost.HpAfter(point, ctx);

    /// <summary>For the self-check: empties every point, drops the declared ones and reopens registration, so the suite
    /// never touches what a live session holds. Refused once the frame points are wired.</summary>
    internal static bool ResetForSelfCheck() => RustHost.HpResetForSelfCheck();

    /// <summary>The frame points' context: the frame number and its delta in seconds.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct FrameCtx
    {
        public ulong Frame;
        public double Dt;
    }
}
