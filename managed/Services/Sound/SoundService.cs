using System;
using System.IO;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Sound;

/// <summary>
/// Thin cold shell for Steam Audio (<c>cx_host::services::sound</c>): resolves/loads OpenAL Soft and
/// <c>phonon</c> beside the extender and owns the two background sim/bake worker loops. All engine hooks,
/// OpenAL shims, knob pushes, stream crossfades, teardown parking, and scene gating run in Rust.
/// </summary>
public sealed unsafe class SoundService : IExtenderService
{
    private sealed class SoundServiceState
    {
        public ExtenderLog? Log;
    }

    private static readonly SoundServiceState _s = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        SoundScene.Attach(log);
        _ = SoundKnobs.G;
        SelfCheckGuard.Run("SoundCore.SelfCheck", log, () => SoundCore.SelfCheck(log));
        RustSoundHostCallbacks cbs = new()
        {
            Notice = (nint)(delegate* unmanaged[Cdecl]<byte, byte*, nuint, byte>)&OnNotice,
            StaticSlotCount = SoundScene.StaticSlotCountPtr,
            GatherAndSendScene = SoundScene.GatherAndSendScenePtr,
            RainDensity = (nint)(delegate* unmanaged[Cdecl]<float>)&RainDensityCb,
            UnderwaterMuffle = (nint)(delegate* unmanaged[Cdecl]<float>)&UnderwaterMuffleCb,
        };
        if (!RustHost.SoundBootInit(hooks, SoundCore.ApiTable(), cbs))
            return;
        if (!Libraries(out IntPtr openal, out IntPtr phonon, out string why))
        {
            RustHost.SoundFail(why);
            return;
        }
        int bind = SoundCore.cxa_bind(phonon, openal);
        if (bind != 0)
        {
            RustHost.SoundFail($"the audio libraries are not the pinned builds ({SoundCore.Error()})");
            return;
        }
        Span<nuint> targets = stackalloc nuint[SoundCore.Shimmed.Length];
        for (int i = 0; i < SoundCore.Shimmed.Length; i++)
            targets[i] = (nuint)NativeLibrary.GetExport(openal, SoundCore.Shimmed[i]);
        if (!RustHost.SoundArm(hooks, targets, SoundKnobs.Resampler.V))
            return;
        new Thread(SimLoop) { IsBackground = true, Name = "CX sound sim" }.Start();
        new Thread(BakeLoop) { IsBackground = true, Name = "CX sound bake" }.Start();
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnNotice(byte sinkOnly, byte* msg, nuint len)
    {
        string text = msg == null || len == 0 ? "" : Encoding.UTF8.GetString(msg, (int)len);
        if (sinkOnly != 0)
        {
            if (Notice.Sink == null) return 0;
            Notice.Sink(text);
            return 1;
        }
        Notice.Show(_s.Log, text);
        return Notice.Sink != null ? (byte)1 : (byte)0;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static float RainDensityCb()
        => Weather.CurrentKind == Weather.Kind.Rain ? Weather.Density : 0f;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static float UnderwaterMuffleCb()
        => FluidWater.Active ? FluidWater.CameraAudioMuffle : 0f;

    /// <summary>The pinned OpenAL the game is actually bound to, and Steam Audio beside it.</summary>
    private static bool Libraries(out IntPtr openal, out IntPtr phonon, out string why)
    {
        openal = phonon = IntPtr.Zero;
        string dir;
        if (OperatingSystem.IsWindows())
        {
            int patched = cx_openal_redirect(out openal, out IntPtr w);
            if (patched <= 0)
            {
                why = $"cx_openal.dll could not take over from the game's OpenAL32.dll ({Marshal.PtrToStringAnsi(w)})";
                return false;
            }
            char* path = stackalloc char[1024];
            uint n = GetModuleFileNameW(openal, path, 1024);
            dir = Path.GetDirectoryName(new string(path, 0, (int)n)) ?? "";
            _s.Log?.Info($"sound: {patched} OpenAL32.dll import(s) of nwmain.exe redirected to cx_openal.dll");
        }
        else
        {
            string? managed = HostEnv.ManagedLibrary;
            dir = managed == null ? "" : Path.GetDirectoryName(Path.GetFullPath(managed)) ?? "";
            if (!NativeLibrary.TryLoad(Path.Combine(dir, "libopenal.so.1"), out openal))
            {
                why = "libopenal.so.1 is missing beside the extender (reinstall the CX archive)";
                return false;
            }
            // ld.so hands nwmain the first libopenal.so.1 in the global scope: ours only if cx-launch preloaded it
            IntPtr engine = dlsym(IntPtr.Zero, "alcOpenDevice"u8);
            if (engine != NativeLibrary.GetExport(openal, "alcOpenDevice"))
            {
                why = "the game is bound to a system OpenAL, not CX's (start it through the current cx-launch)";
                return false;
            }
        }
        string ph = Path.Combine(dir, OperatingSystem.IsWindows() ? "phonon.dll" : "libphonon.so");
        if (!NativeLibrary.TryLoad(ph, out phonon))
        {
            why = $"Steam Audio ({Path.GetFileName(ph)}) is missing beside the extender (reinstall the CX archive)";
            return false;
        }
        why = "";
        return true;
    }

    internal static void Push() => RustHost.SoundPush();
    internal static void Master() => RustHost.SoundMaster();
    internal static void PushDevice() => RustHost.SoundPushDevice();
    internal static void PushUi() => RustHost.SoundPushUi();
    internal static void TestTone() => _ = RustHost.SoundTestTone();
    internal static void PushResampler() => RustHost.SoundSetResampler(SoundKnobs.Resampler.V);
    internal static int ReverbMode(int knob, int envRow) => RustHost.SoundReverbMode(knob, envRow);
    internal static bool ShouldMuteBackground(int mode, bool focused, bool minimized)
        => RustHost.SoundShouldMuteBackground(mode, focused, minimized);
    internal static float ScaleUiGain(float rawGain, bool enabled, float uiVolume)
        => RustHost.SoundScaleUiGain(rawGain, enabled, uiVolume);

    /// <summary>Both loops end at the core's exit latch, so neither is inside Steam Audio while the process
    /// finalizes (<c>cxa_shutdown</c> waits them out).</summary>
    private static void SimLoop()
    {
        while (SoundCore.cxa_stopped() == 0)
        {
            SoundCore.cxa_sim_tick();
            BlockingWait.Sleep(15, "the sound simulation thread");
        }
    }

    /// <inheritdoc cref="SimLoop"/>
    private static void BakeLoop()
    {
        while (SoundCore.cxa_stopped() == 0)
            if (SoundCore.cxa_bake_tick() == 0) BlockingWait.Sleep(250, "the sound bake thread, idle");
    }

    [DllImport("cxboot")] private static extern int cx_openal_redirect(out IntPtr module, out IntPtr why);
    [DllImport("kernel32")] private static extern uint GetModuleFileNameW(IntPtr module, char* path, uint size);
    [DllImport("libc")] private static extern IntPtr dlsym(IntPtr handle, byte* name);

    private static IntPtr dlsym(IntPtr handle, ReadOnlySpan<byte> name)
    {
        fixed (byte* p = name) return dlsym(handle, p);
    }
}
