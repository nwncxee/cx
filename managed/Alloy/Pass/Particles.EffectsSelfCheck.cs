using System;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class Particles
{
    /// <summary>An effect material reaches an emitter by the name of its texture, and what it names in place of that texture is drawn.
    /// Oracle: the hand-written <c>.mtr</c> texts below and the values they state.</summary>
    private static void EffectsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Particles.EffectsSelfCheck");
        var m = new ModelDef { Name = "cx_fx_mdl" };
        m.Nodes = [new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy }, Flame(1, "fire", "cx_fx_own", "Lighten"),
                   Flame(2, "fire2", "cx_fx_own", "Lighten"), Flame(3, "smoke", "cx_fx_own", "Normal"), Flame(4, "spark", "cx_fx_bare", "Lighten"),
                   Flame(5, "shown", "cx_fx_shown", "Lighten"), Flame(6, "plain", "cx_fx_plain", "Lighten")];
        DbId ph = SceneDb.Parts.Alloc();
        int part = ph.Index;
        DbFeed.InitPart(part);
        SceneDb.PartModel[part] = m;
        float Drawn(int node) { SceneDb.PartNode[part] = node; return DrawnOfPart(part, out _); }
        string? Tex(int node) { SceneDb.PartNode[part] = node; return EmitterSim.TexNamed(part); }
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_fx_own", StandInFiles.Mtr, "parameter int CxEffect 1\nparameter float CxEffectGlow 6\nparameter float fEmissive 3\n");
            files.Put("cx_fx_shown", StandInFiles.Mtr, "texture0 cx_fx_stock\ntexture13 cx_fx_cx\nparameter int CxEffect 1\n");
            files.Put("cx_fx_plain", StandInFiles.Mtr, "texture0 cx_fx_stock\n");
            MtrFeed.Warm(m);
            int fire = LookAt(Drawn(1)), smoke = LookAt(Drawn(3));
            check.Expect(fire > 0 && LookAt(Drawn(2)) == fire && smoke > 0 && smoke != fire, $"two alike emitters are not one look, or fire and smoke are ({fire}, {smoke})");
            if (fire > 0 && smoke > 0)
                check.Expect(_st.Looks[fire] is { Body: { X: 6f, Y: 0f, Z: 1f } } && _st.Looks[smoke] is { Body: { X: 6f, Y: 1f, Z: 0f } },
                             "an emitter of light covers, or one of smoke does not");
            check.Expect(Drawn(4) == 1f, "an emitter whose material does not ask has a look");
            check.Expect(Tex(1) == "cx_fx_own" && Tex(4) == "cx_fx_bare", "an emitter whose material names no texture does not draw its own");
            check.Expect(Tex(5) == "cx_fx_cx" && Tex(6) == "cx_fx_stock", $"an emitter draws {Tex(5)} and {Tex(6)}, not what its material names");
        }
        finally
        {
            _st.Looks.Clear();
            SceneDb.PartModel[part] = null;
            SceneDb.Parts.Free(ph);
            SceneDb.Parts.TakeDirty();
        }
        log.Info(check.Ok ? "Particles.EffectsSelfCheck: passed" : "Particles.EffectsSelfCheck: FAILED");
    }

    private static NodeDef Flame(int index, string name, string texture, string blend)
        => new() { Name = name, Index = index, Parent = 0, Kind = NodeKind.Emitter, Emitter = new EmitterDef { Texture = texture, Blend = blend } };
}
