using System.Numerics;
using CX.Framework;

namespace CX.Services.Place;

public sealed partial class PlaceService
{
    /// <summary>The bridge to <c>cx_core::services::place</c>: a value taken and refused, every field of the view, and the
    /// text of a click. The rules are checked in <c>cx_core</c>.</summary>
    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        nint h = RustHost.PlaceOpen("{\"model\":\"PLC_Chair\",\"scale\":2,\"yaw\":10,\"range\":5}", out string why);
        try
        {
            check.Expect(h != 0 && why == "", $"a model by name is taken (got '{why}')");
            check.Expect(RustHost.PlaceModel(h, out string model) == -1 && model == "plc_chair", $"its name is lower-cased (got '{model}')");
            check.Expect(!RustHost.PlaceRead(h).Placed && RustHost.PlaceClick(h) == null, "a click before the ghost has a place does nothing");
            RustHost.PlacePlayer(h, new Vector3(1f, 2f, 3f));
            RustHost.PlaceGround(h, new Vector3(1.5f, 2.5f, 3f));
            RustHost.PlaceWheel(h, 1, lift: false);
            RustHost.PlaceWheel(h, 2, lift: true);
            RustPlaceView v = RustHost.PlaceRead(h);
            check.Expect(v.Placed && v.InRange && v.X == 1.5f && v.Y == 2.5f && v.Z == 3.1f && v.Yaw == 25f && v.Scale == 2f,
                         $"the view holds the place, the turn and the scale (got {v.X} {v.Y} {v.Z} {v.Yaw} {v.Scale})");
            string? click = RustHost.PlaceClick(h);
            check.Expect(click == "1.500;2.500;3.100;25.000", $"a click writes three decimals and a point (got '{click}')");
            RustHost.PlaceGround(h, new Vector3(9f, 2f, 3f));
            check.Expect(!RustHost.PlaceRead(h).InRange && RustHost.PlaceClick(h) == null, "past the range a click does nothing");
        }
        finally { RustHost.PlaceFree(h); }

        nint row = RustHost.PlaceOpen("{\"appearance\":179,\"x\":1,\"y\":2,\"z\":3}", out _);
        check.Expect(RustHost.PlaceModel(row, out _) == 179, "an appearance is a row");
        check.Expect(!RustHost.PlaceFollows(row, 4, 4) && RustHost.PlaceFollows(row, 5, 4), "a start holds until the pointer moves");
        RustHost.PlaceFree(row);
        check.Expect(RustHost.PlaceOpen("{}", out why) == 0 && why == "model or appearance is required", $"an empty value is refused (got '{why}')");

        int held = 0;
        check.Expect(Takes(ref held, 2, down: true, placing: true) && Takes(ref held, 2, down: false, placing: false) && held == 0,
                     "the release of a press that was taken is taken too, the placement over or not");
        check.Expect(Takes(ref held, 2, down: true, placing: true) && !Takes(ref held, 2, down: true, placing: false) && !Takes(ref held, 2, down: false, placing: false),
                     "a press whose release never came does not swallow the release of the next one");
        log.Info(check.Ok ? "PlaceService.SelfCheck: passed" : "PlaceService.SelfCheck: FAILED");
    }
}
