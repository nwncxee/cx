using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The draw seats as <see cref="SeatOracle"/> reads them: every column a seat has, the books of the table, its
    /// lists in their order, the draw order and the two grids' answers. The first <see cref="Window"/> rows are put aside
    /// and blank while it is held, and go back at <see cref="Dispose"/>.</summary>
    internal sealed class SeatsForCheck : IDisposable
    {
        /// <summary>Rows that are put aside and read. A scene that fills the table goes past them and says what it saw by hand.</summary>
        private const int Window = 4096;

        /// <summary>Floats are recorded to this fraction, as <see cref="SceneOracle"/> records them.</summary>
        private const float Steps = 4096f;

        /// <summary>How a column's bytes are read: whole numbers of the element's size, words as they are, or floats.</summary>
        private enum As { Int, Bits, Float, Gate }

        private delegate Span<byte> Reach(int first, int rows);
        private sealed record Column(string Name, As As, int Row, int Size, int Blank, Reach At);

        private readonly List<Column> _columns = [];
        private readonly List<byte[]> _aside = [];
        private readonly Dictionary<string, string> _was = new(StringComparer.Ordinal);
        private readonly DbSnapshot _table = DbTableSnapshot();
        private readonly long[] _from;
        private readonly int _enrolled = _enrollGen, _reclassified = _dbReclassSlots;
        private readonly int[] _into = new int[MaxOwned];

        /// <summary>Columns named like a seat's that <see cref="Declare"/> neither lists nor leaves out by name.</summary>
        internal readonly List<string> Unclaimed = [];

        internal SeatsForCheck()
        {
            if (_ownLive != 0) throw new InvalidOperationException($"a suite before this one left {_ownLive} seats taken");
            SeatTable.CountForCheck(default);
            Declare();
            foreach (Column c in _columns)
            {
                Span<byte> head = c.At(0, Window);
                _aside.Add(head.ToArray());
                head.Fill((byte)c.Blank);
            }
            AreaGrid.Begin();
            DbGrid.Reset();
            ResetSphereDirty();
            for (int k = 0; k < 2; k++) { TakeCullSphereDirty(out _, out _, out _); TakeCastSphereDirty(out _, out _); }
            ResetCasterTouched();
            _contentSpill.LastFreeSerial = -1;
            _ = _churn.Note();
            _from = Clocks();
        }

        public void Dispose()
        {
            DbTableRestore(_table);
            _dbReclassSlots = _reclassified;
            for (int k = 0; k < _columns.Count; k++) _aside[k].CopyTo(_columns[k].At(0, Window));
            AreaGrid.Begin();
            DbGrid.Reset();
            ResetCasterTouched();
        }

        /// <summary>Every column of a seat, by how it reads. What the pose, the motion vectors and the chart keep beside a
        /// seat is theirs, and is named here so that a column nobody thought of fails the check.</summary>
        private void Declare()
        {
            Add(nameof(_oDbPart), _oDbPart); Add(nameof(_oDbRecipe), _oDbRecipe);
            Add(nameof(_oEntry), _oEntry, As.Int); Add(nameof(_oTri), _oTri, As.Int); Add(nameof(_oNode), _oNode, As.Int);
            Add(nameof(_oItem), _oItem, As.Int); Add(nameof(_oPrim), _oPrim, As.Int); Add(nameof(_oVao), _oVao, As.Int);
            Add(nameof(_oLodBit), _oLodBit, As.Int); Add(nameof(_oRotBits), _oRotBits, As.Int);
            Add(nameof(_oCos), _oCos, As.Float); Add(nameof(_oSin), _oSin, As.Float);
            Add(nameof(_oMx), _oMx, As.Int); Add(nameof(_oLit), _oLit, As.Int); Add(nameof(_oTexKey), _oTexKey, As.Int);
            Add(nameof(_oGob), _oGob, As.Int); Add(nameof(_oTileGob), _oTileGob, As.Int); Add(nameof(_oBone), _oBone, As.Int);
            Add(nameof(_oParam), _oParam, As.Bits); Add(nameof(_oSlots), _oSlots, As.Int); Add(nameof(_oFeat), _oFeat, As.Float, perRow: 4);
            Add(nameof(_oCls), _oCls, As.Int); Add(nameof(_oA2c), _oA2c, As.Int); Add(nameof(_oBucket), _oBucket, As.Int);
            Add(nameof(_oSrc), _oSrc, As.Int); Add(nameof(_oDst), _oDst, As.Int); Add(nameof(_oWash), _oWash, As.Int);
            Add(nameof(_oDecal), _oDecal, As.Int); Add(nameof(_oNoCull), _oNoCull, As.Int);
            Add(nameof(_oCx), _oCx, As.Float); Add(nameof(_oCy), _oCy, As.Float); Add(nameof(_oCz), _oCz, As.Float); Add(nameof(_oR), _oR, As.Float);
            Add(nameof(_oBx), _oBx, As.Float); Add(nameof(_oBy), _oBy, As.Float); Add(nameof(_oBz), _oBz, As.Float); Add(nameof(_oBr), _oBr, As.Float);
            Add(nameof(_oBox), _oBox, As.Float); Add(nameof(_oTile), _oTile, As.Int); Add(nameof(_oFadeTile), _oFadeTile, As.Int);
            Add(nameof(_oDangly), _oDangly, As.Int); Add(nameof(_oFading), _oFading, As.Int); Add(nameof(_oDpAt), _oDpAt, As.Int);
            Add(nameof(_castOk), _castOk, As.Int); Add(nameof(_castFaded), _castFaded, As.Int); Add(nameof(_gate), _gate, As.Gate);
            Add(nameof(_recTexStamp), _recTexStamp, As.Int); Add(nameof(_recSlotMask), _recSlotMask, As.Int);
            Add(nameof(_dBox), _dBox, As.Float); Add(nameof(_dSph), _dSph, As.Float); Add(nameof(_dCastSph), _dCastSph, As.Float);
            Add(nameof(_dCastSlack), _dCastSlack, As.Float); Add(nameof(_dData), _dData, As.Float);
            string[] others = [nameof(_oDpBase), nameof(_oDpN), nameof(_oDanglyMovedAt), nameof(_oDanglyAcc)];
            foreach (FieldInfo f in typeof(AlloyRenderer).GetFields(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic))
                if (f.Name.Length > 2 && f.Name.StartsWith("_o", StringComparison.Ordinal) && char.IsUpper(f.Name[2])
                    && !others.Contains(f.Name) && !_columns.Exists(c => c.Name == f.Name)) Unclaimed.Add(f.Name);
        }

        private void Add<T>(string name, Col<T> column, As how) where T : unmanaged
            => _columns.Add(new(name, how, sizeof(T), sizeof(T), 0, (first, rows) => MemoryMarshal.AsBytes(column.AsSpan(first, rows))));

        /// <summary>One that only Rust writes: a seat nobody has reads -1 there, and so it does when it is put aside.</summary>
        private void Add(string name, Lent<int> column)
            => _columns.Add(new(name, As.Int, sizeof(int), sizeof(int), -1, (first, rows) => MemoryMarshal.AsBytes(column.Slice(first, rows).ToArray().AsSpan())));

        private void Add<T>(string name, T[] column, As how, int perRow = 1, int blank = 0) where T : unmanaged
            => _columns.Add(new(name, how, perRow * sizeof(T), sizeof(T), blank, (first, rows) => MemoryMarshal.AsBytes(column.AsSpan(first * perRow, rows * perRow))));

        // ---- the rows of a step ----

        /// <summary>The table's own books: how far it reaches, who lives, the free list from its bottom, each clock since the
        /// scene began, each list in its order.</summary>
        internal string Books()
        {
            long[] now = Clocks();
            var s = new StringBuilder();
            s.Append(CultureInfo.InvariantCulture, $"high {_ownCount} live {_ownLive} free {SeatTable.Now.Free}/{SeatTable.Now.Avail} {List(SeatTable.Free.Slice(0, SeatTable.Now.Free))}");
            for (int k = 0; k < now.Length; k++) if (now[k] != _from[k]) s.Append(' ').Append(ClockNames[k]).Append(' ').Append(now[k] - _from[k]);
            Set("palettes", _pltSlots.Slots.AsSpan(0, _pltSlots.Count));
            Set("footprints", _footprintSlots.Slots.AsSpan(0, _footprintSlots.Count));
            Set("spilled", _contentSpill.Slots.AsSpan(0, _contentSpill.Count));
            Set("movers", OrderTable.Seated);
            return s.ToString();
            void Set(string name, ReadOnlySpan<int> of) { if (of.Length > 0) s.Append(", ").Append(name).Append(' ').Append(List(of)); }
        }

        private static readonly string[] ClockNames =
            ["set", "static set", "tile set", "grid gen", "mover gen", "static keys", "casters", "caster list", "tenancy",
             "seated", "released", "no range", "refused", "env", "reclassified", "cast on", "cast off", "static churn", "mover churn", "static fold", "static part"];

        private static long[] Clocks() =>
            [DbSetGen, StaticDbSetGen, StaticTileSetGen, SeatTable.Clock.Still, SeatTable.Clock.Movers, OrderTable.StillKeys, CasterGen, CasterPass.ListVerForCheck, _enrollGen,
             SeatTable.Now.Seated, SeatTable.Now.Released, _dbNoRange, SeatTable.Now.Refused, _dbEnv, _dbReclassSlots, _dbCastOn, _dbCastOff, SeatTable.Now.Still, SeatTable.Now.Movers, DbFeed.StaticFolds, DbFeed.StaticParts];

        /// <summary>Each seat that changed hands or class, in words.</summary>
        internal string Seats()
        {
            var moved = new List<string>();
            for (int i = 0; i < Math.Min(Math.Max(_ownCount, High), Window); i++)
            {
                string key = $"seat {i}", now = Say(i);
                if (_was.GetValueOrDefault(key, $"{i} free") == now) continue;
                _was[key] = now;
                moved.Add(now);
            }
            High = Math.Max(High, _ownCount);
            return Several(moved);
        }

        private int High;

        private static string Say(int i)
        {
            int part = _oDbPart[i], recipe = _oDbRecipe[i];
            if (i >= _ownCount || part < 0) return $"{i} free";
            string of = $"{SceneDb.PartModel[part]?.Name ?? "?"}:{SceneDb.PartNode[part]}";
            string how = $"{(_oLit[i] ? " lit" : "")}{(_oDecal[i] != 0 ? " decal" : "")}{(_oWash[i] != 0 ? $" wash {_oWash[i]}" : "")}{(_castOk[i] ? " casts" : "")}{(_gate[i].RecEnroll == _gate[i].EnrollGen ? "" : " unstaged")}";
            return $"{i} part {part} {of} recipe {recipe} {(AlloyClass)_oCls[i]}{how}{(SceneDb.PartSlot[part] == i ? "" : " NOT ITS PART'S")}";
        }

        /// <summary>A digest of the first rows of every column that moved since the last call, vacated seats' leavings too.</summary>
        internal string Columns(StringBuilder? said, string step)
        {
            var sb = new StringBuilder();
            foreach (Column c in _columns)
            {
                byte[] words = Words(c, null);
                string now = TexRegistry.OracleHost.Digest(Convert.ToHexString(words))[..6];
                if (_was.GetValueOrDefault(c.Name, "") == now) continue;
                _was[c.Name] = now;
                sb.Append(sb.Length == 0 ? "" : " ").Append(c.Name).Append(':').Append(now);
                if (said == null) continue;
                said.Append(step).Append(" / ").Append(c.Name).Append('\n');
                _ = Words(c, said);
            }
            return sb.Length == 0 ? "-" : sb.ToString();
        }

        private byte[] Words(Column c, StringBuilder? said)
        {
            int rows = Math.Min(_ownCount, Window);
            var to = new List<byte>(rows * 8);
            for (int i = 0; i < rows; i++)
            {
                Span<byte> row = c.At(i, 1);
                said?.Append("  ").Append(i).Append(':');
                if (c.As == As.Gate) { Gate(in _gate[i]); said?.Append('\n'); continue; }
                int size = c.As == As.Int ? c.Size : 4;
                for (int at = 0; at < row.Length; at += size)
                {
                    ReadOnlySpan<byte> e = row.Slice(at, size);
                    if (c.As == As.Float) Num(MemoryMarshal.Read<float>(e));
                    else Int(size switch { 1 => e[0], 2 => MemoryMarshal.Read<short>(e), 4 => MemoryMarshal.Read<int>(e), _ => MemoryMarshal.Read<long>(e) });
                }
                said?.Append('\n');
            }
            return [.. to];

            void Int(long v) { for (int k = 0; k < 8; k++) to.Add((byte)(v >> (8 * k))); said?.Append(' ').Append(v); }
            void Num(float f) => Int(!float.IsFinite(f) || MathF.Abs(f) > 1 << 20 ? BitConverter.SingleToInt32Bits(f) : (long)MathF.Round(f * Steps));
            void Gate(in RouteGate g)
            {
                Int(g.EnrollGen == 0 ? 0 : g.EnrollGen - _enrolled); Int(g.RecEnroll == 0 ? 0 : g.RecEnroll - _enrolled);
                // of a record never built the frame says nothing: it is this one only while no suite has drawn any
                Int(g.RecGen == 0 ? 0 : g.RecGen == _recEpoch ? 1 : 2); Int(g.RecGen == 0 || g.RecFrame == _frameSeq ? 1 : 0); Int(g.TexStale ? 1 : 0);
            }
        }

        /// <summary>What a recipe's chain of seats reads from its head, for each recipe whose chain moved.</summary>
        internal string Chains()
        {
            var moved = new List<string>();
            for (int r = 0; r < DrawRecipe.High; r++)
            {
                var chain = new List<int>();
                for (int i = SeatTable.First[r]; i >= 0 && chain.Count <= Window; i = SeatTable.Next[i])
                {
                    if (_oDbRecipe[i] != r || chain.Contains(i)) return $"recipe {r}: SEAT {i} IS IN A CHAIN OF ANOTHER'S";
                    chain.Add(i);
                }
                string key = $"chain {r}", now = List(CollectionsMarshal.AsSpan(chain));
                if (_was.GetValueOrDefault(key, "-") == now) continue;
                _was[key] = now;
                moved.Add($"{r}: {now}");
            }
            return Several(moved);
        }

        /// <summary>The spheres the fold marked, in the order it marked them, for the cull and for the casters; and the slots it
        /// handed the caster list.</summary>
        internal string Marked()
        {
            TakeCullSphereDirty(out ReadOnlySpan<int> prev, out ReadOnlySpan<int> curr, out bool full);
            string cull = $"cull {(full ? "all" : $"{List(curr)} after {List(prev)}")}";
            TakeCastSphereDirty(out ReadOnlySpan<int> cast, out full);
            string all = $"{cull}, casters {(full ? "all" : List(cast))}, touched {(_castTouchedOverflow ? "too many" : List(_castTouched.AsSpan(0, _castTouchedN)))}{(CasterPass.TakeInvalidateForCheck() ? ", shadows baked again" : "")}";
            ResetCasterTouched();
            return all;
        }

        /// <summary>The draw order as the seats' clocks make it: the slots, each class's run, the movers.</summary>
        internal string Order()
        {
            int n = DbOrder();
            var s = new StringBuilder($"{n}: {List(_order.Slice(0, n))}, runs");
            foreach (int c in OrderForCheck.Classes(static c => _clsStart[c] == _clsEnd[c])) s.Append(' ').Append(_clsStart[c]).Append('-').Append(_clsEnd[c]);
            return s.Append(", movers ").Append(List(_dynList.Slice(0, _dynN))).ToString();
        }

        /// <summary>What both grids hold, and what each answers for a few frusta, in the order it answers.</summary>
        internal string Grids()
        {
            var s = new StringBuilder($"objects {DbGrid.Filed} filed {DbGrid.Movers} movers {DbGrid.Unboxed} unboxed in {DbGrid.Occupied} cells, seats {AreaGrid.Filed} filed {AreaGrid.Unboxed} unboxed in {AreaGrid.Occupied}");
            foreach ((string name, CullPlane[] planes, float slack) in Views)
            {
                int from = 0;
                s.Append("; ").Append(name).Append(": objects ").Append(List(_into.AsSpan(0, DbGrid.Query(planes, slack, _into, 0))));
                s.Append(" seats ").Append(List(_into.AsSpan(0, AreaGrid.Candidates(planes, slack, _into, ref from))));
            }
            return s.ToString();
        }

        /// <summary>Six planes each: nothing cut, a half-space, the same with slack, and a slab with a floor.</summary>
        internal static readonly (string Name, CullPlane[] Planes, float Slack)[] Views =
        [
            ("all", Six(), 0f),
            ("east", Six(new CullPlane(Vector3.UnitX, -21f)), 0f),
            ("east and a bit", Six(new CullPlane(Vector3.UnitX, -21f)), 9f),
            ("a slab", Six(new CullPlane(Vector3.UnitX, -4f), new CullPlane(-Vector3.UnitX, 18f), new CullPlane(Vector3.Normalize(new Vector3(0f, 1f, 1f)), -6f)), 0.5f),
        ];

        internal static CullPlane[] Six(params CullPlane[] first)
        {
            var all = new CullPlane[6];
            Array.Fill(all, CullPlane.KeepsEverything);
            first.CopyTo(all, 0);
            return all;
        }

        /// <summary>A list by its members, or, past sixteen, by how many there are, a digest, the first two and the last.</summary>
        internal static string List(ReadOnlySpan<int> of)
        {
            if (of.Length == 0) return "-";
            string all = string.Join(' ', of.ToArray());
            return of.Length <= 16 ? all : $"({of.Length} {TexRegistry.OracleHost.Digest(all)[..6]} {of[0]} {of[1]} .. {of[^1]})";
        }

        private static string Several(List<string> moved)
            => moved.Count == 0 ? "-" : moved.Count <= 12 ? string.Join("; ", moved)
             : $"{moved.Count} moved {TexRegistry.OracleHost.Digest(string.Join('\n', moved))}: {moved[0]}; .. {moved[^1]}";
    }

    /// <summary>A bone row for a seat, as the pose hands one out.</summary>
    internal static int BoneForCheck(int slot) { int b = PoseTable.Take(slot); _oBone[slot] = b; return b; }

    /// <summary>The part a seat's columns were written for, -1 for none. The table may name another already.</summary>
    internal static int WrittenForCheck(int slot) => _oTri[slot] == IntPtr.Zero ? -1 : (int)(-2L - _oTri[slot]);

    /// <summary>What a seat keeps of a record: that it was built, that its textures were found, and those a draw waits for.</summary>
    internal static (bool Built, bool Textured, byte Waits) RecordForCheck(int slot)
        => (_gate[slot].RecGen != 0, _recTexStamp[slot] != 0, _stageDep.RegMask[slot]);

    /// <summary>Gives a seat a record that was drawn while one of its textures was late.</summary>
    internal static void DrawnForCheck(int slot) => (_gate[slot].RecGen, _recTexStamp[slot], _stageDep.RegMask[slot]) = (1, 1, 2);

    /// <summary>Whether the seat's record was built for who sits there now.</summary>
    internal static bool StagedForCheck(int slot) => slot >= 0 && _gate[slot].RecEnroll == _gate[slot].EnrollGen;

    /// <summary>The next seat's place when every seat past <paramref name="live"/> is spoken for: the count alone, which is what the
    /// table refuses on. Returns what it was.</summary>
    internal static int LiveForCheck(int live)
    {
        SeatTable.Counts n = SeatTable.CountsNow;
        (int was, n.Live) = (n.Live, live);
        SeatTable.CountForCheck(n);
        return was;
    }

    /// <summary>The table's high-water mark as a check wants it.</summary>
    private static void OwnCountForCheck(int high)
    {
        SeatTable.Counts n = SeatTable.CountsNow;
        n.High = high;
        SeatTable.CountForCheck(n);
    }
}
