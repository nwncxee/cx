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
    private struct LookAtState
    {
        internal DbId Target;
        internal int Head, TargetPart;
        internal float YawLimit, PitchLimit, MaxDist;
        internal bool Active, Ending;
        /// <summary>Where the eased head is: the generated track's first key, carried between steps.</summary>
        internal Quaternion Rot;
        /// <summary>The look's share over the animation's head pose while it fades out after the end.</summary>
        internal float Weight;
        /// <summary>An aim handed in for the next step (<see cref="LookAtAim"/>), in degrees.</summary>
        internal bool Aimed;
        internal float AimYaw, AimPitch;
    }

    private static readonly LookAtState[] _lookAt = new LookAtState[SceneDb.MaxObjects];

    private static void LookAtClear(int i) => _lookAt[i] = default;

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
        int i = obj.Index;
        // The engine returns without building anything when either part is missing, and so does this.
        if (head < 0 || at < 0) { _lookAtNoHead++; return; }
        ref LookAtState s = ref _lookAt[i];
        s.Target = target;
        s.Head = head;
        s.TargetPart = at;
        RustP18LookAtLimits lim = RustHost.P18DbAnimLookAtLimits(yawLimitDeg, pitchLimitDeg, maxDistance);
        s.YawLimit = lim.YawLimit;
        s.PitchLimit = lim.PitchLimit;
        s.MaxDist = lim.MaxDist;
        // a new look starts from the head as it is now, and a look begun while one is fading picks up there
        if (!s.Active || s.Ending) s.Rot = SceneDb.PartRot[head];
        s.Active = true;
        s.Ending = false;
        s.Weight = 1f;
    }

    private static void LookAtEnd(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ref LookAtState s = ref _lookAt[obj.Index];
        if (!s.Active) return;
        // the engine holds the head where it is and fades the run out; the animation's own pose takes it back
        s.Ending = true;
        Moved(obj.Index);
    }

    private static int _lookAtNoHead;

    /// <summary>One look-at step, after the queue advance so it writes over the animation's head pose, as the
    /// engine's index-0 add-in run does.</summary>
    private static bool LookAtStep(DbId obj, float dt)
    {
        int i = obj.Index;
        ref LookAtState s = ref _lookAt[i];
        if (!s.Active) return true;
        float ease = RustHost.P18DbAnimLookAtEase(dt);
        if (s.Ending)
        {
            RustP18LookAtFadeOut f = RustHost.P18DbAnimLookAtFadeStep(s.Weight, dt);
            s.Weight = f.Weight;
            if (f.Finished != 0 || (uint)s.Head >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(s.Head))
            { s.Active = false; s.Ending = false; Moved(i); return true; }
            SceneDb.PartRot[s.Head] = Slerp(SceneDb.PartRot[s.Head], s.Rot, s.Weight);
            SceneDb.TouchPart(s.Head, Dirty.Anim);
            Moved(i);
            return true;
        }
        if (!SceneDb.Objects.Valid(s.Target)) { s.Ending = true; return true; }

        // Control's first act: the distance between the two OBJECTS, and the run deactivates past the limit.
        if (s.MaxDist > 0f
            && (SceneDb.ObjPos[s.Target.Index] - SceneDb.ObjPos[i]).Length() > s.MaxDist)
        { s.Ending = true; return true; }

        int head = s.Head;
        if ((uint)head >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(head)
            || !SceneDb.Parts.LiveAt(s.TargetPart)) { s.Ending = true; return true; }
        _lookAts++;

        float yaw, pitch;
        if (s.Aimed) { yaw = s.AimYaw; pitch = s.AimPitch; s.Aimed = false; }
        else
        {
            // The aim, in the frame the head part's local rotation lives in.
            if (!ParentInv(i, head, out Matrix4x4 upInv)) return true;
            Vector3 at = Vector3.Transform(Translation(SceneDb.PartWorld[s.TargetPart]), upInv);
            if (!Angles(at - SceneDb.PartPos[head], out yaw, out pitch)) return true;
        }
        s.Rot = RustHost.P18DbAnimLookAtStepRot(s.Rot, yaw, pitch, s.YawLimit, s.PitchLimit, ease);
        SceneDb.PartRot[head] = s.Rot;
        SceneDb.TouchPart(head, Dirty.Anim);
        Moved(i);
        return true;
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
        ref LookAtState s = ref _lookAt[obj.Index];
        if (!s.Active || s.Ending || (uint)s.Head >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(s.Head)
            || !ParentInv(obj.Index, s.Head, out Matrix4x4 inv)) return false;
        return Angles(Vector3.TransformNormal(worldDir, inv), out yaw, out pitch);
    }

    /// <summary>The next step aims here (degrees) instead of at the target part; the look's limits still clamp.</summary>
    public static void LookAtAim(DbId obj, float yaw, float pitch)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ref LookAtState s = ref _lookAt[obj.Index];
        s.Aimed = true; s.AimYaw = yaw; s.AimPitch = pitch;
    }

    private static Vector3 Translation(in Matrix4x4 m) => new(m.M41, m.M42, m.M43);

    /// <summary><c>slerp</c> @0x5b6500, transcribed so the blend is bit-identical: the shortest arc by negating the FIRST argument, the engine's
    /// two exact escapes, and no renormalisation.</summary>
    private static Quaternion Slerp(Quaternion a, Quaternion b, float w)
    {
        CX.Engine.Quat r = AnimKeys.Slerp(
            new CX.Engine.Quat { W = a.W, X = a.X, Y = a.Y, Z = a.Z },
            new CX.Engine.Quat { W = b.W, X = b.X, Y = b.Y, Z = b.Z }, w);
        return new Quaternion(r.X, r.Y, r.Z, r.W);
    }
}
