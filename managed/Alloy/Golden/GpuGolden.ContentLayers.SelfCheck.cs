using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// A content stage that sets a sheen and a clear coat on the left half of its surfaces (<c>CX_LAYERS</c>), and one that makes that half
/// skin (<c>CX_SKIN</c>), over the world golden's scene, dry and in the rain, through a G-buffer program and through a forward one.
/// Oracle: the same stage without those lines, whose material declares the same for the left half, and nothing for the right. The
/// walk, which lights the G-buffer afterwards, is asked the same over a scene of its own.
/// </summary>
internal static partial class GpuGolden
{
    private const string LayerStageVs = "cx_sc_lay_vs";

    /// <summary>The layers the stage sets. Each number is one the G-buffer's word holds whole: a square of 31sts, a 127th.</summary>
    private static readonly Vector4 LayerSheen = new(625f / 961f, 100f / 961f, 16f / 961f, 89f / 127f);
    private static readonly Vector2 LayerCoat = new(0.8f, 0.2f);

    /// <summary>What a stage of this golden sets for the left half of its surfaces.</summary>
    private enum LayerSets { Nothing, Cloth, Skin }

    private static readonly LayerSets[] LayerKinds = [LayerSets.Nothing, LayerSets.Cloth, LayerSets.Skin];

    /// <summary>A stage: with layers, with skin or bare, and lit deferred or, for an edit of the lit colour, forward alone. Each darkens
    /// its surface, or the bare one would be the stock pair, which Alloy draws with no program of its own.</summary>
    private static string LayerStage(LayerSets sets, bool forward)
        => "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
         + (sets == LayerSets.Skin ? FormattableString.Invariant($"""
            #ifdef CX_SKIN
                cxSkin = vTexCoords.x < 0.5 ? {MarkOwn.X:R} : 0.0;
                cxSkinSoftness = {MarkOwn.Y:R};
                cxThinness = {MarkOwn.Z:R};
            #endif

            """) : sets == LayerSets.Cloth ? FormattableString.Invariant($"""
            #ifdef CX_LAYERS
                if (vTexCoords.x < 0.5)
                {"{"}
                    cxSheenColor = vec3({LayerSheen.X:R}, {LayerSheen.Y:R}, {LayerSheen.Z:R});
                    cxSheenRoughness = {LayerSheen.W:R};
                    cxClearcoat = {LayerCoat.X:R};
                    cxClearcoatRoughness = {LayerCoat.Y:R};
                {"}"}
            #endif

            """) : "")
         + "    FragmentColor.rgb *= 0.9;\n    ApplyStandardShader();\n" + (forward ? "    FragmentColor.rgb *= 0.75;\n" : "") + "    gl_FragColor = FragmentColor;\n}\n";

    private static void ContentLayersSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        LayeredWalk(vk, check, log);
        object had = ContentPrograms.TakeForCheck();
        var pairs = new Dictionary<(LayerSets Sets, bool Forward), int>();
        try
        {
            string? Text(string name)
            {
                if (name == LayerStageVs) return ContentStage.Stock.Vs;
                foreach (LayerSets sets in LayerKinds)
                    foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
                        if (name == LayerStageFs(sets, forward)) return LayerStage(sets, forward);
                return null;
            }
            bool built = HostedFixture.Over(Text, () =>
            {
                foreach (LayerSets sets in LayerKinds)
                    foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
                    {
                        string mtr = $"customshadervs {LayerStageVs}\ncustomshaderfs {LayerStageFs(sets, forward)}\n";
                        int feat = ContentPrograms.Register(Db.MtrDef.Parse(Encoding.ASCII.GetBytes(mtr), "selfcheck"));
                        pairs[(sets, forward)] = feat;
                        ContentPrograms.Want(feat);
                    }
                ContentPrograms.EnsureWanted();
                foreach (((LayerSets _, bool forward), int feat) in pairs)
                    if (forward ? !ContentPrograms.IsForwardOnly(feat) : !ContentPrograms.HasDeferred(feat)) return false;
                return true;
            });
            check.Expect(built, "content layers: each of the six stages has the program it asks for");
            check.Expect(ContentPrograms.Kinds(pairs[(LayerSets.Cloth, false)]) == SurfaceKind.Cloth && ContentPrograms.Kinds(pairs[(LayerSets.Skin, false)]) == SurfaceKind.Skin
                         && ContentPrograms.Kinds(pairs[(LayerSets.Nothing, false)]) == 0
                         && ContentPrograms.Kinds(pairs[(LayerSets.Cloth, true)]) == 0 && ContentPrograms.Kinds(pairs[(LayerSets.Skin, true)]) == 0,
                         "content layers: a frame keeps the G-buffer's last target for a pair that fills it, and for no other");
            if (built) LayeredWorld(vk, check, log, pairs);
        }
        finally
        {
            foreach (int feat in pairs.Values) AlloyRenderer.VkContentForgetForCheck(vk, feat);
            ContentPrograms.PutBackForCheck(had);
        }
    }

    private static string LayerStageFs(LayerSets sets, bool forward) => $"cx_sc_lay{(int)sets}{(forward ? 1 : 0)}_fs";

    private static void LayeredWorld(VkBackend vk, Checker check, ExtenderLog log, Dictionary<(LayerSets Sets, bool Forward), int> pairs)
    {
        var shots = new List<WorldFixtureShot>();
        var asks = new List<(string Name, bool Forward, uint Kind, int At)>();
        foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
            foreach (Surfaces lies in (ReadOnlySpan<Surfaces>)[Surfaces.Dry, Surfaces.Rain])
            {
                string how = $"{(forward ? "forward" : "deferred")} in {lies}";
                var bare = new WorldFixtureShot { Prog = ProgId.LitDeferredNoSun, Feat = pairs[(LayerSets.Nothing, forward)], Weather = CutLies(lies) };
                asks.Add((how, forward, 1u, shots.Count));
                shots.AddRange([bare with { Feat = pairs[(LayerSets.Cloth, forward)] }, bare with { Coat = LayerCoat, Sheen = LayerSheen }, bare]);
                bare = bare with { Prog = ProgId.LitDeferred, Sun = LowSun };   // the G-buffer program that lights the sun itself: skin changes that light
                asks.Add(($"skin, {how}", forward, 2u, shots.Count));
                shots.AddRange([bare with { Feat = pairs[(LayerSets.Skin, forward)] }, bare with { Sheen = new Vector4(MarkOwn, 2.5f) }, bare]);
            }
        // a material marked as skin of no strength, under the same program
        int unskinned = shots.Count;
        WorldFixtureShot sunlit = new() { Prog = ProgId.LitDeferred, Sun = LowSun };
        shots.AddRange([sunlit, sunlit with { Sheen = new Vector4(0f, MarkOwn.Y, MarkOwn.Z, 2f) }]);
        int unmarked = shots.Count;
        WorldFixtureShot stock = new() { Prog = ProgId.LitDeferredNoSun };
        shots.Add(stock);
        shots.AddRange([stock with { Sheen = new Vector4(MarkOwn, 2.5f) }, stock with { Sheen = new Vector4(MarkOwn with { X = 0f }, 3.5f) }]);
        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, shots.ToArray(), out string why);
        check.Expect(rs != null, $"content layers: the fixture recorded ({why})");
        if (rs == null) return;
        MarkedWorld(check, rs[unmarked]!, [rs[unmarked + 1]!, rs[unmarked + 2]!]);
        check.Expect(rs[unskinned]!.Hdr.AsSpan().SequenceEqual(rs[unskinned + 1]!.Hdr), "content layers: skin of strength 0 is the unmarked surface, to the bit");
        foreach ((string name, bool forward, uint kind, int at) in asks)
        {
            (AlloyRenderer.WorldFixtureFrame set, AlloyRenderer.WorldFixtureFrame all, AlloyRenderer.WorldFixtureFrame none) = (rs[at]!, rs[at + 1]!, rs[at + 2]!);
            int seen = 0, off = 0, lanes = 0, kinds = 0, shows = 0, first = -1;
            for (int i = 0; i < set.Depth.Length; i++)
            {
                int half = AlloyRenderer.WorldFixtureHalf(i);
                if (half < 0 || set.Depth[i] <= WorldDepth.Clear) continue;
                AlloyRenderer.WorldFixtureFrame want = half == 0 ? all : none;
                seen++;
                bool near = HdrNear(set.Hdr[i], want.Hdr[i]);
                if (!near) off++;
                if (half == 0 && !HdrNear(set.Hdr[i], none.Hdr[i])) shows++;
                if (!near && first < 0) first = i;
                if (forward) continue;
                // the record's layers are in no word of the G-buffer but the coat's; the stage's sheen is, and only on its half
                if (set.Lanes[i] with { G3 = 0 } != want.Lanes[i] with { G3 = 0 } || (set.Lanes[i].G3 & 255u) != (want.Lanes[i].G3 & 255u)) lanes++;
                if ((set.Lanes[i].G3 >> 8 & 3u) != (half == 0 && set.Lanes[i].G0X != 0 ? kind : 0u)) kinds++;
                if (kind == 2 && half == 0 && set.Lanes[i].G3 != all.Lanes[i].G3) kinds++;   // a marked material's word holds the numbers as well
            }
            log.Info($"GpuGolden: content layers {name}: {seen} pixels, {shows} show a layer, {off} differ from the material that declares it");
            check.Expect(seen > 1000 && shows > 200, $"content layers: {name}: the layers show ({shows} of {seen} pixels)");
            check.Expect(off == 0, $"content layers: {name}: one half is the material that declares it and the other the bare one ({off} of {seen} pixels are not; first at {first})");
            check.Expect(lanes == 0 && kinds == 0, $"content layers: {name}: the G-buffer holds them ({lanes} pixels of other lanes, {kinds} of the wrong kind)");
        }
    }

    /// <summary>A sun that stands a tenth over the surfaces, which face up: where skin's light and the grey one are furthest apart.</summary>
    private static readonly Vector3 LowSun = Vector3.Normalize(new(1f, 0f, 0.1f));

    /// <summary>A mark's three numbers: 127ths, as the G-buffer's word holds them.</summary>
    private static readonly Vector3 MarkOwn = new(1f, 32f / 127f, 101f / 127f);

    /// <summary>The same scene with no content stage and no weather, each draw's record marked as skin, then as strands of no strength. Oracle:
    /// the scene unmarked, whose every word but the last is theirs.</summary>
    private static void MarkedWorld(Checker check, AlloyRenderer.WorldFixtureFrame bare, AlloyRenderer.WorldFixtureFrame[] marked)
    {
        foreach ((string what, int at, uint want) in new[] { ("skin and its numbers stand", 0, 2u << 8 | 127u << 10 | 32u << 17 | 101u << 24), ("strands of no strength do not stand", 1, 0u) })
        {
            AlloyRenderer.WorldFixtureFrame got = marked[at];
            int seen = 0, off = 0;
            for (int i = 0; i < got.Depth.Length; i++)
            {
                if (AlloyRenderer.WorldFixtureHalf(i) < 0 || got.Depth[i] <= WorldDepth.Clear || got.Lanes[i].G0X == 0) continue;
                seen++;
                if (got.Lanes[i].G3 != want || got.Lanes[i] with { G3 = 0 } != bare.Lanes[i] with { G3 = 0 } || !HdrNear(got.Hdr[i], bare.Hdr[i])) off++;
            }
            check.Expect(seen > 1000 && off == 0, $"marked materials: {what} in the G-buffer's last word, and nothing else moves ({off} of {seen} pixels)");
        }
    }

    /// <summary>Two RGBA half-float pixels within two steps of each other a channel: one picture out of two programs.</summary>
    private static bool HdrNear(ulong a, ulong b)
    {
        for (int k = 0; k < 64; k += 16)
        {
            float x = (float)BitConverter.UInt16BitsToHalf((ushort)(a >> k)), y = (float)BitConverter.UInt16BitsToHalf((ushort)(b >> k));
            if (!(MathF.Abs(x - y) <= DwRel * MathF.Max(MathF.Abs(x), MathF.Abs(y)) + DwAbs)) return false;
        }
        return true;
    }

    /// <summary>A cloth over a water film, under 16 lamps and the film's own, lit by the walk and the film pass: the left half's pixels
    /// hold a sheen of their own. Oracle: the same scene whose draw records hold that sheen, and the one where nothing holds it.</summary>
    private static void LayeredWalk(VkBackend vk, Checker check, ExtenderLog log)
    {
        DeferredRigScene Scene(Vector4 record, Vector4[] cloth)
        {
            DeferredRigScene sc = DwCamera(new Vector3(0f, 2f, 10f), new Vector3(0f, 1.5f, 0f));
            DwSurfaces(sc, [new(Vector3.Zero, Vector3.UnitZ, (_, y) => y < DwH / 2 ? DwSheen : DwFilm with { Slot = DwSheen.Slot }),
                            new(Vector3.Zero, Vector3.UnitY, (_, _) => DwSheen)]);
            DwLights(sc, 16, new Vector3(-7f, 0.5f, 0.5f), new Vector3(7f, 4f, 3f), 3f, 9f, 4, 3, 1201u);
            (sc.Sheen, sc.Cloth) = ([Vector4.Zero, record], cloth);
            return sc;
        }
        Vector4 plain = DwSheenRecords[DwSheen.Slot];
        Vector4 no = -Vector4.One;
        const string What = "content layers: the walk";
        if (DwFrame(vk, check, log, Scene(plain, []), What) is not { } bare || DwFrame(vk, check, log, Scene(plain, [no, no]), What) is not { } kindless
            || DwFrame(vk, check, log, Scene(LayerSheen, []), What) is not { } all || DwFrame(vk, check, log, Scene(plain, [no, LayerSheen]), What) is not { } set)
            return;
        check.Expect(bare.AsSpan().SequenceEqual(kindless), $"{What}: a pixel with no layer of its own is lit by its record's, to the bit");
        int off = 0, shows = 0;
        for (int i = 0; i < set.Length; i++)
        {
            if ((i & 3) == 3) continue;
            float want = i / 4 % DwW < DwW / 2 ? all[i] : bare[i];
            if (MathF.Abs(set[i] - want) > DwRel * MathF.Max(MathF.Abs(set[i]), MathF.Abs(want)) + DwAbs) off++;
            if (MathF.Abs(all[i] - bare[i]) > 0.01f) shows++;
        }
        log.Info($"GpuGolden: {What}, {off} of {set.Length / 4 * 3} channels off, the two sheens differ in {shows}");
        check.Expect(shows > 1000 && off == 0, $"{What}: a pixel's own sheen lights it as its record's would, and only it ({off} channels off; the sheens differ in {shows})");

        // the walk of a frame that has marked pixels lights all others as the ordinary one does, and the marked ones have no sheen
        DeferredRigScene by = Scene(plain, [no, LayerSheen]);
        by.KindWalk = true;
        if (DwFrame(vk, check, log, by, What) is { } kindWalk)
            check.Expect(DwOff(kindWalk, set) == 0, $"{What}: the walk for skin and strands lights a frame with neither as the ordinary one ({DwOff(kindWalk, set)} channels off)");
        if (DwFrame(vk, check, log, Scene(new Vector4(0f, 0f, 0f, -1f), []), What) is not { } unsheened) return;
        foreach (float mark in (ReadOnlySpan<float>)[2f, 3f])
        {
            if (DwFrame(vk, check, log, Scene(plain, [no, new Vector4(0f, 0f, 0f, mark)]), What) is not { } marked) return;
            int wrong = 0;
            for (int i = 0; i < marked.Length; i++)
                if ((i & 3) != 3 && !DwNear(marked[i], i / 4 % DwW < DwW / 2 ? unsheened[i] : bare[i])) wrong++;
            check.Expect(wrong == 0, $"{What}: pixels marked {mark:F0} have no sheen, and their neighbours keep theirs ({wrong} channels off)");
        }
        SkinWalk(vk, check, log, strength =>
        {
            DeferredRigScene sc = strength is { } s ? Scene(plain, [no, new Vector4(s, 0.5f, 0.5f, 2f)]) : Scene(new Vector4(0f, 0f, 0f, -1f), []);
            // bright lamps close behind the wall, by the frame's left edge: the wall has turned from them, and they outdo those before it
            sc.Lights = [.. sc.Lights, -4.5f, 1f, -0.6f, 2.5f, 8f, 8f, 8f, -1f, -4.5f, 3f, -0.6f, 2.5f, 8f, 8f, 8f, -1f];
            return sc;
        });
    }

    /// <summary>The same scene with its left half as skin. Oracle: the half unmarked and without a sheen (a strength of null), from which
    /// the light moves in proportion to the strength; and red, which reaches further round than blue, so that it gains where a surface
    /// has turned from its lamps and loses where it faces them.</summary>
    private static void SkinWalk(VkBackend vk, Checker check, ExtenderLog log, Func<float?, DeferredRigScene> scene)
    {
        const string What = "content layers: the walk over skin";
        if (DwFrame(vk, check, log, scene(null), What) is not { } bare || DwFrame(vk, check, log, scene(64f / 127f), What) is not { } some || DwFrame(vk, check, log, scene(1f), What) is not { } whole) return;
        int off = 0, moved = 0, redder = 0, bluer = 0;
        for (int i = 0; i < whole.Length; i += 4)
        {
            if (i / 4 % DwW >= DwW / 2) continue;
            for (int k = 0; k < 3; k++)
            {
                float want = bare[i + k] + (whole[i + k] - bare[i + k]) * (64f / 127f);
                if (MathF.Abs(some[i + k] - want) > 2f * (DwRel * MathF.Max(MathF.Abs(some[i + k]), MathF.Abs(want)) + DwAbs)) off++;
            }
            float red = whole[i] - bare[i], blue = whole[i + 2] - bare[i + 2];
            if (MathF.Abs(red) + MathF.Abs(blue) > 0.01f) moved++;
            if (red > 0.01f && red > blue) redder++;
            if (red < -0.01f && red < blue) bluer++;
        }
        log.Info($"GpuGolden: {What}: {moved} pixels lit otherwise, {redder} of them redder and {bluer} bluer, {off} channels off the strength's share");
        check.Expect(moved > 500 && redder > 100 && bluer > 50, $"{What}: red goes round the terminator and is taken from the lit side ({moved} pixels lit otherwise, {redder} redder, {bluer} bluer)");
        check.Expect(off == 0, $"{What}: half the strength is half the way ({off} channels off)");
    }

    private static bool DwNear(float a, float b) => MathF.Abs(a - b) <= DwRel * MathF.Max(MathF.Abs(a), MathF.Abs(b)) + DwAbs;

    /// <summary>The colour channels of two frames that are not one picture out of two programs.</summary>
    private static int DwOff(float[] a, float[] b)
    {
        int off = 0;
        for (int i = 0; i < a.Length; i++) if ((i & 3) != 3 && !DwNear(a[i], b[i])) off++;
        return off;
    }
}
