using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustCxAudioApi
{
    public nint Shim;
    public nint SetOriginal;
    public nint Config;
    public nint Device;
    public nint TestTone;
    public nint Music;
    public nint Rain;
    public nint Underwater;
    public nint AlLive;
    public nint Shutdown;
    public nint Resampler;
    public nint Attach;
    public nint Begin3d;
    public nint End3d;
    public nint MoveSrc;
    public nint Environment;
    public nint PresetRow;
    public nint Scene;
    public nint Stats;
    public nint Error;
    public nint Describe;
    public nint RenderPriority;
    public nint Ready;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSoundHostCallbacks
{
    public nint Notice;
    public nint StaticSlotCount;
    public nint GatherAndSendScene;
    public nint RainDensity;
    public nint UnderwaterMuffle;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sound_boot_init(
        nint hooks, nint frames, RustCxAudioApi* api, RustSoundHostCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sound_arm(
        nint hooks, nint frames, nuint* alTargets, nuint alCount, byte* resamplerPtr, nuint resamplerLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_fail(byte* whyPtr, nuint whyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_push();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_push_device();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_push_ui();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_sound_scale_ui_gain(float rawGain, byte enabled, float uiVolume);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_set_resampler(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_master();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sound_test_tone();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_sound_play_ui(byte* resrefPtr, nuint resrefLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sound_reverb_mode(int knob, int envRow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_sound_should_mute_background(int mode, byte focused, byte minimized);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sound_area_material(nint areaPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_sound_area_material_flags(uint flags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_crash_report_init(nint hooks, nint frames, nint reportThunk);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_crash_report_expose(
        byte* verPtr, nuint verLen, byte* issuesPtr, nuint issuesLen);

    internal static bool SoundBootInit(
        HookService hooks, in RustCxAudioApi api, in RustSoundHostCallbacks cbs)
    {
        RustCxAudioApi a = api;
        RustSoundHostCallbacks c = cbs;
        return cxrs_sound_boot_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, &a, &c) != 0;
    }

    internal static bool SoundArm(HookService hooks, ReadOnlySpan<nuint> alTargets, string resampler)
    {
        byte[] rb = string.IsNullOrEmpty(resampler) ? Array.Empty<byte>() : Encoding.ASCII.GetBytes(resampler);
        fixed (nuint* ap = alTargets)
        fixed (byte* rp = rb)
            return cxrs_sound_arm(
                hooks.RustHandle, FrameRegistry.Global.RustHandle,
                ap, (nuint)alTargets.Length, rp, (nuint)rb.Length) != 0;
    }

    internal static void SoundFail(string why)
    {
        byte[] b = string.IsNullOrEmpty(why) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(why);
        fixed (byte* p = b) cxrs_sound_fail(p, (nuint)b.Length);
    }

    internal static void SoundPush() => cxrs_sound_push();
    internal static void SoundPushDevice() => cxrs_sound_push_device();
    internal static void SoundPushUi() => cxrs_sound_push_ui();
    internal static float SoundScaleUiGain(float rawGain, bool enabled, float uiVolume)
        => cxrs_sound_scale_ui_gain(rawGain, enabled ? (byte)1 : (byte)0, uiVolume);

    internal static void SoundSetResampler(string resampler)
    {
        byte[] b = string.IsNullOrEmpty(resampler) ? Array.Empty<byte>() : Encoding.ASCII.GetBytes(resampler);
        fixed (byte* p = b) cxrs_sound_set_resampler(p, (nuint)b.Length);
    }

    internal static void SoundMaster() => cxrs_sound_master();
    internal static bool SoundTestTone() => cxrs_sound_test_tone() != 0;

    internal static void SoundPlayUi(string resref)
    {
        if (string.IsNullOrEmpty(resref)) return;
        int n = Math.Min(resref.Length, 16);
        byte* buf = stackalloc byte[16];
        for (int i = 0; i < n; i++)
        {
            char c = resref[i];
            buf[i] = c < 128 ? (byte)c : (byte)'_';
        }
        cxrs_sound_play_ui(buf, (nuint)n);
    }
    internal static int SoundReverbMode(int knob, int envRow) => cxrs_sound_reverb_mode(knob, envRow);
    internal static bool SoundShouldMuteBackground(int mode, bool focused, bool minimized)
        => cxrs_sound_should_mute_background(mode, focused ? (byte)1 : (byte)0, minimized ? (byte)1 : (byte)0) != 0;
    internal static int SoundAreaMaterial(nint areaPtr) => cxrs_sound_area_material(areaPtr);
    internal static int SoundAreaMaterialFlags(uint flags) => cxrs_sound_area_material_flags(flags);

    internal static nint CrashReportInit(HookService hooks, nint reportThunk)
        => cxrs_crash_report_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, reportThunk);

    internal static void CrashReportExpose(string version, string issues)
    {
        byte[] vb = string.IsNullOrEmpty(version) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(version);
        byte[] ib = string.IsNullOrEmpty(issues) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(issues);
        fixed (byte* vp = vb, ip = ib)
            cxrs_crash_report_expose(vp, (nuint)vb.Length, ip, (nuint)ib.Length);
    }
}
