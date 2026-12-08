using System;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Framework;
using CX.Rhi;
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

    /// <summary>The shaderc shared library leaf name for the current OS.</summary>
    internal static readonly string ShadercLibrary = OperatingSystem.IsWindows() ? "shaderc_shared.dll" : "libshaderc_shared.so";

    /// <summary>The native libraries the build scripts stage beside us, by the leaf name each OS loads.
    /// The Vulkan loader itself is not here: it belongs to the machine, and the bindings find it.</summary>
    internal static readonly string[] Libraries = [ShadercLibrary, VmaLibrary];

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

    /// <summary>Direct C API bindings into the staged <c>shaderc_shared</c> library. Calling shaderc directly
    /// without <c>shaderc_compile_options_set_include_callbacks</c> guarantees shaderc can never open files on
    /// disk, unlike <see cref="Vortice.ShaderCompiler.Compiler"/> which always installs a filesystem resolver.</summary>
    private sealed class ShadercApi
    {
        public readonly delegate* unmanaged[Cdecl]<IntPtr> CompilerInitialize;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, void> CompilerRelease;
        public readonly delegate* unmanaged[Cdecl]<IntPtr> OptionsInitialize;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, void> OptionsRelease;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, int, uint, void> OptionsSetTargetEnv;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, byte, void> OptionsSetAutoMapLocations;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, int, uint, void> OptionsSetBindingBase;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, byte*, nuint, int, byte*, byte*, IntPtr, IntPtr> CompileIntoSpv;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, int> ResultGetStatus;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, nuint> ResultGetLength;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, byte*> ResultGetBytes;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, byte*> ResultGetErrorMessage;
        public readonly delegate* unmanaged[Cdecl]<IntPtr, void> ResultRelease;

        public ShadercApi(IntPtr lib)
        {
            CompilerInitialize = (delegate* unmanaged[Cdecl]<IntPtr>)NativeLibrary.GetExport(lib, "shaderc_compiler_initialize");
            CompilerRelease = (delegate* unmanaged[Cdecl]<IntPtr, void>)NativeLibrary.GetExport(lib, "shaderc_compiler_release");
            OptionsInitialize = (delegate* unmanaged[Cdecl]<IntPtr>)NativeLibrary.GetExport(lib, "shaderc_compile_options_initialize");
            OptionsRelease = (delegate* unmanaged[Cdecl]<IntPtr, void>)NativeLibrary.GetExport(lib, "shaderc_compile_options_release");
            OptionsSetTargetEnv = (delegate* unmanaged[Cdecl]<IntPtr, int, uint, void>)NativeLibrary.GetExport(lib, "shaderc_compile_options_set_target_env");
            OptionsSetAutoMapLocations = (delegate* unmanaged[Cdecl]<IntPtr, byte, void>)NativeLibrary.GetExport(lib, "shaderc_compile_options_set_auto_map_locations");
            OptionsSetBindingBase = (delegate* unmanaged[Cdecl]<IntPtr, int, uint, void>)NativeLibrary.GetExport(lib, "shaderc_compile_options_set_binding_base");
            CompileIntoSpv = (delegate* unmanaged[Cdecl]<IntPtr, byte*, nuint, int, byte*, byte*, IntPtr, IntPtr>)NativeLibrary.GetExport(lib, "shaderc_compile_into_spv");
            ResultGetStatus = (delegate* unmanaged[Cdecl]<IntPtr, int>)NativeLibrary.GetExport(lib, "shaderc_result_get_compilation_status");
            ResultGetLength = (delegate* unmanaged[Cdecl]<IntPtr, nuint>)NativeLibrary.GetExport(lib, "shaderc_result_get_length");
            ResultGetBytes = (delegate* unmanaged[Cdecl]<IntPtr, byte*>)NativeLibrary.GetExport(lib, "shaderc_result_get_bytes");
            ResultGetErrorMessage = (delegate* unmanaged[Cdecl]<IntPtr, byte*>)NativeLibrary.GetExport(lib, "shaderc_result_get_error_message");
            ResultRelease = (delegate* unmanaged[Cdecl]<IntPtr, void>)NativeLibrary.GetExport(lib, "shaderc_result_release");
        }
    }

    private sealed class ToolchainState
    {
        public int FreshCompiles;
        public readonly ConcurrentDictionary<string, byte[]> MemCache = new(StringComparer.Ordinal);
        public readonly object ShadercLock = new();
        public ShadercApi? Shaderc;
    }

    private static readonly ToolchainState _state = new();

    private static ShadercApi? ResolveShaderc()
    {
        ShadercApi? api = Volatile.Read(ref _state.Shaderc);
        if (api != null) return api;
        lock (_state.ShadercLock)
        {
            api = _state.Shaderc;
            if (api != null) return api;
            if (!NativeLibrary.TryLoad(Path.Combine(InstallFolder, ShadercLibrary), out IntPtr lib))
                return null;
            api = new ShadercApi(lib);
            Volatile.Write(ref _state.Shaderc, api);
            return api;
        }
    }

    /// <summary>GLSL to a SPIR-V module through the staged shaderc, for the Vulkan 1.3 environment -- which
    /// the specification pins to SPIR-V 1.6 -- with GL's binding spaces shifted apart (<see cref="UniformBase"/>)
    /// and unlocated stage inputs and outputs numbered in declaration order. Returns null and fills
    /// <paramref name="error"/> with shaderc's own diagnostic when the source is refused.</summary>
    internal static byte[]? Compile(string source, string name, ShaderKind kind, out string error)
        => CompileCore(source, name, kind, notify: true, out error);

    /// <summary>Background-thread variant of <see cref="Compile"/> that skips UI <c>CompileNotice</c> while
    /// enforcing the exact same cache key, <c>#include</c> rejection, and callback-free shaderc invocation.</summary>
    internal static byte[]? CompileOffThread(string source, string name, ShaderKind kind, out string error)
        => CompileCore(source, name, kind, notify: false, out error);

    private static byte[]? CompileCore(string source, string name, ShaderKind kind, bool notify, out string error)
    {
        if (HasUnresolvedInclude(source))
        {
            error = $"refused '{name}': unresolved #include directive after CX splice";
            return null;
        }
        string key = CacheKey(source, kind);
        string cached = Path.Combine(ShaderCache.Dir, $"vk-{key}.spv");
        if (Cached(cached) is { } hit)
        {
            error = "";
            return hit;
        }
        if (notify) CX.Alloy.LightmapBake.CompileNotice();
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
        List<(string Key, string Path, string Source, string Name, ShaderKind Kind)>? misses = null;
        HashSet<string>? seen = null;
        for (int i = 0; i < stages.Length; i++)
        {
            var s = stages[i];
            if (string.IsNullOrEmpty(s.Source) || HasUnresolvedInclude(s.Source)) continue;
            string key = CacheKey(s.Source, s.Kind);
            if (_state.MemCache.ContainsKey(key)) continue;
            if (seen != null && !seen.Add(key)) continue;
            string cached = Path.Combine(dir, $"vk-{key}.spv");
            if (Cached(cached) is { } hit)
            {
                _state.MemCache.TryAdd(key, hit);
                continue;
            }
            seen ??= new HashSet<string>(StringComparer.Ordinal) { key };
            misses ??= new();
            misses.Add((key, cached, s.Source, s.Name, s.Kind));
        }
        if (misses == null || misses.Count == 0) return;
        if (ResolveShaderc() is not { } api) return;
        CX.Alloy.LightmapBake.CompileNotice();
        int workers = Math.Clamp(Math.Min(misses.Count, Environment.ProcessorCount), 1, 12);
        if (workers == 1)
        {
            IntPtr compiler = api.CompilerInitialize();
            if (compiler == IntPtr.Zero) return;
            try
            {
                for (int i = 0; i < misses.Count; i++)
                    CompileOne(api, compiler, misses[i]);
            }
            finally { api.CompilerRelease(compiler); }
            return;
        }
        int next = -1;
        var threads = new Thread[workers];
        for (int w = 0; w < workers; w++)
        {
            threads[w] = new Thread(() =>
            {
                IntPtr compiler = api.CompilerInitialize();
                if (compiler == IntPtr.Zero) return;
                try
                {
                    while (true)
                    {
                        int idx = Interlocked.Increment(ref next);
                        if (idx >= misses.Count) break;
                        CompileOne(api, compiler, misses[idx]);
                    }
                }
                finally { api.CompilerRelease(compiler); }
            })
            { Name = $"cx-shaderc-{w}", IsBackground = true };
            threads[w].Start();
        }
        for (int w = 0; w < workers; w++) threads[w].Join();
    }

    private static void CompileOne(ShadercApi api, IntPtr compiler, (string Key, string Path, string Source, string Name, ShaderKind Kind) item)
    {
        Interlocked.Increment(ref _state.FreshCompiles);
        byte[]? spirv = CompileWith(api, compiler, item.Source, item.Name, item.Kind, out _);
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

    /// <summary>Bumped whenever <see cref="CompileFresh"/>'s options or hash format change: a module cached under
    /// the old ones is then never read.</summary>
    private const uint CacheVersion = 2;

    /// <summary>Collision-resistant SHA-256 cache key of one stage: <see cref="CacheVersion"/>, its kind, and its
    /// exact UTF-8 source text.</summary>
    private static string CacheKey(string source, ShaderKind kind)
    {
        int srcBytes = Encoding.UTF8.GetByteCount(source);
        byte[] buf = new byte[8 + srcBytes];
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(0, 4), CacheVersion);
        BinaryPrimitives.WriteUInt32LittleEndian(buf.AsSpan(4, 4), (uint)kind);
        Encoding.UTF8.GetBytes(source, buf.AsSpan(8));
        return Convert.ToHexString(Sha256.HashData(buf)).ToLowerInvariant();
    }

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

    /// <summary>True when <paramref name="source"/> contains a preprocessor <c>#include</c> directive outside GLSL
    /// line and block comments. Every CX and hosted-engine include must be resolved before reaching shaderc.</summary>
    internal static bool HasUnresolvedInclude(ReadOnlySpan<char> source)
    {
        bool atLineStart = true;
        int i = 0;
        int len = source.Length;
        while (i < len)
        {
            char c = source[i];
            if (c == '/' && Bounds.Inside(i, 2, len) && source[i + 1] == '/')
            {
                i += 2;
                while (i < len && source[i] != '\n') i++;
                continue;
            }
            if (c == '/' && Bounds.Inside(i, 2, len) && source[i + 1] == '*')
            {
                i += 2;
                while (Bounds.Inside(i, 2, len) && !(source[i] == '*' && source[i + 1] == '/'))
                {
                    if (source[i] == '\n') atLineStart = true;
                    i++;
                }
                i = Bounds.Inside(i, 2, len) ? i + 2 : len;
                continue;
            }
            if (c == '\n') { atLineStart = true; i++; continue; }
            if (c is ' ' or '\t' or '\r') { i++; continue; }
            if (c == '\\' && Bounds.Inside(i, 2, len) && (source[i + 1] == '\n' || (source[i + 1] == '\r' && Bounds.Inside(i, 3, len) && source[i + 2] == '\n')))
            {
                i += source[i + 1] == '\r' ? 3 : 2;
                continue;
            }
            if (atLineStart && c == '#')
            {
                int j = i;
                j++;
                while (j < len)
                {
                    char d = source[j];
                    if (d is ' ' or '\t' or '\r') { j++; continue; }
                    if (d == '\\' && Bounds.Inside(j, 2, len) && (source[j + 1] == '\n' || (source[j + 1] == '\r' && Bounds.Inside(j, 3, len) && source[j + 2] == '\n')))
                    {
                        j += source[j + 1] == '\r' ? 3 : 2;
                        continue;
                    }
                    if (d == '/' && Bounds.Inside(j, 2, len) && source[j + 1] == '*')
                    {
                        j += 2;
                        while (Bounds.Inside(j, 2, len) && !(source[j] == '*' && source[j + 1] == '/')) j++;
                        j = Bounds.Inside(j, 2, len) ? j + 2 : len;
                        continue;
                    }
                    break;
                }
                if (Bounds.Inside(j, 7, len) && source.Slice(j, 7).Equals("include".AsSpan(), StringComparison.Ordinal))
                {
                    int after = j + 7;
                    if (after == len || !(char.IsAsciiLetterOrDigit(source[after]) || source[after] == '_'))
                        return true;
                }
                atLineStart = false;
                i++;
                continue;
            }
            atLineStart = false;
            i++;
        }
        return false;
    }

    /// <summary><paramref name="s"/> with each non-ASCII character as a space. GLSL allows one only in a comment.</summary>
    private static string Ascii(string s) => System.Text.Ascii.IsValid(s) ? s
        : string.Create(s.Length, s, static (d, src) => { for (int i = 0; i < d.Length; i++) d[i] = char.IsAscii(src[i]) ? src[i] : ' '; });

    /// <summary>The compile itself, uncached.</summary>
    private static byte[]? CompileFresh(string source, string name, ShaderKind kind, out string error)
    {
        if (ResolveShaderc() is not { } api)
        {
            error = $"shaderc library '{ShadercLibrary}' could not be loaded";
            return null;
        }
        IntPtr compiler = api.CompilerInitialize();
        if (compiler == IntPtr.Zero)
        {
            error = "shaderc_compiler_initialize returned null";
            return null;
        }
        try { return CompileWith(api, compiler, source, name, kind, out error); }
        finally { api.CompilerRelease(compiler); }
    }

    /// <summary>The single shaderc invocation choke point. Refuses unresolved <c>#include</c> directives before
    /// invoking shaderc and never registers include callbacks so shaderc cannot touch the filesystem.</summary>
    private static byte[]? CompileWith(ShadercApi api, IntPtr compiler, string source, string name, ShaderKind kind, out string error)
    {
        if (HasUnresolvedInclude(source))
        {
            error = $"refused '{name}': unresolved #include directive after CX splice";
            return null;
        }
        return CompileRawNoIncludes(api, compiler, source, name, kind, out error);
    }

    /// <summary>Low-level shaderc compile with zero include callbacks installed (also exercised directly by
    /// <see cref="SelfCheck"/> to verify shaderc itself cannot open files on disk).</summary>
    private static byte[]? CompileRawNoIncludes(ShadercApi api, IntPtr compiler, string source, string name, ShaderKind kind, out string error)
    {
        IntPtr options = api.OptionsInitialize();
        if (options == IntPtr.Zero)
        {
            error = "shaderc_compile_options_initialize returned null";
            return null;
        }
        try
        {
            api.OptionsSetTargetEnv(options, (int)TargetEnvironment.Vulkan, (uint)TargetEnvironmentVersion.Vulkan_1_3);
            api.OptionsSetAutoMapLocations(options, 1);
            api.OptionsSetBindingBase(options, (int)UniformKind.Buffer, UniformBase);
            api.OptionsSetBindingBase(options, (int)UniformKind.StorageBuffer, StorageBase);
            api.OptionsSetBindingBase(options, (int)UniformKind.Image, ImageBase);

            byte[] srcBytes = Encoding.UTF8.GetBytes(Ascii(source));
            byte[] nameBytes = Encoding.UTF8.GetBytes(name + "\0");
            byte[] entryBytes = "main\0"u8.ToArray();
            IntPtr result;
            fixed (byte* pSrc = srcBytes)
            fixed (byte* pName = nameBytes)
            fixed (byte* pEntry = entryBytes)
                result = api.CompileIntoSpv(compiler, pSrc, (nuint)srcBytes.Length, (int)kind, pName, pEntry, options);
            if (result == IntPtr.Zero)
            {
                error = "shaderc_compile_into_spv returned null";
                return null;
            }
            try
            {
                var status = (CompilationStatus)api.ResultGetStatus(result);
                if (status == CompilationStatus.Success)
                {
                    nuint len = api.ResultGetLength(result);
                    byte* ptr = api.ResultGetBytes(result);
                    if (ptr == null || len == 0 || len > int.MaxValue)
                    {
                        error = "shaderc returned empty bytecode";
                        return null;
                    }
                    byte[] spirv = new byte[(int)len];
                    Marshal.Copy((IntPtr)ptr, spirv, 0, (int)len);
                    error = "";
                    return spirv;
                }
                byte* errPtr = api.ResultGetErrorMessage(result);
                string? msg = errPtr != null ? Marshal.PtrToStringUTF8((IntPtr)errPtr) : null;
                error = string.IsNullOrEmpty(msg) ? status.ToString() : msg;
                return null;
            }
            finally { api.ResultRelease(result); }
        }
        finally { api.OptionsRelease(options); }
    }
}
