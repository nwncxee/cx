using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using CX.Framework;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>One file of <see cref="OracleHost"/>'s: what a locate answers for its name and what a worker makes of it.</summary>
    private sealed class OracleFile
    {
        public byte Source = KindErf;
        public ushort Type = DdsResType;
        /// <summary>Moves when the script puts another file under the name.</summary>
        public uint Version = 1;
        public int Side = 256;
        public long Bytes = 1 << 16;
        /// <summary>Bytes of the preview tail, 0 for a file that has none.</summary>
        public long Tail;
        public TexCoverage Cov = TexCoverage.Opaque;
        public string? Txi;
        /// <summary>Reads that find the store locked before one succeeds.</summary>
        public int Busy;
        /// <summary>Why the file cannot be decoded, null for a good one.</summary>
        public string? Bad;
        public ushort Layers;
    }

    /// <summary>The registry as <see cref="TexOracle"/> drives and reads it: a table of its own from empty, files and a
    /// device that answer from memory, a clock the script steps, and no worker but the script. Everything it borrows goes
    /// back at <see cref="Dispose"/>.</summary>
    private sealed class OracleHost : IDisposable
    {
        internal readonly Dictionary<string, OracleFile> Files = new(StringComparer.OrdinalIgnoreCase);
        internal readonly OracleDevice Gpu;
        internal readonly Clock Clock = Clock.Stepped();
        /// <summary>Models the budget may evict, each a call that lets its textures go.</summary>
        internal readonly Queue<Action> Models = new();
        private readonly List<Job> _held = [];
        private readonly List<Action> _back = [];
        private readonly Dictionary<int, string> _slots = [];
        private readonly Action<string> _say;
        private string _booked = "";
        private long[] _counted = [];
        private readonly nint _parts;

        internal OracleHost(Action<string> say)
        {
            _say = say;
            Gpu = new OracleDevice(say);
            lock (_gate) _stand.ByHand = true;
            _back.Add(static () => { lock (_gate) { _stand.ByHand = false; System.Threading.Monitor.PulseAll(_gate); } });
            Quieted quiet = Quiet();
            _back.Add(quiet.Dispose);
            _stand.Device = Gpu;
            _stand.Locate = Locate;
            _stand.Decode = Decode;
            _stand.Ticks = () => Gpu.Now;
            _stand.EvictModel = () => { if (Models.Count == 0) return false; say("evicts a model"); Models.Dequeue()(); return true; };
            _back.Add(static () => { _stand.Device = null; _stand.Locate = null; _stand.Decode = null; _stand.Ticks = null; _stand.EvictModel = null; });
            Clock was = UseRetryClock(Clock);
            _back.Add(() => UseRetryClock(was));
            bool hold = LightmapBake.Hold, preview = Renderer.TexPreview.V;
            LightmapBake.Hold = false; Renderer.TexPreview.V = true;
            _back.Add(() => { LightmapBake.Hold = hold; Renderer.TexPreview.V = preview; });
            TexBudgetInputs budget = TexBudget.Inputs;
            long over = TexBudget.OverBytes;
            _back.Add(() => { TexBudget.BeginPeriod(budget); TexBudget.NoteOver(over); });
            _parts = SceneDb.Parts.FreshForCheck();
            _back.Add(() => SceneDb.Parts.PutBackForCheck(_parts));
            Borrow();
            Budget(1 << 20);
        }

        public void Dispose()
        {
            for (int k = _back.Count - 1; k >= 0; k--) _back[k]();
        }

        /// <summary>The table, every column and every queue put aside and emptied, to go back at the end.</summary>
        private void Borrow()
        {
            IntPtr was = cxrs_tex_table_clone(_tbl), fresh = cxrs_tex_table_new();
            cxrs_tex_table_restore(_tbl, fresh);
            cxrs_tex_table_free(fresh);
            _back.Add(() => { cxrs_tex_table_restore(_tbl, was); cxrs_tex_table_free(was); SyncTableLocked(); });
            Aside(_gen); Aside(_state); Aside(_kind); Aside(_requestedKind); Aside(_name); Aside(_handle); Aside(_resref);
            Aside(_cov); Aside(_holes); Aside(_graded); Aside(_pltLayers); Aside(_mean); Aside(_meanOk); Aside(_bumpyShiny); Aside(_envMap);
            Aside(_clamp); Aside(_nearest); Aside(_mipmap); Aside(_samplerWish); Aside(_samplerOverrides); Aside(_cuts); Aside(_preview);
            Aside(_resetSource); Aside(_maskWatch); Aside(_streamMask.Watch); Aside(_txiBlend); Aside(_txiDecal); Aside(_cycle); Aside(_artState.Slots);
            Aside(_busyRetry.Attempts); Aside(_busyRetry.Scheduled); Aside(_busyRetry.Urgent); Aside(_urg.Queued);
            Aside(_src.Loc); Aside(_src.LooseStamp); Aside(_src.Raw); Aside(_tally.Refs); Aside(_depHead);
            Array.Fill(_depHead, -1);
            Aside(_in); Aside(_out); Aside(_inFast); Aside(_outFast); Aside(_urg.In); Aside(_urg.Out); Aside(_waiting); Aside(_landed);
            Aside(_reminted); Aside(_samplerQ); Aside(_graveyard); Aside(_dyingHandles);
            Aside(_busyRetry.Pending); Aside(_cycling); Aside(_covState.Slots); Aside(_streamMask.Changed);
            Aside(_resetNames); Aside(_covState.Dedup); Aside(_streamMask.Dedup); Aside(_depDedup.Seen); Aside(_loudOnce);
            var cubes = new Dictionary<string, bool>(_cubeCache.ByName);
            _cubeCache.ByName.Clear();
            _back.Add(() => { _cubeCache.ByName.Clear(); foreach ((string k, bool v) in cubes) _cubeCache.ByName[k] = v; });
            DepDedupState d = _depDedup;
            (int[] Part, int[] Next, int Free, int Used) deps = (d.Part, d.Next, d.Free, d.Used);
            (d.Part, d.Next, d.Free, d.Used) = (new int[InitialDeps], new int[InitialDeps], -1, 0);
            _back.Add(() => (d.Part, d.Next, d.Free, d.Used) = deps);
            var pending = new Dictionary<uint, AsyncPendingTex>(_async.Pending);
            _async.Pending.Clear();
            (uint Tag, int Count) lane = (_async.NextTag, _async.Count);
            (_async.NextTag, _async.Count) = (1, 0);
            _back.Add(() => { _async.Pending.Clear(); foreach ((uint k, AsyncPendingTex v) in pending) _async.Pending[k] = v; (_async.NextTag, _async.Count) = lane; });
            (int P, int F, int U, long O, long Of, long Ou, bool Y, bool Yf, bool C, bool M) flow =
                (_pending, _fastPending, _urg.Pending, _outState.Bytes, _outFastState.Bytes, _urg.OutBytes, _outState.Yielded, _outFastState.Yielded, _covState.Full, _maskLanded.Landed);
            (_pending, _fastPending, _urg.Pending, _outState.Bytes, _outFastState.Bytes, _urg.OutBytes, _outState.Yielded, _outFastState.Yielded, _covState.Full, _maskLanded.Landed) = default((int, int, int, long, long, long, bool, bool, bool, bool));
            _back.Add(() => (_pending, _fastPending, _urg.Pending, _outState.Bytes, _outFastState.Bytes, _urg.OutBytes, _outState.Yielded, _outFastState.Yielded, _covState.Full, _maskLanded.Landed) = flow);
            var counters = (_acquires, _hits, _uploads, _failed, _evicted, _reloads, _marks, _full, _mints, _previews, _samplerAsks, _samplerDone,
                            _covUnknown, _bumpyShinySeen, _envMapSeen, _depOverflow, _depRefused, _handlesDropped, _urg.UrgentPromotions, _urg.SyncLoads, _cycleSteps, _cycleLast);
            _cycleLast = 0;
            _back.Add(() => (_acquires, _hits, _uploads, _failed, _evicted, _reloads, _marks, _full, _mints, _previews, _samplerAsks, _samplerDone,
                             _covUnknown, _bumpyShinySeen, _envMapSeen, _depOverflow, _depRefused, _handlesDropped, _urg.UrgentPromotions, _urg.SyncLoads, _cycleSteps, _cycleLast) = counters);
            lock (_lock) SyncTableLocked();
            _counted = Counts();
        }

        private void Aside<T>(T[] column)
        {
            var was = (T[])column.Clone();
            Array.Clear(column);
            _back.Add(() => was.CopyTo(column, 0));
        }

        private void Aside<T>(Queue<T> queue)
        {
            T[] was = queue.ToArray();
            queue.Clear();
            _back.Add(() => { queue.Clear(); foreach (T t in was) queue.Enqueue(t); });
        }

        private void Aside<T>(ICollection<T> list)
        {
            var was = new T[list.Count];
            list.CopyTo(was, 0);
            list.Clear();
            _back.Add(() => { list.Clear(); foreach (T t in was) list.Add(t); });
        }

        // ---- the world outside ----

        private bool Locate(string resref, ushort? resType, bool raw, out TexLocation loc, out TexKind found, out string? why)
        {
            loc = default; found = TexKind.Plain; why = null;
            bool txi = resType == TextFontLoad.ResTxi;
            if (!Files.TryGetValue(resref, out OracleFile? f) || (txi && f.Txi == null)) { why = txi ? null : "no such file"; return false; }
            if (resType == PltResType && f.Type != PltResType) { why = "no PLT resource of that name"; return false; }
            found = f.Type == PltResType ? TexKind.Plt : TexKind.Plain;
            loc = new TexLocation(f.Source, f.Version, resref, 0, (int)f.Bytes, (int)f.Bytes, false, txi ? TextFontLoad.ResTxi : f.Type);
            return true;
        }

        private string? Decode(Job j)
        {
            OracleFile f = Files[j.Resref];
            if (f.Busy > 0) { f.Busy--; j.Why = "the store was locked"; j.Retry = true; j.AutoRetry = true; return null; }
            if (f.Bad != null) { j.Why = f.Bad; return null; }
            j.Tail = j.Fast && !j.Urgent && f.Tail > 0;
            j.W = j.H = j.Tail ? PreviewSide : f.Side;
            j.Levels = Levels(j.W, j.H);
            j.Bytes = j.Tail ? f.Tail : f.Bytes;
            j.Compressed = f.Type == DdsResType; j.GenMips = f.Type == TgaResType; j.Channels = 4;
            j.Cov = f.Cov; j.PltLayers = f.Layers;
            (j.CovHoles, j.CovGraded) = f.Cov switch { TexCoverage.Cutout => ((byte)90, (byte)3), TexCoverage.Blended => ((byte)10, (byte)200), _ => ((byte)0, (byte)0) };
            j.CovWhy = "the script says so";
            j.Mean = new System.Numerics.Vector3(f.Version / 8f); j.MeanOk = f.Type != PltResType;
            string? txi = j.TxiLoc.IsNull ? null : f.Txi;
            if (txi != null && txi.Contains("numx", StringComparison.Ordinal)) { j.FullW = f.Side; j.Pixels = new byte[f.Side * f.Side * 4]; }
            return txi;
        }

        /// <summary>Another file under <paramref name="resref"/>'s name.</summary>
        internal void Put(string resref, OracleFile f)
        {
            if (Files.TryGetValue(resref, out OracleFile? was)) f.Version = was.Version + 1;
            Files[resref] = f;
        }

        internal void Budget(int mib) => TexBudget.BeginPeriod(new TexBudgetInputs(mib, 0, 0));

        // ---- the workers, by hand ----

        /// <summary>A worker takes up to <paramref name="n"/> jobs and does them; they wait in its hands for <see cref="Back"/>.</summary>
        internal void Take(int n)
        {
            var took = new List<string>();
            for (; n > 0; n--)
            {
                Job? j;
                lock (_gate) j = TakeJob();
                if (j == null) break;
                RunJob(j);
                _held.Add(j);
                took.Add($"{(j.Urgent ? "urgent " : j.Fast ? "fast " : "")}{j.Slot}.{j.Gen & 0xFFF}{(j.Skipped ? " skipped" : j.Why != null ? " failed" : j.Tail ? " preview" : "")}");
            }
            _say($"takes {List(took)}");
        }

        /// <summary>The jobs in hand go back, the last one first with <paramref name="reversed"/>.</summary>
        internal void Back(bool reversed = false)
        {
            if (reversed) _held.Reverse();
            foreach (Job j in _held) HandBack(j);
            _held.Clear();
        }

        internal void Work(int n = 1000) { Take(n); Back(); }

        // ---- what is read back ----

        internal static string Id(TexId id) => id.IsNull ? "null" : $"{id.Index}.{id.Gen}";
        internal static string Handle(ulong h) => h == 0 ? "0" : $"h{h - OracleDevice.HandleBase}";

        /// <summary>What a draw is answered for <paramref name="id"/>.</summary>
        internal static string Draw(TexId id)
            => $"{Id(id)} {(Valid(id) ? "valid" : "dead")} {StateOf(id)} {(Resident(id) ? "resident " : "")}{(TryDrawable(id, out uint n, out ulong h) ? $"draws {n} {Handle(h)}" : "draws the stand-in")}"
             + $" {Coverage(id)} {KindOf(id)}{(Final(id) ? " final" : "")}{(TryMean(id, out System.Numerics.Vector3 m) ? $" mean {F(m.X)}" : "")}";

        private static string F(float v) => v.ToString("0.####", CultureInfo.InvariantCulture);

        /// <summary>Every slot whose words moved since the last call; past a dozen, how many and a digest of them.</summary>
        internal string Slots(StringBuilder? said)
        {
            var moved = new List<string>();
            int high = cxrs_tex_high(_tbl);
            for (int i = 1; i < high; i++)
            {
                string now = Slot(i);
                if (_slots.TryGetValue(i, out string? was) && was == now) continue;
                _slots[i] = now;
                moved.Add(now);
            }
            foreach (string m in moved) said?.Append("    ").Append(m).Append('\n');
            return moved.Count == 0 ? "-" : moved.Count <= 12 ? string.Join("; ", moved) : $"{moved.Count} slots {Digest(string.Join('\n', moved))}: {moved[0]}; .. {moved[^1]}";
        }

        private static string Slot(int i)
        {
            var s = new StringBuilder();
            TexState st = _state[i];
            s.Append(CultureInfo.InvariantCulture, $"{i}.{_gen[i]} {st}");
            if ((byte)st != cxrs_tex_slot_state(_tbl, i) || _gen[i] != cxrs_tex_slot_gen(_tbl, i)) s.Append(" MIRROR DISAGREES");
            void If(bool on, string what) { if (on) s.Append(' ').Append(what); }
            if (st != TexState.Free)
            {
                s.Append(CultureInfo.InvariantCulture, $" \"{_resref[i]}\" {_requestedKind[i]}>{_kind[i]} refs {cxrs_tex_slot_refs(_tbl, i)} pend {cxrs_tex_get_pend(_tbl, i)} rev {cxrs_tex_slot_revision(_tbl, i)} bytes {cxrs_tex_slot_bytes(_tbl, i)}");
                If(_name[i] != 0, $"name {_name[i]}");
                If(_handle[i] != 0, Handle(_handle[i]));
                If(_preview[i], "preview");
                If(cxrs_tex_slot_detached(_tbl, i) != 0, "detached");
                If(_cov[i] != TexCoverage.Unknown, $"{_cov[i]} {_holes[i]}/{_graded[i]}");
                If(_pltLayers[i] != 0, $"layers {_pltLayers[i]:x}");
                If(_meanOk[i], $"mean {F(_mean[i].X)}");
                If(_bumpyShiny[i], "bumpy"); If(_envMap[i], "env"); If(_cuts[i], "cuts");
                If(_clamp[i], "clamp"); If(_nearest[i], "nearest"); If(!_mipmap[i], "nomip"); If(_samplerWish[i], "wish");
                If(_samplerOverrides[i] != 0, $"set {(byte)_samplerOverrides[i]}");
                If(_txiBlend[i] != 0, $"blend {_txiBlend[i]}"); If(_txiDecal[i], "decal");
                If(_resetSource[i], "reset"); If(_maskWatch[i], "watched"); If(_streamMask.Watch[i] != 0, $"stream {_streamMask.Watch[i]}");
                If(_cycle[i] != null, $"cell {_cycle[i]?.Frame}");
                If(!_src.Loc[i].IsNull, $"from {_src.Loc[i].Kind}:{_src.Loc[i].ResType}:{_src.Loc[i].TableId}");
            }
            If(_urg.Queued[i], "urgent");
            If(_busyRetry.Attempts[i] != 0, $"tries {_busyRetry.Attempts[i]}"); If(_busyRetry.Scheduled[i], "scheduled"); If(_busyRetry.Urgent[i], "scheduled-urgent");
            var deps = new List<string>();
            for (int e = _depHead[i]; e >= 0; e = _depDedup.Next[e]) deps.Add(_depDedup.Part[e].ToString(CultureInfo.InvariantCulture));
            If(deps.Count > 0, $"parts {List(deps)}");
            return s.ToString();
        }

        /// <summary>The table's sums and every queue in its order, when they moved; then what each counter and serial moved by,
        /// and the parts marked.</summary>
        internal string Books()
        {
            var b = new StringBuilder();
            b.Append(CultureInfo.InvariantCulture, $"live {cxrs_tex_live(_tbl)} high {cxrs_tex_high(_tbl)} idle {cxrs_tex_idle_head(_tbl)}..{cxrs_tex_idle_tail(_tbl)}"
                + $" bytes {cxrs_tex_resident_bytes(_tbl)}+{cxrs_tex_idle_bytes(_tbl)} peak {cxrs_tex_peak_bytes(_tbl)} over {TexBudget.OverBytes} evicted models {TexBudget.ModelsEvicted}");
            void Q<T>(string name, IEnumerable<T> of, Func<T, string> say)
            {
                var all = new List<string>();
                foreach (T t in of) all.Add(say(t));
                if (all.Count > 0) b.Append("; ").Append(name).Append(' ').Append(List(all));
            }
            static string J(Job j) => $"{j.Slot}.{j.Gen & 0xFFF}r{j.Revision}";
            Q("in", _in, J); Q("fast in", _inFast, J); Q("urgent in", _urg.In, J);
            Q("out", _out, J); Q("fast out", _outFast, J); Q("urgent out", _urg.Out, J);
            if (_pending + _fastPending + _urg.Pending > 0) b.Append(CultureInfo.InvariantCulture, $"; pending {_pending}+{_fastPending}+{_urg.Pending}");
            if (_outState.Bytes + _outFastState.Bytes + _urg.OutBytes > 0) b.Append(CultureInfo.InvariantCulture, $"; out bytes {_outState.Bytes}+{_outFastState.Bytes}+{_urg.OutBytes}");
            if (_outState.Yielded || _outFastState.Yielded) b.Append(CultureInfo.InvariantCulture, $"; yielded {(_outState.Yielded ? "full" : "")}{(_outFastState.Yielded ? "fast" : "")}");
            Q("moving", _async.Pending, p => $"t{p.Key}={p.Value.Slot}.{p.Value.Id.Gen}r{p.Value.Revision}");
            Q("waiting", _waiting, i => $"{i}"); Q("landed", _landed, l => $"{Id(l.Id)}r{l.Revision}{(l.Why != null ? " failed" : l.Preview ? " preview" : "")} {l.Name}");
            Q("reminted", _reminted, i => $"{i}"); Q("sampler", _samplerQ, i => $"{i}");
            Q("graves", _graveyard, n => $"{n}"); Q("dying", _dyingHandles, Handle);
            Q("busy", _busyRetry.Pending, e => $"{Id(e.Id)}r{e.Revision}@{e.DueMs}");
            Q("cycling", _cycling, i => $"{i}"); Q("resets", _resetNames, n => n);
            Q("coverage", _covState.Slots, i => $"{i}"); if (_covState.Full) b.Append("; coverage all");
            Q("masks", _streamMask.Changed, Id); if (_maskLanded.Landed) b.Append("; a mask landed");
            string now = b.ToString(), out_ = now == _booked ? "" : now;
            _booked = now;
            long[] n2 = Counts();
            for (int k = 0; k < n2.Length; k++)
                if (n2[k] != _counted[k]) out_ += $"{(out_.Length == 0 ? "" : "; ")}{CountNames[k]} {n2[k] - _counted[k]}";
            _counted = n2;
            var marked = new List<string>();
            for (int k = 0; k < SceneDb.Parts.DirtyCount; k++)
                if ((SceneDb.Parts.DirtyAt(SceneDb.Parts.DirtyIndex(k)) & Dirty.Texture) != 0) marked.Add(SceneDb.Parts.DirtyIndex(k).ToString(CultureInfo.InvariantCulture));
            SceneDb.Parts.TakeDirty();
            if (marked.Count > 0) out_ += $"{(out_.Length == 0 ? "" : "; ")}parts marked {List(marked)}";
            return out_.Length == 0 ? "-" : out_;
        }

        private static readonly string[] CountNames =
            ["acquires", "hits", "uploads", "failed", "retired", "reloads", "marks", "refused", "mints", "previews", "sampler asks", "sampler done", "coverage unknown",
             "bumpy seen", "env seen", "parts lost", "parts refused", "handles dropped", "promotions", "sync loads", "table serial", "invalidate serial", "coverage serial"];

        private static long[] Counts() => [_acquires, _hits, _uploads, _failed, _evicted, _reloads, _marks, _full, _mints, _previews, _samplerAsks, _samplerDone, _covUnknown,
            _bumpyShinySeen, _envMapSeen, _depOverflow, _depRefused, _handlesDropped, _urg.UrgentPromotions, _urg.SyncLoads, TableSerial, InvalidateSerial, CoverageSerial];

        internal static string List(List<string> all)
            => all.Count == 0 ? "nothing" : all.Count <= 16 ? string.Join(' ', all) : $"({all.Count}: {string.Join(' ', all.GetRange(0, 3))} .. {all[^1]} {Digest(string.Join(' ', all))})";

        internal static string Digest(string s) => Convert.ToHexStringLower(CX.Framework.Sha256.HashData(Encoding.UTF8.GetBytes(s)))[..8];

        /// <summary>A result as the drain would publish it, under a made name.</summary>
        internal void Arrive(TexId id, uint name, bool preview = false)
        {
            Gpu.Made(name);
            QueueLandForCheck(id, name, 4096, Gpu.HandleOf(name), TexCoverage.Opaque, preview);
        }
    }

    /// <summary>A device that answers from memory and says what it was asked.</summary>
    private sealed class OracleDevice(Action<string> say) : TexDevice
    {
        /// <summary>Handle values no real device mints, so the renderer's records hold none of them.</summary>
        internal const ulong HandleBase = 0x7E57_0000_0000UL;   // not-an-offset: a stand-in handle's base

        private uint _names;
        private readonly HashSet<uint> _has = [];
        private readonly SortedDictionary<uint, uint> _moving = [];
        /// <summary>The time in stopwatch ticks, and what one upload costs in milliseconds.</summary>
        internal long Now = 1;
        internal double UploadMs;
        internal bool Lane, New, NoHandles, Parks, Changed;
        /// <summary>Asks still to refuse: uploads, begins, submits, copies.</summary>
        internal int RefuseUpload, RefuseBegin, RefuseSubmit, RefuseClone, RefuseName;
        internal long Room = long.MaxValue;
        /// <summary>Transfers the next poll finds finished, the newest first with <see cref="NewestFirst"/>.</summary>
        internal int Finishes = int.MaxValue;
        internal bool NewestFirst;

        internal void Made(uint name) => _has.Add(name);
        internal void Advance(double ms) => Now += (long)(ms * System.Diagnostics.Stopwatch.Frequency / 1000.0);
        /// <summary>Everything on it is gone, as after a loss.</summary>
        internal void Lose() { _has.Clear(); _moving.Clear(); New = true; }

        private static bool Spend(ref int n) { if (n <= 0) return false; n--; return true; }

        public override uint NewName() => Spend(ref RefuseName) ? 0 : ++_names;
        public override ulong HandleOf(uint name) => NoHandles || !_has.Contains(name) ? 0 : HandleBase + name;
        public override bool Has(uint name) => _has.Contains(name);
        /// <summary>A record may still hold a handle that is queued, so an image goes only after its handle has.</summary>
        public override void Forget(uint name)
            => say($"forgets {name}{(_has.Remove(name) ? "" : " it never had")}{(_dyingHandles.Contains(HandleBase + name) ? " before its handle" : "")}");

        public override bool Clone(uint from, uint to, bool clamp, bool nearest, bool mip)
        {
            bool ok = !Spend(ref RefuseClone) && _has.Contains(from);
            say($"copies {from} to {to}{(clamp ? " clamp" : "")}{(nearest ? " nearest" : "")}{(mip ? "" : " nomip")}{(ok ? "" : " and cannot")}");
            if (ok) _has.Add(to);
            return ok;
        }

        public override uint Upload(Job j, out string? why)
        {
            Advance(UploadMs);
            uint n = ++_names;
            why = Spend(ref RefuseUpload) ? "the device refused it" : null;
            say($"uploads {n} for {j.Slot}.{j.Gen & 0xFFF}{Sampler(j)}{(why == null ? "" : " and refuses")}");
            if (why != null) return 0;
            _has.Add(n);
            return n;
        }

        private static string Sampler(Job j) => $"{(j.Clamp ? " clamp" : "")}{(j.Nearest ? " nearest" : "")}{(j.Mip ? "" : " nomip")}";

        public override bool HasTransfer => Lane;
        public override bool Renewed() { bool was = New; New = false; return was; }
        public override bool HasRoom(long bytes) => bytes <= Room;

        public override string? Begin(Job j, uint name, uint tag, out bool parked, out bool noStaging)
        {
            Advance(UploadMs);
            parked = Parks; noStaging = !Parks && j.Bytes > Room;
            string? why = Spend(ref RefuseBegin) ? "the device refused to stage it" : null;
            say($"stages {name} for {j.Slot}.{j.Gen & 0xFFF} as t{tag}{Sampler(j)}{(noStaging ? " with no room" : why != null ? " and refuses" : parked ? " and parks it" : "")}");
            if (noStaging || why != null) return why;
            if (parked) { _has.Add(name); return null; }
            Room -= j.Bytes;
            _moving[tag] = name;
            return null;
        }

        public override int Poll(List<uint> tags)
        {
            var all = new List<uint>(_moving.Keys);
            if (NewestFirst) all.Reverse();
            tags.AddRange(all.GetRange(0, Math.Min(Finishes, all.Count)));
            return tags.Count;
        }

        public override void Submit(List<uint> refused)
        {
            if (_moving.Count > 0 && Spend(ref RefuseSubmit)) { refused.AddRange(_moving.Keys); say("takes no transfer"); }
        }

        public override bool Complete(uint tag)
        {
            if (!_moving.Remove(tag, out uint name)) return false;
            say($"seats {name} from t{tag}{(Changed ? " and cannot" : "")}");
            if (Changed) return false;
            _has.Add(name);
            return true;
        }

        public override void Abandon(uint tag) { if (_moving.Remove(tag)) say($"drops t{tag}"); }
        public override void DropTransfers() { _moving.Clear(); }
    }
}
