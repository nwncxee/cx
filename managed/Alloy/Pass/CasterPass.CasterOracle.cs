using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class CasterPass
{
    /// <summary>The shadow slot of a frame as <see cref="CasterOracle"/> reads it: the renderer's own <see cref="OnPassSlot"/> and
    /// <see cref="VkFlush"/> on a device that makes nothing. What they list, keep, queue and send is said field by field; what the
    /// device would hold after it is played into copies, which must say what the lists do.</summary>
    internal sealed class ForCheck : IDisposable
    {
        /// <summary>One light of the frame, which the light rig would have recorded.</summary>
        internal readonly record struct Lamp(int Id, Vector3 At, float Reach, bool Carried = false);

        private const int Listed = 24, Few = 4;
        private const float Steps = 1000f;
        private readonly Action<bool, string> _expect;
        private readonly bool _whole;
        private readonly ExtenderLog _quiet = new();
        private readonly Stack<Action> _back = new();
        private readonly List<(string Kind, string What)> _rows = [];
        private readonly Dictionary<string, string> _saidBefore = new(StringComparer.Ordinal);
        private readonly Dictionary<int, string> _textures = [];
        private string _planes = "";
        private readonly List<string> _asked = [], _chunks = [];
        private long[] _from = [];
        private VkBackend _dev = null!;
        // what the device has of the two sources and of the bounds
        private CasterSrcRec[] _source = [];
        private Sphere[] _bounds = [];
        private bool _reached;
        private List<string> _keptBefore = [];

        internal readonly List<Lamp> Lamps = [];
        /// <summary>Has a content pair its shadow twin: yes, no, or not yet.</summary>
        internal bool? Twins = true;
        /// <summary>The gather or the recorder refuses.</summary>
        internal bool GatherRefuses, RecordRefuses;
        /// <summary>How many cubes the lightmap asks for behind the frame's views.</summary>
        internal int Bakes;
        /// <summary>The seats that the colour pass touched are told by their number and not as they were touched.</summary>
        internal bool InOrder { get; init; }
        /// <summary>A frame in which the shadow slot is not reached.</summary>
        internal bool Skipped;

        internal ForCheck(bool whole, Action<bool, string> expect)
        {
            (_whole, _expect) = (whole, expect);
            Keep((_log, _armed, _vk), static v => (_log, _armed, _vk) = v);
            Keep((_cascades, _mapSize, _cubeLights, _cubeSize, _cubeDynSize, _cubeDynPages, _sunSplitCfg), static v =>
                (_cascades, _mapSize, _cubeLights, _cubeSize, _cubeDynSize, _cubeDynPages, _sunSplitCfg) = v);
            Keep((_dynPageSlot, _dynPageMask, _dynPageValid), static v => (_dynPageSlot, _dynPageMask, _dynPageValid) = v);
            Keep(FramePump.Available, static v => FramePump.Available = v); Keep(GameGate.InModule, static v => GameGate.InModule = v);
            Keep(AlloyDevice.VulkanMade, static v => AlloyDevice.SeatForCheck(v));
            Keep((FrameInputs.HasSun, FrameInputs.SunDir, FrameInputs.HasCamera, FrameInputs.CameraPos, FrameInputs.HasSceneCam, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd),
                static v => (FrameInputs.HasSun, FrameInputs.SunDir, FrameInputs.HasCamera, FrameInputs.CameraPos, FrameInputs.HasSceneCam, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd) = v);
            Keep((FrameInputs.HasPerspective, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar, FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse),
                static v => (FrameInputs.HasPerspective, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar, FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse) = v);
            Keep((FrameInputs.Interior, FrameInputs.AreaExtent, FrameInputs.AreaPtr, FrameInputs.HasFocus, FrameInputs.Focus), static v =>
                (FrameInputs.Interior, FrameInputs.AreaExtent, FrameInputs.AreaPtr, FrameInputs.HasFocus, FrameInputs.Focus) = v);
            (_log, _armed) = (_quiet, true);
            (_cascades, _mapSize, _cubeLights, _cubeSize, _cubeDynSize, _cubeDynPages, _sunSplitCfg) = (4, 2048, 6, 512, 256, 3, true);
            (_dynPageSlot, _dynPageMask, _dynPageValid) = (new int[3], new int[3], new bool[3]);
            (FramePump.Available, GameGate.InModule) = (true, true);
            Fresh();
            _back.Push(Fresh);
            _back.Push(static () => { GrassField.CastsForCheck(null); Weather.WetForCheck(false); FrameInputs.ResetLocalLights(0); CasterGatherVk.SeatForCheck(null); });
            Device();
            Day(new Vector3(0.25f, 0.5f, -1f));
            Sees(new Vector3(30, -20, 15), new Vector3(30, 10, 0));
            (FrameInputs.AreaExtent, FrameInputs.AreaPtr) = (new Vector2(160, 160), 1);
            _from = Counts();
        }

        public void Dispose() { while (_back.Count > 0) _back.Pop()(); }

        private void Keep<T>(T was, Action<T> put) => _back.Push(() => put(was));

        /// <summary>Nothing is listed, kept or counted, as when a session begins.</summary>
        private static void Fresh()
        {
            Release("");
            foreach (Array a in (Array[])[_dynStamp, _held.MoveHits, _liveStamp, _liveIdxSeq, _liveVisit, _gDirtyMark, _cubeFade, CubeFade, _cubeMovedAt, _cubeMovedPrev, _cubeLastPos, _cubeKeyPos,
                     _cubeKeyFar, _cubeHeldRun, _cubeRoam, _dynHeldRun, _dynPageValid, _dynPageMask, _dynPageNear, CubeDynNear, CubeLight, CubeLightId, CubeDynSphere, CascadeVp, CascadeTexel, CascadeRange, CascadeFitRadius,
                     _sunFitC, _sunKeyVp, _sunKeyCombined, _sunDynVp, _bakeWhy, _sunStaticL, _dbTexMask.Keys, _streamMask.DynamicGhost]) Array.Clear(a);
            foreach (Array a in (Array[])[_liveDyn, _liveSkinned, _liveCreature, _liveObj, _liveOff, _liveGenOf, _liveCx, _liveCy, _liveCz, _liveR, _liveIdxCount, _liveFirst, _liveBaseVert, _liveVao, _livePrim, _liveItem,
                     _liveSlot, _liveIdx, _liveTex, _liveCut, _liveContent, _liveOpaque, _liveBlend, _liveFade, _gSrc, _gKey, _gLive, _gVao, _gPrim, _gTex, _gContent, _gStart, _gLen, _gStage, _gTexId, _gCut, _gAt, _gDynN]) Array.Clear(a);
            AlloyRenderer.CasterMotionForgottenForCheck();
            _streamMask.Pending.Clear();
            (_frameSeq, _cascadeStamp, _cubeStamp, _coverStamp, _frames, _loggedOnce, _noSunLogged) = (0, -1, -1, -1, 0, true, false);
            (_collectSeq, _collectedAt, _lastCollectFrame, _liveEpoch, _gCollectSeq, _listVer, _gListVer) = (0, -1, -1, -1, -1, 0, 0);
            (_gN, _gGroups, _gDrawN, _gMasked, _gCreatures, _gDirtyN, _dMoverCount, _sMoverCount, _dPrevCount, _visitN, _offN, _offOverflow) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, false);
            (_admit.N, _admit.Overflow, _admit.StagedLiveCount) = (0, false, -1);
            (_streamMask.SplitCount, _held.N, _moverClusters.DynCount, _moverClusters.EvCount) = (0, 0, 0, 0);
            _gInc.ResetFull();
            (_coverKeyVp, _coverC) = (default, default);
            (_rxValid, _rxForce, _rxPending, _sunUpX, _coverUpX, _cubeNearSeen) = (false, false, false, false, false, 0f);
            (_was.SunDark, _was.InModule, _was.Available, _probeLeft) = (false, false, false, 0);
            (_sky.GenAt, _gStaged, _sunRan, _cubeRan, _sunScanned, _cubeScanned, _frameInvalidate) = (-1, false, false, false, false, false, false);
            (_qN, CubeDynSphereGen, SunFocusLive) = (0, 0, default);
            RustHost.P18PassLightCasterConfigurePool(_cubeDynPages);
        }

        // ---- what a frame is told ----

        /// <summary>A device that was never seen before, with the caster programs made.</summary>
        internal void Device()
        {
            VkBackend vk = _dev = VkBackend.Headless(_quiet, 64);
            vk.Fake!.Gather = Gathered;
            vk.Fake.Casters = Recorded;
            vk.Fake.Twin = _ => Twins;
            vk.Fake.BakeCubes = () => { for (int k = 0; k < Bakes; k++) _asked.Add($"bake {k} {(VkBakeCube(k, Bakes, 128, new Vector3(5 + 10 * k, 10, 3), 0.1f, 12f) ? "queued" : "refused")}"); };
            AlloyDevice.SeatForCheck(vk);
            CasterGatherVk.SeatForCheck(vk);
            _vk = new CasterVkState
            {
                Dev = vk, Plain = new VkCastProg { Rust = 1, RustDev = vk.Handle, Label = "solid", Bytes = 16, AtDither = 0, AtEnv = 4 },
                Mask = new VkCastProg { Rust = 2, RustDev = vk.Handle, Label = "masked", Bytes = 16, AtDither = 0, AtEnv = 4 },
            };
            for (int f = 0; f < MeshArena.Formats; f++) _vk.Layouts[f] = vk.CreateVertexLayout(MeshArena.VkLayout((MeshArena.Fmt)f));
            _expect(VkEnsureCuts(vk, _vk), "the cut blocks are laid out");
            (_source, _bounds) = ([], []);
            AlloyRenderer.CastBoundsLostForCheck();
        }

        /// <summary>The device is lost: a frame without one, then another.</summary>
        internal void LoseDevice()
        {
            FramePump.Available = false;
            OnPassSlot();
            Device();
            FramePump.Available = true;
        }

        /// <summary>The images of the bake were moved to other memory.</summary>
        internal void ImagesMove() => _dev.Fake!.Moves++;

        internal static void Day(Vector3 dir) => (FrameInputs.HasSun, FrameInputs.SunDir, FrameInputs.HasAreaDiffuse, FrameInputs.AreaDiffuse) = (true, dir, true, Vector3.One);
        internal static void Dark() => FrameInputs.AreaDiffuse = default;
        internal static bool Interior { set => FrameInputs.Interior = value; }
        internal static bool Wet { set => Weather.WetForCheck(value); }
        internal static int Grass { set => GrassField.CastsForCheck(value); }

        /// <summary>The camera, and the player where it looks.</summary>
        internal static void Sees(Vector3 eye, Vector3 at)
        {
            (FrameInputs.HasCamera, FrameInputs.CameraPos, FrameInputs.HasSceneCam, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd) = (true, eye, true, eye, Vector3.Normalize(at - eye));
            (FrameInputs.HasPerspective, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar) = (true, 60f, 1.5f, 0.1f, 200f);
            (FrameInputs.HasFocus, FrameInputs.Focus) = (true, at);
        }

        /// <summary>Restart sizes: how many cascades and cubes, how many pages movers have, and whether the sun has a layer for them.</summary>
        internal void Sizes(int cascades, int cubes, int pages, bool sunSplit)
        {
            (_cascades, _cubeLights, _cubeDynPages, _sunSplitCfg) = (cascades, cubes, pages, sunSplit);
            (_dynPageSlot, _dynPageMask, _dynPageValid) = (new int[Math.Max(pages, 1)], new int[Math.Max(pages, 1)], new bool[Math.Max(pages, 1)]);
            Fresh();
            Device();
        }

        // ---- a frame ----

        /// <summary>The shadow slot, behind the light rig and ahead of the colour pass.</summary>
        internal void Bake()
        {
            _rows.Clear(); _asked.Clear(); _chunks.Clear();
            _frames = 0;
            FrameInputs.ResetLocalLights(Lamps.Count);
            foreach (Lamp l in Lamps) FrameInputs.RecordLocalLight(l.Id, l.At, l.Reach, Vector3.One, l.Carried);
            if (Skipped) return;
            _reached = true;
            if (InOrder) AlloyRenderer.CasterTouchedInOrderForCheck();
            long collects = _collects, visited = _visitSum;
            int seq = _collectSeq, list = _listVer, gen = _liveGen;
            AlloyStand stand = AlloyGate.StandForCheck(AlloyStand.Alloy);
            try { OnPassSlot(); }
            finally { AlloyGate.StandForCheck(stand); }
            if (_collectedAt != _frameSeq) { _rows.Add(("list", "not looked at")); }
            else
            {
                string how = _collects != collects ? "collected" : _liveGen != gen ? "admitted" : "walked";
                _rows.Add(("list", string.Create(Inv, $"{how}, {_visitSum - visited} looked at, {_liveCount} cast{(_listVer != list ? ", another list" : "")}{(_collectSeq != seq ? ", numbered anew" : "")}{(_frameInvalidate ? ", everything baked again" : "")}{(_rxForce ? ", another view" : "")}{(_gStaged ? "" : ", not staged")}")));
            }
            _rows.Add(("casters", Casters()));
            _rows.Add(("movers", Movers()));
            _rows.Add(("clusters", $"dyn {Spheres(_moverClusters.Dyn, _moverClusters.DynCount)} | events {Spheres(_moverClusters.Ev, _moverClusters.EvCount)}"));
            _rows.Add(("batches", Batches()));
            _rows.Add(("draws", Draws()));
            _rows.Add(("planes", _planes));
            _rows.Add(("asked", _asked.Count == 0 ? "nothing" : string.Join(" | ", _asked)));
            _rows.Add(("views", Views(_vk.Queued)));
            _rows.Add(("bracket", Commands(_vk.Cmds)));
            _rows.Add(("sun", Sun()));
            _rows.Add(("cubes", Cubes()));
            _rows.Add(("cover", Cover()));
            Sound();
        }

        /// <summary>What the colour frame does with it, behind its own uploads.</summary>
        internal void Flush()
        {
            if (!_reached) { _rows.Clear(); _rows.Add(("list", "not reached")); return; }
            _reached = false;
            _asked.Clear();
            (int grass, int grassDyn, bool water, bool fresh) = (_vk.GrassStatic, _vk.GrassDyn, _vk.CoverWaterPending, _coverNew);
            var cl = new CommandList("caster oracle", 1 << 16, _quiet);
            bool ok = VkFlush(cl, trace: false);
            string s = $"{(ok ? "done" : "refused")}{(grass != 0 ? $", grass {grass:x}" : "")}{(grassDyn != 0 ? $", moving grass {grassDyn:x}" : "")}{(water ? ", water into the cover" : "")}{(fresh ? ", the cover read back" : "")}";
            _rows.Add(("flush", $"{s}: {(_chunks.Count == 0 ? "nothing" : string.Join(" | ", _chunks))}; {string.Join(" | ", _asked)}; {Commands(cl)}{TwinsSaid()}"));
            _rows.Add(("kept", Kept()));
            _rows.Add(("counts", Counted()));
        }

        /// <summary>The rows of the frame; a kind that says what it said the frame before is left out.</summary>
        internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? said, string step)
        {
            foreach ((string kind, string what) in _rows)
            {
                said?.Append(step).Append(" / ").Append(kind).Append('\n').Append(what).Append('\n');
                if (_saidBefore.GetValueOrDefault(kind) == what) continue;
                _saidBefore[kind] = what;
                yield return (kind, what);
            }
        }

        // ---- in place of Rust ----

        private static ReadOnlySpan<T> Given<T>(nint at, int n) where T : unmanaged => MemoryMarshal.Cast<byte, T>(Native.Records((T*)at, n));

        private bool Gathered(RustAlloyGatherArgs a, nint data, int[] dirty)
        {
            bool full = (a.Flags & RustHost.GatherFull) != 0;
            string marks = full ? "all" : dirty.Length == 0 ? "none" : List([.. dirty.Select(Int)]);
            switch (a.Op)
            {
                case RustHost.GatherOpSpheres:
                    var bounds = Given<Sphere>(data, a.N);
                    if (_bounds.Length != a.N) Array.Resize(ref _bounds, a.N);
                    if (full) bounds.CopyTo(_bounds); else foreach (int i in dirty) if ((uint)i < (uint)a.N) _bounds[i] = bounds[i];
                    for (int i = 0; i < a.N; i++)
                        if (AlloyRenderer.CastOk(i) && !Same(in _bounds[i], in bounds[i])) { _expect(false, $"seat {i}'s bound moved and is not among those sent"); break; }
                    return true;
                case RustHost.GatherOpBegin:
                    var src = Given<CasterSrcRec>(data, a.N);
                    if (GatherRefuses) { _asked.Add("the source is refused"); return false; }
                    int had = _source.Length;
                    if (had != a.N) Array.Resize(ref _source, a.N);
                    if (full) src.CopyTo(_source);
                    else
                    {
                        foreach (int d in dirty) if ((uint)d < (uint)a.N) _source[d] = src[d]; else _expect(false, $"record {d} of {a.N} is said to have changed");
                        if (a.AppendFrom >= 0) src[a.AppendFrom..].CopyTo(_source.AsSpan(a.AppendFrom));
                    }
                    for (int d = 0; d < a.N; d++)
                        if (!Same(in _source[d], in src[d])) { _expect(false, $"record {d} is {Src(src[d])}, and was sent as {Src(_source[d])}"); break; }
                    _asked.Add(string.Create(Inv, $"source {a.N} in {a.Groups}, {marks}{(a.AppendFrom >= 0 ? $", new from {a.AppendFrom}" : "")}"));
                    _planes = (string.Join(" / ", Enumerable.Range(0, 6).Select(k => { Vector4 p = a.Planes[k]; return $"{Num(p.X)} {Num(p.Y)} {Num(p.Z)} {Num(p.W)}"; })));
                    return true;
                case RustHost.GatherOpDynamic:
                    _asked.Add($"moving source {a.N}: {List([.. Given<CasterSrcRec>(data, a.N).ToArray().Select(static r => Src(r))])}");
                    return true;
                default:
                    var views = Given<CasterViewRec>(data, a.N);
                    _asked.Add(string.Create(Inv, $"select {a.N} of at most {a.MaxViews}{(a.Cull != 0 ? "" : ", none culled")}{((a.Flags & RustHost.GatherDyn) != 0 ? ", of the moving source" : "")}{((a.Flags & RustHost.GatherRx) != 0 ? "" : ", for every receiver")}: {List([.. views.ToArray().Select(static v => View(v))], brief: true)}"));
                    return true;
            }
        }

        private bool Recorded(RustAlloyCasterFrame f, RustAlloyCasterBatch[] of)
        {
            if (RecordRefuses) { _chunks.Add("refused"); return false; }
            _chunks.Add(string.Create(Inv, $"{Image(f.Depth.Image)} {f.Size}, {f.Views} views of sets {f.Sets:x}{(f.Clamp != 0 ? " clamped" : "")}: ")
                        + List([.. of.Select(b => string.Create(Inv, $"{b.Start}+{b.Len}~{b.DynN} s{b.Stage} c{b.Cut} f{b.Fmt} at {Num(b.AlphaCut)}{(b.Twin != 0 ? $" twin {b.Bind}" : "")}"))], " | ", most: 2));
            return true;
        }

        private static string View(CasterViewRec v)
            => string.Create(Inv, $"{v.Layer} set {v.Set}{(v.Point != 0 ? " point" : "")}{(v.Receiver != 0 ? " seen" : "")} {At(v.Focus)} reach {Num(v.Reach)} dir {At(v.Dir)} along {Num(v.Along)} lod {Num(v.LodR1)} {Num(v.LodR2)} vp {Matrix(v.Vp)}");

        /// <summary>The content pairs whose twin the frame draws with, each with the dither it is given.</summary>
        private static string TwinsSaid()
            => _vk.PreparedContent.Count == 0 ? "" : $"; twins {string.Join(' ', _vk.PreparedContent.Keys.OrderBy(static k => k).Select(static k => string.Create(Inv, $"f{k.Item1}/{k.Item2}")))}";

        private string Commands(CommandList? cl)
        {
            if (cl == null) return "none";
            var all = new List<string>();
            CommandReader r = cl.TakePending();
            while (r.Next(out Op op))
            {
                switch (op)
                {
                    case Op.ClearDepthLayers: { ClearDepthCmd c = r.Read<ClearDepthCmd>(); all.Add(string.Create(Inv, $"clear {Image(c.Image)} {c.First}+{c.Layers}")); break; }
                    case Op.CopyImage: { CopyImageCmd c = r.Read<CopyImageCmd>(); all.Add(string.Create(Inv, $"copy {Image(c.Src)} {c.From.Z} to {Image(c.Dst)} {c.To.Z} of {c.W}")); break; }
                    case Op.UpdateBuffer: { UpdateBufferCmd c = r.Read<UpdateBufferCmd>(); ReadOnlySpan<byte> sent = r.Span<byte>(c.Bytes); all.Add(string.Create(Inv, $"write {_dev.Fake!.Name(c.Buffer.Value)} {c.Offset}+{c.Bytes}{(c.Buffer == _vk.Cuts ? CutsSaid(sent) : "")}")); break; }
                    case Op.ReadImages: { int n = r.Read<int>(); all.Add("read " + string.Join(' ', r.Span<ImageId>(n).ToArray().Select(Image))); break; }
                    default: all.Add($"{op}"); return List(all, ", ");
                }
            }
            return all.Count == 0 ? "nothing" : List(all, ", ");
        }

        /// <summary>By cut kind the dither, and e where its alpha is left out of it.</summary>
        private static string CutsSaid(ReadOnlySpan<byte> of)
        {
            var all = new List<string>();
            for (int at = 0; at + 8 <= of.Length; at += Math.Max(_vk.CutStride, 8))
                all.Add($"{MemoryMarshal.Read<int>(of[(at + _vk.Mask!.AtDither)..])}{(MemoryMarshal.Read<int>(of[(at + _vk.Mask.AtEnv)..]) != 0 ? "e" : "")}");
            return $" dither {string.Join(' ', all)}";
        }

        // ---- the lists ----

        private static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
        private static string Int(int i) => i.ToString(Inv);
        /// <summary>A list as a row says it: past <paramref name="most"/> how many, a digest, the first two and the last; or the digest alone.</summary>
        private string List(IReadOnlyList<string> of, string between = " ", bool brief = false, int most = Listed)
            => of.Count == 0 ? "-" : (of.Count <= most && !brief) || _whole ? string.Join(between, of) : brief ? TexRegistry.OracleHost.Digest(string.Join(between, of))[..8] : $"({of.Count} {TexRegistry.OracleHost.Digest(string.Join(between, of))[..8]} {of[0]}{between}{of[1]} .. {of[^1]})";

        /// <summary>To a thousandth: a view's matrix goes through the libraries' own roots and tangents.</summary>
        private static string Num(float f) => !float.IsFinite(f) || MathF.Abs(f) > 1 << 20 ? f.ToString("R", Inv) : (Math.Round((double)f * Steps) / Steps + 0.0).ToString("0.###", Inv);
        private static string At(Vector3 v) => $"({Num(v.X)} {Num(v.Y)} {Num(v.Z)})";
        private static string Matrix(in Matrix4x4 m)
        {
            Matrix4x4 at = m;
            return TexRegistry.OracleHost.Digest(string.Join(' ', MemoryMarshal.CreateReadOnlySpan(ref at.M11, 16).ToArray().Select(Num)))[..6];
        }
        private static bool Same(in Sphere a, in Sphere b) => MemoryMarshal.AsBytes(new ReadOnlySpan<Sphere>(in a)).SequenceEqual(MemoryMarshal.AsBytes(new ReadOnlySpan<Sphere>(in b)));
        private static bool Same(in CasterSrcRec a, in CasterSrcRec b) => MemoryMarshal.AsBytes(new ReadOnlySpan<CasterSrcRec>(in a)).SequenceEqual(MemoryMarshal.AsBytes(new ReadOnlySpan<CasterSrcRec>(in b)));
        private string Image(ImageId i) => i.IsNull ? "-" : _dev.Fake!.Name(i.Value).Replace("vk ", "", StringComparison.Ordinal);
        private static string Flags(params (bool On, char Say)[] of) => string.Concat(of.Where(static f => f.On).Select(static f => f.Say));
        private string Texture(int id) => id == 0 ? "-" : _textures.TryGetValue(id, out string? s) ? s : _textures[id] = $"t{_textures.Count + 1}";

        private static string Src(CasterSrcRec r)
            => string.Create(Inv, $"{r.Slot}:{r.IndexCount}@{r.FirstIndex}+{r.BaseVertex}/{r.Batch}/{r.OutBase}{(r.SetFlag != 0 ? "m" : "")}{(r.Count1 != 0 || r.First1 != 0 || r.Count2 != 0 || r.First2 != 0 ? $"/{r.Count1}@{r.First1}/{r.Count2}@{r.First2}" : "")}");

        private string Casters()
        {
            var all = new List<string>();
            for (int i = 0; i < _liveCount; i++)
                all.Add(string.Create(Inv, $"{i}={_liveSlot[i]} ({Num(_liveCx[i])} {Num(_liveCy[i])} {Num(_liveCz[i])}) r{Num(_liveR[i])} {_liveIdxCount[i]}@{_liveFirst[i]}+{_liveBaseVert[i]} v{_liveVao[i] - AlloyRenderer.DbVaoBase}/{_livePrim[i]}/{_liveItem[i]} {Texture(_liveTex[i])} c{(int)_liveCut[i]}{(_liveContent[i] != 0 ? $" f{_liveContent[i]}" : "")} o{_liveObj[i]} ")
                        + Flags((_liveOpaque[i], 'o'), (_liveBlend[i], 'b'), (_liveFade[i], 'f'), (_liveSkinned[i], 's'), (_liveCreature[i], 'c'), (_liveDyn[i], 'm'), (_liveOff[i], '!')));
            return List(all, " | ");
        }

        private string Movers()
        {
            string Of(int[] at, int n) => List([.. at.Take(n).Select(Int)]);
            var ghosts = new List<string>();
            for (int q = 0; q < _ghostCount; q++) ghosts.Add($"({Num(_ghostCx[q])} {Num(_ghostCy[q])} {Num(_ghostCz[q])}) r{Num(_ghostR[q])}{(_streamMask.DynamicGhost[q] ? "m" : "")}");
            return $"moved {Of(_moverIdx, _moverCount)} | moving {Of(_dMoverIdx, _dMoverCount)}{(_held.N > 0 ? $", {_held.N} held" : "")} | came or changed {Of(_sMoverIdx, _sMoverCount)}, {_streamMask.SplitCount} of them stand | gone {List(ghosts)}";
        }

        private string Spheres(MoverSphere[] of, int n) => List([.. of.Take(n).Select(static s => $"{At(s.Center)} r{Num(s.Radius)}")]);

        private string Batches()
        {
            var all = new List<string>();
            for (int g = 0; g < _gGroups; g++)
                all.Add(string.Create(Inv, $"{_gStart[g]}+{_gLen[g]}~{_gDynN[g]} s{_gStage[g]} c{(int)_gCut[g]} v{_gVao[g] - AlloyRenderer.DbVaoBase}/{_gPrim[g]}{(_gContent[g] != 0 ? $" f{_gContent[g]}" : "")}"));
            return $"{_gGroups} of {_gN}, {_gDrawN} drawn, {_gMasked} masked, {_gCreatures} posed{(_gInc.TailGroups != 0 ? $", {_gInc.TailGroups} behind" : "")}{(_gInc.Tombstones != 0 ? $", {_gInc.Tombstones} empty" : "")}: {List(all, " | ")}";
        }

        private string Draws()
        {
            var all = new List<string>();
            for (int d = 0; d < _gN; d++) all.Add($"{(_gLive[d] < 0 ? "x" : Int(_gLive[d]))}={Src(_gSrc[d])}");
            return List(all, " | ");
        }

        private string Views(int n)
        {
            var all = new List<string>();
            for (int k = 0; k < n; k++)
                all.Add(string.Create(Inv, $"{_qMap[k]} {_qLayer[k]} of {_qSize[k]} set {_qSet[k]}{(_qPoint[k] ? " point" : "")}{(_qRx[k] ? " seen" : "")} {At(_qFocus[k])} reach {Num(_qReach[k])} dir {At(_qDir[k])} along {Num(_qAlong[k])} lod {Num(_qLodR1[k])} {Num(_qLodR2[k])} vp {Matrix(_qVp[k])}"));
            return $"{n}/{LastViews}: {List(all, " | ", most: Few)}";
        }

        private string Sun()
        {
            var all = new List<string>();
            for (int i = 0; i < _cascades; i++)
                all.Add($"vp {Matrix(CascadeVpOf(i))} texel {Num(CascadeTexel[i] * Steps)} range {Num(CascadeRange[i])} fit {Num(CascadeFitRadius[i])}{(SunDynMask[i] != 0f ? " moving" : "")}");
            return $"{CascadeCount}{(CascadesFresh ? "" : " stale")} from {At(SunFocusLive)}: {string.Join(" | ", all)}";
        }

        private string Cubes()
        {
            Vector4[] balls = [.. MemoryMarshal.Cast<float, Vector4>(CubeDynSphere)];
            var all = new List<string>();
            for (int j = 0; j < _cubeLights; j++)
            {
                var near = new List<string>();
                foreach (Vector4 b in balls.AsSpan(j * DynSpheres, DynSpheres))
                    if (b.W >= 0f) near.Add($"{Num(b.X)} {Num(b.Y)} {Num(b.Z)} r{Num(b.W)}");
                if (CubeLightId[j] == 0 && CubeLight[j] == default && CubeDynPage[j] == 0f && CubeFade[j] == 0f && near.All(static n => n == "0 0 0 r0")) continue;
                all.Add($"{j}: {CubeLightId[j]} {At(CubeLight[j].At)} {Num(CubeLight[j].Reach)}{(CubeDynPage[j] != 0f ? $" page {Num(CubeDynPage[j])} from {Num(CubeDynNear[j])}" : "")} lit {Num(CubeFade[j])}{(near.Count > 0 ? $" by {near.Count} {List(near, ", ", most: 2)}" : "")}");
            }
            return $"{CubeCount}{(CubesFresh ? "" : " stale")}: {List(all, " | ", most: 3)}";
        }

        private static string Cover() => $"{(CoverFresh ? $"vp {Matrix(CoverVp)} at {At(CoverCentre)}" : "none")} | sky {(SkyFresh ? $"vp {Matrix(_sky.Fit.Vp)}" : "none")}{(_sky.Pending ? " to take" : "")}";

        /// <summary>What a bake is kept by, for the next frame.</summary>
        private string Kept()
        {
            static string Ago(int frame) => frame < 0 ? "never" : Int(frame);
            var all = new List<string>();
            Vector3[] fits = [.. MemoryMarshal.Cast<float, Vector3>(_sunFitC)];
            for (int i = 0; i < _cascades; i++)
            {
                SunMotion m = _streamMask.Sun[i];
                all.Add($"sun {i} {Flags((_sunBaked[i], 'b'), (_sunHadMover[i], 'e'), (_sunFitValid[i], 'f'), (_sunKeyCombined[i], 'c'), (_sunCombined[i], 'C'), (_sunDynValid[i], 'm'))} {Matrix(_sunKeyVp[i])} {Matrix(_sunDynVp[i])} at {At(fits[i])} {_sunWinBaked[i]} dir {At(m.Dir)} r{Num(m.Radius)} {m.Size}{(m.UpX ? "x" : "")} {m.Frame}");
            }
            for (int j = 0; j < _cubeLights; j++)
                all.Add($"cube {j} {_cubeKeyId[j]} {At(_cubeKeyPos[j])} {Num(_cubeKeyFar[j])} {Flags((_cubeBaked[j], 'b'), (_cubeHadMover[j], 'e'), (_cubeCombined[j], 'c'), (_cubeRoam[j], 'r'))} held {_cubeHeldRun[j]} baked {Ago(RustHost.P18PassLightCasterCubeLastBakeFrame(j))} moved {Moved(_cubeMovedAt[j])} {Moved(_cubeMovedPrev[j])} at {At(_cubeLastPos[j])} lit {Num(_cubeFade[j])} page {_dynPageOf[j]}");
            for (int p = 0; p < _cubeDynPages; p++) all.Add($"page {p} {_dynPageSlot[p]} {_dynPageMask[p]:x}{(_dynPageValid[p] ? " valid" : "")} from {Num(_dynPageNear[p])} held {_dynHeldRun[p]}");
            all.Add($"cover {Flags((_coverBaked, 'b'), (_coverCValid, 'f'), (_vk.CoverArrived, 'e'), (_vk.CoverWaterPending, 'w'))} {Matrix(_coverKeyVp)} at {At(_coverC)} {Ago(_vk.CoverBakedAt)}");
            all.Add($"sky {Flags((_sky.Baked, 'b'), (_sky.KeyGen == _sky.Gen, 'g'))} {Matrix(_sky.Key.Vp)} since {Ago(_sky.GenAt)}");
            all.Add($"pages {_vk.CubePages} {_vk.CubeDynPages}, window {_sunWinFrames}{(_invalidate ? ", all to be baked" : "")}{(_vk.PendingContent.Count > 0 ? $", {_vk.PendingContent.Count} pairs compile" : "")}{(_vk.Failed ? ", FAILED" : "")}");
            List<string> said = _whole ? all : [.. all.Where((s, k) => _keptBefore.ElementAtOrDefault(k) != s)];
            _keptBefore = all;
            return said.Count == 0 ? "as it was" : List(said, " | ", most: 3);

            static string Moved(int at) => at < 0 ? "never" : Int(at);
        }

        private static readonly string[] CountNames =
            ["sun all", "sun key", "sun mover", "cube all", "cube key", "cube mover", "cubes baked", "cubes stand", "cubes unseen", "cubes held", "cubes roam", "turnovers", "pages baked", "faces baked", "pages held",
             "sun baked", "sun stands", "moving sun baked", "moving sun held", "only movers", "movers in the sun", "sun tails", "cube tails", "by matrix", "by bone", "by cloth", "by coming", "degenerate", "not finite",
             "no record", "masked draws", "no texture", "no program", "moving frames", "moving draws", "too many moving", "over half moving", "audits of moving", "missed", "extra", "stale words", "audits", "refused flushes",
             "hot slots", "hot spheres", "engulfed", "hot roam", "mover frames", "lights", "views", "epochs of the view", "cover baked", "cover held", "sky baked", "sky held", "textures asked", "with alpha", "collects", "movers", "live"];

        private static long[] Counts() =>
            [.. _bakeWhy, _cubeBakedSlots, _cubeSkippedSlots, _cubeOffSlots, _cubeHeldSlots, _cubeRoamSlots, _cubeTurnovers, _cubeDynBakedPages, _cubeDynBakedFaces, _cubeDynSkipped,
             _sunBakedViews, _sunSkippedViews, _sunDynBakedViews, _sunDynSkipped, _streamMask.DynamicOnly, _streamMask.SunHits, _streamMask.SunReuse, _streamMask.CubeReuse, _mvMatrix, _mvBone, _mvDangly, _mvAppear, _degenSum, _nanMovers,
             _noRecordSum, _submitMasked, _maskNoTex, _maskNoProg, _dSrcFrames, _dSrcDraws, _dSrcOver, _dSrcHalf, _dSrcAudits, _dSrcMiss, _dSrcExtra, _gStaleWords, _gAudits, _layerFlushFails,
             HotSlots, HotSpheres, HotEngulf, HotRoam, MoverFrames, _cubeLightsSum, _viewSum, _rxEpochs, CoverBakes, CoverHeld, _sky.Bakes, _sky.Held, _texQueried, _texWithAlpha, _collects, _moverSum, _liveSum];

        private string Counted()
        {
            long[] now = Counts();
            _expect(now.Length == CountNames.Length, $"{now.Length} counts and {CountNames.Length} names of them");
            string s = string.Join(", ", Enumerable.Range(0, now.Length).Where(k => now[k] != _from[k]).Select(k => string.Create(Inv, $"{CountNames[k]} {now[k] - _from[k]}")));
            _from = now;
            return s.Length == 0 ? "none" : s;
        }

        /// <summary>What the lists say of each other, and of whom they speak.</summary>
        private void Sound()
        {
            if (_collectedAt != _frameSeq) return;
            for (int i = 0; i < _liveCount; i++)
            {
                int slot = _liveSlot[i];
                _expect(_liveIdx[slot] == i && _liveIdxSeq[slot] == _collectSeq || _liveOff[i], $"seat {slot} casts {i}th and says {_liveIdx[slot]}");
                if (_liveOff[i]) continue;
                _expect(AlloyRenderer.CastOk(slot) && AlloyRenderer.SlotEnrollGen(slot) == _liveGenOf[i], $"the {i}th caster is seat {slot}, which casts nothing");
            }
            if (!_gStaged || _gCollectSeq != _collectSeq) return;
            int at = 0;
            for (int g = 0; g < _gGroups; g++)
            {
                _expect(_gStart[g] == at, $"batch {g} begins at {_gStart[g]} and not at {at}");
                int moving = 0;
                for (int end = at + _gLen[g]; at < end; at++)
                {
                    CasterSrcRec r = _gSrc[at];
                    if (r.SetFlag != 0) moving++;
                    int i = _gLive[at];
                    if (i < 0) { _expect(r is { IndexCount: 0, SetFlag: 0 }, $"draw {at} is nobody's and draws {Src(r)}"); continue; }
                    _expect(_gAt[i] == at && r.Slot == (uint)_liveSlot[i] && r.Batch == (uint)g && r.OutBase == (uint)_gStart[g], $"draw {at} of batch {g} is caster {i}'s, whose draw is {_gAt[i]}: {Src(r)}");
                    _expect(r.IndexCount == (_liveOff[i] ? 0u : (uint)_liveIdxCount[i]) && r.SetFlag == (_liveDyn[i] ? 1u : 0u), $"draw {at} is {Src(r)}, and caster {i} is {(_liveOff[i] ? "off" : "on")}, {(_liveDyn[i] ? "moving" : "still")}");
                }
                _expect(moving == _gDynN[g], $"batch {g} holds {moving} that move and says {_gDynN[g]}");
            }
            _expect(at == _gN, $"{_gN} draws, and {at} in batches");
        }
    }
}
