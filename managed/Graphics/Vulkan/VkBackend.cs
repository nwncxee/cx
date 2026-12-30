using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>The seam on Vulkan 1.3, as a thin shim over the Rust backend (<c>rust/cx_vk</c>, reached through
/// <see cref="VkNative"/>): Rust owns the instance, the device, VMA, the swapchain, every Vulkan object and the
/// recorder's translation; this class keeps the C# surface Alloy calls, the WhenDone callbacks (by token, see
/// <c>VkBackend.Execute.cs</c>) and the worker threads Rust's worker entry points run on (Rust owns no thread). Made,
/// used and dropped on the thread holding Alloy's context; every call from another thread is refused, except the
/// worker entry points Rust names thread-safe.</summary>
internal sealed unsafe partial class VkBackend : IDevice
{
    /// <summary>The probe's verdict and what it found, once a process: the device summary the crash report and the
    /// knob surface name, and the feature line of the device made last.</summary>
    private sealed class ProbeState
    {
        public string? Refusal;
        public string Summary = "";
        public string ActivePath = "";
        public bool Noted;
    }

    private static readonly ProbeState _probe = new();

    /// <summary>Refusals the shim logs whole before it only counts them; Rust caps its own.</summary>
    private const int LoggedFaults = 16;

    /// <summary>The first reason buffer a refusing create or probe writes into; a longer reason is cut there.</summary>
    private const int WhyCap = 1024;

    /// <summary>Bindless seats a set's sampled and storage-image arrays hold, as the shaders declare them.</summary>
    internal const uint SampledSlots = 48, ImageSlots = 8;

    private IntPtr _dev;
    /// <summary>The Rust device, for a Rust Alloy pass's exports (<c>RustHost.cxrs_alloy_*</c>), which make and
    /// record on it themselves.</summary>
    internal IntPtr Handle => _dev;
    private readonly ExtenderLog _log;
    private readonly int _thread;
    private readonly DeviceFeaturesFfi _feat;
    private readonly string? _meshWhy;
    private int _faults;
    /// <summary>The reason the shim's last refusal gave, whether or not it still reached the log.</summary>
    private string _lastFault = "";
    /// <summary>Rust's refusal count when the shim last refused: a larger count now means Rust refused since, so its
    /// reason is the last one.</summary>
    private ulong _rustFaultsAtShim;
    /// <summary>Rust's refusal count when <see cref="DrainFault"/> last looked: each refusal past it is handed on once.</summary>
    private ulong _rustFaultsDrained;

    public DeviceCaps Caps { get; }

    /// <summary>Why the backend cannot run here, or null when it can. Asked once, from the verdict: the staged
    /// libraries load, shaderc starts, and Rust finds a Vulkan 1.3 device that can present to a window.</summary>
    internal static string? Refusal(ExtenderLog log)
    {
        if (_probe.Refusal == null)
        {
            _probe.Refusal = Probe() ?? "";
            log.Always(_probe.Refusal.Length == 0
                ? "VkBackend: probe PASSED -- a Vulkan 1.3 device can run the backend and present to a window"
                : $"VkBackend: probe REFUSED -- {_probe.Refusal}");
            if (_probe.Refusal.Length == 0) NoteDevice(log);
        }
        return _probe.Refusal.Length == 0 ? null : _probe.Refusal;
    }

    private static string? Probe()
    {
        foreach (string leaf in VulkanToolchain.Libraries)
            if (!VulkanToolchain.Load(leaf)) return "the staged shaderc or VMA library did not load from the install folder";
        if (!VulkanToolchain.Init())
            return VulkanToolchain.Refusal.Length > 0 ? VulkanToolchain.Refusal : "the shader compiler did not start";
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        byte s = cxrs_vk_dev_probe(why, WhyCap, &len);
        return s == 0 ? null : ReasonOf(why, len, s);
    }

    /// <summary>The probed device on the crash report and the knob surface, registered once.</summary>
    private static void NoteDevice(ExtenderLog log)
    {
        _probe.Summary = ProbedDriverSummary;
        if (_probe.Summary.Length > 0) log.Always($"VkBackend: device {_probe.Summary}");
        if (_probe.Noted) return;
        _probe.Noted = true;
        Product.GpuInfo = static () => _probe.Summary.Length > 0 ? _probe.Summary : null;
        KnobSurface.Note(static () => _probe.Summary.Length > 0
            ? $"gpu: {_probe.Summary}" + (_probe.ActivePath.Length > 0 ? $" [{_probe.ActivePath}]" : "")
            : null);
    }

    /// <summary>The reason a refusing call wrote, cut at <see cref="WhyCap"/>, or its status when it wrote none.</summary>
    private static string ReasonOf(byte* why, nuint len, byte status)
    {
        string text = Utf8(why, len < WhyCap ? len : WhyCap);
        return text.Length > 0 ? text : $"the Vulkan backend refused ({(VkStatus)status})";
    }

    /// <summary>The vendor of the device the probe picked, as GL names it (empty before a probe).</summary>
    internal static string ProbedVendor => Text(&cxrs_vk_dev_probed_vendor);

    /// <summary>The name of the device the probe picked (empty before a probe).</summary>
    internal static string ProbedDevice => Text(&cxrs_vk_dev_probed_device);

    /// <summary>The probed device, its driver and version, in one line (empty before a probe).</summary>
    internal static string ProbedDriverSummary => Text(&cxrs_vk_dev_probed_driver);

    /// <summary>What kind of card the probe picked (3 discrete, 2 integrated, 1 virtual, 0 anything else, 255 before a
    /// probe) and how much memory of its own it has.</summary>
    internal static (byte Kind, ulong LocalBytes) ProbedClass
    {
        get
        {
            ulong bytes = 0;
            byte kind = cxrs_vk_dev_probed_class(&bytes);
            return (kind, bytes);
        }
    }

    /// <summary>The backend on the first device that can run it, or null (logged) when none can. <paramref name="capMib"/>
    /// caps device-local memory (0: no cap); <paramref name="oneQueue"/> rides every submit on the graphics queue;
    /// <paramref name="lowLatency"/> sets the initial low-latency pacing state; <paramref name="hostApart"/> takes the CPU's
    /// memory for a heap of its own, as a card with system RAM beside it has; <paramref name="shareScreen"/> asks Windows drivers
    /// never to give the window the screen to itself.</summary>
    public static VkBackend? TryCreate(ExtenderLog log, bool meshShaders = true, bool oneQueue = false, long capMib = 0, bool lowLatency = true,
                                       bool dynBlend = true, bool gpl = true, bool gpuDebug = false, bool hostApart = false,
                                       bool shareScreen = false)
    {
        if (Refusal(log) is string why) { log.Always($"VkBackend: REFUSED -- {why}"); return null; }
        var p = new OpenParamsFfi
        {
            CapMib = capMib,
            MeshShaders = B(meshShaders),
            OneQueue = B(oneQueue),
            LowLatency = B(lowLatency),
            DynBlend = B(dynBlend),
            Gpl = B(gpl),
            GpuDebug = B(gpuDebug),
            HostApart = B(hostApart),
            ShareScreen = B(shareScreen),
        };
        IntPtr dev = IntPtr.Zero;
        byte* late = stackalloc byte[WhyCap];
        nuint len = 0;
        // the pipeline cache file and its sweep live in the shader cache folder; Rust copies the path at open
        byte[] folder = Bytes(ShaderCache.Dir);
        byte s;
        // Rust writes the creation lines (the queues, the cap, the memory priorities) to the process log: they belong
        // in this device's log, as every other line about it does. Only this thread's lines move, since the create
        // logs on the thread that calls it and a worker logging meanwhile must keep the process log.
        bool own = !ReferenceEquals(log, RustHost.ProcessLog);
        ExtenderLog? was = own ? RustHost.RedirectThread(log) : null;
        try
        {
            fixed (byte* f = folder)
            {
                p.PipelineDir = f;
                p.PipelineDirLen = (nuint)folder.Length;
                s = cxrs_vk_dev_create(&p, &dev, late, WhyCap, &len);
            }
        }
        finally
        {
            if (own) RustHost.RedirectThread(was);
        }
        if (s != 0 || dev == IntPtr.Zero)
        {
            log.Always($"VkBackend: REFUSED in Alloy's context -- {ReasonOf(late, len, s)}");
            return null;
        }
        return new VkBackend(log, dev);
    }

    private VkBackend(ExtenderLog log, IntPtr dev)
    {
        _log = log;
        _dev = dev;
        _thread = Environment.CurrentManagedThreadId;
        DeviceCapsFfi c;
        cxrs_vk_dev_caps(dev, &c);
        Caps = new DeviceCaps(c.MaxTextureSize, c.MaxArrayLayers, c.MaxColorAttachments, c.MaxSamples,
                              c.MaxFragmentTextureUnits, c.MaxCombinedTextureUnits, c.MaxStorageBindings, c.MaxVertexStorageBlocks,
                              c.MaxComputeInvocations, c.UniformAlign, c.StorageAlign, c.MaxAniso, c.SubPixelBits);
        DeviceFeaturesFfi f;
        cxrs_vk_dev_features(dev, &f);
        _feat = Adopt(in f);
        _meshWhy = Why(dev, &cxrs_vk_dev_mesh_refusal);
        _probe.ActivePath = ActivePath;
    }

    /// <summary>Takes over what the opened device enabled, and with it the engine block's layout: here, before anything is
    /// translated for this device, so that the texts, the staged bytes and the buffers' sizes follow one answer.</summary>
    internal static DeviceFeaturesFfi Adopt(in DeviceFeaturesFfi f)
    {
        VulkanToolchain.ScalarBlocks = f.ScalarBlocks != 0;
        return f;
    }

    /// <summary>The device enabled <c>scalarBlockLayout</c>.</summary>
    internal bool HasScalarBlocks => _feat.ScalarBlocks != 0;

    private static byte B(bool b) => b ? (byte)1 : (byte)0;

    /// <summary>The paths this device runs, for the GPU info line: each optional one on, off, or unavailable here,
    /// the knobs read as they stand now and the queues as opened (one under <c>OneQueue</c>). Rust writes it.</summary>
    internal string ActivePath => Text(_dev, &cxrs_vk_dev_active_path);

    /// <summary>Every device-local memory type is also host-visible: an integrated GPU, whose one heap is system RAM.</summary>
    internal bool UnifiedMemory => _feat.UnifiedMemory != 0;

    /// <summary>All memory the CPU can see is on the device's own heaps, so a readback takes its room from the heap the
    /// textures fill. Not the same as <see cref="UnifiedMemory"/>: a type only the GPU sees may sit on that one heap too.</summary>
    internal bool HostSharesDevice => _feat.HostSharesDevice != 0;

    /// <summary>The by-feature line the window after a loading lift closes with: each feature's pipelines built under
    /// the hold and on the frame since it lifted.</summary>
    internal string FeatureLine => Text(_dev, &cxrs_vk_dev_feature_line);

    /// <summary>Context loss or shutdown, in the one order that frees nothing in use: the pipeline cache saved, the
    /// device closed (Rust refuses new worker calls, waits for running ones and the GPU, and completes every WhenDone
    /// token), the workers joined, the completions drained here and run, any token Rust never took told it never ran,
    /// and only then the device freed.</summary>
    internal void Dispose()
    {
        if (_dev == IntPtr.Zero || !OnThread("Dispose")) return;
        SavePipelineCache(wait: true);
        cxrs_vk_dev_close(_dev);
        StopWorkers();
        DrainWhenDone();
        RefuseLiveTokens();
        uint undrained = 0;
        byte s = cxrs_vk_dev_destroy(_dev, &undrained);
        if (s != 0)
        {
            _log.Always($"VkBackend: the device was NOT freed ({(VkStatus)s}) -- it stays open");
            return;
        }
        _dev = IntPtr.Zero;
        if (undrained > 0)
            _log.Always($"VkBackend: {undrained} WhenDone token(s) were completed after the last drain and never handed back");
        _log.Info("VkBackend: disposed -- the device and every object on it");
    }

    /// <summary>True on the thread that made the device: the one every call but a worker entry point must come from.</summary>
    internal bool OnOwnThread => Environment.CurrentManagedThreadId == _thread;

    private bool OnThread(string what)
        => Environment.CurrentManagedThreadId == _thread
        || Fault($"{what} on thread {Environment.CurrentManagedThreadId}; the device belongs to thread {_thread}");

    /// <summary>A refusal the shim makes itself (Rust logs and counts its own): logged up to
    /// <see cref="LoggedFaults"/> times, then only counted.</summary>
    private bool Fault(string why)
    {
        _lastFault = why;
        _rustFaultsAtShim = _dev == IntPtr.Zero ? 0 : cxrs_vk_dev_faults(_dev);
        if (++_faults <= LoggedFaults)
            _log.Always($"VkBackend: REFUSED {why}" + (_faults == LoggedFaults ? " -- further refusals are only counted" : ""));
        return false;
    }

    /// <summary>Whether a Rust call answered <see cref="VkStatus.Ok"/>. A refusal is Rust's to count and to write to
    /// the process log; on the device's own thread the shim also hands each new one, once, to this device's log when
    /// that is another log (a self-check's tap), up to <see cref="LoggedFaults"/> as Rust logs them.</summary>
    private bool Ok(byte status)
    {
        if (status == (byte)VkStatus.Ok) return true;
        if (_dev != IntPtr.Zero && OnOwnThread) DrainFault();
        return false;
    }

    /// <summary>A call Rust made for another part of the shim was refused: its line is handed on as <see cref="Ok"/> does.</summary>
    internal void SayRefusals() { if (_dev != IntPtr.Zero && OnOwnThread) DrainFault(); }

    /// <summary>Rust's newest refusal into <see cref="_log"/>, once per refusal: skipped when Rust's own line went to
    /// that log already, and past the ones Rust logs.</summary>
    private void DrainFault()
    {
        ulong n = cxrs_vk_dev_faults(_dev);
        if (n <= _rustFaultsDrained) return;
        _rustFaultsDrained = n;
        if (n > LoggedFaults || ReferenceEquals(_log, RustHost.ProcessLog)) return;
        _log.Always($"VkBackend: REFUSED {Text(_dev, &cxrs_vk_dev_last_fault)}");
    }

    /// <summary>Refusals so far, the shim's and Rust's.</summary>
    internal int Faults => _faults + (int)Math.Min(cxrs_vk_dev_faults(_dev), int.MaxValue);

    /// <summary>The reason the last refusal gave, the shim's or Rust's, whichever came last.</summary>
    internal string LastFault => cxrs_vk_dev_faults(_dev) > _rustFaultsAtShim ? Text(_dev, &cxrs_vk_dev_last_fault) : _lastFault;

    /// <summary>The last refusal was for want of room on every heap: its reason carries <see cref="NoRoomTag"/>.</summary>
    internal bool LastRefusalWasRoom => cxrs_vk_dev_faults(_dev) > _rustFaultsAtShim && cxrs_vk_dev_last_refusal_was_room(_dev) != 0;

    /// <summary>The log this device writes to: what an owner says about one of its allocations goes beside it.</summary>
    internal ExtenderLog Log => _log;

    /// <summary>Whether the device offers the extension <paramref name="name"/> (NUL-terminated or not).</summary>
    internal bool Offers(ReadOnlySpan<byte> name)
    {
        if (name.Length > 0 && name[^1] == 0) name = name[..^1];
        fixed (byte* p = name) return cxrs_vk_dev_offers(_dev, p, (nuint)name.Length) != 0;
    }

    internal bool HasDepthClamp => _feat.DepthClamp != 0;
    internal bool WaveOps => _feat.WaveOps != 0;
    internal bool Fp16 => _feat.Fp16 != 0;
    internal bool MemoryBudget => _feat.MemoryBudget != 0;
    internal bool HasAsync => _feat.HasAsync != 0;
    internal bool HasTransfer => Fake?.Heap is { } h ? h.HasTransfer : _feat.HasTransfer != 0;
    internal bool MeshShaders => _feat.MeshShaders != 0;

    /// <summary>Descriptors the bindless array holds: an index at or past it samples slot 0, the zero texel, rather than one
    /// the host never wrote. A specialization constant of every stage, so the text, and the module cached from it, is the same
    /// on every device.</summary>
    internal uint BindlessCap => Math.Max(cxrs_vk_dev_bindless_cap(_dev), 1u);

    /// <summary>Why mesh shaders sit out on this device, or null when they run.</summary>
    internal string? MeshRefusal => _meshWhy;

    internal int UniformAlign => Caps.UniformAlign;

    /// <summary>The name of the last pass the GPU began, from the breadcrumb a lost device leaves.</summary>
    internal string LastGpuCrumb => Text(_dev, &cxrs_vk_dev_last_gpu_crumb);

    /// <summary>The frame is under the loading hold: the prewarm runs, and the pipeline tally counts it apart.</summary>
    internal bool UnderHold
    {
        get => cxrs_vk_dev_under_hold(_dev) != 0;
        set => cxrs_vk_dev_set_under_hold(_dev, B(value));
    }

    /// <summary>Pipeline builds the workers still have to do.</summary>
    internal uint BuildsQueued => cxrs_vk_pipe_jobs_pending(_dev);

    /// <summary>The GLSL the backend compiles: GL's vertex index under Vulkan's name.</summary>
    internal static string Translate(string glsl) => glsl.Replace("gl_VertexID", "gl_VertexIndex", StringComparison.Ordinal);
}
