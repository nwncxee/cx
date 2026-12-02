using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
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
        check.Expect(upFs.Contains("out float fragReact;", StringComparison.Ordinal)
                  && upFs.Contains("fragReact = CxReactiveAlpha(0.65 * smoothstep(0.10, 0.55, cov));", StringComparison.Ordinal)
                  && upFs.Contains("CxAirUp3x3", StringComparison.Ordinal)
                  && !upFs.Contains("uAirIndoors", StringComparison.Ordinal),
            "dust upsample uses 3x3 silhouette fallback, smooth opacity-only FSR reactive coverage, and no interior vfog cull");
    }

    private static void SteepSlopeAndSheerCliffStability(Checker check)
    {
        float rise = MathF.Sqrt(3f);
        List<Tile> ridge = Ground(40f, 1f, (x, _) => MathF.Max(-10f, -rise * MathF.Abs(x)), (_, _) => MistFixture.Water);
        Enter(City, ridge, 10f, night: true);
        Go(Gather, Vector2.Zero);
        int gen = int.MinValue;
        GroundMist.Pack(ref gen, Sent);
        var f = new AirDustMarch.Field(Sent, 0f);
        var nightLight = new AirDustMarch.Shine(new Vector3(0.02f, 0.02f, 0.03f), new Vector3(0.05f, 0.06f, 0.1f));
        var eye = new Vector3(-24f, 0.5f, -1.5f);
        float k0 = f.March(eye, new Vector3(36f, 0.5f, -0.5f), nightLight, ReadOnlySpan<AirDustMarch.Point>.Empty, 0f).Keep;
        float k1 = f.March(eye, new Vector3(36f, 0.5f, -0.5f), nightLight, ReadOnlySpan<AirDustMarch.Point>.Empty, 0.5f).Keep;
        float lo = 1f, maxStep = 0f, prev = float.NaN;
        for (float z = -1.5f; z <= 2.5f + 1e-3f; z += 0.2f)
        {
            float keep = f.March(eye, new Vector3(36f, 0.5f, z), nightLight, ReadOnlySpan<AirDustMarch.Point>.Empty).Keep;
            lo = MathF.Min(lo, keep);
            if (!float.IsNaN(prev)) maxStep = MathF.Max(maxStep, MathF.Abs(keep - prev));
            prev = keep;
        }
        check.Expect(lo < 1f && MathF.Abs(k0 - k1) < 1e-6f && maxStep <= 0.05f,
            $"60-deg ridge grazing sweep shows mist (min keep {lo:P1}), zero jitter spread ({MathF.Abs(k0 - k1):E1}), and smooth angle steps (max {maxStep:P2})");

        List<Tile> sheer = Ground(20f, 1f, (x, _) => x <= 5f ? 0f : x >= 6f ? -12f : -12f * (x - 5f), (_, _) => Stone);
        Lay(sheer, Vector3.Zero, false, 0f);
        float plateau = GroundMist.FloorAt(4.5f, 0.5f);
        float wall = GroundMist.FloorAt(5.5f, 0.5f);
        float chasm = GroundMist.FloorAt(6.5f, 0.5f);
        check.Expect(plateau == 0f && float.IsNaN(wall) && chasm == -12f,
            $"sheer >76-deg cliff face produces NaN floor ({wall}) while plateau ({plateau}) and chasm ({chasm}) remain floored");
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
        Enter(City, quay, 0f, true);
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
}
