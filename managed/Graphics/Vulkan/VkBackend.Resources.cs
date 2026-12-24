using System;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>Resources: buffers, images, samplers, shaders, vertex layouts and pipelines, each made by Rust and named
/// here by its Rhi id. An image or buffer Rust refuses for want of heap room asks <see cref="Residents"/> for
/// room and tries again (the no-room protocol), then once more with leave to spill to system RAM.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Evictions one create asks for before its last try: a table that keeps answering true without freeing
    /// enough cannot spin the frame forever.</summary>
    private const int MaxEvictions = 64;

    /// <summary>What gives this device room on demand and takes a turn at every frame's end: the texture table.</summary>
    internal interface IResidents
    {
        /// <summary>Free idle allocations worth about <paramref name="bytes"/> now; false when nothing was idle.</summary>
        bool Evict(long bytes);

        /// <summary>A frame ended: whatever waits for room tries again. Allocates nothing while nothing waits.</summary>
        void FrameEnd();
    }

    /// <summary>The table that lends this device room: asked to evict when a create is refused for want of it.</summary>
    internal IResidents? Residents;

    /// <summary>Whether a create refused with id 0 should try again: true after <see cref="Residents"/> freed something
    /// for it, or once (setting <paramref name="lastTry"/>) when nothing more frees, so the overflow policy may spill.</summary>
    private bool TryAgain(long bytes, ref int evictions, ref bool lastTry)
        => (Fake?.Heap is { } h ? h.NoRoom : cxrs_vk_dev_last_refusal_was_room(_dev) != 0) && MakeRoom(bytes, ref evictions, ref lastTry);

    /// <summary>The no-room protocol's step for a create already refused for room (a Rust pass answered so): ask
    /// <see cref="Residents"/> for the room Rust wants (or <paramref name="bytes"/>), or set
    /// <paramref name="lastTry"/> when nothing more frees, or when Rust's figure, below 0, says that an eviction makes the
    /// refused resource no room. False once the last try was spent.</summary>
    internal bool MakeRoom(long bytes, ref int evictions, ref bool lastTry)
    {
        if (lastTry) return false;
        long wanted = Fake?.Heap?.Wanted ?? cxrs_vk_res_evict_wanted(_dev);
        if (wanted >= 0 && evictions++ < MaxEvictions && Residents != null && Residents.Evict(wanted > 0 ? wanted : bytes)) return true;
        lastTry = true;
        return true;
    }

    /// <summary>A buffer. One the CPU reads back never asks for an eviction, which itself reads back through one. One the
    /// CPU writes has the idle textures make room only where it shares its heap with them.</summary>
    public BufferId CreateBuffer(in BufferDesc d)
    {
        if (!OnThread("CreateBuffer")) return default;
        if (Fake != null) return new BufferId(Fake.Make(d.Label));
        var f = new BufferDescFfi { Bytes = d.Bytes, Usage = (byte)d.Use, Memory = (byte)d.Memory };
        byte[] label = Bytes(d.Label);
        uint id;
        int evictions = 0;
        bool lastTry = d.Memory == MemoryKind.Readback;
        fixed (byte* l = label)
            do id = cxrs_vk_buf_create(_dev, &f, l, (nuint)label.Length, B(lastTry));
            while (id == 0 && TryAgain(d.Bytes, ref evictions, ref lastTry));
        return new BufferId(id);
    }

    /// <summary>A readback buffer of <paramref name="want"/> bytes to copy into, or the largest of its halves down to
    /// <paramref name="least"/> that has room, and the bytes it holds; null, without a log line, when none has.</summary>
    internal BufferId CreateReadback(long want, long least, string label, out long bytes)
    {
        bytes = 0;
        if (!OnThread("CreateReadback")) return default;
        if (Fake != null) return Fake.Heap is { } h ? new BufferId(h.Readback(want, least, out bytes)) : default;
        byte[] l = Bytes(label);
        long got = 0;
        uint id;
        fixed (byte* p = l) id = cxrs_vk_buf_create_readback(_dev, want, least, p, (nuint)l.Length, &got);
        bytes = got;
        return new BufferId(id);
    }

    /// <summary>Rows of <paramref name="rowBytes"/> the next piece of a readback takes of an image level's
    /// <paramref name="rowsLeft"/>, with <paramref name="room"/> bytes left in the buffer.</summary>
    internal static int ReadbackRows(long rowBytes, int rowsLeft, long room) => cxrs_vk_buf_readback_rows(rowBytes, rowsLeft, room);

    public ImageId CreateImage(in ImageDesc d)
    {
        if (!OnThread("CreateImage")) return default;
        if (Fake != null) return new ImageId(Fake.Heap is { } heap ? HeapImage(heap, in d) : Fake.Make(d.Label));
        ImageDescFfi f = Ffi(d);
        byte[] label = Bytes(d.Label), alias = Bytes(d.Alias);
        long bytes = ImageBytes(d);
        uint id;
        int evictions = 0;
        bool lastTry = false;
        fixed (byte* l = label) fixed (byte* a = alias)
            do id = cxrs_vk_img_create(_dev, &f, l, (nuint)label.Length, a, (nuint)alias.Length, B(lastTry));
            while (id == 0 && TryAgain(bytes, ref evictions, ref lastTry));
        return new ImageId(id);
    }

    private uint HeapImage(Heap heap, in ImageDesc d)
    {
        uint id;
        int evictions = 0;
        bool lastTry = false;
        do id = heap.Create(in d, lastTry);
        while (id == 0 && TryAgain(ImageBytes(d), ref evictions, ref lastTry));
        return id;
    }

    private static ImageDescFfi Ffi(in ImageDesc d) => new()
    {
        Kind = (byte)d.Kind, Fmt = (byte)d.Fmt, Usage = (ushort)d.Use,
        W = d.W, H = d.H, D = d.D, Mips = d.Mips, Layers = d.Layers, Samples = d.Samples,
    };

    /// <summary>What <paramref name="i"/> was made as, read back from Rust; false for a dead or foreign id. The shape
    /// only: the label is empty and the alias null, so a per-frame caller allocates nothing (<see cref="NamesOf"/>
    /// reads them).</summary>
    internal bool DescOf(ImageId i, out ImageDesc d)
    {
        d = default;
        if (i.IsNull) return false;
        ImageDescFfi f;
        byte aliased;
        if (cxrs_vk_img_desc(_dev, i.Value, &f, null, 0, null, null, 0, null, &aliased) != 0) return false;
        d = new ImageDesc((ImageKind)f.Kind, (Format)f.Fmt, f.W, f.H, f.D, f.Mips, f.Layers, f.Samples, (ImageUse)f.Usage, "");
        return true;
    }

    /// <summary>The label <paramref name="i"/> was made with and its alias group's name (null for an image with its
    /// own memory); null for a dead or foreign id. Cold: it allocates the strings.</summary>
    internal (string Label, string? Alias)? NamesOf(ImageId i)
    {
        if (i.IsNull) return null;
        const int cap = 256;
        byte* label = stackalloc byte[cap];
        byte* alias = stackalloc byte[cap];
        ImageDescFfi f;
        nuint labelLen = 0, aliasLen = 0;
        byte aliased;
        if (cxrs_vk_img_desc(_dev, i.Value, &f, label, cap, &labelLen, alias, cap, &aliasLen, &aliased) != 0) return null;
        return (Utf8(label, Math.Min(labelLen, cap)), aliased != 0 ? Utf8(alias, Math.Min(aliasLen, cap)) : null);
    }

    /// <summary>Why the device cannot make <paramref name="f"/> reached every way <paramref name="use"/> names, bar
    /// the format features <paramref name="unneeded"/> excuses (Vulkan's bits); null when it can.</summary>
    internal string? FormatMissing(Format f, ImageUse use, uint unneeded = 0)
    {
        byte* buf = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_img_format_missing(_dev, (byte)f, (ushort)use, unneeded, buf, WhyCap, &len) == 0
            ? null : ReasonOf(buf, len, (byte)VkStatus.Unsupported);
    }

    public SamplerId CreateSampler(in SamplerDesc d)
    {
        if (!OnThread("CreateSampler")) return default;
        if (Fake != null) return new SamplerId(Fake.Make(FakeName(in d)));
        SamplerDescFfi f = Ffi(in d);
        return new SamplerId(cxrs_vk_smp_create(_dev, &f));
    }

    internal static SamplerDescFfi Ffi(in SamplerDesc d) => new()
    {
        Min = (byte)d.Min, Mag = (byte)d.Mag, Mip = (byte)d.Mip, Wrap = (byte)d.Wrap,
        Compare = d.Compare is CompareOp c ? (byte)c : SamplerUnset,
        WrapT = d.WrapT is Wrap t ? (byte)t : SamplerUnset,
        Aniso = d.Aniso, LodBias = d.LodBias,
    };

    /// <summary>A shader from GLSL: translated, compiled by shaderc (the cache first), and made a module.</summary>
    public ShaderId CreateShader(in ShaderDesc d)
    {
        if (!OnThread("CreateShader")) return default;
        byte[]? spirv = VulkanToolchain.Compile(Translate(d.Source), d.Label, d.Stage, out string error);
        if (spirv == null) { Fault($"shader {d.Label}: shaderc refused it -- {error}"); return default; }
        return CreateShader(d.Stage, spirv, d.Label);
    }

    /// <summary>A shader from SPIR-V already compiled (a worker's, or the disk cache's).</summary>
    internal ShaderId CreateShader(ShaderStage stage, byte[] spirv, string label)
    {
        if (!OnThread("CreateShader")) return default;
        byte[] l = Bytes(label);
        fixed (byte* s = spirv) fixed (byte* lp = l)
            return new ShaderId(cxrs_vk_shd_create_spirv(_dev, s, (nuint)spirv.Length, (byte)stage, lp, (nuint)l.Length));
    }

    /// <summary>A compute pipeline from GLSL: translated, compiled, and built.</summary>
    internal PipelineId CreateCompute(string src, string label)
    {
        if (!OnThread("CreateCompute")) return default;
        byte[]? spirv = VulkanToolchain.Compile(Translate(src), label, ShaderStage.Compute, out string error);
        if (spirv == null) { Fault($"compute {label}: shaderc refused it -- {error}"); return default; }
        return CreateCompute(spirv, label);
    }

    /// <summary>A compute pipeline from SPIR-V; one the warm-up built ahead is taken as is.</summary>
    internal PipelineId CreateCompute(byte[] spirv, string label)
    {
        if (!OnThread("CreateCompute")) return default;
        if (Fake != null) return new PipelineId(Fake.Make(label));
        byte[] l = Bytes(label);
        fixed (byte* s = spirv) fixed (byte* lp = l)
            return new PipelineId(cxrs_vk_pipe_create_compute_spirv(_dev, s, (nuint)spirv.Length, lp, (nuint)l.Length));
    }

    /// <summary>A vertex layout: one interleaved per-vertex stream.</summary>
    internal VertexLayoutId CreateVertexLayout(in VertexLayoutDesc d)
    {
        if (!OnThread("CreateVertexLayout")) return default;
        if (Fake != null) return new VertexLayoutId(Fake.Make(d.Label));
        VertexAttrib[] a = d.Attribs ?? [];
        Span<VertexAttribFfi> f = a.Length <= 16 ? stackalloc VertexAttribFfi[a.Length] : new VertexAttribFfi[a.Length];
        for (int i = 0; i < a.Length; i++)
            f[i] = new VertexAttribFfi { Location = a[i].Location, Components = a[i].Components, Vtype = (byte)a[i].Type, Offset = a[i].Offset };
        fixed (VertexAttribFfi* p = f)
        {
            uint id = cxrs_vk_vtx_create(_dev, d.Stride, p, (nuint)f.Length);
            if (id == 0 && a.Length > 0) Fault($"vertex layout {d.Label}: refused");
            return new VertexLayoutId(id);
        }
    }

    public PipelineId CreatePipeline(in PipelineDesc d)
    {
        if (!OnThread("CreatePipeline")) return default;
        if (Fake != null) return new PipelineId(Fake.Make(d.Label));
        PipelineDescFfi f = Ffi(d);
        byte[] l = Bytes(d.Label ?? "pipeline");
        uint id;
        fixed (byte* lp = l) id = cxrs_vk_pipe_create(_dev, &f, lp, (nuint)l.Length);
        WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
        return new PipelineId(id);
    }

    /// <summary><see cref="CreatePipeline"/>, answering as <see cref="CreatePipelineAsync"/> does: false when the refusal
    /// stands, true with a null <paramref name="made"/> for one the device tries again, which is asked for at the next
    /// need and not kept.</summary>
    internal bool TryCreatePipeline(in PipelineDesc d, out PipelineId made)
    {
        made = CreatePipeline(in d);
        return !made.IsNull || CreatePipelineAsync(in d, out made);
    }

    /// <summary>Request a graphics pipeline on the link worker without stalling the frame thread. False when its refusal
    /// stands; true with <paramref name="ready"/> set once built, or <c>default</c> while it is still linking or a
    /// refused one waits to be tried again.</summary>
    internal bool CreatePipelineAsync(in PipelineDesc d, out PipelineId ready)
    {
        ready = default;
        if (!OnThread("CreatePipelineAsync")) return false;
        if (Fake != null) { ready = new PipelineId(Fake.Make(d.Label)); return true; }
        PipelineDescFfi f = Ffi(d);
        byte[] l = Bytes(d.Label ?? "pipeline");
        uint id = 0;
        byte s;
        fixed (byte* lp = l) s = cxrs_vk_pipe_create_async(_dev, &f, lp, (nuint)l.Length, &id);
        if (s == (byte)VkStatus.NotYet) { WakeLinker(); return true; }
        if (!Ok(s)) return false;
        ready = new PipelineId(id);
        return true;
    }

    private static PipelineDescFfi Ffi(in PipelineDesc d)
    {
        var f = new PipelineDescFfi
        {
            Vs = d.Vs.Value, Gs = d.Gs.Value, Fs = d.Fs.Value, Cs = d.Cs.Value, Ts = d.Ts.Value, Ms = d.Ms.Value,
            Layout = d.Layout.Value,
            Topo = (byte)d.Topo,
            Raster = new RasterStateFfi
            {
                Cull = (byte)d.Raster.Cull, FrontCw = B(d.Raster.FrontCw), DepthBias = B(d.Raster.DepthBias),
                DepthClamp = B(d.Raster.DepthClamp),
            },
            Depth = new DepthStateFfi { Test = B(d.Depth.Test), Write = B(d.Depth.Write), Compare = (byte)d.Depth.Compare },
            AlphaToCoverage = B(d.AlphaToCoverage),
            Prewarmed = B(d.Prewarmed),
        };
        for (int i = 0; i < RenderPassDesc.MaxColors; i++)
        {
            AttachmentBlend b = d.Blend[i];
            f.Blend[i] = new AttachmentBlendFfi
            {
                Enable = B(b.Enable), SrcRgb = (byte)b.SrcRgb, DstRgb = (byte)b.DstRgb, SrcA = (byte)b.SrcA,
                DstA = (byte)b.DstA, Op = (byte)b.Op, Masked = (byte)b.Masked,
            };
            f.Targets.Colors[i] = (byte)d.Targets.Colors[i];
        }
        f.Targets.ColorCount = d.Targets.ColorCount;
        f.Targets.Depth = (byte)d.Targets.Depth;
        f.Targets.Samples = d.Targets.Samples;
        return f;
    }

    public void Destroy(BufferId b) { Fake?.Heap?.Free(b.Value); if (!b.IsNull && Fake == null && OnThread("Destroy")) cxrs_vk_buf_destroy(_dev, b.Value); }

    public void Destroy(ImageId i)
    {
        if (!i.IsNull) Fake?.Heap?.Destroy(i.Value);
        if (i.IsNull || Fake != null || !OnThread("Destroy")) return;
        cxrs_vk_img_destroy(_dev, i.Value);
    }

    public void Destroy(SamplerId s) { if (!s.IsNull && Fake == null && OnThread("Destroy")) cxrs_vk_smp_destroy(_dev, s.Value); }
    public void Destroy(ShaderId s) { if (!s.IsNull && Fake == null && OnThread("Destroy")) cxrs_vk_shd_destroy(_dev, s.Value); }
    public void Destroy(PipelineId p) { if (!p.IsNull && Fake == null && OnThread("Destroy")) cxrs_vk_pipe_destroy(_dev, p.Value); }

    /// <summary>Free <paramref name="i"/> and its bindless seat <paramref name="h"/> now, not after the frames in
    /// flight: for an image the GPU has never been handed.</summary>
    internal void DestroyNow(ImageId i, BindlessHandle h)
    {
        if (i.IsNull || !OnThread("DestroyNow")) return;
        if (Fake?.Heap is { } heap) { heap.DestroyNow(i.Value, (uint)h.Value); return; }
        cxrs_vk_img_destroy_now(_dev, i.Value, h.Value);
    }

    /// <summary>Copy <paramref name="bytes"/> -- one mip of one layer, tightly packed -- into the image.</summary>
    internal bool Upload(ImageId i, int mip, int layer, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("Upload")) return false;
        if (Fake != null) return Fake.Heap?.Upload(i.Value, mip, bytes) ?? true;
        fixed (byte* p = bytes) return Ok(cxrs_vk_img_upload(_dev, i.Value, mip, layer, p, (nuint)bytes.Length));
    }

    internal bool Upload(BufferId b, long offset, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("Upload")) return false;
        if (Fake != null) return true;
        fixed (byte* p = bytes) return Ok(cxrs_vk_buf_upload(_dev, b.Value, offset, p, (nuint)bytes.Length));
    }

    /// <summary>Copy a <paramref name="w"/> x <paramref name="h"/> region of mip 0 at (<paramref name="x"/>,
    /// <paramref name="y"/>), rows <paramref name="rowTexels"/> texels apart in <paramref name="bytes"/>.</summary>
    internal bool UploadRegion(ImageId i, int layer, int x, int y, int w, int h, int rowTexels, ReadOnlySpan<byte> bytes)
    {
        if (!OnThread("UploadRegion")) return false;
        fixed (byte* p = bytes)
            return Ok(cxrs_vk_img_upload_region(_dev, i.Value, layer, x, y, w, h, rowTexels, p, (nuint)bytes.Length));
    }

    internal void GenerateMips(ImageId i)
    {
        if (Fake?.Heap is { } heap) { heap.GenerateMips(i.Value); return; }
        if (OnThread("GenerateMips")) cxrs_vk_img_generate_mips(_dev, i.Value);
    }

    /// <summary>A bindless seat for <paramref name="i"/> sampled through <paramref name="s"/>; null when refused.</summary>
    internal BindlessHandle Bindless(ImageId i, SamplerId s)
        => Fake?.Heap is { } heap ? new BindlessHandle(heap.Bind(i.Value, s.Value)) : OnThread("Bindless") ? new BindlessHandle(cxrs_vk_img_bindless(_dev, i.Value, s.Value)) : default;

    internal void Unbind(BindlessHandle h)
    {
        if (h.Value != 0 && Fake?.Heap is { } heap) { heap.Unbind((uint)h.Value); return; }
        if (h.Value != 0 && OnThread("Unbind")) cxrs_vk_img_unbind(_dev, h.Value);
    }

    /// <summary>Bytes one mip of one layer holds tightly packed: block rows for a compressed format.</summary>
    internal static long LevelBytes(in ImageDesc d, int mip)
    {
        int w = Math.Max(d.W >> mip, 1), h = Math.Max(d.H >> mip, 1), z = d.Kind == ImageKind.Tex3D ? Math.Max(d.D >> mip, 1) : 1;
        if (d.Fmt.IsCompressed()) return (long)((w + 3) / 4) * ((h + 3) / 4) * d.Fmt.BlockBytes();
        return (long)w * h * z * TexelBytes(d.Fmt);
    }

    private static int TexelBytes(Format f) => f switch
    {
        Format.R8 or Format.R8Ui => 1,
        Format.Rg8 or Format.R16F or Format.D16 => 2,
        Format.Rg16F or Format.R32F or Format.R32Ui or Format.Rgba8 or Format.Rgba8Srgb or Format.Bgra8 or Format.R11G11B10F
            or Format.D24 or Format.D24S8 or Format.D32F => 4,
        Format.Rgba16F or Format.Rg32F or Format.Rg32Ui or Format.D32FS8 => 8,
        _ => 16,
    };

    /// <summary>Bytes the whole image takes on the device: every mip, layer and sample.</summary>
    internal static long ImageBytes(in ImageDesc d)
        => RustHost.P16VkImageBytes((byte)d.Kind, (byte)d.Fmt, d.W, d.H, d.D, d.Mips, d.Layers, d.Samples);

    /// <summary>Shader modules alive on the device.</summary>
    internal int LiveShaders => (int)cxrs_vk_shd_live(_dev);

    /// <summary>Whether graphics pipelines link from libraries; setting it is refused where the device cannot.</summary>
    internal bool Libraries
    {
        get => cxrs_vk_pipe_libraries(_dev) != 0;
        set { cxrs_vk_pipe_set_libraries(_dev, B(value)); _probe.ActivePath = ActivePath; }
    }

    /// <summary>The open line's words for the pipeline path the device took.</summary>
    internal static string PipelinePathLine(bool libraries)
    {
        byte* buf = stackalloc byte[256];
        nuint len = cxrs_vk_pipe_path_line(B(libraries), buf, 256);
        return Utf8(buf, len < 256 ? len : 256);
    }

    /// <summary>Whether blend is dynamic state; setting it is refused where the device cannot.</summary>
    internal bool DynamicBlend
    {
        get => cxrs_vk_pipe_dynamic_blend(_dev) != 0;
        set { cxrs_vk_pipe_set_dynamic_blend(_dev, B(value)); _probe.ActivePath = ActivePath; }
    }

    /// <summary>The open line's words for the blend path the device took.</summary>
    internal static string BlendPathLine(bool dynamic)
        => dynamic ? "blend is dynamic state, one pipeline for every blend mode" : "blend is baked into each pipeline";

    /// <summary>Whether pipelines are built with the diagnostic view on.</summary>
    internal bool ShaderViz { set { cxrs_vk_pipe_set_shader_viz(_dev, B(value)); WakeLinkerIfQueued(); } }

    /// <summary>Whether <paramref name="p"/> runs its optimised link yet.</summary>
    internal bool Optimised(PipelineId p) => cxrs_vk_pipe_optimised(_dev, p.Value) != 0;

    /// <summary>Pipeline libraries alive on the device.</summary>
    internal int LibrariesAlive => cxrs_vk_pipe_libraries_alive(_dev);

    /// <summary>Libraries <paramref name="p"/> holds a share of.</summary>
    internal int LibrariesHeldBy(PipelineId p) => cxrs_vk_pipe_libraries_held_by(_dev, p.Value);

    /// <summary>Swap every optimised link the worker finished in for its fast-linked pipeline.</summary>
    internal void SwapOptimised()
    {
        if (!OnThread("SwapOptimised")) return;
        cxrs_vk_pipe_swap_optimised(_dev);
        WakeLinkerIfQueued();
    }

    /// <summary>End the frame's transient-alias frame: aliased images may reuse one another's memory from here.</summary>
    internal void EndAliasFrame() { if (OnThread("EndAliasFrame")) cxrs_vk_dev_end_alias_frame(_dev); }
}
