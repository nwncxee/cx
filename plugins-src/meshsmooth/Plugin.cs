// Mesh smoothing: rounds low-polygon curved shapes as their models load, through cx.model's model.parsed.
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.MeshSmooth;

internal static unsafe class Plugin
{
    private sealed class MeshSmoothState
    {
        public CxModelService* Model;
        public int Smooth = -1;
        /// <summary>Meshes split, and models whose split threw and were kept as parsed; bumped from the loader thread.</summary>
        public int Meshes, Refused;
    }

    private static readonly MeshSmoothState _s = new();

    [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
    private static int Init(CxHostTable* host, int self)
    {
        if (!Cx.Attach(host, self)) return 1;
        _s.Model = Cx.Service<CxModelService>("cx.model", 1);
        if (_s.Model == null) { Cx.Log("this CX has no cx.model v1"); return 1; }
        _s.Smooth = Cx.Toggle("smooth", "Smooth rounded models", true,
            "Low-polygon rounded shapes on tiles and placeables -- columns, barrels, rocks, arches -- are curved out between "
            + "their corners as they load, so their outlines stop looking faceted. Hard edges stay sharp. Armour and clothing "
            + "parts round off too; heads and creatures are left as they are. Applies to models loaded after a change.",
            CxAbi.TierAdvanced);
        if (Cx.On("model.parsed", CxAbi.After, &OnParsed) != 0) { Cx.Log("model.parsed refused the hook"); return 1; }
        Cx.Command("meshsmooth", "How many meshes mesh smoothing has rounded.", &OnStats);
        Cx.Command("meshsmoothcheck", "Runs mesh smoothing's self-checks.", &OnCheck);
        return 0;
    }

    /// <summary>Loader thread: smooth every eligible mesh of the model. Skinned and animated-mesh models are left whole.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int OnParsed(void* user, void* ctx)
    {
        var c = (CxModelCtx*)ctx;
        try
        {
            if (!Cx.GetBool(_s.Smooth) || PnSplit.IsCharacter(Marshal.PtrToStringUTF8((nint)c->Name) ?? "")) return CxAbi.Continue;
            CxModelService* svc = _s.Model;
            CxModelNode n;
            for (int i = 0; i < c->Nodes; i++)
                if (svc->Node(c, i, &n) == 0 && n.Kind is CxMesh.NodeSkin or CxMesh.NodeAnimMesh) return CxAbi.Continue;
            for (int i = 0; i < c->Nodes; i++)
            {
                if (svc->Node(c, i, &n) != 0 || n.Kind != CxMesh.NodeTriMesh || n.HasMesh == 0 || n.Render == 0 || n.WalkMesh != 0) continue;
                Mesh m = Read(svc, c, i);
                // the split writes the mesh only once it has finished: a throw leaves the model as parsed
                if (!PnSplit.Smooth(m)) continue;
                Write(svc, c, i, m);
                Interlocked.Increment(ref _s.Meshes);
            }
        }
        catch (Exception) { Interlocked.Increment(ref _s.Refused); }
        return CxAbi.Continue;
    }

    private static T[] Array<T>(CxModelService* svc, CxModelCtx* c, int node, int which) where T : unmanaged
    {
        int n;
        void* p = svc->MeshArray(c, node, which, &n);
        return p == null || n <= 0 ? [] : new ReadOnlySpan<T>(p, n).ToArray();
    }

    private static Mesh Read(CxModelService* svc, CxModelCtx* c, int node)
    {
        var m = new Mesh
        {
            Positions = Array<Vector3>(svc, c, node, CxMesh.Positions),
            Normals = Array<Vector3>(svc, c, node, CxMesh.Normals),
            Tangents = Array<Vector4>(svc, c, node, CxMesh.Tangents),
            Colors = Array<uint>(svc, c, node, CxMesh.Colors),
            Indices = Array<uint>(svc, c, node, CxMesh.Indices),
            Faces = Array<CxModelFace>(svc, c, node, CxMesh.Faces),
        };
        for (int s = 0; s < 4; s++) m.Uv[s] = Array<Vector2>(svc, c, node, CxMesh.Uv0 + s);
        CxMeshBounds b;
        if (svc->MeshBounds(c, node, &b) == 0) { m.BMin = b.BMin; m.BMax = b.BMax; m.Average = b.Average; m.Radius = b.Radius; }
        return m;
    }

    /// <summary>Each array the split rebuilt replaces the model's; an array the mesh lacked stays empty.</summary>
    private static void Put<T>(CxModelService* svc, CxModelCtx* c, int node, int which, T[] a) where T : unmanaged
    {
        if (a.Length == 0) return;
        void* p = svc->MeshResize(c, node, which, a.Length);
        if (p != null) a.AsSpan().CopyTo(new Span<T>(p, a.Length));
    }

    private static void Write(CxModelService* svc, CxModelCtx* c, int node, Mesh m)
    {
        Put(svc, c, node, CxMesh.Positions, m.Positions);
        Put(svc, c, node, CxMesh.Normals, m.Normals);
        Put(svc, c, node, CxMesh.Tangents, m.Tangents);
        Put(svc, c, node, CxMesh.Colors, m.Colors);
        for (int s = 0; s < 4; s++) Put(svc, c, node, CxMesh.Uv0 + s, m.Uv[s]);
        Put(svc, c, node, CxMesh.Indices, m.Indices);
        Put(svc, c, node, CxMesh.Faces, m.Faces);
        CxMeshBounds b;
        if (svc->MeshBounds(c, node, &b) != 0) return;
        b.BMin = m.BMin; b.BMax = m.BMax; b.Radius = m.Radius;
        svc->MeshSetBounds(c, node, &b);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnStats(void* user, byte* args, byte* reply, int cap)
        => Cx.Reply(reply, cap, $"meshsmooth: {Volatile.Read(ref _s.Meshes)} meshes smoothed ({Volatile.Read(ref _s.Refused)} models refused)");

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCheck(void* user, byte* args, byte* reply, int cap)
    {
        Checker check;
        try { check = PnSplit.SelfCheck(); }
        catch (Exception e) { Cx.Reply(reply, cap, $"meshsmoothcheck: FAILED -- threw {e.Message}"); return; }
        string line = check.Ok ? "meshsmoothcheck: passed" : "meshsmoothcheck: FAILED -- " + string.Join("; ", check.Fails);
        Cx.Log(line);
        Cx.Reply(reply, cap, line);
    }
}
