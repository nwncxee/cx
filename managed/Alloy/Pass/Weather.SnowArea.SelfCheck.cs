using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

internal static unsafe partial class Weather
{
    /// <summary>The area's snow as the surface integrator meets it: two players in one area see the same, whoever came first,
    /// nothing jumps at midnight, and what a server asks for is followed and given back.</summary>
    private static void SnowAreaSelfCheck(Checker check)
    {
        check.Expect(RustHost.cxrs_snow_area_abi_size(0) == (nuint)Unsafe.SizeOf<RustSnowAreaIn>()
                     && RustHost.cxrs_snow_area_abi_size(1) == (nuint)Unsafe.SizeOf<RustSnowAreaNow>(),
                     "what a frame asks of the area's snow, and the answer, are the size Rust reads and writes");
        const float Dt = 0.25f;
        SnowAreaState was = _snowArea; ArrivalState wasArr = _arr; SurfaceTickState wasTick = _surfTick;
        (float, float, float) wasGround = (_wet, _snow, _puddle);
        (Kind, float, bool, bool) wasWeather = (CurrentKind, Density, _off, _mapArrive);
        bool wasOn = Enabled.V, wasArrive = Arrive.V, wasIn = FrameInputs.Interior;
        float wasAccum = AccumSec.V, wasMelt = MeltSec.V, wasRoads = SnowRoads.V;
        long wasTicks = _surfTicks;
        int frame = 0;
        void Frames(float sec)
        {
            for (float t = 0f; t < sec; t += Dt)
            {
                _surfTicks = Stopwatch.GetTimestamp() - Stopwatch.Frequency;   // a frame counts for a quarter second at most
                TickSurface(++frame);
            }
        }
        void Enter(string area, RustSnowDate date, Kind falls)
        {
            (_wet, _snow, _puddle) = (0f, 0f, 0f);
            _arr = new ArrivalState { PendingArrive = true, PlacedTicks = Stopwatch.GetTimestamp() };
            (CurrentKind, Density) = (falls, falls == Kind.None ? 0f : 1f);
            _snowArea.StandIn = (area, date);
            Frames(Dt);
        }
        void Stayed() => _arr.PlacedTicks -= Stopwatch.Frequency * 60;
        static RustSnowDate At(int day, int hour) => new() { Year = 1372, Month = 1, Day = day, Hour = hour };
        static (float, uint, uint, float, Vector2, float, float, float) Seen()
            => (_snow, SnowSeedA, SnowSeedB, SnowSeedMix, SnowOffset, SnowCrust, SnowWindAngle, SnowRoadClear);
        static float Shows(uint seed, uint a, uint b, float mix) => (a == seed ? 1f - mix : 0f) + (b == seed ? mix : 0f);
        try
        {
            _snowArea = new SnowAreaState();
            RustHost.SnowAreaRelease("");
            (_off, Enabled.V, Arrive.V, FrameInputs.Interior) = (false, true, true, false);
            AccumSec.V = AccumSec.Default; MeltSec.V = MeltSec.Default; SnowRoads.V = SnowRoads.Default;

            Enter("cx_pass", At(5, 20), Kind.Snow); Stayed();
            float most = 0f, turned = 0f;
            for (int h = 21; h < 28; h++)
            {
                _snowArea.StandIn = ("cx_pass", At(5 + h / 24, h % 24));
                for (int i = 0; i < 240; i++)
                {
                    (float deep, uint a, uint b, float mix) = (_snow, SnowSeedA, SnowSeedB, SnowSeedMix);
                    Frames(Dt);
                    most = MathF.Max(most, MathF.Abs(_snow - deep));
                    foreach (uint seed in stackalloc uint[] { a, b })
                        turned = MathF.Max(turned, MathF.Abs(Shows(seed, a, b, mix) - Shows(seed, SnowSeedA, SnowSeedB, SnowSeedMix)));
                }
            }
            check.Expect(most <= Dt / AccumSec.V + 1e-4f && turned < 0.01f,
                $"over midnight the snow and its drifts change little by little (amount {most:F4}, drifts {turned:F4} in a frame)");
            var resident = Seen();
            Enter("cx_inn", At(6, 3), Kind.None);
            Enter("CX_PASS", At(6, 3), Kind.Snow);
            check.Expect(Seen() == resident && _snow == SnowTarget && _snow >= 0.35f,
                $"a player who arrives sees the snow of one who stayed ({Seen()}, {resident})");

            Stayed();
            var auto = Seen();
            check.Expect(SetSnowLine("ground", "{\"cover\":0.2,\"seed\":7,\"roads\":0,\"condition\":1}"), "a server line is taken");
            Frames(Dt);
            check.Expect(MathF.Abs(_snow - auto.Item1) <= Dt / AccumSec.V + 1e-4f && SnowRoadClear > 0.9f, "what a server asks for is eased into");
            Frames(120f);
            check.Expect(_snow == 0.2f && SnowSeedA == SnowSeedB && SnowCrust == 1f && SnowRoadClear == 0f, $"and followed ({Seen()})");
            check.Expect(!SetSnowLine("ground", "{\"cover\":9}"), "a cover out of range is refused");
            PolicyRefusals.Forget("snow.ground");
            check.Expect(SetSnowLine("ground", ""), "an empty value releases the line");
            Frames(160f);
            check.Expect(Seen() == auto, $"released, the snow is the area's own again ({Seen()}, {auto})");

            SetSnowLine("area.cx_pass", "{\"cover\":0.5}");
            Enter("cx_pass", At(6, 3), Kind.None); Stayed();
            Frames(30f);
            check.Expect(_snow == 0.5f, $"snow a server holds lies where none falls (snow {_snow:F2})");
            RustHost.SnowAreaRelease("snow.area.");
            Frames(Dt);
            check.Expect(_snow is > 0.49f and < 0.5f, $"and melts once it is let go (snow {_snow:F3})");
            Frames(0.5f * MeltSec.V);
            check.Expect(_snow == 0f, $"until none is left (snow {_snow:F3})");
        }
        finally
        {
            RustHost.SnowAreaRelease("");
            (_wet, _snow, _puddle) = wasGround;
            (CurrentKind, Density, _off, _mapArrive) = wasWeather;
            (Enabled.V, Arrive.V, FrameInputs.Interior) = (wasOn, wasArrive, wasIn);
            AccumSec.V = wasAccum; MeltSec.V = wasMelt; SnowRoads.V = wasRoads;
            (_snowArea, _arr, _surfTick, _surfTicks) = (was, wasArr, wasTick, wasTicks);
        }
    }
}
