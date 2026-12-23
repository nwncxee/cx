using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>One engine <c>windPointSourcesPosition</c> array under scalar block layout: an element costs its own
/// twelve bytes.</summary>
[InlineArray(AlloyRenderer.MaxWindUniforms)]
internal struct WindPosLane
{
    private Vector3 _e;
}

/// <summary>One engine <c>windPointSources*</c> float array under scalar block layout: an element costs its own
/// four bytes.</summary>
[InlineArray(AlloyRenderer.MaxWindUniforms)]
internal struct WindLane
{
    private float _e;
}

/// <summary>Everything the <c>CxEngine</c> block holds past the wind lanes -- the mouse, the noise handle, the module
/// calendar, the frame counter and the weather. Every member is four-byte aligned.</summary>
internal struct EngineTail
{
    public Int2 Mouse;
    public UInt2 Noise;
    public int MouseButtons, WindCount;
    public int Year, Month, Day, Hour, Dawn, Dusk, MinutesPerHour, Frame, WeatherType;
    public float IntoTransition, TransitionTime, WeatherDensity;
}

/// <summary>The <c>CxEngine</c> block (<c>cx_envblk.glsl</c>): the scene terms the engine's own <c>SetUniforms</c> hands
/// every program by NAME and only a content stage reads -- the module calendar, the frame counter, the weather kind, the
/// mouse, the wind's point sources, the engine's projection and the solid-noise handle. Filled as the scalar block layout
/// lays it out, matching <c>cx_alloy::frame::engine::EngineTerms</c> (3848 bytes); Rust makes of it what the device's
/// stages read.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct EngineBlockPacked
{
    public Matrix4x4 Proj, View, ViewInv;
    public WindPosLane Pos;
    public WindLane Radius, Duration, Intensity, Remaining;
    public EngineTail Tail;

    /// <summary>The block's size in std140, which pads every wind lane element out to a whole vec4.</summary>
    internal const int Std140Bytes = 10504;   // not-an-offset: a size

    /// <summary>The GLSL against the struct the frame fills and against what Rust makes of it in std140. A member moved in
    /// any of the three stages every term after it into its neighbour -- a stage would read the calendar out of the
    /// wind.</summary>
    internal static void Pin(Checker check)
    {
        string src = ShaderSource.Get("cx_envblk.glsl");
        var b = default(EngineBlockPacked);
        (string Name, int Offset)[] pins =
        [
            ("uEngProj", Std140.At(ref b, ref b.Proj)),
            ("uEngView", Std140.At(ref b, ref b.View)),
            ("uEngViewInv", Std140.At(ref b, ref b.ViewInv)),
            ("uWindPos", Std140.At(ref b, ref b.Pos)), ("uWindRadius", Std140.At(ref b, ref b.Radius)),
            ("uWindDuration", Std140.At(ref b, ref b.Duration)), ("uWindIntensity", Std140.At(ref b, ref b.Intensity)),
            ("uWindRemain", Std140.At(ref b, ref b.Remaining)),
            .. TailPins(Std140.At(ref b, ref b.Tail), ref b.Tail),
        ];
        Std140.Pin(check, src, "CxEngine", UboSlots.Engine, Unsafe.SizeOf<EngineBlockPacked>(), pins, BlockLayout.Scalar);
        Std140.Pin(check, src, "CxEngine", UboSlots.Engine, Std140Bytes, Array.ConvertAll(pins, p => (p.Name, Widened(p.Offset))));
        check.Expect(Widened(pins[3].Offset + 12) - Widened(pins[3].Offset) == 16 && Widened(pins[7].Offset + 4) - Widened(pins[7].Offset) == 16,
            "a wind lane's elements are a vec4 apart in std140");
    }

    /// <summary>Where Rust puts the four bytes the filled block has at <paramref name="at"/> in std140; -1 for nowhere.</summary>
    private static int Widened(int at)
    {
        var b = default(EngineBlockPacked);
        MemoryMarshal.Write(MemoryMarshal.AsBytes(new Span<EngineBlockPacked>(ref b))[at..], 0x5A5A5A5A);   // not-an-offset: a mark
        return RustHost.EngineBlockBytes(in b, scalar: false).AsSpan().IndexOf((ReadOnlySpan<byte>)[0x5A, 0x5A, 0x5A, 0x5A]);
    }

    /// <summary>The tail's members, each at <paramref name="at"/> plus its own offset inside <paramref name="t"/>.</summary>
    private static (string Name, int Offset)[] TailPins(int at, ref EngineTail t) =>
    [
        ("uMouse", at + Std140.At(ref t, ref t.Mouse)), ("uConNoise", at + Std140.At(ref t, ref t.Noise)),
        ("uMouseBtn", at + Std140.At(ref t, ref t.MouseButtons)), ("uWindCount", at + Std140.At(ref t, ref t.WindCount)),
        ("uModYear", at + Std140.At(ref t, ref t.Year)), ("uModMonth", at + Std140.At(ref t, ref t.Month)),
        ("uModDay", at + Std140.At(ref t, ref t.Day)), ("uModHour", at + Std140.At(ref t, ref t.Hour)),
        ("uModDawn", at + Std140.At(ref t, ref t.Dawn)), ("uModDusk", at + Std140.At(ref t, ref t.Dusk)),
        ("uModMinutes", at + Std140.At(ref t, ref t.MinutesPerHour)), ("uSceneFrame", at + Std140.At(ref t, ref t.Frame)),
        ("uWeatherType", at + Std140.At(ref t, ref t.WeatherType)),
        ("uModTransition", at + Std140.At(ref t, ref t.IntoTransition)),
        ("uModTransTime", at + Std140.At(ref t, ref t.TransitionTime)),
        ("uWeatherDensity", at + Std140.At(ref t, ref t.WeatherDensity)),
    ];
}

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The point sources the engine uploads at most (<c>SetUniforms</c> clamps the list to 0x80).</summary>
    internal const int MaxWindUniforms = 128;

    /// <summary>The block and what it was last filled from: the frame, this pass's projection and the noise
    /// handle, plus the count the gust walk returned. Only the projection moves within a frame -- the engine
    /// refreshes its runtime struct once at the frame's head, in
    /// <c>GLRender::CheckAndUpdateUniformDirtyDataForFrame</c> -- so an unchanged refill is skipped.</summary>
    private sealed class EngineNamedState
    {
        public readonly UniformBlock<EngineBlockPacked> Blk = new();
        public Matrix4x4 Proj, View, CurView;
        public ulong Noise;
        public int Frame = -1, Count;
    }

    private static EngineNamedState _engineU = new();

    /// <summary>Latch the current frame's camera view matrix for <c>CxEngine.uEngView</c>/<c>uEngViewInv</c>.</summary>
    internal static void SetEngineView(in Matrix4x4 view) => _engineU.CurView = view;

    /// <summary>Device loss: the staged block describes a frame that is gone, and so does the stamp saying it
    /// holds that frame's terms. The owner is replaced whole, as every other block's is.</summary>
    internal static void EngineBlockContextLost() => _engineU = new EngineNamedState();

    /// <summary>Off-device: the loss slot leaves a NEW owner with a clear fill stamp. Oracle: the reset's
    /// contract, written out here -- a stamp that still reads "filled this frame" would serve the dead
    /// device's terms to the next one.</summary>
    internal static bool EngineBlockSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        EngineNamedState was = _engineU;
        was.Frame = 0; was.Count = 7;
        EngineBlockContextLost();
        check.Expect(!ReferenceEquals(_engineU, was),
                     "the loss slot kept the CxEngine owner, so the dead device's terms survive the loss");
        check.Expect(!ReferenceEquals(_engineU.Blk, was.Blk), "...or it kept the block object inside it");
        check.Expect(_engineU.Frame == -1 && _engineU.Count == 0,
                     "the replacement owner's fill stamp is not clear, so the first fill after a loss would be skipped");
        Matrix4x4 cam = Matrix4x4.CreateLookAt(new Vector3(3f, -4f, 5f), new Vector3(1f, 2f, 0f), Vector3.UnitZ);
        SetEngineView(in cam);
        ref EngineBlockPacked staged = ref EngineBlockStaged();
        Matrix4x4 prod = staged.View * staged.ViewInv;
        float err = MathF.Abs(prod.M11 - 1f) + MathF.Abs(prod.M22 - 1f) + MathF.Abs(prod.M33 - 1f) + MathF.Abs(prod.M44 - 1f)
                  + MathF.Abs(prod.M12) + MathF.Abs(prod.M13) + MathF.Abs(prod.M14) + MathF.Abs(prod.M21)
                  + MathF.Abs(prod.M23) + MathF.Abs(prod.M24) + MathF.Abs(prod.M31) + MathF.Abs(prod.M32)
                  + MathF.Abs(prod.M34) + MathF.Abs(prod.M41) + MathF.Abs(prod.M42) + MathF.Abs(prod.M43);
        check.Expect(staged.View == cam && err < 1e-4f,
                     $"SetEngineView stages camera view and its inverse into CxEngine (err={err})");
        Matrix4x4 singular = default;
        SetEngineView(in singular);
        ref EngineBlockPacked fallback = ref EngineBlockStaged();
        check.Expect(fallback.View == Matrix4x4.Identity && fallback.ViewInv == Matrix4x4.Identity,
                     "singular camera view falls back to identity for both View and ViewInv");
        EngineBlockContextLost();
        log.Info(check.Ok ? "AlloyRenderer.EngineBlockSelfCheck: passed (the CxEngine owner goes with the context)"
                          : "AlloyRenderer.EngineBlockSelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>Fill the <c>CxEngine</c> block out of the engine's live state, for the frame to stage on
    /// <see cref="UboSlots.Engine"/>. The calendar, weather and mouse come off <see cref="Rt"/>, the frame
    /// counter is the presented frame's, the projection this pass's and the point sources Alloy's own wind's.
    /// Allocates nothing.</summary>
    internal static void BindEngineBlock()
    {
        FillEngineBlock();   // Vulkan takes the staged block (EngineBlockStaged)
    }

    /// <summary>The <c>CxEngine</c> block <see cref="BindEngineBlock"/> fills, as staged.</summary>
    internal static ref EngineBlockPacked EngineBlockStaged()
    {
        FillEngineBlock();
        return ref _engineU.Blk.Stage;
    }

    /// <summary>The block's length in the layout the stages are built with (<see cref="VulkanToolchain.ScalarBlocks"/>).</summary>
    internal static int EngineBytes => VulkanToolchain.ScalarBlocks ? sizeof(EngineBlockPacked) : EngineBlockPacked.Std140Bytes;

    private static bool IsFiniteMatrix(in Matrix4x4 m)
        => float.IsFinite(m.M11) && float.IsFinite(m.M12) && float.IsFinite(m.M13) && float.IsFinite(m.M14)
        && float.IsFinite(m.M21) && float.IsFinite(m.M22) && float.IsFinite(m.M23) && float.IsFinite(m.M24)
        && float.IsFinite(m.M31) && float.IsFinite(m.M32) && float.IsFinite(m.M33) && float.IsFinite(m.M34)
        && float.IsFinite(m.M41) && float.IsFinite(m.M42) && float.IsFinite(m.M43) && float.IsFinite(m.M44);

    /// <summary>Stage the block for this frame and pass; true when nothing changed since the last stage.</summary>
    private static bool FillEngineBlock()
    {
        EngineNamedState e = _engineU;
        ulong h = HandleFor(FrameSnapshot.OwnNoise());
        Matrix4x4 view = e.CurView;
        if (!IsFiniteMatrix(in view) || !Matrix4x4.Invert(view, out Matrix4x4 viewInv) || !IsFiniteMatrix(in viewInv))
        {
            view = Matrix4x4.Identity;
            viewInv = Matrix4x4.Identity;
        }
        if (e.Frame == _frameSeq && e.Proj == _projMtx && e.View == view && e.Noise == h) return true;
        bool fresh = e.Frame != _frameSeq;
        e.Frame = _frameSeq; e.Proj = _projMtx; e.View = view; e.Noise = h;
        ref EngineBlockPacked b = ref e.Blk.Stage;
        ref EngineTail t = ref b.Tail;
        b.Proj = _projMtx;
        b.View = view;
        b.ViewInv = viewInv;
        t.Frame = _frameSeq;
        t.Noise = new UInt2((uint)h, (uint)(h >> 32));
        if (_runtime != null)
        {
            ShaderExposedRuntimeData rt = Rt;
            t.Year = rt.ModuleYear; t.Month = rt.ModuleMonth; t.Day = rt.ModuleDay; t.Hour = rt.ModuleHour;
            t.Dawn = rt.ModuleDawnHour; t.Dusk = rt.ModuleDuskHour; t.MinutesPerHour = rt.ModuleMinutesPerHour;
            t.IntoTransition = rt.ModuleTimeIntoTransition; t.TransitionTime = rt.ModuleTransitionTime;
            t.WeatherType = rt.AreaWeatherType; t.WeatherDensity = rt.AreaWeatherDensity;
            t.Mouse = new Int2(rt.MouseX, rt.MouseY); t.MouseButtons = rt.MouseButtons;
        }
        if (fresh)
        {
            Span<Vector3> pos = stackalloc Vector3[MaxWindUniforms];
            Span<float> radius = stackalloc float[MaxWindUniforms], duration = stackalloc float[MaxWindUniforms],
                        intensity = stackalloc float[MaxWindUniforms], remaining = stackalloc float[MaxWindUniforms];
            e.Count = RustHost.P19RendererClampWindCount(AlloyWind.PointSources(pos, radius, duration, intensity, remaining));
            for (int i = 0; i < MaxWindUniforms; i++)
            {
                bool live = i < e.Count;
                b.Pos[i] = live ? pos[i] : default;
                b.Radius[i] = live ? radius[i] : 0f;
                b.Duration[i] = live ? duration[i] : 0f;
                b.Intensity[i] = live ? intensity[i] : 0f;
                b.Remaining[i] = live ? remaining[i] : 0f;
            }
        }
        t.WindCount = e.Count;
        return false;
    }
}
