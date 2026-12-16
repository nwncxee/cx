using System;
using CX.Framework;
using CX.Rhi;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>The frame hold: a buffer the frame's list names and then destroys must outlive every OTHER graphics
    /// submit made before the frame goes out, and go once the frame's own submit has finished. Oracle: whether the
    /// buffer's id still resolves after each submit has been waited out and the dead drained. Runs after
    /// <see cref="PresentHoldCheck"/>, which leaves the 1x1 spare screen the side list clears.</summary>
    internal void FrameHoldCheck(Checker check, ExtenderLog log)
    {
        var frame = new CommandList("frame hold check frame", 256, log);
        var side = new CommandList("frame hold check side", 256, log);
        byte[] word = [1, 2, 3, 4];

        BufferId buf = CreateBuffer(new BufferDesc(4, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "frame hold check buffer"));
        frame.Reset();
        BeginFrameRecording(frame);
        frame.UpdateBuffer(buf, 0, word);
        Destroy(buf);
        side.Reset();
        side.ClearImage(_spare);
        bool sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        DrainDead();
        check.Expect(sideRan && _buffers.TryGet(buf.Value, out _),
            "a buffer the frame destroyed outlives a side submit made, and finished, while the frame was still recording");
        bool sent = Submit(frame);
        EndFrameRecording(sent);
        bool frameRan = sent && WaitSubmitted();
        DrainDead();
        check.Expect(frameRan && !_buffers.TryGet(buf.Value, out _), "...and goes once the frame's own submit has finished");

        // the same through the command buffer held for the present, where the frame's value is only known at the present
        buf = CreateBuffer(new BufferDesc(4, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "frame hold check buffer"));
        frame.Reset();
        BeginFrameRecording(frame);
        frame.UpdateBuffer(buf, 0, word);
        Destroy(buf);
        side.Reset();
        side.ClearImage(_spare);
        sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        bool held = HoldForPresent(frame);
        EndFrameRecording(held);
        DrainDead();
        check.Expect(sideRan && held && _buffers.TryGet(buf.Value, out _),
            "a held frame's destroyed buffer outlives the side submit while the frame waits for the present");
        frameRan = held && WaitSubmitted();
        DrainDead();
        check.Expect(frameRan && !_buffers.TryGet(buf.Value, out _), "...and goes once the held frame has been queued and finished");

        // an abandoned recording leaves nothing held: the next submit's frees pass as they always did
        buf = CreateBuffer(new BufferDesc(4, BufferUse.Storage | BufferUse.CopyDst, MemoryKind.Device, "frame hold check buffer"));
        frame.Reset();
        BeginFrameRecording(frame);
        EndFrameRecording(false);
        Destroy(buf);
        side.Reset();
        side.ClearImage(_spare);
        sideRan = !buf.IsNull && Submit(side) && WaitSubmitted();
        DrainDead();
        check.Expect(sideRan && !_buffers.TryGet(buf.Value, out _), "an abandoned frame recording holds nothing back");
    }
}
