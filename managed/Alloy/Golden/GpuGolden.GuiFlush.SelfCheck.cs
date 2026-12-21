using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;
using NuiModelDoll = CX.Services.Nui.NuiModelDoll;

namespace CX.Alloy;

internal static unsafe partial class GpuGolden
{
    private const int GuiFlushW = 128, GuiFlushH = 64, GuiFlushView = 16;

    /// <summary>One whole GUI flush over a fixed capture, into a 128x64 image cleared black: an engine quad (red),
    /// an engine text run tinted blue, a model view drawn over its own background and sampled by a panel, a second view
    /// on a see-through background whose additive draw takes the two-pass solve, a NUI layer whose scissor keeps a
    /// full-width quad to one band (yellow), a CX window below NUI (magenta) and one above it clipped to a corner
    /// (cyan). Oracle: every pixel's colour, worked out by hand from the bands below; the digest line names the image
    /// so two recordings of the same capture can be compared exactly.</summary>
    private static void GuiFlushSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        VkTextures.DeviceForCheck(vk);
        uint red = GuiTwinTexture(vk, [255, 0, 0, 255], 1, "flush red");
        uint white = GuiTwinTexture(vk, [255, 255, 255, 255], 1, "flush white");
        uint green = GuiTwinTexture(vk, [0, 255, 0, 255], 1, "flush green");
        uint yellow = GuiTwinTexture(vk, [255, 255, 0, 255], 1, "flush yellow");
        uint viewTex = VkTextures.NewName(), solveTex = VkTextures.NewName();
        NuiModelDoll.ModelSlot? view = NuiModelDoll.Claim(), solve = NuiModelDoll.Claim();
        ImageId target = PostImage(vk, Format.Rgba8, GuiFlushW, GuiFlushH, ImageUse.ColorTarget | ImageUse.CopySrc, "golden gui flush");
        BufferId rb = vk.CreateBuffer(new BufferDesc(GuiFlushW * GuiFlushH * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden gui flush read"));
        UiDrawList below = UiHostService.Windows(UiLayer.BelowNui), above = UiHostService.Windows(UiLayer.AboveNui);
        try
        {
            check.Expect(view != null && solve != null, "two preview slots are free for the GUI flush golden");
            if (view == null || solve == null) return;
            NuiModelDoll.SetTarget(view, viewTex, GuiFlushView, GuiFlushView);
            NuiModelDoll.SetBackground(view, 1f, 1f, 1f, 1f);
            NuiModelDoll.SetTarget(solve, solveTex, GuiFlushView, GuiFlushView);
            NuiModelDoll.SetBackground(solve, 0f, 0f, 0f, 0f);

            GuiCapture.Reset();
            Span<GuiFlushVert> v = stackalloc GuiFlushVert[6];
            // the views: the left half of the first green over its white background; the second's red added over nothing
            GuiFlushLayer(viewTex, v, -1f, 0f, green, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            GuiFlushLayer(solveTex, v, -1f, 1f, red, EngineTokens.SRC_ALPHA, EngineTokens.ONE);
            // the panels: an engine quad, a text run, and the two views shown
            GuiCapture.BeginRawLayer(0, 0, GuiFlushW, GuiFlushH, 0, 0, GuiFlushW, GuiFlushH);
            GuiFlushRaw(v, 0, 16, (int)red, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            GuiFlushQuad(v, 16, 32);
            fixed (GuiFlushVert* p = v)
                GuiCapture.TextRun((float*)p, 6, EngineTokens.TRIANGLES, Matrix4x4.Identity, (int)white,
                                   new Vector4(0f, 0f, 1f, 1f), EngineTokens.SRC_ALPHA, EngineTokens.ONE_MINUS_SRC_ALPHA, false, false);
            GuiFlushRaw(v, 32, 48, (int)viewTex, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            GuiFlushRaw(v, 48, 64, (int)solveTex, EngineTokens.SRC_ALPHA, EngineTokens.ONE_MINUS_SRC_ALPHA);
            int mid = GuiCapture.LayerN;
            // NUI: a quad over the whole image, its layer's scissor keeping it to x 64..80
            GuiCapture.BeginRawLayer(0, 0, GuiFlushW, GuiFlushH, 64, 0, 16, GuiFlushH);
            GuiFlushRaw(v, 0, GuiFlushW, (int)yellow, AlloyRenderer.GlOne, AlloyRenderer.GlZero);
            int front = GuiCapture.LayerN;

            Span<GuiFlushWinVert> q = stackalloc GuiFlushWinVert[6];
            below.Reset(GuiFlushW, GuiFlushH);
            below.Add(GuiFlushCmd(white, clip: false), GuiFlushWin(q, 96, 112, 1f, 0f, 1f), 6);
            above.Reset(GuiFlushW, GuiFlushH);
            above.Add(GuiFlushCmd(white, clip: true), GuiFlushWin(q, 80, GuiFlushW, 0f, 1f, 1f), 6);

            bool flushed = GuiPassVk.FlushOn(vk, 0, mid, front, front, true, log, target, clearBlack: true);
            check.Expect(flushed, "the GUI flush golden's flush was refused (logged above)");
            byte[]? px = flushed ? PostRead(vk, log, target, GuiFlushW, GuiFlushH, 4, rb) : null;
            if (px == null) return;
            int wrong = 0;
            string first = "";
            uint digest = 2166136261;
            foreach (byte b in px) digest = (digest ^ b) * 16777619;
            for (int y = 0; y < GuiFlushH; y++)
                for (int x = 0; x < GuiFlushW; x++)
                {
                    int at = (y * GuiFlushW + x) * 4;
                    (int r, int g, int b, bool loose) = GuiFlushWant(x, y);
                    int tol = loose ? 40 : 2;
                    if (Math.Abs(px[at] - r) <= tol && Math.Abs(px[at + 1] - g) <= tol && Math.Abs(px[at + 2] - b) <= tol) continue;
                    if (wrong++ == 0) first = $" (first at {x},{y}: drew {px[at]},{px[at + 1]},{px[at + 2]}, not {r},{g},{b})";
                }
            check.Expect(wrong == 0, $"the GUI flush golden: {wrong} pixel(s) off their bands{first}");
            log.Info($"GpuGolden: GUI flush, {GuiCapture.LayerN} layers, {GuiCapture.DrawN} draws, {below.CmdN + above.CmdN} window commands, digest {digest:x8}");
        }
        finally
        {
            GuiCapture.Reset();
            below.Reset(0, 0);
            above.Reset(0, 0);
            if (view != null) NuiModelDoll.Free(view);
            if (solve != null) NuiModelDoll.Free(solve);
            vk.Destroy(rb);
            vk.Destroy(target);
            GuiPassVk.ContextLost();
            VkTextures.DeviceForCheck(null);
        }
    }

    /// <summary>The colour the golden's image holds at (x, y), and whether it is the solved view's, whose exact value
    /// the solve shader owns (held loosely: red, not black).</summary>
    private static (int R, int G, int B, bool Loose) GuiFlushWant(int x, int y) => x switch
    {
        < 16 => (255, 0, 0, false),
        < 32 => (0, 0, 255, false),
        < 40 => (0, 255, 0, false),
        < 48 => (255, 255, 255, false),
        < 64 => (255, 0, 0, true),
        < 80 => (255, 255, 0, false),
        < 96 => (0, 0, 0, false),
        < 112 => (255, 0, 255, false),
        // the image holds GL's rows, bottom first: the clip's top half (UI y-down) is the image's upper rows
        _ => y >= GuiFlushH / 2 ? (0, 255, 255, false) : (0, 0, 0, false),
    };

    /// <summary>The engine's 20-byte stream vertex: position, uv.</summary>
    private struct GuiFlushVert
    {
        public float X, Y, Z, U, V;
    }

    /// <summary>A CX window vertex, VertexBatch's layout: position, uv, colour, alpha.</summary>
    private struct GuiFlushWinVert
    {
        public float X, Y, U, V, R, G, B, A;
    }

    /// <summary>A model view's layer over its whole target: one quad from clip x <paramref name="x0"/> to
    /// <paramref name="x1"/> through texture <paramref name="tex"/>.</summary>
    private static void GuiFlushLayer(uint view, Span<GuiFlushVert> v, float x0, float x1, uint tex, uint src, uint dst)
    {
        GuiCapture.BeginRawLayer(0, 0, GuiFlushView, GuiFlushView, 0, 0, GuiFlushView, GuiFlushView);
        GuiCapture.Layers[GuiCapture.LayerN - 1].Target = view;
        GuiFlushClip(v, x0, x1);
        GuiFlushDraw(v, (int)tex, src, dst);
    }

    /// <summary>A full-height quad over pixels <paramref name="x0"/>..<paramref name="x1"/> of the image, drawn.</summary>
    private static void GuiFlushRaw(Span<GuiFlushVert> v, int x0, int x1, int tex, uint src, uint dst)
    {
        GuiFlushQuad(v, x0, x1);
        GuiFlushDraw(v, tex, src, dst);
    }

    private static void GuiFlushQuad(Span<GuiFlushVert> v, int x0, int x1)
        => GuiFlushClip(v, x0 * 2f / GuiFlushW - 1f, x1 * 2f / GuiFlushW - 1f);

    /// <summary>The two triangles' corners, as (u, t) in 0..1.</summary>
    private static readonly Vector2[] GuiFlushCorners = [new(0f, 0f), new(1f, 0f), new(1f, 1f), new(0f, 0f), new(1f, 1f), new(0f, 1f)];

    /// <summary>Two triangles from clip x <paramref name="x0"/> to <paramref name="x1"/>, full height, u running 0..1
    /// with x.</summary>
    private static void GuiFlushClip(Span<GuiFlushVert> v, float x0, float x1)
    {
        ReadOnlySpan<Vector2> corner = GuiFlushCorners;
        for (int i = 0; i < corner.Length; i++)
            v[i] = new GuiFlushVert { X = x0 + (x1 - x0) * corner[i].X, Y = corner[i].Y * 2f - 1f, U = corner[i].X, V = corner[i].Y };
    }

    private static void GuiFlushDraw(Span<GuiFlushVert> v, int tex, uint src, uint dst)
    {
        fixed (GuiFlushVert* p = v)
            GuiCapture.Raw((byte*)p, GuiCapture.TextVertexStride, GuiStream.FmtPos | GuiStream.FmtUv0, null, 6, 0, EngineTokens.TRIANGLES,
                           Matrix4x4.Identity, tex, src, dst);
    }

    /// <summary>A CX window command tinting texture <paramref name="tex"/>, clipped to the top half of x 112..128 when
    /// <paramref name="clip"/>.</summary>
    private static UiCmd GuiFlushCmd(uint tex, bool clip) => new()
    {
        Kind = UiDrawKind.Skin, Tex = tex, Alpha = 1f, Clip = clip,
        Cx = 112, Cy = 0, Cw = 16, Ch = GuiFlushH / 2,
    };

    /// <summary>A full-height window quad over pixels <paramref name="x0"/>..<paramref name="x1"/> in the UI's
    /// top-left space, tinted (r, g, b).</summary>
    private static ReadOnlySpan<float> GuiFlushWin(Span<GuiFlushWinVert> q, int x0, int x1, float r, float g, float b)
    {
        ReadOnlySpan<Vector2> corner = GuiFlushCorners;
        for (int i = 0; i < corner.Length; i++)
            q[i] = new GuiFlushWinVert { X = x0 + (x1 - x0) * corner[i].X, Y = corner[i].Y * GuiFlushH, U = corner[i].X, V = corner[i].Y, R = r, G = g, B = b, A = 1f };
        return MemoryMarshal.Cast<GuiFlushWinVert, float>(q);
    }
}
