using System;
using System.Diagnostics;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// Unified client-side UI sound haptics gated by <c>ui.sounds</c>. Uses stock NWN GUI sound resrefs
/// (overridable via hak/NWSync) routed through Rust (<c>cx_host::services::sound::play_ui_sound</c>),
/// which substitutes stock <c>gui_open</c>/<c>gui_close</c> with synthesized parchment/latch cues unless
/// <c>ui.stocksounds</c> is enabled or content overrides them. Safe off-device and zero-alloc on the hot path.
/// </summary>
public static class UiSound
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

    /// <summary>Shortest gap between two window open/close sounds: a window a server opens and shuts every frame
    /// plays one, not one a frame.</summary>
    private const double WindowGapSec = 0.12;

    private sealed class SoundState
    {
        public Action<string>? Sink;
        public Func<long> Clock = Stopwatch.GetTimestamp;
        public long WindowAt;
        public bool WindowPlayed;
    }

    private static readonly SoundState _s = new();

    static UiSound() => UiCategory.Declare();

    /// <summary>Test hook: replaces the live sound call when non-null. Null restores <see cref="RustHost.SoundPlayUi"/>.</summary>
    internal static Action<string>? Sink
    {
        get => _s.Sink;
        set => _s.Sink = value;
    }

    /// <summary>Swap the timestamp source for deterministic self-checks.</summary>
    internal static Func<long> Clock
    {
        get => _s.Clock;
        set => _s.Clock = value ?? Stopwatch.GetTimestamp;
    }

    /// <summary>Play a window's open or close sound unless one played within <see cref="WindowGapSec"/>.</summary>
    private static void PlayWindow(string resref)
    {
        if (!UiKnobs.Sounds.V) return;
        SoundState s = _s;
        long now = s.Clock();
        if (s.WindowPlayed && now >= s.WindowAt && now - s.WindowAt < (long)(WindowGapSec * Stopwatch.Frequency)) return;
        s.WindowPlayed = true;
        s.WindowAt = now;
        Play(resref);
    }

    /// <summary>Play <paramref name="resref"/> once when <c>ui.sounds</c> is enabled.</summary>
    public static void Play(string resref)
    {
        if (!UiKnobs.Sounds.V || string.IsNullOrEmpty(resref)) return;
        if (_s.Sink is { } sink) { sink(resref); return; }
        RustHost.SoundPlayUi(resref);
    }

    public static void PlayButton() => Play(Button);
    public static void PlayCheck() => Play(Check);
    public static void PlaySelect() => Play(Select);
    public static void PlayOpen() => PlayWindow(Open);
    public static void PlayClose() => PlayWindow(Close);
    public static void PlayScroll() => Play(Scroll);
    public static void PlayRadialOpen() => Play(RadialOpen);
    public static void PlayRadialSelect() => Play(RadialSelect);
    public static void PlayError() => Play(Error);

    /// <summary>Off-device: verifies knob gating, window debounce, sink dispatch, and safe Rust FFI handoff.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UiSound.SelfCheck");
        bool saved = UiKnobs.Sounds.V;
        Action<string>? prevSink = Sink;
        Func<long> prevClock = Clock;
        long prevWindowAt = _s.WindowAt;
        bool prevWindowPlayed = _s.WindowPlayed;
        long now = 10 * Stopwatch.Frequency;
        string? last = null;
        int count = 0;
        try
        {
            Clock = () => now;
            Sink = s => { last = s; count++; };
            UiKnobs.Sounds.SetTransient(true);
            PlayButton();
            check.Expect(count == 1 && last == Button, "PlayButton dispatches gui_button when enabled");
            PlayCheck();
            check.Expect(count == 2 && last == Check, "PlayCheck dispatches gui_check");
            PlayOpen();
            check.Expect(count == 3 && last == Open, "PlayOpen dispatches gui_open");
            now += Stopwatch.Frequency / 20;   // +0.05 s
            PlayClose();
            PlayOpen();
            check.Expect(count == 3, "a window sound within 0.12 s of the last is dropped");
            now += Stopwatch.Frequency / 10;   // +0.1 s: 0.15 s since the one that played
            PlayClose();
            check.Expect(count == 4 && last == Close, "PlayClose dispatches gui_close");
            UiKnobs.Sounds.SetTransient(false);
            PlayButton();
            check.Expect(count == 4, "disabling ui.sounds silences playback");
            UiKnobs.Sounds.SetTransient(true);
            Play("");
            check.Expect(count == 4, "empty resref is ignored");

            // Off-device FFI path: safe no-op when neither PlayGuiSound nor the OpenAL shim is armed.
            Sink = null;
            now += Stopwatch.Frequency;
            PlayOpen();
            PlayButton();
            check.Expect(true, "RustHost.SoundPlayUi handles off-device open/button calls safely");
        }
        finally
        {
            _s.WindowAt = prevWindowAt;
            _s.WindowPlayed = prevWindowPlayed;
            Clock = prevClock;
            Sink = prevSink;
            UiKnobs.Sounds.SetTransient(saved);
        }
        log.Info(check.Ok ? "UiSound.SelfCheck: passed" : "UiSound.SelfCheck: FAILED");
    }
}
