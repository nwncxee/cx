using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Graphics.Rhi;

/// <summary>What a translated program's declaration is bound as.</summary>
internal enum VkBindKind : byte { Sampled, StorageImage, UniformBlock, StorageBlock }

/// <summary>One sampler, image or block a translated program declares: its name (the block name for a block), its
/// GLSL type (the block name again for a block), and the set and binding it lands on.</summary>
internal readonly record struct VkOpaque(string Name, string Type, uint Set, uint Binding, VkBindKind Kind);

/// <summary>One loose uniform gathered into the block on <c>UboSlots.Loose</c>: its type, name and array suffix
/// (<c>""</c> or a literal <c>"[6]"</c>).</summary>
internal readonly record struct VkLoose(string Type, string Name, string Array)
{
    /// <summary>Elements the member holds: 1 for a scalar, the literal inside <see cref="Array"/>'s brackets otherwise.</summary>
    internal int Count => Array.Length == 0 ? 1 : int.Parse(Array.AsSpan(1, Array.Length - 2), System.Globalization.CultureInfo.InvariantCulture);
}

/// <summary>A program's stages, what they declare, and why not when <see cref="Error"/> is set: Rust's
/// <c>GlslProgramOut</c>, whether as Vulkan GLSL or as GL would compile them.</summary>
internal sealed class VkProgramText
{
    public string Vs = "", Fs = "";
    /// <summary>The one stage of a compute program, or a geometry stage beside a pair; empty otherwise.</summary>
    public string Cs = "";
    /// <summary>A mesh program's task and mesh stages (rain and snow on the mesh path); empty otherwise.</summary>
    public string Ts = "", Ms = "";
    /// <summary>The loose block's members, in declaration order: vertex stage first.</summary>
    public readonly List<VkLoose> Loose = new();
    /// <summary>Every sampler, image and block either stage declares, deduped by stage-independent identity.</summary>
    public readonly List<VkOpaque> Opaques = new();
    /// <summary>Loose uniforms that carried a GL initializer, as <c>name = text</c>: a block member has none, so
    /// the caller writes the value.</summary>
    public readonly List<string> Initializers = new();
    /// <summary>How set 0's declarations are bound, class by class: Rust's plan, which its passes bind by too.</summary>
    public RustAlloyPlanEntry[] Plan = [];
    /// <summary>What <see cref="Plan"/> reads.</summary>
    public RustAlloyReads Reads;
    public string? Error;
}
