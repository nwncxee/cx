using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Graphics;

public static unsafe partial class VulkanToolchain
{
    /// <summary>SPIR-V's magic word, transcribed from the specification's module header. Independent of
    /// shaderc: a compiler that emits anything else did not emit a SPIR-V module.</summary>
    private const uint SpirvMagic = 0x07230203;   // not-an-offset: the first word of a SPIR-V module

    /// <summary>The version word the specification pins the Vulkan 1.3 environment to -- SPIR-V 1.6, major
    /// and minor in the middle two bytes.</summary>
    private const uint SpirvVersion16 = 0x00010600;   // not-an-offset: a SPIR-V version word

    /// <summary>A compute shader with one storage buffer, enough to make shaderc parse, bind and emit.</summary>
    private const string ProbeSource = """
        #version 450
        layout(local_size_x = 8) in;
        layout(std430, binding = 0) buffer Out { uint v[]; };
        void main() { v[gl_GlobalInvocationID.x] = gl_GlobalInvocationID.x * 3u + 1u; }
        """;

    /// <summary>The staged toolchain, proven where a run can prove it: the libraries load from the install
    /// folder, the shipped shaderc turns GLSL into a module whose header the SPIR-V specification predicts
    /// and refuses a broken source, and the machine's Vulkan loader is found. Off-device only: a game session creates no Vulkan instance
    /// and compiles no SPIR-V yet.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        {
            check.Skip("on-device: nothing in a game session reaches the Vulkan toolchain yet");
            return;
        }

        bool staged = true;
        foreach (string leaf in Libraries)
        {
            bool loaded = Load(leaf);
            staged &= loaded;
            check.Expect(loaded, $"{leaf} loads from the folder the extender was installed into");
        }
        if (staged)
        {
            CheckSpirv(check);
            CheckInstance(check, log);
        }
        log.Info(check.Ok ? "VulkanToolchain.SelfCheck: passed" : "VulkanToolchain.SelfCheck: FAILED");
    }

    /// <summary>Oracles: the SPIR-V specification's header -- magic word, the version Vulkan 1.3 requires,
    /// a whole number of 32-bit words -- and shaderc's own refusal of source that is not GLSL.</summary>
    private static void CheckSpirv(Checker check)
    {
        byte[]? spirv = Compile(ProbeSource, "cx_vk_probe.comp", ShaderStage.Compute, out string error);
        check.Expect(spirv != null, $"the staged shaderc compiles a compute stage ({error})");
        if (spirv == null) return;

        check.Expect(spirv.Length >= 20 && spirv.Length % 4 == 0,
            $"a SPIR-V module is a whole number of words past its five-word header, not {spirv.Length} bytes");
        if (spirv.Length < 20) return;

        check.Expect(BitConverter.ToUInt32(spirv, 0) == SpirvMagic,
            $"the module starts with SPIR-V's magic word, not 0x{BitConverter.ToUInt32(spirv, 0):x8}");
        check.Expect(BitConverter.ToUInt32(spirv, 4) == SpirvVersion16,
            $"targeting Vulkan 1.3 emits SPIR-V 1.6, not 0x{BitConverter.ToUInt32(spirv, 4):x8}");
        // The header's fourth word is the id bound: every id the module defines is below it, so it cannot be 0.
        check.Expect(BitConverter.ToUInt32(spirv, 12) > 0, "the module declares an id bound");

        byte[]? refused = Compile("#version 450\nvoid main() { this is not glsl; }", "cx_vk_bad.comp",
            ShaderStage.Compute, out string why);
        check.Expect(refused == null, "source that is not GLSL is refused rather than compiled");
        check.Expect(why.Length > 0, "a refusal carries shaderc's own diagnostic");

        CheckIncludeRefusal(check);
        CheckCache(check);
    }

    /// <summary>Oracles: any unresolved <c>#include</c> directive is refused without opening a file on disk, and a
    /// block-commented <c>#include</c> still compiles.</summary>
    private static void CheckIncludeRefusal(Checker check)
    {
        string probe = System.IO.Path.Combine(System.IO.Path.GetTempPath(), $"cx-inc-probe-{Environment.ProcessId}.txt");
        const string sentinel = "CX_INCLUDE_PROBE_SECRET_TOKEN_98765";
        try
        {
            System.IO.File.WriteAllText(probe, sentinel);
            string[] vectors =
            [
                $"#version 450\n#include \"{probe}\"\nvoid main() {{}}",
                $"#version 450\n#include\"{probe}\"\nvoid main() {{}}",
                $"#version 450\n  #  include <{probe}>\nvoid main() {{}}",
                $"#version 450\n/*\n*/ #include \"{probe}\"\nvoid main() {{}}",
            ];
            for (int i = 0; i < vectors.Length; i++)
            {
                byte[]? spv = Compile(vectors[i], $"cx_vk_inc_{i}.comp", ShaderStage.Compute, out string err);
                check.Expect(spv == null && !err.Contains(sentinel, StringComparison.Ordinal),
                    $"unresolved #include vector {i} is refused without reading disk ({err})");
            }
            byte[]? commented = Compile("/*\n * #include \"SMAA.h\"\n */\n" + ProbeSource, "cx_vk_comment_inc.comp", ShaderStage.Compute, out string cErr);
            check.Expect(commented != null, $"a #include inside a block comment still compiles ({cErr})");
        }
        finally { try { System.IO.File.Delete(probe); } catch (System.IO.IOException) { } }
    }

    /// <summary>The module cache under a corrupt entry and a good one. Oracle: SPIR-V's magic word -- a word the corrupt
    /// entry does not start with -- and the bytes planted in the cache through its own write.</summary>
    private static void CheckCache(Checker check)
    {
        string src = ProbeSource + $"// cache probe {Environment.ProcessId}\n";
        string path = CachePath(src, ShaderStage.Compute);
        if (path.Length == 0)
        {
            check.Expect(false, "the toolchain names where a stage's module is cached");
            return;
        }
        try
        {
            System.IO.Directory.CreateDirectory(ShaderCache.Dir);
            System.IO.File.WriteAllBytes(path, new byte[24]);
            byte[]? fresh = Compile(src, "cx_vk_cache.comp", ShaderStage.Compute, out string e);
            check.Expect(fresh != null && BitConverter.ToUInt32(fresh, 0) == SpirvMagic,
                $"a cached entry that is not a module is refused and the stage compiled ({e})");
            byte[] planted = [.. BitConverter.GetBytes(SpirvMagic), .. new byte[20]];
            check.Expect(CacheFile.Write(path, planted), "the planted module is written through the cache's own write");
            byte[]? hit = Compile(src, "cx_vk_cache.comp", ShaderStage.Compute, out _);
            check.Expect(hit != null && hit.AsSpan().SequenceEqual(planted), "a cached module is served as written, without a compile");
        }
        catch (System.IO.IOException x) { check.Expect(false, $"the cache folder is writable ({x.Message})"); }
        finally { try { System.IO.File.Delete(path); } catch (System.IO.IOException) { } }
    }

    /// <summary>Oracle: the backend's own probe, which makes a Vulkan 1.3 instance through the loader, picks a device
    /// on it and destroys the instance. A probe that passes names the device it picked; one that is refused says why,
    /// and the reason is the machine's (no device that can run the backend, a driver that refuses the instance), never
    /// a staged library's, since all three loaded. A machine with no loader skips rather than fails, as host state.</summary>
    private static void CheckInstance(Checker check, ExtenderLog log)
    {
        if (VkNative.cxrs_vk_tc_has_loader() == 0)
        {
            check.Skip("this machine has no Vulkan loader");
            return;
        }
        check.Expect(Init() && Refusal.Length == 0, $"with a loader and both staged libraries the toolchain refuses nothing ({Refusal})");
        string? why = VkBackend.Refusal(log);
        if (why == null)
        {
            string device = VkBackend.ProbedDevice;
            check.Expect(device.Length > 0, "a probe that passed made an instance, picked a device and names it");
            log.Info($"VulkanToolchain: instance created and destroyed, device {device}");
            return;
        }
        check.Expect(why.Length > 0 && !why.Contains("did not load", StringComparison.Ordinal),
            $"a refused probe names the machine's reason, not a staged library's ({why})");
    }
}
