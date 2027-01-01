using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>The transform step set aside for one scene of <see cref="TransformOracle"/>: nothing composed yet, nothing said, its
    /// counts at nought, stand-ins for what it asks the engine, and what a frame of it says. Put back at <see cref="Dispose"/>.</summary>
    internal sealed class ForCheck : IDisposable
    {
        private readonly ExtenderLog? _logWas = _log;
        private readonly StepRate _rateWas = *_steps.Rate;
        private readonly LodPeriodState _lodWas = _lodPeriod;
        private readonly int _ungatedWas = _census.UngatedWalks;
        private readonly (byte Band, int Due, int Overdue, float Held)[] _rates = [.. Enumerable.Range(0, SceneDb.MaxObjects).Select(static i => (_rate.Band[i], _rate.Due[i], _rate.OverduePass[i], _rate.Held[i]))];
        private readonly XformGate _gateWas = *_place.Gate;
        private readonly StepLight[] _litWas = [.. Enumerable.Range(0, SceneDb.MaxObjects).Select(static i => _stepRows[i].Light)];
        private readonly (Vector3, long, float, float, bool) _was = (_head->LodEye, _head->LodMark, _head->Interface, TestGuiScale, _controlResolved);
        private readonly (nint, bool) _lod = ((nint)_lodScale, _lodResolved);
        private readonly nint[] _controls = [.. _control];
        private readonly int[] _lost = [.. _saidLost], _rooted = [.. _saidRooted], _deep = [.. _saidDeep];
        private readonly (int, uint[]) _vanished = (_vanishedSaid, [.. _vanishedSeen.AsSpan(0, Window)]);
        private readonly nint _resolve = (nint)ResolvePart, _before = (nint)PoseBefore, _after = (nint)PoseAfter;
        private readonly (Func<DbId, float>?, ObjectBridge.VisualAdjustFn?) _bridge = (ObjectBridge.ObjectVisualScale, ObjectBridge.ObjectVisualAdjust);
        private readonly List<nint> _blocks = [];
        private readonly Dictionary<string, string> _said = new(StringComparer.Ordinal);
        /// <summary>The visual transform a script gave an object: what it adds, turns and scales by, and whether it is still on its way.</summary>
        internal readonly Dictionary<uint, (Vector3 By, Quaternion Turn, float Scale, bool Travels)> Visual = [];
        private Counts _had;
        private readonly int[] _composes = new int[Window];
        private readonly uint[] _roots = new uint[Window];

        /// <summary>Objects a scene of the script may have.</summary>
        private const int Window = 4096;

        internal ForCheck(Action<string> say)
        {
            _log = new ExtenderLog { Tap = say };
            *_steps.Rate = new StepRate { CrowdScale = 1f, Rank1 = float.PositiveInfinity, Rank2 = float.PositiveInfinity, Rank4 = float.PositiveInfinity };
            _census.Clear();
            _lodPeriod = new LodPeriodState();
            for (int i = 0; i < SceneDb.MaxObjects; i++)
            {
                (_rate.Band[i], _rate.Due[i], _rate.OverduePass[i], _rate.Held[i]) = (0, 0, 0, 0f);
                _stepRows[i].Light = StepLight.None;
            }
            *_place.Gate = default;
            ForgetPeriod();
            (_head->LodEye, _head->LodMark) = (new Vector3(float.NaN), -1);
            _head->Interface = 1f;
            TestGuiScale = 1f;
            _saidLost.Clear(); _saidRooted.Clear(); _saidDeep.Clear();
            _vanishedSaid = 0;
            _vanishedSeen.AsSpan(0, Window).Clear();
            ForgetComposed();
            _controlResolved = true;
            _lodScale = null;
            _lodResolved = true;
            for (int k = 0; k < _control.Length; k++) _control[k] = 0;
            _control[(int)DbBehaviorKind.CrossSceneAttach] = (nint)(delegate* unmanaged<IntPtr, float, void>)&Crosses;
            _control[(int)DbBehaviorKind.CrossSceneAttachOffset] = (nint)(delegate* unmanaged<IntPtr, float, void>)&CrossesOff;
            _control[(int)DbBehaviorKind.Attach] = (nint)(delegate* unmanaged<IntPtr, float, void>)&Attaches;
            _control[(int)DbBehaviorKind.AttachNoOrientation] = (nint)(delegate* unmanaged<IntPtr, float, void>)&AttachesUnturned;
            ResolvePart = &ByNumber;
            PoseBefore = null;
            PoseAfter = null;
            ObjectBridge.ObjectVisualScale = id => Visual.TryGetValue(id.Value, out var v) ? v.Scale : 1f;
            ObjectBridge.ObjectVisualAdjust = Adjust;
            _had = Counted();
            Tell();
        }

        /// <summary>The next compose looks at everything that is dirty, and no list or scene pass is known from before.</summary>
        private static void ForgetComposed()
        {
            _dirtyUpTo = 0;
            _partDirtyUpTo = 0;
            cxrs_steps_look_again(_stepper);
            _foldedAt = -1;
            (_foldStamp.Clock, _foldStamp.Composes) = (-1, -1);
            AnimSerialState.SceneFrame.AsSpan(0, 64).Clear();
        }

        public void Dispose()
        {
            _log = _logWas;
            *_steps.Rate = _rateWas;
            _census.Clear();
            (_census.UngatedWalks, _lodPeriod) = (_ungatedWas, _lodWas);
            for (int i = 0; i < SceneDb.MaxObjects; i++)
            {
                (_rate.Band[i], _rate.Due[i], _rate.OverduePass[i], _rate.Held[i]) = _rates[i];
                _stepRows[i].Light = _litWas[i];
            }
            *_place.Gate = _gateWas;
            ForgetPeriod();
            (_head->LodEye, _head->LodMark, _head->Interface, TestGuiScale, _controlResolved) = _was;
            _controls.CopyTo(_control, 0);
            (nint scale, _lodResolved) = _lod;
            _lodScale = (float*)scale;
            _saidLost.Clear(); _saidLost.UnionWith(_lost);
            _saidRooted.Clear(); _saidRooted.UnionWith(_rooted);
            _saidDeep.Clear(); _saidDeep.UnionWith(_deep);
            (_vanishedSaid, uint[] seen) = _vanished;
            seen.CopyTo(_vanishedSeen, 0);
            ResolvePart = (delegate*<nint, int>)_resolve;
            PoseBefore = (delegate*<DbId, float, bool>)_before;
            PoseAfter = (delegate*<DbId, float, bool>)_after;
            (ObjectBridge.ObjectVisualScale, ObjectBridge.ObjectVisualAdjust) = _bridge;
            foreach (nint b in _blocks) NativeMemory.Free((void*)b);
            ForgetComposed();
        }

        /// <summary>What the step counts by period starts over.</summary>
        private static void ForgetPeriod()
        {
            ComposesBy.Clear();
            (_head->LodSwaps, _head->LodHeld, _head->LodSettled) = (0, 0, 0);
        }

        /// <summary>Does object <paramref name="i"/> sit a step out? What a step asks before anything else, once more for the table.</summary>
        private static bool OutOfView(int i)
        {
            if (!_view.On) return false;
            if (_stepRows[i].Light != StepLight.None)
            {
                bool moves = Enumerable.Range(SceneDb.ObjPartFirst[i], SceneDb.ObjPartCount[i]).Any(static p => DbInputs.IsLight(p) && LitMoving(p));
                if (moves || (LightmapBake.SettlingClose && !SettledIndex(i))) return false;
            }
            return cxrs_xforms_out_of_view(_xforms, i) != 0;
        }

        // ---- what the engine would answer ----

        /// <summary>The player's setting of how far a model is drawn in full, or none.</summary>
        internal void LodSetting(float? scale)
        {
            if (scale is not { } v) { _lodScale = null; return; }
            _blocks.Add((nint)(_lodScale = (float*)NativeMemory.Alloc(sizeof(float))));
            *_lodScale = v;
        }

        private void Adjust(DbId obj, ref Vector3 pos, ref Quaternion rot, ref float scale, out bool lerping)
        {
            lerping = false;
            if (!Visual.TryGetValue(obj.Value, out var v)) return;
            pos += Vector3.Transform(v.By, rot);
            rot *= v.Turn;
            scale *= v.Scale;
            lerping = v.Travels;
        }

        private static int ByNumber(nint part) => (int)part - 1;

        [UnmanagedCallersOnly] private static void Crosses(IntPtr self, float dt) { }
        [UnmanagedCallersOnly] private static void CrossesOff(IntPtr self, float dt) => StandIns.Crossed = 1;
        [UnmanagedCallersOnly] private static void Attaches(IntPtr self, float dt) => StandIns.Crossed = 2;
        [UnmanagedCallersOnly] private static void AttachesUnturned(IntPtr self, float dt) => StandIns.Crossed = 3;
        [UnmanagedCallersOnly] private static void Foreign(IntPtr self, float dt) => StandIns.Crossed = 4;
        /// <summary>What the engine's stand-ins, which are plain functions, look at. <see cref="Crossed"/> is written so that no two of the
        /// functions above are one address, <see cref="Bends"/> is how the pose layer turns, <see cref="Heard"/> is told of an event.</summary>
        internal sealed class StandInState
        {
            public int Crossed;
            public Quaternion Bends = Quaternion.Identity;
            public Action<nint>? Heard;
        }
        internal static readonly StandInState StandIns = new();

        /// <summary>A behaviour as the game makes one, on nobody yet: of <paramref name="kind"/>, aimed at a part and its object.</summary>
        internal nint Behaviour(DbBehaviorKind kind, nint target, int part, Vector3 offset = default)
        {
            nint block = (nint)NativeMemory.AllocZeroed(0x200), table = (nint)NativeMemory.AllocZeroed(0x100);   // not-an-offset: room for the largest
            _blocks.Add(block);
            _blocks.Add(table);
            nint control = kind == DbBehaviorKind.Unknown ? (nint)(delegate* unmanaged<IntPtr, float, void>)&Foreign : _control[(int)kind];
            for (int k = 0; k < 0x100 / sizeof(nint); k++) ((nint*)table)[k] = control;   // not-an-offset: every slot of the table
            *(nint*)block = table;
            new CAurBehavior(block) { Target = new Gob(target) };
            new CAurBehaviorAttach(block).Part = part + 1;
            if (kind == DbBehaviorKind.CrossSceneAttachOffset) new CAurBehaviorCrossSceneAttach(block).Offset = offset;
            else new CAurBehaviorAttach(block).Offset = offset;
            return block;
        }

        /// <summary>Puts <paramref name="behaviour"/> on an object: on its shell alone, as an engine function that is not hooked does, or
        /// told to the step as well.</summary>
        internal static void Installs(DbId id, nint behaviour, bool told)
        {
            nint shell = Facade.ObjectShell(id);
            if (shell != 0) new Gob(shell).Attach = new CAurBehavior(behaviour);
            if (told) SetBehavior(id, behaviour);
        }

        /// <summary>The camera the world was drawn with last.</summary>
        internal static void Looks(Vector3 from, Vector3 along, float far = 200f, bool perspective = true, bool valid = true)
        {
            var v = new AlloyView
            {
                View = Matrix4x4.CreateLookAt(from, from + along, MathF.Abs(along.X) + MathF.Abs(along.Y) > 0f ? Vector3.UnitZ : Vector3.UnitY),
                Fovy = 60f, Aspect = 1.5f, Near = 0.1f, Far = far, Perspective = perspective, Valid = valid,
            };
            AlloyCamera.WorldViewForCheck(in v);
        }

        /// <summary>The pose layer's two calls: the first as the services make them, the second turning the second part by <see cref="StandInState.Bends"/>.</summary>
        internal static void Layer(bool on)
        {
            PoseBefore = on ? &Before : null;
            PoseAfter = on ? &After : null;
        }
        private static bool Before(DbId id, float dt) => false;
        private static bool After(DbId id, float dt)
        {
            if (StandIns.Bends.IsIdentity || SceneDb.ObjPartCount[id.Index] < 2) return false;
            SceneDb.PartRot[SceneDb.ObjPartFirst[id.Index] + 1] = StandIns.Bends;
            return true;
        }

        internal static void Moves(DbId id) => Moved(id.Index);
        internal static bool Hangs(int c) => _rows[c].KidOf != 0;
        /// <summary>Another pass over everything, as a change of the pose generation forces.</summary>
        internal static void Again() { _poseGen++; ForgetComposed(); }

        // ---- what a frame says ----

        private struct Counts
        {
            public int Objects, Skipped, Idle, Composed, Parts, SkinOnly, Skinned, Lod, FoldSkips, Reanchored;
            public long Snaps, Deep, BadPart, Cycle, Behaviours, ForeignOnes, Texts, Carried, TooDeep, Unchanged, Grafts, Total, Refreshed, Folds;
        }

        private static Counts Counted() => new()
        {
            Objects = _objects, Skipped = _skipped, Idle = _idle, Composed = _head->Composed, Parts = _head->Parts, SkinOnly = _skinOnly, Skinned = _skinned, Lod = LodGen, FoldSkips = _foldSkipped, Reanchored = _reanchored,
            Snaps = _head->Snaps, Deep = _head->TooDeep, BadPart = _head->NoPart, Cycle = _head->Rings, Behaviours = _head->ByBehaviour, ForeignOnes = _head->Foreign, Texts = _head->Beside, Carried = _head->Placed, TooDeep = _head->DeepKids,
            Unchanged = _head->Unchanged, Grafts = _head->OnPiece, Total = TotalComposes, Refreshed = HitBounds.Refreshed, Folds = HitFeed.Folds,
        };

        /// <summary>What is counted by object, from here on.</summary>
        private void Tell()
        {
            for (int i = 0; i < Window; i++) (_composes[i], _roots[i]) = (ComposeCount[i], _rows[i].TreeGen);
        }

        /// <summary>The rows of what happened since the last call; a kind that says what it said before is left out by the caller.</summary>
        internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? into, string key)
        {
            Action<string>? all = into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n');
            int[] live = [.. Enumerable.Range(1, Math.Max(0, Math.Min(Window, SceneDb.Objects.High) - 1)).Where(SceneDb.Objects.LiveAt)];
            Counts now = Counted(), had = _had;
            _had = now;
            yield return ("world", Moving(live, "w", static i => $"{N(i)} {Place(SceneDb.ObjWorld[i])} r{F(SceneDb.ObjSphere[i].W)} {Bits(SceneDb.ObjWorld.AsSpan(i, 1), SceneDb.ObjSphere.AsSpan(i, 1))}", all));
            yield return ("parts", Moving(live, "p", Parts, all));
            yield return ("placed", Moving(live, "x", static i => $"{N(i)} {V(SceneDb.ObjPos[i])} {Q(SceneDb.ObjRot[i])} x{F(SceneDb.ObjScale[i])}{Shell(i)}", all));
            yield return ("hang", Moving(live, "h", Hang, all));
            yield return ("dirty", $"{Dirties(all)}, {SceneDb.Objects.DirtyTakes - _base.Takes} takes, {SceneDb.Objects.ReMarkClock - _base.Re}+{SceneDb.Parts.ReMarkClock - _base.PartRe} marked again");
            _base = (SceneDb.Objects.DirtyTakes, SceneDb.Objects.ReMarkClock, SceneDb.Parts.ReMarkClock);
            int[] by = [.. ComposesBy];
            yield return ("composed", Told([("in all", (int)(now.Total - had.Total)), ("parts", now.Parts - had.Parts), .. Enumerable.Range(0, (int)ComposeCause.Count).Select(k => ($"by {((ComposeCause)k).ToString().ToLowerInvariant()}", by[k]))])
                         + $"; {List([.. live.Where(i => ComposeCount[i] != _composes[i]).Select(i => $"o{i}x{ComposeCount[i] - _composes[i]}")], all, " ")}; roots {List([.. live.Where(i => _rows[i].TreeGen != _roots[i]).Select(i => $"o{i}x{_rows[i].TreeGen - _roots[i]}")], all, " ")}");
            Tell();
            yield return ("snapped", Told([("snaps", now.Snaps - had.Snaps), ("carried", now.Carried - had.Carried), ("unchanged", now.Unchanged - had.Unchanged), ("off a behaviour", now.Behaviours - had.Behaviours), ("foreign", now.ForeignOnes - had.ForeignOnes),
                ("text offsets", now.Texts - had.Texts), ("on a graft", now.Grafts - had.Grafts), ("cycles", now.Cycle - had.Cycle), ("too deep", now.Deep - had.Deep), ("carries too deep", now.TooDeep - had.TooDeep), ("no part", now.BadPart - had.BadPart), ("reanchored", now.Reanchored - had.Reanchored)]));
            yield return ("stepped", Told([("stepped", now.Objects - had.Objects), ("twice", now.Skipped - had.Skipped), ("idle", now.Idle - had.Idle), ("held", AnimCensusState.WorldStepsHeld), ("of the world", AnimCensusState.WorldSteps), ("ungated", _census.UngatedWalks), ("world passes", AnimCensusState.WorldAnimates),
                ("panel passes", AnimCensusState.PanelAnimates), ("skin only", now.SkinOnly - had.SkinOnly), ("skinned", now.Skinned - had.Skinned), ("deferred", RateState.It.Deferred), ("no camera", RateState.It.NoCamera), ("rigid", RateState.It.Rigid)])
                         + $"; {List([.. live.Where(static i => _runN[i] != 0 || _behavior[i] != 0 || _stepRows[i].ActiveAt != 0).Select(Poses)], all, " | ")}");
            yield return ("gate", Gate(live, all));
            yield return ("levels", Levels(live, now.Lod - had.Lod, all));
            yield return ("lists", $"active {string.Join(' ', ActiveForCheck())}, skins owed {cxrs_steps_skins_owed(_stepper)}, flags {Moving(live, "f", static i => $"o{i}={(uint)_flags[i]:x}{(Marked(i, XformMark.Travels) ? "+travels" : "")}{(_rows[i].Carried != 0 ? "+carries" : "")}", all, " ")}");
            yield return ("hits", $"{now.Refreshed - had.Refreshed} boxes in {now.Folds - had.Folds} folds, {now.FoldSkips - had.FoldSkips} skipped; {Moving(live, "b", static i => $"o{i} r{F(SceneDb.HitObjSphereR[i])} {Bits(SceneDb.HitObjBMin.AsSpan(i, 1), SceneDb.HitObjBMax.AsSpan(i, 1))}", all)}");
            _census.Clear();
            _lodPeriod = new LodPeriodState();
            ForgetPeriod();
            ref StepRate rate = ref RateState.It;
            (rate.Deferred, rate.NoCamera, rate.Rigid, rate.Mid, rate.Far, rate.VeryFar) = (0, 0, 0, 0, 0, 0);
        }

        private (int Takes, long Re, long PartRe) _base = (SceneDb.Objects.DirtyTakes, SceneDb.Objects.ReMarkClock, SceneDb.Parts.ReMarkClock);

        /// <summary>Those of <paramref name="live"/> of whom something else is to be said than the last time.</summary>
        private string Moving(int[] live, string kind, Func<int, string> say, Action<string>? all, string by = " | ")
        {
            var moved = new List<string>();
            foreach (int i in live)
            {
                string who = $"{kind}{i}", now = say(i);
                if (_said.GetValueOrDefault(who) == now) continue;
                _said[who] = now;
                moved.Add(now);
            }
            return List([.. moved], all, by);
        }

        private static string N(int i) => $"o{i}.{SceneDb.Objects.IdAt(i).Gen}";

        private static string Parts(int i)
        {
            int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
            if (n <= 0) return $"o{i} none";
            return $"o{i} {n}@{first} {Place(SceneDb.PartWorld[first + n - 1])} {Bits(SceneDb.PartWorld.AsSpan(first, n), SceneDb.PartScale.AsSpan(first, n))}";
        }

        private static string Shell(int i)
        {
            nint shell = SceneDb.ObjFacade[i];
            if (shell == 0) return "";
            Vector3 at = Facade.ShellPos(shell);
            Quaternion q = Facade.ShellRot(shell);
            return V(at) == V(SceneDb.ObjPos[i]) && Q(q) == Q(SceneDb.ObjRot[i]) ? " told" : $" told {V(at)} {Q(q)}";
        }

        private static string Hang(int i)
        {
            DbId up = SceneDb.ObjAttachTo[i];
            int p = SceneDb.ObjAttachPart[i];
            var kids = new List<int>();
            for (int c = _rows[i].KidHead; c != 0 && kids.Count < 300; c = _rows[c].KidNext) kids.Add(c);
            return $"o{i}{(up.IsNull ? "" : $" on o{up.Index}.{up.Gen} part {(p >= 0 && p < SceneDb.MaxParts && SceneDb.Parts.LiveAt(p) ? $"{p - SceneDb.ObjPartFirst[SceneDb.PartObj[p].Index]} of o{SceneDb.PartObj[p].Index}" : p)} mode {SceneDb.ObjAttachMode[i]}")}"
                 + $"{(_rows[i].KidOf == 0 ? "" : $" carried by o{_rows[i].KidOf}")}{(_attachParent[i].IsNull ? "" : $" told of o{_attachParent[i].Index}")}{(kids.Count == 0 ? "" : $" carries {string.Join(' ', kids)}")}{(Grafted(i) ? $" of o{GraftRoot(i)}" : "")}";
        }

        private static string Dirties(Action<string>? all)
        {
            DbTable t = SceneDb.Objects, pt = SceneDb.Parts;
            var objects = Enumerable.Range(0, t.DirtyCount).Select(k => $"o{t.DirtyIndex(k)}={(int)t.DirtyAt(t.DirtyIndex(k))}").ToArray();
            var parts = Enumerable.Range(0, pt.DirtyCount).Select(k => $"p{pt.DirtyIndex(k)}={(int)pt.DirtyAt(pt.DirtyIndex(k))}").ToArray();
            return $"objects {List(objects, all, " ")}; parts {List(parts, all, " ")}";
        }

        private static string Poses(int i)
        {
            string runs = string.Join(',', Enumerable.Range(0, _runN[i]).Select(k => $"{_rAnim[Slot(i, k)]?.Name}@{F(_rTime[Slot(i, k)])}x{F(_rBlend[Slot(i, k)])}"));
            return $"o{i}{(runs.Length == 0 ? "" : $" {runs}")} band {_rate.Band[i]} owes {F(_rate.Held[i])}{(_behavior[i] != 0 ? BehaviourPlacing(i) ? " driven" : " to be driven" : "")}{(_animAt[i] != 0 && _animAt[i] == AnimSerialState.SceneFrame[SceneDb.ObjScene[i].Index & 63] ? "" : " not reached")}";
        }

        private static string Levels(int[] live, int swaps, Action<string>? all)
            => $"{swaps} swaps, held {_head->LodHeld}, settled {_head->LodSettled}, no camera {_lodPeriod.NoCamera}, {_head->LodN} wanted; {List([.. live.Where(static i => _levels[i].Levels != 0).Select(static i => $"o{i}:{SceneDb.ObjLodShown[i]}of{_levels[i].Levels}@{F(_levels[i].Near)}/{F(_levels[i].Far)}")], all, " ")}; {string.Join(' ', new Lent<int>(_place.LodList, _head->LodN).AsSpan().ToArray())}";

        /// <summary>The view the last walk held objects against, and whom it holds, asked of each once more.</summary>
        private static string Gate(int[] live, Action<string>? all)
        {
            XformGate* g = _place.Gate;
            string planes = Bits(new Lent<CullPlane>(&g->Near, 6).AsSpan(), ReadOnlySpan<float>.Empty);
            int was = g->On;
            g->On = 1;
            string[] held = [.. live.Where(OutOfView).Select(static i => $"o{i}")];
            g->On = was;
            string[] lamps = [.. new Lent<Vector4>(&g->Lamp0, g->LampsN).AsSpan().ToArray().Select(static l => $"{V(l.AsVector3())}~{F(l.W)}")];
            return $"planes {planes} sun {V(g->Sun)} for {F(g->Longest)}, lamps {List(lamps, all, " ")}; out of it {List(held, all, " ")}; crowd {RateState.It.LastSeen} x{F(RateState.It.CrowdScale)}, ranks {F(RateState.It.Rank1)}/{F(RateState.It.Rank2)}/{F(RateState.It.Rank4)}, player o{RateState.It.Player}, eye {V(RateState.It.Eye)}";
        }

        private static string Told((string Name, long N)[] of) => of.All(static c => c.N == 0) ? "-" : string.Join(' ', of.Where(static c => c.N != 0).Select(static c => string.Create(CultureInfo.InvariantCulture, $"{c.Name} {c.N}")));

        internal static string List(string[] of, Action<string>? all, string by)
        {
            if (of.Length <= 3) return of.Length == 0 ? "-" : string.Join(by, of);
            if (all != null) foreach (string s in of) all(s);
            return $"{of.Length} {TexRegistry.OracleHost.Digest(string.Join('\n', of))}: {of[0]}";
        }

        internal static string F(float x) => float.IsNaN(x) ? "NaN" : float.IsInfinity(x) ? x > 0f ? "Infinity" : "-Infinity" : x.ToString("R", CultureInfo.InvariantCulture);
        internal static string V(Vector3 v) => $"{F(v.X)}/{F(v.Y)}/{F(v.Z)}";
        internal static string Q(Quaternion q) => $"{F(q.X)}/{F(q.Y)}/{F(q.Z)}/{F(q.W)}";
        internal static string Place(in Matrix4x4 m) => V(new Vector3(m.M41, m.M42, m.M43));

        /// <summary>A digest of numbers by their bits, in which one that is not a number is as good as another.</summary>
        internal static string Bits<T, U>(ReadOnlySpan<T> a, ReadOnlySpan<U> b) where T : unmanaged where U : unmanaged
        {
            var said = new StringBuilder();
            foreach (float x in MemoryMarshal.Cast<T, float>(a)) said.Append(float.IsNaN(x) ? 0x7fc00000 : BitConverter.SingleToInt32Bits(x)).Append(' ');
            foreach (float x in MemoryMarshal.Cast<U, float>(b)) said.Append(float.IsNaN(x) ? 0x7fc00000 : BitConverter.SingleToInt32Bits(x)).Append(' ');
            return TexRegistry.OracleHost.Digest(said.ToString());
        }
        private static string Bits<T, U>(Span<T> a, Span<U> b) where T : unmanaged where U : unmanaged => Bits((ReadOnlySpan<T>)a, (ReadOnlySpan<U>)b);
        private static string Bits<T, U>(Span<T> a, ReadOnlySpan<U> b) where T : unmanaged where U : unmanaged => Bits((ReadOnlySpan<T>)a, b);
    }
}
