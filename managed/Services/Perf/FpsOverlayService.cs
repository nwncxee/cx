using System;
using CX.Alloy;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;      // a genuine UI client: draws through the text rig and registers a UiHost window

namespace CX.Services.Perf;

/// <summary>
/// The on-screen FPS + frame-time readout, the measurement instrument every A/B comparison leans on: a draggable
/// overlay drawn through the shared batch rig with native/flat <see cref="UiChrome.Frame"/> parity.
/// <c>fps.enabled</c> (<see cref="FpsKnobs"/>: the panel row, <c>/fps enabled 1</c>, <c>cx.cfg</c>) is its visibility
/// and persists; it ships off. The hot path allocates nothing: dt accumulation is four longs, and the text + vertex
/// bake runs every <see cref="UpdateEvery"/> frames into preallocated arrays.
/// </summary>
public sealed class FpsOverlayService : IExtenderService
{
    private const int UpdateEvery = 30;
    private const float Pad = 4f;
    /// <summary>60Hz frame budget (ms): at/under = green readout, over = amber.</summary>
    private const float FrameBudgetMs = 16.7f;

    private sealed class FpsOverlayState
    {
        public ExtenderLog? Log;
        public Window? Win;
        public readonly ThemedSkin Skin = new();
        public VertexBatch? ChromeBatch;
        public long Last, Sum, Max;
        public int N;
        public float LastFps, LastAvgMs, LastMaxMs, LastScale;
        public int LastEpoch = -1;
        public bool HasSample;
        public readonly char[] Text = new char[96];
        public int TextLen;
        /// <summary>Per char a body and at most two rings of eight halo quads.</summary>
        public readonly float[] Verts = new float[(96 * 17 + 1) * 6 * VertexBatch.Floats];
        public int VertCount;
        public float BakedW, BakedH;
        public bool Dragging;
        public float GrabOx, GrabOy, DragX, DragY;
    }

    private static readonly FpsOverlayState _s = new();

    private static bool Visible => FpsKnobs.Enabled.V && GameGate.InGame;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        UiCategory.Declare();
        FpsKnobs.G.Status = () => $"{FpsKnobs.G.Report()} (typeface -> {FontRegistry.Effective(FpsKnobs.Text.Typeface.V)})";
        SelfCheckGuard.Run("ServerPing.SelfCheck", log, () => ServerPing.SelfCheck(log));
        _s.Win = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            Draggable = true,
            CapturesPointer = true,
            RaiseAboveNui = static () => FpsKnobs.AboveNui.V,
            DrawContent = Draw,
            OnMouseButton = OnMouseButton,
            OnMouseMotion = OnMouseMotion,
            HitTestOverride = static (px, py) => Visible && _s.BakedW > 0f && _s.Win != null && _s.Win.Contains(px, py),
        };
        MigrateFont(log);
        if (FpsKnobs.Enabled.V) FpsKnobs.Text.Face(TextRig.Atlas, cold: true);
        log.Info($"FpsOverlayService: registered ({(FpsKnobs.Enabled.V ? "shown" : "hidden")}; fps.enabled)");
    }

    /// <summary><c>fps.font</c> held the Chat-only typeface name before it became the text size: a stored name that is
    /// not a size moves to <c>fps.typeface</c> (a set, so the file is rewritten), or is dropped out loud.</summary>
    private static void MigrateFont(ExtenderLog log)
    {
        if (Settings.Raw(FpsKnobs.Text.Size!.Key) is not string raw || int.TryParse(raw, out _)) return;
        bool moved = FpsKnobs.Text.Typeface.Parse(raw);
        log.Info(moved ? $"FpsOverlayService: {FpsKnobs.Text.Size.Key}={raw} is now {FpsKnobs.Text.Typeface.Key} (the size row took the key)"
                       : $"FpsOverlayService: {FpsKnobs.Text.Size.Key}={raw} is no size and no known typeface; dropped");
    }

    /// <summary>The master's set (cold, the setter's thread): restart the accumulators and, when shown, request
    /// the readout's face (a miss bakes).</summary>
    internal static void VisibilityChanged()
    {
        _s.Last = 0; _s.Sum = 0; _s.Max = 0; _s.N = 0; _s.VertCount = 0; _s.HasSample = false; _s.Dragging = false;
        if (FpsKnobs.Enabled.V) FpsKnobs.Text.Face(TextRig.Atlas, cold: true);
        _s.Log?.Info($"FpsOverlayService: fps.enabled -> {(FpsKnobs.Enabled.V ? "on" : "off")}");
    }

    /// <summary>A text-row set (cold, the setter's thread): bake the new face if the readout is up.</summary>
    internal static void FaceChanged()
    {
        _s.LastEpoch = -1;
        if (FpsKnobs.Enabled.V) FpsKnobs.Text.Face(TextRig.Atlas, cold: true);
    }

    private static bool OnMouseButton(bool down, int button, int mx, int my)
    {
        if (button != UiInputService.SdlButtonLeft) return false;
        if (!down)
        {
            if (!_s.Dragging) return false;
            _s.Dragging = false;
            FpsKnobs.Placement.SavePosition(_s.DragX, _s.DragY);
            return true;
        }
        if (!Visible || _s.Win == null || _s.BakedW <= 0f || !_s.Win.Contains(mx, my)) return false;
        _s.Dragging = true;
        _s.GrabOx = mx - _s.Win.X;
        _s.GrabOy = my - _s.Win.Y;
        _s.DragX = _s.Win.X;
        _s.DragY = _s.Win.Y;
        return true;
    }

    private static bool OnMouseMotion(int mx, int my)
    {
        if (!_s.Dragging) return false;
        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        float x = mx - _s.GrabOx;
        float y = my - _s.GrabOy;
        if (ChatWindow.EdgeThresh > 0f || ChatWindow.SnapPx > 0f)
            ChatWindow.SnapRect(ref x, ref y, _s.BakedW, _s.BakedH);
        if (vw > 0) x = Window.ClampAxis(x, _s.BakedW, vw);
        if (vh > 0) y = Window.ClampAxis(y, _s.BakedH, vh);
        _s.DragX = x;
        _s.DragY = y;
        if (_s.Win != null) { _s.Win.X = x; _s.Win.Y = y; }
        return true;
    }

    /// <summary>Per-frame draw (render thread, hot). Accumulates present-to-present dt; every
    /// <see cref="UpdateEvery"/> frames re-bakes "FPS nnn  n.nn ms" into the persistent vertex buffer.</summary>
    private static void Draw()
    {
        if (!Visible)
        {
            _s.Last = 0;
            _s.Dragging = false;
            if (_s.Win != null) { _s.Win.W = 0f; _s.Win.H = 0f; }
            return;
        }
        long now = System.Diagnostics.Stopwatch.GetTimestamp();
        if (_s.Last != 0)
        {
            long dt = now - _s.Last;
            _s.Sum += dt; _s.N++;
            if (dt > _s.Max) _s.Max = dt;
            if (_s.N >= UpdateEvery)
            {
                float avgMs = _s.Sum * 1000f / System.Diagnostics.Stopwatch.Frequency / _s.N;
                _s.LastFps = avgMs > 0.0001f ? 1000f / avgMs : 0f;
                _s.LastAvgMs = avgMs;
                _s.LastMaxMs = _s.Max * 1000f / System.Diagnostics.Stopwatch.Frequency;
                _s.HasSample = true;
                Bake(_s.LastFps, _s.LastAvgMs, _s.LastMaxMs);
                _s.Sum = 0; _s.N = 0; _s.Max = 0;
            }
        }
        _s.Last = now;

        float wantScale = Math.Clamp(FpsKnobs.Scale.V, 0.75f, 2.5f);
        if (_s.HasSample && (_s.LastScale != wantScale || _s.LastEpoch != TextRig.AtlasEpoch))
            Bake(_s.LastFps, _s.LastAvgMs, _s.LastMaxMs);

        int vw = TextRig.ViewportW, vh = TextRig.ViewportH;
        GlyphAtlas? atlas = FpsKnobs.Text.Face(TextRig.Atlas);
        if (atlas == null || _s.VertCount <= 0 || vw <= 0 || vh <= 0) return;

        float x, y;
        if (_s.Dragging)
        {
            x = Window.ClampAxis(_s.DragX, _s.BakedW, vw);
            y = Window.ClampAxis(_s.DragY, _s.BakedH, vh);
        }
        else
        {
            float defaultX = MathF.Max(0f, vw - _s.BakedW - 6f);
            FpsKnobs.Placement.ResolvePosition(vw, vh, _s.BakedW, _s.BakedH, defaultX, 6f, out x, out y);
        }

        if (_s.Win != null)
        {
            _s.Win.X = x; _s.Win.Y = y;
            _s.Win.W = _s.BakedW; _s.Win.H = _s.BakedH;
        }

        float op = FpsKnobs.Opacity.V;
        if (op > 0.01f)
        {
            Skin? skin = _s.Skin.Begin(_s.Log);
            VertexBatch bg = _s.ChromeBatch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
            bg.Reset(atlas.SolidU, atlas.SolidV);
            UiChrome.Frame(bg, skin, x, y, x + _s.BakedW, y + _s.BakedH, alpha: op, shadow: true);
            if (bg.VertexCount > 0)
                TextRig.DrawBatch(bg.AsSpan(), bg.VertexCount);
            skin?.Flush();
        }
        TextRig.DrawBatch(_s.Verts, _s.VertCount, 1f, x, y);
    }

    /// <summary>Re-bake the readout at origin (drawn via uOffset translation): one line of scaled atlas glyphs.
    /// Zero-alloc -- digits are written straight into the char buffer.</summary>
    private static void Bake(float fps, float avgMs, float maxMs)
    {
        GlyphAtlas? atlas = FpsKnobs.Text.Face(TextRig.Atlas);
        if (atlas == null) { _s.VertCount = 0; return; }

        ServerPing.Refresh();

        float sc = Math.Clamp(FpsKnobs.Scale.V, 0.75f, 2.5f);
        _s.LastScale = sc;
        _s.LastEpoch = TextRig.AtlasEpoch;

        _s.TextLen = 0;
        Append("FPS "); AppendNum(fps, 0);
        Append("  "); AppendNum(avgMs, 1); Append(" ms");
        Append("  max "); AppendNum(maxMs, 1);
        // The light rig has to show its GPU cost and its light count where the frame budget is read, not only
        // in the period log.
        if (AlloyLights.LastLightCount > 0)
        {
            Append("  L"); AppendNum(AlloyLights.LastLightCount, 0);
            Append(" cl "); AppendNum(AlloyLights.LastBuildMs, 2); Append(" ms");
        }
        // every view is a bake, so "sh n" is views baked this frame -- the number the removal's cost is
        // read off. The ms is CPU submission only (see CasterPass.LastShadowMs).
        if (CasterPass.LastViews > 0)
        {
            Append("  sh "); AppendNum(CasterPass.LastViews, 0);
            Append(" "); AppendNum(CasterPass.LastShadowMs, 2); Append(" ms");
        }

        // The client keeps no live latency of its own -- ServerPing measures it (BNLM echo).
        // Hidden until a reply lands, so a single-player or unreachable server shows nothing.
        if (ServerPing.LastMs >= 0)
        {
            Append("  ping "); AppendNum(ServerPing.LastMs, 0); Append(" ms");
        }

        float pad = Pad * sc;
        float w = 0f;
        for (int i = 0; i < _s.TextLen; i++)
            w += (atlas.TryGet(_s.Text[i], out Glyph g) ? g.Advance : atlas.AdvanceOf(new System.Text.Rune(_s.Text[i]))) * sc;
        _s.BakedW = w + pad * 2f;
        _s.BakedH = atlas.LineHeight * sc + pad * 2f;

        _s.VertCount = 0;
        float r = avgMs <= FrameBudgetMs ? 0.55f : 1f, g2 = avgMs <= FrameBudgetMs ? 0.95f : 0.75f, b = 0.55f;
        float baseline = pad + atlas.Ascent * sc;
        Span<float> o = TextStyle.HaloOffsets(FpsKnobs.Text.HaloPx * sc, stackalloc float[TextStyle.MaxHaloFloats]);
        for (int pass = o.Length > 0 ? 0 : 1; pass < 2; pass++)
        {
            float pen = pad;
            for (int i = 0; i < _s.TextLen; i++)
            {
                if (!atlas.TryGet(_s.Text[i], out Glyph gl)) { pen += atlas.AdvanceOf(new System.Text.Rune(_s.Text[i])) * sc; continue; }
                float x0 = pen + gl.XOff * sc, y0 = baseline + gl.YOff * sc;
                float gw = gl.W * sc, gh = gl.H * sc;
                if (gw > 0 && pass == 1) Quad(x0, y0, x0 + gw, y0 + gh, gl.U0, gl.V0, gl.U1, gl.V1, r, g2, b, 1f);
                else if (gw > 0)
                    for (int h = 0; h < o.Length; h += 2)
                        Quad(x0 + o[h], y0 + o[h + 1], x0 + gw + o[h], y0 + gh + o[h + 1], gl.U0, gl.V0, gl.U1, gl.V1, 0f, 0f, 0f, 1f);
                pen += gl.Advance * sc;
            }
        }
    }

    private static void Append(string s)
    {
        for (int i = 0; i < s.Length && _s.TextLen < _s.Text.Length; i++) _s.Text[_s.TextLen++] = s[i];
    }

    /// <summary>Append a non-negative value with <paramref name="decimals"/> fixed decimals, no allocation.</summary>
    private static void AppendNum(float v, int decimals)
    {
        if (v < 0f || v > 999999f) v = 0f;
        int scale = decimals == 0 ? 1 : 10;
        int whole = (int)v, frac = (int)((v - whole) * scale + 0.5f);
        if (frac >= scale) { whole++; frac = 0; }
        Span<char> d = stackalloc char[8];
        int nd = 0;
        do { d[nd++] = (char)('0' + whole % 10); whole /= 10; } while (whole > 0 && nd < 8);
        while (nd > 0 && _s.TextLen < _s.Text.Length) _s.Text[_s.TextLen++] = d[--nd];
        if (decimals > 0 && _s.TextLen + 1 < _s.Text.Length)
        {
            _s.Text[_s.TextLen++] = '.';
            _s.Text[_s.TextLen++] = (char)('0' + frac);
        }
    }

    private static void Quad(float x0, float y0, float x1, float y1,
                             float u0, float v0, float u1, float v1,
                             float r, float g, float b, float a)
    {
        if (_s.VertCount * VertexBatch.Floats + 48 > _s.Verts.Length) return;
        V(x0, y0, u0, v0, r, g, b, a); V(x1, y0, u1, v0, r, g, b, a); V(x1, y1, u1, v1, r, g, b, a);
        V(x0, y0, u0, v0, r, g, b, a); V(x1, y1, u1, v1, r, g, b, a); V(x0, y1, u0, v1, r, g, b, a);
    }

    private static void V(float x, float y, float u, float v, float r, float g, float b, float a)
    {
        int i = _s.VertCount++ * VertexBatch.Floats;
        _s.Verts[i] = x; _s.Verts[i + 1] = y; _s.Verts[i + 2] = u; _s.Verts[i + 3] = v;
        _s.Verts[i + 4] = r; _s.Verts[i + 5] = g; _s.Verts[i + 6] = b; _s.Verts[i + 7] = a;
    }
}
