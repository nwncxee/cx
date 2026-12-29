using System;
using System.Runtime.InteropServices;
using CX.Engine;

namespace CX.Alloy;

/// <summary>The living particles of one emitter in the order they were born: a run of an index whose entries say which record each is, plus
/// one, and nothing where there is none. It is read where it lies, until the simulation is called again.</summary>
internal readonly unsafe struct ParticleList(ParticleList.Record* records, uint* index)
{
    /// <summary>A record: the engine's <c>Particle</c>, but for its first field, where the engine has its list.</summary>
    [StructLayout(LayoutKind.Sequential, Size = Stride)]
    internal struct Record
    {
        /// <summary>A number the particle keeps while it lives, wherever its record lies.</summary>
        public uint Own;
    }
    /// <summary><c>EngineLayout.ParticleStride</c>, which is held against it before there is any record.</summary>
    internal const int Stride = 120;

    private readonly Record* _records = records;
    private readonly uint* _index = index;

    public bool IsNone => _index == null;

    public Particle this[int i]
    {
        get
        {
            uint at = _index[i];
            return at == 0 ? default : new Particle((IntPtr)(&_records[at - 1]));
        }
    }

    /// <summary>The number of particle <paramref name="i"/>, in 0..1.</summary>
    public float Own(int i) => (_records[_index[i] - 1].Own * 2654435761u >> 8) * (1f / (1 << 24));
}
