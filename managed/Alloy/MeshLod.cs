using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>lod</c> group: automatic mesh detail. Touched from <see cref="RenderCommands.Register"/>
/// so the group declares at Initialize on the main thread, as every other Alloy group does.</summary>
internal static class Lod
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<float> Px1, Px2, Bias, SmallPx, HlodDist, CharPx1, CharPx2;
    internal static readonly Knob<bool> Hlod, Leaves, Chars, PlayerFull;

    private static void OnCharLodChanged()
    {
        CasterPass.ListChanged();
        CasterPass.ShadowInvalidate();
    }

    static Lod()
    {
        G = KnobGroup.Declare("lod", "Graphics", "Renderer & Quality", master: "Automatic mesh detail",
            masterHelp: "Distant walls and floors are drawn from a simplified copy of their own mesh. "
                      + "A model that ships its own detail levels keeps them and is never simplified. "
                      + "Off draws every model at full detail at every distance, which is what the game does.",
            masterTier: Tier.ChatOnly, order: 604, title: "Model detail",
            masterChanged: CasterPass.ShadowInvalidate, alloyOnly: true);
        G.Master!.AllowServer();
        G.Status = MeshLod.Describe;
        Px1 = G.Slider("px1", "Full detail above", 50f, 2000f, 10f, 550f, "px", Tier.Advanced,
                       help: "Models wider than this on screen stay at full geometric detail. Higher values simplify models sooner for better performance.",
                       changed: CasterPass.ShadowInvalidate)
               .Ladder(Quality.Detail, 900f, 700f, 550f, 360f).AllowServer();
        Px2 = G.Slider("px2", "Lowest detail below", 10f, 1000f, 10f, 240f, "px", Tier.Advanced,
                       help: "Models smaller than this on screen use the simplest version. Sizes in between use medium detail.",
                       changed: CasterPass.ShadowInvalidate)
               .Ladder(Quality.Detail, 420f, 320f, 240f, 140f).AllowServer();
        // every row here feeds the SHADOW views' thresholds too, and no static bake is keyed on them
        Bias = G.Slider("bias", "Detail bias", 0.25f, 4f, 0.05f, 1f, tier: Tier.ChatOnly,
                        help: "Scales both thresholds' effect: above 1 keeps detail further away, below 1 drops it sooner.",
                        changed: CasterPass.ShadowInvalidate).AllowServer();
        SmallPx = G.Slider("smallpx", "Small prop cull size", 0f, 16f, 0.5f, 3.5f, "px", Tier.Advanced,
                           help: "Small props and clutter whose screen radius falls below this size are culled in the distance. 0 disables small-prop culling.")
                   .Ladder(Quality.Detail, 6f, 4.5f, 3.5f, 1.5f).AllowServer();
        Hlod = G.Toggle("hlod", "Distant tile chunk merging", true, Tier.Advanced,
                        help: "Merges and simplifies distant 4x4 static tile chunks into coarse proxies to cut draw calls and shading cost on long horizon views.")
                .AllowServer();
        Leaves = G.Toggle("leaves", "leaves", true, Tier.ChatOnly).AllowServer();
        HlodDist = G.Slider("hloddist", "Tile chunk merge distance", 40f, 300f, 10f, 90f, "m", Tier.Advanced,
                            help: "Distance from the camera past which static 4x4 tile chunks switch to simplified merged proxies.")
                    .Ladder(Quality.Detail, 60f, 75f, 90f, 130f).AllowServer();
        G.Section("Characters");
        Chars = G.Toggle("chars", "Simplify distant characters", true, Tier.Advanced,
                         help: "Simplifies distant characters and their worn gear using the character thresholds below. "
                             + "Off draws every character at full geometric detail at every distance.",
                         changed: OnCharLodChanged).AllowServer();
        PlayerFull = G.Toggle("playerfull", "Keep player at full detail", true, Tier.Advanced,
                              help: "Always draws your own character and worn equipment (backpacks, hats, weapons) at full geometric detail regardless of camera distance.",
                              changed: OnCharLodChanged).AllowServer();
        CharPx1 = G.Slider("charpx1", "Character full detail above", 10f, 1000f, 10f, 60f, "px", Tier.Advanced,
                           help: "Character parts wider than this on screen stay at full geometric detail. Lower values keep detail further away.")
                   .Ladder(Quality.Detail, 140f, 90f, 60f, 30f).AllowServer();
        CharPx2 = G.Slider("charpx2", "Character lowest detail below", 5f, 500f, 5f, 25f, "px", Tier.Advanced,
                           help: "Character parts smaller than this on screen use the simplest version. Sizes in between use medium detail.")
                   .Ladder(Quality.Detail, 60f, 40f, 25f, 10f).AllowServer();
        PlayerFull.ShowIf = static () => Chars.V;
        CharPx1.ShowIf = static () => Chars.V;
        CharPx2.ShowIf = static () => Chars.V;
    }
}

/// <summary>
/// Automatic mesh LOD: the thresholds and the level picker. NWN models carry no LOD chain, so a mesh draws its
/// full triangle count at every distance; <c>MeshArena</c> generates two simplified INDEX RUNS per eligible mesh
/// -- roughly half and a fifth of its triangles (a leaf-card crown: half and three tenths of its cards) -- beside the base run, and <see cref="Level"/> picks one by the
/// part's projected screen radius via Rust (<c>cx_core::alloy::async_jobs::jobs_lod</c>).
/// </summary>
internal static class MeshLod
{
    /// <summary>Detail levels: the engine's own run, then the two generated ones.</summary>
    internal const int Levels = 3;
    /// <summary>Triangle fraction each generated level aims at.</summary>
    internal const float Target1 = 0.5f, Target2 = 0.2f;
    /// <summary>Error budget per level as a fraction of the mesh's squared bounding-box diagonal. A collapse
    /// past it is refused, so a mesh whose shape cannot survive thinning keeps the triangles it has.</summary>
    internal const float Error1 = 0.0004f, Error2 = 0.004f;
    /// <summary>Maximum surface shift (world units) a collapse may cause at each generated level.</summary>
    internal const double MaxShift1 = 0.08, MaxShift2 = 0.35;
    /// <summary>Maximum diffuse UV shift (in UV units) an edge collapse may introduce at each generated level.</summary>
    internal const double MaxUvErr1 = 0.02, MaxUvErr2 = 0.05;
    /// <summary>Triangles under which a mesh is not worth a level of its own: two extra runs and a batch cut
    /// cost more than the triangles they save.</summary>
    internal const int MinTris = 48;
    /// <summary>A leaf-card level (<see cref="MeshSimplify.LeafCut"/>) is picked by distance alone, as if the part
    /// were a sphere of this radius whatever its own bound. What decides whether thinning a crown shows is the size
    /// of a CARD on screen, and a tile's crown part is bounded by the tile, not by its cards. At the default
    /// thresholds a metre of card is under 22 px at the near level and under 10 px at the far one: at 1378 px of
    /// height, from about 75 m and 175 m. Measured on a 16x16 forest of rural-tileset crowns seen whole from above,
    /// 2026-12-16: the blended stage 14.6 -> 8.6 ms, the crowns a little crisper than with every card drawn.
    /// cx_cull_c.glsl's CX_LEAF_RADIUS is this number.</summary>
    internal const float LeafRadius = 12.5f;
    /// <summary>A generated run has to retire this fraction of the triangles to be kept at all; otherwise the
    /// level is left absent and the draw stays on the engine's range.</summary>
    internal const float MinSaving = 0.10f;

    private static readonly long[] _drawnTris = new long[Levels];

    /// <summary>The master knob alone: the staging walk picks a level whenever this is on, because
    /// <see cref="MeshChart"/>'s levels live in its own arena and never arm this class's buffer.</summary>
    internal static bool On => Lod.G.Master is { V: true };

    /// <summary>Declare the group and say which way the detail pick is set. Once, from the pass roll-call.</summary>
    internal static void Attach(ExtenderLog log)
    {
        _ = Lod.G;
        log.Info(On ? "MeshLod: armed -- eligible static meshes draw the mesh arena's two generated index runs by distance"
                    : "MeshLod: lod.enabled=0 -- every mesh draws as authored at every distance");
    }

    /// <summary>The detail level a sphere of world radius <paramref name="r"/> at <paramref name="dist"/> from
    /// the eye earns. NaN/Inf-guarded in Rust so non-finite distances stay on the base run (LOD 0).</summary>
    internal static int Level(float r, float dist, float scale)
        => RustHost.P19AsyncLodLevel(r, dist, scale, Lod.Px1.V, Lod.Px2.V, Lod.Bias.V);

    /// <summary>The detail level for a character (or worn/attached gear) part. Honors <c>lod.chars</c> and
    /// <c>lod.playerfull</c>, falling back to LOD 0 when disabled or non-finite.</summary>
    internal static int CharacterLevel(float r, float dist, float scale, bool isPlayer)
        => RustHost.P19AsyncLodCharacterLevel(r, dist, scale, Lod.Chars.V, Lod.PlayerFull.V, isPlayer,
                                              Lod.CharPx1.V, Lod.CharPx2.V, Lod.Bias.V);

    /// <summary>Effective GPU cull LOD thresholds for world and character draws, divided by <c>lod.bias</c>.</summary>
    internal static RustMeshLodCullThreshOut CullThresholds()
        => RustHost.P19AsyncLodCullThresholds(On, Lod.Px1.V, Lod.Px2.V, Lod.Chars.V, Lod.PlayerFull.V,
                                              Lod.CharPx1.V, Lod.CharPx2.V, Lod.Bias.V);

    /// <summary>Batch LOD selection for arrays of part radii and distances in one Rust call.</summary>
    internal static int LevelBatch(ReadOnlySpan<float> radii, ReadOnlySpan<float> dists, float scale, Span<byte> outLevels)
        => RustHost.P19AsyncLodLevelBatch(radii, dists, scale, Lod.Px1.V, Lod.Px2.V, Lod.Bias.V, outLevels);

    /// <summary>The two bound thresholds a SHADOW view's detail pick compares a caster against:
    /// <see cref="Level"/>'s curve with <paramref name="texel"/>, the view's world units per shadow texel, in
    /// place of the screen projection. 0/0 = every caster bakes the base run (detail off, or a view with no
    /// texel size of its own).</summary>
    internal static void ShadowThresholds(float texel, out float r1, out float r2)
    {
        RustMeshLodShadowThreshOut t = RustHost.P19AsyncLodShadowThresholds(On, texel, Lod.Px1.V, Lod.Px2.V, Lod.Bias.V);
        r1 = t.R1;
        r2 = t.R2;
    }

    /// <summary>The level a bound of <paramref name="q"/> earns against them -- a radius for a cascade, a
    /// radius over the distance from the light for a cube face, whose texels grow with it. NaN-safe and monotone.</summary>
    internal static int ShadowLevel(float q, float r1, float r2) => RustHost.P19AsyncLodShadowLevel(q, r1, r2);

    /// <summary>Period-line tally: triangles submitted at each level. Bounds- and underflow-guarded.</summary>
    internal static void Drew(int lod, int indices)
    {
        if ((uint)lod < (uint)Levels)
            _drawnTris[lod] = RustHost.P19AsyncLodDrawnAdd(_drawnTris[lod], indices);
    }

    /// <summary>The world edge: a new area's triangles are its own, so the per-level tally restarts.</summary>
    internal static void Revoke() => Array.Clear(_drawnTris);

    /// <summary>The settings panel's status block.</summary>
    internal static string Describe()
        => !On ? "off -- every mesh draws as authored"
               : (MeshChart.LodNote() is { Length: > 0 } c ? c : "no mesh simplified yet") + DrawnNote();

    /// <summary>The last period's triangles drawn per level, kept for the panel after <see cref="Stats"/> clears the tally.</summary>
    private static string DrawnNote()
        => _shown[0] + _shown[1] + _shown[2] == 0 ? ""
         : $"; drawn per frame at lod 0/1/2: {_shown[0]}/{_shown[1]}/{_shown[2]} triangles";

    private static readonly long[] _shown = new long[Levels];

    /// <summary>One clause of the Alloy period line: what the frame actually drew at each level.</summary>
    internal static string Stats(int frames)
    {
        long t0 = _drawnTris[0], t1 = _drawnTris[1], t2 = _drawnTris[2];
        Array.Clear(_drawnTris);
        if (frames <= 0) frames = 1;
        _shown[0] = t0 / frames; _shown[1] = t1 / frames; _shown[2] = t2 / frames;
        if (t0 + t1 + t2 == 0) return "";
        return $"lod {t0 / frames}/{t1 / frames}/{t2 / frames} tris per frame at lod 0/1/2";
    }

    /// <summary>Off-device: the level a mesh arena range serves at each requested detail, and the two
    /// thresholds a shadow view's texel size divides into. Oracles: the hand-built arena fixture's own index
    /// counts, and arithmetic worked out by hand for the thresholds.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        if (!MeshSimplify.SelfCheck(log)) return false;
        if (!MeshOpt.SelfCheck(log)) return false;
        var check = new Checker(log);

        // CX-50: the colour draw's level substitution, over two REAL arena ranges. The oracle is the fixture:
        // index runs of 12/6/3 shorts, so a hit at a level is that level's own hand-written count, and the
        // range that was given no coarse run must serve its base run at ANY requested level -- never nothing.
        ushort[] full = { 0, 1, 2, 0, 2, 3, 1, 2, 3, 0, 1, 3 }, half = { 0, 1, 2, 1, 2, 3 }, fifth = { 0, 1, 3 };
        var verts = new float[4 * MeshChart.Stride];
        int three = Db.MeshArena.AcquireRaw(0xC50_0001, Db.MeshArena.Fmt.Static, 4, verts, // not-an-offset: fixture key
                                            full, 12, half, 6, fifth, 3, default, default);
        int one = Db.MeshArena.AcquireRaw(0xC50_0002, Db.MeshArena.Fmt.Static, 4, verts, // not-an-offset: fixture key
                                          full, 12, null, 0, null, 0, default, default);
        nint ro = 0; int rb = 0, rc = 0, rl = 0;
        check.Expect(AlloyRenderer.ArenaLevelRuns(three, 2, ref ro, ref rb, ref rc, ref rl) && rc == 3 && rl == 2,
          "a level-2 draw does not take the level-2 run");
        nint roTwo = ro;
        rc = 0; rl = 0;
        check.Expect(AlloyRenderer.ArenaLevelRuns(three, 1, ref ro, ref rb, ref rc, ref rl) && rc == 6 && rl == 1,
          "a level-1 draw does not take the level-1 run");
        check.Expect(ro != roTwo, "two levels of one mesh draw from the same byte offset");
        rc = 0; rl = 0;
        check.Expect(AlloyRenderer.ArenaLevelRuns(one, 2, ref ro, ref rb, ref rc, ref rl) && rc == 12 && rl == 0,
          "a mesh with no coarse run does not fall back to its base run");
        rc = 0; rl = 0;
        check.Expect(!AlloyRenderer.ArenaLevelRuns(-1, 2, ref ro, ref rb, ref rc, ref rl) && rc == 0,
          "a slot with no arena range substituted a run anyway");
        check.Expect(!AlloyRenderer.DbSlot(0), "the order check's stand-in slot holds a DB part");
        ro = 0; rb = 0; rc = 0; rl = 0;
        AlloyRenderer.DbRuns(0, three, 2, chartArmed: true, ref ro, ref rb, ref rc, ref rl);
        check.Expect(rc == 3 && rl == 2, "a chart that has not landed does not fall through to the level run");
        rc = 0; rl = 0;
        AlloyRenderer.DbRuns(0, three, 0, chartArmed: false, ref ro, ref rb, ref rc, ref rl);
        check.Expect(rc == 0, "a draw at level 0 substituted a run");
        rc = 0; rl = 0;
        AlloyRenderer.DbRuns(0, -1, 2, chartArmed: false, ref ro, ref rb, ref rc, ref rl);
        check.Expect(rc == 0, "a slot with no recipe substituted a run");

        check.Expect(AlloyRenderer.ArenaLevels(three, out uint sc1, out uint sf1, out uint sc2, out uint sf2)
                     && sc1 == 6 && sc2 == 3 && sf2 - sf1 == 6,
          "the staged coarse runs are not the fixture's two generated runs in index form");
        check.Expect(AlloyRenderer.ArenaLevels(one, out uint oc1, out _, out uint oc2, out _) && oc1 == 0 && oc2 == 0,
          "a mesh the simplifier declined twice reports a coarse run anyway");
        AlloyRenderer.AuthoredLodSelfCheck(check, three);
        AlloyRenderer.CharacterLodSelfCheck(check, three);
        Db.MeshArena.Release(three); Db.MeshArena.Release(one);

        // CX-50: the shadow view's level curve + NaN safety.
        float sPx1 = Lod.Px1.V, sPx2 = Lod.Px2.V, sBias = Lod.Bias.V;
        bool sMaster = Lod.G.Master is { V: true };
        if (Lod.G.Master != null) Lod.G.Master.V = true;
        Lod.Px1.V = 500f; Lod.Px2.V = 150f; Lod.Bias.V = 1f;
        ShadowThresholds(2f * 40f / 2048f, out float c1t, out float c2t);
        check.Expect(ShadowLevel(12f, c1t, c2t) == 0 && ShadowLevel(5f, c1t, c2t) == 1 && ShadowLevel(1f, c1t, c2t) == 2,
          "a cascade's detail levels do not follow its texel size");
        check.Expect(ShadowLevel(1e30f, c1t, c2t) == 0, "a bound exempt from the cull does not bake full detail");
        check.Expect(ShadowLevel(float.NaN, c1t, c2t) == 0 && Level(float.NaN, 10f, 1000f) == 0,
          "NaN distance/radius falls back to base detail (LOD 0)");
        ShadowThresholds(2f / 512f, out float f1t, out float f2t);
        check.Expect(ShadowLevel(20f / 10f, f1t, f2t) == 0 && ShadowLevel(20f / 40f, f1t, f2t) == 1
                     && ShadowLevel(2f / 40f, f1t, f2t) == 2,
          "a cube face's detail levels do not follow its distance");
        ShadowThresholds(0f, out float z1, out float z2);
        check.Expect(z1 == 0f && z2 == 0f && ShadowLevel(0f, z1, z2) == 0, "a view with no texel size does not bake full detail");
        ShadowThresholds(float.PositiveInfinity, out float i1, out float i2);
        check.Expect(ShadowLevel(0.001f, i1, i2) == 0, "a view with no map size bakes the coarsest run instead of the base one");
        if (Lod.G.Master != null) Lod.G.Master.V = sMaster;
        Lod.Px1.V = sPx1; Lod.Px2.V = sPx2; Lod.Bias.V = sBias;

        check.Expect(MinTris == 48 && MinSaving == 0.10f && MaxShift1 == 0.08 && MaxShift2 == 0.35,
          "MeshLod thresholds do not match expected values");
        check.Expect(Lod.Px1.RungValue(0) == 900f && Lod.Px1.RungValue(1) == 700f && Lod.Px1.RungValue(2) == 550f && Lod.Px1.RungValue(3) == 360f,
          "lod.px1 ladder rungs drifted");
        check.Expect(Lod.Px2.RungValue(0) == 420f && Lod.Px2.RungValue(1) == 320f && Lod.Px2.RungValue(2) == 240f && Lod.Px2.RungValue(3) == 140f,
          "lod.px2 ladder rungs drifted");
        check.Expect(Lod.SmallPx.RungValue(0) == 6f && Lod.SmallPx.RungValue(1) == 4.5f && Lod.SmallPx.RungValue(2) == 3.5f && Lod.SmallPx.RungValue(3) == 1.5f,
          "lod.smallpx ladder rungs drifted");
        check.Expect(Lod.Hlod.Default && Lod.HlodDist.RungValue(0) == 60f && Lod.HlodDist.RungValue(1) == 75f && Lod.HlodDist.RungValue(2) == 90f && Lod.HlodDist.RungValue(3) == 130f,
          "lod.hlod / lod.hloddist defaults or ladder rungs drifted");
        check.Expect(Lod.Chars.Default && Lod.PlayerFull.Default
                     && Lod.CharPx1.RungValue(0) == 140f && Lod.CharPx1.RungValue(1) == 90f
                     && Lod.CharPx1.RungValue(2) == 60f && Lod.CharPx1.RungValue(3) == 30f
                     && Lod.CharPx2.RungValue(0) == 60f && Lod.CharPx2.RungValue(1) == 40f
                     && Lod.CharPx2.RungValue(2) == 25f && Lod.CharPx2.RungValue(3) == 10f,
          "lod.chars / lod.playerfull / lod.charpx1 / lod.charpx2 defaults or ladder rungs drifted");
        bool sChars = Lod.Chars.V, sPlayerFull = Lod.PlayerFull.V;
        float sCharPx1 = Lod.CharPx1.V, sCharPx2 = Lod.CharPx2.V;
        sPx1 = Lod.Px1.V; sPx2 = Lod.Px2.V; sBias = Lod.Bias.V;
        sMaster = Lod.G.Master is { V: true };
        if (Lod.G.Master != null) Lod.G.Master.V = true;
        Lod.Px1.V = 550f; Lod.Px2.V = 240f; Lod.Bias.V = 1f;
        Lod.Chars.V = true; Lod.PlayerFull.V = true; Lod.CharPx1.V = 60f; Lod.CharPx2.V = 25f;
        check.Expect(Lod.PlayerFull.ShowIf != null && Lod.PlayerFull.ShowIf()
                     && Lod.CharPx1.ShowIf != null && Lod.CharPx1.ShowIf()
                     && Lod.CharPx2.ShowIf != null && Lod.CharPx2.ShowIf(),
          "character LOD sub-options show when lod.chars is on");
        // r=1 at dist=20, scale=540 -> px=54 (LOD1 for character, LOD2 for world, LOD0 for player)
        check.Expect(Level(1f, 20f, 540f) == 2
                     && CharacterLevel(1f, 20f, 540f, isPlayer: false) == 1
                     && CharacterLevel(1f, 20f, 540f, isPlayer: true) == 0
                     && CharacterLevel(float.NaN, 20f, 540f, isPlayer: false) == 0,
          "CharacterLevel separates NPC, player, and world thresholds and guards NaN");
        RustMeshLodCullThreshOut ct = CullThresholds();
        check.Expect(ct.LodPx1 == 550f && ct.LodPx2 == 240f && ct.CharLodPx1 == 60f && ct.CharLodPx2 == 25f && ct.PlayerFull == 1,
          "CullThresholds exports active world, character, and player-full values");
        Lod.PlayerFull.V = false;
        check.Expect(CharacterLevel(1f, 20f, 540f, isPlayer: true) == 1 && CullThresholds().PlayerFull == 0,
          "lod.playerfull=0 applies character thresholds to the player");
        Lod.Chars.V = false;
        check.Expect(Lod.PlayerFull.ShowIf != null && !Lod.PlayerFull.ShowIf()
                     && Lod.CharPx1.ShowIf != null && !Lod.CharPx1.ShowIf()
                     && Lod.CharPx2.ShowIf != null && !Lod.CharPx2.ShowIf(),
          "character LOD sub-options hide when lod.chars is off");
        check.Expect(CharacterLevel(1f, 60f, 540f, isPlayer: false) == 0
                     && CullThresholds().CharLodPx1 == 0f && CullThresholds().CharLodPx2 == 0f,
          "lod.chars=0 keeps all characters at full detail");
        if (Lod.G.Master != null) Lod.G.Master.V = false;
        check.Expect(CullThresholds().LodPx1 == 0f && CullThresholds().CharLodPx1 == 0f,
          "lod.enabled=0 zeros both world and character cull thresholds");
        if (Lod.G.Master != null) Lod.G.Master.V = sMaster;
        Lod.Px1.V = sPx1; Lod.Px2.V = sPx2; Lod.Bias.V = sBias;
        Lod.Chars.V = sChars; Lod.PlayerFull.V = sPlayerFull; Lod.CharPx1.V = sCharPx1; Lod.CharPx2.V = sCharPx2;

        log.Info(check.Ok ? "MeshLod.SelfCheck: passed" : "MeshLod.SelfCheck: FAILED");
        return check.Ok;
    }
}
