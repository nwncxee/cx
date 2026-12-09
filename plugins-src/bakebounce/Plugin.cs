// Bounce light in the lightmap bake: each placed lamp's light returns once off nearby surfaces, filling the shadows and
// back faces inside its reach. The term rides cx.shader's "bake" slot; its strength is cx.bake's vector, x lane.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.PluginSdk;

namespace CX.Plugins.BakeBounce;

internal static unsafe class Plugin
{
    /// <summary>The bake slot's text: one bounce is the light's own falloff with no shadow and no facing -- what nearby
    /// lit surfaces throw back arrives from all around, so back-facing texels inside the reach take it too. glsl/bake.glsl.</summary>
    internal static string BakeGlsl => Glsl.Read("bake.glsl");

    /// <summary>Bumped whenever <see cref="BakeGlsl"/> bakes differently, so bakes cached from the old text re-bake.</summary>
    internal const ulong LookVersion = 1;

    private sealed class BounceState
    {
        public CxBakeService* Bake;
        public int Bounce = -1, Splice = -1, Claim = -1;
    }

    private static readonly BounceState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        CxShaderService* sh = Cx.Service<CxShaderService>("cx.shader", 1);
        CxBakeService* bk = Cx.Service<CxBakeService>("cx.bake", 1);
        if (sh == null || bk == null) { Cx.Log("this CX lacks cx.shader or cx.bake v1; bounce light stays off"); return 1; }
        _s.Bake = bk;
        _s.Claim = bk->Claim(self);
        if (_s.Claim != 0) { Cx.Log($"another plugin owns the bake ({_s.Claim}); bounce light stays off"); return 1; }
        fixed (byte* slot = "bake\0"u8, glsl = Encoding.UTF8.GetBytes(BakeGlsl + "\0"))
            _s.Splice = sh->Splice(self, slot, glsl);
        if (_s.Splice != 0) { Cx.Log($"the bake slot refused the bounce term ({_s.Splice})"); return 1; }
        _s.Bounce = Cx.Slider("bounce", "Bounce light", 0f, 0.5f, 0.05f, 0.15f,
                              "Light from placed lamps and torches bounces once off nearby surfaces, softly filling the shadows and "
                            + "corners inside each light's reach. Never reaches past it, so dark areas stay dark. 0 is off; a change re-bakes the area.");
        host->KnobOnChange(_s.Bounce, &OnBounce, null);
        bk->SetKey(self, LookVersion);
        Apply();
        Cx.Command("bakebouncecheck", "Checks the bounce plugin's hold on the lightmap bake.", &OnCheck);
        return 0;
    }

    /// <summary>The knob into cx.bake's vector; CX re-bakes when it moves.</summary>
    private static int Apply() => _s.Bake->SetParam(Cx.Self, Cx.GetFloat(_s.Bounce), 0f, 0f, 0f);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnBounce(void* user, int knob) => Apply();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap)
    {
        bool owner = _s.Claim == 0 && Apply() == 0;
        bool glsl = BakeGlsl.Contains("bool CxPlugBakeBackLit(vec4 p)", StringComparison.Ordinal)
                    && BakeGlsl.Contains("vec3 CxPlugBakeAdd(vec4 p, vec3 c, float att)", StringComparison.Ordinal);
        bool ok = owner && _s.Splice == 0 && glsl;
        Cx.Reply(reply, cap, $"bakebouncecheck: {(ok ? "PASS" : "FAIL")} (owner {owner}, slot {_s.Splice == 0}, glsl {glsl}, bounce {Cx.GetFloat(_s.Bounce):F2})");
    }
}
