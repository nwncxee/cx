// sdk/services/cx_shader.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxShaderService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*, int> Splice;
    public delegate* unmanaged[Cdecl]<int, byte*, int> Param;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, void> SetParam;
}
