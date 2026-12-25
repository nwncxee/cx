using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using static CX.Alloy.Db.MeshArena;

namespace CX.Alloy;

internal static partial class ArenaOracle
{
    /// <summary>The fixed script: each scene starts from an empty arena, and each step of it is three rows. With
    /// <paramref name="said"/>, every range a step moved is written there too.</summary>
    private sealed class Script(StringBuilder? said)
    {
        internal static List<string> Rows(StringBuilder? said) => new Script(said).Run();

        private readonly List<string> _rows = [];
        private readonly StringBuilder _answers = new();
        private string _scene = "";
        private OracleHost _on = null!;
        private OracleDevice Gpu => _on.Gpu;

        private List<string> Run()
        {
            Scene("shared", Shared);
            Scene("formats", Formats);
            Scene("refusals", Refusals);
            Scene("full vertices", FullVertices, verts: 1000);
            Scene("full indices", FullIndices, indices: 600);
            Scene("full table", FullTable, table: 4);
            Scene("in flight", InFlight);
            Scene("asks refused", AsksRefused);
            Scene("stalled", StalledGpu);
            Scene("edge", Edge);
            Scene("edge while a list is recorded", EdgeWhileRecording);
            Scene("loss", Loss);
            Scene("loss with levels waiting", LossWithLevels);
            Scene("buffers grow", Grows);
            Scene("uploads refused", UploadsRefused);
            Scene("spans", ManySpans);
            Scene("moving", Moving);
            Scene("moving past the queue", MovingPast);
            Scene("one hash", OneHash);
            Scene("charts", Charts);
            Scene("offers", Offers);
            Scene("levels in order", () => Levels(mixed: false));
            Scene("levels in mixed order", () => Levels(mixed: true));
            Scene("levels too late", LevelsTooLate);
            Scene("levels without room", LevelsWithoutRoom, indices: 2000);
            Scene("module", Module);
            Scene("shares", Shares, verts: 10_000, indices: 10_000);
            Scene("read back", ReadBack);
            Scene("stale ids", StaleIds);
            Scene("recycled", Recycled);
            Scene("long session", LongSession, verts: 60_000);
            return _rows;
        }

        private void Scene(string name, Action play, int? verts = null, int? indices = null, int? table = null)
        {
            _scene = name;
            _answers.Clear();
            using (_on = new OracleHost(Say, verts, indices, table)) play();
        }

        private void Say(string what) => _answers.Append(_answers.Length == 0 ? "" : ", ").Append(what);

        private void Step(string name)
        {
            string key = $"{_scene}: {name}", answers = _answers.Length == 0 ? "-" : _answers.ToString();
            _answers.Clear();
            said?.Append(key).Append('\n');
            if (answers.Length > 1200) { said?.Append("    ").Append(answers).Append('\n'); answers = $"{answers[..400]} .. {answers[^200..]} ({answers.Length} characters, {OracleHost.Digest(answers)})"; }
            _rows.Add($"answers\t{key}\t{answers}");
            _rows.Add($"ranges\t{key}\t{_on.Ranges(said)}");
            _rows.Add($"books\t{key}\t{_on.Books()}");
        }

        // ---- shorthand ----

        /// <summary>One frame: the pump, then a submit that draws <paramref name="ranges"/>.</summary>
        private void Frame(params ReadOnlySpan<int> ranges) { Pump(); Gpu.Frames++; Gpu.Submit(ranges); }

        private static string Id(int range) => OracleHost.Name(range);

        private int Load(string what, MeshDef m, SkinDef? skin = null)
        {
            int r = Acquire(m, skin);
            Say($"{what}={Id(r)}");
            return r;
        }

        private void Free(params ReadOnlySpan<int> ranges) { foreach (int r in ranges) Release(r); }

        /// <summary>A strip of <paramref name="nv"/> vertices and <paramref name="tris"/> triangles, its numbers made from
        /// <paramref name="seed"/>.</summary>
        private static MeshDef Strip(int seed, int nv, int tris)
        {
            var m = new MeshDef { Positions = new Vector3[nv], Normals = new Vector3[nv], Indices = new uint[tris * 3] };
            m.Uv[0] = new Vector2[nv];
            for (int i = 0; i < nv; i++)
            {
                m.Positions.Own[i] = new Vector3(seed + i * 0.5f, (i * 7 + seed) % 5, i % 3);
                m.Normals.Own[i] = new Vector3(0, i % 2, 1 - i % 2);
                m.Uv[0].Own[i] = new Vector2(i * 0.25f, seed * 0.125f);
            }
            for (int t = 0; t < tris * 3; t++) m.Indices.Own[t] = (uint)((t / 3 + t % 3) % nv);
            return m;
        }

        /// <summary>A flat sheet of <paramref name="side"/> squared cells, which a simplifier thins.</summary>
        private static MeshDef Sheet(int seed, int side)
        {
            int n = side + 1;
            var m = new MeshDef { Positions = new Vector3[n * n], Indices = new uint[side * side * 6] };
            m.Uv[0] = new Vector2[n * n];
            int at = 0;
            for (int y = 0; y < n; y++)
                for (int x = 0; x < n; x++)
                {
                    m.Positions.Own[at] = new Vector3(x, y, seed);
                    m.Uv[0].Own[at++] = new Vector2(x, y);
                }
            int k = 0;
            for (int y = 0; y < side; y++)
                for (int x = 0; x < side; x++)
                {
                    int v = y * n + x;
                    foreach (int c in (int[])[v, v + 1, v + n, v + 1, v + n + 1, v + n]) m.Indices.Own[k++] = (uint)c;
                }
            return m;
        }

        private static SkinDef Skin(int nv) => new()
        {
            Bones = Enumerable.Range(0, nv).Select(i => 0x03020100u + (uint)(i % 4)).ToArray(),
            Weights = Enumerable.Range(0, nv).Select(i => new Vector4(0.5f, 0.25f, 0.125f, 0.125f * (i % 2))).ToArray(),
        };

        private static MeshDef Dressed(MeshDef m)
        {
            int nv = m.Positions.Length;
            m.Tangents = Enumerable.Range(0, nv).Select(i => new Vector4(1, i, 0, i % 2 == 0 ? 1 : -1)).ToArray();
            m.Colors = Enumerable.Range(0, nv).Select(i => 0xFF102030u + (uint)i).ToArray();
            return m;
        }

        private static MeshDef WithSets(MeshDef m, int set, int count)
        {
            m.Uv[set] = Enumerable.Range(0, count).Select(i => new Vector2(set, i * 0.5f)).ToArray();
            return m;
        }

        private static ModelDef Model(string name, params MeshDef[] meshes)
            => new() { Name = name, Nodes = meshes.Select((m, i) => new NodeDef { Index = i, Mesh = m }).ToArray() };

        private void Draws(string what, int range)
        {
            var s = new StringBuilder($"{what}");
            for (int lod = 0; lod < 3; lod++)
            {
                bool runs = Runs(range, lod, out int b, out nint off, out int n, out int level);
                s.Append(runs ? $" {lod}>{level}:{b}/{off}+{n}" : $" {lod}>none");
            }
            s.Append(Draw(range, 0, out _, out _, out _, out _) ? " drawn" : " not drawn");
            s.Append(MeshArena.Levels(range, out _, out int c1, out _, out int c2) ? $" plain levels {c1} {c2}" : " no levels");
            Say(s.ToString());
        }

        // ---- the scenes ----

        private void Shared()
        {
            MeshDef m = Strip(1, 6, 4), twin = Strip(1, 6, 4), other = Strip(2, 6, 4);
            int a = Load("a", m), again = Load("a again", m), t = Load("its twin", twin), o = Load("another", other);
            Step("one mesh twice, its twin, another");
            Frame(a, o);
            Step("a frame");
            AddRef(o); AddRef(-1); AddRef(0); AddRef(77);
            Step("one more holder, and holders of nothing");
            Free(a, again); Pump();
            Step("two of three holders gone");
            Free(t);
            Step("the last holder gone, before the pump");
            int back = Load("a back", twin);
            Step("wanted again before the pump");
            Free(back); Pump(); Gpu.Pass(1);
            Say($"twin mapped {Has(twin)}, first mapped {Has(m)}, another mapped {Has(other)}");
            Step("gone for good");
            Release(a); Release(-1); Release(0); Release(o); Release(o); Release(o);
            Step("a range that is gone let go, and one let go too often");
            int n = Load("a new one", Strip(3, 4, 2)), fresh = Load("a once more", m);
            Draws("new", n); Draws("fresh", fresh);
            Step("the places and seats go round");
            Say(Describe());
            Say(Stats(1));
            Step("what is said of it");
        }

        private void Formats()
        {
            int s = Load("plain", Strip(1, 5, 3)), sk = Load("skinned", Strip(1, 5, 3), Skin(5));
            int uv = Load("uv sets", WithSets(Strip(1, 5, 3), 1, 5)), both = Load("both", WithSets(Strip(1, 5, 3), 3, 2), Skin(5));
            Step("one of each");
            Load("dressed", Dressed(Strip(1, 5, 3)));
            MeshDef bare = Strip(1, 5, 3); bare.Normals = []; bare.Uv[0] = [];
            Load("bare", bare);
            MeshDef half = Dressed(Strip(1, 5, 3)); half.Normals = half.Normals.ToArray()[..2]; half.Uv[0] = half.Uv[0].ToArray()[..3]; half.Tangents = half.Tangents.ToArray()[..1]; half.Colors = half.Colors.ToArray()[..4];
            Load("half dressed", half);
            Load("too few bones", Strip(9, 5, 3), Skin(4));
            MeshDef m = Strip(4, 5, 3);
            Load("m", m); Load("m skinned", m, Skin(5)); Load("m plain", m);
            Step("tangents, paint, what is missing, and one mesh both ways");
            Frame(s, sk, uv, both);
            Step("a frame");
            foreach (int r in (int[])[s, sk, uv, both])
            {
                VertexProbe(r, 3, out Vector3 p, out Vector3 n, out Vector2 t, out Vector2 c);
                StreamProbe(r, 3, out uint tangent, out uint paint);
                Say($"{Id(r)} {p} {n} {t} {c} {tangent:x} {paint:x} sets {UvSetProbe(r, 1, 1, out Vector2 u1)} {u1} {UvSetProbe(r, 1, 3, out Vector2 u3)} {u3}");
            }
            Say($"past the last {VertexProbe(s, 5, out _, out _, out _, out _)} {StreamProbe(s, 5, out _, out _)} {UvSetProbe(uv, 5, 1, out _)} {UvSetProbe(uv, 0, 4, out _)}");
            Step("vertices read back");
        }

        private void Refusals()
        {
            Load("no indices", new MeshDef { Positions = new Vector3[3] });
            Load("no vertices", new MeshDef { Indices = [0, 1, 2] });
            Load("too many", new MeshDef { Positions = new Vector3[65537], Indices = [0, 1, 2] });
            Load("the most", new MeshDef { Positions = new Vector3[65536], Indices = [0, 1, 65535] });
            Step("empty and too large");
            Say($"dynamic {Id(AcquireDynamic(new MeshDef { Positions = new Vector3[3] }, 5))} {Id(AcquireDynamic(new MeshDef { Positions = new Vector3[65537], Indices = [0, 1, 2] }, 6))}");
            Say($"raw {Id(Raw(1, 0, 3, 0))} {Id(Raw(2, 3, 2, 0))} {Id(Raw(3, 65537, 3, 0))}");
            Say($"raw too short {Id(AcquireRaw(4, Fmt.Static, 4, new float[47], [0, 1, 2], 3, null, 0, null, 0, default, default))}");
            Step("the other ways in");
        }

        /// <summary>An interleaved mesh, as the charter files one.</summary>
        private static int Raw(ulong key, int nv, int n0, int n1, int n2 = 0, Fmt fmt = Fmt.Static, byte g1 = 0, byte g2 = 0)
        {
            int stride = StrideBytes(fmt) / 4;
            var v = new float[nv * stride];
            for (int i = 0; i < v.Length; i++) v[i] = key * 1000f + i;
            ushort[] Run(int n, int step) => Enumerable.Range(0, n).Select(i => (ushort)(i * step % Math.Max(nv, 1))).ToArray();
            return AcquireRaw(key, fmt, nv, v, Run(n0, 1), n0, n1 > 0 ? Run(n1, 2) : null, n1, n2 > 0 ? Run(n2, 3) : null, n2,
                              new Vector3(-1, -2, -3), new Vector3(key, 2, 3), g1, g2);
        }

        private void FullVertices()
        {
            MeshDef big = Strip(1, 600, 1), second = Strip(2, 600, 1);
            int a = Load("a", big), b = Load("b", second), c = Load("b again", second), d = Load("a small one", Strip(3, 300, 1));
            Say($"raw {Id(Raw(1, 600, 3, 0))}, dynamic {Id(AcquireDynamic(second, 9))}");
            Step("a full section");
            Frame(a, d);
            Free(a); Pump();
            Load("b while a is on its way", second);
            Step("its place waits on a submit");
            Frame(d); Gpu.Pass(2);
            b = Load("b", second); Load("b again", second);
            Step("its place is back");
            Load("another format", Strip(4, 600, 1), Skin(600));
            Step("a format of its own");
        }

        private void FullIndices()
        {
            MeshDef more = Strip(2, 6, 110);
            int a = Load("a", Strip(1, 6, 100)), b = Load("more", more), c = Load("more again", more);
            int levels = Raw(1, 6, 240, 120, 60);
            Say($"with levels {Id(levels)}, without {Id(Raw(2, 6, 300, 0))}");
            Step("a full element store, a level that finds no room");
            Free(a, levels); Pump();
            Load("more", more);
            Step("room again");
        }

        private void FullTable()
        {
            int[] ids = Enumerable.Range(0, 6).Select(i => Load($"m{i}", Strip(i, 4, 2))).ToArray();
            Say($"raw {Id(Raw(1, 6, 3, 0))}, dynamic {Id(AcquireDynamic(Strip(9, 4, 2), 9))}");
            Step("more than the table holds");
            Free(ids[1]); Pump();
            Load("the last", Strip(5, 4, 2)); Load("one more", Strip(6, 4, 2));
            Step("a seat again");
        }

        private void InFlight()
        {
            int a = Load("a", Strip(1, 100, 2)), b = Load("b", Strip(2, 100, 2)), c = Load("c", Strip(3, 100, 2));
            Free(b); Pump();
            Step("let go before anything was drawn");
            b = Load("b", Strip(2, 100, 2));
            Frame(a, b, c);
            Free(b); Frame(a, c);
            int d = Load("d", Strip(4, 80, 2)); Frame(a, c, d);
            Step("d while b's submit is on its way");
            Free(c); Pump(); Pump();
            Step("frames without a submit");
            Gpu.Pass(1); int e = Load("e", Strip(5, 80, 2));
            Step("the submit before has passed");
            Gpu.Pass(2); int f = Load("f", Strip(6, 80, 2));
            Step("the one b waits on has passed");
            Frame(a, d, e, f); Free(a, d); Frame(e, f); Free(e); Frame(f);
            Gpu.Pass(3); Step("three on their way");
            Gpu.Pass(4); Step("one passes");
            Gpu.Pass(6); Step("the rest pass");
            int g = Load("g", Strip(7, 300, 2)); Frame(f, g);
            Step("all of it is one gap again");
        }

        private void AsksRefused()
        {
            int a = Load("a", Strip(1, 100, 2)), b = Load("b", Strip(2, 100, 2)), c = Load("c", Strip(3, 100, 2));
            Frame(a, b, c);
            Gpu.RefuseAsks = true;
            Free(a, b); Pump();
            Step("the device will not be asked");
            Gpu.RefuseAsks = false;
            int d = Load("d", Strip(4, 100, 2)); Frame(c, d);
            Step("a mesh after it");
            Free(c); Pump();
            Step("asked again");
            Gpu.Pass(9);
            Step("and answered");
        }

        private void StalledGpu()
        {
            int a = Load("a", Strip(1, 100, 2)), b = Load("b", Strip(2, 100, 2));
            Frame(a, b);
            Free(a); Pump();
            Gpu.Stalled = true;
            ReclaimAtEdge();
            int c = Load("c", Strip(3, 100, 2));
            Frame(b, c);
            Step("an edge the GPU does not finish for");
            Gpu.Stalled = false;
            Gpu.Pass(1); Gpu.Pass(2);
            int d = Load("d", Strip(4, 100, 2)); Frame(b, c, d);
            Step("it gets there after all");
        }

        private void Edge()
        {
            ReclaimAtEdge();
            Step("an empty arena");
            var held = new List<int>();
            for (int i = 0; i < 20; i++) held.Add(Acquire(Strip(i, 60_000, 2)));
            Step("three pages of vertices");
            Frame([.. held]);
            Free([.. held[1..]]);
            ReclaimAtEdge();
            Step("an edge that lets most of it go");
            int a = Load("after it", Strip(50, 60_000, 2)); Frame(held[0], a);
            Free(held[0], a); Pump();
            ReclaimAtEdge();
            Step("and all of it");
            int b = Load("the next area", Strip(60, 1000, 2)); Free(b);
            ReclaimAtEdge();
            Step("let go and never pumped");
            b = Load("the next area", Strip(60, 1000, 2)); Frame(b); Free(b); Pump(); Frame();
            Gpu.Submitted++;
            ReclaimAtEdge();
            Step("asks from before the edge");
            Gpu.Pass(99);
            Step("are answered by nobody");
        }

        /// <summary>The list being recorded names a mesh the edge lets go, and goes out after it.</summary>
        private void EdgeWhileRecording()
        {
            int a = Load("a", Strip(1, 100, 2)), b = Load("b", Strip(2, 100, 2));
            Frame(a, b);
            Gpu.Record(a, b);
            Free(a);
            ReclaimAtEdge();
            Step("an edge in the middle of a list");
            int c = Load("c", Strip(3, 100, 2)); Pump();
            Step("the next mesh");
            Gpu.Submit(b, c); Pump(); Gpu.Pass(2); Pump();
            Step("the list goes out and passes");
        }

        private void Loss()
        {
            int a = Load("a", Strip(1, 100, 2)), b = Load("b", Strip(2, 100, 2)), c = Load("c", Strip(3, 100, 2), Skin(100));
            Frame(a, b, c);
            Free(a); Pump(); Free(b);
            Gpu.Lose();
            Step("asks answered by the loss");
            Pump();
            Step("a pump on a dead device");
            ReclaimAtEdge();
            Step("an edge on a dead device");
            ContextLost();
            Step("the arena hears of it");
            int d = Load("d while there is none", Strip(4, 100, 2));
            DeviceForCheck(null); Pump();
            Step("a pump without a device");
            _on.NewDevice();
            Frame(c, d);
            Step("another device");
            Free(d); Frame(c); Gpu.Pass(2);
            Step("and it counts from its own start");
            // lost and replaced between two frames, with places that wait on the one that is gone
            Free(c); Pump();
            _on.NewDevice();
            Pump();
            Step("a device nobody said was lost");
            ContextLost(); Pump();
            Step("said late");
        }

        private void LossWithLevels()
        {
            int a = Load("a", Sheet(1, 8)), b = Load("b", Sheet(2, 8));
            Frame(a, b);
            CutLodForCheck(0);
            Free(b);
            Gpu.Lose(); ContextLost(); _on.NewDevice();
            Frame(a);
            Step("a level done before the loss");
            CutLodForCheck(0);
            Frame(a);
            Step("one for a mesh that went with it");
        }

        private void Grows()
        {
            Gpu.RefuseBuffers = 1;
            int a = Load("a", Strip(1, 60_000, 2)); Frame(a);
            Step("the first buffer refused");
            Frame(a);
            Step("tried again at once");
            Gpu.Frames += 300;
            int b = Load("b", Strip(2, 60_000, 2)), c = Load("c", Strip(3, 60_000, 2));
            Gpu.RefuseBuffers = 1;
            Frame(a, b, c);
            Step("a grow refused");
            for (int i = 0; i < 298; i++) Frame(a, b, c);
            Step("frames that do not ask");
            Frame(a, b, c); Frame(a, b, c);
            Step("asked again a period later");
            _on.NewDevice(); Gpu.BuffersFirst = 1; Gpu.RefuseBuffers = 1; Frame(a, b, c);
            Step("vertices on a new device, and no indices");
            Frame(a, b, c);
            Step("both");
            int d = 0;
            for (int i = 0; i < 9; i++) d = Raw(50 + (ulong)i, 20, 60_000, 0);
            Gpu.RefuseBuffers = 1; Frame(a, d);
            Step("the index buffer's grow refused");
            Gpu.Frames += 300; Frame(a, d);
            Step("and made");
        }

        private void UploadsRefused()
        {
            int a = Load("a", Strip(1, 100, 2)); Gpu.RefuseUploads = 1; Frame(a);
            Step("the vertices refused");
            Frame(a);
            Step("sent again");
            int b = Load("b", Strip(2, 100, 2)); Gpu.UploadsFirst = 1; Gpu.RefuseUploads = 1; Frame(a, b);
            Step("the indices refused");
            Free(a); Frame(b); Gpu.Pass(9);
            int c = Load("c", Strip(3, 100, 2)); Gpu.RefuseUploads = 2; Frame(b, c);
            Step("a gap's bytes refused");
            Frame(b, c);
            Step("and sent");
            Load("d", Strip(4, 60_000, 2)); Gpu.UploadsFirst = 2;
            var held = new List<int>();
            for (int i = 0; i < 9; i++) held.Add(Acquire(Strip(10 + i, 60_000, 2)));
            Gpu.UploadsFirst = 1; Gpu.RefuseUploads = 1; Frame();
            Step("the second page refused");
            Frame();
            Step("both sent again");
        }

        private void ManySpans()
        {
            int[] ids = Enumerable.Range(0, 100).Select(i => Acquire(Strip(i, 10, 2))).ToArray();
            Frame(ids);
            for (int i = 0; i < 100; i += 2) Release(ids[i]);
            Frame(); Gpu.Pass(9);
            Step("fifty gaps");
            for (int i = 0; i < 100; i += 2) ids[i] = Acquire(Strip(200 + i, 10, 2));
            Step("filled");
            Frame(ids);
            Step("more spans than are kept apart");
        }

        private unsafe bool Move(int range, int n, float by, bool uv = false)
        {
            var p = new float[Math.Max(n, 1) * 3];
            var t = new float[Math.Max(n, 1) * 2];
            for (int i = 0; i < n * 3; i++) p[i] = by + i;
            for (int i = 0; i < n * 2; i++) t[i] = by - i;
            fixed (float* pp = p, tp = t) return WriteDynamic(range, pp, uv ? tp : null, n);
        }

        private unsafe void Moving()
        {
            MeshDef cloak = Strip(1, 40, 6), other = Strip(2, 40, 6);
            int a = AcquireDynamic(cloak, 71), same = AcquireDynamic(cloak, 71), b = AcquireDynamic(cloak, 72), c = AcquireDynamic(other, 71);
            Say($"{Id(a)} {Id(same)} {Id(b)} {Id(c)}, none {Id(AcquireDynamic(null!, 1))}, shared {Id(Acquire(cloak))}");
            Step("one each, one shared by its key, one key with another mesh");
            Say($"before the first pump {Move(a, 40, 5)}");
            Frame(a, b, c);
            Step("moved before it was sent");
            Say($"{Move(a, 40, 9, uv: true)} {Move(a, 40, 10)} {Move(b, 12, 7)} too many {Move(b, 41, 1)} none {Move(b, 0, 1)} null {WriteDynamic(b, null, null, 4)} nobody {Move(-1, 4, 1)} {Move(99, 4, 1)}");
            Step("moved twice, moved in part, and refused");
            Frame(a, b, c);
            Step("sent once");
            Move(a, 40, 20); Gpu.RefuseUploads = 1; Frame(a, b);
            Step("an upload refused");
            Frame(a, b);
            Step("sent by the next frame");
            Move(b, 40, 30); Free(b); Frame(a);
            Step("let go with a move waiting");
            Say($"a dead one {Move(b, 40, 31)}");
            Gpu.Pass(99);
            int d = AcquireDynamic(other, 73); Move(d, 40, 40); Frame(a, d);
            Say(DynStats()); Say($"then `{DynStats()}`");
            Step("its place goes to another");
            Move(a, 40, 50); Gpu.Lose(); ContextLost(); _on.NewDevice(); Frame(a, d);
            Step("a move over a loss");
        }

        private void MovingPast()
        {
            const int Many = 4100;
            var ids = new int[Many];
            MeshDef m = Strip(1, 4, 1);
            for (int i = 0; i < Many; i++) ids[i] = AcquireDynamic(m, 1000 + (ulong)i);
            Frame();
            Gpu.Quiet = true;
            for (int i = 0; i < Many; i++) Move(ids[i], 4, i);
            int had = Gpu.Uploads;
            Frame();
            Say($"{Gpu.Uploads - had} sent");
            Step("four thousand and more at once");
            for (int i = Many - 6; i < Many; i++) Move(ids[i], 4, 3);
            Frame();
            Step("the last ones move again");
        }

        /// <summary>Two meshes whose first hash is one: the second hash, or the counts, tell them apart.</summary>
        private void OneHash()
        {
            MeshDef m = Strip(1, 6, 4);
            ulong c = ContentKey(m, null, out ulong c2);
            Say($"{c:x} {c2:x}, skinned {ContentKey(m, Skin(6), out ulong s2):x} {s2:x}");
            int d = AcquireDynamic(Strip(2, 6, 4), c), a = Load("a", m), again = Load("its twin", Strip(1, 6, 4));
            Step("the first hash is another's key");
            Free(d, a, again); Pump();
            Load("a", m);
            Step("alone");
        }

        private void Charts()
        {
            int a = Raw(1, 8, 12, 6, 3), same = Raw(1, 8, 12, 6, 3), sets = Raw(2, 8, 12, 0, fmt: Fmt.StaticUv), card = Raw(3, 8, 12, 6, 3, g1: 40, g2: 90);
            Say($"{Id(a)} {Id(same)} {Id(sets)} {Id(card)}, no second level {Id(Raw(4, 8, 12, 6, 0, g1: 7))}, only the second {Id(Raw(5, 8, 12, 0, 3))}");
            Step("with levels, shared, with sets, with cards");
            Frame(a, sets, card);
            Draws("a", a); Draws("cards", card); Draws("nobody", 99); Draws("none", -1);
            Step("drawn");
            Free(a, same); Pump(); a = Raw(1, 8, 12, 6, 3); Say(Id(a));
            Step("gone and filed again");
            // a page holds 524,288 vertices: the mesh that would cross its end goes in by way of a copy
            for (int i = 0; i < 9; i++) Raw(100 + (ulong)i, 65_000, 3, 0);
            Step("across the end of a page");
            Say($"box without {Id(AcquireRaw(77, Fmt.Skinned, 3, new float[51], [0, 1, 2], 3, null, 0, null, 0, default, default))}");
            Step("one with bones");
        }

        private void Offers()
        {
            int cursor = 0;
            int a = Load("a", Strip(1, 8, 4)), b = Load("b", Strip(2, 8, 4)), sk = Load("skinned", Strip(3, 8, 4), Skin(8)), raw = Raw(1, 8, 12, 0);
            int sets = Load("sets", WithSets(Strip(4, 8, 4), 1, 8));
            Say($"nobody bakes {Id(NextOfferable(ref cursor))}@{cursor}");
            foreach (int r in (int[])[a, b, sk, raw, sets, -1, 99]) WantBake(r);
            WantBake(a);
            Step("who may bake");
            for (int i = 0; i < 5; i++) { int r = NextOfferable(ref cursor); Say($"{Id(r)}@{cursor}"); if (i == 1) MarkOffered(r); }
            Step("handed round");
            foreach (int r in (int[])[a, b, sk, raw, sets, 99])
            {
                bool sized = HostMeshSize(r, out int nv, out int ni, out ulong content, out uint gen, out Fmt fmt);
                Say($"{Id(r)} {sized} {nv} {ni} {content:x} {gen} {fmt}");
                var p = new float[24]; var n = new float[24]; var u = new float[16]; var t = new uint[8]; var c = new uint[8]; var x = new ushort[12]; var s = new float[48];
                bool copied = HostMeshCopy(r, p, n, u, t, c, x, s);
                Say($"{copied} {OracleHost.Digest([.. p, .. n, .. u, .. s], x)}");
                Say($"short {HostMeshCopy(r, p.AsSpan(1), n, u, t, c, x, s)} {HostMeshCopy(r, p, n, u, t, c, x.AsSpan(1), s)} {HostMeshCopy(r, p, n, u, t, c, x, s.AsSpan(1))}");
            }
            Step("copied for the charter");
            MarkOffered(a); MarkOffered(a); MarkOffered(sets); MarkOffered(99);
            Say($"{Id(NextOfferable(ref cursor))}@{cursor}");
            Step("all offered");
            ReturnBakeOffer(a, SigOf(a) + 1);
            Say($"{Id(NextOfferable(ref cursor))}@{cursor}");
            Step("one handed back by a wrong name");
            ReturnBakeOffer(a, SigOf(a)); ReturnBakeOffer(a, SigOf(a)); ReturnBakeOffer(raw, SigOf(raw));
            Say($"{Id(NextOfferable(ref cursor))}@{cursor}");
            Step("and by its own, twice");
            Free(a); Pump();
            Say($"{Id(NextOfferable(ref cursor))}@{cursor}");
            Step("it goes while it waits");
            ClearOfferMarks(); cursor = 50;
            Say($"{Id(NextOfferable(ref cursor))}@{cursor}");
            Step("every mark cleared");
        }

        private void Levels(bool mixed)
        {
            int[] ids = [Load("s0", Sheet(0, 6)), Load("s1", Sheet(1, 8)), Load("strip", Strip(9, 8, 4)), Load("s2", Sheet(2, 10)), Load("s3", Sheet(3, 12), Skin(169))];
            Frame(ids);
            MarkStaticRange(ids[1]); MarkStaticRange(ids[1]); MarkStaticRange(0); MarkStaticRange(-1); MarkStaticRange(500);
            Step("queued");
            for (int round = 0; ; round++)
            {
                bool cut = CutLodForCheck(mixed ? round == 0 ? 2 : 1 : 0) || CutLodForCheck(0);
                if (!cut) break;
                if (mixed && round == 1) { CutLodForCheck(0); }
                Frame(ids);
                Step($"round {round}");
            }
            foreach (int r in ids) Draws(Id(r), r);
            Step("what is drawn of each");
            Say($"known already {Id(Acquire(Sheet(1, 8)))}, none left {CutLodForCheck(0)}");
            Step("a mesh with levels asked for again");
        }

        private void LevelsTooLate()
        {
            MeshDef m = Sheet(1, 8);
            int a = Load("a", m);
            Frame(a); Free(a); Frame(); Gpu.Pass(9);
            Step("gone before its levels");
            int b = Load("another in its seat", Strip(5, 20, 4)); CutLodForCheck(0); Frame(b);
            Step("they find another mesh there");
            Free(b); Frame(); Gpu.Pass(99);
            a = Load("a", m); int a2 = a; CutLodForCheck(0); Free(a); Pump(); a = Load("a", m); Frame(a);
            Step("they find the mesh itself, loaded again");
            CutLodForCheck(0); Free(a); Frame();
            Step("filed as it is let go");
            a = Load("a", m); CutLodForCheck(0); Free(a); a = Load("a", m); Frame(a);
            Step("let go and wanted before the frame");
        }

        private void LevelsWithoutRoom()
        {
            int a = Load("a", Sheet(1, 14)), b = Load("b", Sheet(2, 10)), c = Load("c", Strip(3, 8, 10));
            CutLodForCheck(0); Frame(a, b, c);
            Step("levels for which there is no room");
            Free(b); Frame(a, c); Gpu.Pass(9); Frame(a, c);
            Step("room comes back");
        }

        private void Module()
        {
            MeshDef m1 = Strip(1, 8, 4), m2 = Strip(2, 8, 4), m1b = Strip(1, 8, 4), bare = Strip(7, 8, 4);
            ModelDef one = Model("one", m1, m2, bare), two = Model("two", m1b);
            int a = Load("a", m1), b = Load("b", m2), ab = Load("a of two", m1b);
            Frame(a, b);
            Forget(one);
            Say($"mapped {Has(m1)} {Has(m2)} {Has(m1b)}");
            Step("a model goes and its parts still draw");
            Free(a, b); Forget(two); Forget(two);
            Step("the other goes with one part left");
            Free(ab); Pump();
            Step("all gone");
            a = Load("a", m1); MeshDef[] merged = [m1, null!, m2]; ForgetMeshes(merged);
            Say($"mapped {Has(m1)}"); int again = Load("a again", m1);
            Step("merged meshes forgotten");
            Free(a, again); ForgetMeshes(merged);
            ReclaimAtEdge();
            Step("the module's edge");
            a = Load("a", m1); b = Load("b", m2); Frame(a, b);
            Step("the next module");
        }

        private void Shares()
        {
            Say($"{Short(8)} {AboveShare(2)} {Short(0)} {AboveShare(0)}");
            int a = Acquire(Strip(1, 5000, 1)); Say($"{Short(8)} {AboveShare(2)}");
            int c = Acquire(Strip(3, 3750, 1)); Say($"{Short(8)} {AboveShare(2)}");
            int b = Acquire(Strip(2, 1, 1)); Say($"{Short(8)} {AboveShare(2)}");
            Step("vertices");
            Free(a, b, c); Say($"{Short(8)} {AboveShare(2)}");
            Step("let go, not yet pumped");
            a = Acquire(Strip(4, 3, 2917)); Say($"{Short(8)} {AboveShare(2)}");
            Step("indices");
        }

        private void ReadBack()
        {
            int a = Load("a", Strip(1, 7, 5)), card = Raw(3, 8, 12, 6, 3, g2: 90), raw = Raw(4, 8, 12, 6, 3);
            float[] v = []; ushort[] x = [];
            foreach (int r in (int[])[a, card, raw, -1, 0, 99])
                foreach (bool coarse in (bool[])[false, true])
                    foreach (bool xyz in (bool[])[false, true])
                    {
                        bool ok = CopyRangeMirror(r, ref v, out int stride, out int nv, ref x, out int n, coarse, xyz);
                        Say($"{Id(r)} {ok} {stride} {nv} {n} {(ok ? OracleHost.Digest(v.AsSpan(0, nv * stride), x.AsSpan(0, n)) : "-")}");
                    }
            var p = new List<Vector3>(); var t = new List<ushort>();
            foreach (int r in (int[])[a, raw, 99]) Say($"{HostTriangles(r, p, t)} {p.Count} {t.Count} {string.Join(' ', t.Take(4))}");
            Step("read from the host's copy");
        }

        /// <summary>Ids kept past their mesh, once another has the seat.</summary>
        private void StaleIds()
        {
            int a = Load("a", Strip(1, 8, 4)), kept = a;
            Frame(a); Free(a); Pump();
            int b = Load("b", Strip(2, 8, 4));
            Frame(b);
            Step("another mesh in the seat");
            Say($"same seat {IndexForCheck(kept) == IndexForCheck(b)}, moved {Move(kept, 8, 3)}, sized {HostMeshSize(kept, out _, out _, out _, out _, out _)}");
            Draws("drawn by the old id", kept);
            Frame(b);
            Step("written and read by the old id");
            AddRef(kept); WantBake(kept); MarkStaticRange(kept); MarkOffered(kept);
            Step("held and marked by it");
            Free(kept); Free(kept);
            Step("let go by it, twice");
            Frame(b);
            Step("and the frame after");
        }

        /// <summary>One seat through a great many tenants: a signature names one of them.</summary>
        private void Recycled()
        {
            var sigs = new HashSet<ulong>();
            MeshDef m = Strip(1, 4, 2);
            int first = Acquire(m); ulong sig = SigOf(first); sigs.Add(sig);
            Say($"{Id(first)} {sig:x}");
            int last = first;
            for (int i = 0; i < 1500; i++) { Release(last); FrameEdgeForCheck(); last = Acquire(m); sigs.Add(SigOf(last)); }
            Say($"{Id(last)}, {sigs.Count} names");
            Step("fifteen hundred tenants");
        }

        /// <summary>Loads and frees by the thousand, two submits always on their way.</summary>
        private void LongSession()
        {
            var rnd = new Lcg(20);
            var held = new List<int>();
            Gpu.Quiet = true;
            int refused = 0;
            for (int frame = 0; frame < 3000; frame++)
            {
                for (int k = rnd.Next(4); k > 0; k--)
                {
                    int kind = rnd.Next(8), seed = rnd.Next(400), nv = 4 + seed * 7 % 900;
                    int r = kind switch
                    {
                        0 => Acquire(Strip(seed, nv, 6), Skin(nv)),
                        1 => AcquireDynamic(Strip(seed, nv, 6), 5_000_000 + (ulong)frame * 8 + (ulong)k),
                        2 => Raw(1000 + (ulong)seed, nv, 18, 9, 3),
                        3 => Acquire(Sheet(seed, 7)),
                        _ => Acquire(Strip(seed, nv, 6)),
                    };
                    if (r < 0) refused++; else held.Add(r);
                }
                while (held.Count > 0 && rnd.Next(100) < (held.Count > 120 ? 75 : 45)) { int at = rnd.Next(held.Count); Release(held[at]); held.RemoveAt(at); }
                if (rnd.Next(3) == 0) CutLodForCheck(rnd.Next(3));
                if (rnd.Next(5) == 0 && held.Count > 0) Move(held[rnd.Next(held.Count)], 4, frame);
                if (rnd.Next(6) != 0) Frame(held.ToArray()); else Pump();
                if (rnd.Next(4) != 0) Gpu.Pass(Gpu.Submitted - 2);
                if (frame % 900 == 899) { Free([.. held]); held.Clear(); ReclaimAtEdge(); }
                if (frame % 300 == 299 || frame % 900 == 0) { Say($"{refused} refused, {Gpu.Uploads} uploads"); Step($"frame {frame}"); }
            }
            Free([.. held]); Pump(); Gpu.Pass(long.MaxValue);
            Step("all let go");
        }

        private sealed class Lcg(uint seed)
        {
            private uint _x = seed;
            internal int Next(int n) { _x = _x * 1664525 + 1013904223; return (int)((_x >> 8) % (uint)n); }
        }
    }
}
