using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>std140's <c>ivec2</c>, for a block's staging struct (<c>System.Numerics</c> has no integer
/// vectors).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct Int2(int x, int y)
{
    public int X = x, Y = y;
}

/// <summary>std140's <c>uvec2</c>, for a block member staging a bindless handle.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct UInt2(uint x, uint y)
{
    public uint X = x, Y = y;
}

/// <summary>GLSL's <c>ivec3</c>, twelve bytes: std140 pads it to sixteen where the block does.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct Int3(int x, int y, int z)
{
    public int X = x, Y = y, Z = z;
}

/// <summary>std140's <c>ivec4</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct Int4(int x, int y, int z, int w)
{
    public int X = x, Y = y, Z = z, W = w;
}

/// <summary>How a uniform block lays its members out: std140, which pads every array element and every vector
/// smaller than a vec4 out to one, or scalar block layout, where each lands at its component's own
/// alignment.</summary>
internal enum BlockLayout { Std140, Scalar }

/// <summary>Layout arithmetic over a uniform block as the GLSL declares it: the member list, each member's byte
/// offset under a <see cref="BlockLayout"/>, and the pin that holds a C# staging struct to it.</summary>
internal static class Std140
{
    /// <summary>The macro a uniform block that can be laid out <c>scalar</c> takes its qualifier from
    /// (<c>cx_envblk.glsl</c>). The text defines it to <c>std140</c> itself, unless <see cref="VulkanToolchain.ScalarBlocks"/> has it
    /// defined ahead of the text.</summary>
    internal const string LayoutMacro = "CX_ENGBLK";

    /// <summary>The qualifier a block declared under <paramref name="layout"/> carries in its <c>layout()</c>.</summary>
    internal static string Qualifier(BlockLayout layout) => layout == BlockLayout.Scalar ? "scalar" : "std140";

    /// <summary><paramref name="src"/> with the device-following layout macro resolved to
    /// <paramref name="layout"/>'s qualifier, as the translator resolves it for the device it opened on.</summary>
    internal static string AsLayout(string src, BlockLayout layout)
        => src.Replace("layout(" + LayoutMacro, "layout(" + Qualifier(layout), StringComparison.Ordinal);

    /// <summary>The bytes a buffer holding block <typeparamref name="T"/> needs: std140 rounds a block up to a whole
    /// vec4, so the staging struct -- which covers every member and nothing more -- fills its front.</summary>
    internal static int BlockBytes<T>() where T : unmanaged
        => RustHost.P19TailsStd140BlockBytes(Unsafe.SizeOf<T>());

    /// <summary>The named block's declaration in <paramref name="src"/> -- the <c>layout</c> line through the
    /// member before the closing brace, comments and whitespace dropped; null when there is no such block.</summary>
    internal static string? Members(string src, string block)
    {
        int at = -1;
        for (int from = 0; ; )
        {
            at = src.IndexOf("uniform " + block, from, StringComparison.Ordinal);
            if (at < 0) return null;
            int after = at + 8 + block.Length;
            if (after >= src.Length || !(char.IsLetterOrDigit(src[after]) || src[after] == '_')) break;
            from = at + 1;
        }
        int start = src.LastIndexOf('\n', at) + 1, end = src.IndexOf("};", at, StringComparison.Ordinal);
        var sb = new System.Text.StringBuilder();
        foreach (string line in src[start..(end < 0 ? src.Length : end)].Split('\n'))
        {
            int c = line.IndexOf("//", StringComparison.Ordinal);
            foreach (char ch in c < 0 ? line : line[..c]) if (!char.IsWhiteSpace(ch)) sb.Append(ch);
        }
        return sb.ToString();
    }

    /// <summary>Every member name in a <see cref="Members"/> body, in declaration order: what a stage that
    /// reads the block spelled as loose uniforms before the block existed.</summary>
    internal static List<string> Names(string members)
    {
        var names = new List<string>();
        foreach (string m in members[(members.IndexOf('{') + 1)..].Split(';', StringSplitOptions.RemoveEmptyEntries))
        {
            int u = 0;
            while (u < m.Length - 1 && !(m[u] == 'u' && char.IsUpper(m[u + 1]))) u++;   // the name: its first u<Upper>
            if (u >= m.Length - 1) continue;
            int lb = m.IndexOf('[');
            names.Add(m[u..(lb < 0 ? m.Length : lb)]);
        }
        return names;
    }

    /// <summary><paramref name="layout"/>'s byte offset of <paramref name="name"/> in a <see cref="Members"/> body,
    /// and its size; -1 when absent, -2 when a member's type is one this calculator does not know.</summary>
    internal static int Offset(string members, string name, out int size, BlockLayout layout = BlockLayout.Std140)
        => RustHost.P19TailsStd140MemberOffset(members, name, layout == BlockLayout.Scalar, out size);

    /// <summary>The byte offset of one staged member inside its block, from the compiler rather than from a
    /// hand-written constant -- the C# half of <see cref="Pin"/>'s oracle.</summary>
    internal static int At<TBlock, TMember>(ref TBlock block, ref TMember member)
        => (int)Unsafe.ByteOffset(ref Unsafe.As<TBlock, byte>(ref block), ref Unsafe.As<TMember, byte>(ref member));

    /// <summary>Hold one block's GLSL to the struct that stages it: the binding point, every member's offset
    /// against the offset the C# compiler gave its field, and the staged size. Oracle: the GLSL text on one
    /// side, the compiler's own field offsets on the other, so a member moved in either file is named here.</summary>
    internal static void Pin(Checker check, string src, string block, uint binding, int bytes, (string Name, int Offset)[] members,
                             BlockLayout layout = BlockLayout.Std140)
    {
        string q = Qualifier(layout);
        string? body = Members(AsLayout(src, layout), block);
        check.Expect(body != null, $"{block}: the source declares no such block");
        if (body == null) return;
        check.Expect(body.StartsWith($"layout({q},binding={binding})uniform{block}{{", StringComparison.Ordinal),
          $"{block}: not declared {q} on point {binding}");
        int end = 0;
        foreach ((string name, int off) in members)
        {
            int at = Offset(body, name, out int size, layout);
            check.Expect(at == off, $"{block}.{name} at {q} {at}, C# stages {off}");
            end = Math.Max(end, at + size);
        }
        check.Expect(end == bytes, $"{block}'s members reach {end}B, the struct staging it is {bytes}B");
        check.Expect(body.Split(';').Length - 1 == members.Length, $"{block} has a member C# does not stage");
    }
}
