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
    /// frame and whether a build is waited for, by hand, and the fog, which is red for as long as it is the server's. Turns red
    /// when the server's sky is put away as the engine is asked for, when the engine is built on the frame that asks, and when one
    /// that is refused is still waited for.</summary>
    internal static void SkyTakeoverSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!VkFixtureEnsure(vk, TakeoverSide, TakeoverSide, log)) { check.Expect(false, "the colour pass's state was refused"); return; }
        (ExtenderLog? was, VkSkyState sky, int frame) = (_log, _vkSky, _frameSeq);
        try
        {
            (_log, _vkSky) = (log, new VkSkyState { Dev = vk });
            foreach ((bool refused, string want) in ((bool, string)[])[(false, "area, waiting / engine"), (true, "area, waiting / area")])
            {
                string got = HostedFixture.Over(TakeoverText, () => Takeover(vk, refused, log));
                check.Expect(got == want, $"a sky engine that {(refused ? "is refused" : "builds")} went \"{got}\", not \"{want}\"");
            }
        }
        finally { (_log, _vkSky, _frameSeq) = (was, sky, frame); }
    }

    private const int TakeoverSide = 16;
    /// <summary>Frames the workers are given, and how many the last state has to stand for.</summary>
    private const int TakeoverFrames = 60_000, TakeoverStill = 8;

    // Given an area whose sky is a server's native stage, with a red fog, and then the CX sky engine switched on
    // When one frame follows another while the workers make the engine
    // Then the server's sky draws until the engine does, and a build is waited for until then; it draws on when the engine is refused
    private static string Takeover(VkBackend vk, bool refused, ExtenderLog log)
    {
        int* view = stackalloc int[4] { 0, 0, TakeoverSide, TakeoverSide };
        var seen = new List<string>();
        try
        {
            bool on = false, fog = false;
            for (int f = 0, still = 0; f < TakeoverFrames && still < TakeoverStill; f++)
            {
                _frameSeq++;
                bool engine = on && SkyStage.EngineProgram() != 0;
                if (!engine && SkyStage.Program("", TakeoverArea) == 0) return "the area's sky was refused";
                VkArenaRewind();
                var cl = new CommandList("golden sky takeover", 1 << 15, log);
                StageResources.VkRun(vk, cl, view, capturing: false, log);
                if (!vk.Submit(cl) || !vk.WaitSubmitted()) return "a frame was refused";
                LoadProgress.FrameEnds();
                fog = StageResources.FogColour(out Vector3 c) && c == Vector3.UnitX != engine;
                if (!on) { on = fog; continue; }
                bool waits = LoadProgress.Builds > 0;
                string now = (engine ? "engine" : fog ? "area" : "area without its fog") + (waits ? ", waiting" : "");
                if (seen.Count == 0 || seen[^1] != now) { seen.Add(now); still = 0; }
                else if (!waits) still++;
                // what a pass that does not build does to its stage
                if (refused && waits) StageResources.Fail(StageResources.Declare(SkyStage.ShdEngine, null, embedded: true, ahead: true), "", null);
                BlockingWait.Sleep(1, "a self-check, before any frame");
            }
            // the engine's texel comes back a frame or two after the pass that wrote it
            return string.Join(" / ", seen) + (fog ? "" : " without its fog");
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

    private static string? TakeoverText(string resref) => resref switch
    {
        StageResources.Prefix + TakeoverArea => """
            #pragma cx_image cxArea tex2d 4 4 rgba16f
            #pragma cx_pass frame sc_red cxArea
            #pragma cx_fog cxArea 0 0
            uniform sampler2D cxArea;
            void main() { gl_FragColor = texture(cxArea, vec2(0.5)); }
            """,
        "sc_red" => """
            layout(local_size_x = 4, local_size_y = 4) in;
            layout(rgba16f) uniform image2D cxArea;
            void main() { imageStore(cxArea, ivec2(gl_GlobalInvocationID.xy), vec4(1.0, 0.0, 0.0, 1.0)); }
            """,
        _ => null,
    };
}
