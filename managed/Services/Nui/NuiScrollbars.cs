using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// NUI scrollbars thin wrapper backed by <c>cx_host::services::nui_scrollbars</c>.
/// </summary>
internal static unsafe class NuiScrollbars
{
    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.Smooth, NuiKnobs.Thumb, NuiKnobs.NuiSounds);
        CX.Ui.UiMotion.SyncToRust();
        RustHost.NuiScrollbarsInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }

    /// <summary>Off-device: validates the Rust thumb growth and smooth wheel glide through FFI.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        float was = NuiKnobs.Thumb.V;
        NuiKnobs.Thumb.V = 2f;
        try
        {
            float* s = stackalloc float[4], c = stackalloc float[4], e0 = stackalloc float[4], e1 = stackalloc float[4];
            s[0] = 0; s[1] = 10; s[2] = 12; s[3] = 100;
            float target = 1000, range = target - s[3];
            void Engine(float off) { c[0] = 2; c[2] = 8; c[1] = s[1] + off / target * s[3] + 2; c[3] = s[3] * s[3] / target - 4; }
            Engine(0);
            bool g = RustHost.NuiScrollGrowThumb(NuiKnobs.Thumb.V, s, c, e0, e1, 1, 3, 0, target, range, out float start, out float span, out float len);
            check.Expect(g && len == 16 && c[3] == 16 && c[1] == 12 && start == 12 && span == 96 - 16, $"top: 2x the 8 px thickness, flush inside the pad ({c[1]}, {c[3]})");
            check.Expect(e0[3] == 2 && e1[1] == 28 && e1[3] == 110 - 28, "the empties re-cut around it");
            Engine(range);
            RustHost.NuiScrollGrowThumb(NuiKnobs.Thumb.V, s, c, e0, e1, 1, 3, range, target, range, out _, out _, out _);
            check.Expect(MathF.Abs(c[1] + c[3] - (s[1] + s[3] - 2)) < 1e-3f, $"bottom: flush with the far pad ({c[1] + c[3]})");
            c[3] = 40;
            check.Expect(!RustHost.NuiScrollGrowThumb(NuiKnobs.Thumb.V, s, c, e0, e1, 1, 3, 0, target, range, out _, out _, out _) && c[3] == 40, "a long enough thumb is left alone");

            float cur = 0f, dest = 300f;
            bool live = true;
            float r = 0f;
            for (int i = 0; i < 200 && live; i++)
                r = RustHost.NuiScrollGlideStep(ref cur, ref dest, ref live, 1f / 60f, range);
            check.Expect(!live && r == 300f, $"a glide lands on its target ({r})");
        }
        finally { NuiKnobs.Thumb.V = was; }
        log.Info(check.Ok ? "NuiScrollbars.SelfCheck: passed" : "NuiScrollbars.SelfCheck: FAILED");
    }
}
