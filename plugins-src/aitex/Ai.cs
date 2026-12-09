// The AI models through cxai.dll, the helper beside this module (ONNX Runtime on DirectML, Windows): the upscaler and the normal-map model.
using System.Runtime.InteropServices;
using CX.PluginSdk;
using static CX.Plugins.Aitex.Pixels;

namespace CX.Plugins.Aitex;

/// <summary>
/// The upscale's colour through Real-ESRGAN on DirectML: four times up in fixed tiles, boxed back to two where 2x is asked.
/// Alpha keeps the classic answer's. Where the runtime, the model or a D3D12 GPU is missing it stands down once, said in
/// cx.log, and the classic upscale is taken whole. The normal-map model (DeepBump) shares the runtime in its own slot.
/// </summary>
internal static class Ai
{
    /// <summary>The model's session slots in cxai.</summary>
    private const int SlotUpscale = 0, SlotNormals = 1;

    /// <summary>The model files in the plugin's folder, by the upscalemodel row: the compact general model and the full x4plus.</summary>
    private static readonly string[] ModelFiles = ["cx_upscale.onnx", "cx_upscale_full.onnx"];
    internal static readonly string[] ModelNames = ["Real-ESRGAN general x4 (compact)", "Real-ESRGAN x4plus (full)"];
    private const string NormalModelFile = "cx_normals.onnx";
    /// <summary>Source texels a tile covers, and the margin read around it so its edge has context: one tile size,
    /// so DirectML compiles the graph once.</summary>
    private const int Tile = 128, Pad = 8, TileSpan = Tile + 2 * Pad;
    /// <summary>The model's own scale.</summary>
    internal const int Scale = 4;
    /// <summary>The largest side a texture may have and still take the model's full 4x: 512 px becomes 2048.</summary>
    internal const int Max4xSide = 512;

    /// <summary>Whether a model is up and which: untried, up, refused for this model, or refused for the session.</summary>
    private sealed class ModelState
    {
        public int State;
        public int Model = -1;
        public string? Why;
    }

    private static readonly ModelState _up = new(), _nrm = new();
    private const int Untried = 0, Up = 1, Refused = -1, ModelRefused = -2;

    /// <summary>The model the upscalemodel row asks for: 0 compact, 1 full.</summary>
    internal static int ModelWanted => Math.Clamp(Plugin.UpscaleModel, 0, ModelFiles.Length - 1);

    /// <summary>Is the AI rebuild wanted and not refused for the model asked? Read by the offer's variant before it is tried.</summary>
    internal static bool Wanted
        => Plugin.UpscaleAi && _up.State != Refused && !(_up.State == ModelRefused && _up.Model == ModelWanted);

    /// <summary>The scale an upscale of a <paramref name="w"/> x <paramref name="h"/> texture takes: the model's own 4x where
    /// the upscalefactor row asks it, the AI is in play and the result stays inside 2048 px; else 2x.</summary>
    internal static int Factor(int w, int h, bool ai) => ai && Math.Max(w, h) <= Max4xSide && Plugin.UpscaleFactor == Scale ? Scale : 2;

    /// <summary>The model asked for, opened on first use and reopened when the choice moves; false (said once) when it
    /// cannot be. Caller holds <see cref="_up"/>.</summary>
    private static bool Ready()
    {
        int want = ModelWanted;
        if (_up.State == Up && _up.Model == want) return true;
        if (_up.State == Refused || _up.State == ModelRefused && _up.Model == want) return false;
        if (!OperatingSystem.IsWindows()) return Refuse("the AI upscale is Windows-only");
        string dir = Plugin.Folder;
        if (dir.Length == 0) return Refuse("the plugin's own folder is unknown");
        string model = Path.Combine(dir, ModelFiles[want]);
        _up.Model = want;
        if (!File.Exists(model)) return Refuse($"{ModelFiles[want]} is not beside the plugin", model: true);
        int e;
        try
        {
            if (_up.State == Up) Native.Close(SlotUpscale);
            e = Native.Open(SlotUpscale, dir, model);
        }
        catch (Exception x) when (x is DllNotFoundException or EntryPointNotFoundException)
        { return Refuse("cxai.dll is not beside the plugin"); }
        if (e != 0) return Refuse(OpenWhy(e, ModelFiles[want]), model: e == 7);
        _up.State = Up;
        Cx.Log($"the AI upscale is up ({ModelNames[want]} on DirectML)");
        return true;
    }

    /// <summary>Stand the AI rebuild down, saying why once. Caller holds <see cref="_up"/>.</summary>
    private static bool Refuse(string why, bool model = false)
    {
        _up.State = model ? ModelRefused : Refused; _up.Why = why;
        Cx.Log($"the AI upscale is OFF -- {why}. Textures upscale the classic way.");
        return false;
    }

    /// <summary>RGBA8 <paramref name="src"/> (<paramref name="w"/> x <paramref name="h"/>) at <paramref name="factor"/> (2 or
    /// 4) times its size, colour from the model. At 2x alpha is <paramref name="classic"/>'s (the classic answer); at 4x it is
    /// bilinear from the source, kept binary for a cutout. Null where the model is not up.</summary>
    internal static byte[]? Upscale(byte[] src, int w, int h, bool wrap, byte[] classic, int factor, bool hard)
    {
        if (!Plugin.UpscaleAi) return null;
        // one texture at a time, whole: a model switch never lands between two of its tiles
        lock (_up)
        {
            if (!Ready()) return null;
            return Run(src, w, h, wrap, classic, factor, hard);
        }
    }

    /// <summary><see cref="Upscale"/>'s tiles through the open model. Caller holds <see cref="_up"/>.</summary>
    private static byte[]? Run(byte[] src, int w, int h, bool wrap, byte[] classic, int factor, bool hard)
    {
        int wf = w * factor, outSpan = TileSpan * Scale, step = Scale / factor;
        float[] input = new float[3 * TileSpan * TileSpan], output = new float[3 * outSpan * outSpan];
        byte[] dst = factor == 2 ? (byte[])classic.Clone() : AlphaUp(src, w, h, factor, wrap, hard);
        float norm = 1f / (step * step);
        float[] detail = DetailMap(src, w, h, wrap);
        float protect = Plugin.UpscaleProtect;
        for (int ty = 0; ty < h; ty += Tile)
            for (int tx = 0; tx < w; tx += Tile)
            {
                // the tile and its margin, edges read as the texture's own sampler would (wrap or clamp)
                for (int y = 0; y < TileSpan; y++)
                {
                    int sy = Edge(ty - Pad + y, h, wrap);
                    for (int x = 0; x < TileSpan; x++)
                    {
                        int sx = Edge(tx - Pad + x, w, wrap);
                        for (int c = 0; c < 3; c++) input[Plane(c, x, y, TileSpan)] = src[At(sx, sy, w, c)] / 255f;
                    }
                }
                if (Native.Run(SlotUpscale, input, 3, TileSpan, TileSpan, output, output.Length) != 0)
                {
                    Refuse("a tile did not run");
                    return null;
                }
                // each output texel is the box of the model's texels it covers (one at 4x, four at 2x), past the margin
                int ow = Math.Min(Tile, w - tx) * factor, oh = Math.Min(Tile, h - ty) * factor;
                for (int y = 0; y < oh; y++)
                    for (int x = 0; x < ow; x++)
                    {
                        int px = Pad * Scale + x * step, py = Pad * Scale + y * step;
                        int ox = tx * factor + x, oy = ty * factor + y;
                        int to = At(ox, oy, wf, 0);
                        // the classic answer under this texel (the 2x image, read at this scale) and how much detail the
                        // source has here: a smooth gradient keeps the classic answer, so the model invents no ripples in it
                        int from = At(ox * 2 / factor, oy * 2 / factor, w * 2, 0);
                        float k = 1f - protect * (1f - DetailAt(detail, w, h, (ox + 0.5f) / factor - 0.5f, (oy + 0.5f) / factor - 0.5f, wrap));
                        for (int c = 0; c < 3; c++)
                        {
                            float v = 0f;
                            for (int dy = 0; dy < step; dy++)
                                for (int dx = 0; dx < step; dx++) v += output[Plane(c, px + dx, py + dy, outSpan)];
                            float ai = v * norm * 255f;
                            dst[to + c] = (byte)Math.Clamp(classic[from + c] + (ai - classic[from + c]) * k + 0.5f, 0f, 255f);
                        }
                    }
            }
        return dst;
    }

    /// <summary>Local luminance spread (0..255) under which the AI's answer gives way wholly to the classic one, and over
    /// which it is taken whole: a flat gradient is where a model invents texture, real detail is where it earns its keep.</summary>
    private const float FlatBelow = 1.5f, DetailAbove = 5f;
    /// <summary>The spread is read over a (2r+1)-square window: 5x5 tells a soft but patterned texture from a flat gradient.</summary>
    private const int DetailRadius = 2;

    /// <summary>How much of the AI answer each source texel takes, 0..1: the smoothstep of its 5x5 luminance spread
    /// between <see cref="FlatBelow"/> and <see cref="DetailAbove"/>.</summary>
    internal static float[] DetailMap(byte[] src, int w, int h, bool wrap)
    {
        float[] d = new float[w * h];
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
            {
                float sum = 0f, sq = 0f;
                for (int dy = -DetailRadius; dy <= DetailRadius; dy++)
                    for (int dx = -DetailRadius; dx <= DetailRadius; dx++)
                    {
                        int o = At(Edge(x + dx, w, wrap), Edge(y + dy, h, wrap), w, 0);
                        float l = 0.2126f * src[o] + 0.7152f * src[o + 1] + 0.0722f * src[o + 2];
                        sum += l; sq += l * l;
                    }
                const float n = (2 * DetailRadius + 1) * (2 * DetailRadius + 1);
                float mean = sum / n, sd = MathF.Sqrt(MathF.Max(sq / n - mean * mean, 0f));
                float t = Math.Clamp((sd - FlatBelow) / (DetailAbove - FlatBelow), 0f, 1f);
                d[Ix(x, y, w)] = t * t * (3f - 2f * t);
            }
        return d;
    }

    /// <summary><see cref="DetailMap"/> read bilinear at source position (<paramref name="fx"/>, <paramref name="fy"/>), so a
    /// blend's edge does not step texel by texel at 4x.</summary>
    private static float DetailAt(float[] d, int w, int h, float fx, float fy, bool wrap)
    {
        int x0 = (int)MathF.Floor(fx), y0 = (int)MathF.Floor(fy);
        float ax = fx - x0, ay = fy - y0;
        int xa = Edge(x0, w, wrap), xb = Edge(x0 + 1, w, wrap), ya = Edge(y0, h, wrap), yb = Edge(y0 + 1, h, wrap);
        float top = d[Ix(xa, ya, w)] * (1f - ax) + d[Ix(xb, ya, w)] * ax;
        float bot = d[Ix(xa, yb, w)] * (1f - ax) + d[Ix(xb, yb, w)] * ax;
        return top * (1f - ay) + bot * ay;
    }

    /// <summary>An RGBA8 image <paramref name="factor"/> times <paramref name="src"/>'s size whose alpha is <paramref name="src"/>'s,
    /// bilinear (binary at 128 for a <paramref name="hard"/> cutout); colour left for the model to fill.</summary>
    internal static byte[] AlphaUp(byte[] src, int w, int h, int factor, bool wrap, bool hard)
    {
        int wf = w * factor, hf = h * factor;
        byte[] d = new byte[wf * hf * 4];
        for (int y = 0; y < hf; y++)
        {
            float fy = (y + 0.5f) / factor - 0.5f;
            int y0 = (int)MathF.Floor(fy);
            float ay = fy - y0;
            int ya = Edge(y0, h, wrap), yb = Edge(y0 + 1, h, wrap);
            for (int x = 0; x < wf; x++)
            {
                float fx = (x + 0.5f) / factor - 0.5f;
                int x0 = (int)MathF.Floor(fx);
                float ax = fx - x0;
                int xa = Edge(x0, w, wrap), xb = Edge(x0 + 1, w, wrap);
                float top = src[At(xa, ya, w, 3)] * (1f - ax) + src[At(xb, ya, w, 3)] * ax;
                float bot = src[At(xa, yb, w, 3)] * (1f - ax) + src[At(xb, yb, w, 3)] * ax;
                float a = top * (1f - ay) + bot * ay;
                d[At(x, y, wf, 3)] = hard ? (a >= AlphaIn ? (byte)255 : (byte)0) : (byte)Math.Clamp(a + 0.5f, 0f, 255f);
            }
        }
        return d;
    }

    /// <summary>Element (<paramref name="x"/>, <paramref name="y"/>) of channel <paramref name="c"/> in a planar
    /// 3 x <paramref name="span"/> x <paramref name="span"/> tensor.</summary>
    internal static int Plane(int c, int x, int y, int span) => (c * span + y) * span + x;

    // ---- the normal-map model ----

    /// <summary>Why the normal model is off, or null while it may run.</summary>
    internal static string? NormalsOff => _nrm.State == Refused ? _nrm.Why : null;

    /// <summary>One tile of the normal model, or false when it is not up or the tile failed; opened on first use.</summary>
    internal static bool RunNormals(float[] input, int t, float[] output)
    {
        lock (_nrm)
        {
            if (!NormalsReady()) return false;
            return Native.Run(SlotNormals, input, 1, t, t, output, output.Length) == 0;
        }
    }

    /// <summary>The normal model, opened on first use. Caller holds <see cref="_nrm"/>.</summary>
    private static bool NormalsReady()
    {
        if (_nrm.State == Up) return true;
        if (_nrm.State != Untried) return false;
        _nrm.State = Refused;
        if (!OperatingSystem.IsWindows()) { _nrm.Why = "Windows-only"; return NormalsSaid(); }
        string dir = Plugin.Folder;
        if (dir.Length == 0) { _nrm.Why = "the plugin's own folder is unknown"; return NormalsSaid(); }
        string model = Path.Combine(dir, NormalModelFile);
        if (!File.Exists(model)) { _nrm.Why = $"{NormalModelFile} is not beside the plugin"; return NormalsSaid(); }
        int e;
        try { e = Native.Open(SlotNormals, dir, model); }
        catch (Exception x) when (x is DllNotFoundException or EntryPointNotFoundException)
        { _nrm.Why = "cxai.dll is not beside the plugin"; return NormalsSaid(); }
        if (e != 0) { _nrm.Why = OpenWhy(e, NormalModelFile); return NormalsSaid(); }
        _nrm.State = Up;
        Cx.Log("the AI normal maps are up (DeepBump on DirectML)");
        return true;
    }

    private static bool NormalsSaid()
    {
        Cx.Log($"the AI normal maps are OFF -- {_nrm.Why}. Surfaces keep their stock shading.");
        return false;
    }

    /// <summary>cxai_open's stage code in words.</summary>
    private static string OpenWhy(int e, string file) => e switch
    {
        1 => "onnxruntime.dll is not beside the plugin",
        6 => "DirectML found no Direct3D 12 GPU",
        7 => $"the runtime refused {file}",
        _ => $"the runtime would not start (stage {e})",
    };
}
