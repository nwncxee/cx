using System;
using System.IO;
using System.Numerics;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Off-device round-trip self-check for <see cref="ModelCompile"/>: ASCII parse -> binary compile ->
/// binary parse -> field-by-field parity across meshes, standalone skins, dangly, lights, emitters, references,
/// animations, and atomic file output.</summary>
internal static class ModelCompileSelfCheck
{
    private const string SampleAscii = """
        # MAXMODEL ASCII
        newmodel cx_compile_test
        setsupermodel cx_compile_test NULL
        classification Character
        setanimationscale 1.25
        beginmodelgeom cx_compile_test
        node dummy cx_compile_test
          parent NULL
        endnode
        node trimesh body_mesh
          parent cx_compile_test
          position 1.0 2.0 3.0
          orientation 0.0 0.0 1.0 0.0
          diffuse 0.8 0.7 0.6
          ambient 0.2 0.2 0.2
          specular 0.1 0.1 0.1
          shininess 16.0
          bitmap tex_body
          materialname mat_body
          renderhint NormalAndSpecMapped
          verts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          tverts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          faces 1
            0 1 2 1 0 1 2 0
        endnode
        node skin cloak_skin
          parent cx_compile_test
          position 0.0 0.5 1.0
          bitmap tex_cloak
          verts 3
            0.0 0.0 0.0
            0.5 0.0 0.0
            0.0 0.5 0.0
          tverts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          faces 1
            0 1 2 1 0 1 2 0
          weights 3
            cx_compile_test 1.0
            body_mesh 0.5 cx_compile_test 0.5
            body_mesh 1.0
        endnode
        node danglymesh sash_dangly
          parent cx_compile_test
          bitmap tex_sash
          displacement 0.4
          tightness 1.2
          period 1.5
          verts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          tverts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          faces 1
            0 1 2 1 0 1 2 0
          constraints 3
            0.0
            128.0
            255.0
        endnode
        node light torch_light
          parent cx_compile_test
          position 0.0 0.0 2.0
          color 1.0 0.8 0.4
          radius 8.0
          multiplier 1.5
          lightpriority 3
          isdynamic 1
          shadow 1
        endnode
        node emitter spark_emit
          parent cx_compile_test
          update Fountain
          render Normal
          blend Additive
          texture fx_spark
          xgrid 2
          ygrid 2
          birthrate 12.0
          lifeExp 1.5
        endnode
        node reference hand_ref
          parent cx_compile_test
          refModel plc_torch
          reattachable 1
        endnode
        endmodelgeom cx_compile_test
        newanim cwalk cx_compile_test
          length 1.2
          transtime 0.25
          animroot cx_compile_test
          event 0.5 snd_footstep
          node dummy cx_compile_test
            parent NULL
            positionkey
              0.0 0.0 0.0 0.0
              1.2 0.0 1.0 0.0
            endlist
          endnode
        doneanim cwalk cx_compile_test
        donemodel cx_compile_test
        """;

    private const string SuperSkeletonAscii = """
        newmodel c_human
        setsupermodel c_human NULL
        classification Character
        beginmodelgeom c_human
        node dummy c_human
          parent NULL
        endnode
        node dummy pelvis_g
          parent c_human
          position 0.0 0.0 0.9
        endnode
        node dummy torso_g
          parent pelvis_g
          position 0.0 0.0 0.4
        endnode
        endmodelgeom c_human
        donemodel c_human
        """;

    private const string GraftedAscii = """
        newmodel cx_graft_test
        setsupermodel cx_graft_test c_human
        classification Character
        beginmodelgeom cx_graft_test
        node dummy cx_graft_test
          parent NULL
        endnode
        node skin chest_g
          parent cx_graft_test
          bitmap tex_chest
          verts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          tverts 3
            0.0 0.0 0.0
            1.0 0.0 0.0
            0.0 1.0 0.0
          faces 1
            0 1 2 1 0 1 2 0
          weights 3
            pelvis_g 1.0
            torso_g 1.0
            pelvis_g 0.5 torso_g 0.5
        endnode
        endmodelgeom cx_graft_test
        donemodel cx_graft_test
        """;

    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "ModelCompile.SelfCheck");

        ModelDef? ascii = MdlParser.Parse(Encoding.ASCII.GetBytes(SampleAscii), "cx_compile_test", out string? parseErr);
        check.Expect(ascii != null && parseErr == null && ascii.FromAscii,
            $"sample ASCII parse failed: {parseErr}");
        if (ascii == null) return;

        bool ok = ModelCompile.Serialize(ascii, out byte[]? bin, out string? serErr);
        check.Expect(ok && bin != null && bin.Length > 12,
            $"serialize failed: {serErr}");
        if (!ok || bin == null) return;

        ModelDef? round = MdlParser.Parse(bin, "cx_compile_test", out string? binErr);
        check.Expect(round != null && binErr == null && !round.FromAscii && round.Refusals == 0,
            $"binary round-trip parse failed: {binErr}, refusals={round?.Refusals} ({round?.RefusalNote})");
        if (round == null) return;

        check.Expect(round.StatedName == "cx_compile_test", $"stated name mismatch: {round.StatedName}");
        check.Expect(round.Classification == ascii.Classification && MathF.Abs(round.AnimScale - 1.25f) < 1e-4f,
            $"header mismatch: cls={round.Classification}, animScale={round.AnimScale}");
        check.Expect(round.Nodes.Length == ascii.Nodes.Length,
            $"node count mismatch: {round.Nodes.Length} vs {ascii.Nodes.Length}");

        // TriMesh node parity (including material name, tangents, faces, positions).
        int bi = round.Find("body_mesh");
        check.Expect(bi >= 0 && round.Nodes[bi].Mesh != null, "body_mesh missing after round-trip");
        if (bi >= 0 && round.Nodes[bi].Mesh is { } bm)
        {
            check.Expect(bm.Positions.Length == 3 && bm.Faces.Length == 1 && bm.Indices.Length == 3,
                $"body_mesh geom mismatch: v={bm.Positions.Length} f={bm.Faces.Length} i={bm.Indices.Length}");
            check.Expect(bm.Textures[0] == "tex_body" && bm.MaterialName == "mat_body",
                $"body_mesh mat mismatch: tex0={bm.Textures[0]} mat={bm.MaterialName}");
            check.Expect(bm.Tangents.Length == 3, $"body_mesh tangents lost: {bm.Tangents.Length}");
        }

        // Standalone ASCII skin compiled to binary bone map + inverse bind pose.
        int si = round.Find("cloak_skin");
        check.Expect(si >= 0 && round.Nodes[si].Skin != null, "cloak_skin missing after round-trip");
        if (si >= 0 && round.Nodes[si].Skin is { } sk)
        {
            check.Expect(sk.BoneNodesAreMap && sk.BoneNodes.Length == round.Nodes.Length,
                $"skin bone map mismatch: isMap={sk.BoneNodesAreMap} len={sk.BoneNodes.Length}");
            check.Expect(sk.BindRotation.Length == round.Nodes.Length && sk.BindTranslation.Length == round.Nodes.Length,
                $"skin bind pose mismatch: q={sk.BindRotation.Length} t={sk.BindTranslation.Length}");
            check.Expect(sk.Weights.Length == 3 && MathF.Abs(sk.Weights[1].X - 0.5f) < 1e-4f,
                $"skin weights mismatch: len={sk.Weights.Length}");
        }

        // Dangly, Light, Emitter, Reference parity.
        int di = round.Find("sash_dangly");
        check.Expect(di >= 0 && round.Nodes[di].Dangly is { Constraints.Length: 3 } dg
            && MathF.Abs(dg.Displacement - 0.4f) < 1e-4f, "dangly round-trip mismatch");

        int li = round.Find("torch_light");
        check.Expect(li >= 0 && round.Nodes[li].Light is { Priority: 3, Dynamic: true, Shadow: true },
            "light round-trip mismatch");

        int ei = round.Find("spark_emit");
        check.Expect(ei >= 0 && round.Nodes[ei].Emitter is { XGrid: 2, YGrid: 2 } em
            && em.Update.Equals("Fountain", StringComparison.OrdinalIgnoreCase)
            && em.Texture.Equals("fx_spark", StringComparison.OrdinalIgnoreCase),
            "emitter round-trip mismatch");

        int ri = round.Find("hand_ref");
        check.Expect(ri >= 0 && round.Nodes[ri].Reference is { Reattachable: true } rf
            && rf.Model.Equals("plc_torch", StringComparison.OrdinalIgnoreCase),
            "reference round-trip mismatch");

        // Animation + event + controller parity.
        check.Expect(round.Anims.Length == 1 && round.Anims[0].Name == "cwalk"
            && round.Anims[0].Events.Length == 1 && round.Anims[0].Events[0].Name == "snd_footstep"
            && round.Anims[0].Nodes.Length == 1 && round.Anims[0].Nodes[0].Controllers.Length >= 1,
            "animation round-trip mismatch");

        // Grafted skinmesh with external skeleton bones and no live SceneDb instance or Super must refuse loudly,
        // and must succeed once its supermodel skeleton is attached.
        ModelDef? grafted = MdlParser.Parse(Encoding.ASCII.GetBytes(GraftedAscii), "cx_graft_test", out _);
        check.Expect(grafted != null, "grafted ASCII fixture failed to parse");
        if (grafted != null)
        {
            bool gOk = ModelCompile.Serialize(grafted, out _, out string? gErr);
            check.Expect(!gOk && gErr != null && gErr.Contains("skinmeshes not yet initialized", StringComparison.Ordinal),
                $"expected uninitialized skinmesh refusal, got ok={gOk} err={gErr}");

            ModelDef? superSkel = MdlParser.Parse(Encoding.ASCII.GetBytes(SuperSkeletonAscii), "c_human", out _);
            check.Expect(superSkel != null, "supermodel skeleton fixture failed to parse");
            if (superSkel != null)
            {
                grafted.Super = superSkel;
                bool supOk = ModelCompile.Serialize(grafted, out byte[]? supBin, out string? supErr);
                check.Expect(supOk && supBin != null && supBin.Length > 12,
                    $"grafted skinmesh with Super should compile: err={supErr}");
                if (supOk && supBin != null)
                {
                    ModelDef? supRound = MdlParser.Parse(supBin, "cx_graft_test", out string? srErr);
                    int chestIdx = supRound?.Find("chest_g") ?? -1;
                    check.Expect(supRound != null && srErr == null && !supRound.FromAscii
                        && chestIdx >= 0 && supRound.Nodes[chestIdx].Skin is { BoneNodesAreMap: true } gsk
                        && gsk.BoneNodes.Length == superSkel.Nodes.Length
                        && gsk.BindTranslation.Length == superSkel.Nodes.Length
                        && MathF.Abs(gsk.BindTranslation[2].Z + 1.3f) < 1e-3f,
                        $"grafted supermodel skin round-trip mismatch: err={srErr}");
                }
            }
        }

        // MDL conformance checks: 16-byte emitter chunkName (MDL-BIN-006), Latin-1 node names (MDL-BIN-007),
        // DFS duplicate parent resolution (MDL-NODE-002), case-sensitive animroot + pre-pruning node count
        // (MDL-NODE-045), and path-based animation node numbering + types (MDL-NODE-040/041/044).
        const string ConformanceAscii = """
            newmodel cx_conf
            setsupermodel cx_conf NULL
            classification Effect
            beginmodelgeom cx_conf
            node dummy cx_conf
              parent NULL
            endnode
            node dummy armL
              parent cx_conf
            endnode
            node dummy armR
              parent cx_conf
            endnode
            node dummy hook
              parent armR
            endnode
            node dummy hook
              parent armL
            endnode
            node dummy c1
              parent hook
            endnode
            node emitter chunky
              parent cx_conf
              update Single
              render Normal
              blend Normal
              chunkName zspec_chunk_abcd
              twosidedtex 1
              detonate
            endnode
            node dummy pestañas
              parent cx_conf
            endnode
            endmodelgeom cx_conf
            newanim prune cx_conf
              length 1.0
              transtime 0.25
              animroot armL
              node dummy cx_conf
                parent NULL
              endnode
              node dummy armL
                parent cx_conf
              endnode
              node dummy armR
                parent cx_conf
              endnode
              node trimesh extra_mesh
                parent armL
                alpha 0.5
              endnode
            doneanim prune cx_conf
            newanim casemiss cx_conf
              length 1.0
              transtime 0.25
              animroot ARML
              node dummy cx_conf
                parent NULL
              endnode
              node dummy armL
                parent cx_conf
              endnode
              node dummy armR
                parent cx_conf
              endnode
            doneanim casemiss cx_conf
            donemodel cx_conf
            """;
        ModelDef? conf = MdlParser.Parse(Encoding.Latin1.GetBytes(ConformanceAscii), "cx_conf", out string? confErr);
        check.Expect(conf != null && confErr == null, $"conformance fixture parse failed: {confErr}");
        if (conf != null)
        {
            if (ModelCompile.Serialize(conf, out byte[]? confBin, out string? cSerErr) && confBin != null)
            {
                ModelDef? confRound = MdlParser.Parse(confBin, "cx_conf", out string? crErr);
                check.Expect(confRound != null && crErr == null && !confRound.FromAscii,
                    $"conformance round-trip parse failed: {crErr}");
                if (confRound != null)
                {
                    int c1Idx = confRound.Find("c1");
                    int armLIdx = confRound.Find("armL");
                    check.Expect(c1Idx >= 0 && armLIdx >= 0
                        && confRound.Nodes[c1Idx].Parent >= 0
                        && confRound.Nodes[confRound.Nodes[c1Idx].Parent].Parent == armLIdx,
                        "MDL-NODE-002: c1 did not attach to hook under armL via DFS");
                    int chunkIdx = confRound.Find("chunky");
                    check.Expect(chunkIdx >= 0 && confRound.Nodes[chunkIdx].Emitter is { TwoSidedTex: true } ce
                        && ce.ChunkName.Equals("zspec_chunk_abcd", StringComparison.OrdinalIgnoreCase),
                        $"MDL-BIN-006: 16-byte chunkName mismatch: '{confRound.Nodes[chunkIdx].Emitter?.ChunkName}'");
                    check.Expect(confRound.Find("pestañas") >= 0,
                        "MDL-BIN-007: Latin-1 node name 'pestañas' lost across binary round-trip");
                    check.Expect(confRound.Anims.Length == 2
                        && confRound.Anims[0].RawNodeCount == 4 && confRound.Anims[0].Nodes.Length == 3
                        && confRound.Anims[0].Nodes[2].PartNumber == -1 && confRound.Anims[0].Nodes[2].Kind == NodeKind.TriMesh,
                        "MDL-NODE-040/044/045: pruned animation node_count, part number, or kind mismatch");
                    check.Expect(confRound.Anims[1].AnimRoot == "ARML" && confRound.Anims[1].Nodes.Length == 3,
                        $"MDL-NODE-045: case-sensitive animroot mismatch: root='{confRound.Anims[1].AnimRoot}' nodes={confRound.Anims[1].Nodes.Length}");
                }
            }
            else
            {
                check.Expect(false, $"conformance fixture serialize failed: {cSerErr}");
            }
        }

        // Atomic write to a temp folder and read-back verification.
        string tmpDir = Path.Combine(Path.GetTempPath(), $"cx_mdl_compile_sc_{Guid.NewGuid():N}");
        try
        {
            bool wOk = ModelCompile.CompileAndWrite(ascii, tmpDir, out string? path, out string? wErr);
            check.Expect(wOk && path != null && File.Exists(path), $"CompileAndWrite failed: {wErr}");
            if (wOk && path != null && File.Exists(path))
            {
                byte[] disk = File.ReadAllBytes(path);
                check.Expect(disk.Length == bin.Length, $"written byte length mismatch: {disk.Length} vs {bin.Length}");
            }
        }
        finally
        {
            try { if (Directory.Exists(tmpDir)) Directory.Delete(tmpDir, recursive: true); }
            catch (IOException) { }
        }

        if (check.Ok) log.Info("ModelCompile.SelfCheck: passed");
    }
}
