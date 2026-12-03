using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using static CX.Services.Anim.PoseMath;

namespace CX.Services.Anim;

/// <summary>
/// Movement changes blended, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class Transition
{
    private const float BlendTime = 0.3f;

    internal static int Blends
    {
        get => RustHost.AnimTransitionBlends();
        set => RustHost.AnimTransitionSetBlends(value);
    }

    internal static bool Movement(int anim) => RustHost.AnimTransitionMovement(anim);

    internal static bool Begin(ref PoseService.Slot s, int anim, bool tracked, float dt)
    {
        int played = Diagonal.Played(anim, s.Swapped);
        bool change = played != s.LastAnim && PoseService.IsLocomotion(played) && PoseService.IsLocomotion(s.LastAnim);
        s.LastAnim = played;
        if (!AnimKnobs.Blend.V || !tracked) return s.Blending = false;
        if (change)
        {
            s.Blending = true;
            s.BlendT = 0f;
            RustHost.AnimTransitionAddBlend();
            s.Src = s.Out;
            s.SrcSpin = s.Spin;
        }
        if (s.Blending && (s.BlendT += dt) >= BlendTime) s.Blending = false;
        return s.Blending;
    }

    internal static void Pose(ref PoseService.Slot s, in PoseService.Bones b, bool blending, bool tracked, float dt)
    {
        RustHost.AnimTransitionStepParams(s.BlendT, dt, out float w, out float decay);
        for (int i = 0; i < PoseService.Bones.Count; i++)
        {
            IntPtr p = b[i];
            bool same = tracked && p != IntPtr.Zero && s.OutParts[i] == (long)p;
            s.OutParts[i] = (long)p;
            if (p == IntPtr.Zero) continue;
            Quaternion e = Local(p);
            bool write;
            Quaternion q;
            fixed (Quat* srcPtr = &s.Src[i], outPtr = &s.Out[i])
            fixed (Vector3* srcSpinPtr = &s.SrcSpin[i], spinPtr = &s.Spin[i])
            {
                write = RustHost.AnimTransitionStepBone(
                    blending, same, dt, w, decay, e, (float*)srcPtr, srcSpinPtr, (float*)outPtr, spinPtr, out q);
            }
            if (write) SetLocal(p, q);
        }
    }

    internal static bool SelfCheck()
    {
        bool en0 = AnimKnobs.Enabled.V;
        var bk = AnimKnobs.G.Get("blend") as Knob<bool>;
        bool bv0 = bk?.V ?? false;
        AnimKnobs.Enabled.V = true;
        if (bk != null) bk.V = true;
        try
        {
            const int Walk = 2, WalkBack = 3;
            float dt = 1f / 60f, spin = 4f;
            int bytes = EngineLayout.PartRot + 16;
            byte* part = stackalloc byte[bytes];
            for (int i = 0; i < bytes; i++) part[i] = 0;
            IntPtr p = (IntPtr)part;
            PoseService.Bones b = default;
            b.RThigh = p;
            PoseService.Slot s = default;
            s.LastAnim = Walk;

            float a = 0f;
            for (int i = 0; i < 5; i++)
            {
                a += spin * dt;
                SetLocal(p, Quaternion.CreateFromAxisAngle(Vector3.UnitX, a));
                Pose(ref s, in b, Begin(ref s, Walk, tracked: true, dt), tracked: true, dt);
            }
            float swung = a;

            float prev = 0f, maxStep = 0f, gap = 0f;
            bool first = true, carried = false, blended = false;
            for (int i = 0; i < 40; i++)
            {
                a -= spin * dt;
                SetLocal(p, Quaternion.CreateFromAxisAngle(Vector3.UnitX, a));
                bool blending = Begin(ref s, WalkBack, tracked: true, dt);
                Pose(ref s, in b, blending, tracked: true, dt);
                Quaternion q = Local(p);
                float angle = 2f * MathF.Atan2(q.X, q.W);
                if (first) { carried = angle > swung; first = false; }
                else maxStep = MathF.Max(maxStep, MathF.Abs(angle - prev));
                prev = angle;
                if (blending) { blended = true; gap = MathF.Abs(angle - a); }
            }
            bool landed = blended && gap < 0.05f;
            s.LastAnim = Walk;
            bool stop = Begin(ref s, 0, tracked: true, dt), start = Begin(ref s, Walk, tracked: true, dt);
            return bk != null && carried && maxStep <= 2f * spin * dt && landed && !stop && !start
                   && Movement(2) && Movement(3) && Movement(0) && !Movement(0x2f);
        }
        finally
        {
            AnimKnobs.Enabled.V = en0;
            if (bk != null) bk.V = bv0;
        }
    }
}
