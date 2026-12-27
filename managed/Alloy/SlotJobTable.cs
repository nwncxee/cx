using System;
using System.Collections.Generic;
using System.Threading;
using CX.Framework;

namespace CX.Alloy;

/// <summary>A background job keyed on an ownership (slot, item), revoked with the world: the lifecycle
/// <see cref="MeshLod"/> and <see cref="MeshChart"/> share. <see cref="Entries"/> is the render thread's alone
/// -- offer, result filing, per-part read and both lifetime edges all run there, so it takes no lock, and
/// <c>_gate</c> guards the three queues and the Rust-verified generation/in-flight counters, which are the
/// whole cross-thread surface.</summary>
internal sealed class SlotJobTable<TJob, TEntry>
    where TJob : class, new()
    where TEntry : struct, ISlotEntry
{
    private readonly struct StampedJob(TJob job, ulong gen, bool tracked)
    {
        public readonly TJob Job = job;
        public readonly ulong Gen = gen;
        public readonly bool Tracked = tracked;
    }

    internal readonly Dictionary<long, TEntry> Entries;
    private readonly Queue<StampedJob> _in = new();
    private readonly PriorityQueue<StampedJob, int>? _inPrio;
    private readonly Func<TJob, int>? _priority;
    private readonly Queue<StampedJob> _out = new();
    private readonly Stack<TJob> _free = new();
    private readonly List<long> _deadBuf = new();
    private readonly object _gate = new();
    private RustSlotQueueCounters _counters;
    private bool _started;

    internal SlotJobTable(int maxEntries, int maxPending, Func<TJob, int>? priority = null)
    {
        int safeEntries = Math.Max(0, maxEntries);
        _counters = RustHost.P19AsyncSlotQueueNew(maxPending);
        Entries = new Dictionary<long, TEntry>(safeEntries);
        _priority = priority;
        if (priority != null) _inPrio = new PriorityQueue<StampedJob, int>((int)_counters.MaxPending);
    }

    private int InCount => _inPrio != null ? _inPrio.Count : _in.Count;

    internal static long KeyOf(int slot, int item) => RustHost.P19AsyncSlotKeyPack(slot, item);

    internal bool Running => _started;

    /// <summary>Start the worker(s) once, from the offering thread. <paramref name="body"/> sees one job at a
    /// time, no GL, no engine memory -- all it reads was copied for it at the offer -- and must catch, since a
    /// throw escaping a background thread kills the process. Several workers run it concurrently and file results
    /// out of offer order, so a body wanting buffers of its own keeps them <c>[ThreadStatic]</c>.</summary>
    internal void Start(string name, Action<TJob> body, int workers = 1)
    {
        if (_started) return;
        _started = true;
        int count = Math.Max(1, workers);
        for (int i = 0; i < count; i++)
            new Thread(() =>
            {
                while (true)
                {
                    StampedJob sj;
                    lock (_gate)
                    {
                        while (InCount == 0) Monitor.Wait(_gate);
                        sj = _inPrio != null ? _inPrio.Dequeue() : _in.Dequeue();
                        if (sj.Tracked) _ = RustHost.P19AsyncSlotQueueClaimWorker(ref _counters);
                    }
                    body(sj.Job);
                    lock (_gate)
                    {
                        // Drop jobs from a pre-Revoke generation immediately so stale work never leaks through TryTake.
                        bool live = sj.Tracked
                            ? RustHost.P19AsyncSlotQueueWorkerFinish(ref _counters, sj.Gen) == RustHost.P19SlotFinishLive
                            : sj.Gen == _counters.Gen;
                        if (live) _out.Enqueue(sj);
                        else _free.Push(sj.Job);
                    }
                }
            }) { IsBackground = true, Name = count == 1 ? name : $"{name}-{i}" }.Start();
    }

    /// <summary>A check's stand-in for the workers: from now on what is offered waits for <see cref="WorkForCheck"/>, or no longer does.</summary>
    internal void ByHandForCheck(bool on) => _started = on;

    /// <summary>Does <paramref name="most"/> of what was offered so far, on the calling thread.</summary>
    internal void WorkForCheck(Action<TJob> body, int most)
    {
        for (; most > 0 && InCount > 0; most--)
        {
            StampedJob sj = _inPrio != null ? _inPrio.Dequeue() : _in.Dequeue();
            if (sj.Tracked) _ = RustHost.P19AsyncSlotQueueClaimWorker(ref _counters);
            body(sj.Job);
            if (sj.Tracked) _ = RustHost.P19AsyncSlotQueueWorkerFinish(ref _counters, sj.Gen);
            _out.Enqueue(sj);
        }
    }

    /// <summary>The queue IS the pending budget: an offer is refused here, before an entry is claimed.</summary>
    internal bool QueueHasRoom { get { lock (_gate) return RustHost.P19AsyncSlotQueueHasRoom(in _counters); } }

    internal TJob Rent()
    {
        lock (_gate) if (_free.Count > 0) return _free.Pop();
        return new TJob();
    }

    /// <summary>Claim the key under this signature and hand the job to the worker. The claim is what stops a
    /// later enrollment offering the same range again.</summary>
    internal void Offer(TJob j, long key, ulong sig)
    {
        TEntry claim = default; claim.Sig = sig;
        Entries[key] = claim;
        lock (_gate)
        {
            bool tracked = RustHost.P19AsyncSlotQueueOffer(ref _counters);
            var sj = new StampedJob(j, _counters.Gen, tracked);
            if (_inPrio != null) _inPrio.Enqueue(sj, _priority!(j));
            else _in.Enqueue(sj);
            Monitor.Pulse(_gate);
        }
    }

    /// <summary>Withdraw only jobs that have not been claimed by a worker. The caller owns
    /// the returned job and must return its input claim and recycle it.</summary>
    internal bool TryWithdraw(out TJob j)
    {
        lock (_gate)
        {
            if (InCount == 0) { j = null!; return false; }
            StampedJob sj = _inPrio != null ? _inPrio.Dequeue() : _in.Dequeue();
            if (sj.Tracked) _ = RustHost.P19AsyncSlotQueueWithdraw(ref _counters);
            j = sj.Job;
            return true;
        }
    }

    /// <summary>One finished job, or false when the worker has nothing more. The caller files it and recycles it.</summary>
    internal bool TryTake(out TJob j)
    {
        lock (_gate)
        {
            while (_out.Count > 0)
            {
                StampedJob sj = _out.Dequeue();
                if (sj.Gen != _counters.Gen)
                {
                    _free.Push(sj.Job);
                    continue;
                }
                if (sj.Tracked) _ = RustHost.P19AsyncSlotQueueTake(ref _counters);
                j = sj.Job;
                return true;
            }
            j = null!;
            return false;
        }
    }

    /// <summary>File a result under its claim. False = <see cref="Revoke"/> wiped the table while the job was in
    /// flight, or a refilled item re-claimed the key under another signature: the result describes a mesh
    /// nobody draws.</summary>
    internal bool File(long key, ulong sig, TEntry e)
    {
        bool has = Entries.TryGetValue(key, out TEntry claim);
        if (!RustHost.P19AsyncSlotFileMatches(has, claim.Sig, sig, 1UL, 1UL)) return false;
        Entries[key] = e;
        return true;
    }

    internal void Recycle(TJob j) { lock (_gate) _free.Push(j); }

    /// <summary>A VDO slot was vacated or re-pointed: every entry keyed on it names geometry that is no longer
    /// there. <paramref name="dropped"/> sees each one before it goes (a static lambda allocates nothing).</summary>
    internal void ForgetSlot(int slot, Action<TEntry>? dropped = null)
    {
        if (Entries.Count == 0) return;
        _deadBuf.Clear();
        foreach (var kv in Entries)
            if (RustHost.P19AsyncSlotKeySlot(kv.Key) == slot) _deadBuf.Add(kv.Key);
        for (int i = 0; i < _deadBuf.Count; i++)
        {
            long k = _deadBuf[i];
            if (dropped != null && Entries.TryGetValue(k, out TEntry e)) dropped(e);
            Entries.Remove(k);
        }
        _deadBuf.Clear();
    }

    /// <summary>The world edge: every key means nothing, and whatever the worker holds or finished goes back to
    /// the free pool unfiled. The worker itself keeps running; the caller's arenas and tallies are its own.</summary>
    internal void Revoke()
    {
        Entries.Clear();
        lock (_gate)
        {
            RustHost.P19AsyncSlotQueueRevoke(ref _counters);
            if (_inPrio != null) while (_inPrio.Count > 0) _free.Push(_inPrio.Dequeue().Job);
            while (_in.Count > 0) _free.Push(_in.Dequeue().Job);
            while (_out.Count > 0) _free.Push(_out.Dequeue().Job);
        }
    }
}

/// <summary>What a <see cref="SlotJobTable{TJob,TEntry}"/> entry must carry: the range's signature at offer
/// time, so a pool item the engine freed and refilled under the same (slot, item) key gets new work instead of
/// the old tenant's result.</summary>
internal interface ISlotEntry
{
    ulong Sig { get; set; }
}
