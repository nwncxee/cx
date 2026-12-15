using System;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>The pure half of <see cref="DdsReader"/>: both headers parsed and the chain measured from the resource
/// bytes alone via the verified Rust core (<c>cxrs</c>). No engine reads, so <c>tools/rastercheck</c> runs it standalone.</summary>
internal static unsafe partial class DdsReader
{
    /// <summary>The engine's <c>Aurora::AuroraContainerFormats</c> for the two DDS headers.</summary>
    internal const int ContainerLegacy = 1, ContainerMs = 2;
    internal const int LegacyHeader = 20, MsHeader = 128;
    internal const int Dx10Header = MsHeader + 20;
    /// <summary>Microsoft header fields used by self-check fixtures.</summary>
    private const int MsHeight = 12, MsWidth = 16, MsMips = 28, MsFourCC = 84,
                      Dx10Format = 128, Dx10Dim = 132, Dx10Misc = 136, Dx10Array = 140;
    private const uint MagicDds = 0x20534444;   // not-an-offset: 'DDS '
    private const uint FourDxt1 = 0x31545844, FourDxt5 = 0x35545844, FourAti1 = 0x31495441, FourDxt3 = 0x33545844,   // not-an-offset: FourCCs
                       FourDx10 = 0x30315844;   // not-an-offset: FourCC
    private const uint Dim2D = 3, MiscCube = 0x4;   // not-an-offset: DX10 enum values

    /// <summary>Every block format either header can name. The engine's table uploads <see cref="Bc1"/>,
    /// <see cref="Bc3"/>, <see cref="Bc4"/> and <see cref="Bc5"/>; the rest only Alloy uploads.</summary>
    internal enum Fmt : byte { None, Bc1, Bc2, Bc3, Bc4, Bc4S, Bc5, Bc5S, Bc6U, Bc6S, Bc7 }

    /// <summary>The engine's own table covers this format: its <c>CreateTexture</c> uploads it correctly.</summary>
    internal static bool EngineUploads(Fmt f) => f is Fmt.Bc1 or Fmt.Bc3 or Fmt.Bc4 or Fmt.Bc5;

    /// <summary>The channel count reported to the engine: its native meaning for the four formats it knows, and
    /// otherwise the one whose block size matches (8 bytes = 3 or 1, 16 = 4 or 2).</summary>
    internal static int ChannelsOf(Fmt f) => f switch
    {
        Fmt.Bc1 => 3, Fmt.Bc4 or Fmt.Bc4S => 1, Fmt.Bc5 or Fmt.Bc5S => 2, Fmt.None => 0, _ => 4,
    };

    /// <summary>The GL internal format Alloy uploads <paramref name="f"/> as. The UNORM one for an sRGB DXGI
    /// format too: every other texture reaches the shaders undecoded.</summary>
    internal static uint GlFormat(Fmt f) => f switch
    {
        Fmt.Bc1 => 0x83F0, Fmt.Bc2 => 0x83F2, Fmt.Bc3 => 0x83F3,   // not-an-offset: COMPRESSED_RGB_S3TC_DXT1 / RGBA_DXT3 / RGBA_DXT5
        Fmt.Bc4 => 0x8DBB, Fmt.Bc4S => 0x8DBC, Fmt.Bc5 => 0x8DBD, Fmt.Bc5S => 0x8DBE,   // not-an-offset: COMPRESSED_(SIGNED_)RED/RG_RGTC1/2
        Fmt.Bc6S => 0x8E8E, Fmt.Bc6U => 0x8E8F, Fmt.Bc7 => 0x8E8C,   // not-an-offset: COMPRESSED_RGB_BPTC_(UN)SIGNED_FLOAT / RGBA_BPTC_UNORM
        _ => 0,
    };

    internal struct Info
    {
        public int Container, W, H, Channels;
        /// <summary>Level 0's byte size as the engine reports it: stored (legacy) or computed (Microsoft).</summary>
        public int Level0;
        public float AlphaMean;
        /// <summary>Where level 0 starts in the resource.</summary>
        public int DataOffset;
        /// <summary>Levels of the geometric chain to 1x1 -- what the engine's upload walks, bound or not.</summary>
        public int Levels;
        /// <summary>Of those, how many the resource holds in full; less than <see cref="Levels"/> is a partial chain.</summary>
        public int Present;
        /// <summary>Byte size of the full geometric chain.</summary>
        public long ChainBytes;
        public Fmt Format;
        /// <summary>The engine's own reader answers this file correctly: legacy, or Microsoft DXT1/DXT5/ATI1/ATI2.</summary>
        public bool EngineReads;
        /// <summary>The DXGI format was an sRGB one; uploaded as its UNORM twin (see <see cref="GlFormat"/>).</summary>
        public bool Srgb;
        /// <summary>6 for a cube map (faces +X, -X, +Y, -Y, +Z, -Z, each a whole chain), else 1.</summary>
        public int Faces;
        /// <summary>Bytes from one face's level 0 to the next: the levels the file stores, not the geometric count.</summary>
        public long FaceStride;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeDdsInfo
    {
        public int Container, W, H, Channels, Level0;
        public float AlphaMean;
        public int DataOffset, Levels, Present, Faces;
        public long ChainBytes, FaceStride;
        public byte Format, EngineReads, Srgb, Err;
        public ulong ErrDetail;
        public long ErrAvail;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeCopyState
    {
        public int CopiedLevels, LastW, LastH;
        public long LastOff, NextOff;
    }

    [DllImport("cxrs")]
    private static extern int cxrs_dds_parse(byte* raw, nuint rawLen, NativeDdsInfo* info);
    [DllImport("cxrs")]
    private static extern int cxrs_dds_parse_header(byte* raw, nuint headerLen, nuint storedLen, NativeDdsInfo* info);
    [DllImport("cxrs")]
    private static extern int cxrs_dds_copy_present(byte* raw, nuint rawLen, NativeDdsInfo* info, byte* dst, nuint dstLen, NativeCopyState* state);
    [DllImport("cxrs")]
    private static extern int cxrs_dds_pad_repeat(NativeDdsInfo* info, NativeCopyState* state, byte* dst, nuint dstLen);

    /// <summary>BCn block bytes for an engine channel count: 8 for BC1/BC4, 16 for BC3/BC5.</summary>
    internal static int BlockBytes(int channels) => channels == 3 || channels == 1 ? 8 : 16;

    /// <summary><c>CResDDS::GetCompressedSize</c>: ceil-to-block grid times the block size.</summary>
    internal static int LevelSize(int w, int h, int channels)
        => Math.Max(1, (w + 3) / 4) * Math.Max(1, (h + 3) / 4) * BlockBytes(channels);

    private static NativeDdsInfo ToNative(in Info i) => new()
    {
        Container = i.Container, W = i.W, H = i.H, Channels = i.Channels, Level0 = i.Level0,
        AlphaMean = i.AlphaMean, DataOffset = i.DataOffset, Levels = i.Levels, Present = i.Present,
        Faces = i.Faces, ChainBytes = i.ChainBytes, FaceStride = i.FaceStride,
        Format = (byte)i.Format, EngineReads = (byte)(i.EngineReads ? 1 : 0), Srgb = (byte)(i.Srgb ? 1 : 0),
    };

    /// <summary>Parse the header and measure the chain. False names why in <paramref name="why"/>: an
    /// unknown or typeless format, an array, a volume, a partial cube, a zero or absurd size, or truncation.</summary>
    internal static bool Parse(ReadOnlySpan<byte> raw, out Info info, out string? why)
    {
        NativeDdsInfo n = default;
        int ok;
        fixed (byte* p = raw) ok = cxrs_dds_parse(p, (nuint)raw.Length, &n);
        return Result(in n, ok, out info, out why);
    }

    /// <summary>Bound a first-view read to the stored preview mip tail (<c>max(w, h) &lt;= side</c>).</summary>
    internal static bool PreviewWindow(ReadOnlySpan<byte> header, int stored, int side, out Info info,
                                       out int offset, out int size)
    {
        info = default; offset = size = 0;
        if (header.Length != Dx10Header || stored < header.Length || side <= 0) return false;
        NativeDdsInfo n = default;
        int ok;
        fixed (byte* p = header) ok = cxrs_dds_parse_header(p, (nuint)header.Length, (nuint)stored, &n);
        if (ok == 0 || !Result(in n, ok, out info, out _) || info.Faces != 1 || GlFormat(info.Format) == 0
            || Math.Max(info.W, info.H) <= side)
            return false;

        long at = info.DataOffset, start = -1;
        int w = info.W, h = info.H;
        for (int l = 0; l < info.Present; l++)
        {
            if (start < 0 && Math.Max(w, h) <= side) start = at;
            at += LevelSize(w, h, info.Channels);
            w = Math.Max(1, w >> 1);
            h = Math.Max(1, h >> 1);
        }
        if (start < header.Length || start >= at || at > stored) return false;
        offset = (int)start;
        size = (int)(at - start);
        return true;
    }

    private static bool Result(in NativeDdsInfo n, int ok, out Info info, out string? why)
    {
        info = new Info
        {
            Container = n.Container, W = n.W, H = n.H, Channels = n.Channels, Level0 = n.Level0,
            AlphaMean = n.AlphaMean, DataOffset = n.DataOffset, Levels = n.Levels, Present = n.Present,
            Faces = n.Faces, ChainBytes = n.ChainBytes, FaceStride = n.FaceStride,
            Format = (Fmt)n.Format, EngineReads = n.EngineReads != 0, Srgb = n.Srgb != 0,
        };
        // The legacy header's level-0 dword is the file's word, never checked against the data: every reader of
        // Level0 (the engine's walk of level 0, the forced unpack's copy) takes the size the grid gives, which is
        // what the parse found present. A file that already says so is unchanged.
        if (ok != 0 && info.Container == ContainerLegacy) info.Level0 = LevelSize(info.W, info.H, info.Channels);
        if (ok != 0) { why = null; return true; }
        why = n.Err switch
        {
            1 => "shorter than any header",
            2 => "truncated Microsoft header",
            3 => "a volume texture",
            4 => $"a cube map with only some faces (caps2 0x{n.ErrDetail:x})",
            5 => "truncated DX10 header",
            6 => $"DXGI format {n.ErrDetail} is not a BC1-BC7 UNORM/SNORM/SRGB/UF16/SF16 one",
            7 => $"resource dimension {n.ErrDetail} (2D only)",
            8 => $"an array of {n.ErrDetail}: nothing in Alloy or the engine samples a texture array",
            9 => $"FourCC 0x{n.ErrDetail:x8} is not DXT1/DXT3/DXT5/ATI1/ATI2/BC4U/BC4S/BC5U/BC5S/DX10",
            10 => $"legacy channel count {n.Channels} (3 or 4 only)",
            11 => $"size {n.W}x{n.H}",
            12 => $"a cube map with {n.W}x{n.H} faces",
            13 => $"{n.ErrAvail} bytes after the header, level 0 needs {n.ErrDetail}",
            14 => $"{n.ErrAvail} bytes after the header, six faces need {n.ErrDetail}",
            _ => "invalid DDS header",
        };
        return false;
    }
}
