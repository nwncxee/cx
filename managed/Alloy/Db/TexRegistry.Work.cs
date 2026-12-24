using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

/// <summary>The queues between the game thread, the decode workers and the drain (<c>cx_core::graphics::tex_work</c>), which
/// name a job by its seat. C# keeps the jobs, whose buffers it decodes into, and the words a result comes with.</summary>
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
    }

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
        public bool EnvMap, Preview, Failed, Retry, AutoRetry;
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

    // Every call below is made under _gate. None waits or calls back.
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_room();
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_wait(TexId id, uint revision);
    [DllImport("cxrs"), SuppressGCTransition] private static extern TexId cxrs_work_next_waiting();
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_offer(Ticket* ticket);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_next_landed(LandedRow* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern TexId cxrs_work_next_reminted();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_in_flight();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_fast_in_flight();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_start(int hold, Ticket* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_hand_back(Ticket* ticket);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_begin_drain(int hold, int transfers, long start, long budget);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_ready(Lane lane, long now, WorkReady* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_take(Lane lane, long now, Ticket* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_publish(LandedRow* landed);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_remint(TexId id);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_work_next_tag();
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_moves(uint tag, MovingRow* moving);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_moved(uint tag, MovingRow* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_work_drop_moving();
    [DllImport("cxrs")] private static extern void cxrs_work_device_lost();
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_next_dropped();

    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_work_next_dropped_job();

    /// <summary>What the workers wait on, and the lock of everything in this file. Taken after <see cref="_lock"/>, never
    /// before, and never held over a call to the device, the resource tables or a decode.</summary>
    private static readonly object _gate = new();

    /// <summary>Every job there is, by its seat, and the ones nothing holds.</summary>
    private sealed class JobSeats
    {
        public readonly List<Job> All = [];
        public readonly Stack<Job> Free = new();
    }
    private static readonly JobSeats _jobs = new();

    /// <summary>The words that go with a queued result, and what the debug line says of an image in transfer.</summary>
    private readonly record struct Words(string? Why, string? CovWhy, string? BumpyShinyTarget, string? Resref = null, int W = 0, int H = 0, int Levels = 0);

    private sealed class NoteSeats
    {
        public readonly List<Words> All = [];
        public readonly Stack<int> Free = new();
    }
    private static readonly NoteSeats _notes = new();

    /// <summary>Caller holds <see cref="_gate"/>.</summary>
    private static int SeatNote(in Words note)
    {
        if (note == default) return -1;
        if (!_notes.Free.TryPop(out int at)) { at = _notes.All.Count; _notes.All.Add(default); }
        _notes.All[at] = note;
        return at;
    }

    /// <summary>The note back out of its seat. Caller holds <see cref="_gate"/>.</summary>
    private static Words TakeNote(int at)
    {
        if (at < 0) return default;
        Words note = _notes.All[at];
        _notes.All[at] = default;
        _notes.Free.Push(at);
        return note;
    }

    /// <summary>Lets go of the notes of results and of the jobs the queues dropped. Caller holds <see cref="_gate"/>.</summary>
    private static void SweepDropped()
    {
        for (int seat; (seat = cxrs_work_next_dropped_job()) >= 0;) Recycle(_jobs.All[seat]);
        for (int at; (at = cxrs_work_next_dropped()) >= 0;) TakeNote(at);
    }

    private static LandedRow RowOf(in Landed l, int note) => new()
    {
        Handle = l.Handle, Bytes = l.Bytes, Id = l.Id, Revision = l.Revision, Name = l.Name, Note = note, PltLayers = l.PltLayers, Cov = l.Cov,
        Holes = l.Holes, Graded = l.Graded, EnvMap = l.EnvMap, Preview = l.Preview, Failed = l.Why != null, Retry = l.Retry, AutoRetry = l.AutoRetry,
    };

    private static Landed LandedOf(in LandedRow r, in Words n)
        => new(r.Id, r.Revision, r.Name, r.Handle, r.Bytes, r.Cov, n.BumpyShinyTarget, r.EnvMap, n.Why, r.Preview, n.CovWhy, r.Retry, r.PltLayers,
               r.Holes, r.Graded, r.AutoRetry);

    private static void Publish(in Landed l)
    {
        lock (_gate)
        {
            LandedRow row = RowOf(l, SeatNote(new Words(l.Why, l.CovWhy, l.BumpyShinyTarget)));
            cxrs_work_publish(&row);
        }
    }

    private static bool NextLanded(out Landed l)
    {
        lock (_gate)
        {
            LandedRow row;
            bool any = cxrs_work_next_landed(&row) != 0;
            l = any ? LandedOf(row, TakeNote(row.Note)) : default;
            return any;
        }
    }

    /// <summary>An upload the device goes on moving under <paramref name="tag"/>, and what it will have come to.</summary>
    private static void Moves(uint tag, in Landed result, Job j)
    {
        lock (_gate)
        {
            var row = new MovingRow
            {
                Result = RowOf(result, SeatNote(new Words(null, result.CovWhy, result.BumpyShinyTarget, j.Resref, j.W, j.H, j.Levels))),
                Mean = j.Mean, MeanOk = j.MeanOk ? 1 : 0,
            };
            cxrs_work_moves(tag, &row);
        }
    }

    /// <summary>The upload <paramref name="tag"/> names, out of the queue; false when it was dropped.</summary>
    private static bool Moved(uint tag, out Landed result, out Words note, out MovingRow row)
    {
        lock (_gate)
        {
            MovingRow r;
            bool any = cxrs_work_moved(tag, &r) != 0;
            row = any ? r : default;
            note = any ? TakeNote(r.Result.Note) : default;
            result = any ? LandedOf(r.Result, note) : default;
            return any;
        }
    }

    /// <summary>Slot <paramref name="i"/> waits for a place among the whole images. Caller holds <see cref="_lock"/>.</summary>
    private static void Waits(int i)
    {
        lock (_gate) cxrs_work_wait(TexId.Make(i, _gen[i]), _revision[i]);
    }

    private static Lane LaneOf(Job j) => j.Urgent ? Lane.Urgent : j.Fast ? Lane.Fast : Lane.Full;

    private static Ticket TicketOf(Job j) => new() { Bytes = j.Bytes, QueueBytes = j.QueueBytes, Id = j.Id, Revision = j.Revision, Job = j.Seat, Device = j.Device, Lane = LaneOf(j) };

    /// <summary>Textures on their way in: being read and decoded, transferring asynchronously, or waiting for a place. The
    /// streaming bar's texture term; 0 once an area has settled.</summary>
    internal static int InFlight { get { lock (_gate) return cxrs_work_in_flight(); } }

    /// <summary>Fast-queue textures still decoding/uploading or waiting to be filed.</summary>
    internal static int FastInFlight { get { lock (_gate) return cxrs_work_fast_in_flight(); } }

    private static Job Rent()
    {
        lock (_gate)
        {
            if (_jobs.Free.TryPop(out Job? free)) return free;
            var j = new Job { Seat = _jobs.All.Count };
            _jobs.All.Add(j);
            return j;
        }
    }

    private static void Offer(Job j)
    {
        lock (_gate)
        {
            Ticket t = TicketOf(j);
            cxrs_work_offer(&t);
            System.Threading.Monitor.Pulse(_gate);
        }
    }

    /// <summary>The next job a worker may start, or null. Caller holds <see cref="_gate"/>.</summary>
    private static Job? TakeJob()
    {
        Ticket t;
        if (cxrs_work_start(LightmapBake.Hold ? 1 : 0, &t) == 0) return null;
        Job j = _jobs.All[t.Job];
        j.Device = t.Device;
        return j;
    }

    /// <summary>A worker is done with <paramref name="j"/>: it waits in its lane for the drain, or goes when the device it
    /// was read for is lost.</summary>
    private static void HandBack(Job j)
    {
        lock (_gate)
        {
            Ticket t = TicketOf(j);
            if (cxrs_work_hand_back(&t) == 0) Recycle(j);
        }
    }

    /// <summary>What this drain may still take of <paramref name="lane"/>, uploaded and published; whether there was any.</summary>
    private static bool DrainLane(TexDevice dev, Lane lane, bool useAsync)
    {
        for (bool any = false; ; any = true)
        {
            WorkReady ready;
            long now = Ticks();
            lock (_gate) if (cxrs_work_ready(lane, now, &ready) == 0) return any;
            if (ready.AskRoom != 0 && !dev.HasRoom(ready.Bytes)) return any;
            Job j;
            now = Ticks();
            lock (_gate)
            {
                Ticket t;
                if (cxrs_work_take(lane, now, &t) == 0) return any;
                j = _jobs.All[t.Job];
            }
            try { Finish(j, useAsync); } finally { Recycle(j); }
        }
    }
}
