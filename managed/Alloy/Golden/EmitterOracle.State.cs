using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary>The simulation set aside for one scene of <see cref="EmitterOracle"/>: an empty table under a clock of its own, and what
    /// a frame of it says. Put back at <see cref="Dispose"/>, empty.</summary>
    internal sealed class ForCheck : IDisposable
    {
        private readonly (bool, bool, ExtenderLog?, int, int, int, int, int, bool) _was = (Armed, Enabled.V, _log, _dbDumped, _dbBoltDumped, _dbSkipDumped, _dbSkipSeenN, _cenNoScene, _saidHeld);
        private readonly CensusKey[] _seen = [.. _cenSeen];
        private readonly (bool Cam, bool Persp, Vector3 At, Quaternion Rot, Vector3 Fwd) _cam = (FrameInputs.HasCamera, FrameInputs.HasPerspective, FrameInputs.CameraPos, FrameInputs.CameraRot, FrameInputs.SceneCamFwd);
        private readonly (float, float, float, float) _lens = (FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar);
        private readonly (Func<DbId, string, Matrix4x4, DbId>?, Action<DbId, DbId, float>?, Action<DbId, Vector3, Quaternion, bool>?, Action<DbId, DbId>?, Action<DbId>?) _chunkWas
            = (DbInputs.ChunkSpawn, DbInputs.ChunkInit, DbInputs.ChunkPlace, DbInputs.ChunkScene, DbInputs.ChunkDestroy);
        private readonly float* _dtWas = _dt;
        private readonly float* _clock = (float*)NativeMemory.AllocZeroed(sizeof(float));
        private readonly NoTexSaidState _noTexWas = _noTexSaid;
        private readonly List<DbId> _floors = [];
        private readonly List<ModelDef> _walks = [];
        /// <summary>The state of chance of each slot at the last frame, to count what was drawn since.</summary>
        private readonly Dictionary<int, (int Part, uint Rng)> _drew = [];
        private readonly Dictionary<string, ModelDef> _models = new(StringComparer.OrdinalIgnoreCase);
        private readonly int _frameWas = _frame;
        private int _seq;
        private readonly List<Ask> _told = [];

        internal ForCheck(Action<string> say)
        {
            EmitterSim.Reset();
            ResetPeriod();
            _cenSeen.Clear();
            _cenNoScene = 0;
            Array.Clear(_tables.CenMask);
            _frame = 1000;   // which slot is looked at for being forgotten hangs on it
            Tells(Do.BeginAnew);   // an arena that no scene before has made larger
            _log = new ExtenderLog { Tap = say };
            _noTexSaid = new NoTexSaidState();
            _dt = _clock;
            _asks.Told = _told;
            (Armed, _saidHeld) = (true, false);
            Enabled.SetTransient(true);
            Dumps(false);
            DbInputs.ChunkSpawn = (scene, name, world) => _models.TryGetValue(name, out ModelDef? m) ? Spawn(m, scene, name, world) : default;
            DbInputs.ChunkInit = Seam.ObjectFns.InitChunk;
            DbInputs.ChunkPlace = Seam.ObjectFns.PlaceChunk;
            DbInputs.ChunkScene = Seam.ObjectFns.ChunkJoin;
            DbInputs.ChunkDestroy = Seam.ObjectSlots.DestroyRecord;
        }

        public void Dispose()
        {
            EmitterSim.Reset();
            ResetPeriod();
            _asks.Told = null;
            foreach (DbId o in _floors) if (SceneDb.Objects.Valid(o)) HitGrid.Remove(o.Index);
            foreach (ModelDef m in _walks) MeshBvh.Evict(m);
            (bool armed, bool on, _log, _dbDumped, _dbBoltDumped, _dbSkipDumped, _dbSkipSeenN, _cenNoScene, _saidHeld) = _was;
            Armed = armed;
            Enabled.SetTransient(on);
            _cenSeen.Clear();
            foreach (CensusKey k in _seen) _cenSeen.Add(k);
            Array.Clear(_tables.CenMask);
            (FrameInputs.HasCamera, FrameInputs.HasPerspective, FrameInputs.CameraPos, FrameInputs.CameraRot, FrameInputs.SceneCamFwd) = _cam;
            (FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar) = _lens;
            (DbInputs.ChunkSpawn, DbInputs.ChunkInit, DbInputs.ChunkPlace, DbInputs.ChunkScene, DbInputs.ChunkDestroy) = _chunkWas;
            _dt = _dtWas;
            _noTexSaid = _noTexWas;
            _frame = _frameWas;
            NativeMemory.Free(_clock);
        }

        /// <summary>The first few emitters of a session are told of in the log, which takes another way through the walk.</summary>
        internal static void Dumps(bool on) => (_dbDumped, _dbBoltDumped, _dbSkipDumped, _dbSkipSeenN) = on ? (0, 0, 0, 0) : (DbDumpMax, DbDumpMax, DbDumpMax, 0);

        /// <summary>A step of the walk: another frame, or the same one seen again.</summary>
        internal void Step(DbId scene, float dt, bool again = false)
        {
            *_clock = dt;
            StepDb(scene, again ? _seq : ++_seq);
        }

        /// <summary>A model the chunk emitters may ask for by its name.</summary>
        internal void Known(ModelDef m) => _models[m.Name] = m;

        /// <summary>An object as the seam leaves a new one.</summary>
        internal static DbId Spawn(ModelDef m, DbId scene, string name, Matrix4x4 world)
            => SpawnModelChunk(new Dictionary<string, ModelDef> { [name] = m }, scene, name, world);

        /// <summary>A square of ground one can walk on.</summary>
        internal void Floor(DbId scene, Vector3 at, float half) => AddStaticFloorWalkmesh(scene, at, half, _floors, _walks);
        internal void Wall(DbId scene, Vector3 at, float x) => AddStaticWallWalkmesh(scene, at, x, _floors, _walks);

        internal static void Period() => ResetPeriod();
        internal static int SlotFor(int part) => _slotOfPart[part] - 1;
        /// <summary>The next particle of <paramref name="part"/> as somebody else's hand would leave it.</summary>
        internal static void Aged(int part, float age)
        {
            int s = SlotFor(part);
            if (s >= 0) for (int i = 0; i < _tab[s].Live; i++) At(ref _tab[s], i).Age = age;
        }

        // ---- what a frame says ----

        internal IEnumerable<(string Kind, string What)> Rows(Action<string>? all)
        {
            yield return ("walk", $"{Told([("in", _inView), ("out", _outOfView), ("held", _held), ("idle", _idle), ("faded", _fadeExit), ("rate0", _rate0), ("no target", _p2pNoTarget), ("aimed", DbTargets), ("ungated", _ungated),
                ("dead", _dbDead), ("hidden", _dbDisabled), ("nowhere", _dbNoScene), ("elsewhere", _dbOtherScene), ("no def", _dbNoDef)])}, radius {(_dbRMin == float.MaxValue ? "-" : F(_dbRMin))}..{F(_dbRMax)}");
            yield return ("births", Told([("emitters", _emitters), ("particles", _particles), ("born", _spawned), ("died", _died), ("peak", _capPeak), ("capped", _capped), ("lost", _capLost), ("reclaimed", _reclaimed), ("full", _full), ("resets", _resets),
                ("chunks", _chunk), ("spawned", _chunkSpawned), ("refused", _chunkRefused), ("casts", Bounced.Casts), ("hits", Bounced.Hits), ("landed", Bounced.Landed), ("no wind", _windRefused), ("no gust", _gustRefused)]));
            yield return ("slots", $"{Count()} of {_tabN}, arena {_sim.V.Arena}, top {_sim.V.Top}, free spans {_sim.V.FreeN}: {List(Slots(), all, " | ")}");
            yield return ("state", List(States(all), all, " | "));
            yield return ("sleep", List(Sleepers(), all, " | "));
            yield return ("particles", List(Populations(all), all, " | "));
            yield return ("order", List([.. Enumerable.Range(0, _sim.V.DrawnN).Select(static i => SlotDrawn(i)).Select(static s => $"p{_tab[s].Part}@{F(_tab[s].Dist)}/{_tab[s].Order}")], all, " "));
            yield return ("chunks", List(Chunks(), all, " | "));
            yield return ("ask", List([.. _told.Select(One)], all, " | "));
            _told.Clear();
            yield return ("asked", List([.. Enumerable.Range(0, SceneDb.Parts.High).Where(static p => SceneDb.PartDetonate[p] != 0).Select(static p => $"p{p}={SceneDb.PartDetonate[p]}")], all, " "));
        }

        /// <summary>The counts that are not nothing.</summary>
        private static string Told((string Name, int N)[] of) => of.All(static c => c.N == 0) ? "-" : string.Join(' ', of.Where(static c => c.N != 0).Select(static c => Text($"{c.Name} {c.N}")));

        /// <summary>The next state of an emitter's chance, a step of xorshift32.</summary>
        private static uint Mix(uint x)
        {
            x ^= x << 13; x ^= x >> 17; x ^= x << 5;
            return x == 0 ? 0x1234567u : x;
        }

        private static int Count() { int n = 0; for (int i = 0; i < _tabN; i++) if (_tab[i].Part >= 0) n++; return n; }

        private string[] Slots()
        {
            var said = new List<string>();
            for (int i = 0; i < _tabN; i++)
            {
                ref Slot s = ref _tab[i];
                if (s.Part < 0) { if (_drew.Remove(i)) said.Add($"{i} is free"); continue; }
                uint from = _drew.TryGetValue(i, out var was) && was.Part == s.Part ? was.Rng : Mix((uint)s.Part * 0x9e3779b9u + SceneDb.PartObj[s.Part].Gen + 1u);
                int drawn = 0;
                for (uint x = from; x != s.Rng && drawn < 1 << 20; drawn++) x = Mix(x);
                if (drawn == 1 << 20) drawn = -1;   // another tenant of the same part
                _drew[i] = (s.Part, s.Rng);
                said.Add(Text($"{i} p{s.Part}.{SceneDb.PartObj[s.Part].Gen} m{s.Mode}/{s.Mover}{(s.Chunk ? " chunks" : "")}{(s.ChunkActive ? "+" : "")}{(s.Opened ? "" : " unopened")} {s.Live}/{s.Cap}@{s.Base} {(_frame - s.Seen is var ago && ago == 0 ? "" : ago < 118 ? "unseen " : $"unseen {ago} ")}o{s.Gob}/{s.Order}, ")
                    + Text($"{s.Rng:x8} +{drawn}{(s.TexWait != 0f ? $" waits {F(s.TexWait)}" : "")}{(s.Tex != 0 ? " tex" : "")}"));
            }
            return [.. said];
        }

        /// <summary>What a slot keeps from frame to frame: the digest of all of it, and where it stands and how far its clocks are in words.</summary>
        private static string[] States(Action<string>? all)
        {
            var said = new List<string>();
            for (int i = 0; i < _tabN; i++)
            {
                if (_tab[i].Part < 0) continue;
                ref EmitMut m = ref _tab[i].Mut;
                string each = Text($"p{_tab[i].Part} {m.Seeded}{m.Birthing} fast {m.FastSteps} at {V(m.Pos)} was {V(m.PrevPos)} owner {V(m.PrevWorldPos)} left {V(m.P2pLeftover)} acc {F(m.SpawnAcc)} clock {F(m.ModeClock)}, ")
                    + Text($"turn {Q(m.Orient)} was {Q(m.PrevRot)} owner {Q(m.PrevWorldRot)}, axes {V(m.Bx)} {V(m.By)} {V(m.Bz)}, bolt {V(m.BoltLastPos)} by {V(m.BoltLastDelta)}");
                all?.Invoke(each);
                said.Add($"p{_tab[i].Part} {TexRegistry.OracleHost.Digest(each)} {V(m.Pos)}{(m.SpawnAcc == 0f ? "" : $" acc {F(m.SpawnAcc)}")}{(m.ModeClock == 0f ? "" : $" clock {F(m.ModeClock)}")}{(m.FastSteps == 0 ? "" : Text($" fast {m.FastSteps}"))}");
            }
            return [.. said];
        }

        private static string[] Sleepers()
        {
            var said = new List<string>();
            for (int p = 0; p < _tables.SleepIdxPlus1.Length; p++)
            {
                if (_tables.SleepIdxPlus1[p] <= 0) continue;
                ref SleepEntry s = ref _tables.Sleep[_tables.SleepIdxPlus1[p] - 1];
                said.Add(Text($"p{p} {s.Kind}.{s.OutPlane} r{F(s.Radius)} at {V(s.Pos)}{(s.HadBlock != 0 ? " driven" : "")}{(s.WasInView != 0 ? "" : " out")}"));
            }
            return [.. said];
        }

        /// <summary>Every particle of a slot in its order: the digest of all their bits, and the last one born in words.</summary>
        private static string[] Populations(Action<string>? all)
        {
            var said = new List<string>();
            for (int i = 0; i < _tabN; i++)
            {
                if (_tab[i].Part < 0 || _tab[i].Live <= 0) continue;
                string[] each = [.. Enumerable.Range(0, _tab[i].Live).Select(k => One(At(ref _tab[i], k), RecordAt(_tab[i].Base + k)))];
                if (all != null) foreach (string e in each) all($"p{_tab[i].Part} {e}");
                said.Add($"p{_tab[i].Part} {each.Length} {TexRegistry.OracleHost.Digest(string.Join('\n', each))} {each[^1][..each[^1].IndexOf(" roll", StringComparison.Ordinal)]}");
            }
            return [.. said];
        }

        /// <summary>Everything an emitter is stepped by, every number to its last bit. Of the texture whether there is one.</summary>
        private static string One(Ask a)
            => Text($"p{a.Part}.{a.PartGen} o{a.Obj}.{a.Gen} m{a.Mode}/{a.Kind}/{a.Flags} order {a.Order}{(a.Tex != 0 ? " tex" : "")} of {a.Model:x8}")
             + Said([("chunk", a.Chunk), ("looped", a.Looped), ("trail", a.Trail), ("owned", a.HasOwner), ("aimed", a.HasTarget), ("scene", a.HasScene), ("faded", a.Faded), ("asked", a.Detonate), ("pending", a.TexPending), ("taken", a.Taken), ("worn", a.OnCreature), ("flies", a.Projectile)])
             + Text($" cone {F(a.ConeCap)} wind {F(a.WindStrength)} rate {F(a.BirthRate)} life {F(a.Life)} speed {F(a.Velocity)}+{F(a.RandVel)} spread {F(a.Spread)} spin {F(a.Spin)} mass {F(a.Gravity)} bounce {F(a.Bounce)} ")
             + Text($"curve {F(a.CombineTime)}/{F(a.Bezier2)}/{F(a.Bezier3)} pull {F(a.Drag)}/{F(a.Pull)}/{F(a.DeadSpace)} from {F(a.SpawnX)}/{F(a.SpawnY)} blur {F(a.BlurLength)} bolt {F(a.BoltDelay)}/{F(a.BoltRadius)}/{F(a.ZigZag)} ")
             + Text($"cells {F(a.FrameStart)}-{F(a.FrameEnd)} size {F(a.SizeStart)} x{F(a.Scale)}/{F(a.PartScale)} at {V(a.WorldPos)} {Q(a.WorldRot)} owner {V(a.OwnerPos)} {Q(a.OwnerRot)} target {V(a.TargetPos)} {Q(a.TargetRot)} tint {V(a.Tint)}");
        private static string Said((string Name, bool Is)[] of) => string.Concat(of.Where(static x => x.Is).Select(static x => $" {x.Name}"));

        private static string One(Particle p, int record)
            => Text($"#{record} {V(p.Pos)} v{V(p.Vel)} age {F(p.Age)} roll {F(p.Roll)} cell {p.Frame}+{F(p.FrameTime)} was {V(p.PrevPos)} q{Q(p.Quat)} n{V(p.SplatNormal)}{(p.Splat != 0 ? " lies" : "")}{(p.InhDecay != 0f || p.InhVel != default ? $" with {V(p.InhVel)}*{F(p.InhDecay)}" : "")}");

        private static string[] Chunks()
        {
            var said = new List<string>();
            for (int r = 0; r < _sim.V.ChunkN; r++)
            {
                DbId id = ChunkOf(r);
                if (id.IsNull && ChunkFlag(r) == 0) continue;
                said.Add(!SceneDb.Objects.Valid(id) ? $"#{r}={(id.IsNull ? "none" : "gone")}:{ChunkFlag(r)}"
                    : Text($"#{r}=o{id.Value}:{ChunkFlag(r)} {(SceneDb.ObjScene[id.Index].IsNull ? "nowhere" : "in")} {V(SceneDb.ObjPos[id.Index])} {Q(SceneDb.ObjRot[id.Index])} x{F(SceneDb.ObjScale[id.Index])} {DbAnim.CurrentAnimation(id) ?? "-"}"));
            }
            if (_chunks.PendingDestroy.Count != 0) said.Add($"{_chunks.PendingDestroy.Count} to destroy");
            return [.. said];
        }

        internal static string List(string[] of, Action<string>? all, string by)
        {
            if (of.Length <= 3) return of.Length == 0 ? "-" : string.Join(by, of);
            if (all != null) foreach (string s in of) all(s);
            return $"{of.Length} {TexRegistry.OracleHost.Digest(string.Join('\n', of))}: {of[0]}";
        }

        internal static string F(float x) => float.IsNaN(x) ? "NaN" : float.IsInfinity(x) ? x > 0f ? "Infinity" : "-Infinity" : x.ToString("R", CultureInfo.InvariantCulture);
        internal static string V(Vector3 v) => $"{F(v.X)}/{F(v.Y)}/{F(v.Z)}";
        private static string Q(in Quat q) => $"{F(q.W)}/{F(q.X)}/{F(q.Y)}/{F(q.Z)}";
        internal static string Text(FormattableString s) => FormattableString.Invariant(s);
    }
}

internal static unsafe partial class AlloyWind
{
    /// <summary>The wind set aside: armed, still, its noise from one seed.</summary>
    internal sealed class ForCheck : IDisposable
    {
        private readonly (int, float, float, float, float, float, Vector3, ulong, bool, int) _was = (_count, _accum, _t, _period, _maxYaw, _maxPitch, _base, _rng, _armed, _tickedSeq);
        private readonly RustP18WindSourceRec[] _srcWas = _src.AsSpan(0, _count).ToArray();
        private readonly (float[], float[]) _fields = (_fieldA, _fieldB);

        internal ForCheck()
        {
            (_fieldA, _fieldB) = (new float[Cells], new float[Cells]);
            (_count, _accum, _t, _period, _maxYaw, _maxPitch, _base, _rng, _armed) = (0, 0f, 0f, DefaultPeriod, DefaultMaxYaw, DefaultMaxPitch, default, 71, true);
            Fill(_fieldA); Fill(_fieldB);
        }

        internal static void Blows(Vector3 wind, float yaw = DefaultMaxYaw, float pitch = DefaultMaxPitch, float period = DefaultPeriod) => (_base, _maxYaw, _maxPitch, _period) = (wind, yaw, pitch, period);
        internal static void Arm(bool on) => _armed = on;

        internal static string Said()
            => EmitterSim.ForCheck.Text($"{_count} gusts{(_count == 0 ? "" : ": " + string.Join(", ", _src.AsSpan(0, Math.Min(_count, 3)).ToArray().Select(static s => $"{EmitterSim.ForCheck.V(s.Pos)} r{EmitterSim.ForCheck.F(s.Radius)} {EmitterSim.ForCheck.F(s.Life)}/{EmitterSim.ForCheck.F(s.Duration)} x{EmitterSim.ForCheck.F(s.Strength)}")))}");

        public void Dispose()
        {
            (_count, _accum, _t, _period, _maxYaw, _maxPitch, _base, _rng, _armed, _tickedSeq) = _was;
            (_fieldA, _fieldB) = _fields;
            _srcWas.CopyTo(_src, 0);
        }
    }
}

internal static unsafe partial class Particles
{
    /// <summary>What the pass was handed this frame and what it made of it.</summary>
    internal static IEnumerable<(string Kind, string What)> RowsForCheck(Action<string>? all)
    {
        PartTableState st = _st;
        yield return ("handed", EmitterSim.ForCheck.List([.. Enumerable.Range(0, st.OrderGen == AlloyRenderer.PassGen ? st.OrderN : 0).Select(HandedForCheck)], all, " | "));
        Matrix4x4 view = Matrix4x4.Transpose(Matrix4x4.CreateFromQuaternion(FrameInputs.CameraRot));
        view.Translation = -Vector3.Transform(FrameInputs.CameraPos, view);
        int at = StageForCheck(view, out Vector3 eye, out int groups);
        ParticleRec[] recs = at == 0 ? [] : VkRecords.ToArray();
        yield return ("drawn", EmitterSim.ForCheck.Text($"{at} in {groups} groups, eye {EmitterSim.ForCheck.V(eye)}, {TexRegistry.OracleHost.Digest(Convert.ToHexString(MemoryMarshal.AsBytes(recs.AsSpan())))}: ")
            + EmitterSim.ForCheck.List([.. Enumerable.Range(0, at == 0 ? 0 : st.DrawN).Select(static i => EmitterSim.ForCheck.Text($"p{_st.Tab[_st.SSlot[_st.Draw[i]]].Part} class {_st.SCls[_st.Draw[i]]} {_st.Wrote[i]} from {MemoryMarshal.Cast<uint, System.Runtime.Intrinsics.Vector128<uint>>(_st.Span)[i][0]}"))], all, " | "));
        PassEndsForCheck();
    }

    private static int StageForCheck(Matrix4x4 view, out Vector3 eye, out int groups) => StageVk(&view, false, out eye, out _, out groups);
    private static void PassEndsForCheck() => AlloyRenderer.PassGen++;

    private static string HandedForCheck(int i)
    {
        ref Emit e = ref _st.Tab[_st.Order[i]];
        return EmitterSim.ForCheck.Text($"p{e.Part} {e.PartCount} of {e.PartRoom}{(e.DbTex != 0 ? " tex" : "")}{(e.Parts.IsNone ? " nowhere" : "")} rows {e.RecCap}@{e.RecBase}, look {EmitterSim.ForCheck.F(e.Emissive)}{(e.EmissiveSettled ? "" : "?")}");
    }
}

internal static unsafe partial class PostChain
{
    /// <summary>Whether the frame has light above white, without which no material's look is drawn.</summary>
    internal static void ArmedForCheck(bool on) => Armed = on;
}

internal static partial class GroundMist
{
    /// <summary>What the emitters gave the mist, and what their blasts did to it.</summary>
    internal static string EmittedForCheck()
    {
        GroundMistState s = _s;
        MistSource[] all = [.. s.Source.AsSpan(0, s.Sources)];
        if (!s.Any && all.Length == 0) return "no mist";
        var depths = new System.Text.StringBuilder();
        foreach (float d in s.Depth) depths.Append(BitConverter.SingleToInt32Bits(d)).Append(' ');
        return $"mist {TexRegistry.OracleHost.Digest(depths.ToString())} of {EmitterSim.ForCheck.List([.. all.Select(static x => $"{EmitterSim.ForCheck.V(x.At)} r{EmitterSim.ForCheck.F(x.Reach)} up {EmitterSim.ForCheck.F(x.Rise)}")], null, " | ")}";
    }
}
