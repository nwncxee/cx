using CX.Framework;

namespace CX.Alloy;

/// <summary>A replacement TGA in the development folder is not served the stock DDS's cached build (approved example E1).
/// Oracle: hand-written sources for one resref, a stock DDS in a base BIF and a TGA in the development folder.</summary>
internal static unsafe partial class OwnedTextures
{
    internal static void SelfCheckDevTga(ExtenderLog log)
    {
        var check = new Checker(log, "OwnedTextures.DevTgaApprovedExamples.SelfCheck");
        int svCount = RustHost.P19TexMetaCount();
        ulong[] svKeys = svCount > 0 ? new ulong[svCount] : System.Array.Empty<ulong>();
        RustOwnedTexMetaPod[] svVals = svCount > 0 ? new RustOwnedTexMetaPod[svCount] : System.Array.Empty<RustOwnedTexMetaPod>();
        int svGot = svCount > 0 ? RustHost.P19TexMetaCopyAll(svKeys, svVals) : 0;
        const ulong k0 = 0xD0D0000UL;   // not-an-offset: a test key
        var stockDds = new TexSource(0x7f1, 1, 4, 9, 117);   // not-an-offset: the DDS restype id
        var developmentTga = new TexSource(3, 0, 0, 12, 3);
        try
        {
            RustHost.P19TexMetaClear();
            // Given the client already built a texture from a stock DDS in a base BIF
            var meta = new TexMeta { W = 64, H = 128, Bpp = 4, NumX = 1, NumY = 1, Source = stockDds };
            RustHost.P19TexMetaSet(k0, meta.ToPod());
            check.Expect(WarmMeta(k0, stockDds, out _), "a texture whose name still resolves to the DDS it was built from is served warm");
            // When a TGA of the same name lands in development/ and the engine builds that texture again
            bool warm = WarmMeta(k0, developmentTga, out _);
            // Then the build uses the TGA's pixels, not the cached DDS build
            check.Expect(!warm, "a texture whose name now resolves to the development folder's TGA is not served the DDS build");
            check.Expect(RustHost.P19TexMetaCount() == 0, "the DDS build's record is dropped, so the cold build records the TGA");
        }
        finally
        {
            RustHost.P19TexMetaClear();
            for (int i = 0; i < svGot; i++) RustHost.P19TexMetaSet(svKeys[i], svVals[i]);
        }
        log.Info(check.Ok ? "OwnedTextures.DevTgaApprovedExamples.SelfCheck: passed" : "OwnedTextures.DevTgaApprovedExamples.SelfCheck: FAILED");
    }
}
