using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>What the self-checks ask of a translated program: that it compiles, and what its modules hold. Written apart from
/// the translator, whose word they are held against.</summary>
internal static class ProgramChecks
{
    /// <summary>The per-batch values every stage's push block opens with, in order; each is four bytes, so member i sits at
    /// 4 * i.</summary>
    internal static readonly string[] PushNames = ["uDrawBase", "uAlphaCut", "uSsaoOn", "uAoDirect", "uDecal", "uSolid", "uOitGob", "uPull"];

    /// <summary>The line that has a stage compiled with exact float arithmetic: every float operation's result is decorated
    /// <c>NoContraction</c>, so the driver evaluates it as written.</summary>
    internal const string ExactPragma = "#pragma cx_exact_arithmetic";

    /// <summary>SPIR-V's OpDecorate and its decorations, from the specification's tables.</summary>
    private const uint OpDecorate = 71, DecorationDescriptorSet = 34, DecorationBinding = 33;

    internal const uint DecorationNoContraction = 42;

    /// <summary>Is the shader toolchain staged beside this run?</summary>
    internal static bool Staged()
    {
        bool staged = true;
        foreach (string leaf in VulkanToolchain.Libraries) staged &= VulkanToolchain.Load(leaf);
        return staged;
    }

    /// <summary>Both translated stages compile for Vulkan 1.3. Oracle: shaderc, an independent compiler.</summary>
    internal static bool Compiles(Checker check, string what, VkProgramText r, Dictionary<ShaderStage, byte[]>? spirv = null)
    {
        if (r.Error != null) { check.Expect(false, $"{what} translates ({r.Error})"); return false; }
        bool ok = true;
        foreach ((ShaderStage kind, string text) in (ReadOnlySpan<(ShaderStage, string)>)[(ShaderStage.Vertex, r.Vs), (ShaderStage.Fragment, r.Fs)])
        {
            byte[]? b = VulkanToolchain.Compile(text, what, kind, out string error);
            check.Expect(b != null, $"{what}'s {(kind == ShaderStage.Vertex ? "vertex" : "fragment")} stage compiles for Vulkan ({Clip(error)})");
            ok &= b != null;
            if (b != null && spirv != null) spirv[kind] = b;
        }
        return ok;
    }

    private static string Clip(string s) => s.Length > 600 ? s[..600] + "..." : s;

    /// <summary><paramref name="t"/>'s loose members as its modules name them: the declared name, except that the
    /// diagnostic-view selector gives its own up to a macro over a specialization constant.</summary>
    internal static string[] LooseNames(VkProgramText t) => t.Loose.ConvertAll(u => u.Name == "uViz" ? "cxVizLive" : u.Name).ToArray();

    /// <summary><paramref name="reflected"/>, a module's word on <see cref="LooseNames"/>, by the declared names.</summary>
    internal static Dictionary<string, (int Offset, int Size)> Declared(VkProgramText t, Dictionary<string, (int Offset, int Size)> reflected)
    {
        string[] names = LooseNames(t);
        var d = new Dictionary<string, (int, int)>(names.Length, StringComparer.Ordinal);
        for (int i = 0; i < names.Length; i++) d[t.Loose[i].Name] = reflected[names[i]];
        return d;
    }

    /// <summary>A program's loose block as its compiled modules lay it out: the reflected members by their declared name and
    /// the block's size, beside the capture table in the translator's own order. Null when neither stage kept the block, which
    /// is what a program that reads no loose uniform compiles to.</summary>
    internal static (Dictionary<string, (int Offset, int Size)> Reflected, int Bytes, LooseBlock.Member[] Members)?
        Layout(VkProgramText t, byte[] vs, byte[] fs)
    {
        if (t.Loose.Count == 0) return null;
        string[] names = LooseNames(t);
        uint at = VulkanToolchain.UniformBase + UboSlots.Loose;
        if ((RustHost.SpirvUniformBlock(fs, 0, at, names) ?? RustHost.SpirvUniformBlock(vs, 0, at, names)) is not { } l) return null;
        Dictionary<string, (int Offset, int Size)> reflected = Declared(t, l.Members);
        return (reflected, l.Bytes, LooseBlock.Members(t.Loose, reflected));
    }

    /// <summary>How many ids a module decorates <paramref name="decoration"/>.</summary>
    internal static int Decorated(byte[] spirv, uint decoration)
    {
        ReadOnlySpan<uint> w = MemoryMarshal.Cast<byte, uint>(spirv);
        int count = 0;
        for (int i = 5; i < w.Length;)
        {
            uint op = w[i] & 0xFFFF, n = w[i] >> 16;
            if (n == 0) break;
            if (op == OpDecorate && n >= 3 && w[i + 2] == decoration) count++;
            i += (int)n;
        }
        return count;
    }

    /// <summary>An opaque's binding as the toolchain lays the one set out: each kind shifted past the last.</summary>
    internal static uint Shifted(VkOpaque o) => o.Kind switch
    {
        VkBindKind.UniformBlock => VulkanToolchain.UniformBase + o.Binding,
        VkBindKind.StorageBlock => VulkanToolchain.StorageBase + o.Binding,
        VkBindKind.StorageImage => VulkanToolchain.ImageBase + o.Binding,
        _ => VulkanToolchain.SampledBase + o.Binding,
    };

    /// <summary>The bindings a module decorates on variables in set 0 (no DescriptorSet decoration means set 0).</summary>
    internal static List<uint> Bindings(byte[] spirv)
    {
        ReadOnlySpan<uint> w = MemoryMarshal.Cast<byte, uint>(spirv);
        var binding = new Dictionary<uint, uint>();
        var set = new Dictionary<uint, uint>();
        for (int i = 5; i < w.Length;)
        {
            uint op = w[i] & 0xFFFF, n = w[i] >> 16;
            if (n == 0) break;
            if (op == OpDecorate && n >= 4 && w[i + 2] == DecorationBinding) binding[w[i + 1]] = w[i + 3];
            if (op == OpDecorate && n >= 4 && w[i + 2] == DecorationDescriptorSet) set[w[i + 1]] = w[i + 3];
            i += (int)n;
        }
        var list = new List<uint>();
        foreach (var (id, b) in binding) if (!set.TryGetValue(id, out uint s) || s == 0) list.Add(b);
        return list;
    }
}
