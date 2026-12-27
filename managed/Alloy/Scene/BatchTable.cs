using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>One batch of a pass: draws that lie next to each other and are issued as one multidraw. What it is cut on is what a
/// multidraw cannot vary.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct Batch
{
    /// <summary>Its draws, <see cref="Len"/> of them from <see cref="Start"/> on.</summary>
    public int Start, Len;
    /// <summary>The arena format its meshes lie in, with <see cref="AlloyRenderer.DbArenaVaoBit"/>.</summary>
    public int Vao;
    /// <summary>The diffuse of its first draw. Only a batch that is drawn with bound textures is cut on it.</summary>
    public int Tex;
    /// <summary>The <see cref="ShaderFeature"/>. The depth prepass skips a batch whose feature moves vertices.</summary>
    public int Feat;
    /// <summary>The kind of primitive.</summary>
    public uint Mode;
    /// <summary>The <see cref="AlloyClass"/> and the blend, as the engine names it: the state for depth, blending and the alpha cut.</summary>
    public byte Cls, Src, Dst;
    /// <summary>A sheet laid over a surface, see <see cref="AlloyRenderer.DbWashMode"/>.</summary>
    public byte Wash;
    public bool Lit;
    /// <summary>It dissolves before the camera. The stage for that discards, so the prepass leaves the whole batch out: depth of a wall
    /// one sees through would cull the room behind it.</summary>
    public bool Dis;
    /// <summary>Drawn from both sides.</summary>
    public bool NoCull;
    /// <summary>A cut-out drawn to coverage. These close the cut-outs.</summary>
    public bool A2c;
    /// <summary>A ground decal, folded into the surface under it. These open the blended.</summary>
    public bool Decal;
}
