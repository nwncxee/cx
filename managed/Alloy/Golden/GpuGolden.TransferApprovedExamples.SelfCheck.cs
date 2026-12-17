using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The transfer golden (approved-spec): a resource's first fill goes out on the transfer queue and arrives whole; a
/// fill into one a frame already used rides the frame's own submit and arrives as well. Oracles: hand-written byte
/// patterns, a 2x2 texture whose mip 1 average is worked by hand, and hand-written copy counts held to the backend's.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>A fixed byte pattern, distinct per <paramref name="seed"/>, the uploads carry.</summary>
    private static byte[] TransferBytes(int n, int seed)
    {
        var b = new byte[n];
        for (int i = 0; i < n; i++) b[i] = (byte)(i * 7 + seed);
        return b;
    }

    /// <summary>What arrives, on <paramref name="check"/> on every device; which queue sent it, on a suite of its own
    /// that skips on a device with no copy-only family and never logs a pass.</summary>
    private static void TransferSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        var queue = new Checker(log, "GpuGolden.TransferQueue.SelfCheck");
        if (!vk.HasTransfer) queue.Skip("no copy-only queue family on this device: E1, E2 and E3 check what arrives, not which queue sent it");
        TransferImage(vk, check, queue, log);
        TransferBuffer(vk, check, queue);
        TransferMips(vk, check, queue, log);
        TransferAsyncImage(vk, check, queue, log);
    }

    /// <summary>The transfer queue sent <paramref name="want"/> copies since <paramref name="before"/>; nothing to hold
    /// on a device without one, whose suite skipped.</summary>
    private static void Ships(VkBackend vk, Checker queue, long before, long want, string what)
    {
        if (vk.HasTransfer) queue.Expect(vk.Shipped - before == want, $"{what} sent {vk.Shipped - before} copies on the transfer queue, not {want}");
    }

    /// <summary>E1 and E1b: a new 4x4 texture filled, read back; filled again after that frame used it, read back.</summary>
    private static void TransferImage(VkBackend vk, Checker check, Checker queue, ExtenderLog log)
    {
        ImageId img = PostImage(vk, Format.Rgba8, 4, 4, ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc, "golden transfer texture");
        BufferId rb = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden transfer read"));
        try
        {
            check.Expect(!img.IsNull && !rb.IsNull, "E1: the texture or its readback was refused (logged above)");
            if (img.IsNull || rb.IsNull) return;
            byte[] first = TransferBytes(64, 3), second = TransferBytes(64, 101);
            long before = vk.Shipped;
            check.Expect(vk.Upload(img, 0, 0, first), "E1: the first fill was refused (logged above)");
            byte[]? got = PostRead(vk, log, img, 4, 4, 4, rb);
            check.Expect(got != null && got.AsSpan().SequenceEqual(first), "E1: the new texture does not read back the uploaded texels");
            Ships(vk, queue, before, 1, "E1: the new texture's fill");
            before = vk.Shipped;
            check.Expect(vk.Upload(img, 0, 0, second), "E1b: the second fill was refused (logged above)");
            got = PostRead(vk, log, img, 4, 4, 4, rb);
            check.Expect(got != null && got.AsSpan().SequenceEqual(second), "E1b: the used texture does not read back the new texels");
            Ships(vk, queue, before, 0, "E1b: a fill into a texture a frame already used");
        }
        finally
        {
            vk.Destroy(rb);
            vk.Destroy(img);
        }
    }

    /// <summary>E2 and E2b: a new vertex buffer filled, read back; a frame writes its head, more bytes fill its tail.</summary>
    private static void TransferBuffer(VkBackend vk, Checker check, Checker queue)
    {
        BufferId buf = vk.CreateBuffer(new BufferDesc(256, BufferUse.Vertex | BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden transfer vertices"));
        try
        {
            check.Expect(!buf.IsNull, "E2: the vertex buffer was refused (logged above)");
            if (buf.IsNull) return;
            byte[] first = TransferBytes(256, 5), head = TransferBytes(128, 77), tail = TransferBytes(128, 200);
            long before = vk.Shipped;
            var got = new byte[256];
            check.Expect(vk.Upload(buf, 0, first), "E2: the first fill was refused (logged above)");
            check.Expect(vk.Submit(new CommandList("golden transfer frame")) && vk.ReadBack(buf, got), "E2: the frame or the read was refused");
            check.Expect(got.AsSpan().SequenceEqual(first), "E2: the new vertex buffer does not read back the uploaded bytes");
            Ships(vk, queue, before, 1, "E2: the new buffer's fill");
            var cl = new CommandList("golden transfer use");
            cl.UpdateBuffer(buf, 0, head);
            check.Expect(vk.Submit(cl), "E2b: the frame that writes the buffer was refused");
            before = vk.Shipped;
            check.Expect(vk.Upload(buf, 128, tail), "E2b: the second fill was refused (logged above)");
            check.Expect(vk.Submit(new CommandList("golden transfer frame")) && vk.ReadBack(buf, got), "E2b: the frame or the read was refused");
            check.Expect(got.AsSpan(0, 128).SequenceEqual(head) && got.AsSpan(128).SequenceEqual(tail),
                "E2b: the used buffer does not read back the frame's head and the new tail");
            Ships(vk, queue, before, 0, "E2b: a fill into a buffer a frame already used");
        }
        finally { vk.Destroy(buf); }
    }

    /// <summary>E3: a new 2x2 texture's base filled, its mips generated; mip 1 is the average of the four texels. The
    /// base fill of a texture mipped in the same batch stays on the graphics queue, beside the blits that read it.
    /// Oracle by hand: red 0/100/200/40 -> 85, green 10/20/30/40 -> 25, blue 255/255/1/1 -> 128, alpha 255.</summary>
    private static void TransferMips(VkBackend vk, Checker check, Checker queue, ExtenderLog log)
    {
        ImageId img = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 2, 2, 1, 2, 1, 1,
            ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc, "golden transfer mips"));
        BufferId rb = vk.CreateBuffer(new BufferDesc(4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden transfer mip read"));
        try
        {
            check.Expect(!img.IsNull && !rb.IsNull, "E3: the texture or its readback was refused (logged above)");
            if (img.IsNull || rb.IsNull) return;
            long before = vk.Shipped;
            byte[] texels = [0, 10, 255, 255, 100, 20, 255, 255, 200, 30, 1, 255, 40, 40, 1, 255];
            check.Expect(vk.Upload(img, 0, 0, texels), "E3: the base fill was refused (logged above)");
            vk.GenerateMips(img);
            var cl = new CommandList("golden transfer mip readback", 1 << 10, log);
            cl.CopyImageToBuffer(new CopyToBufferCmd(img, new ImageRegion(1, 0, 0, 0), 1, 1, rb, 0));
            var got = new byte[4];
            bool read = vk.Submit(cl) && vk.ReadBack(rb, got);
            check.Expect(read, "E3: the mip readback was refused");
            byte[] want = [85, 25, 128, 255];
            int worst = 0;
            for (int k = 0; k < 4; k++) worst = Math.Max(worst, Math.Abs(got[k] - want[k]));
            check.Expect(read && worst <= 1, $"E3: mip 1 reads {got[0]},{got[1]},{got[2]},{got[3]}, not the base's average 85,25,128,255");
            Ships(vk, queue, before, 0, "E3: the base fill of a texture mipped in the same batch");
        }
        finally
        {
            vk.Destroy(rb);
            vk.Destroy(img);
        }
    }

    /// <summary>E4: async transfer-queue multi-mip image upload overlaps graphics submission without blocking,
    /// completes via non-blocking <see cref="VkBackend.PollAsyncTransfers"/>, acquires onto graphics, and reads
    /// back every mip intact while leaving <see cref="VkTextures.MutateGen"/> quiet for fresh streaming names.</summary>
    private static void TransferAsyncImage(VkBackend vk, Checker check, Checker queue, ExtenderLog log)
    {
        if (!vk.HasTransfer) return;
        ImageId img = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 4, 4, 1, 2, 1, 1,
            ImageUse.Sampled | ImageUse.CopyDst | ImageUse.CopySrc, "golden async transfer texture"));
        BufferId rb0 = vk.CreateBuffer(new BufferDesc(64, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden async read m0"));
        BufferId rb1 = vk.CreateBuffer(new BufferDesc(16, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden async read m1"));
        try
        {
            check.Expect(!img.IsNull && !rb0.IsNull && !rb1.IsNull, "E4: the async texture or its readbacks were refused");
            if (img.IsNull || rb0.IsNull || rb1.IsNull) return;
            byte[] m0 = TransferBytes(64, 17), m1 = TransferBytes(16, 83);
            long beforeShipped = vk.Shipped, beforeBatches = vk.AsyncTransferBatches;
            const uint tag = 77u;
            check.Expect(vk.UploadAsync(img, 0, 0, m0) && vk.UploadAsync(img, 1, 0, m1), "E4: async mip staging was refused");
            vk.TagAsyncUpload(tag);
            check.Expect(vk.SubmitAsyncTransfers(), "E4: SubmitAsyncTransfers was refused");
            Ships(vk, queue, beforeShipped, 2, "E4: the async 2-mip texture fill");
            queue.Expect(vk.AsyncTransferBatches - beforeBatches == 1, "E4: AsyncTransferBatches did not advance by 1");
            // An independent graphics frame submits cleanly without waiting on the async transfer.
            check.Expect(vk.Submit(new CommandList("golden async independent frame")), "E4: independent graphics frame was refused");
            var done = new System.Collections.Generic.List<uint>();
            long deadline = System.Diagnostics.Stopwatch.GetTimestamp() + System.Diagnostics.Stopwatch.Frequency * 2;
            while (done.Count == 0 && System.Diagnostics.Stopwatch.GetTimestamp() < deadline)
            {
                vk.PollAsyncTransfers(done);
                if (done.Count == 0) System.Threading.Thread.Yield();
            }
            check.Expect(done.Count == 1 && done[0] == tag, $"E4: PollAsyncTransfers returned {done.Count} tag(s) instead of tag 0x{tag:x}");
            var cl = new CommandList("golden async mip readback", 1 << 10, log);
            cl.CopyImageToBuffer(new CopyToBufferCmd(img, new ImageRegion(0, 0, 0, 0), 4, 4, rb0, 0));
            cl.CopyImageToBuffer(new CopyToBufferCmd(img, new ImageRegion(1, 0, 0, 0), 2, 2, rb1, 0));
            var got0 = new byte[64];
            var got1 = new byte[16];
            bool read = vk.Submit(cl) && vk.ReadBack(rb0, got0) && vk.ReadBack(rb1, got1);
            check.Expect(read && got0.AsSpan().SequenceEqual(m0) && got1.AsSpan().SequenceEqual(m1),
                "E4: async transferred mip 0/1 did not read back the uploaded texels");

            // VkTextures.MutateGen stays quiet on brand-new streaming names and advances when forgotten.
            VkTextures.DeviceForCheck(vk);
            try
            {
                uint freshName = VkTextures.NewName();
                long mut0 = VkTextures.MutateGen, gen0 = VkTextures.Generation;
                var samp = new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Repeat);
                ImageId aimg = VkTextures.BeginAsync(vk, freshName, Format.Rgba8, 2, 2, 1, false, in samp, "golden async vktex",
                                                     out SamplerId sid, out long ibytes, out bool parked);
                check.Expect(!aimg.IsNull && !parked && !VkTextures.Has(freshName),
                    "E4: BeginAsync did not create an unseated image");
                check.Expect(VkTextures.CompleteAsync(vk, freshName, aimg, sid, Format.Rgba8, 2, 2, 1, false, in samp, "golden async vktex", ibytes),
                    "E4: CompleteAsync refused to seat the image");
                check.Expect(VkTextures.Has(freshName) && VkTextures.Generation != gen0 && VkTextures.MutateGen == mut0,
                    "E4: fresh streaming CompleteAsync bumped MutateGen (would bust static batch cache)");
                VkTextures.Forget(freshName);
                check.Expect(VkTextures.MutateGen != mut0, "E4: VkTextures.Forget did not bump MutateGen");
            }
            finally { VkTextures.DeviceForCheck(null); }
        }
        finally
        {
            vk.Destroy(rb1);
            vk.Destroy(rb0);
            vk.Destroy(img);
        }
    }
}
