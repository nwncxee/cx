using System;
using System.Collections.Generic;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class MeshArena
{
    /// <summary>When an area's edge waits for the device, and what it leaves behind. Oracle: a device that keeps a list of
    /// what it was asked, and counts by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void EdgeSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "MeshArena.EdgeSelfCheck");
        if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero)
        { check.Skip("in a session: the arena holds the world's meshes and no check may reset it"); return; }
        if (!ResetForCheck()) { check.Skip("the arena holds live meshes"); return; }
        var said = new List<string>();
        using (var host = new OracleHost(said.Add, null, null, null))
        {
            float[] v = Verts(10);
            int a = Mesh(0xC378_0001, 10, v), b = Mesh(0xC378_0002, 10, v), c = Mesh(0xC378_0003, 10, v);
            Pump();
            host.Gpu.Submit(a, b, c);
            int Waits() => said.FindAll(s => s == "waits for all").Count;

            // Given three meshes that stay, and a submit on its way
            // When the area changes, then the device is not waited for: no place waits for it
            ReclaimAtEdge();
            check.Expect(Waits() == 0, $"an edge with nothing let go waited for the device {Waits()} time(s)");

            // Given one is let go, and the wait for the device lets go of another
            // When the area changes, then one wait brings the places of both back
            Release(a);
            host.Gpu.InWait = () => Release(b);
            ReclaimAtEdge();
            check.Expect(Waits() == 1, $"an edge with a place on its way waited {Waits()} times, not once");
            check.Expect(MeshCount == 1 && ParkedForCheck == 0, $"after the edge {MeshCount} meshes are held and {ParkedForCheck} places wait, not 1 and 0");
            host.Gpu.InWait = null;
            Release(c);
        }
        log.Info(check.Ok ? "MeshArena.EdgeSelfCheck: passed" : "MeshArena.EdgeSelfCheck: FAILED");
    }
}
