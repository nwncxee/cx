using System.Runtime.CompilerServices;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>Named seams inside CX that an extension hooks (ADR-0066): each point runs its BEFORE callbacks, then its one
/// REPLACE instead of the work, then its AFTERs. Registration is open only while extensions start, and closes for good;
/// after that <see cref="Before"/> and <see cref="After"/> read fixed arrays, so a hot seam takes no lock and allocates
/// nothing. Every callback carries its owner, so an extension whose start fails is taken out whole
/// (<see cref="Revoke"/>). Nothing here runs, and nothing is wired to the frame, until something hooks a point.</summary>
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

    /// <summary>One registered callback: the function, the pointer it asked to get back, and who registered it.</summary>
    private struct Callback
    {
        public delegate* unmanaged[Cdecl]<void*, void*, int> Fn;
        public void* User;
        public int Owner;
    }

    /// <summary>One point's callbacks. Arrays sized once, counts grown only while registration is open.</summary>
    private sealed class Point
    {
        public readonly string Name;
        /// <summary>A point CX fires from a seam of its own: an extension may hook it but never fire it.</summary>
        public readonly bool Host;
        public readonly Callback[] Before = new Callback[MaxPerPhase], After = new Callback[MaxPerPhase];
        public int Befores, Afters;
        public Callback Replace;
        public Point(string name, bool host) { Name = name; Host = host; }
    }

    private sealed class HookPointsState
    {
        public readonly Point[] Points = new Point[MaxPoints];
        public int Count;
        public bool Closed, FramesWired;
        public HookPointsState()
        {
            foreach (string n in Builtins) Points[Count++] = new Point(n, host: true);
        }
    }

    private static readonly HookPointsState _s = new();

    /// <summary>The id of the point named <paramref name="name"/>, or -1.</summary>
    internal static int Find(string name)
    {
        for (int i = 0; i < _s.Count; i++)
            if (_s.Points[i].Name == name) return i;
        return -1;
    }

    /// <summary>Declares <paramref name="name"/> as a point an extension fires; its id, or -1 when taken, full or closed.</summary>
    internal static int Declare(string name) => Declare(name, host: false);

    /// <summary>Declares a point CX fires from a seam of its own; its id, or -1. Declaring the same host point twice
    /// returns the first id.</summary>
    internal static int DeclareHost(string name)
    {
        int had = Find(name);
        if (had >= 0) return _s.Points[had].Host ? had : -1;
        return Declare(name, host: true);
    }

    private static int Declare(string name, bool host)
    {
        if (_s.Closed || _s.Count == MaxPoints || Find(name) >= 0) return -1;
        _s.Points[_s.Count] = new Point(name, host);
        return _s.Count++;
    }

    /// <summary>A point an extension may fire: declared, and not one CX fires itself.</summary>
    internal static bool ExtensionFires(int point) => (uint)point < (uint)_s.Count && !_s.Points[point].Host;

    /// <summary>Adds <paramref name="owner"/>'s callback; 0, or one of the Refused* reasons.</summary>
    internal static int On(int point, int phase, delegate* unmanaged[Cdecl]<void*, void*, int> fn, void* user, int owner)
    {
        if (_s.Closed) return RefusedClosed;
        if ((uint)point >= (uint)_s.Count || fn == null) return RefusedPoint;
        Point p = _s.Points[point];
        var cb = new Callback { Fn = fn, User = user, Owner = owner };
        switch (phase)
        {
            case PhaseBefore:
                if (p.Befores == MaxPerPhase) return RefusedFull;
                p.Before[p.Befores++] = cb;
                return 0;
            case PhaseAfter:
                if (p.Afters == MaxPerPhase) return RefusedFull;
                p.After[p.Afters++] = cb;
                return 0;
            case PhaseReplace:
                if (p.Replace.Fn != null) return RefusedReplaceTaken;
                p.Replace = cb;
                return 0;
            default:
                return RefusedPhase;
        }
    }

    /// <summary>Takes out every callback <paramref name="owner"/> registered, keeping the others' order: an extension
    /// whose start failed leaves nothing behind. Only while registration is open; the count taken out.</summary>
    internal static int Revoke(int owner)
    {
        if (_s.Closed) return 0;
        int gone = 0;
        for (int i = 0; i < _s.Count; i++)
        {
            Point p = _s.Points[i];
            gone += Keep(p.Before, ref p.Befores, owner) + Keep(p.After, ref p.Afters, owner);
            if (p.Replace.Fn != null && p.Replace.Owner == owner) { p.Replace = default; gone++; }
        }
        return gone;
    }

    private static int Keep(Callback[] list, ref int count, int owner)
    {
        int w = 0;
        for (int r = 0; r < count; r++)
            if (list[r].Owner != owner) list[w++] = list[r];
        int gone = count - w;
        for (int r = w; r < count; r++) list[r] = default;
        count = w;
        return gone;
    }

    /// <summary>Ends registration for good: from here on the arrays are read-only and the fire paths need no lock. The
    /// frame points join the frame walk only now, and only when something hooked one.</summary>
    internal static void Close(ExtenderLog log)
    {
        if (_s.Closed) return;
        _s.Closed = true;
        if (_s.FramesWired || !(Hooked(FrameStart) || Hooked(FramePrePresent) || Hooked(FramePostPresent))) return;
        _s.FramesWired = true;
        FrameRegistry.Global.Register(FramePhase.Start, 0, static () => FireFrame(FrameStart), "hooks.frame.start", log);
        FrameRegistry.Global.Register(FramePhase.PrePresent, 0, static () => FireFrame(FramePrePresent), "hooks.frame.prepresent", log);
        FrameRegistry.Global.Register(FramePhase.PostPresent, 0, static () => FireFrame(FramePostPresent), "hooks.frame.postpresent", log);
    }

    internal static bool Closed => _s.Closed;

    /// <summary>Has anything hooked <paramref name="point"/>: a seam with nothing on it skips building its context.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Hooked(int point)
    {
        if ((uint)point >= (uint)_s.Count) return false;
        Point p = _s.Points[point];
        return p.Befores != 0 || p.Afters != 0 || p.Replace.Fn != null;
    }

    /// <summary>Runs the BEFOREs, then the REPLACE; true when the seam must not do its own work (a BEFORE said skip,
    /// or a REPLACE stood in). A skip also skips the REPLACE.</summary>
    internal static bool Before(int point, void* ctx)
    {
        if ((uint)point >= (uint)_s.Count) return false;
        Point p = _s.Points[point];
        for (int i = 0; i < p.Befores; i++)
            if (p.Before[i].Fn(p.Before[i].User, ctx) == VerdictSkip) return true;
        if (p.Replace.Fn == null) return false;
        p.Replace.Fn(p.Replace.User, ctx);
        return true;
    }

    /// <summary>Runs the AFTERs, in registration order.</summary>
    internal static void After(int point, void* ctx)
    {
        if ((uint)point >= (uint)_s.Count) return;
        Point p = _s.Points[point];
        for (int i = 0; i < p.Afters; i++) p.After[i].Fn(p.After[i].User, ctx);
    }

    /// <summary>For the self-check: empties every point, drops the declared ones and reopens registration, so the suite
    /// never touches what a live session holds. Refused once the frame points are wired.</summary>
    internal static bool ResetForSelfCheck()
    {
        if (_s.FramesWired) return false;
        for (int i = 0; i < _s.Count; i++)
        {
            Point p = _s.Points[i];
            p.Befores = p.Afters = 0;
            Array.Clear(p.Before);
            Array.Clear(p.After);
            p.Replace = default;
        }
        int keep = Builtins.Length;
        for (int i = 0; i < _s.Count; i++) if (_s.Points[i].Host) keep = i + 1;   // CX's own points keep their ids
        _s.Count = keep;
        _s.Closed = false;
        return true;
    }

    /// <summary>The frame points' context: the frame number and its delta in seconds.</summary>
    internal struct FrameCtx
    {
        public ulong Frame;
        public double Dt;
    }

    private sealed class FrameClockState
    {
        public ulong Frame;
        public long Last;
        public double Dt;
    }

    private static readonly FrameClockState _clock = new();

    private static void FireFrame(int point)
    {
        if (point == FrameStart)
        {
            long now = System.Diagnostics.Stopwatch.GetTimestamp();
            _clock.Frame++;
            if (_clock.Last == 0) _clock.Last = now;
            _clock.Dt = (now - _clock.Last) / (double)System.Diagnostics.Stopwatch.Frequency;
            _clock.Last = now;
        }
        if (!Hooked(point)) return;
        FrameCtx ctx = new() { Frame = _clock.Frame, Dt = _clock.Dt };
        _ = Before(point, &ctx);   // a frame has no work of its own to skip
        After(point, &ctx);
    }
}
