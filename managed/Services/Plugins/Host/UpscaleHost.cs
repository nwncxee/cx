using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_upscale.h <c>CxUpscaleImage</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxUpscaleImageData
{
    public ulong Image, View;
    public int Format;
    public uint Width, Height;
}

/// <summary>sdk/services/cx_upscale.h <c>CxUpscaleRecord</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxUpscaleRecordData
{
    public uint Version, Size;
    public void* Cmd;
    public CxUpscaleImageData Color, Depth, Motion, Output;
    public float JitterX, JitterY, MvScaleX, MvScaleY;
    public uint RenderW, RenderH, OutputW, OutputH;
    public float FrameMs, NearZ, FarZ, FovY;
    public uint Reset;
}

/// <summary>sdk/services/cx_upscale.h <c>CxUpscaleService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxUpscaleTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*,
        delegate* unmanaged[Cdecl]<void*, int, int, int, int, byte*, int, int>,
        delegate* unmanaged[Cdecl]<void*, CxUpscaleRecordData*, byte*, int, int>, void*, int> RegisterUpscaler;
    public delegate* unmanaged[Cdecl]<delegate* unmanaged[Cdecl]<void*, void>, void*, int> Retire;
}

/// <summary>The <c>cx.upscale</c> service: temporal upscalers plugins register, offered in <c>post.aa</c> beside CX's
/// built-in FSR 3.1. Registration closes with plugin init, so the hot reads (<see cref="Find"/>, <see cref="Record"/>)
/// walk fixed arrays: no lock, no allocation.</summary>
internal sealed unsafe class UpscaleHost : IPluginHostService
{
    public string Name => "cx.upscale";
    public uint Version => 1;
    internal const int MaxUpscalers = 4, WhyBytes = 256;
    /// <summary>cx_upscale.h <c>CX_UPSCALE_REFUSE</c>.</summary>
    internal const int Refuse = -1;
    /// <summary>Ids no plugin may take: the built-in choices, and TAA, which is no choice.</summary>
    private static readonly string[] Reserved = ["fsr", "smaa", "off", "taa"];

    private sealed class Upscaler
    {
        public required string Id, Label, Plugin;
        public delegate* unmanaged[Cdecl]<void*, int, int, int, int, byte*, int, int> Ready;
        public delegate* unmanaged[Cdecl]<void*, CxUpscaleRecordData*, byte*, int, int> Record;
        public void* User;
    }

    private sealed class UpscaleHostState
    {
        public readonly Upscaler?[] All = new Upscaler?[MaxUpscalers];
        public int Count;
        public CxUpscaleTable* Table;
        /// <summary>The anti-aliasing row the upscalers join, and its built-in values and labels.</summary>
        public Knob<string>? Aa;
        public string[] BaseValues = [], BaseLabels = [];
    }

    private static readonly UpscaleHostState _s = new();

    public void Prepare(HookService hooks, ExtenderLog log) { }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxUpscaleTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxUpscaleTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxUpscaleTable);
        t->RegisterUpscaler = &HRegister;
        t->Retire = &HRetire;
        _s.Table = t;
        return t;
    }

    /// <summary>An id a plugin's upscaler could hold: what <c>post.aa</c> keeps from cx.cfg before its plugin registers.</summary>
    internal static bool MayName(string id) => PluginManifest.Word(id, 1, 16, digits: true) && Array.IndexOf(Reserved, id) < 0;

    /// <summary>The registered upscaler <paramref name="id"/> names, or -1. Per frame: no allocation.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int Find(string id)
    {
        for (int i = 0; i < _s.Count; i++)
            if (string.Equals(_s.All[i]!.Id, id, StringComparison.Ordinal)) return i;
        return -1;
    }

    /// <summary>The label upscaler <paramref name="i"/> shows.</summary>
    internal static string Label(int i) => (uint)i < (uint)_s.Count ? _s.All[i]!.Label : "";

    /// <summary>The anti-aliasing row's declaration: its built-in choices, to which each registered upscaler is added.</summary>
    internal static void Bind(Knob<string> aa, string[] values, string[] labels)
    {
        _s.Aa = aa;
        _s.BaseValues = values;
        _s.BaseLabels = labels;
        Offer();
    }

    /// <summary>The built-in choices, then each upscaler after the first built-in (FSR), so a plugin's sits beside it.</summary>
    private static void Offer()
    {
        if (_s.Aa == null) return;
        var values = new List<string>(_s.BaseValues);
        var labels = new List<string>(_s.BaseLabels);
        for (int i = 0; i < _s.Count; i++)
        {
            values.Insert(1 + i, _s.All[i]!.Id);
            labels.Insert(1 + i, _s.All[i]!.Label);
        }
        _s.Aa.Offer([.. values], [.. labels]);
    }

    /// <summary>Upscaler <paramref name="i"/>'s ready for these sizes: 0 ready, else <paramref name="why"/> it refused.
    /// Cold: asked only when the sizes change.</summary>
    internal static int Ready(int i, int maxW, int maxH, int displayW, int displayH, out string why)
    {
        why = "";
        if ((uint)i >= (uint)_s.Count) { why = "its plugin is not loaded"; return Refuse; }
        Upscaler u = _s.All[i]!;
        byte* buf = stackalloc byte[WhyBytes];
        buf[0] = 0;
        int rc = u.Ready(u.User, maxW, maxH, displayW, displayH, buf, WhyBytes);
        if (rc != 0) why = Why(buf, rc);
        return rc;
    }

    /// <summary>Upscaler <paramref name="i"/> records into <paramref name="r"/>'s command buffer; <paramref name="why"/>
    /// (<see cref="WhyBytes"/> long) holds its reason when it returns non-zero. Per frame: no allocation.</summary>
    internal static int Record(int i, CxUpscaleRecordData* r, byte* why)
    {
        if ((uint)i >= (uint)_s.Count) return Refuse;
        Upscaler u = _s.All[i]!;
        why[0] = 0;
        r->Version = 1;
        r->Size = (uint)sizeof(CxUpscaleRecordData);
        return u.Record(u.User, r, why, WhyBytes);
    }

    /// <summary>A plugin's reason, or one naming the code when it gave none. Cold.</summary>
    internal static string Why(byte* buf, int rc)
    {
        buf[WhyBytes - 1] = 0;
        string s = Marshal.PtrToStringUTF8((IntPtr)buf) ?? "";
        return s.Length > 0 ? s : $"it returned {rc} without a reason";
    }

    private static string Str(byte* p) => p == null ? "" : Marshal.PtrToStringUTF8((IntPtr)p) ?? "";

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HRegister(int self, byte* id, byte* label,
                                 delegate* unmanaged[Cdecl]<void*, int, int, int, int, byte*, int, int> ready,
                                 delegate* unmanaged[Cdecl]<void*, CxUpscaleRecordData*, byte*, int, int> record, void* user)
    {
        string plugin = NativeHost.InitializingId(self);
        if (plugin.Length == 0) return -5;
        string i = Str(id), l = Str(label);
        if (!MayName(i) || l.Length == 0 || l.Length > 24 || ready == null || record == null) return -1;
        if (Find(i) >= 0) return -4;
        if (_s.Count == MaxUpscalers) return -3;
        _s.All[_s.Count++] = new Upscaler { Id = i, Label = l, Plugin = plugin, Ready = ready, Record = record, User = user };
        Offer();
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HRetire(delegate* unmanaged[Cdecl]<void*, void> fn, void* user)
        => fn != null && VulkanHost.Backend is { } vk && vk.RetireForPlugin(fn, user) ? 0 : -1;

    /// <summary>For the self-check: drops every upscaler, and the row's extra choices with them.</summary>
    internal static void ForgetSelfCheck()
    {
        Array.Clear(_s.All);
        _s.Count = 0;
        Offer();
    }
}
