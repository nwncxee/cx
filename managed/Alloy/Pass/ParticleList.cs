using System;
using CX.Engine;

namespace CX.Alloy;

/// <summary>The living particles of one emitter in the order they were born: a run of an index whose entries say which record each is, plus
/// one, and nothing where there is none. It is read where it lies, until the simulation is called again.</summary>
internal readonly unsafe struct ParticleList(IntPtr records, uint* index, int from)
{
    private readonly IntPtr _records = records;
    private readonly uint* _index = index;
    private readonly int _from = from;

    public bool IsNone => _index == null;

    public Particle this[int i]
    {
        get
        {
            uint at = _index[_from + i];
            return at == 0 ? default : new Particle(_records)[(int)at - 1];
        }
    }
}
