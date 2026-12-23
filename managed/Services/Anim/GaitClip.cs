using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>What an analysed clip is: a walk the stride warp may pace and plant, or why it is not.</summary>
internal enum GaitVerdict : byte { Walk, NoLength, OffTheGround, NotUpright, NoStride, NoStance }

[InlineArray(GaitClip.Samples + 1)]
internal struct GaitSwingBuf
{
    private float _v;
}

[InlineArray(GaitClip.Samples + 1)]
internal struct GaitContactBuf
{
    private byte _b;
}

[InlineArray(GaitClip.Samples + 1)]
internal struct GaitAnkleBuf
{
    private Vector3 _v;
}

/// <summary>C-ABI fixed-layout mirror of `cx_core::gait_clip::GaitClipData`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct GaitClipRaw
{
    public byte Verdict, Cyclic, Authored, _pad0;
    public float Length, Speed;
    public Vector3 Dir;
    public float LegLength, FloorR, FloorL, DutyR, DutyL, DownR, DownL;
    public Vector3 LandR, LandL;
    public float UpR, UpL;
    public GaitSwingBuf SwingR, SwingL;
    public GaitContactBuf ContactR, ContactL;
    public byte _pad1_0, _pad1_1;
    public GaitAnkleBuf AnkleR, AnkleL;
    public float Mid, Reach;
}

/// <summary>
/// One clip's locomotion, analysed in Rust (<c>cx_core::gait_clip</c>): how fast its feet carry the body at rate 1,
/// which way, and per sample whether each foot is on the ground and how far through its swing it is.
/// </summary>
internal sealed unsafe class GaitClip
{
    internal const int Samples = 64;

    internal GaitClipRaw _raw;
    internal nuint AnimId;

    public GaitVerdict Verdict => (GaitVerdict)_raw.Verdict;
    public bool Walk => Verdict == GaitVerdict.Walk;
    public float Length => _raw.Length;
    public bool Cyclic => _raw.Cyclic != 0;
    public float Speed => _raw.Speed;
    public Vector3 Dir => _raw.Dir;
    public float LegLength => _raw.LegLength;
    public float FloorR => _raw.FloorR;
    public float FloorL => _raw.FloorL;
    public float DutyR => _raw.DutyR;
    public float DutyL => _raw.DutyL;
    public float DownR => _raw.DownR;
    public float DownL => _raw.DownL;
    public Vector3 LandR => _raw.LandR;
    public Vector3 LandL => _raw.LandL;
    public float UpR => _raw.UpR;
    public float UpL => _raw.UpL;
    public bool Authored
    {
        get => _raw.Authored != 0;
        set => _raw.Authored = value ? (byte)1 : (byte)0;
    }

    internal bool Contact(bool right, float phase)
    {
        fixed (GaitClipRaw* p = &_raw) return RustHost.AnimGaitClipContact(p, right, phase);
    }

    internal float Swing(bool right, float phase)
    {
        fixed (GaitClipRaw* p = &_raw) return RustHost.AnimGaitClipSwing(p, right, phase);
    }

    /// <summary>The phase a run of this clip that has just begun is taken up at, -1 to leave it: where the ankles
    /// <paramref name="r"/> and <paramref name="l"/> are for a body already <paramref name="walking"/>, else a first step.
    /// <paramref name="planted"/>: bit 0 the right foot, bit 1 the left.</summary>
    internal float Seed(bool walking, float rate, Vector3 r, Vector3 l, byte planted)
    {
        fixed (GaitClipRaw* p = &_raw) return RustHost.AnimStrideWarpSeed(p, walking, rate, r, l, planted);
    }

    /// <summary>Fills in <paramref name="walk"/> what is this clip's own at <paramref name="phase"/>, played at
    /// <paramref name="rate"/>.</summary>
    internal void Lead(ref LegWalk walk, float phase, float rate)
    {
        fixed (LegWalk* w = &walk)
        fixed (GaitClipRaw* p = &_raw) RustHost.AnimLegWalkLead(w, p, phase, rate);
    }

    internal static GaitClip Analyse(ReadOnlySpan<Vector3> r, ReadOnlySpan<Vector3> l, ReadOnlySpan<Vector3> hip,
                                     float legLength, float length)
    {
        var c = new GaitClip();
        fixed (GaitClipRaw* p = &c._raw) RustHost.AnimGaitClipAnalyse(r, l, hip, legLength, length, p);
        return c;
    }

    internal const string FootstepEvent = "snd_Footstep";

    internal static bool HasFootsteps(ReadOnlySpan<AnimEvent> events)
    {
        if (events.Length == 0) return false;
        int cap = 0;
        foreach (AnimEvent e in events) cap += (e.Name?.Length ?? 0) * 3 + 1;
        Span<byte> buf = cap <= 2048 ? stackalloc byte[2048] : new byte[cap];
        int pos = 0;
        foreach (AnimEvent e in events)
        {
            if (!string.IsNullOrEmpty(e.Name))
                pos += Encoding.UTF8.GetBytes(e.Name, buf[pos..]);
            buf[pos++] = 0;
        }
        fixed (byte* p = buf) return RustHost.AnimGaitClipHasFootsteps(p, pos, events.Length);
    }

    internal static bool SelfCheck()
    {
        GaitClip walk = Synthetic(0.85f, 0.08f, 1.5f, 0.12f);
        bool walks = walk.Walk && walk.Cyclic && MathF.Abs(walk.Speed - 1.5f) < 0.03f && walk.Dir.Y > 0.999f
                     && MathF.Abs(walk.DutyR - 0.6f) < 0.04f && MathF.Abs(walk.DutyL - 0.6f) < 0.04f
                     && walk.Contact(true, 0.3f) && !walk.Contact(true, 0.8f) && walk.Contact(false, 0.8f) && !walk.Contact(false, 0.3f)
                     && walk.Contact(true, 1.3f) && MathF.Abs(walk.Swing(true, 0.8f) - 0.5f) < 0.03f
                     && MathF.Abs(walk.FloorR - 0.08f) < 1e-4f;
        const float Edge = 3f / Samples;
        bool lands = walk.DownR >= 0f && MathF.Min(walk.DownR, 1f - walk.DownR) < Edge && MathF.Abs(walk.DownL - 0.5f) < Edge
                     && MathF.Abs(walk.LandR.Y - 0.45f) < 0.06f && MathF.Abs(walk.LandL.Y - 0.45f) < 0.06f
                     && MathF.Abs(walk.LandR.Z - 0.08f) < 1e-3f && MathF.Abs(walk.LandL.X + 0.1f) < 1e-4f;
        bool authored = HasFootsteps([new AnimEvent { Time = 0.2f, Name = "SND_FOOTSTEP" }])
                        && !HasFootsteps([new AnimEvent { Time = 0.2f, Name = "hit" }]) && !HasFootsteps([]);
        bool crawl = Synthetic(0.4f, 0.08f, 1.5f, 0.12f).Verdict == GaitVerdict.NotUpright;
        bool floats = Synthetic(2.35f, 1.5f, 1.5f, 0.12f).Verdict == GaitVerdict.OffTheGround;
        bool stands = Synthetic(0.85f, 0.08f, 0f, 0f).Verdict == GaitVerdict.NoStride;

        Span<Vector3> r = stackalloc Vector3[Samples + 1], l = stackalloc Vector3[Samples + 1], h = stackalloc Vector3[Samples + 1];
        for (int i = 0; i <= Samples; i++)
        {
            float a = 2f * MathF.PI * i / Samples;
            h[i] = new Vector3(0f, 0f, 0.3f);
            r[i] = new Vector3(0.1f, -0.5f + 0.05f * MathF.Cos(a), 0.3f + 0.1f * MathF.Sin(a));
            l[i] = new Vector3(-0.1f, -0.5f - 0.05f * MathF.Cos(a), 0.3f - 0.1f * MathF.Sin(a));
        }
        bool swims = Analyse(r, l, h, 0.9f, 1f).Verdict == GaitVerdict.NotUpright;
        return walks && lands && authored && crawl && floats && stands && swims;
    }

    internal static GaitClip Synthetic(float hipZ, float floor, float speed, float lift)
    {
        var c = new GaitClip();
        fixed (GaitClipRaw* p = &c._raw) RustHost.AnimGaitClipSynthetic(hipZ, floor, speed, lift, p);
        return c;
    }

    internal static Vector3 SyntheticFoot(float phase, float x, float floor, float speed, float lift)
        => RustHost.AnimGaitClipSyntheticFoot(phase, x, floor, speed, lift);
}
