using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The fixed script: each scene starts from empty tables, and each step of it is up to five rows.</summary>
    private sealed partial class Script
    {
        internal static List<string> Rows(List<string> left) => new Script { _left = left }.Run();

        /// <summary>What the audit found at the end of a scene, and what a scene that was put away left in the tables.</summary>
        private List<string> _left = [];

        private readonly List<string> _rows = [];
        private readonly List<string> _answers = [];
        private string _scene = "";
        private Host _on = null!;

        private List<string> Run()
        {
            Materials();
            Scene("mesh kinds", MeshKinds);
            Scene("node kinds", NodeKinds);
            Scene("maps", Maps);
            Scene("sheets", Sheets);
            Scene("twins", Twins);
            Scene("merged tile", MergedTile);
            Scene("nothing to draw", NothingToDraw);
            Scene("material kinds", MaterialKinds);
            Scene("coverage", Coverage);
            Scene("bumpy water", BumpyWater);
            Scene("content pairs", ContentPairs);
            Scene("pair settles", PairSettles);
            Scene("overrides", Overrides);
            Scene("dynamic", Dynamic);
            Scene("proxies", Proxies);
            Scene("texture late", TextureLate);
            Scene("texture refused", TextureRefused);
            Scene("material late", MaterialLate);
            Scene("material locked", MaterialLocked);
            Scene("materials landed in number", ManyLanded);
            Scene("reset", Reset);
            Scene("reset of a content pair", ResetContent);
            Scene("eviction", Eviction);
            Scene("eviction in use", EvictionInUse);
            Scene("quarantine", Quarantine);
            Scene("full", Full);
            Scene("room", Room);
            Scene("area", Area);
            Scene("mesh late", MeshLate, verts: 60);
            Scene("many meshes late", ManyMeshesLate, verts: 400);
            Scene("model reload", ModelReload);
            Scene("material rows", MaterialRows);
            Scene("object rows", ObjectRows);
            Scene("odd overrides", OddOverrides);
            Scene("rows full", RowsFull);
            Scene("rows grow", RowsGrow);
            Scene("row in flight", RowInFlight);
            Scene("palette", Palette);
            Scene("device lost", DeviceLost);
            Scene("lanes", Lanes);
            Scene("long session", LongSession);
            return _rows;
        }

        private void Scene(string name, Action play, int? verts = null)
        {
            _scene = name;
            _answers.Clear();
            using (_on = new Host(Say, verts) { Left = what => _left.Add($"{name}: {what}") })
            {
                play();
                Step("the end");
                _on.Left(DrawRecipe.AuditedNow());
            }
            string left = _answers.Count == 0 ? "-" : string.Join(", ", _answers);
            _rows.Add($"answers\t{_scene}: put away\t{left}");
        }

        private void Say(string what) => _answers.Add(what);

        private void Step(string name)
        {
            string key = $"{_scene}: {name}", answers = _answers.Count == 0 ? "-" : string.Join(", ", _answers);
            _answers.Clear();
            if (_lights) { LightRow(key); return; }
            if (_emits) { EmitRow(key); return; }
            if (_bakes != null) { CastRows(key); return; }
            if (_draws != null) { DrawRow(key, answers); return; }
            if (_stage != null) { StageRow(key, answers); return; }
            if (_table != null) { SeatRow(key, answers); return; }
            if (answers.Length > 1600) answers = $"{answers[..600]} .. {answers[^300..]} ({answers.Length} characters, {TexRegistry.OracleHost.Digest(answers)})";
            _rows.Add($"answers\t{key}\t{answers}");
            Row("recipes", _on.Recipes()); Row("rows", _on.Rows()); Row("holds", _on.Holds());
            void Row(string kind, string what) { if (what != "-") _rows.Add($"{kind}\t{key}\t{what}"); }
            _rows.Add($"books\t{key}\t{DrawRecipe.BooksForCheck()} | {ContentTable.BooksForCheck()}");
        }

        // ---- a frame ----

        /// <summary>One frame of the feed: the textures' workers and tick (which reads unread materials again), the material
        /// queue, the recipes' pump, the classes asked again, the rows filled.</summary>
        private void Frame()
        {
            _on.Tex.Clock.Step(50);
            _on.Tex.Work(); TexRegistry.Drain(); TexRegistry.Tick();
            MtrFeed.Pump();
            int landed = DrawRecipe.Pump(), moved = DrawRecipe.Reclassify();
            if (landed != 0) Say($"landed {landed}");
            if (moved != 0) Say($"moved {(DrawRecipe.LastMovedFull ? "too many" : string.Join(' ', DrawRecipe.LastMovedRecipes.ToArray()))} ({moved})");
            ContentTable.Upload();
        }

        private void Frames(int n) { for (; n > 0; n--) Frame(); }
        private void Frame(string name) { Frame(); Step(name); }

        // ---- shorthand ----

        private void Picture(string name, TexCoverage cov = TexCoverage.Opaque, string? txi = null)
            => _on.Tex.Put(name, new TexRegistry.OracleFile { Cov = cov, Txi = txi });

        private void Mtr(string name, string text) => _on.Files.Put(name, StandInFiles.Mtr, text);

        /// <summary>A quad at height <paramref name="z"/>, drawing <paramref name="texture"/>.</summary>
        private static MeshDef Quad(string texture, float z = 0f, float size = 1f)
        {
            var m = new MeshDef
            {
                Positions = (Vector3[])[new(0, 0, z), new(size, 0, z), new(size, size, z), new(0, size, z)],
                Normals = (Vector3[])[Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
                Indices = (uint[])[0, 1, 2, 0, 2, 3],
                BMin = new Vector3(0, 0, z), BMax = new Vector3(size, size, z),
                Textures = [texture, "", "", ""],
            };
            m.Uv[0] = (Vector2[])[new(0, 0), new(1, 0), new(1, 1), new(0, 1)];
            return m;
        }

        /// <summary>A model with <paramref name="meshes"/> under its root, one node each, kept past the cache.</summary>
        private ModelDef Model(string name, params MeshDef?[] meshes)
        {
            ModelDef m = Made(name, meshes);
            _on.Loose.Add(m);
            return m;
        }

        private static ModelDef Made(string name, params MeshDef?[] meshes)
        {
            var nodes = new NodeDef[meshes.Length + 1];
            nodes[0] = new NodeDef { Name = name, Children = Enumerable.Range(1, meshes.Length).ToArray() };
            for (int i = 1; i < nodes.Length; i++)
                nodes[i] = new NodeDef { Name = $"n{i}", Index = i, Parent = 0, Kind = NodeKind.TriMesh, ContentFlags = 0x21, Mesh = meshes[i - 1],
                                         Position = new Vector3(i * 10f, 0, 0) };
            return new ModelDef { Name = name, Nodes = nodes };
        }

        private int Ask(ModelDef m, int node = 1, bool plan = false)
        {
            int r = DrawRecipe.Intern(m, node, plan);
            Say($"{m.Name}:{node}{(plan ? " planned" : "")}={r}");
            return r;
        }

        private void AskAll(ModelDef m) { for (int n = 1; n < m.Nodes.Length; n++) Ask(m, n); }

        private int Over(ModelDef m, int node, MtrDef? mtr)
        {
            int r = DrawRecipe.InternOverride(m, node, mtr, plan: false);
            Say($"{m.Name}:{node} over {(mtr == null ? "none" : mtr.Name)}={r}");
            return r;
        }

        private int Seat(int recipe) { int p = _on.Part(); DrawRecipe.Assign(p, recipe); return p; }

        // ---- the scenes: what a node is ----

        private void MeshKinds()
        {
            foreach (string t in (string[])["orc_diff", "orc_a", "orc_b"]) Picture(t);
            (string, Action<MeshDef>)[] kinds =
            [
                ("plain", static _ => { }), ("additive", static m => m.RenderHint = "additive"), ("ADDITIVE", static m => m.RenderHint = "ADDITIVE"),
                ("water", static m => m.RenderHint = "Water"), ("another hint", static m => m.RenderHint = "glow"),
                ("transparencyhint 1", static m => m.TransparencyHint = 1), ("transparencyhint -1", static m => m.TransparencyHint = -1),
                ("tilefade 1", static m => m.TileFade = 1), ("tilefade 4", static m => m.TileFade = 4), ("beaming", static m => m.Beaming = true),
                ("no shadow", static m => m.Shadow = false), ("turning texture", static m => m.RotateTexture = true), ("lightmapped", static m => m.Lightmapped = true),
                ("colours", static m => { m.Ambient = new Vector3(0.25f, 0.5f, 2f); m.Diffuse = new Vector3(-1f, 0f, float.NaN); m.Shininess = 99f; m.Specular = Vector3.One; }),
                ("a box too small", static m => { m.BMin = new Vector3(0.5f); m.BMax = new Vector3(0.6f); }),
                ("a box too large", static m => { m.BMin = new Vector3(-9f); m.BMax = new Vector3(9f); }),
                ("a box inside out", static m => { m.BMin = new Vector3(3f); m.BMax = new Vector3(-3f); }),
                ("no texture", static m => m.Textures[0] = ""), ("texture null", static m => m.Textures[0] = "NuLl"), ("no such texture", static m => m.Textures[0] = "orc_nosuch"),
            ];
            ModelDef all = Model("orc_kinds", [.. kinds.Select(k => { MeshDef m = Quad("orc_diff"); k.Item2(m); return m; })]);
            for (int n = 1; n < all.Nodes.Length; n++) { Ask(all, n); Step(kinds[n - 1].Item1); }
            Frame("a frame"); Frame("and another");
            Say(DrawRecipe.WaterNote());
            Say($"{DrawRecipe.DiffuseCensus()}");
            AskAll(all);
            Ask(all, 1, plan: true);
            Step("asked again, and once for the plan");
        }

        private void NodeKinds()
        {
            Picture("orc_diff");
            foreach (NodeKind k in Enum.GetValues<NodeKind>())
                foreach (uint flags in (uint[])[0u, 0x21u])
                {
                    MeshDef mesh = Quad("orc_diff");
                    mesh.RenderHint = "additive";
                    ModelDef m = Model($"orc_{k}_{flags}", mesh);
                    (m.Nodes[1].Kind, m.Nodes[1].ContentFlags) = (k, flags);
                    if (k == NodeKind.Skin) m.Nodes[1].Skin = Skin();
                    Ask(m);
                }
            Step("one of each, additive");
            ModelDef d = Model("orc_rigged", Quad("orc_diff"), Quad("orc_diff"));
            foreach (int n in (int[])[1, 2]) d.Nodes[n].Kind = NodeKind.Dangly;
            d.Nodes[1].Rig = new Physics.DanglyRig { Skin = Skin() };
            AskAll(d);
            Step("a dangly mesh with a rig, and one without");
        }

        private static SkinDef Skin() => new()
        {
            Bones = (uint[])[0x03020100u, 0x03020100u, 0x03020100u, 0x03020100u],
            Weights = (Vector4[])[Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX],
        };

        private void Maps()
        {
            MeshDef Four(int hint, bool tangents)
            {
                MeshDef m = Quad("orc_m0");
                m.Textures = ["orc_m0", "orc_m1", "orc_m2", "orc_m3"];
                m.RenderHintId = hint;
                if (tangents) m.Tangents = (Vector4[])[Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX];
                return m;
            }
            Mtr("orc_full", "bitmap orc_x0\n" + string.Concat(Enumerable.Range(1, 15).Select(k => $"texture{k} orc_x{k}\n")));
            Mtr("orc_part", "texture0 null\ntexture1 NULL\ntexture3 orc_x3\ntexture11 orc_x11\n");
            Mtr("orc_hint", "renderhint NormalTangents\n" + "texture1 orc_x1\ntexture2 orc_x2\ntexture5 orc_x5\n");
            Mtr("orc_pair", "customshadervs vs_orc\ncustomshaderfs fs_orc\n" + string.Concat(Enumerable.Range(1, 11).Select(k => $"texture{k} orc_x{k}\n")));
            Mtr("orc_half", "customshaderfs fs_orc\ntexture1 orc_x1\ntexture2 orc_x2\n");
            foreach (string mtr in (string[])["", "orc_full", "orc_part", "orc_hint", "orc_pair", "orc_half"])
            {
                MtrFeed.WarmOne(mtr);
                ModelDef m = Model($"orc_maps_{mtr}", Four(0, false), Four(0, true), Four(1, false), Four(2, false), Four(3, false));
                foreach (NodeDef n in m.Nodes) if (n.Mesh != null) n.Mesh.MaterialName = mtr;
                AskAll(m);
                Step($"material \"{mtr}\" on a mesh with no tangents, with them, and with each hint");
                for (int n = 1; n < m.Nodes.Length; n++) Over(m, n, MtrDef.Resolve(mtr));
                Step($"material \"{mtr}\" put there while it runs");
            }
        }

        private void Sheets()
        {
            static MeshDef Tilted(float degrees, bool up)
            {
                MeshDef m = Quad("orc_diff");
                Matrix4x4 turn = Matrix4x4.CreateRotationX(degrees * MathF.PI / 180f);
                m.Positions = m.Positions.ToArray().Select(p => Vector3.Transform(p, turn)).ToArray();
                m.Normals = m.Normals.ToArray().Select(p => up ? Vector3.UnitZ : Vector3.Transform(p, turn)).ToArray();
                return m;
            }
            static MeshDef Stack(float gap, float slide)
            {
                MeshDef a = Quad("orc_diff"), b = Quad("orc_diff", gap);
                return new MeshDef
                {
                    Positions = a.Positions.ToArray().Concat(b.Positions.ToArray().Select(p => p + new Vector3(slide, 0, 0))).ToArray(),
                    Normals = a.Normals.ToArray().Concat(b.Normals.ToArray()).ToArray(),
                    Indices = a.Indices.ToArray().Concat(b.Indices.ToArray().Select(i => i + 4)).ToArray(),
                    Textures = ["orc_diff", "", "", ""],
                };
            }
            var many = new MeshDef { Textures = ["orc_diff", "", "", ""] };
            const int Side = 24;
            var ps = new List<Vector3>(); var ix = new List<uint>();
            for (int y = 0; y <= Side; y++) for (int x = 0; x <= Side; x++) ps.Add(new Vector3(x, y, MathF.Sin(x * 0.4f) * 0.5f));
            for (uint y = 0; y < Side; y++) for (uint x = 0; x < Side; x++) { uint v = y * (Side + 1) + x; ix.AddRange([v, v + 1, v + Side + 1, v + 1, v + Side + 2, v + Side + 1]); }
            many.Positions = ps.ToArray(); many.Indices = ix.ToArray();
            (string, MeshDef)[] all =
            [
                ("flat", Quad("orc_diff")), ("tilted 40", Tilted(40, false)), ("tilted 50", Tilted(50, false)), ("tilted 50, normals up", Tilted(50, true)), ("upright", Tilted(90, false)),
                ("upside down", Tilted(180, false)), ("two sheets 0.1 apart", Stack(0.1f, 0)), ("0.2 apart", Stack(0.2f, 0)), ("0.21 apart", Stack(0.21f, 0)), ("1 apart, beside", Stack(1f, 5f)),
                ("1 apart, half over", Stack(1f, 0.5f)), ("a hill of 1,152 faces", many),
            ];
            // of 256 faces every second is looked at: a pair of layers on two of those counts, one on two others does not
            static MeshDef Row(int upper)
            {
                var at = new List<Vector3>();
                for (int k = 0; k < 256; k++)
                {
                    float x = k == upper ? 2f * (upper - 4) : 2f * k, z = k == upper ? 1f : 0f;
                    at.AddRange([new(x, 0, z), new(x + 1, 0, z), new(x, 1, z)]);
                }
                return new MeshDef { Positions = at.ToArray(), Indices = Enumerable.Range(0, 768).Select(static k => (uint)k).ToArray(), Textures = ["orc_diff", "", "", ""] };
            }
            all = [.. all, ("256 faces, the 7th over the 3rd", Row(6)), ("256 faces, the 6th over the 2nd", Row(5)), ("256 faces, the 9th over the 5th", Row(8))];
            foreach ((string what, MeshDef mesh) in all)
                Say($"{what}: {(DrawRecipe.FacesUp(mesh) ? "faces up" : "does not")} {(DrawRecipe.IsSheet(mesh) ? "sheet" : "no sheet")} {(DrawRecipe.Layered(mesh) ? "layered" : "one layer")}");
            Step("what each is");
            MeshDef odd = Quad("orc_diff");
            odd.Indices = (uint[])[0, 0, 0, 1, 1, 1, 0, 1, 2]; Say($"degenerate first {DrawRecipe.IsSheet(odd)}");
            odd.Indices = (uint[])[0, 1, 9, 0, 1, 2]; Say($"index past the end {DrawRecipe.IsSheet(odd)} {DrawRecipe.Layered(odd)}");
            odd.Indices = (uint[])[0, 1]; Say($"two indices {DrawRecipe.IsSheet(odd)}");
            odd.Indices = (uint[])[0, 1, 2]; odd.Normals = Array.Empty<Vector3>(); Say($"no normals {DrawRecipe.FacesUp(odd)}");
            odd.Normals = (Vector3[])[new(0, 0, float.NaN), Vector3.Zero, new(0, 0.71f, 0.7f)]; Say($"a normal that is no number {DrawRecipe.FacesUp(odd)}");
            odd.Normals = (Vector3[])[Vector3.Zero]; Say($"a zero normal {DrawRecipe.FacesUp(odd)}");
            odd.Positions = (Vector3[])[new(0, 0, float.NaN), new(1, 0, 0), new(0, 1, 0)]; Say($"a corner that is no number {DrawRecipe.IsSheet(odd)} {DrawRecipe.Layered(odd)}");
            Step("odd ones");
            foreach ((string what, Action<NodeDef> make) in ((string, Action<NodeDef>)[])
                [("a hinted sheet", static n => n.Mesh!.TransparencyHint = 1), ("no hint", static _ => { }), ("not drawn", static n => { n.Mesh!.TransparencyHint = 1; n.Mesh.Render = false; }),
                 ("a skin", static n => { n.Mesh!.TransparencyHint = 1; n.Kind = NodeKind.Skin; }), ("a stack", n => { n.Mesh = Stack(1f, 0); n.Mesh.TransparencyHint = 1; })])
            {
                ModelDef m = Model("orc_ground", Quad("orc_diff"));
                make(m.Nodes[1]);
                Say($"{what}: {DrawRecipe.CarriesGroundSheet(m)} {DrawRecipe.CarriesGroundSheet(m)}");
            }
            Step("does the model carry ground");
        }

        private void Twins()
        {
            Mtr("orc_clear", "transparency 1\n"); Mtr("orc_vol", "volumetric 1\n"); Mtr("orc_fb", "sample_framebuffer 1\n"); Mtr("orc_mode", "parameter int NWN_ALPHA_MODE 2\n"); Mtr("orc_two", "twosided 1\n");
            foreach (string n in (string[])["orc_clear", "orc_vol", "orc_fb", "orc_mode", "orc_two"]) MtrFeed.WarmOne(n);
            (string, Action<NodeDef>)[] twins =
            [
                ("the same", static _ => { }), ("moved", static n => n.Position = new Vector3(1, 0, 0)), ("turned", static n => n.Orientation = new Quaternion(0, 0, 1, 0)), ("scaled", static n => n.Scale = 2f),
                ("not drawn", static n => n.Mesh!.Render = false), ("hinted", static n => n.Mesh!.TransparencyHint = 1), ("another fade", static n => n.Mesh!.TileFade = 1),
                ("additive", static n => n.Mesh!.RenderHint = "additive"), ("water", static n => n.Mesh!.RenderHint = "water"), ("a skin", static n => n.Skin = Skin()), ("a dangly", static n => n.Kind = NodeKind.Dangly),
                ("transparent material", static n => n.Mesh!.MaterialName = "orc_clear"), ("volumetric", static n => n.Mesh!.MaterialName = "orc_vol"), ("reads the frame", static n => n.Mesh!.MaterialName = "orc_fb"),
                ("mode 2", static n => n.Mesh!.MaterialName = "orc_mode"), ("two-sided", static n => n.Mesh!.MaterialName = "orc_two"),
                ("other corners", static n => n.Mesh!.Positions = (Vector3[])[new(0, 0, 0), new(1, 0, 0), new(1, 1, 0), new(0, 2, 0)]), ("other faces", static n => n.Mesh!.Indices = (uint[])[0, 1, 2, 0, 3, 2]),
            ];
            foreach ((string what, Action<NodeDef> make) in twins)
            {
                ModelDef m = Model("orc_twin", Quad("orc_t1"), Quad("orc_t2"));
                m.Nodes[2].Position = m.Nodes[1].Position;
                make(m.Nodes[2]);
                Say(what); AskAll(m);
            }
            ModelDef many = Model("orc_brood", [.. Enumerable.Range(0, 33).Select(static _ => Quad("orc_t1"))]);
            foreach (NodeDef n in many.Nodes) n.Position = default;
            Say("33 of them"); Ask(many);
            Step("a later twin");
        }

        private void MergedTile()
        {
            Picture("orc_diff");
            ModelDef m = Model("ttr01_a01_01", Quad("orc_diff"), Quad("orc_diff", 0.5f), Quad("orc_other", 1f));
            TileBuild.MergePlan plan = TileBuild.Plan(m);
            Say($"{plan.Meshes.Length} merged of {string.Join(" and ", plan.Members.Select(static b => string.Join('+', b)))}");
            for (int n = 0; n < m.Nodes.Length; n++) Ask(m, n, plan: true);
            AskAll(m);
            Step("each node, through the merge plan and past it");
            TileBuild.Forget(m);
        }

        private void NothingToDraw()
        {
            MeshDef hidden = Quad("orc_diff"), empty = Quad("orc_diff");
            hidden.Render = false; empty.Indices = Array.Empty<uint>();
            ModelDef m = Model("orc_nothing", null, hidden, empty);
            Ask(m, -1); Ask(m, 0); AskAll(m); Ask(m, 4); Ask(m, int.MaxValue); Ask(m, int.MinValue);
            Say($"{DrawRecipe.InternDynamic(m, 2, 1)} {DrawRecipe.InternDynamic(m, 9, 1)} {DrawRecipe.InternDynamic(m, 1, 1)}");
            Say($"{DrawRecipe.InternHlod(-1, 1, default, default)} {DrawRecipe.InternHlod(0, 1, default, default)} {DrawRecipe.InternHlod(DrawRecipe.Max, 1, default, default)}");
            Step("no recipe");
        }

        // ---- the scenes: what a material is ----

        private void MaterialKinds()
        {
            Picture("orc_diff", TexCoverage.Cutout);
            (string Name, string Text)[] all =
            [
                ("orc_clear", "transparency 1\n"), ("orc_two", "twosided 1\n"), ("orc_vol", "volumetric 1\ntwosided 1\n"), ("orc_volfb", "volumetric 1\nsample_framebuffer 1\n"),
                ("orc_mode2", "parameter int NWN_ALPHA_MODE 2\n"), ("orc_mode2c", "transparency 1\nparameter float NWN_ALPHA_MODE 2\n"), ("orc_mode1", "parameter int NWN_ALPHA_MODE 1\n"),
                ("orc_sfb2", "sample_framebuffer 2\n"), ("orc_sfb2p", "sample_framebuffer 2\ncustomshadervs vs_w\ncustomshaderfs fs_w\n"),
                ("orc_sfb2f", "sample_framebuffer 2\ncustomshadervs vs_w2\ncustomshaderfs fs_w2\nparameter int cx_fluid_surface 1\n"),
                ("orc_fluid", "parameter float cx_fluid_flow 1 2 3\n"), ("orc_fluidp", "parameter float cx_fluid_flow 1 2\ncustomshadervs vs_f\ncustomshaderfs fs_f\n"),
                ("orc_optout", "parameter int cx_fluid_mode -1\nparameter int cx_fluid_surface 1\n"), ("orc_flowmap", "texture12 orc_flow\n"), ("orc_flownull", "texture12 null\n"),
                ("orc_pbr", "parameter float Specularity 0.5\nparameter float Roughness 0.25\nparameter float CustomSpecularColor 1 0.5 0\nparameter int CxOrm 1\nparameter int CxFootprints 3\nparameter int CxSnowCover 0\n"),
                ("orc_disp", "parameter float DisplacementOffset 0.5\nparameter float DisplacementMultiplier 2\n"),
                ("orc_dispp", "customshadervs vs_d\ncustomshaderfs fs_d\nparameter float DisplacementOffset 0.5\nparameter float DisplacementMultiplier 2\n"),
            ];
            foreach ((string name, string text) in all) { Mtr(name, text); MtrFeed.WarmOne(name); }
            foreach ((string name, _) in all)
            {
                MeshDef lit = Quad("orc_diff"), glow = Quad("orc_diff"), water = Quad("orc_diff");
                lit.MaterialName = glow.MaterialName = water.MaterialName = name;
                glow.RenderHint = "additive"; water.RenderHint = "water";
                ModelDef m = Model(name, lit, glow, water);
                AskAll(m);
                Step($"{name}, plain, additive and water");
            }
            Frames(2);
            Step("its picture is there");
            MeshDef byBitmap = Quad("orc_two");
            Ask(Model("orc_bitmap", byBitmap));
            Step("a bitmap that names a material");
        }

        private void Coverage()
        {
            (string, TexCoverage, string?)[] pictures =
            [
                ("orc_opaque", TexCoverage.Opaque, null), ("orc_cutout", TexCoverage.Cutout, null), ("orc_blend", TexCoverage.Blended, null), ("orc_unknown", TexCoverage.Unknown, null),
                ("orc_blendadd", TexCoverage.Blended, "blending additive\n"), ("orc_punch", TexCoverage.Blended, "blending punchthrough\n"), ("orc_decal", TexCoverage.Cutout, "decal 1\n"),
                ("orc_env", TexCoverage.Blended, "envmaptexture orc_sky\n"), ("orc_bumpy", TexCoverage.Opaque, "bumpyshinytexture orc_sky\n"), ("orc_mean", TexCoverage.Opaque, "alphamean 0.5\n"),
            ];
            Mtr("orc_mode2", "parameter int NWN_ALPHA_MODE 2\n"); MtrFeed.WarmOne("orc_mode2");
            Mtr("orc_two", "twosided 1\n"); MtrFeed.WarmOne("orc_two");
            foreach ((string name, TexCoverage cov, string? txi) in pictures)
            {
                Picture(name, cov, txi);
                MeshDef plain = Quad(name), hinted = Quad(name), glow = Quad(name), mode = Quad(name), two = Quad(name);
                hinted.TransparencyHint = 1; glow.RenderHint = "additive"; mode.MaterialName = "orc_mode2"; two.MaterialName = "orc_two";
                ModelDef m = Model(name, plain, hinted, glow, mode, two);
                AskAll(m);
                Step($"{name} on its way");
                Frame($"{name} is there"); Frame($"{name} a frame later");
            }
        }

        private void BumpyWater()
        {
            Picture("orc_bumpy", TexCoverage.Opaque, "bumpyshinytexture orc_sky\n"); Picture("orc_dry");
            ModelDef m = Model("orc_lake", Quad("orc_bumpy"), Quad("orc_dry"));
            AskAll(m); Frames(3);
            Step("off");
            PartTable.WaterForCheck(true);
            Frame("on");
            Say(DrawRecipe.WaterNote());
            PartTable.WaterForCheck(false);
            Frame("off again");
        }

        // ---- the scenes: content pairs ----

        private static ContentStage.Param[] Uniforms() =>
        [
            new("fScale", ContentStage.ParamKind.Float, 0), new("vTint", ContentStage.ParamKind.Vec4, 1), new("iMode", ContentStage.ParamKind.Int, 2), new("fFar", ContentStage.ParamKind.Float, 130),
        ];

        private ModelDef Named(string model, params string[] materials)
            => Model(model, [.. materials.Select(static m => { MeshDef q = Quad("orc_diff"); q.MaterialName = m; return q; })]);

        private void Pair(string mtr, string stem, string more = "")
        {
            Mtr(mtr, $"customshadervs vs_{stem}\ncustomshaderfs fs_{stem}\n{more}");
            MtrFeed.WarmOne(mtr);
        }

        private const string Tint = "parameter float fScale 2\nparameter float vTint 0.25 0.5 0.75\nparameter int iMode 3\nparameter float fFar 9\n";

        private void ContentPairs()
        {
            Picture("orc_diff", TexCoverage.Blended);
            Pair("orc_one", "one", Tint); Pair("orc_same", "ONE", "transparency 1\n"); Pair("orc_two", "two", "texture7 orc_p0\ntexture6 orc_f\ntexture11 orc_ao\nparameter int NWN_ALPHA_MODE 2\n");
            _on.Files.Put("vs_stock", 2069, ""); _on.Files.Put("fs_stock", 2069, "");
            Pair("orc_stock", "stock"); Mtr("orc_vsonly", "customshadervs vs_one\n"); MtrFeed.WarmOne("orc_vsonly");
            ModelDef m = Named("orc_content", "orc_one", "orc_same", "orc_two", "orc_stock", "orc_vsonly");
            AskAll(m);
            Step("five materials with shaders");
            Frame("a frame");
            for (int n = 1; n <= 5; n++) Say($"row {DrawRecipe.ContentRowFor(DrawRecipe.Intern(m, n, false), default, out bool spilled)}{(spilled ? " spilled" : "")}");
            Step("the rows a part reads");
        }

        private void PairSettles()
        {
            Picture("orc_diff", TexCoverage.Cutout);
            Pair("orc_one", "one", Tint + "transparency 1\n"); Pair("orc_two", "two", Tint);
            ModelDef m = Named("orc_settle", "orc_one", "orc_two");
            AskAll(m); Frames(2);
            Step("two pairs wait for their programs");
            int one = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false)), two = DrawRecipe.Feat(DrawRecipe.Intern(m, 2, false));
            ContentPrograms.ParamsForCheck(one, Uniforms());
            ContentPrograms.SelfCheckSettle(one, vsStock: true, cuts: false, setsAlpha: true);
            Frame("the first is built and writes its alpha");
            ContentPrograms.ParamsForCheck(two, Uniforms()[..2]);
            ContentPrograms.SelfCheckSettle(two, vsStock: true, cuts: true, setsAlpha: false);
            Frame("the second is built and cuts");
            ContentPrograms.ParamsForCheck(one, [new("iMode", ContentStage.ParamKind.Int, 0), new("vTint", ContentStage.ParamKind.Int, 1), new("fscale", ContentStage.ParamKind.Float, 2)]);
            ContentPrograms.SelfCheckSettle(one, vsStock: true, cuts: false, setsAlpha: false);
            Frame("the first is built again with other uniforms");
            Frame("nothing new");
            ContentPrograms.SelfCheckSettle(two, vsStock: true, cuts: false, setsAlpha: false, failed: true);
            Frame("the second is refused");
        }

        // ---- the scenes: overrides ----

        private void Overrides()
        {
            foreach (string t in (string[])["orc_diff", "orc_red", "orc_blue"]) Picture(t);
            Mtr("orc_red_m", "texture0 orc_red\ntwosided 1\n"); Mtr("orc_blue_m", "texture0 orc_blue\nrenderhint NormalTangents\ntexture1 orc_n\ntexture2 orc_s\n");
            ModelDef m = Model("orc_dressed", Quad("orc_diff"), Quad("orc_diff"));
            AskAll(m);
            MtrDef? red = MtrDef.ResolveImmediate("orc_red_m"), upper = MtrDef.ResolveImmediate("ORC_RED_M"), blue = MtrDef.ResolveImmediate("orc_blue_m");
            Say($"{ReferenceEquals(red, upper)} {MtrDef.ResolveImmediate("null") == null} {MtrDef.ResolveImmediate("") == null} {MtrDef.ResolveImmediate("orc_nosuch") == null}");
            Over(m, 1, red); Over(m, 1, upper); Over(m, 1, blue); Over(m, 1, null); Over(m, 1, null);
            Over(m, 2, red);
            Say($"planned {DrawRecipe.InternOverride(m, 1, red, plan: true)}; bad node {DrawRecipe.InternOverride(m, 9, red)}");
            Step("one node in red, in blue and in nothing");
            int p = Seat(DrawRecipe.Intern(m, 1, false));
            DrawRecipe.Assign(p, Over(m, 1, red)); Step("a part goes red");
            DrawRecipe.Assign(p, Over(m, 1, blue)); DrawRecipe.Assign(p, Over(m, 1, blue)); Step("then blue");
            DrawRecipe.Assign(p, -1); Step("then nothing");
            Frames(3);
            DrawRecipe.Forget(m);
            Step("its model goes");
        }

        private int Dyn(ModelDef m, int range, bool over = false, MtrDef? mtr = null, int node = 1, MeshDef? mesh = null)
        {
            int r = DrawRecipe.InternDynamic(m, node, range, over, mtr, mesh);
            if (r >= 0) _on.Own.Add(r);
            Say($"{m.Name}:{node} its own={r}");
            return r;
        }

        private int Range(MeshDef m) => MeshArena.Acquire(m);

        private void Dynamic()
        {
            Picture("orc_diff"); Picture("orc_red");
            Mtr("orc_red_m", "texture0 orc_red\n"); Pair("orc_one", "one", Tint);
            MtrDef? red = MtrDef.ResolveImmediate("orc_red_m"), one = MtrDef.Resolve("orc_one");
            ModelDef m = Model("orc_cloak", Quad("orc_diff"), Quad("orc_diff", 2f));
            m.Nodes[1].Kind = NodeKind.Dangly; m.Nodes[1].Rig = new Physics.DanglyRig { Skin = Skin() };
            m.Nodes[2].Kind = NodeKind.Skin; m.Nodes[2].Skin = Skin();
            Ask(m);
            int a = Dyn(m, Range(m.Nodes[1].Mesh!)), b = Dyn(m, Range(m.Nodes[1].Mesh!), over: true, red), c = Dyn(m, Range(Quad("orc_x", 3f)), node: 2, mesh: Quad("orc_red", 3f));
            Step("three of their own");
            uint gen = DrawRecipe.Gen(a);
            int p = Seat(a);
            DrawRecipe.SetDynamicMaterial(a, true, one); Step("one takes a content pair");
            DrawRecipe.SetDynamicMaterial(a, true, null); Step("then no material");
            DrawRecipe.SetDynamicMaterial(a, false, null); DrawRecipe.SetDynamicMaterial(DrawRecipe.Intern(m, 1, false), true, red); DrawRecipe.SetDynamicMaterial(-1, true, red); DrawRecipe.SetDynamicMaterial(999, true, red);
            Step("then its own again; a shared one, and two that are not there, are left alone");
            DrawRecipe.RetireDynamic(new RecipeId(a, gen + 1)); DrawRecipe.RetireDynamic(default); DrawRecipe.RetireDynamic(new RecipeId(DrawRecipe.Max, 0));
            Step("given back under another generation, and no slot");
            DrawRecipe.RetireDynamic(new RecipeId(a, gen));
            Step("given back while a part draws it");
            DrawRecipe.Assign(p, b);
            Step("the part goes to another");
            DrawRecipe.RetireDynamic(new RecipeId(a, gen)); DrawRecipe.RetireDynamic(DrawRecipe.IdOf(c));
            Step("given back twice, and one nobody drew");
            Seat(b);
            DrawRecipe.Forget(m);
            Step("the model goes with two parts on the last");
        }

        private void Proxies()
        {
            Picture("orc_diff"); Mtr("orc_tile", "texture0 orc_diff\ntexture1 orc_n\nparameter float Roughness 0.5\ntransparency 1\ntwosided 1\n"); MtrFeed.WarmOne("orc_tile");
            ModelDef m = Named("orc_ground", "orc_tile");
            int r = Ask(m);
            foreach (bool border in (bool[])[false, true])
            {
                int h = DrawRecipe.InternHlod(r, Range(Quad("orc_x", 4f)), new Vector3(-1, -2, -3), new Vector3(5, 6, 7), border);
                _on.Own.Add(h);
                Say($"proxy {h}");
            }
            Step("two proxies of one tile");
            Frames(2);
            OverrideReset.Apply(new HashSet<string> { "orc_tile" }, false);
            Step("the tile's material read again");
            Say($"{DrawRecipe.InternHlod(DrawRecipe.Max - 1, 1, default, default)} {DrawRecipe.InternHlod(r, -1, default, default)}");
            DrawRecipe.Forget(m);
            Step("the tile goes, its proxies stay");
        }
    }
}
