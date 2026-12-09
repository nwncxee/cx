using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.model as a plugin meets it: model.parsed fired through the seam, the table driven through its own
/// function pointers from a stand-in callback, and a mesh left broken refusing its model. Oracle: sdk/services/cx_model.h.</summary>
internal static unsafe class ModelHostSelfCheck
{
    /// <summary>What the stand-in callback is to do, and what it saw.</summary>
    private sealed class StandInState
    {
        public CxModelTable* Table;
        public int Mode, Calls, Kind = -1, Vertices = -1, NameLen = -1;
        public string Name = "";
    }

    private static readonly StandInState _t = new();
    private const int Grow = 0, Break = 1;

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ModelHost.SelfCheck");
        check.Expect(sizeof(FaceDef) == 48 && sizeof(ModelHost.Bounds) == 44 && sizeof(ModelHost.Ctx) == 16 + 8 + sizeof(nint)
                     && Marshal.OffsetOf<FaceDef>(nameof(FaceDef.PlaneNormal)) == 32,
                     "FaceDef, CxMeshBounds and CxModelCtx keep cx_model.h's layout");
        HookPoints.ResetForSelfCheck();
        try
        {
            var svc = new ModelHost();
            svc.Prepare(null!, log);
            int p = ModelHost.ParsedPoint;
            _t.Table = (CxModelTable*)svc.Table("selfcheck");
            check.Expect(p >= 0 && HookPoints.Find("model.parsed") == p, "model.parsed is declared as a host point");
            check.Expect(_t.Table->Version == 1 && _t.Table->Size == (uint)sizeof(CxModelTable), "cx.model says its version and size");

            ModelDef m = Model();
            check.Expect(ModelHost.Parsed(m, "x", out string? why) && why == null && _t.Calls == 0, "with nothing hooked the seam passes the model through");

            HookPoints.On(p, HookPoints.PhaseAfter, &Cb, null);
            _t.Mode = Grow;
            check.Expect(ModelHost.Parsed(m, "selfcheck_box", out why) && why == null && _t.Calls == 1, $"an AFTER runs and the model stays ({why})");
            check.Expect(_t.Kind == (int)NodeKind.TriMesh && _t.Vertices == 3 && _t.Name == "me" && _t.NameLen == 4,
                         $"node describes the mesh, node_name cuts at cap and gives the full length (kind {_t.Kind}, {_t.Vertices} vertices, '{_t.Name}')");
            MeshDef mesh = m.Nodes[1].Mesh!;
            check.Expect(mesh.Positions.Length == 4 && mesh.Positions[3] == new Vector3(1f, 1f, 0f) && mesh.Positions[1] == Vector3.UnitX
                         && mesh.Normals.Length == 4 && mesh.Indices.Length == 6 && mesh.Faces.Length == 2 && mesh.Faces[1].V1 == 3,
                         "resized arrays keep their old elements and take the plugin's new ones");
            check.Expect(mesh.Uv[0].Length == 4 && mesh.Uv[0][3] == new Vector2(1f, 1f) && mesh.Uv[1].Length == 0, "a uv set resizes on its own");
            check.Expect(mesh.BMax == new Vector3(1f, 1f, 0f) && mesh.Radius == 2f, "set bounds land on the mesh");

            _t.Mode = Break;
            check.Expect(!ModelHost.Parsed(Model(), "selfcheck_box", out why) && why != null && ModelHost.Tally.Dropped >= 1,
                         $"a mesh left with a half triangle refuses its model ({why})");
        }
        catch (Exception e) { check.Expect(false, $"threw -- {e}"); }
        finally { HookPoints.ResetForSelfCheck(); }
        log.Info(check.Ok ? "ModelHost.SelfCheck: passed" : "ModelHost.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A root and one triangle mesh, normals up, one uv set.</summary>
    private static ModelDef Model()
    {
        var mesh = new MeshDef
        {
            Positions = [Vector3.Zero, Vector3.UnitX, Vector3.UnitY],
            Normals = [Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ],
            Indices = [0, 1, 2],
            Faces = [new FaceDef { V0 = 0, V1 = 1, V2 = 2, Adj0 = -1, Adj1 = -1, Adj2 = -1, PlaneNormal = Vector3.UnitZ }],
            BMax = new Vector3(1f, 1f, 0f), Radius = 1f,
        };
        mesh.Uv = [[Vector2.Zero, Vector2.UnitX, Vector2.UnitY], [], [], []];
        return new ModelDef
        {
            Name = "selfcheck_box",
            Nodes = [new NodeDef { Name = "root", Index = 0 }, new NodeDef { Name = "mesh", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = mesh }],
        };
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Cb(void* user, void* ctx)
    {
        var c = (ModelHost.Ctx*)ctx;
        CxModelTable* t = _t.Table;
        _t.Calls++;
        ModelHost.NodeInfo n;
        if (c->Nodes != 2 || t->Node(c, 1, &n) != 0 || t->Node(c, 2, &n) != -1) return 0;
        t->Node(c, 1, &n);
        _t.Kind = n.Kind;
        _t.Vertices = n.Vertices;
        byte* name = stackalloc byte[3];
        _t.NameLen = t->NodeName(c, 1, name, 3);
        _t.Name = Marshal.PtrToStringUTF8((nint)name) ?? "";   // cut at cap-1: "me"
        if (_t.Mode == Break)
        {
            t->MeshResize(c, 1, ModelHost.Indices, 4);
            return 0;
        }
        var pos = (Vector3*)t->MeshResize(c, 1, ModelHost.Positions, 4);
        pos[3] = new Vector3(1f, 1f, 0f);
        var nrm = (Vector3*)t->MeshResize(c, 1, ModelHost.Normals, 4);
        nrm[3] = Vector3.UnitZ;
        var uv = (Vector2*)t->MeshResize(c, 1, ModelHost.Uv0, 4);
        uv[3] = Vector2.One;
        var idx = (uint*)t->MeshResize(c, 1, ModelHost.Indices, 6);
        idx[3] = 1; idx[4] = 3; idx[5] = 2;
        var faces = (FaceDef*)t->MeshResize(c, 1, ModelHost.Faces, 2);
        faces[1] = new FaceDef { V0 = 1, V1 = 3, V2 = 2, Adj0 = -1, Adj1 = -1, Adj2 = -1, PlaneNormal = Vector3.UnitZ };
        ModelHost.Bounds b;
        t->MeshBounds(c, 1, &b);
        b.Radius = 2f;
        t->MeshSetBounds(c, 1, &b);
        return 0;
    }
}
