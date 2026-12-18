using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>The frame hold: a buffer the frame's list names and then destroys must outlive every OTHER graphics
    /// submit made before the frame goes out, and go once the frame's own submit has finished. Oracle: whether the
    /// buffer's Vulkan object still exists after each submit has been waited out (<c>cxrs_vk_buf_alive</c>, which
    /// retires what has completed first). Runs after <see cref="PresentHoldCheck"/>, which leaves the 1x1 spare
    /// screen the side list clears.</summary>
    internal void FrameHoldCheck(Checker check, ExtenderLog log)
    {
        var frame = new CommandList("frame hold check frame", 256, log);
        var side = new CommandList("frame hold check side", 256, log);
        byte[] word = [1, 2, 3, 4];
        ImageId spare = Screen();
        if (spare.IsNull) { check.Expect(false, "frame hold: the spare screen the side list clears exists"); return; }

        BufferId buf = Made(out ulong key);
        frame.Reset();
        BeginFrameRecording(frame);
        frame.UpdateBuffer(buf, 0, word);
        Destroy(buf);
        side.Reset();
        side.ClearImage(spare);
        bool sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        check.Expect(sideRan && Alive(key),
            "a buffer the frame destroyed outlives a side submit made, and finished, while the frame was still recording");
        bool sent = Submit(frame);
        EndFrameRecording(sent);
        bool frameRan = sent && WaitSubmitted();
        check.Expect(frameRan && !Alive(key), "...and goes once the frame's own submit has finished");

        // the same through the command buffer held for the present, where the frame's value is only known at the present
        buf = Made(out key);
        frame.Reset();
        BeginFrameRecording(frame);
        frame.UpdateBuffer(buf, 0, word);
        Destroy(buf);
        side.Reset();
        side.ClearImage(spare);
        sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        bool held = HoldForPresent(frame);
        EndFrameRecording(held);
        check.Expect(sideRan && held && Alive(key),
            "a held frame's destroyed buffer outlives the side submit while the frame waits for the present");
        frameRan = held && WaitSubmitted();
        check.Expect(frameRan && !Alive(key), "...and goes once the held frame has been queued and finished");

        // an abandoned recording leaves nothing held: the next submit's frees pass as they always did
        buf = Made(out key);
        frame.Reset();
        BeginFrameRecording(frame);
        EndFrameRecording(false);
        Destroy(buf);
        side.Reset();
        side.ClearImage(spare);
        sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        // a buffer with no key reads as gone, so the key is asked for by name: without it nothing was observed
        check.Expect(key != 0, "frame hold: the buffer made for the abandoned recording has a key to ask after");
        check.Expect(sideRan && key != 0 && !Alive(key), "an abandoned frame recording holds nothing back");

        // a frame held for the present is timed as one sent at once. It is recorded at the present, after FrameTimed
        // has ended the frame's timing, so its GPU time is banked only if the hold carried the frame's say with it.
        // Oracle: the driver's own timestamps around the held list, read back once its slot comes round again.
        // a pair is read when its slot is next recorded into, so enough frames that the slots come round
        const int HeldTimedFrames = 64;
        bool timeWas = TimeFrame;
        TakeGpuMs(out _);
        bool timedRan = true;
        for (int i = 0; i < HeldTimedFrames && timedRan; i++)
        {
            TimeFrame = true;
            frame.Reset();
            BeginFrameRecording(frame);
            for (int k = 0; k < 32; k++) frame.ClearImage(spare);
            held = HoldForPresent(frame);
            EndFrameRecording(held);
            FrameTimed();
            timedRan = held && WaitSubmitted();
        }
        double heldMs = TakeGpuMs(out int heldFrames);
        TimeFrame = timeWas;
        check.Expect(timedRan && heldFrames == HeldTimedFrames && heldMs > 0,
            $"a timed frame held for the present banks its GPU time ({heldMs:F4} ms over {heldFrames} frame(s), ran {timedRan})");

        // uploads past the staging budget while the frame is being recorded: the blocks the earlier ones filled go out
        // in a submit of their own and come back, as they do outside a frame. An area's cached lightmap lands this way.
        ImageId big = CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 1024, 1024, 1, 1, 1, 1,
                                                ImageUse.Sampled | ImageUse.CopyDst, "frame hold check upload target"));
        byte[] texels = new byte[1024 * 1024 * 4];
        frame.Reset();
        BeginFrameRecording(frame);
        int landed = 0;
        const int Uploads = 80;   // 320 MiB through a 256 MiB budget
        for (int i = 0; i < Uploads && !big.IsNull; i++)
            if (Upload(big, 0, 0, texels)) landed++;
        frame.ClearImage(spare);
        sent = Submit(frame);
        EndFrameRecording(sent);
        check.Expect(landed == Uploads && sent && WaitSubmitted(),
            $"uploads past the staging budget inside a frame's recording all land ({landed} of {Uploads}, frame sent {sent})");
        if (!big.IsNull) Destroy(big);

        // uploads that fill the staging budget to the byte, then a write the frame's own list stages. Every block is
        // filling for that list's submit, which cannot go out ahead of itself, so nothing can be waited out: the list
        // must still be sent, since a list refused for want of staging is a frame dropped with every write it carried.
        // An area whose cached lightmap comes to the budget met this on the first frame after the load.
        const int BlockSide = 2048, BlockRows = 1024;   // 8 MiB of Rgba8: one staging block
        const int Fill = (int)(StagingBudget / (long)UploadBlockBytes);
        const int Staged = 128 << 10;   // past what an UpdateBuffer carries inline
        ImageId full = CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, BlockSide, BlockRows, 1, 1, 1, 1,
                                                 ImageUse.Sampled | ImageUse.CopyDst, "frame hold check budget target"));
        BufferId wide = CreateBuffer(new BufferDesc(Staged, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "frame hold check staged write"));
        var wideFrame = new CommandList("frame hold check staged frame", Staged + 4096, log);
        byte[] block = new byte[BlockSide * BlockRows * 4];
        wideFrame.Reset();
        BeginFrameRecording(wideFrame);
        landed = 0;
        for (int i = 0; i < Fill && !full.IsNull; i++)
            if (Upload(full, 0, 0, block)) landed++;
        wideFrame.UpdateBuffer(wide, 0, new byte[Staged]);
        sent = !wide.IsNull && Submit(wideFrame);
        EndFrameRecording(sent);
        check.Expect(landed == Fill && sent && WaitSubmitted(),
            $"a frame that stages a write after uploads filled the staging budget is still sent ({landed} of {Fill} uploads, frame sent {sent})");
        if (!full.IsNull) Destroy(full);
        if (!wide.IsNull) Destroy(wide);

        // a held frame refused where nobody is told: a side submit queues the held list first and goes on without it.
        // The frame's caller was told it was held, so the present must say the frame was not drawn -- once.
        buf = Made(out key);
        frame.Reset();
        BeginFrameRecording(frame);
        frame.UpdateBuffer(buf, 8, word);   // past the buffer's 4 bytes: refused when the list is recorded
        held = HoldForPresent(frame);
        EndFrameRecording(held);
        side.Reset();
        side.ClearImage(spare);
        sideRan = held && Submit(side) && WaitSubmitted();
        bool told = !Present(0, log);
        bool clean = Present(0, log);
        check.Expect(sideRan && told && clean,
            $"a held frame refused under a side submit is reported by the next present, and only that one (held {held}, side ran {sideRan}, told {told}, the present after it {clean})");
        if (!buf.IsNull) Destroy(buf);

        BufferId Made(out ulong k)
        {
            BufferId b = CreateBuffer(new BufferDesc(4, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "frame hold check buffer"));
            k = b.IsNull ? 0 : cxrs_vk_buf_key(_dev, b.Value);
            return b;
        }
        bool Alive(ulong k) => k != 0 && cxrs_vk_buf_alive(_dev, k) != 0;
    }
}
