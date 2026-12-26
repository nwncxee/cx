using System;
using System.Linq;
using System.Numerics;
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

        /// <summary>The seat's mesh swung this frame, as the solver says it before a pass; then the pass, again.</summary>
        internal void Swings(int slot)
        {
            _oDpAt[slot] = _dpSeq = _frameSeq;
            Pass(again: true);
        }

        /// <summary>The seat is in a static bucket that stands, or no longer.</summary>
        internal static void Batched(int slot, bool does)
        {
            ref ulong word = ref _batchCache.Slots[0].StaticMask[slot >> 6];
            word = does ? word | 1UL << (slot & 63) : word & ~(1UL << (slot & 63));
        }

        /// <summary>What one pass leaves for the rest of the frame.</summary>
        internal readonly record struct Left(int[] Bounds, int[] CastBounds, int[] Admitted, long Still, long StillBatched, int Tiles, int Objects, int Creatures);

        /// <summary>A pass with every list empty before it.</summary>
        internal Left Leaves()
        {
            SphereDirtyState d = _sphDirty;
            (int CurrN, int CastN, bool CurrFull, bool CastFull) was = (d.CurrN, d.CastN, d.CurrFull, d.CastFull);
            (d.CurrN, d.CastN, d.CurrFull, d.CastFull) = (0, 0, false, false);
            CasterPass.TakeAdmittedForCheck();
            (long still, long batched, int tiles, int objects, int creatures) = (_staticBox.Gen, _staticBox.BatchGen, RecTile, RecObject, RecCreature);
            Pass();
            var left = new Left(Slots(d.CurrBank == 0 ? d.SphA : d.SphB, d.CurrN), Slots(d.Cast, d.CastN), CasterPass.TakeAdmittedForCheck(),
                                _staticBox.Gen - still, _staticBox.BatchGen - batched, RecTile - tiles, RecObject - objects, RecCreature - creatures);
            (d.CurrN, d.CastN, d.CurrFull, d.CastFull) = was;
            (RecTile, RecObject, RecCreature) = (tiles, objects, creatures);
            return left;

            static int[] Slots(int[] of, int n) => [.. of[..n].Distinct().Order()];
        }

        /// <summary>The audit of what is staged finds nothing, over every seat and as of the last pass, and no settled part was found stale
        /// since the scene began.</summary>
        internal void Sound(string when)
        {
            string found = Audited(), want = Widowed == 0 ? "" : $" seats in a pose slot nobody holds {Widowed}";
            (want, Widowed) = (want + want, 0);
            _expect(found == want, $"{when}, staged words speak of somebody else:{found} (the script made it say:{want})");
            _expect(_settledAt.Misses == _missed, $"{when}, {_settledAt.Misses - _missed} settled parts had changed with no mark");
            _missed = _settledAt.Misses;
        }
        private long _missed = _settledAt.Misses;
        /// <summary>Seats whose pose slot the scene has given back under them, which the next <see cref="Sound"/> has to name.</summary>
        internal int Widowed;

        /// <summary>What two walks of the audit find, of which each looks at every other share of the seats as of the last pass.</summary>
        internal static string Audited()
        {
            string all = "";
            StageTable.Pass pass = _stageDispatch.Pass[0];
            int frame = pass.Frame;
            long walks = StageTable.Audit(&pass), until = walks + 3;
            for (int k = 1; walks < until; k++)
            {
                // an odd number of calls a walk, so that the shares change places
                pass.Frame = (k & 1) != 0 ? int.MinValue + k : frame;
                long now = StageTable.Audit(&pass);
                if (now == walks) continue;
                (walks, all) = (now, now == until - 2 ? "" : all + StageTable.Audited());   // the first had begun before
                pass.Frame = int.MinValue; StageTable.Audit(&pass);
            }
            return all;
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

        /// <summary>Nothing outlives the scene: no pose slot is held, and nobody casts.</summary>
        internal void Over()
        {
            int casts = _castOk.AsSpan(0, Window).Count(true);
            _expect((PoseTable.Top, casts) == (0, 0), $"with everything gone, pose slots up to {PoseTable.Top} are held and {casts} seats cast");
        }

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
