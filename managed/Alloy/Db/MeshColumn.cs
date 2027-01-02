using System;
using System.Runtime.CompilerServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The meshes of a table's rows. Whoever writes one here also writes where Rust finds its faces. The game thread alone writes.</summary>
public readonly unsafe struct MeshColumn
{
    private readonly MeshDef?[] _of;
    private readonly Col<IntPtr> _shape;

    internal MeshColumn(int length, string shape) => (_of, _shape) = (new MeshDef?[length], SceneColumnBook.Bind<IntPtr>(shape, length));

    public int Length => _of.Length;

    internal MeshDef?[] AllForCheck => _of;

    /// <summary>What Rust reads of row <paramref name="i"/>, null for none.</summary>
    internal MeshShape* ShapeAt(int i) => (MeshShape*)_shape[i];

    public MeshDef? this[int i]
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => _of[i];
        set
        {
            if (ReferenceEquals(_of[i], value)) return;
            (_of[i], _shape[i]) = (value, value == null ? IntPtr.Zero : (IntPtr)value.ShapeAt);
        }
    }
}
