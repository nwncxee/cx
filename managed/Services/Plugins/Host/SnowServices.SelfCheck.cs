using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Services.Plugins.Host;

/// <summary>cx.weather, cx.snow and cx.pass as a plugin meets them: each table driven through its own function pointers.
/// Oracle: the semantics sdk/services/cx_weather.h, cx_snow.h and cx_pass.h document, written out here.</summary>
internal static unsafe class SnowServicesSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SnowServices.SelfCheck");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            Weather(check);
            Snow(check, self);
            Pass(check, self);
            NativeHost.EndInitForSelfCheck();
            Late(check, self);
            PassProgram(check, log);
        }
        finally
        {
            SnowHost.ForgetSelfCheck();
            PassHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
        }
        log.Info(check.Ok ? "SnowServices.SelfCheck: passed" : "SnowServices.SelfCheck: FAILED");
        return check.Ok;
    }

    private static byte* U(string s, Span<byte> buf)
    {
        int n = Encoding.UTF8.GetBytes(s, buf);
        buf[n] = 0;
        return (byte*)Unsafe.AsPointer(ref buf[0]);
    }

    private static void Weather(Checker check)
    {
        var t = (CxWeatherTable*)new WeatherHost().Table("selfcheck");
        check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxWeatherTable), "cx.weather says its version and size");
        CxWeatherState st = default;
        st.Kind = -1;
        t->State(&st);
        check.Expect(st.Kind is WeatherHost.KindNone or WeatherHost.KindRain or WeatherHost.KindSnow && st.Density is >= 0f and <= 1f,
                     $"the state copies a known kind and a density in 0..1 ({st.Kind}, {st.Density})");
        int v = 7;
        float f = 7f;
        check.Expect(t->ScriptableInt(0, &v) == 0 && t->ScriptableInt(17, &v) == 0 && v == 7 && t->ScriptableFloat(17, &f) == 0 && f == 7f,
                     "a slot outside 1..16 reads nothing and writes nothing");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float Half(void* user, float x, float y) => x * 0.5f;

    private static void Snow(Checker check, int self)
    {
        var t = (CxSnowTable*)new SnowHost().Table("selfcheck");
        check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxSnowTable), "cx.snow says its version and size");
        t->SetDepth(0.12f);
        t->SetGrassBuried(3f);
        check.Expect(t->Depth() == 0.12f && SnowHost.Depth == 0.12f && SnowHost.GrassBuried == 1f, "the depth set is the depth read; the buried share is clamped to 1");
        t->SetDepth(float.NaN);
        check.Expect(SnowHost.Depth == 0f, "a depth that is not a number reads as none");
        check.Expect(t->DepthAt(4f, 0f) == 0f, "no provider: no snow over any point");
        check.Expect(t->Provide(self, &Half, null) == 0 && t->DepthAt(4f, 0f) == 2f && SnowHost.DepthAt(1f, 9f) == 0.5f,
                     "a provider answers depth_at for every reader");
        check.Expect(t->GroundCell() > 0f && t->GroundCells(null, 0) >= 0, "the ground answers its cell size and its cell count");
        float* xy = stackalloc float[2];
        xy[0] = xy[1] = float.NaN;
        t->Focus(xy);
        check.Expect(float.IsFinite(xy[0]) && float.IsFinite(xy[1]), "the focus is a point");
        check.Expect(SnowHost.Stride == HookPoints.Find("cx.snow.stride"), "cx.snow.stride is the point the host declared, or none before it prepared");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Record(void* user, CxPassRec* rec) { }

    private static int Declare(CxPassTable* t, int self, string name, string point, int uniforms = 1, string sampler = "uFixData")
    {
        Span<byte> n = stackalloc byte[64], p = stackalloc byte[64], s = stackalloc byte[64], u = stackalloc byte[64];
        Span<byte> vs = stackalloc byte[64], fs = stackalloc byte[64];
        byte* un = U("uFix", u);
        var d = new CxPassDesc
        {
            Size = (uint)sizeof(CxPassDesc), Name = U(name, n), Point = U(point, p), Vs = U("#version 460 core\n", vs), Fs = U("#version 460 core\n", fs),
            Inputs = PassHost.InputLit, ImageSampler = U(sampler, s), Uniforms = &un, UniformCount = uniforms, Record = &Record,
        };
        return t->Declare(self, &d);
    }

    private static void Pass(Checker check, int self)
    {
        var t = (CxPassTable*)new PassHost().Table("selfcheck");
        check.Expect(t->Version == 2 && t->Size == (uint)sizeof(CxPassTable), "cx.pass says its version and size");
        check.Expect(Declare(t, self, "Bad Name", "after.deferred_lights") == -1 && Declare(t, self, "fix", "after.deferred_lights", 17) == -1
                     && Declare(t, self, "fix", "after.deferred_lights", 1, "1bad") == -1, "a bad name, too many uniforms or a bad sampler is refused");
        check.Expect(Declare(t, self, "fix", "before.everything") == -2, "an unknown insertion point is refused");
        int id = Declare(t, self, "fix", "after.deferred_lights");
        check.Expect(id == 0 && PassHost.Any(PassHost.AfterDeferredLights) && PassHost.At(id).Uniforms is ["uFix"]
                     && PassHost.At(id).ImageSampler == "uFixData", $"a good pass is declared at its point ({id})");
        check.Expect(Declare(t, self, "fix2", "after.deferred_lights") == -3, "one pass per plugin per point");
        float* px = stackalloc float[8];
        for (int i = 0; i < 8; i++) px[i] = i;
        t->Image(id, 2, 2, PassHost.FormatRg32F, px, 5);
        px[0] = 99f;
        t->Image(id, 2, 2, PassHost.FormatRg32F, px, 5);
        PassHost.PassEntry e = PassHost.At(id);
        check.Expect(e.ImageW == 2 && e.ImageGen == 5 && e.Texels.Length == 8 && e.Texels[0] == 0f && e.Texels[7] == 7f,
                     "an image is copied once per generation: the same gen again copies nothing");
        t->Image(id, 2, 2, PassHost.FormatRg32F, px, 6);
        check.Expect(e.Texels[0] == 99f && e.ImageGen == 6, "a new generation is copied");
        var rec = new CxPassRec { Pass = id };
        t->Set(&rec, 0, 1f, 2f, 3f, 4f);
        check.Expect(e.Staged[0] == default, "a uniform set outside the record is dropped");
        PassHost.Recording = id;
        t->Set(&rec, 0, 1f, 2f, 3f, 4f);
        t->Set(&rec, 1, 9f, 9f, 9f, 9f);
        PassHost.Recording = -1;
        check.Expect(e.Staged[0] == new System.Numerics.Vector4(1f, 2f, 3f, 4f) && e.Staged[1] == default, "inside the record a declared uniform stages; another index does not");
        check.Expect(t->Draw(&rec, 6) == -1, "a draw outside the record is refused");
    }

    private static void Late(Checker check, int self)
    {
        var pt = (CxPassTable*)new PassHost().Table("selfcheck");
        var st = (CxSnowTable*)new SnowHost().Table("selfcheck");
        check.Expect(Declare(pt, self, "late", "after.deferred_lights") == -5, "a pass after init is refused");
        check.Expect(st->Provide(self, &Half, null) < 0, "a provider after init is refused");
    }

    /// <summary>A pass program goes through the plugin path: its CX include expands, it translates, its data image's
    /// sampler lands on <see cref="VkPrograms.PluginPassUnit"/>, and it compiles.</summary>
    private static void PassProgram(Checker check, ExtenderLog log)
    {
        const string Vs = "#version 460 core\nuniform mat4 uVP;\nuniform vec4 uFix;\n"
                        + "void main() { gl_Position = uVP * vec4(float(gl_VertexIndex), uFix.x, 0.0, 1.0); }\n";
        const string Fs = "#version 460 core\n#include \"cx_pass.glsl\"\nuniform sampler2D uFixData;\nuniform vec4 uFix;\n"
                        + "layout(location = 0) out vec4 frag;\nvoid main() { frag = texture(uFixData, uFix.xy) + uFix; }\n";
        VkProgramText t = VkPrograms.PluginPassText(Vs, Fs, "uFixData", "selfcheck", log);
        check.Expect(t.Error == null && t.Opaques.Exists(o => o.Name == "uFixData" && o.Binding == VkPrograms.PluginPassUnit),
                     $"a plugin pass's data image sits on unit {VkPrograms.PluginPassUnit} ({t.Error})");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) { check.Skip("on-device: a pass builds its program at its first draw"); return; }
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        if (!staged) { check.Skip("the staged shaderc did not load"); return; }
        VkGlsl.Compiles(check, "a plugin pass program", t, new Dictionary<ShaderKind, byte[]>());
    }
}
