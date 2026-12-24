using System;
using System.Collections.Generic;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>A column's name as Rust hands it over, zero-padded.</summary>
[InlineArray(32)]
internal struct RustSceneColumnName { private byte _first; }

/// <summary>One column Rust lends (<c>SceneColumnDesc</c> in <c>cx_ffi/src/alloy/scene.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneColumn
{
    public RustSceneColumnName Name;
    public nint At;
    public int Length, Bytes;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_scene_columns(RustSceneColumn* into, int cap);

    /// <summary>Every column of the scene database, made by the first call from whatever thread it is on.</summary>
    internal static RustSceneColumn[] SceneColumns()
    {
        var all = new RustSceneColumn[cxrs_scene_columns(null, 0)];
        fixed (RustSceneColumn* p = all) _ = cxrs_scene_columns(p, all.Length);
        return all;
    }
}

/// <summary>Hands the fields of <c>SceneDb</c> their columns. A field is bound by the type initializer that every read of
/// it runs first, so none is seen unbound on any thread; one Rust does not know, or shapes otherwise, throws there.</summary>
internal static unsafe class SceneColumnBook
{
    private static readonly Dictionary<string, RustSceneColumn> _lent = RustHost.SceneColumns().ToDictionary(NameOf);
    private static readonly HashSet<string> _taken = new(StringComparer.Ordinal);

    private static string NameOf(RustSceneColumn c)
    {
        ReadOnlySpan<byte> raw = c.Name;
        return Encoding.UTF8.GetString(raw.TrimEnd((byte)0));
    }

    /// <summary>The column <paramref name="name"/>, which both sides must give <paramref name="length"/> elements of <typeparamref name="T"/>'s size.</summary>
    internal static Col<T> Bind<T>(string name, int length) where T : unmanaged
    {
        if (!_lent.TryGetValue(name, out RustSceneColumn c))
            throw new InvalidOperationException($"scene column {name}: Rust declares none of that name");
        if (c.Length != length || c.Bytes != sizeof(T))
            throw new InvalidOperationException($"scene column {name}: {length} elements of {sizeof(T)} bytes here, {c.Length} of {c.Bytes} in Rust");
        if (!_taken.Add(name)) throw new InvalidOperationException($"scene column {name}: bound twice");
        return new Col<T>((void*)c.At, length);
    }

    /// <summary>Columns Rust makes and no field took.</summary>
    internal static IEnumerable<string> Untaken() => _lent.Keys.Where(n => !_taken.Contains(n));
}
