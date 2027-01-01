using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>What a frame of <see cref="PoseOracle"/> says of the poses: how everybody's parts stand to their parents, what plays and how
    /// far it is, who was put off, whom somebody looks at, which lights and emitters are driven, and what was marked.</summary>
    internal sealed class PoseSaid
    {
        private readonly Dictionary<string, string> _said = new(StringComparer.Ordinal);
        private Counts _had;

        internal PoseSaid() => _had = Counted();

        /// <summary>What was counted, by which a line is said once and no more; the suites that come after find it as it was.</summary>
        internal sealed record Once(int QueueFull, int NoBlock, int Unbound, object Events)
        {
            internal static Once Now
            {
                get => new(_queueFull, _noBlock, _unbound, _events);
                set
                {
                    (_queueFull, _noBlock, _unbound, _events) = (value.QueueFull, value.NoBlock, value.Unbound, (EventPathState)value.Events);
                    (_fullSaid.Queue, _fullSaid.Blocks) = (value.QueueFull != 0, value.NoBlock != 0);
                }
            }
            internal static Once Never => new(0, 0, 0, new EventPathState());
        }

        private struct Counts
        {
            public int Runs, Crossfades, Dropped, LookAts, Posed, Controllers, QueueFull, Unbound, NoBlock, Bezier, Traced, OffChannel, LitWrites, LitUncarried, Grafts, NoHead, Solved, Dispatched;
            public int Fired, Starts, Loops, Dones, NoFacade, Storms;
            public int Steps, Twice, Idle, World, Held, Ungated, SkinOnly, Skinned, FoldSkips;
            public long Gusts, Folds;
        }

        private static Counts Counted() => new()
        {
            Runs = _runs, Crossfades = _crossfades, Dropped = _dropped, LookAts = _lookAts, Posed = _posed, Controllers = _controllers, QueueFull = _queueFull, Unbound = _unbound, NoBlock = _noBlock, Bezier = _bezier,
            Traced = _traced, OffChannel = _offChannel, LitWrites = _litWrites, LitUncarried = _litUncarried, Grafts = _graftPosed, NoHead = _lookAtNoHead, Solved = _solved, Dispatched = _dispatched,
            Fired = _events.Fired, Starts = _events.Starts, Loops = _events.Loops, Dones = _events.Dones, NoFacade = _events.NoFacade, Storms = _events.Storms,
            Steps = _objects, Twice = _skipped, Idle = _idle, World = AnimCensusState.WorldSteps, Held = AnimCensusState.WorldStepsHeld, Ungated = _census.UngatedWalks, SkinOnly = _skinOnly, Skinned = _skinned, FoldSkips = _foldSkipped,
            Gusts = _gusts, Folds = HitFeed.Folds,
        };

        /// <summary>The rows of what happened since the last call; a kind that says what it said before is left out by the caller.</summary>
        internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? into, string key)
        {
            Action<string>? all = into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n');
            int[] live = [.. Enumerable.Range(1, Math.Max(0, SceneDb.Objects.High - 1)).Where(SceneDb.Objects.LiveAt)];
            Counts now = Counted(), had = _had;
            _had = now;
            yield return ("pose", Moving(live, "p", Pose, all));
            yield return ("runs", Moving(live, "r", Plays, all));
            yield return ("rate", $"pass {RateState.It.Pass} of {RateState.It.WorldPass}, late {RateState.It.OverdueFlushes}, crowd {RateState.It.LastSeen} then {RateState.It.Seen} x{ForCheck.F(RateState.It.CrowdScale)}, ranks {Root(RateState.It.Rank1)}/{Root(RateState.It.Rank2)}/{Root(RateState.It.Rank4)}, player o{RateState.It.Player}; {Moving(live, "b", Rate, all)}");
            yield return ("driven", Moving(live, "d", Driven, all));
            yield return ("looks", Moving(live, "l", Looks, all));
            yield return ("marks", $"{Marks(SceneDb.Objects, 'o', all)}; {Marks(SceneDb.Parts, 'p', all)}");
            yield return ("steps", $"{string.Join(' ', ActiveForCheck())}; {Moving(live, "f", static i => $"o{i}={(uint)_flags[i]:x}{(_animAt[i] != 0 && _animAt[i] == AnimSerialState.SceneFrame[SceneDb.ObjScene[i].Index & 63] ? "" : " not reached")}", all, " ")}");
            yield return ("beside", $"{Told([("stepped", now.Steps - had.Steps), ("twice", now.Twice - had.Twice), ("idle", now.Idle - had.Idle), ("of the world", now.World - had.World), ("held", now.Held - had.Held), ("ungated", now.Ungated - had.Ungated),
                ("skin only", now.SkinOnly - had.SkinOnly), ("skinned", now.Skinned - had.Skinned), ("folds", now.Folds - had.Folds), ("left out", now.FoldSkips - had.FoldSkips), ("gusts", now.Gusts - had.Gusts)])}; "
                + $"{Moving(live, "wake", Wakes, all)}; {Moving(live, "bones", Skins, all)}; {WorldImpulses.WakesForCheck()}; {AlloyWind.GustsForCheck()}");
            yield return ("counts", Told([("runs", now.Runs - had.Runs), ("posed", now.Posed - had.Posed), ("tracks", now.Controllers - had.Controllers), ("fading", now.Crossfades - had.Crossfades), ("dropped", now.Dropped - had.Dropped), ("bezier", now.Bezier - had.Bezier),
                ("grafts", now.Grafts - had.Grafts), ("light writes", now.LitWrites - had.LitWrites), ("tracks for nobody", now.OffChannel - had.OffChannel), ("light tracks for nobody", now.LitUncarried - had.LitUncarried), ("unbound", now.Unbound - had.Unbound), ("no block", now.NoBlock - had.NoBlock),
                ("overflows", now.QueueFull - had.QueueFull), ("traced", now.Traced - had.Traced), ("looks", now.LookAts - had.LookAts), ("no head", now.NoHead - had.NoHead), ("solved", now.Solved - had.Solved), ("dispatched", now.Dispatched - had.Dispatched),
                ("raised", now.Fired - had.Fired), ("starts", now.Starts - had.Starts), ("loops", now.Loops - had.Loops), ("dones", now.Dones - had.Dones), ("to nobody", now.NoFacade - had.NoFacade), ("storms", now.Storms - had.Storms)]));
        }

        private static string Root(float x) => ForCheck.F(x);

        /// <summary>Those of <paramref name="live"/> of whom something else is to be said than the last time.</summary>
        private string Moving(int[] live, string kind, Func<int, string> say, Action<string>? all, string by = " | ")
        {
            var moved = new List<string>();
            foreach (int i in live)
            {
                string who = $"{kind}{i}.{SceneDb.Objects.IdAt(i).Gen}", now = say(i);
                if (_said.GetValueOrDefault(who, "") == now) continue;
                _said[who] = now;
                moved.Add(now.Length == 0 ? $"o{i} no more" : now);
            }
            return ForCheck.List([.. moved], all, by);
        }

        private static string Pose(int i)
        {
            int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
            if (n <= 0) return "";
            var said = new StringBuilder();
            for (int p = first; p < first + n; p++) said.Append(ForCheck.V(SceneDb.PartPos[p])).Append(' ').Append(ForCheck.Q(SceneDb.PartRot[p])).Append(' ').Append(ForCheck.F(SceneDb.PartScale[p])).Append(' ');
            int at = first + Math.Min(1, n - 1);
            return $"o{i} {n}@{first} {ForCheck.V(SceneDb.PartPos[at])} {ForCheck.Bits<Vector3, Quaternion>(SceneDb.PartPos.AsSpan(first, n), SceneDb.PartRot.AsSpan(first, n))} {ForCheck.Bits<float, float>(SceneDb.PartScale.AsSpan(first, n), default)}";
        }

        private static string Plays(int i)
        {
            string runs = string.Join(", ", Enumerable.Range(0, _runN[i]).Select(k =>
            {
                int s = Slot(i, k);
                return $"{_rAnim[s]?.Name} {ForCheck.F(_rPrev[s])}>{ForCheck.F(_rTime[s])} w{ForCheck.F(_rBlend[s])} f{ForCheck.F(_rFade[s])} r{ForCheck.F(_rRate[s])} s{ForCheck.F(_rPosScale[s])} {_rFlags[s]:x}{(_rDone[s] != 0 ? " done" : "")}";
            }));
            string ramps = _speed[i] == 1f && _speedTo[i] == 1f && _speedRate[i] == 0f ? "" : $" at {ForCheck.F(_speed[i])} to {ForCheck.F(_speedTo[i])} by {ForCheck.F(_speedRate[i])}";
            string looks = _visScale[i] == 1f && _visScaleRate[i] == 0f ? "" : $" looks {ForCheck.F(_visScale[i])} to {ForCheck.F(_visScaleTo[i])} by {ForCheck.F(_visScaleRate[i])}";
            string more = _addIn[i] == null ? "" : $" also of {_addIn[i]!.Name}";
            return runs.Length + ramps.Length + looks.Length + more.Length == 0 ? "" : $"o{i} {(runs.Length == 0 ? "none" : runs)}{ramps}{looks}{more}{(SettledIndex(i) ? "" : " settling")}";
        }

        private static string Rate(int i)
            => _rate.Band[i] == 0 && _rate.Held[i] == 0f && _rate.Due[i] == 0 ? "" : $"o{i} band {_rate.Band[i]} due {_rate.Due[i] - RateState.It.Pass} owes {ForCheck.F(_rate.Held[i])}{(_rate.OverduePass[i] == RateState.It.Pass ? " late" : "")}";

        /// <summary>What an animation drives of an object's parts besides where they stand.</summary>
        private static string Driven(int i)
        {
            int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
            var said = new List<string>();
            for (int p = first; p < first + n; p++)
            {
                if (SceneDb.PartLitAnim[p] != 0) said.Add($"p{p - first} light {SceneDb.PartLitAnim[p]} {ForCheck.V(SceneDb.PartLitColour[p])} {ForCheck.F(SceneDb.PartLitRadius[p])} {ForCheck.F(SceneDb.PartLitMul[p])}{(LitMoving(p) ? " moves" : "")}");
                if (SceneDb.PartAlpha[p] != 1f) said.Add($"p{p - first} alpha {ForCheck.F(SceneDb.PartAlpha[p])}");
                if (SceneDb.PartSelfIllum[p] != Vector3.Zero) said.Add($"p{p - first} glow {ForCheck.V(SceneDb.PartSelfIllum[p])}");
                int b = EmitterTable.BlockOf(p);
                if (b < 0) continue;
                var block = new Vector4[EmitterTable.Channels];
                for (int c = 0; c < block.Length; c++) block[c] = EmitterTable.Read(b, c);
                said.Add($"p{p - first} emits {ForCheck.F(block[DbEmitterChannels.ChannelOf(Ctl.EmBirthRate)].X)} {ForCheck.Bits<Vector4, float>(block, default)}");
            }
            return said.Count == 0 ? "" : $"o{i} {(said.Count <= 6 ? string.Join(", ", said) : $"{said.Count} {TexRegistry.OracleHost.Digest(string.Join('\n', said))}: {said[0]}")}";
        }

        /// <summary>Where an object was when it last blew on the grass and parted the mist.</summary>
        private static string Wakes(int i)
        {
            bool blows = (SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Wind) != 0 && SceneDb.ObjSeamPrevPos[i].X != SceneDb.NoPrevPos, parts = SceneDb.ObjMistPrev[i].X != SceneDb.NoPrevPos;
            return !blows && !parts ? "" : $"o{i}{(blows ? $" blew at {ForCheck.V(SceneDb.ObjSeamPrevPos[i])}" : "")}{(parts ? $" walked at {ForCheck.V(SceneDb.ObjMistPrev[i])}" : "")}";
        }

        /// <summary>The bones its skins are drawn with.</summary>
        private static string Skins(int i)
        {
            int first = SceneDb.ObjPartFirst[i], n = _hasSkin[i] ? SceneDb.ObjPartCount[i] : 0;
            var said = new List<string>();
            for (int p = first; p < first + n; p++)
                if (SceneDb.PartBoneBase[p] is >= 0 and int at)
                    said.Add($"p{p - first} {ForCheck.Bits<Matrix4x4, float>((ReadOnlySpan<Matrix4x4>)AlloyRenderer.DbBoneStage(at / BoneCount), default)}");
            return said.Count == 0 ? "" : $"o{i} {string.Join(' ', said)}";
        }

        private static string Looks(int i)
        {
            ref StepLook s = ref _looks[i];
            StepLooks on = _stepRows[i].Look;
            return on == StepLooks.None ? "" : $"o{i} by part {s.Head.Index - SceneDb.ObjPartFirst[i]} at o{s.Target.Index}.{s.Target.Gen}{((on & StepLooks.Ending) != 0 ? " ending" : "")} {ForCheck.Q(s.Rot)} x{ForCheck.F(s.Weight)} within {ForCheck.F(s.YawLimit)}/{ForCheck.F(s.PitchLimit)}/{ForCheck.F(s.MaxDist)}{(s.Aimed != 0 ? $" aimed {ForCheck.F(s.AimYaw)}/{ForCheck.F(s.AimPitch)}" : "")}";
        }

        private static string Marks(DbTable t, char who, Action<string>? all)
            => $"{ForCheck.List([.. Enumerable.Range(0, t.DirtyCount).Select(k => $"{who}{t.DirtyIndex(k)}={(int)t.DirtyAt(t.DirtyIndex(k))}")], all, " ")}";

        private static string Told((string Name, long N)[] of) => of.All(static c => c.N == 0) ? "-" : string.Join(' ', of.Where(static c => c.N != 0).Select(static c => string.Create(CultureInfo.InvariantCulture, $"{c.Name} {c.N}")));

        // ---- a script's hand on what plays ----

        /// <summary>Puts a run of an object, 0 being the newest, at a time and a weight.</summary>
        internal static void Puts(DbId id, int run, float time, float weight = 1f)
        {
            if (run >= _runN[id.Index]) return;
            int s = Slot(id.Index, run);
            (_rTime[s], _rBlend[s], _rRate[s]) = (time, weight, 0f);
        }

        /// <summary>The speed an object's animations are played at from here on, reached over some time.</summary>
        internal static void Hurries(DbId id, float to, float by) { (_speedTo[id.Index], _speedRate[id.Index]) = (to, by); ActiveAdd(id.Index); }

        internal static int CountsOf(DbId id) => _runN[id.Index];

        /// <summary>The numbers one part is posed by, in a digest that takes them all.</summary>
        internal static void Adds(StringBuilder to, int p)
        {
            to.Append(ForCheck.V(SceneDb.PartPos[p])).Append(ForCheck.Q(SceneDb.PartRot[p])).Append(ForCheck.F(SceneDb.PartScale[p])).Append(ForCheck.F(SceneDb.PartAlpha[p])).Append(ForCheck.V(SceneDb.PartSelfIllum[p]))
              .Append(SceneDb.PartLitAnim[p]).Append(ForCheck.V(SceneDb.PartLitColour[p])).Append(ForCheck.F(SceneDb.PartLitRadius[p])).Append(ForCheck.F(SceneDb.PartLitMul[p]));
            int b = EmitterTable.BlockOf(p);
            for (int c = 0; b >= 0 && c < EmitterTable.Channels; c++) { Vector4 v = EmitterTable.Read(b, c); to.Append(ForCheck.F(v.X)).Append('/').Append(ForCheck.F(v.Y)).Append('/').Append(ForCheck.F(v.Z)).Append('/').Append(ForCheck.F(v.W)).Append(' '); }
            to.Append('\n');
        }
    }
}
