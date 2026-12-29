using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class EmitterSim
{
    /// <summary>Every texture a taken emitter slot holds, marked drawn this frame, and how many slots held one. An emitter
    /// turned away from keeps its slot for <see cref="StaleFrames"/>, and an atlas evicted meanwhile came back on the
    /// white stand-in, as flat quads. Cold: an eviction's.</summary>
    internal static int HoldTextures()
    {
        int held = 0;
        for (int i = 0; i < _tabN; i++)
        {
            if (_tab[i].Part < 0 || _tab[i].Tex == 0) continue;
            TexRegistry.TryDrawable(new TexId(_tab[i].Tex), out uint name, out _);
            if (name != 0) VkTextures.Held(name);
            held++;
        }
        return held;
    }

    /// <summary>Which slots hold their texture against an eviction. Oracle: three hand-made slots, of which only the taken
    /// one with a texture holds.</summary>
    private static void HoldSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterSim.HoldSelfCheck");
        Reset();
        int a = Seat(5, 1), b = Seat(7, 1), c = Seat(6, 1);
        ForgetDbPart(7);
        (_tab[a].Tex, _tab[b].Tex, _tab[c].Tex) = (7, 9, 0);
        int held = HoldTextures();
        (_tab[a].Tex, _tab[b].Tex) = (0, 0);
        Reset();
        check.Expect(held == 1, $"a taken slot holds its texture, and a free slot or one with none does not (held {held})");
        log.Info(check.Ok ? "EmitterSim.HoldSelfCheck: passed" : "EmitterSim.HoldSelfCheck: FAILED");
    }
}
