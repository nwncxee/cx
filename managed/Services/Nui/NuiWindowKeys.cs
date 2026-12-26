using System;
using System.Text;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Nui;

/// <summary>
/// Keys a server gives its NUI windows (<c>nui.&lt;window id&gt;.key.&lt;chord&gt;</c>), and the one key press an element may ask
/// for (<c>capture.&lt;id&gt;=1</c>). <c>cx_host::services::nui::window_keys</c> holds both and decides; <see cref="UiInputService"/>
/// offers the input, and this sends a capture's answer and draws its cue. Form: <c>docs/ui-policy-contract.md</c>.
/// </summary>
internal static class NuiWindowKeys
{
    private const string Prefix = "capture.";

    private sealed class CueState
    {
        public VertexBatch? Batch;
    }
    private static readonly CueState _s = new();

    internal static void Init()
    {
        ServerPolicy.Handle(Prefix, static (key, value) =>
        {
            string? why = RustHost.NuiCaptureSet(key.Trim(), value);
            if (why == null) return true;
            PolicyRefusals.Add(RefusalKind.Property, Prefix + key.Trim(), value, why);
            return false;
        }, static released => RustHost.NuiCaptureRelease(released),
        static () => $"key captures: {RustHost.NuiCaptureCount()} key(s)");
        Capabilities.Register("windowkeys", 2, static () => NuiKnobs.Enabled.V && NuiHitTest.Armed);
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
    }

    /// <summary>Offers a key press to the topmost window that declares its chord. <paramref name="inField"/> while a NUI text
    /// field has the focus. True when the key goes no further.</summary>
    internal static bool Presses(uint key, int mods, bool inField) => RustHost.NuiWindowKey(key, mods, inField);

    /// <summary>Offers a key press to the element waiting for one. True when the key goes no further.</summary>
    internal static bool Captures(uint key, int mods)
    {
        Span<byte> buf = stackalloc byte[RustHost.NuiCaptureCap];
        int n = RustHost.NuiCaptureKey(key, mods, buf);
        if (n > 0) Send(buf[..n]);
        return n >= 0;
    }

    /// <summary>Offers a mouse button's press to the element waiting for a key; the left and right button are never taken.
    /// True when the press goes no further.</summary>
    internal static bool CapturesButton(byte button, int mods)
    {
        Span<byte> buf = stackalloc byte[RustHost.NuiCaptureCap];
        int n = RustHost.NuiCaptureButton(button, mods, buf);
        if (n > 0) Send(buf[..n]);
        return n >= 0;
    }

    /// <summary>A mouse button went down; <paramref name="onNui"/> for the left one on a server window. Starts a wait on a
    /// declared element, and ends one anywhere else.</summary>
    internal static void OnPress(bool onNui)
    {
        Span<byte> buf = stackalloc byte[RustHost.NuiCaptureCap];
        int n = RustHost.NuiCaptureClick(onNui, buf);
        if (n > 0) Send(buf[..n]);
    }

    /// <summary>The game lost the keyboard, or CX asks the player something: a wait ends without a chord.</summary>
    internal static void Cancel()
    {
        Span<byte> buf = stackalloc byte[RustHost.NuiCaptureCap];
        int n = RustHost.NuiCaptureCancel(buf);
        if (n > 0) Send(buf[..n]);
    }

    private static void Send(ReadOnlySpan<byte> answer)
    {
        string[] part = Encoding.UTF8.GetString(answer).Split('\0');
        if (part.Length == 4) ServerPolicy.Emit("keycapture", part[0], part[1], part[2], part[3]);
    }

    /// <summary>The cue over the element waiting for a key, as a settings row shows it. Runs in the window above the NUI.</summary>
    internal static void Draw()
    {
        if (!RustHost.NuiCaptureBox(out float x, out float y, out float w, out float h)) return;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || !TextRig.Ready) return;
        float text = UiText.MeasureTyped(atlas, KnobPanel.WaitText), pad = 6f * Metrics.Scale;
        float bw = MathF.Max(w, text + 2f * pad), bh = MathF.Max(h, atlas.LineHeight + pad);
        float x0 = MathF.Round(MathF.Max(0f, x + (w - bw) * 0.5f)), y0 = MathF.Round(MathF.Max(0f, y + (h - bh) * 0.5f));
        float x1 = MathF.Round(x0 + bw), y1 = MathF.Round(y0 + bh);
        VertexBatch b = _s.Batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        PanelChrome.Fill(b, x0, y0, x1, y1, PanelChrome.Input);
        PanelChrome.Outline(b, x0, y0, x1, y1, PanelChrome.Accent2);
        UiText.DrawTyped(b, atlas, KnobPanel.WaitText, x0 + (bw - text) * 0.5f, y0 + (bh - atlas.LineHeight) * 0.5f + atlas.Ascent,
                         PanelChrome.Hi.Rgb, float.MaxValue);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    /// <summary>The bridge to <c>cx_host::services::nui::window_keys</c>: captures taken, refused and released, and keys left alone
    /// while nothing asks for one. The chords are checked in <c>cx_core::nui::window_keys</c>.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        int before = RustHost.NuiCaptureCount();
        try
        {
            check.Expect(RustHost.NuiCaptureSet("cx-sc*", "1") == null, "a capture is taken");
            check.Expect(RustHost.NuiCaptureSet("cxw!cx-sc", "0") == null, "a capture for one window is taken");
            check.Expect(RustHost.NuiCaptureCount() == before + 2, $"both are held (got {RustHost.NuiCaptureCount() - before})");
            check.Expect(RustHost.NuiCaptureSet("cx-sc*", "x") == "not 1 or 0", "another value is refused");
            check.Expect(!RustHost.NuiCaptureBox(out _, out _, out _, out _), "no element waits without a click");
            check.Expect(!Captures('q', 0) && !CapturesButton(4, 0), "a key and a thumb button are left alone while no element waits");
            RustHost.NuiCaptureSet("cxw!cx-sc", "");
            check.Expect(RustHost.NuiCaptureCount() == before + 1, "an empty value releases a capture");
        }
        finally
        {
            RustHost.NuiCaptureRelease("capture.cx-sc");
            RustHost.NuiCaptureRelease("capture.cxw!");
        }
        check.Expect(RustHost.NuiCaptureCount() == before, "a prefix release covers the keys under it");
        log.Info(check.Ok ? "NuiWindowKeys.SelfCheck: passed" : "NuiWindowKeys.SelfCheck: FAILED");
    }
}
