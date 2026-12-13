using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Physics;

/// <summary>What one frame of <see cref="DanglyJoints.Step"/> is driven by: the part's world transform, the
/// air (mean wind and point-source push, m/s; the air clock; how much gust and turbulence to apply), the frame
/// time, the knobs, already read, the static faces a Swing part keeps clear of, and who wears it.</summary>
public readonly struct DanglyInputs
{
    public readonly Matrix4x4 PartWorld;
    public readonly Vector3 Mean, Point;
    public readonly float Time, Field, Dt, WindGain, Tilt, Cage;
    public readonly DanglyColliders? Walls;
    /// <summary>A creature wears the part: a turning rig on it still swings, but no further than the cage allows.</summary>
    public readonly bool Worn;
    /// <summary>The capsules a worn strand keeps out of, or null for none.</summary>
    public readonly DanglyBody? Body;
    /// <summary>How freely a worn strand swings: its spring is <c>StrandSpring / Strand</c>; 0 cages it like
    /// clothing.</summary>
    public readonly float Strand;

    public DanglyInputs(Matrix4x4 partWorld, Vector3 mean, Vector3 point, float time, float field, float dt,
                        float windGain, float tilt, float cage, DanglyColliders? walls = null, bool worn = false,
                        DanglyBody? body = null, float strand = 1f)
    {
        PartWorld = partWorld; Mean = mean; Point = point; Time = time; Field = field; Dt = dt;
        WindGain = windGain; Tilt = tilt; Cage = cage; Walls = walls; Worn = worn; Body = body; Strand = strand;
    }
}

/// <summary>One part's joint state: world positions and velocities of every joint, the node-space positions
/// its bones were last published at, and the previous pose the teleport test reads.</summary>
public sealed class DanglyJointsState
{
    public readonly Vector3[] X, V, Published, Target;
    /// <summary>The largest node-space joint move the last publishing <see cref="DanglyJoints.Step"/> carried,
    /// in node units like the stock solve's vertex move; infinite on a seed or a teleport.</summary>
    public float Moved;
    public Vector3 PrevPos;
    public Quaternion PrevRot;
    public Matrix4x4 PrevWorld, InvWorld, WorldRot, WorldRotT;
    public bool Seeded, HasWorld;
    /// <summary>The uniform scale the previous pose carried.</summary>
    public float PrevScale = 1f;

    public DanglyJointsState(int joints)
    {
        X = new Vector3[joints]; V = new Vector3[joints]; Published = new Vector3[joints]; Target = new Vector3[joints];
    }
}

/// <summary>The joint solver Sway, Jiggle and Swing share (docs/spec/dangly-motions.md, section 5), backed by
/// <c>cx_core::alloy_sims_core::dangly_joints_step</c>.</summary>
public static class DanglyJoints
{
    /// <summary>The longest substep the integrator takes.</summary>
    internal const float SubDt = 1f / 120f;

    /// <summary>Advance <paramref name="s"/> by one frame and write <see cref="DanglyRig.BoneCount"/> node-space
    /// bone matrices into <paramref name="bones"/>. False when the part is settled and nothing changed, so the
    /// caller publishes nothing.</summary>
    public static bool Step(DanglyRig rig, DanglyJointsState s, in DanglyInputs inp, Span<Matrix4x4> bones)
    {
        var p = new RustP17DanglyStepParams
        {
            PartWorld = inp.PartWorld,
            Mean = inp.Mean,
            Point = inp.Point,
            Time = inp.Time,
            Field = inp.Field,
            Dt = inp.Dt,
            WindGain = inp.WindGain,
            Tilt = inp.Tilt,
            Cage = inp.Cage,
            StrandKnob = inp.Strand,
            Omega = rig.Omega,
            Zeta = rig.Zeta,
            AirGain = rig.Air,
            Cone = rig.Cone,
            RestDown = rig.RestDown,
            Hang = rig.Hang,
            ClassId = (byte)rig.Class,
            Shear = rig.Shear ? (byte)1 : (byte)0,
            RigStrand = rig.Strand ? (byte)1 : (byte)0,
            Worn = inp.Worn ? (byte)1 : (byte)0,
            Columns = rig.Columns > 0 ? (uint)rig.Columns : 0u,
            Segments = rig.Segments > 0 ? (uint)rig.Segments : 0u,
        };
        var hdr = new RustP17DanglyStateHeader
        {
            Moved = s.Moved,
            PrevScale = s.PrevScale,
            PrevPos = s.PrevPos,
            PrevRot = s.PrevRot,
            PrevWorld = s.PrevWorld,
            InvWorld = s.InvWorld,
            WorldRot = s.WorldRot,
            WorldRotT = s.WorldRotT,
            Seeded = s.Seeded ? (byte)1 : (byte)0,
            HasWorld = s.HasWorld ? (byte)1 : (byte)0,
        };
        DanglyColliders? walls = inp.Walls;
        DanglyBody? body = inp.Body;
        bool published = RustHost.P17AsDanglyJointsStep(
            in p,
            rig.JointRest, rig.JointParent, rig.JointCap,
            rig.DragDiag, rig.DragOff, rig.BoneJoint,
            ref hdr, s.X, s.V, s.Published, s.Target,
            walls != null ? walls.Plane : ReadOnlySpan<Vector4>.Empty,
            walls != null ? walls.Edge0 : ReadOnlySpan<Vector4>.Empty,
            walls != null ? walls.Edge1 : ReadOnlySpan<Vector4>.Empty,
            walls != null ? walls.Edge2 : ReadOnlySpan<Vector4>.Empty,
            walls != null ? walls.Faces : 0,
            walls != null ? walls.First : ReadOnlySpan<int>.Empty,
            walls != null ? walls.Count : ReadOnlySpan<int>.Empty,
            walls != null ? walls.PairFace : ReadOnlySpan<int>.Empty,
            walls != null ? walls.PairClear : ReadOnlySpan<float>.Empty,
            walls != null ? walls.Pairs : 0,
            body != null ? body.A : ReadOnlySpan<Vector3>.Empty,
            body != null ? body.B : ReadOnlySpan<Vector3>.Empty,
            body != null ? body.R : ReadOnlySpan<float>.Empty,
            body != null ? body.Count : 0,
            bones);
        s.Moved = hdr.Moved;
        s.PrevScale = hdr.PrevScale;
        s.PrevPos = hdr.PrevPos;
        s.PrevRot = hdr.PrevRot;
        s.PrevWorld = hdr.PrevWorld;
        s.InvWorld = hdr.InvWorld;
        s.WorldRot = hdr.WorldRot;
        s.WorldRotT = hdr.WorldRotT;
        s.Seeded = hdr.Seeded != 0;
        s.HasWorld = hdr.HasWorld != 0;
        return published;
    }
}
