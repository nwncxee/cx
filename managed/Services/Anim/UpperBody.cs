using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using static CX.Services.Anim.PoseMath;

namespace CX.Services.Anim;

/// <summary>
/// Lean, aim, look-at sharing and hit reactions, backed by Rust (`cx_host::services::anim_bridge` / `cx_core::anim_upper`).
/// </summary>
internal static unsafe class UpperBody
{
    private const float Deg = MathF.PI / 180f;
    private const float LeanTime = 0.2f;
    private const float AimTime = 0.15f, AimFade = 0.2f;
    private const float HitHz = 2.5f, HitZeta = 0.4f;
    private const float Omega = 2f * MathF.PI * HitHz;

    internal static bool Ready => RustHost.AnimUpperReady();

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _ = log;
        RustHost.AnimSetCallbacks(
            0, 0,
            (nuint)(delegate* unmanaged[Cdecl]<nint, float, float, float, void>)&UpperHitKickCb,
            (nuint)(delegate* unmanaged[Cdecl]<nint, nint>)&GobOfCb);
        _ = RustHost.AnimUpperInit(hooks);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void UpperHitKickCb(nint creature, float pushX, float pushY, float mag)
    {
        if (creature != 0)
            CX.Alloy.WorldImpulses.CombatHit(new CNWCObject(creature).Position, new Vector2(pushX, pushY), mag);
        IntPtr gob = PoseService.GobOf(creature);
        if (gob != IntPtr.Zero) PoseService.Kick(gob, new Vector3(pushX, pushY, 0f), mag);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nint GobOfCb(nint creature) => PoseService.GobOf(creature);

    internal static Vector2 Launch(Vector3 push, Vector3 fwd, Vector3 right, float peak)
        => RustHost.AnimUpperLaunch(push, fwd, right, peak);

    internal static readonly Vector2 Ahead = new(1f, 0f);

    internal static Vector2 LeanTarget(float speed, float yawRate, float accel, float slope, bool moving, Vector2 travel)
        => RustHost.AnimUpperLeanTarget(speed, yawRate, accel, slope, moving, travel);

    private static Vector2 TravelDir(in PoseService.Slot s)
    {
        float len = s.Vel.Length();
        if (!(len > PoseService.MinTravel)) return Vector2.Zero;
        return new Vector2(s.Vel.X * s.Fwd.X + s.Vel.Y * s.Fwd.Y, s.Vel.X * s.Right.X + s.Vel.Y * s.Right.Y) / len;
    }

    internal static void Step(ref PoseService.Slot s, IntPtr creature, Vector3 rootW, float hip, float scale,
                              float groundSpeed, bool gated, bool snap, float dt)
    {
        float lean = AnimKnobs.Lean.V / 100f;
        Vector2 leanT = gated || !(lean > 0f) ? Vector2.Zero
            : LeanTarget(groundSpeed, s.PathRate, s.Cue, s.Slope, s.Moving > 0f, TravelDir(s)) * lean;
        float aimT = s.AimPitch, aimW = 0f;
        if (!gated && AnimKnobs.Aim.V && Ready && creature != IntPtr.Zero)
        {
            if (PoseRig.Db)
            {
                int anim = new CNWCObject(creature).Animation;
                if (IsAttack(anim) && DbTarget(creature, hip, out Vector3 at))
                {
                    Vector3 d = at - rootW;
                    float flat = MathF.Sqrt(d.X * d.X + d.Y * d.Y);
                    aimT = Math.Clamp(MathF.Atan2(d.Z, MathF.Max(flat, 0.3f * scale)), -35f * Deg, 35f * Deg) * (anim == AttackRanged ? 1f : 0.5f);
                    aimW = 1f;
                }
            }
            else if (RustHost.AnimUpperAimPitchVanilla(creature, rootW, hip, scale, out float pitch))
            {
                aimT = pitch;
                aimW = 1f;
            }
        }
        if (snap)
        {
            s.Lean = leanT; s.LeanV = Vector2.Zero;
            s.AimPitch = aimT; s.AimW = aimW; s.AimV = s.AimWV = 0f;
            s.Hit = s.HitV = Vector2.Zero;
        }
        else
        {
            if (AnimKnobs.Mass.V) Mass.Chest(ref s.Lean, ref s.LeanV, leanT, dt);
            else Smooth(ref s.Lean, ref s.LeanV, leanT, dt, LeanTime);
            Smooth(ref s.AimPitch, ref s.AimV, aimT, dt, AimTime);
            Smooth(ref s.AimW, ref s.AimWV, aimW, dt, AimFade);
            Wobble(ref s.Hit, ref s.HitV, Omega, HitZeta, dt);
            RustHost.AnimUpperClampHit(ref s.Hit);
        }
    }

    internal static Quaternion Turn(Vector3 up, Vector3 side, float yaw, float pitch)
        => RustHost.AnimUpperTurnQuat(up, side, yaw, pitch);

    internal static bool IsAttack(int anim) => RustHost.AnimUpperIsAttack(anim);
    private const int AttackRanged = 0xc8; // not-an-offset: an animation id

    private static bool DbTarget(IntPtr creature, float hip, out Vector3 at)
    {
        at = default;
        uint id = new CNWCCreature(creature).LockTarget;
        if (id == Services.Chat.Core.TypingSignal.ObjectInvalid) return false;
        IntPtr app = Camera.CameraService.App();
        if (app == IntPtr.Zero || EngineFn.GetGameObject == null) return false;
        IntPtr go = EngineFn.GetGameObject(app, id);
        if (go == IntPtr.Zero) return false;
        IntPtr obj = new CGameObject(go).AsNWCObject().Ptr;
        if (obj == IntPtr.Zero || obj == creature) return false;
        if (new CNWCObject(obj).Type == 5)
        {
            IntPtr g = PoseService.GobOf(obj);
            IntPtr root = g == IntPtr.Zero ? IntPtr.Zero : PoseRig.Root(g);
            if (root != IntPtr.Zero) { World(root, out at, out _); return true; }
        }
        Vector3 p = new CNWCObject(obj).Position;
        at = new Vector3(p.X, p.Y, p.Z + hip);
        return true;
    }
}
