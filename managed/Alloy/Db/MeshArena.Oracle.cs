using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

public static unsafe partial class MeshArena
{
    /// <summary>The arena as <see cref="ArenaOracle"/> drives and reads it: empty at the start, on a device that answers
    /// from memory, with no LOD thread. Everything it borrows goes back at <see cref="Dispose"/>.</summary>
    internal sealed class OracleHost : IDisposable
    {
        internal OracleDevice Gpu;
        /// <summary>The scene's own names for its ranges, for <see cref="Name"/>.</summary>
        private readonly Dictionary<int, string> _ranges = [];
        private readonly Action<string> _say;
        private readonly ExtenderLog? _wasLog = Log;
        private long[] _counted = [];
        private string _booked = "";

        internal OracleHost(Action<string> say, int? verts, int? indices, int? table)
        {
            _say = say;
            Log = null;
            VertCapOverrideForCheck = verts; IdxCapOverrideForCheck = indices; RangeCapOverrideForCheck = table;
            if (!ResetForCheck()) throw new InvalidOperationException("a scene, or a suite before this one, left a mesh held");
            _ = DynStats();   // a reset keeps its counts
            lock (_gate) VkForget();
            LodByHandForCheck(true);
            DeviceForCheck(Gpu = new OracleDevice(say));
            _counted = Counts();
            _ = Books();
        }

        public void Dispose()
        {
            for (int i = 1; i < HighForCheck; i++)
                for (int r = AtForCheck(i); r >= 0 && RefsOf(r) > 0;) Release(r);
            FrameEdgeForCheck();
            VertCapOverrideForCheck = IdxCapOverrideForCheck = RangeCapOverrideForCheck = null;
            DeviceForCheck(null);
            lock (_gate) VkForget();
            LodByHandForCheck(false);
            ResetForCheck();
            Log = _wasLog;
        }

        /// <summary>Another device in the place of one that was lost.</summary>
        internal void NewDevice() => DeviceForCheck(Gpu = new OracleDevice(_say));

        /// <summary><paramref name="range"/> as the table writes it: its seat and the seat's generation.</summary>
        internal static string Name(int range)
            => range < 0 ? "none" : $"{IndexForCheck(range)}.{GenForCheck(range)}";

        /// <summary>Every range whose words moved since the last step.</summary>
        internal string Ranges(StringBuilder? said)
        {
            var moved = new List<string>();
            int high = HighForCheck;
            for (int i = 1; i < Math.Max(high, _ranges.Count + 1); i++)
            {
                int r = AtForCheck(i);
                string now = r < 0 ? $"{i} free" : Row(r);
                if (_ranges.GetValueOrDefault(i, $"{i} free") == now) continue;
                _ranges[i] = now;
                moved.Add(now);
                said?.Append("    ").Append(now).Append('\n');
            }
            if (moved.Count == 0) return "-";
            return moved.Count <= 8 ? string.Join("; ", moved)
                 : $"{moved.Count} moved {Digest(string.Join("; ", moved))}: {moved[0]}; {moved[1]}; .. {moved[^1]}";
        }

        private string Row(int r)
        {
            var s = new StringBuilder();
            OracleWords w = WordsForCheck(r);
            s.Append(CultureInfo.InvariantCulture, $"{Name(r)} refs {w.Refs} {w.Format} at {w.Base}+{w.Verts} runs {w.First0}+{w.Cnt0}");
            if (w.Cnt1 > 0) s.Append(CultureInfo.InvariantCulture, $" {w.First1}+{w.Cnt1}").Append(w.Gain1 > 0 ? $"~{w.Gain1}" : "");
            else if (w.Cnt2 > 0) s.Append(" -");
            if (w.Cnt2 > 0) s.Append(CultureInfo.InvariantCulture, $" {w.First2}+{w.Cnt2}").Append(w.Gain2 > 0 ? $"~{w.Gain2}" : "");
            if (w.Keys > 0) s.Append(CultureInfo.InvariantCulture, $" keys {w.Keys}");
            if (w.Charted) s.Append(" charted");
            if (w.Offered) s.Append(" offered");
            if (w.Bake) s.Append(" bakes");
            if (w.Static) s.Append(" static");
            s.Append(" box ").Append(Box(w.Min, w.Max, w.Center, w.Radius)).Append(" bytes ").Append(HostBytes(r, w));
            // what a draw reads, where it says other than the record does
            bool draws = Draw(r, 0, out int b0, out nint o0, out int c0, out _);
            LeafLevels(r, out nint o1, out int c1, out byte g1, out nint o2, out int c2, out byte g2);
            Bounds(r, out Vector3 min, out Vector3 max, out Vector3 center, out float radius);
            if (!Runs(r, 0, out int rb, out nint ro, out int rc, out _)) s.Append(" UNPUBLISHED");
            else if (rb != w.Base || ro != (nint)(w.First0 * 2L) || rc != w.Cnt0 || c1 != w.Cnt1 || c2 != w.Cnt2
                     || (c1 > 0 && (o1 != (nint)(w.First1 * 2L) || g1 != w.Gain1)) || (c2 > 0 && (o2 != (nint)(w.First2 * 2L) || g2 != w.Gain2)))
                s.Append(CultureInfo.InvariantCulture, $" PUBLISHED {rb} {ro}+{rc} {o1}+{c1}~{g1} {o2}+{c2}~{g2}");
            string box = Box(min, max, center, radius);
            if (box != Box(w.Min, w.Max, w.Center, w.Radius)) s.Append(" published box ").Append(box);
            if (FormatOf(r) != w.Format || PubFormat(r) != w.Format || SkinnedRange(r) != IsSkinned(w.Format)) s.Append(" PUBLISHED AS ").Append(FormatOf(r));
            if (SigOf(r) != w.Sig) s.Append(" PUBLISHED SIG ").Append(SigOf(r).ToString("x"));
            s.Append(" sig ").Append(w.Sig.ToString("x"));
            if (!draws) s.Append(" not drawn yet");
            else if (b0 != w.Base || o0 != (nint)(w.First0 * 2L) || c0 != w.Cnt0) s.Append(" DRAWN ELSEWHERE");
            s.Append(" device ").Append(Gpu.Holds(r, w));
            return s.ToString();
        }

        private static string Box(Vector3 min, Vector3 max, Vector3 center, float radius)
            => string.Create(CultureInfo.InvariantCulture, $"{min.X:g5},{min.Y:g5},{min.Z:g5}..{max.X:g5},{max.Y:g5},{max.Z:g5}@{center.X:g5},{center.Y:g5},{center.Z:g5}r{radius:g5}");

        private static string HostBytes(int r, in OracleWords w)
        {
            float[] v = []; ushort[] i = [];
            if (!CopyRangeMirror(r, ref v, out int stride, out int nv, ref i, out int ni)) return "none";
            return Digest(v.AsSpan(0, nv * stride), i.AsSpan(0, ni));
        }

        internal static string Digest(ReadOnlySpan<float> v, ReadOnlySpan<ushort> i)
        {
            var all = new byte[v.Length * 4 + i.Length * 2];
            MemoryMarshal.AsBytes(v).CopyTo(all);
            MemoryMarshal.AsBytes(i).CopyTo(all.AsSpan(v.Length * 4));
            return Digest(all);
        }

        internal static string Digest(ReadOnlySpan<byte> b) => Convert.ToHexStringLower(CX.Framework.Sha256.HashData(b))[..8];
        internal static string Digest(string s) => Digest(Encoding.UTF8.GetBytes(s));

        /// <summary>What the arena sums up, when it moved, then what each counter moved by.</summary>
        internal string Books()
        {
            var s = new StringBuilder();
            s.Append(CultureInfo.InvariantCulture, $"meshes {MeshCount} holders {Holders} seats {HighForCheck - 1} placed {PlacedBytes} held {HeldBytes} host {HostBytesForCheck} parked {ParkedForCheck}");
            for (int f = 0; f < Formats; f++)
            {
                (long i, long v) = LiveUsageForCheck((Fmt)f);
                if (f == 0) s.Append(CultureInfo.InvariantCulture, $" live {i}i");
                s.Append(CultureInfo.InvariantCulture, $" {v}");
                if (Resident((Fmt)f)) s.Append('*');
                (int n, long from, long to) = PendingVertexBytesForCheck((Fmt)f);
                if (n > 0) s.Append(CultureInfo.InvariantCulture, $" dirty {n}@{from}..{to}");
            }
            (int spans, long a, long b) = PendingIndexBytesForCheck();
            if (spans > 0) s.Append(CultureInfo.InvariantCulture, $" indices dirty {spans}@{a}..{b}");
            string sums = s.ToString(), said = sums == _booked ? "" : sums;
            _booked = sums;
            long[] now = Counts();
            for (int k = 0; k < now.Length; k++)
                if (now[k] != _counted[k]) said += string.Create(CultureInfo.InvariantCulture, $"; {CountNames[k]} {now[k] - _counted[k]}");
            _counted = now;
            return said.Length == 0 ? "-" : said.TrimStart(';', ' ');
        }

        private static readonly string[] CountNames =
        [
            "epoch", "reclaim epoch", "lod epoch", "static lod epoch", "acquired", "freed", "over-released", "collisions",
            "held past eviction", "welded", "no normals", "unshared", "offers waiting", "dynamic uploads", "dynamic bytes", "dynamic dropped", "dynamic rebuilt",
            "refused empty", "refused verts", "refused section", "refused elements", "refused table", "refused again", "refused block",
        ];
    }

    /// <summary>One range's record, as the row writes it.</summary>
    internal struct OracleWords
    {
        internal int Refs, Base, Verts, First0, Cnt0, First1, Cnt1, First2, Cnt2, Keys;
        internal byte Gain1, Gain2;
        internal bool Charted, Offered, Bake, Static;
        internal Fmt Format;
        internal Vector3 Min, Max, Center;
        internal float Radius;
        internal ulong Sig;
    }

    internal static OracleWords WordsForCheck(int range)
    {
        lock (_gate)
        {
            ref Range r = ref _ranges[range];
            return new OracleWords
            {
                Refs = cxrs_arena_book_refs(_book, range), Base = r.Base, Verts = r.NV,
                First0 = (int)(r.Off0 / 2), Cnt0 = r.Cnt0, First1 = (int)(r.Off1 / 2), Cnt1 = r.Cnt1, First2 = (int)(r.Off2 / 2), Cnt2 = r.Cnt2,
                Keys = r.Keys?.Count ?? 0, Gain1 = r.Gain1, Gain2 = r.Gain2,
                Charted = r.Charted, Offered = r.Offered, Bake = r.Bake, Static = r.StaticUsed, Format = r.Format,
                Min = r.BMin, Max = r.BMax, Center = r.Center, Radius = r.Radius,
                Sig = Sig(cxrs_arena_book_content(_book, range), cxrs_arena_book_gen(_book, range)),
            };
        }
    }

    /// <summary>One past the highest seat ever handed out, and the range in seat <paramref name="index"/>, -1 for none.</summary>
    internal static int HighForCheck { get { lock (_gate) return Math.Max(cxrs_arena_book_high(_book), 1); } }
    /// <inheritdoc cref="HighForCheck"/>
    internal static int AtForCheck(int index) { lock (_gate) return index > 0 && Alive(index) ? index : -1; }
    /// <summary>Bytes the host's copies take.</summary>
    internal static long HostBytesForCheck
    {
        get
        {
            lock (_gate)
            {
                long b = (long)_idx.Mirror.Length * 2;
                foreach (Section s in _sect) b += (long)s.Mirror.Length * 4;
                return b;
            }
        }
    }
    internal static int IndexForCheck(int range) => range;
    internal static uint GenForCheck(int range) { lock (_gate) return cxrs_arena_book_gen(_book, range); }
    internal static int ParkedForCheck { get { lock (_gate) return cxrs_arena_book_flight_parked_len(_book); } }

    private static long[] Counts()
    {
        lock (_gate)
            return
            [
                _epoch, _live.ReclaimEpoch, _lod.Epoch, _lod.StaticEpoch, _acquired, _freed,
                cxrs_arena_book_over_released(_book), cxrs_arena_book_collisions(_book), _heldPastEviction, _weldedFromParse, _noNormals, _unsharedBytes,
                _offer.UnofferedCount, _dynUploads, _dynBytes, cxrs_arena_book_dyn_overflow(_book), _dynLedger.Stale,
                .. Array.ConvertAll(_refusedBy[1..], n => (long)n),
            ];
    }

    /// <summary>A device that keeps what it is sent. Its clock counts submits; the script says when one goes out and
    /// when it has passed.</summary>
    internal sealed class OracleDevice(Action<string> say) : Device
    {
        private readonly Dictionary<uint, byte[]> _bytes = [];
        private readonly List<(long Stamp, Action<int, bool> Fn, int Arg)> _asks = [];
        /// <summary>What each submit still on its way draws.</summary>
        private readonly List<(long Stamp, int Range, ulong Sig, uint Vbo, long V, int VLen, uint Ebo, long I, int ILen)> _drawn = [];
        private uint _next;
        internal long Submitted, Passed, Frames;
        /// <summary>Buffers and uploads to refuse from now on.</summary>
        internal int RefuseBuffers, RefuseUploads;
        /// <summary>Those that go through before the refusals start.</summary>
        internal int BuffersFirst, UploadsFirst;
        internal bool Lost, RefuseAsks, Stalled;
        /// <summary>Uploads are counted and not listed.</summary>
        internal bool Quiet;
        internal int Uploads;

        internal override long Frame => Frames;
        internal override long FreeStamp => Submitted + 1;

        internal override BufferId Create(long bytes, BufferUse use, string label)
        {
            if (Lost || (BuffersFirst-- <= 0 && RefuseBuffers > 0)) { RefuseBuffers--; say($"refuses {label} {bytes}"); return default; }
            _bytes[++_next] = new byte[bytes];
            say($"makes #{_next} {label} {bytes}");
            return new BufferId(_next);
        }

        // The device frees a buffer once the frames in flight have passed, so a draw on its way may still read it.
        internal override void Destroy(BufferId b) { if (!b.IsNull) say($"drops #{b.Value}"); }

        internal override bool Upload(BufferId b, long offset, ReadOnlySpan<byte> bytes)
        {
            if (Lost || (UploadsFirst-- <= 0 && RefuseUploads > 0)) { RefuseUploads--; say($"refuses #{b.Value} {offset}+{bytes.Length}"); return false; }
            Uploads++;
            if (!Quiet) say($"writes #{b.Value} {offset}+{bytes.Length} {OracleHost.Digest(bytes)}");
            byte[] at = _bytes[b.Value];
            // a list on its way reads what it named; only the range itself may be written over by its own owner
            foreach (var d in _drawn)
            {
                if (SigOf(d.Range) == d.Sig) continue;
                if (Changes(at, bytes, offset, b.Value == d.Vbo ? d.V : -1, d.VLen) || Changes(at, bytes, offset, b.Value == d.Ebo ? d.I : -1, d.ILen))
                    say($"WRITES OVER WHAT SUBMIT {d.Stamp} DRAWS");
            }
            bytes.CopyTo(at.AsSpan((int)offset));
            return true;
        }

        private static bool Changes(byte[] at, ReadOnlySpan<byte> bytes, long offset, long from, int len)
        {
            if (from < 0) return false;
            long lo = Math.Max(from, offset), hi = Math.Min(from + len, offset + bytes.Length);
            return lo < hi && !at.AsSpan((int)lo, (int)(hi - lo)).SequenceEqual(bytes.Slice((int)(lo - offset), (int)(hi - lo)));
        }

        internal override void WhenPassed(long stamp, Action<int, bool> fn, int arg)
        {
            say($"is asked for {stamp}");
            if (Lost || RefuseAsks) { fn(arg, false); return; }
            _asks.Add((stamp, fn, arg));
        }

        internal override bool FinishInFlight()
        {
            say(Stalled ? "waits in vain" : Lost ? "is not there to wait for" : "waits for all");
            if (Stalled || Lost) return false;
            Pass(Submitted);
            return true;
        }

        /// <summary>One list goes out, and draws <paramref name="ranges"/> as published.</summary>
        internal void Submit(params ReadOnlySpan<int> ranges)
        {
            Record(ranges);
            Submitted++;
        }

        /// <summary>The list for the next submit draws <paramref name="ranges"/>.</summary>
        internal void Record(params ReadOnlySpan<int> ranges)
        {
            foreach (int r in ranges)
            {
                if (!Draw(r, 0, out int b, out nint off, out int n, out _)) continue;
                OracleWords w = WordsForCheck(r);
                int stride = StrideBytes(w.Format);
                uint vbo = VkVbo(w.Format).Value, ebo = VkEbo.Value;
                _drawn.Add((Submitted + 1, r, SigOf(r), vbo, (long)b * stride, w.Verts * stride, ebo, off, n * 2));
            }
        }

        /// <summary>The GPU is done with every submit through <paramref name="stamp"/>.</summary>
        internal void Pass(long stamp)
        {
            Passed = Math.Max(Passed, Math.Min(stamp, Submitted));
            _drawn.RemoveAll(d => d.Stamp <= Passed);
            for (int k = 0; k < _asks.Count;)
            {
                if (_asks[k].Stamp > Passed) { k++; continue; }
                (_, Action<int, bool> fn, int arg) = _asks[k];
                _asks.RemoveAt(k);
                fn(arg, true);
            }
        }

        /// <summary>The device goes, and answers every ask with "never ran".</summary>
        internal void Lose()
        {
            Lost = true;
            _drawn.Clear();
            var asks = _asks.ToArray();
            _asks.Clear();
            foreach ((_, Action<int, bool> fn, int arg) in asks) fn(arg, false);
        }

        /// <summary>What the device's copy of <paramref name="r"/> is: its own bytes, others, or none yet.</summary>
        internal string Holds(int r, in OracleWords w)
        {
            if (!_bytes.TryGetValue(VkVbo(w.Format).Value, out byte[]? v) || !_bytes.TryGetValue(VkEbo.Value, out byte[]? i)) return "none";
            float[] hv = []; ushort[] hi = [];
            if (!CopyRangeMirror(r, ref hv, out int stride, out int nv, ref hi, out int ni)) return "none";
            long at = (long)w.Base * stride * 4, len = (long)nv * stride * 4, iat = w.First0 * 2L;
            if (at + len > v.Length || iat + ni * 2 > i.Length) return "too short";
            return v.AsSpan((int)at, (int)len).SequenceEqual(MemoryMarshal.AsBytes(hv.AsSpan(0, nv * stride)))
                && i.AsSpan((int)iat, ni * 2).SequenceEqual(MemoryMarshal.AsBytes(hi.AsSpan(0, ni))) ? "same" : "other bytes";
        }
    }
}
