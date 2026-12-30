using System;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    internal sealed partial class StageForCheck
    {
        /// <summary>A pass in which every part is resolved and written from nothing.</summary>
        internal void Anew()
        {
            InvalidateRecords();
            _todo.AsSpan(0, Window).Fill(new() { Rank = -1 });
            Pass();
        }

        /// <summary>What C# said of the part at <paramref name="slot"/> in the last <see cref="Anew"/>.</summary>
        internal StageTable.Todo SaidOf(int slot)
        {
            foreach (ref readonly StageTable.Todo t in _todo.AsSpan(0, Window)) if (t.Rank >= 0 && _pass[t.Rank] == slot) return t;
            _expect(false, $"nobody spoke of seat {slot}");
            return default;
        }

        /// <summary>What the fold would say of the part at <paramref name="slot"/>, were it new there. Nothing is staged.</summary>
        internal static StageTable.Seated FoldSays(int slot)
        {
            int was = _gate[slot].RecGen;
            _gate[slot].RecGen = 0;
            bool named = DbNameStage(slot);
            _gate[slot].RecGen = was;
            return named ? _foldStage.Named[--_foldStage.N] : default;
        }

        /// <summary>What the last pass was told that Rust alone reads.</summary>
        internal static ref readonly StageTable.Pass Told => ref _stageDispatch.Pass[0];

        internal static BatchRow RowOf(int slot) => _bRow[Array.IndexOf(_pass, slot)];

        /// <summary>The words a seat's record has of who it is part of: its alpha and its slot mask; and where it is drawn.</summary>
        internal static (float Alpha, int Slots, Vector3 At) Drawn(int slot) => (_dData[slot].Alpha, (int)_dData[slot].Slots, _dData[slot].Model.Translation);

        /// <summary>The seat's class, for one no picture of the script's makes.</summary>
        internal void Classed(int slot, AlloyClass cls)
        {
            Keep(_oCls[slot], v => _oCls[slot] = v);
            _oCls[slot] = (byte)cls;
        }

        /// <summary>No light falls on the seat, whose recipe has it lit; or it does again.</summary>
        internal void LitAt(int slot, bool lit)
        {
            Keep(_oLit[slot], v => _oLit[slot] = v);
            _oLit[slot] = lit;
        }

        /// <summary>A pass in which the white stand-in has a name and is nobody's, so that there is no handle for it.</summary>
        internal void NoWhiteHandle()
        {
            DropHandle(NameOf(StandIn.White));
            bool armed = OwnedTextures.ArmForCheck(true);
            var owned = new uint[RustHost.P19TexOwnedSetLen()];
            RustHost.P19TexOwnedSetCopyAll(owned);
            RustHost.P19TexOwnedSetClear();
            Pass();
            foreach (uint name in owned) RustHost.P19TexOwnedSetAdd(name);
            OwnedTextures.ArmForCheck(armed);
            DropHandle(NameOf(StandIn.White));   // the main thread notes that there was none
        }

        /// <summary>The seat's mesh swung this frame, as the solver says it before a pass; then the pass, again.</summary>
        internal void Swings(int slot)
        {
            _oDpAt[slot] = _dpSeq = _frameSeq;
            Pass(again: true);
        }

        /// <summary>The seat is in a static bucket that stands, or no longer.</summary>
        internal static void Batched(int slot, bool does)
        {
            ref ulong word = ref BatchTable.Mask(0)[slot >> 6];
            word = does ? word | 1UL << (slot & 63) : word & ~(1UL << (slot & 63));
        }

        /// <summary>What one pass leaves for the rest of the frame.</summary>
        internal readonly record struct Left(int[] Bounds, int[] CastBounds, int[] Admitted, long Still, long StillBatched, int Tiles, int Objects, int Creatures);

        /// <summary>A pass with every list empty before it.</summary>
        internal Left Leaves()
        {
            SphereDirtyState d = _sphDirty;
            (d.CurrN, d.CastN, d.CurrFull, d.CastFull) = (0, 0, false, false);
            CasterPass.TakeAdmittedForCheck();
            (long still, long batched, int tiles, int objects, int creatures) = (_staticBox.Gen, _staticBox.BatchGen, RecTile, RecObject, RecCreature);
            Pass();
            var left = new Left(Slots(d.CurrBank == 0 ? d.SphA : d.SphB, d.CurrN), Slots(d.Cast, d.CastN), CasterPass.TakeAdmittedForCheck(),
                                _staticBox.Gen - still, _staticBox.BatchGen - batched, RecTile - tiles, RecObject - objects, RecCreature - creatures);
            ResetSphereDirty();   // what was marked before is asked for again
            (RecTile, RecObject, RecCreature) = (tiles, objects, creatures);
            return left;

            static int[] Slots(int[] of, int n) => [.. of[..n].Distinct().Order()];
        }

        /// <summary>The audit of what is staged finds nothing, over every seat and as of the last pass, and no settled part was found stale
        /// since the scene began.</summary>
        internal void Sound(string when)
        {
            string found = Audited(), want = Widowed == 0 ? "" : $" seats in a pose slot nobody holds {Widowed}";
            Widowed = 0;
            _expect(found == want, $"{when}, staged words speak of somebody else:{found} (the script made it say:{want})");
            _expect(_settledAt.Misses == _missed, $"{when}, {_settledAt.Misses - _missed} settled parts had changed with no mark");
            _missed = _settledAt.Misses;
        }
        private long _missed = _settledAt.Misses;
        /// <summary>Seats whose pose slot the scene has given back under them, which the next <see cref="Sound"/> has to name.</summary>
        internal int Widowed;

        /// <summary>What a whole walk of the audit finds, as of the last pass.</summary>
        internal static string Audited()
        {
            StageTable.Pass pass = _stageDispatch.Pass[0];
            pass.Frame = int.MinValue;
            if (_stageDispatch.SetGen != DbSetGen) pass.Routed = 0;   // parts came or went since: what it drew is not theirs
            // the walk that is under way began in another state
            for (long walks = StageTable.Audit(&pass), until = walks + 2; walks < until; walks = StageTable.Audit(&pass)) pass.Frame++;
            return StageTable.Audited();
        }

        /// <summary>The settled parts found stale since this was last asked, or since the scene began.</summary>
        internal long Missed()
        {
            long n = _settledAt.Misses - _missed;
            _missed = _settledAt.Misses;
            return n;
        }

        /// <summary>The handle a seat's record samples its picture by is another's, and nobody says so.</summary>
        internal static uint Spoil(int slot) { uint was = _dTexH[slot][0]; _dTexH[slot][0] = was + 1; return was; }

        /// <summary>...and it is its own again, as <see cref="Spoil"/> found it.</summary>
        internal static void Spoiled(int slot, uint was) => _dTexH[slot][0] = was;

        /// <summary>Nothing outlives the scene: no pose slot is held, and nobody casts.</summary>
        internal void Over()
        {
            int casts = _castOk.AsSpan(0, Window).Count(true);
            _expect((PoseTable.Top, casts) == (0, 0), $"with everything gone, pose slots up to {PoseTable.Top} are held and {casts} seats cast");
        }

        /// <summary>How far a worker was with its share when it threw: nowhere; everything was resolved and nothing written; or all of it
        /// was written, and nobody hears of it.</summary>
        internal enum Threw { AtOnce, Resolved, Written }

        /// <summary>The next pass breaks over the share of worker <paramref name="who"/>. The others are done with theirs.</summary>
        internal void Breaks(int who, Threw when) => _stageDispatch.Turns = chunks =>
        {
            for (int w = 0; w < chunks; w++) if (w != who || when == Threw.Written) StageRange(w, chunks);
            if (when != Threw.Resolved) return false;
            StageTable.Shared share = StageTable.Share(StageTable.Place(_stageDispatch.Pass), who, chunks);
            var unused = default(StageCounters);
            LookFacts look = default;
            foreach (int one in _left.AsSpan(share.From, share.Left)) StageDbPart(one >> 1, _pass[one >> 1], Lit, (one & 1) != 0, ref unused, main: false, ref look, out _);
            return false;
        };

        /// <summary>No worker throws any more.</summary>
        internal void Whole() => _stageDispatch.Turns = TakeTurns;

        /// <summary>The generations that whoever keeps something made of the staged parts goes by.</summary>
        internal static int[] KeptBy() => [_recEpoch, CasterGen, _staticBox.Gen, _staticBox.BatchGen, BoxGen];

        /// <summary>What the last pass left of each seat, but for what it says of the time before.</summary>
        internal static string[] Standing(int[] slots) => [.. slots.Select(static i =>
        {
            DrawRecordBlock r = _dData[i];
            r.Prev = r.Model;
            BatchRow b = RowOf(i);
            return $"{i}: {Convert.ToHexString(MemoryMarshal.AsBytes(new ReadOnlySpan<DrawRecordBlock>(in r)))} "
                 + string.Join(' ', (object[])[_dTexH[i][0], _dTexH[i][1], _recTid[i], _recSlotMask[i], _dSph[i].Center, _dSph[i].Radius, _dBox[i].Min, _dBox[i].Max, _dCastSph[i].Center, _dCastSph[i].Radius,
                                               _castOk[i], _castFaded[i], _oFading[i], b.Tid, b.Slots, b.Cls, b.Blend, b.Range, b.IdxOff, b.Lvl]);
        })];

        /// <summary>The workers' next pass finds the list of who waits for a picture full.</summary>
        internal static void NoRoomToWait() => _stageDep.Count = StageDepState.Cap;

        /// <summary>The handle a seat's record samples its map number <paramref name="map"/> by, 0 for none.</summary>
        internal static uint HandleOf(int slot, int map) => _dTexH[slot][map];

        /// <summary>A knob for as long as the scene runs.</summary>
        internal void Turn<T>(Knob<T> knob, T to)
        {
            Keep(knob.V, v => knob.V = v);
            knob.V = to;
        }

        internal void Dressed(Unseen.Look look)
        {
            Keep(Unseen.Dress, Unseen.DressForCheck);
            Unseen.DressForCheck(look);
        }
    }
}
