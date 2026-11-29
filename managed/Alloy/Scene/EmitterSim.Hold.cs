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
        _tabN = 3;
        _tab[0].Part = 5; _tab[0].Tex = 7;
        _tab[1].Part = -1; _tab[1].Tex = 9;
        _tab[2].Part = 6; _tab[2].Tex = 0;
        int held = HoldTextures();
        for (int i = 0; i < 3; i++) { _tab[i] = default; _tab[i].Part = -1; }
        _tabN = 0;
        check.Expect(held == 1, $"a taken slot holds its texture, and a free slot or one with none does not (held {held})");
        log.Info(check.Ok ? "EmitterSim.HoldSelfCheck: passed" : "EmitterSim.HoldSelfCheck: FAILED");
    }
}
