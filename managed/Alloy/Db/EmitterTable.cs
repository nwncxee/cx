using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Framework.StructPlace;

namespace CX.Alloy.Db;

/// <summary><b>The emitters</b>: which parts are one, and the block of numbers an animation drives of each. They are Rust's
/// (<c>cx_core::alloy::db::emitters</c>) and are read in place: a frame reads some thirty numbers of each emitter that is driven, and none of
/// them is a call. <see cref="DbInputs"/> files the parts, and <see cref="DbEmitterChannels"/> drives and reads the blocks.</summary>
internal static unsafe class EmitterTable
{
    internal const int Channels = 34;
    /// <summary>Blocks to each pointer of the view, a power of two so that a read divides nothing.</summary>
    private const int Chunk = 128;

    /// <summary>What a track may drive, by channel (<see cref="DbEmitterChannels.ChannelOf"/>).</summary>
    [InlineArray(Channels)]
    internal struct Block { private Vector4 _first; }

    /// <summary><c>emitters::wrote</c>.</summary>
    internal enum Wrote { Done, WantsBlock, Refused }

    [StructLayout(LayoutKind.Sequential)]
    internal struct Head
    {
        public long Writes, Refused, Unknown;
        public int Count, Blocks;
        public uint Rev;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Head* Head;
        public int* Part, IndexOf, BlockOf;
        public Block** Chunks;
        public int Parts, PerChunk;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_emitters_new(int parts, View* view, int* layout, int n);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitters_file(IntPtr t, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitters_drop(IntPtr t, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern Wrote cxrs_emitters_write(IntPtr t, int part, int kind, Vector4* value, float weight);
    [DllImport("cxrs")] private static extern void cxrs_emitters_open(IntPtr t, int part, Block* rest, byte burst);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitters_forget(IntPtr t, int part);
    [DllImport("cxrs")] private static extern void cxrs_emitters_clear(IntPtr t, byte what);

    private static readonly IntPtr _table = Open(out _view);
    /// <summary>Rust's, for the calls that go over them.</summary>
    internal static IntPtr Handle => _table;
    private static readonly View _view;

    private static IntPtr Open(out View view)
    {
        Head h; View v;
        ReadOnlySpan<int> layout =
        [
            sizeof(Head), At(&h, &h.Writes), At(&h, &h.Refused), At(&h, &h.Unknown), At(&h, &h.Count), At(&h, &h.Blocks), At(&h, &h.Rev),
            sizeof(View), At(&v, &v.Head), At(&v, &v.Part), At(&v, &v.IndexOf), At(&v, &v.BlockOf), At(&v, &v.Chunks), At(&v, &v.Parts), At(&v, &v.PerChunk),
            sizeof(Block),
        ];
        IntPtr t;
        fixed (View* to = &view) fixed (int* at = layout) t = cxrs_emitters_new(SceneDb.MaxParts, to, at, layout.Length);
        if (t == IntPtr.Zero || view.PerChunk != Chunk) throw new InvalidOperationException("the emitters' structs are not Rust's");
        return t;
    }

    private static readonly Head* _head = _view.Head;
    internal static ref readonly Head Now => ref *_head;

    /// <summary>The parts that are filed, those that go leaving no gap.</summary>
    internal static ReadOnlySpan<int> Parts => PartsUpTo(_head->Count);
    /// <summary>The first <paramref name="n"/> places of the list: after <see cref="DropAll"/> they still say who was there.</summary>
    internal static ReadOnlySpan<int> PartsUpTo(int n) => new(_view.Part, n);

    internal static bool Has(int part) => (uint)part < SceneDb.MaxParts && _view.IndexOf[part] != 0;

    /// <summary>The block of a part, below 0 for one that nothing drives.</summary>
    internal static int BlockOf(int part) => (uint)part < SceneDb.MaxParts ? _view.BlockOf[part] - 1 : -1;

    /// <summary>One channel of a block; nothing for one that is not there. A block stays where it is, so whoever reads late reads a block.</summary>
    internal static Vector4 Read(int block, int channel)
        => (uint)block < (uint)_head->Blocks && (uint)channel < Channels ? _view.Chunks[(uint)block / Chunk][(uint)block % Chunk][channel] : default;

    internal static void File(int part) => cxrs_emitters_file(_table, part);
    /// <summary>Takes a part out, and its block with it.</summary>
    internal static void Drop(int part) => cxrs_emitters_drop(_table, part);
    internal static Wrote Write(int part, int kind, Vector4 value, float weight) => cxrs_emitters_write(_table, part, kind, &value, weight);
    internal static void Open(int part, in Block rest, bool burst) { fixed (Block* at = &rest) cxrs_emitters_open(_table, part, at, burst ? (byte)1 : (byte)0); }
    internal static void Forget(int part) => cxrs_emitters_forget(_table, part);
    internal static void DropAll() => cxrs_emitters_clear(_table, 0);
    internal static void ForgetAll() => cxrs_emitters_clear(_table, 1);
}
