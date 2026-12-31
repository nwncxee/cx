using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The look-at run: <c>Gob::BeginLookAtAnimate</c> @0x49d5b0 / <c>EndLookAtAnimate</c> @0x4979e0, so
/// a creature's head follows what it talks to or fights. Angle limits are DEGREES, absolute and clamped to 89;
/// the fourth float is the deactivation distance. Each step clamps yaw/pitch to the target and resets the run
/// time, so the head eases dt/0.25 of the way, measured in the head part's PARENT frame.</summary>
public static unsafe partial class DbAnim
{
    private static void LookAtClear(int i)
    {
        cxrs_steps_look_clear(_stepper, i);
        _lookedAt.Remove(i);
    }

    /// <summary>What the part that somebody looks at is called, by who looks, so that it is found again when whom it belongs to has other clothes on.</summary>
    private static readonly System.Collections.Generic.Dictionary<int, string> _lookedAt = [];

    private static void LookAtBegin(DbId obj, DbId target, string? ownPart, string? targetPart,
                                   float yawLimitDeg, float pitchLimitDeg, float maxDistance)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        LookAtBeginParts(obj, target, PartByName(obj, ownPart), PartByName(target, targetPart),
                         yawLimitDeg, pitchLimitDeg, maxDistance);
    }

    private static void LookAtBegin(DbId obj, DbId target, byte* ownPart, int ownLen, byte* targetPart, int targetLen,
                                   float yawLimitDeg, float pitchLimitDeg, float maxDistance)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        LookAtBeginParts(obj, target, PartByName(obj, ownPart, ownLen), PartByName(target, targetPart, targetLen),
                         yawLimitDeg, pitchLimitDeg, maxDistance);
    }

    private static void LookAtBeginParts(DbId obj, DbId target, int head, int at,
                                         float yawLimitDeg, float pitchLimitDeg, float maxDistance)
    {
        // The engine returns without building anything when either part is missing, and so does this.
        if (head < 0 || at < 0) { _lookAtNoHead++; return; }
        _lookedAt[obj.Index] = SceneDb.PartModel[at]!.Nodes[SceneDb.PartNode[at]].Name;
        cxrs_steps_look_begin(_stepper, obj.Index, target, SceneDb.Parts.IdAt(head), SceneDb.Parts.IdAt(at), yawLimitDeg, pitchLimitDeg, maxDistance);
    }

    /// <summary>The engine holds the head where it is and fades the run out; the animation's own pose takes it back.</summary>
    private static void LookAtEnd(DbId obj)
    {
        if (SceneDb.Objects.Valid(obj)) cxrs_steps_look_end(_stepper, obj.Index);
    }

    private static int _lookAtNoHead;

    /// <summary>Where the head, part <paramref name="head"/> of object <paramref name="i"/>, is to be turned to so that it looks at part
    /// <paramref name="at"/>, in the frame its local rotation lives in. When that part is gone (-1), for whom it was of is another model now, it is
    /// the one of the same name; nowhere when there is none.</summary>
    private static bool Aims(int i, int head, int at, out float yaw, out float pitch)
    {
        yaw = pitch = 0f;
        if (at < 0)
        {
            at = PartByName(_looks[i].Target, _lookedAt.GetValueOrDefault(i));
            if (at < 0) return false;
            _looks[i].At = SceneDb.Parts.IdAt(at);
        }
        return ParentInv(i, head, out Matrix4x4 upInv)
            && Angles(Vector3.Transform(Translation(SceneDb.PartWorld[at]), upInv) - SceneDb.PartPos[head], out yaw, out pitch);
    }

    /// <summary>The inverse of the frame the head part's local rotation lives in: its parent part's, or the object's.</summary>
    private static bool ParentInv(int obj, int head, out Matrix4x4 inv)
    {
        int parent = SceneDb.PartParent[head];
        return Matrix4x4.Invert(parent >= 0 ? SceneDb.PartWorld[parent] : SceneDb.ObjWorld[obj], out inv);
    }

    /// <summary>Yaw (0 faces +Y, the engine's convention throughout) and pitch (the elevation) of a direction, in degrees.</summary>
    private static bool Angles(Vector3 d, out float yaw, out float pitch)
        => RustHost.P18DbAnimLookAtAngles(d, out yaw, out pitch);

    /// <summary>Head tracking's measure (<c>HeadTrackService</c>, which in DB mode has no
    /// <c>LookAtAnimation::Control</c> to chain): a world direction's yaw and pitch in the frame the step
    /// measures in. False when the object has no live look.</summary>
    public static bool LookAtMeasure(DbId obj, Vector3 worldDir, out float yaw, out float pitch)
    {
        yaw = pitch = 0f;
        if (!SceneDb.Objects.Valid(obj)) return false;
        ref StepLook s = ref _looks[obj.Index];
        if (!LookingAt(obj) || !SceneDb.Parts.Valid(s.Head) || !ParentInv(obj.Index, s.Head.Index, out Matrix4x4 inv)) return false;
        return Angles(Vector3.TransformNormal(worldDir, inv), out yaw, out pitch);
    }

    /// <summary>The next step aims here (degrees) instead of at the target part; the look's limits still clamp.</summary>
    public static void LookAtAim(DbId obj, float yaw, float pitch)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ref StepLook s = ref _looks[obj.Index];
        s.Aimed = 1; s.AimYaw = yaw; s.AimPitch = pitch;
    }

    private static Vector3 Translation(in Matrix4x4 m) => new(m.M41, m.M42, m.M43);
}
