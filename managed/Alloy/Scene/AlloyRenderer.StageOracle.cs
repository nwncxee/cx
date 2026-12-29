using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Who stages a pass of <see cref="StageForCheck"/>: the main thread alone, chunks of it one after the other as
    /// the pool's workers take them, in either order, or the pool itself.</summary>
    internal enum StagedBy { Main, Chunks, ChunksBackwards, Pool }

    /// <summary>What a colour pass stages for the seats, as <see cref="StageOracle"/> reads it: every word a record, a batch row,
    /// a palette lane or a colour row has, what each pass marks for the GPU, and what the GPU would hold after it. The first
    /// <see cref="Window"/> seats are put aside and blank while it is held, and go back at <see cref="Dispose"/>.</summary>
    internal sealed partial class StageForCheck : IDisposable
    {
        private const int Window = 4096, Chunks = 4, FirstFrame = 4096;
        private const float Steps = 4096f;

        /// <summary>How a column's words are read: as they are, as whole fractions, as names of textures, or as frames ago.</summary>
        private enum As { Bits, Steps, Names, Frames, Serial }

        private sealed record Column(string Name, As As, int Row, int Size, Func<int, int, byte[]> At);

        private readonly List<Column> _columns = [];
        private readonly Stack<Action> _back = new();
        private readonly Dictionary<string, string> _was = new(StringComparer.Ordinal);
        private readonly Dictionary<uint, int> _names = [];
        private readonly StagedBy _by;
        private readonly Action<bool, string> _expect;
        // what the GPU holds of the records and of the two bone blocks, as the uploads leave it
        private readonly DrawRecordBlock[] _records = new DrawRecordBlock[Window];
        private readonly TexHandles[] _handles = new TexHandles[Window];
        private readonly Matrix4x4[][] _bones = [new Matrix4x4[Window * BoneCount], new Matrix4x4[Window * BoneCount]];
        // and of the bounds: two copies for the cull, which takes a frame's marks in the next one too, and one for the casters
        private readonly (Sphere Sphere, CullBox Box)[][] _bounds = [Standing(), Standing()];
        private readonly Sphere[] _castBounds = _dCastSph.AsSpan(0, Window).ToArray();
        private int _parity, _bonesHeld, _routed, _boundsTurn;
        private bool _again;
        private long[] _from;
        private (long Settled, long Stable, long Dissolve) _did;

        internal Vector3 Eye { set => _eyePos = value; }
        internal bool Lit = true, Backwards, LooksAway;
        /// <summary>A shadow slot runs beside the passes, which takes what they leave for it.</summary>
        internal bool Baking;
        /// <summary>A part the camera does not see: the fold has it, and no pass does.</summary>
        internal Func<int, bool>? OffScreen;
        /// <summary>Are there stand-ins for a part whose picture is not there? Until the main thread has made one, a worker leaves such a part to it.</summary>
        internal static bool StandIns
        {
            set
            {
                for (StandIn which = StandIn.White; which <= StandIn.Clear; which++)
                {
                    uint name = NameOf(which);
                    DropHandle(name);
                    RustHost.P19TexStandInSet((int)which, value ? name : 0u);
                    if (value && !Probe((int)name, out _, out int free)) (_hTid[free], _hVal[free]) = ((int)name, HandleOf(which));
                }
            }
        }
        /// <summary>A stand-in's name here, and its handle.</summary>
        private static uint NameOf(StandIn which) => FirstStandIn + 2 * (uint)which;
        internal static uint HandleOf(StandIn which) => NameOf(which) + 1;
        private static bool StandsIn(uint name) => name - FirstStandIn < StandInWords.Length;
        /// <summary>One name for all of them, for a table that is not about which one a part draws.</summary>
        internal static int StandInsAlike(int name) => StandsIn((uint)name) ? (int)FirstStandIn : name;
        private const uint FirstStandIn = 0x00F0_0000;   // not-an-offset: a texture name far above any the host mints
        private static readonly string[] StandInWords = ["white", "white's", "grey", "grey's", "clear", "clear's"];
        internal static float LodScale { set => _lodScale = value; }
        internal static bool Water { set => _waterArmed = value; }

        internal StageForCheck(StagedBy by, Action<bool, string> expect)
        {
            (_by, _expect) = (by, expect);
            Aside(_dData, 1); Aside(_dTexH, 1); Aside(_recTid, 1); Aside(_recTidS, MapSlots);
            Aside(_cIdx, 1); Aside(_cOff, 1); Aside(_cBase, 1); Aside(_recMovedAt, 1); Aside(_recCastModel, 1); Aside(_mvMovedAt, 1);
            Aside(StageTable.Settled); Aside(_bRow, 1); Aside(_stageDep.RegMask, 1); Aside(_oDpAt, 1); Aside(_sphDirty.CastKey, 1);
            // the scenes before may have left these at a seat that is blank here
            Aside(_recSwapped, 1);
            Keep(_frameSeq, static v => _frameSeq = v); Keep(_eyePos, static v => _eyePos = v); Keep(_lodScale, static v => _lodScale = v);
            Keep(_waterArmed, static v => _waterArmed = v); Keep(_skinning, static v => _skinning = v); Keep(_dpSeq, static v => _dpSeq = v);
            Keep(_recDirtyN, static v => _recDirtyN = v); Keep(_recDirtyAll, static v => _recDirtyAll = v); Keep(_texHDirty, static v => _texHDirty = v);
            Keep(_dbDumped, static v => _dbDumped = v); Keep(_dbRecDump, static v => _dbRecDump = v);
            Keep(_saidTileMax, static v => _saidTileMax = v); Keep(_tileTexProbed, static v => _tileTexProbed = v);
            Keep(_boneSlots, static v => _boneSlots = v); Keep(_poseRollSeq, static v => _poseRollSeq = v);
            Keep(Renderer.BlendDepth.V, static v => Renderer.BlendDepth.V = v); Keep(Renderer.PrepassFeat.V, static v => Renderer.PrepassFeat.V = v);
            Keep(_texStalePending, static v => _texStalePending = v);
            Keep(_stageDispatch.MinParallel, static v => _stageDispatch.MinParallel = v); Keep(_stageDispatch.Turns, static v => _stageDispatch.Turns = v);
            Keep(Renderer.Threads.V, static v => Renderer.Threads.SetTransient(v)); Keep(Lod.G.Master!.V, static v => Lod.G.Master!.V = v);
            (_frameSeq, _eyePos, _lodScale, _waterArmed, _skinning, _dpSeq) = (FirstFrame, new Vector3(0, 0, 10), 1f, true, true, -1);
            (_recDirtyN, _recDirtyAll, _texHDirty, _texStalePending, _poseRollSeq) = (0, false, false, false, -1);
            (_dbDumped, _dbRecDump, _saidTileMax, _tileTexProbed) = (int.MaxValue, int.MaxValue, true, int.MaxValue);
            (Renderer.BlendDepth.V, Renderer.PrepassFeat.V, Lod.G.Master!.V) = (true, true, true);
            Renderer.Threads.SetTransient(by == StagedBy.Main ? 0 : Chunks - 1);
            _stageDispatch.MinParallel = by == StagedBy.Main ? MinStageParallel : 1;
            _stageDispatch.Turns = by is StagedBy.Chunks or StagedBy.ChunksBackwards ? TakeTurns : null;
            if (PoseTable.Top != 0) throw new InvalidOperationException($"a suite before this one left {PoseTable.Top} bone slots taken");
            Array.Clear(_stageCounters);
            // the pair starts as a session's does, so that it grows here too; a slot freed before leaves its lanes to the next
            PoseTable.EmptyForCheck();
            _back.Push(PoseTable.EmptyForCheck);
            _back.Push(PltColors.FreshForCheck());
            int[] made = [.. Enumerable.Range(0, (int)StandIn.Clear + 1).Select(static k => OwnedTextures.StandInName((StandIn)k))];
            _back.Push(() => { StandIns = false; for (int k = 0; k < made.Length; k++) RustHost.P19TexStandInSet(k, (uint)made[k]); });
            StandIns = true;
            PltColors.Upload();
            Declare();
            _from = Clocks();
        }

        public void Dispose()
        {
            while (_back.Count > 0) _back.Pop()();
        }

        private void Keep<T>(T was, Action<T> put) => _back.Push(() => put(was));

        private void Aside<T>(T[] column, int perRow)
        {
            T[] was = column.AsSpan(0, Window * perRow).ToArray();
            column.AsSpan(0, Window * perRow).Clear();
            _back.Push(() => was.CopyTo(column, 0));
        }

        private void Aside<T>(Col<T> column) where T : unmanaged
        {
            T[] was = column.AsSpan(0, Window).ToArray();
            column.AsSpan(0, Window).Clear();
            _back.Push(() => was.CopyTo(column.AsSpan(0, Window)));
        }

        private bool TakeTurns(int chunks)
        {
            for (int k = 0; k < chunks; k++) StageRange(_by == StagedBy.Chunks ? k : chunks - 1 - k, chunks);
            return true;
        }

        // ---- a pass ----

        private bool _begun;

        /// <summary>A frame begins as the game's does, before its fold; the next pass is of it. Without this a pass begins one itself,
        /// so that what the fold wrote is a frame old.</summary>
        internal void Begin() { _frameSeq++; _begun = true; }

        /// <summary>Stages every seat as a colour pass does that sees all of them but those <see cref="OffScreen"/>: posed first, the
        /// draw order as the route has it, a faded part among the blended ones. <paramref name="again"/> is a second pass of a frame.</summary>
        internal void Pass(bool again = false)
        {
            _again = again;
            if (!again && !_begun) _frameSeq++;
            _begun = false;
            _ = DbOrder();
            PoseSkinned();
            int all = DbOrder(), n = 0;
            var unused = default(StageCounters);
            for (int at = 0; at < all && !LooksAway; at++)
            {
                int i = _order[Backwards ? all - 1 - at : at], part = _oDbPart[i], k = n;
                if (OffScreen?.Invoke(part) == true) continue;
                int cls = _oCls[i];
                if (cls <= (int)AlloyClass.Cutout && Faded(part)) cls = (int)AlloyClass.Blended;
                (_pass[k], _passCls[k]) = (i, (byte)cls);
                _passDis[k] = cls <= (int)AlloyClass.Blended && Dissolves(i, _oTri[i], ref unused);
                n++;
            }
            _routed = n;
            BeginCasterTouched();
            (long Settled, long Stable, long Dissolve) was = (Counters._recSettled, Counters._recStable, Counters._ownDissolve);
            StageSelectedRange(n, Lit);
            _did = (Counters._recSettled - was.Settled, Counters._recStable - was.Stable, Counters._ownDissolve - was.Dissolve);
            PltColors.Upload();
        }

        /// <summary>Another pass of the frame, from <paramref name="eye"/> and not recorded: a settled row has the level the full stage would give it.</summary>
        internal void LevelsFollow(Vector3 eye, float scale)
        {
            Keep(_lodScale, static v => _lodScale = v);
            (_eyePos, _lodScale) = (eye, scale);
            Pass(again: true);
            _expect(_did.Settled > 0, $"nothing is settled when the eye goes to {eye}");
            for (int k = 0; k < _routed; k++)
                _expect(_pkVerdict[k] != AlloyRenderer.Staged || _bRow[k].Lvl == RowLevel(_pass[k]), $"seat {_pass[k]} draws level {_bRow[k].Lvl} from {eye} and earns {RowLevel(_pass[k])}");
        }

        private static bool Faded(int part)
        {
            DbId o = SceneDb.PartObj[part];
            return SceneDb.Objects.Valid(o) && SceneDb.PartAlpha[part] * SceneDb.PartFade[part] * SceneDb.ObjTint[o.Index].W < 1f;
        }

        // ---- the rows of a step ----

        private void Declare()
        {
            Add(nameof(_dData), _dData, As.Bits); Add(nameof(_dTexH), _dTexH, As.Names); Add(nameof(_recTid), _recTid, As.Names);
            Add(nameof(_recTidS), _recTidS, As.Names, MapSlots); Add(nameof(_recTexStamp), _recTexStamp, As.Serial);
            Add(nameof(_recSlotMask), _recSlotMask, As.Bits); Add(nameof(_oSlots), _oSlots, As.Bits); Add(nameof(_oCls), _oCls, As.Bits);
            Add(nameof(_oWash), _oWash, As.Bits); Add(nameof(_oBone), _oBone, As.Bits);
            // the level a part is staged at, which the batches start from: the finest there is
            _columns.Add(new("_oDbLevel", As.Bits, 1, 1, static (at, rows) => [.. Enumerable.Range(at, rows).Select(static i =>
                _oDbPart[i] >= 0 && MeshArena.Draw(DrawRecipe.Range(_oDbRecipe[i]), 0, out _, out _, out _, out int level) ? (byte)level : (byte)0)]));
            Add(nameof(_cIdx), _cIdx, As.Bits); Add(nameof(_cOff), _cOff, As.Bits); Add(nameof(_cBase), _cBase, As.Bits);
            Add(nameof(_oBox), _oBox, As.Steps); Add(nameof(_dBox), _dBox, As.Steps); Add(nameof(_dSph), _dSph, As.Steps);
            Add(nameof(_dCastSph), _dCastSph, As.Steps); Add(nameof(_dCastSlack), _dCastSlack, As.Steps);
            Add(nameof(_castOk), _castOk, As.Bits); Add(nameof(_castFaded), _castFaded, As.Bits); Add(nameof(_oFading), _oFading, As.Bits);
            Add(nameof(_recMovedAt), _recMovedAt, As.Frames); Add(nameof(_mvMovedAt), _mvMovedAt, As.Frames);
            Add(nameof(_recCastModel), _recCastModel, As.Bits); Add("waits for", _stageDep.RegMask, As.Bits);
            Add("cast key", _sphDirty.CastKey, As.Bits);
            _columns.Add(new("built", As.Bits, 12, 4, static (at, rows) => MemoryMarshal.AsBytes<int>([.. Enumerable.Range(at, rows).SelectMany(static i =>
                (int[])[_gate[i].RecGen == 0 ? 0 : _gate[i].RecGen == _recEpoch ? 1 : 2, _gate[i].RecEnroll == _gate[i].EnrollGen ? 1 : 0, _gate[i].TexStale ? 1 : 0])]).ToArray()));
            _columns.Add(new("colours", As.Bits, PltColors.WordsPerRecord * 4, 4, static (at, rows) => MemoryMarshal.AsBytes<uint>(
                [.. Enumerable.Range(at * PltColors.WordsPerRecord, rows * PltColors.WordsPerRecord).Select(static w => PltColors.WordAt(w / PltColors.WordsPerRecord, w % PltColors.WordsPerRecord))]).ToArray()));
        }

        private void Add<T>(string name, T[] column, As how, int perRow = 1) where T : unmanaged
            => _columns.Add(new(name, how, perRow * sizeof(T), Math.Min(sizeof(T), 4), (at, rows) => MemoryMarshal.AsBytes(column.AsSpan(at * perRow, rows * perRow)).ToArray()));

        private void Add<T>(string name, Col<T> column, As how) where T : unmanaged
            => _columns.Add(new(name, how, sizeof(T), Math.Min(sizeof(T), 4), (at, rows) => MemoryMarshal.AsBytes(column.AsSpan(at, rows)).ToArray()));

        /// <summary>The rows of what moved since the last call, each a kind and what it says; with <paramref name="said"/>, every
        /// word of them. What only the order of the workers decides is left to the kind `order`, which only
        /// <see cref="StagedBy.Main"/> has.</summary>
        internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? said, string step)
        {
            yield return ("staged", Staged());
            yield return ("records", Columns(said, step));
            yield return ("batch rows", BatchRows(said, step));
            yield return ("palettes", Palettes());
            (string sent, string order) = Sent();
            SendBounds();
            yield return ("sent", sent);
            if (_by == StagedBy.Main) yield return ("order", order);
            yield return ("casters", Casters());
            yield return ("clocks", Moved());
        }

        private string Staged()
        {
            int[] by = new int[3];
            var skipped = new List<int>();
            for (int k = 0; k < _routed; k++) { by[_pkVerdict[k]]++; if (_pkVerdict[k] != AlloyRenderer.Staged) skipped.Add(_pass[k]); }
            _expect(by[Deferred] == 0, $"{by[Deferred]} parts are left to a main thread that has been and gone");
            skipped.Sort();
            return $"{by[AlloyRenderer.Staged]} staged, {_did.Settled} of them settled, {_did.Stable} unchanged, {_did.Dissolve} dissolve"
                 + (skipped.Count == 0 ? "" : $"; skipped {SeatsForCheck.List(CollectionsMarshal.AsSpan(skipped))}");
        }

        private string Columns(StringBuilder? said, string step)
        {
            int rows = Math.Min(_ownCount, Window);
            var sb = new StringBuilder();
            foreach (Column c in _columns)
            {
                string now = TexRegistry.OracleHost.Digest(Words(c, rows));
                if (_was.GetValueOrDefault(c.Name, "") == now) continue;
                _was[c.Name] = now;
                sb.Append(sb.Length == 0 ? "" : " ").Append(c.Name).Append(':').Append(now, 0, 6);
                said?.Append(step).Append(" / ").Append(c.Name).Append('\n').Append(Words(c, rows));
            }
            return sb.Length == 0 ? "-" : sb.ToString();
        }

        private string Words(Column c, int rows)
        {
            byte[] all = c.At(0, rows);
            var to = new StringBuilder();
            for (int i = 0; i < rows; i++)
            {
                to.Append("  ").Append(i).Append(':');
                for (int at = i * c.Row; at < (i + 1) * c.Row; at += c.Size)
                {
                    int w = c.Size switch { 1 => all[at], 2 => BitConverter.ToInt16(all, at), _ => BitConverter.ToInt32(all, at) };
                    to.Append(' ').Append(c.As switch
                    {
                        As.Names => Name((uint)w),
                        As.Frames => w == 0 ? "-" : (_frameSeq - w).ToString(CultureInfo.InvariantCulture),
                        As.Serial => w == 0 ? "-" : w == _stageTexSerial ? "now" : "old",
                        As.Steps => Fraction(BitConverter.Int32BitsToSingle(w)),
                        _ => w.ToString(CultureInfo.InvariantCulture),
                    });
                }
                to.Append('\n');
            }
            return to.ToString();
        }

        private static string Fraction(float f)
            => !float.IsFinite(f) || MathF.Abs(f) > 1 << 20 ? f.ToString("R", CultureInfo.InvariantCulture) : ((long)MathF.Round(f * Steps)).ToString(CultureInfo.InvariantCulture);

        /// <summary>A texture's name as this scene met it: names are minted for the session.</summary>
        private string Name(uint name)
        {
            if (name == 0) return "0";
            if (StandsIn(name)) return StandInWords[name - FirstStandIn];
            if (!_names.TryGetValue(name, out int n)) _names[name] = n = _names.Count + 1;
            return $"t{n}";
        }

        private string BatchRows(StringBuilder? said, string step)
        {
            var moved = new List<string>();
            foreach (int k in Enumerable.Range(0, _routed).Where(static k => _pkVerdict[k] == AlloyRenderer.Staged).OrderBy(static k => _pass[k]))
            {
                ref BatchRow r = ref _bRow[k];
                _expect(r.Slot == _pass[k], $"rank {k} is seat {_pass[k]}'s and its row speaks of {r.Slot}");
                _expect(_pkDis[k] == (r.Dis ? 1 : 0), $"seat {r.Slot} dissolves by its row and not by its flag");
                string now = string.Join(' ', (object[])[r.Entry, (AlloyClass)r.Cls, r.Lit ? "lit" : "unlit", r.Dis ? "dis" : "-", Name((uint)r.Tid), r.Slots, r.Feat, r.Blend, "lvl", r.Lvl,
                    "runs", r.Range, r.IdxCount, r.IdxOff, r.BaseVertex, r.IdxCount1, r.IdxOff1, r.Gain1, r.IdxCount2, r.IdxOff2, r.Gain2, "of", r.Vao, r.Item, r.Mode, r.GobKey, "by", r.Src, r.Dst, r.Wash,
                    r.NoCull ? "two" : "-", r.HasGob ? "gob" : "-", r.Moved ? "moved" : "-", r.Posed ? "posed" : "-", r.Dangly ? "dangly" : "-", r.Decal ? "decal" : "-", r.Precomputed ? "known" : "-",
                    r.BaseRunOnly ? "base" : "-", r.Bakeable ? "baked" : "-", r.MoverJoin ? "joins" : "-", r.MoverCuts ? "cuts" : "-"]);
                string key = $"row {r.Slot}";
                if (_was.GetValueOrDefault(key) == now) continue;
                _was[key] = now;
                moved.Add($"{r.Slot}:{TexRegistry.OracleHost.Digest(now)[..6]}");
                said?.Append(step).Append(" / batch row ").Append(r.Slot).Append(": ").Append(now).Append('\n');
            }
            return moved.Count == 0 ? "-" : moved.Count <= 10 ? string.Join(' ', moved) : $"{moved.Count} moved {TexRegistry.OracleHost.Digest(string.Join(' ', moved))}";
        }

        /// <summary>The bone slots and whose they are, the lanes of both frames in each, and which lanes this pass has to send; then the
        /// two blocks as the GPU has them after it, which hold what the stage does.</summary>
        private string Palettes()
        {
            var s = new List<string>();
            int slots = Math.Min(_boneSlots, PoseTable.Slots);
            static ulong Bits(PoseTable.Marks of, int slot) => (of.Slots[slot >> 6] >> (slot & 63) & 1) != 0 ? of[slot] : 0;
            for (int k = 0; k < slots; k++)
            {
                if (PoseTable.OwnerOf(k) == -1) { if (_was.Remove($"bones {k}")) s.Add($"{k} free"); continue; }
                string now = $"{k} {(PoseTable.OwnerOf(k) == DbBoneOwner ? "held" : $"seat {PoseTable.OwnerOf(k)}")} now {Lanes(PoseTable.Now, k)} before {Lanes(PoseTable.Before, k)} sent {Bits(PoseTable.Moved, k):x}|{Bits(PoseTable.MovedBefore, k):x} fresh {Bits(PoseTable.Anew, k):x} second {Bits(PoseTable.Owed, k):x}";
                if (_was.GetValueOrDefault($"bones {k}") == now) continue;
                _was[$"bones {k}"] = now;
                s.Add(now);
            }
            // the uploads, as VkUploadBones sends them: this frame's lanes and the last's into one block, the seeded ones into the other
            _parity ^= 1;
            for (int k = 0; k < slots; k++)
            {
                bool all = k >= _bonesHeld;   // a block that grew is sent whole
                Send(PoseTable.Now, _bones[_parity], k, all ? ulong.MaxValue : Bits(PoseTable.Moved, k) | Bits(PoseTable.MovedBefore, k));
                Send(PoseTable.Before, _bones[_parity ^ 1], k, all ? ulong.MaxValue : Bits(PoseTable.Anew, k));
                if (PoseTable.OwnerOf(k) == -1) continue;
                _expect(Same(PoseTable.Now, _bones[_parity], k), $"the GPU has another pose in bone slot {k} than was staged");
                // a second pass of a frame binds the block of the first as the frame before's: nothing rolls between the two
                _expect(_again || Same(PoseTable.Before, _bones[_parity ^ 1], k), $"the GPU has another pose of the frame before in bone slot {k} than was staged");
            }
            _bonesHeld = Math.Max(_bonesHeld, slots);
            PoseTable.Sent();
            return s.Count == 0 ? "-" : s.Count <= 8 ? $"{slots} slots: {string.Join("; ", s)}" : $"{slots} slots: {s.Count} moved {TexRegistry.OracleHost.Digest(string.Join('\n', s))}: {s[0]}; .. {s[^1]}";

            static string Lanes(ReadOnlySpan<BonePalette> of, int k) => TexRegistry.OracleHost.Digest(Convert.ToHexString(MemoryMarshal.AsBytes(of.Slice(k, 1))))[..6];
            static void Send(ReadOnlySpan<BonePalette> of, Matrix4x4[] to, int k, ulong lanes)
            {
                ReadOnlySpan<Matrix4x4> from = of[k];
                Span<Matrix4x4> held = to.AsSpan(k * BoneCount, BoneCount);
                for (int l = 0; l < BoneCount; l++) if ((lanes >> l & 1) != 0) held[l] = from[l];
            }
            static bool Same(ReadOnlySpan<BonePalette> of, Matrix4x4[] held, int k)
                => MemoryMarshal.AsBytes(of.Slice(k, 1)).SequenceEqual(MemoryMarshal.AsBytes(held.AsSpan(k * BoneCount, BoneCount)));
        }

        /// <summary>The records this pass has to send, and the order they were marked in. What it does not name, the GPU has.</summary>
        private (string Sent, string Order) Sent()
        {
            int n = Math.Min(_recDirtyN, _recDirty.Length);
            int[] order = _recDirty[..n], sorted = [.. order.Distinct().Order()];
            string sent = $"{(_recDirtyAll ? "all" : SeatsForCheck.List(sorted))}{(_texHDirty ? ", names too" : "")}", as_ = SeatsForCheck.List(order);
            if (_recDirtyAll) sorted = [.. Enumerable.Range(0, Window)];
            foreach (int i in sorted) if (i < Window) (_records[i], _handles[i]) = (_dData[i], _dTexH[i]);
            for (int i = 0; i < Math.Min(_ownCount, Window); i++)
            {
                // a record nobody sits at is drawn by nobody, and is sent when somebody does
                if (_oDbPart[i] < 0 || _gate[i].RecGen == 0) continue;
                _expect(MemoryMarshal.AsBytes(_dData.AsSpan(i, 1)).SequenceEqual(MemoryMarshal.AsBytes(_records.AsSpan(i, 1))), $"seat {i}'s record moved and is not among those sent");
                _expect(MemoryMarshal.AsBytes(_dTexH.AsSpan(i, 1)).SequenceEqual(MemoryMarshal.AsBytes(_handles.AsSpan(i, 1))), $"seat {i}'s textures moved and are not among those sent");
            }
            (_recDirtyN, _recDirtyAll, _texHDirty) = (0, false, false);
            return (sent == "-" ? "-" : sent, n == 0 ? "-" : as_);
        }

        private static (Sphere, CullBox)[] Standing() => [.. Enumerable.Range(0, Window).Select(static i => (_dSph[i], _dBox[i]))];

        /// <summary>The bounds this step has to send. What it does not name, the GPU has.</summary>
        private void SendBounds()
        {
            (Sphere, CullBox)[] cull = _bounds[_boundsTurn ^= 1];
            TakeCullSphereDirty(out ReadOnlySpan<int> before, out ReadOnlySpan<int> now, out bool whole);
            foreach (int i in whole ? [.. Enumerable.Range(0, Window)] : (int[])[.. before, .. now]) if (i < Window) cull[i] = (_dSph[i], _dBox[i]);
            if (!Baking)
            {
                TakeCastSphereDirty(out now, out whole);
                foreach (int i in whole ? [.. Enumerable.Range(0, Window)] : now.ToArray()) if (i < Window) _castBounds[i] = _dCastSph[i];
            }
            for (int i = 0; i < Math.Min(_ownCount, Window); i++)
            {
                if (_oDbPart[i] < 0 || _gate[i].RecGen == 0) continue;
                _expect(cull[i].Equals((_dSph[i], _dBox[i])), $"seat {i}'s bounds moved and are not among those sent to the cull");
                _expect(Baking || _castBounds[i].Equals(_dCastSph[i]), $"seat {i}'s bounds moved and are not among those sent to the casters");
            }
        }

        private string Casters()
        {
            if (Baking) return "-";
            int[] touched = [.. _castTouched[.._castTouchedN].Distinct().Order()];
            string s = $"touched {(_castTouchedOverflow ? "too many" : SeatsForCheck.List(touched))}{(CasterPass.TakeInvalidateForCheck() ? ", shadows baked again" : "")}";
            ResetCasterTouched();
            return s == "touched -" ? "-" : s;
        }

        /// <summary>The first of the clocks say only whether they moved: generations, which nobody reads for more, and counts that
        /// workers add to together and may lose one of.</summary>
        private const int Generations = 10;
        private static readonly string[] ClockNames =
            ["set", "casters", "caster list", "static keys", "boxes", "static boxes", "batch boxes", "env", "no range", "orphans", "cast on", "cast off",
             "colour sends", "records moved", "records else", "no light", "settled misses"];

        private static long[] Clocks() =>
            [DbSetGen, CasterGen, CasterPass.ListVerForCheck, OrderTable.StillKeys, BoxGen, _staticBox.Gen, _staticBox.BatchGen, _dbEnv, _dbNoRange, _dbOrphan, _dbCastOn, _dbCastOff,
             PltColors.Sends, _dbRecModel, _dbRecOther, Counters._skipNoLight, _settledAt.Misses];

        private string Moved()
        {
            long[] now = Clocks();
            string s = string.Join(' ', Enumerable.Range(0, now.Length).Where(k => now[k] != _from[k]).Select(k => k < Generations ? ClockNames[k] : $"{ClockNames[k]} {now[k] - _from[k]}"));
            _from = now;
            return s.Length == 0 ? "-" : s;
        }
    }

    /// <summary>Records are rebuilt from their parts on the next pass, as a knob or a lost context asks.</summary>
    internal static void RecordsForgottenForCheck() => InvalidateRecords();

    /// <summary>The diffuse name of a seat's record, as its texture's end is told by it.</summary>
    internal static uint DiffuseForCheck(int slot) => (uint)_recTid[slot];
}
