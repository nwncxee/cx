using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The CX sky engine takes a server's sky over whole, made by the workers of this device. Oracle: who draws on each
    /// frame and what is waited for, by hand, and the fog colour each stage's own pass writes. Turns red when the server's sky is
    /// put away as the engine is asked for, when the engine is built on the frame that asks, and when one that is refused is still
    /// waited for.</summary>
    internal static void SkyTakeoverSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!VkFixtureEnsure(vk, TakeoverSide, TakeoverSide, log)) { check.Expect(false, "the colour pass's state was refused"); return; }
        (ExtenderLog? was, VkSkyState sky, int frame) = (_log, _vkSky, _frameSeq);
        try
        {
            (_log, _vkSky) = (log, new VkSkyState { Dev = vk });
            foreach ((bool builds, string want) in ((bool, string)[])[(true, "area, waiting / engine / engine, its fog"), (false, "area, waiting / area")])
            {
                string got = HostedFixture.Over(name => TakeoverText(name, builds), () => Takeover(vk, log), server: true);
                check.Expect(got == want, $"a sky engine that {(builds ? "builds" : "is refused")} went \"{got}\", not \"{want}\"");
            }
        }
        finally { (_log, _vkSky, _frameSeq) = (was, sky, frame); }
    }

    private const int TakeoverSide = 16;
    /// <summary>Frames the workers are given, and how many the last state has to stand for.</summary>
    private const int TakeoverFrames = 30_000, TakeoverStill = 8;

    // Given an area whose sky is a server's native stage, with a red fog, and then the CX sky engine, with a blue one, switched on
    // When one frame follows another while the workers make the engine
    // Then the server's sky draws until the engine does, and a build is waited for until then; it draws on when the engine is refused
    private static string Takeover(VkBackend vk, ExtenderLog log)
    {
        int* view = stackalloc int[4] { 0, 0, TakeoverSide, TakeoverSide };
        var seen = new List<string>();
        try
        {
            bool on = false;
            for (int f = 0, still = 0; f < TakeoverFrames && still < TakeoverStill; f++)
            {
                _frameSeq++;
                bool engine = on && SkyStage.EngineProgram() != 0;
                if (!engine && SkyStage.Program("", TakeoverArea) == 0) return "the area's sky was refused";
                VkArenaRewind();
                var cl = new CommandList("golden sky takeover", 1 << 14, log);
                StageResources.VkRun(vk, cl, view, capturing: false, log);
                // a fog texel lands with the submit after its own
                if (!vk.Submit(cl) || !vk.WaitSubmitted()) return "a frame was refused";
                LoadProgress.FrameEnds();
                bool fog = StageResources.FogColour(out Vector3 c) && c == (engine ? Vector3.UnitZ : Vector3.UnitX);
                if (!on) { on = fog; continue; }
                bool waits = LoadProgress.Builds > 0;
                string now = engine ? fog ? "engine, its fog" : "engine" : fog ? "area" : "area without its fog";
                if (waits) now += ", waiting";
                if (seen.Count == 0 || seen[^1] != now) { seen.Add(now); still = 0; }
                else if (!waits) still++;
                BlockingWait.Sleep(1, "a self-check, before any frame");
            }
            return string.Join(" / ", seen);
        }
        finally
        {
            VkDropSkyHosted(vk);
            SkyStage.DropPrograms();
            StageResources.Forget();
            StageResources.VkRun(vk, new CommandList("golden sky takeover, over", 1 << 10, log), view, capturing: false, log);
        }
    }

    private const string TakeoverArea = "sc_area";

    private static string? TakeoverText(string resref, bool builds) => resref switch
    {
        StageResources.Prefix + TakeoverArea => TakeoverSky("cxArea", "sc_red"),
        SkyStage.ShdEngine => TakeoverSky("cxEngine", "sc_blue"),
        "sc_red" => TakeoverPass("cxArea", "1.0, 0.0, 0.0, 1.0"),
        "sc_blue" => TakeoverPass("cxEngine", builds ? "0.0, 0.0, 1.0, 1.0" : "cxNoSuchName"),
        _ => null,
    };

    private static string TakeoverSky(string image, string pass) => $$"""
        #pragma cx_image {{image}} tex2d 4 4 rgba16f
        #pragma cx_pass frame {{pass}} {{image}}
        #pragma cx_fog {{image}} 0 0
        uniform sampler2D {{image}};
        void main() { gl_FragColor = texture({{image}}, vec2(0.5)); }
        """;

    private static string TakeoverPass(string image, string colour) => $$"""
        layout(local_size_x = 4, local_size_y = 4) in;
        layout(rgba16f) uniform image2D {{image}};
        void main() { imageStore({{image}}, ivec2(gl_GlobalInvocationID.xy), vec4({{colour}})); }
        """;
}
