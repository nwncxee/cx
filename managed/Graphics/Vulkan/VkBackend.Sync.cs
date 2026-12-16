using System;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// The timelines, backed by the Verus-verified Rust core (<c>cxrs</c>): graphics submit n signals value n + 1,
/// which every lifetime waits on; async and transfer queues count their own, joined by graphics submits.
/// </summary>
internal sealed unsafe partial class VkBackend
{
    private enum TimelineLane : byte { Graphics = 0, Async = 1, Transfer = 2 }

    private readonly VkSemaphore _timeline;
    private readonly IntPtr _tl;
    private readonly IntPtr _gfxSlots;
    /// <summary>The frames recorded on the CPU and not yet finished by the GPU (<c>cx_core</c>'s <c>FrameHold</c>).</summary>
    private readonly IntPtr _frameHold;
    private readonly FrameBracket _frame = new();

    /// <summary>The frame recording that is open: its list, whether it rides the command buffer held for the present,
    /// and the lists already named for submitting inside it.</summary>
    private sealed class FrameBracket
    {
        public CommandList? List;
        public bool RidesHeld;
        public readonly HashSet<string> Said = new(StringComparer.Ordinal);
    }

    /// <summary><paramref name="frame"/> starts being recorded on the CPU. Until <see cref="EndFrameRecording"/> the
    /// backend cannot see which buffers the list already names, so a destroy made now is stamped with the next
    /// graphics submit -- and any OTHER graphics submit before the frame goes out (an upload flush, a readback) would
    /// take that value and free the buffer under the frame. From here the completed counter every lifetime reads
    /// shows no value past this point until the submit that carries the frame has finished.</summary>
    internal void BeginFrameRecording(CommandList frame)
    {
        if (!OnThread("BeginFrameRecording")) return;
        _frame.List = frame;
        _frame.RidesHeld = false;
        cxrs_vk_frame_hold_open(_frameHold, _submits);
    }

    /// <summary>The frame's recording is over: <paramref name="submitted"/> when its list was submitted or is held for
    /// the present (the hold then ends on the submit that carries it), false when it was abandoned.</summary>
    internal void EndFrameRecording(bool submitted)
    {
        if (!OnThread("EndFrameRecording") || _frame.List == null) return;
        if (submitted && _held.Slot != null) { _frame.RidesHeld = true; return; }
        CloseFrameHold(submitted ? _submits : -1);
    }

    /// <summary>The open frame hold ends at graphics value <paramref name="end"/>; below 0, it was abandoned.</summary>
    private void CloseFrameHold(long end)
    {
        _frame.List = null;
        _frame.RidesHeld = false;
        cxrs_vk_frame_hold_close(_frameHold, end);
    }

    /// <summary>Say, once per list, that <paramref name="list"/> is a graphics submit made while the frame was still
    /// being recorded: harmless under the frame hold, but each one delays every free of that frame and is worth knowing.</summary>
    private void NoteMidFrameSubmit(CommandList list)
    {
        if (_frame.List == null || _frame.RidesHeld || ReferenceEquals(list, _frame.List) || list.Async) return;
        if (cxrs_vk_frame_hold_is_open(_frameHold) == 0 || !_frame.Said.Add(list.Name)) return;
        _log.Always($"VkBackend: list {list.Name} was submitted while the frame was still being recorded -- what the frame "
                  + "destroyed before it waits for the frame's own submit (logged once per list)");
    }

    private long _submits => cxrs_vk_timeline_submits(_tl);
    private long _frames => cxrs_vk_timeline_frames(_tl);

    /// <summary>The graphics value a use recorded now, or an object freed now, waits out.</summary>
    private long Next => cxrs_vk_timeline_next_stamp(_tl);

    /// <summary>The value a caller that recycles memory of its OWN stamps a place given back now with.</summary>
    internal long FreeStamp => Next;

    /// <summary>Has the timeline reached <paramref name="value"/>, as last read? Conservative between reads.</summary>
    private bool Passed(long value) => cxrs_vk_timeline_passed(_tl, value) != 0;

    /// <summary>Has the transfer timeline reached <paramref name="value"/>, as last read?</summary>
    private bool TransferPassed(long value) => value <= 0 || value <= CachedCompleted(TimelineLane.Transfer);

    /// <summary>Has the timeline reached <paramref name="value"/>, reading the counter when the last read says no?</summary>
    private bool PassedNow(long value) => Passed(value) || value <= Refresh();

    private long Refresh() => RefreshLane(TimelineLane.Graphics, _timeline);

    /// <summary>Read <paramref name="sem"/>'s counter into <see cref="_tl"/>; a refused read keeps the last one.</summary>
    private long RefreshLane(TimelineLane lane, VkSemaphore sem)
    {
        ulong v;
        VkResult r = _vkd.vkGetSemaphoreCounterValue(sem, &v);
        if (r == VkResult.Success)
            return lane switch
            {
                TimelineLane.Async => cxrs_vk_timeline_note_async_completed(_tl, (long)v),
                TimelineLane.Transfer => cxrs_vk_timeline_note_transfer_completed(_tl, (long)v),
                _ => cxrs_vk_timeline_note_completed(_tl, cxrs_vk_frame_hold_visible(_frameHold, (long)v)),
            };
        Fault($"vkGetSemaphoreCounterValue returned {r}");
        return lane switch
        {
            TimelineLane.Async => cxrs_vk_timeline_async_completed(_tl),
            TimelineLane.Transfer => cxrs_vk_timeline_transfer_completed(_tl),
            _ => cxrs_vk_timeline_completed(_tl),
        };
    }

    private long CachedCompleted(TimelineLane lane) => lane switch
    {
        TimelineLane.Async => cxrs_vk_timeline_async_completed(_tl),
        TimelineLane.Transfer => cxrs_vk_timeline_transfer_completed(_tl),
        _ => cxrs_vk_timeline_completed(_tl),
    };

    private VkSemaphore MakeTimeline()
    {
        Check(TryMakeTimeline(out VkSemaphore s), "vkCreateSemaphore (timeline)");
        return s;
    }

    /// <summary>Create a timeline semaphore starting at 0 without throwing, for optional features like low-latency sleep.</summary>
    private VkResult TryMakeTimeline(out VkSemaphore s)
    {
        var tci = new VkSemaphoreTypeCreateInfo { semaphoreType = VkSemaphoreType.Timeline, initialValue = 0 };
        var ci = new VkSemaphoreCreateInfo { pNext = &tci };
        VkSemaphore made;
        VkResult r = _vkd.vkCreateSemaphore(&ci, &made);
        s = r == VkResult.Success ? made : default;
        return r;
    }

    /// <summary>Invoke <c>vkLatencySleepNV</c> and block on its timeline semaphore signal with a bounded timeout.</summary>
    private VkResult SleepLatencyNv(ulong value)
    {
        var si = new VkLatencySleepInfoNV { signalSemaphore = _lat.SleepSem, value = value };
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        VkResult r = _vkd.vkLatencySleepNV(_swap.Chain, &si);
        if (r != VkResult.Success) return r;
        _lat.SleepVal = value;
        VkSemaphore sem = _lat.SleepSem;
        var wi = new VkSemaphoreWaitInfo { semaphoreCount = 1, pSemaphores = &sem, pValues = &value };
        r = _vkd.vkWaitSemaphores(&wi, WaitTimeoutNs);
        _sleepTicks += System.Diagnostics.Stopwatch.GetTimestamp() - t0;
        return r;
    }

    /// <summary>Block until the graphics timeline reaches <paramref name="value"/>.</summary>
    private VkResult WaitFor(long value)
    {
        if (value > _submits) SubmitHeld();
        return WaitForLane(TimelineLane.Graphics, _timeline, value);
    }

    /// <summary>Block until <paramref name="sem"/> reaches <paramref name="value"/>, banking the blocked time.</summary>
    private VkResult WaitForLane(TimelineLane lane, VkSemaphore sem, long value)
    {
        if (value <= CachedCompleted(lane) || value <= RefreshLane(lane, sem)) return VkResult.Success;
        ulong v = (ulong)value;
        var wi = new VkSemaphoreWaitInfo { semaphoreCount = 1, pSemaphores = &sem, pValues = &v };
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        VkResult r = _vkd.vkWaitSemaphores(&wi, WaitTimeoutNs);
        _waitTicks += System.Diagnostics.Stopwatch.GetTimestamp() - t0;
        RefreshLane(lane, sem);
        if (r == VkResult.Timeout) SayStall(sem, value);
        return r;
    }

    private Slot? TakeSlot() => TakeSlot(TimelineLane.Graphics, _slots, _gfxSlots, _cmdPool, _timeline);

    /// <summary>The least recently submitted slot once finished, else a new one, else wait on the oldest.</summary>
    private Slot? TakeSlot(TimelineLane lane, List<Slot> slots, IntPtr slotLane, VkCommandPool pool, VkSemaphore sem)
    {
        long completed = RefreshLane(lane, sem);
        NativeSlotPick pick;
        cxrs_vk_slot_lane_pick(slotLane, completed, &pick);
        if (pick.Kind == SlotReuse) return slots[(int)pick.Idx];
        if (pick.Kind == SlotAlloc)
        {
            var ai = new VkCommandBufferAllocateInfo { commandPool = pool, level = VkCommandBufferLevel.Primary, commandBufferCount = 1 };
            VkCommandBuffer cb;
            VkResult a = _vkd.vkAllocateCommandBuffers(&ai, &cb);
            if (a != VkResult.Success) { Fault($"a recording slot's command buffer was refused ({a})"); return null; }
            int idx = cxrs_vk_slot_lane_push(slotLane);
            var made = new Slot(idx) { Cmd = cb };
            slots.Add(made);
            return made;
        }
        VkResult waited = WaitForLane(lane, sem, pick.WaitValue);
        if (waited == VkResult.Success) return slots[(int)pick.Idx];
        if (waited == VkResult.ErrorDeviceLost) ReportDeviceFault(deviceLost: true);
        Fault(waited == VkResult.ErrorDeviceLost
            ? "the device was LOST running an earlier submit -- a GPU fault in a recorded pass"
            : $"no recording slot came free ({waited}) -- a semaphore never signalled, or the GPU is stuck");
        return null;
    }

    /// <summary>At a present: wait for the frame <see cref="FramesInFlight"/> back to finish.</summary>
    private VkResult WaitFrame() => WaitFor(cxrs_vk_timeline_wait_frame_value(_tl));

    /// <summary>The frame ends on the last submit made so far, and the alias lanes end with it.</summary>
    private void EndFrame()
    {
        long frames = cxrs_vk_timeline_end_frame(_tl);
        Vma.vmaSetCurrentFrameIndex(_vma, (uint)frames);
        EndAliasFrame();
        MoveBackCheck();
    }

    /// <summary>The acquire semaphore of the window image taken last.</summary>
    private VkSemaphore Acquired => _scr.Acquire[(int)cxrs_vk_timeline_acquire_slot(_tl)];

    /// <summary>Submit <paramref name="cb"/> on the graphics queue with verified timeline/join waits and signals.</summary>
    private VkResult QueueSubmit(VkCommandBuffer cb, VkSemaphore wait, VkSemaphore signal, bool counted = true, bool besideAsked = false)
    {
        NativeGraphicsSubmitPlan plan;
        cxrs_vk_timeline_plan_graphics(_tl, (byte)(cb.IsNotNull ? 1 : 0), (byte)(counted ? 1 : 0), (byte)(besideAsked ? 1 : 0), &plan);
        var cbi = new VkCommandBufferSubmitInfo { commandBuffer = cb };
        VkSemaphoreSubmitInfo* w = stackalloc VkSemaphoreSubmitInfo[3];
        uint nw = 0;
        if (wait.IsNotNull) w[nw++] = new VkSemaphoreSubmitInfo { semaphore = wait, stageMask = AcquireStages };
        if (plan.JoinAsync != 0) w[nw++] = new VkSemaphoreSubmitInfo { semaphore = _async!.Timeline, value = (ulong)plan.JoinAsync, stageMask = VkPipelineStageFlags2.AllCommands };
        if (plan.JoinTransfer != 0) w[nw++] = new VkSemaphoreSubmitInfo { semaphore = _transfer!.Timeline, value = (ulong)plan.JoinTransfer, stageMask = VkPipelineStageFlags2.AllCommands };
        VkSemaphoreSubmitInfo* sig = stackalloc VkSemaphoreSubmitInfo[2];
        uint n = 0;
        if (plan.SignalValue != 0) sig[n++] = new VkSemaphoreSubmitInfo { semaphore = _timeline, value = (ulong)plan.SignalValue, stageMask = VkPipelineStageFlags2.AllCommands };
        if (signal.IsNotNull) sig[n++] = new VkSemaphoreSubmitInfo { semaphore = signal, stageMask = VkPipelineStageFlags2.AllCommands };
        var si = new VkSubmitInfo2
        {
            waitSemaphoreInfoCount = nw, pWaitSemaphoreInfos = w,
            commandBufferInfoCount = cb.IsNull ? 0u : 1u, pCommandBufferInfos = &cbi,
            signalSemaphoreInfoCount = n, pSignalSemaphoreInfos = sig,
        };
        var subPid = new VkLatencySubmissionPresentIdNV();
        if (counted && cb.IsNotNull && TryGetNvSubmitPresentId(out ulong pid))
        {
            subPid.presentID = pid;
            si.pNext = &subPid;
        }
        VkResult r = _vkd.vkQueueSubmit2(_queue, 1, &si, default);
        if (r == VkResult.Success)
        {
            NoteSubmit(new SubmitNote(plan.SignalValue, _submits, wait.IsNotNull, plan.JoinAsync, plan.JoinTransfer, _stall.Name));
            cxrs_vk_timeline_commit_graphics(_tl, &plan);
        }
        else if (r == VkResult.ErrorDeviceLost)
        {
            ReportDeviceFault(deviceLost: true);
        }
        return r;
    }

    /// <summary>The recorded <paramref name="cb"/> on the async queue, after the last graphics submit.</summary>
    private VkResult AsyncSubmit(VkCommandBuffer cb)
    {
        QueueLane a = _async!;
        NativeAsyncSubmitPlan plan;
        cxrs_vk_timeline_plan_async(_tl, &plan);
        var cbi = new VkCommandBufferSubmitInfo { commandBuffer = cb };
        var w = new VkSemaphoreSubmitInfo { semaphore = _timeline, value = (ulong)plan.WaitGraphics, stageMask = VkPipelineStageFlags2.AllCommands };
        var sig = new VkSemaphoreSubmitInfo { semaphore = a.Timeline, value = (ulong)plan.SignalAsync, stageMask = VkPipelineStageFlags2.AllCommands };
        var si = new VkSubmitInfo2
        {
            waitSemaphoreInfoCount = plan.WaitGraphics > 0 ? 1u : 0u, pWaitSemaphoreInfos = &w,
            commandBufferInfoCount = 1, pCommandBufferInfos = &cbi,
            signalSemaphoreInfoCount = 1, pSignalSemaphoreInfos = &sig,
        };
        VkResult r = _vkd.vkQueueSubmit2(a.Queue, 1, &si, default);
        if (r == VkResult.Success) cxrs_vk_timeline_commit_async(_tl);
        else if (r == VkResult.ErrorDeviceLost) ReportDeviceFault(deviceLost: true);
        return r;
    }

    /// <summary>The recorded <paramref name="cb"/> on the transfer queue <paramref name="t"/>, waiting on nothing.</summary>
    private VkResult TransferSubmit(QueueLane t, VkCommandBuffer cb, out long signalled)
    {
        long sigVal = cxrs_vk_timeline_plan_transfer(_tl);
        var cbi = new VkCommandBufferSubmitInfo { commandBuffer = cb };
        var sig = new VkSemaphoreSubmitInfo { semaphore = t.Timeline, value = (ulong)sigVal, stageMask = VkPipelineStageFlags2.AllCommands };
        var si = new VkSubmitInfo2 { commandBufferInfoCount = 1, pCommandBufferInfos = &cbi, signalSemaphoreInfoCount = 1, pSignalSemaphoreInfos = &sig };
        VkResult r = _vkd.vkQueueSubmit2(t.Queue, 1, &si, default);
        if (r == VkResult.ErrorDeviceLost) ReportDeviceFault(deviceLost: true);
        signalled = r == VkResult.Success ? cxrs_vk_timeline_commit_transfer(_tl) : 0;
        return r;
    }

    /// <summary>An asynchronous streaming copy batch on the transfer queue <paramref name="t"/>; does not force
    /// the current graphics frame to wait on it (joined once completed via <see cref="PollAsyncTransfers"/>).</summary>
    private VkResult AsyncTransferSubmit(QueueLane t, VkCommandBuffer cb, out long signalled)
    {
        long sigVal = cxrs_vk_timeline_plan_transfer(_tl);
        var cbi = new VkCommandBufferSubmitInfo { commandBuffer = cb };
        var sig = new VkSemaphoreSubmitInfo { semaphore = t.Timeline, value = (ulong)sigVal, stageMask = VkPipelineStageFlags2.AllCommands };
        var si = new VkSubmitInfo2 { commandBufferInfoCount = 1, pCommandBufferInfos = &cbi, signalSemaphoreInfoCount = 1, pSignalSemaphoreInfos = &sig };
        VkResult r = _vkd.vkQueueSubmit2(t.Queue, 1, &si, default);
        if (r == VkResult.ErrorDeviceLost) ReportDeviceFault(deviceLost: true);
        signalled = r == VkResult.Success ? cxrs_vk_timeline_commit_async_transfer(_tl) : 0;
        return r;
    }

    /// <summary><paramref name="cb"/> run with the queue waited out, off the timeline.</summary>
    private VkResult SubmitAndIdle(VkCommandBuffer cb, out bool queued)
    {
        SubmitHeld();
        _stall.Name = "idle-waited";
        VkResult r = QueueSubmit(cb, default, default, counted: false);
        queued = r == VkResult.Success;
        if (!queued) return r;
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        r = _vkd.vkQueueWaitIdle(_queue);
        _waitTicks += System.Diagnostics.Stopwatch.GetTimestamp() - t0;
        return r;
    }

    /// <summary>The swapchain's next image into <paramref name="sem"/>, waiting at most <see cref="WaitTimeoutNs"/>.</summary>
    private VkResult AcquireNext(VkSemaphore sem, out uint idx)
    {
        uint i = 0;
        VkResult r = _vkd.vkAcquireNextImageKHR(_swap.Chain, WaitTimeoutNs, sem, default, &i);
        idx = i;
        return r;
    }

    /// <summary>Swapchain image <paramref name="idx"/> to the window, once its ready semaphore signals.</summary>
    private VkResult QueuePresent(int idx, ulong presentId = 0)
    {
        VkSemaphore ready = _swap.Ready[idx];
        VkSwapchainKHR chain = _swap.Chain;
        uint at = (uint)idx;
        var pidInfo = new VkPresentIdKHR { swapchainCount = 1, pPresentIds = &presentId };
        var pi = new VkPresentInfoKHR
        {
            pNext = presentId != 0 ? &pidInfo : null,
            waitSemaphoreCount = 1, pWaitSemaphores = &ready, swapchainCount = 1, pSwapchains = &chain, pImageIndices = &at,
        };
        return _vkd.vkQueuePresentKHR(_queue, &pi);
    }

    /// <summary>Block until the submit that last waited acquire semaphore <paramref name="waitedBy"/> has finished.</summary>
    private VkResult AcquireFree(long waitedBy)
        => waitedBy == long.MaxValue ? _vkd.vkQueueWaitIdle(_queue) : WaitFor(waitedBy);

    /// <summary>An acquire no submit waited on: drain its semaphore off the timeline before reuse.</summary>
    private void Unacquire()
    {
        if (cxrs_vk_timeline_begin_unacquire(_tl) == 0) return;
        _stall.Name = "unused acquire";
        if (QueueSubmit(default, Acquired, default, counted: false) != VkResult.Success) Fault("the unused acquire could not be waited out");
    }
}
