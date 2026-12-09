using System;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// Unified client-side UI sound haptics gated by <c>ui.sounds</c>. Uses stock NWN GUI sound resrefs
/// (overridable via hak/NWSync) played synchronously through <see cref="EngineFn.PlayGuiSound"/>.
/// Safe off-device and zero-alloc on the hot path.
/// </summary>
public static unsafe class UiSound
{
    public const string Button = "gui_button";
    public const string Check = "gui_check";
    public const string Select = "gui_select";
    public const string Open = "gui_open";
    public const string Close = "gui_close";
    public const string Scroll = "gui_scroll";
    public const string RadialOpen = "gui_radial_open";
    public const string RadialSelect = "gui_radial_slect";
    public const string Error = "gui_error";
    public const string QuickAdd = "gui_quick_add";
    public const string QuickErase = "gui_quick_erase";

    private sealed class SoundState
    {
        public Action<string>? Sink;
    }

    private static readonly SoundState _s = new();

    static UiSound() => UiCategory.Declare();

    /// <summary>Test hook: replaces the live engine sound call when non-null. Null restores <see cref="EngineFn.PlayGuiSound"/>.</summary>
    internal static Action<string>? Sink
    {
        get => _s.Sink;
        set => _s.Sink = value;
    }

    /// <summary>Play <paramref name="resref"/> once when <c>ui.sounds</c> is enabled.</summary>
    public static void Play(string resref)
    {
        if (!UiKnobs.Sounds.V || string.IsNullOrEmpty(resref)) return;
        if (_s.Sink is { } sink) { sink(resref); return; }
        if (EngineFn.PlayGuiSound == null) return;
        ResRef r = ResRef.Of(resref, lower: true);
        EngineFn.PlayGuiSound(ResRefArg.Of(&r), 0);
    }

    public static void PlayButton() => Play(Button);
    public static void PlayCheck() => Play(Check);
    public static void PlaySelect() => Play(Select);
    public static void PlayOpen() => Play(Open);
    public static void PlayClose() => Play(Close);
    public static void PlayScroll() => Play(Scroll);
    public static void PlayRadialOpen() => Play(RadialOpen);
    public static void PlayRadialSelect() => Play(RadialSelect);
    public static void PlayError() => Play(Error);

    /// <summary>Off-device: verifies knob gating and sink dispatch.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UiSound.SelfCheck");
        bool saved = UiKnobs.Sounds.V;
        Action<string>? prevSink = Sink;
        string? last = null;
        int count = 0;
        try
        {
            Sink = s => { last = s; count++; };
            UiKnobs.Sounds.SetTransient(true);
            PlayButton();
            check.Expect(count == 1 && last == Button, "PlayButton dispatches gui_button when enabled");
            PlayCheck();
            check.Expect(count == 2 && last == Check, "PlayCheck dispatches gui_check");
            PlayOpen();
            check.Expect(count == 3 && last == Open, "PlayOpen dispatches gui_open");
            PlayClose();
            check.Expect(count == 4 && last == Close, "PlayClose dispatches gui_close");
            UiKnobs.Sounds.SetTransient(false);
            PlayButton();
            check.Expect(count == 4, "disabling ui.sounds silences playback");
            UiKnobs.Sounds.SetTransient(true);
            Play("");
            check.Expect(count == 4, "empty resref is ignored");
        }
        finally
        {
            Sink = prevSink;
            UiKnobs.Sounds.SetTransient(saved);
        }
        log.Info(check.Ok ? "UiSound.SelfCheck: passed" : "UiSound.SelfCheck: FAILED");
    }
}
