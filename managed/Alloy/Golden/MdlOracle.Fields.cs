using System;
using System.Collections.Generic;
using System.Globalization;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Every field a parse leaves in a <see cref="ModelDef"/>, named and in one order: what the model oracle records
/// and what <c>tools/mdlcheck</c> compares two parsers by. A field at its usual value is left out; an array is its length
/// and a digest, so a line says nothing of a file's content but its names. Engine-free.</summary>
internal sealed class MdlFields
{
    /// <summary>One thing of the model (the model, a node, an animation, one of its nodes) and its fields.</summary>
    internal readonly record struct Part(string Where, List<(string Name, string Value)> Fields);

    private readonly List<Part> _parts = [];
    private List<(string, string)> _to = [];

    /// <summary>What <paramref name="m"/> holds, part by part: the model, its nodes, its animations.</summary>
    internal static List<Part> Of(ModelDef m)
    {
        var f = new MdlFields();
        f.Model(m);
        return f._parts;
    }

    private void Open(string where) => _parts.Add(new Part(where, _to = []));

    private void Put(string name, string value, string usual) { if (value != usual) _to.Add((name, value)); }
    private void Text(string name, string value, string usual = "") => Put(name, Say(value), Say(usual));
    private void Num(string name, long value, long usual = 0) => Put(name, value.ToString(CultureInfo.InvariantCulture), usual.ToString(CultureInfo.InvariantCulture));
    private void Flag(string name, bool value, bool usual = false) => Num(name, value ? 1 : 0, usual ? 1 : 0);
    private void Flt(string name, float value, float usual = 0f) => Put(name, Say(value), Say(usual));
    private void Vec(string name, Vector3 v, Vector3 usual = default) => Put(name, Say(v), Say(usual));

    /// <summary>An array's length and the digest of its words; every not-a-number is one, and -0 is not 0.</summary>
    private void Many<T>(string name, Kept<T>? a) where T : unmanaged
        => Put(name, a == null ? "null" : a.Length == 0 ? "0" : $"{a.Length}:{Digest<T>(a):x8}", "0");

    private void Many<T>(string name, T[] a) where T : unmanaged => Many(name, Kept.Of<T>(a));
    private void Floats<T>(string name, T[] a) where T : unmanaged => Floats(name, Kept.Of<T>(a));
    private void Floats<T>(string name, KeptIn<T> a) where T : unmanaged => Floats(name, new Kept<T>(a));

    private void Floats<T>(string name, Kept<T>? a) where T : unmanaged
        => Put(name, a == null ? "null" : a.Length == 0 ? "0" : $"{a.Length}:{DigestFloats(MemoryMarshal.Cast<T, float>(a.Span)):x8}", "0");

    private void Texts(string name, string[] a)
    {
        if (a.Length == 0) return;
        _to.Add((name, a.Length > 4 ? $"{a.Length}:{Digest(string.Join('\n', a).AsSpan()):x8}" : $"[{string.Join(',', Array.ConvertAll(a, Say))}]"));
    }

    private void Model(ModelDef m)
    {
        Open("model");
        Text("Name", m.Name); Text("StatedName", m.StatedName); Text("SuperName", m.SuperName);
        Num("Classification", m.Classification); Flag("Fog", m.Fog, true); Flt("AnimScale", m.AnimScale, 1f);
        Vec("BMin", m.BMin); Vec("BMax", m.BMax); Flt("Radius", m.Radius);
        Flag("FromAscii", m.FromAscii); Put("ContentHash", m.ContentHash.ToString("x16"), "");
        Num("Refusals", m.Refusals); Text("RefusalNote", m.RefusalNote);
        Num("NodeIdNext", m.NodeIdNext); Flag("NodeIdsSynced", m.NodeIdsSynced);
        Num("Nodes", m.Nodes.Length); Num("Anims", m.Anims.Length);
        uint named = Seed;
        foreach ((string k, int v) in m.NodeByName) named = Step(Step(named, Digest(k.AsSpan())), (uint)v);
        Put("NodeByName", $"{m.NodeByName.Count}:{named:x8}", $"0:{Seed:x8}");
        for (int i = 0; i < m.Nodes.Length; i++) { Open($"node {i}"); Node(m.Nodes[i]); }
        for (int i = 0; i < m.Anims.Length; i++) Anim(i, m.Anims[i]);
    }

    private void Node(NodeDef n)
    {
        Text("Name", n.Name); Num("Index", n.Index); Num("Parent", n.Parent, -1); Many("Children", n.Children);
        Put("Kind", n.Kind.ToString(), "Dummy"); Num("ContentFlags", n.ContentFlags); Num("PartNumber", n.PartNumber);
        Num("FileIndex", n.FileIndex); Flag("InheritColor", n.InheritColor);
        Vec("Position", n.Position); Put("Orientation", Say(n.Orientation), Say(Quaternion.Identity)); Flt("Scale", n.Scale, 1f);
        Tracks(n.Controllers);
        if (n.Mesh != null) Mesh(n.Mesh);
        if (n.Skin != null) Skin("Skin.", n.Skin);
        if (n.Dangly is { } d)
        {
            Floats("Dangly.Constraints", d.Constraints); Flt("Dangly.Displacement", d.Displacement);
            Flt("Dangly.Tightness", d.Tightness); Flt("Dangly.Period", d.Period); Flag("Dangly", true);
        }
        if (n.AnimMesh != null) Frames(n.AnimMesh);
        if (n.Aabb is { } b) Tree(b.Tree);
        if (n.Light != null) Light(n.Light);
        if (n.Emitter != null) Emitter(n.Emitter);
        if (n.Reference is { } r) { Text("Reference.Model", r.Model); Flag("Reference.Reattachable", r.Reattachable); Flag("Reference", true); }
        if (n.Rig != null) Rig(n.Rig);
    }

    private void Tracks(ControllerTrack[] tracks)
    {
        if (tracks.Length == 0) return;
        if (tracks.Length > 8)
        {
            uint all = Seed;
            foreach (ControllerTrack t in tracks) all = Step(all, Digest(Track(t).AsSpan()));
            Put("Controllers", $"{tracks.Length}:{all:x8}", "");
        }
        else for (int i = 0; i < tracks.Length; i++) Put($"Controllers[{i}]", Track(tracks[i]), "");
    }

    private static string Track(ControllerTrack t)
        => $"{t.Type}/{t.Columns}{(t.Bezier ? "b" : "")}{(t.EmptySingle ? "e" : "")}/{t.Times.Length}:{DigestFloats(t.Times):x8}/{t.Values.Length}:{DigestFloats(t.Values):x8}";

    private void Mesh(MeshDef m)
    {
        Flag("Mesh", true);
        Floats("Mesh.Positions", m.Positions); Floats("Mesh.Normals", m.Normals); Floats("Mesh.Tangents", m.Tangents);
        for (int s = 0; s < m.Uv.Length; s++) Floats($"Mesh.Uv[{s}]", m.Uv[s]);
        Num("Mesh.Uv", m.Uv.Length, 4);
        Many("Mesh.Colors", m.Colors); Floats("Mesh.Room", m.Room); Many("Mesh.Indices", m.Indices); Faces(m.Faces);
        Texts("Mesh.Textures", m.Textures); Text("Mesh.MaterialName", m.MaterialName); Text("Mesh.RenderHint", m.RenderHint);
        Vec("Mesh.Diffuse", m.Diffuse, Vector3.One); Vec("Mesh.Ambient", m.Ambient, Vector3.One); Vec("Mesh.Specular", m.Specular);
        Flt("Mesh.Shininess", m.Shininess, 1f); Num("Mesh.TransparencyHint", m.TransparencyHint); Num("Mesh.TileFade", m.TileFade);
        Flag("Mesh.Render", m.Render, true); Flag("Mesh.Shadow", m.Shadow, true); Flag("Mesh.Beaming", m.Beaming);
        Flag("Mesh.Lightmapped", m.Lightmapped); Flag("Mesh.RotateTexture", m.RotateTexture);
        Vec("Mesh.BMin", m.BMin); Vec("Mesh.BMax", m.BMax); Vec("Mesh.Average", m.Average);
        Flt("Mesh.Radius", m.Radius); Flt("Mesh.SurfaceArea", m.SurfaceArea);
        Num("Mesh.RenderHintId", m.RenderHintId); Many("Mesh.VertexIndexCounts", m.VertexIndexCounts);
        Jagged("Mesh.VertexIndices", m.VertexIndices, static a => Digest<uint>(a));
        // The first group and the draw list may be one array, which the late tangent pass then writes for both.
        Flag("Mesh.IndicesAreGroup0", m.VertexIndices.Length != 0 && m.Indices.Length != 0 && ReferenceEquals(m.VertexIndices[0], m.Indices));
        Many("Mesh.LeftoverFaces", m.LeftoverFaces); Num("Mesh.UvSetCount", m.UvSetCount); Flag("Mesh.WalkMesh", m.WalkMesh);
        if (m.Raw is not { } r) return;
        Flag("Mesh.Raw", true);
        Floats("Mesh.Raw.Verts", r.Verts); Floats("Mesh.Raw.Colors", r.Colors); Floats("Mesh.Raw.Normals", r.Normals);
        for (int s = 0; s < r.TVerts.Length; s++) Floats($"Mesh.Raw.TVerts[{s}]", r.TVerts[s]);
        for (int s = 0; s < r.TexIndices.Length; s++) Floats($"Mesh.Raw.TexIndices[{s}]", r.TexIndices[s]);
        Num("Mesh.Raw.TVerts", r.TVerts.Length, 4); Num("Mesh.Raw.TexIndices", r.TexIndices.Length, 3);
        Floats("Mesh.Raw.Tangents", r.Tangents); Many("Mesh.Raw.Faces", r.Faces); Many("Mesh.Raw.MirrorList", r.MirrorList);
    }

    private void Faces(Kept<FaceDef> faces)
    {
        if (faces.Length == 0) return;
        uint corners = Seed, group = Seed, surface = Seed, next = Seed, plane = Seed;
        foreach (FaceDef f in faces)
        {
            corners = Step(Step(Step(corners, (uint)f.V0), (uint)f.V1), (uint)f.V2);
            group = Step(group, (uint)f.SmoothGroup);
            surface = Step(surface, (uint)f.Surface);
            next = Step(Step(Step(next, (uint)f.Adj0), (uint)f.Adj1), (uint)f.Adj2);
            plane = Step(Step(Step(Step(plane, Bits(f.PlaneNormal.X)), Bits(f.PlaneNormal.Y)), Bits(f.PlaneNormal.Z)), Bits(f.PlaneDistance));
        }
        Put("Mesh.Faces", $"{faces.Length}:{corners:x8}", ""); Put("Mesh.Faces.SmoothGroup", $"{group:x8}", "");
        Put("Mesh.Faces.Surface", $"{surface:x8}", ""); Put("Mesh.Faces.Adj", $"{next:x8}", ""); Put("Mesh.Faces.Plane", $"{plane:x8}", "");
    }

    private void Skin(string at, SkinDef s)
    {
        Flag(at.TrimEnd('.'), true);
        Floats(at + "Weights", s.Weights); Many(at + "Bones", s.Bones); Many(at + "BoneNodes", s.BoneNodes);
        Flag(at + "BoneNodesAreMap", s.BoneNodesAreMap); Texts(at + "BoneNames", s.BoneNames); Many(at + "BoneIndices", s.BoneIndices);
        Many(at + "BoneConstantIndices", s.BoneConstantIndices); Many(at + "Influences", s.Influences);
        Floats(at + "BindRotation", s.BindRotation); Floats(at + "BindTranslation", s.BindTranslation);
        Num(at + "SlotBind", s.SlotBind.Length);
    }

    private void Frames(AnimMeshDef a)
    {
        Flag("AnimMesh", true);
        Flt("AnimMesh.SamplePeriod", a.SamplePeriod);
        Jagged("AnimMesh.Positions", a.Positions, static f => DigestFloats(MemoryMarshal.Cast<Vector3, float>(f)));
        Jagged("AnimMesh.Uvs", a.Uvs, static f => DigestFloats(MemoryMarshal.Cast<Vector2, float>(f)));
        Jagged("AnimMesh.Normals", a.Normals, static f => DigestFloats(MemoryMarshal.Cast<Vector3, float>(f)));
    }

    private void Tree(Kept<AabbNode> tree)
    {
        Flag("Aabb", true);
        if (tree.Length == 0) return;
        uint box = Seed, links = Seed, plane = Seed;
        foreach (AabbNode n in tree)
        {
            box = Step(Step(Step(box, Bits(n.BMin.X)), Bits(n.BMin.Y)), Bits(n.BMin.Z));
            box = Step(Step(Step(box, Bits(n.BMax.X)), Bits(n.BMax.Y)), Bits(n.BMax.Z));
            links = Step(Step(Step(links, (uint)n.Left), (uint)n.Right), (uint)n.Face);
            plane = Step(plane, (uint)n.Plane);
        }
        Put("Aabb.Tree", $"{tree.Length}:{links:x8}", ""); Put("Aabb.Tree.Box", $"{box:x8}", ""); Put("Aabb.Tree.Plane", $"{plane:x8}", "");
    }

    private void Light(LightDef l)
    {
        Flag("Light", true);
        Flt("Light.FlareRadius", l.FlareRadius); Num("Light.Priority", l.Priority, 5); Flag("Light.AmbientOnly", l.AmbientOnly);
        Flag("Light.Dynamic", l.Dynamic, true); Flag("Light.AffectDynamic", l.AffectDynamic, true); Flag("Light.Shadow", l.Shadow, true);
        Flag("Light.GenerateFlare", l.GenerateFlare); Flag("Light.Fading", l.Fading, true); Texts("Light.FlareTextures", l.FlareTextures);
        Floats("Light.FlareSizes", l.FlareSizes); Floats("Light.FlarePositions", l.FlarePositions); Floats("Light.FlareColors", l.FlareColors);
    }

    private void Emitter(EmitterDef e)
    {
        Flag("Emitter", true);
        Text("Emitter.Update", e.Update); Text("Emitter.Render", e.Render); Text("Emitter.Blend", e.Blend);
        Text("Emitter.Texture", e.Texture); Text("Emitter.ChunkName", e.ChunkName);
        Num("Emitter.XGrid", e.XGrid); Num("Emitter.YGrid", e.YGrid); Num("Emitter.SpawnType", e.SpawnType);
        Num("Emitter.RenderOrder", e.RenderOrder); Num("Emitter.Flags", e.Flags); Flt("Emitter.DeadSpace", e.DeadSpace);
        Flt("Emitter.BlastRadius", e.BlastRadius); Flt("Emitter.BlastLength", e.BlastLength);
        Flag("Emitter.TwoSidedTex", e.TwoSidedTex); Flag("Emitter.Loop", e.Loop);
    }

    private void Rig(DanglyRig r)
    {
        Put("Rig.Class", r.Class.ToString(), ""); Floats("Rig.Mobility", r.Mobility); Flt("Rig.Omega", r.Omega); Flt("Rig.Zeta", r.Zeta);
        Vec("Rig.RestDown", r.RestDown); Vec("Rig.Hang", r.Hang); Flt("Rig.Air", r.Air); Flt("Rig.Cone", r.Cone); Flt("Rig.Arm", r.Arm);
        Num("Rig.Columns", r.Columns, 1); Num("Rig.Segments", r.Segments, 1); Floats("Rig.JointRest", r.JointRest);
        Many("Rig.JointParent", r.JointParent); Floats("Rig.JointCap", r.JointCap); Floats("Rig.DragDiag", r.DragDiag);
        Floats("Rig.DragOff", r.DragOff); Many("Rig.BoneJoint", r.BoneJoint); Flag("Rig.Shear", r.Shear); Flag("Rig.Strand", r.Strand);
        Floats("Rig.Sheet", r.Sheet);
        if (r.Skin != null) Skin("Rig.Skin.", r.Skin);
    }

    private void Anim(int at, AnimDef a)
    {
        Open($"anim {at}");
        Text("Name", a.Name); Flt("Length", a.Length); Flt("TransTime", a.TransTime); Text("AnimRoot", a.AnimRoot);
        Num("RawNodeCount", a.RawNodeCount); Num("Nodes", a.Nodes.Length);
        if (a.Events.Length != 0)
            Put("Events", a.Events.Length > 6 ? $"{a.Events.Length}:{Digest(string.Join(',', Array.ConvertAll(a.Events, Say)).AsSpan()):x8}"
                                              : string.Join(',', Array.ConvertAll(a.Events, Say)), "");
        for (int i = 0; i < a.Nodes.Length; i++)
        {
            AnimNode n = a.Nodes[i];
            Open($"anim {at} node {i}");
            Text("Name", n.Name); Put("Kind", n.Kind.ToString(), "Dummy"); Num("DeclaredIndex", n.DeclaredIndex, -1);
            Num("PartNumber", n.PartNumber, int.MinValue); Num("Parent", n.Parent, -1);
            Tracks(n.Controllers);
            if (n.AnimMesh != null) Frames(n.AnimMesh);
        }
    }

    private void Jagged<T>(string name, Kept<T>[] a, Func<Kept<T>, uint> digest) where T : unmanaged
    {
        if (a.Length == 0) return;
        uint all = Seed;
        long total = 0;
        foreach (Kept<T> one in a) { all = Step(Step(all, (uint)one.Length), digest(one)); total += one.Length; }
        Put(name, $"{a.Length}/{total}:{all:x8}", "");
    }

    // ---- how a value is said ----

    private static string Say(AnimEvent e) => $"{Say(e.Time)} {Say(e.Name)}";

    private static string Say(float f) => float.IsNaN(f) ? "NaN" : f.ToString("R", CultureInfo.InvariantCulture);
    private static string Say(Vector3 v) => $"({Say(v.X)} {Say(v.Y)} {Say(v.Z)})";
    private static string Say(Quaternion q) => $"({Say(q.X)} {Say(q.Y)} {Say(q.Z)} {Say(q.W)})";

    /// <summary>A name as it is, anything that would break a row as <c>\xNN</c>, a long one cut to its length and digest.</summary>
    internal static string Say(string? s)
    {
        if (s == null) return "null";
        if (s.Length > 48) return $"{Say(s[..16])}..{s.Length}:{Digest(s.AsSpan()):x8}";
        var to = new StringBuilder(s.Length + 2).Append('\'');
        foreach (char c in s)
        {
            if (c is > ' ' and < '\x7f' and not ('\\' or '\'')) to.Append(c);
            else to.Append(CultureInfo.InvariantCulture, $"\\x{(int)c:x2}");
        }
        return to.Append('\'').ToString();
    }

    private const uint Seed = 2166136261;

    private static uint Step(uint h, uint word)
    {
        h = (h ^ word) * 0x9E3779B1;
        return h ^ (h >> 15);
    }

    private static uint Bits(float f) => float.IsNaN(f) ? 0x7FC00000u : BitConverter.SingleToUInt32Bits(f);

    private static uint DigestFloats(ReadOnlySpan<float> a)
    {
        uint h = Seed;
        foreach (float f in a) h = Step(h, Bits(f));
        return h;
    }

    internal static uint Digest<T>(ReadOnlySpan<T> a) where T : unmanaged
    {
        ReadOnlySpan<byte> b = MemoryMarshal.AsBytes(a);
        uint h = Seed;
        foreach (uint w in MemoryMarshal.Cast<byte, uint>(b)) h = Step(h, w);
        foreach (byte rest in b[(b.Length & ~3)..]) h = Step(h, rest);
        return h;
    }

    private static uint Digest<T>(T[] a) where T : unmanaged => Digest<T>(a.AsSpan());
}
