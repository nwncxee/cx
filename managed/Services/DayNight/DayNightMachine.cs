using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Services.DayNight;

/// <summary>The engine terms one frame of the machine reads, as values: no engine memory past this point.</summary>
internal struct DayNightReading
{
    public IntPtr Area;
    public bool Edge;
    public LightSet Night, Day;
    public Vector3 MoonDir, SunDir;
    public DayNightPhase Running;
    public bool IsNight;
    public float T;
    public byte Opacity;
}

/// <summary>What the machine carries between frames: one owner, replaced rather than patched.</summary>
internal struct DayNightMemory
{
    public IntPtr Area;
    public DayNightPhase Running;
    public bool IsNight, Have, Done;
    public float TSeen, T0, CutLeft;
    public LightFrame From;
    public Vector3 FromDir;
    public LightFrame Applied;
    public Vector3 Direction;
}

/// <summary>What the machine asks of this frame, and what it diagnosed about the engine's own move.</summary>
internal struct DayNightStep
{
    public LightFrame Frame;
    public Vector3 Direction;
    public bool Push, Aim, Shade, Cut, Restart, Flip;
    public float HoldT;
}

/// <summary>
/// Owned day/night state machine delegating transition classification and light math to Rust <c>cx_core::day_night</c>.
/// </summary>
internal static unsafe class DayNightMachine
{
    /// <summary>One frame. <paramref name="dt"/> is the area update's own delta in seconds.</summary>
    internal static DayNightStep Advance(in DayNightReading r, ref DayNightMemory m, float dt)
    {
        var rr = new RustHost.RustDayNightReading
        {
            Area = r.Area,
            Night = DayNightBlend.ToRust(in r.Night),
            Day = DayNightBlend.ToRust(in r.Day),
            MoonDir = DayNightBlend.ToRust(r.MoonDir),
            SunDir = DayNightBlend.ToRust(r.SunDir),
            T = r.T,
            Running = (byte)r.Running,
            Edge = r.Edge ? (byte)1 : (byte)0,
            IsNight = r.IsNight ? (byte)1 : (byte)0,
            Opacity = r.Opacity,
        };
        var rm = new RustHost.RustDayNightMemory
        {
            Area = m.Area,
            TSeen = m.TSeen,
            T0 = m.T0,
            CutLeft = m.CutLeft,
            From = DayNightBlend.ToRust(in m.From),
            FromDir = DayNightBlend.ToRust(m.FromDir),
            Applied = DayNightBlend.ToRust(in m.Applied),
            Direction = DayNightBlend.ToRust(m.Direction),
            Running = (byte)m.Running,
            IsNight = m.IsNight ? (byte)1 : (byte)0,
            Have = m.Have ? (byte)1 : (byte)0,
            Done = m.Done ? (byte)1 : (byte)0,
        };
        RustHost.RustDayNightStep rs = default;
        RustHost.DayNightAdvance(&rr, &rm, dt, &rs);

        m.Area = rm.Area;
        m.TSeen = rm.TSeen;
        m.T0 = rm.T0;
        m.CutLeft = rm.CutLeft;
        m.From = DayNightBlend.FromRust(in rm.From);
        m.FromDir = DayNightBlend.FromRust(rm.FromDir);
        m.Applied = DayNightBlend.FromRust(in rm.Applied);
        m.Direction = DayNightBlend.FromRust(rm.Direction);
        m.Running = (DayNightPhase)rm.Running;
        m.IsNight = rm.IsNight != 0;
        m.Have = rm.Have != 0;
        m.Done = rm.Done != 0;

        return new DayNightStep
        {
            Frame = DayNightBlend.FromRust(in rs.Frame),
            Direction = DayNightBlend.FromRust(rs.Direction),
            Push = rs.Push != 0,
            Aim = rs.Aim != 0,
            Shade = rs.Shade != 0,
            Cut = rs.Cut != 0,
            Restart = rs.Restart != 0,
            Flip = rs.Flip != 0,
            HoldT = rs.HoldT,
        };
    }

    /// <summary>How far a transition has come since the machine picked up its starting frame.</summary>
    internal static float Progress(float t, float t0) => RustHost.DayNightProgress(t, t0);
}
