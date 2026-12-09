using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>The <c>cx.look</c> table as a plugin meets it, through its own function pointers: one classifier, only inside
/// init; the classifier sees the recipe's facts and names and its lanes come back; no classifier answers zero lanes; the
/// mesh queries answer 0 for a recipe with no mesh. Oracle: sdk/services/cx_look.h, written out here.</summary>
internal static unsafe class LookHostSelfCheck
{
    /// <summary>What the stand-in classifier saw.</summary>
    private sealed class SeenState
    {
        public string Texture = "", Node = "", Model = "";
        public uint Flags, Size;
        public float Radius;
    }

    private static readonly SeenState _seen = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Stand(void* user, CxLookRecipe* r, uint* lanes)
    {
        _seen.Texture = Marshal.PtrToStringUTF8((IntPtr)r->Texture) ?? "";
        _seen.Node = Marshal.PtrToStringUTF8((IntPtr)r->Node) ?? "";
        _seen.Model = Marshal.PtrToStringUTF8((IntPtr)r->Model) ?? "";
        _seen.Flags = r->Flags;
        _seen.Size = r->Size;
        _seen.Radius = r->Radius;
        lanes[0] = (uint)r->Recipe + (uint)(nint)user;
        lanes[1] = 0xDEADBEEFu;
    }

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LookHost.SelfCheck");
        var g = new KnobGroup("plugin_lookcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            var t = (CxLookTable*)new LookHost().Table("selfcheck");
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxLookTable), "cx.look says its version and size");
            check.Expect(t->Classifier(self, null, null) < 0, "a null classifier is refused");
            check.Expect(t->Classifier(self, &Stand, (void*)7) == 0 && LookHost.Active, "a classifier registers inside init");
            NativeHost.EndInitForSelfCheck();
            check.Expect(t->Classifier(self, &Stand, null) < 0, "a classifier after init is refused");

            var rec = new CxLookRecipe { Recipe = 5, Flags = LookHost.FlagLit | LookHost.FlagCutout, Radius = 2.5f };
            string longName = new string('x', 300) + "é";
            LookHost.Classify(ref rec, "tno01_leaf", "", longName, out uint x, out uint y);
            check.Expect(x == 12u && y == 0xDEADBEEFu, $"the classifier's lanes come back ({x}, {y:X})");
            check.Expect(_seen.Texture == "tno01_leaf" && _seen.Node == "" && _seen.Model.Length == 255,
                         $"names cross as UTF-8, a long one cut ('{_seen.Texture}', {_seen.Model.Length})");
            check.Expect(_seen.Flags == (LookHost.FlagLit | LookHost.FlagCutout) && _seen.Radius == 2.5f
                         && _seen.Size == (uint)sizeof(CxLookRecipe), "the recipe's facts and size reach it");
            check.Expect(rec.Texture == null && rec.Node == null && rec.Model == null, "no name pointer outlives the call");

            LookHost.SetForSelfCheck(null, null);
            LookHost.Classify(ref rec, "a", "b", "c", out x, out y);
            check.Expect(x == 0 && y == 0 && !LookHost.Active, "no classifier answers zero lanes");
            check.Expect(t->UpShare(-1, 0.7f) == 0f && t->SurfaceShare(DrawRecipe.Max, ~0UL) == 0f,
                         "the mesh queries answer 0 for a recipe out of range");
        }
        finally
        {
            LookHost.SetForSelfCheck(null, null);
            NativeHost.ForgetSelfCheck();
        }
        log.Info(check.Ok ? "LookHost.SelfCheck: passed" : "LookHost.SelfCheck: FAILED");
        return check.Ok;
    }
}
