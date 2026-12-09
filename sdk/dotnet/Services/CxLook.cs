// sdk/services/cx_look.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_look.h <c>CX_LOOK_*</c> recipe flags.</summary>
public static class CxLookFlags
{
    public const uint Lit = 0x0001, Wash = 0x0002, AnimMesh = 0x0004, Skinned = 0x0008, Dangly = 0x0010, Content = 0x0020,
                      Effect = 0x0040, Cutout = 0x0080, Water = 0x0100, CovCutout = 0x0200, CovBlended = 0x0400,
                      RippleTxi = 0x0800, Mean = 0x1000;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxLookRecipe
{
    public uint Size;
    public int Recipe;
    public uint Flags;
    public float MeanR, MeanG, MeanB;
    public float CentreX, CentreY, CentreZ, Radius;
    public float Rise;
    public byte* Texture, Node, Model;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxLookService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, delegate* unmanaged[Cdecl]<void*, CxLookRecipe*, uint*, void>, void*, int> Classifier;
    public delegate* unmanaged[Cdecl]<void> Reclassify;
    public delegate* unmanaged[Cdecl]<int, float, float> UpShare;
    public delegate* unmanaged[Cdecl]<int, ulong, float> SurfaceShare;
}
