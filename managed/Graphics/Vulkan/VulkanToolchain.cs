using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using Vortice.ShaderCompiler;

namespace CX.Graphics;

/// <summary>The GPU toolchain shipped beside the extender: shaderc, which turns a stage's GLSL into SPIR-V
/// while the game runs, and the Vulkan memory allocator. Nothing here renders -- the Vulkan backend is its
/// own work, and this is the loader and the compiler call it will be built on.</summary>
public static unsafe partial class VulkanToolchain
{
    /// <summary>The memory allocator's own leaf, named apart because its VIRTUAL blocks are CPU bookkeeping a
    /// caller may want before any backend has brought the rest up (the mesh arena's placement).</summary>
    internal static readonly string VmaLibrary = OperatingSystem.IsWindows() ? "vma.dll" : "libvma.so";

    /// <summary>The native libraries the build scripts stage beside us, by the leaf name each OS loads.
    /// The Vulkan loader itself is not here: it belongs to the machine, and the bindings find it.</summary>
    internal static readonly string[] Libraries = OperatingSystem.IsWindows()
        ? ["shaderc_shared.dll", VmaLibrary]
        : ["libshaderc_shared.so", VmaLibrary];

    /// <summary>The folder the extender was installed into: the one the launcher loaded it from, or the
    /// host's own when nothing says (the Windows proxy, which the game loads from beside nwmain.exe).</summary>
    internal static string InstallFolder =>
        HostEnv.ManagedLibrary is { Length: > 0 } m
            ? Path.GetDirectoryName(Path.GetFullPath(m)) ?? AppContext.BaseDirectory
            : AppContext.BaseDirectory;

    /// <summary>Loads one staged library by absolute path, so the by-soname load inside the bindings finds
    /// ours and no system copy can answer instead. Idempotent; the handle lives for the session.</summary>
    internal static bool Load(string leaf) =>
        NativeLibrary.TryLoad(Path.Combine(InstallFolder, leaf), out _);

    /// <summary>Where each kind of GL binding point lands in the one descriptor set: GL numbers samplers, uniform
    /// blocks, storage blocks and images apart, Vulkan in one space, so each kind is shifted past the last.</summary>
    internal const uint SampledBase = 0, UniformBase = 48, StorageBase = 64, ImageBase = 80;

    /// <summary>The second descriptor set: one variable-length array of 2D samplers a bindless handle indexes
    /// (<c>VkBackend.Bindless</c>). Set 0 is the per-bind set the binding bases above lay out.</summary>
    internal const uint BindlessSet = 1;

    private sealed class ToolchainState
    {
        public int FreshCompiles;
        public readonly ConcurrentDictionary<ulong, byte[]> MemCache = new();
    }

    private static readonly ToolchainState _state = new();

    /// <summary>GLSL to a SPIR-V module through the staged shaderc, for the Vulkan 1.3 environment -- which
    /// the specification pins to SPIR-V 1.6 -- with GL's binding spaces shifted apart (<see cref="UniformBase"/>)
    /// and unlocated stage inputs and outputs numbered in declaration order. Returns null and fills
    /// <paramref name="error"/> with shaderc's own diagnostic when the source is refused.</summary>
    internal static byte[]? Compile(string source, string name, ShaderKind kind, out string error)
    {
        ulong key = CacheKey(source, kind);
        string cached = Path.Combine(ShaderCache.Dir, $"vk-{key:x16}.spv");
        if (Cached(cached) is { } hit)
        {
            error = "";
            return hit;
        }
        CX.Alloy.LightmapBake.CompileNotice();
        Interlocked.Increment(ref _state.FreshCompiles);
        byte[]? spirv = CompileFresh(source, name, kind, out error);
        if (spirv != null)
            CacheFile.Write(cached, spirv);
        return spirv;
    }

    /// <summary>Compiles every uncached stage in <paramref name="stages"/> in parallel across CPU worker threads,
    /// populating both the in-memory and on-disk SPIR-V caches so subsequent <see cref="Compile"/> calls hit
    /// immediately. No-op when every stage is already cached.</summary>
    internal static void PrecompileBatch(ReadOnlySpan<(string Source, string Name, ShaderKind Kind)> stages)
    {
        if (stages.Length == 0) return;
        string dir = ShaderCache.Dir;
        List<(ulong Key, string Path, string Source, string Name, ShaderKind Kind)>? misses = null;
        HashSet<ulong>? seen = null;
        for (int i = 0; i < stages.Length; i++)
        {
            var s = stages[i];
            if (string.IsNullOrEmpty(s.Source)) continue;
            ulong key = CacheKey(s.Source, s.Kind);
            if (_state.MemCache.ContainsKey(key)) continue;
            if (seen != null && !seen.Add(key)) continue;
            string cached = Path.Combine(dir, $"vk-{key:x16}.spv");
            if (Cached(cached) is { } hit)
            {
                _state.MemCache.TryAdd(key, hit);
                continue;
            }
            seen ??= [key];
            misses ??= new();
            misses.Add((key, cached, s.Source, s.Name, s.Kind));
        }
        if (misses == null || misses.Count == 0) return;
        CX.Alloy.LightmapBake.CompileNotice();
        int workers = Math.Clamp(Math.Min(misses.Count, Environment.ProcessorCount), 1, 12);
        if (workers == 1)
        {
            using var compiler = new Compiler();
            for (int i = 0; i < misses.Count; i++)
                CompileOne(compiler, misses[i]);
            return;
        }
        int next = -1;
        var threads = new Thread[workers];
        for (int w = 0; w < workers; w++)
        {
            threads[w] = new Thread(() =>
            {
                using var compiler = new Compiler();
                while (true)
                {
                    int idx = Interlocked.Increment(ref next);
                    if (idx >= misses.Count) break;
                    CompileOne(compiler, misses[idx]);
                }
            })
            { Name = $"cx-shaderc-{w}", IsBackground = true };
            threads[w].Start();
        }
        for (int w = 0; w < workers; w++) threads[w].Join();
    }

    private static void CompileOne(Compiler compiler, (ulong Key, string Path, string Source, string Name, ShaderKind Kind) item)
    {
        Interlocked.Increment(ref _state.FreshCompiles);
        byte[]? spirv = CompileWith(compiler, item.Source, item.Name, item.Kind, out _);
        if (spirv != null)
        {
            _state.MemCache.TryAdd(item.Key, spirv);
            CacheFile.Write(item.Path, spirv);
        }
    }

    /// <summary>Returns cached SPIR-V bytes for (<paramref name="source"/>, <paramref name="kind"/>) from the
    /// in-memory cache without compiling, or null if not present.</summary>
    internal static byte[]? TryGetCached(string source, ShaderKind kind)
        => _state.MemCache.TryGetValue(CacheKey(source, kind), out byte[]? spirv) ? spirv : null;

    /// <summary>Stages shaderc compiled this session, the disk cache having none.</summary>
    internal static int FreshCompiles => Volatile.Read(ref _state.FreshCompiles);

    /// <summary>Bumped whenever <see cref="CompileFresh"/>'s options change: a module cached under the old ones is
    /// then never read.</summary>
    private const ulong CacheVersion = 1;

    /// <summary>The cache key of one stage: its exact text, its kind and <see cref="CacheVersion"/>.</summary>
    private static ulong CacheKey(string source, ShaderKind kind)
        => CX.Alloy.Mdl.MdlParser.ContentHash(System.Runtime.InteropServices.MemoryMarshal.AsBytes(source.AsSpan()))
           ^ ((ulong)kind + 1) * 0x9E3779B97F4A7C15UL ^ CacheVersion;   // not-an-offset: golden-ratio hash multiplier

    /// <summary>A cached module, touched so the sweep keeps it; null when there is none, or CacheFile refused the file.</summary>
    private static byte[]? Cached(string path)
    {
        try
        {
            if (CacheFile.Read(path) is not { } b) return null;
            File.SetLastWriteTimeUtc(path, DateTime.UtcNow);
            return b;
        }
        catch (IOException) { return null; } catch (UnauthorizedAccessException) { return null; }
    }

    /// <summary><paramref name="s"/> with each non-ASCII character as a space. GLSL allows one only in a comment, and the
    /// binding hands shaderc the text's length in UTF-16 characters, so each multi-byte one cut its tail short.</summary>
    private static string Ascii(string s) => System.Text.Ascii.IsValid(s) ? s
        : string.Create(s.Length, s, static (d, src) => { for (int i = 0; i < d.Length; i++) d[i] = char.IsAscii(src[i]) ? src[i] : ' '; });

    /// <summary>The compile itself, uncached.</summary>
    private static byte[]? CompileFresh(string source, string name, ShaderKind kind, out string error)
    {
        using var compiler = new Compiler();
        return CompileWith(compiler, source, name, kind, out error);
    }

    private static byte[]? CompileWith(Compiler compiler, string source, string name, ShaderKind kind, out string error)
    {
        var options = new CompilerOptions { ShaderStage = kind, TargetEnv = TargetEnvironmentVersion.Vulkan_1_3, AutoMapLocations = true };
        options.Bindings.Add(new BindingBase(UniformKind.Buffer, UniformBase));
        options.Bindings.Add(new BindingBase(UniformKind.StorageBuffer, StorageBase));
        options.Bindings.Add(new BindingBase(UniformKind.Image, ImageBase));
        CompileResult result = compiler.Compile(Ascii(source), name, options);
        if (result.Status == CompilationStatus.Success)
        {
            error = "";
            return result.Bytecode;
        }
        error = string.IsNullOrEmpty(result.ErrorMessage) ? result.Status.ToString() : result.ErrorMessage;
        return null;
    }
}
