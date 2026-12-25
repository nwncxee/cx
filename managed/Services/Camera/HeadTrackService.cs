using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Services.Camera;

/// <summary>Action-camera head tracking thin wrapper backed by <c>cx_host::services::head_track</c>.</summary>
public sealed unsafe class HeadTrackService : IExtenderService
{
    private const int LookAtSlot = 74;
    private const string FallbackHead = "head_g";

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

    internal static nuint CopyBoneName(byte[] src, byte* outBone, nuint cap)
    {
        if (outBone == null || cap == 0) return 0;
        int len = 0;
        while (len < src.Length && src[len] != 0) len++;
        int max = (ulong)cap > 256 ? 255 : (int)(uint)cap - 1;
        int n = Math.Min(len, max);
        for (int i = 0; i < n; i++) outBone[i] = src[i];
        outBone[n] = 0;
        return (nuint)n;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint OnRigLookup(nint creature, nint gob, byte* outBone, nuint cap, byte* outAlloyHandled)
    {
        _ = gob;
        if (outAlloyHandled != null) *outAlloyHandled = 0;
        if (outBone == null || cap == 0) return 0;
        var head = RigMap.Head(RigMap.Appearance(creature));
        return CopyBoneName(head.Name, outBone, cap);
    }

    internal static bool MeasureDb(DbId id, byte* bone, nuint boneLen, float arcH, float arcV, float blend, float reach, out float wantYaw, out float wantPitch)
    {
        wantYaw = 0f;
        wantPitch = 0f;
        int max = bone != null ? (boneLen > 256 ? 256 : (int)boneLen) : 0;
        int len = 0;
        while (len < max && bone![len] != 0) len++;
        if (len > 0) DbAnim.BeginLookAt(id, id, bone, len, bone, len, arcH, arcV, blend, reach);
        else DbAnim.BeginLookAt(id, id, FallbackHead, FallbackHead, arcH, arcV, blend, reach);
        CameraService.Rendered(out _, out float camYaw, out float camPitch, out _);
        Vector3 dir = -CameraService.Forward(CameraService.Pose(camYaw, camPitch));
        return DbAnim.LookAtMeasure(id, dir, out wantYaw, out wantPitch);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnDbMeasure(nint gob, byte* bone, nuint boneLen, float arcH, float arcV, float blend, float reach, float* wantYawOut, float* wantPitchOut)
    {
        DbId id = Facade.Object(gob, LookAtSlot);
        if (id.Value == 0 || wantYawOut == null || wantPitchOut == null) return 0;
        if (!MeasureDb(id, bone, boneLen, arcH, arcV, blend, reach, out float want, out float pitch)) return 0;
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
        static bool BytesEq(byte* p, ReadOnlySpan<byte> expected)
        {
            for (int i = 0; i < expected.Length; i++)
                if (p[i] != expected[i]) return false;
            return true;
        }
        check.Expect(Near(RustHost.HeadTrackYawOf(Quaternion.Identity), 0f), "facing +Y is yaw 0");
        check.Expect(Near(RustHost.HeadTrackYawOf(RustHost.HeadTrackRotationArc(Vector3.UnitY, Vector3.UnitX)), -90f), "an aim due east is yaw -90");
        check.Expect(Near(RustHost.HeadTrackYawOf(RustHost.HeadTrackRotationArc(Vector3.UnitY, -Vector3.UnitX)), 90f), "an aim due west is yaw +90");
        check.Expect(Near(RustHost.HeadTrackYawOf(CameraService.Pose(35f, 0f)), 35f), "the written pose reads back as its own yaw");
        check.Expect(Near(RustHost.HeadTrackYAxis(Quaternion.Identity).Y, 1f) && Near(RustHost.HeadTrackYAxis(CameraService.Pose(0f, 30f)).Z, 0.5f),
          "+Y is the unpitched forward, and a written pitch is the elevation the aim was measured as");

        byte* buf = stackalloc byte[64];
        byte[] stockHead = RigMap.Head(-1).Name;
        nuint n = CopyBoneName(stockHead, buf, 64);
        check.Expect(n == 6 && BytesEq(buf, "head_g"u8) && buf[6] == 0,
            "CopyBoneName strips trailing NUL from RigMap.Head and keeps NUL termination");
        nuint trunc = CopyBoneName(stockHead, buf, 4);
        check.Expect(trunc == 3 && BytesEq(buf, "hea"u8) && buf[3] == 0,
            "CopyBoneName truncates safely to cap - 1 with trailing NUL");
        nuint empty = CopyBoneName(Array.Empty<byte>(), buf, 64);
        check.Expect(empty == 0 && buf[0] == 0, "CopyBoneName handles empty byte source");

        var model = new ModelDef { Name = "cx_selfcheck_headtrack", AnimScale = 1f };
        model.Nodes =
        [
            new NodeDef { Name = "root", Index = 0, Parent = -1, Children = [1], Kind = NodeKind.Dummy },
            new NodeDef { Name = "neck_g", Index = 1, Parent = 0, Children = [2], Kind = NodeKind.Dummy, Position = new Vector3(0f, 0f, 1f) },
            new NodeDef { Name = "head_g", Index = 2, Parent = 1, Children = Array.Empty<int>(), Kind = NodeKind.Dummy, Position = new Vector3(0f, 0f, 0.5f) },
        ];
        for (int i = 0; i < model.Nodes.Length; i++) model.NodeByName[model.Nodes[i].Name] = i;

        DbId scene = SceneDb.Scenes.Alloc();
        DbId obj = SceneDb.Objects.Alloc();
        int first = -1;
        bool hasParts = false;
        try
        {
            int o = obj.Index;
            SceneDb.ObjModel[o] = model;
            SceneDb.ObjScene[o] = scene;
            SceneDb.ObjPos[o] = Vector3.Zero;
            SceneDb.ObjRot[o] = Quaternion.Identity;
            SceneDb.ObjScale[o] = 1f;
            SceneDb.ObjVisible[o] = true;
            SceneDb.ObjAttachTo[o] = default;
            SceneDb.ObjAttachPart[o] = -1;
            SceneDb.ObjAttachMode[o] = 0;
            SceneDb.TextPosOffset[o] = default;
            SceneDb.ObjWorld[o] = Matrix4x4.Identity;
            DbAnim.ObjectCreated(obj);
            hasParts = SceneDb.Parts.AllocRange(3, out first);
            check.Expect(hasParts, "HeadTrack fixture allocated part range");
            if (hasParts)
            {
                for (int k = 0; k < 3; k++)
                {
                    int q = first + k;
                    SceneDb.PartObj[q] = obj;
                    SceneDb.PartModel[q] = model;
                    SceneDb.PartNode[q] = k;
                    SceneDb.PartParent[q] = k == 0 ? -1 : first + k - 1;
                    SceneDb.PartPos[q] = model.Nodes[k].Position;
                    SceneDb.PartRot[q] = Quaternion.Identity;
                    SceneDb.PartScale[q] = 1f;
                    SceneDb.PartEnabled[q] = true;
                    SceneDb.PartMerged[q] = false;
                    SceneDb.PartAlpha[q] = 1f;
                    SceneDb.PartBoneBase[q] = -1;
                    SceneDb.PartKindOf[q] = PartTree.Kind(model.Nodes[k].Kind);
                    SceneDb.PartWorld[q] = Matrix4x4.Identity;
                }
                SceneDb.ObjPartFirst[o] = first;
                SceneDb.ObjPartCount[o] = 3;

                n = CopyBoneName(stockHead, buf, 64);
                int nBytes = (int)n;
                bool okExact = MeasureDb(obj, buf, n, 70f, 30f, 0.25f, 1e9f, out _, out _);
                check.Expect(okExact && DbAnim.LookingAt(obj),
                    "MeasureDb begins and measures look-at from CopyBoneName output");
                bool okWithNul = MeasureDb(obj, buf, (uint)(nBytes + 1), 70f, 30f, 0.25f, 1e9f, out _, out _);
                check.Expect(okWithNul, "MeasureDb handles boneLen including trailing NUL");
                bool okFallback = MeasureDb(obj, null, 0, 70f, 30f, 0.25f, 1e9f, out _, out _);
                check.Expect(okFallback, "MeasureDb falls back to stock head_g when bone is null");
                // the rest pose stands the head at 1.5; the standing animation drops the neck to 0.8
                check.Expect(Near(StandingHead.Measure(obj, model, "head_g"u8), 1.5f), "a body with no standing animation is measured at rest");
                model.Anims =
                [
                    new AnimDef
                    {
                        Name = "PAUSE1",
                        Length = 1f,
                        Nodes =
                        [
                            new AnimNode { Name = "root" },
                            new AnimNode { Name = "neck_g", Parent = 0, Controllers = [new ControllerTrack { Type = Ctl.Position, Columns = 3, Times = [0f, 1f], Values = [0f, 0f, 0.8f, 0f, 0f, 0f] }] },
                        ],
                    },
                ];
                ModelCache.ForgetResolution(model);
                check.Expect(Near(StandingHead.Measure(obj, model, "head_g"u8), 1.3f), "a body is measured on the first frame of its standing animation");
                check.Expect(Near(StandingHead.Measure(obj, model, "wolf_head"u8), 1.3f), "a body without the bone its row names is measured all the same");
                bool okEast = DbAnim.LookAtMeasure(obj, Vector3.UnitX, out float eastYaw, out float eastPitch);
                check.Expect(okEast && Near(eastYaw, -90f) && Near(eastPitch, 0f),
                    "DbAnim.LookAtMeasure reports -90 yaw and 0 pitch for due east");
            }
        }
        finally
        {
            DbAnim.ObjectRetired(obj);
            if (hasParts) SceneDb.Parts.FreeRange(first);
            SceneDb.Objects.Free(obj);
            SceneDb.Scenes.Free(scene);
        }

        log.Info(check.Ok ? "HeadTrack.SelfCheck: passed" : "HeadTrack.SelfCheck: FAILED");
    }
}
