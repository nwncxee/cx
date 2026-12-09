using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.texture as a plugin meets it: the table through its own function pointers, a stand-in plugin's offer, upscale
/// and maps callbacks fired the way the registry fires them, and what <c>out</c> refuses. Oracle: sdk/services/cx_texture.h's
/// documented contract, written out here.</summary>
internal static unsafe class TextureHostSelfCheck
{
    /// <summary>What the stand-in callbacks hold: the table they write through, and what they last saw.</summary>
    private sealed class StandInState
    {
        public CxTextureTable* Table;
        public bool RefusedWrongScale, RefusedWrongMap;
    }

    private static readonly StandInState _t = new();

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TextureHost.SelfCheck");
        var g = new KnobGroup("plugin_selfcheck", "Graphics", "Plugins", "Self-check", "a throwaway", false, Effect.Live, null, null, "",
                              register: false);
        var svc = new TextureHost();
        svc.Prepare(null!, log);
        HookPoints.ResetForSelfCheck();
        int self = NativeHost.BeginSelfCheck(g);
        try
        {
            var t = (CxTextureTable*)svc.Table("selfcheck");
            _t.Table = t;
            check.Expect(t->Version == 1 && t->Size == (uint)sizeof(CxTextureTable) && sizeof(CxTextureTable) == 8 + 3 * sizeof(nint),
                         "cx.texture says its version and size, two uints and three pointers as cx_texture.h lays it");
            check.Expect(sizeof(CxTexOffer) == 32 && sizeof(CxTexWork) == 72, $"the contexts lay out as C does ({sizeof(CxTexOffer)}, {sizeof(CxTexWork)})");
            check.Expect(!TextureHost.Upscales && TextureHost.MapsProvided == 0 && TextureHost.Offer("x", TextureHost.KindRgba8, 64, 64, 0) == 0,
                         "with nothing hooked no texture is offered and no map is provided");
            check.Expect(t->ProvideMaps(self, 0x8, 1) < 0, "a map bit the header does not name is refused");
            check.Expect(t->ProvideMaps(self, TextureHost.MapNormal | TextureHost.MapHeight, 42) == 0, "maps are provided in init");
            check.Expect(HookPoints.On(TextureHost.OfferPoint, HookPoints.PhaseBefore, &Offer, null) == 0
                         && HookPoints.On(TextureHost.UpscalePoint, HookPoints.PhaseReplace, &Upscale, null) == 0
                         && HookPoints.On(TextureHost.MapsPoint, HookPoints.PhaseReplace, &Maps, null) == 0, "the three points take callbacks");
            NativeHost.EndInitForSelfCheck();
            check.Expect(t->ProvideMaps(self, TextureHost.MapNormal, 1) < 0 && TextureHost.MapsVariant == 42, "maps after init are refused");
            check.Expect(TextureHost.Upscales && TextureHost.MapsProvided == (TextureHost.MapNormal | TextureHost.MapHeight),
                         "hooked, the upscale is on and the provided maps are read");
            check.Expect(TextureHost.Offer("cx_sc_tex", TextureHost.KindRgba8, 64, 32, TextureHost.FlagWrap) == 7
                         && TextureHost.Offer("cx_sc_tex", TextureHost.KindRgba8, 16, 16, 0) == 0, "the offer's variant comes back, 0 where it declines");
            Upscaled(check);
            Mapped(check);
            check.Expect(t->Out(null, 0, 2, 2) == null, "out outside a rebuild is refused");
        }
        finally
        {
            _t.Table = null;
            TextureHost.ForgetSelfCheck();
            NativeHost.ForgetSelfCheck();
            HookPoints.ResetForSelfCheck();
        }
        log.Info(check.Ok ? "TextureHost.SelfCheck: passed" : "TextureHost.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void Upscaled(Checker check)
    {
        byte[] src = new byte[4 * 2 * 4];
        for (int i = 0; i < src.Length; i++) src[i] = (byte)(i * 7);
        byte[]?[] img = new byte[]?[4];
        int[] iw = new int[4], ih = new int[4];
        ulong variant = 7;
        bool ok = TextureHost.Run(TextureHost.UpscalePoint, "cx_sc_tex", TextureHost.KindRgba8, 4, 2, 0, 0, src, ref variant, img, iw, ih,
                                  out string note, out string why);
        bool nearest = img[0] is { Length: 8 * 4 * 4 };
        for (int y = 0; nearest && y < 4; y++)
            for (int x = 0; x < 8; x++)
                for (int c = 0; c < 4; c++) nearest &= img[0]![At(x, y, 8, c)] == src[At(x / 2, y / 2, 4, c)];
        check.Expect(ok && nearest && iw[0] == 8 && ih[0] == 4 && variant == 9 && note == "stand-in 2x",
                     $"the upscale's image, size, variant and note come back ({ok}, {iw[0]}x{ih[0]}, {variant}, '{note}', '{why}')");
        check.Expect(_t.RefusedWrongScale && _t.RefusedWrongMap, "out refuses a size that is not a whole 2..4x and a map on the upscale");
        check.Expect(TextureHost.UpscaleFits(4, 2, 16, 8) && !TextureHost.UpscaleFits(4, 2, 20, 10), "4x fits, 5x does not");
    }

    private static void Mapped(Checker check)
    {
        byte[] src = new byte[4 * 4 * 4];
        byte[]?[] img = new byte[]?[4];
        int[] iw = new int[4], ih = new int[4];
        ulong variant = 42;
        bool ok = TextureHost.Run(TextureHost.MapsPoint, "cx_sc_tex", TextureHost.KindRgba8, 4, 4, 0, TextureHost.MapsProvided, src,
                                  ref variant, img, iw, ih, out _, out string why);
        int nb = TextureHost.BufferOf((int)TextureHost.MapNormal), hb = TextureHost.BufferOf((int)TextureHost.MapHeight);
        check.Expect(ok && img[nb] is { Length: 64 } nrm && nrm[2] == 255 && img[hb] is { Length: 4 } && iw[hb] == 1
                     && img[TextureHost.BufferOf((int)TextureHost.MapRough)] == null && img[0] == null,
                     $"the maps asked for come back at their own sizes, and only those ({ok}, '{why}')");
        img[0] = [1];
        ok = TextureHost.Run(TextureHost.MapsPoint, "cx_sc_none", TextureHost.KindRgba8, 4, 4, 0, TextureHost.MapsProvided, src,
                             ref variant, img, iw, ih, out _, out why);
        check.Expect(!ok && why == "no model" && img[0] == null, $"a plugin that writes nothing fails with its reason ({why})");
    }

    /// <summary>Channel <paramref name="c"/> of texel (<paramref name="x"/>, <paramref name="y"/>) in a <paramref name="w"/> wide RGBA8 image.</summary>
    private static int At(int x, int y, int w, int c) => (y * w + x) * 4 + c;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Offer(void* user, void* ctx)
    {
        var o = (CxTexOffer*)ctx;
        if (o->Width >= 32) o->Variant = 7;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Upscale(void* user, void* ctx)
    {
        var c = (CxTexWork*)ctx;
        _t.RefusedWrongScale = _t.Table->Out(ctx, 0, c->Width * 2, c->Height * 3) == null;
        _t.RefusedWrongMap = _t.Table->Out(ctx, (int)TextureHost.MapNormal, c->Width, c->Height) == null;
        int w = c->Width * 2, h = c->Height * 2;
        byte* o = _t.Table->Out(ctx, 0, w, h);
        if (o == null) return 0;
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                for (int k = 0; k < 4; k++) o[At(x, y, w, k)] = c->Src[At(x / 2, y / 2, c->Width, k)];
        c->Variant = 9;
        c->Note = (byte*)Unsafe.AsPointer(ref MemoryMarshal.GetReference("stand-in 2x\0"u8));
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Maps(void* user, void* ctx)
    {
        var c = (CxTexWork*)ctx;
        if (Marshal.PtrToStringUTF8((IntPtr)c->Resref) == "cx_sc_none")
        {
            c->Why = (byte*)Unsafe.AsPointer(ref MemoryMarshal.GetReference("no model\0"u8));
            return 0;
        }
        byte* n = _t.Table->Out(ctx, (int)TextureHost.MapNormal, c->Width, c->Height);
        for (int i = 0; n != null && i < c->Width * c->Height * 4; i += 4) { n[i] = 128; n[i + 1] = 128; n[i + 2] = 255; n[i + 3] = 255; }
        _t.Table->Out(ctx, (int)TextureHost.MapHeight, 1, 1);
        _t.Table->Out(ctx, (int)TextureHost.MapRough, 1, 1);   // not asked for: refused
        return 0;
    }
}
