using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_model.h <c>CxModelService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxModelTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, ModelHost.NodeInfo*, int> Node;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, byte*, int, int> NodeName;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, int, int*, void*> MeshArray;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, int, int, void*> MeshResize;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, ModelHost.Bounds*, int> MeshBounds;
    public delegate* unmanaged[Cdecl]<ModelHost.Ctx*, int, ModelHost.Bounds*, int> MeshSetBounds;
}

/// <summary>The <c>cx.model</c> service: <c>model.parsed</c> fires on the thread that parsed a model (the cache's
/// loader thread, or the game thread for an engine-read fallback), before the cache files it, and its ctx lets a
/// plugin read and rewrite each mesh's arrays and bounds. Arrays a plugin is handed stay pinned for the callback;
/// a resize replaces the array. A mesh a plugin leaves breaking an invariant it held before drops the model.</summary>
internal sealed unsafe class ModelHost : IPluginHostService
{
    public string Name => "cx.model";
    public uint Version => 1;

    /// <summary>sdk/services/cx_model.h <c>CxMeshArray</c>.</summary>
    internal const int Positions = 0, Normals = 1, Tangents = 2, Uv0 = 3, Uv3 = 6, Colors = 7, Indices = 8, Faces = 9;

    /// <summary>sdk/services/cx_model.h <c>CxModelCtx</c>: the point's context; <see cref="Call"/> is the host's own.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Ctx
    {
        public byte* Name, Resref;
        public int Nodes, Reserved;
        public nint Call;
    }

    /// <summary>sdk/services/cx_model.h <c>CxModelNode</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct NodeInfo
    {
        public int Kind, Parent, HasMesh, Render, WalkMesh, Vertices, Indices, Faces;
    }

    /// <summary>sdk/services/cx_model.h <c>CxMeshBounds</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Bounds
    {
        public Vector3 BMin, BMax, Average;
        public float Radius, SurfaceArea;
    }

    /// <summary>One firing: the model, the arrays pinned for it, and each touched mesh's invariants on first touch.</summary>
    private sealed class Call
    {
        public required ModelDef Model;
        public readonly List<GCHandle> Pins = [];
        public readonly Dictionary<MeshDef, int> Touched = new(ReferenceEqualityComparer.Instance);
    }

    private sealed class ModelHostState
    {
        public int Parsed = -1;
        public CxModelTable* Table;
        public long Fired, Dropped;
    }

    private static readonly ModelHostState _s = new();

    /// <summary>The <c>model.parsed</c> point id; -1 until the services are prepared.</summary>
    internal static int ParsedPoint => _s.Parsed;

    public void Prepare(HookService hooks, ExtenderLog log) => _s.Parsed = HookPoints.DeclareHost("model.parsed");

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxModelTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxModelTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxModelTable);
        t->Node = &HNode;
        t->NodeName = &HNodeName;
        t->MeshArray = &HMeshArray;
        t->MeshResize = &HMeshResize;
        t->MeshBounds = &HMeshBounds;
        t->MeshSetBounds = &HMeshSetBounds;
        _s.Table = t;
        return t;
    }

    /// <summary>ModelFeed's seam: fires <c>model.parsed</c> on <paramref name="m"/>; false (with why) when a plugin left a
    /// mesh broken and the model must be refused. Free when nothing hooks the point.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool Parsed(ModelDef m, string resref, out string? why)
    {
        why = null;
        return !HookPoints.Hooked(_s.Parsed) || Fire(m, resref, out why);
    }

    private static bool Fire(ModelDef m, string resref, out string? why)
    {
        why = null;
        var call = new Call { Model = m };
        GCHandle self = GCHandle.Alloc(call);
        nint name = Marshal.StringToCoTaskMemUTF8(m.Name), res = Marshal.StringToCoTaskMemUTF8(resref);
        try
        {
            var ctx = new Ctx { Name = (byte*)name, Resref = (byte*)res, Nodes = m.Nodes.Length, Call = GCHandle.ToIntPtr(self) };
            HookPoints.Before(_s.Parsed, &ctx);   // nothing of CX's own to skip: a BEFORE's skip only skips the REPLACE
            HookPoints.After(_s.Parsed, &ctx);
            Interlocked.Increment(ref _s.Fired);
            foreach ((MeshDef mesh, int held) in call.Touched)
            {
                int now = Invariants(mesh);
                if ((held & ~now) == 0) continue;
                Interlocked.Increment(ref _s.Dropped);
                why = $"a plugin on model.parsed left a mesh inconsistent (invariants {held:x} -> {now:x})";
                return false;
            }
            return true;
        }
        finally
        {
            foreach (GCHandle h in call.Pins) h.Free();
            self.Free();
            Marshal.FreeCoTaskMem(name);
            Marshal.FreeCoTaskMem(res);
        }
    }

    /// <summary>Firings and refused models since start, for <c>/plugins</c> style reports and the self-check.</summary>
    internal static (long Fired, long Dropped) Tally => (Interlocked.Read(ref _s.Fired), Interlocked.Read(ref _s.Dropped));

    /// <summary>Bit per invariant a renderer relies on: per-vertex arrays match the positions (or are empty), the index
    /// list is whole triangles inside the vertices, and the faces match the triangles.</summary>
    private static int Invariants(MeshDef m)
    {
        int nv = m.Positions.Length, bits = 0;
        static bool Fits(int n, int nv) => n == 0 || n == nv;
        if (m.Normals.Length == nv) bits |= 1;
        if (Fits(m.Tangents.Length, nv)) bits |= 2;
        if (Fits(m.Colors.Length, nv)) bits |= 4;
        bool uv = m.Uv.Length == 4;
        foreach (Vector2[] u in m.Uv) uv &= Fits(u.Length, nv);
        if (uv) bits |= 8;
        if (m.Indices.Length % 3 == 0) bits |= 16;
        bool inside = true;
        foreach (uint i in m.Indices) inside &= i < (uint)nv;
        if (inside) bits |= 32;
        if (m.Faces.Length * 3 == m.Indices.Length) bits |= 64;
        bool corners = true;
        foreach (FaceDef f in m.Faces) corners &= (uint)f.V0 < (uint)nv && (uint)f.V1 < (uint)nv && (uint)f.V2 < (uint)nv;
        if (corners) bits |= 128;
        return bits;
    }

    private static Call? CallOf(Ctx* ctx)
        => ctx == null || ctx->Call == 0 ? null : GCHandle.FromIntPtr(ctx->Call).Target as Call;

    private static NodeDef? NodeOf(Ctx* ctx, int node, out Call? call)
    {
        call = CallOf(ctx);
        return call != null && (uint)node < (uint)call.Model.Nodes.Length ? call.Model.Nodes[node] : null;
    }

    private static MeshDef? MeshOf(Ctx* ctx, int node, out Call? call) => NodeOf(ctx, node, out call)?.Mesh;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HNode(Ctx* ctx, int node, NodeInfo* o)
    {
        if (o == null || NodeOf(ctx, node, out _) is not { } n) return -1;
        MeshDef? m = n.Mesh;
        *o = new NodeInfo
        {
            Kind = (int)n.Kind, Parent = n.Parent, HasMesh = m != null ? 1 : 0,
            Render = m is { Render: true } ? 1 : 0, WalkMesh = m is { WalkMesh: true } ? 1 : 0,
            Vertices = m?.Positions.Length ?? 0, Indices = m?.Indices.Length ?? 0, Faces = m?.Faces.Length ?? 0,
        };
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HNodeName(Ctx* ctx, int node, byte* o, int cap)
    {
        if (NodeOf(ctx, node, out _) is not { } n) return -1;
        byte[] b = System.Text.Encoding.UTF8.GetBytes(n.Name);
        if (o != null && cap > 0)
        {
            int k = Math.Min(b.Length, cap - 1);
            for (int i = 0; i < k; i++) o[i] = b[i];
            o[k] = 0;
        }
        return b.Length;
    }

    /// <summary>The array <paramref name="which"/> names on <paramref name="m"/>, as an object to pin, and its length.</summary>
    private static Array? ArrayOf(MeshDef m, int which) => which switch
    {
        Positions => m.Positions,
        Normals => m.Normals,
        Tangents => m.Tangents,
        >= Uv0 and <= Uv3 => m.Uv.Length > which - Uv0 ? m.Uv[which - Uv0] : null,
        Colors => m.Colors,
        Indices => m.Indices,
        Faces => m.Faces,
        _ => null,
    };

    /// <summary>Pins <paramref name="a"/> for the rest of the firing; its first element, or null when empty.</summary>
    private static void* Pin(Call call, Array a)
    {
        if (a.Length == 0) return null;
        GCHandle h = GCHandle.Alloc(a, GCHandleType.Pinned);
        call.Pins.Add(h);
        return (void*)h.AddrOfPinnedObject();
    }

    /// <summary>A mesh is touched once a plugin may write it: its invariants then are what it must keep.</summary>
    private static void Touch(Call call, MeshDef m)
    {
        if (!call.Touched.ContainsKey(m)) call.Touched[m] = Invariants(m);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void* HMeshArray(Ctx* ctx, int node, int which, int* count)
    {
        if (count != null) *count = 0;
        if (MeshOf(ctx, node, out Call? call) is not { } m || ArrayOf(m, which) is not { } a) return null;
        Touch(call!, m);
        if (count != null) *count = a.Length;
        return Pin(call!, a);
    }

    private static T[] Resized<T>(T[] old, int n)
    {
        if (n == 0) return Array.Empty<T>();
        var a = new T[n];
        Array.Copy(old, a, Math.Min(old.Length, n));
        return a;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void* HMeshResize(Ctx* ctx, int node, int which, int count)
    {
        if (count < 0 || MeshOf(ctx, node, out Call? call) is not { } m || ArrayOf(m, which) == null) return null;
        Touch(call!, m);
        Array a;
        switch (which)
        {
            case Positions: a = m.Positions = Resized(m.Positions, count); break;
            case Normals: a = m.Normals = Resized(m.Normals, count); break;
            case Tangents: a = m.Tangents = Resized(m.Tangents, count); break;
            case Colors: a = m.Colors = Resized(m.Colors, count); break;
            case Indices: a = m.Indices = Resized(m.Indices, count); break;
            case Faces: a = m.Faces = Resized(m.Faces, count); break;
            default:
                // a fresh outer array: a MeshDef.Copy() made later must not share a set swapped here
                var uv = (Vector2[][])m.Uv.Clone();
                a = uv[which - Uv0] = Resized(uv[which - Uv0], count);
                m.Uv = uv;
                break;
        }
        return Pin(call!, a);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HMeshBounds(Ctx* ctx, int node, Bounds* o)
    {
        if (o == null || MeshOf(ctx, node, out _) is not { } m) return -1;
        *o = new Bounds { BMin = m.BMin, BMax = m.BMax, Average = m.Average, Radius = m.Radius, SurfaceArea = m.SurfaceArea };
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HMeshSetBounds(Ctx* ctx, int node, Bounds* b)
    {
        if (b == null || MeshOf(ctx, node, out _) is not { } m) return -1;
        if (!float.IsFinite(b->Radius) || b->Radius < 0f) return -1;
        m.BMin = b->BMin; m.BMax = b->BMax; m.Average = b->Average; m.Radius = b->Radius; m.SurfaceArea = b->SurfaceArea;
        return 0;
    }
}
