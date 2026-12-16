using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;
using Vortice.ShaderCompiler;
using Vortice.Vulkan;
using static Vortice.Vulkan.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>The seam on Vulkan 1.3: one instance, one device matched to GL's by UUID, one queue, VMA, and the game
/// window's swapchain. Every image is Vulkan's alone: the frame lands in <see cref="Screen()"/>, the window's own
/// image, which <see cref="Present"/> puts on the window, and GL never touches it. Made, used and dropped on the thread holding
/// Alloy's context.</summary>
internal sealed unsafe partial class VkBackend : IDevice
{
    /// <summary>One image, a VMA allocation. <see cref="Layout"/> is the layout the last recorded barrier left it in,
    /// across submits.</summary>
    private sealed class VkImg
    {
        public VkImage Image;
        public VmaAllocation Alloc;
        public VkImageView View;
        /// <summary>One view per mip, made the first time a mip is bound alone (a storage write down a chain).</summary>
        public VkImageView[]? MipViews;
        /// <summary>One single-layer 2D view per layer of an array or cube array, made the first time that layer is
        /// attached alone (the caster bake's per-layer clear).</summary>
        public VkImageView[]? LayerViews;
        public ImageDesc Desc;
        public VkImageLayout Layout;
        /// <summary>Row 0 is the window's top: a screen image, which a draw reaches through a flipped viewport.</summary>
        public bool TopDown;
        /// <summary>Times it moved back to device memory from system RAM, each time with its contents started over.</summary>
        public int Moves;
        /// <summary>The swapchain's own image: its memory is the window's, and only its view is ours to free.</summary>
        public bool Window;
        /// <summary>The recording that last noted this image's layout for its undo (<see cref="Remember"/>).</summary>
        public long UndoAt = -1;
        /// <summary>A command wrote it since its last barrier: the next use in the same layout still waits on one.</summary>
        public bool Written;
        /// <summary>The async recording that last reached it.</summary>
        public long AsyncRec = -1;
        /// <summary>Its queued barrier's place in the batch numbered <see cref="BarBatch"/>.</summary>
        public int BarAt;
        public long BarBatch = -1;
        /// <summary>The alias group whose allocation it is bound into; null for an image with memory of its own.</summary>
        public AliasGroup? Group;
        /// <summary>Member id inside <see cref="Group"/>'s verified Rust state; 0 for non-aliased images.</summary>
        public uint AliasMemberId;
        /// <summary>The alias allocation it is bound into: its group's own, or one the group moved off while this
        /// frame was using it.</summary>
        public VmaAllocation Home;
        /// <summary>The transfer-queue timeline value of the last async copy into this image; 0 when none.</summary>
        public long TransferAt;
    }

    private sealed class VkBuf(VkBuffer buffer, VmaAllocation alloc, BufferDesc desc)
    {
        public readonly VkBuffer Buffer = buffer;
        public readonly VmaAllocation Alloc = alloc;
        public readonly BufferDesc Desc = desc;
        /// <summary>Dense handle-table slot index used by the verified Rust buffer epoch tracker.</summary>
        public uint Slot;
        /// <summary><see cref="Op.UpdateBuffer"/> bytes and calls into it since the last take.</summary>
        public long UpBytes;
        public int UpCalls;
        /// <summary>Disjoint-update run sequence and high-water end offset for coalescing consecutive updates.</summary>
        public long UpRunId;
        public long UpRunMaxEnd;
    }
    private readonly record struct VkShader(VkShaderModule Module, ShaderStage Stage, uint WritableStorageMask = uint.MaxValue);
    /// <summary>A pipeline id: the compiled pipeline it names, and the depth, raster and (when <see cref="BlendDyn"/>)
    /// blend its desc named, which a bind restates dynamically.</summary>
    private readonly record struct VkPipe(PipeObj Obj, bool Compute, DepthState Depth, RasterState Raster,
                                          bool BlendDyn = false, BlendSet Blend = default, int Colors = 0, Format Color0 = Format.Unknown,
                                          uint WritableStorageMask = uint.MaxValue);
    /// <summary>Union of writable set-0 storage buffer slot bits across every non-compute shader created on this device.</summary>
    private uint _gfxEverWritesStorageMask;

    /// <summary>One submit's recording resources, reused once the timeline passes <see cref="Done"/>: the value its
    /// last submit signalled. <see cref="Index"/> is its place in the list and its timestamp pair.</summary>
    private sealed class Slot(int index)
    {
        public readonly int Index = index;
        public VkCommandBuffer Cmd;
        /// <summary>Its last submit wrote a timestamp pair, read when the slot is next taken.</summary>
        public bool Timed;
        /// <summary>Host-visible staging an update too large to record inline is copied through; reused from
        /// <see cref="StageUsed"/> 0 once the slot's submit has finished, grown when one submit outgrows it.</summary>
        public VkBuffer Stage;
        public VmaAllocation StageAlloc;
        public ulong StageBytes, StageUsed;
    }

    /// <summary>Why this machine cannot run the backend, asked once: null until asked, "" when it can.</summary>
    private sealed class ProbeState
    {
        public string? Refusal;
        public bool LoaderUp;
        /// <summary>The device the last <see cref="Open"/> chose: its PCI vendor id and name.</summary>
        public uint VendorId;
        public string Device = "";
        public string DriverSummary = "";
        public string ActivePath = "";
        /// <summary>The last <see cref="Open"/> enabled VK_EXT_debug_utils on its instance.</summary>
        public bool DebugUtils;
        public bool NoteRegistered;
        public VkPhysicalDevice ExtPhys;
        public HashSet<string>? ExtSet;
    }

    /// <summary>The chosen device's vendor, as GL names it -- what an engine with no GL context is told it runs on.</summary>
    internal static string ProbedVendor => _probe.VendorId switch
    {
        0x10DE => "NVIDIA Corporation", 0x1002 => "AMD", 0x8086 => "Intel", 0 => "",
        uint id => $"Vulkan vendor 0x{id:x4}",
    };

    /// <summary>The chosen device's name, empty before a probe.</summary>
    internal static string ProbedDevice => _probe.Device;

    /// <summary>Compact GPU + driver fingerprint from <c>VK_KHR_driver_properties</c> (Vulkan 1.2 core), empty before probe.</summary>
    internal static string ProbedDriverSummary => _probe.DriverSummary;

    private static readonly ProbeState _probe = new();
    private static readonly bool Win = OperatingSystem.IsWindows();

    /// <summary>The floor: dynamic rendering and synchronization2 are core, and it fixes the SPIR-V target.</summary>
    private static readonly VkVersion ApiFloor = VkVersion.Version_1_3;
    private const int LoggedFaults = 16;
    /// <summary>Frames the CPU runs ahead of the GPU before a present waits, as a GL driver queues them; one missed
    /// vblank then costs no frame. Counted per frame, whatever number of submits a frame makes.</summary>
    private const int FramesInFlight = 2;
    /// <summary>Recording slots at most: a frame's submits times the frames in flight, with room to spare. A submit that
    /// finds every one still running waits on the oldest.</summary>
    private const int MaxSlots = 16;
    /// <summary>Distinct descriptor sets one pool holds before it is retired for a fresh one.</summary>
    private const uint SetsPerPool = 4096;
    /// <summary>The one set's shape: each kind of binding, its count, at its <see cref="VulkanToolchain"/> base.
    /// The buffer counts ARE the slot tables' budgets rather than a second opinion on them, so a point the GLSL
    /// may declare always has a descriptor to land in.</summary>
    internal const uint SampledSlots = 48, ImageSlots = 8;
    private const uint UniformSlots = CX.Alloy.UboSlots.Budget, StorageSlots = CX.Alloy.SsboSlots.Budget;
    private const ulong WaitTimeoutNs = 2_000_000_000;

    private readonly ExtenderLog _log;
    private readonly int _thread;
    private readonly VkInstance _inst;
    private readonly VkInstanceApi _vki;
    private readonly VkDeviceApi _vkd;
    private readonly VkPhysicalDevice _phys;
    private readonly VkDevice _device;
    private readonly VkQueue _queue;
    private readonly uint _family;
    private readonly VmaAllocator _vma;
    private readonly VkCommandPool _cmdPool;
    private readonly List<Slot> _slots = new();
    private readonly VkDescriptorSetLayout _setLayout, _bindlessLayout;
    /// <summary>The uniform slots from 0 that are dynamic, so a rebind at a new offset reuses its set: every one the
    /// device's dynamic-buffer limit seats.</summary>
    private readonly uint _dynUbos;
    private readonly VkDescriptorPool _bindlessPool;
    private readonly VkDescriptorSet _bindlessSet;
    private readonly VkPipelineLayout _pipeLayout;
    private readonly VkSampler _nearest;
    private readonly bool _depthClamp;
    internal bool HasDepthClamp => _depthClamp;

    private readonly HandleTable<VkBuf> _buffers = new();
    private readonly HandleTable<VkImg> _images = new();
    /// <summary>The labels of the last images destroyed, by id, so a stale use can say which image it held.</summary>
    private readonly (uint Id, string Label)[] _deadImages = new (uint, string)[DeadKept];
    private int _deadImageAt;
    private readonly (uint Id, string Label)[] _deadBuffers = new (uint, string)[DeadKept];
    private int _deadBufferAt;
    /// <summary>Buffers <see cref="Destroy(BufferId)"/> has queued, so a second destroy of one does not free it twice.</summary>
    private readonly HashSet<uint> _doomedBuffers = new();
    private const int DeadKept = 32;
    private readonly HandleTable<VkSampler> _samplers = new();
    private readonly HandleTable<VkShader> _shaders = new();
    private readonly HandleTable<VkPipe> _pipelines = new();
    private readonly HandleTable<VertexLayoutDesc> _layouts = new();
    /// <summary>Deaths waiting out the timeline value of the last submit that could reach them.</summary>
    private readonly List<(long At, Action Free)> _dead = new();
    /// <summary>Deaths waiting out an in-flight async transfer timeline value before entering graphics retirement.</summary>
    private readonly List<(long TransferAt, Action Free)> _deadTransfer = new();
    private int _faults;
    /// <summary>The reason the last refusal gave, whether or not it still reached the log.</summary>
    private string _lastFault = "";
    /// <summary>The last refusal was for want of heap room: what its reason carries <see cref="NoRoomTag"/> for.</summary>
    private bool _lastNoRoom;

    public DeviceCaps Caps { get; }

    /// <summary>Why the backend cannot run here, or null when it can. Asked once, from the verdict.</summary>
    internal static string? Refusal(ExtenderLog log)
    {
        if (_probe.Refusal == null)
        {
            _probe.Refusal = Open(log, out VkInstance inst, out _, out _, out _) ?? "";
            if (inst.IsNotNull) new VkInstanceApi(in inst).vkDestroyInstance();
            log.Always(_probe.Refusal.Length == 0
                ? "VkBackend: probe PASSED -- a Vulkan 1.3 device can run the backend and present to a window"
                : $"VkBackend: probe REFUSED -- {_probe.Refusal}");
        }
        return _probe.Refusal.Length == 0 ? null : _probe.Refusal;
    }

    /// <summary>The instance and the best device that can run the backend -- discrete before integrated -- or why
    /// none can. The instance is returned live (null on the first refusals) for the caller to keep or destroy.</summary>
    private static string? Open(ExtenderLog log, out VkInstance inst, out VkPhysicalDevice phys, out uint family,
                                out VkPhysicalDeviceFeatures feats)
    {
        inst = default; phys = default; family = 0; feats = default;
        foreach (string leaf in VulkanToolchain.Libraries)
            if (!VulkanToolchain.Load(leaf)) return "the staged shaderc or VMA library did not load from the install folder";
        if (!_probe.LoaderUp)
        {
            VkResult init = VulkanToolchain.InitLoader();
            if (init == VkResult.ErrorInitializationFailed) return "this machine has no Vulkan loader";
            if (init != VkResult.Success) return "the Vulkan loader would not initialize";
            _probe.LoaderUp = true;
        }
        if (vkEnumerateInstanceVersion() < ApiFloor) return "the Vulkan loader is older than 1.3";
        if (!InstanceHas(SurfaceExt) || !InstanceHas(WindowExt))
            return Win ? "the Vulkan loader lacks VK_KHR_surface/VK_KHR_win32_surface" : "the Vulkan loader lacks VK_KHR_surface/VK_KHR_xlib_surface";
        var app = new VkApplicationInfo { apiVersion = ApiFloor };
        VkResult made;
        _probe.DebugUtils = InstanceHas(DebugUtilsExt);
        fixed (byte* se = SurfaceExt) fixed (byte* we = WindowExt) fixed (byte* du = DebugUtilsExt)
        {
            // debug-utils last: the count drops it alone when the instance does not offer it
            byte** exts = stackalloc byte*[3] { se, we, du };
            uint ne = _probe.DebugUtils ? 3u : 2u;
            var ci = new VkInstanceCreateInfo { pApplicationInfo = &app, enabledExtensionCount = ne, ppEnabledExtensionNames = exts };
            made = vkCreateInstance(&ci, null, out inst);
        }
        if (made != VkResult.Success) return "vkCreateInstance refused a Vulkan 1.3 instance with the window surface extensions";
        var vki = new VkInstanceApi(in inst);
        uint n = 0;
        vki.vkEnumeratePhysicalDevices(&n, null);
        if (n == 0) return "the Vulkan loader lists no device";
        VkPhysicalDevice* list = stackalloc VkPhysicalDevice[(int)n];
        vki.vkEnumeratePhysicalDevices(&n, list);
        string? why = null;
        int best = -1;
        for (int i = 0; i < n; i++)
        {
            string? no = Suits(vki, list[i], out uint k, out VkPhysicalDeviceFeatures f, out VkPhysicalDeviceProperties props, out VkPhysicalDeviceDriverProperties drv);
            if (no != null) { why ??= $"'{new string((sbyte*)props.deviceName)}' {no}"; continue; }
            int rank = Rank(props.deviceType);
            if (rank <= best) continue;
            best = rank; phys = list[i]; family = k; feats = f;
            _probe.VendorId = props.vendorID;
            _probe.Device = new string((sbyte*)props.deviceName);
            _probe.DriverSummary = FormatDriverSummary(in props, in drv);
            if (!_probe.NoteRegistered)
            {
                _probe.NoteRegistered = true;
                Product.GpuInfo = static () => _probe.DriverSummary.Length > 0 ? _probe.DriverSummary : null;
                KnobSurface.Note(static () => _probe.DriverSummary.Length > 0
                    ? $"gpu: {_probe.DriverSummary}" + (_probe.ActivePath.Length > 0 ? $" [{_probe.ActivePath}]" : "")
                    : null);
            }
            log.Always($"VkBackend: device {_probe.DriverSummary}, queue family {k}");
        }
        return best >= 0 ? null : why ?? "the Vulkan loader lists no usable device";
    }

    /// <summary>A device kind's preference: a discrete GPU over an integrated one over anything else.</summary>
    private static int Rank(VkPhysicalDeviceType t)
        => t switch { VkPhysicalDeviceType.DiscreteGpu => 3, VkPhysicalDeviceType.IntegratedGpu => 2, VkPhysicalDeviceType.VirtualGpu => 1, _ => 0 };

    /// <summary>Why <paramref name="d"/> cannot run the backend, or null with its graphics+compute queue family, features,
    /// properties and Vulkan 1.2 driver properties.</summary>
    private static string? Suits(VkInstanceApi vki, VkPhysicalDevice d, out uint family, out VkPhysicalDeviceFeatures feats,
                                 out VkPhysicalDeviceProperties props, out VkPhysicalDeviceDriverProperties drv)
    {
        family = 0; feats = default; drv = new VkPhysicalDeviceDriverProperties();
        var p2 = new VkPhysicalDeviceProperties2();
        fixed (VkPhysicalDeviceDriverProperties* dp = &drv)
        {
            p2.pNext = dp;
            vki.vkGetPhysicalDeviceProperties2(d, &p2);
        }
        props = p2.properties;
        if (Gate(props.apiVersion, n => HasExt(vki, d, System.Text.Encoding.ASCII.GetBytes(n + "\0"))) is string no) return no;
        var f11 = new VkPhysicalDeviceVulkan11Features();
        var f12 = new VkPhysicalDeviceVulkan12Features { pNext = &f11 };
        var f13 = new VkPhysicalDeviceVulkan13Features { pNext = &f12 };
        var f2 = new VkPhysicalDeviceFeatures2 { pNext = &f13 };
        vki.vkGetPhysicalDeviceFeatures2(d, &f2);
        // every compute stage CX compiles states its workgroup through maintenance4's OpExecutionMode LocalSizeId
        if (!f13.dynamicRendering || !f13.synchronization2 || !f13.maintenance4)
            return "lacks dynamic rendering, synchronization2 or maintenance4";
        if (Lacks(in f2.features, in f11, in f12) is string lack) return $"lacks {lack}";
        uint qn = 0;
        vki.vkGetPhysicalDeviceQueueFamilyProperties(d, &qn, null);
        VkQueueFamilyProperties* q = stackalloc VkQueueFamilyProperties[(int)qn];
        vki.vkGetPhysicalDeviceQueueFamilyProperties(d, &qn, q);
        for (uint k = 0; k < qn; k++)
        {
            if ((q[k].queueFlags & (VkQueueFlags.Graphics | VkQueueFlags.Compute)) != (VkQueueFlags.Graphics | VkQueueFlags.Compute)) continue;
            family = k; feats = f2.features;
            return null;
        }
        return "has no graphics+compute queue";
    }

    /// <summary>Why a device reporting <paramref name="api"/>, whose extension list answers <paramref name="has"/>, cannot
    /// run the backend before its features are asked; null when it may.</summary>
    internal static string? Gate(VkVersion api, Func<string, bool> has)
    {
        if (api < ApiFloor) return "is below Vulkan 1.3";
        if (!has("VK_KHR_swapchain")) return "lacks VK_KHR_swapchain";
        return null;
    }

    /// <summary>The first feature the batch pass needs that the device does not have, or null: draw parameters for the
    /// draw index, indirect counts for the cull's lists, descriptor indexing for bindless textures, BC textures, cube
    /// arrays, robust buffer access so a stand-in buffer shorter than a stage's reach reads zeros, and a vertex stage's
    /// <c>gl_Layer</c> for the caster bake, which renders every stale view of one array in one layered pass.</summary>
    private static string? Lacks(in VkPhysicalDeviceFeatures f, in VkPhysicalDeviceVulkan11Features f11, in VkPhysicalDeviceVulkan12Features f12)
    {
        if (!f11.shaderDrawParameters) return "shaderDrawParameters";
        if (!f12.drawIndirectCount) return "drawIndirectCount";
        if (!f12.timelineSemaphore) return "timelineSemaphore";
        if (!f12.shaderOutputLayer) return "shaderOutputLayer (the caster bake's layered pass)";
        if (!f12.runtimeDescriptorArray || !f12.descriptorBindingPartiallyBound || !f12.descriptorBindingVariableDescriptorCount
            || !f12.shaderSampledImageArrayNonUniformIndexing || !f12.descriptorBindingSampledImageUpdateAfterBind)
            return "the descriptor indexing bindless textures need";
        if (!f.multiDrawIndirect) return "multiDrawIndirect";
        if (!f.drawIndirectFirstInstance) return "drawIndirectFirstInstance (the caster bake's ownership slot)";
        if (!f.textureCompressionBC) return "BC texture compression";
        if (!f.imageCubeArray) return "cube-array images";
        if (!f.independentBlend) return "independent blend";
        if (!f.robustBufferAccess) return "robust buffer access";
        if (!f.geometryShader) return "geometryShader (a lit fragment's gl_PrimitiveID)";
        return null;
    }

    /// <summary>Does the device carry <c>shaderOutputViewportIndex</c>? Its only use here is to make enabling
    /// <c>VK_EXT_shader_viewport_index_layer</c> legal, which the specification allows only alongside it.</summary>
    private bool ViewportIndex(VkPhysicalDevice d)
    {
        var f12 = new VkPhysicalDeviceVulkan12Features();
        var f2 = new VkPhysicalDeviceFeatures2 { pNext = &f12 };
        _vki.vkGetPhysicalDeviceFeatures2(d, &f2);
        return f12.shaderOutputViewportIndex;
    }

    /// <summary>Does the device carry <c>scalarBlockLayout</c>? A block declared <c>scalar</c> then lays its members
    /// out at their own alignment, which is what <see cref="VkGlsl.ScalarBlocks"/> hands the translator.</summary>
    private bool ScalarBlockLayout(VkPhysicalDevice d)
    {
        var f12 = new VkPhysicalDeviceVulkan12Features();
        var f2 = new VkPhysicalDeviceFeatures2 { pNext = &f12 };
        _vki.vkGetPhysicalDeviceFeatures2(d, &f2);
        return f12.scalarBlockLayout;
    }

    /// <summary>major.minor.patch: the version's own formatting leads with the variant field.</summary>
    private static string Version(VkVersion v) => $"{v.Major}.{v.Minor}.{v.Patch}";

    /// <summary>The instance extensions a window surface takes, and the device's swapchain; NUL-terminated.</summary>
    private static ReadOnlySpan<byte> SurfaceExt => "VK_KHR_surface\0"u8;
    private static ReadOnlySpan<byte> WindowExt => Win ? "VK_KHR_win32_surface\0"u8 : "VK_KHR_xlib_surface\0"u8;
    private static ReadOnlySpan<byte> SwapchainExt => "VK_KHR_swapchain\0"u8;
    /// <summary>Pass labels and object names for capture tools: offered by the loader or a capture layer.</summary>
    private static ReadOnlySpan<byte> DebugUtilsExt => "VK_EXT_debug_utils\0"u8;

    private static bool InstanceHas(ReadOnlySpan<byte> name)
    {
        uint n = 0;
        vkEnumerateInstanceExtensionProperties(null, &n, null);
        var props = new VkExtensionProperties[n];
        fixed (VkExtensionProperties* p = props) vkEnumerateInstanceExtensionProperties(null, &n, p);
        for (int i = 0; i < n; i++)
            fixed (byte* e = props[i].extensionName)
                if (new ReadOnlySpan<byte>(e, name.Length).SequenceEqual(name)) return true;
        return false;
    }

    private static bool HasExt(VkInstanceApi vki, VkPhysicalDevice d, ReadOnlySpan<byte> name)
    {
        HashSet<string>? set = _probe.ExtPhys == d ? _probe.ExtSet : null;
        if (set == null)
        {
            uint n = 0;
            vki.vkEnumerateDeviceExtensionProperties(d, null, &n, null);
            var props = new VkExtensionProperties[n];
            fixed (VkExtensionProperties* p = props) vki.vkEnumerateDeviceExtensionProperties(d, null, &n, p);
            set = new HashSet<string>((int)n, StringComparer.Ordinal);
            for (int i = 0; i < n; i++)
                fixed (byte* e = props[i].extensionName)
                {
                    int len = 0;
                    while (len < 256 && e[len] != 0) len++;
                    set.Add(System.Text.Encoding.ASCII.GetString(e, len));
                }
            _probe.ExtPhys = d;
            _probe.ExtSet = set;
        }
        int nlen = name.Length;
        while (nlen > 0 && name[nlen - 1] == 0) nlen--;
        return set.Contains(System.Text.Encoding.ASCII.GetString(name[..nlen]));
    }

    /// <summary>The driver lists device extension <paramref name="name"/> (NUL-terminated) for this device.</summary>
    internal bool Offers(ReadOnlySpan<byte> name) => HasExt(_vki, _phys, name);

    /// <summary>The device, or null -- logged -- when the probe refuses or a creation step fails. <paramref name="meshShaders"/>
    /// false opens it as a device without <c>VK_EXT_mesh_shader</c> would be; <paramref name="oneQueue"/> opens no
    /// async or transfer queue, so every submit rides the graphics one; <paramref name="capMib"/> caps the device-local heaps (0 = none);
    /// <paramref name="lowLatency"/> sets the initial low-latency pacing state.</summary>
    public static VkBackend? TryCreate(ExtenderLog log, bool meshShaders = true, bool oneQueue = false, long capMib = 0, bool lowLatency = true,
                                       bool dynBlend = true, bool gpl = true, bool gpuDebug = false)
    {
        if (Refusal(log) is string why) { log.Always($"VkBackend: REFUSED -- {why}"); return null; }
        if (Open(log, out VkInstance inst, out VkPhysicalDevice phys, out uint family, out VkPhysicalDeviceFeatures feats) is string late)
        {
            if (inst.IsNotNull) new VkInstanceApi(in inst).vkDestroyInstance();
            log.Always($"VkBackend: REFUSED in Alloy's context -- {late}");
            return null;
        }
        try { return new VkBackend(log, inst, phys, family, feats, meshShaders, oneQueue, capMib, lowLatency, dynBlend, gpl, gpuDebug); }
        catch (InvalidOperationException e)
        {
            log.Always($"VkBackend: REFUSED -- {e.Message}");
            return null;
        }
    }

    private VkBackend(ExtenderLog log, VkInstance inst, VkPhysicalDevice phys, uint family, VkPhysicalDeviceFeatures has,
                      bool meshShaders, bool oneQueue, long capMib, bool lowLatency, bool dynBlend, bool gplEnabled, bool gpuDebug)
    {
        _log = log;
        _thread = Environment.CurrentManagedThreadId;
        _inst = inst;
        _vki = new VkInstanceApi(in inst);
        _phys = phys;
        _family = family;
        _depthClamp = has.depthClamp;
        _labels = _probe.DebugUtils;

        float prio = 1f;
        VkQueueFamilyProperties[] families = Families(_vki, phys);
        int asyncFamily = oneQueue ? -1 : AsyncFamily(families), transferFamily = oneQueue ? -1 : TransferFamily(families);
        log.Always(oneQueue ? "VkBackend: [queues] alloy.onequeue=1 -- every submit rides the graphics queue, no async or transfer queue"
                            : $"VkBackend: [queues] graphics family {family}, async family {asyncFamily}, transfer family {transferFamily} (-1 = none, its work rides the graphics queue)");
        VkDeviceQueueCreateInfo* qci = stackalloc VkDeviceQueueCreateInfo[3];
        uint queues = 0;
        qci[queues++] = new VkDeviceQueueCreateInfo { queueFamilyIndex = family, queueCount = 1, pQueuePriorities = &prio };
        if (asyncFamily >= 0) qci[queues++] = new VkDeviceQueueCreateInfo { queueFamilyIndex = (uint)asyncFamily, queueCount = 1, pQueuePriorities = &prio };
        if (transferFamily >= 0) qci[queues++] = new VkDeviceQueueCreateInfo { queueFamilyIndex = (uint)transferFamily, queueCount = 1, pQueuePriorities = &prio };
        var f11 = new VkPhysicalDeviceVulkan11Features { shaderDrawParameters = true };
        var f12 = new VkPhysicalDeviceVulkan12Features
        {
            pNext = &f11, drawIndirectCount = true, runtimeDescriptorArray = true, descriptorBindingPartiallyBound = true,
            descriptorBindingVariableDescriptorCount = true, shaderSampledImageArrayNonUniformIndexing = true,
            descriptorBindingSampledImageUpdateAfterBind = true, timelineSemaphore = true,
            // the caster bake's vertex stages write gl_Layer. glslang may spell that as 1.2's own ShaderLayer or
            // as the EXT capability, so both features go on and the extension joins them where the device still
            // advertises it -- enabling it with only one of the pair is what the spec forbids.
            shaderOutputLayer = true, shaderOutputViewportIndex = ViewportIndex(phys),
            // the engine block's five parallel wind lanes hold 512 B each: std140 pads every element out to a whole
            // vec4 and charges 2 KB for it, scalar block layout packs them at their own size
            scalarBlockLayout = ScalarBlockLayout(phys),
        };
        var f13 = new VkPhysicalDeviceVulkan13Features
        {
            pNext = &f12, dynamicRendering = true, synchronization2 = true, maintenance4 = true,
        };
        var feats = new VkPhysicalDeviceFeatures2 { pNext = &f13 };
        feats.features.depthClamp = has.depthClamp;
        feats.features.samplerAnisotropy = has.samplerAnisotropy;
        feats.features.multiDrawIndirect = true;
        // the caster bake's commands carry the ownership slot as firstInstance, which the depth stages read as
        // gl_BaseInstance: an indirect draw may only name a non-zero one with this feature, and without it the
        // draw is undefined -- it rasterized nothing, and no validation message says so
        feats.features.drawIndirectFirstInstance = true;
        feats.features.textureCompressionBC = true;
        feats.features.imageCubeArray = true;
        feats.features.independentBlend = true;
        feats.features.robustBufferAccess = true;
        feats.features.fragmentStoresAndAtomics = has.fragmentStoresAndAtomics;
        feats.features.geometryShader = true;
        bool layerExt = ViewportIndex(phys) && HasExt(_vki, phys, "VK_EXT_shader_viewport_index_layer\0"u8);
        _memBudget = HasExt(_vki, phys, "VK_EXT_memory_budget\0"u8);
        bool eds3Ext = dynBlend && HasExt(_vki, phys, Eds3Ext);
        bool gplExt = gplEnabled && HasExt(_vki, phys, GplExt) && HasExt(_vki, phys, PipelineLibraryExt);
        bool faultExt = HasExt(_vki, phys, DeviceFaultExt);
        bool meshExt = meshShaders && HasExt(_vki, phys, MeshExt);
        bool prioExt = HasExt(_vki, phys, PriorityExt);
        bool nvLatExt = HasExt(_vki, phys, NvLowLatency2Ext);
        bool presentIdExt = HasExt(_vki, phys, PresentIdExt);
        bool amdAntiLagExt = HasExt(_vki, phys, AntiLagExt);
        var meshAsk = new VkPhysicalDeviceMeshShaderFeaturesEXT();
        var prioAsk = new VkPhysicalDeviceMemoryPriorityFeaturesEXT();
        var eds3 = new VkPhysicalDeviceExtendedDynamicState3FeaturesEXT();
        var gpl = new VkPhysicalDeviceGraphicsPipelineLibraryFeaturesEXT();
        var faultAsk = new VkPhysicalDeviceFaultFeaturesEXT();
        var presentIdAsk = new VkPhysicalDevicePresentIdFeaturesKHR();
        var antiLagAsk = new VkPhysicalDeviceAntiLagFeaturesAMD();
        var ask11 = new VkPhysicalDeviceVulkan11Features();
        var ask12 = new VkPhysicalDeviceVulkan12Features { pNext = &ask11 };
        void* chain = &ask12;
        if (meshExt) { meshAsk.pNext = chain; chain = &meshAsk; }
        if (eds3Ext) { eds3.pNext = chain; chain = &eds3; }
        if (gplExt) { gpl.pNext = chain; chain = &gpl; }
        if (faultExt) { faultAsk.pNext = chain; chain = &faultAsk; }
        if (prioExt) { prioAsk.pNext = chain; chain = &prioAsk; }
        if (nvLatExt && presentIdExt) { presentIdAsk.pNext = chain; chain = &presentIdAsk; }
        if (amdAntiLagExt) { antiLagAsk.pNext = chain; chain = &antiLagAsk; }
        var asked = new VkPhysicalDeviceFeatures2 { pNext = chain };
        _vki.vkGetPhysicalDeviceFeatures2(phys, &asked);
        // AMD FFX FP16 shaders emit OpCapability Float16 + Int16 and 16-bit storage (promoted to Vulkan 1.1/1.2 core)
        _fp16 = asked.features.shaderInt16 && ask12.shaderFloat16
             && ask11.storageBuffer16BitAccess && ask11.uniformAndStorageBuffer16BitAccess;
        if (_fp16)
        {
            feats.features.shaderInt16 = true;
            f11.storageBuffer16BitAccess = true;
            f11.uniformAndStorageBuffer16BitAccess = true;
            f12.shaderFloat16 = true;
        }
        var gplProps = new VkPhysicalDeviceGraphicsPipelineLibraryPropertiesEXT();
        var props2 = new VkPhysicalDeviceProperties2 { pNext = gplExt ? &gplProps : null };
        _vki.vkGetPhysicalDeviceProperties2(phys, &props2);
        LowLatencyKind latKind = PickLowLatency(props2.properties.vendorID, nvLatExt, presentIdExt,
                                                nvLatExt && presentIdExt && presentIdAsk.presentId,
                                                amdAntiLagExt, amdAntiLagExt && antiLagAsk.antiLag);
        _canDynBlend = eds3Ext && eds3.extendedDynamicState3ColorBlendEnable && eds3.extendedDynamicState3ColorBlendEquation
                    && eds3.extendedDynamicState3ColorWriteMask;
        _canLibraries = gplExt && gpl.graphicsPipelineLibrary && gplProps.graphicsPipelineLibraryFastLinking;
        bool hasDeviceFault = faultExt && faultAsk.deviceFault;
        var eds3On = new VkPhysicalDeviceExtendedDynamicState3FeaturesEXT
        {
            pNext = f11.pNext, extendedDynamicState3ColorBlendEnable = true, extendedDynamicState3ColorBlendEquation = true,
            extendedDynamicState3ColorWriteMask = true,
        };
        if (_canDynBlend) f11.pNext = &eds3On;
        var gplOn = new VkPhysicalDeviceGraphicsPipelineLibraryFeaturesEXT { pNext = f11.pNext, graphicsPipelineLibrary = true };
        if (_canLibraries) f11.pNext = &gplOn;
        var faultOn = new VkPhysicalDeviceFaultFeaturesEXT { pNext = f11.pNext, deviceFault = true };
        if (hasDeviceFault) f11.pNext = &faultOn;
        _memPriority = prioExt && prioAsk.memoryPriority;
        var prioOn = new VkPhysicalDeviceMemoryPriorityFeaturesEXT { pNext = f11.pNext, memoryPriority = true };
        if (_memPriority) f11.pNext = &prioOn;
        _mesh = meshExt && meshAsk.taskShader && meshAsk.meshShader;
        _meshWhy = !meshShaders ? "opened without VK_EXT_mesh_shader" : !meshExt ? "the device lacks VK_EXT_mesh_shader"
                 : _mesh ? null : "VK_EXT_mesh_shader offers no task and mesh stages";
        var meshOn = new VkPhysicalDeviceMeshShaderFeaturesEXT { pNext = f11.pNext, taskShader = true, meshShader = true };
        if (_mesh) { f11.pNext = &meshOn; _meshStages = VkPipelineStageFlags2.TaskShaderEXT | VkPipelineStageFlags2.MeshShaderEXT; }
        var presentIdOn = new VkPhysicalDevicePresentIdFeaturesKHR { pNext = f11.pNext, presentId = true };
        if (latKind == LowLatencyKind.NvLowLatency2) f11.pNext = &presentIdOn;
        var antiLagOn = new VkPhysicalDeviceAntiLagFeaturesAMD { pNext = f11.pNext, antiLag = true };
        if (latKind == LowLatencyKind.AmdAntiLag) f11.pNext = &antiLagOn;
        VkDevice device;
        fixed (byte* sw = SwapchainExt)
        fixed (byte* vl = "VK_EXT_shader_viewport_index_layer\0"u8) fixed (byte* mb = "VK_EXT_memory_budget\0"u8)
        fixed (byte* e3 = Eds3Ext) fixed (byte* gl = GplExt) fixed (byte* plib = PipelineLibraryExt)
        fixed (byte* df = DeviceFaultExt)
        fixed (byte* mx = MeshExt) fixed (byte* mp = PriorityExt)
        fixed (byte* pid = PresentIdExt) fixed (byte* nvl = NvLowLatency2Ext) fixed (byte* aal = AntiLagExt)
        {
            byte** exts = stackalloc byte*[12] { sw, null, null, null, null, null, null, null, null, null, null, null };
            uint n = 1;
            if (layerExt) exts[n++] = vl;
            if (_memBudget) exts[n++] = mb;
            if (_canDynBlend) exts[n++] = e3;
            if (_canLibraries) { exts[n++] = gl; exts[n++] = plib; }
            if (hasDeviceFault) exts[n++] = df;
            if (_mesh) exts[n++] = mx;
            if (_memPriority) exts[n++] = mp;
            if (latKind == LowLatencyKind.NvLowLatency2) { exts[n++] = pid; exts[n++] = nvl; }
            else if (latKind == LowLatencyKind.AmdAntiLag) exts[n++] = aal;
            var dci = new VkDeviceCreateInfo
            {
                pNext = &feats, queueCreateInfoCount = queues, pQueueCreateInfos = qci,
                enabledExtensionCount = n, ppEnabledExtensionNames = exts,
            };
            Check(_vki.vkCreateDevice(phys, &dci, null, out device), "vkCreateDevice");
        }
        _device = device;
        _vkd = new VkDeviceApi(_vki, in device);
        _lat.Enabled = lowLatency;
        InitLatency(latKind);
        _tl = cxrs_vk_timeline_new();
        _frameHold = cxrs_vk_frame_hold_new();
        _gfxSlots = cxrs_vk_slot_lane_new();
        _barriers = cxrs_vk_barriers_new((ulong)_meshStages);
        _vkd.vkGetDeviceQueue(family, 0, out _queue);
        _async = asyncFamily >= 0 ? OpenLane((uint)asyncFamily, "async") : null;
        _transfer = transferFamily >= 0 ? OpenLane((uint)transferFamily, "transfer") : null;

        _vma = CreateAllocator(inst, capMib);
        log.Always(_memPriority ? $"VkBackend: {PriorityOnTag} -- the driver keeps what draws every frame in VRAM before the textures"
                                : $"VkBackend: {PriorityAbsentTag} -- the driver lacks VK_EXT_memory_priority, so it picks what leaves VRAM itself");
        _stagePool = MakeStagePool();
        var pci = new VkCommandPoolCreateInfo { flags = VkCommandPoolCreateFlags.ResetCommandBuffer, queueFamilyIndex = family };
        VkCommandPool pool;
        Check(_vkd.vkCreateCommandPool(&pci, &pool), "vkCreateCommandPool");
        _cmdPool = pool;
        VkPhysicalDeviceProperties props;
        _vki.vkGetPhysicalDeviceProperties(phys, &props);
        ref VkPhysicalDeviceLimits l = ref props.limits;
        _dynUbos = Math.Min(UniformSlots, l.maxDescriptorSetUniformBuffersDynamic);
        _timeline = MakeTimeline();
        Check(MakeSetPool(out VkDescriptorPool initPool), "vkCreateDescriptorPool");
        _setsPool = cxrs_vk_set_pool_new(initPool.Handle);
        for (int i = 0; i < AcquireRing; i++) _scr.Acquire[i] = MakeSemaphore();

        OpenPipelineCache(in props);
        OpenTiming(in props);
        OpenFault(hasDeviceFault, gpuDebug);
        _fault.ActivePathSummary = $"dynblend={(_canDynBlend ? "on" : (dynBlend ? "unavail" : "off"))}, "
                                 + $"gpl={(_canLibraries ? "on" : (gplEnabled ? "unavail" : "off"))}, "
                                 + $"device_fault={(hasDeviceFault ? "on" : "off")}, "
                                 + $"queues={(oneQueue ? "1" : $"{1 + (_async != null ? 1 : 0) + (_transfer != null ? 1 : 0)}")}, "
                                 + $"fp16={(_fp16 ? "on" : "off")}";
        _probe.ActivePath = _fault.ActivePathSummary;
        _setLayout = MakeSetLayout();
        (_bindlessLayout, _bindlessPool, _bindlessSet, _bindlessCap) = MakeBindless();
        // every stage translated from here on bounds its bindless indices by what this device actually seats
        VkGlsl.BindlessCap = _bindlessCap;
        VkGlsl.ScalarBlocks = f12.scalarBlockLayout;
        VkDescriptorSetLayout* sl = stackalloc VkDescriptorSetLayout[2] { _setLayout, _bindlessLayout };
        var push = new VkPushConstantRange { stageFlags = VkShaderStageFlags.All, offset = 0, size = PushConstants.Bytes };
        var plci = new VkPipelineLayoutCreateInfo { setLayoutCount = 2, pSetLayouts = sl, pushConstantRangeCount = 1, pPushConstantRanges = &push };
        VkPipelineLayout pl;
        Check(_vkd.vkCreatePipelineLayout(&plci, &pl), "vkCreatePipelineLayout");
        _pipeLayout = pl;
        _nearest = Sampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp));
        MakeBindlessZero();
        Caps = CapsOf(l, has.samplerAnisotropy);
        _maxDrawIndirect = l.maxDrawIndirectCount;
        _waveOps = WaveOpsOf(phys);
        log.Always($"VkBackend: LIVE -- {Caps}, {_bindlessCap} bindless textures, debug labels "
                 + $"{(_labels ? "on" : "off")}, async compute {(_async != null ? $"on queue family {_async.Family}" : "on the graphics queue (no compute-only family)")}, "
                 + $"first fills {(_transfer != null ? $"on transfer queue family {_transfer.Family}" : "on the graphics queue (no copy-only family)")}, "
                 + $"{BlendPathLine(_canDynBlend)}{(!dynBlend ? " (alloy.dynblend=0)" : "")}; {PipelinePathLine(_canLibraries)}{(!gplEnabled ? " (alloy.gpl=0)" : "")}"
                 + $"; device-fault {(hasDeviceFault ? "on" : "off")}"
                 + (HasLazyMemory() ? "; transient targets take lazily allocated memory" : "; no lazily allocated memory type, so a transient target takes ordinary device memory")
                 + $"; the engine block in {(VkGlsl.ScalarBlocks ? "scalar" : "std140")} layout"
                 + $"; low-latency {LowLatencyStatus}"
                 + "; Vulkan presents the frame itself");
    }

    /// <summary>The device runs ballot and arithmetic subgroup operations in compute stages: what a stage whose waves
    /// walk one list in lockstep needs.</summary>
    private readonly bool _waveOps;
    /// <inheritdoc cref="_waveOps"/>
    internal bool WaveOps => _waveOps;

    /// <summary>The device supports Vulkan 1.1 16-bit buffer storage alongside 16-bit float and integer shader arithmetic,
    /// so FidelityFX passes can take their <c>_16bit</c> SPIR-V permutations.</summary>
    private readonly bool _fp16;
    /// <inheritdoc cref="_fp16"/>
    internal bool Fp16 => _fp16;

    /// <summary><see cref="_waveOps"/> as <paramref name="d"/> reports it.</summary>
    private bool WaveOpsOf(VkPhysicalDevice d)
    {
        var p11 = new VkPhysicalDeviceVulkan11Properties();
        var p2 = new VkPhysicalDeviceProperties2 { pNext = &p11 };
        _vki.vkGetPhysicalDeviceProperties2(d, &p2);
        const VkSubgroupFeatureFlags want = VkSubgroupFeatureFlags.Ballot | VkSubgroupFeatureFlags.Arithmetic;
        return (p11.subgroupSupportedOperations & want) == want && (p11.subgroupSupportedStages & VkShaderStageFlags.Compute) != 0;
    }

    /// <summary>Dynamic blend state, and graphics pipeline libraries with the extension they build on.</summary>
    private static ReadOnlySpan<byte> Eds3Ext => "VK_EXT_extended_dynamic_state3\0"u8;
    private static ReadOnlySpan<byte> GplExt => "VK_EXT_graphics_pipeline_library\0"u8;
    private static ReadOnlySpan<byte> PipelineLibraryExt => "VK_KHR_pipeline_library\0"u8;

    private static ReadOnlySpan<byte> PriorityExt => "VK_EXT_memory_priority\0"u8;

    /// <summary>The device takes VK_EXT_memory_priority: every allocation carries <see cref="PriorityOf(ImageUse)"/>
    /// or <see cref="PriorityOf(MemoryKind)"/>, so the driver pages textures out before what draws every frame.</summary>
    private bool _memPriority;

    /// <summary>The device takes VK_EXT_memory_budget, so <see cref="DeviceLocalBytes"/> reads the driver's own figures.</summary>
    private bool _memBudget;
    /// <inheritdoc cref="_memBudget"/>
    public bool MemoryBudget => _memBudget;

    private VmaAllocator CreateAllocator(VkInstance inst, long capMib)
    {
        // VMA resolves the rest of Vulkan itself from the two loaders it is handed
        delegate* unmanaged<void> gipa = vkGetInstanceProcAddr(inst, "vkGetInstanceProcAddr"u8);
        delegate* unmanaged<void> gdpa = vkGetInstanceProcAddr(inst, "vkGetDeviceProcAddr"u8);
        var fns = new VmaVulkanFunctions
        {
            vkGetInstanceProcAddr = (delegate* unmanaged<VkInstance, byte*, PFN_vkVoidFunction>)gipa,
            vkGetDeviceProcAddr = (delegate* unmanaged<VkDevice, byte*, PFN_vkVoidFunction>)gdpa,
        };
        var ci = new VmaAllocatorCreateInfo
        {
            physicalDevice = _phys, device = _device, instance = inst, vulkanApiVersion = ApiFloor, pVulkanFunctions = &fns,
            flags = (_memBudget ? VmaAllocatorCreateFlags.EXTMemoryBudget : VmaAllocatorCreateFlags.None)
                  | (_memPriority ? VmaAllocatorCreateFlags.EXTMemoryPriority : VmaAllocatorCreateFlags.None),
        };
        ulong* limits = stackalloc ulong[(int)VK_MAX_MEMORY_HEAPS];
        if (HeapLimits(capMib, limits)) ci.pHeapSizeLimit = limits;
        Check(Vma.vmaCreateAllocator(&ci, out VmaAllocator a), "vmaCreateAllocator");
        return a;
    }

    /// <summary>The one descriptor set every pipeline shares: GL's four binding spaces laid end to end, so a pass's
    /// slot numbers carry over unchanged and no pipeline needs its own layout.</summary>
    private VkDescriptorSetLayout MakeSetLayout()
    {
        const int n = (int)(SampledSlots + UniformSlots + StorageSlots + ImageSlots);
        VkDescriptorSetLayoutBinding* b = stackalloc VkDescriptorSetLayoutBinding[n];
        int k = 0;
        void Run(VkDescriptorSetLayoutBinding* b, ref int k, uint at, uint count, VkDescriptorType t)
        {
            for (uint i = 0; i < count; i++)
                b[k++] = new VkDescriptorSetLayoutBinding { binding = at + i, descriptorType = t, descriptorCount = 1, stageFlags = VkShaderStageFlags.All };
        }
        Run(b, ref k, VulkanToolchain.SampledBase, SampledSlots, VkDescriptorType.CombinedImageSampler);
        Run(b, ref k, VulkanToolchain.UniformBase, _dynUbos, VkDescriptorType.UniformBufferDynamic);
        Run(b, ref k, VulkanToolchain.UniformBase + _dynUbos, UniformSlots - _dynUbos, VkDescriptorType.UniformBuffer);
        Run(b, ref k, VulkanToolchain.StorageBase, StorageSlots, VkDescriptorType.StorageBuffer);
        Run(b, ref k, VulkanToolchain.ImageBase, ImageSlots, VkDescriptorType.StorageImage);
        var ci = new VkDescriptorSetLayoutCreateInfo { bindingCount = n, pBindings = b };
        VkDescriptorSetLayout l;
        Check(_vkd.vkCreateDescriptorSetLayout(&ci, &l), "vkCreateDescriptorSetLayout");
        return l;
    }

    private static void Check(VkResult r, string what)
    {
        if (r != VkResult.Success) throw new InvalidOperationException($"{what} returned {r}");
    }

    public BufferId CreateBuffer(in BufferDesc d)
    {
        if (!OnThread("CreateBuffer") || d.Bytes <= 0) return Refused<BufferId>($"buffer {d.Label}: {d.Bytes} bytes");
        VkBufferUsageFlags use = VkBufferUsageFlags.TransferDst;
        if ((d.Use & BufferUse.Uniform) != 0) use |= VkBufferUsageFlags.UniformBuffer;
        if ((d.Use & BufferUse.Storage) != 0) use |= VkBufferUsageFlags.StorageBuffer;
        if ((d.Use & BufferUse.Vertex) != 0) use |= VkBufferUsageFlags.VertexBuffer;
        if ((d.Use & BufferUse.Index) != 0) use |= VkBufferUsageFlags.IndexBuffer;
        if ((d.Use & BufferUse.Indirect) != 0) use |= VkBufferUsageFlags.IndirectBuffer;
        if ((d.Use & BufferUse.CopySrc) != 0) use |= VkBufferUsageFlags.TransferSrc;
        if (d.Memory == MemoryKind.Readback)
        {
            // ReadBack copies out of it into its own scratch, so a readback buffer is a copy source whatever it declared
            use |= VkBufferUsageFlags.TransferSrc;
            if (!HostBuffer((ulong)d.Bytes, use, VmaAllocationCreateFlags.HostAccessRandom, out VkBuffer hb, out VmaAllocation ha))
                return Refused<BufferId>($"readback buffer {d.Label}: VMA refused {d.Bytes} bytes");
            Name(VkObjectType.Buffer, hb.Handle, d.Label);
            Vma.vmaSetAllocationName(_vma, ha, d.Label);
            var hbuf = new VkBuf(hb, ha, d);
            uint hid = _buffers.Add(hbuf);
            hbuf.Slot = hid & ((1u << HandleTable<VkBuf>.IndexBits) - 1);
            cxrs_vk_barriers_reset_buf(_barriers, hbuf.Slot);
            return new BufferId(hid);
        }
        var bci = new VkBufferCreateInfo { size = (ulong)d.Bytes, usage = use, sharingMode = VkSharingMode.Exclusive };
        uint* fams = stackalloc uint[3];
        // any queue may reach any device buffer, and a buffer has no compression for concurrent sharing to cost
        Share(ref bci.sharingMode, ref bci.queueFamilyIndexCount, ref bci.pQueueFamilyIndices, fams, transfer: true);
        // ponytail: Upload buffers are device-local too and written by recorded UpdateBuffer; a mapped ring when a pass streams
        var aci = new VmaAllocationCreateInfo { usage = VmaMemoryUsage.AutoPreferDevice, priority = PriorityOf(d.Memory) };
        VkBuffer b;
        VmaAllocation a;
        Overflow o = d.Memory == MemoryKind.Device ? OverflowOf(d.Use) : Overflow.SystemRam;
        VkResult r = d.Memory == MemoryKind.Device ? PlaceBuffer(&bci, &aci, d.Bytes, o, &b, &a)
                   : Vma.vmaCreateBuffer(_vma, &bci, &aci, &b, &a, null);
        if (r != VkResult.Success && NoRoom(r) && o == Overflow.Refuse) return Unplaced<BufferId>($"buffer {d.Label}: {NoRoomTag}: {d.Bytes} bytes");
        if (NoRoom(r)) return RefusedForRoom<BufferId>($"buffer {d.Label}: {NoRoomTag}: VMA refused {d.Bytes} bytes ({r})");
        if (r != VkResult.Success) return Refused<BufferId>($"buffer {d.Label}: VMA refused {d.Bytes} bytes ({r})");
        Name(VkObjectType.Buffer, b.Handle, d.Label);
        Vma.vmaSetAllocationName(_vma, a, d.Label);
        var dbuf = new VkBuf(b, a, d);
        uint did = _buffers.Add(dbuf);
        dbuf.Slot = did & ((1u << HandleTable<VkBuf>.IndexBits) - 1);
        cxrs_vk_barriers_reset_buf(_barriers, dbuf.Slot);
        var id = new BufferId(did);
        _upload.Zero.Add(id);
        return id;
    }

    public SamplerId CreateSampler(in SamplerDesc d) => OnThread("CreateSampler") ? new SamplerId(_samplers.Add(Sampler(d))) : default;

    private VkSampler Sampler(in SamplerDesc d)
    {
        VkSamplerAddressMode wrap = d.Wrap == Wrap.Clamp ? VkSamplerAddressMode.ClampToEdge : VkSamplerAddressMode.Repeat;
        VkSamplerAddressMode wrapT = (d.WrapT ?? d.Wrap) == Wrap.Clamp ? VkSamplerAddressMode.ClampToEdge : VkSamplerAddressMode.Repeat;
        var ci = new VkSamplerCreateInfo
        {
            magFilter = d.Mag == Filter.Linear ? VkFilter.Linear : VkFilter.Nearest,
            minFilter = d.Min == Filter.Linear ? VkFilter.Linear : VkFilter.Nearest,
            mipmapMode = d.Mip == MipMode.Linear ? VkSamplerMipmapMode.Linear : VkSamplerMipmapMode.Nearest,
            addressModeU = wrap, addressModeV = wrapT, addressModeW = wrapT,
            mipLodBias = d.LodBias,
            anisotropyEnable = d.Aniso > 1 && Caps.MaxAniso > 1, maxAnisotropy = Math.Clamp(d.Aniso, 1, Math.Max(1, Caps.MaxAniso)),
            compareEnable = d.Compare != null, compareOp = d.Compare is CompareOp c ? Compare(c) : VkCompareOp.Always,
            minLod = 0, maxLod = d.Mip == MipMode.None ? 0.25f : 1000f,
        };
        VkSampler s;
        Check(_vkd.vkCreateSampler(&ci, &s), "vkCreateSampler");
        return s;
    }

    /// <summary>One stage compiled to SPIR-V now: GL's vertex index spelled Vulkan's, GL's binding spaces shifted
    /// apart (<see cref="VulkanToolchain.Compile"/>).</summary>
    public ShaderId CreateShader(in ShaderDesc d)
    {
        if (!OnThread("CreateShader")) return default;
        string text = Translate(d.Source);
        ShaderKind kind = d.Stage switch
        {
            ShaderStage.Vertex => ShaderKind.VertexShader,
            ShaderStage.Geometry => ShaderKind.GeometryShader,
            ShaderStage.Compute => ShaderKind.ComputeShader,
            ShaderStage.Task => ShaderKind.TaskShader,
            ShaderStage.Mesh => ShaderKind.MeshShader,
            _ => ShaderKind.FragmentShader,
        };
        byte[]? spirv = VulkanToolchain.Compile(text, d.Label, kind, out string error);
        if (spirv == null) return Refused<ShaderId>($"shader {d.Label}: shaderc refused it -- {error}");
        VkShaderModule m;
        fixed (byte* p = spirv)
        {
            var ci = new VkShaderModuleCreateInfo { codeSize = (nuint)spirv.Length, pCode = (uint*)p };
            if (_vkd.vkCreateShaderModule(&ci, &m) != VkResult.Success) return Refused<ShaderId>($"shader {d.Label}: vkCreateShaderModule refused");
        }
        uint writeMask = VkSpirv.WritableStorageMask(spirv, VulkanToolchain.StorageBase);
        if (d.Stage != ShaderStage.Compute) _gfxEverWritesStorageMask |= writeMask;
        return new ShaderId(_shaders.Add(new VkShader(m, d.Stage, writeMask)));
    }

    /// <summary>A stage from SPIR-V compiled elsewhere -- a caller that reflected the module first. Null id (logged)
    /// when the driver refuses it.</summary>
    internal ShaderId CreateShader(ShaderStage stage, byte[] spirv, string label)
    {
        if (!OnThread("CreateShader")) return default;
        VkShaderModule m;
        fixed (byte* p = spirv)
        {
            var ci = new VkShaderModuleCreateInfo { codeSize = (nuint)spirv.Length, pCode = (uint*)p };
            if (_vkd.vkCreateShaderModule(&ci, &m) != VkResult.Success) return Refused<ShaderId>($"shader {label}: vkCreateShaderModule refused");
        }
        uint writeMask = VkSpirv.WritableStorageMask(spirv, VulkanToolchain.StorageBase);
        if (stage != ShaderStage.Compute) _gfxEverWritesStorageMask |= writeMask;
        return new ShaderId(_shaders.Add(new VkShader(m, stage, writeMask)));
    }

    /// <summary>The device's uniform-buffer offset alignment, for a caller packing many blocks into one buffer.</summary>
    internal int UniformAlign => Caps.UniformAlign;

    /// <summary>GL GLSL as Vulkan GLSL: the one built-in the SPIR-V environment renames.</summary>
    internal static string Translate(string glsl) => glsl.Replace("gl_VertexID", "gl_VertexIndex", StringComparison.Ordinal);

    /// <summary>The buffer goes once the next submit has passed. Its id resolves until then, because a list recorded
    /// before this call still names it: a pass may grow a buffer an earlier pass of the same frame already bound.</summary>
    public void Destroy(BufferId b)
    {
        uint id = b.Value;
        if (!OnThread("Destroy") || !_buffers.TryGet(id, out VkBuf? g) || !_doomedBuffers.Add(id)) return;
        _deadBuffers[_deadBufferAt] = (id, g.Desc.Label);
        _deadBufferAt = (_deadBufferAt + 1) % DeadKept;
        Later(() =>
        {
            _doomedBuffers.Remove(id);
            _buffers.Remove(id, out _);
            InvalidateObject(g.Buffer.Handle);
            Vma.vmaDestroyBuffer(_vma, g.Buffer, g.Alloc);
        });
    }

    /// <summary>What a refusal calls a buffer id that no longer resolves: its label while it is among the last
    /// <see cref="DeadKept"/> destroyed.</summary>
    private string StaleBuffer(uint id)
    {
        for (int k = 1; k <= DeadKept; k++)
        {
            (uint dead, string label) = _deadBuffers[(_deadBufferAt - k + DeadKept) % DeadKept];
            if (dead == id && label != null) return $"stale buffer {label} (destroyed)";
        }
        return $"stale buffer {id}";
    }

    public void Destroy(ImageId i)
    {
        if (!OnThread("Destroy") || !_images.Remove(i.Value, out VkImg g)) return;
        InvalidateImageViews(g.View, g.MipViews, g.LayerViews);
        if (g.Group != null) Leave(g);
        _deadImages[_deadImageAt] = (i.Value, g.Desc.Label);
        _deadImageAt = (_deadImageAt + 1) % DeadKept;
        if (g.TransferAt > 0 && _transfer != null && !TransferPassed(g.TransferAt))
            _deadTransfer.Add((g.TransferAt, () => LaterThanBindless(() => Free(g))));
        else
            LaterThanBindless(() => Free(g));
    }

    /// <summary>What a refusal calls an image id that no longer resolves: its label while it is among the last
    /// <see cref="DeadKept"/> destroyed.</summary>
    private string StaleImage(ImageId i)
    {
        for (int k = 1; k <= DeadKept; k++)
        {
            (uint id, string label) = _deadImages[(_deadImageAt - k + DeadKept) % DeadKept];
            if (id == i.Value && label != null) return $"stale image {label} (destroyed)";
        }
        return $"stale image {i.Value}";
    }

    /// <summary>An image's views, the image and its memory. An alias member holds no allocation of its own, so only
    /// its image goes here and its group's memory goes with the group.</summary>
    private void Free(VkImg g)
    {
        FreeViews(g.View, g.MipViews, g.LayerViews);
        if (!g.Window) Vma.vmaDestroyImage(_vma, g.Image, g.Alloc);
    }

    public void Destroy(SamplerId s)
    {
        if (OnThread("Destroy") && _samplers.Remove(s.Value, out VkSampler v)) { InvalidateSampler(v.Handle); LaterThanBindless(() => _vkd.vkDestroySampler(v)); }
    }

    public void Destroy(ShaderId s)
    {
        if (!OnThread("Destroy") || !_shaders.Remove(s.Value, out VkShader v)) return;
        DropLibraries(s);
        RetireShaderModule(s, v.Module);
    }

    public void Destroy(PipelineId p)
    {
        if (!OnThread("Destroy") || !_pipelines.Remove(p.Value, out VkPipe v) || --v.Obj.Refs > 0) return;
        PipeObj o = v.Obj;
        o.Dead = true;
        if (o.Key != null) _shared.Remove(o.Key);
        Later(() => _vkd.vkDestroyPipeline(o.Handle));
    }

    /// <summary>A vertex layout to name in a <see cref="PipelineDesc"/>; held as declared, resolved per pipeline.</summary>
    internal VertexLayoutId CreateVertexLayout(in VertexLayoutDesc d)
    {
        if (!OnThread("CreateVertexLayout")) return default;
        foreach (VertexAttrib a in d.Attribs)
            if (AttribFormat(a) == VkFormat.Undefined || !VertexFormatOk(AttribFormat(a)))
                return Refused<VertexLayoutId>($"vertex layout {d.Label}: location {a.Location} as {a.Components} x {a.Type} cannot be a vertex attribute on this device");
        return new VertexLayoutId(_layouts.Add(d));
    }

    /// <summary>Free once no submit in flight can still reach it. Cold: a resize or a rebuild.</summary>
    private void Later(Action free) => _dead.Add((Next, free));

    /// <summary>Every death whose submit is past, in the order they were queued: an image's views and image are
    /// queued ahead of the memory they sit in, and a reverse drain would free that memory first.</summary>
    private void DrainDead()
    {
        int n = 0;
        while (n < _dead.Count && Passed(_dead[n].At)) _dead[n++].Free();
        if (n > 0) _dead.RemoveRange(0, n);
        if (_deadTransfer.Count > 0 && _transfer is QueueLane tr)
        {
            long done = RefreshLane(TimelineLane.Transfer, tr.Timeline);
            int keep = 0;
            for (int i = 0; i < _deadTransfer.Count; i++)
            {
                if (_deadTransfer[i].TransferAt <= done) _deadTransfer[i].Free();
                else _deadTransfer[keep++] = _deadTransfer[i];
            }
            if (keep < _deadTransfer.Count) _deadTransfer.RemoveRange(keep, _deadTransfer.Count - keep);
        }
    }

    /// <summary>Context loss or shutdown: wait the queue out and free every Vulkan object, the swapchain and the
    /// window's surface last but one.</summary>
    internal void Dispose()
    {
        _vkd.vkDeviceWaitIdle();
        DisposeLibraries();
        foreach (WhenDoneCall c in _held.WhenDone) c.Fn(c.Arg, false);
        _held.WhenDone.Clear();
        RefuseWhenDone();
        DisposeFsr();
        DisposeDof();
        SavePipelineCache(wait: true);
        foreach (var d in _deadTransfer) d.Free();
        _deadTransfer.Clear();
        foreach (var d in _dead) d.Free();
        _dead.Clear();
        foreach (var d in _bindless.Behind) d.Free();
        _bindless.Behind.Clear();
        // the window's images go with the swapchain below
        foreach (VkImg g in _images.Live()) if (!g.Window) Free(g);
        foreach (AliasGroup g in _alias.Values)
        {
            VmaAllocation ga = g.Alloc;
            if (ga.IsNotNull) Vma.vmaFreeMemory(_vma, ga);
            cxrs_vk_alias_free(g.State);
        }
        foreach (VkBuf b in _buffers.Live()) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
        foreach (VkSampler v in _samplers.Live()) _vkd.vkDestroySampler(v);
        foreach (VkShader v in _shaders.Live()) _vkd.vkDestroyShaderModule(v.Module);
        var compiled = new HashSet<PipeObj>();
        foreach (VkPipe v in _pipelines.Live())
            if (compiled.Add(v.Obj)) _vkd.vkDestroyPipeline(v.Obj.Handle);
        foreach (VkPipeline p in _warmCompute.Values) _vkd.vkDestroyPipeline(p);
        _warmCompute.Clear();
        MergeWarmComputeCaches();
        foreach (Slot s in _slots)
            if (s.Stage.IsNotNull) Vma.vmaDestroyBuffer(_vma, s.Stage, s.StageAlloc);
        _vkd.vkDestroySemaphore(_timeline);
        foreach (VkSemaphore a in _scr.Acquire) _vkd.vkDestroySemaphore(a);
        DropSwapchain();
        DisposeLatency();
        _vkd.vkDestroyCommandPool(_cmdPool);
        DisposeLane(_async);
        DisposeLane(_transfer);
        _vkd.vkDestroySampler(_nearest);
        foreach (UploadBlock b in _upload.Blocks) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
        foreach (UploadBlock b in _upload.Spare) Vma.vmaDestroyBuffer(_vma, b.Buffer, b.Alloc);
        DisposeAsyncUploads();
        Vma.vmaDestroyPool(_vma, _stagePool);
        _vkd.vkDestroyPipelineLayout(_pipeLayout);
        if (_pipeCache.IsNotNull) _vkd.vkDestroyPipelineCache(_pipeCache);
        DisposeTiming();
        DisposeFault();
        _vkd.vkDestroyDescriptorPool(new VkDescriptorPool(cxrs_vk_set_pool_current(_setsPool)));
        ulong sparePool;
        while (cxrs_vk_set_pool_pop_spare(_setsPool, &sparePool) != 0) _vkd.vkDestroyDescriptorPool(new VkDescriptorPool(sparePool));
        cxrs_vk_set_pool_free(_setsPool);
        cxrs_vk_barriers_free(_barriers);
        cxrs_vk_slot_lane_free(_gfxSlots);
        cxrs_vk_timeline_free(_tl);
        cxrs_vk_frame_hold_free(_frameHold);
        _images.Dispose();
        _buffers.Dispose();
        _samplers.Dispose();
        _shaders.Dispose();
        _pipelines.Dispose();
        _layouts.Dispose();
        _vkd.vkDestroyDescriptorPool(_bindlessPool);
        _vkd.vkDestroyDescriptorSetLayout(_bindlessLayout);
        _vkd.vkDestroyDescriptorSetLayout(_setLayout);
        Vma.vmaDestroyAllocator(_vma);
        _vkd.vkDestroyDevice();
        DisposeDebugMessenger();
        _vki.vkDestroyInstance();
        _log.Info("VkBackend: disposed -- the device and every object on it");
    }

    private bool OnThread(string what)
        => Environment.CurrentManagedThreadId == _thread
        || Fault($"{what} on thread {Environment.CurrentManagedThreadId}; the device belongs to thread {_thread}");

    private T Refused<T>(string why) where T : struct { Fault(why); return default; }

    /// <summary>A refusal for want of room on every heap: logged, and <see cref="LastRefusalWasRoom"/> reads true.</summary>
    private T RefusedForRoom<T>(string why) where T : struct { Fault(why); _lastNoRoom = true; return default; }

    private bool Fault(string why)
    {
        _lastFault = why;
        _lastNoRoom = false;
        if (++_faults <= LoggedFaults)
            _log.Always($"VkBackend: REFUSED {why}" + (_faults == LoggedFaults ? " -- further refusals are only counted" : ""));
        return false;
    }

    /// <summary>True while <see cref="Fault(string)"/> still logs: a path hot enough that interpolating a message
    /// per call would cost it builds the message only then, and counts the refusal with <see cref="Fault()"/>.</summary>
    private bool Logging => _faults < LoggedFaults;

    /// <summary>A refusal counted with no message built.</summary>
    private bool Fault() { _faults++; return false; }

    private static VkCompareOp Compare(CompareOp c) => c switch
    {
        CompareOp.Equal => VkCompareOp.Equal,
        CompareOp.Greater => VkCompareOp.Greater,
        CompareOp.GreaterEqual => VkCompareOp.GreaterOrEqual,
        CompareOp.Always => VkCompareOp.Always,
        _ => VkCompareOp.LessOrEqual,
    };
}
