using System;
using System.Collections.Generic;
using System.Threading;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>The cx.texture seam's share of the load path (<see cref="CX.Services.Plugins.Host.TextureHost"/>): the upscale and
/// derived-map jobs' fields, queue, worker thread, per-frame drain and landing. Kept out of <c>TexRegistry.Load.cs</c> so
/// upstream merges meet one call per hook.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>The cell each slot was keyed under: the Rust table keeps its own copy and gives none back, and a derived
    /// map's job reads it to know which map to build.</summary>
    private static readonly int[] _cell = new int[MaxSlots];

    /// <summary>Upstream's reset reload (in <c>ApplyResets</c>), kept as the fork's own copy so the upscale reload can share
    /// it without changing upstream's loop.</summary>
    private static bool ReloadLocked(int i)
    {
        NativeReset o = default;
        cxrs_tex_reset_slot(_tbl, i, &o);
        if (o.Retired != 0) { CleanupRetiredSlotLocked(i, queueResources: true); return false; }
        if (o.Reloaded == 0) return false;
        if (_handle[i] != 0) { _dyingHandles.Enqueue(_handle[i]); _handle[i] = 0; }
        if (_name[i] != 0) { _graveyard.Enqueue(_name[i]); _name[i] = 0; }
        _preview[i] = false;
        _streamMask.Watch[i] = 0;
        ResetImageProperties(i);
        SyncSlotLocked(i);
        if (o.EnqueueWaiting != 0) lock (_gate) _waiting.Enqueue(i);
        NoteCovChangedLocked(i);
        SyncTableLocked();
        BumpInvalidateLocked();
        MarkDependents(i);
        _maskWatch[i] = true;
        return true;
    }

    private sealed partial class Job
    {
        /// <summary><see cref="Data"/> is a plain native allocation (a plugin's rebuilt chain), not a prepared DDS buffer.</summary>
        public bool Native;
        /// <summary>An upscale upgrade: <see cref="UpSource"/> is the original chain it rebuilds, and its upload replaces the
        /// slot's finished image once.</summary>
        public bool Upgrade;
        /// <summary>A derived normal map's slot (<see cref="NormalCell"/>): decoded by <see cref="DecodeNormal"/>.</summary>
        public bool Normal;
        /// <summary>...and its derived height map (<see cref="HeightCell"/>), built alongside.</summary>
        public bool Height;
        /// <summary>...or its derived roughness map (<see cref="RoughCell"/>).</summary>
        public bool Rough;
        public byte[]? UpSource;
        public ulong UpKey;
        /// <summary>The plugin's variant the job is rebuilt under (the offer's, then what was made), and whether the offer
        /// was asked yet: once per job.</summary>
        public ulong UpVariant;
        public bool UpAsked;
        /// <summary>What the upgrade did, for cx.log.</summary>
        public string? UpNote;
        public DdsReader.Fmt UpFmt;
    }

    /// <summary>The plugin's background upgrades: a job no other queue is waiting behind, and its finished uploads.
    /// Never counted in <see cref="InFlight"/>, so no loading screen waits on one.</summary>
    private static readonly Queue<Job> _inUp = new(), _outUp = new();
    /// <summary>Upgrades said on cx.log so far, and how many are said before it goes quiet.</summary>
    private sealed class UpLog { public int Count; }
    private static readonly UpLog _upLog = new();
    private const int UpgradeLogCap = 25;

    /// <summary>Marks a fresh job as an upgrade or derived-map job by what slot <paramref name="i"/> holds.</summary>
    private static void OfferUp(Job j, int i)
    {
        j.Native = false; j.Upgrade = false; j.UpSource = null; j.UpAsked = false; j.UpVariant = 0;
        j.Normal = _cell[i] is NormalCell or HeightCell or RoughCell;
        j.Height = _cell[i] == HeightCell;
        j.Rough = _cell[i] == RoughCell;
    }

    /// <summary>Starts the thread the upgrade and derived-map jobs run on.</summary>
    private static void StartUpWorker()
    {
        // the plugin's rebuilds on a thread of their own: one can wait on the GPU for seconds, and a load worker held
        // by one left the UI's own textures queued behind it
        new Thread(static () =>
        {
            while (true)
            {
                Job j;
                lock (_gate)
                {
                    while (_inUp.Count == 0) Monitor.Wait(_gate);
                    j = _inUp.Dequeue();
                }
                try { if (j.Normal) NormalWork(j); else UpgradeWork(j); }
                catch (Exception e) { j.Why = $"{e.GetType().Name}: {e.Message}"; }
                lock (_gate) _outUp.Enqueue(j);
            }
        }) { IsBackground = true, Name = "cx-tex-up", Priority = ThreadPriority.BelowNormal }.Start();
    }

    /// <summary>Files one finished upscale upgrade a frame, behind everything a load is waiting on.</summary>
    private static void DrainUpgrade()
    {
        Job? up = null;
        lock (_gate) if (_outUp.Count > 0) up = _outUp.Dequeue();
        if (up != null)
        {
            try
            {
                // the first few outcomes, and every distinct failure, on cx.log: an upgrade that never lands is invisible otherwise
                if (up.Why != null) { if (LoudOnce("upgrade:" + up.Why)) _log?.Always($"TexRegistry: the rebuild of \"{up.Resref}\" failed -- {up.Why}"); }
                else
                {
                    if (_upLog.Count++ < UpgradeLogCap) _log?.Always($"TexRegistry: \"{up.Resref}\" {up.UpNote}");
                    Finish(up);
                }
            }
            finally { Recycle(up); }
        }
    }

    /// <summary>Clears slot <paramref name="id"/>'s finished image so an upgrade can land in its place; false when the
    /// upgrade was dropped instead. Under <c>_lock</c>.</summary>
    private static bool TakeUpgradeSlotLocked(TexId id, uint name, ulong handle)
    {
        int at = id.Index;
        if (!Valid(id)) { _graveyard.Enqueue(name); DropValue(handle); return false; }
        if (_name[at] != 0 && !_preview[at])
        {
            // the upscaled image takes the finished one's place once, through the reload's reset so its bytes leave
            // the budget; a slot gone idle keeps what it has
            if (cxrs_tex_slot_state(_tbl, at) != (byte)TexState.Resident) { _graveyard.Enqueue(name); DropValue(handle); return false; }
            NativeReset r = default;
            cxrs_tex_reset_slot(_tbl, at, &r);
            if (r.Retired != 0) { CleanupRetiredSlotLocked(at, queueResources: true); _graveyard.Enqueue(name); DropValue(handle); return false; }
            if (_handle[at] != 0) { _dyingHandles.Enqueue(_handle[at]); _handle[at] = 0; }
            if (_name[at] != 0) { _graveyard.Enqueue(_name[at]); _name[at] = 0; }
            cxrs_tex_set_pend(_tbl, at, PendNone);
        }
        return true;
    }
}
