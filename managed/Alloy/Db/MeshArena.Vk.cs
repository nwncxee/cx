using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

public static unsafe partial class MeshArena
{
    /// <summary>The marker of the line that names a refused grow with its MiB, once.</summary>
    internal const string GrowRefusedTag = "[vram] arena grow refused";

    /// <summary>Vulkan's vertex buffer for <paramref name="f"/>, null before its first pump.</summary>
    internal static BufferId VkVbo(Fmt f) => new(Volatile.Read(ref _head->Buffers[(int)f]));

    /// <summary>Vulkan's index buffer, shared by every format; null before its first pump.</summary>
    internal static BufferId VkEbo => new(Volatile.Read(ref _head->Buffers[Formats]));

    /// <summary><see cref="FormatOf"/>, for a caller inside a frame.</summary>
    internal static Fmt PubFormat(int range) => FormatOf(range);

    /// <summary>The vertex layout of format <paramref name="f"/> as the arena's VAOs bind it. Every location any
    /// arena stage declares is fed in every format, because Vulkan has no constant attribute: a format without
    /// bones feeds 8 and 9 from its position (read only behind a bone base, which such a mesh never has), and one
    /// without UV sets 1..3 aliases 11..13 to UV 0 while <c>cx_content_v.glsl</c> gates them to <c>(0, 0)</c> via
    /// <see cref="DrawRecordBlock.FeatWUvsBit"/>, matching GL's disabled-attrib default.</summary>
    internal static VertexLayoutDesc VkLayout(Fmt f)
    {
        int uvSet = CarriesUvSets(f) ? UvSetWord(f) * 4 : 24;
        bool skin = IsSkinned(f);
        return new VertexLayoutDesc(
        [
            new(AlloyRenderer.LocPos, 3, VertexType.Float, 0),
            new(AlloyRenderer.LocNrm, 3, VertexType.Float, 12),
            new(AlloyRenderer.LocUv, 2, VertexType.Float, 24),
            new(MeshChart.LocChartUv, 2, VertexType.Float, 32),
            new(AlloyRenderer.LocTangent, 4, VertexType.Packed1010102Norm, TanWord(f) * 4),
            new(AlloyRenderer.LocPaint, 4, VertexType.U8Norm, PaintWord(f) * 4),
            new(AlloyRenderer.LocBoneIdx, 4, VertexType.U8, skin ? 40 : 0),
            new(AlloyRenderer.LocBoneW, 4, VertexType.Float, skin ? 44 : 0),
            new(AlloyRenderer.LocUvSet1, 2, VertexType.Float, uvSet),
            new(AlloyRenderer.LocUvSet1 + 1, 2, VertexType.Float, CarriesUvSets(f) ? uvSet + 8 : 24),
            new(AlloyRenderer.LocUvSet1 + 2, 2, VertexType.Float, CarriesUvSets(f) ? uvSet + 16 : 24),
        ], StrideBytes(f), $"arena {f}");
    }

    // ---------------------------------------------------------------- the frame edge

    /// <summary>Collect the frame's frees and bring the device's copies up to the mirrors. Inside Alloy's
    /// frame, once a frame before the batches are built.</summary>
    internal static void Pump()
    {
        Device? on = Drawing();
        DrainFrees(on);
        PumpOn(on);
    }

    /// <summary>Everything a store holds that the device does not, store by store, then the ranges whose vertices moved.
    /// A buffer is made and destroyed between two calls, with the arena's lock let go: making one may evict textures and
    /// run work that comes back to the arena.</summary>
    private static void PumpOn(Device? on)
    {
        uint key = on?.Key ?? 0, work = cxrs_arena_pump(key);
        if (on == null || work == 0) return;
        _device.Pumped = on;
        for (int s = 0; s <= Formats; s++)
        {
            if ((work & 1u << s) == 0) continue;
            long bytes = cxrs_arena_grow(s, key, on.Frame);
            if (bytes > 0 && !Back(on, s)) Grow(on, s, bytes);
            cxrs_arena_send(s, key, &Upload);
        }
        if ((work & Moved) != 0) cxrs_arena_send_moved(key, &Upload);
        cxrs_arena_settle();
        _device.Pumped = null;
    }

    /// <summary>The bit of a pump's work for ranges whose vertices moved.</summary>
    private const uint Moved = 1u << (Formats + 1);

    /// <summary>Memory for all that store <paramref name="s"/> holds, in the one buffer it reserves the first time. What
    /// there is no memory for waits a period, and its MiB are said once. False where the device has no such buffers.</summary>
    private static bool Back(Device on, int s)
    {
        uint id = cxrs_arena_growing(s);
        if (id == 0)
        {
            long whole = cxrs_arena_reserve(s);
            if (whole == 0 || (id = on.Reserve(whole, UseOf(s), LabelOf(s)).Value) == 0) return false;
        }
        long reach = cxrs_arena_reach(s), backed = on.Back(new BufferId(id), reach);
        if (cxrs_arena_backed(s, on.Key, id, backed, on.Frame + VkBackend.MoveBackPeriod) != 0) SayRefused(s, reach);
        return true;
    }

    private static BufferUse UseOf(int s) => s < Formats ? BufferUse.Vertex : BufferUse.Index;

    private static string LabelOf(int s) => s < Formats ? $"arena {(Fmt)s} vertices" : "arena indices";

    private static void SayRefused(int s, long bytes)
        => Log?.Always($"MeshArena: {GrowRefusedTag}: the device REFUSED the grow of {LabelOf(s)} to {bytes >> 20} MiB -- the meshes it holds "
                       + "keep drawing, and the ones past its end wait for room");

    /// <summary>A buffer of <paramref name="bytes"/> for store <paramref name="s"/>. A refused one leaves the old drawing and
    /// waits a period, so the meshes past its end wait too; it says its MiB once.</summary>
    private static void Grow(Device on, int s, long bytes)
    {
        BufferId made = on.Create(bytes, UseOf(s), LabelOf(s));
        Grown g;
        cxrs_arena_grew(s, on.Key, made.Value, bytes, on.Frame + VkBackend.MoveBackPeriod, &g);
        if (g.Say != 0) SayRefused(s, bytes);
        if (g.Gone != 0) on.Destroy(new BufferId(g.Gone));
    }

    /// <summary>One upload of <see cref="PumpOn"/>, under the arena's lock: a copy into the device's staging memory.</summary>
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Upload(uint buffer, long offset, byte* bytes, long n)
    {
        try { return _device.Pumped is { } on && on.Upload(new BufferId(buffer), offset, Native.Lent(bytes, checked((int)n))) ? 1 : 0; }
        catch (Exception e)
        {
            Log?.Info($"MeshArena: an upload of {n} bytes failed and is sent again -- {e.Message}");
            return 0;
        }
    }

    /// <summary>A golden's pump onto its own device <paramref name="vk"/>.</summary>
    internal static void VkPumpForCheck(VkBackend vk) => PumpOn(DeviceOf(vk));

    /// <summary>A golden is done with its device: the arena holds no buffer of it.</summary>
    internal static void VkForgetForCheck() => cxrs_arena_forget_device();

    // ---------------------------------------------------------------- frees, and what they wait for

    /// <summary>Frees what nobody holds. A place waits for the submit that may still draw it, on the backend's own free
    /// stamp; it goes back at once (-1) when no device holds the arena's buffers, so nothing of it was recorded.</summary>
    private static void DrainFrees(Device? on)
    {
        while (Volatile.Read(ref _head->Pending) != 0)
        {
            long stamp = on != null && Volatile.Read(ref _head->Device) == on.Key ? on.FreeStamp : -1;
            int ask = cxrs_arena_drain(stamp);
            if (ask == 0) return;
            on!.WhenPassed(stamp, FlightPassed, ask);
        }
    }

    /// <summary>The backend's answer to an ask, made once: an ask allocates no delegate. Told it never ran, the device went
    /// first and took the command buffers with it. On the device's thread, after a submit.</summary>
    private static readonly Action<int, bool> FlightPassed = static (ask, ran) => cxrs_arena_passed(ask, ran ? 1 : 0);

    /// <summary>Area/module transition edge: free what is let go and, when places wait on a submit, finish the GPU's flight so
    /// departed meshes return to their virtual blocks BEFORE the next area's tiles or main-menu panels begin acquiring
    /// ranges.</summary>
    internal static void ReclaimAtEdge()
    {
        Device? on = Drawing();
        DrainFrees(on);
        long released = cxrs_arena_edge(-1);
        if (released < 0)
        {
            if (on == null || Volatile.Read(ref _head->Device) != on.Key || !on.FinishInFlight()) return;
            DrainFrees(on);
            released = cxrs_arena_edge(on.Finished);
        }
        if (released > 0) Log?.Info($"MeshArena: [mirror-trim] released_bytes={released}");
    }

    /// <summary>The device is gone: forget every buffer, never delete. What is placed stands and the mirrors still hold the
    /// bytes, so everything goes back up at the next <see cref="Pump"/>.</summary>
    internal static void ContextLost() => cxrs_arena_lost();
}
