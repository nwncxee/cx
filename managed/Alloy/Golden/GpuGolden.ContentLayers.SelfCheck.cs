using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// A content stage that sets a sheen and a clear coat on the left half of its surfaces (<c>CX_LAYERS</c>), over the world golden's
/// scene, dry and in the rain, through its G-buffer program and through a forward one. Oracle: the same stage without those lines,
/// whose material declares the same two layers for the left half, and none for the right. The walk, which lights the G-buffer
/// afterwards, is asked the same over a scene of its own.
/// </summary>
internal static partial class GpuGolden
{
    private const string LayerStageVs = "cx_sc_lay_vs";

    /// <summary>The layers the stage sets. Each number is one the G-buffer's word holds whole: a square of 31sts, a 127th.</summary>
    private static readonly Vector4 LayerSheen = new(625f / 961f, 100f / 961f, 16f / 961f, 89f / 127f);
    private static readonly Vector2 LayerCoat = new(0.8f, 0.2f);

    /// <summary>A stage: with the layers or bare, and lit deferred or, for an edit of the lit colour, forward alone. Each darkens its
    /// surface, or the bare one would be the stock pair, which Alloy draws with no program of its own.</summary>
    private static string LayerStage(bool sets, bool forward)
        => "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n"
         + (sets ? FormattableString.Invariant($"""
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
        var pairs = new Dictionary<(bool Sets, bool Forward), int>();
        try
        {
            string? Text(string name)
            {
                if (name == LayerStageVs) return ContentStage.Stock.Vs;
                foreach (bool sets in (ReadOnlySpan<bool>)[false, true])
                    foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
                        if (name == LayerStageFs(sets, forward)) return LayerStage(sets, forward);
                return null;
            }
            bool built = HostedFixture.Over(Text, () =>
            {
                foreach (bool sets in (ReadOnlySpan<bool>)[false, true])
                    foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
                    {
                        string mtr = $"customshadervs {LayerStageVs}\ncustomshaderfs {LayerStageFs(sets, forward)}\n";
                        int feat = ContentPrograms.Register(Db.MtrDef.Parse(Encoding.ASCII.GetBytes(mtr), "selfcheck"));
                        pairs[(sets, forward)] = feat;
                        ContentPrograms.Want(feat);
                    }
                ContentPrograms.EnsureWanted();
                foreach (((bool _, bool forward), int feat) in pairs)
                    if (forward ? !ContentPrograms.IsForwardOnly(feat) : !ContentPrograms.HasDeferred(feat)) return false;
                return true;
            });
            check.Expect(built, "content layers: each of the four stages has the program it asks for");
            check.Expect(ContentPrograms.Kinds(pairs[(true, false)]) == SurfaceKind.Cloth && ContentPrograms.Kinds(pairs[(false, false)]) == 0
                         && ContentPrograms.Kinds(pairs[(true, true)]) == 0,
                         "content layers: a frame keeps the G-buffer's last target for a pair that fills it, and for no other");
            if (built) LayeredWorld(vk, check, log, pairs);
        }
        finally
        {
            foreach (int feat in pairs.Values) AlloyRenderer.VkContentForgetForCheck(vk, feat);
            ContentPrograms.PutBackForCheck(had);
        }
    }

    private static string LayerStageFs(bool sets, bool forward) => $"cx_sc_lay{(sets ? 1 : 0)}{(forward ? 1 : 0)}_fs";

    private static void LayeredWorld(VkBackend vk, Checker check, ExtenderLog log, Dictionary<(bool Sets, bool Forward), int> pairs)
    {
        var shots = new List<WorldFixtureShot>();
        var asks = new List<(string Name, bool Forward, int At)>();
        foreach (bool forward in (ReadOnlySpan<bool>)[false, true])
            foreach (Surfaces lies in (ReadOnlySpan<Surfaces>)[Surfaces.Dry, Surfaces.Rain])
            {
                var bare = new WorldFixtureShot { Prog = ProgId.LitDeferredNoSun, Feat = pairs[(false, forward)], Weather = CutLies(lies) };
                asks.Add(($"{(forward ? "forward" : "deferred")} in {lies}", forward, shots.Count));
                shots.AddRange([bare with { Feat = pairs[(true, forward)] }, bare with { Coat = LayerCoat, Sheen = LayerSheen }, bare]);
            }
        int unmarked = shots.Count;
        WorldFixtureShot stock = new() { Prog = ProgId.LitDeferredNoSun };
        shots.Add(stock);
        shots.AddRange([stock with { Sheen = new Vector4(MarkOwn, 2.5f) }, stock with { Sheen = new Vector4(MarkOwn with { X = 0f }, 3.5f) }]);
        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, shots.ToArray(), out string why);
        check.Expect(rs != null, $"content layers: the fixture recorded ({why})");
        if (rs == null) return;
        MarkedWorld(check, rs[unmarked]!, [rs[unmarked + 1]!, rs[unmarked + 2]!]);
        foreach ((string name, bool forward, int at) in asks)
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
                if ((set.Lanes[i].G3 >> 8 & 3u) != (half == 0 && set.Lanes[i].G0X != 0 ? 1u : 0u)) kinds++;
            }
            log.Info($"GpuGolden: content layers {name}: {seen} pixels, {shows} show a layer, {off} differ from the material that declares it");
            check.Expect(seen > 1000 && shows > 200, $"content layers: {name}: the layers show ({shows} of {seen} pixels)");
            check.Expect(off == 0, $"content layers: {name}: one half is the coated cloth and the other the bare one ({off} of {seen} pixels are not; first at {first})");
            check.Expect(lanes == 0 && kinds == 0, $"content layers: {name}: the G-buffer holds them ({lanes} pixels of other lanes, {kinds} of the wrong kind)");
        }
    }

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
