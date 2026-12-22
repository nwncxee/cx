using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The area-transition highlight through its production record (<see cref="TriggerHighlight.DrawVk"/>, Rust's
/// <c>cx_alloy::highlight</c>): two triggers over a grey screen whose depth holds ground on the left half and sky on
/// the right, placed through an identity camera so a pixel's world point is its NDC xy and its depth. Oracle: the
/// pixels inside the near trigger's square and over ground, counted by hand, take its colour over the grey at its
/// alpha; every other pixel keeps the grey to the bit, the far trigger's z range missing the ground everywhere.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The screen's side, in pixels, and the grey it starts as.</summary>
    private const int TrigSide = 32;
    private const byte TrigGrey = 128;

    /// <summary>The ground's depth (world z through the identity camera), and the near trigger's colour.</summary>
    private const float TrigGround = 0.5f;
    private static readonly Vector4 TrigColour = new(1f, 0f, 0f, 0.5f);

    private static unsafe void TriggerDecalSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        float keepJx = PostChain.JitterX, keepJy = PostChain.JitterY;
        ImageId screen = PostImage(vk, Format.Rgba8, TrigSide, TrigSide, ImageUse.ColorTarget | ImageUse.CopySrc | ImageUse.CopyDst, "golden trigger screen");
        ImageId depth = PostImage(vk, Format.R32F, TrigSide, TrigSide, ImageUse.Sampled | ImageUse.CopyDst, "golden trigger depth");
        BufferId rb = vk.CreateBuffer(new BufferDesc(TrigSide * TrigSide * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden trigger read"));
        try
        {
            PostChain.JitterX = PostChain.JitterY = 0f;
            PostChainVk.Ensure(vk, log);
            bool made = AlloyRenderer.VkFixtureEnsure(vk, TrigSide, TrigSide, log)
                        && !screen.IsNull && !depth.IsNull && !rb.IsNull;
            check.Expect(made, "trigger highlight: the golden's images were made (logged above)");
            if (!made) return;
            var grey = new byte[TrigSide * TrigSide * 4];
            for (int i = 0; i < grey.Length; i += 4) { grey[i] = grey[i + 1] = grey[i + 2] = TrigGrey; grey[i + 3] = 255; }
            var ground = new float[TrigSide * TrigSide];
            for (int y = 0; y < TrigSide; y++) ground.AsSpan(y * TrigSide, TrigSide / 2).Fill(TrigGround);
            if (!vk.Upload(screen, 0, 0, grey) || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(ground.AsSpan())))
            {
                check.Expect(false, "trigger highlight: the golden's uploads were refused");
                return;
            }
            TriggerHighlight.ClearFixture();
            ReadOnlySpan<Vector2> near = [new(-0.5f, -0.5f), new(0.5f, -0.5f), new(0.5f, 0.5f), new(-0.5f, 0.5f)];
            ReadOnlySpan<Vector2> far = [new(-2f, -2f), new(2f, -2f), new(2f, 2f), new(-2f, 2f)];
            bool staged = TriggerHighlight.EnrollFixture(near, TrigGround - 0.1f, TrigGround + 0.1f, TrigColour)
                          && TriggerHighlight.EnrollFixture(far, TrigGround + 0.2f, TrigGround + 0.4f, new Vector4(0f, 0f, 1f, 1f));
            check.Expect(staged, "trigger highlight: both triggers were staged");
            if (!staged) return;
            int* display = stackalloc int[4] { 0, 0, TrigSide, TrigSide };
            long drawn = TriggerHighlight.Drawn;
            var cl = new CommandList("golden trigger", 1 << 14, log);
            PostChainVk.BeginFrame();
            TriggerHighlight.DrawVk(vk, cl, screen, depth, Matrix4x4.Identity, display, log);
            bool ran = vk.Submit(cl);
            check.Expect(ran && TriggerHighlight.Drawn == drawn + 1, "trigger highlight: the draw was recorded and submitted (logged above)");
            if (!ran) return;
            byte[]? got = PostRead(vk, log, screen, TrigSide, TrigSide, 4, rb);
            check.Expect(got != null, "trigger highlight: the read-back was refused (logged above)");
            if (got == null) return;

            // the near square spans NDC -0.5..0.5: pixel centres 8..23 on either axis; ground holds pixels 0..15 across
            const int Lo = 8, Hi = 24, GroundEnd = TrigSide / 2, Inside = (GroundEnd - Lo) * (Hi - Lo);
            float g = TrigGrey / 255f, a = TrigColour.W;
            int wantR = (int)MathF.Round((TrigColour.X * a + g * (1f - a)) * 255f), wantG = (int)MathF.Round(g * (1f - a) * 255f);
            int painted = 0, wrong = 0, first = -1;
            for (int y = 0; y < TrigSide; y++)
                for (int x = 0; x < TrigSide; x++)
                {
                    int at = (y * TrigSide + x) * 4;
                    bool inside = x >= Lo && x < GroundEnd && y >= Lo && y < Hi;
                    bool ok = inside
                        ? Math.Abs(got[at] - wantR) <= 2 && Math.Abs(got[at + 1] - wantG) <= 2 && Math.Abs(got[at + 2] - wantG) <= 2
                        : got[at] == TrigGrey && got[at + 1] == TrigGrey && got[at + 2] == TrigGrey;
                    if (got[at] != TrigGrey) painted++;
                    if (!ok) { wrong++; if (first < 0) first = y * TrigSide + x; }
                }
            log.Info(FormattableString.Invariant($"GpuGolden: trigger highlight, {painted} pixel(s) painted ({Inside} under the near trigger over ground), {wrong} wrong"));
            // Given a highlighted area transition on the ground, and another whose prism floats above it
            // When the trigger highlight draws over the screen
            // Then the ground inside the first takes its colour at its alpha, and nothing else changes: not the sky, not the
            // ground outside it, not the ground under the floating one
            check.Expect(wrong == 0 && painted == Inside,
                         FormattableString.Invariant($"trigger highlight: {painted} pixel(s) painted, {Inside} wanted; {wrong} wrong, the first at ({(first < 0 ? 0 : first % TrigSide)}, {(first < 0 ? 0 : first / TrigSide)}) (R {wantR} G/B {wantG} inside, {TrigGrey} out)"));
        }
        finally
        {
            TriggerHighlight.ClearFixture();
            vk.Destroy(rb); vk.Destroy(depth); vk.Destroy(screen);
            PostChain.JitterX = keepJx; PostChain.JitterY = keepJy;
        }
    }
}
