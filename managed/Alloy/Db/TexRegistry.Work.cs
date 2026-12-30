using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

/// <summary>The queues between the game thread, the decode workers and the drain (<c>cx_core::graphics::tex_work</c>), which
/// name a job by its seat. Their lock and the workers that wait at it are Rust's (<c>tex_workers</c>). C# keeps the jobs, whose
/// buffers it decodes into, and the words a result comes with.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>Which lane a job goes through: a visible panel's, a new texture's first pass (<see cref="Job.Fast"/>), or a
    /// whole image's.</summary>
    private enum Lane : byte { Urgent, Fast, Full }

    [StructLayout(LayoutKind.Sequential)]
    private struct Ticket
    {
        public long Bytes, QueueBytes;
        public TexId Id;
        public uint Revision;
        public int Job;
        /// <summary>The device it was offered under, by count: Rust's to write.</summary>
        public uint Device;
        public Lane Lane;
        /// <summary>It reads the NWSync store, which only so many may do at once.</summary>
        public bool Store;
    }

    /// <summary>How far the load of an area is, for its textures: none loads, the game is in its <c>LoadArea</c>, or it is
    /// through with that and textures still wait for a worker.</summary>
    private enum AreaLoad { Settled, Loads, Backlog }

    /// <summary>Textures that wait and none that comes in: how long, whether it is over, and where they are.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Stall { public int Ms, Over, Waiting, InHand, Decoded, Moving; }

    /// <summary><see cref="Landed"/> as the queue holds it, its words under a number.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct LandedRow
    {
        public ulong Handle;
        public long Bytes;
        public TexId Id;
        public uint Revision, Name;
        public int Note;
        public ushort PltLayers;
        public TexCoverage Cov;
        public byte Holes, Graded;
        public bool EnvMap, Preview, Failed;
        public LoadFailure Failure;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MovingRow
    {
        public LandedRow Result;
        public System.Numerics.Vector3 Mean;
        public int MeanOk;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WorkReady { public long Bytes; public int AskRoom; }

    // Every call takes the workers' gate for itself, and none is made while a job is being done. A start and a step are the only
    // ones that call back, with the gate let go of.
    [DllImport("cxrs")] private static extern int cxrs_work_room();
    [DllImport("cxrs")] private static extern void cxrs_work_wait(TexId id, uint revision);
    [DllImport("cxrs")] private static extern TexId cxrs_work_next_waiting();
    [DllImport("cxrs")] private static extern void cxrs_work_offer(Ticket* ticket, int hold);
    [DllImport("cxrs")] private static extern int cxrs_work_next_landed(LandedRow* o);
    [DllImport("cxrs")] private static extern TexId cxrs_work_next_reminted();
    [DllImport("cxrs")] private static extern int cxrs_work_in_flight();
    [DllImport("cxrs")] private static extern int cxrs_work_fast_in_flight();
    [DllImport("cxrs")] private static extern long cxrs_work_filed();
    [DllImport("cxrs")] private static extern long cxrs_work_handed_back();
    [DllImport("cxrs")] private static extern void cxrs_work_prefer(TexId* ids, int n);
    [DllImport("cxrs")] private static extern void cxrs_work_area_loads(int starts);
    [DllImport("cxrs")] private static extern AreaLoad cxrs_work_area();
    [DllImport("cxrs")] private static extern int cxrs_work_stalled(long nowMs, Stall* o);
    [DllImport("cxrs")] private static extern void cxrs_work_has_read(int job);
    [DllImport("cxrs")] private static extern int cxrs_work_start(int hold, Ticket* o);
    [DllImport("cxrs")] private static extern int cxrs_work_hand_back(Ticket* ticket);
    [DllImport("cxrs")] private static extern void cxrs_work_begin_drain(int hold, int transfers, long start, long budget);
    [DllImport("cxrs")] private static extern int cxrs_work_ready(Lane lane, long now, WorkReady* o);
    [DllImport("cxrs")] private static extern int cxrs_work_take(Lane lane, long now, Ticket* o);
    [DllImport("cxrs")] private static extern void cxrs_work_publish(LandedRow* landed);
    [DllImport("cxrs")] private static extern void cxrs_work_remint(TexId id);
    [DllImport("cxrs")] private static extern uint cxrs_work_next_tag();
    [DllImport("cxrs")] private static extern void cxrs_work_moves(uint tag, MovingRow* moving);
    [DllImport("cxrs")] private static extern int cxrs_work_moved(uint tag, MovingRow* o);
    [DllImport("cxrs")] private static extern void cxrs_work_drop_moving();
    [DllImport("cxrs")] private static extern void cxrs_work_device_lost();
    [DllImport("cxrs")] private static extern int cxrs_work_next_dropped();
    [DllImport("cxrs")] private static extern int cxrs_work_next_dropped_job();
    [DllImport("cxrs")] private static extern int cxrs_work_rent();
    [DllImport("cxrs")] private static extern void cxrs_work_give_back(int seat);
    [DllImport("cxrs")] private static extern int cxrs_tex_workers_start(int n, delegate* unmanaged<Ticket*, void> run, delegate* unmanaged<int, void> drop);
    [DllImport("cxrs")] private static extern void cxrs_tex_workers_by_hand(int on);
    [DllImport("cxrs")] private static extern void cxrs_tex_workers_wake();

    /// <summary>Every job there is, by its seat. Only the thread that rents adds one, and publishes a longer list whole, so a
    /// worker finds the job it was given a seat of in whichever list it sees.</summary>
    private sealed class JobSeats
    {
        private Job?[] _all = new Job?[64];

        public Job this[int seat] => System.Threading.Volatile.Read(ref _all)[seat]!;

        public Job Take(int seat)
        {
            Job?[] all = _all;
            if (seat >= all.Length)
            {
                Array.Resize(ref all, Math.Max(seat + 1, all.Length * 2));
                System.Threading.Volatile.Write(ref _all, all);
            }
            return all[seat] ??= new Job { Seat = seat };
        }
    }
    private static readonly JobSeats _jobs = new();

    /// <summary>The words that go with a queued result, and what the debug line says of an image in transfer.</summary>
    private readonly record struct Words(string? Why, string? CovWhy, string? BumpyShinyTarget, string? EnvMapName, string? Resref = null, int W = 0, int H = 0, int Levels = 0);

    /// <summary>Those words, by number. The game thread's.</summary>
    private sealed class NoteSeats
    {
        public readonly List<Words> All = [];
        public readonly Stack<int> Free = new();
    }
    private static readonly NoteSeats _notes = new();

    private static int SeatNote(in Words note)
    {
        if (note == default) return -1;
        if (!_notes.Free.TryPop(out int at)) { at = _notes.All.Count; _notes.All.Add(default); }
        _notes.All[at] = note;
        return at;
    }

    /// <summary>The note back out of its seat.</summary>
    private static Words TakeNote(int at)
    {
        if (at < 0) return default;
        Words note = _notes.All[at];
        _notes.All[at] = default;
        _notes.Free.Push(at);
        return note;
    }

    /// <summary>Lets go of the notes of results and of the jobs the queues dropped.</summary>
    private static void SweepDropped()
    {
        for (int seat; (seat = cxrs_work_next_dropped_job()) >= 0;) Recycle(_jobs[seat]);
        for (int at; (at = cxrs_work_next_dropped()) >= 0;) TakeNote(at);
    }

    private static LandedRow RowOf(in Landed l, int note) => new()
    {
        Handle = l.Handle, Bytes = l.Bytes, Id = l.Id, Revision = l.Revision, Name = l.Name, Note = note, PltLayers = l.PltLayers, Cov = l.Cov,
        Holes = l.Holes, Graded = l.Graded, EnvMap = l.EnvMap, Preview = l.Preview, Failed = l.Why != null, Failure = l.Failure,
    };

    private static Landed LandedOf(in LandedRow r, in Words n)
        => new(r.Id, r.Revision, r.Name, r.Handle, r.Bytes, r.Cov, n.BumpyShinyTarget, r.EnvMap, n.Why, r.Preview, n.CovWhy, r.Failure, r.PltLayers,
               r.Holes, r.Graded, n.EnvMapName);

    private static void Publish(in Landed l)
    {
        LandedRow row = RowOf(l, SeatNote(new Words(l.Why, l.CovWhy, l.BumpyShinyTarget, l.EnvMapName)));
        cxrs_work_publish(&row);
    }

    private static bool NextLanded(out Landed l)
    {
        LandedRow row;
        bool any = cxrs_work_next_landed(&row) != 0;
        l = any ? LandedOf(row, TakeNote(row.Note)) : default;
        return any;
    }

    /// <summary>An upload the device goes on moving under <paramref name="tag"/>, and what it will have come to.</summary>
    private static void Moves(uint tag, in Landed result, Job j)
    {
        var row = new MovingRow
        {
            Result = RowOf(result, SeatNote(new Words(null, result.CovWhy, result.BumpyShinyTarget, result.EnvMapName, j.Resref, j.W, j.H, j.Levels))),
            Mean = j.Mean, MeanOk = j.MeanOk ? 1 : 0,
        };
        cxrs_work_moves(tag, &row);
    }

    /// <summary>The upload <paramref name="tag"/> names, out of the queue; false when it was dropped.</summary>
    private static bool Moved(uint tag, out Landed result, out Words note, out MovingRow row)
    {
        MovingRow r;
        bool any = cxrs_work_moved(tag, &r) != 0;
        row = any ? r : default;
        note = any ? TakeNote(r.Result.Note) : default;
        result = any ? LandedOf(r.Result, note) : default;
        return any;
    }

    /// <summary>Slot <paramref name="i"/> waits for a place among the whole images.</summary>
    private static void Waits(int i)
    {
        cxrs_work_wait(TexId.Make(i, _gen[i]), _revision[i]);
    }

    private static Lane LaneOf(Job j) => j.Urgent ? Lane.Urgent : j.Fast ? Lane.Fast : Lane.Full;

    private static Ticket TicketOf(Job j) => new()
    {
        Bytes = j.Bytes, QueueBytes = j.QueueBytes, Id = j.Id, Revision = j.Revision, Job = j.Seat, Device = j.Device, Lane = LaneOf(j),
        Store = ReadsStore(j),
    };

    private static bool ReadsStore(Job j) => j.Loc.Kind == KindNwSync || j.TxiLoc.Kind == KindNwSync || j.RawLoc.Kind == KindNwSync;

    /// <summary>Textures on their way in: being read and decoded, transferring asynchronously, or waiting for a place. The
    /// streaming bar's texture term; 0 once an area has settled.</summary>
    internal static int InFlight => cxrs_work_in_flight();

    /// <summary>Fast-queue textures still decoding/uploading or waiting to be filed.</summary>
    internal static int FastInFlight => cxrs_work_fast_in_flight();

    /// <summary>Results filed since the start, landed or failed.</summary>
    internal static long Filed => cxrs_work_filed();

    /// <summary>Textures the workers were through with since the start, uploaded or not.</summary>
    internal static long HandedBack => cxrs_work_handed_back();

    /// <summary>The whole images of <paramref name="ids"/> are the next to load.</summary>
    internal static void Prefer(ReadOnlySpan<TexId> ids)
    {
        fixed (TexId* at = ids) cxrs_work_prefer(at, ids.Length);
    }

    /// <summary>The game starts to load an area, or has loaded it. From the first until no texture waits for a worker any more
    /// they are read as fast as the disk goes, and not one at a time. Game thread.</summary>
    internal static void AreaLoads(bool starts) => cxrs_work_area_loads(starts ? 1 : 0);

    /// <summary>The game is in its <c>LoadArea</c>, or its loading screen is held: it draws next to nothing.</summary>
    internal static bool UnderLoadingScreen => LightmapBake.Hold || cxrs_work_area() == AreaLoad.Loads;

    /// <summary>As <see cref="UnderLoadingScreen"/>, and on until no texture of the area waits for a worker any more.</summary>
    internal static bool Loading => LightmapBake.Hold || cxrs_work_area() != AreaLoad.Settled;

    /// <summary>WORKER: the job in <paramref name="seat"/> has its bytes out of the NWSync store, and another may read.</summary>
    internal static void HasRead(int seat) => cxrs_work_has_read(seat);

    /// <summary>One line when textures wait and none has come in for three seconds, with what is in the way, and one when they
    /// come again.</summary>
    private static void SayStall()
    {
        Stall s;
        if (cxrs_work_stalled(_clk.Clock.NowMs, &s) == 0) return;
        _log?.Always(s.Over != 0
            ? $"TexRegistry: textures come in again after {s.Ms / 1000.0:F1} s"
            : $"TexRegistry: no texture has come in for {s.Ms / 1000.0:F1} s -- {s.Waiting} wait for a worker, {s.InHand} are being read or decoded, "
              + $"{s.Decoded} wait for the device, {s.Moving} are on their way to it; {NwSyncReader.InTheWay()}");
    }

    private static Job Rent() => _jobs.Take(cxrs_work_rent());

    private static void Offer(Job j)
    {
        Ticket t = TicketOf(j);
        cxrs_work_offer(&t, LightmapBake.Hold ? 1 : 0);
    }

    /// <summary>The next job a worker may start, for a script that is one; null for none.</summary>
    private static Job? TakeJob()
    {
        Ticket t;
        return cxrs_work_start(LightmapBake.Hold ? 1 : 0, &t) == 0 ? null : JobOf(t);
    }

    private static Job JobOf(in Ticket t)
    {
        Job j = _jobs[t.Job];
        j.Device = t.Device;
        return j;
    }

    /// <summary>A script is done with <paramref name="j"/>, as a worker is: it waits in its lane for the drain, or goes when the
    /// device it was read for is lost.</summary>
    private static void HandBack(Job j)
    {
        Ticket t = TicketOf(j);
        if (cxrs_work_hand_back(&t) == 0) Recycle(j);
    }

    /// <summary>WORKER: the job of <paramref name="t"/>, read and decoded, and what it came to. Nothing is thrown out of here.</summary>
    [UnmanagedCallersOnly]
    private static void DoJob(Ticket* t)
    {
        Job j = JobOf(*t);
        RunJob(j);
        *t = TicketOf(j);
    }

    /// <summary>WORKER: the job in <paramref name="seat"/> is nobody's any more.</summary>
    [UnmanagedCallersOnly]
    private static void DropJob(int seat) => Recycle(_jobs[seat]);

    /// <summary>What this drain may still take of <paramref name="lane"/>, uploaded and published; whether there was any.</summary>
    private static bool DrainLane(TexDevice dev, Lane lane, bool useAsync)
    {
        for (bool any = false; ; any = true)
        {
            WorkReady ready;
            long now = Ticks();
            if (cxrs_work_ready(lane, now, &ready) == 0) return any;
            if (ready.AskRoom != 0 && !dev.HasRoom(ready.Bytes)) return any;
            now = Ticks();
            Ticket t;
            if (cxrs_work_take(lane, now, &t) == 0) return any;
            Job j = _jobs[t.Job];
            try { Finish(j, useAsync); } finally { Recycle(j); }
        }
    }
}
