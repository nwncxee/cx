using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Sound;

/// <summary>The native Steam Audio mixer (native/cxaudio.cpp), linked in (DirectPInvoke "cxaudio"). The
/// structs mirror the C ones field for field.</summary>
internal static unsafe class SoundCore
{
    private const string Lib = "cxaudio";

    /// <summary>The shimmed OpenAL exports, in the core's SH_* order.</summary>
    internal static readonly string[] Shimmed =
    {
        "alBufferData", "alDeleteBuffers", "alSourcef", "alSourcePlay", "alSourceStop", "alSourcePause",
        "alDeleteSources", "alListenerfv", "alcCreateContext", "alcMakeContextCurrent",
    };

    internal const int Categories = 6;

    [StructLayout(LayoutKind.Sequential)]
    internal struct Config
    {
        public int Enabled, Binaural, Occlusion, Reflections, Pathing, Rays, Bounces, Order;
        public float Duration, ReverbGain, AirScale;
        public int Curve;
        public float Rolloff, Taper;
        public int PitchVariance;
        public float Detune;
        public int RandomStart;
        public float DriftDb, Normalize;
        public CategoryDb CatGainDb;
        public CategoryDb CatTargetDb;
        public int DupCap;
        public float ShelfDb, DuckDb;
        public int Fix3d, Compressor;
    }

    /// <summary>One decibel figure per sound category.</summary>
    [InlineArray(Categories)]
    internal struct CategoryDb
    {
        private float _db;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Meta
    {
        public float X, Y, Z, Near, Far, Variance;
        public int Group, Offset, Is2d;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Stats
    {
        public int Voices, Blobs, SlotRefused, CaptureRefused, BusRate, BusChannels, SceneTris, Probes, BakeState, BusOpen;
        public long Frames;
        public float RenderMsAvg, RenderMsMax, SimMsAvg, ReflMsAvg, CaptureMsMax;
        public int Underruns;
        public int LateFrames, HeldFrames, RingLow, RingLead;
    }

    [DllImport(Lib)] internal static extern int cxa_bind(IntPtr phonon, IntPtr openal);
    [DllImport(Lib)] internal static extern IntPtr cxa_shim(int which);
    [DllImport(Lib)] internal static extern void cxa_set_original(int which, IntPtr fn);
    [DllImport(Lib)] internal static extern void cxa_config(Config* c);
    [DllImport(Lib)] internal static extern void cxa_device(int hrtf, int limiter, float master, int channels);
    [DllImport(Lib)] internal static extern int cxa_test_tone();
    [DllImport(Lib)] internal static extern void cxa_music(float level);
    [DllImport(Lib)] internal static extern void cxa_rain(float wet);
    [DllImport(Lib)] internal static extern void cxa_underwater(float muffle, uint musicSrc0, uint musicSrc1, uint ambSrc0, uint ambSrc1);
    [DllImport(Lib)] internal static extern int cxa_al_live();
    [DllImport(Lib)] internal static extern int cxa_stopped();
    [DllImport(Lib)] internal static extern int cxa_shutdown();
    [DllImport(Lib)] internal static extern int cxa_resampler(byte* name);
    [DllImport(Lib)] internal static extern void cxa_attach();
    [DllImport(Lib)] internal static extern void cxa_begin3d(Meta* m);
    [DllImport(Lib)] internal static extern void cxa_end3d();
    [DllImport(Lib)] internal static extern void cxa_move(uint src, float x, float y, float z);
    [DllImport(Lib)] internal static extern void cxa_environment(int row);
    [DllImport(Lib)] internal static extern int cxa_preset_row(byte* label);
    [DllImport(Lib)] internal static extern int cxa_scene(float* verts, int nv, int* tris, int nt, int bake, int material);
    [DllImport(Lib)] internal static extern void cxa_sim_tick();
    [DllImport(Lib)] internal static extern int cxa_bake_tick();
    [DllImport(Lib)] internal static extern void cxa_stats(Stats* s);
    [DllImport(Lib)] internal static extern int cxa_error(byte* buf, int len);
    [DllImport(Lib)] internal static extern int cxa_describe(byte* buf, int len);
    [DllImport(Lib)] private static extern int cxa_render_priority(byte* buf, int len);
    [DllImport(Lib)] internal static extern int cxa_ready();
    [DllImport(Lib)] internal static extern int cxa_selfcheck(byte* msg, int len);

    /// <summary>The core's last error, or "".</summary>
    internal static string Error()
    {
        byte* b = stackalloc byte[256];
        int n = cxa_error(b, 256);
        return n <= 0 ? "" : new string((sbyte*)b, 0, n);
    }

    /// <summary>What OpenAL says it is, once the bus is open: device, version, output mode.</summary>
    internal static string Describe()
    {
        byte* b = stackalloc byte[512];
        int n = cxa_describe(b, 512);
        return n <= 0 ? "" : new string((sbyte*)b, 0, n);
    }

    /// <summary>What the OS granted the render thread.</summary>
    internal static string RenderPriority()
    {
        byte* b = stackalloc byte[32];
        cxa_render_priority(b, 32);
        return new string((sbyte*)b);
    }

    /// <summary>The core's pure pieces (distance curve, the engine's variance draw, axes and the listener frame,
    /// resampler, shelf, capture, the EnvAudio join, the reverb mode an authored EnvAudio picks) -- headless, no
    /// library loaded. Oracle: hand-written mode numbers.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        byte* b = stackalloc byte[256];
        int ok = cxa_selfcheck(b, 256);
        string msg = new string((sbyte*)b);
        var check = new Checker(log);
        check.Expect(SoundService.ReverbMode(1, 11) == 3 && SoundService.ReverbMode(2, 11) == 3, "an authored EnvAudio overrides the simulated reverb");
        check.Expect(SoundService.ReverbMode(1, 0) == 1 && SoundService.ReverbMode(2, 0) == 2, "an unset EnvAudio keeps the simulation");
        check.Expect(SoundService.ReverbMode(0, 11) == 0 && SoundService.ReverbMode(3, 0) == 3, "Off and Area preset are the player's");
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
        if (!check.Ok) ok = 0;
        log.Info(ok != 0 ? "SoundCore.SelfCheck: passed" : $"SoundCore.SelfCheck: FAILED -- {msg}");
    }

    internal static unsafe RustCxAudioApi ApiTable() => new()
    {
        Shim = (nint)(delegate* unmanaged[Cdecl]<int, nint>)&WrapShim,
        SetOriginal = (nint)(delegate* unmanaged[Cdecl]<int, nint, void>)&WrapSetOrig,
        Config = (nint)(delegate* unmanaged[Cdecl]<Config*, void>)&WrapConfig,
        Device = (nint)(delegate* unmanaged[Cdecl]<int, int, float, int, void>)&WrapDevice,
        TestTone = (nint)(delegate* unmanaged[Cdecl]<int>)&WrapTestTone,
        Music = (nint)(delegate* unmanaged[Cdecl]<float, void>)&WrapMusic,
        Rain = (nint)(delegate* unmanaged[Cdecl]<float, void>)&WrapRain,
        Underwater = (nint)(delegate* unmanaged[Cdecl]<float, uint, uint, uint, uint, void>)&WrapUnderwater,
        AlLive = (nint)(delegate* unmanaged[Cdecl]<int>)&WrapAlLive,
        Shutdown = (nint)(delegate* unmanaged[Cdecl]<int>)&WrapShutdown,
        Resampler = (nint)(delegate* unmanaged[Cdecl]<byte*, int>)&WrapResampler,
        Attach = (nint)(delegate* unmanaged[Cdecl]<void>)&WrapAttach,
        Begin3d = (nint)(delegate* unmanaged[Cdecl]<Meta*, void>)&WrapBegin3d,
        End3d = (nint)(delegate* unmanaged[Cdecl]<void>)&WrapEnd3d,
        MoveSrc = (nint)(delegate* unmanaged[Cdecl]<uint, float, float, float, void>)&WrapMoveSrc,
        Environment = (nint)(delegate* unmanaged[Cdecl]<int, void>)&WrapEnvironment,
        PresetRow = (nint)(delegate* unmanaged[Cdecl]<byte*, int>)&WrapPresetRow,
        Scene = (nint)(delegate* unmanaged[Cdecl]<float*, int, int*, int, int, int, int>)&WrapScene,
        Stats = (nint)(delegate* unmanaged[Cdecl]<Stats*, void>)&WrapStats,
        Error = (nint)(delegate* unmanaged[Cdecl]<byte*, int, int>)&WrapError,
        Describe = (nint)(delegate* unmanaged[Cdecl]<byte*, int, int>)&WrapDescribe,
        RenderPriority = (nint)(delegate* unmanaged[Cdecl]<byte*, int, int>)&WrapRenderPriority,
        Ready = (nint)(delegate* unmanaged[Cdecl]<int>)&WrapReady,
    };

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static nint WrapShim(int w) => cxa_shim(w);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapSetOrig(int w, nint f) => cxa_set_original(w, f);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe void WrapConfig(Config* c) => cxa_config(c);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapDevice(int h, int l, float m, int ch) => cxa_device(h, l, m, ch);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static int WrapTestTone() => cxa_test_tone();
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapMusic(float level) => cxa_music(level);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapRain(float wet) => cxa_rain(wet);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapUnderwater(float muffle, uint m0, uint m1, uint a0, uint a1) => cxa_underwater(muffle, m0, m1, a0, a1);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static int WrapAlLive() => cxa_al_live();
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static int WrapShutdown() => cxa_shutdown();
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapResampler(byte* n) => cxa_resampler(n);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapAttach() => cxa_attach();
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe void WrapBegin3d(Meta* m) => cxa_begin3d(m);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapEnd3d() => cxa_end3d();
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapMoveSrc(uint s, float x, float y, float z) => cxa_move(s, x, y, z);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static void WrapEnvironment(int row) => cxa_environment(row);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapPresetRow(byte* l) => cxa_preset_row(l);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapScene(float* v, int nv, int* t, int nt, int b, int m) => cxa_scene(v, nv, t, nt, b, m);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe void WrapStats(Stats* s) => cxa_stats(s);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapError(byte* b, int l) => cxa_error(b, l);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapDescribe(byte* b, int l) => cxa_describe(b, l);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static unsafe int WrapRenderPriority(byte* b, int l) => cxa_render_priority(b, l);
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })] private static int WrapReady() => cxa_ready();
}
