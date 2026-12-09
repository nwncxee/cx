// C# binding of sdk/cx_plugin.h (ABI 1) for plugins compiled with NativeAOT. Include this file in the plugin
// project (CxPlugin.props does) and define the entry point:
//
//     [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
//     static unsafe int Init(CxHostTable* host, int self) { Cx.Attach(host, self); ...; return 0; }
//
// Strings cross as NUL-terminated UTF-8; the Cx helpers do that for you.
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.PluginSdk;

/// <summary>sdk/cx_plugin.h <c>CxHost</c>, member for member.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxHostTable
{
    public uint Abi, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, void> Log;
    public delegate* unmanaged[Cdecl]<int, byte*, int, delegate* unmanaged[Cdecl]<void*, void*, int>, void*, int> On;
    public delegate* unmanaged[Cdecl]<int, byte*, int> PointDeclare;
    public delegate* unmanaged[Cdecl]<int, void*, int> PointFire;
    public delegate* unmanaged[Cdecl]<int, void*, int> PointAfter;
    public delegate* unmanaged[Cdecl]<byte*, void*> EngineSymbol;
    public delegate* unmanaged[Cdecl]<int, byte*, void*, int, void**> EngineHook;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int, int, byte*, int> KnobToggle;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, float, float, float, float, int, byte*, int> KnobSlider;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int, int, int, int, byte*, int> KnobInt;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int*, byte**, int, int, int, byte*, int> KnobChoice;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, byte*, int, byte*, int> KnobText;
    public delegate* unmanaged[Cdecl]<int, int> KnobGetBool;
    public delegate* unmanaged[Cdecl]<int, float> KnobGetFloat;
    public delegate* unmanaged[Cdecl]<int, int> KnobGetInt;
    public delegate* unmanaged[Cdecl]<int, byte*, int, int> KnobGetText;
    public delegate* unmanaged[Cdecl]<int, delegate* unmanaged[Cdecl]<void*, int, void>, void*, int> KnobOnChange;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, delegate* unmanaged[Cdecl]<void*, byte*, byte*, int, void>, void*, int> Command;
    public delegate* unmanaged[Cdecl]<int, byte*, uint, void*> Service;
}

/// <summary>sdk/cx_plugin.h constants.</summary>
public static class CxAbi
{
    public const uint Version = 1;
    public const int Before = 0, After = 1, Replace = 2;
    public const int Continue = 0, Skip = 1;
    public const int TierUser = 0, TierAdvanced = 1, TierChatOnly = 2, PerServer = 0x100, ServerHold = 0x200;
}

/// <summary>sdk/cx_plugin.h <c>CxFrameCtx</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxFrameCtx
{
    public ulong Frame;
    public double Dt;
}

/// <summary>sdk/cx_plugin.h <c>CxAreaCtx</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxAreaCtx
{
    public byte* Server;
}

/// <summary>The host as a C# plugin uses it: managed strings in, handles out. Register only inside the init.</summary>
public static unsafe class Cx
{
    private sealed class CxState
    {
        public CxHostTable* Host;
        public int Self;
    }

    private static readonly CxState _s = new();

    /// <summary>The raw table, for what the helpers do not wrap.</summary>
    public static CxHostTable* Host => _s.Host;
    public static int Self => _s.Self;

    /// <summary>Keeps the table and this plugin's handle; false when the host's ABI is older than this SDK's.</summary>
    public static bool Attach(CxHostTable* host, int self)
    {
        _s.Host = host;
        _s.Self = self;
        return host != null && host->Abi >= CxAbi.Version;
    }

    /// <summary>A NUL-terminated UTF-8 copy, pinned for the process: only for strings handed over at init.</summary>
    private static byte* U(string s)
    {
        byte[] b = Encoding.UTF8.GetBytes(s + "\0");
        byte* p = (byte*)NativeMemory.Alloc((nuint)b.Length);
        b.CopyTo(new Span<byte>(p, b.Length));
        return p;
    }

    public static void Log(string line)
    {
        byte[] b = Encoding.UTF8.GetBytes(line + "\0");
        fixed (byte* p = b) _s.Host->Log(_s.Self, p);
    }

    public static int On(string point, int phase, delegate* unmanaged[Cdecl]<void*, void*, int> fn, void* user = null)
        => _s.Host->On(_s.Self, U(point), phase, fn, user);

    public static int Toggle(string key, string label, bool def, string help, int tier = CxAbi.TierUser)
        => _s.Host->KnobToggle(_s.Self, U(key), U(label), def ? 1 : 0, tier, U(help));

    public static int Slider(string key, string label, float min, float max, float step, float def, string help, int tier = CxAbi.TierUser)
        => _s.Host->KnobSlider(_s.Self, U(key), U(label), min, max, step, def, tier, U(help));

    public static int Int(string key, string label, int min, int max, int def, string help, int tier = CxAbi.TierUser)
        => _s.Host->KnobInt(_s.Self, U(key), U(label), min, max, def, tier, U(help));

    public static int Choice(string key, string label, int[] values, string[] labels, int def, string help, int tier = CxAbi.TierUser)
    {
        byte** ls = (byte**)NativeMemory.Alloc((nuint)(labels.Length * sizeof(byte*)));
        for (int i = 0; i < labels.Length; i++) ls[i] = U(labels[i]);
        fixed (int* vs = values) return _s.Host->KnobChoice(_s.Self, U(key), U(label), vs, ls, values.Length, def, tier, U(help));
    }

    public static int Text(string key, string label, string def, string help, int tier = CxAbi.TierUser)
        => _s.Host->KnobText(_s.Self, U(key), U(label), U(def), tier, U(help));

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static bool GetBool(int knob) => _s.Host->KnobGetBool(knob) != 0;
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static float GetFloat(int knob) => _s.Host->KnobGetFloat(knob);
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    public static int GetInt(int knob) => _s.Host->KnobGetInt(knob);

    public static string GetText(int knob)
    {
        int n = _s.Host->KnobGetText(knob, null, 0);
        byte[] b = new byte[n + 1];
        fixed (byte* p = b) _s.Host->KnobGetText(knob, p, b.Length);
        return Encoding.UTF8.GetString(b, 0, n);
    }

    /// <summary>The engine function's address, or null on a build or OS without it.</summary>
    public static void* Symbol(string linuxMangled) => _s.Host->EngineSymbol(U(linuxMangled));

    /// <summary>Chains <paramref name="detour"/> onto an engine function; call through the returned slot to go on.</summary>
    public static void** Hook(string linuxMangled, void* detour, int priority = 0)
        => _s.Host->EngineHook(_s.Self, U(linuxMangled), detour, priority);

    public static int Command(string name, string help, delegate* unmanaged[Cdecl]<void*, byte*, byte*, int, void> fn, void* user = null)
        => _s.Host->Command(_s.Self, U(name), U(help), fn, user);

    /// <summary>A named CX service's table (sdk/services), or null when this host lacks it.</summary>
    public static T* Service<T>(string name, uint version) where T : unmanaged
        => _s.Host->Size > (uint)sizeof(CxHostTable) - (uint)sizeof(nint) ? (T*)_s.Host->Service(_s.Self, U(name), version) : null;

    /// <summary>Writes <paramref name="text"/> into a command's reply buffer.</summary>
    public static void Reply(byte* reply, int cap, string text)
    {
        if (reply == null || cap <= 0) return;
        byte[] b = Encoding.UTF8.GetBytes(text);
        int n = Math.Min(b.Length, cap - 1);
        b.AsSpan(0, n).CopyTo(new Span<byte>(reply, n));
        reply[n] = 0;
    }
}
