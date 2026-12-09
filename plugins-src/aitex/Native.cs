// The plugin's own folder (the checked copy CX loaded it from) and cxai.dll, the inference helper beside it.
using System.Runtime.InteropServices;

namespace CX.Plugins.Aitex;

/// <summary>
/// CX copies the library and every helper its plugin.json lists, under their own names, into one hash-named folder and
/// loads the library from there. So the helper and the models are found beside this module, never in the plugin folder,
/// and only the copies the signed index vouched for are ever read.
/// </summary>
internal static unsafe class Native
{
    private const string HelperFile = "cxai.dll";
    /// <summary>GetModuleHandleExW: the address names the module, and its reference count is left alone.</summary>
    private const uint FromAddress = 0x4, UnchangedRefcount = 0x2;
    private const int MaxPath = 32768;

    [DllImport("kernel32", SetLastError = true)]
    private static extern int GetModuleHandleExW(uint flags, void* address, out nint module);
    [DllImport("kernel32", SetLastError = true)]
    private static extern uint GetModuleFileNameW(nint module, char* name, uint size);

    [StructLayout(LayoutKind.Sequential)]
    private struct DlInfo
    {
        public byte* FileName;
        public void* Base;
        public byte* SymbolName;
        public void* SymbolAddress;
    }

    [DllImport("libc")]
    private static extern int dladdr(void* address, DlInfo* info);

    /// <summary>The folder of the module that holds <paramref name="address"/> (any function of this library), or "".</summary>
    internal static string ModuleFolder(void* address)
    {
        try
        {
            string? path = null;
            if (OperatingSystem.IsWindows())
            {
                if (GetModuleHandleExW(FromAddress | UnchangedRefcount, address, out nint module) == 0) return "";
                char* buf = (char*)NativeMemory.Alloc(MaxPath * sizeof(char));
                try
                {
                    uint n = GetModuleFileNameW(module, buf, MaxPath);
                    if (n > 0 && n < MaxPath) path = new string(buf, 0, (int)n);
                }
                finally { NativeMemory.Free(buf); }
            }
            else
            {
                DlInfo info;
                if (dladdr(address, &info) != 0 && info.FileName != null) path = Marshal.PtrToStringUTF8((IntPtr)info.FileName);
            }
            return path == null ? "" : Path.GetDirectoryName(Path.GetFullPath(path)) ?? "";
        }
        catch (Exception e) when (e is DllNotFoundException or EntryPointNotFoundException) { return ""; }
    }

    /// <summary>cxai.dll's three exports, bound once.</summary>
    private sealed class HelperState
    {
        public bool Tried;
        public delegate* unmanaged[Cdecl]<int, char*, char*, int> Open;
        public delegate* unmanaged[Cdecl]<int, void> Close;
        public delegate* unmanaged[Cdecl]<int, float*, int, int, int, float*, int, int> Run;
    }

    private static readonly HelperState _h = new();

    /// <summary>Binds cxai.dll from beside this module; false when it is absent or lacks an export.</summary>
    private static bool Bound()
    {
        lock (_h)
        {
            if (_h.Tried) return _h.Run != null;
            _h.Tried = true;
            string dir = Plugin.Folder;
            if (dir.Length == 0 || !NativeLibrary.TryLoad(Path.Combine(dir, HelperFile), out nint lib)) return false;
            if (!NativeLibrary.TryGetExport(lib, "cxai_open", out nint open) || !NativeLibrary.TryGetExport(lib, "cxai_close", out nint close)
                || !NativeLibrary.TryGetExport(lib, "cxai_run", out nint run)) return false;
            _h.Open = (delegate* unmanaged[Cdecl]<int, char*, char*, int>)open;
            _h.Close = (delegate* unmanaged[Cdecl]<int, void>)close;
            _h.Run = (delegate* unmanaged[Cdecl]<int, float*, int, int, int, float*, int, int>)run;
            return true;
        }
    }

    /// <summary>cxai_open: <paramref name="model"/> in <paramref name="slot"/>, onnxruntime.dll from <paramref name="dir"/>.
    /// Throws <see cref="DllNotFoundException"/> when the helper is not there.</summary>
    internal static int Open(int slot, string dir, string model)
    {
        if (!Bound()) throw new DllNotFoundException(HelperFile);
        fixed (char* d = dir)
        fixed (char* m = model) return _h.Open(slot, d, m);
    }

    internal static void Close(int slot)
    {
        if (Bound()) _h.Close(slot);
    }

    /// <summary>cxai_run: one tile through <paramref name="slot"/>; nonzero when it did not run.</summary>
    internal static int Run(int slot, float[] input, int c, int w, int h, float[] output, int outCount)
    {
        if (!Bound()) return -1;
        fixed (float* i = input)
        fixed (float* o = output) return _h.Run(slot, i, c, w, h, o, outCount);
    }
}
