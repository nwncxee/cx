// cxdlss.dll (native/cxdlss.cpp, NVIDIA's NGX SDK behind a flat C API), loaded from beside this plugin's own library.
using System.Runtime.InteropServices;
using CX.PluginSdk;

namespace CX.Plugins.Dlss;

/// <summary>The device as cxdlss_init takes it.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct DlssDevice
{
    public void* Instance, Gipa, Physical, Device, Gdpa;
}

/// <summary>One dispatch as cxdlss_dispatch takes it; each image is laid out as cx.upscale's <see cref="CxUpscaleImage"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct DlssDispatch
{
    public void* Cmd;
    public CxUpscaleImage Color, Depth, Motion, Output;
    public float JitterX, JitterY, MvScaleX, MvScaleY;
    public uint RenderW, RenderH;
    public float FrameMs;
    public uint Reset;
}

/// <summary>cxdlss's exports, resolved once at init. The library carries NGX linked in; NGX loads nvngx_dlss.dll from
/// beside the module that hosts it, so both files sit next to this plugin's library.</summary>
internal static unsafe class Helper
{
    internal const string Library = "cxdlss.dll";

    private sealed class HelperState
    {
        public delegate* unmanaged[Cdecl]<uint*, byte***, uint*, byte***, int> Required;
        public delegate* unmanaged[Cdecl]<DlssDevice*, char*, int> Init;
        public delegate* unmanaged[Cdecl]<void*, uint, uint, uint, uint, nint*, int> Create;
        public delegate* unmanaged[Cdecl]<nint, DlssDispatch*, int> Dispatch;
        public delegate* unmanaged[Cdecl]<nint, void> Destroy;
        public delegate* unmanaged[Cdecl]<void> Shutdown;
    }

    private static readonly HelperState _s = new();

    internal static int Required(uint* instN, byte*** inst, uint* devN, byte*** dev) => _s.Required(instN, inst, devN, dev);
    internal static int Init(DlssDevice* d, char* dataPath) => _s.Init(d, dataPath);
    internal static int Create(void* cmd, uint maxW, uint maxH, uint displayW, uint displayH, nint* ctx) => _s.Create(cmd, maxW, maxH, displayW, displayH, ctx);
    internal static int Dispatch(nint ctx, DlssDispatch* d) => _s.Dispatch(ctx, d);
    internal static void Destroy(nint ctx) => _s.Destroy(ctx);
    internal static void Shutdown() => _s.Shutdown();

    /// <summary>Loads cxdlss from <paramref name="dir"/>; null when every export is there, else why not.</summary>
    internal static string? Load(string dir)
    {
        string path = Path.Combine(dir, Library);
        if (!File.Exists(path)) return $"{Library} is not beside the plugin ({dir}) -- the plugin was installed without NVIDIA's DLSS files";
        if (!NativeLibrary.TryLoad(path, out IntPtr lib)) return $"{Library} would not load (its nvngx_dlss.dll or the C++ runtime may be missing)";
        void* Get(string name) => NativeLibrary.TryGetExport(lib, name, out IntPtr p) ? (void*)p : null;
        _s.Required = (delegate* unmanaged[Cdecl]<uint*, byte***, uint*, byte***, int>)Get("cxdlss_required");
        _s.Init = (delegate* unmanaged[Cdecl]<DlssDevice*, char*, int>)Get("cxdlss_init");
        _s.Create = (delegate* unmanaged[Cdecl]<void*, uint, uint, uint, uint, nint*, int>)Get("cxdlss_create");
        _s.Dispatch = (delegate* unmanaged[Cdecl]<nint, DlssDispatch*, int>)Get("cxdlss_dispatch");
        _s.Destroy = (delegate* unmanaged[Cdecl]<nint, void>)Get("cxdlss_destroy");
        _s.Shutdown = (delegate* unmanaged[Cdecl]<void>)Get("cxdlss_shutdown");
        if (_s.Required == null || _s.Init == null || _s.Create == null || _s.Dispatch == null || _s.Destroy == null || _s.Shutdown == null)
            return $"{Library} lacks an export this plugin calls -- it is from another version";
        return null;
    }

    [DllImport("kernel32", EntryPoint = "GetModuleHandleExW")]
    private static extern int GetModuleHandleEx(uint flags, void* address, nint* module);

    [DllImport("kernel32", EntryPoint = "GetModuleFileNameW")]
    private static extern uint GetModuleFileName(nint module, char* path, uint size);

    /// <summary>The folder of the library holding <paramref name="address"/> (this plugin's), or "" when Windows will not
    /// say. Windows only.</summary>
    internal static string OwnFolder(void* address)
    {
        const uint FromAddress = 0x4, UnchangedRefcount = 0x2;
        nint module;
        if (GetModuleHandleEx(FromAddress | UnchangedRefcount, address, &module) == 0) return "";
        char* buf = stackalloc char[1024];
        uint n = GetModuleFileName(module, buf, 1024);
        if (n == 0 || n >= 1024) return "";
        return Path.GetDirectoryName(new string(buf, 0, (int)n)) ?? "";
    }
}
