using System.Diagnostics;
using CX.Framework;

namespace CX.Ui;

/// <summary>A window's open fade and its open/close sound, as the spellbook and quickcast windows do them: the alpha
/// eases out (cubic) from 0 to 1 over a base duration scaled by <c>ui.motion</c>, and is 1 with motion off or no fade
/// running. The curve and the timing are <c>cx_core::ui::window_frame::open_fade</c>.</summary>
internal sealed class WindowOpenFade
{
    private long _openTick;

    /// <summary>The alpha the last <see cref="Tick"/> answered.</summary>
    public float Alpha { get; private set; } = 1f;

    /// <summary>The window opened at <paramref name="now"/> (a <see cref="Stopwatch"/> timestamp).</summary>
    public void Start(long now) => _openTick = now;

    /// <summary>Starts the fade now.</summary>
    public void Start() => _openTick = Stopwatch.GetTimestamp();

    /// <summary>Ends any fade: fully open.</summary>
    public void Stop()
    {
        _openTick = 0;
        Alpha = 1f;
    }

    /// <summary>The frame's alpha at <paramref name="now"/> for a fade of <paramref name="baseSec"/> seconds
    /// (before <c>ui.motion</c> scales it); <paramref name="anim"/> false is no fade. Hot, allocation-free.</summary>
    public float Tick(long now, float baseSec, bool anim)
    {
        float alpha = 1f;
        float fadeSec = anim ? UiMotion.ScaleSec(baseSec) : 0f;
        if (fadeSec > 0f && _openTick != 0)
        {
            double elapsed = (double)(now - _openTick) / Stopwatch.Frequency;
            if (!RustHost.UiFrameOpenFade(elapsed, fadeSec, out alpha))
                _openTick = 0;
        }
        else
        {
            _openTick = 0;
        }
        Alpha = alpha;
        return alpha;
    }

    /// <summary>The window's open or close sound on a change of <paramref name="isOpen"/> (debounced by
    /// <see cref="UiSound"/>); nothing when it did not change.</summary>
    public static void PlayOpenClose(bool wasOpen, bool isOpen)
    {
        if (isOpen && !wasOpen) UiSound.PlayOpen();
        else if (!isOpen && wasOpen) UiSound.PlayClose();
    }
}
