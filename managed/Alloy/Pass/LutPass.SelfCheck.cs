using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

internal static unsafe partial class LutPass
{
    /// <summary>Off-device checks for 3D LUT parsing (.cube, TGA strip, Hald CLUT, cx_lut.2da), server policy,
    /// 4-level precedence resolution, resource loading, and smooth crossfading. Oracle: hand-crafted cube/TGA bytes
    /// and expected texel coordinates / blend weights computed directly from the spec.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LutPass.SelfCheck");
        TexRegistry.StandInRead? savedRead = TexRegistry.ResourceStandIn;
        try
        {
            CheckKnobsAndShader(check);
            CheckCubeParser(check);
            CheckTgaParser(check);
            CheckTable2da(check);
            CheckPolicyAndPrecedence(check);
            CheckCrossfade(check);
            CheckResourceLoading(check);
        }
        finally
        {
            TexRegistry.ResourceStandIn = savedRead;
            LutPolicy.ClearAll();
            ServerPolicy.Clear();
        }
        log.Info(check.Ok ? "LutPass.SelfCheck: passed" : "LutPass.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void CheckKnobsAndShader(Checker check)
    {
        check.Expect(Lut.G.Name == "lut" && Lut.G.Master == Lut.Enabled && Lut.Enabled.Default,
            "lut group declares enabled master defaulting on");
        check.Expect(ServerPolicy.Holdable(Lut.Enabled) && ServerPolicy.Holdable(Lut.Name)
                  && ServerPolicy.Holdable(Lut.Strength) && ServerPolicy.Holdable(Lut.Fade),
            "every lut knob is server-holdable");
        check.Expect(PostChain.ResolveFs.Contains("CxApplyLut(", StringComparison.Ordinal)
                  && PostChain.ResolveFs.IndexOf("CxApplyLut(outc)", StringComparison.Ordinal)
                     > PostChain.ResolveFs.IndexOf("vec3 outc = CxEncode(c);", StringComparison.Ordinal)
                  && PostChain.ResolveFs.IndexOf("CxApplyLut(outc)", StringComparison.Ordinal)
                     < PostChain.ResolveFs.IndexOf("CxDither(outc", StringComparison.Ordinal),
            "resolve applies the 3D LUT in display space after sRGB encode and before dithering");
    }

    private static void CheckCubeParser(Checker check)
    {
        // Hand-written 2x2x2 channel-swap cube: (r,g,b) -> (b, r, g) with custom domain [0.1, 0.9]
        const string validCube = """
            # Test 3D LUT
            TITLE "Channel Swap"
            DOMAIN_MIN 0.1 0.1 0.1
            DOMAIN_MAX 0.9 0.9 0.9
            LUT_3D_SIZE 2

            0.0 0.0 0.0
            0.0 1.0 0.0
            0.0 0.0 1.0
            0.0 1.0 1.0
            1.0 0.0 0.0
            1.0 1.0 0.0
            1.0 0.0 1.0
            1.0 1.0 1.0
            """;
        bool ok = LutFormat.TryParseCube("lut_swap", Encoding.UTF8.GetBytes(validCube), out LutCube? cube, out string why);
        check.Expect(ok && cube != null && cube.Size == 2 && cube.Source == "cube" && cube.Texels.Length == 8,
            $"valid 2x2x2 .cube parses ({why})");
        if (cube != null)
        {
            // Entry (r=1, g=0, b=0) -> index 1 -> (0, 1, 0)
            LutTexel r1 = cube.Texels[1];
            // Entry (r=0, g=0, b=1) -> index 4 -> (1, 0, 0)
            LutTexel b1 = cube.Texels[4];
            check.Expect((float)r1.R == 0f && (float)r1.G == 1f && (float)r1.B == 0f && (float)r1.A == 1f,
                "cube ordering puts R fastest: (1,0,0) lands at index 1");
            check.Expect((float)b1.R == 1f && (float)b1.G == 0f && (float)b1.B == 0f,
                "cube ordering puts B slowest: (0,0,1) lands at index 4");

            // Exact domain mapping oracle:
            // N=2 => half=0.25, span=0.5; domain=[0.1, 0.9] (width 0.8) => scale = 0.5/0.8 = 0.625, bias = 0.25 - 0.1*0.625 = 0.1875
            Vector3 sc = cube.Scale, bi = cube.Bias;
            Vector3 atMin = cube.DomainMin * sc + bi;
            Vector3 atMax = cube.DomainMax * sc + bi;
            check.Expect(MathF.Abs(sc.X - 0.625f) < 1e-5f && MathF.Abs(bi.X - 0.1875f) < 1e-5f
                      && MathF.Abs(atMin.X - 0.25f) < 1e-5f && MathF.Abs(atMax.X - 0.75f) < 1e-5f,
                $"domain scale/bias maps [0.1, 0.9] -> [0.25, 0.75] (got scale={sc.X:F4}, bias={bi.X:F4})");
        }

        // Reject invalid cubes
        check.Expect(!LutFormat.TryParseCube("a", Encoding.UTF8.GetBytes("LUT_1D_SIZE 256\n0 0 0\n"), out _, out string w1) && w1.Contains("1D"),
            "1D .cube LUT is rejected with clear reason");
        check.Expect(!LutFormat.TryParseCube("b", Encoding.UTF8.GetBytes("LUT_3D_SIZE 66\n"), out _, out _),
            "cube size > 65 is rejected");
        check.Expect(!LutFormat.TryParseCube("c", Encoding.UTF8.GetBytes("LUT_3D_SIZE 2\n0 0 0\n"), out _, out _),
            "truncated .cube is rejected");
        check.Expect(!LutFormat.TryParseCube("d", Encoding.UTF8.GetBytes("DOMAIN_MIN 1 0 0\nDOMAIN_MAX 0.5 1 1\nLUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n"), out _, out _),
            "inverted DOMAIN_MIN >= DOMAIN_MAX is rejected");
        check.Expect(!LutFormat.TryParseCube("e", Encoding.UTF8.GetBytes("not a cube file at all\n"), out _, out _),
            "plain non-LUT text file is rejected");
    }

    private static void CheckTgaParser(Checker check)
    {
        // Build a 16x4 (N=4) 2D horizontal strip TGA in BOTH bottom-up (descriptor 0x00) and top-down (descriptor 0x20)
        // encoding (r,g,b) -> (b, r, g) at 24-bit and 32-bit.
        byte[] stripBottomUp = BuildStripTga(4, bpp: 24, topDown: false);
        byte[] stripTopDown = BuildStripTga(4, bpp: 32, topDown: true);

        check.Expect(LutFormat.TryParseTga("strip_bu", stripBottomUp, out LutCube? cBu, out string wBu)
                  && cBu != null && cBu.Size == 4 && cBu.Source == "tga-strip",
            $"24-bit bottom-up 16x4 TGA strip parses ({wBu})");
        check.Expect(LutFormat.TryParseTga("strip_td", stripTopDown, out LutCube? cTd, out string wTd)
                  && cTd != null && cTd.Size == 4 && cTd.Source == "tga-strip",
            $"32-bit top-down 16x4 TGA strip parses ({wTd})");

        if (cBu != null && cTd != null)
        {
            // Verify texel (r=1, g=2, b=3): expected output = (b/3, r/3, g/3) = (1, 1/3, 2/3)
            int idx = 1 + 2 * 4 + 3 * 16;
            LutTexel tBu = cBu.Texels[idx], tTd = cTd.Texels[idx];
            bool matchBu = MathF.Abs((float)tBu.R - 1f) < 0.01f
                        && MathF.Abs((float)tBu.G - 1f / 3f) < 0.01f
                        && MathF.Abs((float)tBu.B - 2f / 3f) < 0.01f;
            bool agree = tBu.R == tTd.R && tBu.G == tTd.G && tBu.B == tTd.B;
            check.Expect(matchBu && agree,
                "bottom-up and top-down TGA strips decode to identical 3D texels with correct G-axis orientation");
        }

        // Build an 8x8 Hald CLUT (L=2 => N=4, 64 pixels) top-down encoding (r,g,b) -> (g, b, r)
        byte[] hald = BuildHaldTga(level: 2, topDown: true);
        check.Expect(LutFormat.TryParseTga("hald2", hald, out LutCube? cHald, out string wHald)
                  && cHald != null && cHald.Size == 4 && cHald.Source == "tga-hald",
            $"8x8 Hald CLUT (L=2 -> 4³) TGA parses ({wHald})");
        if (cHald != null)
        {
            int idx = 1 + 2 * 4 + 3 * 16; // (r=1, g=2, b=3) -> (g=2/3, b=1, r=1/3)
            LutTexel th = cHald.Texels[idx];
            check.Expect(MathF.Abs((float)th.R - 2f / 3f) < 0.01f
                      && MathF.Abs((float)th.G - 1f) < 0.01f
                      && MathF.Abs((float)th.B - 1f / 3f) < 0.01f,
                "Hald CLUT maps scanline order to (r, g, b) cube texels");
        }

        // Reject arbitrary non-LUT TGA dimensions (e.g. 20x10)
        byte[] badDims = BuildRawTga(20, 10, bpp: 24, descriptor: 32);
        check.Expect(!LutFormat.TryParseTga("bad_dims", badDims, out _, out _),
            "non-LUT TGA dimensions 20x10 are rejected");
    }

    private static void CheckTable2da(Checker check)
    {
        const string table = """
            2DA V2.0

               Area       Lut        Strength  Fade
            0  ar_crypt   lut_crypt  0.85      1.5
            1  ar_bright  none       ****      ****
            2  *          lut_base   0.5       0.25
            """;
        var (areas, wild) = LutFormat.ParseTable2da(table);
        check.Expect(areas.TryGetValue("ar_crypt", out LutAreaRule crypt)
                  && crypt.ResRef == "lut_crypt" && crypt.Strength == 0.85f && crypt.Fade == 1.5f,
            "cx_lut.2da parses area resref, LUT, strength, and fade");
        check.Expect(areas.TryGetValue("ar_bright", out LutAreaRule bright)
                  && bright.ResRef == "" && bright.Strength == null && bright.Fade == null,
            "cx_lut.2da treats 'none' as explicit disable and **** as omitted optional columns");
        check.Expect(wild is { ResRef: "lut_base", Strength: 0.5f, Fade: 0.25f },
            "cx_lut.2da parses '*' wildcard fallback row");
    }

    private static void CheckPolicyAndPrecedence(Checker check)
    {
        LutPolicy.Register(static () => true);
        ServerPolicy.Clear();

        check.Expect(ServerPolicy.Set(LutPolicy.AreaPolicyKey("ar_crypt"), "lut_crypt"),
            "bare resref per-area policy line applies");
        check.Expect(LutPolicy.TryFindForArea("AR_CRYPT", out LutAreaRule r1) && r1.ResRef == "lut_crypt" && r1.Strength == null,
            "area policy lookup is case-insensitive");
        check.Expect(ServerPolicy.Set(LutPolicy.AreaPolicyKey("ar_swamp"), "{\"resref\":\"lut_swamp\",\"strength\":0.75,\"fade\":2.0}"),
            "JSON per-area policy line with strength and fade applies");
        check.Expect(LutPolicy.TryFindForArea("ar_swamp", out LutAreaRule r2) && r2.ResRef == "lut_swamp" && r2.Strength == 0.75f && r2.Fade == 2f,
            "JSON per-area rule preserves strength and fade");
        check.Expect(ServerPolicy.Set(LutPolicy.AreaPolicyKey("ar_clean"), "none")
                  && LutPolicy.TryFindForArea("ar_clean", out LutAreaRule r3) && r3.ResRef == "",
            "'none' per-area rule stores explicit disable");
        check.Expect(!ServerPolicy.Set(LutPolicy.AreaPolicyKey("ar_bad"), "{\"resref\":\"ok\",\"strength\":2.5}"),
            "out-of-range JSON strength is refused");
        check.Expect(!ServerPolicy.Set(LutPolicy.AreaPolicyKey("ar_bad2"), "has spaces"),
            "malformed LUT resref is refused");
        check.Expect(!LutPolicy.SetArea("ar_bad3", "{\"resref\":\"\\udc00\"}"),
            "a lone surrogate escape in the LUT JSON is refused, not thrown");

        // Precedence checks
        var areaPolicy = new LutAreaRule("lut_pol_area", 0.9f, 1.2f);
        var tableArea = new LutAreaRule("lut_2da_area", 0.7f, null);
        var tableWild = new LutAreaRule("lut_2da_wild", 0.4f, null);

        ResolvedSpec s1 = ResolveSpec(true, "ar_x", areaPolicy, "lut_global", true, 0.8f, 0.5f, tableArea, tableWild, out _);
        check.Expect(s1.ResRef == "lut_pol_area" && s1.Strength == 0.9f && s1.Fade == 1.2f && s1.Source == "policy:area",
            "precedence 1: per-area policy beats global policy, 2DA, and player");

        ResolvedSpec s2 = ResolveSpec(true, "ar_x", null, "lut_global", true, 0.8f, 0.5f, tableArea, tableWild, out _);
        check.Expect(s2.ResRef == "lut_global" && s2.Strength == 0.8f && s2.Source == "policy:global",
            "precedence 2: server-held lut.name beats 2DA and player");

        ResolvedSpec s2None = ResolveSpec(true, "ar_x", null, "none", true, 0.8f, 0.5f, tableArea, tableWild, out _);
        check.Expect(s2None.ResRef == "" && s2None.Source == "policy:global(none)",
            "server-held 'none' suppresses 2DA fallback");

        ResolvedSpec s3 = ResolveSpec(true, "ar_x", null, "lut_player", false, 0.8f, 0.5f, tableArea, tableWild, out _);
        check.Expect(s3.ResRef == "lut_2da_area" && s3.Strength == 0.7f && s3.Fade == 0.5f,
            "precedence 3a: cx_lut.2da area row beats wildcard and player");

        ResolvedSpec s3w = ResolveSpec(true, "ar_x", null, "lut_player", false, 0.8f, 0.5f, null, tableWild, out _);
        check.Expect(s3w.ResRef == "lut_2da_wild" && s3w.Strength == 0.4f,
            "precedence 3b: cx_lut.2da '*' wildcard beats local player knob");

        ResolvedSpec s4 = ResolveSpec(true, "ar_x", null, "lut_player", false, 0.8f, 0.5f, null, null, out _);
        check.Expect(s4.ResRef == "lut_player" && s4.Source == "player",
            "precedence 4: local player lut.name applies when no server/2DA rule matches");

        ResolvedSpec sOff = ResolveSpec(false, "ar_x", areaPolicy, "lut_global", true, 0.8f, 0.5f, tableArea, tableWild, out _);
        check.Expect(sOff.ResRef == "" && sOff.Strength == 0f && sOff.Source == "disabled",
            "lut.enabled=0 disables all LUT sources");

        // Wildcard release
        ServerPolicy.Set(LutPolicy.AreaPolicyKey("*"), "");
        check.Expect(LutPolicy.Count == 0, "wildcard release clears all per-area LUT policy rules");
    }

    private static void CheckCrossfade(Checker check)
    {
        var cubeA = new LutCube { ResRef = "a", Source = "cube", Size = 2, DomainMin = Vector3.Zero, DomainMax = Vector3.One, Texels = new LutTexel[8] };
        var cubeB = new LutCube { ResRef = "b", Source = "cube", Size = 2, DomainMin = Vector3.Zero, DomainMax = Vector3.One, Texels = new LutTexel[8] };
        var f = default(LutFadeState);

        // Initial frame snaps cleanly to cubeA @ 1.0
        StepFade(ref f, cubeA, 1f, 1f, 10.0, out LutCube? c, out float cw, out LutCube? p, out float pw);
        check.Expect(ReferenceEquals(c, cubeA) && MathF.Abs(cw - 1f) < 1e-5f && p == null && pw == 0f,
            "first frame snaps directly to initial LUT without fading from ungraded");

        // Switch to cubeB with fade=0.2s; step by 0.1s (midpoint: SmoothStep(0.5) = 0.5)
        StepFade(ref f, cubeB, 0.8f, 0.2f, 10.0, out c, out cw, out p, out pw);
        check.Expect(ReferenceEquals(p, cubeA) && MathF.Abs(pw - 1f) < 1e-5f && cw == 0f,
            "transition starts at 100% outgoing LUT");

        StepFade(ref f, cubeB, 0.8f, 0.2f, 10.1, out c, out cw, out p, out pw);
        check.Expect(ReferenceEquals(c, cubeB) && ReferenceEquals(p, cubeA)
                  && MathF.Abs(pw - 0.5f) < 1e-5f && MathF.Abs(cw - 0.4f) < 1e-5f,
            $"midpoint crossfade blends A(0.5) + B(0.4) (got prev={pw:F3}, cur={cw:F3})");

        // Large time gap (5s loading screen) is clamped to MaxStepDt (0.1s) so transition completes cleanly at t=1.0
        StepFade(ref f, cubeB, 0.8f, 0.2f, 15.1, out c, out cw, out p, out pw);
        check.Expect(ReferenceEquals(c, cubeB) && MathF.Abs(cw - 0.8f) < 1e-5f && p == null && pw == 0f,
            "crossfade settles onto cubeB @ 0.8 and drops outgoing LUT");

        // Fade=0 snaps instantaneously
        StepFade(ref f, cubeA, 0.6f, 0f, 15.2, out c, out cw, out p, out pw);
        check.Expect(ReferenceEquals(c, cubeA) && MathF.Abs(cw - 0.6f) < 1e-5f && p == null && pw == 0f,
            "fade=0 switches instantaneously");

        // Fade out to null
        StepFade(ref f, null, 0f, 0.2f, 15.2, out c, out cw, out p, out pw);
        StepFade(ref f, null, 0f, 0.2f, 15.3, out c, out cw, out p, out pw);
        check.Expect(c == null && cw == 0f && ReferenceEquals(p, cubeA) && MathF.Abs(pw - 0.3f) < 1e-5f,
            $"fade out to none halves outgoing weight at midpoint (got {pw:F3})");
    }

    private static void CheckResourceLoading(Checker check)
    {
        byte[] cubeBytes = Encoding.UTF8.GetBytes("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n");
        byte[] tgaBytes = BuildStripTga(4, bpp: 24, topDown: true);
        TexRegistry.ResourceStandIn = (string resref, ushort resType, out string? why) =>
        {
            why = null;
            if (resref == "lut_txt_ok" && resType == ResTypes.Txt) return cubeBytes;
            if (resref == "lut_tga_ok" && resType == ResTypes.Tga) return tgaBytes;
            // Non-LUT .txt alongside valid .tga: must fall through to .tga!
            if (resref == "lut_both" && resType == ResTypes.Txt) return Encoding.UTF8.GetBytes("readme text");
            if (resref == "lut_both" && resType == ResTypes.Tga) return tgaBytes;
            return null;
        };

        LutCube? c1 = LoadCubeFromResources("lut_txt_ok", out string? e1);
        check.Expect(c1 != null && c1.Source == "cube" && c1.Size == 2 && e1 == null,
            $"LoadCubeFromResources loads .txt (.cube) ({e1})");

        LutCube? c2 = LoadCubeFromResources("lut_tga_ok", out string? e2);
        check.Expect(c2 != null && c2.Source == "tga-strip" && c2.Size == 4 && e2 == null,
            $"LoadCubeFromResources loads .tga strip ({e2})");

        LutCube? c3 = LoadCubeFromResources("lut_both", out string? e3);
        check.Expect(c3 != null && c3.Source == "tga-strip" && e3 == null,
            "non-LUT .txt falls through cleanly to sibling .tga");

        LutCube? cMiss = LoadCubeFromResources("lut_missing", out string? eMiss);
        check.Expect(cMiss == null && eMiss != null && eMiss.Contains("not found"),
            "missing LUT reports a clear diagnostic error");
    }

    /// <summary>Synthesize an uncompressed TGA 2D strip (W=N*N, H=N) encoding (r,g,b) -> (b, r, g).</summary>
    internal static byte[] BuildStripTga(int n, int bpp, bool topDown)
    {
        int w = n * n, h = n, px = bpp / 8;
        byte[] buf = BuildRawTga(w, h, bpp, (byte)(topDown ? 32 : 0));
        float denom = n - 1;
        for (int b = 0; b < n; b++)
        {
            for (int g = 0; g < n; g++)
            {
                int row = topDown ? g : h - 1 - g;
                for (int r = 0; r < n; r++)
                {
                    int x = b * n + r;
                    int at = 18 + (row * w + x) * px;
                    // TGA stores BGR(A) on disk; output color is (R=b, G=r, B=g)
                    byte outR = (byte)MathF.Round(b / denom * 255f);
                    byte outG = (byte)MathF.Round(r / denom * 255f);
                    byte outB = (byte)MathF.Round(g / denom * 255f);
                    buf[at] = outB;
                    buf[at + 1] = outG;
                    buf[at + 2] = outR;
                    if (px == 4) buf[at + 3] = 255;
                }
            }
        }
        return buf;
    }

    /// <summary>Synthesize an uncompressed 24-bit Hald CLUT TGA of level <paramref name="level"/> encoding (r,g,b) -> (g, b, r).</summary>
    internal static byte[] BuildHaldTga(int level, bool topDown)
    {
        int n = level * level, side = level * level * level;
        byte[] buf = BuildRawTga(side, side, 24, (byte)(topDown ? 32 : 0));
        float denom = n - 1;
        for (int b = 0; b < n; b++)
        {
            for (int g = 0; g < n; g++)
            {
                for (int r = 0; r < n; r++)
                {
                    int idx = r + g * n + b * n * n;
                    int x = idx % side;
                    int y = idx / side;
                    int row = topDown ? y : side - 1 - y;
                    int at = 18 + (row * side + x) * 3;
                    byte outR = (byte)MathF.Round(g / denom * 255f);
                    byte outG = (byte)MathF.Round(b / denom * 255f);
                    byte outB = (byte)MathF.Round(r / denom * 255f);
                    buf[at] = outB;
                    buf[at + 1] = outG;
                    buf[at + 2] = outR;
                }
            }
        }
        return buf;
    }

    private static byte[] BuildRawTga(int w, int h, int bpp, byte descriptor)
    {
        int px = bpp / 8;
        var buf = new byte[18 + w * h * px];
        buf[2] = 2; // uncompressed true-color
        buf[12] = (byte)(w & 255);
        buf[13] = (byte)((w >> 8) & 255);
        buf[14] = (byte)(h & 255);
        buf[15] = (byte)((h >> 8) & 255);
        buf[16] = (byte)bpp;
        buf[17] = descriptor;
        return buf;
    }
}
