using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>One segment test through the engine's own <c>Scene::HitCheck</c> -- tile BSP parts then gobs, nearest
/// hit wins -- backed by Rust (`cx_host::services::scene_ray`). With Alloy on it routes through <see cref="HitTest"/>.</summary>
public static unsafe class SceneRay
{
    /// <summary>The ignore list, one slot, allocated once: a <see cref="HitQuery"/> carries it by reference and
    /// a cast runs per creature per frame.</summary>
    private static readonly DbId[] _dbIgnore = new DbId[1];

    public static void Init()
    {
        bool alloy = CX.Alloy.Renderer.On;
        if (alloy)
        {
            RustHost.AnimSceneRaySetDb(
                true,
                (nuint)(delegate* unmanaged[Cdecl]<nint>)&DbWorldShellCb,
                (nuint)(delegate* unmanaged[Cdecl]<nint, float*, float*, nint, byte, float*, nint*, byte>)&DbCastCb,
                (nuint)(delegate* unmanaged[Cdecl]<nint, byte>)&DbIsTileCb);
        }
        RustHost.AnimSceneRayInit(alloy);
    }

    private static IntPtr DbWorldShell()
    {
        DbId world = DbScene.World();
        return world.IsNull ? IntPtr.Zero : (IntPtr)SceneDb.SceneFacade[world.Index];
    }

    /// <summary>The segment <paramref name="from"/> to <paramref name="to"/> against <paramref name="scene"/>, past
    /// <paramref name="ignore"/>: the nearest hit and the gob it struck.</summary>
    internal static bool DbCast(IntPtr scene, Vector3 from, Vector3 to, IntPtr ignore,
                               out Vector3 hit, out IntPtr gob, bool statics)
    {
        hit = default;
        gob = IntPtr.Zero;
        DbId s = Facade.SceneId(scene), skip = Facade.ObjectId(ignore);
        if (s.IsNull) return false;
        HitQuery q = HitQuery.Ray(s, from, to, statics);
        q.PassWater = true;
        _dbIgnore[0] = skip;
        if (!skip.IsNull) { q.Ignore = _dbIgnore; q.IgnoreCount = 1; }
        if (!HitTest.Cast(q, out HitResult r)) return false;
        hit = r.Point;
        gob = r.Obj.IsNull ? IntPtr.Zero : (IntPtr)Facade.ObjectShell(r.Obj);
        return true;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvCdecl)])]
    private static nint DbWorldShellCb() => DbWorldShell();

    [UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvCdecl)])]
    private static byte DbCastCb(nint scene, float* from3, float* to3, nint ignore, byte statics, float* outHit3, nint* outGob)
    {
        var from = new Vector3(from3[0], from3[1], from3[2]);
        var to = new Vector3(to3[0], to3[1], to3[2]);
        if (!DbCast(scene, from, to, ignore, out Vector3 hit, out IntPtr gob, statics != 0))
            return 0;
        outHit3[0] = hit.X;
        outHit3[1] = hit.Y;
        outHit3[2] = hit.Z;
        *outGob = gob;
        return 1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(System.Runtime.CompilerServices.CallConvCdecl)])]
    private static byte DbIsTileCb(nint gob)
    {
        if (gob == IntPtr.Zero) return 0;
        DbId id = Facade.ObjectId(gob);
        return !id.IsNull && (SceneDb.ObjFlags[id.Index] & ObjFlag.Tile) != 0 ? (byte)1 : (byte)0;
    }
}
