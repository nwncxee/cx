using System.Runtime.CompilerServices;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>Named seams inside CX that native plugins hook (sdk/cx_plugin.h <c>on</c>): each point runs its BEFORE
/// callbacks, then its one REPLACE instead of the work, then its AFTERs. Registration closes when plugin init ends,
/// so <see cref="Before"/> and <see cref="After"/> read fixed arrays: no lock, no allocation on a hot seam.</summary>
internal static unsafe class HookPoints
{
    /// <summary>sdk/cx_plugin.h <c>CxPhase</c>.</summary>
    internal const int PhaseBefore = 0, PhaseAfter = 1, PhaseReplace = 2;
    /// <summary>sdk/cx_plugin.h <c>CxVerdict.CX_SKIP</c>.</summary>
    internal const int VerdictSkip = 1;
    /// <summary>The most points (built-in and plugin-declared) and the most callbacks one point holds per phase.</summary>
    internal const int MaxPoints = 128, MaxPerPhase = 16;

    // Built-in points, in the order Builtins names them; their ids never move, so a seam names them as constants.
    internal const int FrameStart = 0, FramePrePresent = 1, FramePostPresent = 2, AreaLoaded = 3;
    /// <summary>The built-in points' names, the strings a plugin passes to <c>on</c>.</summary>
    internal static readonly string[] Builtins = ["frame.start", "frame.prepresent", "frame.postpresent", "area.loaded"];

    /// <summary>One registered callback: the plugin's function and the pointer it asked to get back.</summary>
    private struct Callback
    {
        public delegate* unmanaged[Cdecl]<void*, void*, int> Fn;
        public void* User;
    }

    /// <summary>One point's callbacks. Arrays sized once, counts grown only while registration is open.</summary>
    private sealed class Point
    {
        public readonly string Name;
        /// <summary>A point CX itself fires: a plugin may hook it but never fire it.</summary>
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
        public bool Closed;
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

    /// <summary>Declares <paramref name="name"/> as a new point; its id, or -1 when taken, full or closed.</summary>
    internal static int Declare(string name) => Declare(name, host: false);

    /// <summary>Declares a point CX fires from a seam of its own (a <see cref="IPluginHostService"/> does this before
    /// any plugin loads); its id, or -1. Declaring the same host point twice returns the first id.</summary>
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

    /// <summary>A point a plugin may fire: declared, and not one CX fires itself.</summary>
    internal static bool PluginFires(int point) => (uint)point < (uint)_s.Count && !_s.Points[point].Host;

    /// <summary>Adds a callback; 0, or a negative reason: -1 unknown point, -2 bad phase, -3 full, -4 replace
    /// taken, -5 closed.</summary>
    internal static int On(int point, int phase, delegate* unmanaged[Cdecl]<void*, void*, int> fn, void* user)
    {
        if (_s.Closed) return -5;
        if ((uint)point >= (uint)_s.Count || fn == null) return -1;
        Point p = _s.Points[point];
        var cb = new Callback { Fn = fn, User = user };
        switch (phase)
        {
            case PhaseBefore:
                if (p.Befores == MaxPerPhase) return -3;
                p.Before[p.Befores++] = cb;
                return 0;
            case PhaseAfter:
                if (p.Afters == MaxPerPhase) return -3;
                p.After[p.Afters++] = cb;
                return 0;
            case PhaseReplace:
                if (p.Replace.Fn != null) return -4;
                p.Replace = cb;
                return 0;
            default:
                return -2;
        }
    }

    /// <summary>Ends registration: from here on the arrays are read-only and the fire paths need no lock.</summary>
    internal static void Close() => _s.Closed = true;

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

    /// <summary>A line per point that holds anything, for <c>/plugins</c>.</summary>
    internal static List<string> Describe()
    {
        var lines = new List<string>();
        for (int i = 0; i < _s.Count; i++)
        {
            Point p = _s.Points[i];
            if (Hooked(i)) lines.Add($"{p.Name}: {p.Befores} before, {(p.Replace.Fn != null ? "replaced" : "no replace")}, {p.Afters} after");
        }
        return lines;
    }

    /// <summary>For the self-check: a private registry state, so the suite never touches the live points.</summary>
    internal static void ResetForSelfCheck()
    {
        for (int i = 0; i < _s.Count; i++)
        {
            Point p = _s.Points[i];
            p.Befores = p.Afters = 0;
            p.Replace = default;
        }
        int keep = Builtins.Length;
        for (int i = 0; i < _s.Count; i++) if (_s.Points[i].Host) keep = i + 1;   // CX's own points keep their ids
        _s.Count = keep;
        _s.Closed = false;
    }

    /// <summary>Wires the frame points to the frame walk; their context is the frame number and its delta.</summary>
    internal static void RegisterFrames(ExtenderLog log)
    {
        FrameRegistry.Global.Register(FramePhase.Start, 0, static () => FireFrame(FrameStart), "plugins.frame.start", log);
        FrameRegistry.Global.Register(FramePhase.PrePresent, 0, static () => FireFrame(FramePrePresent), "plugins.frame.prepresent", log);
        FrameRegistry.Global.Register(FramePhase.PostPresent, 0, static () => FireFrame(FramePostPresent), "plugins.frame.postpresent", log);
    }

    /// <summary>sdk/cx_plugin.h <c>CxFrameCtx</c>.</summary>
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
        Before(point, &ctx);
        After(point, &ctx);
    }
}
