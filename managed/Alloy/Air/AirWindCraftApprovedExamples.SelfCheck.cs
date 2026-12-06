using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using static CX.Alloy.AirFixture;
using static CX.Alloy.MistFixture;

namespace CX.Alloy;

/// <summary>Approved examples for the upgraded aesthetic air engine: travelling breathing wind waves, nearest-16 lamp
/// selection, hardware-rasterized 5-kind particles (including excluded skitter leaves), slope-hugging &amp; wall-deflecting
/// curling wind ribbons, 32^3 Rg8 noise, and packed half-float flow velocities.</summary>
internal static class AirWindCraftApprovedExamples
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AirWindCraftApprovedExamples.SelfCheck");
        using AirFixture.Switches switches = AirFixture.Switches.Force();

        WindWaveBreathing(check);
        NearestLampsSelected(check);
        InteriorWallAndVoidContainment(check);
        InteriorVolumetricFogAndReactiveContracts(check);
        SteepSlopeAndSheerCliffStability(check);
        SkyAndHorizonContinuity(check);
        FloatingChasmWalkmeshPruned(check);
        AreaBorderContinuation(check);
        ElevationNoPopIn(check);
        ShockwaveAndWakes(check);
        WiderTallerContinuousParticleCoverage(check);
        AllFiveParticleKinds(check);
        RibbonsSlopeAndWalls(check);
        NoiseRg8AndFlowPack(check);

        log.Info(check.Ok ? "AirWindCraftApprovedExamples.SelfCheck: passed" : "AirWindCraftApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void WindWaveBreathing(Checker check)
    {
        Lay(Flat(), Vector3.Zero, true, 0f);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Go(4f, Strong);
        Vector4 g1 = AirScene.GustUniform;
        check.Expect(g1.W > 0.05f && !AirScene.Front.Live,
            $"steady outdoor wind drives wave amp {g1.W:F3} without latching Front.Live={AirScene.Front.Live}");
        float phase1 = g1.Z;
        Go(0.5f, Strong);
        Vector4 g2 = AirScene.GustUniform;
        Vector4 gp = AirScene.GustPrevUniform;
        check.Expect(g2.Z != phase1 && gp.Z != g2.Z,
            $"wave phase advances across frames ({phase1:F3} -> {gp.Z:F3} -> {g2.Z:F3})");

        Lay(Room(), Vector3.Zero, true, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        Go(2f, Strong);
        check.Expect(AirScene.GustUniform.W == 0f, $"indoors holds wind wave at zero (got {AirScene.GustUniform.W:F3})");
    }

    private static void NearestLampsSelected(Checker check)
    {
        List<Tile> hall = Ground(40f, 1f, (_, _) => 0f, (x, y) => MathF.Abs(x) < 25f && MathF.Abs(y) < 25f ? Stone : Nonwalk);
        Lay(hall, Vector3.Zero, true, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        const int total = 24;
        var posRange = new Vector4[total];
        var isStatic = new bool[total];
        for (int i = 0; i < total; i++)
        {
            isStatic[i] = true;
            // First 8 lights sit far away (40..75 m), last 16 sit close around the player (1..16 m).
            float dist = i < 8 ? 40f + i * 5f : i - 7f;
            posRange[i] = new Vector4(dist, 0f, 1.5f, LampReach);
        }
        AirScene.Lamps(posRange, isStatic, total);
        ReadOnlySpan<AirParticle> motes = AirScene.Particles(AirLayer.Motes);
        check.Expect(motes.Length == AirScene.MaxMotes,
            $"nearest-16 fills {motes.Length} motes up to MaxMotes={AirScene.MaxMotes}");
        int nearMotes = 0;
        foreach (ref readonly AirParticle m in motes)
            if (m.Pos.X < 25f) nearMotes++;
        check.Expect(nearMotes == AirScene.MaxMotes,
            $"all {nearMotes}/{motes.Length} motes belong to the 16 nearest static lamps rather than distant slot-0 lamps");
    }

    private static void InteriorWallAndVoidContainment(Checker check)
    {
        // Lamp right beside room wall with large reach: motes must stay strictly inside walkable floor & below wall height.
        Lay(Room(), Vector3.Zero, true, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        AirScene.Lamp(new Vector3(RoomHalf - 0.5f, 0f, 2.0f), 10f);
        Go(1.5f, Strong);
        ReadOnlySpan<AirParticle> wallMotes = AirScene.Particles(AirLayer.Motes);
        bool allInsideFloor = wallMotes.Length > 0;
        foreach (ref readonly AirParticle m in wallMotes)
            if (MathF.Abs(m.Pos.X) >= RoomHalf || MathF.Abs(m.Pos.Y) >= RoomHalf || m.Pos.Z > 4.0f)
                allInsideFloor = false;
        check.Expect(allInsideFloor,
            $"interior wall-adjacent lamp keeps all {wallMotes.Length} motes inside walkable room and <= 4.0 m height");

        // Lamp deep inside solid unwalkable wall / empty void seeds zero motes.
        Lay(Room(), Vector3.Zero, true, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        AirScene.Lamp(new Vector3(15f, 0f, 2f), LampReach);
        Go(0.5f, Vector2.Zero);
        check.Expect(AirScene.Particles(AirLayer.Motes).Length == 0,
            $"lamp deep in interior wall/void holds 0 motes (got {AirScene.Particles(AirLayer.Motes).Length})");

        // Concave interior wall corner: dust stops cleanly inside Nonwalk cells rather than bleeding across boundary.
        List<Tile> lRoom = Ground(20f, 1f, (_, _) => 0f,
            (x, y) => MathF.Abs(x) < RoomHalf && MathF.Abs(y) < RoomHalf && !(x >= 4f && y >= 4f) ? Stone : Nonwalk);
        Lay(lRoom, Vector3.Zero, true, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        Go(3f, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, 0f);
        float wallDust = f.At(new Vector3(4.15f, 4.15f, 0.1f), 0f).Dust;
        float floorDust = f.At(new Vector3(3.5f, 3.5f, 0.1f), 0f).Dust;
        check.Expect(wallDust == 0f && floorDust > 0f,
            $"interior wall cell has zero dust ({wallDust:F4}) while adjacent floor has dust ({floorDust:F4})");
    }

    private static void InteriorVolumetricFogAndReactiveContracts(Checker check)
    {
        string partFs = ShaderSource.Get(AirScene.PartFs + ".glsl");
        check.Expect(!partFs.Contains("rawD <= 0.0", StringComparison.Ordinal),
            "interior dust motes do not discard against bare-sky volumetric fog depth");
        string dustCs = ShaderSource.Get(AirScene.ShdCs + ".glsl");
        check.Expect(!dustCs.Contains("uAirFrame", StringComparison.Ordinal)
                  && !dustCs.Contains("uAirPrev", StringComparison.Ordinal)
                  && !dustCs.Contains("CxAirJitter", StringComparison.Ordinal)
                  && dustCs.Contains("dot(p00.xy, dir.xy)", StringComparison.Ordinal)
                  && dustCs.Contains("subDl", StringComparison.Ordinal),
            "dust march uses deterministic sub-stepped on-ray midpoints and slope-aware height spans without jitter lattice or temporal history");
        string upFs = ShaderSource.Get(AirScene.DustUpFs + ".glsl");
        int mainAt = upFs.IndexOf("void main()", StringComparison.Ordinal);
        int depthAt = mainAt >= 0 ? upFs.IndexOf("texelFetch(uGbDepth", mainAt, StringComparison.Ordinal) : -1;
        int retAt = mainAt >= 0 ? upFs.IndexOf("return;", mainAt, StringComparison.Ordinal) : -1;
        check.Expect(!upFs.Contains("fragReact", StringComparison.Ordinal)
                  && upFs.Contains("CxAirUpBlock", StringComparison.Ordinal)
                  && upFs.Contains("CxAirUp3x3", StringComparison.Ordinal)
                  && upFs.Contains("for (int dy = -1; dy <= 1; dy++)", StringComparison.Ordinal)
                  && upFs.Contains("exp(-rb * 40.0)", StringComparison.Ordinal)
                  && depthAt > mainAt && (retAt < 0 || depthAt < retAt)
                  && !upFs.Contains("uAirIndoors", StringComparison.Ordinal),
            "dust upsample uses inner 2x2 block depth, full 3x3 silhouette fallback, depth-gated fast path, no reactive mask overwrite, and no interior vfog cull");
    }

    private static void SteepSlopeAndSheerCliffStability(Checker check)
    {
        float rise = MathF.Sqrt(3f);
        List<Tile> ridge = Ground(40f, 1f, (x, _) => MathF.Max(-10f, -rise * MathF.Abs(x)), (_, _) => Stone);
        Enter(Crypt, ridge, 10f, night: false);
        Go(3f, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, 0f);
        var cryptLight = new AirDustMarch.Shine(new Vector3(0.03f, 0.03f, 0.04f), Vector3.Zero);
        var eye = new Vector3(-24f, 0.5f, -1.5f);
        float k0 = f.March(eye, new Vector3(36f, 0.5f, -0.5f), cryptLight, ReadOnlySpan<AirDustMarch.Point>.Empty, 0f).Keep;
        float k1 = f.March(eye, new Vector3(36f, 0.5f, -0.5f), cryptLight, ReadOnlySpan<AirDustMarch.Point>.Empty, 0.5f).Keep;
        float lo = 1f, maxStep = 0f, prev = float.NaN;
        for (float z = -1.5f; z <= 2.5f + 1e-3f; z += 0.2f)
        {
            float keep = f.March(eye, new Vector3(36f, 0.5f, z), cryptLight, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
            lo = MathF.Min(lo, keep);
            if (!float.IsNaN(prev)) maxStep = MathF.Max(maxStep, MathF.Abs(keep - prev));
            prev = keep;
        }
        check.Expect(lo < 1f && MathF.Abs(k0 - k1) < 1e-6f && maxStep <= 0.05f,
            $"60-deg ridge grazing sweep shows dust (min keep {lo:P1}), zero jitter spread ({MathF.Abs(k0 - k1):E1}), and smooth angle steps (max {maxStep:P2})");

        List<Tile> sheer = Ground(20f, 1f, (x, _) => x <= 5f ? 0f : x >= 6f ? -12f : -12f * (x - 5f), (_, _) => Stone);
        Lay(sheer, Vector3.Zero, false, 0f);
        float plateau = GroundMist.FloorAt(4.5f, 0.5f);
        float wall = GroundMist.FloorAt(5.5f, 0.5f);
        float chasm = GroundMist.FloorAt(6.5f, 0.5f);
        check.Expect(plateau == 0f && float.IsNaN(wall) && chasm == -12f,
            $"sheer >76-deg cliff face produces NaN floor ({wall}) while plateau ({plateau}) and chasm ({chasm}) remain floored");

        List<Tile> deepChasm = Ground(20f, 1f, (x, _) => x <= 4f ? 1f : x >= 5f ? -2.4f : 1f - 3.4f * (x - 4f),
            (x, _) => x <= 4f ? Stone : DeepWater);
        Lay(deepChasm, new Vector3(0f, 0f, 1f), false, 0f);
        float topFloor = GroundMist.FloorAt(3.5f, 0.5f);
        float bankFloor = GroundMist.FloorAt(4.5f, 0.5f);
        float pitFloor = GroundMist.FloorAt(5.5f, 0.5f);
        check.Expect(topFloor == 1f && float.IsNaN(bankFloor) && pitFloor == -2.4f,
            $"steep DeepWater chasm wall is skipped ({bankFloor}) while stone ledge ({topFloor}) and flat DeepWater bottom ({pitFloor}) floor normally");

        List<Tile> lip = Ground(40f, 1f, (x, _) => x < 0f ? rise * x : 0f, (_, _) => Stone);
        Enter(Crypt, lip, 0f, night: false);
        Go(3f, Vector2.Zero);
        gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        f = new AirDustMarch.Field(Sent, 0f);
        float joinedAbove = f.At(new Vector3(0.35f, 0.5f, 0.55f), 0f).Dust;
        float joinedOn = f.At(new Vector3(0.35f, 0.5f, 0.1f), 0f).Dust;
        check.Expect(joinedAbove == 0f && joinedOn > 0f,
            $"convex 60-deg lip lays 0 dust at 0.55 m above plateau ({joinedAbove:F4}) while plateau surface holds dust ({joinedOn:F4})");

        List<Tile> corner = Ground(40f, 1f, (x, y) => y >= 1f ? -5f : (x < 0f ? rise * x : 0f), (_, _) => Stone);
        Enter(Crypt, corner, 0f, night: false);
        Go(3f, Vector2.Zero);
        gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        f = new AirDustMarch.Field(Sent, 0f);
        float cornerAbove = f.At(new Vector3(0.35f, -0.45f, 0.55f), 0f).Dust;
        float cornerOn = f.At(new Vector3(0.35f, -0.45f, 0.1f), 0f).Dust;
        float cornerOverCliff = f.At(new Vector3(0.35f, 0.1f, 0.55f), 0f).Dust;
        check.Expect(cornerAbove == 0f && cornerOn > 0f && cornerOverCliff == 0f,
            $"unjoined 60-deg ledge corner lays 0 dust at 0.55 m above plateau ({cornerAbove:F4}) and over sheer cliff ({cornerOverCliff:F4}) while plateau holds dust ({cornerOn:F4})");
    }

    private static void FloatingChasmWalkmeshPruned(Checker check)
    {
        // Case 1: Ledge x in [-10, -2] at Z=0, Nonwalk rim [-2, -1], and floating chasm island x in [-1, 8] at Z=0
        // sitting 7.5 m above a visual pit at Z=-7.5, with one sloping chasm rock wall crossing Z=0 along [7, 8].
        List<Tile> tiles = Ground(20f, 1f, (_, _) => 0f,
            (x, _) => x >= -2f && x < -1f ? Nonwalk : x <= 8f ? Stone : Nonwalk);
        GroundMist.Reset();
        foreach (Tile t in tiles) GroundMist.TakeWalk(t.Mesh, t.World);
        var visPos = new List<Vector3>();
        var visIdx = new List<uint>();
        AddVisQuad(visPos, visIdx, new(-20f, -20f, 0f), new(-2f, -20f, 0f), new(-2f, 20f, 0f), new(-20f, 20f, 0f));
        AddVisQuad(visPos, visIdx, new(-2f, -20f, -7.5f), new(20f, -20f, -7.5f), new(20f, 20f, -7.5f), new(-2f, 20f, -7.5f));
        AddVisQuad(visPos, visIdx, new(7f, -20f, -2f), new(8f, -20f, 1f), new(8f, 20f, 1f), new(7f, 20f, -2f));
        GroundMist.TakeVisual(new MeshDef { Positions = visPos.ToArray(), Indices = visIdx.ToArray() }, Matrix4x4.Identity);
        GroundMist.Follow(new Vector3(-5f, 0.5f, 0f));
        GroundMist.AreaFog(false, 0f);
        AirScene.Enter(Crypt, night: false, indoors: true);
        Go(3f, Vector2.Zero);

        float ledgeFloor = GroundMist.FloorAt(-5.5f, 0.5f);
        float chasmCenter = GroundMist.FloorAt(2.5f, 0.5f);
        float chasmRimWall = GroundMist.FloorAt(7.5f, 0.5f);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var field = new AirDustMarch.Field(Sent, 0f);
        float ledgeDust = field.At(new Vector3(-5.5f, 0.5f, 0.1f), -1f).Dust;
        float chasmDust = field.At(new Vector3(2.5f, 0.5f, 0.1f), -1f).Dust;
        float wallGrazeDust = field.At(new Vector3(7.5f, 0.5f, 0.1f), -1f).Dust;
        check.Expect(ledgeFloor == 0f && float.IsNaN(chasmCenter) && float.IsNaN(chasmRimWall)
                  && ledgeDust > 0f && chasmDust == 0f && wallGrazeDust == 0f,
            $"floating chasm walkmesh & grazed rock wall pruned (ledge={ledgeFloor}/{ledgeDust:F4}, center={chasmCenter}/{chasmDust:F4}, rim={chasmRimWall}/{wallGrazeDust:F4})");

        // Case 2: Visually-backed 60-deg ramp and deep water bed under overhead water surface keep their floors.
        float rise = MathF.Sqrt(3f);
        float toeX = -4f / rise;
        List<Tile> rampAndPool = Ground(20f, 1f, (x, _) => x < 0f ? MathF.Max(-4f, rise * x) : -1.5f,
            (x, _) => x < 0f ? Stone : MistFixture.Water);
        GroundMist.Reset();
        foreach (Tile t in rampAndPool) GroundMist.TakeWalk(t.Mesh, t.World);
        var rpPos = new List<Vector3>();
        var rpIdx = new List<uint>();
        AddVisQuad(rpPos, rpIdx, new(-20f, -20f, -4f), new(toeX, -20f, -4f), new(toeX, 20f, -4f), new(-20f, 20f, -4f));
        AddVisQuad(rpPos, rpIdx, new(toeX, -20f, -4f), new(0f, -20f, 0f), new(0f, 20f, 0f), new(toeX, 20f, -4f));
        AddVisQuad(rpPos, rpIdx, new(0f, -20f, 0f), new(20f, -20f, 0f), new(20f, 20f, 0f), new(0f, 20f, 0f));
        GroundMist.TakeVisual(new MeshDef { Positions = rpPos.ToArray(), Indices = rpIdx.ToArray() }, Matrix4x4.Identity);
        GroundMist.Follow(new Vector3(0f, 0.5f, 0f));
        float rampFloor = GroundMist.FloorAt(-1.5f, 0.5f);
        float bedFloor = GroundMist.FloorAt(3.5f, 0.5f);
        check.Expect(!float.IsNaN(rampFloor) && bedFloor == -1.5f,
            $"visually-backed 60-deg ramp ({rampFloor:F2}) and water bed under water plane ({bedFloor:F2}) keep their floors");

        // Case 3: Live SceneDb visual part scan (GroundMist.Frame) prunes unbacked chasm tiles end-to-end.
        try
        {
            DbId scene = HitTestCheck.Fixture.NewScene();
            foreach (Tile t in tiles)
            {
                DbId wo = HitTestCheck.Fixture.Obj(scene, "chasmwok", 0, true, ObjFlag.Static, t.Mesh);
                int wp = SceneDb.ObjPartFirst[wo.Index];
                SceneDb.PartKindOf[wp] = PartKind.Aabb;
                SceneDb.PartMeshDef[wp] = t.Mesh;
                SceneDb.PartWorld[wp] = t.World;
            }
            var liveVisMesh = new MeshDef { Positions = visPos.ToArray(), Indices = visIdx.ToArray() };
            DbId vo = HitTestCheck.Fixture.Obj(scene, "chasmvis", 0, true, ObjFlag.Tile | ObjFlag.Static, liveVisMesh);
            int vp = SceneDb.ObjPartFirst[vo.Index];
            SceneDb.PartKindOf[vp] = PartKind.Mesh;
            SceneDb.PartMerged[vp] = false;
            SceneDb.PartMtl[vp] = new PartMaterial { Render = true, Beaming = false };
            SceneDb.PartMeshDef[vp] = liveVisMesh;
            SceneDb.PartWorld[vp] = Matrix4x4.Identity;
            SceneDb.ObjVisible[vo.Index] = true;

            GroundMist.Reset();
            GroundMist.Frame(scene, 1, new Vector3(-5f, 0.5f, 0f), false, 0f, Frame, Vector2.Zero, interior: true);
            float liveLedge = GroundMist.FloorAt(-5.5f, 0.5f);
            float liveChasm = GroundMist.FloorAt(2.5f, 0.5f);
            check.Expect(liveLedge == 0f && float.IsNaN(liveChasm),
                $"live SceneDb Frame scan keeps backed ledge ({liveLedge}) and prunes unbacked chasm ({liveChasm})");
        }
        finally
        {
            HitTestCheck.Fixture.Tear();
            GroundMist.Reset();
            AirScene.Reset();
        }

        static void AddVisQuad(List<Vector3> pos, List<uint> idx, Vector3 a, Vector3 b, Vector3 c, Vector3 d)
        {
            uint v = (uint)pos.Count;
            pos.Add(a); pos.Add(b); pos.Add(c); pos.Add(d);
            idx.Add(v); idx.Add(v + 1); idx.Add(v + 2);
            idx.Add(v); idx.Add(v + 2); idx.Add(v + 3);
        }
    }

    private static void AreaBorderContinuation(Checker check)
    {
        var allocatedTiles = new List<DbId>();
        try
        {
            DbId scene = HitTestCheck.Fixture.NewScene();
            for (int ty = 0; ty < 2; ty++)
                for (int tx = 0; tx < 2; tx++)
                    allocatedTiles.Add(AllocTile(scene, tx, ty, border: false, blank: false));
            DbId borderTile = AllocTile(scene, 2, 0, border: true, blank: false);
            allocatedTiles.Add(borderTile);

            List<Tile> interiorTiles = Ground(10f, 1f, (_, _) => 0f,
                (_, y) => y < -5f ? Nonwalk : y < 2f ? Stone : MistFixture.Water);
            Matrix4x4 shift = Matrix4x4.CreateTranslation(10f, 10f, 0f);
            foreach (Tile t in interiorTiles)
            {
                Matrix4x4 world = t.World * shift;
                DbId o = HitTestCheck.Fixture.Obj(scene, "mistwok", 0, true, ObjFlag.Static, t.Mesh);
                int p = SceneDb.ObjPartFirst[o.Index];
                SceneDb.PartKindOf[p] = PartKind.Aabb;
                SceneDb.PartMeshDef[p] = t.Mesh;
                SceneDb.PartWorld[p] = world;
            }

            GroundMist.Reset();
            GroundMist.Frame(scene, 1, new Vector3(15f, 10f, 0f), false, 0f, Frame, Vector2.Zero, interior: true);
            float borderStone = GroundMist.FloorAt(25.5f, 8.5f);
            bool borderWet = GroundMist.WetAt(25.5f, 16.5f);
            float borderWall = GroundMist.FloorAt(25.5f, 2.5f);
            check.Expect(borderStone == 0f && borderWet && float.IsNaN(borderWall),
                $"non-blank border extends stone ({borderStone}) and water ({borderWet}) past x=20 while walled perimeter stays NaN ({borderWall})");

            AirScene.Enter(Crypt, night: false, indoors: true);
            Go(3f, Vector2.Zero);
            int gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var f = new AirDustMarch.Field(Sent, 0f);
            float dIn = f.At(new Vector3(19.5f, 8.5f, 0.1f), 0f).Dust;
            float dOut = f.At(new Vector3(24.5f, 8.5f, 0.1f), 0f).Dust;
            check.Expect(dIn > 0f && dOut > 0f && MathF.Abs(dIn - dOut) <= 0.1f * dIn,
                $"crypt dust continues seamlessly past area border (inside={dIn:F4}, outside={dOut:F4})");

            AirScene.Enter(Forest, night: false, indoors: false);
            AirScene.Trunk(new Vector2(17.5f, 7.5f));
            GroundMist.Follow(new Vector3(15f, 10f, 1.5f));
            Go(3f, Vector2.Zero);
            float hazeOut = AirScene.Density(AirLayer.Haze, new Vector3(24.5f, 8.5f, 1.0f));
            check.Expect(hazeOut > 0f, $"forest haze continues beyond area border onto border terrain ({hazeOut:F5})");

            SceneDb.TileBlank[borderTile.Index] = true;
            GroundMist.Reset();
            GroundMist.Frame(scene, 2, new Vector3(15f, 10f, 0f), false, 0f, Frame, Vector2.Zero, interior: true);
            float blankBorder = GroundMist.FloorAt(25.5f, 8.5f);
            check.Expect(float.IsNaN(blankBorder), $"blank-bordered interior keeps outside border unfloored ({blankBorder})");
        }
        finally
        {
            foreach (DbId tid in allocatedTiles)
            {
                int idx = tid.Index;
                SceneDb.TileIsBorder[idx] = false;
                SceneDb.TileBlank[idx] = false;
                SceneDb.TileFogged[idx] = false;
                SceneDb.TileScene[idx] = default;
                SceneDb.Tiles.Free(tid);
            }
            HitTestCheck.Fixture.Tear();
            GroundMist.Reset();
            AirScene.Reset();
        }

        static DbId AllocTile(DbId scene, int gx, int gy, bool border, bool blank)
        {
            DbId id = SceneDb.Tiles.Alloc();
            int t = id.Index;
            SceneDb.TileScene[t] = scene;
            SceneDb.TileGridX[t] = gx;
            SceneDb.TileGridY[t] = gy;
            SceneDb.TileIsBorder[t] = border;
            SceneDb.TileBlank[t] = blank;
            SceneDb.TileFogged[t] = false;
            return id;
        }
    }

    private static void WiderTallerContinuousParticleCoverage(Checker check)
    {
        Enter(Meadow, Flat(), 0f, night: false);
        Go(2f, Vector2.Zero);
        Span<AirPartRec> buf = stackalloc AirPartRec[AirScene.MaxPackedParts];
        int n0 = AirScene.PackAllParticles(buf);
        int pollenCount = 0;
        float maxRad = 0f, maxZ = 0f;
        for (int i = 0; i < n0; i++)
        {
            int k = (int)MathF.Round(buf[i].VelKind.W);
            if (k != 1 && k != 2) continue;
            pollenCount++;
            maxRad = MathF.Max(maxRad, new Vector2(buf[i].PosSize.X, buf[i].PosSize.Y).Length());
            maxZ = MathF.Max(maxZ, buf[i].PosSize.Z);
        }
        check.Expect(pollenCount > 100 && pollenCount < 550 && maxRad > 16f && maxRad <= 22.01f && maxZ > 5.0f,
            $"meadow pollen/fluff covers wide & tall softly (count={pollenCount}, maxRad={maxRad:F2}m, maxZ={maxZ:F2}m)");

        GroundMist.Follow(new Vector3(8f, 0f, 0f));
        Go(0.5f, Vector2.Zero);
        int n1 = AirScene.PackAllParticles(buf);
        float sumX = 0f;
        int movedCount = 0;
        for (int i = 0; i < n1; i++)
        {
            int k = (int)MathF.Round(buf[i].VelKind.W);
            if (k != 1 && k != 2) continue;
            sumX += buf[i].PosSize.X;
            movedCount++;
        }
        float centroidX = movedCount > 0 ? sumX / movedCount : 0f;
        check.Expect(movedCount > 100 && centroidX > 6.0f,
            $"sub-snap 8 m movement recentered pollen continuously (count={movedCount}, centroidX={centroidX:F2}m)");
    }

    private static void AllFiveParticleKinds(Checker check)
    {
        // Indoor crypt with lamp -> kind 0 (fine matte dust specks, not glowing yellow fireflies)
        EnterWith(Crypt, Room(), 0f, night: false, trunks: false, lamp: true);
        Go(1.5f, Vector2.Zero);
        Span<AirPartRec> buf = stackalloc AirPartRec[AirScene.MaxPackedParts];
        int nCrypt = AirScene.PackAllParticles(buf);
        bool hasMote = false, fineDust = true, neutralTint = true;
        for (int i = 0; i < nCrypt; i++)
            if ((int)MathF.Round(buf[i].VelKind.W) == 0)
            {
                hasMote = true;
                if (buf[i].PosSize.W > 0.025f) fineDust = false;
                Vector4 t = buf[i].TintAlpha;
                if (t.X > 0.82f || MathF.Abs(t.X - t.Z) > 0.14f) neutralTint = false;
            }
        check.Expect(hasMote && fineDust && neutralTint,
            $"crypt lamp packs kind 0 fine neutral dust specks (packed={nCrypt}, fine={fineDust}, neutral={neutralTint})");

        // Windy meadow + grove -> kind 1 (pollen), 2 (fluff), 3 (leaves + skitter), 4 (spindrift)
        List<Tile> field = Flat();
        Lay(field, Vector3.Zero, true, 0f);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Go(2f, Strong);
        int nMeadow = AirScene.PackAllParticles(buf);
        bool hasPollen = false, hasFluff = false, hasDrift = false;
        for (int i = 0; i < nMeadow; i++)
        {
            int k = (int)MathF.Round(buf[i].VelKind.W);
            if (k == 1) hasPollen = true;
            else if (k == 2) hasFluff = true;
            else if (k == 4) hasDrift = true;
        }
        check.Expect(hasPollen && hasFluff && hasDrift,
            $"windy meadow packs pollen={hasPollen}, fluff={hasFluff}, spindrift={hasDrift} (total={nMeadow})");

        EnterWith(Forest, field, 0f, night: false, trunks: true, lamp: false);
        Go(4f, Strong);
        int aloftBefore = AirScene.Particles(AirLayer.Leaves).Length;
        int nForest = AirScene.PackAllParticles(buf);
        int packedLeaves = 0;
        for (int i = 0; i < nForest; i++)
            if ((int)MathF.Round(buf[i].VelKind.W) == 3) packedLeaves++;
        check.Expect(AirScene.HasSkitter && packedLeaves > aloftBefore,
            $"windy forest packs {packedLeaves} leaves (aloft={aloftBefore}, skitter={packedLeaves - aloftBefore}) while Particles(Leaves) stays strictly aloft");
    }

    private static void RibbonsSlopeAndWalls(Checker check)
    {
        // Sloped terrain with walls outside |x|,|y| >= 12
        List<Tile> canyon = Ground(24f, 1f, (x, y) => 0.25f * x + 0.1f * y, (x, y) => MathF.Abs(x) < 12f && MathF.Abs(y) < 12f ? Stone : Nonwalk);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Lay(canyon, Vector3.Zero, true, 0f);
        AirScene.Enter(Meadow, night: false, indoors: false);
        Go(4f, Strong);

        check.Expect(AirScene.HasRibbons, "outdoors in wind has active ribbons");
        Span<AirRibbonSeg> segs = stackalloc AirRibbonSeg[AirScene.MaxRibbonSegs];
        int ribCount = AirScene.PackRibbons(segs);
        check.Expect(ribCount > 0, $"packed {ribCount} live ribbons");
        bool validTan = ribCount > 0, stayedInWalls = true, gossamerAlpha = true;
        for (int r = 0; r < ribCount; r++)
        {
            for (int k = 0; k < AirScene.RibbonSegs; k++)
            {
                AirRibbonSeg seg = segs[r * AirScene.RibbonSegs + k];
                var tan = new Vector3(seg.TanAlpha.X, seg.TanAlpha.Y, seg.TanAlpha.Z);
                if (tan.LengthSquared() < 0.9f || float.IsNaN(tan.X)) validTan = false;
                if (seg.TanAlpha.W > 0.13f) gossamerAlpha = false;
                if (k == 0 && (MathF.Abs(seg.PosWidth.X) >= 12.2f || MathF.Abs(seg.PosWidth.Y) >= 12.2f))
                    stayedInWalls = false;
            }
        }
        check.Expect(validTan && stayedInWalls && gossamerAlpha,
            $"ribbon heads stay off walls={stayedInWalls} with unit tangents={validTan} and gossamer alpha={gossamerAlpha}");

        AirScene.Enter(Crypt, night: false, indoors: true);
        Go(2f, Strong);
        check.Expect(!AirScene.HasRibbons, "indoors disables wind ribbons");
    }

    private static void NoiseRg8AndFlowPack(Checker check)
    {
        check.Expect(AirNoise.Bytes.Length == 32 * 32 * 32 && AirNoise.RgBytes.Length == 32 * 32 * 32 * 2,
            $"AirNoise 32^3 Rg8 sizes: R={AirNoise.Bytes.Length}, RG={AirNoise.RgBytes.Length}");
        float r0 = AirNoise.Sample(0.23f, 0.41f, 0.67f);
        float rWrap = AirNoise.Sample(1.23f, 2.41f, -0.33f);
        float g0 = AirNoise.SampleWarp(0.23f, 0.41f, 0.67f);
        check.Expect(MathF.Abs(r0 - rWrap) < 1e-4f && MathF.Abs(r0 - g0) > 1e-4f,
            $"AirNoise wraps smoothly ({r0:F4} vs {rWrap:F4}) and R/G warp channels are distinct (G={g0:F4})");

        List<Tile> quay = Quay();
        Enter(WetMeadow, quay, 0f, true);
        GroundMist.Place(new Vector3(4f, 0f, 0f), 6f, 1f);
        GroundMist.Blast(new Vector3(1f, 0f, 0f), 5f);
        GroundMist.Step(Frame, Strong);
        var packed = new byte[GroundMist.PackedBytes];
        int gen = int.MinValue;
        int bytes = GroundMist.Pack(ref gen, packed);
        check.Expect(bytes == GroundMist.PackedBytes, "GroundMist.Pack keeps exact PackedBytes size");
        Span<Vector4> planes = MemoryMarshal.Cast<byte, Vector4>(packed.AsSpan(GroundMist.PlanesAt, GroundMist.Side * GroundMist.Side * 16));
        int ox = MemoryMarshal.Read<int>(packed); // just check non-zero packed Half2x16 velocities exist
        bool anyFlow = false;
        for (int i = 0; i < planes.Length; i++)
        {
            uint bits = BitConverter.SingleToUInt32Bits(planes[i].W);
            float vx = (float)BitConverter.UInt16BitsToHalf((ushort)(bits & 0xFFFF));
            float vy = (float)BitConverter.UInt16BitsToHalf((ushort)(bits >> 16));
            if (MathF.Abs(vx) > 0.05f || MathF.Abs(vy) > 0.05f) { anyFlow = true; break; }
        }
        _ = ox;
        check.Expect(anyFlow, "GroundMist.Pack round-trips non-zero Half2x16 flow velocity in planes[c].w");
    }

    private static void ElevationNoPopIn(Checker check)
    {
        try
        {
            List<Tile> terrain = Ground(20f, 1f,
                (x, y) => x < 0f ? 0f : x < 5f ? x : (x >= 8f && x < 12f && y >= 4f && y < 8f) ? 4f : 5f,
                (x, y) => x < 15f ? ((x >= 8f && x < 12f && y >= 4f && y < 8f) ? MistFixture.Water : Stone) : Nonwalk);
            Deck(terrain, -8f, -4f, -4f, 4f, 5f, Stone);
            GroundMist.Reset();
            foreach (Tile t in terrain) GroundMist.TakeWalk(t.Mesh, t.World);
            var waterMesh = new MeshDef
            {
                Positions = new[] { new Vector3(8f, 4f, 4.8f), new Vector3(12f, 4f, 4.8f), new Vector3(12f, 8f, 4.8f), new Vector3(8f, 8f, 4.8f) },
                Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
            };
            GroundMist.TakeWater(waterMesh, Matrix4x4.Identity);
            GroundMist.Follow(new Vector3(-2f, 0f, 0f));
            GroundMist.AreaFog(false, 0f);
            AirScene.Enter(Crypt, night: false, indoors: true);
            Go(2f, Vector2.Zero);

            float underBridge = GroundMist.FloorAt(-6.5f, 0.5f);
            float plateauAtBottom = GroundMist.FloorAt(6.5f, 0.5f);
            float poolAtBottom = GroundMist.FloorAt(10.5f, 5.5f);
            int gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var field = new AirDustMarch.Field(Sent, 0f);
            float plateauDust = field.At(new Vector3(6.5f, 0.5f, 5.1f), 5.0f).Dust;

            bool plateauContinuous = MathF.Abs(plateauAtBottom - 5f) < 0.05f && plateauDust > 0f;
            float[] rampHeights = { 1.5f, 3.2f, 5.0f };
            for (int i = 0; i < rampHeights.Length; i++)
            {
                float fz = rampHeights[i];
                GroundMist.Follow(new Vector3(fz, 0f, fz));
                float pf = GroundMist.FloorAt(6.5f, 0.5f);
                plateauContinuous &= MathF.Abs(pf - 5f) < 0.05f;
            }
            float onBridge = GroundMist.FloorAt(-6.5f, 0.5f);

            check.Expect(MathF.Abs(underBridge) < 0.05f && MathF.Abs(onBridge - 5f) < 0.05f
                      && MathF.Abs(poolAtBottom - 4.8f) < 0.05f && plateauContinuous,
                $"upper plateau stays continuously floored & dusted while climbing from Z=0..5 (plateau={plateauAtBottom:F2}, dust={plateauDust:F4}, pool={poolAtBottom:F2}, underBridge={underBridge:F2}, onBridge={onBridge:F2})");
        }
        finally
        {
            GroundMist.Reset();
            AirScene.Reset();
        }
    }

    private static void ShockwaveAndWakes(Checker check)
    {
        string wasQuality = Air.Quality.V;
        try
        {
            Lay(Flat(), Vector3.Zero, true, AreaAmount);
            AirScene.Enter(Crypt, night: false, indoors: true);
            Go(1f, Vector2.Zero);

            Span<Vector4> pos = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> param = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> tint = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachA = stackalloc Vector4[AirScene.MaxWaves];
            Span<Vector4> reachB = stackalloc Vector4[AirScene.MaxWaves];

            AirScene.Blast(new Vector3(0f, 0f, 0f), 6f, new Vector3(1f, 0.7f, 0.1f), 1f);
            int c0 = AirScene.PackWaves(pos, param, tint, reachA, reachB);
            float r0 = c0 > 0 ? pos[0].W : 0f, glow0 = c0 > 0 ? tint[0].X : 0f;

            Go(0.25f, Vector2.Zero);
            int c1 = AirScene.PackWaves(pos, param, tint, reachA, reachB);
            float r1 = c1 > 0 ? pos[0].W : 0f, cav1 = c1 > 0 ? param[0].Y : 0f, crest1 = c1 > 0 ? param[0].Z : 0f;

            Go(0.6f, Vector2.Zero);
            int c2 = AirScene.PackWaves(pos, param, tint, reachA, reachB);
            float glow2 = c2 > 0 ? tint[0].X : 0f;

            Go(10f, Vector2.Zero);
            check.Expect(c0 == 1 && c1 == 1 && r1 > r0 && cav1 > 0.5f && crest1 > 0.3f && glow2 < glow0 && AirScene.ActiveWaveCount == 0,
                $"shockwave expands ({r0:F2} -> {r1:F2}), carves (cav={cav1:F2}, crest={crest1:F2}), glow fades ({glow0:F2} -> {glow2:F2}) and retires cleanly (left={AirScene.ActiveWaveCount})");

            // Coalesce multi-emitter detonation & ignore tiny prop pop.
            AirScene.Blast(Vector3.Zero, 8f, new Vector3(1f, 0.6f, 0.1f), 1f);
            Go(0.05f, Vector2.Zero);
            AirScene.Blast(new Vector3(1f, 0.5f, 0f), 11f, new Vector3(1f, 0.8f, 0.2f), 1f);
            AirScene.Blast(new Vector3(12f, 0f, 0f), 0.2f, new Vector3(1f, 0.5f, 0f), 1f);
            int merged = AirScene.PackWaves(pos, param, tint, reachA, reachB);
            check.Expect(merged == 1 && param[0].X > 9f,
                $"multi-emitter detonation coalesces into 1 upgraded wave (count={merged}, targetR={param[0].X:F2}) and 0.2 m prop pop is ignored");

            // Ring buffer capacity cap across 10 spaced detonations.
            for (int i = 0; i < 10; i++)
                AirScene.Blast(new Vector3(-40f + i * 10f, 0f, 0f), 5f, new Vector3(0.4f, 0.8f, 1f), 1f);
            check.Expect(AirScene.ActiveWaveCount == AirScene.MaxWaves,
                $"ring buffer caps concurrent waves at MaxWaves={AirScene.MaxWaves} (got {AirScene.ActiveWaveCount})");

            // Wall-aware 8-sector reach stops at solid wall (x in [2,3]) along +X while remaining open along -X.
            Lay(Ground(40f, 1f, (_, _) => 0f, (x, _) => x >= 2f && x < 3f ? Nonwalk : Stone), Vector3.Zero, true, AreaAmount);
            AirScene.Enter(Crypt, night: false, indoors: true);
            Go(1f, Vector2.Zero);
            AirScene.Blast(Vector3.Zero, 6f, new Vector3(1f, 0.7f, 0.1f), 1f);
            int walled = AirScene.PackWaves(pos, param, tint, reachA, reachB);
            check.Expect(walled == 1 && reachA[0].X < 2.5f && reachB[0].X > 6f,
                $"wall-aware reach clamps +X octant ({reachA[0].X:F2} m) while -X octant stays open ({reachB[0].X:F2} m)");

            // Continuous walker wake merges collinear steps with zero glow, and projectile wake carries warm glow without shockwaves.
            AirScene.Enter(Crypt, night: false, indoors: true);
            Go(1f, Vector2.Zero);
            AirScene.Part(new Vector3(0f, 0f, 0f), new Vector3(0.3f, 0f, 0f));
            AirScene.Part(new Vector3(0.3f, 0f, 0f), new Vector3(0.6f, 0f, 0f));
            Span<Vector4> wStart = stackalloc Vector4[AirScene.MaxWakes];
            Span<Vector4> wEnd = stackalloc Vector4[AirScene.MaxWakes];
            Span<Vector4> wTint = stackalloc Vector4[AirScene.MaxWakes];
            int walkerCount = AirScene.PackWakes(wStart, wEnd, wTint);
            AirScene.ProjectileWake(new Vector3(5f, 0f, 0.5f), new Vector3(6f, 0f, 0.5f), new Vector3(1f, 0.6f, 0.1f));
            int withProj = AirScene.PackWakes(wStart, wEnd, wTint);
            bool projHasGlow = withProj == 2 && wTint[1].X > wTint[1].Y && wTint[1].X > 0.1f;
            check.Expect(walkerCount == 1 && wTint[0].X == 0f && withProj == 2 && projHasGlow && AirScene.ActiveWaveCount == 0,
                $"collinear walker steps merge unlit (wakes={walkerCount}, tintX={wTint[0].X:F2}), projectile adds lit slipstream (wakes={withProj}, waves={AirScene.ActiveWaveCount})");

            Air.Quality.V = Air.Levels[0];
            Go(0.05f, Vector2.Zero);
            check.Expect(AirScene.ActiveWaveCount == 0 && AirScene.ActiveWakeCount == 0,
                $"Air.Quality=low resets waves/wakes (waves={AirScene.ActiveWaveCount}, wakes={AirScene.ActiveWakeCount})");

            string cs = ShaderSource.Get(AirScene.ShdCs + ".glsl");
            check.Expect(cs.Contains("uAirWaveCount", StringComparison.Ordinal)
                      && cs.Contains("uAirWavePos[8]", StringComparison.Ordinal)
                      && cs.Contains("uAirWakeCount", StringComparison.Ordinal)
                      && cs.Contains("vec2 CxAirLayer(", StringComparison.Ordinal),
                "cx_airdust_cs.glsl declares shockwave/wake uniforms and preserves CxAirLayer");
        }
        finally
        {
            Air.Quality.V = wasQuality;
            GroundMist.Reset();
            AirScene.Reset();
        }
    }

    private static void SkyAndHorizonContinuity(Checker check)
    {
        try
        {
            var swamp = new AirLook(AirPlace.Swamp, false, false, false);
            var swampLight = new AirDustMarch.Shine(new Vector3(0.03f, 0.04f, 0.04f), new Vector3(0.25f, 0.30f, 0.28f), Vector3.Normalize(new Vector3(0.4f, 0.3f, 0.85f)));

            // 1. Elevated plateau (z=5) overlooking a lower valley (z=0) and bare sky: rays behind foreground geometry
            // must keep foreground mist rather than snapping to zero via CX_AIR_DROP.
            List<Tile> plateau = Ground(40f, 1f, (_, _) => 0f, (_, _) => Stone);
            Deck(plateau, -10f, -18f, 5f, 18f, 5f, Stone);
            Lay(plateau, new Vector3(0f, 0f, 5f), true, 0f);
            AirScene.Enter(swamp, night: true, indoors: false);
            Go(3f, Vector2.Zero);
            int gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var fFlat = new AirDustMarch.Field(Sent, 0f);

            var eye1 = new Vector3(-1f, 0.5f, 6.0f);
            var surfFg = new Vector3(4.0f, 0.5f, 5.15f);
            Vector3 dir1 = Vector3.Normalize(surfFg - eye1);
            var surfValley = new Vector3(34.2941f, 0.5f, 0f);
            Vector3 surfSky = eye1 + dir1 * 100f;

            (float keepFg, Vector3 addFg) = fFlat.March(eye1, surfFg, swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty);
            (float keepValley, Vector3 addValley) = fFlat.March(eye1, surfValley, swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty);
            (float keepSky, Vector3 addSky) = fFlat.March(eye1, surfSky, swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty, sky: true);
            float lumFg = addFg.X + addFg.Y + addFg.Z;
            float lumValley = addValley.X + addValley.Y + addValley.Z;
            float lumSky = addSky.X + addSky.Y + addSky.Z;
            check.Expect(keepFg < 0.88f && keepValley <= keepFg + 0.02f && keepSky <= keepFg + 0.02f
                      && lumValley >= 0.9f * lumFg && lumSky >= 0.9f * lumFg,
                $"plateau mist stays continuous onto valley & sky (keep fg={keepFg:P1}, valley={keepValley:P1}, sky={keepSky:P1}; lum fg={lumFg:F4}, valley={lumValley:F4}, sky={lumSky:F4})");

            // 2. Downward-pitched view (dir.Z < -0.4) across terrace interior into nearby Nonwalk pit (zero pit-floor mist)
            // keeps full terrace mist even though surf lies well below the terrace floor.
            List<Tile> terrace = Ground(40f, 1f, (_, _) => 0f, (x, _) => x < -10f ? Stone : Nonwalk);
            Deck(terrace, -10f, -18f, 4f, 18f, 5f, MistFixture.Water);
            Lay(terrace, new Vector3(0f, 0f, 5f), true, 0f);
            AirScene.Enter(swamp, night: true, indoors: false);
            Go(3f, Vector2.Zero);
            gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var fTerrace = new AirDustMarch.Field(Sent, 0f);
            var eye2 = new Vector3(-2f, 0.5f, 7.65f);
            var surfTerrace = new Vector3(3.0f, 0.5f, 5.05f);
            var surfPit = new Vector3(12.7115f, 0.5f, 0f);
            float keepTerrace = fTerrace.March(eye2, surfTerrace, swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
            float keepPit = fTerrace.March(eye2, surfPit, swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
            check.Expect(keepTerrace < 0.90f && keepPit <= keepTerrace + 0.02f,
                $"downward view over terrace into nearby pit keeps terrace mist (terrace={keepTerrace:P1}, pit={keepPit:P1})");

            // 3. Narrow 3 m elevated ridge & noisy swamp bank against true sky (64 m ray across multi-level slab, dl ~= 4 m)
            // never suffer phase-aligned holes.
            List<Tile> ridge = Ground(40f, 1f, (_, _) => 0f, (_, _) => Stone);
            Deck(ridge, 6f, -18f, 9f, 18f, 5f, MistFixture.Water);
            Lay(ridge, new Vector3(7f, 0f, 5f), true, 0f);
            AirScene.Enter(swamp, night: true, indoors: false);
            Go(3f, Vector2.Zero);
            gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var fRidgeEven = new AirDustMarch.Field(Sent, 0f);
            float minRidge = 1f, maxRidge = 0f;
            for (int i = 0; i < 16; i++)
            {
                float ex = -i * 0.25f;
                float k = fRidgeEven.March(new Vector3(ex, 0.5f, 5.2f), new Vector3(ex + 100f, 0.5f, 5.2f),
                    swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty, sky: true).Keep;
                minRidge = MathF.Min(minRidge, k);
                maxRidge = MathF.Max(maxRidge, k);
            }
            check.Expect(maxRidge < 0.95f && maxRidge - minRidge <= 0.03f,
                $"narrow 3 m ridge against 64 m sky shows no missed holes (keep {minRidge:P1}..{maxRidge:P1})");

            List<Tile> bank = Ground(40f, 1f, (_, _) => 0f, (_, _) => Stone);
            Deck(bank, 6f, -18f, 12f, 18f, 5f, MistFixture.Water);
            Lay(bank, new Vector3(8f, 0f, 5f), true, 0f);
            AirScene.Enter(swamp, night: true, indoors: false);
            Go(3f, Vector2.Zero);
            gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var fBankNoisy = new AirDustMarch.Field(Sent, 1f);
            float minBank = 1f, maxBank = 0f;
            for (int i = 0; i < 16; i++)
            {
                float ex = -i * 0.25f;
                float k = fBankNoisy.March(new Vector3(ex, 0.5f, 5.25f), new Vector3(ex + 100f, 0.5f, 5.25f),
                    swampLight, ReadOnlySpan<AirDustMarch.Point>.Empty, sky: true).Keep;
                minBank = MathF.Min(minBank, k);
                maxBank = MathF.Max(maxBank, k);
            }
            check.Expect(maxBank < 0.95f && maxBank - minBank <= 0.06f,
                $"noisy 6 m swamp bank against 64 m sky stays smooth (keep {minBank:P1}..{maxBank:P1})");

            // 4. Pit-overhang guard remains intact when looking steeply down past a cliff lip into the pit directly below.
            List<Tile> dropHall = Ground(20f, 2f, (_, _) => -5f, (x, y) => MathF.Abs(x) >= 18f || MathF.Abs(y) >= 18f ? Nonwalk : Stone);
            Deck(dropHall, -18f, -18f, 0.7f, 18f, 0f, Stone);
            Enter(Crypt, dropHall, 0f, night: false);
            Go(3f, Vector2.Zero);
            gen = int.MinValue;
            GroundMist.Pack(ref gen, Sent);
            var fDrop = new AirDustMarch.Field(Sent, 0f);
            float dropOver = fDrop.At(new Vector3(0.85f, 0.5f, 0.1f), -5f).Dust;
            float dropOnDeck = fDrop.At(new Vector3(0.3f, 0.5f, 0.05f), 0f).Dust;
            float dropMarchKeep = fDrop.March(new Vector3(0.85f, 0.5f, 2f), new Vector3(0.85f, 0.5f, -2.5f),
                new AirDustMarch.Shine(new Vector3(0.03f, 0.03f, 0.04f), Vector3.Zero),
                ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
            check.Expect(dropOver == 0f && dropOnDeck > 0f && dropMarchKeep == 1f,
                $"pit-overhang suppression stays intact (at={dropOver:F4}, deck={dropOnDeck:F4}, marchKeep={dropMarchKeep:F4})");
        }
        finally
        {
            GroundMist.Reset();
            AirScene.Reset();
        }
    }
}
