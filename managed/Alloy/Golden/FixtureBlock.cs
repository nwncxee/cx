using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>A loose uniform block a golden fills by name with literals of its own, where the renderer's fills would bring its
/// live state. A name the block lacks is passed over, for two stages of a rig need not declare the same.</summary>
internal sealed class FixtureBlock(LooseMember[] members, int bytes)
{
    internal readonly byte[] Bytes = new byte[bytes];

    internal FixtureBlock Set(string name, params ReadOnlySpan<float> lanes) => Lanes(name, 0, lanes);

    internal FixtureBlock Set(string name, params ReadOnlySpan<int> lanes) => Lanes(name, 0, lanes);

    internal FixtureBlock Set(string name, Vector4 v) => Set(name, v.X, v.Y, v.Z, v.W);

    internal FixtureBlock Set(string name, Matrix4x4 m) => Lanes(name, 0, MemoryMarshal.Cast<Matrix4x4, float>(new ReadOnlySpan<Matrix4x4>(in m)));

    /// <summary>One int an element of an array member, each at the member's stride.</summary>
    internal FixtureBlock SetEach(string name, ReadOnlySpan<int> elements)
    {
        for (int i = 0; i < elements.Length; i++) Lanes(name, i, elements.Slice(i, 1));
        return this;
    }

    /// <summary>...and one float.</summary>
    internal FixtureBlock SetEach(string name, ReadOnlySpan<float> elements)
    {
        for (int i = 0; i < elements.Length; i++) Lanes(name, i, elements.Slice(i, 1));
        return this;
    }

    private FixtureBlock Lanes<T>(string name, int element, ReadOnlySpan<T> lanes) where T : unmanaged
    {
        int i = Array.FindIndex(members, m => m.Name == name);
        if (i < 0) return this;
        LooseMember at = members[i];
        if (at.Ints != (typeof(T) == typeof(int))) throw new ArgumentException($"{name} is declared of the other kind");
        MemoryMarshal.AsBytes(lanes).CopyTo(Bytes.AsSpan(at.Offset + element * at.Stride));
        return this;
    }
}
