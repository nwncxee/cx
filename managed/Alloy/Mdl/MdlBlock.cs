using System;
using System.Collections.Generic;
using System.IO;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>Reads what <c>cx_core::formats::mdl::pack</c> wrote, field by field in the same order. A block that ends early
/// throws; the names are Latin-1 and the numbers little-endian.</summary>
internal ref struct MdlBlock
{
    private readonly KeptBlock _of;
    private readonly ReadOnlySpan<byte> _block;
    private int _at;
    /// <summary>The names that came so far: one string for all who have the same.</summary>
    private readonly List<string> _names;
    /// <summary>What the strings and the lists of them take, and the letters in the block.</summary>
    private long _nameBytes, _letters;

    internal MdlBlock(KeptBlock block) 
    {
        _of = block;
        _block = block.Bytes;
        _names = [];
    }

    /// <summary>The block holds an answer and not a refusal.</summary>
    internal readonly bool Answered => _block[0] != 0;

    /// <summary>Indices the file states that its arrays do not hold, and meshes whose material had no hint.</summary>
    internal readonly (int OutOfRange, int HintMisses) Tally => (MemoryMarshal.Read<int>(_block[1..]), MemoryMarshal.Read<int>(_block[5..]));

    private const int Head = 9;
    /// <summary><c>pack::ALIGN</c>: the values of a list start at a multiple of this.</summary>
    private const int Align = 4;
    /// <summary><c>pack::AGAIN</c>: in place of a length, the name whose number is in the other bits.</summary>
    private const uint Again = 1u << 31;
    /// <summary>What a string or an array takes beside its letters or entries, about.</summary>
    private const int Header = 24;

    /// <summary>The words of a refusal.</summary>
    internal string Refusal()
    {
        Take(Head);
        return Utf8();
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private ReadOnlySpan<byte> Take(int bytes)
    {
        ReadOnlySpan<byte> taken = _block.Slice(_at, bytes);
        _at += bytes;
        return taken;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private T One<T>() where T : unmanaged => MemoryMarshal.Read<T>(Take(Unsafe.SizeOf<T>()));
    private bool Flag() => One<byte>() != 0;
    private int Count() => checked((int)One<uint>());

    private string Name()
    {
        uint n = One<uint>();
        if (n == 0) return "";
        if ((n & Again) != 0) return _names[(int)(n & ~Again)];
        string name = Encoding.Latin1.GetString(Take(checked((int)n)));
        _names.Add(name);
        _letters += name.Length;
        _nameBytes += Header + 2L * name.Length;
        return name;
    }

    private string Utf8() => Encoding.UTF8.GetString(Take(Count()));

    /// <summary>Values that stay where Rust wrote them, <paramref name="each"/> to an entry.</summary>
    private KeptIn<T> Here<T>(int each = 1) where T : unmanaged
    {
        int n = checked(Count() * each);
        if (n == 0) return default;
        _at = checked(_at + Align - 1) & -Align;
        KeptIn<T> all = _of.Part<T>(_at, n);
        _at += n * Unsafe.SizeOf<T>();
        return all;
    }

    /// <summary>The same as an array, which does not hold the block.</summary>
    private T[] Copy<T>(int each = 1) where T : unmanaged
    {
        int n = checked(Count() * each);
        if (n == 0) return [];
        _at = checked(_at + Align - 1) & -Align;
        var all = new T[n];
        Take(n * Unsafe.SizeOf<T>()).CopyTo(MemoryMarshal.AsBytes(all.AsSpan()));
        return all;
    }

    /// <inheritdoc cref="Here{T}(int)"/>
    private Kept<T> Many<T>(int each = 1) where T : unmanaged
    {
        KeptIn<T> all = Here<T>(each);
        return all.Length == 0 ? Kept<T>.Empty : new Kept<T>(all);
    }

    private Kept<T>[] Lists<T>() where T : unmanaged
    {
        int n = Count();
        if (n == 0) return [];
        var all = new Kept<T>[n];
        for (int i = 0; i < n; i++) all[i] = Many<T>();
        return all;
    }

    private string[] Names()
    {
        int n = Count();
        if (n == 0) return [];
        var all = new string[n];
        _nameBytes += Header + 8L * n;
        for (int i = 0; i < n; i++) all[i] = Name();
        return all;
    }

    /// <summary>The model, called <paramref name="name"/>.</summary>
    internal ModelDef Model(string name)
    {
        Take(Head);
        var m = new ModelDef
        {
            Name = name, StatedName = Name(), SuperName = Name(), Classification = One<byte>(), Fog = Flag(), FromAscii = Flag(),
            AnimScale = One<float>(), BMin = One<Vector3>(), BMax = One<Vector3>(), Radius = One<float>(), ContentHash = One<ulong>(),
            NodeIdNext = One<int>(), Refusals = One<int>(), RefusalNote = Utf8(),
        };
        m.Nodes = new NodeDef[Count()];
        for (int i = 0; i < m.Nodes.Length; i++)
        {
            m.Nodes[i] = Node(i);
            m.NodeByName.TryAdd(m.Nodes[i].Name, i);
        }
        m.Anims = new AnimDef[Count()];
        for (int i = 0; i < m.Anims.Length; i++) m.Anims[i] = Anim();
        // the letters in the block stay with it for as long as somebody has a part of it
        m.NameBytes = _nameBytes + (_of.Lent ? _letters : 0);
        return _at == _block.Length ? m : throw new InvalidDataException("the model block has a tail");
    }

    private NodeDef Node(int index)
    {
        var n = new NodeDef
        {
            Index = index, Name = Name(), Kind = One<NodeKind>(), InheritColor = Flag(), Parent = One<int>(), PartNumber = One<int>(), FileIndex = One<int>(),
            ContentFlags = One<uint>(), Position = One<Vector3>(), Orientation = One<Quaternion>(), Scale = One<float>(), Children = Many<int>(),
            Controllers = Tracks(),
        };
        if (Flag()) n.Mesh = Mesh();
        if (Flag()) n.Skin = Skin();
        if (Flag()) n.Dangly = new DanglyDef { Constraints = Many<float>(), Displacement = One<float>(), Tightness = One<float>(), Period = One<float>() };
        n.AnimMesh = Frames();
        if (Flag()) n.Aabb = new AabbDef { Tree = Many<AabbNode>() };
        if (Flag()) n.Light = Light();
        if (Flag()) n.Emitter = Emitter();
        if (Flag()) n.Reference = new ReferenceDef { Model = Name(), Reattachable = Flag() };
        return n;
    }

    private ControllerTrack[] Tracks()
    {
        int n = Count();
        if (n == 0) return [];
        var all = new ControllerTrack[n];
        for (int i = 0; i < n; i++)
            all[i] = new ControllerTrack { Type = One<int>(), Columns = One<int>(), Bezier = Flag(), EmptySingle = Flag(), Times = Here<float>(), Values = Here<float>() };
        return all;
    }

    private MeshDef Mesh()
    {
        var m = new MeshDef
        {
            Positions = Many<Vector3>(), Normals = Many<Vector3>(), Tangents = Many<Vector4>(),
            Uv = [Many<Vector2>(), Many<Vector2>(), Many<Vector2>(), Many<Vector2>()],
            Colors = Many<uint>(), Room = Many<float>(), Indices = Many<uint>(), Faces = Many<FaceDef>(),
            Textures = [Name(), Name(), Name(), ""], MaterialName = Name(), RenderHint = Name(), RenderHintId = One<int>(),
            Diffuse = One<Vector3>(), Ambient = One<Vector3>(), Specular = One<Vector3>(), Shininess = One<float>(),
            TransparencyHint = One<int>(), TileFade = One<int>(),
            Render = Flag(), Shadow = Flag(), Beaming = Flag(), Lightmapped = Flag(), RotateTexture = Flag(), WalkMesh = Flag(),
        };
        bool drawsFirstGroup = Flag();
        (m.BMin, m.BMax, m.Average, m.Radius, m.SurfaceArea) = (One<Vector3>(), One<Vector3>(), One<Vector3>(), One<float>(), One<float>());
        (m.UvSetCount, m.VertexIndexCounts, m.VertexIndices, m.LeftoverFaces) = (One<int>(), Many<int>(), Lists<uint>(), Many<uint>());
        // One array and not two equal ones: the late tangent pass writes it for both.
        if (drawsFirstGroup) m.VertexIndices[0] = m.Indices;
        if (Flag())
            m.Raw = new MeshRaw
            {
                Verts = Many<Vector3>(), TVerts = [Many<Vector3>(), Many<Vector3>(), Many<Vector3>(), Many<Vector3>()],
                TexIndices = [Many<Vector3>(), Many<Vector3>(), Many<Vector3>()], Colors = Many<Vector3>(), Normals = Many<Vector3>(),
                Tangents = Many<Vector4>(), Faces = Many<RawFace>(), MirrorList = Many<int>(),
            };
        return m;
    }

    private SkinDef Skin() => new()
    {
        Weights = Many<Vector4>(), Bones = Many<uint>(), BoneIndices = Many<ushort>(4), Influences = Many<int>(), BoneNodes = Many<int>(), BoneNodesAreMap = Flag(),
        BoneNames = Names(), BoneConstantIndices = Many<int>(), BindRotation = Many<Quaternion>(), BindTranslation = Many<Vector3>(),
    };

    private AnimMeshDef? Frames()
        => Flag() ? new AnimMeshDef { SamplePeriod = One<float>(), Positions = Lists<Vector3>(), Uvs = Lists<Vector2>(), Normals = Lists<Vector3>() } : null;

    private LightDef Light() => new()
    {
        FlareRadius = One<float>(), Priority = One<int>(), AmbientOnly = Flag(), Dynamic = Flag(), AffectDynamic = Flag(), Shadow = Flag(),
        GenerateFlare = Flag(), Fading = Flag(), FlareTextures = Names(), FlareSizes = Many<float>(), FlarePositions = Many<float>(), FlareColors = Many<Vector3>(),
    };

    private EmitterDef Emitter() => new()
    {
        Update = Name(), Render = Name(), Blend = Name(), Texture = Name(), ChunkName = Name(),
        XGrid = One<int>(), YGrid = One<int>(), SpawnType = One<int>(), RenderOrder = One<int>(), Flags = One<uint>(),
        DeadSpace = One<float>(), BlastRadius = One<float>(), BlastLength = One<float>(), TwoSidedTex = Flag(), Loop = Flag(),
    };

    private AnimDef Anim()
    {
        var a = new AnimDef { Name = Name(), Length = One<float>(), TransTime = One<float>(), AnimRoot = Name(), RawNodeCount = One<int>() };
        a.Events = new AnimEvent[Count()];
        for (int i = 0; i < a.Events.Length; i++) a.Events[i] = new AnimEvent { Time = One<float>(), Name = Name() };
        a.Nodes = new AnimNode[Count()];
        for (int i = 0; i < a.Nodes.Length; i++)
            a.Nodes[i] = new AnimNode
            {
                Name = Name(), Kind = One<NodeKind>(), DeclaredIndex = One<int>(), PartNumber = One<int>(), Parent = One<int>(), Controllers = Tracks(),
                AnimMesh = Frames(),
            };
        return a;
    }

    /// <summary>A late tangent pass: the tangents, the vertex each new one copies, and the pairs of a place in the index list
    /// and the vertex it names now. All of it is C#'s: the pass runs on the game thread, and a large block made there makes that
    /// thread wait for the allocator while a model worker gives it back.</summary>
    internal (Kept<Vector4> Tangents, int[] Copies, int[] Moved) Tangents()
    {
        Take(Head);
        return (Copy<Vector4>(), Copy<int>(), Copy<int>(2));
    }
}
