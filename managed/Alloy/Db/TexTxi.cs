using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Alloy.Db;

/// <summary>Everything one texture's <c>.txi</c> says, read once by Rust (<c>cx_core::graphics::tex_txi</c>). The words are the
/// engine's own: <c>CAurTextureBasic::ParseField</c> @0x5881e0 and <c>Material::ParseField</c> @0x5c5850 read a line by its first word.
/// <c>data 1</c> alone is the extender's, which the engine skips: the texture holds values, not colour.</summary>
internal unsafe struct TexTxi
{
    /// <summary>The words of the ripple <c>proceduretype arturo</c> puts on a texture.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Ripple
    {
        public int GridW, GridH, Distort, Angle;
        public float Amplitude, Speed;
        public bool On;
    }

    /// <summary>As Rust lays it out (<c>TxiView</c>).</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Words
    {
        public int NumX, NumY;
        public float Fps;
        public byte Blend;
        public bool Decal, Cycle, Data;
        public Ripple Arturo;
        public int BumpyAt, BumpyLen, EnvAt, EnvLen;
        /// <summary>The sampler's axes the file names, and what it sets each to (<c>TexRegistry.SamplerAxes</c>).</summary>
        public byte Which, Sampler;
        /// <summary>It marks the texture as a cube map, as <c>CAurTexture::IsCubeMap</c> @0x584430 answers.</summary>
        public bool Cube;
        /// <summary>It puts a controller or a grid on the texture, for which <c>AurGetImageWrapper</c> @0x584cc0 loads the uncompressed
        /// image instead.</summary>
        public bool Procedural;
    }

    [DllImport("cxrs")] private static extern void cxrs_txi_read(byte* text, nuint len, Words* o);

    public Words Said;
    /// <summary>The target an active <c>bumpyshinytexture</c> line names, or null.</summary>
    public string? BumpyShinyTarget;
    /// <summary>The map an active <c>envmaptexture</c> line names (<c>Material::HasEnvMap</c> @0x5c6180), or null.</summary>
    public string? EnvMap;

    /// <summary>Reads <paramref name="txi"/>; null reads as a file without a word in it.</summary>
    public static TexTxi Read(string? txi)
    {
        byte[] utf8 = string.IsNullOrEmpty(txi) ? [] : Encoding.UTF8.GetBytes(txi);
        TexTxi t = default;
        fixed (byte* p = utf8) cxrs_txi_read(p, (nuint)utf8.Length, &t.Said);
        if (t.Said.BumpyLen > 0) t.BumpyShinyTarget = Encoding.UTF8.GetString(utf8, t.Said.BumpyAt, t.Said.BumpyLen);
        if (t.Said.EnvLen > 0) t.EnvMap = Encoding.UTF8.GetString(utf8, t.Said.EnvAt, t.Said.EnvLen);
        return t;
    }
}
