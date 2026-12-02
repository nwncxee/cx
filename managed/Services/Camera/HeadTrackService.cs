using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Services.Camera;

/// <summary>Action-camera head tracking thin wrapper backed by <c>cx_host::services::head_track</c>.</summary>
public sealed unsafe class HeadTrackService : IExtenderService
{
    private const int LookAtSlot = 74;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        CameraKnobs.Declare();
        CameraBridge.Configure();
        SelfCheckGuard.Run("HeadTrack.SelfCheck", log, () => SelfCheck(log));
        RigMap.Init(log);
        nuint rigCb = (nuint)(delegate* unmanaged[Cdecl]<nint, nint, byte*, nuint, byte*, nuint>)&OnRigLookup;
        nuint measCb = (nuint)(delegate* unmanaged[Cdecl]<nint, byte*, nuint, float, float, float, float, float*, float*, byte>)&OnDbMeasure;
        nuint aimCb = (nuint)(delegate* unmanaged[Cdecl]<nint, float, float, void>)&OnDbAim;
        RustHost.HeadTrackInit(hooks, rigCb, measCb, aimCb);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint OnRigLookup(nint creature, nint gob, byte* outBone, nuint cap, byte* outAlloyHandled)
    {
        _ = gob;
        if (outAlloyHandled != null) *outAlloyHandled = 0;
        if (outBone == null || cap == 0) return 0;
        var head = RigMap.Head(RigMap.Appearance(creature));
        byte[] src = head.Name;
        int max = (ulong)cap > 256 ? 255 : (int)(uint)cap - 1;
        int n = Math.Min(src.Length, max);
        for (int i = 0; i < n; i++) outBone[i] = src[i];
        outBone[n] = 0;
        return (nuint)n;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnDbMeasure(nint gob, byte* bone, nuint boneLen, float arcH, float arcV, float blend, float reach, float* wantYawOut, float* wantPitchOut)
    {
        DbId id = Facade.Object(gob, LookAtSlot);
        if (id.Value == 0 || wantYawOut == null || wantPitchOut == null) return 0;
        string head = bone != null && boneLen > 0 ? System.Text.Encoding.UTF8.GetString(bone, (int)boneLen) : "head";
        DbAnim.BeginLookAt(id, id, head, head, arcH, arcV, blend, reach);
        CameraService.Rendered(out _, out float camYaw, out float camPitch, out _);
        Vector3 dir = -CameraService.Forward(CameraService.Pose(camYaw, camPitch));
        if (!DbAnim.LookAtMeasure(id, dir, out float want, out float pitch)) return 0;
        *wantYawOut = want;
        *wantPitchOut = pitch;
        return 1;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnDbAim(nint gob, float yaw, float pitch)
    {
        DbId id = Facade.Object(gob, LookAtSlot);
        if (id.Value != 0) DbAnim.LookAtAim(id, yaw, pitch);
    }

    internal static string Fragment
    {
        get
        {
            RustHeadTrackStats s = RustHost.HeadTrackStats();
            return s.Armed == 0 ? "head tracking unhooked"
                : s.Rot != 0 ? "head tracking stood down (layout probe)"
                : FormattableString.Invariant($"head tracking {(s.Enabled != 0 ? "on" : "off")}, {s.Drives} drive(s), {s.Writes} aim write(s)");
        }
    }

    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "HeadTrack.SelfCheck");
        static bool Near(float a, float b) => MathF.Abs(a - b) < 0.01f;
        check.Expect(Near(RustHost.HeadTrackYawOf(Quaternion.Identity), 0f), "facing +Y is yaw 0");
        check.Expect(Near(RustHost.HeadTrackYawOf(RustHost.HeadTrackRotationArc(Vector3.UnitY, Vector3.UnitX)), -90f), "an aim due east is yaw -90");
        check.Expect(Near(RustHost.HeadTrackYawOf(RustHost.HeadTrackRotationArc(Vector3.UnitY, -Vector3.UnitX)), 90f), "an aim due west is yaw +90");
        check.Expect(Near(RustHost.HeadTrackYawOf(CameraService.Pose(35f, 0f)), 35f), "the written pose reads back as its own yaw");
        check.Expect(Near(RustHost.HeadTrackYAxis(Quaternion.Identity).Y, 1f) && Near(RustHost.HeadTrackYAxis(CameraService.Pose(0f, 30f)).Z, 0.5f),
          "+Y is the unpitched forward, and a written pitch is the elevation the aim was measured as");
        log.Info(check.Ok ? "HeadTrack.SelfCheck: passed" : "HeadTrack.SelfCheck: FAILED");
    }
}
