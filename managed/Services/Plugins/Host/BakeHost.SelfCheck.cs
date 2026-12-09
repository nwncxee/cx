using System.Numerics;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.bake as a plugin meets it: its table through its own function pointers, one owner claimed only during
/// init, setters refused to anyone else, and the bake shader's seam. Oracle: sdk/services/cx_bake.h, written out here.</summary>
internal static unsafe class BakeHostSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "BakeHost.SelfCheck");
        Table(check);
        Seam(check);
        log.Info(check.Ok ? "BakeHost.SelfCheck: passed" : "BakeHost.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void Table(Checker check)
    {
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            var t = (CxBakeTable*)new BakeHost().Table("selfcheck");
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxBakeTable) && sizeof(CxBakeTable) == 8 + 3 * sizeof(nint),
                         "cx.bake says its version and size: two uints and three pointers");
            check.Expect(!BakeHost.Claimed && t->SetParam(self, 1f, 0f, 0f, 0f) == -4, "with no owner a setter is refused");
            check.Expect(t->Claim(self) == 0 && t->Claim(self) == 0 && BakeHost.Claimed, "a plugin claims the bake, a repeat is its own");
            check.Expect(t->Claim(self + 1) < 0, "another plugin cannot claim it");
            // set during init: no key exists yet, so nothing re-keys and the bake's statics stay untouched
            check.Expect(t->SetParam(self, 0.15f, 0f, 0f, 0f) == 0 && BakeHost.Param == new Vector4(0.15f, 0f, 0f, 0f),
                         "the owner's vector is what the bake uploads");
            check.Expect(t->SetKey(self, 0xC0FFEEUL) == 0 && BakeHost.Key == 0xC0FFEEUL, "the owner's look value is kept");
            check.Expect(t->SetParam(self + 1, 9f, 9f, 9f, 9f) == -4 && t->SetKey(self + 1, 1UL) == -4 && BakeHost.Key == 0xC0FFEEUL,
                         "a plugin that is not the owner sets nothing");
            NativeHost.EndInitForSelfCheck();
            BakeHost.ForgetSelfCheck();
            check.Expect(t->Claim(self) == -5 && !BakeHost.Claimed, "a claim after init is refused");
        }
        finally
        {
            BakeHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
        }
    }

    /// <summary>The bake's fragment stage reads the slot, and the slot's default adds nothing.</summary>
    private static void Seam(Checker check)
    {
        string fs = ShaderSource.Get("cx_bake_f.glsl"), slot = ShaderSource.Get(ShaderHost.SlotPrefix + "bake" + ShaderHost.SlotSuffix);
        // Get splices includes, so the slot's own definitions stand where the #include was
        check.Expect(fs.Contains("bool CxPlugBakeBackLit(vec4 p)", StringComparison.Ordinal)
                     && fs.Contains("uniform vec4 uBakePlug;", StringComparison.Ordinal)
                     && fs.Contains("CxPlugBakeBackLit(uBakePlug)", StringComparison.Ordinal)
                     && fs.Contains("CxPlugBakeAdd(uBakePlug, c, att)", StringComparison.Ordinal),
                     "cx_bake_f.glsl includes the bake slot and hands it uBakePlug");
        check.Expect(slot.Contains("bool CxPlugBakeBackLit(vec4 p) { return false; }", StringComparison.Ordinal)
                     && slot.Contains("vec3 CxPlugBakeAdd(vec4 p, vec3 c, float att) { return vec3(0.0); }", StringComparison.Ordinal),
                     "the bake slot's default shades no back face and adds nothing");
    }
}
