using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Engine;
using CX.Services.Camera;

namespace CX.Alloy;

/// <summary>Fork-owned: which trigger prisms are area transitions. The engine files every trigger's prism in its
/// highlight bucket, generic ones too, so <c>cx.highlight</c> asks the client's own <c>CNWCTrigger</c> instead: its
/// <c>areaTransition</c> flag (unset on a trap), the flag the interact service reads. A prism is tied to its trigger
/// by payload (the trigger's id or pointer) or, failing that, by the outline's box.</summary>
internal static unsafe partial class TriggerHighlight
{
    /// <summary>One trigger of the current area: its id, object, flag and outline box.</summary>
    private struct AreaTrigger
    {
        public uint Id;
        public nint Ptr;
        public bool Transition;
        public float MinX, MinY, MaxX, MaxY;
    }

    private sealed class TransitionState
    {
        public readonly List<AreaTrigger> Area = new(64);
        public long NextScanMs;
    }
    private static readonly TransitionState _transitions = new();

    /// <summary>How close a prism's box must sit to a trigger's outline box, metres, to be that trigger.</summary>
    private const float BoxMatchM = 0.25f;
    /// <summary>How often prisms still unresolved are asked about again: their trigger may not have arrived yet.</summary>
    private const long RescanMs = 1000;
    private const byte TypeTrigger = 7;  // not-an-offset: TabTargetCore.TypeTrigger, the object type enum

    /// <summary>Is <paramref name="t"/> an area transition (1), another trigger (-1) or not yet known (0)? An unknown
    /// prism is asked about again, at most once a second: its trigger may not have arrived yet.</summary>
    internal static sbyte Transition(Db.DbTriggers.Entry t)
    {
        if (t.Transition == 0) Resolve();
        return t.Transition;
    }

    /// <summary>Resolves every unresolved prism against the current area's triggers, at most once a second.</summary>
    private static void Resolve()
    {
        TransitionState s = _transitions;
        long now = Environment.TickCount64;
        if (now < s.NextScanMs) return;
        s.NextScanMs = now + RescanMs;
        ReadArea(s.Area);
        if (s.Area.Count == 0) return;
        for (int i = 0; i < Db.DbTriggers.Count; i++)
        {
            Db.DbTriggers.Entry e = Db.DbTriggers.At(i);
            if (e.Transition != 0) continue;
            foreach (AreaTrigger a in s.Area)
            {
                bool tied = e.Payload != 0 && (e.Payload == a.Id || e.Payload == a.Ptr)
                            || MathF.Abs(e.Min.X - a.MinX) < BoxMatchM && MathF.Abs(e.Min.Y - a.MinY) < BoxMatchM
                               && MathF.Abs(e.Max.X - a.MaxX) < BoxMatchM && MathF.Abs(e.Max.Y - a.MaxY) < BoxMatchM;
                if (!tied) continue;
                e.Transition = a.Transition ? (sbyte)1 : (sbyte)-1;
                break;
            }
        }
    }

    /// <summary>The current area's triggers, read through the client's own objects.</summary>
    private static void ReadArea(List<AreaTrigger> into)
    {
        into.Clear();
        IntPtr app = CameraService.App(), module = CameraService.Module();
        if (app == IntPtr.Zero || module == IntPtr.Zero) return;
        IntPtr area = new CNWCModule(module).CurrentArea.Ptr;
        if (area == IntPtr.Zero) return;
        var exo = new CClientExoApp(app);
        var view = new CNWCArea(area);
        int n = view.ObjectCount;
        uint* ids = (uint*)view.ObjectIds;
        if (n <= 0 || ids == null) return;
        for (int i = 0; i < n; i++)
        {
            CGameObject go = exo.GetGameObject(ids[i]);
            if (go.IsNull) continue;
            CNWCObject obj = go.AsNWCObject();
            if (obj.IsNull || obj.Type != TypeTrigger) continue;
            IntPtr cast = go.AsNWCTrigger();
            if (cast == IntPtr.Zero) continue;
            var g = new CNWCTrigger(cast);
            int nv = g.VertexCount;
            Vector3* v = (Vector3*)g.Vertices;
            if (v == null || nv < 3) continue;
            var a = new AreaTrigger
            {
                Id = ids[i], Ptr = cast, Transition = g.IsTrap == 0 && g.AreaTransition != 0,
                MinX = float.MaxValue, MinY = float.MaxValue, MaxX = float.MinValue, MaxY = float.MinValue,
            };
            for (int k = 0; k < nv; k++)
            {
                float x = v[k].X, y = v[k].Y;
                a.MinX = MathF.Min(a.MinX, x); a.MinY = MathF.Min(a.MinY, y);
                a.MaxX = MathF.Max(a.MaxX, x); a.MaxY = MathF.Max(a.MaxY, y);
            }
            into.Add(a);
        }
    }
}
