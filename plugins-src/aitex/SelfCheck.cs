// /aitexcheck: the plugin's pure pixel logic, checked off-device (no model, no GPU).
using static CX.Plugins.Aitex.Pixels;

namespace CX.Plugins.Aitex;

/// <summary>The checks the upscale and the derived maps carried in CX, moved with them. Oracle: the properties each
/// rebuild promises (flat stays flat, no ringing past the sharpen, a cutout stays binary, a PLT layer never blends),
/// written out here.</summary>
internal static class SelfCheck
{
    /// <summary>Runs every check; one line each in <paramref name="lines"/>, "ok" or "FAIL" first.</summary>
    internal static bool Run(List<string> lines)
    {
        bool all = true;
        void Expect(bool ok, string what) { all &= ok; lines.Add((ok ? "ok: " : "FAIL: ") + what); }

        byte[] flat = new byte[8 * 8 * 4];
        Array.Fill(flat, (byte)120);
        byte[] f2 = Upscale2x(flat, 8, 8, true, false);
        Expect(f2.Length == 16 * 16 * 4 && Array.TrueForAll(f2, b => b == 120), "a flat texture upscales flat");
        byte[] step = new byte[8 * 8 * 4];
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 8; x++)
                for (int c = 0; c < 4; c++) step[At(x, y, 8, c)] = x < 4 ? (byte)40 : (byte)200;
        byte[] s2 = Upscale2x(step, 8, 8, false, true);
        bool inside = true, binary = true;
        for (int i = 0; i < s2.Length; i += 4)
        {
            for (int c = 0; c < 3; c++) inside &= s2[i + c] >= 40 - 40 * Sharpen && s2[i + c] <= 200 + 55;
            binary &= s2[i + 3] is 0 or 255;
        }
        Expect(inside, "a step's upscale rings no further than the sharpen allows");
        Expect(binary, "a hard cutout's alpha stays 0 or 255");
        byte[] a4 = Ai.AlphaUp(step, 8, 8, 4, false, true);
        bool a4binary = a4.Length == 32 * 32 * 4;
        for (int i = 3; i < a4.Length; i += 4) a4binary &= a4[i] is 0 or 255;
        Expect(a4binary, "the 4x alpha of a hard cutout stays 0 or 255");
        Expect(Array.TrueForAll(Ai.DetailMap(flat, 8, 8, true), d => d == 0f), "a flat texture has no detail for the AI to take");

        Plt(Expect);

        Expect(Ai.Factor(512, 256, false) == 2 && Ai.Factor(1024, 256, true) == 2, "the classic way and a texture over 512 px take 2x");
        ulong classic = Plugin.Variant(false, 2, 1, 1f), ai2 = Plugin.Variant(true, 2, 1, 1f), ai4 = Plugin.Variant(true, 4, 1, 1f);
        Expect(classic != ai2 && ai2 != ai4 && Plugin.Variant(true, 4, 0, 1f) != ai4 && Plugin.Variant(true, 4, 1, 0.5f) != ai4
               && classic != 0 && Plugin.Variant(false, 2, 0, 0.3f) == classic,
               "the variant tells AI from classic, each scale, model and protection apart, and the classic one ignores the AI's rows");
        Expect(Plugin.Covers(512, 512, 256) && !Plugin.Covers(512, 1024, 256) && !Plugin.Covers(512, 512, 16) && !Plugin.Covers(0, 64, 64),
               "the upscale row covers textures up to its size and none under the smallest side");

        float[] up = new float[4 * 4 * 4];
        for (int i = 2; i < up.Length; i += 4) up[i] = 1f;
        byte[] n = Maps.Encode(up);
        Expect(n[0] is 127 or 128 && n[1] is 127 or 128 && n[2] == 255 && n[3] == 255, $"a straight-up normal encodes flat ({n[0]}, {n[1]}, {n[2]})");
        byte[] hgt = Maps.Height(n, 4, 4, true);
        bool level = true;
        for (int i = 0; i < hgt.Length; i += 4) level &= hgt[i] == hgt[0];
        Expect(level, "a flat normal map describes a level height field");
        byte[] grey = new byte[4 * 4 * 4];
        Array.Fill(grey, (byte)128);
        byte[] r = Maps.Rough(n, grey, 4, 4, true);
        bool range = true;
        for (int i = 0; i < r.Length; i += 4) range &= r[i] >= (byte)(0.28f * 255f) && r[i] <= (byte)(0.9f * 255f + 0.5f);
        Expect(range, "roughness stays inside its range");
        return all;
    }

    /// <summary>Two layers side by side never blend at their edge, and a gradient stays inside its range and keeps its layer.</summary>
    private static void Plt(Action<bool, string> expect)
    {
        const int n = 8;
        byte[] split = new byte[n * n * 2];
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++)
            {
                split[Ix(x, y, n) * 2] = x < n / 2 ? (byte)30 : (byte)220;
                split[Ix(x, y, n) * 2 + 1] = x < n / 2 ? (byte)2 : (byte)7;
            }
        byte[] up = PltUp2x(split, n, n, false);
        bool kept = true;
        for (int y = 0; y < n * 2; y++)
            for (int x = 0; x < n * 2; x++)
                kept &= up[Ix(x, y, n * 2) * 2] == split[Ix(x / 2, y / 2, n) * 2] && up[Ix(x, y, n * 2) * 2 + 1] == split[Ix(x / 2, y / 2, n) * 2 + 1];
        expect(kept, "two PLT layers side by side upscale with no intensity crossing their edge and each texel's own layer");
        byte[] ramp = new byte[n * n * 2];
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++) { ramp[Ix(x, y, n) * 2] = (byte)(40 + x * 20); ramp[Ix(x, y, n) * 2 + 1] = 4; }
        byte[] ru = PltUp2x(ramp, n, n, false);
        bool inside = true;
        for (int i = 0; i < ru.Length; i += 2) inside &= ru[i + 1] == 4 && ru[i] >= 40 && ru[i] <= 40 + (n - 1) * 20;
        expect(inside, "a PLT intensity ramp upscales inside its own range, on its own layer");
        byte[] g = PltGrey(ramp, n, n);
        expect(g[0] == 40 && g[1] == 40 && g[3] == 255, "a PLT reads to the model as its intensity in grey");
    }
}
