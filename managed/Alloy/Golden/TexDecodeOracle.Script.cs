using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using static CX.Alloy.TexLoadRead;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    /// <summary>The rows <see cref="TexDecodeOracle"/> compares: files made here, and what the decode makes of each.</summary>
    internal static List<string> DecodeRows() => new DecodeScript().Run();

    /// <summary>What a decode is asked for beside the file.</summary>
    [Flags]
    private enum Ask { None = 0, Cuts = 1, Env = 2, Data = 4, Punch = 8, NoMip = 16, Nearest = 32, Urgent = 64, Fast = 128, NwSync = 256 }

    private sealed class DecodeScript
    {
        private const uint Dxt1 = 827611204, Dxt3 = 861165636, Dxt5 = 894720068, Ati1 = 826889281, Ati2 = 843666497, Bc4U = 1429488450,
                           Bc4S = 1395934018, Bc5U = 1429553986, Bc5S = 1395999554, Dx10 = 808540228;
        private readonly List<string> _rows = [];
        private readonly StringBuilder _all = new();
        private uint _rng = 1;

        internal List<string> Run()
        {
            Dds(); LyingDds(); Tga(); LyingTga(); Sheets(); Ripples(); Plt(); LyingPlt(); Palettes(); Words(); CubeTargets(); Mips(); Encoder(); Packs(); Previews();
            return _rows;
        }

        private void Row(string of, string name, string what) => _rows.Add($"{of}\t{name}\t{what}");

        // ---- made content ----

        /// <summary>The next word of the generator (xorshift32), which <see cref="Seed"/> starts over.</summary>
        private uint Next() { _rng ^= _rng << 13; _rng ^= _rng >> 17; _rng ^= _rng << 5; return _rng; }

        private int Upto(int n) => (int)(Next() % (uint)n);

        private void Seed(uint s) => _rng = s * 2654435761u | 1u;

        private byte[] Noise(int n)
        {
            var b = new byte[n];
            for (int i = 0; i < n; i++) b[i] = (byte)(Next() >> 11);
            return b;
        }

        /// <summary>A picture with slopes, an edge and some noise. <paramref name="alpha"/>: 0 opaque, 1 holes, 2 graded,
        /// 3 holes with a few soft texels, 4 white under the holes.</summary>
        private byte[] Picture(int w, int h, int channels, int alpha)
        {
            var px = new byte[w * h * channels];
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                {
                    int at = (y * w + x) * channels, n = Upto(24);
                    bool hole = (x / 3 + y / 5) % 4 == 0;
                    for (int c = 0; c < channels; c++)
                        px[at + c] = (byte)(c switch { 0 => x * 200 / w + n, 1 => y * 200 / h + (x > w / 2 ? 40 : 0), 2 => (x ^ y) & 127, _ => 255 });
                    if (channels < 4 || alpha == 0) continue;
                    px[at + 3] = alpha switch { 2 => (byte)Next(), 3 when Upto(400) == 0 => (byte)120, _ => hole ? (byte)0 : (byte)255 };
                    if (alpha == 4 && hole) px[at] = px[at + 1] = px[at + 2] = 255;
                }
            return px;
        }

        private static int BlockOf(uint four, int dxgi = 0)
            => four is Dxt1 or Ati1 or Bc4U or Bc4S || (four == Dx10 && dxgi is >= 70 and <= 72 or >= 79 and <= 81) ? 8 : 16;

        private static int ChainOf(int w, int h, int block, int levels)
        {
            int n = 0;
            for (int l = 0; l < levels; l++) n += Math.Max(1, (Math.Max(1, w >> l) + 3) / 4) * Math.Max(1, (Math.Max(1, h >> l) + 3) / 4) * block;
            return n;
        }

        /// <summary>A Microsoft DDS of <paramref name="stored"/> levels whose header says <paramref name="said"/>. The blocks are
        /// noise; with <paramref name="alpha"/> the first bytes of each are a BC3 alpha block of that kind.</summary>
        internal byte[] Ms(uint four, int w, int h, int stored, int said, int dxgi = 0, int alpha = -1, int faces = 1)
        {
            int block = BlockOf(four, dxgi), head = four == Dx10 ? 148 : 128, body = ChainOf(w, h, block, stored) * faces;
            var f = new byte[head + body];
            Span<byte> s = f;
            void Put(Span<byte> to, int at, uint v) => BinaryPrimitives.WriteUInt32LittleEndian(to[at..], v);
            Put(s, 0, 542327876); Put(s, 4, 124); Put(s, 12, (uint)h); Put(s, 16, (uint)w); Put(s, 28, (uint)said); Put(s, 84, four);
            if (faces > 1 && four != Dx10) Put(s, 112, 65024);
            if (four == Dx10) { Put(s, 128, (uint)dxgi); Put(s, 132, 3); Put(s, 136, faces > 1 ? 4u : 0u); Put(s, 140, 1); }
            Fill(s[head..], block, alpha);
            return f;
        }

        private void Fill(Span<byte> body, int block, int alpha)
        {
            Noise(body.Length).CopyTo(body);
            if (alpha < 0 || block != 16) return;
            for (int at = 0, k = 0; at + 16 <= body.Length; at += 16, k++)
            {
                Span<byte> a = body.Slice(at, 8);
                a.Clear();
                a[0] = 255;
                a[1] = alpha == 2 ? (byte)100 : (byte)0;
                if (alpha == 0) a[1] = 255;
                else if (k % 3 == 0) for (int i = 2; i < 8; i++) a[i] = (byte)(i % 3 == 2 ? 73 : i % 3 == 0 ? 146 : 36);
            }
        }

        private byte[] Legacy(int w, int h, int channels, int stored, int level0, float mean, int alpha = -1)
        {
            int block = channels == 3 ? 8 : 16;
            var f = new byte[20 + ChainOf(w, h, block, stored)];
            BinaryPrimitives.WriteInt32LittleEndian(f, w);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(4), h);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(8), channels);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(12), level0);
            BinaryPrimitives.WriteSingleLittleEndian(f.AsSpan(16), mean);
            Fill(f.AsSpan(20), block, alpha);
            return f;
        }

        internal static byte[] TgaFile(int type, int w, int h, int bits, int desc, ReadOnlySpan<byte> body, int idLen = 0,
                                      int mapType = 0, int mapFirst = 0, int mapLen = 0, int mapBits = 0)
        {
            var f = new byte[18 + idLen + body.Length];
            f[0] = (byte)idLen; f[1] = (byte)mapType; f[2] = (byte)type;
            f[3] = (byte)mapFirst; f[4] = (byte)(mapFirst >> 8); f[5] = (byte)mapLen; f[6] = (byte)(mapLen >> 8); f[7] = (byte)mapBits;
            f[12] = (byte)w; f[13] = (byte)(w >> 8); f[14] = (byte)h; f[15] = (byte)(h >> 8); f[16] = (byte)bits; f[17] = (byte)desc;
            body.CopyTo(f.AsSpan(18 + idLen));
            return f;
        }

        /// <summary><paramref name="px"/> as run and literal packets of <paramref name="size"/>-byte texels, their lengths the
        /// generator's; a run repeats its first texel, so the picture is not the one that went in.</summary>
        private byte[] Rle(ReadOnlySpan<byte> px, int size)
        {
            var o = new List<byte>();
            for (int at = 0, n = px.Length / size; at < n;)
            {
                int take = Math.Min(1 + Upto(128), n - at);
                bool run = (Next() & 256) != 0;
                o.Add((byte)((run ? 128 : 0) | (take - 1)));
                foreach (byte b in px.Slice(at * size, (run ? 1 : take) * size)) o.Add(b);
                at += take;
            }
            return [.. o];
        }

        internal static byte[] PltFile(int w, int h, int layers, bool rle, ReadOnlySpan<byte> body)
        {
            var f = new byte[24 + body.Length];
            BinaryPrimitives.WriteUInt32LittleEndian(f, PltImage.Magic);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(PltImage.OffLayers), layers);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(PltImage.OffCompressed), rle ? 1 : 0);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(PltImage.OffWidth), w);
            BinaryPrimitives.WriteInt32LittleEndian(f.AsSpan(PltImage.OffHeight), h);
            body.CopyTo(f.AsSpan(24));
            return f;
        }

        private byte[] Pairs(int w, int h, int first, int layers)
        {
            byte[] px = Noise(w * h * 2);
            for (int i = 1; i < px.Length; i += 2) px[i] = (byte)(first + px[i] % layers);
            return px;
        }

        // ---- a decode, and what came of it ----

        internal static string Sum(ReadOnlySpan<byte> b) => Convert.ToHexStringLower(Sha256.HashData(b))[..16];

        private static string Sum<T>(T[] a) where T : unmanaged => Sum(MemoryMarshal.AsBytes(a.AsSpan()));

        private static byte[] Copied(byte* p, long n)
        {
            var b = new byte[n];
            Marshal.Copy((nint)p, b, 0, b.Length);
            return b;
        }

        private static string F(float v) => v.ToString("R", CultureInfo.InvariantCulture);

        internal static Job Asked(TexKind kind, ushort resType, Ask ask, string resref, string? txi)
        {
            var j = new Job { Slot = 5, Kind = kind, Resref = resref, Mip = true };
            j.Loc = new TexLocation((ask & Ask.NwSync) != 0 ? KindNwSync : (byte)2, 0, resref, 0, 0, 0, false, resType);
            if (txi != null)
            {
                ParseTxi(txi, out byte blend, out _, out j.GridX, out j.GridY, out j.Cycle, out j.Fps, out j.DataTexture);
                j.Punchthrough = blend == TxiBlendPunchthrough;
                ParseArturo(txi, out j.Arturo);
                j.EnvMap = TxiNamesEnvMap(txi);
            }
            j.Cuts = (ask & Ask.Cuts) != 0; j.EnvMap |= (ask & Ask.Env) != 0; j.DataTexture |= (ask & Ask.Data) != 0;
            j.Punchthrough |= (ask & Ask.Punch) != 0; j.Mip = (ask & Ask.NoMip) == 0; j.Nearest = (ask & Ask.Nearest) != 0;
            j.Urgent = (ask & Ask.Urgent) != 0; j.Fast = (ask & Ask.Fast) != 0;
            return j;
        }

        /// <summary>The job decoded as a worker decodes it: what a throw says is why there is no picture.</summary>
        private static string Decoded(Job j, byte[] file)
        {
            try { TexRegistry.Decode(j, file); }
            catch (Exception e) { j.Why = $"{e.GetType().Name}: {e.Message}"; }
            j.QueueBytes = QueueCharge(j);
            string s = Said(j);
            j.Seat = -1;
            Free(j);
            return s;
        }

        internal static void Free(Job j)
        {
            if (j.Data == null) return;
            if (j.Kind == TexKind.Plain && j.Compressed && !j.Tail && !j.NativeCompressed) DdsReader.FreePrepared(j.Data);
            else NativeMemory.Free(j.Data);
            j.Data = null;
        }

        private static string Said(Job j)
        {
            var s = new StringBuilder();
            if (j.Why != null) s.Append("refused: ").Append(j.Why);
            if (j.Data == null) return s.Append(j.Why == null ? "nothing" : "").ToString();
            if (j.Why != null) s.Append(", and holds ");
            long held = j.FullW > 0 && j.Pixels != null ? j.Pixels.LongLength : j.Bytes;
            s.Append(CultureInfo.InvariantCulture, $"{j.W}x{j.H} levels {j.Levels} channels {j.Channels} format {j.GlFmt} bytes {j.Bytes} of {held} charge {j.QueueBytes} {Sum(Copied(j.Data, held))}");
            void If(bool on, string what) { if (on) s.Append(' ').Append(what); }
            If(j.Compressed, "blocks"); If(j.NativeCompressed, "own"); If(j.Tail, "preview"); If(j.Chained, "chain"); If(j.GenMips, "genmips");
            s.Append(CultureInfo.InvariantCulture, $"; {j.Cov} {j.CovHoles}/{j.CovGraded}");
            If(j.PltLayers != 0, $"layers {j.PltLayers}");
            If(j.MeanOk, $"mean {F(j.Mean.X)} {F(j.Mean.Y)} {F(j.Mean.Z)}");
            If(j.Pixels != null, $"sheet {j.FullW} {Sum(j.Pixels ?? [])}");
            s.Append("; ").Append(j.CovWhy ?? "no note");
            return s.ToString();
        }

        /// <summary>One row over many decodes, each a file <paramref name="make"/> answers: how many held a picture, and a digest of
        /// what all of them said.</summary>
        private void Many(string of, string name, int n, Func<int, byte[]> make, TexKind kind, ushort type, Ask ask = Ask.None)
        {
            _all.Clear();
            int good = 0;
            for (int k = 0; k < n; k++)
            {
                string said = Decoded(Asked(kind, type, ask, "orc_many", null), make(k));
                if (!said.StartsWith("refused", StringComparison.Ordinal)) good++;
                _all.Append(said).Append('\n');
            }
            Row(of, name, $"{n} files, {good} decode, {Sum(Encoding.UTF8.GetBytes(_all.ToString()))}");
        }

        /// <summary><paramref name="good"/> with a few of its first <paramref name="head"/> bytes set to others.</summary>
        private byte[] Bent(byte[] good, int head)
        {
            var f = (byte[])good.Clone();
            for (int k = 1 + Upto(3); k > 0; k--) f[Upto(Math.Min(head, f.Length))] = (byte)(Next() % 5 switch { 0 => 0, 1 => 255, 2 => 1, _ => Next() >> 7 });
            return f;
        }

        // ---- DDS ----

        private static readonly (string Name, uint Four, int Dxgi)[] Formats =
        [
            ("DXT1", Dxt1, 0), ("DXT3", Dxt3, 0), ("DXT5", Dxt5, 0), ("ATI1", Ati1, 0), ("ATI2", Ati2, 0), ("BC4U", Bc4U, 0), ("BC4S", Bc4S, 0),
            ("BC5U", Bc5U, 0), ("BC5S", Bc5S, 0), ("BC1", Dx10, 71), ("BC1 sRGB", Dx10, 72), ("BC2", Dx10, 74), ("BC2 sRGB", Dx10, 75), ("BC3", Dx10, 77),
            ("BC3 sRGB", Dx10, 78), ("BC4 UNORM", Dx10, 80), ("BC4 SNORM", Dx10, 81), ("BC5 UNORM", Dx10, 83), ("BC5 SNORM", Dx10, 84),
            ("BC6H UF16", Dx10, 95), ("BC6H SF16", Dx10, 96), ("BC7", Dx10, 98), ("BC7 sRGB", Dx10, 99),
        ];

        private void Dds()
        {
            foreach ((string name, uint four, int dxgi) in Formats)
            {
                Seed(four + (uint)dxgi);
                foreach ((int w, int h, int stored, int said) in ((int, int, int, int)[])[(64, 64, 7, 7), (64, 64, 1, 1), (33, 17, 6, 6), (33, 17, 3, 3), (1, 1, 1, 0), (5, 3, 3, 3), (128, 4, 2, 99), (20, 36, 6, 1), (2, 64, 7, 0)])
                    Row("dds", $"{name} {w}x{h}, {stored} level(s) of a said {said}", Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, "orc", null), Ms(four, w, h, stored, said, dxgi)));
            }
            foreach (int alpha in (int[])[0, 1, 2])
                foreach ((string name, Ask ask) in ((string, Ask)[])[("plain", Ask.None), ("cuts", Ask.Cuts), ("cuts, punchthrough", Ask.Cuts | Ask.Punch), ("cuts, environment", Ask.Cuts | Ask.Env), ("cuts, data", Ask.Cuts | Ask.Data)])
                {
                    Seed(77);
                    Row("dds", $"BC3 alpha {alpha} {name}, whole chain", Decoded(Asked(TexKind.Plain, DdsResType, ask, "orc", null), Ms(Dxt5, 64, 32, 7, 7, alpha: alpha)));
                    Row("dds", $"BC3 alpha {alpha} {name}, three levels", Decoded(Asked(TexKind.Plain, DdsResType, ask, "orc", null), Ms(Dxt5, 40, 24, 3, 3, alpha: alpha)));
                }
            Seed(78);
            foreach (int channels in (int[])[3, 4])
                foreach ((int w, int h, int stored, int level0) in ((int, int, int, int)[])[(64, 64, 7, 2048), (32, 8, 1, 7), (12, 20, 2, -1), (1, 1, 1, 0)])
                    Row("dds", $"BioWare {channels} channels {w}x{h}, {stored} level(s), level 0 said to be {level0}",
                        Decoded(Asked(TexKind.Plain, DdsResType, Ask.Cuts, "orc", null), Legacy(w, h, channels, stored, level0, 0.25f)));
            Seed(79);
            foreach (string resref in (string[])["orc", "orc_n", "ORC_S", "orc_r", "orc_h", "orc_ao", "_n", "orc_nn"])
                Row("dds", $"companion {resref}, BC1 2048x512", Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, resref, null), Ms(Dxt1, 2048, 512, 12, 12)));
            foreach ((string name, uint four, int dxgi) in Formats)
                Row("dds", $"companion {name} 1100x1030, marked data", Decoded(Asked(TexKind.Plain, DdsResType, Ask.Data, "orc", null), Ms(four, 1100, 1030, 3, 3, dxgi)));
            Row("dds", "companion of one level stays whole", Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, "orc_n", null), Ms(Dxt5, 1028, 64, 1, 1)));
            Row("dds", "companion with too few levels stays whole", Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, "orc_n", null), Ms(Dxt5, 4096, 64, 2, 2)));
            Row("dds", "companion BC4 needs no name", Decoded(Asked(TexKind.Plain, DdsResType, Ask.Cuts, "orc", null), Ms(Ati1, 1028, 64, 4, 4)));
            Seed(80);
            foreach ((string name, Ask ask) in ((string, Ask)[])[("fast", Ask.Fast), ("fast from the server's store", Ask.Fast | Ask.NwSync), ("fast, cuts", Ask.Fast | Ask.Cuts)])
                foreach ((int w, int h, int stored) in ((int, int, int)[])[(256, 128, 9), (64, 64, 7), (256, 128, 2), (65, 65, 2)])
                    Row("dds", $"{name} DXT5 {w}x{h} of {stored}", Decoded(Asked(TexKind.Plain, DdsResType, ask, "orc", null), Ms(Dxt5, w, h, stored, stored)));
            Row("dds", "fast, a grid", Decoded(Asked(TexKind.Plain, DdsResType, Ask.Fast, "orc", "proceduretype cycle\nnumx 2\nnumy 2\n"), Ms(Dxt5, 256, 128, 9, 9)));
        }

        private void LyingDds()
        {
            Seed(90);
            string One(byte[] f) => Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, "orc", null), f);
            byte[] Set(byte[] f, int at, uint v) { BinaryPrimitives.WriteUInt32LittleEndian(f.AsSpan(at), v); return f; }
            byte[] ms = Ms(Dxt5, 16, 16, 5, 5), dx = Ms(Dx10, 16, 16, 5, 5, 98), old = Legacy(16, 16, 4, 5, 256, 1f);
            Row("dds refused", "nothing", One([]));
            Row("dds refused", "a volume", One(Set((byte[])ms.Clone(), 112, 2097152)));
            Row("dds refused", "a cube with some faces", One(Set((byte[])ms.Clone(), 112, 1536)));
            Row("dds refused", "a cube", One(Ms(Dxt5, 16, 16, 5, 5, faces: 6)));
            Row("dds refused", "a DX10 cube", One(Ms(Dx10, 16, 16, 5, 5, 98, faces: 6)));
            Row("dds refused", "a cube of oblong faces", One(Ms(Dxt5, 16, 8, 1, 1, faces: 6)));
            Row("dds refused", "a cube cut short", One(Ms(Dxt5, 16, 16, 5, 5, faces: 6)[..700]));
            Row("dds refused", "an RGBA8 DXGI format", One(Set((byte[])dx.Clone(), 128, 28)));
            Row("dds refused", "a one-dimensional resource", One(Set((byte[])dx.Clone(), 132, 2)));
            Row("dds refused", "an array", One(Set((byte[])dx.Clone(), 140, 3)));
            Row("dds refused", "FourCC DXT2", One(Set((byte[])ms.Clone(), 84, 844388420)));
            Row("dds refused", "no FourCC", One(Set((byte[])ms.Clone(), 84, 0)));
            Row("dds refused", "two channels", One(Set((byte[])old.Clone(), 8, 2)));
            foreach (uint side in (uint[])[0, 16384, 16385, 65536, 2147483647, 4294967295])
            {
                Row("dds refused", $"a width of {side}", One(Set((byte[])ms.Clone(), 16, side)));
                Row("dds refused", $"a height of {side}", One(Set((byte[])old.Clone(), 4, side)));
            }
            foreach ((string name, byte[] f) in ((string, byte[])[])[("Microsoft", ms), ("DX10", dx), ("BioWare", old)])
            {
                Many("dds bent", $"{name}, cut at every length", f.Length, k => f[..k], TexKind.Plain, DdsResType);
                Many("dds bent", $"{name}, a header with other bytes", 1500, _ => Bent(f, name == "Microsoft" ? 128 : name == "DX10" ? 148 : 20), TexKind.Plain, DdsResType, Ask.Cuts);
            }
            byte[] wide = Ms(Dxt5, 256, 128, 9, 9);
            Many("dds bent", "a preview, cut at every 89th byte", wide.Length / 89, k => wide[..(k * 89)], TexKind.Plain, DdsResType, Ask.Fast);
            Many("dds bent", "a preview, a header with other bytes", 1500, _ => Bent(wide, 128), TexKind.Plain, DdsResType, Ask.Fast);
        }

        // ---- TGA ----

        private void Tga()
        {
            foreach (int alpha in (int[])[0, 1, 2, 3, 4])
                foreach ((string name, Ask ask, string resref) in ((string, Ask, string)[])[("plain", Ask.None, "orc"), ("cuts", Ask.Cuts, "orc"), ("cuts, punchthrough", Ask.Cuts | Ask.Punch, "orc"),
                             ("environment", Ask.Env, "orc"), ("cuts, environment", Ask.Cuts | Ask.Env, "orc"), ("cuts, data", Ask.Cuts | Ask.Data, "orc"), ("no mips", Ask.NoMip, "orc"), ("cuts, no mips", Ask.Cuts | Ask.NoMip, "orc"),
                             ("nearest", Ask.Nearest, "orc"), ("urgent", Ask.Urgent, "orc"), ("a normal map", Ask.None, "orc_N"), ("fast", Ask.Fast, "orc")])
                {
                    Seed(100u + (uint)alpha);
                    Row("tga", $"64x128 RGBA alpha {alpha}, {name}", Decoded(Asked(TexKind.Plain, TgaResType, ask, resref, null), TgaFile(2, 64, 128, 32, 8, Picture(64, 128, 4, alpha))));
                }
            Seed(110);
            foreach ((int w, int h) in ((int, int)[])[(64, 64), (128, 64), (66, 64), (64, 70), (60, 64), (32, 256), (1, 1), (5, 3), (1, 64), (64, 1), (100, 68)])
                foreach (int channels in (int[])[1, 3, 4])
                    foreach (Ask ask in (Ask[])[Ask.None, Ask.Cuts])
                        Row("tga", $"{w}x{h} of {channels}{(ask == Ask.Cuts ? ", cuts" : "")}",
                            Decoded(Asked(TexKind.Plain, TgaResType, ask, "orc", null), TgaFile(channels == 1 ? 3 : 2, w, h, channels * 8, 0, Picture(w, h, channels, 1))));
            Seed(111);
            foreach (int type in (int[])[0, 1, 2, 3, 4, 9, 10, 11, 32])
                foreach (int bits in (int[])[0, 1, 8, 15, 16, 24, 32, 64])
                {
                    int size = (bits + 7) / 8;
                    byte[] px = Noise(24 * 10 * Math.Max(size, 1));
                    ReadOnlySpan<byte> body = type >= 9 && size > 0 ? Rle(px, size) : px;
                    Row("tga", $"type {type} at {bits} bits, 24x10", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), TgaFile(type, 24, 10, bits, 0, body)));
                }
            foreach (int desc in (int[])[0, 8, 16, 32, 40, 48])
            {
                Seed(112);
                Row("tga", $"an image id of 7 bytes, descriptor {desc}", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), TgaFile(2, 9, 7, 32, desc, Picture(9, 7, 4, 2), idLen: 7)));
                Row("tga", $"runs, descriptor {desc}", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), TgaFile(10, 65, 33, 32, desc, Rle(Picture(65, 33, 4, 2), 4))));
            }
            foreach (int mapBits in (int[])[15, 16, 24, 32])
                foreach (int type in (int[])[1, 9])
                {
                    Seed(113);
                    byte[] map = Noise(40 * ((mapBits + 7) / 8)), idx = Noise(12 * 6);
                    for (int i = 0; i < idx.Length; i++) idx[i] = (byte)(2 + idx[i] % 40);
                    byte[] f = TgaFile(type, 12, 6, 8, 0, [.. map, .. type == 9 ? Rle(idx, 1) : idx], mapType: 1, mapFirst: 2, mapLen: 40, mapBits: mapBits);
                    Row("tga", $"colour map of {mapBits} bits, type {type}, as a registry texture", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), f));
                    Row("tga", $"colour map of {mapBits} bits, type {type}, expanded", Raw(f));
                    f[18 + map.Length + 1] = 200;
                    Row("tga", $"colour map of {mapBits} bits, type {type}, an index past it", Raw(f));
                }
            Seed(114);
            Row("tga", "grey runs, expanded", Raw(TgaFile(11, 31, 5, 8, 0, Rle(Noise(31 * 5), 1))));
        }

        /// <summary>The reader's own parse and decode, for the shapes the registry leaves to the engine.</summary>
        private static string Raw(byte[] f)
        {
            RasterReader.Verdict v = RasterReader.ParseTga(f, out RasterReader.Tga t, out string? why);
            if (v != RasterReader.Verdict.Pixels) return $"{v}: {why}";
            var px = new byte[t.Bytes];
            bool ok = RasterReader.DecodeTga(f, in t, px);
            return $"{v} {t.W}x{t.H} of {t.Px}{(ok ? "" : ", not decoded")} {Sum(px)}";
        }

        private void LyingTga()
        {
            Seed(120);
            byte[] raw = TgaFile(2, 8, 8, 32, 0, Picture(8, 8, 4, 2)), runs = TgaFile(10, 24, 8, 24, 0, Rle(Picture(24, 8, 3, 0), 3), idLen: 3), grey = TgaFile(3, 9, 9, 8, 0, Noise(81));
            byte[] mapped = TgaFile(1, 8, 8, 8, 0, [.. Noise(96), .. new byte[64]], mapType: 1, mapLen: 32, mapBits: 24);
            foreach ((string name, byte[] f) in ((string, byte[])[])[("plain", raw), ("runs", runs), ("grey", grey), ("mapped", mapped)])
            {
                Many("tga bent", $"{name}, cut at every length", f.Length, k => f[..k], TexKind.Plain, TgaResType);
                Many("tga bent", $"{name}, a header with other bytes", 1500, _ => Bent(f, 18), TexKind.Plain, TgaResType, Ask.Cuts);
                if (f == runs) Many("tga bent", $"{name}, a body with other bytes", 600, _ => Bent(f, f.Length), TexKind.Plain, TgaResType);
            }
            foreach ((int w, int h) in ((int, int)[])[(0, 0), (0, 8), (8, 0), (65535, 65535), (32768, 32768), (65535, 1)])
            {
                Row("tga refused", $"a side of {w}x{h}, plain", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), TgaFile(2, w, h, 32, 0, Noise(64))));
                Row("tga refused", $"a side of {w}x{h}, runs", Decoded(Asked(TexKind.Plain, TgaResType, Ask.None, "orc", null), TgaFile(10, w, h, 32, 0, Noise(64))));
            }
        }

        // ---- grids and ripples ----

        private void Sheets()
        {
            foreach ((string name, string txi) in ((string, string)[])[("4x2 running", "proceduretype cycle\nnumx 4\nnumy 2\nfps 12\n"), ("3x5 standing", "numx 3\nnumy 5\n"), ("past the sides", "numx 200\nnumy 1\n"), ("one cell", "numx 1\nnumy 1\nproceduretype cycle\n")])
                foreach (int channels in (int[])[1, 3, 4])
                {
                    Seed(130);
                    Row("sheet", $"{name}, 64x64 of {channels}", Decoded(Asked(TexKind.Plain, TgaResType, Ask.Cuts, "orc", txi), TgaFile(channels == 1 ? 3 : 2, 64, 64, channels * 8, 0, Picture(64, 64, channels, 1))));
                    Row("sheet", $"{name}, 64x64 of {channels}, kind not known", Decoded(Asked(TexKind.Auto, TgaResType, Ask.None, "orc", txi), TgaFile(channels == 1 ? 3 : 2, 64, 64, channels * 8, 0, Picture(64, 64, channels, 1))));
                }
            Seed(131);
            Row("sheet", "4x2 of blocks", Decoded(Asked(TexKind.Plain, DdsResType, Ask.None, "orc", "numx 4\nnumy 2\n"), Ms(Dxt5, 64, 64, 7, 7)));
        }

        private void Ripples()
        {
            foreach ((string name, string txi) in ((string, string)[])[
                         ("shipped water", "proceduretype arturo\ndistort 1\narturowidth 32\narturoheight 32\ndistortionamplitude 6\nspeed 20\n"),
                         ("straight", "proceduretype arturo\ndistort 1\ndistortangle 0\ndistortionamplitude 9.5\narturowidth 7\narturoheight 20\n"),
                         ("a huge grid", "proceduretype arturo\ndistort 1\narturowidth 9999\narturoheight -3\n"),
                         ("no distort", "proceduretype arturo\n"), ("with a grid", "proceduretype arturo\ndistort 1\nnumx 2\nnumy 2\n")])
                foreach ((int w, int h, int channels) in ((int, int, int)[])[(32, 64, 1), (32, 64, 3), (64, 64, 4), (48, 64, 4)])
                {
                    Seed(140);
                    Job j = Asked(TexKind.Plain, TgaResType, Ask.None, "orc", txi);
                    TexRegistry.Decode(j, TgaFile(channels == 1 ? 3 : 2, w, h, channels * 8, 0, Picture(w, h, channels, 2)));
                    j.QueueBytes = QueueCharge(j);
                    string at = $"{name}, {w}x{h} of {channels}";
                    Row("ripple", at, Said(j));
                    if (j.Ripple is { } r)
                    {
                        Row("ripple", $"{at}, laid", Ripple(r));
                        r.Phase = 0.25f; r.Warp();
                        Row("ripple", $"{at}, warped at a quarter", Ripple(r));
                        for (int k = 0; k < 50; k++) r.Wave();
                        r.Phase = 0.8125f; r.Warp();
                        Row("ripple", $"{at}, warped after fifty waves", Ripple(r));
                    }
                    Free(j);
                }
        }

        /// <summary>The heights go in to a hundredth, so a sine that rounds its last bit the other way is the same ripple.</summary>
        private static string Ripple(Arturo r)
        {
            static string Heights(float[] of)
            {
                var n = new int[of.Length];
                for (int i = 0; i < n.Length; i++) n[i] = (int)MathF.Round(of[i] * 100f);
                return Sum(n);
            }
            return $"{r.W}x{r.H} of {r.Px} grid {r.Aw}x{r.Ah} speed {F(r.Speed)} sub {r.Sub} mip {r.Mip} rng {r.Rng} heights {Heights(r.Cur)} before {Heights(r.Prev)} offsets {Sum(r.Dx)} {Sum(r.Dy)} source {Sum(r.Src)} out {Sum(r.Out)}";
        }

        // ---- PLT ----

        private void Plt()
        {
            string One(byte[] f, Ask ask = Ask.None)
            {
                (long files, long pixels) = (PltImage.FilesOverLayers, PltImage.PixelsOverLayers);
                string s = Decoded(Asked(TexKind.Plt, PltResType, ask, "orc", null), f);
                s += $"; over {PltImage.FilesOverLayers - files}/{PltImage.PixelsOverLayers - pixels}";
                (PltImage.FilesOverLayers, PltImage.PixelsOverLayers) = (files, pixels);
                return s;
            }
            for (int layer = 0; layer < 12; layer++)
            {
                Seed(150);
                Row("plt", $"64x32, layer {layer} alone", One(PltFile(64, 32, 10, false, Pairs(64, 32, layer, 1))));
            }
            Seed(151);
            foreach ((int w, int h) in ((int, int)[])[(1, 1), (5, 3), (128, 256), (7, 64), (100, 1)])
            {
                byte[] px = Pairs(w, h, 0, 10);
                Row("plt", $"{w}x{h}, every layer", One(PltFile(w, h, 10, false, px)));
                Row("plt", $"{w}x{h}, every layer, runs", One(PltFile(w, h, 10, true, Rle(px, 1)), Ask.Cuts | Ask.Fast));
            }
            Row("plt", "32 layers", One(PltFile(16, 16, 32, false, Pairs(16, 16, 0, 32))));
            Row("plt", "more bytes than pixels", One(PltFile(4, 4, 10, false, Pairs(8, 8, 0, 10))));
        }

        private void LyingPlt()
        {
            Seed(160);
            byte[] raw = PltFile(8, 8, 10, false, Pairs(8, 8, 0, 10)), runs = PltFile(24, 8, 10, true, Rle(Pairs(24, 8, 0, 10), 1));
            foreach ((string name, byte[] f) in ((string, byte[])[])[("plain", raw), ("runs", runs)])
            {
                Many("plt bent", $"{name}, cut at every length", f.Length, k => f[..k], TexKind.Plt, PltResType);
                Many("plt bent", $"{name}, a header with other bytes", 1500, _ => Bent(f, 24), TexKind.Plt, PltResType);
                Many("plt bent", $"{name}, a body with other bytes", 600, _ => Bent(f, f.Length), TexKind.Plt, PltResType);
            }
            string One(byte[] f) => Decoded(Asked(TexKind.Plt, PltResType, Ask.None, "orc", null), f);
            foreach ((int w, int h, int layers) in ((int, int, int)[])[(0, 8, 10), (8, -1, 10), (8193, 8, 10), (8192, 8192, 10), (8, 8, 0), (8, 8, 33), (8, 8, -1)])
            {
                Row("plt refused", $"{w}x{h} of {layers} layers", One(PltFile(w, h, layers, false, Noise(16))));
                Row("plt refused", $"{w}x{h} of {layers} layers, runs", One(PltFile(w, h, layers, true, Noise(16))));
            }
            byte[] other = (byte[])raw.Clone();
            other[0] ^= 1;
            Row("plt refused", "another magic", One(other));
        }

        private void Palettes()
        {
            var master = new byte[PltPalettes.Height * PltPalettes.RowBytes];
            Seed(170);
            foreach ((int slot, int w, int h) in ((int, int, int)[])[(0, 256, 176), (1, 256, 256), (2, 256, 300), (3, 100, 176), (4, 300, 176), (5, 256, 1), (6, 256, 176), (7, 256, 176), (-1, 256, 176), (2, 0, 0)])
            {
                PltPalettes.Compose(master, slot, Noise(w * h * 4), w, h);
                Row("palette", $"{w}x{h} into slot {slot}", Sum(master));
            }
            PltPalettes.Compose(master, 0, Noise(100), 256, 176);
            Row("palette", "bytes short of the size said", Sum(master));
            byte[] row = new byte[PltPalettes.RowBytes];
            foreach (int a in (int[])[0, 51, 52, 128, 252, 253, 255])
            {
                for (int i = 3; i < row.Length; i += 4) row[i] = 255;
                row[803] = (byte)a;
                Row("palette", $"a row with one alpha of {a}", PltPalettes.GradedRow(row) ? "graded" : "not graded");
            }
            Row("palette", "a short row", PltPalettes.GradedRow(row.AsSpan(0, 9)) ? "graded" : "not graded");
            var rows = new ushort[PltImage.Layers];
            for (int i = 0; i < rows.Length; i++) rows[i] = (ushort)(i * 170);
            for (int layer = 0; layer < 12; layer++)
            {
                var o = new uint[256];
                for (int i = 0; i < 256; i++) o[i] = PltImage.Resolve(master, rows, (byte)i, (byte)layer);
                Row("palette", $"layer {layer} resolved", Sum(o));
            }
            int[] fifteen = new int[10];
            for (int i = 0; i < 10; i++) fifteen[i] = i * 150;
            var all = new uint[64 * 32];
            RasterReader.DecodePlt(Pairs(64, 32, 0, 10), master, fifteen, all);
            Row("palette", "the engine's composite over ten layers", Sum(all));
        }

        // ---- txi ----

        private static string Txi(string? txi)
        {
            ParseTxi(txi, out byte blend, out bool decal, out int nx, out int ny, out bool cycle, out float fps, out bool data);
            ParseArturo(txi, out ArturoTxi a);
            bool c0 = false, n0 = false, m0 = true, c1 = true, n1 = true, m1 = false;
            TxiSamplerWords(txi, ref c0, ref n0, ref m0);
            TxiSamplerWords(txi, ref c1, ref n1, ref m1);
            return $"blend {blend} decal {decal} grid {nx}x{ny} cycle {cycle} fps {F(fps)} data {data}; arturo {a.On} {a.GridW}x{a.GridH} distort {a.Distort} angle {a.Angle} amplitude {F(a.Amplitude)} speed {F(a.Speed)}"
                 + $" procedural {TxiIsProcedural(a, nx, ny)}; sampler {c0} {n0} {m0} over {c1} {n1} {m1}; bumpy {TxiBumpyShinyTarget(txi) ?? "none"} env {TxiNamesEnvMap(txi)} cube {TxiIsCubeMap(txi)}";
        }

        private void Words()
        {
            Row("txi", "none", Txi(null));
            foreach (string txi in (string[])["", "\n", "cube 1", "cube true", "cube TRUE ", "cube 01", "cube 1\ncube 0", "cube 1\ncube yes", "cube", "Cube\t1\textra",
                         "bumpyshinytexture ttr01__env", "bumpyshinytexture NULL", "bumpyshinytexture null", "#bumpyshinytexture x", "bumpyshinytexture a\nbumpyshinytexture b", "bumpyshinytexture a\nbumpyshinytexture  ", "  BUMPYSHINYTEXTURE \t x y",
                         "envmaptexture tm_coinbase01", "envmaptexture NULL", "envmaptexture a\nenvmaptexture null", "clamp 1", "clamp 2", "clamp 4", "clamp -1", "clamp 3 x", "clamp +3", "clamp 1.0", "filter 0", "filter 1", "filter 0\nfilter x",
                         "mipmap 0", "mipmap 1", "MipMap 0\r\nFILTER 0\r\nClamp 3\r\n", "data 1", "data 1 0", "data -1", "decal 1", "decal 2147483648", "blending additive", "blending ADDITIVE", "blending punchthrough", "blending additive\nblending default",
                         "numx 4\nnumy 4", "numx 0\nnumy 4", "numx 64\nnumy 64", "numx 65536\nnumy 65536", "numx +2\nnumy 2", "proceduretype cycle\nfps 8", "proceduretype cycle\nfps -5", "proceduretype cycle\nfps nan", "proceduretype cycle\nfps 1e3", "proceduretype cycle\nfps ,5",
                         "proceduretype cycle\nfps inf", "proceduretype cycle\nfps 1e99", "proceduretype cycle\nfps .5", "proceduretype cycle\nfps 5.", "proceduretype CYCLE\nfps 8", "fps 3\nproceduretype cycle", "proceduretype cycle\nproceduretype arturo\nfps 7",
                         "proceduretype arturo\ndistort 1\ndistortionamplitude 6\nspeed 20\narturowidth 32\narturoheight 32", "proceduretype arturo\ndistortangle 0\ndistort 2", "proceduretype arturo\nproceduretype arturo\nspeed 2", "proceduretype arturo\nspeed x\ndistortionamplitude",
                         "proceduretype arturo\narturowidth 0\narturoheight -1", "\u00a0data 1", "data\u00a01", "clamp\u00a01", "blending additive\u2003", "data 1\u0085clamp 1", "data 1\rclamp 1", "\ufeffdata 1", "clamp \u0661", "data\v1", "clamp 1\0", "data 1\0"])
                Row("txi", $"\"{Shown(txi)}\"", Txi(txi));
            Seed(180);
            string[] keys = ["cube", "bumpyshinytexture", "envmaptexture", "clamp", "filter", "mipmap", "data", "decal", "blending", "numx", "numy", "proceduretype", "fps", "distort", "distortangle", "distortionamplitude", "speed", "arturowidth", "arturoheight", "#clamp", "", "bumpmaptexture"];
            string[] values = ["0", "1", "2", "3", "-1", "+1", "1.5", "true", "FALSE", "NULL", "null", "cycle", "arturo", "random", "additive", "punchthrough", "default", "tex_a", "", " ", "1e2", "99999999999", "0x1", "4 5", "nan"];
            string[] gaps = [" ", "\t", "  ", " \t ", ""], ends = ["\n", "\r\n", "\r", "\n\n", " \n"];
            for (int row = 0; row < 8; row++)
            {
                _all.Clear();
                for (int k = 0; k < 1000; k++)
                {
                    var s = new StringBuilder();
                    for (int line = 1 + Upto(7); line > 0; line--)
                    {
                        string key = keys[Upto(keys.Length)];
                        s.Append(gaps[Upto(5)]).Append(Upto(3) == 0 ? key.ToUpperInvariant() : key).Append(gaps[Upto(5)]).Append(values[Upto(values.Length)]).Append(ends[Upto(5)]);
                    }
                    _all.Append(Txi(s.ToString())).Append('\n');
                }
                Row("txi", $"a thousand made texts, {row}", Sum(Encoding.UTF8.GetBytes(_all.ToString())));
            }
        }

        private static string Shown(string s)
        {
            var o = new StringBuilder();
            foreach (char c in s)
                if (c == '\n') o.Append("\\n");
                else if (c is < ' ' or > '~') o.Append(CultureInfo.InvariantCulture, $"<{(int)c}>");
                else o.Append(c);
            return o.ToString();
        }

        private void CubeTargets()
        {
            StandInRead? was = ResourceStandIn;
            int reads = 0;
            string state = "cube 1";
            ResourceStandIn = (string resref, ushort type, out string? why) =>
            {
                reads++;
                why = state == "locked" ? "the store is locked" : null;
                return state is "locked" or "absent" ? null : Encoding.ASCII.GetBytes(state);
            };
            try
            {
                string Ask(string? name) { int before = reads; bool cube = IsCubeMapTarget(name); return $"{(cube ? "a cube" : "no cube")}, {reads - before} read(s)"; }
                Row("target", "no name", $"{Ask(null)}; {Ask("")}");
                Row("target", "a cube, asked again, and in capitals", $"{Ask("orc_a")}; {Ask("orc_a")}; {Ask("ORC_A")}");
                state = "locked";
                Row("target", "a locked store is asked again", $"{Ask("orc_b")}; {Ask("orc_b")}");
                state = "absent";
                Row("target", "no such file is remembered", $"{Ask("orc_b")}; {Ask("orc_b")}");
                state = "cube 0";
                Row("target", "a flat map is remembered", $"{Ask("orc_c")}; {Ask("orc_c")}; {Ask("orc_a")}");
            }
            finally { ResourceStandIn = was; }
        }

        // ---- the steps by themselves ----

        private static string Taken(byte* p, long n)
        {
            if (p == null) return $"none, {n}";
            string s = $"{n} {Sum(Copied(p, n))}";
            NativeMemory.Free(p);
            return s;
        }

        private void Mips()
        {
            Seed(190);
            foreach ((int w, int h) in ((int, int)[])[(1, 1), (2, 1), (3, 3), (64, 64), (17, 40), (1, 33), (128, 8)])
                foreach (int alpha in (int[])[0, 1, 2, 3])
                {
                    byte[] px = Picture(w, h, 4, alpha);
                    Row("mips", $"box {w}x{h} alpha {alpha}", Taken(MipChain.BoxChainNative(px, w, h, 4, out long n), n));
                    Row("mips", $"covered {w}x{h} alpha {alpha}", Taken(MipChain.RasterNative(px, w, h, out n), n));
                    Row("mips", $"covered {w}x{h} alpha {alpha}, punchthrough", Taken(MipChain.RasterNative(px, w, h, out n, forceCoverage: true), n));
                    byte[] grey = Noise(w * h);
                    if (alpha == 0) Row("mips", $"box {w}x{h} grey", Taken(MipChain.BoxChainNative(grey, w, h, 1, out n), n));
                    byte[] whole = new byte[TexScan.ChainBytes(w, h, true)];
                    px.CopyTo(whole.AsSpan());
                    int* lw = stackalloc int[16], lh = stackalloc int[16];
                    long* off = stackalloc long[16];
                    int levels = TexScan.Chain(w, h, true, 16, lw, lh, off, out long total);
                    fixed (byte* p = whole) TexScan.BuildMips(p, levels, lw, lh, off);
                    Row("mips", $"weighed by alpha {w}x{h} alpha {alpha}", $"{levels} levels, {total} {Sum(whole)}");
                }
            Row("mips", "three channels, a short sheet, no side", $"{Taken(MipChain.BoxChainNative(Noise(48), 4, 4, 3, out long b), b)}; {Taken(MipChain.BoxChainNative(Noise(63), 4, 4, 4, out b), b)}; {Taken(MipChain.BoxChainNative(Noise(64), 0, 4, 4, out b), b)}");
        }

        private void Encoder()
        {
            Seed(200);
            foreach ((int w, int h) in ((int, int)[])[(4, 4), (1, 1), (5, 5), (64, 64), (30, 7), (2, 128)])
                foreach (int alpha in (int[])[0, 1, 2, 3, 4])
                    foreach (bool bc3 in (bool[])[false, true])
                    {
                        byte[] px = Picture(w, h, 4, alpha), o = new byte[BcnEncode.LevelSize(w, h, bc3)];
                        BcnEncode.EncodeLevel(px, w, h, bc3, o);
                        Row("encoder", $"{(bc3 ? "BC3" : "BC1")} {w}x{h} alpha {alpha}", $"{o.Length} {Sum(o)}");
                    }
            foreach (bool bc3 in (bool[])[false, true])
            {
                byte[] o = new byte[BcnEncode.LevelSize(256, 256, bc3)];
                BcnEncode.EncodeLevel(Noise(256 * 256 * 4), 256, 256, bc3, o);
                Row("encoder", $"{(bc3 ? "BC3" : "BC1")} of noise", Sum(o));
            }
        }

        private void Packs()
        {
            foreach (int channels in (int[])[0, 1, 2, 3, 4, 5])
                foreach (bool nibbles in (bool[])[false, true])
                    foreach ((int x, int y, int w, int h) in ((int, int, int, int)[])[(0, 0, 16, 12), (5, 3, 7, 4), (12, 8, 8, 8), (0, 0, 0, 0)])
                    {
                        Seed(210);
                        byte[] sheet = Noise(32 * 24 * 4);
                        byte[] o;
                        CX.Rhi.Format f;
                        fixed (byte* p = sheet) o = VkTextures.Pack(p, 16, x, y, w, h, channels, nibbles, out f);
                        Row("pack", $"{w}x{h} at {x},{y} of {channels}{(nibbles ? " nibbles" : "")}", $"{f} {o.Length} {Sum(o)}");
                    }
        }

        /// <summary>The preview read through a window of the file: the same picture as from the whole of it.</summary>
        private void Previews()
        {
            Seed(220);
            foreach ((string name, uint four, int dxgi) in Formats)
            {
                byte[] f = Ms(four, 256, 200, 9, 9, dxgi);
                bool window = DdsReader.PreviewWindow(f.AsSpan(0, DdsReader.Dx10Header), f.Length, PreviewSide, out DdsReader.Info info, out int origin, out int size);
                Job j = Asked(TexKind.Plain, DdsResType, Ask.Fast, "orc", null);
                bool copied = window && CopyTail(j, f.AsSpan(origin, size), info, origin);
                Row("preview", $"{name} through a window", $"{window} at {origin} of {size}, {copied}: {Said(j)}");
                Free(j);
            }
        }
    }
}
