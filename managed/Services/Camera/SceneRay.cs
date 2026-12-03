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
    /// <summary>The engine's own nudge past a hit before re-casting (UpdateNormalCameraCollision's 0.001).</summary>
    public const float Nudge = 0.001f;

    /// <summary>The ignore list, one slot, allocated once: a <see cref="HitQuery"/> carries it by reference and
    /// a cast runs per creature per frame.</summary>
    private static readonly DbId[] _dbIgnore = new DbId[1];

    public static bool Armed => CX.Alloy.Renderer.On || RustHost.AnimSceneRayArmed();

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

    /// <summary>The world scene being animated/rendered, or zero (no area, or a GUI panel's scene).</summary>
    public static IntPtr WorldScene() => CX.Alloy.Renderer.On ? DbWorldShell() : RustHost.AnimSceneRayWorldScene();

    private static IntPtr DbWorldShell()
    {
        DbId world = DbScene.World();
        return world.IsNull ? IntPtr.Zero : (IntPtr)SceneDb.SceneFacade[world.Index];
    }

    /// <summary>Nearest hit on <paramref name="from"/>-&gt;<paramref name="to"/>, skipping <paramref name="ignore"/>
    /// (the followed gob). <paramref name="gob"/> is the gob hit, zero for a tile part or a static placeable.</summary>
    public static bool Cast(IntPtr scene, Vector3 from, Vector3 to, IntPtr ignore, out Vector3 hit, out IntPtr gob, bool statics = false)
    {
        if (CX.Alloy.Renderer.On) return DbCast(scene, from, to, ignore, out hit, out gob, statics);
        return RustHost.AnimSceneRayCast(scene, from, to, ignore, out hit, out gob, statics);
    }

    /// <inheritdoc cref="Cast(IntPtr, Vector3, Vector3, IntPtr, out Vector3, out IntPtr, bool)"/>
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

    public static bool IsPlaceable(IntPtr gob) => RustHost.AnimSceneRayIsPlaceable(gob);

    public static bool IsTile(IntPtr gob)
    {
        if (gob == IntPtr.Zero) return false;
        if (!CX.Alloy.Renderer.On) return RustHost.AnimSceneRayIsTile(gob);
        DbId id = Facade.ObjectId(gob);
        return !id.IsNull && (SceneDb.ObjFlags[id.Index] & ObjFlag.Tile) != 0;
    }

    public static void Release()
    {
        if (!CX.Alloy.Renderer.On) RustHost.AnimSceneRayRelease();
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
