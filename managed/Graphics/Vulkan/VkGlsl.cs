using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Graphics.Rhi;

/// <summary>What a translated program's declaration is bound as.</summary>
internal enum VkBindKind : byte { Sampled, StorageImage, UniformBlock, StorageBlock }

/// <summary>One sampler, image or block a translated program declares: its name (the block name for a block), its
/// GLSL type (the block name again for a block), and the set and binding it lands on.</summary>
internal readonly record struct VkOpaque(string Name, string Type, uint Set, uint Binding, VkBindKind Kind);

/// <summary>One loose uniform gathered into <see cref="VkGlsl.LooseBlock"/>: its type, name and array suffix
/// (<c>""</c> or a literal <c>"[6]"</c>).</summary>
internal readonly record struct VkLoose(string Type, string Name, string Array)
{
    /// <summary>Elements the member holds: 1 for a scalar, the literal inside <see cref="Array"/>'s brackets otherwise.</summary>
    internal int Count => Array.Length == 0 ? 1 : int.Parse(Array.AsSpan(1, Array.Length - 2), System.Globalization.CultureInfo.InvariantCulture);
}

/// <summary>One push member a program adds after <see cref="VkGlsl.Push"/>'s fixed ones: the GLSL type and name the
/// block declares, and the byte offset and CLR type the C# compiler gave the field that fills it.</summary>
internal readonly record struct VkPush(string Type, string Name, int At, Type Fill)
{
    /// <summary>A member of GLSL type <paramref name="type"/> and name <paramref name="name"/>, taking both its
    /// offset and its filling type from <paramref name="member"/>'s place in <paramref name="block"/>.</summary>
    internal static VkPush Of<TBlock, TMember>(string type, string name, ref TBlock block, ref TMember member)
        => new(type, name, CX.Alloy.Std140.At(ref block, ref member), typeof(TMember));
}

/// <summary>A program's own push members and the size of the struct that fills them. The translator refuses a tail
/// whose offsets, size or types do not match the block it would declare, so neither side can move alone.</summary>
internal readonly record struct VkPushTail(VkPush[] Members, int Bytes)
{
    /// <summary><paramref name="members"/> filled by <typeparamref name="T"/>, whose size the translator checks is
    /// exactly those members.</summary>
    internal static VkPushTail Of<T>(params VkPush[] members) where T : unmanaged
        => new(members, System.Runtime.CompilerServices.Unsafe.SizeOf<T>());

    /// <summary>The members, or none for a program that adds no push member of its own.</summary>
    internal VkPush[] All => Members ?? [];
}

/// <summary>A program's two stages as Vulkan GLSL, what they declare, and why not when <see cref="Error"/> is set.</summary>
internal sealed class VkProgramText
{
    public string Vs = "", Fs = "";
    /// <summary>The one stage of a COMPUTE translation (<see cref="VkGlsl.TranslateCompute"/>); empty otherwise.</summary>
    public string Cs = "";
    /// <summary>A mesh program's task and mesh stages (rain and snow on the mesh path); empty otherwise.</summary>
    public string Ts = "", Ms = "";
    /// <summary><see cref="VkGlsl.LooseBlock"/>'s members, in declaration order: vertex stage first.</summary>
    public readonly List<VkLoose> Loose = new();
    /// <summary>Push members this program adds of its own, after <see cref="VkGlsl.Push"/>'s.</summary>
    public VkPushTail Tail;
    /// <summary>Every sampler, image and block either stage declares, deduped by stage-independent identity.</summary>
    public readonly List<VkOpaque> Opaques = new();
    /// <summary>Loose uniforms that carried a GL initializer, as <c>name = text</c>: a block member has none, so
    /// the caller writes the value.</summary>
    public readonly List<string> Initializers = new();
    public string? Error;
}

/// <summary>GL 4.6 GLSL as Vulkan GLSL, for a program the Vulkan backend links from the text GL would compile. Loose
/// uniforms move into one std140 block both stages declare alike, the per-batch values into a push block, bindless
/// constructions into an index into set 1's sampler array, varyings get locations by name, unbound samplers the
/// units the caller names, and GL's draw built-ins Vulkan's spellings. Pure text; cold.</summary>
internal static partial class VkGlsl
{
    /// <summary>The version line the translation reads and writes, and the one every stage composed in C# opens
    /// with: one declaration, so a stage built here and a stage spliced into a shipped library agree.</summary>
    internal const string Version = "#version 460 core\n";

    /// <summary>The block a stage's loose uniforms are gathered into, on <c>UboSlots.Loose</c>.</summary>
    internal const string LooseBlock = "CxLoose";
    internal const uint LooseBinding = 4;

    /// <summary>The per-batch values, in the push block's order; each is four bytes, so member i sits at 4 * i.</summary>
    internal static readonly (string Type, string Name)[] Push =
    [
        ("int", "uDrawBase"), ("float", "uAlphaCut"), ("int", "uSsaoOn"), ("float", "uAoDirect"),
        ("int", "uDecal"), ("int", "uSolid"), ("int", "uOitGob"), ("float", PullMember),
    ];

    /// <summary>The push member a pulled vertex stage adds to its clip z after its own main (<see cref="Translate"/>'s
    /// <c>pull</c>). What the number means is the host's; every host that draws such a stage pushes it.</summary>
    internal const string PullMember = "uPull";

    /// <summary>Bytes one push member takes: every member of the block is a scalar.</summary>
    private const int PushWord = 4;

    /// <summary>Where a program's own push members start: after <see cref="Push"/>'s. A host pushing a tail writes
    /// its struct at this offset.</summary>
    internal static int PushTailAt => Push.Length * PushWord;

    /// <summary>The bindless sampler array's name, on <see cref="VulkanToolchain.BindlessSet"/> binding 0, and the
    /// function every index into it goes through.</summary>
    internal const string BindlessArray = "cxTex2D", BindlessAt = "cxTex2DAt";

    /// <summary>Descriptors the array holds: an index at or past it samples slot 0, the zero texel, rather than one
    /// the host never wrote. The backend sets it to what the device seats as it opens and specialises every stage
    /// with it, so the text, and the module cached from it, is the same on every device.</summary>
    internal static uint BindlessCap { get; set; } = 1;

    /// <summary>The specialization constant <see cref="BindlessCap"/> reaches a stage through: far from the low ids a
    /// content stage's own constants take.</summary>
    internal const uint BindlessCapConstant = 1000;

    /// <summary>The diagnostic-view selector every Alloy stage reads (<c>/alloy viz</c> and its per-pass twins). Its
    /// value stays a block member -- one pass draws a view while the probe capture beside it draws none -- and the
    /// name the stage uses becomes a macro over <see cref="VizOnConstant"/>: with the constant false the whole ladder
    /// of comparisons, and every term only a view reads, folds out of the pipeline.</summary>
    internal const string VizUniform = "uViz", VizMember = "cxVizLive", VizOn = "cxVizOn";

    /// <summary>The specialization constant that says a diagnostic view is being drawn, false by default. The backend
    /// sets it for every pipeline at once and rebuilds the cache when it turns over, so a stage's text, and the
    /// module cached from it, is the same either way.</summary>
    internal const uint VizOnConstant = 1001;

    /// <summary>The macro a uniform block that can be laid out <c>scalar</c> takes its qualifier from
    /// (<c>cx_envblk.glsl</c>). The text defines it to <c>std140</c> itself, which is what every stage is built with
    /// unless <see cref="ScalarBlocks"/> has it defined ahead of the text.</summary>
    internal const string LayoutMacro = "CX_ENGBLK";

    /// <summary><see cref="LayoutMacro"/> resolves to <c>scalar</c> (<c>VK_EXT_scalar_block_layout</c>, core in Vulkan 1.2),
    /// so an array element costs its own size rather than a whole vec4, and the staged struct follows. Nothing in the
    /// client sets it, whatever the device offers: every block is <c>std140</c>. The shader oracle sets it to record the
    /// other layout; a client that set it would have to before any stage is translated.</summary>
    internal static bool ScalarBlocks { get; set; }

    /// <summary>A fragment's GL window depth in rewritten content text: <c>gl_FragCoord.z</c> where the program keeps GL's
    /// depth, one minus it where the program draws reversed depth.</summary>
    internal const string GlFragZ = "cxGlFragZ";

    /// <summary>Both stages of one program as Vulkan GLSL. <paramref name="samplerUnits"/> names the binding of every
    /// sampler or image declared without one; a declaration it does not name is an error. <paramref name="pushTail"/>
    /// names the per-pass scalars this program takes from the push block instead of its loose one; <paramref name="pull"/>
    /// adds <see cref="PullMember"/> to the vertex stage's clip z after its own main; <paramref name="exact"/> has the
    /// fragment stage compiled with exact float arithmetic, as a server's own is.</summary>
    internal static VkProgramText Translate(string vs, string fs, IReadOnlyDictionary<string, uint> samplerUnits,
                                            bool glDepth = true, VkPushTail pushTail = default, bool pull = false, bool exact = false)
    {
        try
        {
            RustP16GlslProgram p = RustHost.P16GlslTranslate(
                vs, fs, samplerUnits, PackTailArgs(pushTail), pushTail.Bytes, glDepth, pull, ScalarBlocks, exact);
            return ToProgramText(p, pushTail);
        }
        catch (Exception e)
        {
            return new VkProgramText { Tail = pushTail, Error = $"the stage text did not translate ({e.GetType().Name}: {e.Message})" };
        }
    }

    /// <summary>How a block spells the member reported as <paramref name="name"/>: its own name, except that the
    /// diagnostic-view selector gives its name up to the <see cref="VizOn"/> macro. What the backend's member table
    /// calls it is unchanged either way, so the host writes it by the name the stage declared.</summary>
    internal static string Spelling(string name) => name == VizUniform ? VizMember : name;

    /// <summary>Every sampler, image and texture <paramref name="src"/> declares at file scope, in order: its type,
    /// name, the literal <c>binding</c> its layout names (null when it names none or names a non-literal) and what it
    /// binds as. Comments are not read, and a caller that asks the kind need not match the type as text.</summary>
    internal static List<(string Type, string Name, uint? Binding, VkBindKind Kind)> Opaques(string src)
    {
        List<RustP16GlslOpaqueSpan> scanned = RustHost.P16GlslScanOpaques(src);
        var list = new List<(string, string, uint?, VkBindKind)>(scanned.Count);
        foreach (RustP16GlslOpaqueSpan s in scanned)
            list.Add((s.Type, s.Name, s.Binding, (VkBindKind)s.BindKind));
        return list;
    }

    /// <summary>A decimal literal, or a name a <c>#define</c> or <c>const int</c>/<c>const uint</c> in
    /// <paramref name="src"/> gives one; null otherwise.</summary>
    internal static int? ResolveInt(string expr, string src) => RustHost.P16GlslResolveInt(expr, src);

    /// <summary><paramref name="src"/> with every comment blanked to spaces, newlines kept, so offsets agree.</summary>
    internal static string Mask(string src) => RustHost.P16GlslMask(src);

    private static (string Type, string Name, int At, byte FillKind, string FillName)[] PackTailArgs(VkPushTail tail)
    {
        VkPush[] members = tail.All;
        if (members.Length == 0) return [];
        var arr = new (string, string, int, byte, string)[members.Length];
        for (int i = 0; i < members.Length; i++)
        {
            VkPush m = members[i];
            byte kind = m.Fill == typeof(int) ? RustHost.P16PushFillInt
                      : m.Fill == typeof(uint) ? RustHost.P16PushFillUint
                      : m.Fill == typeof(float) ? RustHost.P16PushFillFloat
                      : RustHost.P16PushFillOther;
            arr[i] = (m.Type, m.Name, m.At, kind, m.Fill.Name);
        }
        return arr;
    }

    /// <summary>One declaration as Rust packs one.</summary>
    internal static VkOpaque ToOpaque(RustP16GlslOpaque o) => new(o.Name, o.Type, o.Set, o.Binding, (VkBindKind)o.Kind);

    /// <summary>A program as Rust packs one, for the shim's readers.</summary>
    internal static VkProgramText ToProgramText(RustP16GlslProgram p, VkPushTail tail = default)
    {
        var r = new VkProgramText
        {
            Vs = p.Vs,
            Fs = p.Fs,
            Cs = p.Cs,
            Ts = p.Ts,
            Ms = p.Ms,
            Tail = tail,
            Error = p.Error,
        };
        foreach (RustP16GlslLoose l in p.Loose) r.Loose.Add(new VkLoose(l.Type, l.Name, l.Array));
        foreach (RustP16GlslOpaque o in p.Opaques) r.Opaques.Add(ToOpaque(o));
        foreach (string init in p.Initializers) r.Initializers.Add(init);
        return r;
    }
}
