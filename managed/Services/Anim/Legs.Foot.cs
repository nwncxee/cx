using System.Numerics;

namespace CX.Services.Anim;

/// <summary>One foot of a walking body, as Rust keeps it (<c>cx_core::anim::legs::Footing</c>): planted, in the air or
/// stepping, how far it is off the walk clip's own foot, and where it was drawn.</summary>
internal struct Footing
{
    public const byte Fresh = 0, Swing = 1, Held = 2, Stepping = 3;
    public byte Stage;
    public Vector2 At;
    public float Heading;
    public Vector3 Off, OffV, OffA;
    public float Yaw, YawV, YawA, YawLeft, T, Span, Arc, Glide, Level;
    public Vector3 Pos, Vel;
    public Vector2 Landed;
    public float Aimed;
    public Vector2 Goal;
    public bool WasOn, Met;
    public float Wide, WideV;
    public Vector2 Round;
}
