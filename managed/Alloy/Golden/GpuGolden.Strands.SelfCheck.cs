using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Strands of hair and thread: the bands themselves against the formula they are published as, the way the strands run over a mesh, a content
/// stage that sets them (<c>CX_STRANDS</c>) on the left half of its surfaces over the world golden's scene, and the walk that lights
/// the G-buffer afterwards.
/// </summary>
internal static partial class GpuGolden
{
    private static void StrandsSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        StrandBands(vk, check, log);
        StrandRuns(vk, check, log);
        StrandWalk(vk, check, log);
        StrandStages(vk, check, log);
    }

    /// <summary>What <c>cx_strand</c> takes from the material library, as plain as it can be: no coat and a round lobe of 1.</summary>
    private const string StrandLib = "vec3 cxSpecScale = vec3(1.0); float cxSpec = 0.0, cxCoat = 0.0;\n"
                                   + "float CxCoatT(float coat, float NoV) { return 1.0; }\n";

    /// <summary>Samples of the half turn from the strands' one end to the other.</summary>
    private const int StrandSteps = 720;

    /// <summary>A stage over cases of four floats, or null with the check failed.</summary>
    private static float[]? StrandCases(VkBackend vk, Checker check, ExtenderLog log, string what, string body, int take, int give, float[] cases)
    {
        PipelineId pipe = vk.CreateCompute(Version + "layout(local_size_x = 1) in;\n" + StrandLib + ShaderSource.Get("cx_strand.glsl") + CaseBlocks(take, give)
                                           + "void main()\n{\n    int b = int(gl_WorkGroupID.x) * CX_GOLD_IN, o = int(gl_WorkGroupID.x) * CX_GOLD_OUT;\n" + body + "}\n", what);
        check.Expect(!pipe.IsNull, $"{what}: the stage builds for the device");
        if (pipe.IsNull) return null;
        int n = cases.Length / take;
        float[]? got = RunCases(vk, log, pipe, n, cases, n * give, what, []);
        check.Expect(got != null, $"{what}: dispatches and reads back");
        vk.Destroy(pipe);
        return got;
    }

    /// <summary>Both bands with the half vector turned from one end of the strands to the other, seen and lit from straight above. Oracle:
    /// Scheuermann 2004's power of a sine, the exponent Walter et al. 2007 give a Blinn-Phong lobe of that alpha, and that the slopes of a
    /// surface add up to it (the integral below is pi for any distribution); where a band lies is where its strand, tipped by the shift, is
    /// square to the half vector.</summary>
    private static void StrandBands(VkBackend vk, Checker check, ExtenderLog log)
    {
        const string What = "strands: the bands";
        ReadOnlySpan<float> alphas = [0.0625f, 0.1225f, 0.25f];
        var cases = new List<float>();
        foreach (float alpha in alphas)
            for (int i = 0; i < StrandSteps; i++) cases.AddRange([(i + 0.5f) * MathF.PI / StrandSteps, alpha]);
        float[]? got = StrandCases(vk, check, log, What, """
                float turn = uIn[b], a = uIn[b + 1], t = cos(turn), n = sin(turn);
                CxStrandSet(vec3(1.0, 0.0, 0.0), 1.0, a, vec3(0.0), 1.0);
                uOut[o] = CxStrandLobe(t, n, 1.0, vec3(1.0), 0.0).r;
                uOut[o + 1] = cxSpecScale.r;
                cxSpecScale = vec3(1.0); cxSpec = 1.0;
                CxStrandSet(vec3(1.0, 0.0, 0.0), 1.0, a, vec3(0.25, 0.0, 0.0), 1.0);
                vec3 two = CxStrandLobe(t, n, 1.0, vec3(0.0), 0.0);
                uOut[o + 2] = two.r; uOut[o + 3] = two.g + two.b;
                cxSpecScale = vec3(1.0);
                CxStrandSet(vec3(1.0, 0.0, 0.0), 0.0, a, vec3(1.0), 1.0);
                uOut[o + 4] = CxStrandLobe(t, n, 1.0, vec3(1.0), 0.0).r; uOut[o + 5] = cxSpecScale.r;
            """, 2, 6, cases.ToArray());
        if (got == null) return;
        for (int k = 0; k < alphas.Length; k++)
        {
            double a = alphas[k], sum = 0, worst = 0, top = 0, peak = 0, tint = 0;
            for (int i = 0; i < StrandSteps; i++)
            {
                ReadOnlySpan<float> r = got.AsSpan((k * StrandSteps + i) * 6, 6);
                double turn = (i + 0.5) * Math.PI / StrandSteps;
                double want = 0.25 * Math.Sqrt(Math.PI) / 2 / a * Math.Pow(Math.Sin(turn), 2 / (a * a) - 2);
                if (want > 1e-3) worst = Math.Max(worst, Math.Abs(r[0] - want) / want);
                sum += 2 * 4 * r[0] * Math.Pow(Math.Sin(turn), 2) * Math.PI / StrandSteps;
                if (r[2] > top) (top, peak) = (r[2], turn * 180 / Math.PI);
                tint = Math.Max(tint, r[3]);
                check.Expect(r[1] == 0f && r[4] == 0f && r[5] == 1f,
                             $"{What}: at full strength the round lobe is gone, and at none it is whole and no band shows (got {r[1]}, {r[5]}, {r[4]})");
            }
            log.Info($"GpuGolden: {What} at alpha {a:F3}, {worst:P2} off the formula, slopes sum to {sum / Math.PI:F3} pi, the second band at {peak:F2} degrees");
            check.Expect(worst < 1e-2, $"{What}: alpha {a} is the published power of the sine ({worst:P2} off)");
            check.Expect(Math.Abs(sum / Math.PI - 1) < 0.02, $"{What}: alpha {a} spreads the light it takes, no more ({sum / Math.PI:F3} of it)");
            check.Expect(Math.Abs(peak - (90 - Math.Atan(0.25) * 180 / Math.PI)) < 0.5 && tint == 0,
                         $"{What}: alpha {a}, the second band lies 14 degrees toward where the strands come from, in its own colour (at {peak:F2})");
        }
    }

    /// <summary>A surface facing +z whose texture runs along x and y, as a mesh with tangents and as one without. Oracle: the turns below, by
    /// hand. In: the strands' turn in degrees, whether the texture is mirrored, how the surface is seen (1 from behind, 2 with the screen's rows
    /// counted the other way), whether the mesh has tangents.</summary>
    private static void StrandRuns(VkBackend vk, Checker check, ExtenderLog log)
    {
        const string What = "strands: the way they run";
        var cases = new List<float>();
        foreach (float turn in (ReadOnlySpan<float>)[0f, 30f, 90f, 200f])
            for (int k = 0; k < 12; k++) cases.AddRange([turn, k & 1, k / 2 % 3, k / 6]);
        float[] asked = cases.ToArray();
        float[]? got = StrandCases(vk, check, log, What, """
                float m = uIn[b + 1] > 0.5 ? -1.0 : 1.0, back = uIn[b + 2] == 1.0 ? -1.0 : 1.0, rows = uIn[b + 2] == 2.0 ? -1.0 : 1.0;
                // 3 cm of surface to a unit of u, 20 of it to one of v
                vec3 dp1 = vec3(0.004, 0.001, 0.0), dp2 = vec3(-0.0005, 0.003, 0.0) * rows;
                vec2 du1 = dp1.xy / vec2(0.03 * m, 0.2), du2 = dp2.xy / vec2(0.03 * m, 0.2);
                vec4 tangent = uIn[b + 3] > 0.5 ? vec4(2.0 * m, 0.0, 0.0, m) : vec4(0.0);
                vec3 N = normalize(vec3(0.3, 0.0, 1.0)) * back;
                vec3 d = CxStrandAlong(N, vec3(0.0, 0.0, 1.0), tangent, dp1, dp2, du1, du2, radians(uIn[b]));
                uOut[o] = d.x; uOut[o + 1] = d.y; uOut[o + 2] = d.z; uOut[o + 3] = dot(d, N);
                vec3 none = CxStrandAlong(N, vec3(0.0, 0.0, 1.0), vec4(0.0), dp1, dp2, vec2(0.0), vec2(0.0), radians(uIn[b]));
                uOut[o + 4] = dot(none, none);
            """, 4, 5, asked);
        for (int i = 0; got != null && i < asked.Length / 4; i++)
        {
            ReadOnlySpan<float> r = got.AsSpan(i * 5, 5), c = asked.AsSpan(i * 4, 4);
            double a = c[0] * Math.PI / 180, x = (c[1] > 0.5f ? -1 : 1) * Math.Cos(a), y = Math.Sin(a);
            // tipped into the plane of a normal that leans 0.3 toward +x, which takes 0.3 x off the height and nothing off y
            double nx = 0.3 / Math.Sqrt(1.09), nz = 1 / Math.Sqrt(1.09), on = x * nx, l = Math.Sqrt(1 - on * on);
            double off = Math.Abs(r[0] - (x - on * nx) / l) + Math.Abs(r[1] - y / l) + Math.Abs(r[2] + on * nz / l) + Math.Abs(r[3]);
            check.Expect(off < 1e-4 && r[4] == 0f, $"{What}: {c[0]} degrees{(c[1] > 0.5f ? ", mirrored" : "")}, seen as {c[2]}, tangents {c[3]}: "
                                                 + $"({r[0]:F4}, {r[1]:F4}, {r[2]:F4}) is {off:G3} off, and no texture gives no direction ({r[4]})");
        }
    }

    /// <summary>Strands as the rig's <see cref="DeferredRigScene.Cloth"/> has them: strength, perceptual roughness, the turn from +x as a share of a
    /// whole one, and 3 and the second band's strength. Each is a number the G-buffer's word holds whole.</summary>
    private static readonly Vector4 StrandRig = new(1f, 0.25f + 0.75f * 9f / 63f, 64f / 512f, 3f);

    /// <summary>A wall and a floor under 16 lamps whose left half is strands, lit by the walk over its tiles' lists and by the one the forward
    /// stages have, which shares no lobe call with it. Oracle: each other, and the same scene where no pixel has strands.</summary>
    private static void StrandWalk(VkBackend vk, Checker check, ExtenderLog log)
    {
        const string What = "strands: the walk";
        DeferredRigScene Scene(Vector4[] own, bool tiles = true)
        {
            DeferredRigScene sc = DwCamera(new Vector3(0f, 2f, 10f), new Vector3(0f, 1.5f, 0f));
            DwMat hair = DwStone with { SpecC = new Vector3(0.2f, 0.1f, 0.04f) };
            DwSurfaces(sc, [new(Vector3.Zero, Vector3.UnitZ, (_, _) => hair), new(Vector3.Zero, Vector3.UnitY, (_, _) => hair)]);
            DwLights(sc, 16, new Vector3(-7f, 0.5f, 0.5f), new Vector3(7f, 4f, 3f), 3f, 9f, 0, 0, 1201u);
            (sc.Cloth, sc.NoTiles) = (own, !tiles);
            return sc;
        }
        Vector4 hair = StrandRig with { W = 3f + 4f / 7f }, turned = StrandRig with { Z = StrandRig.Z + 0.5f };
        if (DwFrame(vk, check, log, Scene([-Vector4.One]), What) is not { } bare || DwFrame(vk, check, log, Scene([hair]), What) is not { } set
            || DwFrame(vk, check, log, Scene([hair], tiles: false), What) is not { } loop
            || DwFrame(vk, check, log, Scene([-Vector4.One], tiles: false), What) is not { } bareLoop || DwFrame(vk, check, log, Scene([StrandRig]), What) is not { } satin
            || DwFrame(vk, check, log, Scene([turned]), What) is not { } back || DwFrame(vk, check, log, Scene([hair with { Z = turned.Z }]), What) is not { } other
            || DwFrame(vk, check, log, Scene([StrandRig with { X = 0f }]), What) is not { } idle)
            return;
        // the tiles' lists hold each light in half floats, which the froxels' do not: a part in 200 covers what that rounds, but for a pixel at a
        // lamp's very edge or one it all but touches, and there the round highlight differs between the two loops as well
        float Apart(float a, float b) => MathF.Max(MathF.Abs(a - b) - DwAbs, 0f) / MathF.Max(MathF.Max(MathF.Abs(a), MathF.Abs(b)), DwAbs);
        bool Moves(float a, float b) => MathF.Abs(a - b) > DwRel * MathF.Max(MathF.Abs(a), MathF.Abs(b));
        float worst = 0f;
        int shows = 0, outside = 0, second = 0, apart = 0, signs = 0, sides = 0, edge = 0;
        for (int i = 0; i < set.Length; i++)
        {
            if ((i & 3) == 3) continue;
            if (i / 4 % DwW >= DwW / 2) { if (set[i] != bare[i]) outside++; continue; }
            if (MathF.Abs(set[i] - bare[i]) > 0.01f) shows++;
            if (MathF.Abs(set[i] - satin[i]) > 0.01f) second++;
            float off = Apart(set[i], loop[i]);
            if (off > 5e-3f && Moves(bare[i], bareLoop[i])) edge++;
            else { worst = MathF.Max(worst, off); if (off > 5e-3f) apart++; }
            if (Apart(satin[i], back[i]) > DwRel) signs++;
            if (MathF.Abs(set[i] - other[i]) > 0.01f) sides++;
        }
        log.Info($"GpuGolden: {What}, {shows} channels show strands and {second} a second band, {worst:P2} off the forward walk's at worst, {edge} at a lamp's edge");
        check.Expect(shows > 1000 && outside == 0, $"{What}: strands light their own half and no pixel past it ({shows} there, {outside} past it)");
        check.Expect(apart == 0 && edge < shows / 100, $"{What}: the forward stages' walk lights the same strands alike ({apart} channels do not, {worst:P2} at worst)");
        check.Expect(second > 500 && sides > 500, $"{What}: the second band shows, and lies on the other side where the strands run the other way ({second}, {sides})");
        check.Expect(signs == 0, $"{What}: one band lies the same whichever way its strands run ({signs} channels do not)");
        check.Expect(idle.AsSpan().SequenceEqual(bare), $"{What}: strands of no strength leave the round highlight to the bit");
    }

    private const string StrandStageVs = "cx_sc_hair_vs";

    /// <summary>What a stage does with its strands: names none, sets them to no strength, on its left half, everywhere, or on its left half
    /// in a program that draws forward alone.</summary>
    private enum Strands { None, Idle, Left, All, Forward }

    /// <summary>The numbers <see cref="StrandStage"/> sets, as <c>CxStrand 1</c>, <c>CxStrandRoughness 0.5</c>, <c>CxStrandAngle 45</c> and
    /// <c>CxStrandSecond 1</c> leave them in a draw's record.</summary>
    private static readonly Vector4 StrandMark = new(1f, 0.5f, 0.125f, 4f - 1f / 1024f);

    /// <summary>A stage; an edit of the lit colour, though it changes nothing, is what keeps one forward. Each darkens its surface, or the bare
    /// one would be the stock pair, which Alloy draws with no program of its own.</summary>
    private static string StrandStage(Strands sets)
        => "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
         + (sets == Strands.None ? "" : "#ifdef CX_STRANDS\n"
            + (sets is Strands.Left or Strands.Forward ? "    if (vTexCoords.x < 0.5)\n" : "") + $"        cxStrandStrength = {(sets == Strands.Idle ? "0.0" : "1.0")};\n"
            + "    cxStrandRoughness = 0.5;\n    cxStrandAngle = 45.0;\n    cxStrandSecond = 1.0;\n#endif\n")
         + "    FragmentColor.rgb *= 0.9;\n    fSpecularity = 0.3;\n    fRoughness = 0.3;\n    SpecularColor = vec3(1.0);\n    ApplyStandardShader();\n" + (sets == Strands.Forward ? "    FragmentColor.rgb *= 1.0;\n" : "") + "    gl_FragColor = FragmentColor;\n}\n";

    private static string StrandStageFs(Strands sets) => $"cx_sc_hair{(int)sets}_fs";

    private static void StrandStages(VkBackend vk, Checker check, ExtenderLog log)
    {
        const string What = "strands: a stage that sets them";
        object had = ContentPrograms.TakeForCheck();
        Strands[] all = Enum.GetValues<Strands>();
        var feats = new int[all.Length];
        try
        {
            string? Text(string name)
            {
                if (name == StrandStageVs) return ContentStage.Stock.Vs;
                foreach (Strands sets in all)
                    if (name == StrandStageFs(sets)) return StrandStage(sets);
                return null;
            }
            bool built = HostedFixture.Over(Text, () =>
            {
                foreach (Strands sets in all)
                {
                    string mtr = $"customshadervs {StrandStageVs}\ncustomshaderfs {StrandStageFs(sets)}\n";
                    int feat = feats[(int)sets] = ContentPrograms.Register(Db.MtrDef.Parse(Encoding.ASCII.GetBytes(mtr), "selfcheck"));
                    ContentPrograms.Want(feat);
                }
                ContentPrograms.EnsureWanted();
                foreach (Strands sets in all)
                    if (sets == Strands.Forward ? !ContentPrograms.IsForwardOnly(feats[(int)sets]) : !ContentPrograms.HasDeferred(feats[(int)sets])) return false;
                return true;
            });
            check.Expect(built, $"{What}: each of the five has the program it asks for");
            check.Expect(ContentPrograms.Kinds(feats[(int)Strands.Left]) == SurfaceKind.Strand && ContentPrograms.Kinds(feats[(int)Strands.None]) == 0,
                         $"{What}: a frame keeps the G-buffer's last target for it, and not for one that has none");
            if (built) StrandWorld(vk, check, log, feats, What);
        }
        finally
        {
            foreach (int feat in feats) AlloyRenderer.VkContentForgetForCheck(vk, feat);
            ContentPrograms.PutBackForCheck(had);
        }
    }

    /// <summary>The G-buffer's word of strands that run 45 degrees from +x over a surface facing +z: whole strength, perceptual 0.5, the second band
    /// whole. By hand off <c>docs/spec/deferred-lighting.md</c>'s table: 45 degrees is step 64 of 512, strength 15 of 15, a third of the way from 0.25 to 1
    /// is step 21 of 63, the band 7 of 7.</summary>
    private const uint StrandWord = 3u << 8 | 64u << 10 | 15u << 19 | 21u << 23 | 7u << 29;

    private static void StrandWorld(VkBackend vk, Checker check, ExtenderLog log, int[] feats, string what)
    {
        var shots = new List<WorldFixtureShot>();
        var asks = new List<(Surfaces Lies, int At)>();
        foreach (Surfaces lies in (ReadOnlySpan<Surfaces>)[Surfaces.Dry, Surfaces.Rain])
        {
            asks.Add((lies, shots.Count));
            foreach (Strands sets in Enum.GetValues<Strands>())
                if (sets != Strands.Forward || lies == Surfaces.Dry)   // the two programs draw a wet surface apart with no strands on it too
                    shots.Add(new WorldFixtureShot { Feat = feats[(int)sets], Weather = CutLies(lies), Sun = new Vector3(0.3f, 0.2f, 1f) });
        }
        // the same numbers from the material: under a stage that names no strands, under one that sets a half of them itself, and under none
        WorldFixtureShot none = shots[(int)Strands.None];
        int marked = shots.Count;
        shots.AddRange([none with { Sheen = StrandMark }, shots[(int)Strands.Left] with { Sheen = StrandMark with { X = 0f } },
                        new WorldFixtureShot { Prog = ProgId.LitDeferredNoSun, Sun = none.Sun, Sheen = StrandMark }]);
        // a material marked as skin under a stage that sets strands, by a low sun, whose light skin changes
        int both = shots.Count;
        WorldFixtureShot combed = shots[(int)Strands.All] with { Sun = LowSun }, skinned = combed with { Sheen = new Vector4(MarkOwn, 2.5f) };
        shots.AddRange([combed, skinned, skinned with { Feat = feats[(int)Strands.Left] }, skinned with { Feat = feats[(int)Strands.None] }]);
        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, shots.ToArray(), out string why);
        check.Expect(rs != null, $"{what}: the fixture recorded ({why})");
        if (rs == null) return;
        foreach ((Surfaces lies, int at) in asks)
        {
            int seen = 0, shows = 0, off = 0, idle = 0, apart = 0, kinds = 0, words = 0;
            AlloyRenderer.WorldFixtureFrame left = rs[at + (int)Strands.Left]!;
            for (int i = 0; i < left.Depth.Length; i++)
            {
                int half = AlloyRenderer.WorldFixtureHalf(i);
                if (half < 0 || left.Depth[i] <= WorldDepth.Clear) continue;
                seen++;
                ulong Lit(Strands s) => rs[at + (int)s]!.Hdr[i];
                if (!HdrNear(Lit(Strands.Left), Lit(half == 0 ? Strands.All : Strands.None))) off++;
                if (Lit(Strands.Idle) != Lit(Strands.None)) idle++;
                if (!HdrNear(Lit(Strands.All), Lit(Strands.None))) shows++;
                if (lies == Surfaces.Dry && !HdrNear(Lit(Strands.Left), Lit(Strands.Forward))) apart++;
                AlloyRenderer.WorldFixtureTexel lane = left.Lanes[i];
                bool hair = half == 0 && lane.G0X != 0;
                if ((lane.G3 >> 8 & 3u) != (hair ? 3u : 0u) || (rs[at + (int)Strands.Idle]!.Lanes[i].G3 >> 8 & 3u) != 0) kinds++;
                // the specular AA widens nothing here: every strip is flat
                if (hair && (lane.G3 & ~255u) != StrandWord) words++;
            }
            log.Info($"GpuGolden: {what}, {lies}: {seen} pixels, {shows} show strands, {off} on the wrong half, {apart} lit otherwise forward");
            check.Expect(seen > 1000 && shows > 200, $"{what}: {lies}: the strands show ({shows} of {seen} pixels)");
            check.Expect(off == 0, $"{what}: {lies}: one half is the hair and the other the bare surface ({off} pixels are not)");
            check.Expect(idle == 0, $"{what}: {lies}: strands of no strength are the surface without them, to the bit ({idle} pixels are not)");
            check.Expect(apart == 0, $"{what}: {lies}: the forward program draws what the deferred one does ({apart} pixels differ)");
            check.Expect(kinds == 0 && words == 0, $"{what}: {lies}: the G-buffer holds them where they are ({kinds} pixels of the wrong kind, {words} of another word)");
        }
        (int lit, int mixed, int stock, int of) = (0, 0, 0, 0);
        string first = "";
        for (int i = 0; i < rs[marked]!.Depth.Length; i++)
        {
            if (AlloyRenderer.WorldFixtureHalf(i) < 0 || rs[marked]!.Depth[i] <= WorldDepth.Clear || rs[marked]!.Lanes[i].G0X == 0) continue;
            of++;
            // two programs: a lane or the colour may round another way, the strands' own word may not
            bool Is(int shot, Strands s)
            {
                if (rs[shot]!.Lanes[i].G3 == rs[(int)s]!.Lanes[i].G3 && HalfSteps(rs[shot]!.Hdr[i], rs[(int)s]!.Hdr[i]) <= 2) return true;
                if (first.Length == 0) first = $", first pixel {i}: {rs[shot]!.Lanes[i].G3:X8} {rs[shot]!.Hdr[i]:X16} for {rs[(int)s]!.Lanes[i].G3:X8} {rs[(int)s]!.Hdr[i]:X16}";
                return false;
            }
            if (!Is(marked, Strands.All)) lit++;
            if (!Is(marked + 1, Strands.Left)) mixed++;
            if ((rs[marked + 2]!.Lanes[i].G3 & ~255u) != StrandWord) stock++;
        }
        check.Expect(of > 1000 && lit == 0, $"{what}: a material's own words light it as a stage that sets the same ({lit} of {of} pixels do not{first})");
        check.Expect(mixed == 0, $"{what}: a stage that sets strands of its own goes before its material's ({mixed} pixels are not)");
        check.Expect(stock == 0, $"{what}: a marked material with no stage of its own writes the same word ({stock} pixels do not)");
        (int over, int beside, int shown) = (0, 0, 0);
        for (int i = 0; i < rs[both]!.Depth.Length; i++)
        {
            int half = AlloyRenderer.WorldFixtureHalf(i);
            if (half < 0 || rs[both]!.Depth[i] <= WorldDepth.Clear || rs[both]!.Lanes[i].G0X == 0) continue;
            bool Same(int a, int b, int steps)
                => rs[both + a]!.Lanes[i].G3 == rs[both + b]!.Lanes[i].G3 && HalfSteps(rs[both + a]!.Hdr[i], rs[both + b]!.Hdr[i]) <= steps;
            if (!Same(1, 0, 0)) over++;
            if (!Same(2, half == 0 ? 1 : 3, 2)) beside++;
            if ((rs[both + 3]!.Lanes[i].G3 >> 8 & 3u) == 2u && !HdrNear(rs[both + 3]!.Hdr[i], rs[both]!.Hdr[i])) shown++;
        }
        check.Expect(shown > 200, $"{what}: skin and strands do not look alike ({shown} pixels differ)");
        check.Expect(over == 0, $"{what}: where a stage sets strands on skin there is no light of skin ({over} pixels have some)");
        check.Expect(beside == 0, $"{what}: where it sets none the skin stays ({beside} pixels are not)");
    }

    /// <summary>How many steps of a half float two RGBA pixels lie apart, in the channel where they do most.</summary>
    private static int HalfSteps(ulong a, ulong b)
    {
        int most = 0;
        for (int k = 0; k < 64; k += 16) most = Math.Max(most, Math.Abs((short)(a >> k) - (short)(b >> k)));
        return most;
    }
}
