using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Services.Plugins;
using CX.Services.Plugins.Host;

namespace CX.Alloy;

/// <summary>Fork-owned: the weather's seams to the snow plugin's services (<see cref="WeatherHost"/> and
/// <see cref="SnowHost"/>) -- the surface and edge points, the stride point, and the footprint field a wading body
/// ploughs through them. Kept out of the upstream files so merges meet one call each.</summary>
internal static unsafe partial class Weather
{
    /// <summary>CX draws the weather: the master is on and the hooks armed.</summary>
    internal static bool Drawn => !_off && Enabled.V;

    /// <summary>cx.weather.surface: hands the frame's integration to a plugin and takes back the cover it leaves; the
    /// cover unchanged when nothing hooks.</summary>
    private static float SurfacePoint(float dt, bool snowing, bool raining, bool settled, float density, float meltPerSec, float snow)
        => SurfacePoint(dt, (snowing ? WeatherHost.SurfaceSnowing : 0) | (raining ? WeatherHost.SurfaceRaining : 0)
                            | (settled ? WeatherHost.SurfaceSettled : 0), density, meltPerSec, snow);

    /// <summary>cx.weather.surface while nothing lies: the weather is off, interior or loading.</summary>
    private static void SurfaceCleared(float dt) => SurfacePoint(dt, WeatherHost.SurfaceCleared, 0f, 0f, 0f);

    private static float SurfacePoint(float dt, int flags, float density, float meltPerSec, float snow)
    {
        int point = WeatherHost.Surface;
        if (!HookPoints.Hooked(point)) return snow;
        var ctx = new CxWeatherSurfaceCtx { Dt = dt, Flags = flags, Density = density, MeltPerSec = meltPerSec, Snow = snow };
        HookPoints.Before(point, &ctx);
        HookPoints.After(point, &ctx);
        return float.IsFinite(ctx.Snow) ? Math.Clamp(ctx.Snow, 0f, 1f) : snow;
    }

    /// <summary>cx.weather.edge: the lying weather was cleared at an area edge.</summary>
    private static void EdgeCleared() => EdgePoint(WeatherHost.EdgeCleared);

    /// <summary>cx.weather.edge: an area load returned, or the player was placed.</summary>
    private static void EdgeArrived() => EdgePoint(WeatherHost.EdgeArrived);

    private static void EdgePoint(int what)
    {
        int point = WeatherHost.Edge;
        if (!HookPoints.Hooked(point)) return;
        var ctx = new CxWeatherEdgeCtx { What = what };
        HookPoints.Before(point, &ctx);
        HookPoints.After(point, &ctx);
    }

    /// <summary>cx.snow.stride: creature <paramref name="id"/>'s new footfall with its body at <paramref name="body"/>;
    /// <paramref name="wide"/> is its widest foot lobe's half-width, <paramref name="span"/> how far out its widest-set
    /// foot reaches (0 for a stand-in stamp).</summary>
    private static void StridePoint(uint id, Vector2 body, float now, bool open, float wide, float span)
    {
        int point = SnowHost.Stride;
        if (!HookPoints.Hooked(point)) return;
        Vector2 focus = FrameInputs.HasFocus ? new Vector2(FrameInputs.Focus.X, FrameInputs.Focus.Y) : body;
        var ctx = new CxSnowStrideCtx
        {
            Id = id, Open = open ? 1 : 0, Printable = _track != null && Tracks.V && Vector2.Distance(body, focus) < TrackRangeM ? 1 : 0,
            X = body.X, Y = body.Y, Now = now, Wide = wide, Span = span, FocusX = focus.X, FocusY = focus.Y,
            TexelsPerM = TrackSize / TrackPeriodM,
        };
        HookPoints.Before(point, &ctx);
        HookPoints.After(point, &ctx);
    }

    /// <summary>A plugin's press of texel (<paramref name="gx"/>, <paramref name="gy"/>): false when there is no field.</summary>
    internal static bool PluginPress(int gx, int gy, float d, float now, Vector2 focus)
    {
        TrackTexel[]? t = _track;
        if (t == null || !Tracks.V) return false;
        return Press(t, gx, gy, d, now, 1f / TrackFill.V, focus, ref _trackLo, ref _trackHi);
    }

    /// <summary>A plugin's stamp from <paramref name="a"/> to <paramref name="b"/> widens the drawn box.</summary>
    internal static void PluginTrackBounds(Vector2 a, Vector2 b, float pad, float now)
    {
        if (_track == null || !float.IsFinite(pad) || !float.IsFinite(a.X + a.Y + b.X + b.Y)) return;
        GrowTrackBounds(a, b, pad, now);
    }

    /// <summary>Widens <c>uTrackBounds</c> over a stamp from <paramref name="a"/> to <paramref name="b"/> padded by
    /// <paramref name="pad"/>: prints and furrows both land here, so neither is culled by the other's box.</summary>
    private static void GrowTrackBounds(Vector2 a, Vector2 b, float pad, float now)
    {
        _side.MinX = MathF.Min(_side.MinX, MathF.Min(a.X, b.X) - pad);
        _side.MinY = MathF.Min(_side.MinY, MathF.Min(a.Y, b.Y) - pad);
        _side.MaxX = MathF.Max(_side.MaxX, MathF.Max(a.X, b.X) + pad);
        _side.MaxY = MathF.Max(_side.MaxY, MathF.Max(a.Y, b.Y) + pad);
        _side.LastPrint = now;
    }

    /// <summary>One texel of a stamp: it takes depth <paramref name="d"/> where that is at least as deep as what it still
    /// shows of the same tile repeat, or where another repeat's print it holds has faded or lies farther from
    /// <paramref name="focus"/>. The rows touched widen <paramref name="lo"/>..<paramref name="hi"/>; true when it took it.</summary>
    internal static bool Press(TrackTexel[] t, int gx, int gy, float d, float now, float rate, Vector2 focus, ref int lo, ref int hi)
    {
        const float tpm = TrackSize / TrackPeriodM;
        if (d <= 0.01f) return false;
        int tx = FloorDiv(gx), ty = FloorDiv(gy);
        int lx = gx - tx * TrackSize, ly = gy - ty * TrackSize;
        Span<TrackTexel> row = t.AsSpan(ly * TrackSize, TrackSize);
        ref TrackTexel e = ref row[lx];
        if (d < TexelShows(in e, tx, ty, now, rate)) return false;
        if ((e.TileX != tx || e.TileY != ty) && TexelShows(in e, (int)e.TileX, (int)e.TileY, now, rate) > 0f)
        {
            Vector2 held = new(((int)e.TileX * TrackSize + gx - tx * TrackSize + 0.5f) / tpm,
                               ((int)e.TileY * TrackSize + gy - ty * TrackSize + 0.5f) / tpm);
            Vector2 mine = new((gx + 0.5f) / tpm, (gy + 0.5f) / tpm);
            if (Vector2.DistanceSquared(held, focus) <= Vector2.DistanceSquared(mine, focus)) return false;
        }
        e = new TrackTexel { Depth = d, Stamp = now, TileX = tx, TileY = ty };
        lo = Math.Min(lo, gy); hi = Math.Max(hi, gy);
        return true;
    }

    /// <summary>Off-device: a texel takes a deeper press and keeps a deeper one, so a plugin's furrow joins the prints
    /// under their own rule. Oracle: the depths written in.</summary>
    private static void PressSelfCheck(Checker check)
    {
        var t = new TrackTexel[TrackSize * TrackSize];
        int lo = int.MaxValue, hi = int.MinValue;
        bool first = Press(t, 10, 12, 0.5f, 1f, 0.01f, Vector2.Zero, ref lo, ref hi);
        bool shallower = Press(t, 10, 12, 0.3f, 1f, 0.01f, Vector2.Zero, ref lo, ref hi);
        bool deeper = Press(t, 10, 12, 0.7f, 1f, 0.01f, Vector2.Zero, ref lo, ref hi);
        check.Expect(first && !shallower && deeper && lo == 12 && hi == 12 && t.AsSpan(12 * TrackSize, TrackSize)[10].Depth == 0.7f,
            "a texel takes a press, keeps it over a shallower one and gives it to a deeper one, and marks its row");
    }
}
