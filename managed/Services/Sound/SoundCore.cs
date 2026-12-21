using CX.Framework;

namespace CX.Services.Sound;

/// <summary>What the managed shell still knows of the Steam Audio mixer (cx_host's <c>sound_core</c>): the OpenAL
/// exports it stands in for, and the self-check of the service's managed edge.</summary>
internal static class SoundCore
{
    /// <summary>The shimmed OpenAL exports, in the core's SH_* order.</summary>
    internal static readonly string[] Shimmed =
    {
        "alBufferData", "alDeleteBuffers", "alSourcef", "alSourcePlay", "alSourceStop", "alSourcePause",
        "alDeleteSources", "alListenerfv", "alcCreateContext", "alcMakeContextCurrent",
    };

    /// <summary>The managed edge of the sound service: the reverb mode an authored EnvAudio picks, background
    /// muting, the UI gain, and the knob mirror. The mixer itself is checked by cx_host's cargo tests. Oracle:
    /// hand-written mode numbers.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(SoundService.ReverbMode(1, 11) == 3 && SoundService.ReverbMode(2, 11) == 3, "an authored EnvAudio overrides the simulated reverb");
        check.Expect(SoundService.ReverbMode(1, 0) == 1 && SoundService.ReverbMode(2, 0) == 2, "an unset EnvAudio keeps the simulation");
        check.Expect(SoundService.ReverbMode(0, 11) == 0 && SoundService.ReverbMode(3, 0) == 3, "Off and Area preset are the player's");
        check.Expect(SoundService.ReverbMode(4, 0) == 4 && SoundService.ReverbMode(4, 11) == 3, "Room (smooth) is a simulated reverb: an authored EnvAudio overrides it too");
        check.Expect(!SoundService.ShouldMuteBackground(SoundKnobs.MuteBgOff, focused: false, minimized: true), "Off never mutes in background");
        check.Expect(!SoundService.ShouldMuteBackground(SoundKnobs.MuteBgUnfocused, focused: true, minimized: false), "When unfocused stays audible with focus");
        check.Expect(SoundService.ShouldMuteBackground(SoundKnobs.MuteBgUnfocused, focused: false, minimized: false), "When unfocused mutes without focus");
        check.Expect(SoundService.ShouldMuteBackground(SoundKnobs.MuteBgUnfocused, focused: false, minimized: true), "When unfocused mutes while minimized");
        check.Expect(!SoundService.ShouldMuteBackground(SoundKnobs.MuteBgMinimized, focused: false, minimized: false), "When minimized stays audible when merely unfocused");
        check.Expect(SoundService.ShouldMuteBackground(SoundKnobs.MuteBgMinimized, focused: false, minimized: true), "When minimized mutes while minimized");
        check.Expect(KnobGroup.Find("sound.ui") == SoundKnobs.Ui && SoundKnobs.Ui.Default == 1f && SoundKnobs.Ui.Min == 0f && SoundKnobs.Ui.Max == 1.5f, "sound.ui slider binds with 0..1.5 range and 1.0 default");
        check.Expect(Math.Abs(SoundService.ScaleUiGain(0.8f, enabled: true, uiVolume: 1f) - 0.8f) < 1e-6f, "UI gain passes through at 1.0");
        check.Expect(Math.Abs(SoundService.ScaleUiGain(0.8f, enabled: true, uiVolume: 0.5f) - 0.4f) < 1e-6f, "UI gain scales linearly when enabled");
        check.Expect(SoundService.ScaleUiGain(0.8f, enabled: true, uiVolume: 0f) == 0f, "UI gain mutes at 0.0");
        check.Expect(Math.Abs(SoundService.ScaleUiGain(0.8f, enabled: true, uiVolume: 1.5f) - 1.2f) < 1e-6f, "UI gain boosts up to 1.5x");
        check.Expect(Math.Abs(SoundService.ScaleUiGain(0.8f, enabled: false, uiVolume: 0f) - 0.8f) < 1e-6f, "UI gain returns stock gain when sound.enabled is off");
        int enabledSlot = RustHost.KnobStoreLookup(SoundKnobs.Enabled.Key);
        int reverbSlot = RustHost.KnobStoreLookup(SoundKnobs.Reverb.Key);
        check.Expect(enabledSlot >= 0 && reverbSlot >= 0, $"sound.enabled and sound.reverb are bound in the Rust knob store ({enabledSlot}, {reverbSlot})");
        if (enabledSlot >= 0 && reverbSlot >= 0)
        {
            bool prevEnabled = SoundKnobs.Enabled.V;
            int prevReverb = SoundKnobs.Reverb.V;
            int testReverb = prevReverb == 0 ? 2 : 0;
            try
            {
                SoundKnobs.Enabled.SetTransient(!prevEnabled);
                SoundKnobs.Reverb.SetTransient(testReverb);
                bool okEn = RustHost.KnobStoreGetLive(enabledSlot, out ulong enBits);
                bool okRev = RustHost.KnobStoreGetLive(reverbSlot, out ulong revBits);
                check.Expect(okEn && enBits == (!prevEnabled ? 1UL : 0UL), "sound.enabled mirrors to Rust live knob store");
                check.Expect(okRev && revBits == (uint)testReverb, "sound.reverb mirrors to Rust live knob store");
            }
            finally
            {
                SoundKnobs.Enabled.SetTransient(prevEnabled);
                SoundKnobs.Reverb.SetTransient(prevReverb);
            }
            bool okEnRest = RustHost.KnobStoreGetLive(enabledSlot, out ulong enRest);
            bool okRevRest = RustHost.KnobStoreGetLive(reverbSlot, out ulong revRest);
            check.Expect(okEnRest && enRest == (prevEnabled ? 1UL : 0UL), "sound.enabled restores in Rust live knob store");
            check.Expect(okRevRest && revRest == (uint)prevReverb, "sound.reverb restores in Rust live knob store");
        }
        log.Info(check.Ok ? "SoundCore.SelfCheck: passed" : "SoundCore.SelfCheck: FAILED");
    }
}
