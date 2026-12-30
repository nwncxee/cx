using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Graphics.Rhi;

/// <summary>What every <c>cxrs_vk_*</c> device call answers (Rust <c>cx_vk::error::Status</c>).</summary>
internal enum VkStatus : byte
{
    Ok, OffThread, Reentered, Closing, Lost, Stale, BadArg, Unsupported, NoRoom, Driver, NotYet, Later,
}

internal static class VkStatusAnswers
{
    /// <summary>Is a pipeline to be asked for again (Rust <c>Refusal::ask_again</c>)? A worker is at it, <see cref="VkStatus.NotYet"/>,
    /// or it was refused for now and is between two tries, <see cref="VkStatus.Later"/>.</summary>
    internal static bool AskAgain(this VkStatus at) => at is VkStatus.NotYet or VkStatus.Later;
}

/// <summary>
/// The Rust Vulkan backend's C ABI (<c>rust/cx_ffi/src/graphics/vk_device.rs</c>) and the structs it passes, each
/// a field-for-field mirror of <c>rust/cx_vk/src/types.rs</c> with its padding spelled out. The device is an opaque
/// pointer; ids are the Rhi handles' values, 0 meaning refused. Strings go in as UTF-8 (pointer, length) without a
/// terminator and come out through (buffer, capacity) calls that return the whole length, so a cut one is asked
/// again (the <c>Text</c> helpers).
/// <see cref="SuppressGCTransitionAttribute"/> marks only the calls that read one atomic and never block or call back.
/// </summary>
internal static unsafe class VkNative
{
    private const string Lib = "cxrs";

    /// <summary><c>SubmitList.flags</c>: run on the async compute queue, beside the frame's graphics work, or held
    /// for the next present.</summary>
    internal const uint SubmitAsync = 1, SubmitBeside = 2, SubmitHoldForPresent = 4;

    /// <summary><c>SamplerDescFfi.compare</c> and <c>wrap_t</c> when the Rhi descriptor leaves them unset.</summary>
    internal const byte SamplerUnset = 0xFF;

    /// <summary>Rust <c>OP_COUNT</c>: the recorded ops the translation counters index.</summary>
    internal const int OpCount = 37;

    [DllImport(Lib)] internal static extern byte cxrs_vk_tc_init(byte* folder, nuint folderLen);
    [DllImport(Lib), SuppressGCTransition] internal static extern byte cxrs_vk_tc_has_loader();
    [DllImport(Lib)] internal static extern nuint cxrs_vk_tc_refusal(byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern IntPtr cxrs_vk_tc_compile(byte* source, nuint sourceLen, byte* name, nuint nameLen, byte kind, byte notify);
    [DllImport(Lib)] internal static extern IntPtr cxrs_vk_tc_try_cached(byte* source, nuint sourceLen, byte kind);
    [DllImport(Lib)] internal static extern byte* cxrs_vk_tc_result_spirv(IntPtr r, nuint* outLen);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_tc_result_error(IntPtr r, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_tc_result_notice(IntPtr r);
    [DllImport(Lib)] internal static extern void cxrs_vk_tc_result_free(IntPtr r);
    [DllImport(Lib)] internal static extern void cxrs_prog_precompile(StageSourceFfi* stages, nuint n, uint cpus);
    [DllImport(Lib)] internal static extern byte cxrs_vk_tc_set_cache_dir(byte* dir, nuint dirLen);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_tc_take_cache_damage(byte* buf, nuint cap);
    [DllImport(Lib), SuppressGCTransition] internal static extern uint cxrs_vk_tc_take_notices();
    [DllImport(Lib)] internal static extern nuint cxrs_vk_tc_cache_path(byte* source, nuint sourceLen, byte kind, byte* buf, nuint cap);
    [DllImport(Lib), SuppressGCTransition] internal static extern uint cxrs_vk_tc_fresh_compiles();
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_probe(byte* why, nuint whyCap, nuint* whyLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_create(OpenParamsFfi* @params, IntPtr* outDev, byte* why, nuint whyCap, nuint* whyLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_close(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_destroy(IntPtr dev, uint* outUndrained);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_probed_vendor(byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_probed_device(byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_probed_driver(byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_probed_class(ulong* localBytes);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_caps(IntPtr dev, DeviceCapsFfi* @out);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_features(IntPtr dev, DeviceFeaturesFfi* @out);
    [DllImport(Lib)] internal static extern uint cxrs_vk_dev_bindless_cap(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_offers(IntPtr dev, byte* name, nuint nameLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_mesh_refusal(IntPtr dev, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_dev_faults(IntPtr dev);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_last_fault(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_last_refusal_was_room(IntPtr dev);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_last_gpu_crumb(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_feature_line(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_under_hold(IntPtr dev);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_active_path(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_set_under_hold(IntPtr dev, byte on);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_dev_pipeline_period(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_dev_end_alias_frame(IntPtr dev);
    [DllImport(Lib)] internal static extern uint cxrs_vk_buf_create(IntPtr dev, BufferDescFfi* desc, byte* label, nuint labelLen, byte lastTry);
    [DllImport(Lib)] internal static extern uint cxrs_vk_buf_reserve(IntPtr dev, BufferDescFfi* desc, byte* label, nuint labelLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_back(IntPtr dev, uint id, long bytes, byte lastTry);
    [DllImport(Lib)] internal static extern long cxrs_vk_buf_backed(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern uint cxrs_vk_buf_create_readback(IntPtr dev, long want, long least, byte* label, nuint labelLen, long* outBytes);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_destroy(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_upload(IntPtr dev, uint id, long offset, byte* bytes, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_read_mapped(IntPtr dev, uint id, long offset, byte* dst, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_in_system_ram(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_buf_key(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern byte cxrs_vk_buf_alive(IntPtr dev, ulong key);
    [DllImport(Lib)] internal static extern uint cxrs_vk_img_create(IntPtr dev, ImageDescFfi* desc, byte* label, nuint labelLen, byte* alias, nuint aliasLen, byte lastTry);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_destroy(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_desc(IntPtr dev, uint id, ImageDescFfi* @out, byte* label, nuint labelCap, nuint* labelLen,
                                                                  byte* alias, nuint aliasCap, nuint* aliasLen, byte* outAliased);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_upload(IntPtr dev, uint id, int mip, int layer, byte* bytes, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_upload_region(IntPtr dev, uint id, int layer, int x, int y, int w, int h, int rowTexels, byte* bytes, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_generate_mips(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_format_missing(IntPtr dev, byte fmt, ushort usage, uint unneeded, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_in_system_ram(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern int cxrs_vk_img_moves(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern int cxrs_vk_img_flip_height(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_img_bindless(IntPtr dev, uint image, uint sampler);
    [DllImport(Lib)] internal static extern byte cxrs_vk_img_unbind(IntPtr dev, ulong handle);
    [DllImport(Lib)] internal static extern uint cxrs_vk_smp_create(IntPtr dev, SamplerDescFfi* desc);
    [DllImport(Lib)] internal static extern byte cxrs_vk_smp_destroy(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern uint cxrs_vk_shd_create_spirv(IntPtr dev, byte* spirv, nuint spirvLen, byte kind, byte* label, nuint labelLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_shd_destroy(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_shd_live(IntPtr dev);
    [DllImport(Lib)] internal static extern uint cxrs_vk_vtx_create(IntPtr dev, int stride, VertexAttribFfi* attribs, nuint n);
    [DllImport(Lib)] internal static extern uint cxrs_vk_pipe_create(IntPtr dev, PipelineDescFfi* desc, byte* label, nuint labelLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_create_async(IntPtr dev, PipelineDescFfi* desc, byte* label, nuint labelLen, uint* outId);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_destroy(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern uint cxrs_vk_pipe_create_compute_spirv(IntPtr dev, byte* spirv, nuint spirvLen, byte* label, nuint labelLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_optimised(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern int cxrs_vk_pipe_libraries_held_by(IntPtr dev, uint id);
    [DllImport(Lib)] internal static extern int cxrs_vk_pipe_libraries_alive(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_set_libraries(IntPtr dev, byte on);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_libraries(IntPtr dev);
    [DllImport(Lib)] internal static extern uint cxrs_vk_pipe_swap_optimised(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_set_dynamic_blend(IntPtr dev, byte on);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_dynamic_blend(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_set_shader_viz(IntPtr dev, byte on);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_pipe_path_line(byte libraries, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_cache_save_begin(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_cache_save_run(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_pipe_job_run(IntPtr dev, byte* outRan);
    [DllImport(Lib)] internal static extern uint cxrs_vk_pipe_jobs_pending(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_submit(IntPtr dev, SubmitListFfi* list, ulong* outStamp, byte* outTaken);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_hold_for_present(IntPtr dev, byte* bytes, nuint len, uint* tokens, nuint tokensLen, byte* outHeld, byte* outTaken);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_hold_or_append(IntPtr dev, byte* bytes, nuint len, uint* tokens, nuint tokensLen, byte* outTaken);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_when_passed(IntPtr dev, ulong stamp, uint token, byte* outTaken);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_exec_when_done_drain(IntPtr dev, WhenDoneDoneFfi* @out, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_read_back(IntPtr dev, uint id, byte* dst, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_wait_submitted(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_finish_in_flight(IntPtr dev);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_exec_free_stamp(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_wait_for(IntPtr dev, ulong value);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_exec_submits(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_frame_begin(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_exec_frame_end(IntPtr dev, byte submitted);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_present(IntPtr dev, int interval, byte lowLatency, NativeWindowFfi* window, byte unpresentable, byte keepPairs);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_resize(IntPtr dev, int w, int h);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_surface_refusal(uint usage, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_release_window(IntPtr dev);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_swap_presents(IntPtr dev);
    [DllImport(Lib)] internal static extern uint cxrs_vk_swap_screen(IntPtr dev);
    [DllImport(Lib)] internal static extern uint cxrs_vk_swap_screen_now(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_screen_format(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_frame_size(IntPtr dev, int* outW, int* outH);
    [DllImport(Lib)] internal static extern byte cxrs_vk_swap_has_screen(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_lat_begin_render_submit(IntPtr dev, byte lowLatency);
    [DllImport(Lib)] internal static extern byte cxrs_vk_lat_sleep(IntPtr dev, byte lowLatency, double* outMs);
    [DllImport(Lib)] internal static extern byte cxrs_vk_lat_take(IntPtr dev, LatencyTakeFfi* @out);
    [DllImport(Lib)] internal static extern byte cxrs_vk_lat_kind(IntPtr dev);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_lat_status(IntPtr dev, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern int cxrs_vk_lat_has_sleep_sem(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_set(IntPtr dev, byte frame, byte ops);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_take_wait(IntPtr dev, WaitMsFfi* @out);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_take_translate(IntPtr dev, TranslateMsFfi* @out);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_frame_timed(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_take_gpu(IntPtr dev, double* outMs, int* outFrames);
    [DllImport(Lib)] internal static extern long cxrs_vk_time_last_submit_ticks(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_time_phases(IntPtr dev, SubmitPhaseTicksFfi* @out);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_time_take_passes(IntPtr dev, NamedEntryFfi* @out, nuint cap, byte* names, nuint namesCap);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_time_take_uploads(IntPtr dev, NamedEntryFfi* @out, nuint cap, byte* names, nuint namesCap, UploadTotalsFfi* totals);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_time_take_ops(IntPtr dev, OpCostFfi* @out, nuint cap, int* outFrames, double* outPeakMs);
    [DllImport(Lib)] internal static extern byte cxrs_vk_mem_allocations(IntPtr dev, long* outCount, long* outBytes);
    [DllImport(Lib)] internal static extern byte cxrs_vk_mem_device_local(IntPtr dev, DeviceLocalFfi* @out);
    [DllImport(Lib)] internal static extern byte cxrs_vk_mem_device_local_budget(IntPtr dev, long* outUsage, long* outBudget, long* outSize);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_mem_heap_sizes(IntPtr dev, long* @out, nuint cap);
    [DllImport(Lib)] internal static extern byte cxrs_vk_mem_largest_heap(IntPtr dev, LargestHeapFfi* @out);
    [DllImport(Lib)] internal static extern long cxrs_vk_mem_host_held(IntPtr dev);
    [DllImport(Lib)] internal static extern long cxrs_vk_mem_device_blocks(IntPtr dev);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_mem_owners(IntPtr dev, int n, byte* buf, nuint cap);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_mem_largest(IntPtr dev, NamedEntryFfi* @out, nuint cap, byte* names, nuint namesCap);
    [DllImport(Lib)] internal static extern long cxrs_vk_mem_system_ram_bytes(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_mem_staging(IntPtr dev, int* outBlocks, long* outCapacity, long* outInFlight);
    [DllImport(Lib)] internal static extern byte cxrs_vk_res_move_back_check(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_res_moved_back(IntPtr dev, int* seen, uint* ids, nuint n);
    [DllImport(Lib)] internal static extern long cxrs_vk_res_move_back_checks(IntPtr dev);
    [DllImport(Lib)] internal static extern int cxrs_vk_res_move_back_tries(IntPtr dev);
    [DllImport(Lib)] internal static extern long cxrs_vk_res_evict_wanted(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_xfer_upload(IntPtr dev, uint id, int mip, int layer, byte* bytes, nuint len);
    [DllImport(Lib)] internal static extern byte cxrs_vk_xfer_tag(IntPtr dev, uint tag);
    [DllImport(Lib)] internal static extern byte cxrs_vk_xfer_submit(IntPtr dev, uint* failed, nuint cap, nuint* outFailed);
    [DllImport(Lib)] internal static extern nuint cxrs_vk_xfer_poll(IntPtr dev, uint* done, nuint cap);
    [DllImport(Lib)] internal static extern long cxrs_vk_xfer_shipped(IntPtr dev);
    [DllImport(Lib)] internal static extern long cxrs_vk_xfer_batches(IntPtr dev);
    [DllImport(Lib), SuppressGCTransition] internal static extern int cxrs_vk_fx_fsr_phase_count(int renderW, int displayW);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_fsr_prewarm_begin(IntPtr dev, int maxW, int maxH, int displayW, int displayH);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_fsr_prewarm_run(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_fsr_ready(IntPtr dev, int maxW, int maxH, int displayW, int displayH, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_dof_ready(IntPtr dev, int w, int h, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_frame_gen_ready(IntPtr dev, int maxW, int maxH, int displayW, int displayH, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_fx_frame_gen_shown(IntPtr dev);
    [DllImport(Lib)] internal static extern ulong cxrs_vk_fx_frame_gen_shared(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_state(IntPtr dev, byte fsr, uint* outMade, byte* outCtx, byte* outRefused, int* outSize);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_forget(IntPtr dev);
    [DllImport(Lib)] internal static extern byte cxrs_vk_fx_dof_refusal_of(byte waves, byte linearDepth, byte* buf, nuint cap, nuint* outLen);
    [DllImport(Lib)] internal static extern byte cxrs_vk_chk_copy_device(IntPtr dev, byte* buf, nuint cap, nuint* outLen, byte* outPassed);
    [DllImport(Lib)] internal static extern byte cxrs_vk_chk_tally_device(IntPtr dev, byte* buf, nuint cap, nuint* outLen, byte* outPassed);
    [DllImport(Lib)] internal static extern byte cxrs_vk_chk_move_back(IntPtr dev, uint id, byte* outMoved);
    [DllImport(Lib)] internal static extern byte cxrs_vk_chk_layout(IntPtr dev, uint id, int* outLayout);
    [DllImport(Lib)] internal static extern uint cxrs_vk_chk_generate(IntPtr dev);

    // The barrier tracker the read-only storage check drives directly (rust/cx_ffi/src/graphics/vk_state.rs).
    [DllImport(Lib)] internal static extern IntPtr cxrs_vk_barriers_new(ulong meshStages);
    [DllImport(Lib)] internal static extern void cxrs_vk_barriers_free(IntPtr b);
    [DllImport(Lib), SuppressGCTransition] internal static extern void cxrs_vk_barriers_reset_buf(IntPtr b, uint slot);
    [DllImport(Lib), SuppressGCTransition] internal static extern long cxrs_vk_barriers_epoch(IntPtr b);
    [DllImport(Lib), SuppressGCTransition] internal static extern byte cxrs_vk_barriers_use_buffer_checked(IntPtr b, uint slot, ulong stages, ulong access, byte rendering);
    [DllImport(Lib), SuppressGCTransition] internal static extern byte cxrs_vk_barriers_use_buffers(IntPtr b, uint* slots, ulong* stages, ulong* accesses, nuint len, byte rendering);
    [DllImport(Lib), SuppressGCTransition] internal static extern void cxrs_vk_barriers_drop(IntPtr b);

    /// <summary>Bytes a text answer is first asked into, on the stack; a longer one is asked again at its length.</summary>
    private const int TextFirst = 512;

    /// <summary>The UTF-8 text a (buffer, capacity) call writes, whole.</summary>
    internal static string Text(delegate*<byte*, nuint, nuint> call)
    {
        byte* first = stackalloc byte[TextFirst];
        nuint len = call(first, TextFirst);
        if (len <= TextFirst) return Utf8(first, len);
        byte[] all = new byte[(int)len];
        fixed (byte* p = all) len = call(p, len);
        return Encoding.UTF8.GetString(all, 0, (int)Math.Min(len, (nuint)all.Length));
    }

    /// <summary>The UTF-8 text a (handle, buffer, capacity) call writes about <paramref name="h"/>, whole.</summary>
    internal static string Text(IntPtr h, delegate*<IntPtr, byte*, nuint, nuint> call)
    {
        byte* first = stackalloc byte[TextFirst];
        nuint len = call(h, first, TextFirst);
        if (len <= TextFirst) return Utf8(first, len);
        byte[] all = new byte[(int)len];
        fixed (byte* p = all) len = call(h, p, len);
        return Encoding.UTF8.GetString(all, 0, (int)Math.Min(len, (nuint)all.Length));
    }

    /// <summary>The reason a (handle, buffer, capacity, length) call gives when it answers non-zero, or null when it
    /// answers 0 -- the shape of every "why not" query (mesh refusal, the device checks).</summary>
    internal static string? Why(IntPtr h, delegate*<IntPtr, byte*, nuint, nuint*, byte> call)
    {
        byte* first = stackalloc byte[TextFirst];
        nuint len;
        if (call(h, first, TextFirst, &len) == 0) return null;
        if (len <= TextFirst) return Utf8(first, len);
        byte[] all = new byte[(int)len];
        fixed (byte* p = all) call(h, p, len, &len);
        return Encoding.UTF8.GetString(all, 0, (int)Math.Min(len, (nuint)all.Length));
    }

    /// <summary><paramref name="len"/> UTF-8 bytes at <paramref name="p"/> as a string; empty for none.</summary>
    internal static string Utf8(byte* p, nuint len) => len == 0 ? "" : Encoding.UTF8.GetString(p, (int)len);

    /// <summary>The UTF-8 bytes of <paramref name="s"/> for an in-string, or an empty array for null or empty.</summary>
    internal static byte[] Bytes(string? s) => string.IsNullOrEmpty(s) ? [] : Encoding.UTF8.GetBytes(s);

    /// <summary>Rust <c>RasterState</c> (cx_vk types.rs), field for field: 4 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct RasterStateFfi
    {
        public byte Cull;
        public byte FrontCw;
        public byte DepthBias;
        public byte DepthClamp;
    }

    /// <summary>Rust <c>DepthState</c> (cx_vk types.rs), field for field: 3 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct DepthStateFfi
    {
        public byte Test;
        public byte Write;
        public byte Compare;
    }

    /// <summary>Rust <c>AttachmentBlend</c> (cx_vk types.rs), field for field: 7 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct AttachmentBlendFfi
    {
        public byte Enable;
        public byte SrcRgb;
        public byte DstRgb;
        public byte SrcA;
        public byte DstA;
        public byte Op;
        public byte Masked;
    }

    /// <summary>Rust <c>AttachmentFormats</c> (cx_vk types.rs), field for field: 20 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct AttachmentFormatsFfi
    {
        public Bytes8 Colors;
        public int ColorCount;
        public byte Depth;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public int Samples;
    }

    /// <summary>Rust <c>PipelineDescFfi</c> (cx_vk types.rs), field for field: 116 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct PipelineDescFfi
    {
        public uint Vs;
        public uint Gs;
        public uint Fs;
        public uint Cs;
        public uint Ts;
        public uint Ms;
        public uint Layout;
        public byte Topo;
        public RasterStateFfi Raster;
        public DepthStateFfi Depth;
        public AttachmentBlendFfi8 Blend;
        public AttachmentFormatsFfi Targets;
        public byte AlphaToCoverage;
        public byte Prewarmed;
        public byte Pad0;
        public byte Pad1;
    }

    /// <summary>Rust <c>BufferDescFfi</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct BufferDescFfi
    {
        public long Bytes;
        public byte Usage;
        public byte Memory;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public byte Pad3;
        public byte Pad4;
        public byte Pad5;
    }

    /// <summary>Rust <c>ImageDescFfi</c> (cx_vk types.rs), field for field: 28 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct ImageDescFfi
    {
        public byte Kind;
        public byte Fmt;
        public ushort Usage;
        public int W;
        public int H;
        public int D;
        public int Mips;
        public int Layers;
        public int Samples;
    }

    /// <summary>Rust <c>SamplerDescFfi</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct SamplerDescFfi
    {
        public byte Min;
        public byte Mag;
        public byte Mip;
        public byte Wrap;
        public byte Compare;
        public byte WrapT;
        public byte Pad0;
        public byte Pad1;
        public float Aniso;
        public float LodBias;
    }

    /// <summary>Rust <c>VertexAttribFfi</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct VertexAttribFfi
    {
        public uint Location;
        public int Components;
        public byte Vtype;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public int Offset;
    }

    /// <summary>Rust <c>DeviceCaps</c> (cx_vk types.rs), field for field: 52 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct DeviceCapsFfi
    {
        public int MaxTextureSize;
        public int MaxArrayLayers;
        public int MaxColorAttachments;
        public int MaxSamples;
        public int MaxFragmentTextureUnits;
        public int MaxCombinedTextureUnits;
        public int MaxStorageBindings;
        public int MaxVertexStorageBlocks;
        public int MaxComputeInvocations;
        public int UniformAlign;
        public int StorageAlign;
        public float MaxAniso;
        public int SubPixelBits;
    }

    /// <summary>Rust <c>DeviceFeatures</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct DeviceFeaturesFfi
    {
        public byte DepthClamp;
        public byte WaveOps;
        public byte Fp16;
        public byte MemoryBudget;
        public byte MemoryPriority;
        public byte MeshShaders;
        public byte HasAsync;
        public byte HasTransfer;
        public byte UnifiedMemory;
        public byte LibrariesCapable;
        public byte DynamicBlendCapable;
        public byte LowLatency;
        public byte DeviceFault;
        public byte DebugUtils;
        public byte ScalarBlocks;
        public byte HostSharesDevice;
    }

    /// <summary>Rust <c>OpenParams</c> (cx_vk types.rs), field for field: 32 bytes. <c>PipelineDir</c> is the
    /// pipeline-cache folder as UTF-8, pinned only for the <c>cxrs_vk_dev_create</c> call (null, length 0: none).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct OpenParamsFfi
    {
        public long CapMib;
        public byte MeshShaders;
        public byte OneQueue;
        public byte LowLatency;
        public byte DynBlend;
        public byte Gpl;
        public byte GpuDebug;
        public byte HostApart;
        public byte ShareScreen;
        public byte* PipelineDir;
        public nuint PipelineDirLen;
    }

    /// <summary>Rust <c>SubmitList</c> (cx_vk types.rs), field for field: 56 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct SubmitListFfi
    {
        public IntPtr Bytes;
        public nuint Len;
        public IntPtr Name;
        public nuint NameLen;
        public IntPtr Tokens;
        public nuint TokensLen;
        public uint Flags;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public byte Pad3;
    }

    /// <summary>Rust <c>WhenDoneDone</c> (cx_vk types.rs), field for field: 8 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct WhenDoneDoneFfi
    {
        public uint Token;
        public byte Ran;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
    }

    /// <summary>Rust <c>StageSource</c> (cx_vk types.rs), field for field: 40 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct StageSourceFfi
    {
        public IntPtr Source;
        public nuint SourceLen;
        public IntPtr Name;
        public nuint NameLen;
        public byte Kind;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public byte Pad3;
        public byte Pad4;
        public byte Pad5;
        public byte Pad6;
    }

    /// <summary>Rust <c>WaitMs</c> (cx_vk types.rs), field for field: 24 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct WaitMsFfi
    {
        public double Gpu;
        public double Acquire;
        public double Sleep;
    }

    /// <summary>Rust <c>TranslateMs</c> (cx_vk types.rs), field for field: 32 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct TranslateMsFfi
    {
        public double Ms;
        public int Sets;
        public int Made;
        public int Retired;
        public int Draws;
        public int Lists;
        public int Barriers;
    }

    /// <summary>Rust <c>SubmitPhaseTicks</c> (cx_vk types.rs), field for field: 64 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct SubmitPhaseTicksFfi
    {
        public long SubmitHeld;
        public long Slot;
        public long SwapOpt;
        public long Flush;
        public long BeginOther;
        public long Body;
        public long Trim;
        public long Finish;
    }

    /// <summary>Rust <c>NamedEntry</c> (cx_vk types.rs), field for field: 24 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct NamedEntryFfi
    {
        public uint NameOff;
        public uint NameLen;
        public double Value;
        public long Count;
    }

    /// <summary>Rust <c>UploadTotals</c> (cx_vk types.rs), field for field: 24 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct UploadTotalsFfi
    {
        public long Inlined;
        public long Staged;
        public long Peak;
    }

    /// <summary>Rust <c>OpCostFfi</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct OpCostFfi
    {
        public byte Op;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public int N;
        public double Ms;
    }

    /// <summary>Rust <c>LatencyTake</c> (cx_vk types.rs), field for field: 24 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct LatencyTakeFfi
    {
        public int Count;
        public byte Pad0;
        public byte Pad1;
        public byte Pad2;
        public byte Pad3;
        public double RenderMs;
        public double QueueMs;
    }

    /// <summary>Rust <c>DeviceLocalFfi</c> (cx_vk types.rs), field for field: 32 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct DeviceLocalFfi
    {
        public long Usage;
        public long Budget;
        public long Size;
        public long Held;
    }

    /// <summary>Rust <c>NativeWindow</c> (cx_vk types.rs), field for field: 16 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeWindowFfi
    {
        public ulong Display;
        public ulong Window;
    }

    /// <summary>Rust <c>LargestHeapFfi</c> (cx_vk types.rs), field for field: 24 bytes.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct LargestHeapFfi
    {
        public long Size;
        public long Blocks;
        public long Held;
    }

    /// <summary>Eight bytes inline: <c>AttachmentFormats.colors</c>.</summary>
    [InlineArray(8)]
    internal struct Bytes8 { private byte _e; }

    /// <summary>Eight blend states inline: <c>PipelineDescFfi.blend</c>.</summary>
    [InlineArray(8)]
    internal struct AttachmentBlendFfi8 { private AttachmentBlendFfi _e; }

    /// <summary>Each mirror struct is the size Rust's is. Oracle: the byte counts of rust/cx_vk/src/types.rs, as
    /// literals (its own size asserts hold the same numbers), so a field added on one side alone fails here.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LayoutSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VkNative.LayoutSelfCheck");
        check.Expect(Unsafe.SizeOf<RasterStateFfi>() == 4, $"RasterStateFfi is {Unsafe.SizeOf<RasterStateFfi>()} bytes, Rust's RasterState is 4");
        check.Expect(Unsafe.SizeOf<DepthStateFfi>() == 3, $"DepthStateFfi is {Unsafe.SizeOf<DepthStateFfi>()} bytes, Rust's DepthState is 3");
        check.Expect(Unsafe.SizeOf<AttachmentBlendFfi>() == 7, $"AttachmentBlendFfi is {Unsafe.SizeOf<AttachmentBlendFfi>()} bytes, Rust's AttachmentBlend is 7");
        check.Expect(Unsafe.SizeOf<AttachmentFormatsFfi>() == 20, $"AttachmentFormatsFfi is {Unsafe.SizeOf<AttachmentFormatsFfi>()} bytes, Rust's AttachmentFormats is 20");
        check.Expect(Unsafe.SizeOf<PipelineDescFfi>() == 116, $"PipelineDescFfi is {Unsafe.SizeOf<PipelineDescFfi>()} bytes, Rust's PipelineDescFfi is 116");
        check.Expect(Unsafe.SizeOf<BufferDescFfi>() == 16, $"BufferDescFfi is {Unsafe.SizeOf<BufferDescFfi>()} bytes, Rust's BufferDescFfi is 16");
        check.Expect(Unsafe.SizeOf<ImageDescFfi>() == 28, $"ImageDescFfi is {Unsafe.SizeOf<ImageDescFfi>()} bytes, Rust's ImageDescFfi is 28");
        check.Expect(Unsafe.SizeOf<SamplerDescFfi>() == 16, $"SamplerDescFfi is {Unsafe.SizeOf<SamplerDescFfi>()} bytes, Rust's SamplerDescFfi is 16");
        check.Expect(Unsafe.SizeOf<VertexAttribFfi>() == 16, $"VertexAttribFfi is {Unsafe.SizeOf<VertexAttribFfi>()} bytes, Rust's VertexAttribFfi is 16");
        check.Expect(Unsafe.SizeOf<DeviceCapsFfi>() == 52, $"DeviceCapsFfi is {Unsafe.SizeOf<DeviceCapsFfi>()} bytes, Rust's DeviceCaps is 52");
        check.Expect(Unsafe.SizeOf<DeviceFeaturesFfi>() == 16, $"DeviceFeaturesFfi is {Unsafe.SizeOf<DeviceFeaturesFfi>()} bytes, Rust's DeviceFeatures is 16");
        check.Expect(Unsafe.SizeOf<OpenParamsFfi>() == 32, $"OpenParamsFfi is {Unsafe.SizeOf<OpenParamsFfi>()} bytes, Rust's OpenParams is 32");
        check.Expect(Unsafe.SizeOf<SubmitListFfi>() == 56, $"SubmitListFfi is {Unsafe.SizeOf<SubmitListFfi>()} bytes, Rust's SubmitList is 56");
        check.Expect(Unsafe.SizeOf<WhenDoneDoneFfi>() == 8, $"WhenDoneDoneFfi is {Unsafe.SizeOf<WhenDoneDoneFfi>()} bytes, Rust's WhenDoneDone is 8");
        check.Expect(Unsafe.SizeOf<StageSourceFfi>() == 40, $"StageSourceFfi is {Unsafe.SizeOf<StageSourceFfi>()} bytes, Rust's StageSource is 40");
        check.Expect(Unsafe.SizeOf<WaitMsFfi>() == 24, $"WaitMsFfi is {Unsafe.SizeOf<WaitMsFfi>()} bytes, Rust's WaitMs is 24");
        check.Expect(Unsafe.SizeOf<TranslateMsFfi>() == 32, $"TranslateMsFfi is {Unsafe.SizeOf<TranslateMsFfi>()} bytes, Rust's TranslateMs is 32");
        check.Expect(Unsafe.SizeOf<SubmitPhaseTicksFfi>() == 64, $"SubmitPhaseTicksFfi is {Unsafe.SizeOf<SubmitPhaseTicksFfi>()} bytes, Rust's SubmitPhaseTicks is 64");
        check.Expect(Unsafe.SizeOf<NamedEntryFfi>() == 24, $"NamedEntryFfi is {Unsafe.SizeOf<NamedEntryFfi>()} bytes, Rust's NamedEntry is 24");
        check.Expect(Unsafe.SizeOf<UploadTotalsFfi>() == 24, $"UploadTotalsFfi is {Unsafe.SizeOf<UploadTotalsFfi>()} bytes, Rust's UploadTotals is 24");
        check.Expect(Unsafe.SizeOf<OpCostFfi>() == 16, $"OpCostFfi is {Unsafe.SizeOf<OpCostFfi>()} bytes, Rust's OpCostFfi is 16");
        check.Expect(Unsafe.SizeOf<LatencyTakeFfi>() == 24, $"LatencyTakeFfi is {Unsafe.SizeOf<LatencyTakeFfi>()} bytes, Rust's LatencyTake is 24");
        check.Expect(Unsafe.SizeOf<DeviceLocalFfi>() == 32, $"DeviceLocalFfi is {Unsafe.SizeOf<DeviceLocalFfi>()} bytes, Rust's DeviceLocalFfi is 32");
        check.Expect(Unsafe.SizeOf<NativeWindowFfi>() == 16, $"NativeWindowFfi is {Unsafe.SizeOf<NativeWindowFfi>()} bytes, Rust's NativeWindow is 16");
        check.Expect(Unsafe.SizeOf<LargestHeapFfi>() == 24, $"LargestHeapFfi is {Unsafe.SizeOf<LargestHeapFfi>()} bytes, Rust's LargestHeapFfi is 24");
        check.Expect((int)VkStatus.Later == 11, "the status codes end at later, 11");
        check.Expect(OpCount == Enum.GetValues<CX.Rhi.Op>().Length, $"one op counter per recorded op: {OpCount} for {Enum.GetValues<CX.Rhi.Op>().Length}");
        log.Info(check.Ok ? "VkNative.LayoutSelfCheck: passed" : "VkNative.LayoutSelfCheck: FAILED");
    }
}
