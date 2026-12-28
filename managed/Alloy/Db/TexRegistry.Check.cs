using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

/// <summary>What only a self-check asks of the slots: their queues read out, and a registry of its own to use.</summary>
internal static unsafe partial class TexRegistry
{
    [DllImport("cxrs")] private static extern nint cxrs_slots_set_aside();
    [DllImport("cxrs")] private static extern void cxrs_slots_put_back(nint had);
    [DllImport("cxrs")] private static extern void cxrs_slots_plant(int i, uint name, ulong handle);
    [DllImport("cxrs")] private static extern void cxrs_slots_show(int i, System.Numerics.Vector3* mean);
    [DllImport("cxrs")] private static extern int cxrs_slots_agrees(int i);
    [DllImport("cxrs")] private static extern int cxrs_slots_source_at(int i, SlotPlace* o);
    [DllImport("cxrs")] private static extern int cxrs_slots_listed(SlotList which, ulong* o, int cap);
    [DllImport("cxrs")] private static extern int cxrs_slots_waits_for(int i, uint* o, int cap);
    [DllImport("cxrs")] private static extern nint cxrs_slots_ripple_at(int i);
    [DllImport("cxrs")] private static extern int cxrs_slots_flipbook_at(int i, int* frame, float* acc);

    /// <summary>A stretch of a job's decoded bytes.</summary>
    private static ReadOnlySpan<byte> Level(Job j, long off, int sz) => CX.Framework.Native.Bytes((nint)(j.Data + off), sz);

    /// <summary>Move <see cref="TableSerial"/> as a load that found its file would, through the table: slot 0 is no texture's.</summary>
    internal static void BumpTableSerialForCheck()
    {
        cxrs_slots_located(0, _kind[0], flight: 0);
    }

    /// <summary>The sampler words of one <c>.txi</c> text over the state a slot already has.</summary>
    private static void TxiSamplerWords(string? txi, ref bool clamp, ref bool nearest, ref bool mip)
    {
        TexTxi.Words t = TexTxi.Read(txi).Said;
        void Set(SamplerAxes axis, ref bool now) { if (((SamplerAxes)t.Which & axis) != 0) now = ((SamplerAxes)t.Sampler & axis) != 0; }
        Set(SamplerAxes.Clamp, ref clamp); Set(SamplerAxes.Nearest, ref nearest); Set(SamplerAxes.Mipmap, ref mip);
    }

    private static void ParseTxi(string? txi, out byte blend, out bool decal, out int numX, out int numY, out bool cycle, out float fps, out bool data)
    {
        TexTxi.Words t = TexTxi.Read(txi).Said;
        blend = t.Blend; decal = t.Decal; numX = t.NumX; numY = t.NumY; cycle = t.Cycle; fps = t.Fps; data = t.Data;
    }

    private static void ParseArturo(string? txi, out TexTxi.Ripple a) => a = TexTxi.Read(txi).Said.Arturo;
    private static string? TxiBumpyShinyTarget(string? txi) => TexTxi.Read(txi).BumpyShinyTarget;
    private static bool TxiNamesEnvMap(string? txi) => TexTxi.Read(txi).EnvMap != null;
    private static bool TxiIsCubeMap(string? txi) => TexTxi.Read(txi).Said.Cube;
    private static bool TxiIsProcedural(string? txi) => TexTxi.Read(txi).Said.Procedural;

    private static void TxiMaterial(int i, string? txi, Job j)
    {
        TexTxi t = TexTxi.Read(txi);
        cxrs_slots_txi_material(i, t.Said.Blend, t.Said.Decal ? 1 : 0);
        TakeTxi(j, in t);
    }

    private static void TxiSampler(int i, string? txi)
    {
        TexTxi.Words t = TexTxi.Read(txi).Said;
        cxrs_slots_txi_words(i, (SamplerAxes)t.Which, (SamplerAxes)t.Sampler);
    }

    /// <summary>Would a slot that loaded <paramref name="a"/> load the same bytes from <paramref name="b"/>?</summary>
    internal static bool SameSource(in TexLoadRead.TexLocation a, long aStamp, in TexLoadRead.TexLocation b, long bStamp)
    {
        using var aside = new SlotsAside();
        fixed (char* was = a.Path, now = b.Path)
        {
            SlotPlace from = PlaceOf(in a, was, aStamp), then = PlaceOf(in b, now, bStamp);
            cxrs_slots_set_source(1, &from, 0);
            return cxrs_slots_same_source(1, &then) != 0;
        }
    }

    /// <summary>The queues of slots, as <c>TexSlots::listed</c> numbers them.</summary>
    private enum SlotList { Graves, Dying, Sampler, Cycling, Coverage, Stream, Busy, Rippling }

    private static ulong[] Listed(SlotList which)
    {
        var all = new ulong[cxrs_slots_listed(which, null, 0)];
        fixed (ulong* p = all) _ = cxrs_slots_listed(which, p, all.Length);
        return all;
    }

    private static bool Buried(uint name) => Array.IndexOf(Listed(SlotList.Graves), name) >= 0;
    private static bool Dying(ulong handle) => Array.IndexOf(Listed(SlotList.Dying), handle) >= 0;

    /// <summary>The parts waiting for slot <paramref name="i"/>, the last one noted first.</summary>
    private static uint[] WaitFor(int i)
    {
        var all = new uint[cxrs_slots_waits_for(i, null, 0)];
        fixed (uint* p = all) _ = cxrs_slots_waits_for(i, p, all.Length);
        return all;
    }

    /// <summary>The cell slot <paramref name="i"/>'s flipbook shows and the time since it did, (-1, 0) for none.</summary>
    private static (int Frame, float Acc) FlipbookAt(int i)
    {
        int frame = -1; float acc = 0;
        _ = cxrs_slots_flipbook_at(i, &frame, &acc);
        return (frame, acc);
    }

    /// <summary>The ripple slot <paramref name="i"/> runs, null for none.</summary>
    private static TexMotion.Ripple RippleAt(int i)
    {
        return new TexMotion.Ripple(cxrs_slots_ripple_at(i));
    }

    /// <summary>The slots put aside and an empty registry in their place, until disposed. The serials run on.</summary>
    private sealed class SlotsAside : IDisposable
    {
        private readonly nint _had;
        private readonly List<Action> _back = [];

        public SlotsAside()
        {
            _had = cxrs_slots_set_aside();
            Hold(_called);
            Hold(_envMapName);
            void Hold<T>(T[] column)
            {
                var was = (T[])column.Clone();
                Array.Clear(column);
                _back.Add(() => was.CopyTo(column, 0));
            }
        }

        public void Dispose()
        {
            cxrs_slots_put_back(_had);
            foreach (Action back in _back) back();
        }
    }

    [DllImport("cxrs")] private static extern nint cxrs_work_set_aside();
    [DllImport("cxrs")] private static extern void cxrs_work_put_back(nint had);
    [DllImport("cxrs")] private static extern int cxrs_work_listed(WorkList which, WorkSeen* o, int cap);
    [DllImport("cxrs")] private static extern void cxrs_work_flow(WorkFlow* o);
    /// <summary>Job numbers rented and not given back.</summary>
    [DllImport("cxrs")] private static extern int cxrs_work_rented();

    /// <summary>The work queues, as <c>TexWork::listed</c> numbers them.</summary>
    private enum WorkList { InUrgent, InFast, In, OutUrgent, OutFast, Out, Moving, Waiting, Landed, Reminted }

    /// <summary>An entry of a work queue: <see cref="Name"/> is a result's image or a moving upload's tag.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct WorkSeen
    {
        public TexId Id;
        public uint Revision, Name;
        /// <summary>1 failed, 2 preview.</summary>
        public int What;
    }

    /// <summary>What the lanes add up to, the urgent one first.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct WorkFlow
    {
        public long OutUrgent, OutFast, Out;
        public int PendingUrgent, PendingFast, Pending, YieldedUrgent, YieldedFast, Yielded;
    }

    private static WorkSeen[] Queued(WorkList which)
    {
        var all = new WorkSeen[cxrs_work_listed(which, null, 0)];
        fixed (WorkSeen* p = all) _ = cxrs_work_listed(which, p, all.Length);
        return all;
    }

    private static WorkFlow Flow()
    {
        WorkFlow f;
        cxrs_work_flow(&f);
        return f;
    }

    /// <summary>The work queues put aside and empty ones in their place, until disposed.</summary>
    private sealed class WorkAside : IDisposable
    {
        private readonly nint _had;
        public WorkAside() { _had = cxrs_work_set_aside(); }
        public void Dispose() { cxrs_work_put_back(_had); }
    }
}
