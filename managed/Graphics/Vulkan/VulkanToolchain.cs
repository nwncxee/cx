using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Graphics;

/// <summary>The GPU toolchain shipped beside the extender: shaderc, which turns a stage's GLSL into SPIR-V while the
/// game runs, and the Vulkan memory allocator. The Rust toolchain (<c>cxrs_vk_tc_*</c>) loads and calls both; this
/// names the on-disk SPIR-V cache folder to it (Rust keys, reads, writes and sweeps the module files) and runs the
/// precompile workers its entry points are called on.</summary>
public static unsafe partial class VulkanToolchain
{
    /// <summary>The memory allocator's own leaf, named apart because its VIRTUAL blocks are CPU bookkeeping a
    /// caller may want before any backend has brought the rest up (the mesh arena's placement).</summary>
    internal static readonly string VmaLibrary = OperatingSystem.IsWindows() ? "vma.dll" : "libvma.so";

    /// <summary>The shaderc shared library leaf name for the current OS.</summary>
    internal static readonly string ShadercLibrary = OperatingSystem.IsWindows() ? "shaderc_shared.dll" : "libshaderc_shared.so";

    /// <summary>The native libraries the build scripts stage beside us, by the leaf name each OS loads.
    /// The Vulkan loader itself is not here: it belongs to the machine, and the Rust toolchain finds it.</summary>
    internal static readonly string[] Libraries = [ShadercLibrary, VmaLibrary];

    /// <summary>The folder the extender was installed into: the one the launcher loaded it from, or the
    /// host's own when nothing says (the Windows proxy, which the game loads from beside nwmain.exe).</summary>
    internal static string InstallFolder =>
        HostEnv.ManagedLibrary is { Length: > 0 } m
            ? Path.GetDirectoryName(Path.GetFullPath(m)) ?? AppContext.BaseDirectory
            : AppContext.BaseDirectory;

    /// <summary>True when the staged <paramref name="leaf"/> loads from the install folder. Also hands that folder
    /// to the Rust toolchain once (<see cref="Init"/>), which opens the same files for every compile and device.</summary>
    internal static bool Load(string leaf)
    {
        bool staged = NativeLibrary.TryLoad(Path.Combine(InstallFolder, leaf), out _);
        Init();
        return staged;
    }

    /// <summary>Where each kind of GL binding point lands in the one descriptor set: GL numbers samplers, uniform
    /// blocks, storage blocks and images apart, Vulkan in one space, so each kind is shifted past the last.</summary>
    internal const uint SampledBase = 0, UniformBase = 48, StorageBase = 64, ImageBase = 80;

    /// <summary>The second descriptor set: one variable-length array of 2D samplers a bindless handle indexes
    /// (<c>VkBackend.Bindless</c>). Set 0 is the per-bind set the binding bases above lay out.</summary>
    internal const uint BindlessSet = 1;

    private sealed class ToolchainState
    {
        /// <summary>0 before <see cref="Init"/>, 1 when the loader, shaderc and VMA all loaded, 2 when one was refused.</summary>
        public int Loaded;
        public string Refusal = "";
        public readonly object InitLock = new();
        /// <summary>The cache folder last handed to the Rust toolchain (<see cref="SyncCacheDir"/>).</summary>
        public string? CacheDir;
    }

    private static readonly ToolchainState _state = new();

    /// <summary>Hands the install folder to the Rust toolchain, once per process (its first call wins). True when the
    /// Vulkan loader, shaderc and VMA all loaded; <see cref="Refusal"/> says why not.</summary>
    internal static bool Init()
    {
        int loaded = Volatile.Read(ref _state.Loaded);
        if (loaded != 0) return loaded == 1;
        lock (_state.InitLock)
        {
            if (_state.Loaded != 0) return _state.Loaded == 1;
            byte[] folder = Encoding.UTF8.GetBytes(InstallFolder);
            byte ok;
            fixed (byte* p = folder) ok = VkNative.cxrs_vk_tc_init(p, (nuint)folder.Length);
            _state.Refusal = ok != 0 ? "" : VkNative.Text(&VkNative.cxrs_vk_tc_refusal);
            RustHost.ProgSetNotice(CX.Alloy.LightmapBake.CompileNotice);
            Volatile.Write(ref _state.Loaded, ok != 0 ? 1 : 2);
        }
        // shaderc and the module cache need no Vulkan loader: the folder is named whatever else was refused
        SyncCacheDir();
        return Volatile.Read(ref _state.Loaded) == 1;
    }

    /// <summary>Why the toolchain refused a library, empty when it loaded every one (or before <see cref="Init"/>).</summary>
    internal static string Refusal => _state.Refusal;

    /// <summary>GLSL to a SPIR-V module for the Vulkan 1.3 environment -- which the specification pins to SPIR-V
    /// 1.6 -- with GL's binding spaces shifted apart (<see cref="UniformBase"/>) and unlocated stage inputs and
    /// outputs numbered in declaration order. Returns null and fills <paramref name="error"/> with shaderc's own
    /// diagnostic when the source is refused.</summary>
    internal static byte[]? Compile(string source, string name, ShaderStage kind, out string error)
        => CompileCore(source, name, kind, notify: true, out error);

    /// <summary>Background-thread variant of <see cref="Compile"/> that skips the UI <c>CompileNotice</c>; the same
    /// Rust cache key, <c>#include</c> refusal and callback-free shaderc invocation.</summary>
    internal static byte[]? CompileOffThread(string source, string name, ShaderStage kind, out string error)
        => CompileCore(source, name, kind, notify: false, out error);

    /// <summary>The toolchain and its cache folder are named to Rust: ahead of a compile, here or by Rust itself.</summary>
    internal static void Prepare()
    {
        Init();
        SyncCacheDir();
    }

    private static byte[]? CompileCore(string source, string name, ShaderStage kind, bool notify, out string error)
    {
        Prepare();
        byte[] src = Encoding.UTF8.GetBytes(source), label = Encoding.UTF8.GetBytes(name);
        IntPtr r = CompileNative(src, label, kind, notify);
        // A stage no cache holds comes back uncompiled with a notice owed: the notice goes up before the compile.
        if (notify && r != IntPtr.Zero && VkNative.cxrs_vk_tc_result_notice(r) != 0)
        {
            VkNative.cxrs_vk_tc_result_free(r);
            CX.Alloy.LightmapBake.CompileNotice();
            r = CompileNative(src, label, kind, notify: false);
        }
        byte[]? spirv = Take(r, out error);
        DrainCacheDamage();
        return spirv;
    }

    /// <summary>Moves the names of the damaged files the Rust toolchain threw away into <see cref="CacheFile"/>'s
    /// tally, which says them in its one line. Allocates nothing when there are none.</summary>
    internal static void DrainCacheDamage()
    {
        const int cap = 1024;
        byte* buf = stackalloc byte[cap];
        for (nuint len; (len = VkNative.cxrs_vk_tc_take_cache_damage(buf, cap)) != 0;)
            foreach (string leaf in VkNative.Utf8(buf, len).Split('\n', StringSplitOptions.RemoveEmptyEntries)) CacheFile.NoteDamaged(leaf);
    }

    /// <summary>One <c>cxrs_vk_tc_compile</c>: the Rust toolchain refuses an unresolved <c>#include</c>, answers from its
    /// resident cache and then the module file in <see cref="ShaderCache.Dir"/>, and only then compiles and writes
    /// that file. <paramref name="notify"/> asks it to stop short of a compile so the notice can go up first.</summary>
    private static IntPtr CompileNative(byte[] src, byte[] label, ShaderStage kind, bool notify)
    {
        fixed (byte* s = src)
        fixed (byte* l = label)
            return VkNative.cxrs_vk_tc_compile(s, (nuint)src.Length, l, (nuint)label.Length, (byte)kind, notify ? (byte)1 : (byte)0);
    }

    /// <summary>Names <see cref="ShaderCache.Dir"/> to the Rust toolchain when it is not the folder it was last given:
    /// before the first compile, and again after the user folders move (Rust sweeps a folder it is newly given).
    /// Needs only <see cref="Init"/> to have run, not every library to have loaded: a machine with no Vulkan loader
    /// still compiles and caches.</summary>
    private static void SyncCacheDir()
    {
        if (Volatile.Read(ref _state.Loaded) == 0) return;
        string dir = ShaderCache.Dir;
        if (string.Equals(Volatile.Read(ref _state.CacheDir), dir, StringComparison.Ordinal)) return;
        byte[] utf8 = Encoding.UTF8.GetBytes(dir);
        byte ok;
        fixed (byte* p = utf8) ok = VkNative.cxrs_vk_tc_set_cache_dir(p, (nuint)utf8.Length);
        if (ok != 0) Volatile.Write(ref _state.CacheDir, dir);
    }

    /// <summary>Once a frame, on the main thread: damaged modules handed to <see cref="CacheFile"/>'s tally, and the
    /// "Compiling shaders" notice for compiles Rust ran without asking first. Allocates nothing when there is
    /// nothing to say.</summary>
    internal static void AfterFrame()
    {
        DrainCacheDamage();
        if (VkNative.cxrs_vk_tc_take_notices() != 0) CX.Alloy.LightmapBake.CompileNotice();
    }

    /// <summary>Compiles every uncached stage in <paramref name="stages"/> in parallel across CPU worker threads into
    /// the Rust toolchain's resident cache (which also writes each module file), so later <see cref="Compile"/>
    /// calls hit at once. Rust says which stages miss; no-op when none does.</summary>
    internal static void PrecompileBatch(ReadOnlySpan<(string Source, string Name, ShaderStage Kind)> stages)
    {
        if (stages.Length == 0) return;
        Init();   // shaderc alone compiles the batch: a refused loader or VMA does not stop it
        SyncCacheDir();
        int n = stages.Length;
        var all = new VkNative.StageSourceFfi[n];
        var srcPins = new GCHandle[n];
        var namePins = new GCHandle[n];
        try
        {
            for (int i = 0; i < n; i++)
            {
                var s = stages[i];
                byte[] src = Encoding.UTF8.GetBytes(s.Source ?? ""), name = Encoding.UTF8.GetBytes(s.Name ?? "");
                srcPins[i] = GCHandle.Alloc(src, GCHandleType.Pinned);
                namePins[i] = GCHandle.Alloc(name, GCHandleType.Pinned);
                all[i] = new VkNative.StageSourceFfi
                {
                    Source = srcPins[i].AddrOfPinnedObject(), SourceLen = (nuint)src.Length,
                    Name = namePins[i].AddrOfPinnedObject(), NameLen = (nuint)name.Length, Kind = (byte)s.Kind,
                };
            }
            var missed = new byte[n];
            uint count;
            fixed (VkNative.StageSourceFfi* p = all)
            fixed (byte* m = missed)
                count = VkNative.cxrs_vk_tc_precompile_misses(p, (nuint)n, m);
            if (count == 0) return;
            var todo = new VkNative.StageSourceFfi[count];
            for (int i = 0, k = 0; i < n && k < todo.Length; i++) if (missed[i] != 0) todo[k++] = all[i];
            CX.Alloy.LightmapBake.CompileNotice();
            int workers = Math.Max(1, RustHost.P16TcPrecompileWorkers(todo.Length, Environment.ProcessorCount));
            if (workers == 1) PrecompileShare(todo, 0, 1);
            else
            {
                var threads = new Thread[workers];
                for (int w = 0; w < workers; w++)
                {
                    int share = w;
                    threads[w] = new Thread(() => PrecompileShare(todo, share, workers)) { Name = $"cx-shaderc-{w}", IsBackground = true };
                    threads[w].Start();
                }
                for (int w = 0; w < workers; w++) threads[w].Join();
            }
        }
        finally
        {
            for (int k = 0; k < n; k++)
            {
                if (srcPins[k].IsAllocated) srcPins[k].Free();
                if (namePins[k].IsAllocated) namePins[k].Free();
            }
        }
    }

    /// <summary>Every <paramref name="of"/>-th stage from <paramref name="share"/>, compiled into the Rust resident cache in
    /// one <c>cxrs_vk_tc_precompile</c> call. Runs on a precompile worker; the caller keeps the strings pinned.</summary>
    private static void PrecompileShare(VkNative.StageSourceFfi[] todo, int share, int of)
    {
        int n = (todo.Length - share + of - 1) / of;
        if (n <= 0) return;
        var mine = new VkNative.StageSourceFfi[n];
        for (int k = 0, i = share; k < n; k++, i += of) mine[k] = todo[i];
        fixed (VkNative.StageSourceFfi* p = mine) VkNative.cxrs_vk_tc_precompile(p, (nuint)n);
    }

    /// <summary>Returns cached SPIR-V bytes for (<paramref name="source"/>, <paramref name="kind"/>) without compiling,
    /// from the Rust toolchain's resident cache. Null if it does not hold it.</summary>
    internal static byte[]? TryGetCached(string source, ShaderStage kind) => TryCachedNative(source, kind);

    /// <summary>Stages shaderc compiled this session, the caches having none (the Rust toolchain's count).</summary>
    internal static int FreshCompiles => (int)Math.Min(VkNative.cxrs_vk_tc_fresh_compiles(), int.MaxValue);

    /// <summary>Where the module for this source and kind lives on disk, as the Rust toolchain keys it; empty before
    /// <see cref="Init"/>. For the cache self-checks, which plant and damage that file.</summary>
    internal static string CachePath(string source, ShaderStage kind)
    {
        Init();
        SyncCacheDir();
        byte[] src = Encoding.UTF8.GetBytes(source);
        const int cap = 1024;
        byte* buf = stackalloc byte[cap];
        nuint len;
        fixed (byte* s = src) len = VkNative.cxrs_vk_tc_cache_path(s, (nuint)src.Length, (byte)kind, buf, cap);
        return len <= cap ? VkNative.Utf8(buf, len) : "";
    }

    /// <summary>True when <paramref name="source"/> contains a preprocessor <c>#include</c> directive outside GLSL
    /// line and block comments. Every CX and hosted-engine include must be resolved before reaching shaderc.</summary>
    internal static bool HasUnresolvedInclude(ReadOnlySpan<char> source)
        => RustHost.P16TcHasUnresolvedInclude(source);

    /// <summary>True iff packed Vulkan API version <paramref name="api"/> is at least <c>major.minor.patch</c>.</summary>
    internal static bool VersionAtLeast(uint api, uint major, uint minor, uint patch = 0)
        => RustHost.P16TcVersionAtLeast(api, major, minor, patch);

    /// <summary>GL-style vendor label for PCI <paramref name="vendorId"/> (<c>0x10DE</c>/<c>0x1002</c>/<c>0x8086</c>).</summary>
    internal static string VendorName(uint vendorId) => RustHost.P16TcVendorLabel(vendorId);

    /// <summary>Physical device preference rank (discrete &gt; integrated &gt; virtual &gt; other).</summary>
    internal static int DeviceRank(uint deviceType) => RustHost.P16TcDeviceRank(deviceType);

    /// <summary>True iff two 16-byte Vulkan device UUID spans match byte-for-byte.</summary>
    internal static bool UuidMatches(ReadOnlySpan<byte> a, ReadOnlySpan<byte> b) => RustHost.P16TcUuidMatches(a, b);

    /// <summary>Score a candidate physical device (<c>-1</c> when ineligible; UUID match outranks non-match).</summary>
    internal static int ScoreDevice(uint deviceType, uint apiVersion, bool uuidMatched, bool hasRequired)
        => RustHost.P16TcScoreDevice(deviceType, apiVersion, uuidMatched, hasRequired);

    /// <summary>True iff <paramref name="bytes"/> carries a valid SPIR-V 1.6 module header.</summary>
    internal static bool SpirvHeaderValid(ReadOnlySpan<byte> bytes) => RustHost.P16TcSpirvHeaderValid(bytes);

    /// <summary>The Rust toolchain's resident module for this stage, or null on a miss.</summary>
    private static byte[]? TryCachedNative(string source, ShaderStage kind)
    {
        if (Volatile.Read(ref _state.Loaded) == 0) return null;
        byte[] src = Encoding.UTF8.GetBytes(source);
        IntPtr r;
        fixed (byte* s = src) r = VkNative.cxrs_vk_tc_try_cached(s, (nuint)src.Length, (byte)kind);
        return r == IntPtr.Zero ? null : Take(r, out _);
    }

    /// <summary>A compile result's module copied out (null when refused, with the toolchain's reason), the result freed.</summary>
    private static byte[]? Take(IntPtr r, out string error)
    {
        if (r == IntPtr.Zero)
        {
            error = "the toolchain refused the compile's arguments";
            return null;
        }
        try
        {
            nuint len;
            byte* spv = VkNative.cxrs_vk_tc_result_spirv(r, &len);
            if (spv != null && len > 0 && len <= int.MaxValue)
            {
                error = "";
                return Native.Bytes((IntPtr)spv, (int)len).ToArray();
            }
            error = VkNative.Text(r, &VkNative.cxrs_vk_tc_result_error);
            if (error.Length == 0) error = "shaderc returned empty bytecode";
            return null;
        }
        finally { VkNative.cxrs_vk_tc_result_free(r); }
    }
}
