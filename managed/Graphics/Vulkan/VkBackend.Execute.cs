using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>The queue family index that means "no ownership transfer" (vulkan_core.h).</summary>
    private const uint QueueFamilyIgnored = ~0u;
    /// <summary>vkCmdUpdateBuffer's ceiling on one write.</summary>
    private const int MaxInlineUpdate = 65536;
    /// <summary>A slot's first staging buffer: past every block of constants, so only a scene-sized table grows it.</summary>
    private const ulong MinStage = 1 << 20;
    /// <summary>Each staged copy starts on this boundary: past every device's optimalBufferCopyOffsetAlignment floor.</summary>
    private const ulong StageAlign = 16;

    /// <summary>The render pass recorded but not begun: Vulkan forbids barriers inside one, so it begins at its first
    /// draw, after the pass's bind set has moved every sampled image into its read layout.</summary>
    private readonly ColorAttachment[] _pend = new ColorAttachment[RenderPassDesc.MaxColors];
    private int _pendCount;
    private bool _pendHasDepth;
    private DepthAttachment _pendDepth;
    /// <summary>A multi-draw's commands, built here and staged for the indirect draw that gives each its draw index.</summary>
    private VkDrawIndexedIndirectCommand[] _multi = new VkDrawIndexedIndirectCommand[256];
    private bool _inPass, _rendering, _scissorSet;
    /// <summary>The height of the screen image the open pass draws, whose rows the viewport and scissor flip; 0 for
    /// any other target. The raster state is kept so a change of target re-issues its winding.</summary>
    private int _flipH;
    private RasterState? _raster;
    /// <summary>The bind set being recorded serves draws: its uses apply now, not at each dispatch.</summary>
    private bool _setDraws;
    private VkPipelineBindPoint _bindPoint = VkPipelineBindPoint.Graphics;
    private VkCommandBuffer _cmd;
    private Slot? _slot;

    [InlineArray((int)UniformSlots)]
    private struct DynOffsets
    {
        private uint _first;
    }

    private struct BoundSetState
    {
        public VkDescriptorSet Set;
        public VkPipelineLayout Layout;
        public int DynCount;
        public DynOffsets Dyn;
    }

    private BoundSetState _boundGfxSet, _boundCmpSet;
    private VkPipeline _boundGfxPipe, _boundCmpPipe;
    private uint _curCmpWriteMask = uint.MaxValue;
    private DepthState _depthState;
    private bool _depthValid;
    private RasterState _rasterState;
    private bool _rasterValid, _rasterFrontCw;
    private BlendSet _blendState;
    private int _blendN;
    private bool _blendValid;
    private Rect _viewportState;
    private int _viewportFlipH;
    private float _viewportDepthMin, _viewportDepthMax;
    private bool _viewportValid;
    private VkBuffer _boundVbuf, _boundIbuf;
    private ulong _boundVoff, _boundIoff;
    private IndexType _boundItype;
    private readonly Dictionary<ulong, (nint Ptr, bool Coherent)> _stageMaps = new();
    private ulong _lastStageAlloc;
    private nint _lastStagePtr;
    private bool _lastStageCoherent;
    private uint _coherentMask;
    private bool _coherentReady;

    /// <summary>True when a dedicated async compute queue lane is active on this device.</summary>
    internal bool HasAsync => _async != null;

    private void InvalidateBoundSets()
    {
        _boundGfxSet = default;
        _boundCmpSet = default;
        _boundGfxPipe = default;
        _boundCmpPipe = default;
        _curCmpWriteMask = uint.MaxValue;
        _depthValid = false;
        _rasterValid = false;
        _blendValid = false;
        _viewportValid = false;
        _boundVbuf = default;
        _boundIbuf = default;
    }
    /// <summary>Maximum non-monotonic ranges tracked per contiguous <see cref="Op.UpdateBuffer"/> run before falling back to an ordered barrier.</summary>
    private const int MaxUpRunRanges = 256;
    private bool _inUpRun;
    private long _upRunSeq, _upRunEpoch;
    private readonly List<(uint BufId, long Start, long End)> _upRunRanges = new(64);

    /// <summary>Record <paramref name="list"/> into one command buffer and run it: an <see cref="CommandList.Async"/>
    /// one on the async queue, after every graphics submit before it.</summary>
    public bool Submit(CommandList list) => Submit(list, -1, false);

    /// <summary>Record <paramref name="list"/> onto the command buffer already held for the present when one is open,
    /// or hold it on its own otherwise, so the world frame, GUI and swapchain present travel in one <c>vkQueueSubmit2</c>.</summary>
    internal bool HoldOrAppendForPresent(CommandList list)
    {
        if (!OnThread("HoldOrAppendForPresent")) return false;
        if (_inWhenDone) return Fault($"list {list.Name} was held from WhenDone work, which must not submit");
        if (_held.Slot is not Slot s) return HoldForPresent(list);
        if (list.Async) return Fault($"list {list.Name} is for the async queue; only a graphics list rides the present");
        _cmd = s.Cmd;
        _slot = s;
        _inPass = _rendering = _inUpRun = false;
        _flipH = 0;
        _raster = null;
        bool openedLabel = _labels;
        if (openedLabel) OpenLabel(list.NameUtf8);
        RecordPassCrumb(list.NameUtf8, listHead: true);
        BindBindless();
        InvalidateBoundSets();
        FlushUploads();
        if (!Body(list))
        {
            _held.Slot = null;
            Finish(s, list.Name, lane: false, ok: false, swap: -1, beside: false, committed: false);
            if (_frame.RidesHeld) CloseFrameHold(-1);
            foreach (WhenDoneCall c in _held.WhenDone) _whenDone.Add((-1, c));
            _held.WhenDone.Clear();
            CarryWhenDone(list, false, false);
            RunWhenDone();
            return false;
        }
        if (openedLabel && _labelDepth > 1) CloseLabel();
        CommitUploads();
        list.TakeWhenDone(_held.WhenDone);
        _held.Name = list.Name;
        return true;
    }

    /// <summary><see cref="Submit(CommandList)"/>, and with <paramref name="swap"/> at or past 0 the present's work on
    /// that acquired swapchain image after the list: the submit signals the image's ready semaphore, which the present
    /// waits on. Any submit that first moves an acquired image waits on its acquire.</summary>
    private bool Submit(CommandList list, int swap, bool beside = false)
    {
        if (!OnThread("Submit")) return false;
        if (_inWhenDone) return Fault($"list {list.Name} was submitted from WhenDone work, which must not submit");
        bool track = !list.Async || _async == null;
        if (track) _lastHold = default;
        long tPrev = track ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        SubmitHeld();
        NoteMidFrameSubmit(list);
        if (track) _lastHold.SubmitHeld = System.Diagnostics.Stopwatch.GetTimestamp() - tPrev;
        bool ran = RecordAndQueue(list, swap, beside);
        CarryWhenDone(list, ran, list.Async && _async != null);
        RunWhenDone();
        return ran;
    }

    /// <summary><see cref="Submit(CommandList, int, bool)"/>'s recording and queue submit, on the device's thread.</summary>
    private bool RecordAndQueue(CommandList list, int swap, bool beside)
    {
        bool lane = list.Async && _async != null;
        if (Begin(list, beside) is not Slot s) return false;
        long tBody = !lane ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        bool ok = Body(list);
        long tFin = !lane ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        if (!lane) _lastHold.Body = tFin - tBody;
        bool done = Finish(s, list.Name, lane, ok, swap, beside, committed: false);
        if (!lane) _lastHold.Finish = System.Diagnostics.Stopwatch.GetTimestamp() - tFin;
        return done;
    }

    /// <summary>A recording slot's command buffer begun for <paramref name="list"/>, with the bindless upkeep and the
    /// uploads at its head on the graphics queue. Null when no slot came, the bind sets would not retire, or a buffer
    /// is still held for the present (its slot would be the one reset).</summary>
    private Slot? Begin(CommandList list, bool beside)
    {
        if (_held.Slot != null) { Fault($"list {list.Name} began recording with a command buffer held for the present"); return null; }
        bool lane = list.Async && _async != null;
        long tBeg0 = !lane ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        if (lane && !UploadsAhead()) return null;
        long tSlot0 = !lane ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        if ((lane ? TakeSlot(TimelineLane.Async, _async!.Slots, _async.SlotLane, _async.Pool, _async.Timeline) : TakeSlot()) is not Slot s) return null;
        long tSlot1 = !lane ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        if (!lane) ShrinkGroups();
        if (SetsStale && !RetireSets()) return null;
        s.StageUsed = 0;
        _recording++;
        _undo.Clear();
        _vkd.vkResetCommandBuffer(s.Cmd, 0);
        var bi = new VkCommandBufferBeginInfo { flags = VkCommandBufferUsageFlags.OneTimeSubmit };
        _vkd.vkBeginCommandBuffer(s.Cmd, &bi);
        _cmd = s.Cmd;
        cxrs_vk_timeline_begin_recording(_tl, (byte)(lane ? 1 : 0), (byte)(beside ? 1 : 0));
        _crossed = null;
        Drop();
        _cBufN = _cImgN = 0;
        if (lane ? _resyncAsync : _resync) { FullBarrier(); if (lane) _resyncAsync = false; else _resync = false; }
        if (_labels) OpenLabel(list.NameUtf8);
        _slot = s;
        _inPass = _rendering = _inUpRun = false;
        _flipH = 0;
        _raster = null;
        RecordPassCrumb(list.NameUtf8, listHead: true);
        _passLabelDepth = 0;
        _passLabelActive = false;
        // the timing latch is THIS list's: an async lane left on the last graphics begin's would read a clock
        // per op in an untimed frame, and bank them against it
        if (lane) { _timing = TimeFrame; _passTiming = false; }
        // the bindless upkeep, the uploads and the frame's timestamps stay on the graphics queue
        long tOpt = 0, tFlush = 0;
        if (!lane)
        {
            TimeBegin(s);
            RecycleBindless();
            long tOpt0 = System.Diagnostics.Stopwatch.GetTimestamp();
            SwapOptimised();
            tOpt = System.Diagnostics.Stopwatch.GetTimestamp() - tOpt0;
        }
        BindBindless();
        InvalidateBoundSets();
        if (!lane)
        {
            long tFl0 = System.Diagnostics.Stopwatch.GetTimestamp();
            FlushUploads();
            long tFl1 = System.Diagnostics.Stopwatch.GetTimestamp();
            tFlush = tFl1 - tFl0;
            long slotTicks = tSlot1 - tSlot0;
            _lastHold.Slot = slotTicks;
            _lastHold.SwapOpt = tOpt;
            _lastHold.Flush = tFlush;
            long totalBeg = tFl1 - tBeg0;
            _lastHold.BeginOther = Math.Max(0, totalBeg - slotTicks - tOpt - tFlush);
        }
        return s;
    }

    /// <summary><paramref name="list"/>'s commands into the begun command buffer, its render pass ended.</summary>
    private bool Body(CommandList list)
    {
        long t0 = System.Diagnostics.Stopwatch.GetTimestamp();
        bool ok = Record(list.TakePending());
        _translateTicks += System.Diagnostics.Stopwatch.GetTimestamp() - t0;
        _translateN++;
        if (ok && _crossed != null) ok = Fault($"list {list.Name}: {_crossed}");
        if (_rendering) _vkd.vkCmdEndRendering(_cmd);
        _inPass = _rendering = false;
        return ok;
    }

    /// <summary>The begun command buffer ended and queued -- after the present's work when <paramref name="swap"/> is
    /// at or past 0 -- or, when <paramref name="ok"/> is false, ended and dropped with every image back in the layout
    /// it entered with. <paramref name="committed"/>: its uploads were committed when it was held.</summary>
    private bool Finish(Slot s, string name, bool lane, bool ok, int swap, bool beside, bool committed)
    {
        if (ok && swap >= 0) ok = RecordPresent(swap);
        Flush();
        if (!lane)
        {
            ClosePendingPassTimestamps();
            TimeEnd(s, ok);
        }
        if (ok && _labelDepth > 1 && !_labelLeakLogged)
        {
            _labelLeakLogged = true;
            _log.Always($"VkBackend: list {name} left {_labelDepth - 1} debug label(s) "
                      + "open -- closed at its submit; a capture nests the passes after it wrongly (logged once)");
        }
        while (_labelDepth > 0) CloseLabel();
        _vkd.vkEndCommandBuffer(_cmd);
        if (!ok)
        {
            // nothing ran, so no recorded barrier did: every image is back in the layout it entered with, and the
            // uploads this recording flushed wait for the next one
            for (int i = _undo.Count - 1; i >= 0; i--)
            {
                VkImg uimg = _undo[i].Img;
                uimg.Layout = _undo[i].Layout;
                if (uimg.Group is AliasGroup g) cxrs_vk_alias_on_undo(g.State, uimg.AliasMemberId);
            }
            _undo.Clear();
            if (!lane) cxrs_vk_timeline_set_acquire_touched(_tl, 0);
            if (lane) _resyncAsync = true;
            else _resync = true;
            cxrs_vk_timeline_end_recording_flags(_tl);
            if (!lane && !committed) _upload.Touched.Clear();
            return false;
        }
        if (!lane && !committed) CommitUploads();

        bool waits = !lane && cxrs_vk_timeline_acquire_touched(_tl) != 0;
        _stall.Name = name;
        VkResult sent = lane ? AsyncSubmit(_cmd)
                      : QueueSubmit(_cmd, waits ? Acquired : default, swap >= 0 ? _swap.Ready[swap] : default, besideAsked: beside);
        if (lane && sent == VkResult.Success) _asyncRec = _recording;
        if (waits && sent == VkResult.Success) Waited();
        cxrs_vk_timeline_end_recording_flags(_tl);
        if (sent != VkResult.Success) return Fault("vkQueueSubmit2 refused the frame -- the device is unusable");
        cxrs_vk_slot_lane_mark_done(lane ? _async!.SlotLane : _gfxSlots, (uint)s.Index,
                                    lane ? cxrs_vk_timeline_async_submits(_tl) : _submits);
        DrainDead();
        return true;
    }


    private bool Record(CommandReader r)
    {
        bool timeOps = _timing && TimeOps;
        if (timeOps) _opsTimed = true;
        long t = timeOps ? System.Diagnostics.Stopwatch.GetTimestamp() : 0;
        _inUpRun = false;
        while (r.Next(out Op op))
        {
            if (op != Op.UpdateBuffer && op != Op.ZeroBuffer) _inUpRun = false;
            bool ok = op switch
            {
                Op.BeginRenderPass => Begin(r.Read<RenderPassCmd>(), ref r),
                Op.EndRenderPass => End(),
                Op.SetPipeline => Bind(r.Read<PipelineId>()),
                Op.SetViewport => Viewport(r.Read<Rect>()),
                Op.SetDepthRange => DepthRange(r.Read<DepthRangeCmd>()),
                Op.SetScissor => Scissor(r.Read<Rect>()),
                Op.SetDepthBias => DepthBias(r.Read<DepthBiasCmd>()),
                Op.BindSet => BindSet(r.Read<BindSetCmd>(), ref r),
                Op.BindIndexBuffer => IndexBuffer(r.Read<IndexBufferCmd>()),
                Op.Draw => Draw(r.Read<DrawCmd>()),
                Op.DrawIndexed => DrawIndexed(r.Read<DrawIndexedCmd>()),
                Op.Dispatch => Dispatch(r.Read<DispatchCmd>()),
                Op.UpdateBuffer => Update(r.Read<UpdateBufferCmd>(), ref r),
                Op.ZeroBuffer => Zero(r.Read<ZeroBufferCmd>()),
                Op.PushConstants => Push(r.Read<PushConstantsCmd>(), ref r),
                Op.BindVertexBuffer => VertexBuffer(r.Read<VertexBufferCmd>()),
                Op.DrawIndexedMulti => DrawMulti(r.Read<MultiDrawCmd>(), ref r),
                Op.DrawIndexedIndirect => Indirect(r.Read<IndirectCmd>()),
                Op.DrawIndirect => IndirectArrays(r.Read<IndirectCmd>()),
                Op.SetDepthState => Depth(r.Read<DepthState>()),
                Op.SetRasterState => Raster(r.Read<RasterState>()),
                Op.ReadImages => Readable(r.Read<ReadImagesCmd>(), ref r),
                Op.CopyImage => CopyImg(r.Read<CopyImageCmd>()),
                Op.BlitImage => BlitImg(r.Read<BlitImageCmd>()),
                Op.CopyImageToBuffer => CopyToBuf(r.Read<CopyToBufferCmd>()),
                Op.ClearImage => ClearImg(r.Read<ImageId>()),
                Op.ClearDepthLayers => ClearDepthLayersImg(r.Read<ClearDepthCmd>()),
                Op.GenerateMips => MipsImg(r.Read<ImageId>()),
                Op.BeginLabel => RecordLabel(r.Read<LabelCmd>(), ref r),
                Op.EndLabel => RecordUnlabel(),
                Op.Upscale => RunUpscale(r.Read<UpscaleCmd>()),
                Op.DepthOfField => RunDepthOfField(r.Read<DofCmd>()),
                Op.CopyBuffer => CopyBuf(r.Read<CopyBufferCmd>()),
                Op.DrawMeshTasks => DrawMesh(r.Read<DispatchCmd>()),
                _ => Fault($"{op} is not on the Vulkan backend yet"),
            };
            if (!ok) return false;
            if (!timeOps) continue;
            long now = System.Diagnostics.Stopwatch.GetTimestamp();
            _opTicks[(int)op] += now - t;
            _opN[(int)op]++;
            t = now;
        }
        return true;
    }

    private bool RecordLabel(LabelCmd h, ref CommandReader r)
    {
        ReadOnlySpan<byte> nameZ = r.Span<byte>(h.Bytes);
        if (_labels) OpenLabel(nameZ);
        RecordPassCrumb(nameZ, listHead: false);
        BeginPassTimestamp(nameZ);
        return true;
    }

    private bool RecordUnlabel()
    {
        if (_labelDepth > 1) CloseLabel();
        EndPassTimestamp();
        return true;
    }

    private bool RunUpscale(UpscaleCmd c)
    {
        bool ok = Upscale(c);
        InvalidateBoundSets();
        return ok;
    }

    private bool RunDepthOfField(DofCmd c)
    {
        bool ok = DepthOfField(c);
        InvalidateBoundSets();
        return ok;
    }

    private bool Begin(RenderPassCmd h, ref CommandReader r)
    {
        ReadOnlySpan<ColorAttachment> colors = r.Span<ColorAttachment>(h.Colors);
        if (_inPass) return Fault("a render pass began inside another");
        if (_onAsync) return Fault("a render pass on the async compute queue, which cannot draw");
        if (PassShapeBad(colors.Length, h.HasDepth)) return Fault($"render pass with {colors.Length} colour attachments");
        colors.CopyTo(_pend);
        _pendCount = colors.Length;
        _pendHasDepth = h.HasDepth;
        _pendDepth = h.Depth;
        _inPass = true;
        _scissorSet = false;
        // every pass starts at the whole window-depth range, so a pass that collapses it (the sky dome) or stacks
        // views in it (the GUI) does not leave the next one drawing where it left off
        _depthMin = 0f; _depthMax = 1f;
        int flip = FlipOf(colors);
        if (flip != _flipH)
        {
            _flipH = flip;
            Viewport(_viewport);
            if (_raster is RasterState rs) Raster(rs);
        }
        return true;
    }

    /// <summary>A pass with no draw still begins rendering, so its clears and layout moves happen.</summary>
    private bool End()
    {
        if (!_inPass) return Fault("a render pass ended that never began");
        if (!EnsureRendering()) return false;
        _vkd.vkCmdEndRendering(_cmd);
        _inPass = _rendering = false;
        return true;
    }

    /// <summary>Begin the pending pass now: its attachments into their write layout, then rendering. The scissor is
    /// dynamic and Vulkan has no "off", so a pass that set none gets the whole target.</summary>
    private bool EnsureRendering()
    {
        if (_rendering) return true;
        if (!_inPass) return Fault("a draw outside a render pass");
        VkRenderingAttachmentInfo* att = stackalloc VkRenderingAttachmentInfo[Math.Max(_pendCount, 1)];
        int w = 0, h = 0, layers = 1;
        for (int i = 0; i < _pendCount; i++)
        {
            ColorAttachment c = _pend[i];
            // a null image routes the slot nowhere, so the slots after it keep their indices
            if (c.Image.IsNull) { att[i] = new VkRenderingAttachmentInfo { imageView = default, imageLayout = VkImageLayout.Undefined }; continue; }
            if (!_images.TryGet(c.Image.Value, out VkImg img)) return Fault($"render pass colour {i}: {StaleImage(c.Image)}");
            if (AttachMissing(img.Desc.Use, false) is { } colourWhy) return Fault($"render pass colour {i}: {img.Desc.Label} {colourWhy}");
            if (c.Mip != 0) return Fault($"render pass colour {i}: mip {c.Mip} -- only mip 0 on the Vulkan backend yet");
            VkImageView cv = AttachView(img, c.Layer);
            if (cv.IsNull) return Fault($"render pass colour {i}: layer {c.Layer} is past {img.Desc.Label}");
            if (c.Layer < 0) layers = Math.Max(layers, Layers(img.Desc));
            Transition(img, VkImageLayout.ColorAttachmentOptimal);
            img.Written = true;
            var clear = new VkClearValue();
            clear.color.float32[0] = c.Clear.X; clear.color.float32[1] = c.Clear.Y;
            clear.color.float32[2] = c.Clear.Z; clear.color.float32[3] = c.Clear.W;
            att[i] = new VkRenderingAttachmentInfo
            {
                imageView = cv, imageLayout = VkImageLayout.ColorAttachmentOptimal,
                loadOp = c.Load switch { LoadOp.Load => VkAttachmentLoadOp.Load, LoadOp.Clear => VkAttachmentLoadOp.Clear, _ => VkAttachmentLoadOp.DontCare },
                storeOp = c.Store == StoreOp.Store ? VkAttachmentStoreOp.Store : VkAttachmentStoreOp.DontCare,
                clearValue = clear,
            };
            if (w == 0) { w = img.Desc.W; h = img.Desc.H; }
        }
        var depth = new VkRenderingAttachmentInfo();
        bool stencil = false;
        if (_pendHasDepth)
        {
            DepthAttachment d = _pendDepth;
            if (!_images.TryGet(d.Image.Value, out VkImg img)) return Fault($"render pass depth: {StaleImage(d.Image)}");
            if (AttachMissing(img.Desc.Use, true) is { } depthWhy) return Fault($"render pass depth: {img.Desc.Label} {depthWhy}");
            if (d.Mip != 0) return Fault($"render pass depth: mip {d.Mip} -- only mip 0 on the Vulkan backend yet");
            if (!img.Desc.Fmt.IsDepth()) return Fault($"render pass depth: {img.Desc.Label} is {img.Desc.Fmt}, not a depth format");
            VkImageView dv = AttachView(img, d.Layer);
            if (dv.IsNull) return Fault($"render pass depth: layer {d.Layer} is past {img.Desc.Label}");
            if (d.Layer < 0) layers = Math.Max(layers, Layers(img.Desc));
            Transition(img, VkImageLayout.DepthStencilAttachmentOptimal);
            img.Written = true;
            var clear = new VkClearValue();
            clear.depthStencil = new VkClearDepthStencilValue(d.Depth, 0);
            depth = new VkRenderingAttachmentInfo
            {
                imageView = dv, imageLayout = VkImageLayout.DepthStencilAttachmentOptimal,
                loadOp = d.Load switch { LoadOp.Load => VkAttachmentLoadOp.Load, LoadOp.Clear => VkAttachmentLoadOp.Clear, _ => VkAttachmentLoadOp.DontCare },
                storeOp = d.Store == StoreOp.Store ? VkAttachmentStoreOp.Store : VkAttachmentStoreOp.DontCare,
                clearValue = clear,
            };
            stencil = img.Desc.Fmt.HasStencil();
            if (w == 0) { w = img.Desc.W; h = img.Desc.H; }
        }
        var area = new VkRect2D { extent = new VkExtent2D { width = (uint)w, height = (uint)h } };
        var ri = new VkRenderingInfo
        {
            renderArea = area, layerCount = (uint)layers, colorAttachmentCount = (uint)_pendCount, pColorAttachments = att,
            pDepthAttachment = _pendHasDepth ? &depth : null, pStencilAttachment = stencil ? &depth : null,
        };
        // a bind after the first draw can place no barrier, so every buffer access before the pass is ordered now
        Order();
        Flush();
        _vkd.vkCmdBeginRendering(_cmd, &ri);
        if (!_scissorSet) _vkd.vkCmdSetScissor(_cmd, 0, 1, &area);
        _rendering = true;
        return true;
    }

    private bool Bind(PipelineId id)
    {
        if (!_pipelines.TryGet(id.Value, out VkPipe p)) return Fault("SetPipeline: stale pipeline");
        if (_onAsync && !p.Compute) return Fault("a graphics pipeline on the async compute queue, which cannot draw");
        if (!p.Compute && _inPass && p.Colors > 0 && _pendCount > 0 && !_pend[0].Image.IsNull && _images.TryGet(_pend[0].Image.Value, out VkImg at)
            && at.Desc.Fmt != p.Color0)
            return Fault($"SetPipeline: a pipeline made for {p.Color0} in a pass drawing {at.Desc.Label}, which is {at.Desc.Fmt}");
        _bindPoint = p.Compute ? VkPipelineBindPoint.Compute : VkPipelineBindPoint.Graphics;
        if (p.Compute) _curCmpWriteMask = p.WritableStorageMask;
        ref VkPipeline boundPipe = ref (p.Compute ? ref _boundCmpPipe : ref _boundGfxPipe);
        if (boundPipe.Handle != p.Obj.Handle)
        {
            _vkd.vkCmdBindPipeline(_cmd, _bindPoint, p.Obj.Handle);
            boundPipe = p.Obj.Handle;
        }
        if (!p.Compute)
        {
            Depth(p.Depth);
            Raster(p.Raster);
            if (p.BlendDyn) RestateBlend(p.Blend, p.Colors);
            else if (p.Colors > 0) _blendValid = false;
        }
        return true;
    }

    /// <summary>The first <paramref name="n"/> attachments' blend, as a pipeline whose blend is dynamic leaves it.</summary>
    private void RestateBlend(in BlendSet b, int n)
    {
        if (n == 0) return;
        bool sameCount = _blendValid && _blendN == n;
        bool diffEn = !sameCount, diffEq = !sameCount, diffMask = !sameCount;
        if (sameCount)
        {
            for (int i = 0; i < n; i++)
            {
                AttachmentBlend a = b[i], prev = _blendState[i];
                if (a.Enable != prev.Enable) diffEn = true;
                if (a.SrcRgb != prev.SrcRgb || a.DstRgb != prev.DstRgb || a.SrcA != prev.SrcA || a.DstA != prev.DstA || a.Op != prev.Op) diffEq = true;
                if (a.Masked != prev.Masked) diffMask = true;
            }
            if (!(diffEn || diffEq || diffMask)) return;
        }
        VkBool32* on = stackalloc VkBool32[RenderPassDesc.MaxColors];
        VkColorBlendEquationEXT* eq = stackalloc VkColorBlendEquationEXT[RenderPassDesc.MaxColors];
        VkColorComponentFlags* mask = stackalloc VkColorComponentFlags[RenderPassDesc.MaxColors];
        for (int i = 0; i < n; i++)
        {
            AttachmentBlend a = b[i];
            if (diffEn) on[i] = a.Enable;
            if (diffEq)
                eq[i] = new VkColorBlendEquationEXT
                {
                    srcColorBlendFactor = Factor(a.SrcRgb), dstColorBlendFactor = Factor(a.DstRgb), colorBlendOp = Equation(a.Op),
                    srcAlphaBlendFactor = Factor(a.SrcA), dstAlphaBlendFactor = Factor(a.DstA), alphaBlendOp = Equation(a.Op),
                };
            if (diffMask) mask[i] = Mask(a);
        }
        if (diffEn) _vkd.vkCmdSetColorBlendEnableEXT(_cmd, 0, (uint)n, on);
        if (diffEq) _vkd.vkCmdSetColorBlendEquationEXT(_cmd, 0, (uint)n, eq);
        if (diffMask) _vkd.vkCmdSetColorWriteMaskEXT(_cmd, 0, (uint)n, mask);
        _blendState = b;
        _blendN = n;
        _blendValid = true;
    }

    private bool Depth(DepthState d)
    {
        if (!_depthValid || _depthState.Test != d.Test) _vkd.vkCmdSetDepthTestEnable(_cmd, d.Test);
        if (!_depthValid || _depthState.Write != d.Write) _vkd.vkCmdSetDepthWriteEnable(_cmd, d.Write);
        if (!_depthValid || _depthState.Compare != d.Compare) _vkd.vkCmdSetDepthCompareOp(_cmd, Compare(d.Compare));
        _depthState = d;
        _depthValid = true;
        return true;
    }

    private bool Raster(RasterState r)
    {
        _raster = r;
        bool frontCw = r.FrontCw ^ (_flipH != 0);
        if (!_rasterValid || _rasterState.Cull != r.Cull) _vkd.vkCmdSetCullMode(_cmd, Cull(r.Cull));
        if (!_rasterValid || _rasterFrontCw != frontCw) _vkd.vkCmdSetFrontFace(_cmd, Winding(frontCw));
        if (!_rasterValid || _rasterState.DepthBias != r.DepthBias) _vkd.vkCmdSetDepthBiasEnable(_cmd, r.DepthBias);
        _rasterState = r;
        _rasterFrontCw = frontCw;
        _rasterValid = true;
        return true;
    }

    private bool Push(PushConstantsCmd c, ref CommandReader r)
    {
        ReadOnlySpan<byte> bytes = r.Span<byte>(c.Bytes);
        fixed (byte* p = bytes) _vkd.vkCmdPushConstants(_cmd, _pipeLayout, VkShaderStageFlags.All, (uint)c.Offset, (uint)c.Bytes, p);
        return true;
    }

    private bool VertexBuffer(VertexBufferCmd c)
    {
        if (!_buffers.TryGet(c.Buffer.Value, out VkBuf? b)) return Fault("BindVertexBuffer: stale buffer");
        Use(b, VkPipelineStageFlags2.VertexAttributeInput, VkAccessFlags2.VertexAttributeRead);
        VkBuffer vb = b.Buffer;
        ulong off = (ulong)c.Offset;
        if (_boundVbuf.Handle != vb.Handle || _boundVoff != off)
        {
            _vkd.vkCmdBindVertexBuffers(_cmd, 0, 1, &vb, &off);
            _boundVbuf = vb;
            _boundVoff = off;
        }
        return true;
    }

    /// <summary>A CPU multi-draw as one indirect draw out of this submit's staging, so each draw's index is its place
    /// in the spans -- the draw index GL's multi-draw hands the stage.</summary>
    private bool DrawMulti(MultiDrawCmd c, ref CommandReader r)
    {
        ReadOnlySpan<int> counts = r.Span<int>(c.Draws), firsts = r.Span<int>(c.Draws), bases = r.Span<int>(c.Draws);
        if (!EnsureRendering()) return false;
        if ((uint)c.Draws > _maxDrawIndirect) return Fault($"a multi-draw of {c.Draws}, past the device's {_maxDrawIndirect}");
        if (_multi.Length < c.Draws) _multi = new VkDrawIndexedIndirectCommand[Math.Max(c.Draws, _multi.Length * 2)];
        for (int i = 0; i < c.Draws; i++)
            _multi[i] = new VkDrawIndexedIndirectCommand
            {
                indexCount = (uint)counts[i], instanceCount = 1, firstIndex = (uint)firsts[i], vertexOffset = bases[i], firstInstance = 0,
            };
        if (!Staged(System.Runtime.InteropServices.MemoryMarshal.AsBytes(_multi.AsSpan(0, c.Draws)), out ulong at)) return false;
        _vkd.vkCmdDrawIndexedIndirect(_cmd, _slot!.Stage, at, (uint)c.Draws, IndirectStride);
        _drawN += c.Draws;
        return true;
    }

    /// <summary>Bytes between two indirect commands: five words, GL's and Vulkan's layout alike.</summary>
    private const uint IndirectStride = 20;

    private bool Indirect(IndirectCmd c)
    {
        if (!_buffers.TryGet(c.Commands.Value, out VkBuf? cmds)) return Fault("DrawIndexedIndirect: stale command buffer");
        if (!IndirectFits("DrawIndexedIndirect", cmds, c, IndirectStride)) return false;
        VkBuf? count = null;
        if (c.MaxDraws > 0 && !c.Count.IsNull)
        {
            if (!_buffers.TryGet(c.Count.Value, out count)) return Fault("DrawIndexedIndirect: stale count buffer");
            if (!Bounds.InWords(c.CountOffset, sizeof(uint), count.Desc.Bytes))
                return Fault($"DrawIndexedIndirect: a count at byte {c.CountOffset} is outside {count.Desc.Label}'s {count.Desc.Bytes}, or not on a word");
        }
        if (!EnsureRendering()) return false;
        Use(cmds, VkPipelineStageFlags2.DrawIndirect, VkAccessFlags2.IndirectCommandRead);
        _drawN++;
        if (c.MaxDraws <= 0) return true;
        if (count == null)
        {
            _vkd.vkCmdDrawIndexedIndirect(_cmd, cmds.Buffer, (ulong)c.Offset, (uint)c.MaxDraws, IndirectStride);
            return true;
        }
        Use(count, VkPipelineStageFlags2.DrawIndirect, VkAccessFlags2.IndirectCommandRead);
        _vkd.vkCmdDrawIndexedIndirectCount(_cmd, cmds.Buffer, (ulong)c.Offset, count.Buffer, (ulong)c.CountOffset, (uint)c.MaxDraws, IndirectStride);
        return true;
    }

    private bool IndirectArrays(IndirectCmd c)
    {
        if (!_buffers.TryGet(c.Commands.Value, out VkBuf? cmds)) return Fault("DrawIndirect: stale command buffer");
        if (!IndirectFits("DrawIndirect", cmds, c, ArraysStride)) return false;
        if (!EnsureRendering()) return false;
        Use(cmds, VkPipelineStageFlags2.DrawIndirect, VkAccessFlags2.IndirectCommandRead);
        _drawN++;
        if (c.MaxDraws > 0) _vkd.vkCmdDrawIndirect(_cmd, cmds.Buffer, (ulong)c.Offset, (uint)c.MaxDraws, ArraysStride);
        return true;
    }

    /// <summary>A <c>VkDrawIndirectCommand</c>'s size: four words.</summary>
    private const uint ArraysStride = 16;

    /// <summary>Every command <paramref name="c"/> may read lies inside <paramref name="cmds"/>, or the draw is refused:
    /// the GPU reads indirect arguments with no bounds check, and a read past the end hangs or resets the device.</summary>
    private bool IndirectFits(string op, VkBuf cmds, IndirectCmd c, uint stride)
    {
        if (c.MaxDraws <= 0 || Bounds.InWords(c.Offset, (long)c.MaxDraws * stride, cmds.Desc.Bytes)) return true;
        return Fault($"{op}: {c.MaxDraws} commands at byte {c.Offset} are outside {cmds.Desc.Label}'s {cmds.Desc.Bytes}, or not on a word");
    }

    private bool Viewport(Rect v)
    {
        _viewport = v;
        if (_viewportValid && _viewportState == v && _viewportFlipH == _flipH
            && _viewportDepthMin == _depthMin && _viewportDepthMax == _depthMax)
            return true;
        // same numbers as GL's: both put framebuffer row 0 at y 0 and NDC -1 on it, so an imported image
        // reads back the same way up in either API; a screen image puts row 0 at the top, so NDC -1 goes to its bottom
        var vp = _flipH == 0 ? new VkViewport { x = v.X, y = v.Y, width = v.W, height = v.H, minDepth = _depthMin, maxDepth = _depthMax }
                             : new VkViewport { x = v.X, y = _flipH - v.Y, width = v.W, height = -v.H, minDepth = _depthMin, maxDepth = _depthMax };
        _vkd.vkCmdSetViewport(_cmd, 0, 1, &vp);
        _viewportState = v;
        _viewportFlipH = _flipH;
        _viewportDepthMin = _depthMin;
        _viewportDepthMax = _depthMax;
        _viewportValid = true;
        return true;
    }

    private bool Scissor(Rect s)
    {
        (int y, int h) = _flipH == 0 ? (s.Y, s.H) : FlipRows(_flipH, s.Y, s.H);
        var r = new VkRect2D { offset = new VkOffset2D { x = s.X, y = y }, extent = new VkExtent2D { width = (uint)s.W, height = (uint)h } };
        _vkd.vkCmdSetScissor(_cmd, 0, 1, &r);
        _scissorSet = true;
        return true;
    }

    private bool DepthBias(DepthBiasCmd c) { _vkd.vkCmdSetDepthBias(_cmd, c.Units, 0, c.Factor); return true; }

    /// <summary>The descriptor set already written with these bindings, or a new one from the pool: the
    /// images it samples moved into their read layout first, which is why a bind set must come ahead of the pass's
    /// first draw. A dynamic uniform slot's offset is the bind's, not the set's.</summary>
    private bool BindSet(BindSetCmd h, ref CommandReader r)
    {
        ReadOnlySpan<BufferBinding> ubo = r.Span<BufferBinding>(h.Uniforms), ssbo = r.Span<BufferBinding>(h.Storage);
        ReadOnlySpan<ImageBinding> tex = r.Span<ImageBinding>(h.Sampled), img = r.Span<ImageBinding>(h.StorageImages);
        int n = ubo.Length + ssbo.Length + tex.Length + img.Length;
        if (ubo.Length > UniformSlots || ssbo.Length > StorageSlots || tex.Length > SampledSlots || img.Length > ImageSlots)
            return Fault($"bind set {h.Set}: more bindings than the set has slots");
        Span<BindingKey> key = stackalloc BindingKey[Math.Max(n, 1)];
        Span<uint> dyn = stackalloc uint[(int)_dynUbos];
        dyn.Clear();
        int maxBufs = Math.Max(ubo.Length + ssbo.Length, 1);
        Span<uint> uSlots = stackalloc uint[maxBufs];
        Span<ulong> uStages = stackalloc ulong[maxBufs];
        Span<ulong> uAccess = stackalloc ulong[maxBufs];
        int uN = 0;
        int k = 0;
        _setDraws = _inPass || _bindPoint == VkPipelineBindPoint.Graphics;
        if (!_setDraws) _cBufN = _cImgN = 0;
        foreach (BufferBinding u in ubo) if (!Buf(u, VulkanToolchain.UniformBase, VkDescriptorType.UniformBuffer, key, dyn, ref k, uSlots, uStages, uAccess, ref uN)) return false;
        foreach (BufferBinding u in ssbo) if (!Buf(u, VulkanToolchain.StorageBase, VkDescriptorType.StorageBuffer, key, dyn, ref k, uSlots, uStages, uAccess, ref uN)) return false;
        if (uN > 0) UseBuffers(uSlots[..uN], uStages[..uN], uAccess[..uN]);
        foreach (ImageBinding s in tex) if (!Img(s, VulkanToolchain.SampledBase, VkDescriptorType.CombinedImageSampler, key, ref k)) return false;
        foreach (ImageBinding s in img) if (!Img(s, VulkanToolchain.ImageBase, VkDescriptorType.StorageImage, key, ref k)) return false;

        ReadOnlySpan<BindingKey> written = key[..k];
        VkDescriptorSet set;
        ulong held;
        byte hit;
        fixed (BindingKey* kp = written) hit = cxrs_vk_set_pool_cache_try_get(_setsPool, kp, (nuint)k, &held);
        if (hit != 0) set = new VkDescriptorSet(held);
        else if (!AllocateAndWriteSet(written, ubo.Length + ssbo.Length, tex.Length + img.Length, out set)) return false;

        VkPipelineBindPoint bp = _inPass ? VkPipelineBindPoint.Graphics : _bindPoint;
        ref BoundSetState bound = ref (bp == VkPipelineBindPoint.Graphics ? ref _boundGfxSet : ref _boundCmpSet);
        int dynCount = (int)_dynUbos;
        bool same = (uint)dynCount <= UniformSlots
                    && !bound.Set.IsNull
                    && bound.Set.Handle == set.Handle
                    && bound.Layout.Handle == _pipeLayout.Handle
                    && bound.DynCount == dynCount;
        if (same)
        {
            for (int i = 0; i < dynCount; i++)
            {
                if (bound.Dyn[i] != dyn[i]) { same = false; break; }
            }
        }
        if (!same)
        {
            // ponytail: every bind set lands on set 0, the one GLSL without a set qualifier reads
            fixed (uint* d = dyn) _vkd.vkCmdBindDescriptorSets(_cmd, bp, _pipeLayout, 0, 1, &set, _dynUbos, d);
            if ((uint)dynCount <= UniformSlots)
            {
                bound.Set = set;
                bound.Layout = _pipeLayout;
                bound.DynCount = dynCount;
                for (int i = 0; i < dynCount; i++) bound.Dyn[i] = dyn[i];
            }
            else bound = default;
        }
        _setN++;
        return true;
    }

    private bool AllocateAndWriteSet(ReadOnlySpan<BindingKey> written, int bufCount, int imgCount, out VkDescriptorSet set)
    {
        set = default;
        if (cxrs_vk_set_pool_left(_setsPool) == 0 && !RetireSets()) return false;
        VkDescriptorSetLayout layout = _setLayout;
        var ai = new VkDescriptorSetAllocateInfo { descriptorPool = new VkDescriptorPool(cxrs_vk_set_pool_current(_setsPool)), descriptorSetCount = 1, pSetLayouts = &layout };
        VkDescriptorSet allocated;
        if (_vkd.vkAllocateDescriptorSets(&ai, &allocated) != VkResult.Success)
            return Fault($"the descriptor pool refused a set with {cxrs_vk_set_pool_left(_setsPool)} of {SetsPerPool} left");
        cxrs_vk_set_pool_consume(_setsPool);
        set = allocated;

        int k = written.Length;
        VkWriteDescriptorSet* w = stackalloc VkWriteDescriptorSet[Math.Max(k, 1)];
        Span<VkDescriptorBufferInfo> bi = stackalloc VkDescriptorBufferInfo[Math.Max(bufCount, 1)];
        Span<VkDescriptorImageInfo> ii = stackalloc VkDescriptorImageInfo[Math.Max(imgCount, 1)];
        int b = 0, t = 0;
        for (int i = 0; i < k; i++)
        {
            BindingKey entry = written[i];
            if (entry.Type is VkDescriptorType.UniformBuffer or VkDescriptorType.UniformBufferDynamic or VkDescriptorType.StorageBuffer)
            {
                bi[b] = new VkDescriptorBufferInfo { buffer = new VkBuffer(entry.Object), offset = entry.Offset, range = entry.Range };
                w[i] = new VkWriteDescriptorSet { dstSet = allocated, dstBinding = entry.Binding, descriptorCount = 1, descriptorType = entry.Type, pBufferInfo = (VkDescriptorBufferInfo*)Unsafe.AsPointer(ref bi[b++]) };
            }
            else
            {
                ii[t] = new VkDescriptorImageInfo { sampler = new VkSampler(entry.Sampler), imageView = new VkImageView(entry.Object), imageLayout = entry.Layout };
                w[i] = new VkWriteDescriptorSet { dstSet = allocated, dstBinding = entry.Binding, descriptorCount = 1, descriptorType = entry.Type, pImageInfo = (VkDescriptorImageInfo*)Unsafe.AsPointer(ref ii[t++]) };
            }
        }
        _vkd.vkUpdateDescriptorSets((uint)k, w, 0, null);
        fixed (BindingKey* kp = written) cxrs_vk_set_pool_cache_add(_setsPool, kp, (nuint)k, allocated.Handle);
        _setMadeN++;
        return true;
    }

    private bool Buf(BufferBinding u, uint at, VkDescriptorType type, Span<BindingKey> key, Span<uint> dyn, ref int k,
                     Span<uint> uSlots, Span<ulong> uStages, Span<ulong> uAccess, ref int uN)
    {
        if (!_buffers.TryGet(u.Buffer.Value, out VkBuf? buf)) return Fault($"bind set: {StaleBuffer(u.Buffer.Value)} on slot {u.Slot}");
        if (_setDraws)
        {
            VkAccessFlags2 access = type == VkDescriptorType.StorageBuffer
                ? (u.Slot < 32 && (_gfxEverWritesStorageMask & (1u << (int)u.Slot)) == 0
                    ? VkAccessFlags2.ShaderStorageRead
                    : StorageAccess)
                : VkAccessFlags2.UniformRead;
            uSlots[uN] = buf.Slot;
            uStages[uN] = (ulong)(DrawStages | _meshStages);
            uAccess[uN] = (ulong)access;
            uN++;
        }
        else
        {
            _cBufs[_cBufN] = buf;
            _cBindSlot[_cBufN] = u.Slot;
            _cIsStorage[_cBufN] = type == VkDescriptorType.StorageBuffer;
            _cBufN++;
        }
        ulong offset = (ulong)u.Offset, range = u.Bytes == 0 ? Vortice.Vulkan.Vulkan.VK_WHOLE_SIZE : (ulong)u.Bytes;
        if (type == VkDescriptorType.UniformBuffer && u.Slot < _dynUbos)
        {
            type = VkDescriptorType.UniformBufferDynamic;
            // a whole-buffer range leaves no room past a dynamic offset, so that one keeps its offset in the set
            if (u.Bytes != 0)
            {
                if (offset > uint.MaxValue) return Fault($"bind set: uniform slot {u.Slot}'s offset {offset} is past a dynamic offset's 32 bits");
                dyn[(int)u.Slot] = (uint)offset;
                offset = 0;
            }
        }
        key[k++] = new BindingKey(at + u.Slot, type, default, buf.Buffer.Handle, 0, offset, range);
        return true;
    }

    /// <summary>Hand the named images over for sampling, outside any render pass: a bind of one inside a pass
    /// after its first draw can place no barrier, and a target the frame just wrote is in its write layout.</summary>
    private bool Readable(ReadImagesCmd h, ref CommandReader r)
    {
        ReadOnlySpan<ImageId> ids = r.Span<ImageId>(h.Images);
        if (_inPass) return Fault("ReadImages inside a render pass -- the hand-over is a barrier, which a pass forbids");
        // the layout a bind of that kind wants, so the bind itself finds the image already in it
        bool storage = h.Access is Access.StorageRead or Access.StorageWrite;
        VkImageLayout to = storage ? VkImageLayout.General : VkImageLayout.ShaderReadOnlyOptimal;
        foreach (ImageId id in ids)
            if (!id.IsNull && _images.TryGet(id.Value, out VkImg img))
            {
                if (UsageMissing(img.Desc.Use, storage) is { } why) return Fault($"ReadImages: {img.Desc.Label} {why}");
                Transition(img, to, h.Access != Access.StorageRead);
            }
        return true;
    }

    private bool Img(ImageBinding s, uint at, VkDescriptorType type, Span<BindingKey> key, ref int k)
    {
        if (!_images.TryGet(s.Image.Value, out VkImg img)) return Fault($"bind set: {StaleImage(s.Image)} on slot {s.Slot}");
        bool storage = type == VkDescriptorType.StorageImage;
        if (UsageMissing(img.Desc.Use, storage) is { } why) return Fault($"bind set: slot {s.Slot}'s image {img.Desc.Label} {why}");
        VkImageLayout want = storage ? VkImageLayout.General : VkImageLayout.ShaderReadOnlyOptimal;
        if (!_rendering) Transition(img, want);
        else if (img.Layout != want)
            return Fault($"bind set: slot {s.Slot}'s image {img.Desc.Label} needs a barrier inside a begun render pass -- bind before the first draw");
        if (storage && _setDraws) img.Written = true;
        else if (storage) _cImgs[_cImgN++] = img;
        VkSampler sampler = _nearest;
        if (!storage && !s.Sampler.IsNull && !_samplers.TryGet(s.Sampler.Value, out sampler)) return Fault($"bind set: stale sampler on slot {s.Slot}");
        VkImageView view = ViewOf(img, storage ? s.Mip : -1);
        if (view.IsNull)
            return Fault($"bind set: slot {s.Slot}'s image {img.Desc.Label} has no view -- its alias group dropped it (logged above)");
        key[k++] = new BindingKey(at + s.Slot, type, want, view.Handle, storage ? 0 : sampler.Handle, 0, 0);
        return true;
    }

    /// <summary>Why an image may not be a render pass's colour or <paramref name="depth"/> attachment, or null: the usage
    /// it was created with has to say so, or the device begins rendering into an image it never allowed it for.</summary>
    internal static string? AttachMissing(ImageUse use, bool depth)
        => depth ? (use & ImageUse.DepthTarget) == 0 ? "was not created as a depth target" : null
                 : (use & ImageUse.ColorTarget) == 0 ? "was not created as a colour target" : null;

    /// <summary>What an image made for <paramref name="use"/> lacks to be bound as a storage image or, without
    /// <paramref name="storage"/>, sampled -- a grey image counts as sampled; null when it was made for that bind.</summary>
    internal static string? UsageMissing(ImageUse use, bool storage)
        => storage ? (use & ImageUse.Storage) == 0 ? "was not created for storage" : null
                   : (use & (ImageUse.Sampled | ImageUse.Grey)) == 0 ? "was not created for sampling" : null;

    /// <summary>Why an image may not be a transfer's source or, without <paramref name="src"/>, its destination, or
    /// null: an image asks the device only for the usage it declares, so an undeclared copy is said here.</summary>
    internal static string? CopyMissing(ImageUse use, bool src)
        => src ? (use & ImageUse.CopySrc) == 0 ? "was not created as a copy source" : null
               : (use & ImageUse.CopyDst) == 0 ? "was not created as a copy destination" : null;

    /// <summary>Why a buffer made for <paramref name="use"/> in <paramref name="memory"/> may not be a transfer's
    /// source, or null: a buffer asks the device for the usage it declares, and a readback one is a copy source
    /// whatever it declared, since that is the only way its bytes reach the host.</summary>
    internal static string? CopyMissing(BufferUse use, MemoryKind memory)
        => (use & BufferUse.CopySrc) == 0 && memory != MemoryKind.Readback ? "was not created as a copy source" : null;

    private bool IndexBuffer(IndexBufferCmd c)
    {
        if (!_buffers.TryGet(c.Buffer.Value, out VkBuf? b)) return Fault("BindIndexBuffer: stale buffer");
        Use(b, VkPipelineStageFlags2.IndexInput, VkAccessFlags2.IndexRead);
        ulong off = (ulong)c.Offset;
        if (_boundIbuf.Handle != b.Buffer.Handle || _boundIoff != off || _boundItype != c.Type)
        {
            _vkd.vkCmdBindIndexBuffer(_cmd, b.Buffer, off, c.Type == IndexType.U16 ? VkIndexType.Uint16 : VkIndexType.Uint32);
            _boundIbuf = b.Buffer;
            _boundIoff = off;
            _boundItype = c.Type;
        }
        return true;
    }

    private bool Draw(DrawCmd c)
    {
        if (!EnsureRendering()) return false;
        _vkd.vkCmdDraw(_cmd, (uint)c.Verts, (uint)c.Insts, (uint)c.FirstVert, (uint)c.FirstInst);
        _drawN++;
        return true;
    }

    private bool DrawIndexed(DrawIndexedCmd c)
    {
        if (!EnsureRendering()) return false;
        _vkd.vkCmdDrawIndexed(_cmd, (uint)c.Indices, (uint)c.Insts, (uint)c.FirstIndex, c.BaseVertex, (uint)c.FirstInst);
        _drawN++;
        return true;
    }

    private bool Dispatch(DispatchCmd c)
    {
        if (_inPass) return Fault("a dispatch inside a render pass");
        // Storage images and buffers the active compute shader may write wait on prior uses and order subsequent reads.
        for (int i = 0; i < _cImgN; i++) Transition(_cImgs[i], VkImageLayout.General);
        bool needFlush = true;
        if (_cBufN > 0)
        {
            Span<uint> slots = stackalloc uint[_cBufN];
            Span<ulong> stages = stackalloc ulong[_cBufN];
            Span<ulong> access = stackalloc ulong[_cBufN];
            uint wmask = _curCmpWriteMask;
            const ulong csStage = (ulong)VkPipelineStageFlags2.ComputeShader;
            for (int i = 0; i < _cBufN; i++)
            {
                slots[i] = _cBufs[i].Slot;
                stages[i] = csStage;
                access[i] = _cIsStorage[i]
                    ? (_cBindSlot[i] < 32 && (wmask & (1u << (int)_cBindSlot[i])) == 0
                        ? (ulong)VkAccessFlags2.ShaderStorageRead
                        : (ulong)StorageAccess)
                    : (ulong)VkAccessFlags2.UniformRead;
            }
            byte flags = UseBuffers(slots, stages, access);
            needFlush = (flags & UseFlagHasPending) != 0;
        }
        if (needFlush) Flush();
        _vkd.vkCmdDispatch(_cmd, (uint)c.X, (uint)c.Y, (uint)c.Z);
        for (int i = 0; i < _cImgN; i++) _cImgs[i].Written = true;
        return true;
    }

    /// <summary>True when <c>[aStart, aEnd)</c> overlaps <c>[bStart, bStart + bBytes)</c> without adding offsets (CX0010).</summary>
    private static bool Overlaps(long aStart, long aEnd, long bStart, long bBytes)
    {
        if (bBytes <= 0 || aEnd <= bStart) return false;
        return bStart >= aStart || bBytes > aStart - bStart;
    }

    private void BeginTransferWrite(uint bufId, VkBuf b, long offset, long bytes)
    {
        if (!_inUpRun)
        {
            _inUpRun = true;
            _upRunSeq++;
            _upRunRanges.Clear();
            _upRunEpoch = cxrs_vk_barriers_epoch(_barriers);
        }
        bool disjoint = false;
        if (b.UpRunId == _upRunSeq)
        {
            if (offset >= b.UpRunMaxEnd) disjoint = true;
            else if (_upRunRanges.Count < MaxUpRunRanges)
            {
                bool hit = false;
                for (int i = 0; i < _upRunRanges.Count; i++)
                {
                    (uint id, long start, long end) = _upRunRanges[i];
                    if (id == bufId && Overlaps(start, end, offset, bytes)) { hit = true; break; }
                }
                if (!hit) disjoint = true;
            }
        }
        if (disjoint)
        {
            b.UpRunMaxEnd = Math.Max(b.UpRunMaxEnd, offset + bytes);
            if (_upRunRanges.Count < MaxUpRunRanges) _upRunRanges.Add((bufId, offset, offset + bytes));
            return;
        }
        byte flags = UseChecked(b, VkPipelineStageFlags2.AllTransfer, VkAccessFlags2.TransferWrite);
        if ((flags & UseFlagHasPending) != 0) Flush();
        if ((flags & UseFlagOrdered) != 0)
        {
            _upRunSeq++;
            _upRunRanges.Clear();
            _upRunEpoch++;
        }
        b.UpRunId = _upRunSeq;
        b.UpRunMaxEnd = offset + bytes;
        if (_upRunRanges.Count < MaxUpRunRanges) _upRunRanges.Add((bufId, offset, offset + bytes));
    }

    private bool Update(UpdateBufferCmd c, ref CommandReader r)
    {
        ReadOnlySpan<byte> bytes = r.Span<byte>(c.Bytes);
        if (_inPass) return Fault("UpdateBuffer inside a render pass");
        if (!_buffers.TryGet(c.Buffer.Value, out VkBuf b)) return Fault("UpdateBuffer: stale buffer");
        if (!Bounds.InWords(c.Offset, c.Bytes, b.Desc.Bytes))
            return Fault($"UpdateBuffer of {c.Bytes} bytes at {c.Offset} into {b.Desc.Label}'s {b.Desc.Bytes}, in whole words");
        BeginTransferWrite(c.Buffer.Value, b, c.Offset, c.Bytes);
        if (c.Bytes <= MaxInlineUpdate)
        {
            fixed (byte* p = bytes) _vkd.vkCmdUpdateBuffer(_cmd, b.Buffer, (ulong)c.Offset, (ulong)c.Bytes, p);
            _inlineBytes += c.Bytes;
        }
        else
        {
            if (!Staged(bytes, out ulong at)) return false;
            var region = new VkBufferCopy { srcOffset = at, dstOffset = (ulong)c.Offset, size = (ulong)c.Bytes };
            _vkd.vkCmdCopyBuffer(_cmd, _slot!.Stage, b.Buffer, 1, &region);
        }
        if (b.UpCalls++ == 0) _upTouched.Add(b);
        b.UpBytes += c.Bytes;
        return true;
    }

    /// <summary>Copy <paramref name="bytes"/> into this submit's staging and say where. A slot that outgrows its
    /// staging gets a larger one; the old one, which earlier copies in this submit still read, dies later.</summary>
    private bool Staged(ReadOnlySpan<byte> bytes, out ulong at)
    {
        Slot s = _slot!;
        at = 0;
        ulong len = (ulong)bytes.Length;
        if (!Bounds.Inside(s.StageUsed, len, s.StageBytes))
        {
            if (s.Stage.IsNotNull)
            {
                VkBuffer ob = s.Stage;
                VmaAllocation oa = s.StageAlloc;
                ulong oh = (ulong)oa.Handle;
                _stageMaps.Remove(oh);
                if (_lastStageAlloc == oh) _lastStageAlloc = 0;
                Later(() => Vma.vmaDestroyBuffer(_vma, ob, oa));
            }
            ulong size = Math.Max(MinStage, (s.StageUsed + len) * 2);
            if (!HostBuffer(size, VkBufferUsageFlags.TransferSrc | VkBufferUsageFlags.IndirectBuffer,
                            VmaAllocationCreateFlags.HostAccessSequentialWrite | VmaAllocationCreateFlags.Mapped,
                            out s.Stage, out s.StageAlloc, out nint newPtr, out bool newCoherent))
            {
                s.StageBytes = s.StageUsed = 0;
                return Fault($"staging: VMA refused {size} bytes");
            }
            ulong nh = (ulong)s.StageAlloc.Handle;
            _stageMaps[nh] = (newPtr, newCoherent);
            _lastStageAlloc = nh;
            _lastStagePtr = newPtr;
            _lastStageCoherent = newCoherent;
            s.StageBytes = size;
            s.StageUsed = 0;
            _log.Info($"VkBackend: staging grew to {size} bytes -- one allocation per slot, at the frame's high water");
        }
        ulong ah = (ulong)s.StageAlloc.Handle;
        nint mapped;
        bool coherent;
        if (_lastStageAlloc == ah)
        {
            mapped = _lastStagePtr;
            coherent = _lastStageCoherent;
        }
        else
        {
            if (!_stageMaps.TryGetValue(ah, out (nint Ptr, bool Coherent) entry))
            {
                VmaAllocationInfo info;
                Vma.vmaGetAllocationInfo(_vma, s.StageAlloc, &info);
                entry = ((nint)info.pMappedData, IsHostCoherent(info.memoryType));
                _stageMaps[ah] = entry;
            }
            _lastStageAlloc = ah;
            _lastStagePtr = mapped = entry.Ptr;
            _lastStageCoherent = coherent = entry.Coherent;
        }
        at = s.StageUsed;
        fixed (byte* p = bytes)
        {
            if (mapped != 0 && coherent)
                Buffer.MemoryCopy(p, (void*)((nuint)mapped + (nuint)at), len, len);
            else if (Vma.vmaCopyMemoryToAllocation(_vma, p, s.StageAlloc, at, len) != VkResult.Success)
                return Fault("staging: the copy into the mapped allocation was refused");
        }
        _stagedBytes += (long)len;
        s.StageUsed = (at + len + StageAlign - 1) & ~(StageAlign - 1);
        return true;
    }

    private bool IsHostCoherent(uint memoryType)
    {
        if (!_coherentReady)
        {
            VkPhysicalDeviceMemoryProperties mp;
            _vki.vkGetPhysicalDeviceMemoryProperties(_phys, &mp);
            uint m = 0;
            for (int i = 0; i < mp.memoryTypeCount && i < 32; i++)
                if ((mp.memoryTypes[i].propertyFlags & VkMemoryPropertyFlags.HostCoherent) != 0) m |= 1u << i;
            _coherentMask = m;
            _coherentReady = true;
        }
        return memoryType < 32 && (_coherentMask & (1u << (int)memoryType)) != 0;
    }

    /// <summary>A host-visible buffer VMA maps for each copy; false when VMA refuses it.</summary>
    private bool HostBuffer(ulong size, VkBufferUsageFlags use, VmaAllocationCreateFlags access, out VkBuffer b, out VmaAllocation a)
    {
        var bci = new VkBufferCreateInfo { size = size, usage = use, sharingMode = VkSharingMode.Exclusive };
        var aci = new VmaAllocationCreateInfo { usage = VmaMemoryUsage.Auto, flags = access };
        VkBuffer nb;
        VmaAllocation na;
        bool ok = Vma.vmaCreateBuffer(_vma, &bci, &aci, &nb, &na, null) == VkResult.Success;
        b = ok ? nb : default;
        a = ok ? na : default;
        return ok;
    }

    /// <summary>As <see cref="HostBuffer(ulong, VkBufferUsageFlags, VmaAllocationCreateFlags, out VkBuffer, out VmaAllocation)"/>,
    /// also returning the persistent mapped pointer and host-coherence flag from creation.</summary>
    private bool HostBuffer(ulong size, VkBufferUsageFlags use, VmaAllocationCreateFlags access,
                            out VkBuffer b, out VmaAllocation a, out nint mapped, out bool coherent)
    {
        var bci = new VkBufferCreateInfo { size = size, usage = use, sharingMode = VkSharingMode.Exclusive };
        var aci = new VmaAllocationCreateInfo { usage = VmaMemoryUsage.Auto, flags = access };
        VkBuffer nb;
        VmaAllocation na;
        VmaAllocationInfo info;
        bool ok = Vma.vmaCreateBuffer(_vma, &bci, &aci, &nb, &na, &info) == VkResult.Success;
        b = ok ? nb : default;
        a = ok ? na : default;
        mapped = ok ? (nint)info.pMappedData : 0;
        coherent = ok && IsHostCoherent(info.memoryType);
        return ok;
    }

    private bool Zero(ZeroBufferCmd c)
    {
        if (_inPass) return Fault("ZeroBuffer inside a render pass");
        if (!_buffers.TryGet(c.Buffer.Value, out VkBuf b)) return Fault("ZeroBuffer: stale buffer");
        long bytes = c.Bytes == 0 ? b.Desc.Bytes - c.Offset : c.Bytes;
        if (!Bounds.InWords(c.Offset, bytes, b.Desc.Bytes))
            return Fault($"ZeroBuffer: {bytes} bytes at {c.Offset} of {b.Desc.Label}'s {b.Desc.Bytes}, in whole words");
        if (bytes == 0) return true;
        BeginTransferWrite(c.Buffer.Value, b, c.Offset, bytes);
        _vkd.vkCmdFillBuffer(_cmd, b.Buffer, (ulong)c.Offset, (ulong)bytes, 0);
        return true;
    }

    /// <summary>The first <paramref name="dst"/>.Length bytes of <paramref name="b"/>, copied back with the queue
    /// waited out. Stalls the whole queue: a pass's on-device check calls it once per device, at the first frame.
    /// A copy that never finishes leaks its scratch rather than freeing what the GPU may still be using.</summary>
    internal bool ReadBack(BufferId b, Span<byte> dst)
    {
        if (!OnThread("ReadBack")) return false;
        if (!_buffers.TryGet(b.Value, out VkBuf src) || dst.Length > src.Desc.Bytes) return Fault("ReadBack: stale or short buffer");
        if (!HostBuffer((ulong)Math.Max(dst.Length, 4), VkBufferUsageFlags.TransferDst, VmaAllocationCreateFlags.HostAccessRandom | VmaAllocationCreateFlags.Mapped, out VkBuffer hb, out VmaAllocation ha))
            return Fault($"ReadBack: VMA refused {dst.Length} bytes");
        var ai = new VkCommandBufferAllocateInfo { commandPool = _cmdPool, level = VkCommandBufferLevel.Primary, commandBufferCount = 1 };
        VkCommandBuffer cb;
        if (_vkd.vkAllocateCommandBuffers(&ai, &cb) != VkResult.Success)
        {
            Vma.vmaDestroyBuffer(_vma, hb, ha);
            return Fault("ReadBack: no command buffer");
        }
        var bi = new VkCommandBufferBeginInfo { flags = VkCommandBufferUsageFlags.OneTimeSubmit };
        _vkd.vkBeginCommandBuffer(cb, &bi);
        // the frame leaves its last writes unordered until a use asks; this copy is one
        var pre = new VkMemoryBarrier2
        {
            srcStageMask = VkPipelineStageFlags2.AllCommands, srcAccessMask = VkAccessFlags2.MemoryWrite,
            dstStageMask = VkPipelineStageFlags2.AllTransfer, dstAccessMask = VkAccessFlags2.TransferRead,
        };
        var pdi = new VkDependencyInfo { memoryBarrierCount = 1, pMemoryBarriers = &pre };
        _vkd.vkCmdPipelineBarrier2(cb, &pdi);
        var region = new VkBufferCopy { size = (ulong)dst.Length };
        _vkd.vkCmdCopyBuffer(cb, src.Buffer, hb, 1, &region);
        var mb = new VkMemoryBarrier2
        {
            srcStageMask = VkPipelineStageFlags2.AllTransfer, srcAccessMask = VkAccessFlags2.TransferWrite,
            dstStageMask = VkPipelineStageFlags2.Host, dstAccessMask = VkAccessFlags2.HostRead,
        };
        var di = new VkDependencyInfo { memoryBarrierCount = 1, pMemoryBarriers = &mb };
        _vkd.vkCmdPipelineBarrier2(cb, &di);
        _vkd.vkEndCommandBuffer(cb);
        VkResult run = SubmitAndIdle(cb, out bool queued);
        if (queued && run != VkResult.Success)
            return Fault("ReadBack: the copy never finished -- its scratch is leaked, not freed under the GPU");
        bool ok = queued;
        fixed (byte* p = dst)
            ok = ok && Vma.vmaCopyAllocationToMemory(_vma, ha, 0, p, (ulong)dst.Length) == VkResult.Success;
        _vkd.vkFreeCommandBuffers(_cmdPool, 1, &cb);
        Vma.vmaDestroyBuffer(_vma, hb, ha);
        return ok || Fault("ReadBack: the copy was refused");
    }

    /// <summary>A pass with no attachment at all, or more colours than <see cref="RenderPassDesc.MaxColors"/>, is refused.</summary>
    internal static bool PassShapeBad(int colors, bool depth) => colors + (depth ? 1 : 0) == 0 || colors > RenderPassDesc.MaxColors;
}
