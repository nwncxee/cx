// sdk/services/cx_grade.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxGradeService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<float, float, float, float, void> Set;
}
