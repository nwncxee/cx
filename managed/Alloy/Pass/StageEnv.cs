using System.Numerics;

namespace CX.Alloy;

/// <summary>The frame a native stage and its passes see, as one record: the MAIN view's camera and size whichever view
/// a program is drawn into, and whether the stage reading it may trust its history.</summary>
internal readonly struct StageFrame
{
    internal readonly Matrix4x4 InvVp, PrevVp;
    internal readonly Vector3 Eye;
    internal readonly int W, H, Seq;
    /// <summary>Is this frame's history garbage -- images just (re)made, or the first frame after a gap?</summary>
    internal readonly bool Fresh;

    internal StageFrame(Matrix4x4 invVp, Matrix4x4 prevVp, Vector3 eye, int w, int h, int seq, bool fresh)
    {
        InvVp = invVp; PrevVp = prevVp; Eye = eye; W = w; H = h; Seq = seq; Fresh = fresh;
    }
}
