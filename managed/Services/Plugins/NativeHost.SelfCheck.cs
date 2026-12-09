using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>The native plugin host as a plugin meets it: the <see cref="CxHostTable"/> called through its own function
/// pointers, the hook points' before/replace/after order, registration closing after init, knobs (per-server ones
/// included) and the manifest's native rules. Oracle: sdk/cx_plugin.h's documented semantics, written out here.</summary>
internal static unsafe class NativeHostSelfCheck
{
    /// <summary>What the stand-in callbacks saw, in order.</summary>
    private sealed class TraceState
    {
        public readonly StringBuilder Calls = new();
        public int SkipFrom = -1;
    }

    private static readonly TraceState _t = new();

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "NativeHost.SelfCheck");
        Manifests(check);
        Points(check);
        Table(check);
        Servers(check);
        Shaders(check);
        log.Info(check.Ok ? "NativeHost.SelfCheck: passed" : "NativeHost.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void Manifests(Checker check)
    {
        const string head = "\"id\": \"snow\", \"version\": \"1.0.0\", \"kind\": \"native\", \"name\": \"Snow\", \"license\": \"MIT\"";
        PluginManifest? m = PluginManifest.Parse(Encoding.UTF8.GetBytes("{" + head + ", \"library\": \"cx_snow.dll\"}"), out string why);
        check.Expect(m is { Kind: PluginManifest.KindNative, Library: "cx_snow.dll" }, $"a native manifest reads ({why})");
        m = PluginManifest.Parse(Encoding.UTF8.GetBytes("{" + head + ", \"library\": \"cx_dlss.dll\", \"helpers\": [\"cxdlss.dll\", \"nvngx_dlss.dll\", \"DirectML.dll\", \"esr-x4.onnx\"]}"), out why);
        check.Expect(m?.Helpers is ["cxdlss.dll", "nvngx_dlss.dll", "DirectML.dll", "esr-x4.onnx"], $"a native manifest's helpers read ({why})");
        (string Json, string Why)[] refused =
        [
            ("{" + head + "}", "library must"),
            ("{" + head + ", \"library\": \"../x.dll\"}", "library must"),
            ("{" + head + ", \"library\": \"x.exe\"}", "library must"),
            ("{" + head + ", \"library\": \"x.dll\", \"stage\": \"s.glsl\"}", "declares its stage"),
            ("{" + head.Replace("native", "shader") + ", \"stage\": \"s.glsl\", \"library\": \"x.dll\"}", "names no library"),
            ("{" + head + ", \"library\": \"x.dll\", \"helpers\": [\"../y.dll\"]}", "a helper must"),
            ("{" + head + ", \"library\": \"x.dll\", \"helpers\": [\"x.dll\"]}", "a helper must"),
            ("{" + head + ", \"library\": \"x.dll\", \"helpers\": [\"y.dll\", \"y.dll\"]}", "a helper must"),
            ("{" + head + ", \"library\": \"x.dll\", \"helpers\": [\"y.exe\"]}", "a helper must"),
        ];
        foreach ((string j, string w) in refused)
            check.Expect(PluginManifest.Parse(Encoding.UTF8.GetBytes(j), out why) == null && why.Contains(w, StringComparison.Ordinal),
                         $"a native manifest refused for '{w}' ({why})");
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Cb(void* user, void* ctx)
    {
        int id = (int)(nint)user;
        _t.Calls.Append(id).Append(',');
        if (ctx != null) (*(int*)ctx)++;
        return id == _t.SkipFrom ? HookPoints.VerdictSkip : 0;
    }

    private static void Points(Checker check)
    {
        HookPoints.ResetForSelfCheck();
        try
        {
            delegate* unmanaged[Cdecl]<void*, void*, int> cb = &Cb;
            int p = HookPoints.Declare("selfcheck.point");
            check.Expect(p >= HookPoints.Builtins.Length && HookPoints.Declare("selfcheck.point") == -1, "a point declares once, after the built-ins");
            check.Expect(!HookPoints.Hooked(p), "a fresh point holds nothing");
            HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)1);
            HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)2);
            HookPoints.On(p, HookPoints.PhaseAfter, cb, (void*)3);
            check.Expect(HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)4) == 0
                         && HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)5) == -4, "one replace per point, first come");
            check.Expect(HookPoints.On(p, 9, cb, null) == -2 && HookPoints.On(HookPoints.MaxPoints - 1, 0, cb, null) == -1,
                         "a bad phase or an undeclared point is refused");
            int ctx = 0;
            _t.Calls.Clear();
            bool skip = HookPoints.Before(p, &ctx);
            HookPoints.After(p, &ctx);
            check.Expect(skip && _t.Calls.ToString() == "1,2,4,3," && ctx == 4,
                         $"befores in order, then the replace (the work skipped), then the afters ({_t.Calls}, ctx {ctx})");
            _t.SkipFrom = 1;
            _t.Calls.Clear();
            skip = HookPoints.Before(p, null);
            check.Expect(skip && _t.Calls.ToString() == "1,", $"a before's skip stops the rest and the replace ({_t.Calls})");
            _t.SkipFrom = -1;
            HookPoints.Close();
            check.Expect(HookPoints.On(p, HookPoints.PhaseAfter, cb, null) == -5 && HookPoints.Declare("selfcheck.late") == -1,
                         "nothing registers after the last init");
        }
        finally { HookPoints.ResetForSelfCheck(); }
    }

    private static byte* U(string s, Span<byte> buf)
    {
        int n = Encoding.UTF8.GetBytes(s, buf);
        buf[n] = 0;
        return (byte*)Unsafe.AsPointer(ref buf[0]);
    }

    private static void Table(Checker check)
    {
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            CxHostTable* t = NativeHost.TableForSelfCheck();
            check.Expect(t->Abi == NativeHost.Abi && t->Size == (uint)sizeof(CxHostTable), "the table says its ABI and its size");
            check.Expect(sizeof(CxHostTable) == 8 + 19 * sizeof(nint), $"the table is two uints and 19 pointers, as cx_plugin.h lays it ({sizeof(CxHostTable)})");
            Span<byte> a = stackalloc byte[64], b = stackalloc byte[64], c = stackalloc byte[64];
            int depth = t->KnobInt(self, U("depth", a), U("Depth", b), 0, 100, 30, 0, U("How deep.", c));
            check.Expect(depth >= 0 && t->KnobGetInt(depth) == 30 && t->KnobGetFloat(depth) == 30f, "an int knob reads its default both ways");
            check.Expect(t->KnobInt(self, U("bad", a), U("Bad", b), 5, 1, 3, 0, U("", c)) < 0, "a knob with min >= max is refused");
            check.Expect(t->KnobToggle(self, U("Caps", a), U("Caps", b), 1, 0, U("", c)) < 0
                         && t->KnobToggle(self, U("enabled", a), U("x", b), 1, 0, U("", c)) < 0, "a key outside the rules is refused");
            int on = t->KnobToggle(self, U("trail", a), U("Trail", b), 1, 1, U("Footprints.", c));
            check.Expect(on >= 0 && t->KnobGetBool(on) == 1, "a toggle reads its default");
            int[] values = [0, 5];
            byte* l0 = stackalloc byte[8], l1 = stackalloc byte[8];
            l0[0] = (byte)'O'; l0[1] = (byte)'f'; l0[2] = (byte)'f'; l0[3] = 0;
            l1[0] = (byte)'5'; l1[1] = 0;
            byte** labels = stackalloc byte*[2];
            labels[0] = l0; labels[1] = l1;
            fixed (int* vs = values)
            {
                int slot = t->KnobChoice(self, U("slot", a), U("Slot", b), vs, labels, 2, 5, NativeHost.PerServerFlag, U("Which slot.", c));
                check.Expect(slot >= 0 && t->KnobGetInt(slot) == 5, "a per-server dropdown reads its default");
                check.Expect(t->KnobChoice(self, U("slotb", a), U("Slot", b), vs, labels, 2, 7, 0, U("", c)) < 0, "a dropdown default outside its values is refused");
            }
            Span<byte> d = stackalloc byte[64];
            int txt = t->KnobText(self, U("name", a), U("Name", b), U("hz_snow", c), 0, U("", d));
            byte* got = stackalloc byte[4];
            check.Expect(txt >= 0 && t->KnobGetText(txt, got, 4) == 7 && got[3] == 0 && got[0] == (byte)'h', "text reads back cut to the buffer, its full length returned");
            int pt = t->PointDeclare(self, U("land", a));
            check.Expect(pt >= HookPoints.Builtins.Length && t->PointFire(pt, null) == 0, "a plugin's own point fires with nothing on it");
            int hostPt = HookPoints.DeclareHost("selfcheck.hostpoint");
            check.Expect(hostPt >= 0 && HookPoints.DeclareHost("selfcheck.hostpoint") == hostPt && t->PointFire(hostPt, null) == 0
                         && t->PointAfter(hostPt, null) == -1, "a point CX declared is one id, and no plugin fires it");
            check.Expect(t->PointFire(HookPoints.FrameStart, null) == 0 && t->PointAfter(HookPoints.FrameStart, null) == -1,
                         "a plugin cannot fire a built-in point");
            NativeHost.EndInitForSelfCheck();
            check.Expect(t->KnobToggle(self, U("late", a), U("Late", b), 1, 0, U("", c)) < 0, "a knob after init is refused");
        }
        finally
        {
            NativeHost.ForgetSelfCheck();
            HookPoints.ResetForSelfCheck();
        }
    }

    private static void Servers(Checker check)
    {
        check.Expect(NativeHost.Lookup("1.2.3.4:5121=3;5.6.7.8:5121=0", "5.6.7.8:5121") == "0"
                     && NativeHost.Lookup("1.2.3.4:5121=3", "9.9.9.9:1") == null, "a server's kept value is found, another's is not");
        check.Expect(NativeHost.Store("1.2.3.4:5121=3", "1.2.3.4:5121", "7") == "1.2.3.4:5121=7"
                     && NativeHost.Store("", "a:1", "2") == "a:1=2", "a store replaces the server's value or adds it");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            CxHostTable* t = NativeHost.TableForSelfCheck();
            Span<byte> a = stackalloc byte[64], b = stackalloc byte[64], c = stackalloc byte[64];
            int k = t->KnobInt(self, U("slot", a), U("Slot", b), 0, 16, 5, NativeHost.PerServerFlag, U("Which slot.", c));
            NativeHost.EndInitForSelfCheck();
            var knob = (Knob<int>)KnobFor(g, "slot");
            NativeHost.ServerForSelfCheck("1.1.1.1:5121");
            knob.Set(3);
            NativeHost.ServerForSelfCheck("2.2.2.2:5121");
            check.Expect(t->KnobGetInt(k) == 5, $"a new server starts at the default ({t->KnobGetInt(k)})");
            knob.Set(0);
            NativeHost.ServerForSelfCheck("1.1.1.1:5121");
            check.Expect(t->KnobGetInt(k) == 3, $"the first server gets its own value back ({t->KnobGetInt(k)})");
            NativeHost.ServerForSelfCheck("2.2.2.2:5121");
            check.Expect(t->KnobGetInt(k) == 0, $"and the second its own ({t->KnobGetInt(k)})");
        }
        finally { NativeHost.ForgetSelfCheck(); }
    }

    private static void Shaders(Checker check)
    {
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            var svc = new CX.Services.Plugins.Host.ShaderHost();
            var t = (CX.Services.Plugins.Host.CxShaderTable*)svc.Table("selfcheck");
            Span<byte> a = stackalloc byte[64], b = stackalloc byte[64];
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CX.Services.Plugins.Host.CxShaderTable), "cx.shader says its version and size");
            check.Expect(t->Splice(self, U("no_such_slot", a), U("x", b)) < 0, "a slot with no embedded default is refused");
            int p0 = t->Param(self, U("depth", a)), p1 = t->Param(self, U("tint", a));
            check.Expect(p0 == 0 && p1 == 1 && t->Param(self, U("depth", a)) == 0, "parameters number in order, a repeat returns its own");
            t->SetParam(p1, 1f, 2f, 3f, 4f);
            check.Expect(CX.Services.Plugins.Host.ShaderHost.Values[1] == new System.Numerics.Vector4(1f, 2f, 3f, 4f), "a set parameter is what the renderer reads");
            check.Expect(CX.Services.Plugins.Host.ShaderHost.TryRead(CX.Services.Plugins.Host.ShaderHost.ParamsLibrary, out string lib)
                         && lib.Contains("#define CX_PLUG_TINT uCxPlug[1]", StringComparison.Ordinal), $"the parameter library names each one ({lib})");
            NativeHost.EndInitForSelfCheck();
            check.Expect(t->Param(self, U("late", a)) < 0, "a parameter after init is refused");
        }
        finally
        {
            CX.Services.Plugins.Host.ShaderHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
        }
    }

    private static Knob KnobFor(KnobGroup g, string name) => g.Knobs.First(k => k.Name == name);
}
