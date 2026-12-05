using System;
using System.Runtime.InteropServices;

namespace CX.Rhi;

/// <summary>A buffer the device owns. Value 0 is null; a stale id is refused by its generation, never misdrawn.</summary>
public readonly record struct BufferId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>An image (texture or target) the device owns.</summary>
public readonly record struct ImageId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>A sampler object the device owns.</summary>
public readonly record struct SamplerId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>One shader stage's source, held until a pipeline links it.</summary>
public readonly record struct ShaderId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>A linked program plus its fixed-function state, resolved at build time so a frame binds it by index.</summary>
public readonly record struct PipelineId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>A vertex input layout the device resolved once. The null id is the attribute-less layout -- a
/// full-screen triangle, or a stage that pulls every vertex from a buffer it reads.</summary>
public readonly record struct VertexLayoutId(uint Value) { public bool IsNull => Value == 0; }

/// <summary>A bindless texture reference, 64 bits on every backend: GL's resident handle, or a Vulkan descriptor
/// index zero-extended.</summary>
public readonly record struct BindlessHandle(ulong Value);

/// <summary>P/Invoke bindings for the Verus-verified generational handle table in <c>cxrs</c>.</summary>
internal static class HandleTableNative
{
    [DllImport("cxrs")] internal static extern IntPtr cxrs_handle_table_new();
    [DllImport("cxrs")] internal static extern void cxrs_handle_table_free(IntPtr t);
    [DllImport("cxrs")] internal static extern uint cxrs_handle_table_add(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_handle_table_try_get(IntPtr t, uint h);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_handle_table_remove(IntPtr t, uint h);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_handle_table_count(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern nuint cxrs_handle_table_live_slots(IntPtr t, ref uint dst, nuint cap);
}

/// <summary>Handle-indexed storage for one resource kind: a 20-bit slot index under a 12-bit generation, backed by
/// the Verus-verified Rust handle table so a stale id never resolves. Allocates only when the slot array grows.</summary>
public sealed class HandleTable<T> : IDisposable
{
    /// <summary>Bits of a handle that index the slot; the rest carry its generation.</summary>
    public const int IndexBits = 20;
    private const uint IndexMask = (1u << IndexBits) - 1;

    private IntPtr _rs = HandleTableNative.cxrs_handle_table_new();
    private T[] _items = new T[16];

    ~HandleTable() => ReleaseNative();

    /// <summary>Release the underlying verified handle-table state.</summary>
    public void Dispose()
    {
        ReleaseNative();
        GC.SuppressFinalize(this);
    }

    private void ReleaseNative()
    {
        IntPtr p = _rs;
        if (p == IntPtr.Zero) return;
        _rs = IntPtr.Zero;
        HandleTableNative.cxrs_handle_table_free(p);
    }

    /// <summary>Live entries.</summary>
    public int Count => HandleTableNative.cxrs_handle_table_count(_rs);

    /// <summary>Store <paramref name="item"/> and return its handle value (never 0).</summary>
    public uint Add(T item)
    {
        uint h = HandleTableNative.cxrs_handle_table_add(_rs);
        if (h == 0) throw new InvalidOperationException($"HandleTable<{typeof(T).Name}>: {IndexMask} slots in use");
        int i = (int)(h & IndexMask);
        if (i >= _items.Length)
        {
            int cap = _items.Length;
            while (i >= cap) cap *= 2;
            Array.Resize(ref _items, cap);
        }
        _items[i] = item;
        return h;
    }

    /// <summary>The entry <paramref name="h"/> names, or false when it is null, out of range or stale.</summary>
    public bool TryGet(uint h, out T item)
    {
        int i = HandleTableNative.cxrs_handle_table_try_get(_rs, h);
        if (i < 0) { item = default!; return false; }
        item = _items[i];
        return true;
    }

    /// <summary>Every live entry, for a device's teardown. Cold: it allocates.</summary>
    public System.Collections.Generic.List<T> Live()
    {
        int count = Count;
        var live = new System.Collections.Generic.List<T>(count);
        if (count <= 0) return live;
        uint[] slots = new uint[count];
        nuint n = HandleTableNative.cxrs_handle_table_live_slots(_rs, ref slots[0], (nuint)slots.Length);
        for (int k = 0; k < (int)n; k++) live.Add(_items[(int)slots[k]]);
        return live;
    }

    /// <summary>Free <paramref name="h"/>'s slot and bump its generation, so every copy of the handle goes stale.</summary>
    public bool Remove(uint h, out T item)
    {
        int i = HandleTableNative.cxrs_handle_table_remove(_rs, h);
        if (i < 0) { item = default!; return false; }
        item = _items[i];
        _items[i] = default!;
        return true;
    }
}
