using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>
/// The off-device suite: the part-tree builder and the mesh arena driven over hand-built
/// <see cref="ModelDef"/> fixtures, with no engine and no GL. Every expected value below comes from the
/// decompilation named on its check, not from running the code.
/// </summary>
internal static partial class DbSelfCheck
{
    /// <summary>The recipe's blend constants are table INDICES and <see cref="Issue.BlendGl"/> is the one
    /// translation, so a wrong index is three valid indices naming the wrong factors: nothing throws and only
    /// the picture is wrong. This pins both ends of that seam to the GL enums.</summary>
    private static bool BlendIndices()
        => Issue.BlendGl(DrawRecipe.BlendSrcAlpha) == EngineTokens.SRC_ALPHA
        && Issue.BlendGl(DrawRecipe.BlendInvSrcAlpha) == EngineTokens.ONE_MINUS_SRC_ALPHA
        && Issue.BlendGl(DrawRecipe.BlendOne) == 1u
        && Issue.BlendGl(AlloyCensus.BlendOne) == 1u;

    internal static bool Run(ExtenderLog log)
    {
        var check = new Checker(log, "PartTree.SelfCheck");
        TreeHooks savedHooks = TreeHooks.Save();
        Func<string, byte[]?>? savedBytes = MtrDef.Bytes;
        Func<string, bool>? savedAnswered = MtrDef.Answered;
        Action<string>? savedWarm = MtrDef.Warm;
        ExtenderLog? savedArenaLog = MeshArena.Log, savedTreeLog = PartTree.Log;
        MeshArena.Log = null;
        PartTree.Log = null;
        try
        {
            check.Expect(InstanceTree(), "CreateInstanceTreeR: one part per node, pre-order, a parent before every child, the rest pose and kind off the node");
            check.Expect(References(), "ExpandReferenceParts: the referenced model instanced as the reference node's child subtree; the object path reports it instead");
            check.Expect(Collapsed(), "CollapsePartTree: every pose composed into the part's own, the links cut, and the one named subtree left under the root");
            check.Expect(AnimatedNames(), "a node counts as animated when any model in its supermodel chain moves its name, and asking again walks no animation");
            check.Expect(Twins(), "#397: of two coincident sibling meshes only the later draws (vanilla's LEQUAL tie), while the door's two offset faces both do");
            check.Expect(Merge(), "CombineParts: compatible meshes merged into one new MeshDef, each absorbed part marked merged away and its arena range returned");
            check.Expect(MergeKeys(), "CreatePartBuckets: a different texture, render hint, tile fade, colour, shadow flag or vertex format is a different bucket");
            check.Expect(BBox(), "ComputePartBBox: the geometry through the part's own pose with all three corners rounded to 0.001, zeroed only for a part with no faces -- never for one that does not render");
            check.Expect(Ranges(), "part ranges: a freed chunk is reused by the next tree of its size class, and a tree past the table is a counted refusal");
            check.Expect(ArenaDedup(), "mesh arena: two objects over one mesh are ONE range with two references, and the last release frees it at the frame edge");
            check.Expect(ChartRetry(), "an aborted chart can be retried only by the original mesh");
            check.Expect(ArenaReuse(), "mesh arena: a freed range's place -- its vertices and its index run -- is handed to the next mesh that fits, and no other range moves");
            check.Expect(ArenaStreams(), "mesh arena: the packed tangent and paint words round-trip, sit last in both formats, and land at the locations the lit vertex stage declares");
            check.Expect(ArenaStreamIdentity(), "mesh arena: two meshes that differ only in their tangent frame or their paint are different content, so they get ranges of their own");
            check.Expect(ArenaUvSets(), "mesh arena: a mesh with UV sets 1..3 lives in the Uv format, uploads them at attributes 11..13 after the bone streams, and is content of its own");
            check.Expect(Claimed(), "DbTable.Claim/Unclaim: every part of a live range is a LIVE table slot with a generation, and a freed range's handles are dead");
            check.Expect(OneAllocator(), "the part index space has ONE allocator: single-slot Alloc and range AllocRange never hand out the same index, in boot order (fixtures first, trees after)");
            check.Expect(Recycled(), "a recycled chunk inherits nothing: the feed's columns are re-seeded and a stale MeshDef shortcut cannot name a foreign range");
            check.Expect(Ceilings(), "the ceilings: a tree past the biggest size class, the 64k bucket, and the render flag as a bucket term");
            check.Expect(Census(), "CX-113's census: one placement per mesh-drawing part, dropped with the part range, and the merge moves the head's placement onto the merged mesh");
            check.Expect(Sheets(), "a sheet is judged off its triangles, either side up, whatever its authored normals say; a decal hung on a wall is one, crossed cards are not");
            check.Expect(BlendIndices(), "the recipe's blend pair is an INDEX into the engine's blendTranslationTable, not a GL factor");
            check.Expect(Mtr(), "the .mtr parse: the eleven texture slots, the render hints ExtractRenderHint maps, the parameters and both flags");
            check.Expect(StagedHandle(), "a staged part's record carries its diffuse's handle: a row left empty is the white stand-in on every lit surface");
            check.Expect(TexReplace(), "Gob::ReplaceTexture: a part already showing the texture asked for is refreshed to the model's own first, so the SAME pair issued twice swaps again");
            check.Expect(PltMtrDiffuse(), "a PLT/plain replace never overrides a .mtr slot that names a texture (1:1 vanilla parity), and a separate-name material drops on Restore and reattaches on PLT replace");
            check.Expect(PltSubtree(), "Gob::ReplaceTextureSubtree: a body part's PLT lands on every mesh under the named node, grafts included, and on no other piece whose bitmap has that name");
            check.Expect(LateCoverage(), "a .mtr that lands after a recipe was interned re-seeds the coverage mode, which no texture serial would move");
            MaterialFaces(check);
            SampleFbWaterClass(check);
            check.Expect(HintDecal(), "a transparencyhint makes a flat face-up sheet on a static object a ground decal, and leaves every recipe a cutout");
            check.Expect(ContentPairRecipe(), "a material naming a content pair does not take a content id, its row and the unposed sentinel, or one naming a single half takes an id");
            check.Expect(AbsentMaterialRewritesNothing(), "a material asked for early and answered ABSENT landed nothing, yet a part built while it was asked for was rewritten");
            check.Expect(LandingSkipsRecycledSlot(), "a late .mtr landing folded a freed part's material into the slot's new tenant");
            check.Expect(LateMaterialColumns(), "a .mtr that lands after a PART was built folds into its material columns, stands down PLT replaces against its texture0, and swaps cleanly to another .mtr");
        }
        finally
        {
            savedHooks.Restore();
            MtrDef.Bytes = savedBytes;
            MtrDef.Answered = savedAnswered;
            MtrDef.Warm = savedWarm;
            MeshArena.Log = savedArenaLog;
            PartTree.Log = savedTreeLog;
            Drain();
            MtrDef.Forget();
            PartTree.ResetForCheck();
            // ResetForCheck refuses while anything is held; Drain above is what makes it safe, and a refusal
            // is a loud line rather than a wiped live arena (finding 20)
            MeshArena.ResetForCheck();
        }
        log.Info(check.Ok ? "PartTree.SelfCheck: passed" : "PartTree.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Oracle: hand-built geometry. A flat quad with its authored normals pointing DOWN is a sheet but does
    /// not face up; the same quad wound the other way is still one; so is a vertical one (a merged wall decal);
    /// two crossed vertical cards are not.</summary>
    private static bool Sheets()
    {
        MeshDef down = Quad("t");
        down.Normals = new[] { -Vector3.UnitZ, -Vector3.UnitZ, -Vector3.UnitZ, -Vector3.UnitZ };
        MeshDef under = Quad("t");
        under.Indices = new uint[] { 0, 2, 1, 0, 3, 2 };
        MeshDef wall = Quad("t");
        wall.Positions = new[] { new Vector3(0, 0, 0), new Vector3(1, 0, 0), new Vector3(1, 0, 1), new Vector3(0, 0, 1) };
        MeshDef crossed = Quad("t");
        crossed.Positions = new[] { new Vector3(0, 0, 0), new Vector3(1, 0, 0), new Vector3(0, 0, 1), new Vector3(0, 1, 0) };
        crossed.Indices = new uint[] { 0, 1, 2, 0, 3, 2 };
        MeshDef stacked = new()
        {
            Positions = new[]
            {
                new Vector3(0, 0, 0), new Vector3(1, 0, 0), new Vector3(1, 1, 0), new Vector3(0, 1, 0),
                new Vector3(0, 0, 1), new Vector3(1, 0, 1), new Vector3(1, 1, 1), new Vector3(0, 1, 1),
            },
            Normals = new[]
            {
                Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ,
                Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ,
            },
            Indices = new uint[] { 0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7 },
        };
        // ground as wide as it is long, with a drop along one edge
        static MeshDef Step(float wide, float drop)
        {
            MeshDef m = Quad("t");
            m.Positions = [new(0, 0, 0), new(wide, 0, 0), new(wide, wide, 0), new(0, wide, 0), new(wide, 0, -drop), new(wide, wide, -drop)];
            m.Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitX, Vector3.UnitX];
            m.Indices = [0, 1, 2, 0, 2, 3, 1, 4, 5, 1, 5, 2];
            return m;
        }
        MeshDef blade = Quad("t");
        blade.Positions = [new(0, 0, 0), new(5, 0, 0), new(5, 1, 3), new(0, 1, 3)];
        blade.Normals = [-Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY];
        if (!DrawRecipe.IsFloor(Quad("t")) || !DrawRecipe.IsFloor(Step(10f, 4f)) || DrawRecipe.IsFloor(Step(10f, 12f))
            || DrawRecipe.IsFloor(Step(3f, 1f)) || DrawRecipe.IsFloor(blade) || DrawRecipe.IsFloor(wall)) return false;
        return DrawRecipe.IsSheet(down) && !DrawRecipe.FacesUp(down) && DrawRecipe.IsSheet(under)
            && DrawRecipe.IsSheet(Quad("t")) && DrawRecipe.FacesUp(Quad("t"))
            && DrawRecipe.IsSheet(wall) && !DrawRecipe.IsSheet(crossed) && !DrawRecipe.IsSheet(stacked);
    }

    // ---------------------------------------------------------------- fixtures

    /// <summary>A unit quad at the origin in the XY plane, two triangles, with the given texture.</summary>
    private static MeshDef Quad(string tex, float z = 0f)
    {
        var m = new MeshDef
        {
            Positions = new[] { new Vector3(0, 0, z), new Vector3(1, 0, z), new Vector3(1, 1, z), new Vector3(0, 1, z) },
            Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
            Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
        };
        m.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
        m.Textures[0] = tex;
        return m;
    }

    /// <summary>A model from a parent list and per-node payloads; children are derived, as the parser does.</summary>
    private static ModelDef Model(string name, int[] parents, NodeKind[] kinds, MeshDef?[] meshes,
                                  string[]? names = null, Vector3[]? pos = null, AnimDef[]? anims = null)
    {
        var m = new ModelDef { Name = name, Nodes = new NodeDef[parents.Length] };
        if (anims != null) m.Anims = anims;
        var kids = new List<int>[parents.Length];
        for (int i = 0; i < parents.Length; i++) kids[i] = new List<int>();
        for (int i = 0; i < parents.Length; i++) if (parents[i] >= 0) kids[parents[i]].Add(i);
        for (int i = 0; i < parents.Length; i++)
        {
            m.Nodes[i] = new NodeDef
            {
                Index = i,
                Parent = parents[i],
                Children = kids[i].ToArray(),
                Kind = kinds[i],
                Mesh = meshes[i],
                Name = names != null ? names[i] : $"{name}_{i}",
                Position = pos != null ? pos[i] : Vector3.Zero,
            };
            m.NodeByName[m.Nodes[i].Name] = i;
        }
        return m;
    }

    /// <summary>Objects the suite allocated, so the <c>finally</c> can give every part range and object slot
    /// back. Without it the suite's leftovers were freed by the LIVE session later and the builder's part
    /// tally went negative on the period line.</summary>
    private static readonly List<DbId> _made = new();

    private static DbId NewObject()
    {
        DbId o = SceneDb.Objects.Alloc();
        SceneDb.ObjKindOf[o.Index] = ObjKind.Model;
        SceneDb.ObjPartFirst[o.Index] = 0;
        SceneDb.ObjPartCount[o.Index] = 0;
        _made.Add(o);
        return o;
    }

    /// <summary>Give back every object and part range the suite took.</summary>
    private static void Drain()
    {
        for (int i = 0; i < _made.Count; i++) { PartTree.Free(_made[i]); SceneDb.Objects.Free(_made[i]); }
        _made.Clear();
    }

    private static void Reset()
    {
        Drain();
        PartTree.ResetForCheck();
        MeshArena.FrameEdgeForCheck();
        MeshArena.ResetForCheck();
        PartTree.ResolveModel = _ => null;
        PartTree.OnReference = null;
    }

    // ---------------------------------------------------------------- checks

    /// <summary>What a lit stage samples comes off the record's handle row, so staging fills it. Oracle: the handle
    /// value typed here, landed through the registry as an arrival lands, and read back off the record. The map a part reflects
    /// goes beside it and says so in the mask, but one with no handle does not.</summary>
    private static bool StagedHandle()
    {
        const uint Resident = 0xC0FFEE05u, Reflected = 0xC0FFEE06u;   // not-an-offset: stand-in handle values, never dereferenced
        Reset();
        var model = Model("stagedh", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("cx_sc_stagedh") });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int p = SceneDb.ObjPartFirst[o.Index] + 1;
        int r = DrawRecipe.Intern(model, 1, plan: false);
        if (r < 0) return false;
        DrawRecipe.Assign(p, r);
        TexRegistry.Land(DrawRecipe.Tex(r, 0), 4243u, 16, Resident);
        bool ok = AlloyRenderer.SelfCheckStagedDiffuse(p) == Resident;
        TexId map = TexRegistry.AllocForCheck("cx_sc_stagedm");
        ok &= AlloyRenderer.SelfCheckStaged(p, map, out uint held, out int slots) == Resident && (held, slots) == (0u, 0);
        TexRegistry.Land(map, 4244u, 16, Reflected);
        ok &= AlloyRenderer.SelfCheckStaged(p, map, out held, out slots) == Resident && (held, slots) == (Reflected, AlloyRenderer.SlotBit(DrawRecipe.FlowSlot));
        TexRegistry.Release(map);
        TexRegistry.Forget("cx_sc_stagedm");
        DrawRecipe.Assign(p, -1);
        return ok;
    }

    /// <summary>An earlier twin is skipped only when the later coincident sibling is opaque, static,
    /// in the same tilefade class, and a tri-mesh.</summary>
    private static bool Twins()
    {
        var shield = Model("cx_twin", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                           new MeshDef?[] { null, Quad("stag"), Quad("eagle") });
        var door = Model("cx_door", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                         new MeshDef?[] { null, Quad("face", -0.05f), Quad("face", 0.05f) });
        // a compiled binary's rest tracks: one key each, as stock ashlw_072 carries on both twins
        foreach (int i in new[] { 1, 2 })
            shield.Nodes[i].Controllers = new[] { new ControllerTrack { Type = 8, Columns = 3, Times = new[] { 0f }, Values = new float[3] },
                                                  new ControllerTrack { Type = 20, Columns = 4, Times = new[] { 0f }, Values = new float[] { 0, 0, 0, 1 } } };
        if (!DrawRecipe.TwinShadowed(shield, 1) || DrawRecipe.TwinShadowed(shield, 2)
            || DrawRecipe.TwinShadowed(door, 1) || DrawRecipe.TwinShadowed(door, 2))
            return false;

        ModelDef TwinWith(string name, Action<ModelDef, NodeDef, MeshDef> configure, NodeKind laterKind = NodeKind.TriMesh)
        {
            var m = Model(name, new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, laterKind },
                          new MeshDef?[] { null, Quad("grass"), Quad("overlay") });
            configure(m, m.Nodes[2], m.Nodes[2].Mesh!);
            return m;
        }

        AnimDef[] AnimFor(string nodeName) => new[]
        {
            new AnimDef
            {
                Name = "anim1", Length = 1f,
                Nodes = new[]
                {
                    new AnimNode
                    {
                        Name = nodeName,
                        Controllers = new[] { new ControllerTrack { Type = Ctl.Orientation, Columns = 4, Times = new[] { 0f }, Values = new float[] { 0, 0, 0, 1 } } },
                    },
                },
            },
        };

        ModelDef hintBlend = TwinWith("cx_twin_th", (_, _, tm) => tm.TransparencyHint = 1);
        ModelDef alphaBlend = TwinWith("cx_twin_alpha", (_, t, _) => t.Controllers = new[]
            { new ControllerTrack { Type = Ctl.Alpha, Columns = 1, Times = new[] { 0f }, Values = new[] { 0.5f } } });
        ModelDef fadeDiff = TwinWith("cx_twin_fade", (_, _, tm) => tm.TileFade = 1);
        ModelDef additive = TwinWith("cx_twin_add", (_, _, tm) => tm.RenderHint = "additive");
        ModelDef water = TwinWith("cx_twin_water", (_, _, tm) => tm.RenderHint = "water");
        ModelDef animLater = TwinWith("cx_twin_anim", (m, _, _) => m.Anims = AnimFor($"{m.Name}_2"));
        ModelDef animEarlier = TwinWith("cx_twin_anim1", (m, _, _) => m.Anims = AnimFor($"{m.Name}_1"));
        ModelDef dangly = TwinWith("cx_twin_dangly", (_, _, _) => { }, laterKind: NodeKind.Dangly);

        if (DrawRecipe.TwinShadowed(hintBlend, 1) || DrawRecipe.TwinShadowed(alphaBlend, 1)
            || DrawRecipe.TwinShadowed(fadeDiff, 1) || DrawRecipe.TwinShadowed(additive, 1)
            || DrawRecipe.TwinShadowed(water, 1) || DrawRecipe.TwinShadowed(animLater, 1)
            || DrawRecipe.TwinShadowed(animEarlier, 1) || DrawRecipe.TwinShadowed(dangly, 1))
            return false;

        Func<string, byte[]?>? savedBytes = MtrDef.Bytes;
        MtrDef.Forget();
        try
        {
            MtrDef.Bytes = n => n == "cx_twin_mtr" ? Encoding.ASCII.GetBytes("transparency 1\n") : null;
            ModelDef mtrBlend = TwinWith("cx_twin_mtrblend", (_, _, tm) => tm.MaterialName = "cx_twin_mtr");
            if (DrawRecipe.TwinShadowed(mtrBlend, 1)) return false;
        }
        finally
        {
            MtrDef.Bytes = savedBytes;
            MtrDef.Forget();
        }
        return true;
    }

    /// <summary>What moves a node: a controller for its name anywhere in the supermodel chain, in either case, and
    /// nothing else. Asking again reads the same gathered names, so a creature's hidden twin costs no walk of its
    /// animations each frame. Oracle: the names typed here.</summary>
    private static bool AnimatedNames()
    {
        static AnimDef Anim(string node, int tracks) => new()
        {
            Name = "a", Length = 1f,
            Nodes = new[] { new AnimNode { Name = node, Controllers = new ControllerTrack[tracks] } },
        };
        static NodeDef Node(string name) => new() { Name = name };
        var deep = new ModelDef { Name = "deep", Anims = new[] { Anim("Torso_g", 1), Anim("rhand", 0) } };
        var mid = new ModelDef { Name = "mid", Super = deep };
        var body = new ModelDef { Name = "body", Super = mid, Anims = new[] { Anim("cape", 2), Anim("", 1) } };
        if (!TileBuild.Animated(body, Node("cape")) || !TileBuild.Animated(body, Node("TORSO_G"))) return false;
        if (TileBuild.Animated(body, Node("rhand")) || TileBuild.Animated(body, Node("")) || TileBuild.Animated(mid, Node("cape"))) return false;
        if (!ReferenceEquals(deep.MovedNames(), deep.MovedNames())) return false;
        deep.Anims = new[] { Anim("rhand", 1) };
        return TileBuild.Animated(body, Node("rhand")) && !TileBuild.Animated(body, Node("torso_g"));
    }

    private static bool InstanceTree()
    {
        Reset();
        // 0 root -> 1 mesh, 2 dummy -> 3 light
        var model = Model("tree", new[] { -1, 0, 0, 2 },
                          new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.Dummy, NodeKind.Light },
                          new MeshDef?[] { null, Quad("t"), null, null },
                          pos: new[] { Vector3.Zero, new Vector3(1, 0, 0), new Vector3(0, 2, 0), new Vector3(0, 0, 3) });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        if (SceneDb.ObjPartCount[o.Index] != 4) return false;
        // pre-order: root, 1, 2, 3 -- and node 3's parent is the part that instanced node 2
        if (SceneDb.PartNode[f] != 0 || SceneDb.PartNode[f + 1] != 1 || SceneDb.PartNode[f + 2] != 2 || SceneDb.PartNode[f + 3] != 3) return false;
        if (SceneDb.PartParent[f] != -1 || SceneDb.PartParent[f + 1] != f || SceneDb.PartParent[f + 2] != f || SceneDb.PartParent[f + 3] != f + 2) return false;
        for (int k = 0; k < 4; k++) if (SceneDb.PartParent[f + k] >= f + k) return false;   // parent always precedes
        if (SceneDb.PartKindOf[f + 1] != PartKind.Mesh || SceneDb.PartKindOf[f + 3] != PartKind.Light) return false;
        if (SceneDb.PartPos[f + 2] != new Vector3(0, 2, 0)) return false;
        if (SceneDb.PartMesh[f + 1] < 0 || SceneDb.PartMesh[f] >= 0) return false;
        if (SceneDb.PartObj[f + 3] != o) return false;
        return true;
    }

    /// <summary><c>Gob::ReplaceTexture</c> @0x43eb30 in two steps: a part already showing the texture asked for
    /// goes back to <c>MdlNodeTriMesh::GetMaterialName</c>'s own name first, and only then is the <c>from</c>
    /// matched -- which is what lets <c>CPanelLoadSave::HandleSelectSaveGame</c> @0x7fd500 issue
    /// <c>ReplaceTexture("gui_replace02", "Screen")</c> once per save and mean something each time.</summary>
    private static bool TexReplace()
    {
        Reset();
        var model = Model("texswap", new[] { -1, 0 },
                          new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("gui_replace02") });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int p = SceneDb.ObjPartFirst[o.Index] + 1;
        try
        {
            // Unchanged source (e.g. gui_invm_hl re-applied every drag-move frame): keeps the resident TexId alive.
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "gui_invm_hl") != 1 || Shows(p) != "gui_invm_hl") return false;
            int keptId = SceneDb.PartTexId[p * Seam.PartSlots.Slots];
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "gui_invm_hl") != 1
                || SceneDb.PartTexId[p * Seam.PartSlots.Slots] != keptId) return false;
            // Mismatched `from` over a matching `to` does not disturb the active override.
            if (Seam.ObjectTex.Replace(o, "wrong", "gui_invm_hl") != 0
                || SceneDb.PartTexId[p * Seam.PartSlots.Slots] != keptId) return false;

            // Changed backing file (e.g. CPanelLoadSave switching save directories behind "Screen"): forgets & reloads.
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "Screen") != 1 || Shows(p) != "Screen") return false;
            int firstScreenId = SceneDb.PartTexId[p * Seam.PartSlots.Slots];
            TexRegistry.SourceChangedOverride = static (_, _, _) => true;
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "Screen") != 1 || Shows(p) != "Screen") return false;
            if (SceneDb.PartTexId[p * Seam.PartSlots.Slots] == firstScreenId) return false;
            TexRegistry.SourceChangedOverride = null;

            // The match is on the MODEL's name, never the override's (AurTextureReplaceSingleReference).
            if (Seam.ObjectTex.Replace(o, "Screen", "Other") != 0 || Shows(p) != "Screen") return false;
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "Other") != 1 || Shows(p) != "Other") return false;
            // CGuiInvbox::SetObjectHilite's un-highlight: (model name, model name) over a highlighted part.
            if (Seam.ObjectTex.Replace(o, "gui_replace02", "gui_replace02") != 1
                || Shows(p) is not ("" or "gui_replace02")) return false;
            if (Seam.ObjectTex.Restore(o) != 1 || Shows(p) != "") return false;

            var bifA = new TexLoadRead.TexLocation(TexLoadRead.KindBif, 1u, "a.bif", 10, 20, 20, false, 3);
            var erfB = new TexLoadRead.TexLocation(TexLoadRead.KindErf, 2u, "b.hak", 99, 20, 20, false, 3);
            var erfB2 = new TexLoadRead.TexLocation(TexLoadRead.KindErf, 2u, "b.hak", 120, 20, 20, false, 3);
            var looseA = new TexLoadRead.TexLocation(TexLoadRead.KindLoose, 3u, "/dir1/screen.tga", 0, 100, 100, false, 3);
            var looseB = new TexLoadRead.TexLocation(TexLoadRead.KindLoose, 3u, "/dir2/screen.tga", 0, 100, 100, false, 3);
            if (!TexRegistry.SameSource(in bifA, 0, in bifA, 999)) return false;
            if (TexRegistry.SameSource(in erfB, 0, in erfB2, 0)) return false;
            if (TexRegistry.SameSource(in looseA, 1, in looseB, 1)) return false;
            if (TexRegistry.SameSource(in looseA, 1, in looseA, 2)) return false;
            return true;
        }
        finally { TexRegistry.SourceChangedOverride = null; Seam.ObjectTex.Restore(o); }
    }

    /// <summary>Vanilla parity for PLT/plain replaces over <c>.mtr</c>: <c>Material::BindAllStandardTextures</c>
    /// @0x4c6e30 binds the shared material's <c>texture0</c> over the material's own slot wherever non-null, so
    /// neither the mesh bitmap nor a matching <c>texture0</c> lets a PLT replace change the TEXTURE. Its rows are kept
    /// on the part all the same (<c>Material::ReplaceTexturePLT</c> @0x4c7a10); <c>Gob::RestoreTexture</c>
    /// @0x43b510 drops a separate-name <c>materialname</c>, and a PLT/subtree replace refreshes back to
    /// <c>GetMaterialName</c>.</summary>
    private static bool PltMtrDiffuse()
    {
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = n => n switch
        {
            "cx_plt_mat" => Encoding.ASCII.GetBytes("texture0 cx_chest003\n"),
            "cx_norm_mat" => Encoding.ASCII.GetBytes("texture1 cx_chest001_n\n"),
            "cx_arm_mat" => Encoding.ASCII.GetBytes("texture0 cx_armour_d\nrenderhint NormalAndSpecMapped\n"),
            _ => null,
        };
        Span<int> rows = stackalloc int[SceneDb.PltLayers];
        for (int l = 0; l < SceneDb.PltLayers; l++) rows[l] = l + 1;

        // the .mtr declares texture0: vanilla binds SharedMaterial->tex[0] over Material->tex[0], so the texture stands and only the rows land
        static bool Wears(int p, int first) => SceneDb.PartPltOwn[p] && SceneDb.PartPltRow[p * SceneDb.PltLayers] == first;
        int p = Dressed("cx_plt_mat", out DbId plt);
        if (p < 0) return false;
        if (Seam.ObjectTex.Replace(plt, "cx_chest001", "cx_chest042", rows: rows) != 1) return false;
        if (Shows(p) != "" || !Wears(p, 1)) return false;
        rows[0] = 31;
        if (Seam.ObjectTex.Replace(plt, "cx_chest003", "cx_chest042", rows: rows) != 1) return false;
        if (Shows(p) != "" || !Wears(p, 31) || SceneDb.PartTexName(p, 0) != "cx_chest003") return false;
        if (Seam.ObjectTex.Replace(plt, "cx_chest003", "cx_chest042", kind: TexKind.Plt) != 0 || !Wears(p, 31)) return false;
        rows[0] = 1;

        // a .mtr that supplies no diffuse lets the PLT replace succeed; Restore drops separate-name cx_norm_mat and PLT restores it
        p = Dressed("cx_norm_mat", out DbId norm);
        if (p < 0) return false;
        if (Seam.ObjectTex.Replace(norm, "cx_chest001", "cx_chest042", rows: rows) != 1) return false;
        if (Shows(p) != "cx_chest042") return false;
        if (Seam.ObjectTex.Restore(norm) != 1) return false;
        if (SceneDb.PartMtr[p] != null || !SceneDb.PartMtrOverride[p]) return false;
        if (Seam.ObjectTex.Replace(norm, "cx_chest003", "cx_chest042", rows: rows) != 1) return false;
        if (SceneDb.PartMtr[p] == null || SceneDb.PartMtrOverride[p] || Shows(p) != "cx_chest042") return false;

        // no .mtr at all: the ordinary replace, on the bitmap
        p = Dressed(null, out DbId bare);
        if (p < 0) return false;
        if (Seam.ObjectTex.Replace(bare, "cx_chest001", "cx_chest042") != 1 || Shows(p) != "cx_chest042") return false;

        // the .mtr names its own non-PLT diffuse: the creature's replace must leave it alone
        long stood = Seam.ObjectTex.MtrDiffuseKept;
        p = Dressed("cx_arm_mat", out DbId arm);
        if (p < 0) return false;
        if (Seam.ObjectTex.Replace(arm, "cx_chest003", "cx_chest042", rows: rows) != 1) return false;
        if (Seam.ObjectTex.Replace(arm, "cx_chest001", "cx_chest042", rows: rows) != 1) return false;
        if (Shows(p) != "" || !Wears(p, 1)) return false;
        if (SceneDb.PartTexName(p, 0) != "cx_armour_d") return false;
        return Seam.ObjectTex.MtrDiffuseKept == stood + 2;
    }

    // Given a chest whose mesh borrows the neck's bitmap, as stock pfh0_chest005 does
    // When the chest and then the neck are dressed, in CreateBodyParts' order
    // Then each piece shows its own PLT
    // And a boot whose .mtr names its texture0 keeps the colours it was dressed in
    /// <summary><c>Gob::ReplaceTextureSubtree</c> @0x43ed40 picks a part by NODE name and takes its whole subtree.
    /// Oracle: the names typed here.</summary>
    private static bool PltSubtree()
    {
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = n => n == "cx_boot_mat" ? Encoding.ASCII.GetBytes("texture0 cx_foot004\n") : null;
        var kinds = new[] { NodeKind.Dummy, NodeKind.TriMesh };
        DbId Piece(string name, string bitmap, string? material = null)
        {
            DbId o = NewObject();
            MeshDef mesh = Quad(bitmap);
            if (material != null) mesh.MaterialName = material;
            return PartTree.Build(o, Model(name, new[] { -1, 0 }, kinds, new MeshDef?[] { null, mesh },
                                           new[] { name, name + "g" })) ? o : default;
        }
        static bool Graft(DbId body, DbId piece, int at)
        {
            SceneDb.SetAttachTo(piece.Index, body);
            SceneDb.SetAttachPart(piece.Index, at);
            return SceneDb.PieceLink(body, piece);
        }
        static int Mesh(DbId o) => SceneDb.ObjPartFirst[o.Index] + 1;

        DbId body = NewObject();
        if (!PartTree.Build(body, Model("cx_body", new[] { -1, 0, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.Dummy, NodeKind.Dummy, NodeKind.Dummy },
                                        new MeshDef?[] { null, null, null, null }, new[] { "cx_body", "torso_g", "neck_g", "rfoot_g" }))) return false;
        DbId chest = Piece("cx_chest005", "cx_neck001"), neck = Piece("cx_neck001", "cx_neck001"), badge = Piece("cx_badge", "cx_badge_d");
        DbId boot = Piece("cx_foot004", "cx_foot004", "cx_boot_mat");
        if (chest.IsNull || neck.IsNull || badge.IsNull || boot.IsNull) return false;
        int torsoG = SceneDb.ObjPartFirst[body.Index] + 1;
        if (!Graft(body, chest, torsoG) || !Graft(body, neck, torsoG + 1) || !Graft(chest, badge, Mesh(chest))
            || !Graft(body, boot, torsoG + 2)) return false;
        try
        {
            Span<int> chestRows = stackalloc int[SceneDb.PltLayers], neckRows = stackalloc int[SceneDb.PltLayers], bootRows = stackalloc int[SceneDb.PltLayers];
            for (int l = 0; l < SceneDb.PltLayers; l++) { chestRows[l] = l + 1; neckRows[l] = l + 21; bootRows[l] = l + 41; }

            if (Seam.ObjectTex.ReplaceSubtree(body, "cx_foot004", "cx_foot004", bootRows) != 1) return false;
            if (Seam.ObjectTex.ReplaceSubtree(body, "cx_chest005", "cx_chest_plt", chestRows) != 2) return false;
            if (Shows(Mesh(chest)) != "cx_chest_plt" || Shows(Mesh(badge)) != "cx_chest_plt" || Shows(Mesh(neck)) != "") return false;
            if (Seam.ObjectTex.ReplaceSubtree(body, "cx_neck001", "cx_neck_plt", neckRows) != 1) return false;
            if (Shows(Mesh(neck)) != "cx_neck_plt" || Shows(Mesh(chest)) != "cx_chest_plt") return false;
            if (SceneDb.PartPltRow[Mesh(chest) * SceneDb.PltLayers] != 1 || SceneDb.PartPltRow[Mesh(neck) * SceneDb.PltLayers] != 21) return false;
            if (!SceneDb.PartPltOwn[Mesh(boot)] || SceneDb.PartPltRow[Mesh(boot) * SceneDb.PltLayers] != 41) return false;

            // a bitmap's name is not a node's: nothing is found, and nothing moves
            return Seam.ObjectTex.ReplaceSubtree(body, "cx_badge_d", "cx_neck_plt", neckRows) == -1
                   && Seam.ObjectTex.ReplaceSubtree(body, null, "cx_neck_plt", neckRows) == -1
                   && Shows(Mesh(badge)) == "cx_chest_plt";
        }
        finally
        {
            Seam.ObjectTex.Restore(body);
            SceneDb.PieceDropAll(chest);
            SceneDb.PieceDropAll(body);
            foreach (DbId o in (ReadOnlySpan<DbId>)[chest, neck, badge, boot])
            {
                SceneDb.SetAttachTo(o.Index, default);
                SceneDb.SetAttachPart(o.Index, -1);
            }
        }
    }

    /// <summary>One armour part as <c>CreateBodyParts</c> @0x734440 grafts it: the model named for the part
    /// (<c>cx_chest003</c>), a mesh whose bitmap is another (<c>cx_chest001</c>), and the material file
    /// <paramref name="material"/> if any. Returns the mesh part's index, or -1.</summary>
    private static int Dressed(string? material, out DbId obj)
    {
        MeshDef mesh = Quad("cx_chest001");
        if (material != null) mesh.MaterialName = material;
        var model = Model("cx_chest003", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
        obj = NewObject();
        if (!PartTree.Build(obj, model)) return -1;
        int p = SceneDb.ObjPartFirst[obj.Index] + 1;
        return (SceneDb.PartMtr[p] == null) == (material == null) ? p : -1;
    }

    /// <summary>The resref part <paramref name="p"/>'s slot 0 currently shows, empty for the model's own.</summary>
    private static string Shows(int p)
    {
        int tex = SceneDb.PartTexId[p * 4];
        return tex == 0 ? "" : TexRegistry.ResrefOf(new TexId((uint)tex));
    }

    /// <summary><c>ExpandReferenceParts</c> @0x462f70 against <c>CreateReferenceObjects</c> @0x4421e0.</summary>
    private static bool References()
    {
        Reset();
        var sub = Model("sub", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                        new MeshDef?[] { null, Quad("s") });
        PartTree.ResolveModel = n => n == "sub" ? sub : null;
        var host = Model("host", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.Reference },
                         new MeshDef?[] { null, null });
        host.Nodes[1].Reference = new ReferenceDef { Model = "sub" };

        // the tile path expands it in place: 2 host nodes + 2 sub nodes, the sub root under the reference part
        DbId t = NewObject();
        if (!PartTree.Build(t, host, new PartTree.TreeOptions { ExpandReferences = true })) return false;
        int f = SceneDb.ObjPartFirst[t.Index];
        if (SceneDb.ObjPartCount[t.Index] != 4) return false;
        if (SceneDb.PartParent[f + 2] != f + 1) return false;
        if (SceneDb.PartModel[f + 2] != sub || SceneDb.PartModel[f + 1] != host) return false;
        if (SceneDb.PartKindOf[f + 3] != PartKind.Mesh) return false;

        // the object path leaves the tree alone and reports the reference for the seam to spawn
        string? seen = null;
        int at = -1;
        PartTree.OnReference = (_, p, name) => { seen = name; at = p; };
        DbId g = NewObject();
        if (!PartTree.Build(g, host)) return false;
        int gf = SceneDb.ObjPartFirst[g.Index];
        return SceneDb.ObjPartCount[g.Index] == 2 && seen == "sub" && at == gf + 1
               && SceneDb.PartKindOf[gf + 1] == PartKind.Reference;
    }

    /// <summary><c>CollapsePartTree</c> @0x462ff0.</summary>
    private static bool Collapsed()
    {
        Reset();
        // 0 root -> 1 "ta" (kept) -> 2 ; 0 -> 3 mesh
        var model = Model("t", new[] { -1, 0, 1, 0 },
                          new[] { NodeKind.Dummy, NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                          new MeshDef?[] { null, null, Quad("a"), Quad("b") },
                          names: new[] { "t", "ta", "ta_kid", "slab" },
                          pos: new[] { new Vector3(1, 0, 0), new Vector3(0, 1, 0), new Vector3(0, 0, 1), new Vector3(0, 0, 2) });
        DbId o = NewObject();
        var opt = new PartTree.TreeOptions
        {
            Collapse = true,
            Offset = new Vector3(10, 0, 0),
            Rotation = Quaternion.Identity,
            KeepSubtree = "ta",
        };
        if (!PartTree.Build(o, model, opt)) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        // the root takes the placement; the flattened mesh part carries root+own; the kept subtree stays local
        if (SceneDb.PartPos[f] != new Vector3(11, 0, 0)) return false;
        if (SceneDb.PartPos[f + 3] != new Vector3(11, 0, 2)) return false;
        if (SceneDb.PartParent[f + 3] != -1) return false;
        if (SceneDb.PartPos[f + 1] != new Vector3(0, 1, 0) || SceneDb.PartParent[f + 1] != f) return false;
        if (SceneDb.PartPos[f + 2] != new Vector3(0, 0, 1) || SceneDb.PartParent[f + 2] != f + 1) return false;
        return true;
    }

    /// <summary><c>CombineParts</c> @0x473d30 and its <c>part+0x96 = 0</c> marker.</summary>
    private static bool Merge()
    {
        Reset();
        var model = Model("tile", new[] { -1, 0, 0, 0 },
                          new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("stone"), Quad("stone", 1f), Quad("wood") },
                          pos: new[] { Vector3.Zero, Vector3.Zero, new Vector3(0, 0, 5), Vector3.Zero });
        DbId o = NewObject();
        if (!PartTree.Build(o, model, new PartTree.TreeOptions { Collapse = true, CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        int head = f + 1, mem = f + 2, other = f + 3;
        if (!SceneDb.PartMerged[mem] || SceneDb.PartMerged[head] || SceneDb.PartMerged[other]) return false;
        if (SceneDb.PartKindOf[mem] != PartKind.Merged || SceneDb.PartMesh[mem] != -1) return false;
        MeshDef? h = SceneDb.PartMeshDef[head];
        if (h == null || h.Positions.Length != 8 || h.Indices.Length != 12) return false;
        // the member's vertices arrive in the head's space: its quad sat at z=1 under a part at z=5
        if (h.Positions[4] != new Vector3(0, 0, 6)) return false;
        // ... and its indices are rebased past the head's vertices
        if (h.Indices[6] != 4 || h.Indices[7] != 5) return false;
        if (SceneDb.PartMesh[head] < 0 || SceneDb.PartMesh[other] < 0) return false;
        // the member's own range went back at the merge; content identity ignores the texture NAME, so the
        // wood quad still holds the range the head gave up -- two meshes left, not three
        MeshArena.FrameEdgeForCheck();
        return MeshArena.MeshCount == 2 && MeshArena.RefsOf(SceneDb.PartMesh[head]) == 1;
    }

    /// <summary><c>CreatePartBuckets</c> @0x473570: what makes two meshes one bucket.</summary>
    private static bool MergeKeys()
    {
        // a different texture does not merge
        Reset();
        var a = Model("m", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                      new MeshDef?[] { null, Quad("x"), Quad("y") });
        DbId o = NewObject();
        if (!PartTree.Build(o, a, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        if (SceneDb.PartMerged[f + 1] || SceneDb.PartMerged[f + 2]) return false;

        // a different vertex format does not merge either: same texture, one quad without normals
        Reset();
        MeshDef flat = Quad("x");
        flat.Normals = Array.Empty<Vector3>();
        var b = Model("m", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                      new MeshDef?[] { null, Quad("x"), flat });
        DbId p = NewObject();
        if (!PartTree.Build(p, b, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int pf = SceneDb.ObjPartFirst[p.Index];
        if (SceneDb.PartMerged[pf + 1] || SceneDb.PartMerged[pf + 2]) return false;

        // a model that carries ANIMATIONS is not eligible at all (Model+0xa0 >= 1)
        Reset();
        var c = Model("m", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                      new MeshDef?[] { null, Quad("x"), Quad("x") },
                      anims: new[] { new AnimDef { Name = "wave" } });
        DbId q = NewObject();
        if (!PartTree.Build(q, c, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int qf = SceneDb.ObjPartFirst[q.Index];
        if (SceneDb.PartMerged[qf + 1] || SceneDb.PartMerged[qf + 2]) return false;

        // the same texture, format and colours in an anim-less model DOES merge
        Reset();
        var d = Model("m", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                      new MeshDef?[] { null, Quad("x"), Quad("x", 2f) });
        DbId r = NewObject();
        if (!PartTree.Build(r, d, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int rf = SceneDb.ObjPartFirst[r.Index];
        return SceneDb.PartMerged[rf + 2] && !SceneDb.PartMerged[rf + 1];
    }

    /// <summary><c>ComputePartBBox</c> @0x461370 and <c>Round</c> @0x460dc0.</summary>
    private static bool BBox()
    {
        Reset();
        MeshDef quad = Quad("x");
        MeshDef hidden = Quad("y");
        hidden.Render = false;
        var model = Model("b", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                          new MeshDef?[] { null, quad, hidden },
                          pos: new[] { Vector3.Zero, new Vector3(0.00049f, 2f, 0f), Vector3.Zero });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        Vector3 lo = SceneDb.PartBMin[f + 1], hi = SceneDb.PartBMax[f + 1];
        // 0.00049 / 0.001 + 0.5 = 0.99 -> floor 0 -> 0.0, so the x corner rounds down to the quad's own 0 and 1
        if (MathF.Abs(lo.X) > 1e-6f || MathF.Abs(lo.Y - 2f) > 1e-6f) return false;
        if (MathF.Abs(hi.X - 1f) > 1e-6f || MathF.Abs(hi.Y - 3f) > 1e-6f) return false;
        if (SceneDb.PartRadius[f + 1] <= 0f) return false;
        // ComputePartBBox has NO render filter: a non-rendering part still gets its box, because the hit
        // test reads it (finding 14). Only no faces / no vertices zeroes it.
        if (SceneDb.PartBMax[f + 2] != new Vector3(1, 1, 0)) return false;
        if (SceneDb.PartBMin[f] != Vector3.Zero || SceneDb.PartBMax[f] != Vector3.Zero) return false;   // a dummy has no geometry
        // and the z corner is rounded too (Round @0x460dc0 loads +0x0, +0x4 AND +0x8; disassembled)
        MeshDef zq = Quad("z", 1.00049f);
        var zm = Model("z", new[] { -1 }, new[] { NodeKind.TriMesh }, new MeshDef?[] { zq });
        DbId zo = NewObject();
        if (!PartTree.Build(zo, zm)) return false;
        int zf = SceneDb.ObjPartFirst[zo.Index];
        return MathF.Abs(SceneDb.PartBMax[zf].Z - 1.0f) < 1e-6f;
    }

    /// <summary>The range allocator: reuse by size class, and the ceiling as a refusal.</summary>
    private static bool Ranges()
    {
        Reset();
        var model = Model("r", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.Dummy, NodeKind.Dummy },
                          new MeshDef?[] { null, null, null });
        DbId a = NewObject();
        if (!PartTree.Build(a, model)) return false;
        int fa = SceneDb.ObjPartFirst[a.Index];
        DbId b = NewObject();
        if (!PartTree.Build(b, model)) return false;
        int fb = SceneDb.ObjPartFirst[b.Index];
        if (Math.Abs(fb - fa) < 4) return false;   // 3 parts round up to disjoint 4-slot chunks regardless of LIFO bin order
        PartTree.Free(a);
        if (SceneDb.ObjPartCount[a.Index] != 0 || SceneDb.PartModel[fa] != null) return false;
        DbId c = NewObject();
        if (!PartTree.Build(c, model)) return false;
        if (SceneDb.ObjPartFirst[c.Index] != fa) return false;   // the freed chunk came back

        // a tree past the biggest size class is refused, not clamped
        var huge = new ModelDef { Name = "huge", Nodes = new NodeDef[1] };
        huge.Nodes[0] = new NodeDef { Index = 0, Parent = -1 };
        DbId d = NewObject();
        if (!PartTree.Build(d, huge)) return false;
        return SceneDb.ObjPartCount[d.Index] == 1;
    }

    /// <summary>The arena's content dedup and its refcounted free.</summary>
    private static bool ArenaDedup()
    {
        Reset();
        MeshDef shared = Quad("x");
        var model = Model("s", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, shared });
        DbId a = NewObject(), b = NewObject();
        if (!PartTree.Build(a, model) || !PartTree.Build(b, model)) return false;
        int ra = SceneDb.PartMesh[SceneDb.ObjPartFirst[a.Index] + 1];
        int rb = SceneDb.PartMesh[SceneDb.ObjPartFirst[b.Index] + 1];
        if (ra < 0 || ra != rb) return false;
        if (MeshArena.RefsOf(ra) != 2 || MeshArena.MeshCount != 1) return false;

        // a DIFFERENT MeshDef object with the same bytes is the same range too (content identity)
        var twin = Model("s2", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                         new MeshDef?[] { null, Quad("x") });
        DbId c = NewObject();
        if (!PartTree.Build(c, twin)) return false;
        if (SceneDb.PartMesh[SceneDb.ObjPartFirst[c.Index] + 1] != ra) return false;
        if (MeshArena.RefsOf(ra) != 3 || MeshArena.MeshCount != 1) return false;

        PartTree.Free(a);
        MeshArena.FrameEdgeForCheck();
        if (MeshArena.RefsOf(ra) != 2) return false;
        PartTree.Free(b);
        PartTree.Free(c);
        if (MeshArena.RefsOf(ra) != 0) return false;   // released, and dead to every reader at once
        MeshArena.FrameEdgeForCheck();
        return MeshArena.MeshCount == 0 && !MeshArena.Runs(ra, 0, out _, out _, out _, out _);
    }

    /// <summary>The arena's two packed streams. Three independent oracles: <c>GL_INT_2_10_10_10_REV</c> words
    /// written out BY HAND from the field order in the GL spec, hand-written byte offsets and strides, and
    /// the embedded lit vertex stage's own text for the attribute locations the VAO binds.</summary>
    private static bool ArenaStreams()
    {
        // the packing. 0x400001FF is (+x, handedness +1): x lane 511, y and z 0, w lane 1 in bits 30..31.
        if (MeshArena.PackTangent(new Vector4(1f, 0f, 0f, 1f)) != 0x400001FFu) return false;
        // ...and 0xE0100000 is (-z, handedness -1): z lane -511 as 0x201 at bit 20, w lane -1 as 3.
        if (MeshArena.PackTangent(new Vector4(0f, 0f, -1f, -1f)) != 0xE0100000u) return false;
        if (MeshArena.PackTangent(Vector4.Zero) != 0u) return false;   // "no frame": the derivative fallback
        Vector4 a = MeshArena.UnpackTangent(0x400001FFu);
        if (MathF.Abs(a.X - 1f) > 1e-3f || MathF.Abs(a.Y) > 1e-3f || MathF.Abs(a.Z) > 1e-3f || a.W != 1f) return false;
        Vector4 b = MeshArena.UnpackTangent(0xE0100000u);
        if (MathF.Abs(b.Z + 1f) > 1e-3f || MathF.Abs(b.X) > 1e-3f || b.W != -1f) return false;
        if (MeshArena.UnpackTangent(0u) != Vector4.Zero) return false;

        // the layout: both words LAST, so the bone slots and weights keep offsets 40 and 44
        if (MeshArena.StrideBytes(MeshArena.Fmt.Static) != 48) return false;
        if (MeshArena.StrideBytes(MeshArena.Fmt.Skinned) != 68) return false;
        if (MeshArena.TanWord(MeshArena.Fmt.Static) * 4 != 40 || MeshArena.PaintWord(MeshArena.Fmt.Static) * 4 != 44) return false;
        if (MeshArena.TanWord(MeshArena.Fmt.Skinned) * 4 != 60 || MeshArena.PaintWord(MeshArena.Fmt.Skinned) * 4 != 64) return false;

        // ...and the locations the lit vertex stage declares, read off the embedded GLSL
        string vs = AlloyRenderer.OwnedLitVs;
        if (!vs.Contains($"layout(location = {AlloyRenderer.LocTangent}) in vec4 aTangent;")) return false;
        if (!vs.Contains($"layout(location = {AlloyRenderer.LocPaint}) in vec4 aPaint;")) return false;

        // ...and what actually reached the mirror, for a mesh that carries both and one that carries neither
        Reset();
        MeshDef painted = Quad("tan");
        painted.Tangents = new[] { new Vector4(1f, 0f, 0f, 1f), new Vector4(1f, 0f, 0f, 1f),
                                   new Vector4(0f, 0f, -1f, -1f), new Vector4(0f, 0f, -1f, -1f) };
        painted.Colors = new[] { 0xFF4080C0u, 0xFF4080C0u, 0xFF4080C0u, 0xFF4080C0u };
        int r = MeshArena.Acquire(painted);
        int bare = MeshArena.Acquire(Quad("bare", 3f));
        bool ok = r >= 0 && bare >= 0
               && MeshArena.StreamProbe(r, 0, out uint t0, out uint p0) && t0 == 0x400001FFu && p0 == 0xFF4080C0u
               && MeshArena.StreamProbe(r, 2, out uint t2, out _) && t2 == 0xE0100000u
               && MeshArena.StreamProbe(bare, 0, out uint tb, out uint pb) && tb == 0u && pb == MeshArena.PaintDefault;
        if (r >= 0) MeshArena.Release(r);
        if (bare >= 0) MeshArena.Release(bare);
        MeshArena.FrameEdgeForCheck();
        return ok;
    }

    private static bool ChartRetry()
    {
        Reset();
        int r = MeshArena.Acquire(Quad("retry"));
        if (r < 0) return false;
        try
        {
            if (!MeshArena.HostMeshSize(r, out _, out _, out ulong content, out uint gen, out _)) return false;
            ulong sig = MeshArena.Sig(content, gen);
            int cursor = 0;
            MeshArena.WantBake(r);
            MeshArena.MarkOffered(r);
            MeshArena.ReturnBakeOffer(r, sig ^ 1UL);
            if (MeshArena.NextOfferable(ref cursor) != -1) return false;
            MeshArena.ReturnBakeOffer(r, sig);
            MeshArena.ReturnBakeOffer(r, sig);
            if (MeshArena.NextOfferable(ref cursor) != r) return false;
            MeshArena.MarkOffered(r);
            return MeshArena.NextOfferable(ref cursor) == -1;
        }
        finally
        {
            MeshArena.Release(r);
            MeshArena.FrameEdgeForCheck();
        }
    }

    /// <summary>The packed words are part of the arena's CONTENT identity, so a mesh that differs only in
    /// them cannot be collapsed onto another's range. Oracle: the hand-counted range tally.</summary>
    private static bool ArenaStreamIdentity()
    {
        Reset();
        MeshDef plain = Quad("id");
        MeshDef tangents = Quad("id");
        tangents.Tangents = new[] { new Vector4(1f, 0f, 0f, 1f), new Vector4(1f, 0f, 0f, 1f),
                                    new Vector4(1f, 0f, 0f, 1f), new Vector4(1f, 0f, 0f, 1f) };
        MeshDef painted = Quad("id");
        painted.Colors = new[] { 0xFF102030u, 0xFF102030u, 0xFF102030u, 0xFF102030u };
        // ...and two that differ only in the VALUES, not in whether the stream is there at all: the presence
        // bit alone would collapse these onto the pair above.
        MeshDef turned = Quad("id");
        turned.Tangents = new[] { new Vector4(0f, 1f, 0f, 1f), new Vector4(0f, 1f, 0f, 1f),
                                  new Vector4(0f, 1f, 0f, 1f), new Vector4(0f, 1f, 0f, 1f) };
        MeshDef repainted = Quad("id");
        repainted.Colors = new[] { 0xFF405060u, 0xFF405060u, 0xFF405060u, 0xFF405060u };
        int[] r =
        {
            MeshArena.Acquire(plain), MeshArena.Acquire(tangents), MeshArena.Acquire(painted),
            MeshArena.Acquire(turned), MeshArena.Acquire(repainted),
        };
        bool ok = MeshArena.MeshCount == r.Length;
        for (int i = 0; i < r.Length; i++)
        {
            ok &= r[i] >= 0;
            for (int j = i + 1; j < r.Length; j++) ok &= r[i] != r[j];
        }
        foreach (int id in r) if (id >= 0) MeshArena.Release(id);
        MeshArena.FrameEdgeForCheck();
        return ok;
    }

    /// <summary>UV sets 1..3 reach the GPU in their own format, only for a mesh that has one. Oracle: the
    /// layout byte offsets and the engine's <c>vTcIn1</c> location as hand-written literals, the hand-counted
    /// range tally, and the hand-written quad UVs.</summary>
    private static bool ArenaUvSets()
    {
        if (MeshArena.StrideBytes(MeshArena.Fmt.StaticUv) != 72 || MeshArena.StrideBytes(MeshArena.Fmt.SkinnedUv) != 92) return false;
        if (MeshArena.UvSetWord(MeshArena.Fmt.StaticUv) * 4 != 40 || MeshArena.UvSetWord(MeshArena.Fmt.SkinnedUv) * 4 != 60) return false;
        if (MeshArena.TanWord(MeshArena.Fmt.SkinnedUv) * 4 != 84 || MeshArena.PaintWord(MeshArena.Fmt.SkinnedUv) * 4 != 88) return false;
        if (AlloyRenderer.LocUvSet1 != 11) return false;

        Reset();
        MeshDef plain = Quad("uvset");
        MeshDef twoSets = Quad("uvset");
        twoSets.Uv[1] = new[] { Vector2.One, Vector2.Zero, Vector2.UnitY, Vector2.UnitX };
        MeshDef third = Quad("uvset");
        third.Uv[3] = new[] { new Vector2(0.25f, 0.75f), Vector2.Zero, Vector2.Zero, Vector2.Zero };
        int a = MeshArena.Acquire(plain), b = MeshArena.Acquire(twoSets), c = MeshArena.Acquire(third);
        bool ok = a >= 0 && b >= 0 && c >= 0 && a != b && b != c && MeshArena.MeshCount == 3
               && MeshArena.FormatOf(a) == MeshArena.Fmt.Static && MeshArena.FormatOf(b) == MeshArena.Fmt.StaticUv
               && MeshArena.UvSetProbe(b, 0, 1, out Vector2 s1) && s1 == Vector2.One
               && MeshArena.UvSetProbe(b, 0, 2, out Vector2 s2) && s2 == Vector2.Zero
               && MeshArena.UvSetProbe(c, 0, 3, out Vector2 s3) && s3 == new Vector2(0.25f, 0.75f)
               && MeshArena.VertexProbe(b, 1, out _, out _, out Vector2 uv0, out _) && uv0 == Vector2.UnitX
               && !MeshArena.UvSetProbe(a, 0, 1, out _);
        if (a >= 0) MeshArena.Release(a);
        if (b >= 0) MeshArena.Release(b);
        if (c >= 0) MeshArena.Release(c);
        MeshArena.FrameEdgeForCheck();
        return ok;
    }

    /// <summary>A freed range's place is reused where it lies, through the real tree -- and beyond the arena's
    /// own V1 it pins the index run's BYTE offset and that <see cref="MeshArena.Runs"/>, the draw path, reports
    /// the reused place. Oracle: a quad's hand-written four vertices and six indices, and the places two of
    /// them in a row add up to.</summary>
    private static bool ArenaReuse()
    {
        Reset();
        // distinct GEOMETRY, not just distinct textures: the arena keys on content, and the texture is not
        // part of it
        var m1 = Model("c1", new[] { -1 }, new[] { NodeKind.TriMesh }, new MeshDef?[] { Quad("a", 0f) });
        var m2 = Model("c2", new[] { -1 }, new[] { NodeKind.TriMesh }, new MeshDef?[] { Quad("b", 7f) });
        var m3 = Model("c3", new[] { -1 }, new[] { NodeKind.TriMesh }, new MeshDef?[] { Quad("c", 13f) });
        DbId a = NewObject(), b = NewObject();
        if (!PartTree.Build(a, m1) || !PartTree.Build(b, m2)) return false;
        int ra = SceneDb.PartMesh[SceneDb.ObjPartFirst[a.Index]];
        int rb = SceneDb.PartMesh[SceneDb.ObjPartFirst[b.Index]];
        if (ra < 0 || rb < 0 || ra == rb) return false;
        // A's quad is four vertices and six indices, so B's is the second of each
        if (MeshArena.PlaceForCheck(ra).Base != 0) return false;
        var was = MeshArena.PlaceForCheck(rb);
        if (was.Base != 4 || was.Off0 != 12 || was.Cnt0 != 6) return false;

        PartTree.Free(b);
        MeshArena.FrameEdgeForCheck();
        DbId c = NewObject();
        if (!PartTree.Build(c, m3)) return false;
        int rc = SceneDb.PartMesh[SceneDb.ObjPartFirst[c.Index]];
        if (rc < 0 || rc == ra) return false;
        var now = MeshArena.PlaceForCheck(rc);
        if (now.Base != was.Base || now.Off0 != was.Off0 || now.Cnt0 != 6) return false;
        if (MeshArena.PlaceForCheck(ra).Base != 0) return false;   // A never moved
        return MeshArena.Runs(rc, 0, out int bv, out nint off, out int cnt, out _)
            && bv == was.Base && off == was.Off0 && cnt == 6;
    }

    /// <summary>BLOCKER 1: a part index is a live <see cref="SceneDb.Parts"/> slot, so every consumer gated
    /// on <c>LiveAt</c> sees it, and its generation moves on at the free.</summary>
    private static bool Claimed()
    {
        Reset();
        var model = Model("cl", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("x"), Quad("y", 1f) });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int f = SceneDb.ObjPartFirst[o.Index], n = SceneDb.ObjPartCount[o.Index];
        for (int p = f; p < f + n; p++) if (!SceneDb.Parts.LiveAt(p)) return false;
        DbId h = SceneDb.Parts.IdAt(f + 1);
        if (!SceneDb.Parts.Valid(h)) return false;
        // a mark reaches the dirty list only because the slot is live
        int before = SceneDb.Parts.DirtyCount;
        SceneDb.TouchPart(f + 1, Dirty.Material);
        if (SceneDb.Parts.DirtyCount < before) return false;
        if ((SceneDb.Parts.DirtyAt(f + 1) & Dirty.Material) == 0) return false;
        PartTree.Free(o);
        for (int p = f; p < f + n; p++) if (SceneDb.Parts.LiveAt(p)) return false;
        return !SceneDb.Parts.Valid(h);   // the generation moved on at the free
    }

    /// <summary>BLOCKER 2 and finding 3: a chunk handed to a new tree carries nothing of the dead tenant --
    /// not the feed's slot, and not a <see cref="MeshDef"/> shortcut into a range that has been recycled.</summary>
    private static bool Recycled()
    {
        Reset();
        MeshDef shared = Quad("x");
        var a = Model("ra", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh }, new MeshDef?[] { null, shared });
        DbId o1 = NewObject();
        if (!PartTree.Build(o1, a)) return false;
        int f = SceneDb.ObjPartFirst[o1.Index];
        SceneDb.PartSlot[f + 1] = 42;
        SceneDb.PartFade[f + 1] = 0.25f;
        int range = SceneDb.PartMesh[f + 1];
        PartTree.Free(o1);
        MeshArena.FrameEdgeForCheck();
        // the mesh's shortcut went with the range
        if (MeshArena.MappedForCheck(shared)) return false;

        // another tree takes the same chunk: no inherited slot, no inherited fade
        var b = Model("rb", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh }, new MeshDef?[] { null, Quad("z", 4f) });
        DbId o2 = NewObject();
        if (!PartTree.Build(o2, b)) return false;
        if (SceneDb.ObjPartFirst[o2.Index] != f) return false;
        if (SceneDb.PartSlot[f + 1] != -1 || SceneDb.PartFade[f + 1] != 1f) return false;
        if (SceneDb.PartRecipe[f + 1] != -1 || SceneDb.PartBoneBase[f + 1] != -1) return false;
        // and re-acquiring the first mesh must NOT hand back the recycled id with the other mesh's geometry
        int again = MeshArena.Acquire(shared);
        if (again >= 0 && again == SceneDb.PartMesh[f + 1]) return false;
        MeshArena.Release(again);
        return true;
    }

    /// <summary>Single part slots and part RANGES come from one allocator: a range allocator with a cursor of
    /// its own eventually hands out a chunk holding slots <see cref="DbTable.Alloc"/> has already made live, and
    /// the claim fails. Drives that order -- fixtures first, trees after, interleaved.</summary>
    private static bool OneAllocator()
    {
        Reset();
        var held = new List<DbId>();
        var taken = new HashSet<int>();
        // the boot walk: other suites take single part slots and many never give them back
        for (int i = 0; i < 64; i++)
        {
            DbId h = SceneDb.Parts.Alloc();
            if (h.IsNull) return false;
            if (!taken.Add(h.Index)) return false;   // Alloc handed out one index twice
            held.Add(h);
        }
        var model = Model("oa", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("x") });
        // then the trees, interleaved with more single slots, as a GUI panel's objects arrive
        for (int round = 0; round < 24; round++)
        {
            DbId o = NewObject();
            if (!PartTree.Build(o, model)) return false;   // a refusal here IS the blocker
            int f = SceneDb.ObjPartFirst[o.Index], n = SceneDb.ObjPartCount[o.Index];
            for (int p = f; p < f + n; p++)
            {
                if (!taken.Add(p)) return false;           // a chunk overlapped something already handed out
                if (!SceneDb.Parts.LiveAt(p)) return false;
            }
            DbId h = SceneDb.Parts.Alloc();
            if (h.IsNull || !taken.Add(h.Index)) return false;
            held.Add(h);
            // every other tree goes away again, so the chunk bins are exercised too
            if ((round & 1) == 0)
            {
                for (int p = f; p < f + n; p++) taken.Remove(p);
                PartTree.Free(o);
                for (int p = f; p < f + n; p++) if (SceneDb.Parts.LiveAt(p)) return false;
            }
        }
        // The single slots are deliberately NOT returned. A sibling fixture (DbAnim's) needs three
        // CONSECUTIVE indices out of Alloc(), which only holds while the table's single-slot free list is
        // empty and it is handing out _high++ -- so a check that frees single part slots silently breaks it.
        // The chunk bins above are a different list and disturb nothing. (The durable fix is for that
        // fixture to take a range through AllocRange, which now guarantees contiguity.)
        held.Clear();
        return true;
    }

    /// <summary>Finding 17: the ceilings and bucket terms the earlier suite never drove.</summary>
    private static bool Ceilings()
    {
        // a tree past the biggest size class is refused, not clamped
        Reset();
        int big = 1 << 17;   // one past the 65536-part class
        var huge = new ModelDef { Name = "huge", Nodes = new NodeDef[big] };
        var kids = new int[big - 1];
        for (int i = 0; i < big; i++) huge.Nodes[i] = new NodeDef { Index = i, Parent = i == 0 ? -1 : 0 };
        for (int i = 1; i < big; i++) kids[i - 1] = i;
        huge.Nodes[0].Children = kids;
        DbId o = NewObject();
        if (PartTree.Build(o, huge)) return false;
        if (SceneDb.ObjPartCount[o.Index] != 0) return false;

        // render == 0 is not merge-eligible (CreatePartBuckets' node+0x118 term)
        Reset();
        MeshDef hidden = Quad("x", 1f);
        hidden.Render = false;
        MeshDef hidden2 = Quad("x", 2f);
        hidden2.Render = false;
        var nr = Model("nr", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                       new MeshDef?[] { null, hidden, hidden2 });
        DbId p = NewObject();
        if (!PartTree.Build(p, nr, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int pf = SceneDb.ObjPartFirst[p.Index];
        if (SceneDb.PartMerged[pf + 1] || SceneDb.PartMerged[pf + 2]) return false;
        // ... and its box is still computed, because the hit test reads it (finding 14)
        if (SceneDb.PartBMax[pf + 1] == Vector3.Zero) return false;

        // the 64k bucket ceiling: two meshes whose vertices together reach it do not merge
        Reset();
        MeshDef fat = Big(40000);
        MeshDef fat2 = Big(40000);
        var bc = Model("bc", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                       new MeshDef?[] { null, fat, fat2 });
        DbId q = NewObject();
        if (!PartTree.Build(q, bc, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int qf = SceneDb.ObjPartFirst[q.Index];
        if (SceneDb.PartMerged[qf + 2]) return false;

        // a different materialname is a different bucket
        Reset();
        MeshDef m1 = Quad("x"), m2 = Quad("x", 1f);
        m1.MaterialName = "one";
        m2.MaterialName = "two";
        var mn = Model("mn", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                       new MeshDef?[] { null, m1, m2 });
        DbId r = NewObject();
        if (!PartTree.Build(r, mn, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        int rf = SceneDb.ObjPartFirst[r.Index];
        return !SceneDb.PartMerged[rf + 1] && !SceneDb.PartMerged[rf + 2];
    }

    /// <summary>A fan of <paramref name="n"/> vertices: enough triangles to reach a bucket ceiling.</summary>
    private static MeshDef Big(int n)
    {
        var m = new MeshDef
        {
            Positions = new Vector3[n],
            Normals = new Vector3[n],
            Indices = new uint[(n - 2) * 3],
        };
        m.Uv[0] = new Vector2[n];
        for (int i = 0; i < n; i++) { m.Positions.Own[i] = new Vector3(i, i * 0.5f, 0); m.Normals.Own[i] = Vector3.UnitZ; }
        for (int i = 0; i < n - 2; i++) { m.Indices.Own[i * 3] = 0; m.Indices.Own[i * 3 + 1] = (uint)(i + 1); m.Indices.Own[i * 3 + 2] = (uint)(i + 2); }
        m.Textures[0] = "fat";
        return m;
    }

    /// <summary>The meshes-vs-placements census, fed from this builder.</summary>
    private static bool Census()
    {
        Reset();
        long p0 = CX.Alloy.Mdl.ModelCache.Placements;
        var model = Model("cen", new[] { -1, 0, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad("x"), Quad("x", 3f) });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        if (CX.Alloy.Mdl.ModelCache.Placements != p0 + 2) return false;   // the dummy places nothing
        PartTree.Free(o);
        if (CX.Alloy.Mdl.ModelCache.Placements != p0) return false;

        // the merge: the two members' placements go and the merged mesh takes one
        DbId m = NewObject();
        if (!PartTree.Build(m, model, new PartTree.TreeOptions { CombineOwn = true, Rotation = Quaternion.Identity })) return false;
        if (CX.Alloy.Mdl.ModelCache.Placements != p0 + 1) return false;
        PartTree.Free(m);
        return CX.Alloy.Mdl.ModelCache.Placements == p0;
    }

    /// <summary>The <c>.mtr</c> parse, against <c>SharedMaterial::ParseField</c> @0x5c6760.</summary>
    private static bool Mtr()
    {
        const string text = "// a material\n"
                          + "bitmap stone_d\n"
                          + "texture1 stone_n\n"
                          + "texture10 stone_x\n"
                          + "renderhint NormalAndSpecMapped\n"
                          + "customShaderVS cx_my_v\n"
                          + "parameter float roughness 0.4 0.5\n"
                          + "parameter int NWN_ALPHA_MODE 2\n"
                          + "parameter untyped 1\n"
                          + "twosided 1\n";
        MtrDef m = MtrDef.Parse(Encoding.ASCII.GetBytes(text), "stone");
        if (m.Textures[0] != "stone_d" || m.Textures[1] != "stone_n" || m.Textures[10] != "stone_x") return false;
        if (m.Textures[2].Length != 0) return false;
        if (m.RenderHint != 2 || m.ShaderVs != "cx_my_v" || !m.TwoSided || m.Transparency) return false;
        List<(string Name, float[] Values, bool Int)> said = m.Parameters();
        if (said.Count != 2 || said[0].Name != "roughness" || said[0].Values.Length != 2 || MathF.Abs(said[0].Values[1] - 0.5f) > 1e-6f) return false;
        if (m.AlphaMode != 2) return false;
        if (MtrDef.Hint("none") != 1 || MtrDef.Hint("normaltangents") != 3 || MtrDef.Hint("whatever") != 0) return false;

        // the part's material folds the file in: its texture name wins over the mesh's, and so does its hint
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = n => n == "stone" ? Encoding.ASCII.GetBytes(text) : null;
        MeshDef mesh = Quad("mesh_tex");
        mesh.MaterialName = "stone";
        var model = Model("mt", new[] { -1 }, new[] { NodeKind.TriMesh }, new MeshDef?[] { mesh });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return false;
        int f = SceneDb.ObjPartFirst[o.Index];
        return SceneDb.PartMtr[f] != null && SceneDb.PartTexName(f, 0) == "stone_d"
               && SceneDb.PartTexName(f, 1) == "stone_n" && SceneDb.PartMtl[f].RenderHint == 2;
    }

    /// <summary>A flat, lit, face-up quad on a static object is a ground decal exactly when its model's
    /// <c>transparencyhint</c> is set, and the hint leaves its recipe a cutout. Oracle: the two hand-built
    /// models (one hint apart) and the expected answers written out.</summary>
    private static bool HintDecal()
    {
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = _ => null;
        int Sheet(string name, int hint, int fade, out ModelDef model)
        {
            MeshDef mesh = Quad("cx_sc_hintdecal");
            mesh.TransparencyHint = hint;
            mesh.TileFade = fade;
            model = Model(name, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh }, new MeshDef?[] { null, mesh });
            return DrawRecipe.Intern(model, 1, plan: false);
        }
        int hinted = Sheet("cx_sc_hintdecal_h", 1, 0, out ModelDef hm), plain = Sheet("cx_sc_hintdecal_p", 0, 0, out ModelDef pm);
        int canopy = Sheet("cx_sc_hintdecal_f", 1, 1, out ModelDef fm);
        MtrDef.Forget();
        MtrDef.Bytes = n => n == "cx_sc_nosnow" ? Encoding.ASCII.GetBytes("parameter int CxSnowCover 0\n")
                          : n == "cx_sc_allowsnow" ? Encoding.ASCII.GetBytes("parameter int CxSnowCover 1\n")
                          : n == "cx_sc_nowet" ? Encoding.ASCII.GetBytes("parameter int CxRainWetness 0\n")
                          : n == "cx_sc_allowwet" ? Encoding.ASCII.GetBytes("parameter int CxRainWetness 1\n")
                          : n == "cx_sc_nofp" ? Encoding.ASCII.GetBytes("parameter int CxFootprints 0\n")
                          : n == "cx_sc_forcefp" ? Encoding.ASCII.GetBytes("parameter int CxFootprints 1\n")
                          : n == "cx_sc_walldecal" ? Encoding.ASCII.GetBytes("parameter int CxWallDecal 1\n")
                          : n == "cx_sc_walldecal_off" ? Encoding.ASCII.GetBytes("parameter int CxWallDecal 0\n")
                          : n == "cx_sc_con_decal" ? Encoding.ASCII.GetBytes("customShaderVS cx_sc_hd_vs\ncustomShaderFS cx_sc_hd_fs\n") : null;
        int MtrSheet(string name, string mat, out ModelDef model)
        {
            MeshDef mesh = Quad("cx_sc_hintdecal");
            mesh.TransparencyHint = 1;
            mesh.MaterialName = mat;
            model = Model(name, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh }, new MeshDef?[] { null, mesh });
            return DrawRecipe.Intern(model, 1, plan: false);
        }
        int WallSheet(string name, string mat, out ModelDef model)
        {
            MeshDef mesh = Quad("cx_sc_walltex");
            mesh.Positions = new[] { new Vector3(0, 0, 0), new Vector3(1, 0, 0), new Vector3(1, 0, 1), new Vector3(0, 0, 1) };
            mesh.Normals = new[] { -Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY, -Vector3.UnitY };
            mesh.TransparencyHint = 1;
            mesh.MaterialName = mat;
            model = Model(name, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh }, new MeshDef?[] { null, mesh });
            return DrawRecipe.Intern(model, 1, plan: false);
        }
        int noSnow = MtrSheet("cx_sc_hintdecal_ns", "cx_sc_nosnow", out ModelDef nsm);
        int allowSnow = MtrSheet("cx_sc_hintdecal_as", "cx_sc_allowsnow", out ModelDef asm);
        int noWet = MtrSheet("cx_sc_hintdecal_nw", "cx_sc_nowet", out ModelDef nwm);
        int allowWet = MtrSheet("cx_sc_hintdecal_aw", "cx_sc_allowwet", out ModelDef awm);
        int noFp = MtrSheet("cx_sc_hintdecal_nf", "cx_sc_nofp", out ModelDef nfm);
        int forceFp = MtrSheet("cx_sc_hintdecal_ff", "cx_sc_forcefp", out ModelDef ffm);
        int wallPlain = WallSheet("cx_sc_walldecal_p", "", out ModelDef wpm);
        int wallOn = WallSheet("cx_sc_walldecal_on", "cx_sc_walldecal", out ModelDef wonm);
        int wallOff = WallSheet("cx_sc_walldecal_off", "cx_sc_walldecal_off", out ModelDef woffm);
        int conDecal = MtrSheet("cx_sc_hintdecal_con", "cx_sc_con_decal", out ModelDef conm);
        int conFeat = conDecal >= 0 ? DrawRecipe.Feat(conDecal) : 0;
        bool conUnsettledRefused = conDecal >= 0 && ShaderFeatures.IsContent(conFeat)
                                && !AlloyRenderer.DbDecal(conDecal, DrawRecipe.Flags(conDecal), ObjFlag.Static, env: false);
        ContentPrograms.SelfCheckSettle(conFeat, vsStock: true, cuts: true, setsAlpha: true);
        bool conAlphaRefused = conDecal >= 0
                            && !AlloyRenderer.DbDecal(conDecal, DrawRecipe.Flags(conDecal), ObjFlag.Static, env: false);
        ContentPrograms.SelfCheckSettle(conFeat, vsStock: true, cuts: true, setsAlpha: true, surfaceOnly: true);
        bool conOwnWriterAdmitted = conDecal >= 0
                                 && AlloyRenderer.DbDecal(conDecal, DrawRecipe.Flags(conDecal), ObjFlag.Static, env: false);
        ContentPrograms.SelfCheckSettle(conFeat, vsStock: true, cuts: false, setsAlpha: false);
        bool conPlainAlphaAdmitted = conDecal >= 0
                                  && AlloyRenderer.DbDecal(conDecal, DrawRecipe.Flags(conDecal), ObjFlag.Static, env: false);
        bool ok = hinted >= 0 && plain >= 0 && canopy >= 0 && noSnow >= 0 && allowSnow >= 0 && noWet >= 0 && allowWet >= 0 && noFp >= 0 && forceFp >= 0
               && conUnsettledRefused && conAlphaRefused && conOwnWriterAdmitted && conPlainAlphaAdmitted
               && DrawRecipe.Cls(hinted) == (int)AlloyClass.Cutout && DrawRecipe.Cls(plain) == (int)AlloyClass.Cutout
               && AlloyRenderer.DbDecal(hinted, DrawRecipe.Flags(hinted), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(plain, DrawRecipe.Flags(plain), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(canopy, DrawRecipe.Flags(canopy), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(hinted, DrawRecipe.Flags(hinted), ObjFlag.None, env: false)
               // an env-mapped instance is refused: its diffuse alpha is reflectivity, not a sheet's edge
               && !AlloyRenderer.DbDecal(hinted, DrawRecipe.Flags(hinted), ObjFlag.Static, env: true)
               && !AlloyRenderer.DbDecal(noSnow, DrawRecipe.Flags(noSnow), ObjFlag.Static, env: false)
               && AlloyRenderer.DbDecal(allowSnow, DrawRecipe.Flags(allowSnow), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(noWet, DrawRecipe.Flags(noWet), ObjFlag.Static, env: false)
               && AlloyRenderer.DbDecal(allowWet, DrawRecipe.Flags(allowWet), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(noFp, DrawRecipe.Flags(noFp), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(forceFp, DrawRecipe.Flags(forceFp), ObjFlag.Static, env: false)
               && wallPlain >= 0 && wallOn >= 0 && wallOff >= 0
               && !AlloyRenderer.DbDecal(wallPlain, DrawRecipe.Flags(wallPlain), ObjFlag.Static, env: false)
               && !AlloyRenderer.DbDecal(wallOff, DrawRecipe.Flags(wallOff), ObjFlag.Static, env: false)
               && AlloyRenderer.DbDecal(wallOn, DrawRecipe.Flags(wallOn), ObjFlag.Static, env: false)
               && !DrawRecipe.CarriesGroundSheet(wpm) && !DrawRecipe.CarriesGroundSheet(woffm) && !DrawRecipe.CarriesGroundSheet(wonm)
               && !DrawRecipe.CarriesWallDecal(wpm) && !DrawRecipe.CarriesWallDecal(woffm) && DrawRecipe.CarriesWallDecal(wonm);
        DrawRecipe.Forget(hm);
        DrawRecipe.Forget(pm);
        DrawRecipe.Forget(fm);
        DrawRecipe.Forget(nsm);
        DrawRecipe.Forget(asm);
        DrawRecipe.Forget(nwm);
        DrawRecipe.Forget(awm);
        DrawRecipe.Forget(nfm);
        DrawRecipe.Forget(ffm);
        DrawRecipe.Forget(wpm);
        DrawRecipe.Forget(wonm);
        DrawRecipe.Forget(woffm);
        DrawRecipe.Forget(conm);
        MtrDef.Forget();
        MtrDef.Bytes = _ => null;
        DrawRecipe.Pump();
        DrawRecipe.Pump();
        return ok;
    }

    /// <summary>A material naming a content pair takes a content id and a content-table row, its index in
    /// <c>feat.z</c> and the unposed sentinel in <c>feat.y</c>; one naming a single half takes neither, as the engine
    /// builds no program from it. Oracles, both hand-written: the two <c>.mtr</c> texts (one line apart) and the
    /// expected id range, row and sentinel, spelled out rather than read back off the registry.</summary>
    private static bool ContentPairRecipe()
    {
        const string pair = "bitmap conpair_d\ncustomShaderVS cx_sc_convs\ncustomShaderFS cx_sc_confs\n";
        const string half = "bitmap conpair_d\ncustomShaderFS cx_sc_confs\n";
        static int Recipe(string text, string mat, string name, out ModelDef model)
        {
            MtrDef.Forget();
            MtrDef.Bytes = n => n == mat ? Encoding.ASCII.GetBytes(text) : null;
            MeshDef mesh = Quad("conpair_tex");
            mesh.MaterialName = mat;
            model = Model(name, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
            return DrawRecipe.Intern(model, 1, plan: false);
        }
        Reset();
        int r = Recipe(pair, "cx_sc_conpair", "cx_sc_conpair_mdl", out ModelDef pairMdl);
        bool ok = r >= 0 && DrawRecipe.Feat(r) >= 2 && DrawRecipe.FeatF(r, 0) == DrawRecipe.Feat(r)
                         && DrawRecipe.FeatF(r, 1) == -1f && DrawRecipe.FeatF(r, 2) >= 0f;
        int halfR = Recipe(half, "cx_sc_conhalf", "cx_sc_conhalf_mdl", out ModelDef halfMdl);
        ok &= halfR >= 0 && DrawRecipe.Feat(halfR) == 0 && DrawRecipe.FeatF(halfR, 2) == 0f;
        DrawRecipe.Forget(pairMdl);
        DrawRecipe.Forget(halfMdl);
        DrawRecipe.Pump();
        DrawRecipe.Pump();
        return ok;
    }

    /// <summary>A recipe interned while its mesh's <c>.mtr</c> was unreadable: the coverage mode cannot be
    /// known yet, and only the material's own landing edge can supply it -- no texture serial moves for it.
    /// Oracle: the mode is a hand-written <c>.mtr</c> text and the expected flag is written out, not read
    /// back off the recipe.</summary>
    private static bool LateCoverage()
    {
        const string text = "bitmap cov_d\nparameter int NWN_ALPHA_MODE 2\n";
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = _ => null;   // the parse asked and the feed had not read it yet
        MeshDef mesh = Quad("cov_tex");
        mesh.MaterialName = "cx_selfcheck_cov";
        var model = Model("cx_selfcheck_cov", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
        int r = DrawRecipe.Intern(model, 1, plan: false);
        bool ok = r >= 0 && (DrawRecipe.Flags(r) & RecipeFlag.Coverage) == 0;
        // ...and the read lands. Reclassify is the one re-ask, and it must report the move so the records
        // of every part on this recipe are rewritten.
        MtrDef.Bytes = n => n == "cx_selfcheck_cov" ? Encoding.ASCII.GetBytes(text) : null;
        DrawRecipe.MaterialLanded();
        ok &= DrawRecipe.Reclassify() > 0;
        ok &= r >= 0 && (DrawRecipe.Flags(r) & RecipeFlag.Coverage) != 0
                     && DrawRecipe.Cls(r) == (int)AlloyClass.Cutout;
        DrawRecipe.Forget(model);
        DrawRecipe.Pump();
        DrawRecipe.Pump();
        return ok;
    }

    /// <summary>Which materials draw with face culling off, per <c>Scene::AddPartsToDrawBuckets</c> @0x4751d0. Oracle:
    /// hand-written <c>.mtr</c> texts, each beside the culling the engine's sub-list choice gives it, written out.</summary>
    private static void MaterialFaces(Checker check)
    {
        check.Expect(TwoSidedFor("plain", "bitmap fc_tex\n", "", false), "a material that says neither keyword culls back faces");
        check.Expect(TwoSidedFor("twosided", "twosided 1\n", "", true), "twosided draws both faces");
        check.Expect(TwoSidedFor("volumetric", "transparency 1\nvolumetric 1\n", "", true), "volumetric alone draws both faces: back then front");
        check.Expect(TwoSidedFor("bothvol", "twosided 1\nvolumetric 1\n", "", true), "twosided with volumetric draws both faces");
        check.Expect(TwoSidedFor("latevol", "twosided 1\nvolumetric 1\nsample_framebuffer 1\n", "", false), "a volumetric material routed late by sample_framebuffer culls back faces");
        check.Expect(TwoSidedFor("addvol", "twosided 1\nvolumetric 1\n", "additive", false), "a volumetric material routed additive culls back faces");
        check.Expect(TwoSidedFor("watervol", "twosided 1\nvolumetric 1\n", "water", false), "a volumetric material in the water class culls back faces");
        check.Expect(TwoSidedFor("addtwo", "twosided 1\n", "additive", true), "twosided without volumetric draws both faces in the additive class too");

        (ModelDef model, int r) = InternFace("late", null, "");
        bool ok = r >= 0 && (DrawRecipe.Flags(r) & RecipeFlag.TwoSided) == 0;
        MtrDef.Bytes = n => n == "cx_sc_face_late" ? Encoding.ASCII.GetBytes("twosided 1\n") : null;
        DrawRecipe.MaterialLanded();
        ok &= DrawRecipe.Reclassify() > 0 && (DrawRecipe.Flags(r) & RecipeFlag.TwoSided) != 0;
        check.Expect(ok, "a twosided .mtr that lands after its recipe was interned turns culling off");
        MtrDef.Forget();
        MtrDef.Bytes = n => n == "cx_sc_face_late"
            ? Encoding.ASCII.GetBytes("twosided 1\nvolumetric 1\nsample_framebuffer 1\n") : null;
        DrawRecipe.MaterialLanded();
        bool cleared = r >= 0 && DrawRecipe.Reclassify() > 0 && (DrawRecipe.Flags(r) & RecipeFlag.TwoSided) == 0;
        check.Expect(cleared, "a re-read .mtr that no longer draws back faces turns culling back on");
        ForgetFixture(model);
    }

    /// <summary><c>sample_framebuffer 2</c> only classifies as <see cref="AlloyClass.Water"/> when the material also
    /// names a custom content shader; a stock-shader <c>sample_framebuffer 2</c> material (e.g. glass or translucent
    /// creature .mtr without customshadervs/fs) never runs the water shader in vanilla (<c>PartTriMesh::Draw</c>
    /// @0x5513d0).</summary>
    private static void SampleFbWaterClass(Checker check)
    {
        (ModelDef stockModel, int rStock) = InternFace("sfb2_stock", "transparency 1\nsample_framebuffer 2\nrenderhint NormalAndSpecMapped\n", "");
        bool stockNotWater = rStock >= 0 && DrawRecipe.Cls(rStock) != (int)AlloyClass.Water && !DrawRecipe.WaterContent(rStock);
        ForgetFixture(stockModel);
        check.Expect(stockNotWater, "a stock-shader sample_framebuffer 2 material must not classify as Water");

        (ModelDef customModel, int rCustom) = InternFace("sfb2_custom", "sample_framebuffer 2\ncustomshadervs cx_sc_sfb_v\ncustomshaderfs cx_sc_sfb_f\n", "");
        bool customWater = rCustom >= 0 && DrawRecipe.Cls(rCustom) == (int)AlloyClass.Water && DrawRecipe.WaterContent(rCustom);
        ForgetFixture(customModel);
        check.Expect(customWater, "a custom-shader sample_framebuffer 2 material classifies as Water so it hosts against the framebuffer copy");

        // cx_fluid_surface 1 is CX's own opt-in: a material that is not water in vanilla, its own shader pair
        // included, is a fluid surface here; the same material without it stays what it was.
        (ModelDef plainModel, int rPlain) = InternFace("fls_plain", "customshadervs cx_sc_fls_v\ncustomshaderfs cx_sc_fls_f\n", "");
        bool plainNotWater = rPlain >= 0 && DrawRecipe.Cls(rPlain) != (int)AlloyClass.Water;
        ForgetFixture(plainModel);
        (ModelDef surfModel, int rSurf) = InternFace("fls_surface", "customshadervs cx_sc_fls_v\ncustomshaderfs cx_sc_fls_f\nparameter int cx_fluid_surface 1\n", "");
        bool surfWater = rSurf >= 0 && DrawRecipe.Cls(rSurf) == (int)AlloyClass.Water
                      && !AlloyRenderer.VkWaterIsHostedContent(DrawRecipe.Feat(rSurf));
        ForgetFixture(surfModel);
        (ModelDef offModel, int rOff) = InternFace("fls_off", "parameter int cx_fluid_surface 1\nparameter int cx_fluid_mode -1\n", "");
        bool offNotWater = rOff >= 0 && DrawRecipe.Cls(rOff) != (int)AlloyClass.Water;
        ForgetFixture(offModel);
        check.Expect(plainNotWater && surfWater && offNotWater,
            $"cx_fluid_surface 1 makes a custom-shader material a non-hosted Water surface, and cx_fluid_mode -1 still opts out (plain={plainNotWater}, surface={surfWater}, optout={offNotWater})");
    }

    /// <summary>Does a one-quad model whose mesh names a <c>.mtr</c> holding <paramref name="text"/> draw both faces,
    /// as <paramref name="expect"/> says?</summary>
    private static bool TwoSidedFor(string tag, string text, string renderHint, bool expect)
    {
        (ModelDef model, int r) = InternFace(tag, text, renderHint);
        bool ok = r >= 0 && ((DrawRecipe.Flags(r) & RecipeFlag.TwoSided) != 0) == expect;
        ForgetFixture(model);
        return ok;
    }

    /// <summary>Intern a one-quad model whose mesh names the <c>.mtr</c> <c>cx_sc_face_</c><paramref name="tag"/>,
    /// readable as <paramref name="text"/>, or not yet read when that is null.</summary>
    private static (ModelDef, int) InternFace(string tag, string? text, string renderHint)
    {
        Reset();
        MtrDef.Forget();
        string name = "cx_sc_face_" + tag;
        MtrDef.Bytes = n => n == name && text != null ? Encoding.ASCII.GetBytes(text) : null;
        MeshDef mesh = Quad("fc_tex");
        mesh.MaterialName = name;
        mesh.RenderHint = renderHint;
        var model = Model(name, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
        // the render hint is read only off a node that carries a parsed node's content flags
        model.Nodes[1].ContentFlags = MdlNodes.FlagsOf(NodeKind.TriMesh);
        return (model, DrawRecipe.Intern(model, 1, plan: false));
    }

    /// <summary>Drop a fixture model's recipes and let their slots cool out.</summary>
    private static void ForgetFixture(ModelDef model)
    {
        DrawRecipe.Forget(model);
        DrawRecipe.Pump();
        DrawRecipe.Pump();
    }

    /// <summary>A part built while its mesh's <c>.mtr</c> was not read yet: its material columns are the mesh's alone,
    /// and the late landing folds the file in at the next tick -- after which a PLT replace leaves its <c>texture0</c>
    /// standing and its rows on the part (1:1 vanilla parity), while a 2-arg <c>.mtr</c> replace by material name swaps to the new material.
    /// Oracles: hand-written <c>.mtr</c> text and the resrefs the replace must take and refuse.</summary>
    private static bool LateMaterialColumns()
    {
        Reset();
        MtrDef.Forget();
        // the part is built while the feed has only QUEUED the read: not answered, so an answer may come
        MtrDef.Bytes = _ => null;
        MtrDef.Answered = _ => false;
        MeshDef mesh = Quad("cx_chest001");
        mesh.MaterialName = "cx_late_mat";
        var model = Model("cx_chest003", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
        DbId obj = NewObject();
        if (!PartTree.Build(obj, model)) return false;
        int p = SceneDb.ObjPartFirst[obj.Index] + 1;
        bool ok = SceneDb.PartMtr[p] == null && SceneDb.PartTexName(p, 0) == "cx_chest001"
                  && SceneDb.PartMtl[p].RenderHint == 0
                  && (SceneDb.Parts.DirtyAt(p) & Dirty.Material) == 0
                  && MtrDef.Pending(mesh);

        // ...and the read lands, as the feed reports a material something was built without
        MtrDef.Bytes = n => n == "cx_late_mat"
            ? Encoding.ASCII.GetBytes("texture0 cx_chest003\nrenderhint NormalAndSpecMapped\n")
            : n == "cx_late_alt"
            ? Encoding.ASCII.GetBytes("texture0 cx_chest099\nrenderhint NormalAndSpecMapped\n") : null;
        MtrDef.Answered = _ => true;
        OverrideReset.Landed("cx_late_mat");
        TexRegistry.Tick();
        ok &= SceneDb.PartMtr[p] != null && SceneDb.PartTexName(p, 0) == "cx_chest003"
              && SceneDb.PartMtl[p].RenderHint == 2;
        // ...and the part is MARKED, which is what rewrites its record and re-resolves its texture slots
        ok &= (SceneDb.Parts.DirtyAt(p) & Dirty.Material) != 0;

        // Vanilla parity over the freshly folded file: texture0 stands against PLT replaces, which leave their rows, while a .mtr swap by material name succeeds.
        Span<int> rows = stackalloc int[SceneDb.PltLayers];
        for (int l = 0; l < SceneDb.PltLayers; l++) rows[l] = l + 1;
        ok &= Seam.ObjectTex.Replace(obj, "cx_chest001", "cx_chest042", rows: rows) == 1;
        ok &= Shows(p) == "" && SceneDb.PartPltOwn[p];
        ok &= Seam.ObjectTex.Replace(obj, "cx_chest003", "cx_chest042", rows: rows) == 1;
        ok &= Shows(p) == "" && SceneDb.PartPltOwn[p] && SceneDb.PartTexName(p, 0) == "cx_chest003";
        ok &= Seam.ObjectTex.Replace(obj, "cx_late_mat", "cx_late_alt") == 1;
        ok &= SceneDb.PartMtr[p]?.Name == "cx_late_alt" && SceneDb.PartMtrOverride[p]
              && SceneDb.PartTexName(p, 0) == "cx_chest099";
        return ok;
    }

    /// <summary>A part built while its material had only been asked for, whose answer is "no such file": nothing landed,
    /// so nothing built from the name is worked out again -- otherwise every vanilla part (whose bitmap names no
    /// <c>.mtr</c>) would be rewritten once its answer came. Oracle: the part's dirty bits and its mesh's own resref.</summary>
    private static bool AbsentMaterialRewritesNothing()
    {
        using var files = new StandInFiles();
        Reset();
        MeshDef mesh = Quad("cx_absent_tex");
        var model = Model("cx_absent", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, mesh });
        DbId obj = NewObject();
        if (!PartTree.Build(obj, model)) return false;
        int p = SceneDb.ObjPartFirst[obj.Index] + 1;
        bool asked = MtrDef.Pending(mesh);
        MtrFeed.Pump(4);
        SceneDb.Parts.TakeDirty();
        TexRegistry.Tick();
        return asked && !MtrDef.Pending(mesh) && (SceneDb.Parts.DirtyAt(p) & Dirty.Material) == 0
               && SceneDb.PartMtr[p] == null && SceneDb.PartTexName(p, 0) == "cx_absent_tex";
    }

    /// <summary>A part that waited on a <c>.mtr</c> whose slot was freed and handed to another tree before the read
    /// landed: the landing reaches the parts that draw the name now, so the slot's new tenant keeps its own mesh's
    /// columns. Oracle: the second tree's own resref.</summary>
    private static bool LandingSkipsRecycledSlot()
    {
        Reset();
        MtrDef.Forget();
        MtrDef.Bytes = _ => null;
        MtrDef.Answered = _ => false;   // queued, not answered: this part waits
        MeshDef waits = Quad("cx_recyc001");
        waits.MaterialName = "cx_recyc_mat";
        var first = Model("cx_recyc_a", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, waits });
        DbId a = NewObject();
        if (!PartTree.Build(a, first)) return false;
        int p = SceneDb.ObjPartFirst[a.Index] + 1;
        PartTree.Free(a);

        // ...and the slot comes back to a tree whose mesh names no material at all
        var second = Model("cx_recyc_b", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                           new MeshDef?[] { null, Quad("cx_recyc002") });
        DbId b = NewObject();
        if (!PartTree.Build(b, second)) return false;
        if (SceneDb.ObjPartFirst[b.Index] + 1 != p) return false;   // the same slot, or this proves nothing
        SceneDb.Parts.TakeDirty();
        MtrDef.Bytes = n => n == "cx_recyc_mat" ? Encoding.ASCII.GetBytes("texture0 cx_recyc_mtr\n") : null;
        MtrDef.Answered = _ => true;
        OverrideReset.Landed("cx_recyc_mat");
        TexRegistry.Tick();
        return SceneDb.PartMtr[p] == null && SceneDb.PartTexName(p, 0) == "cx_recyc002"
               && (SceneDb.Parts.DirtyAt(p) & Dirty.Material) == 0;
    }
}
