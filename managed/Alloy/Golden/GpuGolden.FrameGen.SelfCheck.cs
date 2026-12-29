using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Frame generation on the device: a patterned wall that moves behind a nearer square going its own way, handed over as the
/// renderer hands a frame over (depth and velocity bottom row first, the screen top row first), with a UI drawn on the
/// screen after. Oracle: the same picture drawn on the CPU half-way between two frames, its UI where it stands.
/// </summary>
internal static partial class GpuGolden
{
    private const int GenRw = 320, GenRh = 180, GenDw = 640, GenDh = 360;

    /// <summary>What the wall and the square move by in a frame, in display pixels right and down. Even, so that both stand
    /// on whole pixels half-way.</summary>
    private const int GenWallX = -8, GenWallY = 4, GenSquareX = 6, GenSquareY = -4;

    private const int GenSquareAtX = 340, GenSquareAtY = 200, GenSquareSize = 96;

    /// <summary>Pixels along each edge left out of a comparison: what comes into view was in only one of the frames.</summary>
    private const int GenBorder = 32;

    /// <summary>Reversed depths: the wall's, and the square's before it and behind it.</summary>
    private const float GenWall = 0.004f, GenBefore = 0.02f, GenBehind = 0.002f;

    /// <summary>Decibels: what a frame shown as it is comes to, all but bit for bit, and what a right half-way picture does. The
    /// frames made come to 37.6 and more, the two frames laid over each other to 24.</summary>
    private const float GenSame = 80f, GenRight = 34f;

    /// <summary>The first frame after a cut in which AMD's shader weighs the optical flow, and the decibels that is to bring: a
    /// right search brings 3.3, one whose groups are put together wrongly none.</summary>
    private const int GenFlowFrom = 10;
    private const float GenFlowGain = 2f;

    /// <summary>How a frame of the golden differs from a plain one.</summary>
    [Flags]
    private enum GenAsk
    {
        Plain = 0,
        /// <summary>FSR draws from the same depth and velocity first.</summary>
        Upscaled = 1,
        /// <summary>FSR reads a depth with the square behind the wall; it is drawn before the wall after.</summary>
        DepthAfter = 2,
        /// <summary>The wall alone, with a velocity of zero, as a shadow that crosses it has.</summary>
        Unsaid = 4,
        /// <summary>No window image comes: nothing is made of the frame.</summary>
        Unshown = 8,
    }

    private static void FrameGenSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        using var rig = new GenRig(vk, log);
        string? why = rig.Ready();
        check.Expect(why == null, $"frame generation: ready on this GPU ({why})");
        if (why != null) return;

        // Given a wall and a nearer square that move apart, under a UI
        // When frames follow one another
        // Then the first stands for itself, and before each later one goes the picture half-way to it, with the UI where it is
        float first = rig.Frame(GenAsk.Plain, 0);
        float half = MathF.Min(rig.Frame(GenAsk.Plain, 1), MathF.Min(rig.Frame(GenAsk.Plain, 1), rig.Frame(GenAsk.Plain, 1)));
        check.Expect(first >= GenSame, FormattableString.Invariant($"frame generation: a first frame is shown as it is ({first:F1} dB, at least {GenSame})"));
        check.Expect(half >= GenRight, FormattableString.Invariant($"frame generation: the frame made between two is the picture half-way ({half:F1} dB, at least {GenRight})"));

        // Given a frame the window took no image for
        // When frames follow it
        // Then the next one stands for itself, and the one after has the picture half-way before it again
        rig.Frame(GenAsk.Unshown, 0);
        float late = rig.Frame(GenAsk.Plain, 0), again = rig.Frame(GenAsk.Plain, 1);
        check.Expect(late >= GenSame, FormattableString.Invariant($"frame generation: after a frame that was not shown the next is shown as it is ({late:F1} dB, at least {GenSame})"));
        check.Expect(again >= GenRight, FormattableString.Invariant($"frame generation: and the one after it has the picture half-way before it ({again:F1} dB, at least {GenRight})"));

        // Given FSR in the same frame
        // When it read the depth and velocity frame generation is handed
        // Then its dilated depth and motion serve both, and the frame made is right
        ulong before = vk.SharedFrames;
        float fsr = MathF.Min(rig.Frame(GenAsk.Upscaled, 1), rig.Frame(GenAsk.Upscaled, 1));
        ulong shared = vk.SharedFrames - before;
        check.Expect(shared == 2, $"frame generation: FSR's dilated depth and motion served {shared} of 2 frames");
        check.Expect(fsr >= GenRight, FormattableString.Invariant($"frame generation: a frame made from FSR's dilated depth and motion is the picture half-way ({fsr:F1} dB, at least {GenRight})"));

        // Given FSR in the same frame
        // When the depth is written again after it
        // Then frame generation reads the later depth itself, and the frame made is right
        float drawn = MathF.Min(rig.Frame(GenAsk.Upscaled | GenAsk.DepthAfter, 1), rig.Frame(GenAsk.Upscaled | GenAsk.DepthAfter, 1));
        shared = vk.SharedFrames - before - shared;
        check.Expect(shared == 0, $"frame generation: FSR's dilated depth and motion served {shared} frames whose depth was written after FSR read it");
        check.Expect(drawn >= GenRight, FormattableString.Invariant($"frame generation: a frame made after a later depth write is the picture half-way ({drawn:F1} dB, at least {GenRight})"));

        // Given a picture that moves where no velocity says so
        // When AMD's shader begins to weigh the optical flow in, some frames after the first
        // Then the search has found the motion: the frame made comes nearer to the picture half-way
        rig.Cut();
        rig.Frame(GenAsk.Unsaid, 0);
        float still = 0f, flow = float.MaxValue;
        for (int f = 1; f < GenFlowFrom; f++) still = MathF.Max(still, rig.Frame(GenAsk.Unsaid, 1));
        for (int f = 0; f < 3; f++) flow = MathF.Min(flow, rig.Frame(GenAsk.Unsaid, 1));
        check.Expect(flow >= still + GenFlowGain,
            FormattableString.Invariant($"frame generation: the motion search brings a frame with no velocity from {still:F1} to {flow:F1} dB (at least {GenFlowGain} more)"));
        log.Info(FormattableString.Invariant($"GpuGolden: frame generation, half-way {half:F1} dB, after one not shown {again:F1}, with FSR's motion {fsr:F1}, with a later depth {drawn:F1}, by the search alone {still:F1} to {flow:F1}"));
    }

    /// <summary>The noise at a corner of the pattern's cells, 0 to 1.</summary>
    private static float GenNoise(int x, int y)
    {
        uint h = unchecked((uint)x * 374761393u + (uint)y * 668265263u);
        h = unchecked((h ^ h >> 13) * 1274126177u);
        return ((h ^ h >> 16) & 0xFFFF) / 65535f;
    }

    /// <summary>The pattern at a pixel, 0 to 1: noise over cells of 9 pixels, smooth between their corners.</summary>
    private static float GenPattern(int x, int y)
    {
        (int cx, int rx) = Math.DivRem(x + 9000, 9);
        (int cy, int ry) = Math.DivRem(y + 9000, 9);
        float u = rx / 9f, v = ry / 9f;
        u *= u * (3f - 2f * u);
        v *= v * (3f - 2f * v);
        return float.Lerp(float.Lerp(GenNoise(cx, cy), GenNoise(cx + 1, cy), u), float.Lerp(GenNoise(cx, cy + 1), GenNoise(cx + 1, cy + 1), u), v);
    }

    /// <summary>Where a display pixel lies from the square's corner, <paramref name="half"/> half frames in; true inside it.</summary>
    private static bool GenInSquare(int half, int x, int y, out int sx, out int sy)
    {
        (sx, sy) = (x - GenSquareAtX - half * GenSquareX / 2, y - GenSquareAtY - half * GenSquareY / 2);
        return (uint)sx < GenSquareSize && (uint)sy < GenSquareSize;
    }

    /// <summary>The world's grey levels <paramref name="half"/> half frames in, top row first. The wall alone goes from black to
    /// near white: AMD's shader weighs the optical flow by how unlike the two frames' colours are.</summary>
    private static byte[] GenPicture(int half, bool square)
    {
        var px = new byte[GenDw * GenDh];
        int wx = half * GenWallX / 2, wy = half * GenWallY / 2, at = 0;
        (float low, float span) = square ? (20f, 150f) : (0f, 250f);
        for (int y = 0; y < GenDh; y++)
            for (int x = 0; x < GenDw; x++)
                px[at++] = square && GenInSquare(half, x, y, out int sx, out int sy)
                    ? (byte)(130f + 120f * GenPattern(sx - 4000, sy)) : (byte)(low + span * GenPattern(x - wx, y - wy));
        return px;
    }

    /// <summary><paramref name="world"/> under the UI, as the screen holds it: a panel that hides it and one that lets half
    /// of it through, and in the alpha how much of the world still shows.</summary>
    private static Rgba8[] GenShown(byte[] world)
    {
        Rgba8[] px = GenRgba(world);
        int at = 0;
        for (int y = 0; y < GenDh; y++)
            for (int x = 0; x < GenDw; x++, at++)
            {
                byte share = x is >= 40 and < 200 && y is >= 40 and < 80 ? (byte)0 : x is >= 240 and < 420 && y is >= 50 and < 130 ? (byte)128 : (byte)255;
                if (share == 255) continue;
                byte grey = (byte)MathF.Round(px[at].R * (share / 255f) + 230f * (1f - share / 255f));
                px[at] = new Rgba8(grey, grey, grey, share);
            }
        return px;
    }

    private static Rgba8[] GenRgba(byte[] grey) => Array.ConvertAll(grey, static g => new Rgba8(g, g, g));

    /// <summary>The render-size depth, bottom row first.</summary>
    private static float[] GenDepth(int half, bool square, float at)
    {
        var d = new float[GenRw * GenRh];
        int n = 0;
        for (int j = 0; j < GenRh; j++)
            for (int i = 0; i < GenRw; i++)
                d[n++] = square && GenInSquare(half, i * 2, GenDh - 2 - j * 2, out _, out _) ? at : GenWall;
        return d;
    }

    /// <summary>The render-size velocity, previous minus current in render pixels right and up, bottom row first; zero where
    /// the wall is alone.</summary>
    private static Half[] GenVelocity(int half, bool square)
    {
        var v = new Half[GenRw * GenRh * 2];
        if (!square) return v;
        int n = 0;
        for (int j = 0; j < GenRh; j++)
            for (int i = 0; i < GenRw; i++)
            {
                bool near = GenInSquare(half, i * 2, GenDh - 2 - j * 2, out _, out _);
                v[n++] = (Half)((near ? GenSquareX : GenWallX) * -0.5f);
                v[n++] = (Half)((near ? GenSquareY : GenWallY) * 0.5f);
            }
        return v;
    }

    /// <summary>PSNR of two pictures' red inside the border.</summary>
    private static float GenPsnr(ReadOnlySpan<Rgba8> a, ReadOnlySpan<Rgba8> b)
    {
        long sum = 0;
        for (int y = GenBorder; y < GenDh - GenBorder; y++)
        {
            ReadOnlySpan<Rgba8> ra = a.Slice(y * GenDw, GenDw), rb = b.Slice(y * GenDw, GenDw);
            for (int x = GenBorder; x < GenDw - GenBorder; x++)
            {
                int e = ra[x].R - rb[x].R;
                sum += e * e;
            }
        }
        double mean = sum / (double)((GenDw - 2 * GenBorder) * (GenDh - 2 * GenBorder));
        return (float)(10 * Math.Log10(255.0 * 255.0 / Math.Max(mean, 1e-4)));
    }

    /// <summary>The golden's images, and the frames played through them one after the other.</summary>
    private sealed unsafe class GenRig : IDisposable
    {
        private readonly VkBackend _vk;
        private readonly ExtenderLog _log;
        private readonly ImageId _world, _shown, _depth, _later, _vel, _colour, _out;
        private readonly BufferId _rb;
        private int _n;
        private bool _upscaled;

        public GenRig(VkBackend vk, ExtenderLog log)
        {
            (_vk, _log) = (vk, log);
            _world = PostImage(vk, Format.Rgba8, GenDw, GenDh, ImageUse.CopyDst | ImageUse.CopySrc, "golden gen world");
            _shown = PostImage(vk, Format.Rgba8, GenDw, GenDh, ImageUse.CopyDst | ImageUse.CopySrc, "golden gen shown");
            _depth = PostImage(vk, Format.R32F, GenRw, GenRh, ImageUse.Sampled | ImageUse.CopyDst, "golden gen depth");
            _later = PostImage(vk, Format.R32F, GenRw, GenRh, ImageUse.CopyDst | ImageUse.CopySrc, "golden gen later depth");
            _vel = PostImage(vk, Format.Rg16F, GenRw, GenRh, ImageUse.Sampled | ImageUse.CopyDst, "golden gen velocity");
            _colour = PostImage(vk, Format.Rgba16F, GenRw, GenRh, ImageUse.Sampled | ImageUse.CopyDst, "golden gen colour");
            _out = PostImage(vk, Format.Rgba16F, GenDw, GenDh, ImageUse.Sampled | ImageUse.Storage, "golden gen upscaled");
            _rb = vk.CreateBuffer(new BufferDesc(GenDw * GenDh * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden gen read"));
        }

        /// <summary>Null when FSR and frame generation take the golden's sizes, else why not.</summary>
        public string? Ready()
        {
            if (_world.IsNull || _shown.IsNull || _depth.IsNull || _later.IsNull || _vel.IsNull || _colour.IsNull || _out.IsNull || _rb.IsNull
                || !_vk.Upload(_colour, 0, 0, new byte[GenRw * GenRh * 8]) || !_vk.Resize(GenDw, GenDh))
                return "the golden's images were refused, logged above";
            Cut();
            string? why = _vk.FrameGenReady(GenRw, GenRh, GenDw, GenDh);
            for (int f = 0; f < FsrSettleFrames && why == VkBackend.Settling; f++) why = _vk.FrameGenReady(GenRw, GenRh, GenDw, GenDh);
            return why ?? FsrReadyHeld(_vk, GenRw, GenRh, GenDw, GenDh);
        }

        /// <summary>The next frame follows none.</summary>
        public void Cut() => RustHost.cxrs_alloy_frame_gen_revoke();

        /// <summary>Draws and presents the next frame. How near, in decibels, the frame made of it stands to the picture
        /// <paramref name="back"/> half frames before it; 0 when nothing was made or a step was refused (logged).</summary>
        public float Frame(GenAsk ask, int back)
        {
            int half = 2 * ++_n;
            bool square = (ask & GenAsk.Unsaid) == 0;
            byte[] world = GenPicture(half, square);
            float[] depth = GenDepth(half, square, GenBefore), first = (ask & GenAsk.DepthAfter) != 0 ? GenDepth(half, square, GenBehind) : depth;
            if (_vk.FrameGenReady(GenRw, GenRh, GenDw, GenDh) != null) return 0f;
            ImageId screen = _vk.Screen();
            if (screen.IsNull || !_vk.Upload(_world, 0, 0, MemoryMarshal.AsBytes(GenRgba(world).AsSpan())) || !_vk.Upload(_shown, 0, 0, MemoryMarshal.AsBytes(GenShown(world).AsSpan()))
                || !_vk.Upload(_depth, 0, 0, MemoryMarshal.AsBytes(first.AsSpan())) || !_vk.Upload(_later, 0, 0, MemoryMarshal.AsBytes(depth.AsSpan()))
                || !_vk.Upload(_vel, 0, 0, MemoryMarshal.AsBytes(GenVelocity(half, square).AsSpan()))) return 0f;
            var cl = new CommandList("golden gen", 1 << 12, _log);
            if ((ask & GenAsk.Upscaled) != 0)
            {
                cl.Upscale(Fsr.Command(_colour, _depth, _vel, default, _out, GenRw, GenRh, 0f, 0f, 16.6f, 0.1f, 100f, 1f, !_upscaled));
                _upscaled = true;
            }
            if ((ask & GenAsk.DepthAfter) != 0) cl.CopyImage(Whole(_later, _depth, GenRw, GenRh));
            cl.CopyImage(Whole(_world, screen, GenDw, GenDh));
            var f = new RustAlloyFrameGenFrame
            {
                Screen = screen.Value, Depth = _depth.Value, Motion = _vel.Value, RenderW = GenRw, RenderH = GenRh,
                Near = 0.1f, Far = 100f, FovY = 1f, DeltaS = 0.0166f, ClockReady = 1, Epoch = 1,
            };
            int bytes = RustHost.cxrs_alloy_frame_gen_record(&f);
            if (bytes <= 0) return 0f;
            cl.AppendRust(bytes);
            cl.CopyImage(Whole(_shown, screen, GenDw, GenDh));
            if (!_vk.Submit(cl)) return 0f;
            ImageId made = (ask & GenAsk.Unshown) != 0 ? default : _vk.GenerateUnseen();
            byte[]? got = made.IsNull ? null : PostRead(_vk, _log, made, GenDw, GenDh, 4, _rb);
            _vk.Present(1, _log);
            if (got == null) return 0f;
            // a made frame holds its rows bottom first
            var top = new Rgba8[GenDw * GenDh];
            for (int y = 0; y < GenDh; y++) MemoryMarshal.Cast<byte, Rgba8>(got).Slice((GenDh - 1 - y) * GenDw, GenDw).CopyTo(top.AsSpan(y * GenDw));
            return GenPsnr(top, GenShown(GenPicture(half - back, square)));
        }

        public void Dispose()
        {
            Cut();
            _vk.Destroy(_rb); _vk.Destroy(_out); _vk.Destroy(_colour); _vk.Destroy(_vel); _vk.Destroy(_later); _vk.Destroy(_depth);
            _vk.Destroy(_shown); _vk.Destroy(_world);
        }

        private static CopyImageCmd Whole(ImageId from, ImageId to, int w, int h)
            => new(from, new ImageRegion(0, 0, 0, 0), to, new ImageRegion(0, 0, 0, 0), w, h, 1);
    }
}
