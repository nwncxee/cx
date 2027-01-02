using System;
using System.Collections.Generic;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The programs that fill the G-buffer, cut for what lies on a frame's surfaces (<see cref="Surfaces"/>), over the world golden's
/// scene. Oracle: the whole program each is cut of. In the weather a cut is for, which the frame has to know by itself, the two must
/// leave the same depth, the same G-buffer and the same light in every pixel, bit for bit, in the frames before the cut is built too;
/// a batch that is wet or bloody must take the whole one. That the scene shows what a cut lacks is checked the other way round: drawn by
/// the wrong cut, the same rain, snow, pool, wet and blood must differ.
/// </summary>
internal static partial class GpuGolden
{
    private const string CutStageVs = "cx_sc_cut_vs", CutStageFs = "cx_sc_cut_fs";

    /// <summary>A server's stage that lights a surface of its own.</summary>
    private const string CutStage = "#define SHADER_TYPE 2\n#define LIGHTING 1\n#include \"inc_standard\"\nvoid main()\n{\n    FragmentColor = vec4(1.0);\n"
                                  + "    SetupStandardShaderInputs();\n    FragmentColor.rgb *= vec3(0.9, 0.5, 0.3);\n    ApplyStandardShader();\n"
                                  + "    gl_FragColor = FragmentColor;\n}\n";

    /// <summary>What a draw's record says of somebody wet to the waist (x 63 of 63, the water's top at 12 m) and of a blade bloody all
    /// over (as fresh and as much as there is), as <c>cx_wx_litsplice</c> and <c>cx_spill_blade</c> read it.</summary>
    private const float CutWet = (63 << 4) + ((8192 + 240) << 10), CutBlood = -((31 << 4) + (31 << 9) + (15 << 14) + (1 << 18) + (1 << 21));

    private static Vector3 CutLies(Surfaces on) => on switch
    {
        Surfaces.Rain => new Vector3(0.7f, 0f, 0.9f),
        Surfaces.Snow => new Vector3(0f, 0.45f, 0f),
        _ => default,
    };

    private static void SurfaceCutsSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        object pairs = ContentPrograms.TakeForCheck();
        int pair = 0;
        try
        {
            pair = HostedFixture.Over(n => n switch { CutStageVs => ContentStage.Stock.Vs, CutStageFs => CutStage, _ => null }, () =>
            {
                int feat = ContentPrograms.Register(Db.MtrDef.Parse(Encoding.ASCII.GetBytes($"customshadervs {CutStageVs}\ncustomshaderfs {CutStageFs}\n"), "selfcheck"));
                ContentPrograms.Want(feat);
                ContentPrograms.EnsureWanted();
                return ContentPrograms.HasDeferred(feat) ? feat : 0;
            });
            check.Expect(pair != 0, "surface cuts: the server's stage has a G-buffer program");
            if (pair != 0) SurfaceCuts(vk, check, log, pair);
        }
        finally
        {
            if (pair != 0) AlloyRenderer.VkContentForgetForCheck(vk, pair);
            ContentPrograms.PutBackForCheck(pairs);
        }
    }

    private static void SurfaceCuts(VkBackend vk, Checker check, ExtenderLog log, int pair)
    {
        const ProgId Whole = ProgId.LitDeferred, NoSun = ProgId.LitDeferredNoSun, NoSoft = ProgId.LitDeferredNoSoft;
        var shots = new List<WorldFixtureShot>();
        var asks = new List<(string Name, int Whole, int Cut, bool Same)>();
        int Shot(WorldFixtureShot shot) { shots.Add(shot); return shots.Count - 1; }
        void Ask(string name, WorldFixtureShot whole, WorldFixtureShot cut, bool same) => asks.Add((name, Shot(whole), Shot(cut), same));

        foreach ((ProgId prog, int feat, Surfaces[] cuts) in ((ProgId, int, Surfaces[])[])
                 [(NoSun, 0, [Surfaces.Dry, Surfaces.Rain, Surfaces.Snow]), (NoSoft, 0, [Surfaces.Dry, Surfaces.Rain, Surfaces.Snow]), (Whole, 0, [Surfaces.Snow]),
                  (NoSun, pair, [Surfaces.Dry, Surfaces.Rain, Surfaces.Snow]), (Whole, pair, [Surfaces.Dry, Surfaces.Rain, Surfaces.Snow])])
            foreach (Surfaces on in cuts)
            {
                var whole = new WorldFixtureShot { Prog = prog, Feat = feat, Weather = CutLies(on) };
                Ask($"{(feat != 0 ? "a server's pair, " : "")}{prog} in {on}", whole, whole with { On = on }, true);
            }
        int right = asks.Count;
        var dry = new WorldFixtureShot { Prog = NoSun };
        foreach ((Surfaces lies, Surfaces on) in ((Surfaces, Surfaces)[])
                 [(Surfaces.Rain, Surfaces.Dry), (Surfaces.Rain, Surfaces.Snow), (Surfaces.Snow, Surfaces.Dry), (Surfaces.Snow, Surfaces.Rain)])
        {
            WorldFixtureShot whole = dry with { Weather = CutLies(lies) };
            Ask($"{lies} by the cut for {on}", whole, whole with { On = on }, false);
        }
        Ask("a pool by the cut for Dry", dry with { Pool = true }, dry with { Pool = true, On = Surfaces.Dry }, false);
        foreach ((string what, float word) in ((string, float)[])[("the wet", CutWet), ("the bloody", CutBlood)])
        {
            WorldFixtureShot worn = dry with { Word = word };
            Ask($"{what} by the cut for Dry", worn, worn with { On = Surfaces.Dry }, false);
            Ask($"{what}, whose batches say so, in Dry", worn, worn with { On = Surfaces.Dry, Stained = true }, true);
        }

        AlloyRenderer.WorldFixtureFrame?[]? rs = AlloyRenderer.VkWorldFixture(vk, log, shots.ToArray(), out string why);
        check.Expect(rs != null, $"surface cuts: the fixture recorded ({why})");
        if (rs == null) return;
        for (int k = 0; k < asks.Count; k++)
        {
            (string name, int whole, int cut, bool same) = asks[k];
            (AlloyRenderer.WorldFixtureFrame a, AlloyRenderer.WorldFixtureFrame b) = (rs[whole]!, rs[cut]!);
            WorldFixtureShot shot = shots[cut];
            check.Expect(a.Cuttable == 0 && b.Cuttable == AlloyRenderer.WorldFixtureGroups && b.Cut == (shot.Stained ? 0 : b.Cuttable),
                         $"surface cuts: {name}: {b.Cut} of {b.Cuttable} batches drew the cut, {a.Cuttable} could where none was asked for");
            (int depth, int lane, int hdr, int first) = WorldPassDiffer(a, b);
            check.Expect((depth + lane + hdr == 0) == same,
                         $"surface cuts: {name}: the picture is {(same ? "the whole program's" : "not the whole program's")} (pixels differing: "
                         + $"depth {depth}, G-buffer or vis-ID {lane}, HDR {hdr}; first at {first})");
            if (k >= right) continue;
            check.Expect(b.Decided == shot.On, $"surface cuts: {name}: the frame took its surfaces for {b.Decided}");
            (depth, lane, hdr, first) = WorldPassDiffer(a, b.First!);
            check.Expect(b.First!.Cut == 0 && depth + lane + hdr == 0,
                         $"surface cuts: {name}: until the cut is built the whole program draws ({b.First.Cut} batches drew it; pixels differing: "
                         + $"depth {depth}, G-buffer or vis-ID {lane}, HDR {hdr}; first at {first})");
        }
        // the frame knows of a pool by itself; of what somebody wears, only the batches do
        foreach ((string _, int _, int cut, bool same) in asks[right..])
            if (shots[cut].Pool || shots[cut].Word != 0f)
                check.Expect(rs[cut]!.Decided == (shots[cut].Pool ? Surfaces.Any : Surfaces.Dry), $"surface cuts: the frame took its surfaces for {rs[cut]!.Decided}");
        (_, int own, int _, int _) = WorldPassDiffer(rs[asks[0].Whole]!, rs[asks[7].Whole]!);
        check.Expect(asks[7].Name.StartsWith("a server's pair", StringComparison.Ordinal) && own > 0, "surface cuts: the server's stage drew");
        check.Expect(asks[1].Name.EndsWith("Rain", StringComparison.Ordinal) && Array.Exists(rs[asks[1].Whole]!.Lanes, t => (t.G3 & 255u) != 0), "surface cuts: water stands in the rain");
    }
}
