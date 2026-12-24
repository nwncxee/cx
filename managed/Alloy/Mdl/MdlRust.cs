using System;
using System.Collections.Generic;
using System.Numerics;
using System.Threading;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>The model parser in Rust behind the same answer as <see cref="MdlParser.Parse"/>, side by side with it until every
/// model of an install is known to read the same.</summary>
internal static class MdlRust
{
    /// <summary>Parse <paramref name="data"/> as the model <paramref name="name"/>; null with <paramref name="error"/> set when the
    /// file is not a model the parser accepts. <paramref name="named"/> takes the materials the nodes name, in node order, before
    /// any is asked for its hint. Never throws: what the host's answers throw is a refusal.</summary>
    internal static ModelDef? Parse(ReadOnlySpan<byte> data, string name, out string? error, Action<List<string>>? named = null)
    {
        string? refused = null;
        try
        {
            ModelDef? m = RustHost.MdlParse(data, named, MdlParser.MaterialHint, bytes =>
            {
                var block = new MdlBlock(bytes);
                (int outside, int misses) = block.Tally;
                if (outside != 0) Interlocked.Add(ref MdlPost.OutOfRange, outside);
                if (misses != 0) Interlocked.Add(ref MdlParser.MaterialHintMisses, misses);
                if (block.Answered) return block.Model(name);
                refused = block.Refusal();
                return null;
            });
            error = refused;
            if (m != null) CX.Alloy.Physics.DanglyRig.BuildAll(m);
            return m;
        }
        catch (Exception e)
        {
            error = $"{e.GetType().Name}: {e.Message}";
            return null;
        }
    }

    /// <summary>The tangent frame of a mesh whose material's render hint came after its parse (<see cref="MdlPost.Tangents"/>): a
    /// vertex whose triangles disagree on handedness is split in two, and everything that has an entry a vertex grows with it.
    /// A mesh that has tangents, no hint or nothing to make them of stays as it is.</summary>
    internal static void Tangents(MeshDef md, NodeDef n)
    {
        if (md.Tangents.Length != 0) return;                 // the file supplied them
        int hint = md.RenderHintId;
        if (hint == 0)
        {
            string material = md.MaterialName.Length != 0 ? md.MaterialName : md.Textures[0];
            if (material.Length == 0) return;
            hint = MdlParser.MaterialHint?.Invoke(material) ?? 0;
            if (hint == 0) Interlocked.Increment(ref MdlParser.MaterialHintMisses);
        }
        if (hint is not (2 or 3)) return;
        (Vector4[] tangents, int[] copies, int[] moved) = RustHost.MdlTangents(md.Positions, md.Normals, md.Uv[0], md.Indices, n.Kind == NodeKind.AnimMesh, static bytes =>
        {
            var block = new MdlBlock(bytes);
            int outside = block.Tally.OutOfRange;
            if (outside != 0) Interlocked.Add(ref MdlPost.OutOfRange, outside);
            return block.Answered ? block.Tangents() : throw new InvalidOperationException(block.Refusal());
        });
        if (tangents.Length == 0) return;
        if (copies.Length != 0)
        {
            int verts = md.Positions.Length;
            Split(ref md.Positions, verts, copies);
            Split(ref md.Normals, verts, copies);
            for (int s = 0; s < md.Uv.Length; s++) Split(ref md.Uv[s], verts, copies);
            Split(ref md.Colors, verts, copies);
            if (n.Dangly != null) Split(ref n.Dangly.Constraints, verts, copies);
            if (n.Skin != null) Split(n.Skin, verts, copies);
            if (n.Rig != null) Split(ref n.Rig.Mobility, verts, copies);
            if (n.Rig?.Skin != null) Split(n.Rig.Skin, verts, copies);
            for (int k = 0; k + 1 < moved.Length; k += 2) md.Indices[moved[k]] = (uint)moved[k + 1];
        }
        md.Tangents = tangents;
    }

    /// <summary>Appends the entries of the copied vertices to a list of <paramref name="each"/> a vertex; one of another length is
    /// not such a list.</summary>
    private static void Split<T>(ref T[] a, int verts, int[] copies, int each = 1)
    {
        if (a.Length == 0 || a.Length != (long)verts * each) return;
        int at = a.Length;
        Array.Resize(ref a, checked((verts + copies.Length) * each));
        foreach (int from in copies)
        {
            Array.Copy(a, from * each, a, at, each);
            at += each;
        }
    }

    private static void Split(SkinDef s, int verts, int[] copies)
    {
        Split(ref s.Weights, verts, copies);
        Split(ref s.Bones, verts, copies);
        Split(ref s.BoneIndices, verts, copies, 4);
        Split(ref s.Influences, verts, copies);
    }
}
