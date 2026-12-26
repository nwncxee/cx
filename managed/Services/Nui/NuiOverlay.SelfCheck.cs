using System;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

internal static partial class NuiOverlay
{
    /// <summary>The bridge to <c>cx_host::services::nui::overlay</c>: values taken, refused and released, a timer's text for a
    /// card, the press opt-out, the wrapped fields' keys, and where a text stands. The arithmetic is checked in
    /// <c>cx_core::nui</c>.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(RustHost.NuiOverlayAbiOk(), "the overlay operation's layout matches cx_host's");
        try
        {
            check.Expect(RustHost.NuiOverlaySet(Timer, "cx-sc", "{\"left\":60000,\"paused\":true}") == null, "a timer is taken");
            check.Expect(RustHost.NuiOverlaySet(Timer, "cx-sc", "{}") == "left is required", "a timer without its time is refused");
            check.Expect(Text("cx-sc") == "1:00", $"a refused value leaves the one before it (got {Text("cx-sc")})");
            RustHost.NuiOverlaySet(Timer, "cxw!cx-row*", "{\"left\":5000,\"format\":\"short\",\"paused\":true}");
            check.Expect(Text("cxw!cx-row3") == "5s" && Text("cx-row3") == "", "a prefix key for one window names its elements alone");
            RustHost.NuiOverlaySet(Timer, "cx-sc", "");
            check.Expect(Text("cx-sc") == "", "an empty value releases a timer");
            RustHost.NuiOverlaySet(Timer, "cxw!cx-row3", "{\"left\":9000,\"format\":\"short\",\"paused\":true}");
            check.Expect(Text("cxw!cx-row3") == "9s", $"an exact key beats a prefix (got {Text("cxw!cx-row3")})");
            RustHost.NuiOverlaySet(Timer, "cxw!cx-row*", "");
            check.Expect(Text("cxw!cx-row3") == "" && Text("cxw!cx-row4") == "", "an empty value on a prefix key releases the keys that start so too");
            RustHost.NuiOverlaySet(Timer, "cxw!cx-row*", "{\"left\":5000,\"format\":\"short\",\"paused\":true}");
            RustHost.NuiOverlayRelease(Timer, "timer.", "timer.cxw!");
            check.Expect(Text("cxw!cx-row3") == "", "a prefix release covers the keys under it");

            check.Expect(RustHost.NuiOverlaySet(Flip, "cx-sc", "{}") == "neither frames nor flash", "an empty flipbook is refused");
            check.Expect(RustHost.NuiOverlaySet(Filter, "cx-sc", "{\"target\":\"a\",\"text\":{}}") != null, "a filter's target ends in *");

            RustHost.NuiOverlaySet(Press, "cx-btn*", "0");
            RustHost.NuiOverlaySet(Press, "cxw!cx-btn*", "1");
            check.Expect(RustHost.NuiOverlayPress(default, "cx-btn2"u8) == 0, "press=0 takes the press off");
            check.Expect(RustHost.NuiOverlayPress("cxw"u8, "cx-btn2"u8) == 1, "a key for one window comes first");
            check.Expect(RustHost.NuiOverlayPress(default, "cx-other"u8) == -1, "an element no key names is left to its window");

            int wraps = RustHost.NuiOverlayCount(Wrap), presses = RustHost.NuiOverlayCount(Press);
            check.Expect(RustHost.NuiOverlaySet(Wrap, "cxw!cx-page*", "1") == null, "a wrapped field is taken");
            check.Expect(RustHost.NuiOverlaySet(Wrap, "cx-page", "yes") == "the value is 0 or 1", "wrap takes 0 or 1 alone");
            check.Expect(RustHost.NuiOverlayCount(Wrap) == wraps + 1 && RustHost.NuiOverlayCount(Press) == presses, "wrap has keys of its own");
            RustHost.NuiOverlaySet(Wrap, "cxw!cx-page*", "");
            check.Expect(RustHost.NuiOverlayCount(Wrap) == wraps, "an empty value releases a wrapped field");

            check.Expect(Place(0, 0f, 0f, 100f, 40f, 20f, 10f) == (40f, 15f), "c is the middle");
            check.Expect(Place(8, 0f, 0f, 100f, 40f, 20f, 10f) == (80f, 30f), "br is the lower right corner");
            check.Expect(Place(5, 0f, 0f, 100f, 40f, 20f, 10f) == (0f, 0f), "tl is the upper left corner");
        }
        finally
        {
            RustHost.NuiOverlayRelease(Timer, "timer.", "timer.cx");
            RustHost.NuiOverlayRelease(Press, "press.", "press.cx");
            RustHost.NuiOverlayRelease(Wrap, "wrap.", "wrap.cx");
        }
        log.Info(check.Ok ? "NuiOverlay.SelfCheck: passed" : "NuiOverlay.SelfCheck: FAILED");
    }

    private static string Text(string id)
    {
        Span<byte> dst = stackalloc byte[TextCap];
        return Encoding.UTF8.GetString(dst[..Math.Max(0, RustHost.NuiTimerText(Encoding.UTF8.GetBytes(id), dst))]);
    }
}
