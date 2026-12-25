using System;
using System.Buffers.Binary;
using System.Collections.Generic;

namespace CX.Alloy;

internal static partial class MdlOracle
{
    /// <summary>A compiled <c>.mdl</c> written by hand: a model block and a raw block that grow, and words poked into them at the
    /// offsets the FILE states them at. Every word of a node nobody pokes holds a number of its own, so a field read from the
    /// wrong place reads another value. Offsets are the format's, written out here and not taken from the reader.</summary>
    private sealed class Compiled
    {
        internal const int Header = 0xe8, NodeBytes = 0x2ac;   // not-an-offset: where the made file puts its blocks
        internal readonly List<byte> Model = [.. new byte[Header]], Raw = [];
        internal int Root;
        /// <summary>What the file claims of the root node and of the two blocks' sizes; null for the truth.</summary>
        internal int? RootAt, ModelSize, RawSize;

        internal Compiled(string name = "CX_Made", string super = "null")
        {
            Text(0x08, name); Int(0x4c, 77); Model[0x6c] = 2; Model[0x72] = 4; Model[0x73] = 1;
            Floats(0x88, -1f, -2f, -3f, 4f, 5f, 6f, 9.5f, 0.75f);
            Text(0xa8, super);
        }

        internal int Room(int bytes)
        {
            while (Model.Count % 4 != 0) Model.Add(0);
            int at = Model.Count;
            Model.AddRange(new byte[bytes]);
            return at;
        }

        internal Compiled Int(int at, int v) { Span<byte> b = stackalloc byte[4]; BinaryPrimitives.WriteInt32LittleEndian(b, v); for (int i = 0; i < 4; i++) Model[at + i] = b[i]; return this; }
        internal Compiled Short(int at, int v) { Model[at] = (byte)v; Model[at + 1] = (byte)(v >> 8); return this; }
        internal Compiled Flt(int at, float v) => Int(at, BitConverter.SingleToInt32Bits(v));
        internal Compiled Floats(int at, params ReadOnlySpan<float> v) { for (int i = 0; i < v.Length; i++) Flt(at + i * 4, v[i]); return this; }
        internal Compiled Text(int at, string s, bool end = true) { for (int i = 0; i < s.Length; i++) Model[at + i] = (byte)s[i]; if (end) Model[at + s.Length] = 0; return this; }

        internal int Ints(params ReadOnlySpan<int> v) { int at = Room(v.Length * 4); for (int i = 0; i < v.Length; i++) Int(at + i * 4, v[i]); return at; }
        internal int Flts(params ReadOnlySpan<float> v) { int at = Room(v.Length * 4); Floats(at, v); return at; }
        internal int Shorts(params ReadOnlySpan<int> v) { int at = Room(v.Length * 2); for (int i = 0; i < v.Length; i++) Short(at + i * 2, v[i]); return at; }

        internal int RawFlts(params ReadOnlySpan<float> v)
        {
            int at = Raw.Count;
            Span<byte> b = stackalloc byte[4];
            foreach (float f in v) { BinaryPrimitives.WriteSingleLittleEndian(b, f); Raw.AddRange(b); }
            return at;
        }

        internal int RawShorts(params ReadOnlySpan<int> v)
        {
            int at = Raw.Count;
            foreach (int s in v) { Raw.Add((byte)s); Raw.Add((byte)(s >> 8)); }
            return at;
        }

        /// <summary>A node of <paramref name="type"/>, its payload words painted; the first one made is the root.</summary>
        internal int Node(int type, string name, bool paint = true)
        {
            int at = Room(NodeBytes);
            if (paint) for (int o = 0x70; o < NodeBytes; o += 4) Int(at + o, o * 5 + 1);
            Int(at + 0x18, 0).Int(at + 0x1c, 100 + at % 97).Text(at + 0x20, name).Int(at + 0x6c, type);
            if (Root == 0) Root = at;
            if ((type & 0x20) != 0) Bare(at);
            if (type is 0x221) Int(at + 0x270, 0);
            if ((type & 3) == 3) foreach (int o in (int[])[0x80, 0x84, 0x8c, 0x90, 0x98, 0x9c, 0xa4, 0xa8]) Int(at + o, 0);
            return at;
        }

        /// <summary>A mesh node's pointers and counts cleared, and its names set: what is painted there would point anywhere.</summary>
        private void Bare(int at)
        {
            foreach (int o in (int[])[0x78, 0x7c, 0x1ec, 0x1f0, 0x1f8, 0x1fc, 0x204, 0x208, 0x210, 0x214, 0x220, 0x230]) Int(at + o, 0);
            foreach (int o in (int[])[0x21c, 0x22c, 0x234, 0x238, 0x23c, 0x240, 0x244, 0x248, 0x24c, 0x250, 0x254, 0x258, 0x25c, 0x260]) Int(at + o, -1);
            foreach (int o in (int[])[0x274, 0x278, 0x27c, 0x280, 0x284, 0x288, 0x28c, 0x290, 0x298, 0x29c, 0x2a0, 0x2a4, 0x2a8]) Int(at + o, 0);
            Text(at + 0xe8, "Tex_A").Text(at + 0x128, "Tex_B").Text(at + 0x168, "Tex_C").Text(at + 0x1a8, "Mat_A").Int(at + 0x224, 3).Short(at + 0x232, 2);
            Flt(at + 0x268, 0.5f);
        }

        internal Compiled Kids(int at, params ReadOnlySpan<int> kids) => Int(at + 0x48, Ints(kids)).Int(at + 0x4c, kids.Length);

        /// <summary>Controllers as records of type, keys, first time, first value and format over one float pool.</summary>
        internal Compiled Tracks(int at, float[] pool, params ReadOnlySpan<(int Type, int Keys, int Time, int Value, int Format)> tracks)
        {
            int recs = Room(tracks.Length * 12);
            for (int i = 0; i < tracks.Length; i++)
            {
                (int type, int keys, int time, int value, int format) = tracks[i];
                Int(recs + i * 12, type).Short(recs + i * 12 + 4, keys).Short(recs + i * 12 + 6, time).Short(recs + i * 12 + 8, value).Short(recs + i * 12 + 10, format);
            }
            return Int(at + 0x54, recs).Int(at + 0x58, tracks.Length).Int(at + 0x60, Flts(pool)).Int(at + 0x64, pool.Length);
        }

        /// <summary>Face records: plane, surface, three neighbours, three corners.</summary>
        internal Compiled Faces(int at, params ReadOnlySpan<(int A, int B, int C)> faces)
        {
            int recs = Room(faces.Length * 0x20);
            for (int i = 0; i < faces.Length; i++)
            {
                int r = recs + i * 0x20;
                Floats(r, 0.25f * i, 0.5f, 1f, -2f - i).Int(r + 0x10, 7 + i);
                Short(r + 0x14, i - 1).Short(r + 0x16, i + 1).Short(r + 0x18, -1);
                Short(r + 0x1a, faces[i].A).Short(r + 0x1c, faces[i].B).Short(r + 0x1e, faces[i].C);
            }
            return Int(at + 0x78, recs).Int(at + 0x7c, faces.Length);
        }

        /// <summary>A mesh of <paramref name="verts"/> vertices with positions, normals and one UV set, all numbers its own.</summary>
        internal Compiled Verts(int at, int verts, bool normals = true, bool uv = true)
        {
            List<float> p = [], n = [], t = [];
            for (int i = 0; i < verts; i++)
            {
                p.AddRange([i % 3, i / 3 * 1.5f, i * 0.125f]);
                n.AddRange([0f, i % 2, 1 - i % 2]);
                t.AddRange([i * 0.25f, (i * i % 5) * 0.5f]);
            }
            Short(at + 0x230, verts).Int(at + 0x22c, RawFlts([.. p]));
            if (normals) Int(at + 0x244, RawFlts([.. n]));
            return uv ? Int(at + 0x234, RawFlts([.. t])) : this;
        }

        /// <summary>An animation block over the node tree at <paramref name="root"/>.</summary>
        internal int Anim(string name, int root, params ReadOnlySpan<(float Time, string Name)> events)
        {
            int at = Room(0xc0);
            Text(at + 0x08, name).Int(at + 0x48, root).Int(at + 0x4c, 31).Floats(at + 0x70, 2.5f, 0.125f).Text(at + 0x78, "CX_Root");
            int ev = Room(events.Length * 0x24);
            for (int i = 0; i < events.Length; i++) Flt(ev + i * 0x24, events[i].Time).Text(ev + i * 0x24 + 4, events[i].Name, end: false);
            Int(at + 0xb8, ev).Int(at + 0xbc, events.Length);
            return at;
        }

        internal Compiled Anims(params ReadOnlySpan<int> at) => Int(0x78, Ints(at)).Int(0x7c, at.Length);

        internal byte[] File()
        {
            Int(0x48, RootAt ?? Root);
            var file = new byte[12 + Model.Count + Raw.Count];
            BinaryPrimitives.WriteInt32LittleEndian(file.AsSpan(4), ModelSize ?? Model.Count);
            BinaryPrimitives.WriteInt32LittleEndian(file.AsSpan(8), RawSize ?? Raw.Count);
            Model.CopyTo(file, 12);
            Raw.CopyTo(file, 12 + Model.Count);
            return file;
        }
    }
}
