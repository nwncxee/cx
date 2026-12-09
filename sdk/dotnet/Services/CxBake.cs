// sdk/services/cx_bake.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxBakeService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, int> Claim;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, int> SetParam;
    public delegate* unmanaged[Cdecl]<int, ulong, int> SetKey;
}
