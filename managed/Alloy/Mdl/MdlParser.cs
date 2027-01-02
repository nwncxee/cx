using System;
using System.Collections.Generic;
using System.Numerics;
using System.Threading;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>Parses one model file, binary or ASCII, and post-processes it as the engine does: <c>cx_core::formats::mdl</c> reads
/// the bytes, this makes the <see cref="ModelDef"/> of its answer. Any thread, engine-free; the model cache calls it on its
/// worker, <c>tools/mdlcheck</c> off-device.</summary>
public static class MdlParser
{
    /// <summary>Scores a material's render hint by name (<c>materialname</c>, else <c>texture0</c>) as the
    /// engine's <c>SharedMaterial::GetSharedMaterial</c> does, so a mesh with no <c>renderhint</c> of its own
    /// still gets a tangent frame. A resource lookup, so the host wires it once at startup and the parse worker
    /// reads it; null means none. Engine score: <c>none</c> 1, <c>normalandspecmapped</c> 2, <c>normaltangents</c> 3, else 0.</summary>
    public static Func<string, int>? MaterialHint;

    /// <summary>What the parses so far counted beside their models: a refusal of our own mechanism is never a quiet hole.</summary>
    internal sealed class TallyState
    {
        /// <summary>Meshes that asked for a material's render hint and got no answer: no host wired
        /// <see cref="MaterialHint"/>, or the <c>.mtr</c> was not cached yet. Such a mesh leaves the parse with no
        /// tangent frame and no handedness split; the material feed revisits the second case once its read lands.</summary>
        internal int HintMisses;

        /// <summary>Indices a file stated that its own arrays do not hold. Reported by every consumer; a quiet
        /// clamp would hide a malformed model behind geometry that merely looks odd.</summary>
        internal int OutOfRange;
    }

    internal static readonly TallyState Tally = new();

    /// <summary>Maximum raw model payload accepted by <see cref="Parse"/> (256 MiB).</summary>
    internal const int MaxModelBytes = 256 * 1024 * 1024;

    /// <summary>Parse <paramref name="data"/> as the model <paramref name="name"/>; null with <paramref name="error"/> set when the
    /// file is not a model the parser accepts. <paramref name="named"/> takes the materials the nodes name, in node order, before
    /// any is asked for its hint. Never throws: what the host's answers throw is a refusal.</summary>
    public static ModelDef? Parse(ReadOnlySpan<byte> data, string name, out string? error, Action<List<string>>? named = null)
        => Parse(data, name, out error, out _, named);

    /// <inheritdoc cref="Parse(ReadOnlySpan{byte}, string, out string?, Action{List{string}}?)"/>
    /// <param name="forGood">The parser read the file and will not have it. False where the host's answers or a lack of
    /// memory ended the parse: the same bytes may be a model the next time.</param>
    internal static ModelDef? Parse(ReadOnlySpan<byte> data, string name, out string? error, out bool forGood, Action<List<string>>? named = null)
    {
        forGood = false;
        string? refused = null;
        try
        {
            ModelDef? m = RustHost.MdlParse(data, named, MaterialHint, kept =>
            {
                var block = new MdlBlock(kept);
                (int outside, int misses) = block.Tally;
                if (outside != 0) Interlocked.Add(ref Tally.OutOfRange, outside);
                if (misses != 0) Interlocked.Add(ref Tally.HintMisses, misses);
                if (block.Answered) return block.Model(name);
                refused = block.Refusal();
                return null;
            });
            error = refused;
            forGood = refused != null && !refused.StartsWith(nameof(OutOfMemoryException), StringComparison.Ordinal);
            if (m == null) return null;
            m.FileBytes = data.Length;
            int still = CX.Alloy.Physics.DanglyRig.BuildAll(m);
            if (still == 0) return m;
            m.Refusals++;
            string note = $"{still} dangly node(s) have more to move than the file may ask for, and are drawn at rest";
            m.RefusalNote = m.RefusalNote.Length == 0 ? note : $"{m.RefusalNote}; {note}";
            return m;
        }
        catch (Exception e)
        {
            error = $"{e.GetType().Name}: {e.Message}";
            return null;
        }
    }

    /// <summary>The tangent frame of a mesh whose material's render hint came after its parse: a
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
            hint = MaterialHint?.Invoke(material) ?? 0;
            if (hint == 0) Interlocked.Increment(ref Tally.HintMisses);
        }
        if (hint is not (2 or 3)) return;
        (Kept<Vector4> tangents, int[] copies, int[] moved) = RustHost.MdlTangents(md.Positions, md.Normals, md.Uv[0], md.Indices, n.Kind == NodeKind.AnimMesh, static kept =>
        {
            var block = new MdlBlock(kept);
            int outside = block.Tally.OutOfRange;
            if (outside != 0) Interlocked.Add(ref Tally.OutOfRange, outside);
            return block.Answered ? block.Tangents() : throw new InvalidOperationException(block.Refusal());
        });
        if (tangents.Length == 0) return;
        if (copies.Length != 0)
        {
            int verts = md.Positions.Length;
            Kept<Vector3> positions = md.Positions;
            Split(ref positions, verts, copies);
            md.Positions = positions;
            Split(ref md.Normals, verts, copies);
            for (int s = 0; s < md.Uv.Length; s++) Split(ref md.Uv[s], verts, copies);
            Split(ref md.Colors, verts, copies);
            Split(ref md.Room, verts, copies);
            if (n.Dangly != null) Split(ref n.Dangly.Constraints, verts, copies);
            if (n.Skin != null) Split(n.Skin, verts, copies);
            if (n.Rig != null)
            {
                Kept<float> mobility = n.Rig.Mobility;
                Split(ref mobility, verts, copies);
                n.Rig.Mobility = mobility.ToArray();
            }
            if (n.Rig?.Skin != null) Split(n.Rig.Skin, verts, copies);
            uint[] indices = md.Indices.ToArray();
            for (int k = 0; k + 1 < moved.Length; k += 2) indices[moved[k]] = (uint)moved[k + 1];
            Kept<uint> now = indices;
            // The first draw group and the draw list may be one list, and stay one.
            if (md.VertexIndices.Length != 0 && ReferenceEquals(md.VertexIndices[0], md.Indices)) md.VertexIndices[0] = now;
            md.Indices = now;
        }
        md.Tangents = tangents;
    }

    /// <summary>Appends the entries of the copied vertices to a list of <paramref name="each"/> a vertex; one of another length is
    /// not such a list.</summary>
    private static void Split<T>(ref Kept<T> a, int verts, int[] copies, int each = 1) where T : unmanaged
    {
        if (a.Length == 0 || a.Length != (long)verts * each) return;
        int at = a.Length;
        Kept<T> grown = Kept.New(checked((verts + copies.Length) * each), out Span<T> room);
        a.Span.CopyTo(room);
        foreach (int from in copies)
        {
            room.Slice(from * each, each).CopyTo(room[at..]);
            at += each;
        }
        a = grown;
    }

    private static void Split(SkinDef s, int verts, int[] copies)
    {
        Split(ref s.Weights, verts, copies);
        Split(ref s.Bones, verts, copies);
        Split(ref s.BoneIndices, verts, copies, 4);
        Split(ref s.Influences, verts, copies);
    }
}
